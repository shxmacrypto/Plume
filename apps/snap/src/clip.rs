//! Writing the clipboard: a picture (PNG and the bitmap every app understands), a text, a file.

use crate::pic::{self, Bgra};
use std::path::Path;
use windows::{
    Win32::{
        Foundation::{GlobalFree, HANDLE, HWND},
        System::{
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData},
            Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        },
    },
    core::w,
};

const CF_DIB: u32 = 8;
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;

/// Tests leave the clipboard of the PC alone (PLUME_SNAP_CLIPBOARD=off, test builds): what would go there is kept here.
#[cfg(feature = "test-hook")]
pub mod fake {
    use std::cell::RefCell;
    thread_local! { static LAST: RefCell<Option<String>> = const { RefCell::new(None) }; }
    pub fn on() -> bool {
        std::env::var("PLUME_SNAP_CLIPBOARD").as_deref() == Ok("off")
    }
    pub fn put(what: String) {
        LAST.with(|l| *l.borrow_mut() = Some(what));
    }
    pub fn last() -> Option<String> {
        LAST.with(|l| l.borrow().clone())
    }
}

/// Gives a block of memory to the clipboard, which must be open.
unsafe fn give(format: u32, data: &[u8]) -> bool {
    unsafe {
        let Ok(mem) = GlobalAlloc(GMEM_MOVEABLE, data.len().max(1)) else { return false };
        let p = GlobalLock(mem) as *mut u8;
        if p.is_null() {
            let _ = GlobalFree(Some(mem));
            return false;
        }
        std::ptr::copy_nonoverlapping(data.as_ptr(), p, data.len());
        let _ = GlobalUnlock(mem);
        // (the clipboard owns the memory from now on, unless it refused it)
        if SetClipboardData(format, Some(HANDLE(mem.0))).is_err() {
            let _ = GlobalFree(Some(mem));
            return false;
        }
        true
    }
}

/// Puts these formats on the clipboard. False: another program holds it.
fn put(hwnd: HWND, formats: &[(u32, &[u8])]) -> bool {
    unsafe {
        // another program often reads the clipboard for a moment right after a change
        let mut open = false;
        for _ in 0..15 {
            open = OpenClipboard(Some(hwnd)).is_ok();
            if open {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        if !open {
            return false;
        }
        let ok = EmptyClipboard().is_ok() && formats.iter().fold(true, |ok, (f, d)| give(*f, d) && ok);
        let _ = CloseClipboard();
        ok
    }
}

/// What a picture is on the clipboard, prepared on any thread (encoding a large one takes a moment).
pub struct Ready {
    png: Vec<u8>,
    dib: Vec<u8>,
}

pub fn ready(b: &Bgra) -> Option<Ready> {
    Some(Ready { png: pic::encode(b, pic::Format::Png)?, dib: pic::to_dib(b) })
}

pub fn picture(hwnd: HWND, r: &Ready) -> bool {
    #[cfg(feature = "test-hook")]
    if fake::on() {
        fake::put(format!("picture:{}", r.png.len()));
        return true;
    }
    let png = unsafe { RegisterClipboardFormatW(w!("PNG")) };
    put(hwnd, &[(png, &r.png), (CF_DIB, &r.dib)])
}

pub fn text(hwnd: HWND, s: &str) -> bool {
    #[cfg(feature = "test-hook")]
    if fake::on() {
        fake::put(format!("text:{s}"));
        return true;
    }
    // (Windows' line ends, for the apps that need them)
    let bytes: Vec<u8> = s.replace("\r\n", "\n").replace('\n', "\r\n").encode_utf16().chain(Some(0)).flat_map(u16::to_le_bytes).collect();
    put(hwnd, &[(CF_UNICODETEXT, &bytes)])
}

/// The list of files Explorer uses (DROPFILES, then the paths): for the clipboard and for a drag.
pub fn dropfiles(files: &[&Path]) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    let mut b = Vec::new();
    b.extend_from_slice(&20u32.to_le_bytes());
    b.extend_from_slice(&[0u8; 12]); // pt, fNC
    b.extend_from_slice(&1u32.to_le_bytes()); // fWide
    for f in files {
        b.extend(f.as_os_str().encode_wide().chain(Some(0)).flat_map(u16::to_le_bytes));
    }
    b.extend_from_slice(&[0, 0]);
    b
}

/// A file (a video), as Explorer copies it.
pub fn file(hwnd: HWND, path: &Path) -> bool {
    #[cfg(feature = "test-hook")]
    if fake::on() {
        fake::put(format!("file:{}", path.display()));
        return true;
    }
    put(hwnd, &[(CF_HDROP, &dropfiles(&[path]))])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_of_files() {
        let b = dropfiles(&[Path::new("C:\\é.png")]);
        assert_eq!(&b[..4], &20u32.to_le_bytes());
        let units: Vec<u16> = b[20..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        assert_eq!(String::from_utf16(&units).unwrap(), "C:\\é.png\0\0");
    }
}
