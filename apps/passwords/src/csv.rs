//! Importing the CSV files that browsers and other vaults export: Chrome, Edge, Brave, Opera, Firefox, Bitwarden,
//! KeePass and KeePassXC, LastPass, 1Password, Dashlane, Proton Pass, NordPass, Plume Web. The columns are found by their
//! names, whatever their order; what a column holds that has no place here goes to the notes, under its name.

use crate::{
    i18n::tr,
    vault::{Entry, Kind},
};
use windows::Win32::Globalization::{MB_ERR_INVALID_CHARS, MultiByteToWideChar};
use zeroize::Zeroizing;

/// The text of a file: UTF-8, UTF-16 with its mark, or else the code page of the PC (`page`, 0: Windows' own), which
/// some spreadsheets and older programs write. None: it is none of them whole; a guess would change passwords.
pub fn text_of(bytes: &[u8], page: u32) -> Option<Zeroizing<String>> {
    if let Ok(s) = std::str::from_utf8(bytes) {
        return Some(Zeroizing::new(s.to_string()));
    }
    let wide = |of: fn([u8; 2]) -> u16| {
        let (units, rest) = bytes[2..].as_chunks::<2>();
        let s = char::decode_utf16(units.iter().map(|c| of(*c))).collect::<Result<String, _>>();
        s.ok().filter(|_| rest.is_empty()).map(Zeroizing::new)
    };
    match bytes {
        [0xff, 0xfe, ..] => return wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => return wide(u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, ..] => return None,
        _ => {}
    }
    // letters whole in UTF-8 beside some that are not: a damaged UTF-8 file
    let (whole, broken) = bytes.utf8_chunks().fold((0, 0), |(w, b), c| {
        let accents = c.valid().chars().filter(|c| !c.is_ascii()).count();
        (w + accents, b + usize::from(!c.invalid().is_empty()))
    });
    if whole > 0 && whole >= broken {
        return None;
    }
    // SAFETY: both calls get slices that live through them; the second writes at most the length asked by the first.
    let units = unsafe {
        let n = MultiByteToWideChar(page, MB_ERR_INVALID_CHARS, bytes, None);
        let mut units = Zeroizing::new(vec![0u16; usize::try_from(n).ok()?]);
        if n == 0 || MultiByteToWideChar(page, MB_ERR_INVALID_CHARS, bytes, Some(&mut units)) != n {
            return None;
        }
        units
    };
    String::from_utf16(&units).ok().map(Zeroizing::new)
}

/// The rows and cells of a CSV text (quotes, doubled quotes, separators and line breaks inside quotes). `sep`: what is
/// between two cells. `backslash`: inside quotes, `\"` is a quote and `\\` a backslash. None: the text ends inside quotes,
/// so its last cells are not to be trusted.
fn rows(s: &str, sep: char, backslash: bool) -> Option<Vec<Vec<String>>> {
    let (mut rows, mut row, mut cell, mut quoted) = (vec![], vec![], String::new(), false);
    let mut it = s.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = it.next() {
        match (quoted, c) {
            (true, '\\') if backslash && matches!(it.peek(), Some('"' | '\\')) => cell.extend(it.next()),
            (true, '"') if it.peek() == Some(&'"') => {
                cell.push('"');
                it.next();
            }
            (true, '"') => quoted = false,
            (true, c) => cell.push(c),
            // (a quote opens a cell; further in, it is a character of the cell)
            (false, '"') if cell.trim().is_empty() => quoted = true,
            (false, c) if c == sep => row.push(std::mem::take(&mut cell)),
            (false, '\r') => {}
            (false, '\n') => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            (false, c) => cell.push(c),
        }
    }
    if quoted {
        return None;
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows.retain(|r| !(r.len() == 1 && r[0].trim().is_empty()));
    Some(rows)
}

/// What is between the cells: a comma, or what a spreadsheet puts when it saves the file again (a semicolon where the comma
/// is in the numbers, as in French or German; a tab). The first line, the names of the columns, tells.
fn separator(text: &str) -> char {
    let head = text.lines().next().unwrap_or_default();
    [',', ';', '\t'].into_iter().find(|c| head.contains(*c)).unwrap_or(',')
}

/// KeePass writes a quote as `\"` and a backslash as `\\`, unlike every other program: its file is known by its columns.
fn is_keepass(text: &str) -> bool {
    let head = rows(text.lines().next().unwrap_or_default(), ',', false).and_then(|mut r| r.pop()).unwrap_or_default();
    ["Account", "Login Name", "Password", "Web Site"].iter().all(|n| head.iter().any(|h| h == n))
}

/// The host of an address, without "www." (a title for entries that have none).
pub fn host_of(u: &str) -> String {
    let rest = u.split_once("://").map_or(u, |(_, r)| r);
    let h = rest.split(['/', '?', '#']).next().unwrap_or("");
    let h = h.rsplit_once('@').map_or(h, |(_, h)| h);
    h.trim_start_matches("www.").to_ascii_lowercase()
}

pub struct Imported {
    pub entries: Vec<Entry>,
    pub folders: Vec<String>,
    /// Rows left out (no password, no 2FA key and no notes).
    pub skipped: usize,
}

/// Columns that say nothing of use to a person (dates, numbers of the program that wrote the file).
const TECHNICAL: [&str; 21] = [
    "httprealm",
    "formactionorigin",
    "guid",
    "id",
    "uuid",
    "timecreated",
    "timelastused",
    "timepasswordchanged",
    "reprompt",
    "archived",
    "createtime",
    "modifytime",
    "created",
    "modified",
    "last modified",
    "icon",
    "lastused",
    "last used",
    "autofill",
    "shared",
    "deleted",
];

/// Why nothing is taken from a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The columns are not those of a password file.
    Columns,
    /// It ends inside quotes: cut, or not written as a CSV file is.
    Damaged,
}

/// The entries of a password CSV.
pub fn parse(text: &str) -> Result<Imported, Refused> {
    let rows = rows(text, separator(text), is_keepass(text)).ok_or(Refused::Damaged)?;
    let head: Vec<String> = rows.first().ok_or(Refused::Columns)?.iter().map(|h| h.trim().to_ascii_lowercase()).collect();
    // (the first name of the list that the file has)
    let col = |names: &[&str]| names.iter().find_map(|n| head.iter().position(|h| h == n));
    let c_url = col(&["url", "login_uri", "website", "origin", "web site", "uri"]);
    let c_user = col(&["username", "login_username", "user", "login", "user name", "login name", "email"]);
    // Proton Pass has both: the address is the user name of the logins without one
    let c_email = col(&["email"]).filter(|c| Some(*c) != c_user);
    let c_pw = col(&["password", "login_password"]);
    let c_name = col(&["name", "title", "account"]);
    let c_note = col(&["note", "notes", "extra", "comment", "comments"]);
    let c_totp = col(&["login_totp", "totp", "otp", "otpauth", "otpsecret", "otpurl"]);
    let c_folder = col(&["folder", "grouping", "group", "category", "vault"]);
    let c_fav = col(&["favorite", "fav"]);
    let c_type = col(&["type"]);
    let c_tags = col(&["tags"]);
    // Bitwarden's custom fields ("PIN: 1234", one per line): kept in the notes, never dropped
    let c_fields = col(&["fields"]);
    // Bitwarden and Proton Pass put all the addresses of a login in this one cell, separated by commas (a browser's "url"
    // holds one)
    let several_urls = c_url.is_some_and(|i| head[i] == "login_uri") || head.iter().any(|h| h == "vault");
    // what is left has no place of its own here
    let known = [c_url, c_user, c_email, c_pw, c_name, c_note, c_totp, c_folder, c_fav, c_type, c_tags, c_fields];
    let others: Vec<usize> =
        (0..head.len()).filter(|i| !known.contains(&Some(*i)) && !head[*i].is_empty() && !TECHNICAL.contains(&head[*i].as_str())).collect();
    // a password column, or Bitwarden's layout (which also holds notes)
    if c_pw.is_none() && c_type.is_none() {
        return Err(Refused::Columns);
    }
    let get = |r: &Vec<String>, c: Option<usize>| c.and_then(|i| r.get(i)).map(|s| s.trim().to_string()).unwrap_or_default();
    let name_of = |i: usize| rows[0][i].trim().trim_start_matches('\u{feff}');
    let now = crate::vault::now();
    let mut out = Imported { entries: vec![], folders: vec![], skipped: 0 };
    for r in &rows[1..] {
        let kind = match get(r, c_type).to_ascii_lowercase().as_str() {
            "note" | "securenote" | "secure_note" => Kind::Note,
            "card" | "creditcard" | "credit_card" => Kind::Card,
            // (LastPass marks its notes by this address)
            _ if get(r, c_url) == "http://sn" => Kind::Note,
            _ => Kind::Login,
        };
        let mut e = Entry::new(kind);
        e.url = get(r, c_url);
        if e.url == "http://sn" {
            e.url.clear();
        }
        // the first address is the login's; the others are kept in the notes, after what the row has there
        let mut more_urls = String::new();
        if several_urls && e.url.contains(',') {
            let urls: Vec<String> = e.url.split(',').map(str::trim).filter(|u| !u.is_empty()).map(String::from).collect();
            e.url = urls.first().cloned().unwrap_or_default();
            more_urls = urls.get(1..).unwrap_or_default().join("\n");
        }
        e.username = get(r, c_user);
        let mut email = get(r, c_email);
        if e.username.is_empty() {
            e.username = std::mem::take(&mut email);
        }
        // passwords keep their spaces: they are part of them
        e.password = c_pw.and_then(|i| r.get(i)).cloned().unwrap_or_default();
        e.notes = c_note.and_then(|i| r.get(i)).cloned().unwrap_or_default();
        let fields = get(r, c_fields);
        if !fields.is_empty() {
            if !e.notes.is_empty() {
                e.notes += "\n\n";
            }
            e.notes.push_str(&fields);
        }
        e.totp = get(r, c_totp);
        e.folder = get(r, c_folder);
        e.favorite = matches!(get(r, c_fav).as_str(), "1" | "true" | "yes");
        e.tags = get(r, c_tags).split([',', ';']).map(str::trim).filter(|t| !t.is_empty()).map(String::from).collect();
        e.title = get(r, c_name);
        if e.title.is_empty() {
            e.title = host_of(&e.url);
        }
        if e.title.is_empty() {
            e.title = e.username.clone();
        }
        // Firefox's dates (milliseconds)
        if let Some(t) = head.iter().position(|h| h == "timepasswordchanged").and_then(|i| r.get(i)).and_then(|s| s.parse::<u64>().ok()) {
            e.modified = (t / 1000).min(now);
        }
        let useful = match kind {
            // a login with only notes keeps them (a browser's row with only an address and a name is still left out)
            Kind::Login => !e.password.is_empty() || !e.totp.is_empty() || !e.notes.is_empty(),
            _ => !e.notes.is_empty() || !e.title.is_empty(),
        };
        // a key this program makes no codes from (Steam, a counter, other digits) is kept where it can be read
        let key = if e.totp.is_empty() || e.has_code() { String::new() } else { std::mem::take(&mut e.totp) };
        if !useful {
            out.skipped += 1;
            continue;
        }
        if !more_urls.is_empty() {
            if !e.notes.is_empty() {
                e.notes += "\n\n";
            }
            e.notes.push_str(&more_urls);
        }
        let mut more: Vec<String> =
            others.iter().filter_map(|i| Some((*i, r.get(*i)?.trim()))).filter(|(_, v)| !v.is_empty()).map(|(i, v)| format!("{}: {v}", name_of(i))).collect();
        if let (false, Some(i)) = (key.is_empty(), c_totp) {
            more.push(format!("{}: {key}", name_of(i)));
        }
        if !email.is_empty() && email != e.username {
            more.insert(0, email);
        }
        if !more.is_empty() {
            if !e.notes.is_empty() {
                e.notes += "\n\n";
            }
            e.notes.push_str(&more.join("\n"));
        }
        if !e.folder.is_empty() && !out.folders.contains(&e.folder) {
            out.folders.push(e.folder.clone());
        }
        out.entries.push(e);
    }
    Ok(out)
}

/// These items as a CSV file, to move to another program: the columns browsers write and read (name, url, username, password,
/// note), then what other password managers know. What a card holds is written in its note.
pub fn write(entries: &[Entry]) -> Zeroizing<String> {
    let mut out = Zeroizing::new(String::from("name,url,username,password,note,totp,folder,tags,favorite,type\r\n"));
    for e in entries {
        let mut note = Zeroizing::new(String::new());
        for (label, v) in
            [(tr("Cardholder"), &e.card_holder), (tr("Card number"), &e.card_number), (tr("Expires"), &e.card_expiry), (tr("Security code"), &e.card_cvv)]
        {
            if e.kind == Kind::Card && !v.is_empty() {
                for s in [label, ": ", v, "\n"] {
                    note.push_str(s);
                }
            }
        }
        note.push_str(&e.notes);
        let tags = e.tags.join(",");
        let kind = match e.kind {
            Kind::Login | Kind::Totp => "login",
            Kind::Note => "note",
            Kind::Card => "card",
        };
        let cells: [&str; 10] =
            [&e.title, &e.url, &e.username, &e.password, note.trim_end(), &e.totp, &e.folder, &tags, if e.favorite { "1" } else { "" }, kind];
        for (k, cell) in cells.into_iter().enumerate() {
            out.push_str(if k == 0 { "\"" } else { ",\"" });
            for c in cell.chars() {
                out.push(c);
                if c == '"' {
                    out.push(c);
                }
            }
            out.push('"');
        }
        *out += "\r\n";
    }
    out
}

/// Is this entry already in the vault: same address host, same user name, same password? Without an address the names
/// must be the same too, and two different 2FA keys make two logins. A note or a card: same name, same text (the import
/// puts a card's number in its notes), same address.
pub fn same_login(a: &Entry, b: &Entry) -> bool {
    let name = |e: &Entry| e.title.trim().to_lowercase();
    let (ha, hb) = (host_of(&a.url), host_of(&b.url));
    a.kind == b.kind
        && a.username == b.username
        && a.password == b.password
        && (a.totp.is_empty() || b.totp.is_empty() || a.totp == b.totp)
        && match a.kind {
            Kind::Login => ha == hb && (!ha.is_empty() || name(a) == name(b)),
            Kind::Note | Kind::Card => name(a) == name(b) && a.notes == b.notes && a.url == b.url,
            Kind::Totp => false,
        }
}

/// `new` is the same login as `kept`: what only it has goes to `kept` (2FA key, notes, folder, favorite), so nothing of
/// the file is lost. True: something was added.
pub fn complete(kept: &mut Entry, new: &Entry) -> bool {
    let mut more = false;
    let mut fill = |to: &mut String, from: &String| {
        if to.is_empty() && !from.is_empty() {
            to.clone_from(from);
            more = true;
        }
    };
    fill(&mut kept.totp, &new.totp);
    fill(&mut kept.notes, &new.notes);
    fill(&mut kept.folder, &new.folder);
    if !kept.notes.contains(&new.notes) {
        kept.notes += "\n\n";
        kept.notes.push_str(&new.notes);
        more = true;
    }
    more |= new.favorite && !kept.favorite;
    kept.favorite |= new.favorite;
    more
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chrome_edge_plume() {
        let t = "name,url,username,password,note\r\nexample.com,https://example.com/login,tester,\"p,a\"\"ss\",\"two\nlines\"\r\n,https://www.test.org/,me,x,\r\nempty.com,https://empty.com,nobody,,\r\n";
        let r = parse(t).unwrap();
        assert_eq!(r.entries.len(), 2);
        assert_eq!(r.skipped, 1);
        let e = &r.entries[0];
        assert_eq!((e.title.as_str(), e.username.as_str(), e.password.as_str()), ("example.com", "tester", "p,a\"ss"));
        assert_eq!(e.notes, "two\nlines");
        assert_eq!(r.entries[1].title, "test.org");
    }

    #[test]
    fn firefox() {
        let t = "\u{feff}\"url\",\"username\",\"password\",\"httpRealm\",\"formActionOrigin\",\"guid\",\"timeCreated\",\"timeLastUsed\",\"timePasswordChanged\"\n\"https://www.example.net\",\"user\",\"pw 1\",,\"https://www.example.net\",\"{x}\",\"1600000000000\",\"1600000000000\",\"1600000001000\"\n";
        let r = parse(t).unwrap();
        assert_eq!(r.entries.len(), 1);
        assert_eq!(r.entries[0].title, "example.net");
        assert_eq!(r.entries[0].password, "pw 1");
        assert_eq!(r.entries[0].modified, 1_600_000_001);
    }

    #[test]
    fn bitwarden() {
        let t = "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n\
                 Work,1,login,Mail,,,0,https://mail.example.com,tester,pw2,GEZDGNBVGY3TQOJQ\n\
                 ,,note,Wifi,the code is on the router,,0,,,,\n";
        let r = parse(t).unwrap();
        assert_eq!(r.entries.len(), 2);
        let m = &r.entries[0];
        assert!(m.favorite);
        assert_eq!((m.folder.as_str(), m.title.as_str(), m.totp.as_str()), ("Work", "Mail", "GEZDGNBVGY3TQOJQ"));
        assert_eq!(r.entries[1].kind, Kind::Note);
        assert_eq!(r.folders, vec!["Work".to_string()]);
    }

    /// Nothing of a Bitwarden file is dropped without a word: its custom fields (a PIN, a security answer) go to the
    /// notes, and a login that holds only notes is kept.
    #[test]
    fn bitwarden_fields_and_note_only_logins_are_kept() {
        let t = "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n\
                 ,,login,Bank,see the card,\"PIN: 4321\nSecurity answer: blue\",0,https://bank.example,tester,pw3,\n\
                 ,,login,Router,admin is on the sticker,,0,http://192.168.1.1,,,\n\
                 ,,login,Shop,,\"Customer number: 778\",0,https://shop.example,me,,\n";
        let r = parse(t).unwrap();
        let titles: Vec<&str> = r.entries.iter().map(|e| e.title.as_str()).collect();
        assert_eq!(titles, ["Bank", "Router", "Shop"]);
        assert_eq!(r.skipped, 0);
        assert_eq!(r.entries[0].notes, "see the card\n\nPIN: 4321\nSecurity answer: blue");
        assert_eq!(r.entries[1].notes, "admin is on the sticker");
        assert_eq!(r.entries[2].notes, "Customer number: 778");
    }

    /// Bitwarden writes all the addresses of a login in one cell, separated by commas: the first is the address (and
    /// gives the title), the others go to the notes; nothing is lost and no title reads "a.com,https:".
    #[test]
    fn bitwarden_several_addresses() {
        let t = "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n\
                 ,,login,,,,0,\"https://a.example.com/login,https://b.example.org,androidapp://com.example.app\",me,pw4,\n\
                 ,,login,,,,0,\"https://c.example.net,https://d.example.net\",me,pw6,\n\
                 ,,login,Shop,see the card,,0,\"https://shop.example, https://pay.example\",me,pw5,\n\
                 ,,login,Bare,,,0,\"https://only.example\",,,\n";
        let r = parse(t).unwrap();
        let got: Vec<(&str, &str, &str)> = r.entries.iter().map(|e| (e.title.as_str(), e.url.as_str(), e.notes.as_str())).collect();
        assert_eq!(
            got,
            [
                ("a.example.com", "https://a.example.com/login", "https://b.example.org\nandroidapp://com.example.app"),
                ("c.example.net", "https://c.example.net", "https://d.example.net"),
                ("Shop", "https://shop.example", "see the card\n\nhttps://pay.example"),
            ]
        );
        // a row with an address and nothing else is still left out
        assert_eq!(r.skipped, 1);
        // a browser's single address keeps its commas
        let r = parse("name,url,username,password\nX,\"https://x.example/a,b\",me,pw\n").unwrap();
        assert_eq!(r.entries[0].url, "https://x.example/a,b");
    }

    /// The files of the other password managers: each thing in its place, and what has none here in the notes.
    #[test]
    fn other_password_managers() {
        let one = |t: &str| parse(t).unwrap().entries.remove(0);
        let e = one(
            "\"Group\",\"Title\",\"Username\",\"Password\",\"URL\",\"Notes\",\"TOTP\",\"Icon\",\"Last Modified\",\"Created\"\n\"Root/Web\",\"Shop\",\"me\",\"pw\",\"https://s.test\",\"n\",\"otpauth://totp/x?secret=GEZDGNBV\",\"0\",\"2026-01-01\",\"2026-01-01\"\n",
        );
        assert_eq!((e.folder.as_str(), e.title.as_str(), e.notes.as_str()), ("Root/Web", "Shop", "n"), "KeePassXC");
        assert!(e.totp.starts_with("otpauth://"));
        // KeePass 2
        let e = one("\"Account\",\"Login Name\",\"Password\",\"Web Site\",\"Comments\"\n\"Shop\",\"me\",\"pw\",\"https://s.test\",\"n\"\n");
        assert_eq!((e.title.as_str(), e.username.as_str(), e.url.as_str(), e.notes.as_str()), ("Shop", "me", "https://s.test", "n"));
        // LastPass and its notes
        let r =
            parse("url,username,password,totp,extra,name,grouping,fav\nhttps://s.test,me,pw,GEZDGNBV,n,Shop,Work,1\nhttp://sn,,,,the code,Safe,,0\n").unwrap();
        assert!(r.entries[0].favorite && r.entries[0].folder == "Work" && r.entries[0].notes == "n");
        assert_eq!((r.entries[1].kind, r.entries[1].url.as_str(), r.entries[1].notes.as_str()), (Kind::Note, "", "the code"));
        // 1Password
        let e = one("Title,Url,Username,Password,OTPAuth,Favorite,Archived,Tags,Notes\nShop,https://s.test,me,pw,,true,false,home;money,n\n");
        assert!(e.favorite && e.notes == "n" && e.tags == ["home", "money"], "{} {:?}", e.notes, e.tags);
        // Dashlane, with a second user name
        let e = one(
            "username,username2,username3,title,password,note,url,category,otpUrl\nme,me@s.test,,Shop,pw,n,https://s.test,Shopping,otpauth://totp/x?secret=GEZDGNBV\n",
        );
        assert_eq!((e.username.as_str(), e.folder.as_str(), e.notes.as_str()), ("me", "Shopping", "n\n\nusername2: me@s.test"));
        assert!(e.totp.starts_with("otpauth://"));
        // Proton Pass: an address and a user name, or only an address
        let t = "type,name,url,email,username,password,note,totp,createTime,modifyTime,vault\n\
                 login,Shop,\"https://s.test, https://pay.test\",me@s.test,me,pw,n,,1,2,Personal\nlogin,Other,https://o.test,me@o.test,,pw,,,1,2,Personal\n";
        let r = parse(t).unwrap();
        assert_eq!(
            (r.entries[0].username.as_str(), r.entries[0].url.as_str(), r.entries[0].notes.as_str()),
            ("me", "https://s.test", "n\n\nhttps://pay.test\n\nme@s.test")
        );
        assert_eq!((r.entries[1].username.as_str(), r.entries[1].notes.as_str(), r.entries[1].folder.as_str()), ("me@o.test", "", "Personal"));
        // NordPass: a card keeps its number, in the notes
        let e = one("name,url,additional_urls,username,password,note,cardholdername,cardnumber,type\nMy card,,,,,,Test Person,4242,credit_card\n");
        assert_eq!((e.kind, e.notes.as_str()), (Kind::Card, "cardholdername: Test Person\ncardnumber: 4242"));
    }

    /// KeePass writes `\"` for a quote and `\\` for a backslash. Every password comes out as it is, and each row stays one.
    #[test]
    fn keepass_quotes_and_backslashes() {
        let secrets = ["x\"y1", "xy\"", "x\"y\"z", "a\\b", "xy\\", "\"", "\\\"", "plain, with a comma", "C:\\new"];
        let mut t = String::from("\"Account\",\"Login Name\",\"Password\",\"Web Site\",\"Comments\"\r\n");
        for (i, s) in secrets.iter().enumerate() {
            let s = s.replace('\\', "\\\\").replace('"', "\\\"");
            t += &format!("\"Site {i}\",\"me\",\"{s}\",\"https://s{i}.test\",\"two\r\nlines\"\r\n");
        }
        let r = parse(&t).unwrap();
        let got: Vec<&str> = r.entries.iter().map(|e| e.password.as_str()).collect();
        assert_eq!(got, secrets);
        assert!(r.entries.iter().enumerate().all(|(i, e)| e.title == format!("Site {i}") && e.notes == "two\r\nlines"));
        // everyone else doubles the quotes and leaves the backslashes alone
        let r = parse("name,url,username,password\nA,https://a.test,me,\"a\\\"\nB,https://b.test,me,\"a\\\"\"\"\nC,https://c.test,me,\"a\\\\b\"\n").unwrap();
        let got: Vec<&str> = r.entries.iter().map(|e| e.password.as_str()).collect();
        assert_eq!(got, ["a\\", "a\\\"", "a\\\\b"]);
    }

    /// A file cut in the middle gives nothing rather than one item holding the rest of the file; a quote inside a cell
    /// that has none around it is a character like the others.
    #[test]
    fn a_text_that_ends_inside_quotes_is_refused() {
        let t = "name,url,username,password\nA,https://a.test,me,\"pw\"\nB,https://b.test,me,\"cut";
        assert_eq!(parse(t).err(), Some(Refused::Damaged));
        let r = parse("name,url,username,password\nA,https://a.test,me,p\"w\nB,https://b.test,me,w2\n").unwrap();
        let got: Vec<&str> = r.entries.iter().map(|e| e.password.as_str()).collect();
        assert_eq!(got, ["p\"w", "w2"]);
    }

    /// The file is read as it was written: UTF-8, UTF-16, or the code page of the PC. A damaged one is refused.
    #[test]
    fn the_text_of_a_file() {
        let t = "name,url,username,password\r\nCafé,https://a.test,rené,Été€9\r\n";
        let read = |b: &[u8]| text_of(b, 1252).map(|s| s.trim_start_matches('\u{feff}').to_string());
        assert_eq!(read(t.as_bytes()).as_deref(), Some(t));
        assert_eq!(read(format!("\u{feff}{t}").as_bytes()).as_deref(), Some(t));
        let marked: Vec<u16> = format!("\u{feff}{t}").encode_utf16().collect();
        let le: Vec<u8> = marked.iter().flat_map(|u| u.to_le_bytes()).collect();
        let be: Vec<u8> = marked.iter().flat_map(|u| u.to_be_bytes()).collect();
        assert_eq!(read(&le).as_deref(), Some(t));
        assert_eq!(read(&be).as_deref(), Some(t));
        assert_eq!(read(&le[..le.len() - 1]), None);
        // what Excel writes on a western PC
        let ansi: Vec<u8> = t.chars().map(|c| if c == '€' { 0x80 } else { c as u8 }).collect();
        assert_eq!(read(&ansi).as_deref(), Some(t));
        // UTF-8 with one byte lost
        let mut damaged = t.as_bytes().to_vec();
        damaged.remove(t.find('é').unwrap() + 1);
        assert_eq!(read(&damaged), None);
        damaged.splice(0..0, [0xef, 0xbb, 0xbf]);
        assert_eq!(read(&damaged), None);
    }

    /// A 2FA key that gives no code here is kept in the notes under its column's name, and a row that has only that stays.
    #[test]
    fn a_2fa_key_without_code_goes_to_the_notes() {
        let hotp = "otpauth://hotp/x?secret=GEZDGNBV&counter=1";
        let five = "otpauth://totp/x?secret=GEZDGNBV&digits=5";
        let t = format!(
            "folder,favorite,type,name,notes,fields,reprompt,login_uri,login_username,login_password,login_totp\n\
             ,,login,Steam,mine,,0,https://s.test,me,pw,steam://GEZDGNBV\n,,login,Five,,,0,https://f.test,me,pw,{five}\n\
             ,,login,Counter,,,0,https://c.test,me,,{hotp}\n,,login,Good,,,0,https://g.test,me,pw,GEZDGNBV\n"
        );
        let r = parse(&t).unwrap();
        assert_eq!(r.skipped, 0);
        let got: Vec<(&str, &str)> = r.entries.iter().map(|e| (e.totp.as_str(), e.notes.as_str())).collect();
        let (five, hotp) = (format!("login_totp: {five}"), format!("login_totp: {hotp}"));
        assert_eq!(got, [("", "mine\n\nlogin_totp: steam://GEZDGNBV"), ("", five.as_str()), ("", hotp.as_str()), ("GEZDGNBV", "")]);
    }

    /// Excel in French or German puts semicolons between the cells when it saves the file again; "Text" files have tabs.
    #[test]
    fn a_file_saved_again_by_a_spreadsheet() {
        for sep in [";", "\t"] {
            let t = ["name;url;username;password;note", "Shop;https://s.test/a,b;me;\"p;\tw,1\";n", "Mail;https://m.test;me;x;"]
                .join("\r\n")
                .replace(';', if sep == ";" { ";" } else { "\u{1}" });
            // (the password keeps its own semicolon and tab)
            let t = t.replace("\"p\u{1}", "\"p;").replace('\u{1}', sep);
            let r = parse(&t).unwrap();
            let got: Vec<(&str, &str, &str)> = r.entries.iter().map(|e| (e.title.as_str(), e.url.as_str(), e.password.as_str())).collect();
            assert_eq!(got, [("Shop", "https://s.test/a,b", "p;\tw,1"), ("Mail", "https://m.test", "x")]);
        }
        // a comma in the first line: a semicolon is a character like the others
        let r = parse("name,url,username,password\nA;B,https://a.test,me,p;w\n").unwrap();
        assert_eq!((r.entries[0].title.as_str(), r.entries[0].password.as_str()), ("A;B", "p;w"));
    }

    /// What is written is read back as it was, whatever the characters, and browsers find their columns.
    #[test]
    fn what_is_written_is_read_back() {
        let hard = ["p,a\"ss", " spaces ", "\"", "two\nlines", "=1+1", "a\\b;c\td", "é€漢"];
        let mut all: Vec<Entry> = hard
            .iter()
            .enumerate()
            .map(|(i, p)| Entry {
                title: format!("Site \"{i}\", {p}").trim().into(),
                url: format!("https://s{i}.test/?a=1,2"),
                username: "me@s.test".into(),
                password: p.to_string(),
                notes: format!("first\n{p}\nlast"),
                totp: "otpauth://totp/x?secret=GEZDGNBV&period=60".into(),
                folder: "Work, home".into(),
                tags: vec!["one".into(), "two words".into()],
                favorite: i % 2 == 0,
                ..Entry::new(Kind::Login)
            })
            .collect();
        all.push(Entry { title: "Wifi".into(), notes: "on the router".into(), ..Entry::new(Kind::Note) });
        all.push(Entry {
            title: "Card".into(),
            card_holder: "Test Person".into(),
            card_number: "4242 4242".into(),
            card_expiry: "01/30".into(),
            card_cvv: "123".into(),
            notes: "in the drawer".into(),
            ..Entry::new(Kind::Card)
        });
        let text = write(&all);
        assert!(text.starts_with("name,url,username,password,note,"));
        let r = parse(&text).unwrap();
        assert_eq!((r.entries.len(), r.skipped), (all.len(), 0));
        for (a, b) in all.iter().zip(&r.entries).take(hard.len() + 1) {
            let same = Entry { id: a.id.clone(), created: a.created, modified: a.modified, ..b.clone() };
            assert_eq!(&same, a);
        }
        let card = r.entries.last().unwrap();
        assert_eq!(card.kind, Kind::Card);
        for part in ["Test Person", "4242 4242", "01/30", "123", "in the drawer"] {
            assert!(card.notes.contains(part), "{part} is not in {}", card.notes);
        }
    }

    /// The same file twice adds nothing, cards included; two cards of one name with two numbers are two cards.
    #[test]
    fn a_card_is_found_again() {
        let t = "name,url,additional_urls,username,password,note,cardholdername,cardnumber,type\n\
                 My card,,,,,,Test Person,4242,credit_card\nMy card,,,,,,Test Person,5555,credit_card\nMy card,,,,,see the safe,,,note\n";
        let (a, b) = (parse(t).unwrap().entries, parse(t).unwrap().entries);
        for (i, x) in a.iter().enumerate() {
            let same: Vec<usize> = (0..b.len()).filter(|j| same_login(x, &b[*j])).collect();
            assert_eq!(same, [i]);
        }
        let card = Entry { kind: Kind::Card, ..a[2].clone() };
        assert!(!same_login(&card, &a[2]), "a card is not a note");
        // what a card's row has in the columns of a login counts too: nothing of the file is taken for something else
        let t = "name,url,username,password,type\nBank,,me,1111,card\nBank,,me,2222,card\nBank,,you,1111,card\n";
        let (a, b) = (parse(t).unwrap().entries, parse(t).unwrap().entries);
        let same = |x: &Entry| b.iter().filter(|y| same_login(x, y)).count();
        assert_eq!(a.iter().map(same).collect::<Vec<_>>(), [1, 1, 1]);
    }

    /// Two logins without an address are the same only under the same name, and what the file knows more goes to the login
    /// already there.
    #[test]
    fn nothing_of_the_file_is_lost_as_already_there() {
        let e = |title: &str, url: &str, totp: &str, notes: &str| Entry {
            title: title.into(),
            url: url.into(),
            username: "me".into(),
            password: "same".into(),
            totp: totp.into(),
            notes: notes.into(),
            ..Entry::new(Kind::Login)
        };
        assert!(!same_login(&e("Router", "", "", ""), &e("Safe", "", "", "")));
        assert!(same_login(&e("Router", "", "", ""), &e("router ", "", "", "")));
        assert!(same_login(&e("A", "https://a.test/x", "", ""), &e("B", "https://www.a.test", "KEY", "")));
        assert!(!same_login(&e("A", "https://a.test", "KEY", ""), &e("A", "https://a.test", "OTHER", "")));
        let mut kept = e("A", "https://a.test", "", "mine");
        assert!(complete(&mut kept, &e("A", "https://a.test", "KEY", "theirs")));
        assert_eq!((kept.totp.as_str(), kept.notes.as_str()), ("KEY", "mine\n\ntheirs"));
        // the same file again: nothing more
        assert!(!complete(&mut kept, &e("A", "https://a.test", "KEY", "theirs")));
        assert_eq!(kept.notes, "mine\n\ntheirs");
    }

    /// Reading a CSV file must not leave its passwords in memory given back to Windows.
    #[test]
    fn no_password_left_in_freed_memory() {
        const MARK: &str = "Qx7-leak-marker-csv";
        let mut t = String::from("name,url,username,password,note\n");
        for i in 0..30 {
            t.push_str(&format!("site{i},https://site{i}.example,user{i},\"{MARK}\"\"{i}\",\"a note, {MARK}\"\n"));
        }
        let (n, found) = crate::alloc::freed_with(MARK, || {
            let mut r = parse(&t).unwrap();
            let n = r.entries.len();
            for e in &mut r.entries {
                e.wipe();
            }
            n
        });
        assert_eq!(n, 30);
        assert_eq!(found, 0, "freed blocks still holding a password");
    }

    #[test]
    fn not_a_password_file() {
        assert_eq!(parse("a,b,c\n1,2,3\n").err(), Some(Refused::Columns));
        assert_eq!(parse("").err(), Some(Refused::Columns));
        assert_eq!(host_of("https://user@www.Example.com:8080/a"), "example.com:8080");
    }
}
