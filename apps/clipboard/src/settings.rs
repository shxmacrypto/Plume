//! Plume Clipboard's settings, in settings.json next to the history. The start with Windows lives in the registry.

use crate::{clip::From, store::Limits};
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
    /// Room on the disk, in MB (0: no limit), pins aside.
    pub max_mb: u32,
    /// Largest picture kept, in MB.
    pub max_image_mb: u32,
    pub images: bool,
    pub files: bool,
    /// The history sealed by Windows for this user (DPAPI).
    pub encrypt: bool,
    /// Programs whose copies are never kept (exe names, lowercase).
    pub ignored: Vec<String>,
    /// Sites whose copies are never kept ("example.com": its subdomains too).
    pub ignored_sites: Vec<String>,
    /// The window has said that Plume Clipboard does not start with Windows, and the person answered: not said again.
    pub start_told: bool,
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
            max_mb: 0,
            max_image_mb: 10,
            images: true,
            files: true,
            encrypt: true,
            // they already mark their copies as private; listed in case an older version does not
            ignored: vec!["keepass.exe".into(), "keepassxc.exe".into(), "1password.exe".into(), "bitwarden.exe".into(), "plume-passwords.exe".into()],
            ignored_sites: Vec::new(),
            start_told: false,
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

/// What the history is limited by. Each one is a few choices and a number of one's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    Days,
    Items,
    /// Room on the disk, in MB.
    Room,
}

impl Limit {
    /// The choices offered (0: no limit).
    pub fn choices(self) -> &'static [u32] {
        match self {
            Limit::Days => &[1, 3, 7, 14, 30, 90, 365, 0],
            Limit::Items => &[100, 500, 1000, 5000, 20_000],
            Limit::Room => &[50, 100, 250, 500, 1024, 5120, 0],
        }
    }

    /// The smallest and the largest number that can be typed. Beyond the largest number of items the search would no longer
    /// follow the typing.
    pub fn range(self) -> (u32, u32) {
        match self {
            Limit::Days => (1, 3650),
            Limit::Items => (10, 50_000),
            Limit::Room => (5, 102_400),
        }
    }

    /// A number typed ("2 000", "45"), if it is one that can be.
    pub fn typed(self, s: &str) -> Option<u32> {
        let digits: String = s.chars().filter(|c| !c.is_whitespace() && !matches!(c, '\'' | '’')).collect();
        let (min, max) = self.range();
        digits.parse().ok().filter(|n| (min..=max).contains(n))
    }

    pub fn get(self, s: &Settings) -> u32 {
        match self {
            Limit::Days => s.days,
            Limit::Items => s.max_items,
            Limit::Room => s.max_mb,
        }
    }

    pub fn set(self, s: &mut Settings, n: u32) {
        match self {
            Limit::Days => s.days = n,
            Limit::Items => s.max_items = n,
            Limit::Room => s.max_mb = n,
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
            r => r.ok().and_then(|b| serde_json::from_slice(&b).ok()).map(Settings::tidy).unwrap_or_else(|| {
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

    /// A file edited by hand can hold any number: those that make no sense are brought back to the nearest that does.
    fn tidy(mut self) -> Settings {
        self.max_items = self.max_items.clamp(1, Limit::Items.range().1);
        self.days = self.days.min(Limit::Days.range().1);
        self.max_mb = self.max_mb.min(Limit::Room.range().1);
        self
    }

    pub fn limits(&self) -> Limits {
        Limits { items: self.max_items as usize, days: self.days, room: self.max_mb as u64 * 1024 * 1024, secret_secs: self.secret_secs() }
    }

    /// Whether they are on the disk now.
    pub fn save(&self, dir: &Path) -> bool {
        if self.hold {
            return false;
        }
        let _ = std::fs::create_dir_all(dir);
        serde_json::to_vec_pretty(self).is_ok_and(|b| crate::store::write_synced(&dir.join("settings.json"), &b))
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

    /// Why a copy from there is not kept now, if it is not.
    pub fn refuse(&self, from: &From) -> Option<String> {
        if self.paused {
            Some("paused".into())
        } else if self.ignores(&from.app) {
            Some(format!("ignored app ({})", from.app))
        } else if self.ignores_site(&from.site) {
            Some(format!("ignored site ({})", from.site))
        } else {
            None
        }
    }

    pub fn ignores_site(&self, site: &str) -> bool {
        crate::page::listed(site, &self.ignored_sites)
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
        // an update brings no new limit and ignores nothing more
        assert_eq!((s.limits().room, s.limits().items, s.days, s.ignored_sites.len(), s.start_told), (0, 100, 30, 0, false));
    }

    #[test]
    fn limits_typed() {
        assert_eq!(Limit::Items.typed(" 2 000 "), Some(2000));
        assert_eq!(Limit::Items.typed("50\u{202f}000"), Some(50_000));
        for no in ["", "0", "9", "50001", "-5", "many", "99999999999999"] {
            assert_eq!(Limit::Items.typed(no), None, "{no}");
        }
        assert_eq!((Limit::Days.typed("45"), Limit::Days.typed("3651"), Limit::Room.typed("4")), (Some(45), None, None));
        for l in [Limit::Days, Limit::Items, Limit::Room] {
            let mut s = Settings::default();
            for n in l.choices() {
                assert!(*n == 0 || l.typed(&n.to_string()) == Some(*n), "{l:?} {n}");
                l.set(&mut s, *n);
                assert_eq!(l.get(&s), *n);
            }
            assert!(l.choices().contains(&l.get(&Settings::default())));
        }
        assert_eq!(Settings { max_mb: 50, ..Settings::default() }.limits().room, 50 << 20);
    }

    #[test]
    fn absurd_numbers_are_brought_back() {
        let s: Settings = serde_json::from_str(r#"{"max_items":0,"days":4000000000,"max_mb":4000000000}"#).unwrap();
        let s = s.tidy();
        assert_eq!((s.max_items, s.days, s.max_mb), (1, 3650, 102_400));
        // a number written by hand between the choices stays
        let s = Settings { max_items: 5, days: 45, max_mb: 7, ..Settings::default() }.tidy();
        assert_eq!((s.max_items, s.days, s.max_mb), (5, 45, 7));
    }

    #[test]
    fn ignored_sites() {
        let s = Settings { ignored_sites: vec!["github.com".into()], ..Settings::default() };
        assert!(s.ignores_site("github.com") && s.ignores_site("gist.github.com"));
        assert!(!s.ignores_site("notgithub.com") && !s.ignores_site(""));
        let from = |app: &str, site: &str| From { app: app.into(), site: site.into(), ..From::default() };
        assert_eq!(s.refuse(&from("chrome.exe", "example.com")), None);
        assert!(s.refuse(&from("chrome.exe", "gist.github.com")).is_some_and(|w| w.contains("site")));
        assert!(s.refuse(&from("keepass.exe", "")).is_some_and(|w| w.contains("app")));
        assert!(Settings { paused: true, ..s }.refuse(&from("", "")).is_some());
    }
}
