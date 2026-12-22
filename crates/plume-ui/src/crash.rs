//! When a Plume app closes because of a fault in it, one line is added to `%LOCALAPPDATA%\Plume\crashes.log`: when,
//! which app and version, the place in Plume's code, the kind of fault. Nothing of what the person was doing: a
//! message that could hold a text of theirs (a file name, a line of a mail) is left out. The file stays on the PC,
//! nothing sends it, and only the last lines are kept.
//!
//! Every app of the kit is watched from the moment it makes its [`super::Gfx`]; one that does work before calls
//! [`watch`] first thing in `main`.

use std::{path::PathBuf, sync::Once};

/// The lines kept in the file.
const KEEP: usize = 60;

/// From now on, a fault of this program on any thread leaves its line. Calling it again does nothing.
pub fn watch() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let Some(file) = file() else { return };
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let said = info.payload();
            let said = said.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| said.downcast_ref::<String>().cloned()).unwrap_or_default();
            let place = info.location().map(|l| format!("{}:{}", short(l.file()), l.line())).unwrap_or_default();
            let line = format!("{} {} {} {place} {} [{}]", now(), app(), version(), kind(&said), std::thread::current().name().unwrap_or("thread"));
            add(&file, &line);
            before(info);
        }));
    });
}

/// The file, or none: a program started by `cargo test`, or a test build without PLUME_CRASH_LOG, writes nothing in
/// the person's folder.
fn file() -> Option<PathBuf> {
    if let Some(f) = std::env::var_os("PLUME_CRASH_LOG") {
        return Some(f.into());
    }
    let exe = std::env::current_exe().ok()?;
    if cfg!(any(test, feature = "test-hook")) || exe.parent()?.file_name()? == "deps" {
        return None;
    }
    Some(super::look::plume_dir().join("crashes.log"))
}

fn app() -> String {
    std::env::current_exe().ok().and_then(|e| e.file_stem().map(|s| s.to_string_lossy().into_owned())).unwrap_or_default()
}

/// "2026-12-22 14:05", the PC's time.
fn now() -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:04}-{:02}-{:02} {:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute)
}

/// The version written in the program's file ("2.0.0"), "?" when it has none.
fn version() -> String {
    use windows::{
        Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VS_FIXEDFILEINFO, VerQueryValueW},
        core::{HSTRING, w},
    };
    let read = || unsafe {
        let exe = HSTRING::from(std::env::current_exe().ok()?.as_os_str());
        let size = GetFileVersionInfoSizeW(&exe, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&exe, None, size, data.as_mut_ptr() as *mut _).ok()?;
        let (mut p, mut n) = (std::ptr::null_mut(), 0u32);
        if !VerQueryValueW(data.as_ptr() as *const _, w!("\\"), &mut p, &mut n).as_bool() || (n as usize) < size_of::<VS_FIXEDFILEINFO>() {
            return None;
        }
        let v = std::ptr::read_unaligned(p as *const VS_FIXEDFILEINFO);
        Some(format!("{}.{}.{}", v.dwProductVersionMS >> 16, v.dwProductVersionMS & 0xffff, v.dwProductVersionLS >> 16))
    };
    read().unwrap_or_else(|| "?".into())
}

/// A source file as it is named in the project: without the folder of the PC that built the program.
fn short(file: &str) -> String {
    let parts: Vec<&str> = file.split(['\\', '/']).filter(|p| !p.is_empty()).collect();
    let absolute = file.starts_with(['\\', '/']) || file.get(1..2) == Some(":");
    let from = if absolute { parts.len().saturating_sub(3) } else { 0 };
    parts[from..].join("/")
}

/// What went wrong, without any text that could be the person's: the part of the message that Rust or Plume's code
/// writes itself, and the number of a Windows error.
fn kind(message: &str) -> String {
    // these hold numbers only
    const PLAIN: [&str; 6] = [
        "index out of bounds: the len is ",
        "attempt to ",
        "called `Option::unwrap()` on a `None` value",
        "range start index ",
        "range end index ",
        "slice index starts at ",
    ];
    let first = message.lines().next().unwrap_or_default();
    let mut out = if PLAIN.iter().any(|p| first.starts_with(p)) {
        first.chars().take(120).collect()
    } else if first.contains("char boundary") {
        "a text cut inside a character".to_string()
    } else if first.starts_with("called `Result::unwrap()`") {
        "called `Result::unwrap()` on an error".to_string()
    } else if first.contains("already borrowed") || first.contains("already mutably borrowed") {
        "already borrowed".to_string()
    } else {
        "a fault".to_string()
    };
    if let Some(code) = message.split_once("HRESULT(0x").and_then(|(_, c)| c.get(..8)).filter(|c| c.bytes().all(|b| b.is_ascii_hexdigit())) {
        out += &format!(", Windows error 0x{code}");
    }
    out
}

/// Adds the line, and lets the oldest go.
fn add(file: &std::path::Path, line: &str) {
    let old = std::fs::read(file).unwrap_or_default();
    let old = String::from_utf8_lossy(&old);
    let mut lines: Vec<&str> = old.lines().filter(|l| !l.trim().is_empty()).collect();
    lines.push(line);
    let text: String = lines[lines.len().saturating_sub(KEEP)..].iter().map(|l| format!("{l}\r\n")).collect();
    if let Some(dir) = file.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(file, text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_of_the_person_is_written() {
        // what a cut inside a character says: the text itself
        let m = r"byte index 14 is not a char boundary; it is inside 'é' (bytes 13..15) of `D:\Documents\Été chez Sam`";
        assert_eq!(kind(m), "a text cut inside a character");
        assert_eq!(kind("called `Result::unwrap()` on an `Err` value: Os { path: \"C:\\Users\\sam\\x.txt\" }"), "called `Result::unwrap()` on an error");
        assert_eq!(kind("cannot open sam@example.com"), "a fault");
        // what helps to find the fault stays
        assert_eq!(kind("index out of bounds: the len is 3 but the index is 7"), "index out of bounds: the len is 3 but the index is 7");
        assert_eq!(kind("window: Error { code: HRESULT(0x8899000C), message: \"Sam\" }"), "a fault, Windows error 0x8899000C");
    }

    #[test]
    fn the_place_has_no_folder_of_the_builder() {
        assert_eq!(short(r"apps\mail\src\main.rs"), "apps/mail/src/main.rs");
        assert_eq!(short(r"C:\Users\builder\.cargo\registry\src\index\tungstenite-0.26\src\lib.rs"), "tungstenite-0.26/src/lib.rs");
        assert_eq!(short("/rustc/abc/library/core/src/str/mod.rs"), "src/str/mod.rs");
    }

    #[test]
    fn the_file_stays_small() {
        let dir = std::env::temp_dir().join(format!("plume-ui-crash-{}", std::process::id()));
        let f = dir.join("a").join("crashes.log");
        for i in 0..KEEP + 5 {
            add(&f, &format!("line {i}"));
        }
        let t = std::fs::read_to_string(&f).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(t.lines().count(), KEEP);
        assert!(t.starts_with("line 5\r\n") && t.ends_with(&format!("line {}\r\n", KEEP + 4)));
    }
}
