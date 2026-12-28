//! Windows around the window: the icon near the clock (it tells that this PC can be reached, and keeps Plume Viewer
//! running when its window is closed), and the start with Windows.

use windows::{
    Win32::{
        Foundation::{FILETIME, HWND, LPARAM, POINT, SYSTEMTIME, WPARAM},
        System::{
            LibraryLoader::GetModuleHandleW,
            Time::{FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime, TIME_ZONE_INFORMATION},
        },
        UI::{
            Shell::{NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_WARNING, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR},
};

/// The message the icon sends to the window.
pub const WM_TRAY: u32 = WM_APP + 60;
pub const MENU_OPEN: u32 = 1;
pub const MENU_QUIT: u32 = 2;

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

/// A notification from the icon near the clock (Windows shows it even when the window is hidden).
pub fn tray_balloon(hwnd: HWND, tip: &str, title: &str, text: &str) {
    unsafe {
        let mut d = data(hwnd, tip);
        d.uFlags |= NIF_INFO;
        d.dwInfoFlags = NIIF_WARNING;
        for (i, u) in title.encode_utf16().take(d.szInfoTitle.len() - 1).enumerate() {
            d.szInfoTitle[i] = u;
        }
        for (i, u) in text.encode_utf16().take(d.szInfo.len() - 1).enumerate() {
            d.szInfo[i] = u;
        }
        if !Shell_NotifyIconW(NIM_MODIFY, &d).as_bool() {
            let _ = Shell_NotifyIconW(NIM_ADD, &d);
        }
    }
}

pub fn tray_remove(hwnd: HWND) {
    unsafe {
        let d = data(hwnd, "");
        let _ = Shell_NotifyIconW(NIM_DELETE, &d);
    }
}

/// The icon's menu; returns the chosen command (0: none).
pub fn tray_menu(hwnd: HWND, open: &str, quit: &str) -> u32 {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return 0 };
        let _ = AppendMenuW(menu, MF_STRING, MENU_OPEN as usize, &HSTRING::from(open));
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
        let _ = ShowWindow(hwnd, if on { SW_SHOW } else { SW_HIDE });
        if on {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

/// Shown again without taking the focus (a session is on: the window may be minimized, never hidden).
pub fn show_quiet(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
}

pub fn visible(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd).as_bool() }
}

// ── the window in front ──
// Tests: PLUME_VIEWER_FAKE_FRONT names a file that stands for it (test builds only): the number of the window in front,
// then the numbers of the other windows that are open.

#[cfg(feature = "test-hook")]
fn fake_front() -> Option<(std::path::PathBuf, Vec<isize>)> {
    let f = std::path::PathBuf::from(std::env::var_os("PLUME_VIEWER_FAKE_FRONT")?);
    let list = std::fs::read_to_string(&f).unwrap_or_default().split_whitespace().filter_map(|n| n.parse().ok()).collect();
    Some((f, list))
}

/// The window in front, by its number (0: none).
pub fn front() -> isize {
    #[cfg(feature = "test-hook")]
    if let Some((_, list)) = fake_front() {
        return list.first().copied().unwrap_or(0);
    }
    unsafe { GetForegroundWindow().0 as isize }
}

/// Is this window still there?
pub fn open(window: isize) -> bool {
    #[cfg(feature = "test-hook")]
    if let Some((_, list)) = fake_front() {
        return list.contains(&window);
    }
    unsafe { IsWindow(Some(HWND(window as _))).as_bool() }
}

/// Puts another program's window in front again.
pub fn give_front(window: isize) {
    #[cfg(feature = "test-hook")]
    if let Some((f, list)) = fake_front() {
        let all: Vec<_> = std::iter::once(window).chain(list.into_iter().filter(|w| *w != window)).map(|w| w.to_string()).collect();
        let _ = std::fs::write(f, all.join(" "));
        return;
    }
    unsafe {
        let _ = SetForegroundWindow(HWND(window as _));
    }
}

/// The day of this PC's calendar `unix` falls on, as a number (`zone`: another place than here).
pub fn local_day(unix: u64, zone: Option<&TIME_ZONE_INFORMATION>) -> u64 {
    // (the calendar of Windows counts tenths of a microsecond from 1601)
    const SECOND: u64 = 10_000_000;
    let at = unix.saturating_add(11_644_473_600).saturating_mul(SECOND);
    let utc = FILETIME { dwLowDateTime: at as u32, dwHighDateTime: (at >> 32) as u32 };
    let (mut st, mut here, mut ft) = (SYSTEMTIME::default(), SYSTEMTIME::default(), FILETIME::default());
    let known = unsafe {
        FileTimeToSystemTime(&utc, &mut st).is_ok()
            && SystemTimeToTzSpecificLocalTime(zone.map(|z| z as *const _), &st, &mut here).is_ok()
            && SystemTimeToFileTime(&here, &mut ft).is_ok()
    };
    let t = if known { (ft.dwHighDateTime as u64) << 32 | ft.dwLowDateTime as u64 } else { at };
    t / (86_400 * SECOND)
}

/// The Run key (tests use another one).
fn run_key() -> String {
    #[cfg(feature = "test-hook")]
    if let Ok(k) = std::env::var("PLUME_VIEWER_RUN_KEY") {
        return k;
    }
    plume_ui::startup::RUN.to_string()
}
const RUN_VALUE: &str = "Plume Viewer";

/// Does Windows start this app (its own list, Settings > Apps > Startup, counts too)?
pub fn autostart() -> bool {
    plume_ui::startup::on(&run_key(), RUN_VALUE)
}

pub fn set_autostart(on: bool) -> bool {
    let command = std::env::current_exe().ok().filter(|_| on).map(|exe| format!("\"{}\" --background", exe.display()));
    (!on || command.is_some()) && plume_ui::startup::set(&run_key(), RUN_VALUE, command.as_deref())
}
