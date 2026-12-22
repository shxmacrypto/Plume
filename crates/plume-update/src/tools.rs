//! FFmpeg and yt-dlp, shared by Plume Music, Convert, Cut and Web in %LOCALAPPDATA%\Plume\tools: what those apps
//! share about fetching them. The addresses and checksums stay in each app (they are compared by a test in Plume
//! Convert's tools.rs); this module only keeps two programs from fetching the same tool at once, and runs the
//! windowless `--install-tools` command that Plume Suite starts right after it installed one of these apps.
//!
//! The lock: a file `<tool>.lock` in the tools folder, opened by one program at a time (no sharing) and deleted when
//! it is closed. Windows closes it when the program ends, even by a crash, so a lock can never stay stuck.
//!
//! `--install-tools` writes one line per step on its standard output:
//!   `missing <tool> <MB>`   (with `--check`, and first of all) the tool is not there; its download is about MB
//!   `have <tool>`           it is there (or another program just finished fetching it): reused, never replaced
//!   `wait <tool>`           another program is fetching it: this one waits, then uses it
//!   `get <tool> <percent>`  downloading
//!   `done <tool>`           downloaded, checked against its checksum, in place
//!   `fail <tool> <kind> <message>`   kind: net, check, disk or other; nothing half-written is left
//! and ends with [`EXIT_DONE`], [`EXIT_MISSING`] (`--check`), or the code of the failure ([`Fail::code`]).
//! With `--hub`, it stops (between two writes, never in the middle of one) when Plume Suite goes away: its end of
//! the standard input closes when it is closed or ends in any other way.

use std::{
    cell::RefCell,
    fs::File,
    io::{self, Read, Write},
    os::windows::fs::OpenOptionsExt,
    path::Path,
    sync::{Mutex, MutexGuard},
    time::{Duration, Instant},
};

/// Everything the app needs is there.
pub const EXIT_DONE: i32 = 0;
/// Something else went wrong (an unknown argument...).
pub const EXIT_OTHER: i32 = 1;
/// No connection, the server refused or the download was cut.
pub const EXIT_NET: i32 = 2;
/// The file downloaded is not the expected one (its checksum): nothing was installed.
pub const EXIT_CHECK: i32 = 3;
/// It could not be written (disk full, folder not writable).
pub const EXIT_DISK: i32 = 4;
/// Stopped because Plume Suite went away (`--hub`).
pub const EXIT_STOPPED: i32 = 5;
/// `--check`: something is missing.
pub const EXIT_MISSING: i32 = 10;

const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const DELETE: u32 = 0x0001_0000;
const ERROR_PATH_NOT_FOUND: i32 = 3;
const ERROR_ACCESS_DENIED: i32 = 5;
const ERROR_SHARING_VIOLATION: i32 = 32;
const ERROR_LOCK_VIOLATION: i32 = 33;

thread_local! {
    /// The tools this thread holds the lock of: an install path that takes it again (the command around the
    /// app's own install) goes through instead of waiting for itself.
    static HELD: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// The lock of one tool, held until dropped.
pub struct Lock {
    file: Option<File>,
    tool: String,
    /// The tools folder, when taking the lock created it: it goes again if nothing was put in it.
    made: Option<std::path::PathBuf>,
}

impl Drop for Lock {
    fn drop(&mut self) {
        if self.file.take().is_some() {
            HELD.with(|h| h.borrow_mut().retain(|t| *t != self.tool));
        }
        if let Some(dir) = self.made.take() {
            // (only an empty folder can be removed)
            let _ = std::fs::remove_dir(dir);
        }
    }
}

/// The lock of `tool` in `dir`, or None while another program (or another thread of this one) holds it.
pub fn try_lock(dir: &Path, tool: &str) -> io::Result<Option<Lock>> {
    if HELD.with(|h| h.borrow().iter().any(|t| t == tool)) {
        return Ok(Some(Lock { file: None, tool: tool.into(), made: None }));
    }
    let made = (!dir.exists()).then(|| dir.to_path_buf());
    let mut opened = Err(io::Error::from_raw_os_error(ERROR_PATH_NOT_FOUND));
    // (the folder can go between the two steps: another program's lock removing the empty folder it made)
    for _ in 0..3 {
        std::fs::create_dir_all(dir)?;
        opened = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .access_mode(GENERIC_WRITE | DELETE)
            .share_mode(0)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE)
            .open(dir.join(format!("{tool}.lock")));
        if !matches!(&opened, Err(e) if e.raw_os_error() == Some(ERROR_PATH_NOT_FOUND)) {
            break;
        }
    }
    match opened {
        Ok(f) => {
            HELD.with(|h| h.borrow_mut().push(tool.into()));
            Ok(Some(Lock { file: Some(f), tool: tool.into(), made }))
        }
        // held; or just released, its file still being deleted
        Err(e) if matches!(e.raw_os_error(), Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION | ERROR_ACCESS_DENIED)) => Ok(None),
        Err(e) => {
            if let Some(d) = made {
                let _ = std::fs::remove_dir(d);
            }
            Err(e)
        }
    }
}

/// The lock of `tool`, once the program that holds it lets it go (`on_wait` is called once if it has to wait).
/// A folder that refuses the lock file for 15 s (not writable) gives up with an error.
pub fn lock(dir: &Path, tool: &str, on_wait: &mut dyn FnMut()) -> io::Result<Lock> {
    let started = Instant::now();
    let mut waited = false;
    loop {
        match try_lock(dir, tool) {
            Ok(Some(l)) => return Ok(l),
            Ok(None) => {
                if !waited {
                    waited = true;
                    on_wait();
                }
                // a folder where nothing can be created looks like a held lock: give up after a while if the file
                // is not even there
                if !dir.join(format!("{tool}.lock")).exists() && started.elapsed() > Duration::from_secs(15) {
                    return Err(io::Error::from_raw_os_error(ERROR_ACCESS_DENIED));
                }
            }
            Err(e) => return Err(e),
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Another program (or another thread of this one) is fetching `tool` now. Creates nothing: an app asks it often
/// while the tool is missing (its lock file exists only while it is held).
pub fn busy(dir: &Path, tool: &str) -> bool {
    if HELD.with(|h| h.borrow().iter().any(|t| t == tool)) {
        return false;
    }
    let opened = std::fs::OpenOptions::new().read(true).share_mode(0).open(dir.join(format!("{tool}.lock")));
    matches!(opened, Err(e) if matches!(e.raw_os_error(), Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)))
}

static WRITING: Mutex<()> = Mutex::new(());

/// Held while a tool is being written into the folder: `--install-tools --hub` never stops in the middle.
pub fn writing() -> MutexGuard<'static, ()> {
    WRITING.lock().unwrap_or_else(|e| e.into_inner())
}

/// Why a tool could not be had.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fail {
    Net(String),
    Check(String),
    Disk(String),
    Other(String),
}

impl Fail {
    pub fn code(&self) -> i32 {
        match self {
            Fail::Net(_) => EXIT_NET,
            Fail::Check(_) => EXIT_CHECK,
            Fail::Disk(_) => EXIT_DISK,
            Fail::Other(_) => EXIT_OTHER,
        }
    }
    pub fn kind(&self) -> &'static str {
        match self {
            Fail::Net(_) => "net",
            Fail::Check(_) => "check",
            Fail::Disk(_) => "disk",
            Fail::Other(_) => "other",
        }
    }
    pub fn message(&self) -> &str {
        match self {
            Fail::Net(m) | Fail::Check(m) | Fail::Disk(m) | Fail::Other(m) => m,
        }
    }
    pub fn into_message(self) -> String {
        match self {
            Fail::Net(m) | Fail::Check(m) | Fail::Disk(m) | Fail::Other(m) => m,
        }
    }
}

/// A file that could not be written: the disk is full, or the folder refuses it.
pub fn disk(e: io::Error) -> Fail {
    Fail::Disk(e.to_string())
}

/// One tool an app needs, for `--install-tools`.
pub struct Tool<'a> {
    /// As written in the lines: "ffmpeg", "yt-dlp" (also the name of its lock).
    pub name: &'static str,
    /// About how many MB its download is (Plume Suite says it before a download on a metered connection).
    pub mb: u32,
    pub present: &'a dyn Fn() -> bool,
    /// Downloads, checks and puts it in place (taking the lock again goes through: this thread holds it).
    /// The argument reports the download's progress, 0..1.
    pub fetch: &'a Fetch<'a>,
}

/// How a [`Tool`] is fetched: its argument reports the download's progress, 0..1.
pub type Fetch<'a> = dyn Fn(&mut dyn FnMut(f32)) -> Result<(), Fail> + 'a;

fn say(line: &str) {
    let mut out = io::stdout().lock();
    // (nobody reading: the line is lost, the work goes on)
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

/// The words of a message on one line.
fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `--install-tools [--check] [--hub]`: Some(exit code) when the command line asks for it (the app then exits
/// with it, without opening a window), None otherwise. `dir`: the tools folder.
pub fn command(args: &[String], dir: &Path, tools: &[Tool]) -> Option<i32> {
    let has = |f: &str| args.iter().any(|a| a.eq_ignore_ascii_case(f));
    if !has("--install-tools") {
        return None;
    }
    Some(run(dir, tools, has("--check"), has("--hub")))
}

fn run(dir: &Path, tools: &[Tool], check_only: bool, hub: bool) -> i32 {
    let missing: Vec<&Tool> = tools.iter().filter(|t| !(t.present)()).collect();
    for t in &missing {
        say(&format!("missing {} {}", t.name, t.mb));
    }
    if check_only {
        return if missing.is_empty() { EXIT_DONE } else { EXIT_MISSING };
    }
    if hub {
        stop_when_stdin_closes();
    }
    let mut code = EXIT_DONE;
    for t in tools {
        if (t.present)() {
            say(&format!("have {}", t.name));
            continue;
        }
        let got = lock(dir, t.name, &mut || say(&format!("wait {}", t.name))).map_err(disk).and_then(|_lock| {
            // fetched by another program meanwhile
            if (t.present)() {
                say(&format!("have {}", t.name));
                return Ok(());
            }
            say(&format!("get {} 0", t.name));
            let mut last = 0u32;
            (t.fetch)(&mut |f| {
                let p = (f.clamp(0.0, 1.0) * 100.0) as u32;
                if p != last {
                    last = p;
                    say(&format!("get {} {p}", t.name));
                }
            })?;
            say(&format!("done {}", t.name));
            Ok(())
        });
        if let Err(f) = got {
            say(&format!("fail {} {} {}", t.name, f.kind(), one_line(f.message())));
            // the next tool is still tried (one may fail while the other comes); the first failure is the code
            if code == EXIT_DONE {
                code = f.code();
            }
        }
    }
    code
}

/// Ends this program when its standard input closes (Plume Suite closed or ended), never while a tool is written.
fn stop_when_stdin_closes() {
    std::thread::spawn(|| {
        let mut buf = [0u8; 64];
        let mut input = io::stdin();
        while matches!(input.read(&mut buf), Ok(n) if n > 0) {}
        let _w = writing();
        std::process::exit(EXIT_STOPPED);
    });
}

/// One line of `--install-tools`, as Plume Suite reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Line {
    Missing { tool: String, mb: u32 },
    Have(String),
    Wait(String),
    Get { tool: String, percent: u32 },
    Done(String),
    Fail { tool: String, kind: String, message: String },
}

pub fn parse(line: &str) -> Option<Line> {
    let mut w = line.trim().splitn(4, ' ');
    let (what, tool) = (w.next()?, w.next()?.to_string());
    let num = |s: Option<&str>| s.and_then(|s| s.trim().parse::<u32>().ok());
    Some(match what {
        "missing" => Line::Missing { tool, mb: num(w.next())? },
        "have" => Line::Have(tool),
        "wait" => Line::Wait(tool),
        "get" => Line::Get { tool, percent: num(w.next())?.min(100) },
        "done" => Line::Done(tool),
        "fail" => Line::Fail { tool, kind: w.next()?.to_string(), message: w.next().unwrap_or("").to_string() },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn fresh(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("plume-tools-lock-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn one_holder_at_a_time_and_nothing_left_after() {
        let d = fresh("one");
        let held = try_lock(&d, "ffmpeg").unwrap().expect("free");
        // the same thread again: goes through (the command around the app's install path)
        assert!(try_lock(&d, "ffmpeg").unwrap().is_some());
        // another thread: held
        let d2 = d.clone();
        assert!(std::thread::spawn(move || try_lock(&d2, "ffmpeg").unwrap().is_none() && busy(&d2, "ffmpeg")).join().unwrap());
        // another tool is free
        let d3 = d.clone();
        assert!(std::thread::spawn(move || try_lock(&d3, "yt-dlp").unwrap().is_some()).join().unwrap());
        drop(held);
        let d4 = d.clone();
        assert!(std::thread::spawn(move || try_lock(&d4, "ffmpeg").unwrap().is_some()).join().unwrap());
        // asking creates nothing
        assert!(!busy(&d, "ffmpeg"));
        // no lock file stays behind, nor the folder the lock made (empty)
        assert!(!d.exists(), "{:?}", std::fs::read_dir(&d).map(|r| r.flatten().map(|e| e.file_name()).collect::<Vec<_>>()));
        // a folder that was there stays
        std::fs::create_dir_all(&d).unwrap();
        drop(try_lock(&d, "ffmpeg").unwrap().unwrap());
        assert!(d.is_dir() && std::fs::read_dir(&d).unwrap().next().is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_waiter_gets_the_lock_when_it_is_let_go() {
        let d = fresh("wait");
        let held = try_lock(&d, "ffmpeg").unwrap().unwrap();
        let waited = std::sync::Arc::new(AtomicBool::new(false));
        let (d2, w2) = (d.clone(), waited.clone());
        let t = std::thread::spawn(move || {
            let l = lock(&d2, "ffmpeg", &mut || w2.store(true, Ordering::SeqCst)).unwrap();
            drop(l);
            Instant::now()
        });
        std::thread::sleep(Duration::from_millis(700));
        assert!(waited.load(Ordering::SeqCst), "the waiter said it waits");
        let let_go = Instant::now();
        drop(held);
        let got = t.join().unwrap();
        assert!(got >= let_go);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A program that dies holding the lock (killed: no code of its own runs) does not leave it stuck.
    #[test]
    fn a_killed_holder_frees_the_lock() {
        let d = fresh("crash");
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "tools::tests::hold_the_lock_until_killed", "--ignored", "--nocapture"])
            .env("PLUME_TOOLS_TEST_HOLD", &d)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let end = Instant::now() + Duration::from_secs(20);
        while !busy(&d, "ffmpeg") {
            assert!(Instant::now() < end, "the child never took the lock");
            std::thread::sleep(Duration::from_millis(50));
        }
        child.kill().unwrap();
        let _ = child.wait();
        let end = Instant::now() + Duration::from_secs(5);
        while busy(&d, "ffmpeg") {
            assert!(Instant::now() < end, "the lock stayed stuck after the holder was killed");
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(try_lock(&d, "ffmpeg").unwrap().is_some());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The child of `a_killed_holder_frees_the_lock` (does nothing when run by hand).
    #[test]
    #[ignore]
    fn hold_the_lock_until_killed() {
        let Some(d) = std::env::var_os("PLUME_TOOLS_TEST_HOLD") else { return };
        let _l = try_lock(Path::new(&d), "ffmpeg").unwrap().unwrap();
        std::thread::sleep(Duration::from_secs(60));
    }

    #[test]
    fn lines_are_read_back() {
        assert_eq!(parse("missing ffmpeg 120"), Some(Line::Missing { tool: "ffmpeg".into(), mb: 120 }));
        assert_eq!(parse("have yt-dlp"), Some(Line::Have("yt-dlp".into())));
        assert_eq!(parse("wait ffmpeg\r"), Some(Line::Wait("ffmpeg".into())));
        assert_eq!(parse("get ffmpeg 45"), Some(Line::Get { tool: "ffmpeg".into(), percent: 45 }));
        assert_eq!(parse("get ffmpeg 450"), Some(Line::Get { tool: "ffmpeg".into(), percent: 100 }));
        assert_eq!(parse("done ffmpeg"), Some(Line::Done("ffmpeg".into())));
        assert_eq!(
            parse("fail ffmpeg net cannot reach the download server"),
            Some(Line::Fail { tool: "ffmpeg".into(), kind: "net".into(), message: "cannot reach the download server".into() })
        );
        for bad in ["", "get ffmpeg", "get ffmpeg x", "missing ffmpeg", "hello ffmpeg", "fail ffmpeg"] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn the_command_reuses_fetches_and_reports() {
        use std::sync::atomic::AtomicU32;
        let d = fresh("cmd");
        let a_here = AtomicBool::new(true);
        let b_here = AtomicBool::new(false);
        let fetched = AtomicU32::new(0);
        let a_present = || a_here.load(Ordering::SeqCst);
        let b_present = || b_here.load(Ordering::SeqCst);
        let never = |_: &mut dyn FnMut(f32)| -> Result<(), Fail> { panic!("a tool that is there is never fetched") };
        let fetch_b = |p: &mut dyn FnMut(f32)| {
            // the app's own install path takes the lock again: it goes through
            assert!(try_lock(&d, "b").unwrap().is_some());
            p(0.5);
            p(1.0);
            fetched.fetch_add(1, Ordering::SeqCst);
            b_here.store(true, Ordering::SeqCst);
            Ok(())
        };
        let tools = [Tool { name: "a", mb: 1, present: &a_present, fetch: &never }, Tool { name: "b", mb: 2, present: &b_present, fetch: &fetch_b }];
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(command(&args(&["file.mp4"]), &d, &tools), None);
        assert_eq!(command(&args(&["--install-tools", "--check"]), &d, &tools), Some(EXIT_MISSING));
        assert_eq!(command(&args(&["--install-tools"]), &d, &tools), Some(EXIT_DONE));
        assert_eq!(fetched.load(Ordering::SeqCst), 1);
        assert_eq!(command(&args(&["--INSTALL-TOOLS", "--check"]), &d, &tools), Some(EXIT_DONE));
        assert_eq!(command(&args(&["--install-tools"]), &d, &tools), Some(EXIT_DONE));
        assert_eq!(fetched.load(Ordering::SeqCst), 1, "fetched once");
        // a failure gives its code; the next tool is still tried
        let c_present = || false;
        let fail_c = |_: &mut dyn FnMut(f32)| Err(Fail::Check("not the expected file".into()));
        b_here.store(false, Ordering::SeqCst);
        let tools = [Tool { name: "c", mb: 1, present: &c_present, fetch: &fail_c }, Tool { name: "b", mb: 2, present: &b_present, fetch: &fetch_b }];
        assert_eq!(command(&args(&["--install-tools"]), &d, &tools), Some(EXIT_CHECK));
        assert_eq!(fetched.load(Ordering::SeqCst), 2);
        let _ = std::fs::remove_dir_all(&d);
    }
}
