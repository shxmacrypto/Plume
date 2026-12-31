//! A place typed whole in the box: a folder or a file ("C:\Users", "%APPDATA%"), a web address ("example.com").
//! It opens as it is, without a search.

use crate::{
    i18n::{fill, tr},
    rank::{Item, Kind},
    settings::{ENGINES, Settings},
};
use std::path::Path;
use windows::{Win32::Storage::FileSystem::GetDriveTypeW, core::HSTRING};

/// What `GetDriveTypeW` says of a network drive.
const DRIVE_REMOTE: u32 = 4;

/// The endings that make a word with a dot an address rather than a file name.
const ENDINGS: &[&str] = &[
    "com", "org", "net", "io", "dev", "app", "edu", "gov", "info", "tv", "fr", "de", "es", "it", "pt", "nl", "pl", "jp", "cn", "uk", "us", "ca", "ch", "be",
    "eu", "ai", "gg", "br", "mx", "at", "co", "me", "xyz", "tr", "au", "nz", "ie", "se", "no", "dk", "fi", "cz", "gr", "hu", "ro", "ua", "in", "kr", "tw",
    "hk", "ar", "cl", "lu", "online", "shop", "store", "site", "cloud", "blog",
];

/// The endings of the names people give to the devices of their home: they are on no web server of the world.
const AT_HOME: &[&str] = &["local", "lan"];

pub fn place(q: &str, set: &Settings) -> Option<Item> {
    if set.files
        && let Some(i) = folder(q)
    {
        return Some(i);
    }
    if set.web { address(q).map(|a| web(q, a)) } else { None }
}

fn web(q: &str, target: String) -> Item {
    Item { kind: Kind::Web, title: fill(tr("Open {q}"), &[q]), sub: target.clone(), target, icon: String::new() }
}

/// "yt cats": the words after the short name of a site, searched there.
pub fn site(q: &str, set: &Settings) -> Option<Item> {
    let (s, address) = set.searched(q).filter(|_| set.web)?;
    let words = q.trim().split_once(char::is_whitespace)?.1.trim();
    Some(Item { kind: Kind::Web, title: format!("{} \u{b7} {words}", s.name), sub: tr("Web search").into(), target: address, icon: String::new() })
}

/// Is this web result a search (not an address typed)?
pub fn is_search(it: &Item) -> bool {
    it.kind == Kind::Web && ENGINES.iter().any(|e| it.target.starts_with(e.2))
}

/// The address `q` is, with "https://" if it has none.
fn address(q: &str) -> Option<String> {
    if q.contains(char::is_whitespace) || q.contains('@') || q.len() > 2000 {
        return None;
    }
    let low = q.to_lowercase();
    let (rest, whole) = match low.strip_prefix("https://").or(low.strip_prefix("http://")) {
        Some(r) => (r.to_string(), true),
        None => (low, false),
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.split_once(':').map_or(host, |(h, port)| if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) { h } else { "" });
    let labels: Vec<&str> = host.split('.').collect();
    let clean = labels.iter().all(|l| !l.is_empty() && l.chars().all(|c| c.is_alphanumeric() || c == '-'));
    // four numbers up to 255: the box of the Internet provider, a printer
    let device = labels.len() == 4 && labels.iter().all(|l| l.len() <= 3 && l.parse::<u8>().is_ok()) || labels.len() == 2 && AT_HOME.contains(&labels[1]);
    let ok = clean && (host == "localhost" || device || labels.len() >= 2 && (whole || ENDINGS.contains(labels.last()?)));
    // (a server of this PC or of the house has rarely a certificate)
    let scheme = if host == "localhost" || device { "http" } else { "https" };
    ok.then(|| if whole { q.to_string() } else { format!("{scheme}://{q}") })
}

/// The folder or file `q` is the path of, on this PC (a network drive could make the box wait: left out).
fn folder(q: &str) -> Option<Item> {
    let q = q.trim_matches('"');
    let path = if let Some(rest) = q.strip_prefix('%') {
        let (name, tail) = rest.split_once('%')?;
        // (`var` stops the program on a name with "=" or a zero)
        if name.is_empty() || name.contains(['=', '\0']) {
            return None;
        }
        format!("{}{tail}", std::env::var(name).ok()?)
    } else {
        q.to_string()
    };
    let b = path.as_bytes();
    if b.len() < 3 || !b[0].is_ascii_alphabetic() || b[1] != b':' || !matches!(b[2], b'\\' | b'/') {
        return None;
    }
    let mut path = path.replace('/', "\\");
    // (with or without its last bar, it is the same folder, remembered once)
    path.truncate(path.trim_end_matches(['\\', ' ']).len().max(3));
    if unsafe { GetDriveTypeW(&HSTRING::from(&path[..3])) } == DRIVE_REMOTE {
        return None;
    }
    let p = Path::new(&path);
    let meta = std::fs::metadata(p).ok()?;
    let title = p.file_name().map_or_else(|| path.clone(), |n| n.to_string_lossy().to_string());
    let kind = if meta.is_dir() { Kind::Folder } else { Kind::File };
    Some(Item { kind, title, sub: crate::ui::short_folder(p), target: path.clone(), icon: path })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses() {
        let a = |q: &str| address(q).unwrap_or_default();
        assert_eq!(a("example.com"), "https://example.com");
        assert_eq!(a("www.example.fr/Page?a=1"), "https://www.example.fr/Page?a=1");
        assert_eq!(a("http://example.test:8080/x"), "http://example.test:8080/x");
        assert_eq!(a("localhost:3000"), "http://localhost:3000");
        assert_eq!(a("magasin.com.tr"), "https://magasin.com.tr");
        // a device of the house
        assert_eq!(a("192.168.1.1"), "http://192.168.1.1");
        assert_eq!(a("192.168.1.20:8080/admin"), "http://192.168.1.20:8080/admin");
        assert_eq!(a("https://192.168.1.1"), "https://192.168.1.1");
        assert_eq!(a("nas.local"), "http://nas.local");
        // file names, words, numbers, mail addresses and half an address are searched as before
        for q in [
            "notes.txt",
            "budget.xlsx",
            "readme.md",
            "main.rs",
            "3.14",
            "a.b",
            "example com",
            "me@example.com",
            "example.",
            ".com",
            "https://",
            "a..com",
            "192.168.1",
            "1.2.3.456",
            "10.0.19041.5",
            "c:\\x",
        ] {
            assert_eq!(a(q), "", "{q}");
        }
    }

    #[test]
    fn paths() {
        let dir = std::env::temp_dir().join(format!("plume-launcher-typed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a note.txt");
        std::fs::write(&file, b"x").unwrap();
        let set = Settings::default();
        let d = place(&dir.display().to_string(), &set).unwrap();
        assert_eq!((d.kind, d.target.as_str()), (Kind::Folder, dir.display().to_string().as_str()));
        // the same folder, its last bar typed or not
        assert_eq!(place(&format!("{}\\", dir.display()), &set).unwrap(), d);
        assert_eq!(place("%SystemDrive%\\", &set).unwrap().target.len(), 3);
        let f = place(&format!("\"{}\"", file.display()), &set).unwrap();
        assert_eq!((f.kind, f.title.as_str()), (Kind::File, "a note.txt"));
        assert_eq!(place("%WINDIR%", &set).unwrap().kind, Kind::Folder);
        assert_eq!(place(&dir.join("nothing here").display().to_string(), &set), None);
        for q in ["%NOPE%\\x", "%%", "%=%", "%", "C:", "é:\\", "C:é"] {
            assert_eq!(place(q, &set), None, "{q}");
        }
        // the sources turned off give nothing
        let off = Settings { files: false, web: false, ..Settings::default() };
        assert_eq!((place("%WINDIR%", &off), place("example.com", &off)), (None, None));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
