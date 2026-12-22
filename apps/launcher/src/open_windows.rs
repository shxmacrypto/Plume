//! The windows open now: typing the name of one brings it forward, instead of starting its app once more. Read each time
//! the box comes up, on a thread of its own; the interface has the list a moment later.

use crate::rank::{Item, Kind, fold};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Mutex, OnceLock},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM, WPARAM},
        Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            Threading::{GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
        },
        UI::{
            Shell::{IVirtualDesktopManager, VirtualDesktopManager},
            WindowsAndMessaging::{
                EnumWindows, FindWindowExW, GW_OWNER, GWL_EXSTYLE, GetClassNameW, GetForegroundWindow, GetWindow, GetWindowLongPtrW, GetWindowTextW,
                GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, PostMessageW, SW_RESTORE, SetForegroundWindow, ShowWindowAsync,
                SwitchToThisWindow, WM_CLOSE, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
            },
        },
    },
    core::{BOOL, PWSTR, w},
};

/// An open window.
#[derive(Clone, Debug, PartialEq)]
pub struct Open {
    pub hwnd: isize,
    pub title: String,
    /// Its program as people know it ("Microsoft Edge"), and its file (its icon).
    pub app: String,
    pub exe: String,
    /// Both names folded, for matching.
    pub folded: (String, String),
}

impl Open {
    fn new(hwnd: isize, title: String, app: String, exe: String) -> Open {
        Open { hwnd, folded: (fold(&title), fold(&app)), title, app, exe }
    }

    #[cfg(test)]
    pub fn test(title: &str, app: &str) -> Open {
        Open::new(1, title.into(), app.into(), String::new())
    }

    pub fn item(&self) -> Item {
        // (a window named like its app needs no second line)
        let sub = if self.folded.0 == self.folded.1 { String::new() } else { self.app.clone() };
        Item { kind: Kind::Window, title: self.title.clone(), sub, target: self.hwnd.to_string(), icon: self.exe.clone() }
    }
}

/// How well a window matches `q` (folded): by its title, a little less by its app's name.
pub fn score(w: &Open, q: &str) -> Option<i32> {
    // (letters scattered in a long title mean nothing)
    let title = crate::rank::score(q, &w.folded.0).filter(|s| *s >= 500);
    let app = crate::rank::score(q, &w.folded.1).filter(|s| *s >= 700).map(|s| s - 60);
    title.max(app)
}

/// The windows open now, the last used first. Tests: PLUME_LAUNCHER_WINDOWS ("title|app;title|app"), never the real ones.
/// To call on a thread where COM is initialized.
pub fn list() -> Vec<Open> {
    if crate::sys::test_mode() {
        let fake = std::env::var("PLUME_LAUNCHER_WINDOWS").unwrap_or_default();
        let one = |(i, s): (usize, &str)| s.split_once('|').map(|(t, a)| Open::new(i as isize + 1, t.into(), a.into(), String::new()));
        return fake.split(';').enumerate().filter_map(one).collect();
    }
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
        let all = unsafe { &mut *(lp.0 as *mut Vec<HWND>) };
        all.push(h);
        true.into()
    }
    let mut all: Vec<HWND> = vec![];
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize));
    }
    let desktops: Option<IVirtualDesktopManager> = unsafe { CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_INPROC_SERVER) }.ok();
    all.into_iter().filter(|h| wanted(*h, desktops.as_ref())).filter_map(read).collect()
}

/// A window people see in Alt+Tab, on this desktop or another one.
fn wanted(h: HWND, desktops: Option<&IVirtualDesktopManager>) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() {
            return false;
        }
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
        if ex & WS_EX_APPWINDOW.0 == 0 && (owned || ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0) {
            return false;
        }
        // hidden by Windows: on another desktop, it is a window to go to; else an app of the Store asleep
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as _, 4);
        cloaked == 0 || desktops.is_some_and(|d| d.IsWindowOnCurrentVirtualDesktop(h).is_ok_and(|here| !here.as_bool()))
    }
}

fn text(read: impl Fn(&mut [u16]) -> i32) -> String {
    let mut buf = [0u16; 512];
    let n = read(&mut buf).max(0) as usize;
    String::from_utf16_lossy(&buf[..n.min(buf.len())]).trim().to_string()
}

fn read(h: HWND) -> Option<Open> {
    let title = text(|b| unsafe { GetWindowTextW(h, b) });
    let class = text(|b| unsafe { GetClassNameW(h, b) });
    // the desktop itself
    if title.is_empty() || matches!(class.as_str(), "Progman" | "WorkerW") {
        return None;
    }
    let pid = |h: HWND| {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        pid
    };
    if pid(h) == unsafe { GetCurrentProcessId() } {
        return None;
    }
    // an app of the Store is a window inside a frame of Windows'
    let inner = unsafe { FindWindowExW(Some(h), None, w!("Windows.UI.Core.CoreWindow"), None) }.ok().filter(|i| !i.is_invalid());
    let framed = class == "ApplicationFrameWindow";
    let exe = program(pid(inner.unwrap_or(h))).unwrap_or_default();
    // (its program's file says little: its title is its name)
    let app = if framed { title.rsplit(" - ").next().unwrap_or(&title).to_string() } else { app_name(&exe) };
    Some(Open::new(h.0 as isize, title, app, exe))
}

fn program(pid: u32) -> Option<String> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        ok.then(|| String::from_utf16_lossy(&buf[..n as usize]))
    }
}

/// The name written in a program, else its file's; kept for the session.
fn app_name(exe: &str) -> String {
    static KNOWN: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    let known = KNOWN.get_or_init(Default::default);
    if let Some(n) = known.lock().unwrap().get(exe) {
        return n.clone();
    }
    let path = PathBuf::from(exe);
    let own = plume_ui::program::description(&path).map(|n| n.trim().to_string()).filter(|n| !n.is_empty() && n.chars().count() <= 40);
    let name = own.unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
    known.lock().unwrap().insert(exe.to_string(), name.clone());
    name
}

fn hwnd(target: &str) -> Option<HWND> {
    target.parse::<isize>().ok().map(|h| HWND(h as _)).filter(|h| unsafe { IsWindow(Some(*h)).as_bool() })
}

/// Brings a window forward (`target`: an item's). To call while the box is still in front: Windows lets only the program
/// the person is using hand the keyboard over. False: the window is gone.
pub fn switch_to(target: &str) -> bool {
    if crate::sys::test_mode() {
        crate::sys::test_note(&format!("switch {target}"));
        return true;
    }
    let Some(h) = hwnd(target) else { return false };
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindowAsync(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
        // (a window of a program run as administrator does not listen to the above)
        if GetForegroundWindow() != h {
            SwitchToThisWindow(h, true);
        }
    }
    true
}

/// Asks a window to close, as its own button does: it may ask to save.
pub fn close(target: &str) -> bool {
    if crate::sys::test_mode() {
        crate::sys::test_note(&format!("close {target}"));
        return true;
    }
    hwnd(target).is_some_and(|h| unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) }.is_ok())
}

/// The icon of a window whose program shows none of its own: the app of the list which has its name.
pub fn icon_of<'a>(app: &str, apps: &'a [crate::apps::App]) -> Option<&'a str> {
    let name = fold(app);
    apps.iter().find(|a| a.folded == name || a.also == name).map(|a| a.target.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn found_by_title_or_app() {
        let w = Open::new(1, "Budget 2026.xlsx - Excel".into(), "Microsoft Excel".into(), String::new());
        assert!(score(&w, "budget").is_some() && score(&w, "2026").is_some());
        assert!(score(&w, "budget") > score(&w, "excel").map(|s| s + 1));
        assert!(score(&w, "microsoft").is_some());
        // a few letters scattered in a long title are not a match
        assert_eq!(score(&w, "bxs"), None);
        assert_eq!((w.item().sub.as_str(), w.item().target.as_str()), ("Microsoft Excel", "1"));
        // a window named like its app: one line
        assert_eq!(Open::new(2, "Calculator".into(), "Calculator".into(), String::new()).item().sub, "");
    }

    /// A window that is gone is not switched to, and nothing else is.
    #[test]
    fn a_window_that_is_gone() {
        assert!(!switch_to("0") && !switch_to("not a window") && !close("0"));
    }
}
