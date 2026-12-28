//! Lire un message reçu (en-têtes, texte, pièces jointes) et écrire un message à envoyer.
//! La lecture s'appuie sur `mail-parser` : encodages, jeux de caractères, messages mal formés compris.

use crate::{html, imap::Flags, net::base64};
use mail_parser::{MessageParser, PartKind, PartRole};

/// Ce qu'il faut d'un message pour l'afficher dans la liste.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub uid: u32,
    pub size: u32,
    pub flags: Flags,
    /// Date d'envoi, en secondes depuis 1970 (0 : inconnue).
    pub date: i64,
    pub subject: String,
    pub from_name: String,
    pub from: String,
    /// Les destinataires, comme on les afficherait : « Ann <ann@example.com>, bob@example.com ».
    pub to: String,
    pub message_id: String,
    /// Les messages auxquels celui-ci répond, du plus ancien au plus récent.
    pub references: Vec<String>,
    /// A sans doute des pièces jointes (d'après sa forme ; on le sait vraiment une fois le message lu).
    pub attachments: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    pub name: String,
    /// « image/png », « application/pdf »…
    pub kind: String,
    pub size: usize,
    /// Sa place parmi les pièces jointes du message.
    pub index: usize,
}

/// Un message lu en entier.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parsed {
    pub summary: Summary,
    pub cc: String,
    /// La copie cachée : seulement dans un message gardé pour soi (Brouillons, Envoyés).
    pub bcc: String,
    pub reply_to: String,
    /// Le texte à lire. Un message en HTML y est rendu en texte : aucune image distante n'est chargée, aucun
    /// script n'est exécuté.
    pub text: String,
    /// Le message n'existait qu'en HTML : sa mise en page n'est pas reproduite.
    pub from_html: bool,
    /// Le texte est trop long : seul son début est là.
    pub cut: bool,
    pub attachments: Vec<Attachment>,
}

/// Les caractères qui ne se voient pas mais changent ce qui se lit : ceux qui retournent le sens du texte (un nom de
/// fichier « annexe\u{202e}fdp.exe » se lirait « annexeexe.pdf »), et ceux de largeur nulle.
fn deceiving(c: char) -> bool {
    matches!(c, '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{00ad}' | '\u{061c}' | '\u{180e}')
}

/// Un texte sans caractère de commande ni caractère trompeur.
pub fn visible(text: &str) -> String {
    text.chars().filter(|c| !deceiving(*c) && !c.is_control()).collect()
}

/// Un texte d'en-tête sur une seule ligne, montrable et réutilisable dans un en-tête : pas de retour à la ligne qui
/// en ajouterait un autre, pas de caractère trompeur, `most` caractères au plus.
pub fn one_line(text: &str, most: usize) -> String {
    let mut out = String::new();
    let mut n = 0;
    for c in text.chars().filter(|c| !deceiving(*c)) {
        let space = c.is_whitespace() || c.is_control();
        if space && (out.is_empty() || out.ends_with(' ')) {
            continue;
        }
        if n == most {
            return format!("{}…", out.trim_end());
        }
        out.push(if space { ' ' } else { c });
        n += 1;
    }
    out.truncate(out.trim_end().len());
    out
}

/// Le texte d'un message, montrable : une fin de ligne est « \n », rien n'y commande l'affichage.
fn body_text(text: &str) -> (String, bool) {
    let mut out = String::with_capacity(text.len().min(TEXT_MAX + 4));
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() != Some(&'\n') {
                    out.push('\n');
                }
            }
            '\n' | '\t' => out.push(c),
            '\u{202a}'..='\u{202e}' => {}
            c if c.is_control() => {}
            c => out.push(c),
        }
        if out.len() > TEXT_MAX {
            out.push_str("\n…");
            return (out, true);
        }
    }
    (out, false)
}

/// Texte d'un message gardé pour l'affichage au plus (le message entier reste dans la boîte).
const TEXT_MAX: usize = 1024 * 1024;
/// Personnes d'un champ d'adresses, références d'un message, pièces jointes : au-delà, ce n'est plus du courrier.
const PEOPLE_MAX: usize = 500;

/// What is not an address yet in a field, at most: a whole list of addresses, where the commas are missing, is one piece.
const UNFINISHED_MAX: usize = 20_000;

/// The people of a field shown at most, in bytes.
const FIELD_MAX: usize = 300_000;
const REFERENCES_MAX: usize = 60;
const FILES_MAX: usize = 200;

/// Les extensions que Windows exécute ou qui en lancent d'autres : elles se disent avant d'être enregistrées.
#[rustfmt::skip]
const RUNS: [&str; 57] = [
    "exe", "com", "scr", "pif", "bat", "cmd", "msi", "msp", "msix", "appx", "appinstaller", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "hta",
    "cpl", "dll", "sys", "reg", "inf", "lnk", "url", "scf", "jar", "chm", "hlp", "iso", "img", "vhd", "vhdx", "one", "xll", "docm", "xlsm", "pptm", "dotm",
    "xlam", "settingcontent-ms", "application", "gadget", "library-ms", "search-ms",
    "msc", "diagcab", "jnlp", "rdp", "wsc", "sct", "ppam", "msixbundle", "appxbundle", "appref-ms",
];

/// Ouvrir ce fichier peut lancer un programme.
pub fn can_run(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ext)| RUNS.contains(&ext.trim().to_ascii_lowercase().as_str()))
}

/// Le nom d'un fichier joint, sans rien qui vise un autre endroit ni qui trompe : pas de dossier, de caractère
/// interdit par Windows, de nom réservé (CON, NUL, COM1…), d'espaces qui repoussent l'extension hors de vue. La
/// vraie extension, la dernière, est toujours gardée.
pub fn file_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = one_line(last, 1000).chars().map(|c| if r#"<>:"|?*"#.contains(c) { '_' } else { c }).collect();
    let clean = clean.trim_matches(|c: char| c == '.' || c == ' ' || c == '…');
    // « CON », « CON.txt », « com1 .x » désignent des appareils, pas des fichiers
    let stem = clean.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || (stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT")))
            .is_some_and(|n| matches!(n, "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"));
    let clean = if device { format!("_{clean}") } else { clean.to_string() };
    if clean.is_empty() {
        return "attachment".into();
    }
    // trop long : c'est le début qui raccourcit, pas l'extension
    if clean.chars().count() <= 120 {
        return clean;
    }
    let (stem, ext) = clean.rsplit_once('.').unwrap_or((clean.as_str(), ""));
    let ext: String = ext.chars().take(20).collect();
    let stem: String = stem.chars().take(95).collect();
    if ext.is_empty() { stem } else { format!("{}.{ext}", stem.trim_end_matches([' ', '.'])) }
}

/// Une personne telle qu'elle s'écrit dans un champ d'adresses : « Ann <ann@example.com> », ou son adresse seule si elle
/// n'a pas de nom.
pub fn person(name: &str, address: &str) -> String {
    let address = one_line(address, 320);
    if address.is_empty() {
        // (in a draft: what was typed, and not finished)
        return one_line(name, UNFINISHED_MAX);
    }
    let name = quoted_name(&one_line(name, 200));
    if name.is_empty() { address } else { format!("{name} <{address}>") }
}

/// Un nom qui contient une virgule s'écrit entre guillemets, sans chevrons ni guillemets à lui : il ne doit pas se lire
/// comme une autre personne quand on répond à tous.
fn quoted_name(name: &str) -> String {
    let name = name.replace(['"', '<', '>'], "");
    let name = name.trim();
    if name.contains([',', ';', '@']) { format!("\"{name}\"") } else { name.to_string() }
}

fn people(list: Option<mail_parser::AddressList<'_>>) -> String {
    let Some(list) = list else { return String::new() };
    let mut size = 0;
    let all = list.mailboxes().take(PEOPLE_MAX).map(|m| person(m.name().unwrap_or_default(), m.address().unwrap_or_default()));
    all.take_while(|p| {
        size += p.len();
        size <= FIELD_MAX
    })
    .collect::<Vec<_>>()
    .join(", ")
}

/// Un identifiant de message (« Message-ID ») : sans espace ni chevron, d'une longueur raisonnable.
fn message_id(text: &str) -> String {
    let id: String = text.chars().filter(|c| c.is_ascii_graphic() && !"<>".contains(*c)).collect();
    if id.len() > 400 { String::new() } else { id }
}

fn summary_of(m: &mail_parser::Message<'_>) -> Summary {
    let from = m.from().and_then(|f| f.first());
    let mut references: Vec<String> = m.references().map(|r| r.iter().map(message_id).filter(|r| !r.is_empty()).collect()).unwrap_or_default();
    // un message qui ne cite que celui auquel il répond
    if let Some(parent) = m.in_reply_to().and_then(|r| r.iter().last().map(message_id))
        && !parent.is_empty()
        && !references.contains(&parent)
    {
        references.push(parent);
    }
    // une très longue conversation : ses derniers messages suffisent
    references.drain(..references.len().saturating_sub(REFERENCES_MAX));
    Summary {
        date: m.date().filter(|d| d.is_valid()).map_or(0, |d| d.to_timestamp()),
        subject: one_line(m.subject().unwrap_or_default(), 500),
        from_name: one_line(from.and_then(|f| f.name()).unwrap_or_default(), 200),
        from: one_line(from.and_then(|f| f.address()).unwrap_or_default(), 320),
        to: people(m.to()),
        message_id: message_id(m.message_id().unwrap_or_default()),
        references,
        attachments: m.is_content_type("multipart", "mixed") || m.has_attachments(),
        ..Summary::default()
    }
}

/// Le lecteur de messages, avec des limites : un message piégé (des milliers de parties emboîtées) ne l'occupe pas.
fn parser() -> MessageParser {
    MessageParser::new().max_depth(16).max_parts(1000).max_encoded_nesting(1)
}

/// Lit les en-têtes d'un message (ceux que le serveur donne pour la liste).
pub fn summary(header: &[u8]) -> Summary {
    parser().parse(header).map(|m| summary_of(&m)).unwrap_or_default()
}

/// The text to read of a message, and whether some of it was HTML. Each part is made readable in its own way: a footer in
/// plain text beside a page does not change how the page is read.
fn readable(m: &mail_parser::Message<'_>) -> (String, bool) {
    let says = |part: &mail_parser::MessagePart<'_>| match part.kind() {
        PartKind::Html => part.text().map(|t| (html::to_text(&t), true)),
        PartKind::Text => part.text().map(|t| (t.into_owned(), false)),
        _ => None,
    };
    let silent = |text: &str| text.chars().all(|c| c.is_whitespace() || c.is_control() || deceiving(c) || matches!(c, '\u{200c}' | '\u{200d}' | '\u{034f}'));
    // the text version (the parts that are only there for it) comes first when it says something: some senders leave it empty
    let written = m.text_body().filter(|p| !p.in_html_body()).any(|p| says(&p).is_some_and(|(text, _)| !silent(&text)));
    let parts: Vec<(String, bool)> = if written { m.text_body().filter_map(|p| says(&p)).collect() } else { m.html_body().filter_map(|p| says(&p)).collect() };
    let (mut out, mut from_html, mut before) = (String::new(), false, false);
    for (text, page) in parts {
        if page && silent(&text) {
            continue;
        }
        if !out.is_empty() {
            out.push_str(if page || before { "\n\n" } else { "\n" });
        }
        out.push_str(&text);
        (from_html, before) = (from_html | page, page);
    }
    (out, from_html)
}

/// The files that come with a message, in its order: `Attachment::index` is a place in this list. A picture, a sound or a
/// video put among the text is one of them, since the text does not show it.
fn files<'m>(m: &'m mail_parser::Message<'_>) -> impl Iterator<Item = mail_parser::MessagePart<'m>> {
    // (`root`: not the parts of the messages attached to this one)
    m.root().parts().filter(|part| match part.role() {
        PartRole::Attachment | PartRole::MediaBody => true,
        PartRole::CopiedBody => !matches!(part.kind(), PartKind::Text | PartKind::Html),
        _ => false,
    })
}

/// The name of a file that came without one. A picture keeps an extension, or Windows would not know what to open it with.
fn unnamed(kind: &str) -> &'static str {
    match kind {
        "image/jpeg" | "image/jpg" => "attachment.jpg",
        "image/png" => "attachment.png",
        "image/gif" => "attachment.gif",
        "image/webp" => "attachment.webp",
        "image/heic" => "attachment.heic",
        _ => "attachment",
    }
}

/// Lit un message entier.
pub fn parse(raw: &[u8]) -> Parsed {
    let Some(m) = parser().parse(raw) else { return Parsed::default() };
    let (text, from_html) = readable(&m);
    let (text, cut) = body_text(&text);
    let attachments = files(&m)
        .enumerate()
        .take(FILES_MAX)
        .map(|(index, part)| {
            let kind = part.content_type().map(|c| match c.subtype() {
                Some(sub) => format!("{}/{sub}", c.ctype()),
                None => c.ctype().to_string(),
            });
            let kind = one_line(&kind.unwrap_or_default().to_lowercase(), 100);
            let fallback = if matches!(part.kind(), PartKind::Message(_)) { "message.eml" } else { unnamed(&kind) };
            Attachment { name: file_name(part.attachment_name().unwrap_or(fallback)), kind, size: part.decoded_len(), index }
        })
        .collect::<Vec<_>>();
    let mut summary = summary_of(&m);
    summary.attachments = !attachments.is_empty();
    summary.size = raw.len() as u32;
    Parsed { summary, cc: people(m.cc()), bcc: people(m.bcc()), reply_to: people(m.reply_to()), text: text.trim_end().to_string(), from_html, cut, attachments }
}

/// Le contenu d'une pièce jointe d'un message.
pub fn attachment(raw: &[u8], index: usize) -> Option<Vec<u8>> {
    let m = parser().parse(raw)?;
    files(&m).nth(index).map(|part| part.decoded().into_owned())
}

/// « 10-Nov-2026 12:00:05 +0000 » (la date où le serveur a reçu un message) en secondes depuis 1970.
pub fn parse_internal_date(text: &str) -> Option<i64> {
    const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];
    let mut parts = text.split_whitespace();
    let mut date = parts.next()?.split('-');
    let (day, month, year): (i64, &str, i64) = (date.next()?.parse().ok()?, date.next()?, date.next()?.parse().ok()?);
    if !(1970..=9999).contains(&year) || !(1..=31).contains(&day) {
        return None;
    }
    let month = MONTHS.iter().position(|m| month.eq_ignore_ascii_case(m))? as i64 + 1;
    let mut clock = parts.next()?.split(':');
    let (h, mi, s): (i64, i64, i64) = (clock.next()?.parse().ok()?, clock.next()?.parse().ok()?, clock.next().and_then(|s| s.parse().ok()).unwrap_or(0));
    if !(0..24).contains(&h) || !(0..60).contains(&mi) || !(0..=60).contains(&s) {
        return None;
    }
    let zone = parts.next().unwrap_or("+0000");
    let offset = zone.get(1..3).and_then(|h| h.parse::<i64>().ok()).unwrap_or(0) * 3600 + zone.get(3..5).and_then(|m| m.parse::<i64>().ok()).unwrap_or(0) * 60;
    let offset = if zone.starts_with('-') { -offset } else { offset };
    Some(days_from_civil(year, month, day) * 86_400 + h * 3600 + mi * 60 + s - offset)
}

/// Jours depuis le 1er janvier 1970.
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// (année, mois, jour, heure, minute, seconde, jour de la semaine avec dimanche = 0) d'un instant en UTC.
fn civil(t: i64) -> (i64, i64, i64, i64, i64, i64, i64) {
    let (days, rest) = (t.div_euclid(86_400), t.rem_euclid(86_400));
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    (yoe + era * 400 + (m <= 2) as i64, m, d, rest / 3600, rest % 3600 / 60, rest % 60, (days + 4).rem_euclid(7))
}

/// La date d'un message à envoyer : « Tue, 10 Nov 2026 12:00:00 +0000 ».
fn rfc5322_date(t: i64) -> String {
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (y, mo, d, h, mi, s, weekday) = civil(t);
    format!("{}, {d:02} {} {y} {h:02}:{mi:02}:{s:02} +0000", DAYS[weekday as usize], MONTHS[mo as usize - 1])
}

// ───────────────────────── écrire ─────────────────────────

/// Un message à envoyer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Draft {
    pub from_name: String,
    pub from: String,
    /// Adresses séparées par des virgules ou des points-virgules, avec ou sans nom : « Ann <ann@example.com>, bob@example.com ».
    pub to: String,
    pub cc: String,
    pub bcc: String,
    pub subject: String,
    pub text: String,
    /// Le message auquel on répond, et ceux auxquels il répondait lui-même.
    pub in_reply_to: String,
    pub references: Vec<String>,
    /// Pièces jointes : (nom, contenu).
    pub files: Vec<(String, Vec<u8>)>,
}

/// Découpe un champ d'adresses aux virgules et aux points-virgules, sauf ceux d'un nom entre guillemets.
fn pieces(field: &str) -> Vec<&str> {
    let mut start = 0;
    let mut out: Vec<&str> = separators(field).map(|i| &field[std::mem::replace(&mut start, i + 1)..i]).collect();
    out.push(&field[start..]);
    out.into_iter().map(str::trim).filter(|p| !p.is_empty()).collect()
}

/// The places of the commas and semicolons that stand between two people.
fn separators(field: &str) -> impl Iterator<Item = usize> {
    let mut quoted = false;
    field.char_indices().filter_map(move |(i, c)| {
        quoted ^= c == '"';
        (!quoted && matches!(c, ',' | ';')).then_some(i)
    })
}

/// Where the last person of an address field begins, the one being typed.
pub fn last_person(field: &str) -> usize {
    separators(field).last().map_or(0, |i| i + 1)
}

/// « ann@example.com »: written as an address is.
fn is_address(address: &str) -> bool {
    address.split_once('@').is_some_and(|(user, host)| !user.is_empty() && host.contains('.') && !host.starts_with('.') && !host.ends_with('.'))
        && !address.chars().any(|c| c.is_whitespace() || c.is_control() || "<>,;\"()".contains(c))
}

/// « Nom <adresse> » coupé en (nom, adresse). None : il n'y a pas de chevrons.
fn split_person(piece: &str) -> Option<(&str, &str)> {
    match (piece.rfind('<'), piece.rfind('>')) {
        (Some(a), Some(b)) if a < b => Some((&piece[..a], &piece[a + 1..b])),
        _ => None,
    }
}

/// This « Name <address> » is about one person only. Where a comma is missing between two people, or a quotation mark is not
/// closed, one of them would be left out of the message.
fn one_person(piece: &str, name: &str, address: &str) -> bool {
    let mut quoted = false;
    let bare: String = name
        .chars()
        .filter(|&c| {
            quoted ^= c == '"';
            !quoted && c != '"'
        })
        .collect();
    // (« 'ann@x.com' <ann@x.com> », as Outlook writes it, is one)
    let others = || bare.split_whitespace().map(|w| w.trim_matches('\'')).any(|w| is_address(w) && !w.eq_ignore_ascii_case(address.trim()));
    piece.trim_end().ends_with('>') && piece.matches('"').count().is_multiple_of(2) && !bare.contains(['<', '>']) && !others()
}

/// Les adresses d'un champ « À » : ce que le serveur d'envoi doit recevoir. Vide si l'une d'elles est mal écrite.
pub fn addresses(field: &str) -> Vec<String> {
    let mut out = vec![];
    for piece in pieces(field) {
        // « Nom <adresse> » ou l'adresse seule
        let (address, ok) = match split_person(piece) {
            Some((name, address)) => (address.trim(), one_person(piece, name, address)),
            None => (piece, true),
        };
        if !ok || !is_address(address) {
            return vec![];
        }
        out.push(address.to_string());
    }
    out
}

/// An address as the servers know it: a domain written with accents goes by its other name (« xn--... »).
pub fn on_the_wire(address: &str) -> String {
    match address.rsplit_once('@') {
        Some((user, host)) if !host.is_ascii() => {
            let wide: Vec<u16> = host.encode_utf16().collect();
            let mut out = vec![0u16; 512];
            // SAFETY: both buffers live through the call, with their true lengths
            let n = unsafe { windows::Win32::Globalization::IdnToAscii(Default::default(), &wide, Some(&mut out)) };
            if n > 0 { format!("{user}@{}", String::from_utf16_lossy(&out[..n as usize])) } else { address.to_string() }
        }
        _ => address.to_string(),
    }
}

/// Un texte d'en-tête : tel quel s'il est en ASCII, sinon sous la forme « =?UTF-8?B?...?= », par mots de 36 octets
/// au plus pour que les lignes restent courtes.
fn encoded(text: &str) -> String {
    let text = one_line(text, 2000);
    if text.is_ascii() && !text.contains("=?") { text } else { encoded_words(&text) }
}

fn encoded_words(text: &str) -> String {
    let mut words = vec![];
    let mut chunk = String::new();
    for c in text.chars() {
        if chunk.len() + c.len_utf8() > 36 {
            words.push(format!("=?UTF-8?B?{}?=", base64(chunk.as_bytes())));
            chunk.clear();
        }
        chunk.push(c);
    }
    words.push(format!("=?UTF-8?B?{}?=", base64(chunk.as_bytes())));
    words.join("\r\n ")
}

/// The name of a file as the standard wants it (RFC 2231): « filename*=UTF-8''%C3%A9t%C3%A9.pdf ». Too long for one
/// line, it is left out: the other form of the name is there.
fn starred(name: &str) -> String {
    let safe = |b: u8| b.is_ascii_alphanumeric() || b"-._~!#$&+^`|".contains(&b);
    let text: String = name.bytes().map(|b| if safe(b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    if text.len() > 900 { String::new() } else { format!(";\r\n filename*=UTF-8''{text}") }
}

/// Un champ d'adresses pour l'en-tête : les noms qui ont des accents sont encodés, les adresses restent telles quelles.
/// What is not an address yet (a draft) is kept as it was typed.
fn address_header(field: &str) -> String {
    let as_typed = |piece: &str| {
        let text = one_line(piece, UNFINISHED_MAX);
        // (a long one is written on several lines)
        let plain = text.len() <= 200 && text.is_ascii() && !text.contains(|c| "<>()[]:\\\"".contains(c)) && !text.contains("=?");
        if plain { text } else { encoded_words(&text) }
    };
    pieces(field)
        .into_iter()
        .map(|piece| match split_person(piece) {
            Some((name, address)) if one_person(piece, name, address) => {
                let name = &one_line(name.trim().trim_matches('"'), 200);
                let address = &on_the_wire(&one_line(address.trim(), 320));
                if name.is_empty() {
                    address.to_string()
                } else if name.is_ascii() {
                    format!("\"{}\" <{address}>", name.replace(['"', '\\'], ""))
                } else {
                    format!("{} <{address}>", encoded(name))
                }
            }
            None if is_address(piece) => on_the_wire(&one_line(piece, 320)),
            _ => as_typed(piece),
        })
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join(",\r\n ")
}

/// Un texte en base64, par lignes de 76 caractères.
fn base64_lines(data: &[u8]) -> String {
    let all = base64(data);
    let mut out = String::with_capacity(all.len() + all.len() / 38);
    for line in all.as_bytes().chunks(76) {
        out.push_str(std::str::from_utf8(line).unwrap_or_default());
        out.push_str("\r\n");
    }
    out
}

fn plain_part(text: &str) -> String {
    // toutes les fins de ligne deviennent « CR LF » : un CR ou un LF seul se lirait autrement d'un serveur à l'autre
    let body = text.replace("\r\n", "\n").replace('\r', "\n").replace('\0', "").replace('\n', "\r\n");
    // du texte simple aux lignes courtes part tel quel ; le reste (accents, longues lignes) en base64
    if body.is_ascii() && body.lines().all(|l| l.len() <= 78) {
        format!("Content-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: 7bit\r\n\r\n{body}\r\n")
    } else {
        format!("Content-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64\r\n\r\n{}", base64_lines(body.as_bytes()))
    }
}

/// Le message tel qu'il part : en-têtes puis corps. `now` : l'instant de l'envoi (secondes depuis 1970) ; `unique` :
/// de quoi rendre son identifiant unique.
pub fn build(draft: &Draft, now: i64, unique: u64) -> Vec<u8> {
    write(draft, now, unique, false)
}

/// Le même message, gardé pour soi (Brouillons, Envoyés) : la copie cachée y figure, pour s'en souvenir. Il ne
/// part jamais vers les destinataires. Mêmes `now` et `unique` : même identifiant que celui qui est parti.
pub fn build_kept(draft: &Draft, now: i64, unique: u64) -> Vec<u8> {
    write(draft, now, unique, true)
}

fn write(draft: &Draft, now: i64, unique: u64, keep_bcc: bool) -> Vec<u8> {
    let from = on_the_wire(&one_line(&draft.from, 320));
    let domain = from.split_once('@').map_or("localhost", |(_, d)| d);
    let id = format!("{now:x}.{unique:016x}@{domain}");
    let mut head = String::new();
    let sender = one_line(&draft.from_name, 200).replace([',', ';', '<', '>', '"'], " ");
    let from = if sender.trim().is_empty() { from.clone() } else { address_header(&format!("\"{}\" <{from}>", sender.trim())) };
    head.push_str(&format!("From: {from}\r\nTo: {}\r\n", address_header(&draft.to)));
    // (a copy kept for oneself holds what was typed, an unfinished address included)
    let cc = if keep_bcc || !addresses(&draft.cc).is_empty() { address_header(&draft.cc) } else { String::new() };
    if !cc.is_empty() {
        head.push_str(&format!("Cc: {cc}\r\n"));
    }
    // les destinataires en copie cachée ne figurent nulle part dans le message qui part
    let bcc = if keep_bcc { address_header(&draft.bcc) } else { String::new() };
    if !bcc.is_empty() {
        head.push_str(&format!("Bcc: {bcc}\r\n"));
    }
    head.push_str(&format!("Subject: {}\r\nDate: {}\r\nMessage-ID: <{id}>\r\n", encoded(draft.subject.trim()), rfc5322_date(now)));
    let parent = message_id(&draft.in_reply_to);
    if !parent.is_empty() {
        head.push_str(&format!("In-Reply-To: <{parent}>\r\n"));
        let mut chain: Vec<String> = draft.references.iter().map(|r| message_id(r)).filter(|r| !r.is_empty()).collect();
        if !chain.contains(&parent) {
            chain.push(parent);
        }
        head.push_str(&format!("References: {}\r\n", chain.iter().map(|r| format!("<{r}>")).collect::<Vec<_>>().join("\r\n ")));
    }
    head.push_str("MIME-Version: 1.0\r\nUser-Agent: Plume Mail\r\n");
    if draft.files.is_empty() {
        head.push_str(&plain_part(&draft.text));
        return head.into_bytes();
    }
    let boundary = format!("plume-{unique:016x}-{now:x}");
    head.push_str(&format!("Content-Type: multipart/mixed; boundary=\"{boundary}\"\r\n\r\n--{boundary}\r\n{}", plain_part(&draft.text)));
    for (name, data) in &draft.files {
        let shown = file_name(name);
        // un nom à accents s'écrit deux fois : en clair pour les lecteurs récents, encodé pour les autres
        let file = if shown.is_ascii() { format!("\"{shown}\"") } else { format!("\"{}\"", encoded(&shown)) };
        let plainly = if shown.is_ascii() { String::new() } else { starred(&shown) };
        head.push_str(&format!(
            "--{boundary}\r\nContent-Type: application/octet-stream;\r\n name={file}\r\nContent-Disposition: attachment;\r\n filename={file}{plainly}\r\nContent-Transfer-Encoding: base64\r\n\r\n{}",
            base64_lines(data)
        ));
    }
    head.push_str(&format!("--{boundary}--\r\n"));
    head.into_bytes()
}

/// Les adresses bien écrites d'un champ, en passant celles qui ne le sont pas (encore en train d'être tapées).
pub fn addresses_lenient(field: &str) -> Vec<String> {
    people_in(field).into_iter().map(|(_, address)| address).collect()
}

/// Les personnes d'un champ d'adresses : (nom, adresse), dans l'ordre, sans celles qui sont mal écrites.
pub fn people_in(field: &str) -> Vec<(String, String)> {
    pieces(field)
        .into_iter()
        .filter_map(|piece| {
            let (name, address) = split_person(piece).map_or(("", piece), |(name, address)| (name.trim().trim_matches('"').trim(), address.trim()));
            is_address(address).then(|| (name.to_string(), address.to_string()))
        })
        .collect()
}

/// Ce qu'un lien « mailto: » demande d'écrire.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mailto {
    pub to: String,
    pub cc: String,
    pub subject: String,
    pub body: String,
}

/// Lit un lien « mailto:ann@example.com?subject=... ». Seuls les destinataires, l'objet et le texte sont repris : un
/// lien ne peut ni joindre un fichier ni ajouter un destinataire caché. None : ce n'en est pas un.
pub fn mailto(link: &str) -> Option<Mailto> {
    let link = link.trim().trim_matches('"');
    if !link.get(..7)?.eq_ignore_ascii_case("mailto:") {
        return None;
    }
    let decode = |s: &str| {
        let (b, mut out, mut i) = (s.as_bytes(), Vec::new(), 0);
        while i < b.len() {
            let hex = |c: u8| (c as char).to_digit(16);
            match (b[i], b.get(i + 1).copied().and_then(hex), b.get(i + 2).copied().and_then(hex)) {
                (b'%', Some(h), Some(l)) => {
                    out.push((h * 16 + l) as u8);
                    i += 3;
                }
                (c, ..) => {
                    out.push(c);
                    i += 1;
                }
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    };
    let people = |s: &str| addresses_lenient(&one_line(&decode(s), 4000)).join(", ");
    let rest: String = link[7..].chars().take(20_000).collect();
    let (to, query) = rest.split_once('?').unwrap_or((&rest, ""));
    let mut out = Mailto { to: people(to), ..Mailto::default() };
    for (key, value) in query.split('&').filter_map(|kv| kv.split_once('=')) {
        match key.to_ascii_lowercase().as_str() {
            "to" => out.to = [out.to.clone(), people(value)].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(", "),
            "cc" => out.cc = people(value),
            "subject" => out.subject = one_line(&decode(value), 500),
            "body" => out.body = body_text(&decode(value)).0,
            _ => {}
        }
    }
    Some(out)
}

/// Minuscules et sans les accents les plus courants : pour chercher sans y penser.
pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'à' | 'â' | 'ä' | 'á' | 'ã' | 'å' => 'a',
            'ç' => 'c',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' | 'í' | 'ì' => 'i',
            'ô' | 'ö' | 'ó' | 'ò' | 'õ' => 'o',
            'ù' | 'û' | 'ü' | 'ú' => 'u',
            'ñ' => 'n',
            'ÿ' => 'y',
            other => other,
        })
        .collect()
}

/// Les conversations d'une liste de messages : pour chacun, le numéro de sa conversation (le même pour tous les
/// messages qui se répondent, de près ou de loin, d'après « Message-ID » et « References »). Les numéros suivent
/// l'ordre de la liste : la conversation du premier message est la 0.
pub fn threads(messages: &[Summary]) -> Vec<usize> {
    use std::collections::HashMap;
    // chaque identifiant rencontré est un nœud ; un message relie le sien à tous ceux qu'il cite
    let mut ids: HashMap<&str, usize> = HashMap::new();
    let mut parent: Vec<usize> = vec![];
    fn find(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut own: Vec<usize> = Vec::with_capacity(messages.len());
    for m in messages {
        // un message sans identifiant est seul dans sa conversation
        let me = parent.len();
        parent.push(me);
        if !m.message_id.is_empty() {
            match ids.get(m.message_id.as_str()) {
                Some(&other) => {
                    let (a, b) = (find(&mut parent, me), find(&mut parent, other));
                    parent[a] = b;
                }
                None => {
                    ids.insert(m.message_id.as_str(), me);
                }
            }
        }
        for r in &m.references {
            let other = match ids.get(r.as_str()) {
                Some(&n) => n,
                None => {
                    let n = parent.len();
                    parent.push(n);
                    ids.insert(r.as_str(), n);
                    n
                }
            };
            let (a, b) = (find(&mut parent, me), find(&mut parent, other));
            if a != b {
                parent[a] = b;
            }
        }
        own.push(me);
    }
    // des numéros dans l'ordre de la liste
    let mut number: HashMap<usize, usize> = HashMap::new();
    own.into_iter()
        .map(|n| {
            let root = find(&mut parent, n);
            let next = number.len();
            *number.entry(root).or_insert(next)
        })
        .collect()
}

/// L'objet d'une réponse ou d'un transfert : un seul « Re: », un seul « Fwd: ».
pub fn subject_with(prefix: &str, subject: &str) -> String {
    let s = subject.trim();
    if s.get(..prefix.len()).is_some_and(|p| p.eq_ignore_ascii_case(prefix)) { s.to_string() } else { format!("{prefix} {s}") }
}

/// Le texte d'un message, cité : chaque ligne précédée de « > », sous une ligne qui dit de qui et de quand il est.
pub fn quote(who: &str, when: &str, text: &str) -> String {
    let lines: Vec<String> = text.lines().map(|l| if l.is_empty() { ">".to_string() } else { format!("> {l}") }).collect();
    format!("\n\n{who}, {when}:\n{}\n", lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RICH: &str = "From: =?utf-8?b?QW5uIETDqXBhcnQ=?= <ann@example.com>\r\nTo: Sam <sam@example.com>, bob@example.com\r\nCc: carl@example.com\r\nSubject: =?iso-8859-1?q?R=E9union_=E0_Montr=E9al?=\r\nDate: Tue, 10 Nov 2026 07:00:00 -0500\r\nMessage-ID: <m2@example.com>\r\nIn-Reply-To: <m1@example.com>\r\nReferences: <m0@example.com> <m1@example.com>\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"b1\"\r\n\r\n--b1\r\nContent-Type: multipart/alternative; boundary=\"b2\"\r\n\r\n--b2\r\nContent-Type: text/plain; charset=iso-8859-1\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nBonjour,\r\nLa r=E9union est =E0 10 h.\r\n--b2\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Bonjour,<br>La r\u{e9}union est \u{e0} 10 h.</p>\r\n--b2--\r\n--b1\r\nContent-Type: application/pdf; name=\"plan =?utf-8?q?=C3=A9t=C3=A9?=.pdf\"\r\nContent-Disposition: attachment; filename=\"plan.pdf\"\r\nContent-Transfer-Encoding: base64\r\n\r\nJVBERi0xLjQK\r\n--b1--\r\n";

    #[test]
    fn reads_a_message() {
        let p = parse(RICH.as_bytes());
        let s = &p.summary;
        assert_eq!((s.subject.as_str(), s.from_name.as_str(), s.from.as_str()), ("Réunion à Montréal", "Ann Départ", "ann@example.com"));
        assert_eq!((s.to.as_str(), p.cc.as_str()), ("Sam <sam@example.com>, bob@example.com", "carl@example.com"));
        assert_eq!((s.date, s.message_id.as_str()), (1_794_312_000, "m2@example.com"));
        assert_eq!(s.references, ["m0@example.com", "m1@example.com"]);
        assert_eq!(p.text, "Bonjour,\nLa réunion est à 10 h.");
        assert!(!p.from_html && s.attachments);
        assert_eq!(p.attachments, [Attachment { name: "plan.pdf".into(), kind: "application/pdf".into(), size: 9, index: 0 }]);
        assert_eq!(attachment(RICH.as_bytes(), 0).as_deref(), Some(b"%PDF-1.4\n".as_slice()));
        assert_eq!(attachment(RICH.as_bytes(), 1), None);
        // les en-têtes seuls donnent la même ligne de liste
        let head = RICH.split("\r\n\r\n").next().unwrap();
        assert_eq!(summary(format!("{head}\r\n\r\n").as_bytes()), Summary { size: 0, ..s.clone() });
    }

    #[test]
    fn html_only_and_broken_messages() {
        let html = "From: news@example.com\r\nSubject: Hello\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<html><body><h1>Title</h1><p>One &amp; two<br>three</p><script>alert(1)</script><img src=\"http://tracker.example/x.png\"><a href=\"https://example.com\">link</a></body></html>";
        let p = parse(html.as_bytes());
        assert_eq!(p.text, "Title\n\nOne & two\nthree\n\nlink (https://example.com)");
        assert!(p.from_html);
        assert!(!p.text.contains("alert") && !p.text.contains("<p>"), "{}", p.text);
        // n'importe quoi ne fait rien planter
        assert_eq!(parse(b"").text, "");
        let odd = parse(b"\xff\xfe not a message at all");
        assert_eq!(odd.summary.subject, "");
        assert_eq!(summary(b"Subject: only this\r\n\r\n").subject, "only this");
    }

    /// A message of several parts, each one its headers and its text.
    fn parts(kind: &str, list: &[&str]) -> String {
        let inside: String = list.iter().map(|p| format!("--{kind}\r\n{p}\r\n")).collect();
        format!("Content-Type: multipart/{kind}; boundary={kind}\r\n\r\n{inside}--{kind}--\r\n")
    }

    const PHOTO: &str =
        "Content-Type: image/jpeg; name=\"IMG 1.jpg\"\r\nContent-Disposition: inline; filename=\"IMG 1.jpg\"\r\nContent-Transfer-Encoding: base64\r\n\r\nQUJD";
    const TEXT: &str = "Content-Type: text/plain\r\n\r\nLook at this";
    const PDF: &str = "Content-Type: application/pdf\r\nContent-Disposition: attachment; filename=plan.pdf\r\n\r\n%PDF";
    const PAGE: &str = "Content-Type: text/html\r\n\r\n<p>See <a href=\"https://example.com\">link</a></p>";

    /// A photo put among the text is a file of the message, wherever it is.
    #[test]
    fn a_photo_among_the_text_is_listed() {
        let list = |raw: &str| {
            let p = parse(raw.as_bytes());
            let files: Vec<(String, usize, Vec<u8>)> =
                p.attachments.iter().map(|a| (a.name.clone(), a.size, attachment(raw.as_bytes(), a.index).unwrap())).collect();
            assert_eq!(attachment(raw.as_bytes(), files.len()), None);
            assert!(p.summary.attachments);
            (p.text, files)
        };
        let photo = || ("IMG 1.jpg".to_string(), 3, b"ABC".to_vec());
        let plan = || ("plan.pdf".to_string(), 4, b"%PDF".to_vec());
        assert_eq!(list(&parts("mixed", &[TEXT, PHOTO])), ("Look at this".into(), vec![photo()]));
        assert_eq!(list(&parts("mixed", &[PHOTO, TEXT])), ("Look at this".into(), vec![photo()]));
        assert_eq!(list(&parts("mixed", &[TEXT, PHOTO, PDF])), ("Look at this".into(), vec![photo(), plan()]));
        assert_eq!(list(&parts("mixed", &[PDF, TEXT, PHOTO])).1, [plan(), photo()]);
        // the whole message is a photo
        assert_eq!(list(PHOTO), (String::new(), vec![photo()]));
        // no word about how to show it, no name: the extension says what it is
        let bare = "Content-Type: image/PNG\r\n\r\nxyz";
        assert_eq!(list(&parts("mixed", &[TEXT, bare])).1, [("attachment.png".to_string(), 3, b"xyz".to_vec())]);
        // a text and a page, then a photo; a page and its picture; an iPhone's page: once each
        assert_eq!(list(&parts("mixed", &[&parts("alternative", &[TEXT, PAGE]), PHOTO])).1, [photo()]);
        assert_eq!(list(&parts("related", &[PAGE, PHOTO])).1, [photo()]);
        assert_eq!(list(&parts("alternative", &[TEXT, &parts("mixed", &[PAGE, PHOTO, PAGE])])), ("Look at this".into(), vec![photo()]));
        // an attached message is one file, whatever it holds
        let inside = format!("Content-Type: message/rfc822\r\n\r\nSubject: in\r\n{}", parts("related", &[TEXT, PHOTO]));
        let p = parse(parts("mixed", &[TEXT, &inside, PDF]).as_bytes());
        assert_eq!(p.attachments.iter().map(|a| a.name.as_str()).collect::<Vec<_>>(), ["message.eml", "plan.pdf"]);
    }

    /// Each part is read in its own way: a page beside something else keeps its links, and stands in for an empty text.
    #[test]
    fn a_page_is_read_whatever_is_beside_it() {
        let read = |raw: String| {
            let p = parse(raw.as_bytes());
            (p.text, p.from_html)
        };
        let page = || "See link (https://example.com)".to_string();
        let footer = "Content-Type: text/plain\r\n\r\nThe list";
        assert_eq!(read(parts("mixed", &[PAGE, footer])), (format!("{}\n\nThe list", page()), true));
        assert_eq!(read(parts("mixed", &[PAGE, PHOTO])), (page(), true));
        assert_eq!(read(parts("mixed", &[PAGE, PHOTO, PAGE])), (format!("{}\n\n{}", page(), page()), true));
        assert_eq!(read(parts("mixed", &[TEXT, footer])), ("Look at this\nThe list".into(), false));
        // a text version that says nothing, and one that says something
        for nothing in ["", " \r\n\r\n\t", "\u{a0}\r\n\u{200b}\u{feff}\u{200c}"] {
            let empty = format!("Content-Type: text/plain; charset=utf-8\r\n\r\n{nothing}");
            assert_eq!(read(parts("alternative", &[&empty, PAGE])), (page(), true), "{nothing:?}");
            assert_eq!(read(parts("mixed", &[&parts("alternative", &[&empty, PAGE]), footer])), (format!("{}\n\nThe list", page()), true));
            let (text, from_html) = read(parts("mixed", &[&empty, PHOTO]));
            assert!(text.trim_matches(['\u{200b}', '\u{feff}', '\u{200c}']).trim().is_empty() && !from_html, "{text:?}");
        }
        assert_eq!(read(parts("alternative", &[TEXT, PAGE])), ("Look at this".into(), false));
        assert_eq!(read(parts("alternative", &[PAGE])), (page(), true));
        assert_eq!(read(parts("mixed", &[&parts("alternative", &[TEXT, PAGE]), footer])), ("Look at this\nThe list".into(), false));
    }

    #[test]
    fn dates() {
        assert_eq!(parse_internal_date("10-Nov-2026 12:00:05 +0000"), Some(1_794_312_005));
        assert_eq!(parse_internal_date(" 9-Nov-2026 08:30:00 -0500"), Some(1_794_231_000));
        assert_eq!(parse_internal_date("01-Jan-1970 01:00:00 +0100"), Some(0));
        for bad in ["nonsense", "99-Nov-2026 00:00:00 +0000", "01-Jan-9223372036854775807 00:00:00 +0000", "01-Jan-2026 99:99:99", "01-Jan-2026 1:1:1 é0000"] {
            assert!(parse_internal_date(bad).is_none_or(|t| t < 2_000_000_000), "{bad}");
        }
        assert_eq!(rfc5322_date(1_794_312_000), "Tue, 10 Nov 2026 12:00:00 +0000");
        assert_eq!(rfc5322_date(0), "Thu, 01 Jan 1970 00:00:00 +0000");
        assert_eq!(rfc5322_date(951_782_400), "Tue, 29 Feb 2000 00:00:00 +0000");
    }

    #[test]
    fn names_with_accents_are_written_both_ways_and_domains_as_servers_know_them() {
        let draft = Draft {
            from: "sam@exemple.com".into(),
            to: "Zoé <zoe@café.example>, bob@example.com".into(),
            text: "x".into(),
            files: vec![("été 100%.pdf".into(), b"abc".to_vec()), ("plan.pdf".into(), b"def".to_vec())],
            ..Draft::default()
        };
        let raw = build(&draft, 1_794_312_000, 7);
        let text = String::from_utf8(raw.clone()).unwrap();
        assert!(text.contains(" filename*=UTF-8''%C3%A9t%C3%A9%20100%25.pdf\r\n") && text.contains(" filename=\"=?UTF-8?B?"), "{text}");
        assert!(text.contains(" filename=\"plan.pdf\"\r\n"), "{text}");
        assert!(text.contains("<zoe@xn--caf-dma.example>") && text.is_ascii(), "{text}");
        // read back: the names as they were
        let names: Vec<String> = parse(&raw).attachments.into_iter().map(|a| a.name).collect();
        assert_eq!(names, ["été 100%.pdf", "plan.pdf"]);
        assert_eq!((on_the_wire("a@b.c"), on_the_wire("odd")), ("a@b.c".into(), "odd".into()));
        // (a name of 120 characters from Asia does not make a line too long for a server)
        let long = Draft { files: vec![(format!("{}.pdf", "計".repeat(110)), vec![])], ..draft };
        assert!(String::from_utf8(build(&long, 0, 0)).unwrap().lines().all(|l| l.len() < 998));
    }

    #[test]
    fn recipients() {
        assert_eq!(addresses("ann@example.com"), ["ann@example.com"]);
        assert_eq!(
            addresses(" Ann Example <ann@example.com>; \"Bob, Jr\" <bob@example.co.uk> ,carl@x.org,"),
            ["ann@example.com", "bob@example.co.uk", "carl@x.org"]
        );
        for bad in ["ann", "ann@", "@example.com", "ann@example", "ann @example.com", "ann@example.com, oops", "ann@.com", "a<b@example.com"] {
            assert!(addresses(bad).is_empty(), "{bad}");
        }
        assert!(addresses("").is_empty());
        // a comma is missing, a quotation mark is not closed: nobody is left out in silence
        for bad in [
            "Ann <ann@x.com> Bob <bob@y.com>",
            "<ann@x.com> bob@y.com",
            "ann@x.com <bob@y.com>",
            "\"Ann <ann@x.com>, bob@y.com",
            "Ann 5\" <ann@x.com>, bob@y.com",
            "Ann <ann@x.com> (work)",
        ] {
            assert!(addresses(bad).is_empty(), "{bad}");
        }
        assert_eq!(addresses("\"A <b>\" <a@x.com>, ann@x.com <Ann@X.com>; <c@x.com> , d @ home <d@x.com>"), ["a@x.com", "Ann@X.com", "c@x.com", "d@x.com"]);
        // (as Outlook writes the ones without a name)
        assert_eq!(addresses("'ann@x.com' <ann@x.com>; Bob O'Neil <bob@x.com>"), ["ann@x.com", "bob@x.com"]);
        assert!(addresses("'ann@x.com' <bob@x.com>").is_empty());
        assert_eq!(addresses_lenient("ann@x.com, Printers"), ["ann@x.com"]);
    }

    /// Whatever the name, a person written in an address field is that person, and leaves the next one alone.
    #[test]
    fn a_person_in_an_address_field() {
        for name in ["Dupont, Jean", "a; b", "Ann 5\"", "A <b>", "x@y", "x@evil.com, Bob", "Zoé", "\"", "<>", "", " Ann  Example "] {
            let who = person(name, "a@b.com");
            assert_eq!(addresses(&who), ["a@b.com"], "{who}");
            assert_eq!(addresses(&format!("{who}, bob@y.com")), ["a@b.com", "bob@y.com"], "{who}");
            // and is written once in the message, without doubled quotation marks
            let draft = Draft { from: "sam@x.com".into(), to: who.clone(), ..Draft::default() };
            assert_eq!(parse(&build(&draft, 0, 1)).summary.to, who);
        }
        assert_eq!((person("Zoé", "a@b.com"), person("Dupont, Jean", "a@b.com")), ("Zoé <a@b.com>".into(), "\"Dupont, Jean\" <a@b.com>".into()));
        assert_eq!((person("", "a@b.com"), person("Printers", "")), ("a@b.com".into(), "Printers".into()));
        assert_eq!((last_person("ann@x.com, bo"), last_person("\"Dupont, Je"), last_person("a@b.c; \"D, J\" <j@x.com>"), last_person("")), (10, 0, 6, 0));
    }

    /// A copy kept for oneself holds the fields as they were typed, unfinished addresses included.
    #[test]
    fn a_draft_keeps_unfinished_addresses() {
        let draft = |field: &str| Draft { from: "sam@x.com".into(), to: field.into(), cc: field.into(), bcc: field.into(), ..Draft::default() };
        for (typed, back) in [
            ("ann@example.com, bob", "ann@example.com, bob"),
            ("bob", "bob"),
            ("Zoé", "Zoé"),
            ("Zoé <zoe@x.com>, Zoé Dupo", "Zoé <zoe@x.com>, Zoé Dupo"),
            ("Ann <ann@x.com> Bob <bob@y.com>", "Ann <ann@x.com> Bob <bob@y.com>"),
            ("Ann <ann@x", "Ann <ann@x"),
            ("ann@", "ann@"),
            ("ann@example.com, , ;", "ann@example.com"),
        ] {
            let p = parse(&build_kept(&draft(typed), 7, 9));
            assert_eq!((p.summary.to.as_str(), p.cc.as_str(), p.bcc.as_str()), (back, back, back), "{typed}");
            let sent = String::from_utf8(build(&draft(typed), 7, 9)).unwrap();
            assert!(!sent.contains("Bcc"), "{sent}");
        }
        // a list pasted without its commas, and one after a quotation mark that is not closed, are whole
        let list: Vec<String> = (0..120).map(|k| format!("person{k}@example.com")).collect();
        for typed in [list.join(" "), format!("\"Ann <ann@x.com>, {}", list.join(", "))] {
            let raw = build_kept(&draft(&typed), 7, 9);
            assert_eq!((parse(&raw).summary.to, parse(&raw).cc), (typed.clone(), typed));
            assert!(String::from_utf8(raw).unwrap().lines().all(|l| l.len() < 998));
        }
        for empty in ["", " , ;", "<>"] {
            let kept = String::from_utf8(build_kept(&draft(empty), 7, 9)).unwrap();
            assert!(!kept.contains("Cc:") && !kept.contains("Bcc:"), "{kept}");
        }
        // (a name of one's own that looks like an address changes nothing to who writes)
        let own = Draft { from_name: "sam@old.com".into(), from: "sam@x.com".into(), ..Draft::default() };
        assert!(String::from_utf8(build(&own, 0, 1)).unwrap().starts_with("From: \"sam@old.com\" <sam@x.com>\r\n"));
    }

    #[test]
    fn writes_what_it_can_read_back() {
        let draft = Draft {
            from_name: "Sam Élan".into(),
            from: "sam@example.com".into(),
            to: "Ann Départ <ann@example.com>, bob@example.com".into(),
            cc: "carl@example.com".into(),
            bcc: "secret@example.com".into(),
            subject: "Été à Montréal : le plan, les dates et tout ce qu'il faut savoir avant de partir".into(),
            text: "Bonjour,\n\nVoici le plan. Une très longue ligne suit pour vérifier qu'elle n'est pas coupée n'importe comment quand elle dépasse la largeur permise.\n\nSam".into(),
            in_reply_to: "m2@example.com".into(),
            references: vec!["m0@example.com".into(), "m1@example.com".into()],
            files: vec![("plan été.txt".into(), b"du contenu".to_vec()), ("data.bin".into(), (0..=255u8).collect())],
        };
        let raw = build(&draft, 1_794_312_000, 0xabc);
        let text = String::from_utf8(raw.clone()).unwrap();
        // rien que de l'ASCII, des lignes courtes, pas de copie cachée
        assert!(text.is_ascii() && text.lines().all(|l| l.len() <= 78), "{text}");
        assert!(!text.contains("secret@example.com") && text.contains("Date: Tue, 10 Nov 2026 12:00:00 +0000") && text.contains("User-Agent: Plume Mail"));
        let p = parse(&raw);
        assert_eq!(
            (p.summary.subject.as_str(), p.summary.from_name.as_str(), p.summary.from.as_str()),
            (draft.subject.as_str(), "Sam Élan", "sam@example.com")
        );
        assert_eq!(
            (p.summary.to.as_str(), p.cc.as_str(), p.summary.date),
            ("Ann Départ <ann@example.com>, bob@example.com", "carl@example.com", 1_794_312_000)
        );
        assert_eq!(p.summary.references, ["m0@example.com", "m1@example.com", "m2@example.com"]);
        assert_eq!(p.text, draft.text);
        assert_eq!(p.attachments.iter().map(|a| (a.name.as_str(), a.size)).collect::<Vec<_>>(), [("plan été.txt", 10), ("data.bin", 256)]);
        assert_eq!(attachment(&raw, 1).unwrap(), (0..=255u8).collect::<Vec<_>>());
        assert!(p.summary.message_id.ends_with("@example.com") && p.summary.message_id.contains("abc"));
        // un message simple part tel quel
        let simple = build(
            &Draft { from: "sam@example.com".into(), to: "ann@example.com".into(), subject: "Hi".into(), text: "Hello\nthere".into(), ..Draft::default() },
            0,
            1,
        );
        let simple = String::from_utf8(simple).unwrap();
        assert!(
            simple.contains("Content-Transfer-Encoding: 7bit\r\n\r\nHello\r\nthere\r\n")
                && simple.starts_with("From: sam@example.com\r\nTo: ann@example.com\r\nSubject: Hi\r\n"),
            "{simple}"
        );
    }

    /// La copie gardée pour soi (Brouillons, Envoyés) se souvient de la copie cachée ; celle qui part, jamais.
    #[test]
    fn the_kept_copy_remembers_bcc() {
        let draft = Draft {
            from: "sam@example.com".into(),
            to: "ann@example.com".into(),
            bcc: "Zoé Secret <zoe@example.com>, \"Bob\r\nX-Evil: 1\" <bob@example.com>".into(),
            subject: "Hi".into(),
            text: "Hello".into(),
            ..Draft::default()
        };
        let (sent, kept) = (build(&draft, 7, 9), build_kept(&draft, 7, 9));
        let kept_text = String::from_utf8(kept.clone()).unwrap();
        assert!(!String::from_utf8(sent.clone()).unwrap().contains("zoe@") && kept_text.contains("\r\nBcc: "), "{kept_text}");
        assert!(!kept_text.lines().any(|l| l.starts_with("X-Evil")), "{kept_text}");
        // même message autrement : même identifiant, pour que la copie d'Envoyés soit bien celle qui est partie
        assert_eq!(parse(&sent).summary.message_id, parse(&kept).summary.message_id);
        assert_eq!(parse(&kept).bcc, "Zoé Secret <zoe@example.com>, Bob X-Evil: 1 <bob@example.com>");
        assert_eq!(parse(&sent).bcc, "");
        // sans copie cachée, les deux sont identiques
        let plain = Draft { bcc: String::new(), ..draft };
        assert_eq!(build(&plain, 7, 9), build_kept(&plain, 7, 9));
    }

    #[test]
    fn conversations_people_and_folding() {
        let m = |uid: u32, id: &str, refs: &[&str]| Summary {
            uid,
            message_id: id.into(),
            references: refs.iter().map(|r| r.to_string()).collect(),
            ..Summary::default()
        };
        // du plus récent au plus ancien : deux réponses à un message absent du dossier, une réponse à une réponse
        let list = [m(9, "c@x", &["a@x", "b@x"]), m(8, "z@x", &[]), m(7, "b@x", &["a@x"]), m(6, "", &[]), m(5, "d@x", &["root@x"]), m(4, "e@x", &["root@x"])];
        assert_eq!(threads(&list), [0, 1, 0, 2, 3, 3]);
        assert!(threads(&[]).is_empty());
        assert_eq!(
            people_in("Ann Départ <ann@example.com>, \"Bob, Jr\" <bob@example.com>; carl@x.org, oops"),
            [("Ann Départ".to_string(), "ann@example.com".to_string()), ("Bob, Jr".into(), "bob@example.com".into()), ("".into(), "carl@x.org".into())]
        );
        assert_eq!(addresses_lenient("ann@example.com, bo"), ["ann@example.com"]);
        assert_eq!(fold("Réunion À MONTRÉAL ñ"), "reunion a montreal n");
    }

    #[test]
    fn names_of_attachments_are_safe() {
        for (given, safe) in [
            ("plan.pdf", "plan.pdf"),
            ("../../Startup/run.bat", "run.bat"),
            ("C:\\Windows\\system32\\x.dll", "x.dll"),
            ("\\\\server\\share\\x.txt", "x.txt"),
            ("a:b.txt", "a_b.txt"),
            ("note.txt:hidden.exe", "note.txt_hidden.exe"),
            ("CON", "_CON"),
            ("nul.txt", "_nul.txt"),
            ("Com1 .log", "_Com1 .log"),
            ("lpt9", "_lpt9"),
            ("COM10.txt", "COM10.txt"),
            ("..", "attachment"),
            ("", "attachment"),
            ("a\r\nb.txt", "a b.txt"),
            ("trailing. . ", "trailing"),
            ("invoice\u{202e}fdp.exe", "invoicefdp.exe"),
            ("photo.jpg                                                    .exe", "photo.jpg .exe"),
            ("photo.jpg.exe", "photo.jpg.exe"),
        ] {
            assert_eq!(file_name(given), safe, "{given:?}");
        }
        let long = file_name(&format!("{}.pdf.exe", "é".repeat(400)));
        assert!(long.ends_with(".exe") && long.chars().count() <= 120, "{long}");
        assert!(can_run("a.pdf.EXE") && can_run("x.lnk") && can_run("macro.docm") && !can_run("a.exe.pdf") && !can_run("exe"));
        for ext in ["msc", "diagcab", "jnlp", "rdp", "wsc", "sct", "ppam", "msixbundle", "appxbundle", "appref-ms"] {
            assert!(can_run(&format!("invoice.{ext}")) && can_run(&format!("INVOICE.{}", ext.to_uppercase())), "{ext}");
        }
        assert!(!["pdf", "docx", "xlsx", "jpg", "zip"].iter().any(|ext| can_run(&format!("a.{ext}"))));
    }

    #[test]
    fn links_that_ask_to_write() {
        let m = mailto("mailto:ann@example.com?subject=R%C3%A9union%20demain&body=Bonjour,%0D%0AOui&cc=bob@example.com").unwrap();
        assert_eq!(
            (m.to.as_str(), m.cc.as_str(), m.subject.as_str(), m.body.as_str()),
            ("ann@example.com", "bob@example.com", "Réunion demain", "Bonjour,\nOui")
        );
        assert_eq!(mailto("MAILTO:").unwrap(), Mailto::default());
        // rien de caché ni de joint, pas de retour à la ligne dans l'objet
        let m = mailto("mailto:a@b.co?bcc=evil@x.co&attach=C:/secret.txt&attachment=x&subject=a%0D%0ABcc:%20e@x.co&to=c@d.co").unwrap();
        assert_eq!((m.to.as_str(), m.cc.as_str(), m.subject.as_str(), m.body.as_str()), ("a@b.co, c@d.co", "", "a Bcc: e@x.co", ""));
        for other in ["http://x", "--background", "", "mail", "mailto", "é€mailto:"] {
            assert_eq!(mailto(other), None, "{other}");
        }
        crate::fuzz::run(0.3, |rng| {
            let _ = mailto(&String::from_utf8_lossy(&rng.mangle("mailto:a@b.co?subject=%C3%A9&body=%0D%0A%zz".as_bytes())));
        });
    }

    #[test]
    fn nothing_received_can_add_a_header() {
        // un objet, un nom, un identifiant qui cachent un retour à la ligne : la réponse n'en hérite pas
        let raw = "From: =?utf-8?q?Ann=0D=0ABcc:_evil=40example.com?= <ann@example.com>\r\nSubject: =?utf-8?b?SGkNCkJjYzogZXZpbEBleGFtcGxlLmNvbQ==?=\r\nMessage-ID: <a\tb@x>\r\nTo: =?utf-8?q?Bob,_x=40evil.example?= <bob@example.com>\r\n\r\nHi\r\n";
        let p = parse(raw.as_bytes());
        assert_eq!(p.summary.subject, "Hi Bcc: evil@example.com");
        assert!(!p.summary.from_name.contains(['\r', '\n']), "{:?}", p.summary.from_name);
        // la virgule d'un nom n'en fait pas un second destinataire
        assert_eq!(addresses(&p.summary.to), ["bob@example.com"], "{}", p.summary.to);
        let draft = Draft {
            from: "sam@example.com".into(),
            from_name: "Sam\r\nX-Evil: 1, \"x\" <y@z.q>".into(),
            to: format!("{} <{}>", p.summary.from_name.replace(',', ""), p.summary.from),
            subject: "a\r\nX-Evil: 1".into(),
            in_reply_to: "x>\r\nX-Evil: 1".into(),
            references: vec!["y>\r\nX-Evil: 1".into()],
            files: vec![("a\"\r\nX-Evil: 1.txt".into(), vec![1])],
            text: "one\rtwo\r\n.\r\nthree".into(),
            ..Draft::default()
        };
        let built = String::from_utf8(build(&draft, 0, 1)).unwrap();
        assert!(!built.lines().any(|l| l.starts_with("X-Evil") || l.starts_with("Bcc:")), "{built}");
        assert!(!built.replace("\r\n", "").contains(['\r', '\n']), "{built:?}");
    }

    #[test]
    fn replies() {
        assert_eq!(subject_with("Re:", "Hello"), "Re: Hello");
        assert_eq!(subject_with("Re:", "RE: Hello"), "RE: Hello");
        assert_eq!(subject_with("Fwd:", " Re: Hello "), "Fwd: Re: Hello");
        assert_eq!(quote("Ann", "2026-11-10 07:00", "Hi\n\nBye"), "\n\nAnn, 2026-11-10 07:00:\n> Hi\n>\n> Bye\n");
    }
}

/// Des messages hostiles : abîmés au hasard, immenses, emboîtés. Rien ne panique, rien ne traîne.
#[cfg(test)]
mod hostile {
    use super::*;
    use crate::fuzz;
    use std::time::{Duration, Instant};

    const SEED: &str = "From: =?utf-8?b?QW5uIETDqXBhcnQ=?= <ann@example.com>\r\nTo: a@b.c, \"x, y\" <d@e.f>\r\nSubject: =?iso-8859-1?q?R=E9union?=\r\nDate: Tue, 10 Nov 2026 07:00:00 -0500\r\nMessage-ID: <m2@x>\r\nReferences: <m0@x> <m1@x>\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"b1\"\r\n\r\n--b1\r\nContent-Type: text/html; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n<html><head><title>x</title></head><body><a href=3D\"https://e.com/?a=3Db\">l</a><pre>a  &amp;</pre>\r\n--b1\r\nContent-Type: message/rfc822\r\n\r\nSubject: in\r\nContent-Type: multipart/alternative; boundary=b2\r\n\r\n--b2\r\n\r\nt\r\n--b2--\r\n--b1\r\nContent-Type: application/pdf; name*=utf-8''pl%C3%A9.pdf\r\nContent-Disposition: attachment; filename*0=\"a\"; filename*1=\"b.pdf\"\r\nContent-Transfer-Encoding: base64\r\n\r\nJVBERi0xLjQK\r\n--b1--\r\n";

    /// Tout ce que l'application fait d'un message reçu.
    fn use_it(raw: &[u8]) {
        let p = parse(raw);
        let _ = summary(raw);
        for a in &p.attachments {
            assert!(!a.name.is_empty() && !a.name.contains(['/', '\\', ':', '\0', '\n', '\u{202e}']), "{:?}", a.name);
            let _ = attachment(raw, a.index);
        }
        assert!(p.text.len() <= TEXT_MAX + 16 && !p.summary.subject.contains(['\r', '\n']));
        let _ = threads(std::slice::from_ref(&p.summary));
        let reply = Draft {
            from: "sam@example.com".into(),
            to: p.reply_to.clone(),
            cc: p.summary.to.clone(),
            subject: subject_with("Re:", &p.summary.subject),
            text: quote(&p.summary.from_name, "x", &p.text.chars().take(2000).collect::<String>()),
            in_reply_to: p.summary.message_id.clone(),
            references: p.summary.references.clone(),
            ..Draft::default()
        };
        let built = build(&reply, p.summary.date, 1);
        let head = String::from_utf8_lossy(&built).split("\r\n\r\n").next().unwrap_or_default().to_string();
        for l in head.lines().filter(|l| !l.starts_with(' ')) {
            assert!(
                [
                    "From: ",
                    "To: ",
                    "Cc: ",
                    "Subject: ",
                    "Date: ",
                    "Message-ID: ",
                    "In-Reply-To: ",
                    "References: ",
                    "MIME-Version: ",
                    "User-Agent: ",
                    "Content-"
                ]
                .iter()
                .any(|k| l.starts_with(k)),
                "{l:?}"
            );
        }
    }

    #[test]
    fn random_and_mangled_messages() {
        let n = fuzz::run(2.5, |rng| {
            let size = rng.below(600);
            let noise = rng.bytes(size);
            use_it(&noise);
            let mut raw = SEED.as_bytes().to_vec();
            for _ in 0..1 + rng.below(4) {
                raw = rng.mangle(&raw);
            }
            use_it(&raw);
        });
        assert!(n > 50, "{n}");
    }

    #[test]
    fn huge_and_nested_messages() {
        let mut worst = Duration::ZERO;
        let mut time = |what: &str, raw: &[u8]| {
            let start = Instant::now();
            use_it(raw);
            assert!(start.elapsed() < Duration::from_secs(20), "{what}: {:?}", start.elapsed());
            worst = worst.max(start.elapsed());
        };
        let html = |body: String| format!("Content-Type: text/html\r\n\r\n{body}").into_bytes();
        time("ampersands", &html("&".repeat(1 << 20)));
        time("tags", &html("<".repeat(1 << 20)));
        time("open links", &html("<a href='x".repeat(100_000)));
        time("quotes", &html("<a \"><b>".repeat(60_000)));
        time("comments", &html("<!-- <!-- ".repeat(80_000)));
        time("blockquotes", &html("<blockquote>".repeat(80_000)));
        time("spaces", &html(format!("<pre>{}", " <br> ".repeat(100_000))));
        time("titles", &html("<title><p>".repeat(80_000)));
        time("one long line", &html("x".repeat(8 << 20)));
        let mut nested = String::new();
        for i in 0..20_000 {
            nested.push_str(&format!("Content-Type: multipart/mixed; boundary=b{i}\r\n\r\n--b{i}\r\n"));
        }
        time("nested parts", nested.as_bytes());
        time("nested messages", "Content-Type: message/rfc822\r\n\r\n".repeat(30_000).as_bytes());
        time(
            "many parts",
            format!(
                "Content-Type: multipart/mixed; boundary=b\r\n\r\n{}",
                "--b\r\nContent-Disposition: attachment; filename=x.exe\r\n\r\na\r\n".repeat(30_000)
            )
            .as_bytes(),
        );
        time("many recipients", format!("To: {}\r\n\r\nx", "a@b.c, ".repeat(100_000)).as_bytes());
        time("many references", format!("References: {}\r\n\r\nx", "<a@b>\r\n ".repeat(50_000)).as_bytes());
        time("many headers", "X-A: b\r\n".repeat(100_000).as_bytes());
        time("encoded subject", format!("Subject: {}\r\n\r\nx", "=?utf-8?q?=0D=0A?= ".repeat(50_000)).as_bytes());
    }
}
