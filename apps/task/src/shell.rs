//! What Windows' own task manager also does for the desktop: running a new task (a program, a document, a folder or
//! an address, as in Windows+R), and restarting Windows Explorer, which draws the taskbar and the desktop.

use std::{path::Path, time::Duration};

/// What a line typed in "Run new task" starts: a file (or an address) and its arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub file: String,
    pub args: String,
}

/// Reads the line the way Windows+R does: in quotes, the program is what is between them; without quotes, a path with
/// spaces is taken whole as long as such a file or folder exists (`there`), and the rest are its arguments.
/// `%VARIABLES%` are replaced before (see [`crate::startup::expand`]).
pub fn parse(line: &str, there: &dyn Fn(&Path) -> bool) -> Option<Task> {
    let l = line.trim();
    if l.is_empty() {
        return None;
    }
    let task = |file: &str, args: &str| Some(Task { file: file.trim().into(), args: args.trim().into() }).filter(|t| !t.file.is_empty());
    if let Some(rest) = l.strip_prefix('"') {
        return match rest.split_once('"') {
            Some((file, args)) => task(file, args),
            None => task(rest, ""),
        };
    }
    if there(Path::new(l)) {
        return task(l, "");
    }
    // the shortest beginning that is a file, as Windows does: `C:\Program Files\App\app.exe -x`
    for (i, _) in l.match_indices(' ') {
        let head = &l[..i];
        if head.contains(['\\', '/']) && (there(Path::new(head)) || there(Path::new(&format!("{head}.exe")))) {
            return task(head, &l[i..]);
        }
    }
    match l.split_once(' ') {
        Some((file, args)) => task(file, args),
        None => task(l, ""),
    }
}

/// Why nothing was started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotRun {
    /// No such program, file or address.
    NotFound,
    /// The person said no to Windows' question.
    Cancelled,
    /// Windows refused, or has no program for this kind of file.
    Refused,
}

/// Starts it (`admin`: with administrator rights, Windows asks first), from the person's own folder. On a thread of its
/// own: Windows answers only when its question has been. A test build never asks for rights: it writes the request in
/// its data folder (`run.txt`).
pub fn run(t: &Task, admin: bool) -> Result<(), NotRun> {
    use windows::{
        Win32::{
            Foundation::{ERROR_CANCELLED, ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, GetLastError},
            UI::{
                Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW},
                WindowsAndMessaging::SW_SHOWNORMAL,
            },
        },
        core::{HSTRING, PCWSTR, w},
    };
    #[cfg(feature = "test-hook")]
    if admin {
        let dir = crate::settings::data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(dir.join("run.txt"), format!("file={}\nargs={}\nadmin\n", t.file, t.args));
        return Err(NotRun::Cancelled);
    }
    let (file, args) = (HSTRING::from(&t.file), HSTRING::from(&t.args));
    let home = HSTRING::from(std::env::var("USERPROFILE").unwrap_or_default());
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_FLAG_NO_UI | SEE_MASK_NOASYNC,
        lpVerb: if admin { w!("runas") } else { PCWSTR::null() },
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: if t.args.is_empty() { PCWSTR::null() } else { PCWSTR(args.as_ptr()) },
        lpDirectory: if home.is_empty() { PCWSTR::null() } else { PCWSTR(home.as_ptr()) },
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe {
        if ShellExecuteExW(&mut info).is_ok() {
            return Ok(());
        }
        Err(match GetLastError() {
            e if e == ERROR_FILE_NOT_FOUND || e == ERROR_PATH_NOT_FOUND => NotRun::NotFound,
            e if e == ERROR_CANCELLED => NotRun::Cancelled,
            _ => NotRun::Refused,
        })
    }
}

/// Reads a line typed in "Run new task" and starts it (None: it names nothing, `""`). On a thread of its own: looking for
/// a file on a server that is off takes as long as the network does.
pub fn run_line(line: &str, admin: bool, there: &dyn Fn(&Path) -> bool) -> Option<(Task, Result<(), NotRun>)> {
    let task = parse(&crate::startup::expand(line), there)?;
    let r = run(&task, admin);
    Some((task, r))
}

/// The process that draws the taskbar and the desktop (None: there is none now).
pub fn desktop_pid() -> Option<u32> {
    use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId};
    unsafe {
        let w = GetShellWindow();
        if w.is_invalid() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(w, Some(&mut pid));
        (pid != 0).then_some(pid)
    }
}

/// Ends Explorer and makes sure the desktop is there again: Windows may bring it back by itself (given three seconds to);
/// otherwise it is started. True when the desktop is back.
#[cfg_attr(feature = "test-hook", allow(dead_code))]
pub fn restart(end: impl FnOnce(), up: impl Fn() -> bool, start: impl FnOnce(), wait: impl Fn(Duration)) -> bool {
    let back = |tenths: u32| {
        (0..tenths).any(|_| {
            wait(Duration::from_millis(100));
            up()
        })
    };
    end();
    if back(30) {
        return true;
    }
    start();
    back(100)
}

/// Restarts Windows Explorer: `list` are its processes (PID, start time). In a test build nothing is ended: the request is
/// written in the data folder (`explorer.txt`).
#[cfg(feature = "test-hook")]
pub fn restart_explorer(list: &[(u32, i64)]) -> bool {
    let dir = crate::settings::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    std::fs::write(dir.join("explorer.txt"), format!("{list:?}\n")).is_ok()
}

#[cfg(not(feature = "test-hook"))]
pub fn restart_explorer(list: &[(u32, i64)]) -> bool {
    let old = desktop_pid();
    // Plume Task run as administrator: the new Explorer must not be. It gets the rights of the one that goes.
    let token = old.filter(|_| crate::sys::elevated()).and_then(token_of);
    restart(
        || {
            for (pid, create) in list {
                let _ = crate::sys::end(*pid, *create);
            }
        },
        || desktop_pid().is_some_and(|p| Some(p) != old),
        || start_explorer(token),
        std::thread::sleep,
    )
}

#[cfg(not(feature = "test-hook"))]
fn explorer() -> std::path::PathBuf {
    std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into())).join("explorer.exe")
}

/// A copy of the rights a process runs with, to start another one with them.
#[cfg(not(feature = "test-hook"))]
fn token_of(pid: u32) -> Option<windows::Win32::Foundation::HANDLE> {
    use windows::Win32::{
        Foundation::{CloseHandle, HANDLE},
        Security::{DuplicateTokenEx, SecurityImpersonation, TOKEN_ALL_ACCESS, TOKEN_DUPLICATE, TokenPrimary},
        System::Threading::{OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION},
    };
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let (mut t, mut copy) = (HANDLE::default(), HANDLE::default());
        let opened = OpenProcessToken(p, TOKEN_DUPLICATE, &mut t);
        let _ = CloseHandle(p);
        opened.ok()?;
        let r = DuplicateTokenEx(t, TOKEN_ALL_ACCESS, None, SecurityImpersonation, TokenPrimary, &mut copy);
        let _ = CloseHandle(t);
        r.ok().map(|_| copy)
    }
}

#[cfg(not(feature = "test-hook"))]
fn start_explorer(token: Option<windows::Win32::Foundation::HANDLE>) {
    use windows::{
        Win32::{
            Foundation::CloseHandle,
            System::Threading::{CREATE_PROCESS_LOGON_FLAGS, CreateProcessWithTokenW, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, STARTUPINFOW},
        },
        core::HSTRING,
    };
    let exe = explorer();
    if let Some(t) = token {
        let started = unsafe {
            let si = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
            let mut pi = PROCESS_INFORMATION::default();
            let r = CreateProcessWithTokenW(
                t,
                CREATE_PROCESS_LOGON_FLAGS(0),
                &HSTRING::from(exe.as_os_str()),
                None,
                PROCESS_CREATION_FLAGS(0),
                None,
                None,
                &si,
                &mut pi,
            );
            if r.is_ok() {
                let _ = CloseHandle(pi.hProcess);
                let _ = CloseHandle(pi.hThread);
            }
            let _ = CloseHandle(t);
            r.is_ok()
        };
        if started {
            return;
        }
    }
    // (a desktop with too many rights is better than no desktop)
    let _ = std::process::Command::new(exe).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    fn t(file: &str, args: &str) -> Option<Task> {
        Some(Task { file: file.into(), args: args.into() })
    }

    #[test]
    fn a_line_as_windows_reads_it() {
        let files = [r"C:\Program Files\App\app.exe", r"C:\My notes\list one.txt", r"C:\Tools\go"];
        let there = |p: &Path| files.iter().any(|f| Path::new(f) == p);
        let p = |l: &str| parse(l, &there);
        assert_eq!(p("  "), None);
        assert_eq!(p("notepad"), t("notepad", ""));
        assert_eq!(p(r"notepad C:\a b.txt"), t("notepad", r"C:\a b.txt"));
        assert_eq!(p(r#""C:\Any where\x.exe" -a "b c""#), t(r"C:\Any where\x.exe", r#"-a "b c""#));
        assert_eq!(p(r#""C:\Any where\x.exe"#), t(r"C:\Any where\x.exe", ""), "a quote left open");
        assert_eq!(p(r"C:\Program Files\App\app.exe -x"), t(r"C:\Program Files\App\app.exe", "-x"));
        assert_eq!(p(r"C:\Program Files\App\app -x"), t(r"C:\Program Files\App\app", "-x"), "without .exe");
        assert_eq!(p(r"C:\My notes\list one.txt"), t(r"C:\My notes\list one.txt", ""));
        assert_eq!(p("https://example.com/a?b=c"), t("https://example.com/a?b=c", ""));
        assert_eq!(p("ms-settings:display"), t("ms-settings:display", ""));
        assert_eq!(p(r#""""#), None);
    }

    /// Explorer never stays away: started again when Windows doesn't bring it back, and only then.
    #[test]
    fn the_desktop_comes_back() {
        // Windows brings it back by itself after a second
        let (ticks, log) = (Cell::new(0), RefCell::new(Vec::new()));
        let tick = |_: Duration| ticks.set(ticks.get() + 1);
        let ok = restart(|| log.borrow_mut().push("end"), || ticks.get() >= 10, || log.borrow_mut().push("start"), tick);
        assert!(ok && *log.borrow() == ["end"], "a second Explorer would open a folder window");
        // it doesn't: Plume Task does
        let (up, log) = (Cell::new(false), RefCell::new(Vec::new()));
        let start = || {
            log.borrow_mut().push("start");
            up.set(true);
        };
        assert!(restart(|| log.borrow_mut().push("end"), || up.get(), start, |_| {}));
        assert_eq!(*log.borrow(), ["end", "start"]);
        // and says so when even that fails
        assert!(!restart(|| {}, || false, || {}, |_| {}));
    }
}
