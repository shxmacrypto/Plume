//! Windows around the app: its menus, the start with Windows, showing and hiding the window, the other Plume apps.

use std::path::{Path, PathBuf};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT, WPARAM},
        Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
        UI::WindowsAndMessaging::*,
    },
    core::HSTRING,
};

/// A line of a Windows menu. An empty label is a separator.
pub struct Line {
    pub id: u32,
    pub label: String,
    pub ticked: bool,
    /// Only read.
    pub off: bool,
}

pub fn line(id: u32, label: impl Into<String>) -> Line {
    Line { id, label: label.into(), ticked: false, off: false }
}

/// A Windows menu at the pointer; the line chosen (0: none). `bold`: the line of the double click.
pub fn popup_menu(hwnd: HWND, lines: &[Line], bold: u32) -> u32 {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return 0 };
        for l in lines {
            let _ = if l.label.is_empty() {
                AppendMenuW(menu, MF_SEPARATOR, 0, None)
            } else {
                let mut f = MF_STRING;
                if l.ticked {
                    f |= MF_CHECKED;
                }
                if l.off {
                    f |= MF_GRAYED;
                }
                // (a "&" alone would underline the letter after it)
                AppendMenuW(menu, f, l.id as usize, &HSTRING::from(l.label.replace('&', "&&").as_str()))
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

/// Windows takes its own libraries (capture, encoders, players) out of memory when the last thread that uses them ends,
/// some while a thread of theirs still runs: the whole app fell with GraphicsCapture.dll, once in some hundred games
/// closed. They stay until the program ends.
pub fn keep_parts() {
    unsafe {
        let _ = windows::Win32::System::Com::CoIncrementMTAUsage();
    }
}

/// With no window seen and nothing captured, what the drawing, the graphics driver and Windows' video parts leave in
/// memory (50 to 70 MB) goes back to the PC; what is needed again comes back by itself. Never while a game is kept: Windows
/// may write on the disk what it takes back.
pub fn give_back(hwnd: isize) {
    use windows::Win32::System::{ProcessStatus::EmptyWorkingSet, Threading::GetCurrentProcess};
    if crate::engine::idle() && !seen(HWND(hwnd as _)) {
        unsafe {
            let _ = EmptyWorkingSet(GetCurrentProcess());
        }
    }
}

/// On the screen, not in the taskbar nor near the clock.
pub fn seen(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() }
}

/// The screen a window is on.
pub fn monitor_of(hwnd: HWND) -> HMONITOR {
    unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) }
}

/// The room of a screen, in pixels.
pub fn monitor_rect(m: HMONITOR) -> RECT {
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(m, &mut i);
    }
    i.rcMonitor
}

pub fn exists(hwnd: HWND) -> bool {
    unsafe { IsWindow(Some(hwnd)).as_bool() }
}

/// The Windows key is held.
pub fn win_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    unsafe { GetKeyState(VK_LWIN.0 as i32) < 0 || GetKeyState(VK_RWIN.0 as i32) < 0 }
}

/// Tests: no window takes the keyboard from whoever is using the PC.
pub fn no_activate() -> bool {
    std::env::var_os("PLUME_REPLAY_NOACTIVATE").is_some()
}

/// The Run key (tests use another one: PLUME_REPLAY_RUN_KEY).
fn run_key() -> String {
    #[cfg(feature = "test-hook")]
    if let Ok(k) = std::env::var("PLUME_REPLAY_RUN_KEY") {
        return k;
    }
    plume_ui::startup::RUN.to_string()
}
const RUN_VALUE: &str = "Plume Replay";

pub fn autostart() -> bool {
    plume_ui::startup::on(&run_key(), RUN_VALUE)
}

pub fn set_autostart(on: bool) -> bool {
    let command = std::env::current_exe().ok().filter(|_| on).map(|exe| format!("\"{}\" --background", exe.display()));
    (!on || command.is_some()) && plume_ui::startup::set(&run_key(), RUN_VALUE, command.as_deref())
}

/// Another app of the suite, next to this one (tests: PLUME_REPLAY_APPS).
pub fn sibling(exe: &str) -> Option<PathBuf> {
    #[cfg(feature = "test-hook")]
    if let Some(d) = std::env::var_os("PLUME_REPLAY_APPS") {
        return Some(PathBuf::from(d).join(exe)).filter(|p| p.is_file());
    }
    let p = std::env::current_exe().ok()?.with_file_name(exe);
    p.is_file().then_some(p)
}

/// Opens a file in another app of the suite.
pub fn open_in(exe: &Path, file: &Path) -> bool {
    std::process::Command::new(exe).arg(file).spawn().is_ok()
}

/// Ends the program at once, when all is written. (Closing everything by hand waits for the threads of the graphics
/// driver.)
pub fn leave() -> ! {
    use windows::Win32::System::Threading::*;
    hurry();
    unsafe {
        let _ = TerminateProcess(GetCurrentProcess(), 0);
    }
    std::process::exit(0)
}

/// All the threads of the program go before the others. Windows ends a program once each of them has had its turn, and
/// when the processor is full, the slow ones (those of a graphics driver are) had theirs after a minute.
fn hurry() {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::{Diagnostics::ToolHelp::*, Threading::*},
    };
    let me = unsafe { GetCurrentProcessId() };
    let Ok(all) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) }) else { return };
    let mut t = THREADENTRY32 { dwSize: size_of::<THREADENTRY32>() as u32, ..Default::default() };
    let fast =
        THREAD_POWER_THROTTLING_STATE { Version: THREAD_POWER_THROTTLING_CURRENT_VERSION, ControlMask: THREAD_POWER_THROTTLING_EXECUTION_SPEED, StateMask: 0 };
    unsafe {
        let mut more = Thread32First(all, &mut t).is_ok();
        while more {
            if t.th32OwnerProcessID == me
                && let Ok(h) = OpenThread(THREAD_SET_INFORMATION, false, t.th32ThreadID)
            {
                let _ = SetThreadPriority(h, THREAD_PRIORITY_HIGHEST);
                let _ = SetThreadInformation(h, ThreadPowerThrottling, &fast as *const _ as _, size_of_val(&fast) as u32);
                let _ = CloseHandle(h);
            }
            more = Thread32Next(all, &mut t).is_ok();
        }
        let _ = CloseHandle(all);
    }
}

/// This thread keeps to the economical cores, where the processor has some (small pictures, a file made from a clip).
/// Its priority stays the usual one: under it, a thread gets no time at all on a PC whose processor is full (a game, a
/// build), for a minute and more, and all that needs it waits with it: the window for a lock it holds, the end of the
/// program for its own.
pub fn gently() {
    use windows::Win32::System::Threading::*;
    let on = THREAD_POWER_THROTTLING_EXECUTION_SPEED;
    let s = THREAD_POWER_THROTTLING_STATE { Version: THREAD_POWER_THROTTLING_CURRENT_VERSION, ControlMask: on, StateMask: on };
    unsafe {
        let _ = SetThreadInformation(GetCurrentThread(), ThreadPowerThrottling, &s as *const _ as _, size_of_val(&s) as u32);
    }
}
