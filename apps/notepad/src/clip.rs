//! The clipboard: text in and out. In a test build driven by a script, a clipboard of its own is used, so the
//! user's clipboard is never touched.

use plume_ui::Window;

#[cfg(feature = "test-hook")]
thread_local! {
    static FAKE: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) };
}

#[cfg(feature = "test-hook")]
fn fake() -> bool {
    std::env::var_os("PLUME_NOTEPAD_TEST_PORT").is_some()
}

/// Puts text on the clipboard (with Windows line endings).
pub fn set(win: Window, text: &str) -> bool {
    let text = text.replace('\n', "\r\n");
    #[cfg(feature = "test-hook")]
    if fake() {
        FAKE.with(|f| *f.borrow_mut() = text);
        return true;
    }
    win.copy_text(&text)
}

/// Opens the clipboard, tried again for a moment: another program, a clipboard history for example, may be reading it at
/// this very instant (`Window::copy_text` waits as long).
fn patiently(mut open: impl FnMut() -> bool) -> bool {
    for tries in 0..6 {
        if tries > 0 {
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        if open() {
            return true;
        }
    }
    false
}

/// The text on the clipboard, if any.
pub fn get(win: Window) -> Option<String> {
    #[cfg(feature = "test-hook")]
    if fake() {
        let _ = win;
        return Some(FAKE.with(|f| f.borrow().clone()));
    }
    use windows::Win32::{
        Foundation::HGLOBAL,
        System::{
            DataExchange::{CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard},
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        },
    };
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT).is_err() || !patiently(|| OpenClipboard(Some(win.hwnd)).is_ok()) {
            return None;
        }
        let mut out = None;
        if let Ok(h) = GetClipboardData(CF_UNICODETEXT) {
            let mem = HGLOBAL(h.0);
            let p = GlobalLock(mem) as *const u16;
            if !p.is_null() {
                let max = GlobalSize(mem) / 2;
                let s = std::slice::from_raw_parts(p, max);
                let n = s.iter().position(|&c| c == 0).unwrap_or(max);
                out = Some(String::from_utf16_lossy(&s[..n]));
                let _ = GlobalUnlock(mem);
            }
        }
        let _ = CloseClipboard();
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A clipboard another program holds for a moment is opened once it is free; one held all along is given up soon.
    #[test]
    fn the_clipboard_is_waited_for_a_moment() {
        let start = std::time::Instant::now();
        assert!(patiently(|| start.elapsed().as_millis() >= 40));
        let mut tries = 0;
        assert!(!patiently(|| {
            tries += 1;
            false
        }));
        assert_eq!(tries, 6);
        assert!(patiently(|| true));
    }
}
