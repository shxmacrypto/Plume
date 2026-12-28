//! Windows around the app: the icon near the clock (Plume Snap waits there for its shortcut), its menu, the start with
//! Windows, the other Plume apps next to it.

use std::path::{Path, PathBuf};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, WPARAM},
        Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute},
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

/// Puts the icon near the clock, or changes its words.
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

/// A line of a Windows menu. An empty label is a separator.
pub struct Line<'a> {
    pub id: u32,
    pub label: &'a str,
    pub ticked: bool,
}

pub fn line(id: u32, label: &str) -> Line<'_> {
    Line { id, label, ticked: false }
}

pub const SEPARATOR: Line = Line { id: 0, label: "", ticked: false };

/// A Windows menu at the pointer; the line chosen (0: none). `bold`: the line of the double click.
pub fn popup_menu(hwnd: HWND, lines: &[Line], bold: u32) -> u32 {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return 0 };
        for l in lines {
            let _ = if l.label.is_empty() {
                AppendMenuW(menu, MF_SEPARATOR, 0, None)
            } else {
                AppendMenuW(menu, if l.ticked { MF_STRING | MF_CHECKED } else { MF_STRING }, l.id as usize, &HSTRING::from(l.label))
            };
        }
        if bold != 0 {
            let _ = SetMenuDefaultItem(menu, bold, 0);
        }
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // the menu closes when clicking elsewhere only if the window is in front
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, p.y, Some(0), hwnd, None);
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        cmd.0 as u32
    }
}

pub fn show(hwnd: HWND, on: bool) {
    unsafe {
        if !on {
            let _ = ShowWindow(hwnd, SW_HIDE);
            return;
        }
        let quiet = no_activate();
        let _ = ShowWindow(hwnd, if quiet { SW_SHOWNOACTIVATE } else { SW_SHOW });
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, if quiet { SW_SHOWNOACTIVATE } else { SW_RESTORE });
        }
        if !quiet {
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

pub fn visible(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd).as_bool() }
}

/// Out of sight at once, without the window being told anything (its animation, its place and its state stay): what a
/// window does while the screen is captured from it.
pub fn cloak(hwnd: HWND, on: bool) {
    let v: i32 = on as i32;
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, &v as *const i32 as _, 4);
    }
}

/// This thread goes before the ordinary ones: the screen must freeze at once, also when the PC is busy. For the thread
/// of the windows, which sleeps the rest of the time, and those that read the screens.
pub fn go_first() {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
    }
}

/// Windows takes its own libraries (capture, encoders, reading text) out of memory when the last thread that uses them
/// ends, some while a thread of theirs still runs, and the whole app would fall with them. They stay until the program
/// ends.
pub fn keep_parts() {
    unsafe {
        let _ = windows::Win32::System::Com::CoIncrementMTAUsage();
    }
}

/// Tests: no window takes the keyboard from whoever is using the PC.
pub fn no_activate() -> bool {
    std::env::var_os("PLUME_SNAP_NOACTIVATE").is_some()
}

/// Plume Snap's own small windows are left out of what it captures and records. Test builds keep them visible to be
/// photographed, unless PLUME_SNAP_EXCLUDE=1.
pub fn keep_out_of_captures(hwnd: HWND) {
    if cfg!(feature = "test-hook") && std::env::var("PLUME_SNAP_EXCLUDE").as_deref() != Ok("1") {
        return;
    }
    unsafe {
        let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
    }
}

/// The Run key (tests use another one: PLUME_SNAP_RUN_KEY).
fn run_key() -> String {
    #[cfg(feature = "test-hook")]
    if let Ok(k) = std::env::var("PLUME_SNAP_RUN_KEY") {
        return k;
    }
    plume_ui::startup::RUN.to_string()
}
const RUN_VALUE: &str = "Plume Snap";

pub fn autostart() -> bool {
    plume_ui::startup::on(&run_key(), RUN_VALUE)
}

pub fn set_autostart(on: bool) -> bool {
    let command = std::env::current_exe().ok().filter(|_| on).map(|exe| format!("\"{}\" --background", exe.display()));
    (!on || command.is_some()) && plume_ui::startup::set(&run_key(), RUN_VALUE, command.as_deref())
}

/// Another app of the suite, next to this one (tests: PLUME_SNAP_APPS).
pub fn sibling(exe: &str) -> Option<PathBuf> {
    #[cfg(feature = "test-hook")]
    if let Some(d) = std::env::var_os("PLUME_SNAP_APPS") {
        return Some(PathBuf::from(d).join(exe)).filter(|p| p.is_file());
    }
    let p = std::env::current_exe().ok()?.with_file_name(exe);
    p.is_file().then_some(p)
}

/// Opens a file in another app of the suite.
pub fn open_in(exe: &Path, file: &Path) -> bool {
    std::process::Command::new(exe).arg(file).spawn().is_ok()
}

/// Shows a window without a flash: drawn once before it is seen.
pub fn appear(hwnd: HWND, activate: bool) {
    unsafe {
        cloak(hwnd, true);
        let _ = ShowWindow(hwnd, if activate { SW_SHOW } else { SW_SHOWNOACTIVATE });
        let _ = windows::Win32::Graphics::Gdi::UpdateWindow(hwnd);
        cloak(hwnd, false);
    }
}

/// Where a window is, in pixels of the desktop.
pub fn window_rect(hwnd: HWND) -> Option<crate::area::Px> {
    let mut r = windows::Win32::Foundation::RECT::default();
    unsafe { GetWindowRect(hwnd, &mut r) }.ok()?;
    Some(crate::area::px(r.left, r.top, r.right - r.left, r.bottom - r.top))
}

/// Moves and resizes a window; what is in front stays in front.
pub fn place(hwnd: HWND, r: crate::area::Px) {
    unsafe {
        let _ = SetWindowPos(hwnd, None, r.x, r.y, r.w, r.h, SWP_NOACTIVATE | SWP_NOZORDER);
    }
}

/// The inside of a window, in pixels.
pub fn window_client(hwnd: HWND) -> Option<(i32, i32)> {
    let mut r = windows::Win32::Foundation::RECT::default();
    unsafe { GetClientRect(hwnd, &mut r) }.ok()?;
    Some((r.right, r.bottom))
}

pub fn exists(hwnd: HWND) -> bool {
    unsafe { IsWindow(Some(hwnd)).as_bool() }
}

/// The keyboard goes back to the window itself, from its text field.
pub fn focus(hwnd: HWND) {
    unsafe {
        let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(hwnd));
    }
}

/// The Windows key is held.
pub fn win_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    unsafe { GetKeyState(VK_LWIN.0 as i32) < 0 || GetKeyState(VK_RWIN.0 as i32) < 0 }
}
