//! Plume Clipboard's settings, in settings.json next to the history. The start with Windows lives in the registry.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// "system", "dark", "light".
    pub theme: String,
    /// "system", or the code of a language of Plume ("en", "fr", "de"…; see `plume_ui::lang::ALL`).
    pub lang: String,
    /// The shortcut that opens the panel.
    pub hotkey: String,
    /// Items kept, pins aside.
    pub max_items: u32,
    /// Days kept (0: no limit), pins aside.
    pub days: u32,
    /// Largest picture kept, in MB.
    pub max_image_mb: u32,
    pub images: bool,
    pub files: bool,
    /// The history sealed by Windows for this user (DPAPI).
    pub encrypt: bool,
    /// Programs whose copies are never kept (exe names, lowercase).
    pub ignored: Vec<String>,
    /// Picking an item also pastes it (otherwise it is only put on the clipboard).
    pub paste: bool,
    /// Nothing new is kept for now.
    pub paused: bool,
    /// Sensitive copies shown masked and kept sealed: passwords, IP addresses, keys and tokens.
    pub hide_passwords: bool,
    pub hide_ips: bool,
    pub hide_keys: bool,
    /// How long a sensitive copy is kept, in minutes (unless pinned).
    pub secret_minutes: u32,
    /// Sensitive copies are not kept at all (like private content).
    pub never_keep_secrets: bool,
    /// The file on disk could be neither read nor moved aside (another program holds it): it is not written over.
    #[serde(skip)]
    pub hold: bool,
}

pub const MAX_ITEMS: [u32; 4] = [100, 500, 1000, 5000];
pub const DAYS: [u32; 5] = [1, 7, 30, 365, 0];
pub const IMAGE_MB: [u32; 4] = [2, 10, 25, 50];
pub const SECRET_MINUTES: [u32; 5] = [5, 15, 60, 480, 1440];

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "system".into(),
            lang: "system".into(),
            hotkey: "Ctrl+Shift+V".into(),
            max_items: 500,
            days: 30,
            max_image_mb: 10,
            images: true,
            files: true,
            encrypt: true,
            // they already mark their copies as private; listed in case an older version does not
            ignored: vec!["keepass.exe".into(), "keepassxc.exe".into(), "1password.exe".into(), "bitwarden.exe".into(), "plume-passwords.exe".into()],
            paste: true,
            paused: false,
            hide_passwords: true,
            hide_ips: true,
            hide_keys: true,
            secret_minutes: 60,
            never_keep_secrets: false,
            hold: false,
        }
    }
}

/// An exe name as kept in the list: "KeePass" → "keepass.exe".
pub fn clean_app(s: &str) -> Option<String> {
    let name = s.trim().trim_matches('"').rsplit(['\\', '/']).next()?.trim().to_lowercase();
    if name.is_empty() || name.contains(['*', '?', '<', '>', '|', ':']) {
        return None;
    }
    Some(if name.ends_with(".exe") { name } else { format!("{name}.exe") })
}

impl Settings {
    /// The saved settings. A file that is there but cannot be read or understood is moved aside
    /// (`settings.json.bad`…) before the defaults take over, so that the next save does not write over it. A file
    /// another program holds is waited for a moment; if it can be neither read nor moved, nothing is saved this
    /// session (`hold`).
    pub fn load(dir: &Path) -> Settings {
        let path = dir.join("settings.json");
        match crate::store::read_patiently(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Settings::default(),
            r => r.ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| {
                let mut moved = false;
                for n in 1..100 {
                    let aside = dir.join(if n == 1 { "settings.json.bad".to_string() } else { format!("settings.json.bad{n}") });
                    if !aside.exists() {
                        moved = std::fs::rename(&path, aside).is_ok();
                        break;
                    }
                }
                Settings { hold: !moved, ..Settings::default() }
            }),
        }
    }

    pub fn save(&self, dir: &Path) {
        if self.hold {
            return;
        }
        let _ = std::fs::create_dir_all(dir);
        let tmp = dir.join("settings.json.tmp");
        if let Ok(b) = serde_json::to_vec_pretty(self)
            && std::fs::write(&tmp, b).is_ok()
        {
            let _ = std::fs::rename(&tmp, dir.join("settings.json"));
        }
    }

    /// The kinds of sensitive copies looked for.
    pub fn wanted(&self) -> crate::detect::Wanted {
        crate::detect::Wanted { passwords: self.hide_passwords, ips: self.hide_ips, keys: self.hide_keys }
    }

    pub fn secret_secs(&self) -> u64 {
        self.secret_minutes.max(1) as u64 * 60
    }

    pub fn ignores(&self, app: &str) -> bool {
        !app.is_empty() && self.ignored.iter().any(|a| a.eq_ignore_ascii_case(app))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apps() {
        assert_eq!(clean_app("KeePass").as_deref(), Some("keepass.exe"));
        assert_eq!(clean_app(r#""C:\Program Files\App\Thing.EXE""#).as_deref(), Some("thing.exe"));
        assert_eq!(clean_app("  "), None);
        assert_eq!(clean_app("a*b"), None);
        let s = Settings::default();
        assert!(s.ignores("KeePassXC.exe"));
        assert!(!s.ignores("notepad.exe"));
        assert!(!s.ignores(""));
    }

    /// A settings file that cannot be read (damaged, or edited by hand with a mistake) is not written over by the
    /// defaults at the next save: the user's list of ignored apps and the rest are kept aside.
    #[test]
    fn damaged_settings_are_kept_aside() {
        let dir = std::env::temp_dir().join(format!("plume-clipboard-test-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let damaged = br#"{"ignored": ["keepass.exe", "mysecrets.exe"], "never_keep_secrets": true, "max_ite"#;
        std::fs::write(dir.join("settings.json"), damaged).unwrap();
        let s = Settings::load(&dir);
        assert_eq!(s, Settings::default());
        s.save(&dir);
        assert_eq!(std::fs::read(dir.join("settings.json.bad")).ok().as_deref(), Some(&damaged[..]), "the damaged settings were written over");
        assert_eq!(Settings::load(&dir), Settings::default());
        // a file that is fine is read as it is, and nothing is set aside
        let mut mine = Settings::default();
        mine.ignored.push("mysecrets.exe".into());
        mine.save(&dir);
        assert_eq!(Settings::load(&dir), mine);
        assert!(!dir.join("settings.json.bad2").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A settings file another program holds locked (an antivirus, a sync program) is not written over by the
    /// defaults: it is waited for a moment, and if it stays locked nothing is saved this session.
    #[test]
    fn locked_settings_are_not_written_over() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = std::env::temp_dir().join(format!("plume-clipboard-test-locked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.json");
        let mut mine = Settings::default();
        mine.ignored.push("mysecrets.exe".into());
        mine.never_keep_secrets = true;
        mine.save(&dir);
        let original = std::fs::read(&path).unwrap();
        // locked for longer than the app waits
        let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
        let s = Settings::load(&dir);
        drop(lock);
        assert!(!s.ignored.contains(&"mysecrets.exe".to_string()));
        s.save(&dir);
        assert_eq!(std::fs::read(&path).unwrap(), original, "the locked settings were written over by the defaults");
        // locked only a moment: read as they are
        let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
        let free = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(200));
            drop(lock);
        });
        let s = Settings::load(&dir);
        free.join().unwrap();
        assert!(s.ignored.contains(&"mysecrets.exe".to_string()) && s.never_keep_secrets, "settings locked a moment were not read");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_files_get_defaults() {
        let s: Settings = serde_json::from_str(r#"{"max_items":100}"#).unwrap();
        assert_eq!(s.max_items, 100);
        assert_eq!(s.hotkey, "Ctrl+Shift+V");
        assert!(s.encrypt);
    }
}
