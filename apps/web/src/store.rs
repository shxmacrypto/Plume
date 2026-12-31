//! The browser's own files (%LOCALAPPDATA%\Plume): read and written so that nothing the person had is ever lost.
//!
//! - A file that is there but cannot be read (another program holds it, a disk error) is not an empty one: it is read
//!   again for a moment, then left alone for the whole session (nothing is written over it).
//! - A file whose content is damaged is set aside as `<name>.broken.<ext>` before a new one is written.
//! - A write is whole or does not happen: `<name>.tmp`, flushed to the disk, then renamed.
//! - `plume.json` (favorites, history, tabs, settings) has a copy, `plume.bak`, taken from the last good one; it is
//!   written by its own thread, so a slow disk never holds the windows.

use serde_json::Value;
use std::{
    collections::HashSet,
    io::Write,
    path::{Path, PathBuf},
    sync::{Condvar, LazyLock, Mutex},
    time::{Duration, Instant},
};

/// What was found where a file is expected.
#[derive(Debug, PartialEq)]
pub enum Found<T> {
    /// no such file: a first start, or nothing kept yet
    Absent,
    Good(T),
    /// it was there but means nothing; it is now set aside
    Damaged,
    /// it is there and cannot be read now
    Held,
}

impl<T> Found<T> {
    pub fn good(self) -> Option<T> {
        match self {
            Found::Good(v) => Some(v),
            _ => None,
        }
    }
}

/// Files that could not be read this session: what this program has in memory does not replace them.
static FROZEN: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Default::default);

fn frozen() -> std::sync::MutexGuard<'static, HashSet<PathBuf>> {
    FROZEN.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn is_frozen(p: &Path) -> bool {
    frozen().contains(p)
}

/// The bytes of `p`, asked again for a little more than half a second when something holds it.
pub fn bytes(p: &Path) -> Found<Vec<u8>> {
    for i in 0..5 {
        match std::fs::read(p) {
            Ok(b) => return Found::Good(b),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Found::Absent,
            Err(_) if i < 4 => std::thread::sleep(Duration::from_millis(150)),
            Err(_) => {}
        }
    }
    Found::Held
}

pub fn parse(b: &[u8]) -> Option<Value> {
    serde_json::from_slice(b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b)).ok()
}

/// The JSON file `p`. Damaged, it is set aside; not readable, it is left alone until the next start.
pub fn json(p: &Path) -> Found<Value> {
    match bytes(p) {
        Found::Good(b) => match parse(&b) {
            Some(v) => {
                frozen().remove(p);
                Found::Good(v)
            }
            None => {
                if !set_aside(p) {
                    frozen().insert(p.to_path_buf());
                }
                Found::Damaged
            }
        },
        Found::Held => {
            frozen().insert(p.to_path_buf());
            Found::Held
        }
        _ => {
            frozen().remove(p);
            Found::Absent
        }
    }
}

/// `name.json` → `name.broken.json` (then `name.broken2.json`, `name.broken3.json`, the last one replaced).
pub fn aside(p: &Path, n: usize) -> PathBuf {
    let part = |s: Option<&std::ffi::OsStr>| s.map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let (stem, ext) = (part(p.file_stem()), part(p.extension()));
    let n = if n < 2 { String::new() } else { n.to_string() };
    p.with_file_name(format!("{stem}.broken{n}.{ext}"))
}
pub const ASIDE: usize = 3;

/// Renames a damaged file so that a new one can take its place. False: it is still there.
pub fn set_aside(p: &Path) -> bool {
    let to = (1..ASIDE).map(|n| aside(p, n)).find(|f| !f.exists()).unwrap_or_else(|| aside(p, ASIDE));
    std::fs::rename(p, to).is_ok()
}

/// Writes `p` entirely or not at all, on the disk when this returns true. Never over a file that could not be read.
pub fn write(p: &Path, data: &[u8]) -> bool {
    if is_frozen(p) {
        return false;
    }
    let tmp = p.with_extension("tmp");
    let put = || -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()
    };
    if put().is_ok() {
        // an antivirus or a backup may hold the old file for an instant
        for i in 0..5 {
            if std::fs::rename(&tmp, p).is_ok() {
                return true;
            }
            if i < 4 {
                std::thread::sleep(Duration::from_millis(60));
            }
        }
    }
    let _ = std::fs::remove_file(&tmp);
    false
}

/* ---------- plume.json ---------- */

/// How `plume.json` was read at the start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Origin {
    New,
    File,
    /// `plume.json` was damaged or gone: this is the copy kept next to it
    Backup,
    /// damaged, and no copy could be read
    Lost,
    Held,
}

pub fn backup_of(p: &Path) -> PathBuf {
    p.with_extension("bak")
}

/// The browser's state, from `plume.json` or from its copy.
pub fn state(p: &Path) -> (Value, Origin) {
    // (a file that says anything else than `{…}` was not written by Plume Web)
    let found = match json(p) {
        Found::Good(v) if !v.is_object() => {
            if !set_aside(p) {
                frozen().insert(p.to_path_buf());
            }
            Found::Damaged
        }
        f => f,
    };
    let copy = || bytes(&backup_of(p)).good().and_then(|b| parse(&b)).filter(Value::is_object);
    let none = || Value::Object(Default::default());
    match found {
        Found::Good(v) => (v, Origin::File),
        Found::Held => (none(), Origin::Held),
        Found::Damaged => copy().map_or_else(|| (none(), Origin::Lost), |v| (v, Origin::Backup)),
        Found::Absent => copy().map_or_else(|| (none(), Origin::New), |v| (v, Origin::Backup)),
    }
}

/// Between two copies of `plume.json`.
const BACKUP_EVERY: Duration = Duration::from_secs(12 * 3600);

#[derive(Default)]
struct Desk {
    next: Option<(PathBuf, Vec<u8>)>,
    /// the small files of `later`
    others: Vec<(PathBuf, Vec<u8>)>,
    last: Vec<u8>,
    copied: Option<Instant>,
    /// the next write goes into the copy too: something was erased on purpose, the copy must not keep it
    forget: bool,
    busy: bool,
    running: bool,
    failed: bool,
}

static DESK: LazyLock<(Mutex<Desk>, Condvar)> = LazyLock::new(Default::default);

fn desk() -> std::sync::MutexGuard<'static, Desk> {
    DESK.0.lock().unwrap_or_else(|e| e.into_inner())
}

/// Writes `plume.json` soon, on its own thread: only the latest state counts.
pub fn save_state(p: &Path, data: Vec<u8>) {
    let mut d = desk();
    if d.next.is_none() && !d.busy && !d.forget && !d.failed && d.last == data {
        return;
    }
    d.next = Some((p.to_path_buf(), data));
    wake(d);
}

/// Writes another file soon, on that same thread, after `plume.json`: for what nobody waits for.
pub fn later(p: &Path, data: Vec<u8>) {
    let mut d = desk();
    d.others.retain(|o| o.0 != p);
    d.others.push((p.to_path_buf(), data));
    wake(d);
}

fn wake(mut d: std::sync::MutexGuard<Desk>) {
    if !d.running {
        d.running = true;
        std::thread::spawn(writer);
    }
    DESK.1.notify_all();
}

/// The person erased something (history, browsing data): the copy of `plume.json` follows at the next save.
pub fn forget_backup() {
    desk().forget = true;
}

/// The last write of `plume.json` did not succeed (disk full, file held); not said of a file left alone on purpose.
pub fn failing() -> bool {
    desk().failed && frozen().is_empty()
}

/// Waits for the last state (and the files of `later`) to be on the disk, at most `limit`. False: it is not.
pub fn flush(limit: Duration) -> bool {
    let end = Instant::now() + limit;
    let mut d = desk();
    while d.next.is_some() || !d.others.is_empty() || d.busy {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return false;
        }
        d = DESK.1.wait_timeout(d, left).unwrap_or_else(|e| e.into_inner()).0;
    }
    !d.failed
}

fn writer() {
    let mut d = desk();
    loop {
        let Some((p, data)) = d.next.take() else {
            if let Some((p, data)) = d.others.pop() {
                d.busy = true;
                drop(d);
                write(&p, &data);
                d = desk();
                d.busy = false;
                DESK.1.notify_all();
                continue;
            }
            d = DESK.1.wait(d).unwrap_or_else(|e| e.into_inner());
            continue;
        };
        d.busy = true;
        let (forget, copy) = (std::mem::take(&mut d.forget), d.copied.is_none_or(|t| t.elapsed() >= BACKUP_EVERY));
        drop(d);
        // the copy is the file as it was before this write (it has been read or written whole)
        let copied = copy && !forget && !is_frozen(&p) && bytes(&p).good().filter(|b| parse(b).is_some()).is_some_and(|b| write(&backup_of(&p), &b));
        let ok = write(&p, &data);
        let forgot = forget && ok && write(&backup_of(&p), &data);
        d = desk();
        d.busy = false;
        d.failed = !ok;
        if copied || forgot {
            d.copied = Some(Instant::now());
        }
        d.forget |= forget && !forgot && !is_frozen(&p);
        if ok {
            d.last = data;
        }
        DESK.1.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json as j;
    use std::{fs, os::windows::fs::OpenOptionsExt};

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plume-store-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }
    /// Opened as an antivirus does: nobody else may read or replace it.
    fn hold(p: &Path) -> fs::File {
        fs::OpenOptions::new().read(true).share_mode(0).open(p).unwrap()
    }

    /// Held at the start: it used to count as empty, and the next save replaced the person's favorites.
    #[test]
    fn a_file_that_cannot_be_read_is_never_written_over() {
        let d = folder("held");
        let p = d.join("plume.json");
        fs::write(&p, r#"{"bookmarks":[1,2,3]}"#).unwrap();
        let h = hold(&p);
        assert_eq!(state(&p), (j!({}), Origin::Held));
        drop(h);
        assert!(!write(&p, b"{}"), "not over it, even once it is free");
        assert_eq!(fs::read_to_string(&p).unwrap(), r#"{"bookmarks":[1,2,3]}"#);
        // read again: it is used and written as usual
        assert_eq!(state(&p).1, Origin::File);
        assert!(write(&p, b"{}"));
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_damaged_file_is_set_aside_and_the_copy_is_used() {
        let d = folder("damaged");
        let p = d.join("plume.json");
        fs::write(&p, [0u8; 64]).unwrap(); // what a power cut leaves
        assert_eq!(state(&p), (j!({}), Origin::Lost));
        assert_eq!(fs::read(d.join("plume.broken.json")).unwrap(), [0u8; 64]);
        fs::write(backup_of(&p), r#"{"bookmarks":[7]}"#).unwrap();
        assert_eq!(state(&p), (j!({"bookmarks": [7]}), Origin::Backup), "the file is gone, the copy is there");
        for (i, bad) in ["", "[1]", "{\"a\":"].iter().enumerate() {
            fs::write(&p, bad).unwrap();
            assert_eq!(state(&p).1, Origin::Backup, "{bad}");
            assert!(!p.exists() && aside(&p, (i + 2).min(ASIDE)).exists());
        }
        assert!(write(&p, b"{}"), "a new file can take its place");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn absent_is_a_first_start() {
        let d = folder("absent");
        assert_eq!(state(&d.join("plume.json")), (j!({}), Origin::New));
        assert_eq!(json(&d.join("todo.json")), Found::Absent);
        fs::write(d.join("bom.json"), "\u{feff}{\"a\":1}").unwrap();
        assert_eq!(json(&d.join("bom.json")).good(), Some(j!({"a": 1})));
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_write_waits_for_a_reader_and_leaves_no_temporary_file() {
        let d = folder("busy");
        let p = d.join("a.json");
        fs::write(&p, "old").unwrap();
        let h = hold(&p);
        let q = p.clone();
        let t = std::thread::spawn(move || write(&q, b"new"));
        std::thread::sleep(Duration::from_millis(100));
        drop(h);
        assert!(t.join().unwrap());
        assert_eq!(fs::read_to_string(&p).unwrap(), "new");
        let h = hold(&p);
        assert!(!write(&p, b"never"));
        drop(h);
        assert_eq!(fs::read_to_string(&p).unwrap(), "new");
        assert!(!p.with_extension("tmp").exists());
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn the_state_is_written_apart_and_its_copy_follows() {
        let d = folder("desk");
        let p = d.join("plume.json");
        fs::write(&p, r#"{"v":0}"#).unwrap();
        for i in 1..=50 {
            save_state(&p, format!("{{\"v\":{i}}}").into_bytes());
        }
        assert!(flush(Duration::from_secs(10)));
        assert_eq!(fs::read_to_string(&p).unwrap(), r#"{"v":50}"#);
        assert_eq!(fs::read_to_string(backup_of(&p)).unwrap(), r#"{"v":0}"#, "the copy is what was there before");
        // the other files: the last content of each
        let q = d.join("stats.json");
        for i in 1..=50 {
            later(&q, i.to_string().into_bytes());
            later(&d.join("other.json"), b"1".to_vec());
        }
        assert!(flush(Duration::from_secs(10)));
        assert_eq!((fs::read_to_string(&q).unwrap(), fs::read_to_string(d.join("other.json")).unwrap()), ("50".into(), "1".into()));
        // erased on purpose: the copy does not keep it
        forget_backup();
        save_state(&p, br#"{"v":51}"#.to_vec());
        assert!(flush(Duration::from_secs(10)));
        assert_eq!(fs::read_to_string(backup_of(&p)).unwrap(), r#"{"v":51}"#);
        fs::remove_dir_all(&d).unwrap();
    }
}
