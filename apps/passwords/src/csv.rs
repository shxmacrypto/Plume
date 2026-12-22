//! Importing the CSV files that browsers and other vaults export: Chrome, Edge, Brave, Opera, Firefox, Bitwarden,
//! KeePass and KeePassXC, LastPass, 1Password, Dashlane, Proton Pass, NordPass, Plume Web. The columns are found by their
//! names, whatever their order; what a column holds that has no place here goes to the notes, under its name.

use crate::vault::{Entry, Kind};

/// The rows and cells of a CSV text (quotes, doubled quotes, commas and line breaks inside quotes).
pub fn rows(s: &str) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut cell, mut quoted) = (vec![], vec![], String::new(), false);
    let mut it = s.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = it.next() {
        match (quoted, c) {
            (true, '"') if it.peek() == Some(&'"') => {
                cell.push('"');
                it.next();
            }
            (true, '"') => quoted = false,
            (true, c) => cell.push(c),
            (false, '"') => quoted = true,
            (false, ',') => row.push(std::mem::take(&mut cell)),
            (false, '\r') => {}
            (false, '\n') => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            (false, c) => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows.retain(|r| !(r.len() == 1 && r[0].trim().is_empty()));
    rows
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

/// The entries of a password CSV, or None if the columns are not recognized.
pub fn parse(text: &str) -> Option<Imported> {
    let rows = rows(text);
    let head: Vec<String> = rows.first()?.iter().map(|h| h.trim().to_ascii_lowercase()).collect();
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
    // Bitwarden's custom fields ("PIN: 1234", one per line): kept in the notes, never dropped
    let c_fields = col(&["fields"]);
    // Bitwarden and Proton Pass put all the addresses of a login in this one cell, separated by commas (a browser's "url"
    // holds one)
    let several_urls = c_url.is_some_and(|i| head[i] == "login_uri") || head.iter().any(|h| h == "vault");
    // what is left has no place of its own here
    let known = [c_url, c_user, c_email, c_pw, c_name, c_note, c_totp, c_folder, c_fav, c_type, c_fields];
    let others: Vec<usize> =
        (0..head.len()).filter(|i| !known.contains(&Some(*i)) && !head[*i].is_empty() && !TECHNICAL.contains(&head[*i].as_str())).collect();
    // a password column, or Bitwarden's layout (which also holds notes)
    if c_pw.is_none() && c_type.is_none() {
        return None;
    }
    let get = |r: &Vec<String>, c: Option<usize>| c.and_then(|i| r.get(i)).map(|s| s.trim().to_string()).unwrap_or_default();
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
        let mut more: Vec<String> = others
            .iter()
            .filter_map(|i| Some((*i, r.get(*i)?.trim())))
            .filter(|(_, v)| !v.is_empty())
            .map(|(i, v)| format!("{}: {v}", rows[0][i].trim().trim_start_matches('\u{feff}')))
            .collect();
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
    Some(out)
}

/// Is this entry already in the vault: same address host, same user name, same password? Without an address the names
/// must be the same too, and two different 2FA keys make two logins. A note: same name, same text.
pub fn same_login(a: &Entry, b: &Entry) -> bool {
    let name = |e: &Entry| e.title.trim().to_lowercase();
    if a.kind == Kind::Note && b.kind == Kind::Note {
        return name(a) == name(b) && a.notes == b.notes;
    }
    let (ha, hb) = (host_of(&a.url), host_of(&b.url));
    a.kind == Kind::Login
        && b.kind == Kind::Login
        && ha == hb
        && (!ha.is_empty() || name(a) == name(b))
        && a.username == b.username
        && a.password == b.password
        && (a.totp.is_empty() || b.totp.is_empty() || a.totp == b.totp)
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
        assert!(e.favorite && e.notes == "n\n\nTags: home;money", "{}", e.notes);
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
        assert!(parse("a,b,c\n1,2,3\n").is_none());
        assert!(parse("").is_none());
        assert_eq!(host_of("https://user@www.Example.com:8080/a"), "example.com:8080");
    }
}
