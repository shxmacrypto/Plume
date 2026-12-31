//! What the "Copy" buttons of the interface put on the clipboard. The interface cannot do it by itself: a browser gives the clipboard to
//! pages it calls secure only, and Plume's own address is not one of them. A password also carries the marks that keep it out of the
//! clipboard history and of the cloud clipboard.

/// Windows' numbers for a text (UTF-16) and for a picture (`BITMAPINFOHEADER`, then its pixels).
pub const TEXT: u32 = 13;
pub const DIB: u32 = 8;

/// A text as the clipboard wants it.
pub fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().chain(Some(0)).flat_map(u16::to_le_bytes).collect()
}

/// The picture of a QR code: `n` modules a side, `k` pixels each, `dark` is a text of n × n "0" and "1", line after line.
pub fn qr_dib(n: usize, k: usize, dark: &str) -> Option<Vec<u8>> {
    let m = dark.as_bytes();
    if !(1..=200).contains(&n) || !(1..=64).contains(&k) || n * k > 1024 || m.len() != n * n {
        return None;
    }
    let side = n * k;
    let line = (side * 3).next_multiple_of(4);
    let mut out = Vec::with_capacity(40 + line * side);
    for v in [40, side as u32, side as u32, 1 | 24 << 16, 0, (line * side) as u32, 0, 0, 0, 0] {
        out.extend(v.to_le_bytes());
    }
    // (the last line of the picture comes first)
    for y in (0..side).rev() {
        let from = out.len();
        for x in 0..side {
            out.extend([if m[y / k * n + x / k] == b'1' { 0u8 } else { 255 }; 3]);
        }
        out.resize(from + line, 0);
    }
    Some(out)
}

/// As much of a copied text as an address bar can use (UTF-16 units).
const LONGEST: usize = 32 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clear {
    Done,
    /// Something else was copied since: it is left alone.
    NotOurs,
    /// Another program holds the clipboard: to be tried again.
    Held,
}

#[cfg_attr(feature = "test-hook", allow(dead_code))]
mod real {
    use super::Clear;
    use windows::{
        Win32::{
            Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND},
            System::{
                DataExchange::{
                    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
                    RegisterClipboardFormatW, SetClipboardData,
                },
                Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock},
            },
        },
        core::{PCWSTR, w},
    };

    pub const MARKS: [PCWSTR; 3] = [w!("ExcludeClipboardContentFromMonitorProcessing"), w!("CanIncludeInClipboardHistory"), w!("CanUploadToCloudClipboard")];

    /// Opens the clipboard, trying a few times (another program may hold it for a moment).
    fn open(hwnd: Option<HWND>) -> bool {
        for _ in 0..10 {
            if unsafe { OpenClipboard(hwnd) }.is_ok() {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        false
    }

    fn put(fmt: u32, bytes: &[u8]) -> bool {
        unsafe {
            let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, bytes.len().max(1)) else { return false };
            let p = GlobalLock(mem) as *mut u8;
            if p.is_null() {
                let _ = GlobalFree(Some(mem));
                return false;
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
            let _ = GlobalUnlock(mem);
            if SetClipboardData(fmt, Some(HANDLE(mem.0))).is_ok() {
                return true; // (the block is the clipboard's from now on)
            }
            let p = GlobalLock(mem) as *mut u8;
            if !p.is_null() {
                std::ptr::write_bytes(p, 0, bytes.len());
                let _ = GlobalUnlock(mem);
            }
            let _ = GlobalFree(Some(mem));
            false
        }
    }

    pub fn copy(hwnd: Option<HWND>, fmt: u32, bytes: &[u8], secret: bool) -> Option<u32> {
        if !open(hwnd) {
            return None;
        }
        unsafe {
            let _ = EmptyClipboard();
            let ok = put(fmt, bytes);
            if secret {
                for m in MARKS {
                    put(RegisterClipboardFormatW(m), &0u32.to_le_bytes());
                }
            }
            let _ = CloseClipboard();
            ok.then(|| GetClipboardSequenceNumber())
        }
    }

    pub fn has_text() -> bool {
        unsafe { IsClipboardFormatAvailable(super::TEXT) }.is_ok()
    }

    pub fn text(hwnd: Option<HWND>) -> Option<String> {
        if !open(hwnd) {
            return None;
        }
        unsafe {
            let text = GetClipboardData(super::TEXT).ok().and_then(|h| {
                let mem = HGLOBAL(h.0);
                let p = GlobalLock(mem) as *const u16;
                if p.is_null() {
                    return None;
                }
                let all = std::slice::from_raw_parts(p, (GlobalSize(mem) / 2).min(super::LONGEST));
                let text = String::from_utf16_lossy(all.split(|c| *c == 0).next().unwrap_or(&[]));
                let _ = GlobalUnlock(mem);
                Some(text)
            });
            let _ = CloseClipboard();
            text
        }
    }

    pub fn clear_if_ours(hwnd: Option<HWND>, seq: u32) -> Clear {
        if unsafe { GetClipboardSequenceNumber() } != seq {
            return Clear::NotOurs;
        }
        if !open(hwnd) {
            return Clear::Held;
        }
        unsafe {
            // (copied between the two: not ours any more)
            let ours = GetClipboardSequenceNumber() == seq;
            let done = ours && EmptyClipboard().is_ok();
            let _ = CloseClipboard();
            if !ours {
                Clear::NotOurs
            } else if done {
                Clear::Done
            } else {
                Clear::Held
            }
        }
    }
}

/// `copy(window, fmt, bytes, secret)`: copies `bytes` (`secret`: a password) → the number of this copy, to know later whether it is still
/// there. `clear_if_ours(window, number)`: empties the clipboard if it still holds that copy. `text(window)`: the text that was copied,
/// read only when the person pastes; `has_text()` only asks whether there is one.
#[cfg(not(feature = "test-hook"))]
pub use real::{clear_if_ours, copy, has_text, text};

/// Test builds never touch the clipboard of the person: what would go there is written, a line each time, in `PLUME_TEST_CLIPBOARD`.
#[cfg(feature = "test-hook")]
fn note(v: serde_json::Value) {
    use std::io::Write;
    let f = std::env::var_os("PLUME_TEST_CLIPBOARD").and_then(|p| std::fs::OpenOptions::new().create(true).append(true).open(p).ok());
    if let Some(mut f) = f {
        let _ = writeln!(f, "{v}");
    }
}

#[cfg(feature = "test-hook")]
pub fn copy(_: Option<windows::Win32::Foundation::HWND>, fmt: u32, bytes: &[u8], secret: bool) -> Option<u32> {
    let text: String = bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c) as u8 as char).take_while(|c| *c != '\0').collect();
    note(serde_json::json!({"fmt": fmt, "len": bytes.len(), "text": if fmt == TEXT { text } else { String::new() }, "secret": secret}));
    Some(1)
}

/// (test builds: what the person "copied" is the content of the file `PLUME_TEST_PASTE`)
#[cfg(feature = "test-hook")]
pub fn text(_: Option<windows::Win32::Foundation::HWND>) -> Option<String> {
    let t = std::fs::read_to_string(std::env::var_os("PLUME_TEST_PASTE")?).ok()?;
    Some(t.chars().take(LONGEST).collect())
}

#[cfg(feature = "test-hook")]
pub fn has_text() -> bool {
    text(None).is_some()
}

#[cfg(feature = "test-hook")]
pub fn clear_if_ours(_: Option<windows::Win32::Foundation::HWND>, seq: u32) -> Clear {
    note(serde_json::json!({"cleared": seq}));
    Clear::Done
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::{
        Win32::{Foundation::*, System::DataExchange::*, System::Memory::*},
        core::{BOOL, PCWSTR},
    };

    #[test]
    fn a_qr_code_becomes_a_picture() {
        let d = qr_dib(2, 3, "1001").unwrap();
        let word = |i: usize| u32::from_le_bytes(d[i..i + 4].try_into().unwrap());
        assert_eq!((word(0), word(4), word(8), word(12), word(20)), (40, 6, 6, 1 | 24 << 16, 120));
        assert_eq!(d.len(), 40 + 20 * 6);
        let px = |x: usize, y: usize| d[40 + (5 - y) * 20 + x * 3]; // from the top
        assert_eq!([px(0, 0), px(2, 2), px(3, 0), px(0, 3), px(5, 5)], [0, 0, 255, 255, 0]);
        for bad in [(0, 1, ""), (2, 3, "100"), (2, 65, "1001"), (200, 6, "1")] {
            assert!(qr_dib(bad.0, bad.1, bad.2).is_none());
        }
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn CreateWindowStationW(name: PCWSTR, flags: u32, access: u32, sa: *const core::ffi::c_void) -> HANDLE;
        fn SetProcessWindowStation(s: HANDLE) -> BOOL;
    }

    fn held(fmt: u32) -> Option<Vec<u8>> {
        unsafe {
            OpenClipboard(None).unwrap();
            let v = GetClipboardData(fmt).ok().map(|h| {
                let m = HGLOBAL(h.0);
                let v = std::slice::from_raw_parts(GlobalLock(m) as *const u8, GlobalSize(m)).to_vec();
                let _ = GlobalUnlock(m);
                v
            });
            let _ = CloseClipboard();
            v
        }
    }

    /// The real functions, on the clipboard of a window station made for this test: the one of the person is never opened. The station
    /// belongs to a whole program, so the test runs again as a program of its own.
    #[test]
    fn copied_marked_and_cleared() {
        const ALONE: &str = "PLUME_TEST_CLIP_ALONE";
        if std::env::var_os(ALONE).is_none() {
            let me = std::env::current_exe().unwrap();
            let r = std::process::Command::new(me).args(["--exact", "clip::tests::copied_marked_and_cleared", "--nocapture"]).env(ALONE, "1").output().unwrap();
            assert!(r.status.success(), "{}{}", String::from_utf8_lossy(&r.stdout), String::from_utf8_lossy(&r.stderr));
            return;
        }
        unsafe {
            let s = CreateWindowStationW(PCWSTR::null(), 0, 0x37F, std::ptr::null());
            assert!(!s.is_invalid() && SetProcessWindowStation(s).as_bool(), "no station of its own: nothing is tried");
        }
        let seq = real::copy(None, TEXT, &wide("pass é 1"), true).unwrap();
        assert_eq!(held(TEXT).map(|v| v[..18].to_vec()), Some(wide("pass é 1")));
        assert!(real::has_text());
        assert_eq!(real::text(None).as_deref(), Some("pass é 1"));
        for m in real::MARKS {
            assert_eq!(held(unsafe { RegisterClipboardFormatW(m) }).map(|v| v[..4].to_vec()), Some(vec![0; 4]));
        }
        // something else copied since: left alone
        let next = real::copy(None, TEXT, &wide("other"), false).unwrap();
        assert_eq!(real::clear_if_ours(None, seq), Clear::NotOurs);
        assert_eq!(held(TEXT).map(|v| v[..12].to_vec()), Some(wide("other")));
        assert_eq!(held(unsafe { RegisterClipboardFormatW(real::MARKS[0]) }), None);
        assert_eq!(real::clear_if_ours(None, next), Clear::Done);
        assert_eq!(held(TEXT), None);
        assert_eq!((real::has_text(), real::text(None)), (false, None));
        let dib = qr_dib(2, 3, "1001").unwrap();
        real::copy(None, DIB, &dib, false).unwrap();
        assert_eq!(held(DIB).map(|v| v[..dib.len()].to_vec()), Some(dib));
    }
}
