//! "Start with Windows": a value of the Run key of HKCU, and Windows' own switch for it (Settings > Apps > Startup,
//! the Task Manager), which it keeps apart. The app's switch says what Windows really does, and turning it on again
//! takes Windows' "off" away.

use windows::{
    Win32::{
        Foundation::ERROR_SUCCESS,
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteKeyValueW, RegGetValueW,
            RegSetValueExW,
        },
    },
    core::HSTRING,
};

/// Windows' Run key. Tests give a key of their own instead, never this one.
pub const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// Where Windows keeps its switches for the values of `run`; for the key of a test, a key beside it.
fn approved(run: &str) -> String {
    match run.strip_suffix(r"\Run").filter(|_| run.eq_ignore_ascii_case(RUN)) {
        Some(parent) => format!(r"{parent}\Explorer\StartupApproved\Run"),
        None => format!("{run}Approved"),
    }
}

fn written(run: &str, name: &str) -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(run), &HSTRING::from(name), RRF_RT_REG_SZ, None, None, None) == ERROR_SUCCESS }
}

/// Windows' switch is off: its mark (12 bytes) starts with an odd byte.
fn switched_off(run: &str, name: &str) -> bool {
    let mut buf = [0u8; 64];
    let mut len = buf.len() as u32;
    let r = unsafe {
        let (key, name) = (HSTRING::from(approved(run)), HSTRING::from(name));
        RegGetValueW(HKEY_CURRENT_USER, &key, &name, RRF_RT_REG_BINARY, None, Some(buf.as_mut_ptr() as _), Some(&mut len))
    };
    r == ERROR_SUCCESS && len > 0 && buf[0] & 1 == 1
}

fn delete(key: &str, name: &str) {
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name));
    }
}

/// Does Windows start the app of the value `name`? `run`: [`RUN`], or a test's key.
pub fn on(run: &str, name: &str) -> bool {
    written(run, name) && !switched_off(run, name)
}

/// Writes the value (`Some`: the command line) or removes it. True when the registry now says what was asked.
pub fn set(run: &str, name: &str, command: Option<&str>) -> bool {
    delete(&approved(run), name);
    let Some(command) = command else {
        delete(run, name);
        return !written(run, name);
    };
    unsafe {
        let mut key = HKEY::default();
        if RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(run), None, None, Default::default(), KEY_SET_VALUE, None, &mut key, None) != ERROR_SUCCESS {
            return false;
        }
        let wide: Vec<u8> = command.encode_utf16().chain(Some(0)).flat_map(u16::to_le_bytes).collect();
        let ok = RegSetValueExW(key, &HSTRING::from(name), None, REG_SZ, Some(&wide)) == ERROR_SUCCESS;
        let _ = RegCloseKey(key);
        ok && on(run, name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Registry::{REG_BINARY, RegDeleteTreeW};

    #[test]
    fn windows_own_switches_are_beside_its_run_key() {
        assert_eq!(approved(RUN), r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
        // a test's key never leads to Windows' own
        assert_eq!(approved(r"Software\PlumeKitTest\Run"), r"Software\PlumeKitTest\RunApproved");
    }

    /// In a key of its own, removed at the end.
    #[test]
    fn windows_own_switch_counts() {
        let root = format!(r"Software\PlumeKitTest{}", std::process::id());
        let run = format!(r"{root}\Run");
        assert!(!on(&run, "App"));
        assert!(set(&run, "App", Some("\"C:\\a b\\app.exe\" --background")) && on(&run, "App"));
        // turned off in Windows' settings: the app says so, and turning it on again works
        unsafe {
            let mut key = HKEY::default();
            let name = HSTRING::from(approved(&run));
            assert!(RegCreateKeyExW(HKEY_CURRENT_USER, &name, None, None, Default::default(), KEY_SET_VALUE, None, &mut key, None) == ERROR_SUCCESS);
            assert!(RegSetValueExW(key, &HSTRING::from("App"), None, REG_BINARY, Some(&[3, 0, 0, 0, 9, 9, 9, 9, 9, 9, 9, 9])) == ERROR_SUCCESS);
            let _ = RegCloseKey(key);
        }
        assert!(!on(&run, "App"));
        assert!(set(&run, "App", Some("app.exe")) && on(&run, "App"));
        assert!(set(&run, "App", None) && !on(&run, "App"));
        unsafe {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&root));
        }
    }
}
