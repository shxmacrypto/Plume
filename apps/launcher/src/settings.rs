//! Plume Launcher's settings, in %LOCALAPPDATA%\Plume\Launcher\settings.json (PLUME_LAUNCHER_DIR in tests).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The launcher's data folder: settings, history, the file index.
pub fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("PLUME_LAUNCHER_DIR") {
        return PathBuf::from(d);
    }
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Plume").join("Launcher")
}

/// Web search engines: (id, name, address before the query).
pub const ENGINES: [(&str, &str, &str); 4] = [
    ("google", "Google", "https://www.google.com/search?q="),
    ("bing", "Bing", "https://www.bing.com/search?q="),
    ("duckduckgo", "DuckDuckGo", "https://duckduckgo.com/?q="),
    ("ecosia", "Ecosia", "https://www.ecosia.org/search?q="),
];

/// A site searched by its short name typed first: "yt cats".
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Search {
    pub key: String,
    pub name: String,
    /// "{q}" is where the words go; "{lang}", the language in use (Wikipedia has a site for each).
    pub url: String,
}

/// Those a new launcher knows.
const SEARCHES: [(&str, &str, &str); 4] = [
    ("yt", "YouTube", "https://www.youtube.com/results?search_query={q}"),
    ("w", "Wikipedia", "https://{lang}.wikipedia.org/w/index.php?search={q}"),
    ("maps", "Google Maps", "https://www.google.com/maps/search/{q}"),
    ("gh", "GitHub", "https://github.com/search?q={q}"),
];
/// More are not kept.
pub const MOST_SEARCHES: usize = 60;

/// What is wrong in a web shortcut being written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrong {
    Key,
    Address,
}

impl Search {
    /// A web shortcut as it is typed: the short name is one word, the address one of the web with "{q}" (or "%s", as
    /// browsers write it) after the name of the site.
    pub fn new(key: &str, url: &str) -> Result<Search, Wrong> {
        let key = key.trim();
        if key.is_empty() || key.chars().count() > 20 || key.contains(char::is_whitespace) {
            return Err(Wrong::Key);
        }
        let url = url.trim().replace("%s", "{q}");
        let url = if url.contains("://") { url } else { format!("https://{url}") };
        let low = url.to_lowercase();
        let rest = low.strip_prefix("https://").or(low.strip_prefix("http://")).ok_or(Wrong::Address)?;
        let (host, after) = rest.split_at(rest.find(['/', '?', '#']).ok_or(Wrong::Address)?);
        let shown = host.replace("{lang}.", "");
        let clean = !shown.is_empty() && shown.chars().all(|c| c.is_alphanumeric() || matches!(c, '.' | '-' | ':'));
        if !clean || !after.contains("{q}") || url.len() > 1000 || url.contains(|c: char| c.is_whitespace() || c.is_control()) {
            return Err(Wrong::Address);
        }
        Ok(Search { key: key.into(), name: shown.trim_start_matches("www.").into(), url })
    }

    /// The address that searches `words`.
    pub fn address(&self, words: &str, lang: &str) -> String {
        // (a space as "%20": right in all parts of an address)
        self.url.replace("{lang}", lang).replace("{q}", &encode(words).replace('+', "%20"))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// "Alt+Space", "Ctrl+Space"…
    pub hotkey: String,
    pub apps: bool,
    pub files: bool,
    pub settings: bool,
    pub calc: bool,
    pub web: bool,
    /// The windows open now, the commands of Windows (lock, restart…).
    pub windows: bool,
    pub commands: bool,
    pub engine: String,
    /// The sites searched by a short name.
    pub searches: Vec<Search>,
    /// "system", "dark", "light".
    pub theme: String,
    /// "system" (Plume's or Windows' language) or a code of `plume_ui::lang::ALL` ("en", "fr", "es"…).
    pub lang: String,
    /// The file on disk could be neither read nor moved aside: it is not written over.
    #[serde(skip)]
    pub hold: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            hotkey: "Alt+Space".into(),
            apps: true,
            files: true,
            settings: true,
            calc: true,
            web: true,
            windows: true,
            commands: true,
            engine: "google".into(),
            searches: SEARCHES.iter().map(|s| Search { key: s.0.into(), name: s.1.into(), url: s.2.into() }).collect(),
            theme: "system".into(),
            lang: "system".into(),
            hold: false,
        }
    }
}

impl Settings {
    fn file() -> PathBuf {
        data_dir().join("settings.json")
    }
    /// The saved settings, and whether there were any (false: first start).
    pub fn load() -> (Settings, bool) {
        Self::load_from(&Self::file())
    }
    fn load_from(path: &Path) -> (Settings, bool) {
        match read_saved(path) {
            Saved::Nothing => (Settings::default(), false),
            Saved::Whole(s) => (s, true),
            Saved::Lost { hold } => {
                let s = Settings { hold, ..Settings::default() };
                // (at once: without a file, the next start would be taken for the first one)
                s.save_to(path);
                (s, true)
            }
        }
    }
    pub fn save(&self) {
        let _ = std::fs::create_dir_all(data_dir());
        self.save_to(&Self::file());
    }
    fn save_to(&self, path: &Path) {
        if !self.hold
            && let Ok(b) = serde_json::to_vec_pretty(self)
        {
            write_atomic(path, &b);
        }
    }
    /// The site whose short name begins `q`, and the words to search there: "yt cats".
    pub fn searched(&self, q: &str) -> Option<(&Search, String)> {
        let (key, words) = q.trim().split_once(char::is_whitespace)?;
        let key = crate::rank::fold(key);
        // (a file written by hand may hold anything: only what could have been typed here is opened)
        let s = self.searches.iter().find(|s| crate::rank::fold(&s.key) == key && Search::new(&s.key, &s.url).is_ok())?;
        Some((s, s.address(words, plume_ui::lang::current().code())))
    }
    /// The settings on the disk, when another program held them at the start and holds them no more.
    pub fn found_again(&self) -> Option<Settings> {
        if self.hold { read_now(&Self::file()) } else { None }
    }
    /// The web address that searches `q` with the chosen engine.
    pub fn search_url(&self, q: &str) -> String {
        search_url(ENGINES.iter().position(|e| e.0 == self.engine).unwrap_or(0), q)
    }
    pub fn engine_name(&self) -> &'static str {
        ENGINES.iter().find(|e| e.0 == self.engine).unwrap_or(&ENGINES[0]).1
    }
}

/// The web address that searches `q` with the engine `i` of `ENGINES`.
pub fn search_url(i: usize, q: &str) -> String {
    format!("{}{}", ENGINES[i.min(ENGINES.len() - 1)].2, encode(q))
}

/// What a file of the launcher holds.
pub enum Saved<T> {
    /// There is no such file: nothing was saved yet.
    Nothing,
    Whole(T),
    /// There is one, and it could not be read or understood: it was moved aside (`settings.json.bad`, `.bad2`…), or, when
    /// that is refused or another program only holds it, it is still there and must not be written over (`hold`).
    Lost {
        hold: bool,
    },
}

/// Reads a JSON file. One that another program holds (an antivirus, a sync program: the session has just begun) is waited
/// for a moment.
pub fn read_saved<T: serde::de::DeserializeOwned>(path: &Path) -> Saved<T> {
    let mut tries = 0;
    let read = loop {
        match std::fs::read(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Saved::Nothing,
            Err(_) if tries < 5 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(120));
            }
            r => break r,
        }
    };
    // ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION: nothing is wrong with it, the next start will read it where it is
    let held = read.as_ref().is_err_and(|e| matches!(e.raw_os_error(), Some(32 | 33)));
    match read.ok().and_then(|b| serde_json::from_slice(&b).ok()) {
        Some(v) => Saved::Whole(v),
        None => Saved::Lost { hold: held || !set_aside(path) },
    }
}

/// Reads a JSON file if it can be read now, without waiting.
pub fn read_now<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok())
}

/// Moves a file that could not be understood out of the way. False: it stays there.
fn set_aside(path: &Path) -> bool {
    let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else { return false };
    (1..100)
        .map(|n| path.with_file_name(if n == 1 { format!("{name}.bad") } else { format!("{name}.bad{n}") }))
        .find(|p| !p.exists())
        .is_some_and(|p| std::fs::rename(path, p).is_ok())
}

/// Writes `path` through `<name>.tmp`, flushed to the disk before it takes the file's place: after a crash or a
/// power cut, the old file or the whole new one.
pub fn write_atomic(path: &Path, bytes: &[u8]) {
    let tmp = path.with_extension("tmp");
    let written = std::fs::File::create(&tmp).and_then(|mut f| std::io::Write::write_all(&mut f, bytes).and_then(|_| f.sync_all()));
    if written.is_ok() {
        let _ = std::fs::rename(&tmp, path);
    } else {
        let _ = std::fs::remove_file(&tmp);
    }
}

/// Percent-encoding of a query (spaces as "+").
pub fn encode(q: &str) -> String {
    let mut out = String::new();
    for b in q.trim().bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sites_by_their_short_name() {
        let set = Settings::default();
        let a = |q: &str| set.searched(q).map(|(s, a)| (s.name.clone(), a)).unwrap_or_default();
        assert_eq!(a("yt cats & dogs"), ("YouTube".into(), "https://www.youtube.com/results?search_query=cats%20%26%20dogs".into()));
        assert_eq!(a("YT  é+").1, "https://www.youtube.com/results?search_query=%C3%A9%2B");
        assert!(a("w paris").1.ends_with(".wikipedia.org/w/index.php?search=paris"), "{:?}", a("w paris"));
        for q in ["yt", "yt ", "youtube cats", "ytcats", "", "cats yt"] {
            assert_eq!(a(q), Default::default(), "{q}");
        }
        assert!(SEARCHES.iter().all(|s| Search::new(s.0, s.2).is_ok()));
        // as people write them
        let n = |url: &str| Search::new("x", url).map(|s| (s.name, s.url));
        assert_eq!(n(" www.example.com/?s=%s "), Ok(("example.com".into(), "https://www.example.com/?s={q}".into())));
        assert_eq!(n("http://nas:8080/find/{q}"), Ok(("nas:8080".into(), "http://nas:8080/find/{q}".into())));
        for bad in [
            "",
            "example.com",
            "https://example.com/",
            "https://{q}.com/",
            "https:///?{q}",
            "file:///c:/{q}",
            "javascript://x/{q}",
            "ms-settings:{q}",
            "https://a b/{q}",
            "https://me@example.com/{q}",
        ] {
            assert_eq!(n(bad), Err(Wrong::Address), "{bad}");
        }
        for bad in ["", " ", "two words", "a name that is really too long"] {
            assert_eq!(Search::new(bad, "https://example.com/{q}"), Err(Wrong::Key), "{bad}");
        }
        // one written by hand in the file is not opened if it is not an address of the web
        let odd = Settings { searches: vec![Search { key: "c".into(), name: "c".into(), url: "file:///c:/{q}".into() }], ..Settings::default() };
        assert!(odd.searched("c windows").is_none());
    }

    #[test]
    fn web_address() {
        let mut s = Settings::default();
        assert_eq!(s.search_url("café & co"), "https://www.google.com/search?q=caf%C3%A9+%26+co");
        s.engine = "duckduckgo".into();
        assert_eq!(s.search_url(" rust "), "https://duckduckgo.com/?q=rust");
        s.engine = "unknown".into();
        assert!(s.search_url("x").starts_with("https://www.google.com/"));
    }

    /// Settings and history reach the disk before they replace the file (read from the code: a flush cannot be watched).
    #[test]
    fn saves_reach_the_disk_before_they_take_the_files_place() {
        let src = include_str!("settings.rs");
        let body = &src[src.find("pub fn write_atomic").unwrap()..];
        let body = &body[..body.find("\n}").unwrap()];
        assert!(body.find(".sync_all()").expect("sync_all") < body.find("rename(").unwrap());
        for src in [include_str!("settings.rs"), include_str!("ui.rs")] {
            assert!(!src.contains(&["std::fs::", "write(&tmp"].concat()), "a save that skips write_atomic");
        }
        let dir = std::env::temp_dir().join(format!("plume-launcher-save-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        write_atomic(&dir.join("a.json"), b"[1]");
        assert_eq!(std::fs::read(dir.join("a.json")).unwrap(), b"[1]");
        assert!(!dir.join("a.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plume-launcher-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// No file: the first start. A damaged one: not the first start, today nor the next time, and it is kept aside.
    #[test]
    fn a_damaged_file_is_kept_aside() {
        let d = folder("bad");
        let path = d.join("settings.json");
        assert_eq!(Settings::load_from(&path), (Settings::default(), false));
        assert!(!path.exists());
        let bad = br#"{"files": false, "engi"#;
        std::fs::write(&path, bad).unwrap();
        assert_eq!(Settings::load_from(&path), (Settings::default(), true));
        assert_eq!(std::fs::read(d.join("settings.json.bad")).unwrap(), bad);
        assert_eq!(Settings::load_from(&path), (Settings::default(), true), "the next start is not a first start");
        let mine = Settings { files: false, ..Settings::default() };
        mine.save_to(&path);
        assert_eq!(Settings::load_from(&path), (mine, true));
        assert!(!d.join("settings.json.bad2").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A file that another program holds, longer than it is waited for: it is there, and nothing is written over it.
    #[test]
    fn a_held_file_is_not_written_over() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = folder("held");
        let path = d.join("settings.json");
        let mine = Settings { files: false, ..Settings::default() };
        mine.save_to(&path);
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
        let (s, existed) = Settings::load_from(&path);
        assert!(existed && s.hold);
        assert!(matches!(read_saved::<Settings>(&path), Saved::Lost { hold: true }));
        drop(held);
        s.save_to(&path);
        assert_eq!(Settings::load_from(&path), (mine.clone(), true));
        // held by a program that would let it be moved (FILE_SHARE_DELETE): it is a good file, it stays where it is
        let held = std::fs::OpenOptions::new().read(true).share_mode(4).open(&path).unwrap();
        assert!(matches!(read_saved::<Settings>(&path), Saved::Lost { hold: true }));
        drop(held);
        assert_eq!(Settings::load_from(&path), (mine.clone(), true));
        assert!(!d.join("settings.json.bad").exists());
        // let go in time: read as it is
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
        let free = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(200));
            drop(held);
        });
        assert_eq!(Settings::load_from(&path), (mine, true));
        free.join().unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn old_files_keep_working() {
        // a settings file from an older version (missing keys) takes the defaults for them
        let s: Settings = serde_json::from_str(r#"{"hotkey":"Ctrl+Space","files":false}"#).unwrap();
        assert_eq!(s.hotkey, "Ctrl+Space");
        assert!(!s.files && s.apps && s.web && s.windows && s.commands);
    }
}
