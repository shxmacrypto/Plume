//! Plume Passwords' settings (nothing secret), in %LOCALAPPDATA%\Plume\Passwords\settings.json, next to the vault.
//! PLUME_PASSWORDS_DIR puts all of it elsewhere (tests).

use crate::generator::GenOptions;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("PLUME_PASSWORDS_DIR") {
        return PathBuf::from(d);
    }
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Plume").join("Passwords")
}

pub fn vault_path() -> PathBuf {
    data_dir().join("vault.ppw")
}

pub fn hello_path() -> PathBuf {
    data_dir().join("hello.bin")
}

/// A form being filled when Windows closed the session (sealed as the vault is).
pub fn form_path() -> PathBuf {
    data_dir().join("form.bin")
}

/// Auto-lock choices, in minutes (0: never).
pub const AUTOLOCK: [u32; 6] = [1, 5, 10, 30, 60, 0];
/// Clipboard clearing choices, in seconds.
pub const CLEAR: [u32; 4] = [15, 30, 60, 120];
/// Auto-type shortcuts: label, modifiers (MOD_ALT 1, MOD_CONTROL 2, MOD_SHIFT 4), key. The settings file and Plume Suite
/// know them by their place: a new one goes at the end.
pub const HOTKEYS: [(&str, u32, u32); 4] =
    [("Ctrl+Alt+A", 3, b'A' as u32), ("Ctrl+Shift+L", 6, b'L' as u32), ("Ctrl+Alt+P", 3, b'P' as u32), ("Ctrl+Alt+G", 3, b'G' as u32)];
/// Which one replaces a shortcut that cannot be had, the best first (places in HOTKEYS). Ctrl+Shift+L is last: many
/// programs have it for themselves (a list in Word, a filter in Excel).
const INSTEAD: [usize; 4] = [3, 2, 0, 1];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// "system", "dark", "light".
    pub theme: String,
    /// "system" (Plume's or Windows' language) or a code of `plume_ui::lang::ALL` ("en", "fr", "es"…).
    pub lang: String,
    pub autolock_min: u32,
    pub lock_on_windows_lock: bool,
    pub clear_clipboard_s: u32,
    pub autotype: bool,
    /// Index in HOTKEYS.
    pub hotkey: usize,
    /// Press Enter after the password.
    pub autotype_enter: bool,
    /// Closing the window keeps Plume Passwords near the clock (auto-type keeps working).
    pub keep_running: bool,
    pub generator: GenOptions,
    /// The file on disk could be neither read nor moved aside (another program holds it): it is not written over.
    #[serde(skip)]
    pub hold: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "system".into(),
            lang: "system".into(),
            autolock_min: 10,
            lock_on_windows_lock: true,
            clear_clipboard_s: 30,
            autotype: true,
            hotkey: 0,
            autotype_enter: false,
            keep_running: true,
            generator: GenOptions::default(),
            hold: false,
        }
    }
}

impl Settings {
    pub fn load() -> Settings {
        Self::load_in(&data_dir())
    }

    /// The settings of `dir`. A file that is there but cannot be read or understood is moved aside
    /// (`settings.json.bad`, `.bad2`…) before the defaults take over, so the next save does not write over it; if it
    /// cannot even be moved, nothing is saved this session (`hold`).
    pub fn load_in(dir: &std::path::Path) -> Settings {
        let path = dir.join("settings.json");
        match std::fs::read(&path) {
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

    pub fn save(&self) {
        self.save_in(&data_dir());
    }

    pub fn save_in(&self, dir: &std::path::Path) {
        if self.hold {
            return;
        }
        if let Ok(b) = serde_json::to_vec_pretty(self) {
            let _ = crate::vault::write_atomic(&dir.join("settings.json"), &b);
        }
    }
}

/// The shortcut used for the one chosen (`want`, an index of HOTKEYS): the same, or, when it writes a character on one of
/// the person's keyboards (Ctrl+Alt is AltGr: "ą" on a Polish one), the first of INSTEAD that writes none, and that character.
/// `writes`: what Ctrl+Alt with this key writes.
pub fn free_hotkey(want: usize, writes: impl Fn(u16) -> Option<char>) -> (usize, Option<char>) {
    let taken = |i: usize| {
        let (_, mods, vk) = HOTKEYS[i];
        if mods & 3 == 3 { writes(vk as u16) } else { None }
    };
    let want = want.min(HOTKEYS.len() - 1);
    match taken(want) {
        None => (want, None),
        Some(c) => (INSTEAD.into_iter().find(|&i| taken(i).is_none()).unwrap_or(want), Some(c)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On a Polish or US-International keyboard, Ctrl+Alt+A writes a letter: it is left to the keyboard.
    #[test]
    fn a_shortcut_that_writes_a_letter_is_not_taken() {
        let polish = |vk: u16| (vk == b'A' as u16).then_some('ą');
        assert_eq!(free_hotkey(0, polish), (3, Some('ą')));
        // US-International: á, ö, nothing on G
        let us_intl = |vk: u16| [(b'A', 'á'), (b'P', 'ö')].iter().find(|k| k.0 as u16 == vk).map(|k| k.1);
        assert_eq!(free_hotkey(0, us_intl), (3, Some('á')));
        assert_eq!(free_hotkey(2, us_intl), (3, Some('ö')));
        // a keyboard with a letter on G as well, then on all three
        assert_eq!(free_hotkey(0, |vk| (vk != b'P' as u16).then_some('x')), (2, Some('x')));
        assert_eq!(free_hotkey(0, |_| Some('x')), (1, Some('x')));
        assert_eq!(free_hotkey(2, polish), (2, None));
        assert_eq!(free_hotkey(1, |_| Some('x')), (1, None));
        assert_eq!(free_hotkey(99, |_| None), (3, None));
    }

    /// A settings file that cannot be read (damaged, or edited by hand with a mistake) is kept aside, never written
    /// over by the defaults at the next save.
    #[test]
    fn damaged_settings_are_kept_aside() {
        let dir = std::env::temp_dir().join(format!("plume-passwords-test-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let damaged = br#"{"autolock_min": 60, "hotkey": 2, "keep_runn"#;
        std::fs::write(dir.join("settings.json"), damaged).unwrap();
        let s = Settings::load_in(&dir);
        s.save_in(&dir);
        let aside = std::fs::read(dir.join("settings.json.bad")).ok();
        // a good file is read as it is
        let mine = Settings { autolock_min: 60, ..Settings::default() };
        mine.save_in(&dir);
        let again = Settings::load_in(&dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(s, Settings::default());
        assert_eq!(aside.as_deref(), Some(&damaged[..]), "the damaged settings were written over");
        assert_eq!(again, mine);
    }
}
