//! Windows around the window: the icon near the clock (with "keep running" on, Plume Mail stays there when its window is
//! closed) and the Windows notifications that come from it. Adapted from Plume Calendar's.
//!
//! In a test profile none of this reaches the desktop of the person at the PC: `quiet` is true, nothing is shown.

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::{NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_USER, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR},
};

/// The message the icon sends to the window.
pub const WM_TRAY: u32 = WM_APP + 61;
/// In `WM_TRAY`'s lParam: the Windows notification was clicked.
pub const BALLOON_CLICK: u32 = windows::Win32::UI::Shell::NIN_BALLOONUSERCLICK;
pub const MENU_OPEN: u32 = 1;
pub const MENU_WRITE: u32 = 2;
pub const MENU_QUIT: u32 = 3;

/// A test profile: the desktop is left alone.
fn quiet() -> bool {
    cfg!(any(test, feature = "test-hook")) && std::env::var_os("PLUME_MAIL_PROFILE").is_some()
}

fn copy(dst: &mut [u16], s: &str) {
    for (i, u) in s.encode_utf16().take(dst.len() - 1).enumerate() {
        dst[i] = u;
    }
}

fn data(hwnd: HWND, tip: &str) -> NOTIFYICONDATAW {
    let mut d = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        ..Default::default()
    };
    unsafe {
        if let Ok(inst) = GetModuleHandleW(None) {
            d.hIcon = LoadIconW(Some(inst.into()), PCWSTR(1 as _)).unwrap_or_default();
        }
    }
    copy(&mut d.szTip, tip);
    d
}

/// Puts the icon near the clock, or changes its words if it is there.
pub fn tray_add(hwnd: HWND, tip: &str) {
    if quiet() {
        return;
    }
    unsafe {
        let d = data(hwnd, tip);
        if !Shell_NotifyIconW(NIM_MODIFY, &d).as_bool() {
            let _ = Shell_NotifyIconW(NIM_ADD, &d);
        }
    }
}

pub fn tray_remove(hwnd: HWND) {
    if quiet() {
        return;
    }
    unsafe {
        let d = data(hwnd, "");
        let _ = Shell_NotifyIconW(NIM_DELETE, &d);
    }
}

/// A Windows notification from the icon (which must be there). A click on it comes back as `WM_TRAY`.
pub fn notify(hwnd: HWND, tip: &str, title: &str, text: &str) {
    if quiet() {
        return;
    }
    unsafe {
        let mut d = data(hwnd, tip);
        d.uFlags = NIF_INFO;
        d.dwInfoFlags = NIIF_USER;
        copy(&mut d.szInfoTitle, title);
        copy(&mut d.szInfo, text);
        let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
    }
}

/// The icon's menu; returns the chosen command (0: none).
pub fn tray_menu(hwnd: HWND, open: &str, write: &str, quit: &str) -> u32 {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return 0 };
        let _ = AppendMenuW(menu, MF_STRING, MENU_OPEN as usize, &HSTRING::from(open));
        let _ = AppendMenuW(menu, MF_STRING, MENU_WRITE as usize, &HSTRING::from(write));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT as usize, &HSTRING::from(quit));
        let _ = SetMenuDefaultItem(menu, MENU_OPEN, 0);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // the menu closes when clicking elsewhere only if the window is in front
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, p.x, p.y, Some(0), hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        cmd.0 as u32
    }
}

/// Shows (in front) or hides the window. Tests (PLUME_MAIL_NOACTIVATE): shown without taking the focus.
pub fn show(hwnd: HWND, on: bool) {
    let still = std::env::var_os("PLUME_MAIL_NOACTIVATE").is_some();
    unsafe {
        let how = match (on, still) {
            (false, _) => SW_HIDE,
            (true, true) => SW_SHOWNOACTIVATE,
            (true, false) if IsIconic(hwnd).as_bool() => SW_RESTORE,
            (true, false) => SW_SHOW,
        };
        let _ = ShowWindow(hwnd, how);
        if on && !still {
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

pub fn visible(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd).as_bool() }
}
