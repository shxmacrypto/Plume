//! What this app asks of Windows' text fields beyond the kit: a secret copied from one goes the way of every other copied
//! secret (`App::copy`: kept out of the clipboard history, cleared after the delay), and a field keeps no text once closed.

use crate::ui;
use plume_ui::window;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, WPARAM},
        UI::{
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{
                FindWindowExW, GWL_STYLE, GetParent, GetWindowLongW, GetWindowTextLengthW, GetWindowTextW, SendMessageW, SetWindowTextW, WM_COPY, WM_CUT,
                WM_NCDESTROY, WS_VISIBLE,
            },
        },
    },
    core::w,
};
use zeroize::Zeroizing;

const EM_GETSEL: u32 = 0x00B0;
const EM_REPLACESEL: u32 = 0x00C2;
const EM_GETPASSWORDCHAR: u32 = 0x00D2;
/// Ours among the field's subclasses (the kit's is 1).
const ID: usize = 2;

/// The text fields of the window: the kit makes one of one line and one of several, when they are first needed.
fn fields(parent: HWND) -> impl Iterator<Item = HWND> {
    let mut last = None;
    std::iter::from_fn(move || {
        last = unsafe { FindWindowExW(Some(parent), last, w!("EDIT"), None) }.ok();
        last
    })
}

/// The field just opened in `parent` holds a secret, or not.
pub fn watch(parent: HWND, secret: bool) {
    for h in fields(parent) {
        unsafe {
            let _ = SetWindowSubclass(h, Some(field_proc), ID, secret as usize);
        }
    }
}

/// Empties the fields of `parent`: every one, or those that are closed.
pub fn empty(parent: HWND, open_too: bool) {
    for h in fields(parent) {
        unsafe {
            // (its own style: the window around it may be hidden)
            let open = GetWindowLongW(h, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0;
            if (open_too || !open) && GetWindowTextLengthW(h) > 0 {
                let _ = SetWindowTextW(h, w!(""));
            }
        }
    }
}

fn masked(h: HWND) -> bool {
    unsafe { SendMessageW(h, EM_GETPASSWORDCHAR, None, None).0 != 0 }
}

/// The selected text of a field. None: nothing is selected.
fn selected(h: HWND) -> Option<Zeroizing<String>> {
    let (mut from, mut to) = (0u32, 0u32);
    unsafe {
        SendMessageW(h, EM_GETSEL, Some(WPARAM(&raw mut from as usize)), Some(LPARAM(&raw mut to as isize)));
        let mut text = Zeroizing::new(vec![0u16; GetWindowTextLengthW(h) as usize + 1]);
        let n = GetWindowTextW(h, &mut text) as usize;
        let part = text.get(from as usize..(to as usize).min(n)).filter(|p| !p.is_empty())?;
        Some(Zeroizing::new(String::from_utf16_lossy(part)))
    }
}

/// Ctrl+C, Ctrl+X, Ctrl+Insert, Shift+Delete and the field's own menu all come here as WM_COPY and WM_CUT.
unsafe extern "system" fn field_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, secret: usize) -> LRESULT {
    unsafe {
        match msg {
            // (a masked field refuses to copy: left to it)
            WM_COPY | WM_CUT if secret != 0 && !masked(h) => {
                if let (Some(text), Ok(parent)) = (selected(h), GetParent(h)) {
                    // (posted: the app may be busy with the very event this comes from)
                    window::Window { hwnd: parent }.sender().send(move |a, cx| {
                        if let Some(app) = ui::with_app(a) {
                            app.copy(&text, "field", cx);
                        }
                    });
                    if msg == WM_CUT {
                        // (1: Ctrl+Z brings it back)
                        SendMessageW(h, EM_REPLACESEL, Some(WPARAM(1)), Some(LPARAM(w!("").as_ptr() as isize)));
                    }
                }
                return LRESULT(0);
            }
            WM_NCDESTROY => {
                let _ = RemoveWindowSubclass(h, Some(field_proc), ID);
            }
            _ => {}
        }
        DefSubclassProc(h, msg, wp, lp)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WS_CHILD, WS_POPUP};

    const EM_SETSEL: u32 = 0x00B1;
    const EM_UNDO: u32 = 0x00C7;
    const EM_SETPASSWORDCHAR: u32 = 0x00CC;

    thread_local! {
        /// Copies that reached Windows' own field.
        static REACHED: Cell<u32> = const { Cell::new(0) };
    }

    /// Between the field and `field_proc`: the clipboard of the person at the PC is never touched.
    unsafe extern "system" fn guard(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _: usize, _: usize) -> LRESULT {
        if matches!(msg, WM_COPY | WM_CUT) {
            REACHED.set(REACHED.get() + 1);
            return LRESULT(0);
        }
        unsafe { DefSubclassProc(h, msg, wp, lp) }
    }

    /// A window never shown with the two fields the kit makes, the second one open.
    fn window() -> (HWND, HWND, HWND) {
        unsafe {
            let make = |class, style, parent| CreateWindowExW(WINDOW_EX_STYLE(0), class, None, style, 0, 0, 200, 100, parent, None, None, None).unwrap();
            let p = make(w!("STATIC"), WS_POPUP, None);
            let line = make(w!("EDIT"), WS_CHILD, Some(p));
            let many = make(w!("EDIT"), WS_CHILD | WS_VISIBLE | WINDOW_STYLE(4), Some(p));
            for h in [line, many] {
                let _ = SetWindowSubclass(h, Some(guard), 1, 0);
            }
            (p, line, many)
        }
    }

    fn send(h: HWND, msg: u32, a: usize, b: isize) {
        unsafe {
            SendMessageW(h, msg, Some(WPARAM(a)), Some(LPARAM(b)));
        }
    }

    fn text(h: HWND) -> String {
        let mut b = [0u16; 100];
        let n = unsafe { GetWindowTextW(h, &mut b) } as usize;
        String::from_utf16_lossy(&b[..n])
    }

    #[test]
    fn a_secret_is_copied_by_the_app_only() {
        let (p, line, many) = window();
        for (h, all, part) in [(line, "it's a secret", "a secret"), (many, "one\r\nsecret", "secret")] {
            unsafe { SetWindowTextW(h, &windows::core::HSTRING::from(all)).unwrap() };
            let from = all.len() - part.len();
            watch(p, true);
            REACHED.set(0);
            send(h, EM_SETSEL, from, from as isize);
            assert_eq!(selected(h), None);
            send(h, EM_SETSEL, from, -1);
            assert_eq!(selected(h).as_deref().map(String::as_str), Some(part));
            // Ctrl+C, then Ctrl+X, as the field gets them
            send(h, 0x0102, 3, 1);
            assert_eq!(text(h), all);
            send(h, 0x0102, 24, 1);
            assert_eq!(text(h), all[..from]);
            send(h, EM_UNDO, 0, 0);
            assert_eq!(text(h), all);
            assert_eq!(REACHED.get(), 0, "Windows' field copied a secret by itself");
            // the same field, for something that is no secret: as in every program
            watch(p, false);
            send(h, EM_SETSEL, 0, -1);
            send(h, WM_COPY, 0, 0);
            assert_eq!(REACHED.get(), 1);
        }
        // masked: Windows' field gets it, and refuses
        watch(p, true);
        send(line, EM_SETPASSWORDCHAR, '*' as usize, 0);
        REACHED.set(0);
        send(line, WM_COPY, 0, 0);
        assert_eq!(REACHED.get(), 1);
        let _ = unsafe { DestroyWindow(p) };
    }

    #[test]
    fn a_closed_field_keeps_nothing() {
        let (p, line, many) = window();
        let fill = || {
            for h in [line, many] {
                unsafe { SetWindowTextW(h, w!("a private note")).unwrap() };
            }
        };
        fill();
        empty(p, false);
        assert_eq!((text(line).as_str(), text(many).as_str()), ("", "a private note"));
        fill();
        empty(p, true);
        assert_eq!((text(line).as_str(), text(many).as_str()), ("", ""));
        let _ = unsafe { DestroyWindow(p) };
    }
}
