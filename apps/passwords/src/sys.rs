//! Windows around the window: the icon near the clock, the start with Windows, the auto-type shortcut and the
//! "Windows is locking" notice.

use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, WPARAM},
        System::{
            LibraryLoader::GetModuleHandleW,
            RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification},
        },
        UI::{
            Input::KeyboardAndMouse::{GetKeyState, HOT_KEY_MODIFIERS, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey, VK_CAPITAL},
            Shell::{NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW},
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, HSTRING, PCWSTR},
};

/// The message the icon sends to the window.
pub const WM_TRAY: u32 = WM_APP + 61;
pub const WM_HOTKEY_MSG: u32 = 0x0312;
pub const WM_SESSION_CHANGE: u32 = 0x02B1;
pub const WTS_SESSION_LOCK: usize = 7;
pub const MENU_OPEN: u32 = 1;
pub const MENU_LOCK: u32 = 2;
pub const MENU_QUIT: u32 = 3;
const HOTKEY_ID: i32 = 0x5050;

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

/// Caps Lock is on.
pub fn caps_lock() -> bool {
    unsafe { GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0 }
}

pub fn tray_add(hwnd: HWND, tip: &str) {
    unsafe {
        let d = data(hwnd, tip);
        if !Shell_NotifyIconW(NIM_ADD, &d).as_bool() {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &d);
        }
    }
}

pub fn tray_remove(hwnd: HWND) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &data(hwnd, ""));
    }
}

/// Windows' "Animation effects" (Settings, Accessibility). In a test build, only PLUME_UI_MOTION=1 asks for them, as in
/// plume-ui.
pub fn motion() -> bool {
    if let Some(v) = std::env::var_os("PLUME_UI_MOTION") {
        return v != "0";
    }
    if cfg!(any(test, feature = "test-hook")) {
        return false;
    }
    let mut on = BOOL(1);
    let r = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&raw mut on as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
    r.is_err() || on.as_bool()
}

/// This point of the screen shows our window: no other window is over it there.
pub fn seen(hwnd: HWND, (x, y): (i32, i32)) -> bool {
    unsafe {
        let h = WindowFromPoint(POINT { x, y });
        !h.is_invalid() && GetAncestor(h, GA_ROOT) == hwnd
    }
}

/// The icon's menu; returns the chosen command (0: none).
pub fn tray_menu(hwnd: HWND, open: &str, lock: Option<&str>, quit: &str) -> u32 {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return 0 };
        let _ = AppendMenuW(menu, MF_STRING, MENU_OPEN as usize, &HSTRING::from(open));
        if let Some(lock) = lock {
            let _ = AppendMenuW(menu, MF_STRING, MENU_LOCK as usize, &HSTRING::from(lock));
        }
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

pub fn show(hwnd: HWND, on: bool) {
    unsafe {
        // a test run never takes the focus from the person at the PC
        if on && std::env::var_os("PLUME_PASSWORDS_NOACTIVATE").is_some() {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            return;
        }
        let _ = ShowWindow(hwnd, if on { SW_SHOW } else { SW_HIDE });
        if on {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

/// Is this a test run (driven by the test socket)? Then no global shortcut is ever registered.
pub fn testing() -> bool {
    cfg!(feature = "test-hook") && std::env::var_os("PLUME_PASSWORDS_TEST_PORT").is_some()
}

/// Registers the auto-type shortcut (`None` removes it). False if another program has it.
pub fn set_hotkey(hwnd: HWND, key: Option<(u32, u32)>) -> bool {
    unsafe {
        let _ = UnregisterHotKey(Some(hwnd), HOTKEY_ID);
        match key {
            _ if testing() => true,
            Some((mods, vk)) => RegisterHotKey(Some(hwnd), HOTKEY_ID, HOT_KEY_MODIFIERS(mods) | MOD_NOREPEAT, vk).is_ok(),
            None => true,
        }
    }
}

/// Asks for WM_WTSSESSION_CHANGE (Windows locking, unlocking).
pub fn watch_session(hwnd: HWND, on: bool) {
    unsafe {
        if on {
            let _ = WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
        } else {
            let _ = WTSUnRegisterSessionNotification(hwnd);
        }
    }
}

/// The Run key (tests use another one).
fn run_key() -> String {
    #[cfg(feature = "test-hook")]
    if let Ok(k) = std::env::var("PLUME_PASSWORDS_RUN_KEY") {
        return k;
    }
    plume_ui::startup::RUN.to_string()
}
const RUN_VALUE: &str = "Plume Passwords";

pub fn autostart() -> bool {
    plume_ui::startup::on(&run_key(), RUN_VALUE)
}

pub fn set_autostart(on: bool) -> bool {
    let command = std::env::current_exe().ok().filter(|_| on).map(|exe| format!("\"{}\" --background", exe.display()));
    (!on || command.is_some()) && plume_ui::startup::set(&run_key(), RUN_VALUE, command.as_deref())
}
