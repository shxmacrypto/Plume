//! The name of a program as people know it: "Microsoft Edge" rather than "msedge.exe".

use std::path::Path;
use windows::{
    Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
    core::{HSTRING, PCWSTR, w},
};

/// The "File description" written in a program, in the language it gives first. Reads the file: not on the
/// interface's thread.
pub fn description(path: &Path) -> Option<String> {
    let file = HSTRING::from(path.as_os_str());
    unsafe {
        let size = GetFileVersionInfoSizeW(&file, None);
        if size == 0 || size > 4 << 20 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&file, None, size, data.as_mut_ptr() as _).ok()?;
        let query = |what: PCWSTR| {
            let mut p = std::ptr::null_mut();
            let mut n = 0u32;
            VerQueryValueW(data.as_ptr() as _, what, &mut p, &mut n).as_bool().then_some((p as *const u16, n as usize)).filter(|(p, n)| !p.is_null() && *n > 0)
        };
        let (p, n) = query(w!("\\VarFileInfo\\Translation"))?;
        if n < 4 {
            return None;
        }
        let (lang, page) = (p.read_unaligned(), p.add(1).read_unaligned());
        let (p, n) = query(PCWSTR(HSTRING::from(format!("\\StringFileInfo\\{lang:04x}{page:04x}\\FileDescription")).as_ptr()))?;
        let s: Vec<u16> = (0..n).map(|i| p.add(i).read_unaligned()).take_while(|c| *c != 0).collect();
        Some(String::from_utf16_lossy(&s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_of_windows_has_a_name() {
        let win = std::env::var("WINDIR").unwrap();
        assert!(description(&Path::new(&win).join("System32").join("notepad.exe")).is_some_and(|n| !n.trim().is_empty()));
        assert_eq!(description(Path::new(r"C:\no such program.exe")), None);
    }
}
