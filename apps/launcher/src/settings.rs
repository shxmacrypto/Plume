//! Plume Launcher's settings, in %LOCALAPPDATA%\Plume\Launcher\settings.json (PLUME_LAUNCHER_DIR in tests).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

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
    /// "system", "dark", "light".
    pub theme: String,
    /// "system" (Plume's or Windows' language) or a code of `plume_ui::lang::ALL` ("en", "fr", "es"…).
    pub lang: String,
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
            theme: "system".into(),
            lang: "system".into(),
        }
    }
}

impl Settings {
    fn file() -> PathBuf {
        data_dir().join("settings.json")
    }
    /// The saved settings, and whether there were any (false: first start).
    pub fn load() -> (Settings, bool) {
        match std::fs::read(Self::file()) {
            Ok(b) => (serde_json::from_slice(&b).unwrap_or_default(), true),
            Err(_) => (Settings::default(), false),
        }
    }
    pub fn save(&self) {
        let _ = std::fs::create_dir_all(data_dir());
        if let Ok(b) = serde_json::to_vec_pretty(self) {
            write_atomic(&Self::file(), &b);
        }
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

/// Writes `path` through `<name>.tmp`, flushed to the disk before it takes the file's place: after a crash or a
/// power cut, the old file or the whole new one.
pub fn write_atomic(path: &std::path::Path, bytes: &[u8]) {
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

    #[test]
    fn old_files_keep_working() {
        // a settings file from an older version (missing keys) takes the defaults for them
        let s: Settings = serde_json::from_str(r#"{"hotkey":"Ctrl+Space","files":false}"#).unwrap();
        assert_eq!(s.hotkey, "Ctrl+Space");
        assert!(!s.files && s.apps && s.web && s.windows && s.commands);
    }
}
