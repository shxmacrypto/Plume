//! The Plume apps still running the version before an update, and restarting them on the new one.
//!
//! An update replaces every program of the install folder; a program that is running cannot be overwritten, so the
//! installer renames it to `<name>.old` (`.old1`…`.old9`) and writes the new file. The app keeps running its old
//! code from that `.old` file until it is closed. Here:
//! - [`scan`] finds them: the processes whose program file is in [`apps::install_dir`] and is named
//!   `plume-<app>.old` (or `plume.old` for Plume Web), with whether each shows a window;
//! - the Apps tab says so on one line with a "Restart them" button ([`Hub::paint_stale`]);
//! - [`restart`] asks each one to close as a person would (`WM_CLOSE`), ends a background one that stays (never
//!   the apps of [`NEVER_FORCE`]; first told to save, as Windows tells every program at sign-out), starts the app
//!   again from its new file, then the `.old` files that are free go
//!   ([`apps::tidy_old`], the same clean-up as at start).
//!
//! Only processes whose program file is inside the install folder are ever listed, closed or ended, always by
//! process id, never the hub itself. Only the installed hub does any of it; a test build only with
//! PLUME_SUITE_STALE set (its LOCALAPPDATA is then a sandbox).

use crate::{
    apps::{self, ALL, App},
    i18n::fill,
    pages::{autostart_core as core, tr},
    ui::{Hub, Id},
};
use plume_ui::{Canvas, Cx, Font, rect};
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
/// connected (Viewer), a song may be playing (Music), an export may be running (Cut, Convert), and Plume Web.
pub const NEVER_FORCE: [App; 6] = [App::Backup, App::Viewer, App::Music, App::Cut, App::Convert, App::Web];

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

/// What became of a process on "Restart them".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It was already gone (closed by the person meanwhile): not started again.
    Gone,
    /// It closed when asked.
    Closed,
    /// It stayed in the background and was ended.
    Ended,
    /// It is still running (a window that did not close, an app never ended by force, no way to start it again in
    /// the background, or it could not be ended).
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
/// by the shell only: it is still a window of the person's).
fn seen(h: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(h).as_bool() {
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
/// what it still holds (Plume Clipboard its history, Plume Notepad its unsaved tabs). Only to its own Plume windows,
/// and each answer is waited for, a few seconds at most.
fn tell_to_save(pid: u32) {
    const CLOSE_APP: isize = 1; // ENDSESSION_CLOSEAPP: the program is closed to be replaced, the session goes on
    for (h, _, plume) in windows_of(pid) {
        if plume {
            unsafe {
                let mut answer = 0usize;
                SendMessageTimeoutW(h, WM_QUERYENDSESSION, WPARAM(0), LPARAM(CLOSE_APP), SMTO_ABORTIFHUNG, 2000, Some(&mut answer));
                SendMessageTimeoutW(h, WM_ENDSESSION, WPARAM(1), LPARAM(CLOSE_APP), SMTO_ABORTIFHUNG, 3000, Some(&mut answer));
            }
        }
    }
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
/// app of [`NEVER_FORCE`]), then its app started again from the new file, once per app. Runs on its own thread
/// (it waits for the processes).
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
    // an app in the background that cannot be started again in the background is left as it is
    let can_ask = |p: &Proc| p.windowed || background_args(p.app).is_some();
    for (p, h) in &open {
        if h.is_some() && can_ask(p) {
            ask_to_close(p.pid);
        }
    }
    let until = Instant::now() + CLOSE_WAIT;
    for (p, h) in &open {
        let outcome = match h {
            // gone already
            None => Outcome::Gone,
            Some(_) if !can_ask(p) => Outcome::Left,
            Some(h) if h.ended(until.saturating_duration_since(Instant::now())) => Outcome::Closed,
            // still there: ended only in the background, and never an app that may be busy
            Some(h) if !shows_window(p.pid) && !never_force(p.app) => {
                tell_to_save(p.pid);
                let _ = unsafe { TerminateProcess(h.0, 1) };
                if h.ended(END_WAIT) { Outcome::Ended } else { Outcome::Left }
            }
            Some(_) => Outcome::Left,
        };
        done.push(Done { pid: p.pid, app: p.app, outcome, started: None });
    }
    // started again once per app: with its window if one of its processes had one, otherwise in the background
    for app in apps_of(list.iter()) {
        let gone: Vec<&Proc> =
            list.iter().filter(|p| p.app == app && done.iter().any(|d| d.pid == p.pid && matches!(d.outcome, Outcome::Closed | Outcome::Ended))).collect();
        if gone.is_empty() || !app.installed() {
            continue;
        }
        let args: &[&str] = if gone.iter().any(|p| p.windowed) { &[] } else { background_args(app).unwrap_or(&[]) };
        if start(app, args)
            && let Some(d) = done.iter_mut().find(|d| d.app == app && matches!(d.outcome, Outcome::Closed | Outcome::Ended))
        {
            d.started = Some(args.iter().map(|a| a.to_string()).collect());
        }
    }
    done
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
        self.stale.list = scan();
        // a number tried before and now given to another old program is a new case
        let pids: Vec<u32> = self.stale.list.iter().map(|p| p.pid).collect();
        self.stale.tried.retain(|p| pids.contains(p));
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

    /// The line on the Apps tab, only when an app runs the version before. Returns its height (0: nothing).
    pub fn paint_stale(&mut self, c: &mut Canvas, x: f32, y: f32, cw: f32) -> f32 {
        let (still, by_hand) = self.stale.groups();
        if still.is_empty() && by_hand.is_empty() {
            return 0.0;
        }
        let t = self.theme.clone();
        let busy = self.stale.busy;
        let mut lines = Vec::new();
        if !still.is_empty() {
            lines.push(still_line(&still, tr));
        }
        if !by_hand.is_empty() {
            lines.push(by_hand_line(&by_hand, tr));
        }
        let text = lines.join("\n");
        let label = button_label(still.len(), busy, tr);
        let with_button = !still.is_empty();
        let bw = if with_button { c.text_width(label, Font::BodyBold) + 40.0 } else { 0.0 };
        let text_w = (cw - 40.0 - if with_button { bw + 16.0 } else { 0.0 }).max(60.0);
        let th = c.text_height(&text, text_w, Font::Body);
        let h = (th + 32.0).max(56.0);
        let card = rect(x, y, cw, h);
        c.fill_round(card, 18.0, t.card);
        c.stroke_round(card, 18.0, t.sep, 1.0);
        c.text_block(&text, rect(x + 20.0, y + (h - th) / 2.0, text_w, th), Font::Body, t.t2);
        if with_button {
            self.button(c, rect(card.right() - 20.0 - bw, y + (h - 32.0) / 2.0, bw, 32.0), label, false, (!busy).then_some(Id::Stale));
        }
        h + 18.0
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
        for app in [App::Launcher, App::Clipboard, App::Calendar, App::Passwords, App::Notepad, App::Fex, App::Pdf, App::Task] {
            assert!(!never_force(app), "{}", app.name());
        }
    }

    #[test]
    fn background_starts() {
        for app in [App::Launcher, App::Clipboard, App::Calendar, App::Passwords, App::Notepad, App::Backup, App::Viewer] {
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
        assert_eq!(s.groups(), (vec![App::Music, App::Launcher, App::Clipboard], vec![]));
        s.tried = vec![7, 3];
        // a process of Plume Launcher not tried yet keeps it in the first group
        assert_eq!(s.groups(), (vec![App::Launcher, App::Clipboard], vec![App::Music]));
    }

    #[test]
    fn a_test_build_scans_nothing_by_default() {
        if !test_sandbox() {
            assert!(!enabled(), "the tests run from target\\, never as the installed hub");
            assert!(scan().is_empty());
        }
    }
}
