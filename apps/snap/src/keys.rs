//! The shortcuts that work everywhere, registered with Windows (RegisterHotKey: no keyboard hook, Plume Snap never
//! sees the other keys). One per action; only the first has keys by default.

use windows::Win32::{
    Foundation::HWND,
    UI::Input::KeyboardAndMouse::{
        GetKeyNameTextW, HOT_KEY_MODIFIERS, MAPVK_VK_TO_VSC, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, MapVirtualKeyW, RegisterHotKey,
        UnregisterHotKey,
    },
};

/// The Print Screen key.
pub const PRINT: u16 = 0x2C;
/// The identifier of the Print Screen key taken over (`prtsc`), after those of the shortcuts.
pub const PRINT_ID: i32 = 100;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hotkey {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub win: bool,
    pub vk: u16,
}

/// A key's name, as shown and saved.
pub fn key_name(vk: u16) -> Option<String> {
    Some(match vk {
        0x30..=0x39 | 0x41..=0x5A => (vk as u8 as char).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x60..=0x69 => format!("Num{}", vk - 0x60),
        0x20 => "Space".into(),
        0x2C => "PrintScreen".into(),
        0x2D => "Insert".into(),
        0x24 => "Home".into(),
        0x23 => "End".into(),
        0x21 => "PageUp".into(),
        0x22 => "PageDown".into(),
        0x13 => "Pause".into(),
        // the keys whose sign changes with the keyboard keep a neutral name
        0xBA..=0xC0 | 0xDB..=0xDF | 0xE2 => format!("Key{vk:02X}"),
        _ => return None,
    })
}

fn key_of(name: &str) -> Option<u16> {
    (0u16..=0xFF).find(|vk| key_name(*vk).is_some_and(|k| k.eq_ignore_ascii_case(name)))
}

/// The name shown for a key: for the signs, what is printed on this keyboard ("²", "é").
fn shown(vk: u16) -> String {
    let name = key_name(vk).unwrap_or_default();
    if !name.starts_with("Key") {
        return name;
    }
    let mut buf = [0u16; 32];
    let n = unsafe {
        let scan = MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC);
        GetKeyNameTextW((scan << 16) as i32, &mut buf)
    };
    if n > 0 { String::from_utf16_lossy(&buf[..n as usize]) } else { name }
}

impl Hotkey {
    /// "Win+Alt+S" (at least one of Ctrl, Alt, Win, unless the key is Print Screen, Pause or F13 to F24).
    pub fn parse(s: &str) -> Option<Hotkey> {
        let mut h = Hotkey::default();
        let parts: Vec<&str> = s.split('+').map(str::trim).filter(|p| !p.is_empty()).collect();
        let (key, mods) = parts.split_last()?;
        for m in mods {
            match m.to_lowercase().as_str() {
                "ctrl" | "control" => h.ctrl = true,
                "shift" => h.shift = true,
                "alt" => h.alt = true,
                "win" | "windows" => h.win = true,
                _ => return None,
            }
        }
        h.vk = key_of(key)?;
        h.valid().then_some(h)
    }

    pub fn valid(&self) -> bool {
        let alone = matches!(self.vk, PRINT | 0x13 | 0x7C..=0x87);
        (self.ctrl || self.alt || self.win || alone) && key_name(self.vk).is_some()
    }

    fn with(&self, key: &str) -> String {
        let mut s = String::new();
        for (on, n) in [(self.win, "Win+"), (self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")] {
            if on {
                s.push_str(n);
            }
        }
        s + key
    }

    /// What is held now, without a key.
    pub fn held() -> Hotkey {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
        let on = |k: u16| unsafe { GetKeyState(k as i32) } < 0;
        Hotkey { ctrl: on(VK_CONTROL.0), shift: on(VK_SHIFT.0), alt: on(VK_MENU.0), win: crate::sys::win_down(), vk: 0 }
    }

    /// As it is saved.
    pub fn code(&self) -> String {
        self.with(&key_name(self.vk).unwrap_or_default())
    }

    /// As it is shown.
    pub fn label(&self) -> String {
        self.with(&shown(self.vk))
    }

    /// Gives it to Windows. False: another program has it.
    pub fn register(&self, hwnd: HWND, id: i32) -> bool {
        let mut m = MOD_NOREPEAT;
        for (on, f) in [(self.ctrl, MOD_CONTROL), (self.shift, MOD_SHIFT), (self.alt, MOD_ALT), (self.win, MOD_WIN)] {
            if on {
                m |= f;
            }
        }
        unsafe { RegisterHotKey(Some(hwnd), id, HOT_KEY_MODIFIERS(m.0), self.vk as u32).is_ok() }
    }
}

pub fn unregister(hwnd: HWND, id: i32) {
    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), id);
    }
}

/// Tests take no shortcut of the PC (PLUME_SNAP_HOTKEYS=none, test builds).
pub fn off_for_test() -> bool {
    cfg!(feature = "test-hook") && std::env::var("PLUME_SNAP_HOTKEYS").is_ok_and(|v| v.eq_ignore_ascii_case("none"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_write_back() {
        let h = Hotkey::parse("Win+Alt+S").unwrap();
        assert!(h.win && h.alt && !h.ctrl && !h.shift && h.vk == 0x53);
        assert_eq!(h.code(), "Win+Alt+S");
        assert_eq!(Hotkey::parse("alt + win + s"), Some(h));
        assert_eq!(Hotkey::parse("PrintScreen").unwrap().code(), "PrintScreen");
        assert_eq!(Hotkey::parse("Ctrl+PrintScreen").unwrap().vk, PRINT);
        assert_eq!(Hotkey::parse("F13").unwrap().vk, 0x7C);
        for bad in ["S", "Shift+S", "F5", "Hyper+S", "Ctrl+", "Ctrl+Nope", ""] {
            assert!(Hotkey::parse(bad).is_none(), "{bad}");
        }
        // every key that has a name comes back from it
        for vk in 0..=0xFFu16 {
            if key_name(vk).is_some() {
                let h = Hotkey { ctrl: true, vk, ..Default::default() };
                assert_eq!(Hotkey::parse(&h.code()), Some(h));
            }
        }
    }
}
