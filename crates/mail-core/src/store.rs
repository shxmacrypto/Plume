//! Ce que Plume Mail garde sur ce PC : les comptes, leurs dossiers, la liste des messages et les messages déjà
//! lus (pour les relire hors connexion). Les mots de passe n'y sont pas : ils vont dans le Gestionnaire
//! d'identification de Windows, chiffrés par Windows pour cet utilisateur.

use crate::{
    imap::{Flags, Folder, Role},
    message::Summary,
    net::{Endpoint, Security},
    providers::{self, Kind},
};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    /// Un nom court et stable (« a1 ») : celui de son dossier sur le disque.
    pub id: String,
    /// Le nom de l'expéditeur, tel que les destinataires le voient.
    pub name: String,
    pub email: String,
    /// Le nom pour s'identifier (souvent l'adresse elle-même).
    pub user: String,
    pub imap_host: String,
    pub imap_port: u16,
    pub imap_security: Security,
    pub smtp_host: String,
    pub smtp_port: u16,
    pub smtp_security: Security,
    /// Ajoutée sous les messages que l'on écrit (vide : aucune).
    pub signature: String,
    /// Comment s'identifier : par mot de passe, ou par la page du fournisseur (son jeton est gardé à la place).
    pub sign_in: SignIn,
    /// Les certificats retenus des serveurs qui tournent sur ce PC (Proton Mail Bridge) ; vides pour les autres.
    pub imap_pin: String,
    pub smtp_pin: String,
}

/// Comment un compte s'identifie auprès de ses serveurs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SignIn {
    #[default]
    Password,
    /// Par la page de Microsoft (Outlook.com, Hotmail, Microsoft 365) : un jeton OAuth, jamais de mot de passe.
    Microsoft,
}

impl SignIn {
    pub fn name(self) -> &'static str {
        match self {
            SignIn::Password => "password",
            SignIn::Microsoft => "microsoft",
        }
    }

    pub fn parse(name: &str) -> SignIn {
        if name == "microsoft" { SignIn::Microsoft } else { SignIn::Password }
    }
}

/// Les contacts qui conviennent à ce qui est tapé (le début d'un mot de leur nom ou de leur adresse, sans tenir
/// compte des accents ni de la casse), dans l'ordre de la liste, `limit` au plus.
pub fn matching<'a>(contacts: &'a [Contact], typed: &str, limit: usize) -> Vec<&'a Contact> {
    let typed = crate::message::fold(typed.trim());
    if typed.is_empty() {
        return vec![];
    }
    contacts
        .iter()
        .filter(|c| {
            let email = c.email.to_lowercase();
            let words = format!("{} {email}", crate::message::fold(&c.name));
            email.starts_with(&typed) || words.split(|ch: char| ch.is_whitespace() || "<>\"'.@_-".contains(ch)).any(|w| w.starts_with(&typed))
        })
        .take(limit)
        .collect()
}

/// Une personne à qui l'on a écrit ou qui nous a écrit : de quoi compléter une adresse.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Contact {
    pub name: String,
    pub email: String,
    /// Combien de messages la citent, et la date du plus récent : les plus utiles d'abord.
    pub count: usize,
    pub last: i64,
}

impl Account {
    /// Les serveurs d'une adresse : ceux des grands fournisseurs sont connus, les autres se devinent à partir du
    /// domaine (et se corrigent dans la boîte de dialogue du compte).
    pub fn guess(name: &str, email: &str) -> Account {
        let email = email.trim().to_string();
        let domain = providers::domain(&email);
        let own = |host: String, port, security| (host, port, security);
        let (imap, smtp) = match providers::of_domain(&domain).servers() {
            Some(known) => (own(known.imap.0.into(), known.imap.1, known.imap.2), own(known.smtp.0.into(), known.smtp.1, known.smtp.2)),
            None => (own(format!("imap.{domain}"), 993, Security::Tls), own(format!("smtp.{domain}"), 587, Security::StartTls)),
        };
        Account {
            id: String::new(),
            name: name.trim().to_string(),
            user: email.clone(),
            email,
            imap_host: imap.0,
            imap_port: imap.1,
            imap_security: imap.2,
            smtp_host: smtp.0,
            smtp_port: smtp.1,
            smtp_security: smtp.2,
            signature: String::new(),
            sign_in: SignIn::Password,
            imap_pin: String::new(),
            smtp_pin: String::new(),
        }
    }

    /// Le fournisseur de ce compte : celui de son adresse, sinon celui de ses serveurs.
    pub fn kind(&self) -> Kind {
        match providers::of_server(&self.imap_host) {
            Kind::Other => providers::of_domain(&providers::domain(&self.email)),
            kind => kind,
        }
    }

    /// Le serveur de réception et celui d'envoi.
    pub fn imap(&self) -> Endpoint<'_> {
        Endpoint { pin: &self.imap_pin, ..Endpoint::new(&self.imap_host, self.imap_port, self.imap_security) }
    }

    pub fn smtp(&self) -> Endpoint<'_> {
        Endpoint { pin: &self.smtp_pin, ..Endpoint::new(&self.smtp_host, self.smtp_port, self.smtp_security) }
    }

    /// Les noms à essayer pour s'identifier à la réception. Apple veut le nom sans « @icloud.com » ; l'adresse entière
    /// en second, comme le dit sa documentation.
    pub fn imap_users(&self) -> Vec<&str> {
        if providers::of_server(&self.imap_host) == Kind::ICloud
            && self.user == self.email
            && providers::of_domain(&providers::domain(&self.email)) == Kind::ICloud
            && let Some((name, _)) = self.user.split_once('@')
        {
            return vec![name, &self.user];
        }
        vec![&self.user]
    }

    /// Un serveur de Microsoft : pas de mot de passe, la connexion se fait par sa page.
    pub fn needs_web_sign_in(&self) -> bool {
        providers::of_server(&self.imap_host) == Kind::Microsoft
    }

    fn to_json(&self) -> Value {
        let mut v = json!({
            "id": self.id, "name": self.name, "email": self.email, "user": self.user,
            "imap_host": self.imap_host, "imap_port": self.imap_port, "imap_security": self.imap_security.name(),
            "smtp_host": self.smtp_host, "smtp_port": self.smtp_port, "smtp_security": self.smtp_security.name(),
            "signature": self.signature,
        });
        // un compte à mot de passe n'en dit rien (le mot de passe lui-même n'est jamais ici)
        if self.sign_in != SignIn::Password {
            v["sign_in"] = json!(self.sign_in.name());
        }
        for (key, pin) in [("imap_pin", &self.imap_pin), ("smtp_pin", &self.smtp_pin)] {
            if !pin.is_empty() {
                v[key] = json!(pin);
            }
        }
        v
    }

    fn from_json(v: &Value) -> Option<Account> {
        let text = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        let port = |k: &str| v.get(k).and_then(Value::as_u64).and_then(|p| u16::try_from(p).ok());
        Some(Account {
            id: text("id").filter(|id| !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric()))?,
            name: text("name").unwrap_or_default(),
            email: text("email")?,
            user: text("user")?,
            imap_host: text("imap_host")?,
            imap_port: port("imap_port")?,
            imap_security: Security::parse(&text("imap_security").unwrap_or_default()),
            smtp_host: text("smtp_host")?,
            smtp_port: port("smtp_port")?,
            smtp_security: Security::parse(&text("smtp_security").unwrap_or_default()),
            signature: text("signature").unwrap_or_default(),
            sign_in: SignIn::parse(&text("sign_in").unwrap_or_default()),
            imap_pin: text("imap_pin").unwrap_or_default(),
            smtp_pin: text("smtp_pin").unwrap_or_default(),
        })
    }
}

/// La liste des messages d'un dossier telle qu'on l'a vue la dernière fois.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    pub uid_validity: u32,
    /// Du plus récent au plus ancien.
    pub messages: Vec<Summary>,
    /// How many older messages the server has beyond these.
    pub older: usize,
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::Inbox => "inbox",
        Role::Drafts => "drafts",
        Role::Sent => "sent",
        Role::Archive => "archive",
        Role::Junk => "junk",
        Role::Trash => "trash",
        Role::All => "all",
        Role::Other => "other",
    }
}

fn role_from(name: &str) -> Role {
    [Role::Inbox, Role::Drafts, Role::Sent, Role::Archive, Role::Junk, Role::Trash, Role::All]
        .into_iter()
        .find(|r| role_name(*r) == name)
        .unwrap_or(Role::Other)
}

fn summary_json(s: &Summary) -> Value {
    let f = s.flags;
    json!({
        "uid": s.uid, "size": s.size, "date": s.date, "subject": s.subject, "from_name": s.from_name, "from": s.from, "to": s.to,
        "id": s.message_id, "refs": s.references, "att": s.attachments,
        "flags": [f.seen, f.flagged, f.answered, f.draft, f.deleted],
    })
}

fn summary_from(v: &Value) -> Option<Summary> {
    let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    let flag = |i: usize| v.get("flags").and_then(|f| f.get(i)).and_then(Value::as_bool).unwrap_or(false);
    Some(Summary {
        uid: v.get("uid")?.as_u64()? as u32,
        size: v.get("size").and_then(Value::as_u64).unwrap_or(0) as u32,
        flags: Flags { seen: flag(0), flagged: flag(1), answered: flag(2), draft: flag(3), deleted: flag(4) },
        date: v.get("date").and_then(Value::as_i64).unwrap_or(0),
        subject: text("subject"),
        from_name: text("from_name"),
        from: text("from"),
        to: text("to"),
        message_id: text("id"),
        references: v.get("refs").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default(),
        attachments: v.get("att").and_then(Value::as_bool).unwrap_or(false),
    })
}

/// Écrit un fichier par un fichier temporaire : jamais de fichier à moitié écrit.
fn write(path: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)
}

/// The same for a file nobody can write again: on the disk for good before it takes the place of the former one.
pub fn write_sure(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let mut file = std::fs::File::create(&tmp)?;
    file.write_all(data)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(&tmp, path)
}

/// Reads a file that matters. None: there is none. Another program that holds it for a moment is waited for; past that
/// it is an error, never "there is none".
pub fn read_sure(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    let mut last = None;
    for _ in 0..10 {
        match std::fs::read(path) {
            Ok(data) => return Ok(Some(data)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => last = Some(e),
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    Err(last.unwrap_or_else(|| std::io::ErrorKind::Other.into()))
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

#[derive(Clone, Debug)]
pub struct Store {
    pub dir: PathBuf,
    /// Dossier d'essai : les mots de passe y restent, dans un fichier, pour ne jamais toucher au Gestionnaire
    /// d'identification de l'utilisateur. Jamais dans une version publiée.
    #[cfg(any(test, feature = "test-hook"))]
    test: bool,
    /// Le compte a été retiré ou repart avec d'autres réglages : ce que son ancien fil sait encore ne s'écrit plus.
    dead: Option<Arc<AtomicBool>>,
}

impl Store {
    /// Le dossier de Plume Mail : `%LOCALAPPDATA%\Plume\Mail`, ou celui que désigne PLUME_MAIL_PROFILE (essais).
    pub fn open() -> Store {
        #[cfg(any(test, feature = "test-hook"))]
        if let Some(dir) = std::env::var_os("PLUME_MAIL_PROFILE") {
            // PLUME_MAIL_TEST_VAULT : le vrai Gestionnaire d'identification, sous des noms d'essai seulement
            return Store { dir: PathBuf::from(dir), test: std::env::var_os("PLUME_MAIL_TEST_VAULT").is_none(), dead: None };
        }
        let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        Store {
            dir: base.join("Plume").join("Mail"),
            #[cfg(any(test, feature = "test-hook"))]
            test: false,
            dead: None,
        }
    }

    /// Un dossier précis, pour les essais.
    #[cfg(any(test, feature = "test-hook"))]
    pub fn at(dir: PathBuf) -> Store {
        Store { dir, test: true, dead: None }
    }

    /// La même boîte, vue par le fil d'un compte : elle n'écrit plus rien une fois `dead` levé.
    pub fn until(&self, dead: Arc<AtomicBool>) -> Store {
        Store { dead: Some(dead), ..self.clone() }
    }

    /// Le compte de ce fil a été lâché.
    pub fn is_dead(&self) -> bool {
        self.dead.as_ref().is_some_and(|d| d.load(Ordering::Relaxed))
    }

    /// Le droit d'écrire, si le compte de ce fil n'a pas été lâché. Tenu pendant l'écriture : un compte retiré l'est
    /// sous le même verrou, donc rien de ce qu'un ancien fil écrit ne réapparaît après son ménage.
    fn writing(&self) -> Option<std::sync::MutexGuard<'static, ()>> {
        let guard = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        (!self.is_dead()).then_some(guard)
    }

    /// The accounts of this PC. No file yet: an empty list. An error: there is a file, but it cannot be read now (another
    /// program holds it...), and taking it for "no account" would let the next save erase them all. A file that is not
    /// what it should be is kept aside, as `accounts.json.bad`.
    pub fn accounts(&self) -> std::io::Result<Vec<Account>> {
        let path = self.dir.join("accounts.json");
        let Some(data) = read_sure(&path)? else { return Ok(vec![]) };
        let list = serde_json::from_slice::<Value>(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&data)).ok();
        let list = list.as_ref().and_then(Value::as_array);
        let accounts: Vec<Account> = list.map(|a| a.iter().filter_map(Account::from_json).collect()).unwrap_or_default();
        if list.is_none_or(|l| l.len() != accounts.len()) {
            write_sure(&self.dir.join("accounts.json.bad"), &data)?;
        }
        Ok(accounts)
    }

    pub fn save_accounts(&self, accounts: &[Account]) -> std::io::Result<()> {
        let list: Vec<Value> = accounts.iter().map(Account::to_json).collect();
        write_sure(&self.dir.join("accounts.json"), serde_json::to_string_pretty(&list).unwrap_or_default().as_bytes())
    }

    /// Un identifiant libre pour un nouveau compte.
    pub fn new_id(&self, accounts: &[Account]) -> String {
        (1..).map(|n| format!("a{n}")).find(|id| !accounts.iter().any(|a| a.id == *id) && !self.dir.join(id).exists()).unwrap_or_default()
    }

    /// Retire un compte de ce PC : ses messages gardés et son mot de passe. Rien ne change sur le serveur.
    pub fn remove_account(&self, id: &str) {
        let _writing = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        self.forget_password(id);
        self.drop_account(id);
    }

    /// Forgets the folders and messages kept for an account, not the account nor its password: it leads to another mailbox
    /// now, where the same numbers are other messages.
    pub fn clear_account(&self, id: &str) {
        let _writing = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        self.drop_account(id);
    }

    fn drop_account(&self, id: &str) {
        if !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric()) {
            let _ = std::fs::remove_dir_all(self.dir.join(id));
        }
    }

    // ───────────────────────── mots de passe ─────────────────────────

    #[cfg(any(test, feature = "test-hook"))]
    fn secrets_file(&self) -> PathBuf {
        self.dir.join("test-secrets.json")
    }

    pub fn password(&self, id: &str) -> Option<String> {
        #[cfg(any(test, feature = "test-hook"))]
        if self.test {
            return read_json(&self.secrets_file())?.get(id)?.as_str().map(str::to_string);
        }
        credentials::read(&target(id))
    }

    pub fn set_password(&self, id: &str, user: &str, password: &str) -> bool {
        let Some(_writing) = self.writing() else { return false };
        #[cfg(any(test, feature = "test-hook"))]
        if self.test {
            let mut all = read_json(&self.secrets_file()).filter(Value::is_object).unwrap_or_else(|| json!({}));
            all[id] = json!(password);
            return write(&self.secrets_file(), all.to_string().as_bytes()).is_ok();
        }
        credentials::write(&target(id), user, password)
    }

    pub fn forget_password(&self, id: &str) {
        #[cfg(any(test, feature = "test-hook"))]
        if self.test {
            if let Some(mut all) = read_json(&self.secrets_file()).filter(Value::is_object) {
                all.as_object_mut().map(|o| o.remove(id));
                let _ = write(&self.secrets_file(), all.to_string().as_bytes());
            }
            return;
        }
        credentials::delete(&target(id));
    }

    // ───────────────────────── la boîte gardée ─────────────────────────

    /// Le dossier du disque pour un dossier du compte : son nom peut contenir n'importe quoi, on n'en garde qu'une empreinte.
    /// L'empreinte est `stable_hash` : la même qu'ont donnée toutes les versions publiées, et pour toujours.
    fn folder_dir(&self, account: &str, folder: &str) -> PathBuf {
        self.dir.join(account).join(format!("{:016x}", stable_hash(folder)))
    }

    pub fn folders(&self, account: &str) -> Vec<Folder> {
        let Some(v) = read_json(&self.dir.join(account).join("folders.json")) else { return vec![] };
        v.as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|f| {
                        let text = |k: &str| f.get(k).and_then(Value::as_str).map(str::to_string);
                        Some(Folder {
                            raw: text("raw")?,
                            name: text("name")?,
                            path: text("path").unwrap_or_default(),
                            role: role_from(&text("role").unwrap_or_default()),
                            no_select: f.get("no_select").and_then(Value::as_bool).unwrap_or(false),
                            depth: f.get("depth").and_then(Value::as_u64).unwrap_or(0) as usize,
                            chosen: f.get("chosen").and_then(Value::as_bool).unwrap_or(false),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn save_folders(&self, account: &str, folders: &[Folder]) {
        let Some(_writing) = self.writing() else { return };
        let list: Vec<Value> = folders
            .iter()
            .map(|f| {
                json!({ "raw": f.raw, "name": f.name, "path": f.path, "role": role_name(f.role), "no_select": f.no_select, "depth": f.depth, "chosen": f.chosen })
            })
            .collect();
        let _ = write(&self.dir.join(account).join("folders.json"), Value::Array(list).to_string().as_bytes());
    }

    pub fn listing(&self, account: &str, folder: &str) -> Listing {
        let Some(v) = read_json(&self.folder_dir(account, folder).join("index.json")) else { return Listing::default() };
        Listing {
            uid_validity: v.get("uid_validity").and_then(Value::as_u64).unwrap_or(0) as u32,
            messages: v.get("messages").and_then(Value::as_array).map(|a| a.iter().filter_map(summary_from).collect()).unwrap_or_default(),
            older: v.get("older").and_then(Value::as_u64).unwrap_or(0) as usize,
        }
    }

    pub fn save_listing(&self, account: &str, folder: &str, listing: &Listing) {
        let Some(_writing) = self.writing() else { return };
        let v =
            json!({ "uid_validity": listing.uid_validity, "older": listing.older, "messages": listing.messages.iter().map(summary_json).collect::<Vec<_>>() });
        let _ = write(&self.folder_dir(account, folder).join("index.json"), v.to_string().as_bytes());
    }

    /// Un message déjà lu, tel que le serveur l'a donné.
    pub fn body(&self, account: &str, folder: &str, uid: u32) -> Option<Vec<u8>> {
        std::fs::read(self.folder_dir(account, folder).join(format!("{uid}.eml"))).ok()
    }

    pub fn save_body(&self, account: &str, folder: &str, uid: u32, raw: &[u8]) {
        let Some(_writing) = self.writing() else { return };
        let _ = write(&self.folder_dir(account, folder).join(format!("{uid}.eml")), raw);
    }

    /// Oublie les messages gardés qui ne sont plus dans la liste (supprimés ou déplacés sur le serveur).
    pub fn prune_bodies(&self, account: &str, folder: &str, keep: &[u32]) {
        let Some(_writing) = self.writing() else { return };
        let Ok(entries) = std::fs::read_dir(self.folder_dir(account, folder)) else { return };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(uid) = name.strip_suffix(".eml").and_then(|u| u.parse::<u32>().ok())
                && !keep.contains(&uid)
            {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    /// Les personnes que la boîte gardée connaît (expéditeurs et destinataires de tous les dossiers), les plus
    /// fréquentes et les plus récentes d'abord. `me` : l'adresse du compte, qui n'en fait pas partie.
    pub fn contacts(&self, account: &str, me: &str) -> Vec<Contact> {
        use std::collections::HashMap;
        let mut all: HashMap<String, Contact> = HashMap::new();
        for folder in self.folders(account) {
            for m in self.listing(account, &folder.raw).messages {
                let from = (!m.from.is_empty()).then(|| (m.from_name.clone(), m.from.clone()));
                for (name, email) in from.into_iter().chain(crate::message::people_in(&m.to)) {
                    let key = email.to_lowercase();
                    if key == me.to_lowercase() {
                        continue;
                    }
                    let c = all.entry(key).or_insert_with(|| Contact { name: String::new(), email: email.clone(), count: 0, last: 0 });
                    c.count += 1;
                    // le nom le plus récent l'emporte
                    if !name.is_empty() && (c.name.is_empty() || m.date >= c.last) {
                        c.name = name;
                    }
                    c.last = c.last.max(m.date);
                }
            }
        }
        let mut list: Vec<Contact> = all.into_values().collect();
        list.sort_by(|a, b| b.count.cmp(&a.count).then(b.last.cmp(&a.last)).then(a.email.cmp(&b.email)));
        list
    }

    /// Les numéros de messages ne valent plus (le serveur a refait le dossier) : tout ce qu'on en gardait part.
    pub fn clear_folder(&self, account: &str, folder: &str) {
        let Some(_writing) = self.writing() else { return };
        let _ = std::fs::remove_dir_all(self.folder_dir(account, folder));
    }
}

/// L'empreinte d'un nom, qui ne changera jamais : elle nomme les dossiers gardés sur le disque.
///
/// Les versions publiées jusqu'à 1.7.0 prenaient `DefaultHasher` de Rust, dont le calcul peut changer d'une version de
/// Rust à l'autre (rien ne le promet) : tous les dossiers gardés seraient alors perdus, et tout le courrier téléchargé
/// à nouveau. Ce calcul-ci est le sien d'aujourd'hui, écrit ici une fois pour toutes : SipHash-1-3 à clé nulle sur
/// les octets du nom suivis de 0xFF (ce que fait `str::hash`). Les dossiers déjà gardés gardent donc leur nom.
/// Écrire dans la boîte gardée, ou retirer un compte : l'un après l'autre (voir `Store::writing`).
static WRITING: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn stable_hash(name: &str) -> u64 {
    fn round(v: &mut [u64; 4]) {
        v[0] = v[0].wrapping_add(v[1]);
        v[1] = v[1].rotate_left(13) ^ v[0];
        v[0] = v[0].rotate_left(32);
        v[2] = v[2].wrapping_add(v[3]);
        v[3] = v[3].rotate_left(16) ^ v[2];
        v[0] = v[0].wrapping_add(v[3]);
        v[3] = v[3].rotate_left(21) ^ v[0];
        v[2] = v[2].wrapping_add(v[1]);
        v[1] = v[1].rotate_left(17) ^ v[2];
        v[2] = v[2].rotate_left(32);
    }
    let mut v = [0x736f_6d65_7073_6575u64, 0x646f_7261_6e64_6f6d, 0x6c79_6765_6e65_7261, 0x7465_6462_7974_6573];
    let bytes: Vec<u8> = name.bytes().chain(Some(0xff)).collect();
    let (words, rest) = bytes.as_chunks::<8>();
    for w in words {
        let m = u64::from_le_bytes(*w);
        v[3] ^= m;
        round(&mut v);
        v[0] ^= m;
    }
    let mut last = (bytes.len() as u64 & 0xff) << 56;
    for (i, b) in rest.iter().enumerate() {
        last |= u64::from(*b) << (8 * i);
    }
    v[3] ^= last;
    round(&mut v);
    v[0] ^= last;
    v[2] ^= 0xff;
    for _ in 0..3 {
        round(&mut v);
    }
    v[0] ^ v[1] ^ v[2] ^ v[3]
}

fn target(id: &str) -> String {
    #[cfg(feature = "test-hook")]
    if let Ok(name) = std::env::var("PLUME_MAIL_TEST_VAULT") {
        return format!("Plume Mail test {name}/{id}");
    }
    format!("Plume Mail/{id}")
}

/// Le Gestionnaire d'identification de Windows : les mots de passe y sont chiffrés pour l'utilisateur de la session.
mod credentials {
    use windows::{
        Win32::{
            Foundation::FILETIME,
            Security::Credentials::{CRED_FLAGS, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW, CredWriteW},
        },
        core::{PCWSTR, PWSTR},
    };

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    /// Un secret par morceaux : une entrée en garde 2 560 octets au plus, un jeton de Microsoft peut dépasser.
    const PIECE: usize = 2048;

    fn piece_name(target: &str, k: usize) -> String {
        if k == 0 { target.to_string() } else { format!("{target}#{}", k + 1) }
    }

    /// Ce que garde l'entrée principale d'un secret trop long pour elle : « \0plume-pieces:<génération>:<morceaux> ».
    /// Les morceaux sont sous `<cible>#g<génération>.<k>`.
    const POINTER: &str = "\0plume-pieces:";

    pub(super) fn generation_piece(target: &str, generation: u32, k: usize) -> String {
        format!("{target}#g{generation}.{k}")
    }

    /// La génération et le nombre de morceaux qu'une entrée principale désigne, si elle en désigne.
    fn pointer(main: &[u8]) -> Option<(u32, usize)> {
        let (generation, count) = std::str::from_utf8(main).ok()?.strip_prefix(POINTER)?.split_once(':')?;
        Some((generation.parse().ok()?, count.parse().ok().filter(|n| *n <= 64)?))
    }

    pub fn write(target: &str, user: &str, password: &str) -> bool {
        write_with(target, user, password, &|t, u, s| write_one(t, u, s))
    }

    /// Écrit le secret sans jamais laisser un mélange de l'ancien et du nouveau : un secret court remplace l'entrée
    /// d'un coup ; un long écrit d'abord tous ses morceaux sous de nouveaux noms, puis l'entrée principale passe à eux,
    /// et alors seulement les anciens morceaux s'en vont. Faux : rien n'a changé, l'ancien secret se lit encore.
    pub(super) fn write_with(target: &str, user: &str, password: &str, put: &dyn Fn(&str, &str, &[u8]) -> bool) -> bool {
        let bytes = password.as_bytes();
        let before = read_one(target).as_deref().and_then(pointer);
        if bytes.len() <= PIECE && !bytes.starts_with(b"\0") {
            if !put(target, user, bytes) {
                return false;
            }
        } else {
            let generation = before.map_or(1, |(g, _)| g.wrapping_add(1));
            let pieces: Vec<&[u8]> = bytes.chunks(PIECE).collect();
            let written = pieces.iter().enumerate().take_while(|(k, piece)| put(&generation_piece(target, generation, *k), user, piece)).count();
            if written < pieces.len() || !put(target, user, format!("{POINTER}{generation}:{}", pieces.len()).as_bytes()) {
                for k in 0..written {
                    delete_one(&generation_piece(target, generation, k));
                }
                return false;
            }
        }
        // l'entrée a changé : les morceaux qu'elle désignait avant, et ceux de l'ancienne façon (« #2 », « #3 »…)
        if let Some((g, n)) = before {
            for k in 0..n {
                delete_one(&generation_piece(target, g, k));
            }
        }
        let mut k = 1;
        while read_one(&piece_name(target, k)).is_some() {
            delete_one(&piece_name(target, k));
            k += 1;
        }
        true
    }

    /// Le secret : celui que désigne l'entrée principale, ou (écrit par 1.9.0 et avant) l'entrée suivie de « #2 », « #3 »…
    pub fn read(target: &str) -> Option<String> {
        let main = read_one(target)?;
        let all = match pointer(&main) {
            Some((g, n)) => {
                let mut all = Vec::new();
                for k in 0..n {
                    all.extend(read_one(&generation_piece(target, g, k))?);
                }
                all
            }
            None => {
                let mut all = main;
                let mut k = 1;
                while let Some(more) = read_one(&piece_name(target, k)) {
                    all.extend(more);
                    k += 1;
                }
                all
            }
        };
        String::from_utf8(all).ok()
    }

    pub fn delete(target: &str) {
        if let Some((g, n)) = read_one(target).as_deref().and_then(pointer) {
            for k in 0..n {
                delete_one(&generation_piece(target, g, k));
            }
        }
        let mut k = 0;
        while read_one(&piece_name(target, k)).is_some() {
            delete_one(&piece_name(target, k));
            k += 1;
        }
    }

    pub(super) fn write_one(target: &str, user: &str, secret: &[u8]) -> bool {
        let (mut target, mut user) = (wide(target), wide(user));
        let credential = CREDENTIALW {
            Flags: CRED_FLAGS(0),
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(target.as_mut_ptr()),
            Comment: PWSTR::null(),
            LastWritten: FILETIME::default(),
            CredentialBlobSize: secret.len() as u32,
            CredentialBlob: secret.as_ptr() as *mut u8,
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            AttributeCount: 0,
            Attributes: std::ptr::null_mut(),
            TargetAlias: PWSTR::null(),
            UserName: PWSTR(user.as_mut_ptr()),
        };
        unsafe { CredWriteW(&credential, 0).is_ok() }
    }

    fn read_one(target: &str) -> Option<Vec<u8>> {
        let target = wide(target);
        let mut found: *mut CREDENTIALW = std::ptr::null_mut();
        unsafe {
            CredReadW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None, &mut found).ok()?;
            let c = &*found;
            let secret = if c.CredentialBlob.is_null() { vec![] } else { std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec() };
            CredFree(found as *const _);
            Some(secret)
        }
    }

    fn delete_one(target: &str) {
        let target = wide(target);
        unsafe {
            let _ = CredDeleteW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> Store {
        let dir = std::env::temp_dir().join(format!("plume-mail-store-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Store::at(dir)
    }

    #[test]
    fn windows_keeps_a_password() {
        // le vrai Gestionnaire d'identification, avec une entrée d'essai au nom unique, retirée aussitôt
        let target = format!("Plume Mail/test-{}", std::process::id());
        assert_eq!(credentials::read(&target), None);
        assert!(credentials::write(&target, "sam@example.com", "s3cret é 🔑"));
        assert_eq!(credentials::read(&target).as_deref(), Some("s3cret é 🔑"));
        assert!(credentials::write(&target, "sam@example.com", "changed"));
        assert_eq!(credentials::read(&target).as_deref(), Some("changed"));
        // un jeton plus long qu'une entrée : en plusieurs morceaux, relu en entier ; plus court ensuite, les morceaux en trop partent
        let long: String = (0..6000).map(|i| char::from(b'a' + (i % 26) as u8)).collect();
        assert!(credentials::write(&target, "sam@example.com", &long));
        assert_eq!(credentials::read(&target).as_deref(), Some(long.as_str()));
        assert!(credentials::write(&target, "sam@example.com", "short"));
        assert_eq!(credentials::read(&target).as_deref(), Some("short"));
        assert_eq!(credentials::read(&format!("{target}#2")), None);
        assert!(credentials::write(&target, "sam@example.com", &long));
        credentials::delete(&target);
        assert_eq!((credentials::read(&target), credentials::read(&format!("{target}#3"))), (None, None));
        // written by 1.9.0: the first piece in the entry, the next ones in « #2 », « #3 »…; read, then replaced cleanly
        assert!(credentials::write_one(&target, "sam@example.com", &long.as_bytes()[..2048]));
        assert!(credentials::write_one(&format!("{target}#2"), "sam@example.com", &long.as_bytes()[2048..4096]));
        assert!(credentials::write_one(&format!("{target}#3"), "sam@example.com", &long.as_bytes()[4096..]));
        assert_eq!(credentials::read(&target).as_deref(), Some(long.as_str()));
        let other: String = long.chars().rev().collect();
        assert!(credentials::write(&target, "sam@example.com", &other));
        assert_eq!(credentials::read(&target).as_deref(), Some(other.as_str()));
        assert_eq!((credentials::read(&format!("{target}#2")), credentials::read(&format!("{target}#3"))), (None, None));
        // a write that fails half way changes nothing: the old secret is read whole, no new piece stays behind
        for fail_at in [1, 2, 4] {
            let calls = std::cell::Cell::new(0);
            let put = |t: &str, u: &str, s: &[u8]| {
                calls.set(calls.get() + 1);
                calls.get() != fail_at && credentials::write_one(t, u, s)
            };
            assert!(!credentials::write_with(&target, "sam@example.com", &long, &put));
            assert_eq!(credentials::read(&target).as_deref(), Some(other.as_str()), "failed at write {fail_at}");
        }
        assert_eq!(credentials::read(&credentials::generation_piece(&target, 2, 0)), None);
        credentials::delete(&target);
        assert_eq!(credentials::read(&credentials::generation_piece(&target, 1, 0)), None);
    }

    #[test]
    fn servers_are_guessed_from_the_address() {
        let g = Account::guess(" Sam ", " sam@gmail.com ");
        assert_eq!((g.name.as_str(), g.email.as_str(), g.user.as_str()), ("Sam", "sam@gmail.com", "sam@gmail.com"));
        assert_eq!(
            (g.imap_host.as_str(), g.imap_port, g.imap_security, g.smtp_host.as_str(), g.smtp_port, g.smtp_security),
            ("imap.gmail.com", 993, Security::Tls, "smtp.gmail.com", 465, Security::Tls)
        );
        let own = Account::guess("", "me@Mon-Domaine.ca");
        assert_eq!(
            (own.imap_host.as_str(), own.smtp_host.as_str(), own.smtp_port, own.smtp_security),
            ("imap.mon-domaine.ca", "smtp.mon-domaine.ca", 587, Security::StartTls)
        );
        assert!(Account::guess("", "x@hotmail.com").needs_web_sign_in() && !g.needs_web_sign_in());
        assert_eq!((g.kind(), own.kind(), Account::guess("", "x@live.ca").kind()), (Kind::Gmail, Kind::Other, Kind::Microsoft));
        // Apple : le nom seul d'abord
        assert_eq!(Account::guess("", "sam@icloud.com").imap_users(), ["sam", "sam@icloud.com"]);
        assert_eq!(g.imap_users(), ["sam@gmail.com"]);
        let proton = Account::guess("", "sam@proton.me");
        assert_eq!((proton.imap_host.as_str(), proton.imap_port, proton.smtp_port, proton.imap_security), ("127.0.0.1", 1143, 1025, Security::StartTls));
    }

    #[test]
    fn accounts_and_passwords() {
        let store = scratch("accounts");
        assert!(store.accounts().unwrap().is_empty());
        let mut a = Account::guess("Sam", "sam@example.com");
        a.id = store.new_id(&[]);
        let mut b = Account::guess("Sam (work)", "sam@work.example");
        b.id = store.new_id(std::slice::from_ref(&a));
        assert_eq!((a.id.as_str(), b.id.as_str()), ("a1", "a2"));
        store.save_accounts(&[a.clone(), b.clone()]).unwrap();
        assert_eq!(store.accounts().unwrap(), [a.clone(), b.clone()]);
        // le fichier des comptes ne contient aucun mot de passe
        assert!(store.set_password("a1", "sam@example.com", "s3cret é"));
        let saved = std::fs::read_to_string(store.dir.join("accounts.json")).unwrap();
        assert!(!saved.contains("s3cret") && !saved.to_lowercase().contains("password"));
        assert_eq!(store.password("a1").as_deref(), Some("s3cret é"));
        assert_eq!(store.password("a2"), None);
        store.remove_account("a1");
        assert_eq!(store.password("a1"), None);
        // un compte retiré : son ancien fil n'écrit plus rien
        let dead = Arc::new(AtomicBool::new(false));
        let late = store.until(dead.clone());
        dead.store(true, Ordering::Relaxed);
        assert!(!late.set_password("a1", "x", "late"));
        late.save_body("a1", "INBOX", 1, b"late");
        late.save_folders("a1", &[]);
        assert!(store.password("a1").is_none() && !store.dir.join("a1").exists());
        // un fichier abîmé : pas de compte, pas de plantage
        std::fs::write(store.dir.join("accounts.json"), b"[{\"id\": \"../x\"}, 42, {\"id\": \"a9\"}]").unwrap();
        assert!(store.accounts().unwrap().is_empty());
        // (mais ce fichier est mis de côté)
        assert!(std::fs::read(store.dir.join("accounts.json.bad")).unwrap().starts_with(b"[{\"id\": \"../x\"}"));
        let _ = std::fs::remove_dir_all(&store.dir);
    }

    /// A file another program holds is waited for, and is never taken for "no account".
    #[test]
    fn a_held_accounts_file_is_not_an_empty_one() {
        use std::os::windows::fs::OpenOptionsExt;
        let store = scratch("held");
        let mut a = Account::guess("Sam", "sam@example.com");
        a.id = "a1".into();
        store.save_accounts(std::slice::from_ref(&a)).unwrap();
        let hold = || std::fs::OpenOptions::new().read(true).share_mode(0).open(store.dir.join("accounts.json")).unwrap();
        // held for a moment: read all the same
        let held = hold();
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(120));
            drop(held);
        });
        assert_eq!(store.accounts().unwrap(), std::slice::from_ref(&a));
        release.join().unwrap();
        // held for good: an error, and a save that could not be done says so
        let held = hold();
        assert!(store.accounts().is_err());
        assert!(store.save_accounts(&[]).is_err());
        drop(held);
        assert_eq!(store.accounts().unwrap(), [a]);
        assert!(!store.dir.join("accounts.json.bad").exists());
        let _ = std::fs::remove_dir_all(&store.dir);
    }

    #[test]
    fn folder_cache_names_never_change() {
        // the names the released versions (1.7.0 and before, Rust's DefaultHasher of rustc 1.99.1) gave on disk:
        // they must stay the same for ever, or every cached folder is lost and all the mail is downloaded again
        let released = [
            ("", "30406ea523c53def"),
            ("INBOX", "9323d7003838fef0"),
            ("Sent", "b5eee5b6962ef81b"),
            ("Drafts", "f2b370fd9f83a23f"),
            ("Trash", "e3168dd265aa2cc7"),
            ("1234567", "b9a4f30e757fe044"),
            ("12345678", "40cc4e544a5af2cd"),
            ("123456789", "e3f9279ea22e3919"),
            ("Work/Projets &AOk-t&AOk-", "326ed4f093366983"),
            ("[Gmail]/Tous les messages", "c9c305a646cf3db7"),
            ("Été 🌞 / archives 2026 — 0123456789abcdef", "d453d0c2f49c1c88"),
        ];
        let store = scratch("names");
        for (folder, name) in released {
            assert_eq!(format!("{:016x}", stable_hash(folder)), name, "{folder}");
            assert_eq!(store.folder_dir("a1", folder), store.dir.join("a1").join(name), "{folder}");
        }
        // Plume Mail's window mark (apps/mail main.rs) hashes the profile folder the same way
        assert_eq!(format!("{:016x}", stable_hash(r"c:\users\someone\appdata\local\plume\mail")), "7bc8500e55787dec");
        // a cache written by the released code (its folder name, its index) is read back
        let old = store.dir.join("a1").join("9323d7003838fef0");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("index.json"), br#"{"uid_validity":7,"messages":[{"uid":3,"subject":"kept"}]}"#).unwrap();
        std::fs::write(old.join("3.eml"), b"Subject: kept\r\n\r\nbody").unwrap();
        let l = store.listing("a1", "INBOX");
        assert_eq!((l.uid_validity, l.messages.len()), (7, 1));
        assert_eq!(store.body("a1", "INBOX", 3).as_deref(), Some(&b"Subject: kept\r\n\r\nbody"[..]));
        let _ = std::fs::remove_dir_all(&store.dir);
    }

    #[test]
    fn a_damaged_mailbox_never_breaks() {
        let store = scratch("hostile");
        let folder = Folder { raw: "INBOX".into(), name: "INBOX".into(), path: "INBOX".into(), role: Role::Inbox, no_select: false, depth: 0, chosen: false };
        store.save_folders("a1", std::slice::from_ref(&folder));
        store.save_listing(
            "a1",
            "INBOX",
            &Listing { uid_validity: 1, messages: vec![Summary { uid: 1, subject: "x".into(), ..Summary::default() }], older: 0 },
        );
        store.save_accounts(&[Account::guess("Sam", "sam@example.com")]).unwrap();
        let files = [store.dir.join("accounts.json"), store.dir.join("a1").join("folders.json"), store.folder_dir("a1", "INBOX").join("index.json")];
        let good: Vec<Vec<u8>> = files.iter().map(|f| std::fs::read(f).unwrap()).collect();
        let mut rng = crate::fuzz::Rng::new(3);
        let start = std::time::Instant::now();
        while start.elapsed().as_millis() < 600 {
            for (f, g) in files.iter().zip(&good) {
                std::fs::write(f, rng.mangle(g)).unwrap();
            }
            let _ = (store.accounts(), store.folders("a1"), store.listing("a1", "INBOX"), store.contacts("a1", "x"));
        }
        let _ = std::fs::remove_dir_all(&store.dir);
    }

    #[test]
    fn contacts_come_from_the_mailbox() {
        let store = scratch("contacts");
        let folders = vec![
            Folder { raw: "INBOX".into(), name: "INBOX".into(), path: "INBOX".into(), role: Role::Inbox, no_select: false, depth: 0, chosen: false },
            Folder { raw: "Sent".into(), name: "Sent".into(), path: "Sent".into(), role: Role::Sent, no_select: false, depth: 0, chosen: false },
        ];
        store.save_folders("a1", &folders);
        let msg = |uid: u32, date: i64, from: (&str, &str), to: &str| Summary {
            uid,
            date,
            from_name: from.0.into(),
            from: from.1.into(),
            to: to.into(),
            ..Summary::default()
        };
        store.save_listing(
            "a1",
            "INBOX",
            &Listing {
                uid_validity: 1,
                messages: vec![
                    msg(2, 200, ("Ann Départ", "ann@example.com"), "sam@example.com, carl@example.com"),
                    msg(1, 100, ("", "ann@example.com"), "Sam <SAM@example.com>"),
                ],
                ..Listing::default()
            },
        );
        store.save_listing(
            "a1",
            "Sent",
            &Listing { uid_validity: 1, messages: vec![msg(1, 300, ("Sam", "sam@example.com"), "Bob <bob@example.com>, Ann <ann@example.com>")], older: 0 },
        );
        let all = store.contacts("a1", "sam@example.com");
        // Ann trois fois (son nom le plus récent l'emporte), puis Bob et Carl ; jamais soi-même
        assert_eq!(
            all.iter().map(|c| (c.name.as_str(), c.email.as_str(), c.count)).collect::<Vec<_>>(),
            [("Ann", "ann@example.com", 3), ("Bob", "bob@example.com", 1), ("", "carl@example.com", 1)]
        );
        let names = |typed: &str| matching(&all, typed, 5).iter().map(|c| c.email.clone()).collect::<Vec<_>>();
        assert_eq!(names("an"), ["ann@example.com"]);
        assert_eq!(names("CA"), ["carl@example.com"]);
        assert_eq!(names("example"), ["ann@example.com", "bob@example.com", "carl@example.com"]);
        assert!(names("zz").is_empty() && names(" ").is_empty());
        let _ = std::fs::remove_dir_all(&store.dir);
    }

    #[test]
    fn the_mailbox_is_kept_on_disk() {
        let store = scratch("cache");
        let folders = vec![
            Folder { raw: "INBOX".into(), name: "INBOX".into(), path: "INBOX".into(), role: Role::Inbox, no_select: false, depth: 0, chosen: false },
            Folder {
                raw: "Work/&AMk-t&AOk-".into(), name: "Été".into(), path: "Work/Été".into(), role: Role::Other, no_select: false, depth: 1, chosen: true
            },
        ];
        store.save_folders("a1", &folders);
        assert_eq!(store.folders("a1"), folders);
        assert!(store.folders("a2").is_empty());
        let one = Summary {
            uid: 7,
            size: 1234,
            flags: Flags { seen: true, flagged: true, ..Flags::default() },
            date: 1_794_312_000,
            subject: "Réunion \"demain\"".into(),
            from_name: "Ann".into(),
            from: "ann@example.com".into(),
            to: "sam@example.com".into(),
            message_id: "m1@example.com".into(),
            references: vec!["m0@example.com".into()],
            attachments: true,
        };
        let listing = Listing { uid_validity: 77, messages: vec![one.clone(), Summary { uid: 8, ..Summary::default() }], older: 3 };
        store.save_listing("a1", "Work/&AMk-t&AOk-", &listing);
        assert_eq!(store.listing("a1", "Work/&AMk-t&AOk-"), listing);
        assert_eq!(store.listing("a1", "INBOX"), Listing::default());
        store.save_body("a1", "INBOX", 7, b"Subject: x\r\n\r\ny");
        store.save_body("a1", "INBOX", 8, b"z");
        assert_eq!(store.body("a1", "INBOX", 7).as_deref(), Some(b"Subject: x\r\n\r\ny".as_slice()));
        store.prune_bodies("a1", "INBOX", &[8]);
        assert_eq!((store.body("a1", "INBOX", 7), store.body("a1", "INBOX", 8).is_some()), (None, true));
        store.clear_folder("a1", "INBOX");
        assert_eq!(store.body("a1", "INBOX", 8), None);
        // the thread of an account that was let go neither writes nor clears anything any more
        store.save_body("a1", "INBOX", 8, b"z");
        let gone = store.until(Arc::new(AtomicBool::new(true)));
        gone.prune_bodies("a1", "INBOX", &[]);
        gone.clear_folder("a1", "INBOX");
        assert!(store.body("a1", "INBOX", 8).is_some());
        // the account leads to another mailbox: nothing of the former one stays, but it is still an account
        assert!(store.set_password("a1", "sam", "pw"));
        store.save_body("a2", "INBOX", 8, b"other");
        store.clear_account("a1");
        assert_eq!((store.body("a1", "INBOX", 8), store.listing("a1", "Work/&AMk-t&AOk-")), (None, Listing::default()));
        assert!(store.folders("a1").is_empty() && store.body("a2", "INBOX", 8).is_some());
        assert_eq!(store.password("a1").as_deref(), Some("pw"));
        let _ = std::fs::remove_dir_all(&store.dir);
    }
}
