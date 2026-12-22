//! The text on this PC's clipboard, for the device that is connected (once it may: `App::clip_ok`). A text that a
//! password manager marked as private is never given.
//! Tests: PLUME_VIEWER_FAKE_CLIPBOARD names a file that stands for the clipboard (test builds only).

use plume_ui::Window;
use windows::{
    Win32::{
        Foundation::HGLOBAL,
        System::{
            DataExchange::{CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW},
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        },
    },
    core::w,
};

const TEXT: u32 = 13; // CF_UNICODETEXT

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Copied {
    Text(String),
    /// Nothing copied, or a picture, files…
    NoText,
    /// Marked private by the program that copied it.
    Private,
    /// Another program holds the clipboard.
    Busy,
}

#[cfg(feature = "test-hook")]
fn fake() -> Option<std::path::PathBuf> {
    std::env::var_os("PLUME_VIEWER_FAKE_CLIPBOARD").map(Into::into)
}

pub fn read(win: &Window) -> Copied {
    #[cfg(feature = "test-hook")]
    if let Some(f) = fake() {
        return match std::fs::read_to_string(f) {
            Ok(t) if t == "private" => Copied::Private,
            Ok(t) => Copied::Text(t),
            Err(_) => Copied::NoText,
        };
    }
    unsafe {
        let mut tries = 0;
        while OpenClipboard(Some(win.hwnd)).is_err() {
            tries += 1;
            if tries == 6 {
                return Copied::Busy;
            }
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        let out = held();
        let _ = CloseClipboard();
        out
    }
}

/// The clipboard is open. The text, unless it is marked private (the marks of Windows' own clipboard history).
unsafe fn held() -> Copied {
    unsafe {
        let there = |f: u32| f != 0 && IsClipboardFormatAvailable(f).is_ok();
        if there(RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"))) {
            return Copied::Private;
        }
        let include = RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory"));
        if there(include) && bytes(include).is_some_and(|b| b.len() >= 4 && b[..4] == [0; 4]) {
            return Copied::Private;
        }
        let Some(b) = there(TEXT).then(|| bytes(TEXT)).flatten() else { return Copied::NoText };
        let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|u| *u != 0).collect();
        // (one line end, as everywhere but in Windows)
        Copied::Text(String::from_utf16_lossy(&units).replace("\r\n", "\n"))
    }
}

unsafe fn bytes(format: u32) -> Option<Vec<u8>> {
    unsafe {
        let h = HGLOBAL(GetClipboardData(format).ok()?.0);
        let p = GlobalLock(h) as *const u8;
        if p.is_null() {
            return None;
        }
        let out = std::slice::from_raw_parts(p, GlobalSize(h)).to_vec();
        let _ = GlobalUnlock(h);
        Some(out)
    }
}

/// A text from the viewer, put on this PC's clipboard.
pub fn write(win: &Window, text: &str) -> bool {
    let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
    #[cfg(feature = "test-hook")]
    if let Some(f) = fake() {
        return std::fs::write(f, &text).is_ok();
    }
    win.copy_text(&text)
}
