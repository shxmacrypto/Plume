//! Le client IMAP : ce dont Plume Mail a besoin pour lire une boîte, et rien de plus. Les en-têtes des messages
//! sont demandés tels quels au serveur et lus par le même code que les messages entiers (voir `message`).

use crate::{
    message::{self, Summary},
    net::{Conn, Endpoint, Security, sasl_plain, unbase64},
    trouble::{Trouble, words},
};
use std::{
    fmt,
    io::{self, Read, Write},
    time::{Duration, Instant},
};

/// Ce qu'un serveur peut nous envoyer au plus : il ne doit pas pouvoir remplir la mémoire ni nous tenir pour toujours.
const LINE_MAX: usize = 16 * 1024 * 1024;
pub const MESSAGE_MAX: usize = 64 * 1024 * 1024;
const ANSWER_MAX: usize = 160 * 1024 * 1024;
/// Listes emboîtées : au-delà, les parenthèses sont ignorées.
const DEPTH_MAX: usize = 32;
const COMMAND_MAX: Duration = Duration::from_secs(15 * 60);

#[derive(Debug)]
pub enum Error {
    /// Le réseau : serveur introuvable, connexion coupée, certificat refusé.
    Io(io::Error),
    /// Le serveur a dit non (mot de passe refusé, dossier absent) : son message.
    No(String),
    /// Une réponse qu'on ne comprend pas.
    Bad(String),
    /// Le nom et le mot de passe sont refusés.
    SignIn(String),
    /// Le serveur n'accepte pas de mot de passe.
    NoPasswords,
    /// Un serveur de Microsoft 365.
    Microsoft,
    /// Le message n'est plus sur le serveur.
    Gone,
}

impl Error {
    /// Ce qu'il faut dire à la personne, en parlant de ce serveur.
    pub fn trouble(&self, host: &str) -> Trouble {
        match self {
            Error::Io(e) => Trouble::from_io(host, e),
            Error::No(m) => Trouble::Refused(words(m)),
            Error::Bad(m) => Trouble::Strange(words(m)),
            Error::SignIn(m) => Trouble::SignIn(words(m)),
            Error::NoPasswords => Trouble::NoPasswords(host.to_string()),
            Error::Microsoft => Trouble::Microsoft,
            Error::Gone => Trouble::Gone,
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "{e}"),
            Error::No(m) | Error::Bad(m) | Error::SignIn(m) => f.write_str(m),
            Error::NoPasswords => f.write_str("the server does not accept passwords"),
            Error::Microsoft => f.write_str("a Microsoft 365 server"),
            Error::Gone => f.write_str("the message is no longer on the server"),
        }
    }
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Un morceau d'une réponse du serveur.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tok {
    /// Un mot : nombre, drapeau, nom d'élément (« BODY[HEADER.FIELDS (FROM TO)] » compris).
    Atom(String),
    /// Un texte entre guillemets, ou des octets annoncés par leur longueur.
    Text(Vec<u8>),
    List(Vec<Tok>),
}

impl Tok {
    fn atom(&self) -> Option<&str> {
        match self {
            Tok::Atom(a) => Some(a),
            _ => None,
        }
    }

    fn number(&self) -> Option<u32> {
        self.atom()?.parse().ok()
    }

    /// Le texte d'un mot ou d'une chaîne (NIL : rien).
    fn text(&self) -> Option<String> {
        match self {
            Tok::Atom(a) if a.eq_ignore_ascii_case("NIL") => None,
            Tok::Atom(a) => Some(a.clone()),
            Tok::Text(t) => Some(String::from_utf8_lossy(t).into_owned()),
            Tok::List(_) => None,
        }
    }
}

/// Ce à quoi sert un dossier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Inbox,
    Drafts,
    Sent,
    Archive,
    Junk,
    Trash,
    /// Tous les messages (Gmail) : un double de tout le reste.
    All,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    /// Le nom tel que le serveur l'écrit : celui qu'on lui redonne.
    pub raw: String,
    /// Le nom lisible, sans les dossiers parents.
    pub name: String,
    /// Le nom lisible en entier, dossiers parents compris.
    pub path: String,
    pub role: Role,
    /// On ne peut pas l'ouvrir (simple conteneur d'autres dossiers).
    pub no_select: bool,
    /// Nombre de dossiers au-dessus de lui.
    pub depth: usize,
    /// Among the folders that have this role, the one where Plume Mail puts what goes there.
    pub chosen: bool,
}

/// The folder of an account where what has this role goes (sent copies, drafts, deleted messages...).
pub fn folder_of(folders: &[Folder], role: Role) -> Option<&Folder> {
    // (a list kept by a version before 2.3.1 chose none)
    folders.iter().find(|f| f.role == role && f.chosen).or_else(|| folders.iter().find(|f| f.role == role))
}

/// L'état d'un dossier au moment où on l'ouvre.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mailbox {
    pub exists: u32,
    /// Change quand les numéros des messages ne valent plus : tout ce qu'on gardait du dossier est à oublier.
    pub uid_validity: u32,
    pub uid_next: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    pub seen: bool,
    pub flagged: bool,
    pub answered: bool,
    pub draft: bool,
    pub deleted: bool,
}

impl Flags {
    fn of(list: &[Tok]) -> Flags {
        let has = |name: &str| list.iter().any(|t| t.atom().is_some_and(|a| a.eq_ignore_ascii_case(name)));
        Flags { seen: has("\\Seen"), flagged: has("\\Flagged"), answered: has("\\Answered"), draft: has("\\Draft"), deleted: has("\\Deleted") }
    }
}

/// Un texte entre guillemets pour une commande. None : il faut l'envoyer en octets annoncés (accents, guillemets).
fn quoted(s: &str) -> Option<String> {
    (s.is_ascii() && !s.bytes().any(|b| b < 0x20 || b == 0x7f)).then(|| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")))
}

/// Un nom de dossier en « UTF-7 modifié » (la façon d'IMAP d'écrire les accents) rendu lisible.
pub fn decode_name(raw: &str) -> String {
    let mut out = String::new();
    let mut rest = raw;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i + 1..];
        let Some(end) = rest.find('-') else {
            out.push('&');
            break;
        };
        if end == 0 {
            out.push('&');
        } else {
            // base64 (avec « , » pour « / ») d'un texte en UTF-16
            let mut bits = 0u32;
            let mut count = 0;
            let mut units: Vec<u16> = vec![];
            let mut bytes: Vec<u8> = vec![];
            for c in rest[..end].bytes() {
                let v = match c {
                    b'A'..=b'Z' => c - b'A',
                    b'a'..=b'z' => c - b'a' + 26,
                    b'0'..=b'9' => c - b'0' + 52,
                    b'+' => 62,
                    b',' => 63,
                    _ => continue,
                };
                bits = (bits << 6) | v as u32;
                count += 6;
                if count >= 8 {
                    count -= 8;
                    bytes.push((bits >> count) as u8);
                }
            }
            // un octet seul en trop (nom abîmé) est laissé de côté
            for pair in bytes.as_chunks::<2>().0 {
                units.push(u16::from_be_bytes(*pair));
            }
            out.push_str(&String::from_utf16_lossy(&units));
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

/// À quoi sert un dossier, et si c'est le serveur qui le dit : d'après ses marques, sinon d'après son nom. Where sent, unfinished
/// and deleted messages go is known by the names of all the languages of the interface.
fn role_of(flags: &[Tok], name: &str) -> (Role, bool) {
    let has = |f: &str| flags.iter().any(|t| t.atom().is_some_and(|a| a.eq_ignore_ascii_case(f)));
    for (flag, role) in [
        ("\\Sent", Role::Sent),
        ("\\Drafts", Role::Drafts),
        ("\\Trash", Role::Trash),
        ("\\Junk", Role::Junk),
        ("\\Archive", Role::Archive),
        ("\\All", Role::All),
    ] {
        if has(flag) {
            return (role, true);
        }
    }
    #[rustfmt::skip]
    let role = match name.to_lowercase().as_str() {
        "inbox" => Role::Inbox,
        "sent" | "sent items" | "sent mail" | "sent messages" | "envoyés" | "éléments envoyés" | "messages envoyés"
        | "enviados" | "elementos enviados" | "mensajes enviados" | "correo enviado" | "itens enviados" | "mensagens enviadas" | "enviadas"
        | "gesendet" | "gesendete elemente" | "gesendete objekte" | "gesendete nachrichten" | "inviati" | "inviata" | "posta inviata" | "messaggi inviati"
        | "elementi inviati" | "verzonden" | "verzonden items" | "verzonden berichten" | "wysłane" | "elementy wysłane" | "wiadomości wysłane"
        | "gönderilenler" | "gönderilmiş öğeler" | "gönderilmiş postalar" | "送信済み" | "送信済みアイテム" | "送信済みメール" | "送信済みトレイ"
        | "已发送" | "已发送邮件" | "已傳送" | "寄件備份" => Role::Sent,
        "drafts" | "draft" | "brouillons" | "borradores" | "rascunhos" | "entwürfe" | "bozze" | "concepten" | "kopie robocze" | "wersje robocze" | "szkice"
        | "taslaklar" | "下書き" | "草稿" | "草稿箱" => Role::Drafts,
        "trash" | "deleted items" | "deleted messages" | "bin" | "corbeille" | "éléments supprimés"
        | "papelera" | "elementos eliminados" | "lixeira" | "itens excluídos" | "itens eliminados" | "papierkorb" | "gelöschte elemente" | "gelöschte objekte"
        | "cestino" | "posta eliminata" | "elementi eliminati" | "prullenbak" | "prullenmand" | "verwijderde items" | "kosz" | "elementy usunięte"
        | "çöp kutusu" | "silinmiş öğeler" | "ゴミ箱" | "削除済みアイテム" | "已删除" | "已删除邮件" => Role::Trash,
        "junk" | "spam" | "junk e-mail" | "junk email" | "bulk mail" | "courrier indésirable" | "indésirables" | "pourriel" => Role::Junk,
        "archive" | "archives" => Role::Archive,
        "all mail" | "tous les messages" => Role::All,
        _ => Role::Other,
    };
    (role, false)
}

/// Settles what each folder is for, now that they are all known (`marked`: the server says so). Several can have a role: what
/// goes there goes to the one the server marks, else to the one nearest to the top.
fn choose(folders: &mut [(String, Folder)], marked: &std::collections::HashSet<String>) {
    // at Gmail, archiving is leaving the inbox (« All Mail » has everything): a label of that name is only a label
    if folders.iter().any(|(top, _)| top == "[gmail]" || top == "[google mail]") {
        folders.iter_mut().filter(|(_, f)| f.role == Role::Archive && !marked.contains(&f.raw)).for_each(|(_, f)| f.role = Role::Other);
    }
    // (Orange calls it so; elsewhere « Outbox » is where messages wait)
    if !folders.iter().any(|(_, f)| f.role == Role::Sent)
        && let Some((_, f)) = folders.iter_mut().find(|(_, f)| f.path == "OUTBOX" && f.role == Role::Other)
    {
        f.role = Role::Sent;
    }
    for role in [Role::Drafts, Role::Sent, Role::Archive, Role::Junk, Role::Trash, Role::All] {
        let of_role = folders.iter_mut().filter(|(_, f)| f.role == role);
        if let Some((_, f)) = of_role.min_by_key(|(top, f)| (f.no_select, !marked.contains(&f.raw), f.depth, top != "inbox", f.path.to_lowercase())) {
            f.chosen = true;
        }
    }
}

/// Une suite de numéros de messages pour une commande : « 3,5:9,12 ».
pub fn uid_set(uids: &[u32]) -> String {
    let mut sorted: Vec<u32> = uids.to_vec();
    sorted.sort_unstable();
    sorted.dedup();
    let mut out = String::new();
    let mut i = 0;
    while i < sorted.len() {
        let mut j = i;
        while j + 1 < sorted.len() && sorted[j + 1] == sorted[j] + 1 {
            j += 1;
        }
        if !out.is_empty() {
            out.push(',');
        }
        out.push_str(&if j > i { format!("{}:{}", sorted[i], sorted[j]) } else { sorted[i].to_string() });
        i = j + 1;
    }
    out
}

/// Un morceau d'une commande : du texte, ou des octets que le serveur doit accepter avant qu'on les envoie.
enum Part<'a> {
    Text(String),
    Bytes(&'a [u8]),
}

pub struct Imap {
    conn: Conn,
    /// Octets reçus et pas encore lus.
    buf: Vec<u8>,
    at: usize,
    tag: u32,
    /// Ce que le serveur sait faire (« MOVE », « UIDPLUS »…), en majuscules.
    pub caps: Vec<String>,
    /// Le compte rendu de la dernière commande acceptée (« A7 OK [APPENDUID 77 12] done »).
    last_ok: String,
    /// Jusqu'où la ligne en cours d'arrivée a déjà été regardée.
    scanned: usize,
    /// Octets reçus pour la commande en cours, et quand elle doit avoir fini.
    answered: usize,
    deadline: Instant,
    /// Le mot d'accueil est celui d'un serveur de Microsoft 365.
    microsoft: bool,
}

/// Un mot d'accueil de Microsoft 365 : « ... Microsoft Exchange IMAP4 service is ready. [nom du serveur en base64] ».
/// Un serveur Exchange d'entreprise dit la même chose, mais son nom n'est pas chez Microsoft.
fn greets_like_microsoft(greeting: &[u8]) -> bool {
    let text = String::from_utf8_lossy(greeting);
    let Some(inside) = text.rsplit_once('[').and_then(|(_, r)| r.split(']').next()).filter(|_| text.contains("Microsoft Exchange")) else { return false };
    String::from_utf8_lossy(&unbase64(inside)).replace('\0', "").to_ascii_lowercase().contains(".outlook.com")
}

impl Imap {
    /// Se connecte et lit le mot d'accueil du serveur. Rien n'est envoyé en clair si `security` n'est pas `Plain`.
    pub fn connect(server: &Endpoint) -> Result<Imap> {
        Imap::greeted(Conn::connect(server)?, server)
    }

    fn greeted(conn: Conn, server: &Endpoint) -> Result<Imap> {
        let mut imap = Imap::over(conn, 0);
        let greeting = imap.line()?;
        // « PREAUTH » (déjà identifié) ferait croire que tout va bien sans mot de passe ni chiffrement : refusé
        if !greeting.starts_with(b"* OK") {
            return Err(Error::Bad(String::from_utf8_lossy(&greeting).into_owned()));
        }
        let microsoft = greets_like_microsoft(&greeting);
        if server.security == Security::StartTls {
            imap.command("STARTTLS")?;
            // quelqu'un sur le chemin aurait glissé des réponses en clair pour qu'elles comptent une fois chiffré
            if imap.at < imap.buf.len() {
                return Err(Error::Bad("unexpected data before encryption".into()));
            }
            // rien de ce qui a été reçu en clair ne compte plus
            let Imap { conn, .. } = imap;
            imap = Imap::over(conn.secure(server)?, 1);
        }
        imap.microsoft = microsoft;
        imap.capabilities()?;
        Ok(imap)
    }

    fn over(conn: Conn, tag: u32) -> Imap {
        Imap {
            conn,
            buf: Vec::new(),
            at: 0,
            tag,
            caps: vec![],
            last_ok: String::new(),
            scanned: 0,
            answered: 0,
            deadline: Instant::now() + COMMAND_MAX,
            microsoft: false,
        }
    }

    /// L'empreinte du certificat du serveur.
    pub fn certificate(&self) -> String {
        self.conn.certificate()
    }

    /// Une commande commence : le compte de ce qu'elle reçoit repart de zéro.
    fn begin(&mut self) -> String {
        self.tag = self.tag.wrapping_add(1);
        self.answered = 0;
        self.deadline = Instant::now() + COMMAND_MAX;
        format!("A{}", self.tag)
    }

    fn capabilities(&mut self) -> Result<()> {
        let data = self.command("CAPABILITY")?;
        self.caps = data
            .iter()
            .filter(|r| r.first().and_then(Tok::atom) == Some("CAPABILITY"))
            .flat_map(|r| r[1..].iter().filter_map(Tok::atom).map(str::to_uppercase))
            .collect();
        Ok(())
    }

    pub fn can(&self, what: &str) -> bool {
        self.caps.iter().any(|c| c == what)
    }

    // ───────────────────────── lire ─────────────────────────

    fn fill(&mut self) -> io::Result<()> {
        // ce qui est déjà lu s'en va (d'un coup, pas à chaque fois)
        if self.at > 0 && (self.at == self.buf.len() || self.at > 1024 * 1024) {
            self.buf.drain(..self.at);
            self.scanned = self.scanned.saturating_sub(self.at);
            self.at = 0;
        }
        let mut chunk = [0u8; 16 * 1024];
        let n = self.conn.read(&mut chunk)?;
        if n == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the server closed the connection"));
        }
        self.answered += n;
        if self.answered > ANSWER_MAX {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "the server answered too much"));
        }
        if Instant::now() > self.deadline {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "the server took too long"));
        }
        self.buf.extend_from_slice(&chunk[..n]);
        Ok(())
    }

    /// Une ligne, sans son retour à la ligne.
    fn line(&mut self) -> io::Result<Vec<u8>> {
        loop {
            // seule la partie neuve se regarde : une ligne immense ne se relit pas à chaque paquet
            let from = self.scanned.max(self.at);
            if let Some(end) = self.buf[from..].iter().position(|&b| b == b'\n').map(|i| from + i) {
                let line = &self.buf[self.at..end];
                let line = line.strip_suffix(b"\r").unwrap_or(line).to_vec();
                self.at = end + 1;
                self.scanned = self.at;
                return Ok(line);
            }
            self.scanned = self.buf.len();
            if self.buf.len() - self.at > LINE_MAX {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "a line is too long"));
            }
            self.fill()?;
        }
    }

    fn exact(&mut self, n: usize) -> io::Result<Vec<u8>> {
        if n > MESSAGE_MAX {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "the message is too big"));
        }
        while self.buf.len() - self.at < n {
            self.fill()?;
        }
        let data = self.buf[self.at..self.at + n].to_vec();
        self.at += n;
        self.scanned = self.at;
        Ok(data)
    }

    /// Découpe une réponse (une ligne, et les octets annoncés qu'elle contient) en morceaux.
    fn tokens(&mut self, first: Vec<u8>) -> io::Result<Vec<Tok>> {
        let mut data = first;
        let mut i = 0;
        let mut stack: Vec<Vec<Tok>> = vec![vec![]];
        while i < data.len() {
            match data[i] {
                b' ' => i += 1,
                b'(' => {
                    if stack.len() <= DEPTH_MAX {
                        stack.push(vec![]);
                    }
                    i += 1;
                }
                b')' => {
                    // une parenthèse fermante de trop (texte libre) : on passe
                    if stack.len() > 1 {
                        let list = stack.pop().unwrap_or_default();
                        stack.last_mut().expect("the root list").push(Tok::List(list));
                    }
                    i += 1;
                }
                b'"' => {
                    let mut text = vec![];
                    i += 1;
                    while i < data.len() && data[i] != b'"' {
                        if data[i] == b'\\' && i + 1 < data.len() {
                            i += 1;
                        }
                        text.push(data[i]);
                        i += 1;
                    }
                    i += 1;
                    stack.last_mut().expect("the root list").push(Tok::Text(text));
                }
                b'{' if data[i..].ends_with(b"}") && data[i + 1..data.len() - 1].iter().all(|b| b.is_ascii_digit() || *b == b'+') => {
                    // « {n} » en fin de ligne : n octets suivent, puis la suite de la réponse
                    let digits: String = data[i + 1..data.len() - 1].iter().filter(|b| b.is_ascii_digit()).map(|&b| b as char).collect();
                    let n: usize = digits.parse().map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "bad literal"))?;
                    let bytes = self.exact(n)?;
                    stack.last_mut().expect("the root list").push(Tok::Text(bytes));
                    data = self.line()?;
                    i = 0;
                }
                _ => {
                    // un mot ; entre crochets, espaces et parenthèses en font partie : BODY[HEADER.FIELDS (FROM TO)]
                    let (start, mut depth) = (i, 0usize);
                    while i < data.len() {
                        match data[i] {
                            b'[' => depth += 1,
                            b']' => depth = depth.saturating_sub(1),
                            b' ' | b'(' | b')' if depth == 0 => break,
                            _ => {}
                        }
                        i += 1;
                    }
                    stack.last_mut().expect("the root list").push(Tok::Atom(String::from_utf8_lossy(&data[start..i]).into_owned()));
                }
            }
        }
        // des listes jamais fermées (texte libre) : leur contenu remonte
        while stack.len() > 1 {
            let list = stack.pop().unwrap_or_default();
            stack.last_mut().expect("the root list").extend(list);
        }
        Ok(stack.pop().unwrap_or_default())
    }

    // ───────────────────────── commander ─────────────────────────

    /// Envoie une commande et renvoie les réponses de données (« * ... ») reçues avant son compte rendu.
    fn command(&mut self, text: &str) -> Result<Vec<Vec<Tok>>> {
        self.send(&[Part::Text(text.to_string())])
    }

    fn send(&mut self, parts: &[Part]) -> Result<Vec<Vec<Tok>>> {
        let tag = self.begin();
        let mut data: Vec<Vec<Tok>> = vec![];
        let mut out = format!("{tag} ").into_bytes();
        for part in parts {
            match part {
                Part::Text(t) => out.extend_from_slice(t.as_bytes()),
                Part::Bytes(bytes) => {
                    // on annonce la longueur, le serveur dit « + » : alors seulement on envoie
                    out.extend_from_slice(format!("{{{}}}\r\n", bytes.len()).as_bytes());
                    self.conn.write_all(&out)?;
                    self.conn.flush()?;
                    out.clear();
                    loop {
                        let line = self.line()?;
                        if line.starts_with(b"+") {
                            break;
                        }
                        if let Some(done) = self.status(&tag, &line) {
                            self.last_ok = String::from_utf8_lossy(&line).into_owned();
                            return done.map(|_| data);
                        }
                        if line.starts_with(b"* ") {
                            data.push(self.tokens(line[2..].to_vec())?);
                        }
                    }
                    out.extend_from_slice(bytes);
                }
            }
        }
        out.extend_from_slice(b"\r\n");
        self.conn.write_all(&out)?;
        self.conn.flush()?;
        loop {
            let line = self.line()?;
            if let Some(done) = self.status(&tag, &line) {
                self.last_ok = String::from_utf8_lossy(&line).into_owned();
                return done.map(|_| data);
            }
            if line.starts_with(b"* ") {
                data.push(self.tokens(line[2..].to_vec())?);
            }
        }
    }

    /// Le compte rendu de la commande `tag`, si cette ligne l'est.
    fn status(&self, tag: &str, line: &[u8]) -> Option<Result<()>> {
        let rest = line.strip_prefix(tag.as_bytes())?.strip_prefix(b" ")?;
        let text = String::from_utf8_lossy(rest).into_owned();
        let (word, message) = text.split_once(' ').unwrap_or((text.as_str(), ""));
        Some(match word.to_ascii_uppercase().as_str() {
            "OK" => Ok(()),
            "NO" => Err(Error::No(message.to_string())),
            _ => Err(Error::Bad(text.clone())),
        })
    }

    /// Un nom de dossier ou un mot de passe dans une commande.
    fn arg<'a>(parts: &mut Vec<Part<'a>>, text: &'a str) {
        match quoted(text) {
            Some(q) => parts.push(Part::Text(q)),
            None => parts.push(Part::Bytes(text.as_bytes())),
        }
    }

    // ───────────────────────── ce que l'application demande ─────────────────────────

    /// S'identifie. Le mot de passe ne part jamais sur une connexion en clair, sauf vers un serveur d'essai.
    pub fn login(&mut self, user: &str, password: &str) -> Result<()> {
        // Microsoft 365 n'accepte plus de mot de passe : il n'en reçoit donc pas
        if self.microsoft {
            return Err(Error::Microsoft);
        }
        if !self.conn.may_carry_secrets() {
            return Err(Error::Bad("the connection is not encrypted".into()));
        }
        if self.can("LOGINDISABLED") && !self.can("AUTH=PLAIN") {
            return Err(Error::NoPasswords);
        }
        match self.try_login(user, password) {
            Err(Error::No(m)) if !passing(&m) => Err(Error::SignIn(m)),
            other => other,
        }?;
        // une fois identifié, le serveur en dit souvent plus sur ce qu'il sait faire
        self.capabilities()
    }

    fn try_login(&mut self, user: &str, password: &str) -> Result<()> {
        if self.can("AUTH=PLAIN") {
            let tag = self.begin();
            let mut sent = false;
            self.conn.write_all(format!("{tag} AUTHENTICATE PLAIN\r\n").as_bytes())?;
            self.conn.flush()?;
            loop {
                let line = self.line()?;
                if line.starts_with(b"+") {
                    // une seule fois ; à une seconde question, « * » abandonne
                    let reply = if sent { "*\r\n".to_string() } else { format!("{}\r\n", sasl_plain(user, password)) };
                    sent = true;
                    self.conn.write_all(reply.as_bytes())?;
                    self.conn.flush()?;
                } else if let Some(done) = self.status(&tag, &line) {
                    done?;
                    break;
                }
            }
        } else {
            let mut parts = vec![Part::Text("LOGIN ".into())];
            Imap::arg(&mut parts, user);
            parts.push(Part::Text(" ".into()));
            Imap::arg(&mut parts, password);
            self.send(&parts)?;
        }
        Ok(())
    }

    /// S'identifie par un jeton du fournisseur (XOAUTH2), comme l'exige Microsoft.
    pub fn login_token(&mut self, user: &str, token: &str) -> Result<()> {
        if !self.conn.may_carry_secrets() {
            return Err(Error::Bad("the connection is not encrypted".into()));
        }
        let sasl = crate::oauth::xoauth2(user, token);
        let tag = self.begin();
        // la réponse initiale tient sur la ligne de commande quand le serveur le permet (SASL-IR)
        let mut sent = self.can("SASL-IR");
        let first = if sent { format!("{tag} AUTHENTICATE XOAUTH2 {sasl}\r\n") } else { format!("{tag} AUTHENTICATE XOAUTH2\r\n") };
        self.conn.write_all(first.as_bytes())?;
        self.conn.flush()?;
        loop {
            let line = self.line()?;
            if line.starts_with(b"+") {
                // la suite attendue ; ou, une fois le jeton donné, l'explication d'un refus : une ligne vide la clôt
                let reply = if sent { "\r\n".to_string() } else { format!("{sasl}\r\n") };
                sent = true;
                self.conn.write_all(reply.as_bytes())?;
                self.conn.flush()?;
            } else if let Some(done) = self.status(&tag, &line) {
                done?;
                break;
            }
        }
        self.capabilities()
    }

    /// Tous les dossiers du compte, la boîte de réception d'abord, puis par rôle, puis par nom.
    pub fn folders(&mut self) -> Result<Vec<Folder>> {
        let data = self.command("LIST \"\" \"*\"")?;
        let mut marked = std::collections::HashSet::new();
        let mut folders: Vec<(String, Folder)> = data
            .iter()
            .filter(|r| r.first().and_then(Tok::atom).is_some_and(|a| a.eq_ignore_ascii_case("LIST")))
            .filter_map(|r| {
                let flags = match r.get(1)? {
                    Tok::List(l) => l.as_slice(),
                    _ => &[],
                };
                let delimiter = r.get(2).and_then(Tok::text).and_then(|d| d.chars().next());
                let raw = r.get(3)?.text()?;
                let full = decode_name(&raw);
                let parts: Vec<&str> = match delimiter {
                    Some(d) => full.split(d).collect(),
                    None => vec![full.as_str()],
                };
                let name = parts.last().copied().unwrap_or(full.as_str()).to_string();
                let has = |f: &str| flags.iter().any(|t| t.atom().is_some_and(|a| a.eq_ignore_ascii_case(f)));
                let (role, by_mark) = if parts.len() == 1 && full.eq_ignore_ascii_case("INBOX") { (Role::Inbox, false) } else { role_of(flags, &name) };
                if by_mark {
                    marked.insert(raw.clone());
                }
                let depth = parts.len() - 1;
                let no_select = has("\\Noselect") || has("\\NonExistent");
                Some((parts[0].to_lowercase(), Folder { raw, name, role, no_select, depth, path: full.clone(), chosen: false }))
            })
            .collect();
        choose(&mut folders, &marked);
        let rank = |f: &Folder| match f.role {
            Role::Inbox => 0,
            Role::Drafts => 1,
            Role::Sent => 2,
            Role::Archive => 3,
            Role::Junk => 4,
            Role::Trash => 5,
            Role::All => 6,
            Role::Other => 7,
        };
        // un sous-dossier se range avec son dossier de tête (dont il suit le rang), juste après lui
        let tops: std::collections::HashMap<String, u8> = folders.iter().filter(|(_, f)| f.depth == 0).map(|(top, f)| (top.clone(), rank(f))).collect();
        folders.sort_by_cached_key(|(top, f)| (tops.get(top).copied().unwrap_or(7), f.path.to_lowercase()));
        Ok(folders.into_iter().map(|(_, f)| f).collect())
    }

    /// Ouvre un dossier : les commandes suivantes portent sur lui.
    pub fn select(&mut self, folder: &str) -> Result<Mailbox> {
        let mut parts = vec![Part::Text("SELECT ".into())];
        Imap::arg(&mut parts, folder);
        let data = self.send(&parts)?;
        let mut mailbox = Mailbox::default();
        for r in &data {
            match (r.first().and_then(Tok::atom), r.get(1).and_then(Tok::atom)) {
                (Some(n), Some(what)) if what.eq_ignore_ascii_case("EXISTS") => mailbox.exists = n.parse().unwrap_or(0),
                (Some(ok), Some(code)) if ok.eq_ignore_ascii_case("OK") => {
                    let code = code.trim_matches(['[', ']']);
                    if let Some((key, value)) = code.split_once(' ') {
                        match key.to_ascii_uppercase().as_str() {
                            "UIDVALIDITY" => mailbox.uid_validity = value.parse().unwrap_or(0),
                            "UIDNEXT" => mailbox.uid_next = value.parse().unwrap_or(0),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(mailbox)
    }

    /// Les éléments (nom, valeur) de chaque réponse FETCH.
    fn fetched(data: &[Vec<Tok>]) -> impl Iterator<Item = &[Tok]> {
        data.iter().filter(|r| r.get(1).and_then(Tok::atom).is_some_and(|a| a.eq_ignore_ascii_case("FETCH"))).filter_map(|r| match r.get(2) {
            Some(Tok::List(items)) => Some(items.as_slice()),
            _ => None,
        })
    }

    fn item<'a>(items: &'a [Tok], name: &str) -> Option<&'a Tok> {
        items.chunks(2).find(|pair| pair[0].atom().is_some_and(|a| a.to_ascii_uppercase().starts_with(name))).and_then(|pair| pair.get(1))
    }

    /// Le numéro et les drapeaux des `limit` messages les plus récents du dossier ouvert, qui en compte `exists`.
    pub fn recent_flags(&mut self, exists: u32, limit: u32) -> Result<Vec<(u32, Flags)>> {
        let data = self.command(&format!("FETCH {}:* (UID FLAGS)", exists.saturating_sub(limit) + 1))?;
        let mut all: Vec<(u32, Flags)> = Imap::fetched(&data)
            .filter_map(|items| {
                let uid = Imap::item(items, "UID")?.number()?;
                let flags = match Imap::item(items, "FLAGS") {
                    Some(Tok::List(l)) => Flags::of(l),
                    _ => Flags::default(),
                };
                Some((uid, flags))
            })
            .collect();
        all.sort_unstable_by_key(|(uid, _)| *uid);
        all.dedup_by_key(|(uid, _)| *uid);
        Ok(all)
    }

    /// Ce qu'il faut pour afficher ces messages dans la liste : expéditeur, objet, date, taille, drapeaux.
    pub fn summaries(&mut self, uids: &[u32]) -> Result<Vec<Summary>> {
        if uids.is_empty() {
            return Ok(vec![]);
        }
        let fields = "DATE FROM TO CC SUBJECT MESSAGE-ID IN-REPLY-TO REFERENCES CONTENT-TYPE";
        let data = self.command(&format!("UID FETCH {} (UID FLAGS RFC822.SIZE INTERNALDATE BODY.PEEK[HEADER.FIELDS ({fields})])", uid_set(uids)))?;
        Ok(Imap::fetched(&data)
            .filter_map(|items| {
                let uid = Imap::item(items, "UID")?.number()?;
                let header = match Imap::item(items, "BODY[") {
                    Some(Tok::Text(bytes)) => bytes.as_slice(),
                    _ => &[],
                };
                let mut summary = message::summary(header);
                summary.uid = uid;
                summary.size = Imap::item(items, "RFC822.SIZE").and_then(Tok::number).unwrap_or(0);
                summary.flags = match Imap::item(items, "FLAGS") {
                    Some(Tok::List(l)) => Flags::of(l),
                    _ => Flags::default(),
                };
                // sans date dans l'en-tête : celle où le serveur a reçu le message
                if summary.date == 0 {
                    summary.date = Imap::item(items, "INTERNALDATE").and_then(Tok::text).and_then(|d| message::parse_internal_date(&d)).unwrap_or(0);
                }
                Some(summary)
            })
            .collect())
    }

    /// Le message entier, tel que le serveur le garde. Le lire ne le marque pas comme lu.
    pub fn body(&mut self, uid: u32) -> Result<Vec<u8>> {
        let data = self.command(&format!("UID FETCH {uid} (BODY.PEEK[])"))?;
        Imap::fetched(&data)
            .find_map(|items| match Imap::item(items, "BODY[") {
                Some(Tok::Text(bytes)) => Some(bytes.clone()),
                _ => None,
            })
            .ok_or(Error::Gone)
    }

    /// Pose ou retire un drapeau (« \Seen », « \Flagged ») sur des messages du dossier ouvert.
    pub fn set_flag(&mut self, uids: &[u32], flag: &str, on: bool) -> Result<()> {
        if uids.is_empty() {
            return Ok(());
        }
        self.command(&format!("UID STORE {} {}FLAGS.SILENT ({flag})", uid_set(uids), if on { '+' } else { '-' })).map(|_| ())
    }

    /// Déplace des messages du dossier ouvert vers un autre.
    pub fn move_to(&mut self, uids: &[u32], folder: &str) -> Result<()> {
        if uids.is_empty() {
            return Ok(());
        }
        let set = uid_set(uids);
        let mut parts = vec![Part::Text(format!("UID {} {set} ", if self.can("MOVE") { "MOVE" } else { "COPY" }))];
        Imap::arg(&mut parts, folder);
        self.send(&parts)?;
        if !self.can("MOVE") {
            // un serveur ancien : copier, marquer l'original supprimé, le retirer
            self.remove(uids)?;
        }
        Ok(())
    }

    /// Retire pour de bon des messages du dossier ouvert.
    pub fn remove(&mut self, uids: &[u32]) -> Result<()> {
        if uids.is_empty() {
            return Ok(());
        }
        let set = uid_set(uids);
        self.command(&format!("UID STORE {set} +FLAGS.SILENT (\\Deleted)"))?;
        // « UID EXPUNGE » ne retire que ceux-là
        if self.can("UIDPLUS") {
            return self.command(&format!("UID EXPUNGE {set}")).map(|_| ());
        }
        // sans lui, « EXPUNGE » retirerait aussi les messages qu'un autre programme a seulement marqués supprimés : leur
        // marque est ôtée le temps du ménage, puis remise. Une coupure au milieu laisse au pire un message sans sa marque
        // (il reste lisible, rien n'est perdu), jamais un message d'un autre retiré pour de bon.
        let others: Vec<u32> = self.search_uids("UID SEARCH DELETED")?.into_iter().filter(|u| !uids.contains(u)).collect();
        if !others.is_empty() {
            self.command(&format!("UID STORE {} -FLAGS.SILENT (\\Deleted)", uid_set(&others)))?;
        }
        self.command("EXPUNGE")?;
        if !others.is_empty() {
            self.command(&format!("UID STORE {} +FLAGS.SILENT (\\Deleted)", uid_set(&others)))?;
        }
        Ok(())
    }

    /// Les numéros que donne une recherche (« * SEARCH 4 2 »), triés.
    fn search_uids(&mut self, command: &str) -> Result<Vec<u32>> {
        let data = self.command(command)?;
        let mut uids: Vec<u32> = data
            .iter()
            .filter(|r| r.first().and_then(Tok::atom).is_some_and(|a| a.eq_ignore_ascii_case("SEARCH")))
            .flat_map(|r| r[1..].iter().filter_map(Tok::number))
            .collect();
        uids.sort_unstable();
        uids.dedup();
        Ok(uids)
    }

    /// Les messages du dossier ouvert dont l'en-tête « Message-ID » est celui-là (un brouillon que le serveur n'a pas
    /// numéroté en le déposant).
    pub fn find_message_id(&mut self, id: &str) -> Result<Vec<u32>> {
        let mut parts = vec![Part::Text("UID SEARCH HEADER MESSAGE-ID ".into())];
        let wanted = format!("<{id}>");
        Imap::arg(&mut parts, &wanted);
        let data = self.send(&parts)?;
        let mut uids: Vec<u32> = data
            .iter()
            .filter(|r| r.first().and_then(Tok::atom).is_some_and(|a| a.eq_ignore_ascii_case("SEARCH")))
            .flat_map(|r| r[1..].iter().filter_map(Tok::number))
            .collect();
        uids.sort_unstable();
        uids.dedup();
        Ok(uids)
    }

    /// Dépose un message dans un dossier (la copie d'un message envoyé, par exemple), déjà lu.
    pub fn append(&mut self, folder: &str, message: &[u8]) -> Result<()> {
        let mut parts = vec![Part::Text("APPEND ".into())];
        Imap::arg(&mut parts, folder);
        parts.push(Part::Text(" (\\Seen) ".into()));
        parts.push(Part::Bytes(message));
        self.send(&parts).map(|_| ())
    }

    /// Dépose un brouillon dans un dossier. Renvoie son numéro, si le serveur le dit (UIDPLUS).
    pub fn append_draft(&mut self, folder: &str, message: &[u8]) -> Result<Option<u32>> {
        let mut parts = vec![Part::Text("APPEND ".into())];
        Imap::arg(&mut parts, folder);
        parts.push(Part::Text(" (\\Draft \\Seen) ".into()));
        parts.push(Part::Bytes(message));
        self.send(&parts)?;
        // « OK [APPENDUID 77 12] » : 12 est le numéro du brouillon
        let upper = self.last_ok.to_ascii_uppercase();
        Ok(upper.find("[APPENDUID ").and_then(|i| upper[i + 11..].split([' ', ']']).nth(1)?.parse().ok()))
    }

    /// Les messages du dossier ouvert dont le texte (en-têtes compris) contient chacun de ces mots.
    pub fn search_text(&mut self, words: &[String]) -> Result<Vec<u32>> {
        if words.is_empty() {
            return Ok(vec![]);
        }
        let run = |imap: &mut Imap, charset: bool| -> Result<Vec<Vec<Tok>>> {
            let mut parts = vec![Part::Text(if charset { "UID SEARCH CHARSET UTF-8".into() } else { "UID SEARCH".into() })];
            for w in words {
                parts.push(Part::Text(" TEXT ".into()));
                Imap::arg(&mut parts, w);
            }
            imap.send(&parts)
        };
        // un serveur qui ne connaît pas « CHARSET UTF-8 » le dit ; des mots sans accent se cherchent alors sans lui
        let data = match run(self, true) {
            Err(Error::No(_) | Error::Bad(_)) if words.iter().all(|w| w.is_ascii()) => run(self, false)?,
            other => other?,
        };
        let mut uids: Vec<u32> = data
            .iter()
            .filter(|r| r.first().and_then(Tok::atom).is_some_and(|a| a.eq_ignore_ascii_case("SEARCH")))
            .flat_map(|r| r[1..].iter().filter_map(Tok::number))
            .collect();
        uids.sort_unstable();
        uids.dedup();
        Ok(uids)
    }

    /// Attend que le dossier ouvert change (IDLE) : un message arrive, part, change de marque. `changed` est appelé
    /// à chaque fois ; l'attente dure tant que `stop` ne dit pas d'arrêter (regardé toutes les deux secondes) et se
    /// renouvelle toutes les 25 minutes, comme le demande la norme. Ne revient qu'à l'arrêt ou sur une panne.
    pub fn idle(&mut self, stop: &dyn Fn() -> bool, changed: &mut dyn FnMut()) -> Result<()> {
        const TICK: Duration = Duration::from_secs(2);
        const RENEW: Duration = Duration::from_secs(25 * 60);
        self.conn.set_read_timeout(Some(TICK))?;
        let result = (|| -> Result<()> {
            loop {
                let tag = self.begin();
                // l'attente dure exprès ; seule la réponse au renouvellement est pressée
                self.deadline = Instant::now() + RENEW + COMMAND_MAX;
                self.conn.write_all(format!("{tag} IDLE\r\n").as_bytes())?;
                self.conn.flush()?;
                let started = Instant::now();
                let mut done_sent = false;
                loop {
                    let line = match self.line() {
                        Ok(line) => line,
                        // rien de neuf pendant deux secondes : faut-il s'arrêter, ou renouveler l'attente ?
                        Err(e) if matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) => {
                            if Instant::now() > self.deadline {
                                return Err(e.into());
                            }
                            if !done_sent && (stop() || started.elapsed() >= RENEW) {
                                self.conn.write_all(b"DONE\r\n")?;
                                self.conn.flush()?;
                                done_sent = true;
                                self.deadline = Instant::now() + Duration::from_secs(20);
                            }
                            continue;
                        }
                        Err(e) => return Err(e.into()),
                    };
                    if let Some(done) = self.status(&tag, &line) {
                        done?;
                        break;
                    }
                    if line.starts_with(b"+") {
                        continue;
                    }
                    let upper = String::from_utf8_lossy(&line).to_ascii_uppercase();
                    if upper.starts_with("* ") && (upper.ends_with(" EXISTS") || upper.ends_with(" EXPUNGE") || upper.contains(" FETCH ")) {
                        changed();
                    }
                }
                if stop() {
                    return Ok(());
                }
            }
        })();
        self.conn.be_patient();
        result
    }

    /// Rien à demander : garde la connexion en vie, et dit si elle l'est encore.
    pub fn noop(&mut self) -> Result<()> {
        self.command("NOOP").map(|_| ())
    }

    pub fn logout(mut self) {
        let _ = self.conn.set_read_timeout(Some(Duration::from_secs(3)));
        let _ = self.command("LOGOUT");
    }
}

/// Un refus qui peut passer tout seul (serveur occupé, trop de connexions), et qui ne dit rien du mot de passe.
fn passing(message: &str) -> bool {
    let m = message.to_ascii_uppercase();
    ["[UNAVAILABLE]", "[INUSE]", "[LIMIT]", "[SERVERBUG]", "TOO MANY SIMULTANEOUS", "TRY AGAIN LATER"].iter().any(|k| m.contains(k))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
    };

    /// Un serveur de théâtre : pour chaque commande reçue (qui doit contenir le texte attendu), il récite sa réplique.
    /// « {tag} » y est remplacé par l'étiquette de la commande. Renvoie le port où il écoute.
    pub(crate) fn stage(greeting: &'static str, script: Vec<(&'static str, String)>) -> u16 {
        stages(greeting, vec![script])
    }

    /// The same for several connections, one after the other; the server hangs up at the end of each script.
    pub(crate) fn stages(greeting: &'static str, scripts: Vec<Vec<(&'static str, String)>>) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for script in scripts {
                let (stream, _) = listener.accept().unwrap();
                recite(stream, greeting, script);
            }
        });
        port
    }

    fn recite(stream: std::net::TcpStream, greeting: &str, script: Vec<(&'static str, String)>) {
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut writer = stream;
        writer.write_all(greeting.as_bytes()).unwrap();
        for (expected, reply) in script {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap() == 0 {
                return;
            }
            assert!(line.contains(expected), "expected {expected:?}, got {line:?}");
            let tag = line.split(' ').next().unwrap_or("").to_string();
            // des octets annoncés : on dit « + », on les lit, puis la suite de la ligne (qui peut en annoncer d'autres)
            let mut tail = line.clone();
            while let Some(n) = tail.trim_end().strip_suffix('}').and_then(|l| l.rsplit_once('{')).and_then(|(_, n)| n.parse::<usize>().ok()) {
                writer.write_all(b"+ go ahead\r\n").unwrap();
                let mut bytes = vec![0u8; n];
                reader.read_exact(&mut bytes).unwrap();
                tail.clear();
                reader.read_line(&mut tail).unwrap();
            }
            writer.write_all(reply.replace("{tag}", &tag).as_bytes()).unwrap();
        }
    }

    #[test]
    fn names_and_sets() {
        assert_eq!(decode_name("INBOX"), "INBOX");
        assert_eq!(decode_name("&AMk-l&AOk-ments envoy&AOk-s"), "Éléments envoyés");
        assert_eq!(decode_name("Tom &- Jerry"), "Tom & Jerry");
        assert_eq!(decode_name("&ZeVnLIqe-"), "日本語");
        assert_eq!(decode_name("broken &AMk"), "broken &AMk");
        assert_eq!(uid_set(&[5, 3, 4, 9, 12, 11, 3]), "3:5,9,11:12");
        assert_eq!(uid_set(&[7]), "7");
        assert_eq!(quoted("Sent Items").as_deref(), Some("\"Sent Items\""));
        assert_eq!(quoted("a\"b\\c").as_deref(), Some("\"a\\\"b\\\\c\""));
        assert_eq!(quoted("Envoyés"), None);
        assert_eq!(quoted("a\r\nb"), None);
    }

    /// What a server lists (its marks, its path), and the folder each role leads to.
    #[test]
    fn each_role_leads_to_one_folder() {
        let of = |list: &[(&str, &str)]| {
            let lines: String = list.iter().map(|(marks, path)| format!("* LIST ({marks}) \"/\" {{{}}}\r\n{path}\r\n", path.len())).collect();
            let caps = || ("CAPABILITY", "* CAPABILITY IMAP4rev1\r\n{tag} OK\r\n".to_string());
            let port = stage("* OK hi\r\n", vec![caps(), ("LOGIN", "{tag} OK\r\n".into()), caps(), ("LIST", lines + "{tag} OK\r\n")]);
            let mut imap = Imap::connect(&Endpoint::new("127.0.0.1", port, Security::Plain)).unwrap();
            imap.login("sam", "pw").unwrap();
            let folders = imap.folders().unwrap();
            assert_eq!(folders[0].role, Role::Inbox);
            move |role| folder_of(&folders, role).map(|f| f.path.clone()).unwrap_or_default()
        };
        // the mark of the server comes before a name, wherever they are
        let f = of(&[
            ("", "INBOX"),
            ("", "Deleted Items"),
            ("\\Trash", "Trash"),
            ("", "Sent"),
            ("\\Sent", "Sent Messages"),
            ("", "Drafts"),
            ("\\Drafts", "INBOX/Unfinished"),
        ]);
        assert_eq!((f(Role::Trash).as_str(), f(Role::Sent).as_str(), f(Role::Drafts).as_str()), ("Trash", "Sent Messages", "INBOX/Unfinished"));
        // no mark: the name, the one nearest to the top; and one that can be opened
        let f = of(&[("", "INBOX"), ("", "Deleted Items"), ("", "Clients/Drafts"), ("", "Drafts"), ("\\Noselect", "Archive"), ("", "Archive/Archives")]);
        assert_eq!((f(Role::Trash).as_str(), f(Role::Drafts).as_str(), f(Role::Archive).as_str()), ("Deleted Items", "Drafts", "Archive/Archives"));
        let f = of(&[("", "Clients/Trash"), ("", "INBOX"), ("", "INBOX/Trash"), ("", "INBOX/Gesendet")]);
        assert_eq!((f(Role::Trash).as_str(), f(Role::Sent).as_str(), f(Role::Drafts).as_str()), ("INBOX/Trash", "INBOX/Gesendet", ""));
        // Gmail: a label called Archive is not where archiving puts things
        let f =
            of(&[("", "INBOX"), ("", "Archive"), ("", "Work/Archive"), ("\\Noselect", "[Gmail]"), ("\\All", "[Gmail]/All Mail"), ("\\Trash", "[Gmail]/Bin")]);
        assert_eq!((f(Role::Archive).as_str(), f(Role::All).as_str(), f(Role::Trash).as_str()), ("", "[Gmail]/All Mail", "[Gmail]/Bin"));
        // elsewhere it is, even beside a folder of everything
        let f = of(&[("", "INBOX"), ("", "Archive"), ("\\All", "Everything")]);
        assert_eq!((f(Role::Archive).as_str(), f(Role::All).as_str()), ("Archive", "Everything"));
        // Orange, and an Outbox where messages wait
        assert_eq!(of(&[("", "INBOX"), ("", "OUTBOX"), ("", "DRAFT")])(Role::Sent), "OUTBOX");
        assert_eq!(of(&[("", "INBOX"), ("", "Outbox"), ("", "Skickat")])(Role::Sent), "");
        assert_eq!(of(&[("", "INBOX"), ("", "OUTBOX"), ("", "Sent Items")])(Role::Sent), "Sent Items");
        for (name, role) in [
            ("Gesendete Elemente", Role::Sent),
            ("ENVIADOS", Role::Sent),
            ("Wysłane", Role::Sent),
            ("Gönderilmiş Öğeler", Role::Sent),
            ("送信済み", Role::Sent),
            ("Entwürfe", Role::Drafts),
            ("Papierkorb", Role::Trash),
            ("Çöp Kutusu", Role::Trash),
            ("Outbox", Role::Other),
        ] {
            assert_eq!(role_of(&[], name), (role, false), "{name}");
        }
    }

    /// Without UIDPLUS, removing a message never removes for good the ones another program only marked deleted; a draft
    /// the server did not number is found again by its Message-ID.
    #[test]
    fn others_deleted_messages_stay_without_uidplus() {
        let ok = || "{tag} OK\r\n".to_string();
        let port = stage(
            "* OK ready\r\n",
            vec![
                ("CAPABILITY", "* CAPABILITY IMAP4rev1\r\n{tag} OK\r\n".into()),
                ("LOGIN", ok()),
                ("CAPABILITY", "* CAPABILITY IMAP4rev1\r\n{tag} OK\r\n".into()),
                ("SELECT \"INBOX\"", "* 3 EXISTS\r\n{tag} OK\r\n".into()),
                ("UID STORE 8 +FLAGS.SILENT (\\Deleted)", ok()),
                ("UID SEARCH DELETED", "* SEARCH 5 8\r\n{tag} OK\r\n".into()),
                ("UID STORE 5 -FLAGS.SILENT (\\Deleted)", ok()),
                ("EXPUNGE", "* 3 EXPUNGE\r\n{tag} OK\r\n".into()),
                ("UID STORE 5 +FLAGS.SILENT (\\Deleted)", ok()),
                ("UID SEARCH HEADER MESSAGE-ID \"<m9@example.com>\"", "* SEARCH 12\r\n{tag} OK\r\n".into()),
            ],
        );
        let mut imap = Imap::connect(&Endpoint::new("127.0.0.1", port, Security::Plain)).unwrap();
        imap.login("sam", "pw").unwrap();
        imap.select("INBOX").unwrap();
        imap.remove(&[8]).unwrap();
        assert_eq!(imap.find_message_id("m9@example.com").unwrap(), [12]);
    }

    #[test]
    fn drafts_search_and_waiting_for_news() {
        let port = stage(
            "* OK ready\r\n",
            vec![
                ("CAPABILITY", "* CAPABILITY IMAP4rev1 UIDPLUS IDLE\r\n{tag} OK\r\n".into()),
                ("LOGIN", "{tag} OK\r\n".into()),
                ("CAPABILITY", "* CAPABILITY IMAP4rev1 UIDPLUS IDLE\r\n{tag} OK\r\n".into()),
                ("APPEND \"Drafts\" (\\Draft \\Seen) {10}", "{tag} OK [APPENDUID 77 12] appended\r\n".into()),
                ("SELECT \"INBOX\"", "* 3 EXISTS\r\n{tag} OK\r\n".into()),
                ("UID SEARCH CHARSET UTF-8 TEXT \"lien\" TEXT {8}", "* SEARCH 4 2\r\n{tag} OK\r\n".into()),
                ("UID SEARCH CHARSET UTF-8 TEXT \"plan\"", "{tag} NO [BADCHARSET (US-ASCII)] no\r\n".into()),
                ("UID SEARCH TEXT \"plan\"", "* SEARCH\r\n{tag} OK\r\n".into()),
                // l'attente : une nouvelle tout de suite, puis le serveur clôt l'attente quand on dit DONE
                ("IDLE", "+ idling\r\n* 4 EXISTS\r\n".into()),
                // « DONE » n'a pas d'étiquette : la réponse porte celle de « IDLE »
                ("DONE", "A9 OK idle done\r\n".into()),
            ],
        );
        let mut imap = Imap::connect(&Endpoint::new("127.0.0.1", port, Security::Plain)).unwrap();
        imap.login("sam", "pw").unwrap();
        assert_eq!(imap.append_draft("Drafts", b"Subject: x").unwrap(), Some(12));
        imap.select("INBOX").unwrap();
        assert_eq!(imap.search_text(&["lien".into(), "réunion".into()]).unwrap(), [2, 4]);
        assert!(imap.search_text(&["plan".into()]).unwrap().is_empty());
        let news = std::cell::Cell::new(0);
        imap.idle(&|| news.get() > 0, &mut || news.set(news.get() + 1)).unwrap();
        assert_eq!(news.get(), 1);
    }

    #[test]
    fn a_whole_session() {
        let header = "Subject: =?utf-8?q?R=C3=A9union_demain?=\r\nFrom: \"Ann Example\" <ann@example.com>\r\nTo: sam@example.com\r\nDate: Tue, 10 Nov 2026 12:00:00 +0000\r\nMessage-ID: <m1@example.com>\r\nContent-Type: multipart/mixed; boundary=x\r\n\r\n";
        let body = "Subject: Hi\r\nFrom: ann@example.com\r\n\r\nHello (again)\r\n";
        let port = stage(
            "* OK [CAPABILITY IMAP4rev1] ready (really)\r\n",
            vec![
                ("CAPABILITY", "* CAPABILITY IMAP4rev1 AUTH=PLAIN MOVE UIDPLUS\r\n{tag} OK done\r\n".into()),
                ("AUTHENTICATE PLAIN", "+ \r\n".into()),
                // « \0sam\0p"ss é » en base64
                ("AHNhbQBwInNzIMOp", "A2 OK logged in\r\n".into()),
                ("CAPABILITY", "* CAPABILITY IMAP4rev1 MOVE UIDPLUS\r\n{tag} OK done\r\n".into()),
                (
                    "LIST",
                    "* LIST (\\HasNoChildren) \"/\" INBOX\r\n* LIST (\\HasNoChildren \\Sent) \"/\" \"&AMk-l&AOk-ments envoy&AOk-s\"\r\n* LIST (\\Noselect \\HasChildren) \"/\" Work\r\n* LIST (\\HasNoChildren) \"/\" {12}\r\nWork/Plume 1\r\n* LIST (\\HasNoChildren) \"/\" Trash\r\n{tag} OK done\r\n".into(),
                ),
                ("SELECT \"INBOX\"", "* 2 EXISTS\r\n* OK [UIDVALIDITY 77] ok\r\n* OK [UIDNEXT 9] next\r\n* FLAGS (\\Seen)\r\n{tag} OK [READ-WRITE] done\r\n".into()),
                ("FETCH 1:* (UID FLAGS)", "* 1 FETCH (UID 4 FLAGS (\\Seen \\Answered))\r\n* 2 FETCH (FLAGS (\\Flagged) UID 8)\r\n{tag} OK done\r\n".into()),
                (
                    "UID FETCH 4,8 (UID FLAGS RFC822.SIZE INTERNALDATE BODY.PEEK[HEADER.FIELDS",
                    format!("* 1 FETCH (UID 4 FLAGS (\\Seen) RFC822.SIZE 1234 INTERNALDATE \"10-Nov-2026 12:00:05 +0000\" BODY[HEADER.FIELDS (DATE FROM TO)] {{{}}}\r\n{header})\r\n* 2 FETCH (UID 8 FLAGS () RFC822.SIZE 99 INTERNALDATE \"09-Nov-2026 08:30:00 -0500\" BODY[HEADER.FIELDS (DATE FROM TO)] {{2}}\r\n\r\n)\r\n{{tag}} OK done\r\n", header.len()),
                ),
                ("UID FETCH 4 (BODY.PEEK[])", format!("* 1 FETCH (UID 4 BODY[] {{{}}}\r\n{body})\r\n{{tag}} OK done\r\n", body.len())),
                ("UID STORE 4 +FLAGS.SILENT (\\Seen)", "{tag} OK done\r\n".into()),
                ("UID MOVE 4,8 \"Trash\"", "{tag} OK done\r\n".into()),
                ("UID STORE 8 +FLAGS.SILENT (\\Deleted)", "{tag} OK done\r\n".into()),
                ("UID EXPUNGE 8", "{tag} OK done\r\n".into()),
                ("APPEND {19}", "{tag} OK appended\r\n".into()),
                ("SELECT \"Nope\"", "{tag} NO [NONEXISTENT] Unknown Mailbox: Nope\r\n".into()),
            ],
        );
        let mut imap = Imap::connect(&Endpoint::new("127.0.0.1", port, Security::Plain)).unwrap();
        imap.login("sam", "p\"ss é").unwrap();
        assert!(imap.can("MOVE") && imap.can("UIDPLUS") && !imap.can("AUTH=PLAIN"));
        let folders = imap.folders().unwrap();
        let seen: Vec<(&str, Role, bool, usize)> = folders.iter().map(|f| (f.name.as_str(), f.role, f.no_select, f.depth)).collect();
        assert_eq!(
            seen,
            [
                ("INBOX", Role::Inbox, false, 0),
                ("Éléments envoyés", Role::Sent, false, 0),
                ("Trash", Role::Trash, false, 0),
                ("Work", Role::Other, true, 0),
                ("Plume 1", Role::Other, false, 1)
            ]
        );
        assert_eq!(folders[1].raw, "&AMk-l&AOk-ments envoy&AOk-s");
        assert_eq!(imap.select("INBOX").unwrap(), Mailbox { exists: 2, uid_validity: 77, uid_next: 9 });
        let flags = imap.recent_flags(2, 500).unwrap();
        assert_eq!(flags.iter().map(|f| f.0).collect::<Vec<_>>(), [4, 8]);
        assert!(flags[0].1.seen && flags[0].1.answered && flags[1].1.flagged && !flags[1].1.seen);
        let list = imap.summaries(&[4, 8]).unwrap();
        assert_eq!(
            (list[0].uid, list[0].subject.as_str(), list[0].from_name.as_str(), list[0].from.as_str(), list[0].size),
            (4, "Réunion demain", "Ann Example", "ann@example.com", 1234)
        );
        assert!(list[0].flags.seen && list[0].attachments && list[0].date == 1_794_312_000);
        // pas d'en-tête : la date est celle où le serveur a reçu le message (08:30 à −5 h : 13:30 UTC)
        assert_eq!((list[1].uid, list[1].subject.as_str(), list[1].date), (8, "", 1_794_231_000));
        assert_eq!(imap.body(4).unwrap(), body.as_bytes());
        imap.set_flag(&[4], "\\Seen", true).unwrap();
        imap.move_to(&[8, 4], "Trash").unwrap();
        imap.remove(&[8]).unwrap();
        imap.append("Éléments envoyés", b"Subject: x\r\n\r\ny\r\n").unwrap();
        match imap.select("Nope") {
            Err(Error::No(m)) => assert!(m.contains("Unknown Mailbox")),
            other => panic!("{other:?}"),
        }
    }
}

/// Des serveurs hostiles : réponses abîmées, immenses, emboîtées, tentatives d'éteindre le chiffrement.
#[cfg(test)]
mod hostile {
    use super::*;
    use crate::fuzz;
    use std::net::TcpListener;

    /// Un serveur qui envoie tout ceci d'un coup à chaque connexion, lit ce qu'on lui dit, puis ferme. Renvoie son port
    /// et de quoi relire ce qu'il a entendu.
    fn shouts(data: Vec<u8>) -> (u16, std::sync::mpsc::Receiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let Ok((mut stream, _)) = listener.accept() else { return };
            let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
            let _ = stream.write_all(&data);
            let _ = stream.shutdown(std::net::Shutdown::Write);
            let mut heard = Vec::new();
            let _ = stream.read_to_end(&mut heard);
            let _ = tx.send(String::from_utf8_lossy(&heard).into_owned());
        });
        (port, rx)
    }

    fn plain(port: u16) -> Result<Imap> {
        Imap::connect(&Endpoint::new("127.0.0.1", port, Security::Plain))
    }

    /// Une séance entière, avec un serveur qui répond ce qu'il veut.
    fn session(said: Vec<u8>) -> Result<()> {
        let mut imap = Imap::greeted(Conn::Said(io::Cursor::new(said)), &Endpoint::new("x", 1, Security::Plain))?;
        let _ = imap.login("sam", "pw");
        let _ = imap.folders();
        let _ = imap.select("INBOX");
        let _ = imap.recent_flags(2, 500);
        let _ = imap.summaries(&[4, 8]);
        let _ = imap.body(4);
        let _ = imap.search_text(&["x".into()]);
        let _ = imap.append_draft("Drafts", b"x");
        Ok(())
    }

    const SEED: &str = "* OK ready\r\n* CAPABILITY IMAP4rev1 MOVE\r\nA1 OK\r\nA2 OK\r\n* CAPABILITY IMAP4rev1\r\nA3 OK\r\n* LIST (\\HasNoChildren) \"/\" INBOX\r\n* LIST (\\Sent) \"/\" {4}\r\nSent\r\n* LIST () NIL \"&AMk-t&AOk-\"\r\nA4 OK\r\n* 2 EXISTS\r\n* OK [UIDVALIDITY 7] x\r\nA5 OK\r\n* 1 FETCH (UID 4 FLAGS (\\Seen))\r\nA6 OK\r\n* 1 FETCH (UID 4 FLAGS () RFC822.SIZE 12 INTERNALDATE \"10-Nov-2026 12:00:05 +0000\" BODY[HEADER.FIELDS (DATE FROM)] {12}\r\nSubject: x\r\n)\r\nA7 OK\r\n* 1 FETCH (UID 4 BODY[] {5}\r\nHello)\r\nA8 OK\r\n* SEARCH 4 8\r\nA9 OK\r\n+ go\r\nA10 OK [APPENDUID 7 12] x\r\n";

    #[test]
    fn random_and_mangled_answers() {
        let n = fuzz::run(3.0, |rng| {
            let data = if rng.below(5) == 0 {
                let size = rng.below(400);
                rng.bytes(size)
            } else {
                rng.mangle(SEED.as_bytes())
            };
            let _ = session(data);
        });
        assert!(n > 20, "{n}");
        // la même séance, intacte, se lit bien
        assert!(session(SEED.as_bytes().to_vec()).is_ok());
    }

    #[test]
    fn names_never_break() {
        fuzz::run(0.5, |rng| {
            let raw = String::from_utf8_lossy(&rng.mangle("Work/&AMk-t&AOk-/&ZeVnLIqe-".as_bytes())).into_owned();
            let _ = decode_name(&raw);
            let _ = message::parse_internal_date(&String::from_utf8_lossy(&rng.mangle(b"10-Nov-2026 12:00:05 +0000")));
        });
    }

    #[test]
    fn huge_and_nested_answers() {
        let start = Instant::now();
        let with = |answer: Vec<u8>| {
            let mut data = b"* OK ready\r\n* CAPABILITY IMAP4rev1\r\nA1 OK\r\n".to_vec();
            data.extend(answer);
            let (port, _rx) = shouts(data);
            plain(port).and_then(|mut imap| imap.folders())
        };
        // des millions de parenthèses : ni pile épuisée, ni mémoire dévorée
        let deep = [b"* LIST ".to_vec(), b"(".repeat(3_000_000), b")".repeat(3_000_000), b"\r\nA2 OK\r\n".to_vec()].concat();
        assert!(with(deep).is_ok());
        let open = [b"* LIST ".to_vec(), b"(".repeat(3_000_000), b"\r\nA2 OK\r\n".to_vec()].concat();
        assert!(with(open).is_ok());
        // un littéral plus gros que tout message, ou dont la taille déborde
        for n in ["99999999999", "99999999999999999999999999", "18446744073709551615"] {
            assert!(with(format!("* LIST () \"/\" {{{n}}}\r\nx").into_bytes()).is_err());
        }
        // une ligne sans fin
        assert!(with([b"* LIST ".to_vec(), b"x".repeat(LINE_MAX + 100_000)].concat()).is_err());
        // une ligne longue mais permise, arrivée par petits paquets, se lit sans y passer la journée
        assert!(with([b"* SEARCH".to_vec(), b" 1234567".repeat(1_000_000), b"\r\nA2 OK\r\n".to_vec()].concat()).is_ok());
        assert!(start.elapsed() < Duration::from_secs(60), "{:?}", start.elapsed());
    }

    #[test]
    fn encryption_cannot_be_turned_off() {
        let start_tls = |port| Imap::connect(&Endpoint::new("localhost", port, Security::StartTls));
        // le serveur (ou quelqu'un devant lui) ne propose pas de chiffrer : rien ne lui est confié
        let (port, rx) = shouts(b"* OK ready\r\nA1 NO not here\r\n* CAPABILITY IMAP4rev1\r\nA2 OK\r\nA3 OK\r\n".to_vec());
        assert!(matches!(start_tls(port), Err(Error::No(_))));
        assert_eq!(rx.recv().unwrap().trim(), "A1 STARTTLS");
        // des réponses glissées en clair avant le chiffrement : refusé
        let (port, rx) = shouts(b"* OK ready\r\nA1 OK go\r\n* CAPABILITY IMAP4rev1\r\nA2 OK\r\n".to_vec());
        assert!(matches!(start_tls(port), Err(Error::Bad(_))));
        assert_eq!(rx.recv().unwrap().trim(), "A1 STARTTLS");
        // « déjà identifié » : refusé, dans les deux façons de se connecter
        for security in [Security::StartTls, Security::Plain] {
            let (port, rx) = shouts(b"* PREAUTH hello\r\nA1 OK\r\n".to_vec());
            assert!(matches!(Imap::connect(&Endpoint::new("127.0.0.1", port, security)), Err(Error::Bad(_))));
            assert_eq!(rx.recv().unwrap(), "");
        }
    }

    #[test]
    fn passwords_are_not_given_where_they_are_not_wanted() {
        // Microsoft 365, reconnu à son mot d'accueil (le nom de son serveur y est en base64)
        let name = crate::net::base64(b"YT4PR01CA0012.CANPRD01.PROD.OUTLOOK.COM");
        let hello = format!("* OK The Microsoft Exchange IMAP4 service is ready. [{name}]\r\n* CAPABILITY IMAP4 AUTH=PLAIN\r\nA1 OK\r\n+ \r\n");
        let (port, rx) = shouts(hello.clone().into_bytes());
        assert!(matches!(plain(port).unwrap().login("sam", "s3cret"), Err(Error::Microsoft)));
        assert!(!rx.recv().unwrap().contains("AUTHENTICATE"));
        assert!(greets_like_microsoft(hello.as_bytes()));
        // un serveur Exchange d'entreprise garde ses mots de passe
        let own = format!("* OK The Microsoft Exchange IMAP4 service is ready. [{}]", crate::net::base64(b"mail.contoso.example"));
        assert!(!greets_like_microsoft(own.as_bytes()) && !greets_like_microsoft(b"* OK [x] ready"));
        // un serveur qui n'en veut pas
        let (port, rx) = shouts(b"* OK ready\r\n* CAPABILITY IMAP4rev1 LOGINDISABLED AUTH=XOAUTH2\r\nA1 OK\r\n".to_vec());
        assert!(matches!(plain(port).unwrap().login("sam", "s3cret"), Err(Error::NoPasswords)));
        assert!(!rx.recv().unwrap().contains("s3cret"));
        // refusé pour de bon, ou seulement occupé
        for (answer, refused) in [("NO [AUTHENTICATIONFAILED] Invalid credentials", true), ("NO [UNAVAILABLE] Try again later", false)] {
            let (port, _rx) = shouts(format!("* OK ready\r\n* CAPABILITY IMAP4rev1\r\nA1 OK\r\nA2 {answer}\r\n").into_bytes());
            assert_eq!(matches!(plain(port).unwrap().login("sam", "x"), Err(Error::SignIn(_))), refused, "{answer}");
        }
    }
}
