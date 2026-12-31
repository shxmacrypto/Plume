//! FFmpeg and yt-dlp, shared by Plume Music, Convert, Cut and Web in %LOCALAPPDATA%\Plume\tools: what those apps
//! share about fetching them. The addresses and checksums stay in each app (they are compared by a test in Plume
//! Convert's tools.rs); this module keeps two programs from fetching the same tool at once, and runs the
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
//!
//! [`renew`] puts a pinned program (FFmpeg, the JavaScript runtime of yt-dlp) in place of an older copy, while the apps
//! go on using that one.

use std::{
    cell::RefCell,
    fs::File,
    io::{self, Read, Write},
    os::windows::{fs::OpenOptionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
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
    made: Option<PathBuf>,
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

// ───────────────────────── a pinned program, renewed ─────────────────────────

/// Programs of the tools folder that come from one pinned download.
pub struct Pinned<'a> {
    /// The name of its lock and of its files here: "ffmpeg", "quickjs".
    pub tool: &'a str,
    /// The programs, the first one run (with `check`) before anything is replaced.
    pub names: &'a [&'a str],
    pub check: &'a [&'a str],
    /// The file that says where they came from: it holds `sha256`.
    pub mark: &'a str,
    pub url: &'a str,
    pub sha256: &'a str,
    /// The SHA-256 of the ones pinned before this one. Any other in the mark was written by a later Plume: left alone
    /// (two apps of two versions would each put their own back, 120 MB every time).
    pub older: &'a [&'a str],
}

/// The JavaScript runtime yt-dlp may need for YouTube (`--js-runtimes quickjs:<path>`): QuickJS-NG 0.19.0, MIT, one
/// program of 2 MB. The SHA-256 is the "digest" GitHub states for the file of that release (read 2026-12-28). Later
/// version: change the address and the SHA-256 together.
pub const QUICKJS: Pinned<'static> = Pinned {
    tool: "quickjs",
    names: &["qjs.exe"],
    check: &["--version"],
    mark: "quickjs.pinned",
    url: "https://github.com/quickjs-ng/quickjs/releases/download/v0.19.0/qjs-windows-x86_64.exe",
    sha256: "b1315b129faab4fd7fa466946289f33446917476e86cbb5ad523124318e6628c",
    older: &[],
};

/// A renewal that failed is not tried again before this (FFmpeg is 120 MB).
const AGAIN: Duration = Duration::from_secs(86_400);
/// A download that failed sooner than this reached nobody: tried again at the next occasion.
const REACHED: Duration = Duration::from_secs(5);

impl Pinned<'_> {
    /// The programs of `dir` are all there, and are the pinned ones.
    pub fn current(&self, dir: &Path) -> bool {
        self.from(dir).is_some_and(|m| m.eq_ignore_ascii_case(self.sha256))
    }
    /// They are all there, and the mark says they are neither these nor older ones.
    fn later(&self, dir: &Path) -> bool {
        self.from(dir).is_some_and(|m| !m.is_empty() && !m.eq_ignore_ascii_case(self.sha256) && !self.older.iter().any(|o| m.eq_ignore_ascii_case(o)))
    }
    /// What the mark says, when they are all there.
    fn from(&self, dir: &Path) -> Option<String> {
        self.names.iter().all(|n| dir.join(n).is_file()).then(|| std::fs::read_to_string(dir.join(self.mark)).ok()).flatten().map(|m| m.trim().to_string())
    }
}

/// Writes the programs of a download in a folder.
pub type Unpack<'a> = &'a dyn Fn(&[u8], &Path) -> Result<(), String>;

/// Puts the pinned programs in `dir` when they are missing or came from elsewhere (an older Plume): downloaded,
/// checked, run once, and only then put in place. Until that moment the older ones are used, and a program that runs
/// goes on to its end. Nothing on a metered connection, and one try a day at most when it fails. Blocking: on a thread
/// of its own. True: they were just put in place.
///
/// `download`: the bytes at an address. `unpack`: writes the programs of these bytes in this folder.
pub fn renew(dir: &Path, p: &Pinned, download: &mut dyn FnMut(&str) -> Result<Vec<u8>, String>, unpack: Unpack) -> Result<bool, Fail> {
    let stamp = dir.join(format!("{}.tried", p.tool));
    let lately = || std::fs::metadata(&stamp).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|e| e < AGAIN);
    if p.current(dir) || p.later(dir) || lately() || metered() {
        return Ok(false);
    }
    let _lock = lock(dir, p.tool, &mut || {}).map_err(disk)?;
    // (another program did it meanwhile, or failed)
    if p.current(dir) || p.later(dir) || lately() {
        return Ok(false);
    }
    // (a dated content: rewriting an empty file with nothing leaves its time as it was)
    let _ = std::fs::write(&stamp, format!("{:?}", std::time::SystemTime::now()));
    let begun = Instant::now();
    let data = download(p.url).map_err(|e| {
        if begun.elapsed() < REACHED {
            let _ = std::fs::remove_file(&stamp);
        }
        Fail::Net(e)
    })?;
    if !crate::sha256_hex(&data).eq_ignore_ascii_case(p.sha256) {
        return Err(Fail::Check("not the expected file".into()));
    }
    let _writing = writing();
    let part = dir.join(format!("{}.part", p.tool));
    let _ = std::fs::remove_dir_all(&part);
    let r = std::fs::create_dir_all(&part)
        .map_err(disk)
        .and_then(|()| unpack(&data, &part).map_err(Fail::Disk))
        .and_then(|()| if runs(&part, p) { Ok(()) } else { Err(Fail::Other(format!("{}: the new one does not run here", p.tool))) })
        .and_then(|()| swap(dir, &part, p).map_err(disk));
    let _ = std::fs::remove_dir_all(&part);
    sweep(dir, p);
    r?;
    let _ = std::fs::remove_file(&stamp);
    Ok(true)
}

/// All of them are there and the first one runs (the antivirus looks at it now, not at the first use).
fn runs(part: &Path, p: &Pinned) -> bool {
    const NO_WINDOW: u32 = 0x0800_0000;
    p.names.iter().all(|n| part.join(n).is_file())
        && Command::new(part.join(p.names[0]))
            .args(p.check)
            .creation_flags(NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
}

/// The programs of `part` take the place of those of `dir`, all or none. Windows lets a running program be renamed (not
/// deleted): the older ones step aside, and go away once nobody runs them (`sweep`).
fn swap(dir: &Path, part: &Path, p: &Pinned) -> io::Result<()> {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    let aside = |n: &str| dir.join(format!("{n}.old-{stamp}"));
    // (from here on they are not known as pinned, until all are)
    let _ = std::fs::remove_file(dir.join(p.mark));
    let mut done: Vec<(&str, bool)> = Vec::new();
    let r = p.names.iter().try_for_each(|n| {
        let had = dir.join(n).is_file();
        if had {
            std::fs::rename(dir.join(n), aside(n))?;
        }
        done.push((n, had));
        std::fs::rename(part.join(n), dir.join(n))
    });
    if let Err(e) = r {
        for (n, had) in done {
            let _ = std::fs::rename(dir.join(n), part.join(n));
            if had {
                let _ = std::fs::rename(aside(n), dir.join(n));
            }
        }
        return Err(e);
    }
    std::fs::write(dir.join(p.mark), p.sha256)
}

/// Deletes the older programs that stepped aside, those nobody runs any more.
fn sweep(dir: &Path, p: &Pinned) {
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        if p.names.iter().any(|n| name.strip_prefix(n).is_some_and(|r| r.starts_with(".old-"))) {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

/// This PC is on a connection paid by the amount, over its plan, or roaming (not known: no).
pub fn metered() -> bool {
    use windows::Win32::{
        Networking::NetworkListManager::{INetworkCostManager, NetworkListManager},
        System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
    };
    unsafe {
        // (without it Windows refuses the question; on a thread that has it already, nothing happens)
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(m) = CoCreateInstance::<_, INetworkCostManager>(&NetworkListManager, None, CLSCTX_ALL) else { return false };
        let mut cost = 0u32;
        // fixed (2), variable (4), over its limit (0x10000), roaming (0x40000)
        m.GetCost(&mut cost, std::ptr::null()).is_ok() && cost & (0x2 | 0x4 | 0x1_0000 | 0x4_0000) != 0
    }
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

    /// A program that runs and ends well, as the pinned one of a test.
    fn a_program() -> Vec<u8> {
        std::fs::read(Path::new(&std::env::var_os("SystemRoot").unwrap()).join(r"System32\hostname.exe")).unwrap()
    }

    fn files(d: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }

    /// An older program of the folder, running: it goes on, the new one takes its place, and it goes away later.
    #[test]
    fn an_older_program_is_replaced_even_while_it_runs() {
        let d = fresh("renew");
        std::fs::create_dir_all(&d).unwrap();
        let ping = Path::new(&std::env::var_os("SystemRoot").unwrap()).join(r"System32\ping.exe");
        std::fs::copy(ping, d.join("a.exe")).unwrap();
        std::fs::write(d.join("b.exe"), b"older").unwrap();
        let mut running = Command::new(d.join("a.exe")).args(["-n", "30", "127.0.0.1"]).creation_flags(0x0800_0000).stdout(Stdio::null()).spawn().unwrap();
        let data = a_program();
        let sum = crate::sha256_hex(&data);
        let p = Pinned { tool: "thing", names: &["a.exe", "b.exe"], check: &[], mark: "thing.pinned", url: "u", sha256: &sum, older: &["0a"] };
        let unpack = |b: &[u8], to: &Path| ["a.exe", "b.exe"].iter().try_for_each(|n| std::fs::write(to.join(n), b).map_err(|e| e.to_string()));
        let asked = std::cell::Cell::new(0);
        let mut get = |_: &str| {
            asked.set(asked.get() + 1);
            // (while it comes, the older one is still there to be used)
            assert_eq!(std::fs::read(d.join("b.exe")).unwrap(), b"older");
            Ok(data.clone())
        };
        assert!(!p.current(&d));
        assert_eq!(renew(&d, &p, &mut get, &unpack), Ok(true));
        assert!(p.current(&d) && std::fs::read(d.join("a.exe")).unwrap() == data);
        assert!(running.try_wait().unwrap().is_none(), "the one that ran goes on");
        assert_eq!(files(&d).len(), 4, "{:?}", files(&d));
        running.kill().unwrap();
        let _ = running.wait();
        // there: nothing is asked again
        assert_eq!(renew(&d, &p, &mut get, &unpack), Ok(false));
        // put there by a later Plume: left alone; by an earlier one: replaced
        std::fs::write(d.join("thing.pinned"), "ff").unwrap();
        assert_eq!(renew(&d, &p, &mut get, &unpack), Ok(false));
        assert_eq!(asked.get(), 1);
        std::fs::write(d.join("thing.pinned"), "0A").unwrap();
        std::fs::write(d.join("b.exe"), b"older").unwrap();
        assert_eq!(renew(&d, &p, &mut get, &unpack), Ok(true));
        assert_eq!(asked.get(), 2);
        sweep(&d, &p);
        assert_eq!(files(&d), ["a.exe", "b.exe", "thing.pinned"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Not the expected bytes, a program that does not run, a line that is cut: what was there stays, whole.
    #[test]
    fn a_renewal_that_fails_changes_nothing() {
        let data = a_program();
        let sum = crate::sha256_hex(&data);
        let bad = b"MZ not a program".to_vec();
        let bad_sum = crate::sha256_hex(&bad);
        let unpack = |b: &[u8], to: &Path| std::fs::write(to.join("a.exe"), b).map_err(|e| e.to_string());
        let cases: [(&str, Vec<u8>, &str); 3] = [("another", bad.clone(), &sum), ("broken", bad, &bad_sum), ("half", data, &sum)];
        for (what, bytes, sha256) in cases {
            let d = fresh(what);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("a.exe"), b"older").unwrap();
            // ("half": one of the two programs is not in the archive)
            let names: &[&str] = if what == "half" { &["a.exe", "b.exe"] } else { &["a.exe"] };
            let p = Pinned { tool: "thing", names, check: &[], mark: "thing.pinned", url: "u", sha256, older: &[] };
            let mut asked = 0;
            for _ in 0..2 {
                let r = renew(
                    &d,
                    &p,
                    &mut |_| {
                        asked += 1;
                        Ok(bytes.clone())
                    },
                    &unpack,
                );
                assert!(if asked == 1 && !matches!(r, Ok(false)) { r.is_err() } else { r == Ok(false) }, "{what}: {r:?}");
            }
            assert_eq!((asked, files(&d)), (1, vec!["a.exe".to_string(), "thing.tried".into()]), "{what}: once a day");
            assert_eq!(std::fs::read(d.join("a.exe")).unwrap(), b"older");
            let _ = std::fs::remove_dir_all(&d);
        }
        // nobody there: tried again next time
        let d = fresh("offline");
        let p = Pinned { tool: "thing", names: &["a.exe"], check: &[], mark: "thing.pinned", url: "u", sha256: &sum, older: &[] };
        for _ in 0..2 {
            assert_eq!(renew(&d, &p, &mut |_| Err("no line".into()), &unpack), Err(Fail::Net("no line".into())));
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The real one, once, by hand: `cargo test -p plume-update the_real_quickjs -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn the_real_quickjs() {
        let d = fresh("quickjs");
        let r = renew(&d, &QUICKJS, &mut |u| crate::http_get(u), &|b, to| std::fs::write(to.join("qjs.exe"), b).map_err(|e| e.to_string()));
        println!("{r:?} {:?}", files(&d));
        assert!(r == Ok(true) && QUICKJS.current(&d));
        let _ = std::fs::remove_dir_all(&d);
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
