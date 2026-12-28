//! The Plume apps still running the version before an update, and restarting them on the new one.
//!
//! An update replaces every program of the install folder; a program that is running cannot be overwritten, so the
//! installer renames it to `<name>.old` (`.old1`…`.old9`) and writes the new file. The app keeps running its old
//! code from that `.old` file until it is closed. Here:
//! - [`scan`] finds them: the processes whose program file is in [`apps::install_dir`] and is named
//!   `plume-<app>.old` (or `plume.old` for Plume Web), with whether each shows a window;
//! - the Apps tab says so on one line with a "Restart them" button ([`Hub::paint_stale`]);
//! - [`restart`] asks each one to close as a person would (`WM_CLOSE`), ends a background one that stays (never
//!   the apps of [`NEVER_FORCE`]; first told to save, as Windows tells every program at sign-out, and left alone if it
//!   answers no), starts the app again from its new file, then the `.old` files that are free go
//!   ([`apps::tidy_old`], the same clean-up as at start). An app of [`WRITTEN_IN`] is not asked while it shows its window.
//!
//! Only processes whose program file is inside the install folder are ever listed, closed or ended, always by
//! process id, never the hub itself. Only the installed hub does any of it; a test build only with
//! PLUME_SUITE_STALE set (its LOCALAPPDATA is then a sandbox).

use crate::{
    apps::{self, ALL, App},
    i18n::fill,
    pages::autostart_core as core,
    ui::Hub,
};
use plume_ui::Cx;
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT, WAIT_OBJECT_0, WPARAM},
        Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        System::{
            Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
            Threading::{
                GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
                QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
            },
        },
        UI::WindowsAndMessaging::{
            EnumWindows, FindWindowExW, GetClassNameW, GetWindowRect, GetWindowThreadProcessId, HWND_MESSAGE, IsWindowVisible, PostMessageW, SMTO_ABORTIFHUNG,
            SendMessageTimeoutW, WM_CLOSE, WM_ENDSESSION, WM_QUERYENDSESSION,
        },
    },
    core::{BOOL, PCWSTR, PWSTR},
};

/// The apps that are never ended by force, only asked to close: a backup may be running (Backup), someone may be
/// connected (Viewer), a song may be playing (Music), an export may be running (Cut, Convert), the screen may be being
/// recorded (Snap), and Plume Web.
pub const NEVER_FORCE: [App; 7] = [App::Backup, App::Viewer, App::Music, App::Cut, App::Convert, App::Snap, App::Web];

/// The apps not even asked to close while their window is shown: closing it only hides it, and what the person is writing
/// there (a login, its new password) is nowhere but in memory. Once they closed it themselves, it is restarted like the
/// others.
const WRITTEN_IN: [App; 1] = [App::Passwords];

/// How long a process has to close after `WM_CLOSE`, and to be gone after `TerminateProcess`.
const CLOSE_WAIT: Duration = Duration::from_secs(4);
const END_WAIT: Duration = Duration::from_secs(2);

/// This hub looks for them: the installed one, or a test build told to (PLUME_SUITE_STALE, in a sandbox).
pub fn enabled() -> bool {
    apps::running_installed() || test_sandbox()
}

/// A test build driven in a sandbox: it also tidies the sandbox's install folder like the installed hub.
pub fn test_sandbox() -> bool {
    cfg!(feature = "test-hook") && std::env::var_os("PLUME_SUITE_STALE").is_some()
}

pub fn never_force(app: App) -> bool {
    NEVER_FORCE.contains(&app)
}

/// The app whose old program this file name is: `plume-launcher.old`, `plume-fex.old3`, `plume.old` (Plume Web).
/// None for anything else (`plume-suite.old` is the hub's: not an app of the list).
pub fn app_of(file_name: &str) -> Option<App> {
    let name = file_name.to_ascii_lowercase();
    let (stem, ext) = name.rsplit_once('.')?;
    let set_aside = ext == "old" || (ext.len() == 4 && ext.starts_with("old") && ext.as_bytes()[3].is_ascii_digit());
    if !set_aside {
        return None;
    }
    ALL.into_iter().find(|a| a.exe_name().strip_suffix(".exe") == Some(stem))
}

/// A path as compared here: long form when it exists, no `\\?\`, no trailing backslash, lower case.
fn key(p: &Path) -> String {
    let p = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let s = p.to_string_lossy();
    s.strip_prefix(r"\\?\").unwrap_or(&s).trim_end_matches('\\').to_lowercase()
}

/// The program file is directly in that folder (not in a folder under it, not elsewhere).
pub fn in_folder(file: &Path, dir: &Path) -> bool {
    file.parent().is_some_and(|p| key(p) == key(dir))
}

/// The arguments that start the app in the background, as Windows starts it at sign-in (autostart_core's table):
/// `--background`, or `--hotkey` for Plume FEx's Win+E watcher. None: the app has no background start.
pub fn background_args(app: App) -> Option<&'static [&'static str]> {
    match core::entry(app).start {
        Some(core::Start::Run(_)) => Some(&["--background"]),
        Some(core::Start::Own(_)) if app == App::Fex => Some(&["--hotkey"]),
        _ => None,
    }
}

/// A process running an app's old program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Proc {
    pub pid: u32,
    pub app: App,
    pub exe: PathBuf,
    /// It shows a window (otherwise it lives in the background).
    pub windowed: bool,
}

impl Proc {
    /// "Restart them" may close it: not an app the person may be writing in ([`WRITTEN_IN`]), nor one in the background
    /// that cannot be started again in the background.
    fn may_close(&self) -> bool {
        if self.windowed { !WRITTEN_IN.contains(&self.app) } else { background_args(self.app).is_some() }
    }
}

/// What became of a process on "Restart them".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It was already gone (closed by the person meanwhile): not started again.
    Gone,
    /// It closed when asked.
    Closed,
    /// It stayed in the background and was ended.
    Ended,
    /// It is still running (a window that did not close or that the person may be writing in, an app never ended by
    /// force or that answered no, no way to start it again in the background, or it could not be ended).
    Left,
}

/// One process's part in a restart (kept for the test hook).
#[derive(Clone, Debug)]
pub struct Done {
    pub pid: u32,
    pub app: App,
    pub outcome: Outcome,
    /// The app started again from its new file, with these arguments.
    pub started: Option<Vec<String>>,
}

/// What the hub knows: the list, the processes it already tried to restart (what is left of them is closed by
/// hand), a restart under way, and the last restart's details.
#[derive(Default)]
pub struct Status {
    pub list: Vec<Proc>,
    pub tried: Vec<u32>,
    pub busy: bool,
    #[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
    pub last: Vec<Done>,
}

/// The apps of these processes, once each, in the order of the cards.
fn apps_of<'a>(procs: impl Iterator<Item = &'a Proc>) -> Vec<App> {
    let mut v: Vec<App> = procs.map(|p| p.app).collect();
    v.sort_by_key(|a| apps::SHOWN.iter().position(|&i| i == *a as usize));
    v.dedup();
    v
}

impl Status {
    /// The apps to restart (not tried yet), and those left to the person.
    pub fn groups(&self) -> (Vec<App>, Vec<App>) {
        let still = apps_of(self.list.iter().filter(|p| !self.tried.contains(&p.pid)));
        let by_hand: Vec<App> = apps_of(self.list.iter().filter(|p| self.tried.contains(&p.pid))).into_iter().filter(|a| !still.contains(a)).collect();
        (still, by_hand)
    }

    /// The list, read again: a number tried before and now given to another old program is a new case; so is an app left
    /// alone for its window ([`WRITTEN_IN`]) that the person closed since. One that stayed in the background is not: the
    /// person is told to close it.
    fn update(&mut self, list: Vec<Proc>) {
        let before = std::mem::replace(&mut self.list, list);
        let closed = |p: &Proc| WRITTEN_IN.contains(&p.app) && !p.windowed && before.iter().any(|b| b.pid == p.pid && b.windowed);
        self.tried.retain(|t| self.list.iter().any(|p| p.pid == *t && !closed(p)));
    }
}

// ───────────────────────── the words ─────────────────────────

fn names(list: &[App]) -> String {
    list.iter().map(|a| a.name()).collect::<Vec<_>>().join(", ")
}

/// "Still running the version before: Plume Launcher, Plume Clipboard."
pub fn still_line(list: &[App], tr: fn(&'static str) -> &'static str) -> String {
    fill(tr("Still running the version before: {apps}."), &[("apps", &names(list))])
}

/// The sentence for what is left after a restart: close it and open it again.
pub fn by_hand_line(list: &[App], tr: fn(&'static str) -> &'static str) -> String {
    match list {
        [one] => fill(tr("To finish the update, close {app} and open it again."), &[("app", one.name())]),
        _ => fill(tr("To finish the update, close these apps and open them again: {apps}."), &[("apps", &names(list))]),
    }
}

/// The button: one app, several, or a restart under way.
pub fn button_label(n: usize, busy: bool, tr: fn(&'static str) -> &'static str) -> &'static str {
    match (busy, n) {
        (true, _) => tr("Restarting…"),
        (false, 1) => tr("Restart it"),
        _ => tr("Restart them"),
    }
}

// ───────────────────────── Windows ─────────────────────────

/// An open process, closed when dropped.
struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

impl Handle {
    fn open(pid: u32, act: bool) -> Option<Handle> {
        let rights = if act { PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE } else { PROCESS_QUERY_LIMITED_INFORMATION };
        unsafe { OpenProcess(rights, false, pid).ok().map(Handle) }
    }

    /// The program file it runs, as it is named now (a program renamed while running gives its new name).
    fn image(&self) -> Option<PathBuf> {
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        unsafe { QueryFullProcessImageNameW(self.0, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).ok()? };
        Some(PathBuf::from(String::from_utf16_lossy(&buf[..n as usize])))
    }

    /// It has ended (waiting at most `wait`).
    fn ended(&self, wait: Duration) -> bool {
        unsafe { WaitForSingleObject(self.0, wait.as_millis() as u32) == WAIT_OBJECT_0 }
    }
}

/// Every process id, but this one.
fn pids() -> Vec<u32> {
    let me = unsafe { GetCurrentProcessId() };
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let snap = Handle(snap);
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap.0, &mut e).is_ok();
        while ok {
            if e.th32ProcessID > 4 && e.th32ProcessID != me {
                out.push(e.th32ProcessID);
            }
            ok = Process32NextW(snap.0, &mut e).is_ok();
        }
    }
    out
}

fn class_of(h: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(h, &mut buf) }.max(0) as usize;
    String::from_utf16_lossy(&buf[..n])
}

/// A window a person sees: visible, with a size, and not cloaked (a window on another virtual desktop is cloaked
/// by the shell only: it is still a window of the person's). Not the word Plume Replay lays over the screen for five
/// seconds when its window closes for the first time (apps/replay/src/toast.rs).
fn seen(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() || class_of(h) == "PlumeReplayWord" {
            return false;
        }
        let mut r = RECT::default();
        if GetWindowRect(h, &mut r).is_err() || r.right - r.left < 2 || r.bottom - r.top < 2 {
            return false;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as _, 4);
        const SHELL: u32 = 2; // DWM_CLOAKED_SHELL
        cloaked == 0 || cloaked == SHELL
    }
}

/// The top-level windows of a process: (window, a person sees it, it is a Plume window).
fn windows_of(pid: u32) -> Vec<(HWND, bool, bool)> {
    struct Find {
        pid: u32,
        out: Vec<(HWND, bool, bool)>,
    }
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let f = unsafe { &mut *(l.0 as *mut Find) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        if pid == f.pid {
            f.out.push((h, seen(h), class_of(h) == "PlumeWindow"));
        }
        true.into()
    }
    let mut f = Find { pid, out: Vec::new() };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut f as *mut Find as isize));
    }
    f.out
}

/// The process shows a window now.
fn shows_window(pid: u32) -> bool {
    windows_of(pid).iter().any(|w| w.1)
}

/// A Plume app of the install folder (its program, or the one an update set aside) shows a window: the person may be
/// using it. Never this hub.
pub fn app_in_use() -> bool {
    if std::env::var_os("PLUME_SUITE_RUNNING_FILE").is_some() {
        return !crate::pages::moving_core::open_apps(&ALL).is_empty();
    }
    let dir = apps::install_dir();
    let ours = |pid: u32| {
        let exe = Handle::open(pid, false)?.image()?;
        let name = exe.file_name()?.to_string_lossy().to_string();
        (app_of(&name).is_some() || ALL.iter().any(|a| a.exe_name().eq_ignore_ascii_case(&name))).then_some(())?;
        in_folder(&exe, &dir).then_some(())
    };
    pids().into_iter().any(|pid| ours(pid).is_some() && shows_window(pid))
}

/// Asks the process to close as a person would: `WM_CLOSE` to the windows it shows and to its own Plume windows
/// (a background app's hidden window, Plume FEx's watcher), never to the windows Windows gives every program.
fn ask_to_close(pid: u32) {
    let mut targets: Vec<HWND> = windows_of(pid).into_iter().filter(|w| w.1 || w.2).map(|w| w.0).collect();
    unsafe {
        let mut after: Option<HWND> = None;
        while let Ok(h) = FindWindowExW(Some(HWND_MESSAGE), after, PCWSTR::null(), PCWSTR::null()) {
            if h.0.is_null() {
                break;
            }
            let mut owner = 0u32;
            GetWindowThreadProcessId(h, Some(&mut owner));
            if owner == pid && class_of(h).starts_with("Plume") {
                targets.push(h);
            }
            after = Some(h);
        }
        for h in targets {
            let _ = PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

/// Before a background app is ended: what Windows tells every program when the person signs out, so that it writes
/// what it still holds (Plume Clipboard its history, Plume Notepad its unsaved tabs). `windows`: its own Plume windows;
/// each answer is waited for, a few seconds at most. False: one of them answered no, it holds something that would be
/// lost; they are told that nothing ends, as Windows does.
fn tell_to_save(windows: &[HWND]) -> bool {
    const CLOSE_APP: isize = 1; // ENDSESSION_CLOSEAPP: the program is closed to be replaced, the session goes on
    // (None: no answer, the program does not respond)
    let tell = |h: HWND, msg: u32, w: usize, wait: u32| {
        let mut answer = 0usize;
        let came = unsafe { SendMessageTimeoutW(h, msg, WPARAM(w), LPARAM(CLOSE_APP), SMTO_ABORTIFHUNG, wait, Some(&mut answer)) };
        (came.0 != 0).then_some(answer)
    };
    let agreed = windows.iter().all(|&h| tell(h, WM_QUERYENDSESSION, 0, 2000) != Some(0));
    for &h in windows {
        tell(h, WM_ENDSESSION, agreed as usize, 5000);
    }
    agreed
}

/// The process runs an app's old program from the install folder `dir`: which app, and that program.
fn stale_in(h: &Handle, dir: &Path) -> Option<(App, PathBuf)> {
    let exe = h.image()?;
    let app = app_of(&exe.file_name()?.to_string_lossy())?;
    in_folder(&exe, dir).then_some((app, exe))
}

/// The processes running an old program of the install folder, for the apps that are installed (their new file is
/// there). Never this hub; never a program elsewhere.
pub fn scan() -> Vec<Proc> {
    if !enabled() {
        return Vec::new();
    }
    let dir = apps::install_dir();
    let mut out: Vec<Proc> = pids()
        .into_iter()
        .filter_map(|pid| {
            let h = Handle::open(pid, false)?;
            let (app, exe) = stale_in(&h, &dir)?;
            app.installed().then(|| Proc { pid, app, exe, windowed: shows_window(pid) })
        })
        .collect();
    out.sort_by_key(|p| p.pid);
    out
}

/// "Restart them": each process asked to close (all at once), then ended if it stayed in the background (never an
/// app of [`NEVER_FORCE`]), then its app started again from the new file, once per app. An app that is closed starts
/// again at once: it does not wait for a slower one. Runs on its own thread (it waits for the processes).
pub fn restart(list: &[Proc]) -> Vec<Done> {
    let dir = apps::install_dir();
    // a process that is no longer the one listed (gone, or its number given to another program) is not touched:
    // the handle, kept open, keeps that number to this process
    let open: Vec<(Proc, Option<Handle>)> = list
        .iter()
        .map(|p| {
            let h = Handle::open(p.pid, true).filter(|h| stale_in(h, &dir).is_some_and(|(app, exe)| app == p.app && key(&exe) == key(&p.exe)));
            (p.clone(), h)
        })
        .collect();
    let mut done: Vec<Done> = Vec::new();
    for (p, h) in &open {
        if h.is_some() && p.may_close() {
            ask_to_close(p.pid);
        }
    }
    let until = Instant::now() + CLOSE_WAIT;
    let mut waiting = apps_of(list.iter());
    while !waiting.is_empty() {
        let over = Instant::now() >= until;
        let still = |(p, h): &(Proc, Option<Handle>)| p.may_close() && h.as_ref().is_some_and(|h| !h.ended(Duration::ZERO));
        let (later, ready): (Vec<App>, Vec<App>) = waiting.into_iter().partition(|app| !over && open.iter().filter(|(p, _)| p.app == *app).any(still));
        for app in ready {
            restart_app(app, &open, &mut done);
        }
        waiting = later;
        if !waiting.is_empty() {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    // in the order asked
    done.sort_by_key(|d| list.iter().position(|p| p.pid == d.pid));
    done
}

/// The processes of `app` had their time to close: the ones that stayed in the background are ended, and the app
/// starts again.
fn restart_app(app: App, open: &[(Proc, Option<Handle>)], done: &mut Vec<Done>) {
    let mine = || open.iter().filter(|(p, _)| p.app == app);
    for (p, h) in mine() {
        let outcome = match h {
            // gone already
            None => Outcome::Gone,
            Some(_) if !p.may_close() => Outcome::Left,
            Some(h) if h.ended(Duration::ZERO) => Outcome::Closed,
            // still there: ended only in the background, and never an app that may be busy
            Some(h) if !shows_window(p.pid) && !never_force(p.app) => {
                let own: Vec<HWND> = windows_of(p.pid).into_iter().filter(|w| w.2).map(|w| w.0).collect();
                if tell_to_save(&own) {
                    let _ = unsafe { TerminateProcess(h.0, 1) };
                    if h.ended(END_WAIT) { Outcome::Ended } else { Outcome::Left }
                } else {
                    Outcome::Left
                }
            }
            Some(_) => Outcome::Left,
        };
        done.push(Done { pid: p.pid, app: p.app, outcome, started: None });
    }
    // started again once: with its window if one of its processes had one, otherwise in the background
    let gone: Vec<&Proc> =
        mine().map(|(p, _)| p).filter(|p| done.iter().any(|d| d.pid == p.pid && matches!(d.outcome, Outcome::Closed | Outcome::Ended))).collect();
    if gone.is_empty() || !app.installed() {
        return;
    }
    let args: &[&str] = if gone.iter().any(|p| p.windowed) { &[] } else { background_args(app).unwrap_or(&[]) };
    if start(app, args)
        && let Some(d) = done.iter_mut().find(|d| d.app == app && matches!(d.outcome, Outcome::Closed | Outcome::Ended))
    {
        d.started = Some(args.iter().map(|a| a.to_string()).collect());
    }
}

/// Starts the app from its new file in the install folder.
fn start(app: App, args: &[&str]) -> bool {
    std::process::Command::new(app.exe()).args(args).current_dir(apps::install_dir()).spawn().is_ok()
}

// ───────────────────────── in the hub ─────────────────────────

impl Hub {
    /// Reads the list again (the hub opens, comes back to the front, or a restart is over).
    pub fn stale_check(&mut self) {
        if self.stale.busy {
            return;
        }
        self.stale.update(scan());
    }

    /// "Restart them".
    pub fn stale_restart(&mut self, cx: &mut Cx) {
        if self.stale.busy {
            return;
        }
        self.stale_check();
        let list: Vec<Proc> = self.stale.list.iter().filter(|p| !self.stale.tried.contains(&p.pid)).cloned().collect();
        if list.is_empty() {
            return;
        }
        self.stale.busy = true;
        cx.repaint();
        let sender = self.win.sender();
        std::thread::spawn(move || {
            // an app asked to close is started again even if this window closes meanwhile
            let Some(_hold) = apps::must_finish() else { return };
            let done = restart(&list);
            // the old programs that are free now go, like at start
            apps::tidy_old();
            sender.send(move |h, cx| {
                if let Some(hub) = h.as_any().downcast_mut::<Hub>() {
                    hub.stale.busy = false;
                    hub.stale.tried.extend(list.iter().map(|p| p.pid));
                    hub.stale.last = done;
                    hub.stale_check();
                    cx.repaint();
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn en(s: &'static str) -> &'static str {
        s
    }

    #[test]
    fn the_name_rule() {
        assert_eq!(app_of("plume-launcher.old"), Some(App::Launcher));
        assert_eq!(app_of("plume-fex.old3"), Some(App::Fex));
        assert_eq!(app_of("PLUME-CLIPBOARD.OLD9"), Some(App::Clipboard));
        assert_eq!(app_of("plume.old"), Some(App::Web));
        assert_eq!(app_of("plume-music.old1"), Some(App::Music));
        for not in [
            "plume-suite.old",
            "plume-launcher.exe",
            "PlumeSetup.previous.exe",
            "notes.old",
            "plume-launcher.old10",
            "plume-launcher.older",
            "plume-launcher.exe.old",
            "plume-nothing.old",
            "old",
            ".old",
            "plume-launcher",
        ] {
            assert_eq!(app_of(not), None, "{not}");
        }
        // every app of the table has its old name
        for app in ALL {
            assert_eq!(app_of(&app.exe_name().replace(".exe", ".old")), Some(app));
        }
    }

    #[test]
    fn only_the_install_folder() {
        let dir = Path::new(r"C:\Users\x\AppData\Local\Programs\Plume");
        assert!(in_folder(Path::new(r"C:\Users\x\AppData\Local\Programs\Plume\plume-launcher.old"), dir));
        assert!(in_folder(Path::new(r"c:\users\X\appdata\local\programs\plume\plume-launcher.old"), Path::new(r"C:\Users\x\AppData\Local\Programs\Plume\")));
        assert!(!in_folder(Path::new(r"C:\Users\x\AppData\Local\Programs\Plume\sub\plume-launcher.old"), dir));
        assert!(!in_folder(Path::new(r"C:\Users\x\AppData\Local\Programs\Plume2\plume-launcher.old"), dir));
        assert!(!in_folder(Path::new(r"C:\Temp\plume-launcher.old"), dir));
        // a real folder, written in another case and with its short name's form left to Windows
        let real = std::env::temp_dir().join(format!("plume-suite-stale-{}", std::process::id()));
        std::fs::create_dir_all(&real).unwrap();
        std::fs::write(real.join("plume-pdf.old"), b"x").unwrap();
        assert!(in_folder(&real.join("plume-pdf.old"), &PathBuf::from(real.to_string_lossy().to_uppercase())));
        let _ = std::fs::remove_dir_all(&real);
    }

    #[test]
    fn never_forced() {
        for app in [App::Backup, App::Viewer, App::Music, App::Cut, App::Convert, App::Web] {
            assert!(never_force(app), "{}", app.name());
        }
        for app in [App::Launcher, App::Clipboard, App::Calendar, App::Passwords, App::Notepad, App::Fex, App::Pdf, App::Task, App::Replay] {
            assert!(!never_force(app), "{}", app.name());
        }
    }

    #[test]
    fn background_starts() {
        for app in [App::Launcher, App::Clipboard, App::Calendar, App::Passwords, App::Notepad, App::Backup, App::Viewer, App::Replay] {
            assert_eq!(background_args(app), Some(&["--background"][..]), "{}", app.name());
        }
        assert_eq!(background_args(App::Fex), Some(&["--hotkey"][..]));
        for app in [App::Web, App::Music, App::Pdf, App::Cut, App::Drop] {
            assert_eq!(background_args(app), None, "{}", app.name());
        }
    }

    #[test]
    fn the_words() {
        assert_eq!(still_line(&[App::Launcher], en), "Still running the version before: Plume Launcher.");
        assert_eq!(still_line(&[App::Launcher, App::Clipboard], en), "Still running the version before: Plume Launcher, Plume Clipboard.");
        assert_eq!(
            still_line(&[App::Launcher, App::Clipboard, App::Calendar], en),
            "Still running the version before: Plume Launcher, Plume Clipboard, Plume Calendar."
        );
        assert_eq!(by_hand_line(&[App::Music], en), "To finish the update, close Plume Music and open it again.");
        assert_eq!(by_hand_line(&[App::Music, App::Backup], en), "To finish the update, close these apps and open them again: Plume Music, Plume Backup.");
        assert_eq!(
            by_hand_line(&[App::Music, App::Backup, App::Cut], en),
            "To finish the update, close these apps and open them again: Plume Music, Plume Backup, Plume Cut."
        );
        assert_eq!(button_label(1, false, en), "Restart it");
        assert_eq!(button_label(2, false, en), "Restart them");
        assert_eq!(button_label(5, false, en), "Restart them");
        assert_eq!(button_label(2, true, en), "Restarting…");
        // the French table has these texts
        for s in [
            "Still running the version before: {apps}.",
            "To finish the update, close {app} and open it again.",
            "To finish the update, close these apps and open them again: {apps}.",
            "Restart it",
            "Restart them",
            "Restarting…",
        ] {
            assert!(include_str!("pages/i18n.rs").contains(&format!("\"{s}\" => ")), "{s}");
        }
    }

    #[test]
    fn groups_follow_the_cards() {
        let p = |pid, app| Proc { pid, app, exe: PathBuf::new(), windowed: false };
        let mut s = Status { list: vec![p(9, App::Clipboard), p(3, App::Launcher), p(4, App::Launcher), p(7, App::Music)], ..Default::default() };
        assert_eq!(s.groups(), (vec![App::Launcher, App::Clipboard, App::Music], vec![]));
        s.tried = vec![7, 3];
        // a process of Plume Launcher not tried yet keeps it in the first group
        assert_eq!(s.groups(), (vec![App::Launcher, App::Clipboard], vec![App::Music]));
    }

    /// A login being filled is in Plume Passwords' memory only: its window is left alone, and it is offered again once the
    /// person closed it (it goes on near the clock).
    #[test]
    fn a_login_being_filled_is_left_alone() {
        let p = |app, windowed| Proc { pid: 5, app, exe: PathBuf::new(), windowed };
        assert!(!p(App::Passwords, true).may_close() && p(App::Passwords, false).may_close());
        assert!(p(App::Clipboard, true).may_close() && p(App::Pdf, true).may_close() && !p(App::Pdf, false).may_close());
        let mut s = Status { list: vec![p(App::Passwords, true)], tried: vec![5], ..Default::default() };
        s.update(vec![p(App::Passwords, true)]);
        assert_eq!(s.groups(), (vec![], vec![App::Passwords]));
        s.update(vec![p(App::Passwords, false)]);
        assert_eq!(s.groups(), (vec![App::Passwords], vec![]));
        // tried in the background and still there: said, not offered for ever; until its window was opened and closed
        s.tried.push(5);
        s.update(vec![p(App::Passwords, false)]);
        assert_eq!(s.groups(), (vec![], vec![App::Passwords]));
        s.update(vec![p(App::Passwords, true)]);
        s.update(vec![p(App::Passwords, false)]);
        assert_eq!(s.groups(), (vec![App::Passwords], vec![]));
        // the others stay with the person, and a number that is gone is forgotten
        s = Status { list: vec![p(App::Backup, true)], tried: vec![5, 6], ..Default::default() };
        s.update(vec![p(App::Backup, false)]);
        assert_eq!(s.tried, [5]);
    }

    /// A program that answers no holds something nobody kept: it is not ended, and it is told so.
    #[test]
    fn a_program_that_answers_no_is_not_ended() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use windows::Win32::{Foundation::LRESULT, UI::WindowsAndMessaging::*};
        use windows::core::w;
        static ENDED: AtomicUsize = AtomicUsize::new(9);
        // (its answer is the window's own number: 0 for no)
        unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
            match m {
                WM_QUERYENDSESSION => LRESULT(unsafe { GetWindowLongPtrW(h, GWLP_USERDATA) }),
                WM_ENDSESSION => {
                    ENDED.store(wp.0, Ordering::SeqCst);
                    LRESULT(0)
                }
                _ => unsafe { DefWindowProcW(h, m, wp, lp) },
            }
        }
        unsafe {
            let c = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: w!("PlumeStaleTest"), ..Default::default() };
            assert_ne!(RegisterClassW(&c), 0);
            // (never shown)
            let window = |answer: isize| {
                let h = CreateWindowExW(Default::default(), c.lpszClassName, None, WS_OVERLAPPED, 0, 0, 9, 9, None, None, None, None).unwrap();
                SetWindowLongPtrW(h, GWLP_USERDATA, answer);
                h
            };
            let (yes, no) = (window(1), window(0));
            assert!(tell_to_save(&[yes]) && ENDED.load(Ordering::SeqCst) == 1);
            assert!(!tell_to_save(&[yes, no]) && ENDED.load(Ordering::SeqCst) == 0);
            for h in [yes, no] {
                let _ = DestroyWindow(h);
            }
            // a window that is gone gives no answer: that is not a no
            assert!(tell_to_save(&[no]));
        }
    }

    #[test]
    fn a_test_build_scans_nothing_by_default() {
        if !test_sandbox() {
            assert!(!enabled(), "the tests run from target\\, never as the installed hub");
            assert!(scan().is_empty());
        }
    }
}
