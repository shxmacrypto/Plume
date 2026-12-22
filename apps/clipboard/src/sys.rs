//! Windows around the app: the icon near the clock (Plume Clipboard keeps running when its window is closed), its
//! menu, and the start with Windows.

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, WPARAM},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Shell::{NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR},
};

/// The message the icon sends to the window.
pub const WM_TRAY: u32 = WM_APP + 60;
pub const MENU_OPEN: u32 = 1;
pub const MENU_PANEL: u32 = 2;
pub const MENU_PAUSE: u32 = 3;
pub const MENU_QUIT: u32 = 4;
pub const MENU_CLEAR_SECRETS: u32 = 5;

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
    for (i, u) in tip.encode_utf16().take(d.szTip.len() - 1).enumerate() {
        d.szTip[i] = u;
    }
    d
}

pub fn tray_add(hwnd: HWND, tip: &str) {
    unsafe {
        let d = data(hwnd, tip);
        if !Shell_NotifyIconW(NIM_ADD, &d).as_bool() {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
        }
    }
}

pub fn tray_tip(hwnd: HWND, tip: &str) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &data(hwnd, tip));
    }
}

pub fn tray_remove(hwnd: HWND) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &data(hwnd, ""));
    }
}

/// The icon's menu; returns the chosen command (0: none). `labels`: open, panel, pause, quit, clear sensitive.
pub fn tray_menu(hwnd: HWND, labels: [&str; 5], paused: bool) -> u32 {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return 0 };
        let _ = AppendMenuW(menu, MF_STRING, MENU_OPEN as usize, &HSTRING::from(labels[0]));
        let _ = AppendMenuW(menu, MF_STRING, MENU_PANEL as usize, &HSTRING::from(labels[1]));
        let _ = AppendMenuW(menu, if paused { MF_STRING | MF_CHECKED } else { MF_STRING }, MENU_PAUSE as usize, &HSTRING::from(labels[2]));
        let _ = AppendMenuW(menu, MF_STRING, MENU_CLEAR_SECRETS as usize, &HSTRING::from(labels[4]));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT as usize, &HSTRING::from(labels[3]));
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

pub fn show(hwnd: HWND, on: bool) {
    unsafe {
        let _ = ShowWindow(hwnd, if on { SW_SHOW } else { SW_HIDE });
        if on {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

#[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
pub fn visible(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd).as_bool() }
}

/// The Run key (tests use another one: PLUME_CLIPBOARD_RUN_KEY).
fn run_key() -> String {
    #[cfg(feature = "test-hook")]
    if let Ok(k) = std::env::var("PLUME_CLIPBOARD_RUN_KEY") {
        return k;
    }
    plume_ui::startup::RUN.to_string()
}
const RUN_VALUE: &str = "Plume Clipboard";

pub fn autostart() -> bool {
    plume_ui::startup::on(&run_key(), RUN_VALUE)
}

pub fn set_autostart(on: bool) -> bool {
    let command = std::env::current_exe().ok().filter(|_| on).map(|exe| format!("\"{}\" --background", exe.display()));
    (!on || command.is_some()) && plume_ui::startup::set(&run_key(), RUN_VALUE, command.as_deref())
}
