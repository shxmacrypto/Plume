//! The Print Screen key taken over, on demand.
//!
//! Windows 11 gives that key to the Snipping Tool (Settings, Accessibility, Keyboard). To receive it, Plume Snap
//! registers it as a shortcut and turns that one setting off; what the setting was is remembered, and put back when the
//! option is switched off or Plume Snap uninstalled, unless something else has changed it in the meantime.

use windows::{
    Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_DWORD, RRF_RT_REG_DWORD, RegCloseKey, RegCreateKeyExW, RegDeleteKeyValueW, RegGetValueW, RegSetValueExW,
    },
    core::HSTRING,
};

const VALUE: &str = "PrintScreenKeyForSnippingEnabled";
/// "There was no value" in the settings file.
pub const ABSENT: i32 = -1;

/// Where Windows keeps it (tests use another key: PLUME_SNAP_KEYBOARD_KEY).
fn key() -> String {
    #[cfg(any(test, feature = "test-hook"))]
    if let Ok(k) = std::env::var("PLUME_SNAP_KEYBOARD_KEY") {
        return k;
    }
    r"Control Panel\Keyboard".to_string()
}

fn read(key: &str) -> Option<u32> {
    let (mut v, mut size) = (0u32, 4u32);
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(VALUE), RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as _), Some(&mut size))
            .is_ok()
            .then_some(v)
    }
}

fn write(key: &str, v: Option<u32>) -> bool {
    unsafe {
        let Some(v) = v else {
            return RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(VALUE)).is_ok() || read(key).is_none();
        };
        let mut h = HKEY::default();
        if RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(key), None, None, Default::default(), KEY_SET_VALUE, None, &mut h, None).is_err() {
            return false;
        }
        let ok = RegSetValueExW(h, &HSTRING::from(VALUE), None, REG_DWORD, Some(&v.to_le_bytes())).is_ok();
        let _ = RegCloseKey(h);
        ok
    }
}

/// Windows stops using the key. Returns what to remember (`was`: already remembered, it is kept). None: refused.
pub fn take(was: Option<i32>) -> Option<i32> {
    take_in(&key(), was)
}

fn take_in(key: &str, was: Option<i32>) -> Option<i32> {
    let now = read(key);
    let remember = was.unwrap_or(now.map_or(ABSENT, |v| v.min(1) as i32));
    (now == Some(0) || write(key, Some(0))).then_some(remember)
}

/// Puts back what was there. Nothing when somebody changed the setting since.
pub fn give_back(was: Option<i32>) {
    give_back_in(&key(), was);
}

fn give_back_in(key: &str, was: Option<i32>) {
    let Some(was) = was else { return };
    if read(key) == Some(0) {
        let _ = write(key, u32::try_from(was).ok());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::RegDeleteTreeW;

    #[test]
    fn taken_and_given_back() {
        let k = format!(r"Software\Plume-test-snap-{}", std::process::id());
        for before in [None, Some(1), Some(0)] {
            assert!(write(&k, before));
            let was = take_in(&k, None);
            assert_eq!(was, Some(before.map_or(ABSENT, |v| v as i32)));
            assert_eq!(read(&k), Some(0));
            // taken again (the next start): what was there first is still what is remembered
            assert_eq!(take_in(&k, was), was);
            give_back_in(&k, was);
            assert_eq!(read(&k), before);
        }
        // the user turned it on in Windows' settings meanwhile: their choice stays
        write(&k, None);
        let was = take_in(&k, None);
        write(&k, Some(1));
        give_back_in(&k, was);
        assert_eq!(read(&k), Some(1));
        // never taken: nothing is touched
        give_back_in(&k, None);
        assert_eq!(read(&k), Some(1));
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(k));
        }
    }
}
