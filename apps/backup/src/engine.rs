//! The backup engine: files only, no window (of the Windows API, only the call that hides or shows a folder), so
//! every rule here is covered by the tests below.
//!
//! At the destination, each plan has its own folder:
//!
//! ```text
//! <destination>\Plume Backup\<plan>\
//!     versions\2026-11-11 14-30-05\<source>\…   one complete copy per run (versions mode); unchanged files are hard
//!                                              links to the previous run, so they take no extra space
//!     versions\2026-11-11 15-30-00.partial\     a run that was interrupted: the next run carries on from it
//!     current\<source>\…                        the copy kept identical to the sources (mirror mode)
//!     deleted\2026-11-11 15-30-00\<source>\…    files that disappeared from the sources, kept before any cleanup
//!     temp\                                     the files a run is writing (empty, and removed, after a run)
//! ```
//!
//! The rules that make it safe: the sources are only ever read; a source folder that is missing stops the run
//! (it is never read as "everything was deleted"); a folder that cannot be read keeps its previous copy; a file
//! removed from a source moves to `deleted` before the mirror is cleaned; files are written under a temporary name
//! and renamed once complete, so an interruption never leaves a half-written file under its real name.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

/// The folder created at the destination.
pub const ROOT: &str = "Plume Backup";
/// What a snapshot knows about itself (hidden from the restore view).
pub const META: &str = ".plume-backup.json";
/// In the plan's folder at the destination: which PC it belongs to (`Owner`).
pub const OWNER: &str = ".plume-backup-owner.json";
/// A file being written: renamed to its real name once complete.
const PART: &str = ".plume-part";
const PARTIAL: &str = ".partial";
/// A version (or a folder of removed files) being removed: renamed first, so that one half removed never passes for a
/// whole one. The next run finishes the work.
const GOING: &str = ".deleting";
/// The versions that making room never touches (`Plan::make_room`).
pub const KEPT: usize = 3;
/// In the plan's folder: held (no sharing) while a run works there, whoever started it.
const LOCK: &str = ".plume-backup.lock";
const VERSIONS: &str = "versions";
const CURRENT: &str = "current";
const DELETED: &str = "deleted";
/// The plan's folder for the files a run is writing (renamed into place once complete). Only the files of this
/// folder are ever taken for leftovers of a run cut short: a file of the sources may have any name, `*.plume-part`
/// included, and is backed up like any other.
const SCRATCH: &str = "temp";
/// Why a file was left out when the drive cannot hold one of its size (translated where it is shown).
pub const TOO_BIG: &str = "Too big for this drive.";
/// FILE_ATTRIBUTE_HIDDEN: kept on the copies and given back by a restore.
const HIDDEN: u32 = 0x2;
/// The longest name of one file or folder that Windows accepts (UTF-16 units).
const NAME_MAX: usize = 255;

/// Temporary files skipped when "Skip temporary files" is on.
pub const TEMP: &[&str] = &[
    "*.tmp",
    "*.temp",
    "~$*",
    "*.crdownload",
    "*.part",
    "*.partial",
    "*.swp",
    "Thumbs.db",
    "desktop.ini",
    ".DS_Store",
    "$RECYCLE.BIN",
    "System Volume Information",
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// A dated copy per run, unchanged files shared between them.
    #[default]
    Versions,
    /// One copy kept identical to the sources.
    Mirror,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Schedule {
    /// Only with "Back up now".
    Manual,
    Hourly,
    #[default]
    Daily,
    /// When the destination drive is plugged in.
    Plug,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Plan {
    pub id: u64,
    pub name: String,
    /// The plan's folder at the destination (set once, so renaming the plan keeps its backups).
    pub folder: String,
    pub sources: Vec<PathBuf>,
    pub dest: PathBuf,
    /// Serial number of the destination's volume: a USB drive is found again when Windows gives it another letter.
    pub dest_serial: Option<u32>,
    pub schedule: Schedule,
    /// Daily: from this hour (0 to 23).
    pub hour: u8,
    pub mode: Mode,
    /// Versions kept (0: no limit by number).
    pub keep_versions: u32,
    /// Days kept (0: no limit by age). The newest version is always kept.
    pub keep_days: u32,
    /// Days the files removed from the sources are kept (0: forever).
    pub deleted_days: u32,
    /// Versions mode, when the destination is full: the oldest versions go, one at a time, until the files fit
    /// (`KEPT` always stay). Off unless the person asked for it.
    pub make_room: bool,
    /// Patterns to leave out: `*.iso`, `node_modules`, `Downloads/Big/*`.
    pub excludes: Vec<String>,
    pub skip_temp: bool,
    /// Read each copied file back and compare it with the source.
    pub verify: bool,
    pub paused: bool,
}

impl Default for Plan {
    fn default() -> Self {
        Plan {
            id: 0,
            name: String::new(),
            folder: String::new(),
            sources: Vec::new(),
            dest: PathBuf::new(),
            dest_serial: None,
            schedule: Schedule::Daily,
            hour: 12,
            mode: Mode::Versions,
            keep_versions: 30,
            keep_days: 0,
            deleted_days: 90,
            make_room: false,
            excludes: Vec::new(),
            skip_temp: true,
            verify: false,
            paused: false,
        }
    }
}

impl Plan {
    /// The plan's folder at a destination.
    pub fn root(&self, dest: &Path) -> PathBuf {
        let folder = if self.folder.is_empty() { safe_name(&self.name) } else { self.folder.clone() };
        dest.join(ROOT).join(folder)
    }
}

/// A name usable as a folder name.
pub fn safe_name(s: &str) -> String {
    let out: String = s.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect();
    let out = out.trim().trim_end_matches('.').trim().to_string();
    if out.is_empty() { "Backup".into() } else { out }
}

/// The folder name of each source inside a snapshot: the one it had in the last run (`known`: `Meta::sources`), so that
/// taking a source out of the plan never moves another one into its folder; otherwise the source's own name, numbered
/// when two share it.
pub fn source_keys(sources: &[PathBuf], known: &[(String, PathBuf)]) -> Vec<String> {
    let mut used: Vec<String> = Vec::new();
    let had: Vec<Option<String>> = sources
        .iter()
        .map(|p| {
            // (the names come from a file at the destination: only plain ones, each once)
            let (key, _) = known.iter().find(|(k, from)| folder_key(from) == folder_key(p) && *k == safe_name(k) && k != META)?;
            if used.iter().any(|u| u.eq_ignore_ascii_case(key)) {
                return None;
            }
            used.push(key.clone());
            Some(key.clone())
        })
        .collect();
    sources
        .iter()
        .zip(had)
        .map(|(p, had)| {
            if let Some(key) = had {
                return key;
            }
            let base = match p.file_name() {
                Some(n) => safe_name(&n.to_string_lossy()),
                // a whole drive: "C"
                None => safe_name(p.to_string_lossy().trim_end_matches(['\\', '/', ':'])),
            };
            let mut key = base.clone();
            let mut n = 2;
            while used.iter().any(|u| u.eq_ignore_ascii_case(&key)) {
                key = format!("{base} ({n})");
                n += 1;
            }
            used.push(key.clone());
            key
        })
        .collect()
}

// ───────────────────────── problems, progress, report ─────────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fail {
    /// Asked to stop: what was done is kept and the next run carries on.
    Stopped,
    NoSources,
    NoDest,
    /// The destination is not there (drive unplugged, share offline).
    DestMissing,
    /// A source folder is missing: nothing is touched.
    SourceMissing(PathBuf),
    /// The destination is inside a source, or a source inside the destination.
    Overlap,
    DestFull,
    /// A link or junction in the backup folder, where only real folders should be.
    Link(PathBuf),
    /// The plan's folder at the destination belongs to another PC (two PCs, one drive, the same plan name).
    OtherPc,
    Io(String),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Scanning,
    Copying,
    Cleaning,
}

#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub phase: Phase,
    pub done: u64,
    pub total: u64,
    pub bytes_done: u64,
    pub bytes_total: u64,
    pub current: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Report {
    pub stamp: String,
    pub files: u64,
    /// Written from the sources.
    pub copied: u64,
    /// Shared with the previous version (hard link) or copied from it.
    pub linked: u64,
    pub unchanged: u64,
    /// Removed from the sources since last time: kept in `deleted`.
    pub removed: u64,
    pub bytes: u64,
    pub verified: u64,
    /// Old versions removed by the retention rules.
    pub pruned: u64,
    /// Versions the rules still kept, removed because the destination was full (`Plan::make_room`).
    pub room: u64,
    /// The run carried on from an interrupted one.
    pub resumed: bool,
    /// Files that could not be backed up: (path, reason).
    pub errors: Vec<(String, String)>,
}

/// What a snapshot folder knows about itself.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Meta {
    pub plan: String,
    pub stamp: String,
    /// Unix time of the run.
    pub time: u64,
    /// Each source's folder in the snapshot and where it came from.
    pub sources: Vec<(String, PathBuf)>,
    pub files: u64,
    pub bytes: u64,
    pub complete: bool,
    /// A versions run not finished yet: the folder of `deleted` it fills, so that the run that carries on fills that
    /// same folder. (Absent from finished snapshots, which read exactly as before.)
    #[serde(skip_serializing_if = "String::is_empty")]
    pub deleted: String,
    /// What the run changed: files written, files gone from the sources. Absent when it is not known (a version made
    /// before 2.0, a run that carried on from an interrupted one).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed: Option<u64>,
}

pub fn unix(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn now() -> u64 {
    unix(SystemTime::now())
}

fn is_full(e: &io::Error) -> bool {
    // 112 ERROR_DISK_FULL, 39 ERROR_HANDLE_DISK_FULL
    matches!(e.raw_os_error(), Some(112 | 39)) || e.kind() == io::ErrorKind::StorageFull
}

fn io_fail(e: io::Error) -> Fail {
    if is_full(&e) { Fail::DestFull } else { Fail::Io(e.to_string()) }
}

// ───────────────────────── patterns ─────────────────────────

/// `*` and `?` wildcards, without regard to case.
pub fn glob(pat: &str, s: &str) -> bool {
    let p: Vec<char> = pat.to_lowercase().chars().collect();
    let s: Vec<char> = s.to_lowercase().chars().collect();
    let (mut i, mut j) = (0, 0);
    let (mut star, mut mark) = (None, 0);
    while j < s.len() {
        if i < p.len() && (p[i] == '?' || p[i] == s[j]) {
            i += 1;
            j += 1;
        } else if i < p.len() && p[i] == '*' {
            star = Some(i);
            mark = j;
            i += 1;
        } else if let Some(st) = star {
            i = st + 1;
            mark += 1;
            j = mark;
        } else {
            return false;
        }
    }
    while i < p.len() && p[i] == '*' {
        i += 1;
    }
    i == p.len()
}

/// Splits what the user typed (commas, semicolons or new lines) into patterns.
pub fn parse_patterns(s: &str) -> Vec<String> {
    s.split([',', ';', '\n']).map(|p| p.trim().replace('\\', "/")).filter(|p| !p.is_empty()).collect()
}

struct Excludes {
    names: Vec<String>,
    paths: Vec<String>,
}

impl Excludes {
    fn new(plan: &Plan) -> Excludes {
        let mut names = Vec::new();
        let mut paths = Vec::new();
        let temp = if plan.skip_temp { TEMP } else { &[] };
        for p in plan.excludes.iter().map(|p| p.trim().replace('\\', "/")).chain(temp.iter().map(|s| s.to_string())) {
            let p = p.trim_end_matches('/').to_string();
            if p.is_empty() {
                continue;
            }
            if p.contains('/') { paths.push(p.trim_start_matches('/').to_string()) } else { names.push(p) }
        }
        Excludes { names, paths }
    }
    /// `rel`: the path inside the source, with `/`.
    fn hit(&self, name: &str, rel: &str) -> bool {
        name == META || self.names.iter().any(|p| glob(p, name)) || self.paths.iter().any(|p| glob(p, rel))
    }
}

// ───────────────────────── reading the sources ─────────────────────────

#[derive(Clone, Debug)]
struct Item {
    /// Path inside the snapshot (`<source key>\…`).
    rel: PathBuf,
    src: PathBuf,
    size: u64,
    mtime: SystemTime,
    hidden: bool,
}

#[derive(Default)]
struct Scan {
    files: Vec<Item>,
    dirs: Vec<PathBuf>,
    /// The hidden ones among `dirs` (lower case, `/`); a source's own folder is never in it.
    hidden_dirs: HashSet<String>,
    /// Folders that could not be read (lower case, `/`): what they held is kept as it was.
    unreadable: Vec<String>,
    errors: Vec<(String, String)>,
}

fn norm(rel: &Path) -> String {
    rel.to_string_lossy().replace('\\', "/").to_lowercase()
}

fn under(n: &str, dirs: &[String]) -> bool {
    dirs.iter().any(|d| n.starts_with(d.as_str()) && n.as_bytes().get(d.len()) == Some(&b'/'))
}

fn scan(plan: &Plan, keys: &[String], stop: &AtomicBool) -> Result<Scan, Fail> {
    let ex = Excludes::new(plan);
    let mut out = Scan::default();
    for (src, key) in plan.sources.iter().zip(keys) {
        if !src.is_dir() {
            return Err(Fail::SourceMissing(src.clone()));
        }
        out.dirs.push(PathBuf::from(key));
        let mut stack = vec![(src.clone(), PathBuf::from(key), String::new())];
        while let Some((dir, rel, inner)) = stack.pop() {
            if stop.load(Ordering::Relaxed) {
                return Err(Fail::Stopped);
            }
            let rd = match fs::read_dir(&dir) {
                Ok(rd) => rd,
                Err(e) => {
                    if dir == *src {
                        return Err(Fail::SourceMissing(src.clone()));
                    }
                    out.unreadable.push(norm(&rel));
                    out.errors.push((dir.display().to_string(), e.to_string()));
                    continue;
                }
            };
            for entry in rd {
                let entry = match entry {
                    Ok(e) => e,
                    Err(e) => {
                        // (Windows answers the same to every further question, a drive pulled out for one)
                        out.unreadable.push(norm(&rel));
                        out.errors.push((dir.display().to_string(), e.to_string()));
                        break;
                    }
                };
                let name = entry.file_name().to_string_lossy().into_owned();
                let inner_rel = if inner.is_empty() { name.clone() } else { format!("{inner}/{name}") };
                if ex.hit(&name, &inner_rel) {
                    continue;
                }
                let Ok(ft) = entry.file_type() else { continue };
                // links and junctions are not followed: they would loop or leave the source
                if ft.is_symlink() {
                    continue;
                }
                let r = rel.join(&name);
                if ft.is_dir() {
                    if entry.metadata().is_ok_and(|m| hidden(&m)) {
                        out.hidden_dirs.insert(norm(&r));
                    }
                    out.dirs.push(r.clone());
                    stack.push((entry.path(), r, inner_rel));
                } else if ft.is_file() {
                    match entry.metadata() {
                        Ok(md) => {
                            out.files.push(Item { rel: r, src: entry.path(), size: md.len(), mtime: md.modified().unwrap_or(UNIX_EPOCH), hidden: hidden(&md) })
                        }
                        Err(e) => out.errors.push((entry.path().display().to_string(), e.to_string())),
                    }
                }
            }
        }
    }
    out.files.sort_by(|a, b| a.rel.cmp(&b.rel));
    Ok(out)
}

/// What a folder holds, as far as it can be read. (After an error Windows answers the same to every further question, a
/// drive pulled out for one: asking on would never end.)
fn entries(dir: impl AsRef<Path>) -> impl Iterator<Item = fs::DirEntry> {
    fs::read_dir(dir).into_iter().flatten().map_while(Result::ok)
}

/// Folders under a snapshot folder, at any depth (links are not followed): paths inside it.
fn dirs_under(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![(root.to_path_buf(), PathBuf::new())];
    while let Some((dir, rel)) = stack.pop() {
        for e in entries(&dir) {
            if e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink()) {
                let r = rel.join(e.file_name());
                out.push(r.clone());
                stack.push((e.path(), r));
            }
        }
    }
    out
}

/// Files under a snapshot folder: (path inside it, size). Only reads.
fn files_under(root: &Path) -> Vec<(PathBuf, u64)> {
    walk(root).0
}

/// The same, with what could not be read there (path, reason): a restore reads the backup through it, and says it.
type Unread = Vec<(String, String)>;
fn walk(root: &Path) -> (Vec<(PathBuf, u64)>, Unread) {
    let mut out = Vec::new();
    let mut unread = Unread::new();
    let mut stack = vec![(root.to_path_buf(), PathBuf::new())];
    while let Some((dir, rel)) = stack.pop() {
        let rd = match fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(e) => {
                unread.push((dir.display().to_string(), e.to_string()));
                continue;
            }
        };
        for e in rd {
            let (e, ft) = match e.and_then(|e| e.file_type().map(|t| (e, t))) {
                Ok(x) => x,
                Err(e) => {
                    // (Windows answers the same to every further question)
                    unread.push((dir.display().to_string(), e.to_string()));
                    break;
                }
            };
            let name = e.file_name();
            if ft.is_symlink() || (rel.as_os_str().is_empty() && name == META) {
                continue;
            }
            if ft.is_dir() {
                stack.push((e.path(), rel.join(&name)));
            } else if ft.is_file() {
                out.push((rel.join(&name), e.metadata().map(|m| m.len()).unwrap_or(0)));
            }
        }
    }
    (out, unread)
}

// ───────────────────────── files ─────────────────────────

fn hidden(md: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    md.file_attributes() & HIDDEN != 0
}

/// Hides or shows a folder made by a run or a restore (a file gets its attribute when it is created).
fn set_hidden(dir: &Path, on: bool) {
    use std::os::windows::fs::MetadataExt;
    use windows::{
        Win32::Storage::FileSystem::{FILE_FLAGS_AND_ATTRIBUTES, SetFileAttributesW},
        core::HSTRING,
    };
    // (a link is not a folder here: it is never changed)
    let Ok(md) = fs::symlink_metadata(dir) else { return };
    if !md.is_dir() || hidden(&md) == on {
        return;
    }
    // the attributes SetFileAttributesW takes: read-only, hidden, system, archive, temporary, offline, not indexed
    let keep = md.file_attributes() & 0x3127;
    let a = if on { keep | HIDDEN } else { keep & !HIDDEN };
    // (0x80: FILE_ATTRIBUTE_NORMAL, for none)
    unsafe {
        let _ = SetFileAttributesW(&HSTRING::from(dir), FILE_FLAGS_AND_ATTRIBUTES(if a == 0 { 0x80 } else { a }));
    }
}

/// SHA-256 of a file.
pub fn hash_file(p: &Path, stop: &AtomicBool) -> io::Result<[u8; 32]> {
    let mut f = fs::File::open(p)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "stopped"));
        }
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().into())
}

/// How far a drive that is not NTFS may put a date (FAT32: two seconds; exFAT: ten milliseconds).
const COARSE: std::time::Duration = std::time::Duration::from_secs(2);

enum Same {
    Yes,
    No,
    /// Same size and content, another date: the copy only needs the date.
    YesButDate,
}

/// Is the copy `dst` the same as the source? Size and date; when only the date differs, the content decides.
/// `hide`: whether the copy must be hidden too (None: the attribute does not count). `coarse`: the drive of the copy
/// rounds the dates (`sys::coarse_dates`), two seconds apart is the same date.
fn same(src: &Path, size: u64, mtime: SystemTime, hide: Option<bool>, dst: &Path, coarse: bool, stop: &AtomicBool) -> Same {
    let Ok(md) = fs::metadata(dst) else { return Same::No };
    if !md.is_file() || md.len() != size || hide.is_some_and(|h| hidden(&md) != h) {
        return Same::No;
    }
    if md.modified().is_ok_and(|t| t == mtime || coarse && t.duration_since(mtime).unwrap_or_else(|e| e.duration()) <= COARSE) {
        return Same::Yes;
    }
    match (hash_file(src, stop), hash_file(dst, stop)) {
        (Ok(a), Ok(b)) if a == b => Same::YesButDate,
        _ => Same::No,
    }
}

/// A temporary name next to `dst`; `n` > 0 when the plain one is taken.
fn part_of(dst: &Path, n: u32) -> PathBuf {
    let name = dst.file_name().unwrap_or_default();
    let mut part = name.to_os_string();
    part.push(PART);
    if n > 0 || part.to_string_lossy().encode_utf16().count() > NAME_MAX {
        // taken, or a long name: a short name of its own
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in name.as_encoded_bytes() {
            h = (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3);
        }
        part = format!("~{h:016x}-{n}{PART}").into();
    }
    dst.with_file_name(part)
}

/// A new temporary file for `dst`, under a name no file has: in `tmp`, the run's own folder at the destination, or
/// (None, a restore) next to `dst`. A file that is there already, whatever its name, is never opened.
fn new_part(dst: &Path, tmp: Option<&Path>, hide: bool) -> io::Result<(PathBuf, fs::File)> {
    use std::os::windows::fs::OpenOptionsExt;
    let mut o = fs::File::options();
    o.write(true).create_new(true);
    if hide {
        o.attributes(HIDDEN);
    }
    let mut n = 0u32;
    loop {
        let p = match tmp {
            Some(d) => d.join(format!("{n}{PART}")),
            None => part_of(dst, n),
        };
        match o.open(&p) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && n < 10_000 => n += 1,
            r => return r.map(|f| (p, f)),
        }
    }
}

/// Copies `src` to `dst` through a temporary file (see `new_part`), with the source's date, hidden or not. Returns
/// the bytes and the content's hash.
fn copy_file(src: &Path, dst: &Path, mtime: Option<SystemTime>, hide: bool, tmp: Option<&Path>, stop: &AtomicBool) -> Result<(u64, [u8; 32]), CopyErr> {
    copy_telling(src, dst, mtime, hide, tmp, stop, &mut |_| {})
}

/// The same, saying the bytes written so far (a film takes minutes: the window shows it move).
fn copy_telling(
    src: &Path,
    dst: &Path,
    mtime: Option<SystemTime>,
    hide: bool,
    tmp: Option<&Path>,
    stop: &AtomicBool,
    said: &mut dyn FnMut(u64),
) -> Result<(u64, [u8; 32]), CopyErr> {
    let (part, total, hash) = write_part(src, dst, mtime, hide, tmp, stop, said)?;
    fs::rename(&part, dst).map_err(|e| {
        let _ = fs::remove_file(&part);
        CopyErr::Dest(e)
    })?;
    Ok((total, hash))
}

/// The first half of a copy: the whole content, on the disk, under a temporary name. Returns that name, the bytes and
/// the content's hash. `dst` is not touched.
fn write_part(
    src: &Path,
    dst: &Path,
    mtime: Option<SystemTime>,
    hide: bool,
    tmp: Option<&Path>,
    stop: &AtomicBool,
    said: &mut dyn FnMut(u64),
) -> Result<(PathBuf, u64, [u8; 32]), CopyErr> {
    if let Some(parent) = dst.parent() {
        fs::create_dir_all(parent).map_err(CopyErr::Dest)?;
    }
    let mut from = fs::File::open(src).map_err(CopyErr::Source)?;
    let (part, mut to) = new_part(dst, tmp, hide).map_err(CopyErr::Dest)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let (mut total, mut settled) = (0u64, 0u64);
    let result = (|| {
        loop {
            if stop.load(Ordering::Relaxed) {
                return Err(CopyErr::Stopped);
            }
            let n = from.read(&mut buf).map_err(CopyErr::Source)?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
            #[cfg(test)]
            tests::disk_full().map_err(CopyErr::Dest)?;
            to.write_all(&buf[..n]).map_err(CopyErr::Dest)?;
            total += n as u64;
            // written for real as it goes: otherwise a film is "copied" in seconds, then the end waits for the disk,
            // with a bar that no longer moves and a Stop that does nothing
            if total - settled >= SETTLE {
                to.sync_data().map_err(CopyErr::Dest)?;
                settled = total;
            }
            said(total);
        }
        to.flush().map_err(CopyErr::Dest)?;
        if let Some(t) = mtime {
            let _ = to.set_modified(t);
        }
        // on the disk before it takes its real name: after a power cut or a drive pulled out, a file under its real
        // name is whole (a copy left with its size and date but not its content would pass for unchanged forever)
        to.sync_all().map_err(CopyErr::Dest)?;
        Ok(())
    })();
    drop(to);
    if let Err(e) = result {
        let _ = fs::remove_file(&part);
        return Err(e);
    }
    // a folder of the same name in the way (it was a folder last time): it is not ours to remove here
    if dst.is_dir() {
        let _ = fs::remove_file(&part);
        return Err(CopyErr::Dest(io::Error::new(io::ErrorKind::AlreadyExists, "a folder has this name")));
    }
    Ok((part, total, h.finalize().into()))
}

enum CopyErr {
    Stopped,
    /// The source could not be read (in use, no access): this file is skipped.
    Source(io::Error),
    /// The destination could not be written.
    Dest(io::Error),
}

/// A name for a file kept aside: `report.docx` → `report (before restore 2026-11-11 14-30-05).docx`.
fn aside_name(p: &Path, label: &str) -> PathBuf {
    let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let mut n = 1;
    loop {
        let extra = if n == 1 { String::new() } else { format!(" {n}") };
        let tail = format!(" ({label}{extra}){ext}");
        // a long name is shortened so that the new one still fits
        let mut room = NAME_MAX.saturating_sub(tail.encode_utf16().count());
        let stem: String = stem
            .chars()
            .take_while(|c| {
                let ok = c.len_utf16() <= room;
                room = room.saturating_sub(c.len_utf16());
                ok
            })
            .collect();
        let cand = p.with_file_name(format!("{stem}{tail}"));
        if !cand.exists() {
            return cand;
        }
        n += 1;
    }
}

/// Writes a file and waits until the disk has it.
fn write_whole(p: &Path, b: &[u8]) -> io::Result<()> {
    let mut f = fs::File::create(p)?;
    f.write_all(b)?;
    f.sync_all()
}

fn write_meta(dir: &Path, m: &Meta) -> io::Result<()> {
    write_whole(&dir.join(META), &serde_json::to_vec_pretty(m)?)
}

/// What a snapshot says about itself. It sits at the destination, where someone else may have written it: it is
/// only ever used for what is shown (dates, counts) and to pick among this PC's own folders (`origins`).
pub fn read_meta(dir: &Path) -> Option<Meta> {
    let mut f = fs::File::open(dir.join(META)).ok()?;
    let mut b = Vec::new();
    // ours are a few hundred bytes: a huge one is not read whole
    (&mut f).take(1 << 20).read_to_end(&mut b).ok()?;
    serde_json::from_slice(&b).ok()
}

/// A link or a junction (Windows: a name-surrogate reparse point). Plume Backup never makes any at the destination.
fn is_link(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())
}

/// Refuses a link where a real folder (or nothing yet) should be.
fn no_link(p: &Path) -> Result<(), Fail> {
    if is_link(p) { Err(Fail::Link(p.to_path_buf())) } else { Ok(()) }
}

/// The first link or junction under `dir`, at any depth (links are not followed).
fn find_link(dir: &Path) -> Option<PathBuf> {
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in entries(&d) {
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                return Some(e.path());
            }
            if ft.is_dir() {
                stack.push(e.path());
            }
        }
    }
    None
}

/// Nothing a run writes into may be a link, nor hold one: it would carry the writes (and removals) out of the
/// destination, onto this PC.
fn no_link_under(dir: &Path) -> Result<(), Fail> {
    no_link(dir)?;
    match find_link(dir) {
        Some(p) => Err(Fail::Link(p)),
        None => Ok(()),
    }
}

// ───────────────────────── which PC, and which plan, a plan folder belongs to ─────────────────────────

/// Whose a plan folder is, written in it at the plan's first run.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Owner {
    pub machine: String,
    /// The plan's id (0: not written, as in folders made before 2.3.1).
    pub plan: u64,
}

/// This PC: Windows' machine id (`MachineGuid`), or its name when that cannot be read.
pub fn machine() -> String {
    use windows::{
        Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RRF_SUBKEY_WOW6464KEY, RegGetValueW},
        core::w,
    };
    let mut buf = [0u16; 128];
    let mut size = (buf.len() * 2) as u32;
    let ok = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"SOFTWARE\Microsoft\Cryptography"),
            w!("MachineGuid"),
            RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
            None,
            Some(buf.as_mut_ptr() as *mut _),
            Some(&mut size),
        )
    }
    .is_ok();
    let id = String::from_utf16_lossy(&buf[..(size as usize / 2).min(buf.len())]).trim_end_matches('\0').trim().to_string();
    if ok && !id.is_empty() { id } else { std::env::var("COMPUTERNAME").unwrap_or_default() }
}

fn read_owner(root: &Path) -> Option<Owner> {
    let mut b = Vec::new();
    fs::File::open(root.join(OWNER)).ok()?.take(64 << 10).read_to_end(&mut b).ok()?;
    serde_json::from_slice::<Owner>(&b).ok().filter(|o| !o.machine.is_empty())
}

/// The PC written in a plan folder (None: none written, as in folders made by 1.9.0 and before).
pub fn owner_of(root: &Path) -> Option<String> {
    read_owner(root).map(|o| o.machine)
}

/// Writes whose the folder is, when it does not say it yet. Through `tmp`: what was written there is never half gone.
fn sign(root: &Path, tmp: &Path, me: &str, plan: u64) {
    let had = read_owner(root);
    if had.as_ref().is_some_and(|o| plan == 0 || o.plan == plan) {
        return;
    }
    let Ok(b) = serde_json::to_vec_pretty(&Owner { machine: me.to_string(), plan }) else { return };
    let new = tmp.join(format!("owner{PART}"));
    if write_whole(&new, &b).and_then(|_| fs::rename(&new, root.join(OWNER))).is_err() {
        let _ = fs::remove_file(&new);
    }
}

/// The folders of a plan folder that hold a copy: the versions (an interrupted run's too), the mirror, the removed
/// files.
fn copies(root: &Path) -> Vec<PathBuf> {
    let under = |d: &str| entries(root.join(d)).map(|e| e.path());
    under(VERSIONS).chain(std::iter::once(root.join(CURRENT))).chain(under(DELETED)).filter(|p| p.is_dir()).collect()
}

fn among(from: &Path, sources: &[PathBuf]) -> bool {
    sources.iter().any(|s| folder_key(s) == folder_key(from))
}

/// Did a plan with these sources make this folder (one without an owner, from before)? Its snapshots say where they
/// came from: one of these sources among them, or no snapshot at all.
fn made_here(root: &Path, sources: &[PathBuf]) -> bool {
    let metas: Vec<Meta> = copies(root).iter().filter_map(|d| read_meta(d)).collect();
    metas.is_empty() || metas.iter().any(|m| m.sources.iter().any(|(_, from)| among(from, sources)))
}

/// May the plan with these sources, on the PC `me`, use this plan folder? Yes when it is new, this PC's, or an old
/// one (no owner written) that its snapshots show this plan made.
pub fn usable(root: &Path, sources: &[PathBuf], me: &str) -> bool {
    match owner_of(root) {
        Some(m) => m.eq_ignore_ascii_case(me),
        None => made_here(root, sources),
    }
}

/// Is this plan folder the plan's own? Among those of this PC, the one that has its id; or one from before the ids,
/// where one of its `runs` is found; otherwise only a folder that holds nothing but copies of its sources: in the
/// folder of a deleted plan of the same name, the files of that plan would count as removed, then go with the oldest
/// versions. `runs`: when the plan has run (`PlanState::runs`; empty: it never worked).
fn mine(root: &Path, id: u64, sources: &[PathBuf], me: &str, runs: &[u64]) -> bool {
    if !usable(root, sources, me) {
        return false;
    }
    let owner = read_owner(root).map_or(0, |o| o.plan);
    if id != 0 && owner == id {
        return true;
    }
    let metas: Vec<Option<Meta>> =
        copies(root).iter().filter(|p| !p.to_string_lossy().ends_with(GOING)).map(|p| read_meta(p).filter(|m| !m.sources.is_empty())).collect();
    if owner == 0 && metas.iter().flatten().any(|m| runs.contains(&m.time)) {
        return true;
    }
    metas.iter().all(|m| match m {
        Some(m) => m.sources.iter().all(|(_, from)| among(from, sources)),
        // (a copy that does not say where it comes from: anybody's for a new plan)
        None => owner == 0 && !runs.is_empty(),
    })
}

/// A folder name at the destination for a new plan: `base`, or `base (2)`… when this PC's plans use it (`taken`), or
/// the folder there belongs to another PC or holds the backups of other folders (a deleted plan's). A destination not
/// there now is not looked at (`own_folder` does it before the first run).
pub fn free_folder(dest: &Path, base: &str, sources: &[PathBuf], me: &str, taken: impl Fn(&str) -> bool) -> String {
    numbered(base, |f| taken(f) || !mine(&dest.join(ROOT).join(f), 0, sources, me, &[]))
}

/// `base`, or the first of `base (2)`, `base (3)`… that is not `taken`.
pub fn numbered(base: &str, taken: impl Fn(&str) -> bool) -> String {
    let mut folder = base.to_string();
    let mut n = 2;
    while taken(&folder) {
        folder = format!("{base} ({n})");
        n += 1;
    }
    folder
}

/// The folder the plan must use at `dest` now: None when its own folder is fine; otherwise (that folder is another
/// PC's: a second PC on the same drive, or this PC's id changed with a new Windows; or a deleted plan's, see `mine`) a
/// folder of its own, where the run starts as a first backup. The other folder is left as it is. `others`: this PC's
/// other plans' folders; `runs`: `PlanState::runs`.
pub fn own_folder(plan: &Plan, dest: &Path, me: &str, others: &[String], runs: &[u64]) -> Option<String> {
    let current = plan.root(dest);
    if mine(&current, plan.id, &plan.sources, me, runs) {
        return None;
    }
    let base = safe_name(&plan.name);
    Some(free_folder(dest, &base, &plan.sources, me, |f| dest.join(ROOT).join(f) == current || others.iter().any(|o| o.eq_ignore_ascii_case(f))))
}

// ───────────────────────── safety checks ─────────────────────────

fn parts(p: &Path) -> Vec<String> {
    let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    abs.components()
        .filter_map(|c| match c {
            Component::Prefix(x) => Some(x.as_os_str().to_string_lossy().to_lowercase()),
            Component::Normal(x) => Some(x.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect()
}

fn inside(a: &[String], b: &[String]) -> bool {
    a.len() >= b.len() && a[..b.len()] == *b
}

/// What would make a plan unsafe, told from its paths alone: no disk is read (a share that does not answer would
/// keep the window waiting).
pub fn check_paths(plan: &Plan, dest: &Path) -> Result<(), Fail> {
    if plan.sources.is_empty() {
        return Err(Fail::NoSources);
    }
    if dest.as_os_str().is_empty() {
        return Err(Fail::NoDest);
    }
    let root = parts(&plan.root(dest));
    let backups = parts(&dest.join(ROOT));
    for s in &plan.sources {
        let s = parts(s);
        // the backup inside a source would back itself up; a source inside the backup could be cleaned by it
        if inside(&root, &s) || inside(&s, &backups) {
            return Err(Fail::Overlap);
        }
    }
    Ok(())
}

/// What would make a plan unsafe or impossible, before anything is written.
pub fn check(plan: &Plan, dest: &Path) -> Result<(), Fail> {
    check_paths(plan, dest)?;
    if dest.is_dir() { Ok(()) } else { Err(Fail::DestMissing) }
}

// ───────────────────────── a run ─────────────────────────

/// A file bigger than this says how far its copy is.
const BIG: u64 = 4 << 20;
/// How much of a file may wait in Windows' memory while it is copied.
const SETTLE: u64 = 64 << 20;

struct Ctx<'a> {
    plan: &'a Plan,
    root: &'a Path,
    now: u64,
    stop: &'a AtomicBool,
    /// The destination rounds the dates of files.
    coarse: bool,
    /// The biggest file the destination can hold (None: it does not say).
    most: Option<u64>,
    /// The plan's folder for the files being written (`SCRATCH`).
    tmp: PathBuf,
    verify: bool,
    report: Report,
    progress: Progress,
}

impl Ctx<'_> {
    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// The destination went away during the run (cable pulled, share lost): the run's own folder is not there any
    /// more. No file can be written then, which is not the fault of any of them.
    fn gone(&self) -> Result<(), Fail> {
        fs::metadata(&self.tmp).map(|_| ()).map_err(|e| Fail::Io(e.to_string()))
    }

    /// A file that will never fit there: left out, the others go on.
    fn too_big(&mut self, it: &Item) -> bool {
        self.report.errors.push((it.src.display().to_string(), TOO_BIG.into()));
        false
    }

    /// The destination is full: removes what the plan's rules no longer keep, otherwise, when the plan allows it, its
    /// oldest version. True: something went, the file is worth another try.
    fn make_room(&mut self, progress: &mut dyn FnMut(&Progress)) -> bool {
        if self.stopped() {
            return false;
        }
        progress(&Progress { phase: Phase::Cleaning, ..self.progress.clone() });
        let n = prune(self.plan, self.root, self.now, None);
        self.report.pruned += n;
        if n > 0 {
            return true;
        }
        let v = versions(self.root);
        if self.plan.mode != Mode::Versions || !self.plan.make_room || v.len() <= KEPT || !remove_snapshot(&v[0].1) {
            return false;
        }
        self.report.room += 1;
        true
    }

    /// `link_or_copy`, making room when the destination is full.
    fn link(&mut self, from: &Path, to: &Path, progress: &mut dyn FnMut(&Progress)) -> Result<Option<String>, Fail> {
        loop {
            match link_or_copy(from, to, &self.tmp, self.stop) {
                Err(Fail::DestFull) if self.make_room(progress) => {}
                Ok(Some(why)) => return self.gone().map(|_| Some(why)),
                r => return r,
            }
        }
    }

    /// `link` for a copy the new version (or the removed files) must hold: one that cannot be carried over is said.
    fn carry(&mut self, from: &Path, to: &Path, progress: &mut dyn FnMut(&Progress)) -> Result<bool, Fail> {
        let failed = self.link(from, to, progress)?;
        let done = failed.is_none();
        self.report.errors.extend(failed.map(|why| (from.display().to_string(), why)));
        Ok(done)
    }

    /// Writes what a finished folder says about itself, making room when the destination is full. (Any other refusal
    /// costs the description, not the backup.)
    fn describe(&mut self, dir: &Path, m: &Meta, progress: &mut dyn FnMut(&Progress)) -> Result<(), Fail> {
        loop {
            match write_meta(dir, m) {
                Err(e) if is_full(&e) => {
                    if !self.make_room(progress) {
                        return Err(Fail::DestFull);
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    /// `copy_once`, making room when the destination is full.
    fn copy(&mut self, it: &Item, dst: &Path, progress: &mut dyn FnMut(&Progress)) -> Result<bool, Fail> {
        loop {
            match self.copy_once(it, dst, progress) {
                Err(Fail::DestFull) if self.make_room(progress) => {}
                r => return r,
            }
        }
    }

    /// Copies a source file; a source that cannot be read is noted and skipped (false). Fatal problems stop the run.
    fn copy_once(&mut self, it: &Item, dst: &Path, progress: &mut dyn FnMut(&Progress)) -> Result<bool, Fail> {
        // (tried, it would read as "the destination is full")
        if self.most.is_some_and(|m| it.size > m) {
            return Ok(self.too_big(it));
        }
        let mut now = Progress { current: it.src.display().to_string(), ..self.progress.clone() };
        let before = now.bytes_done;
        // (small files are counted when they are done: `tick`)
        let mut said = |n: u64| {
            if it.size > BIG {
                now.bytes_done = before + n.min(it.size);
                progress(&now);
            }
        };
        match copy_telling(&it.src, dst, Some(it.mtime), it.hidden, Some(&self.tmp), self.stop, &mut said) {
            Ok((n, hash)) => {
                self.report.copied += 1;
                self.report.bytes += n;
                if self.verify {
                    match hash_file(dst, self.stop) {
                        Ok(h) if h == hash => self.report.verified += 1,
                        Ok(_) => {
                            self.report.errors.push((it.src.display().to_string(), "the copy does not match the original".into()));
                            let _ = fs::remove_file(dst);
                            return Ok(false);
                        }
                        Err(_) if self.stopped() => return Err(Fail::Stopped),
                        Err(e) if self.gone().is_err() => return Err(Fail::Io(e.to_string())),
                        Err(e) => self.report.errors.push((it.src.display().to_string(), e.to_string())),
                    }
                }
                Ok(true)
            }
            Err(CopyErr::Stopped) => Err(Fail::Stopped),
            Err(CopyErr::Source(e)) => {
                self.report.errors.push((it.src.display().to_string(), e.to_string()));
                Ok(false)
            }
            Err(CopyErr::Dest(e)) => {
                let f = io_fail(e);
                if f == Fail::DestFull {
                    // (a share that does not name its file system: there is room for it, and yet it is refused)
                    if it.size > crate::sys::FAT_MOST && crate::sys::space(self.root).is_some_and(|(free, _)| free > it.size) {
                        return Ok(self.too_big(it));
                    }
                    return Err(f);
                }
                if self.gone().is_err() {
                    return Err(f);
                }
                self.report.errors.push((
                    it.src.display().to_string(),
                    match f {
                        Fail::Io(s) => s,
                        _ => String::new(),
                    },
                ));
                Ok(false)
            }
        }
    }

    fn tick(&mut self, it: &Item, progress: &mut dyn FnMut(&Progress)) {
        self.progress.done += 1;
        self.progress.bytes_done += it.size;
        self.progress.current = it.src.display().to_string();
        progress(&self.progress);
    }
}

/// Runs a plan once. `dest`: where the destination is now (the drive's letter may have changed); `stamp`: the name
/// of this run ("2026-11-11 14-30-05", local time); `now`: unix time.
pub fn run(plan: &Plan, dest: &Path, stamp: &str, now: u64, stop: &AtomicBool, progress: &mut dyn FnMut(&Progress)) -> Result<Report, Fail> {
    run_as(plan, dest, stamp, now, &machine(), stop, progress)
}

/// `run`, on the PC `me`.
pub fn run_as(plan: &Plan, dest: &Path, stamp: &str, now: u64, me: &str, stop: &AtomicBool, progress: &mut dyn FnMut(&Progress)) -> Result<Report, Fail> {
    check(plan, dest)?;
    let root = plan.root(dest);
    let keys = source_keys(&plan.sources, &last_sources(&root, plan.mode));
    progress(&Progress::default());
    let scan = scan(plan, &keys, stop)?;
    let tmp = root.join(SCRATCH);
    for p in [dest.join(ROOT), root.clone(), root.join(VERSIONS), root.join(CURRENT), root.join(DELETED), tmp.clone()] {
        no_link(&p)?;
    }
    // another PC's plan folder (one drive for two PCs, the same plan name): never touched
    if !usable(&root, &plan.sources, me) {
        return Err(Fail::OtherPc);
    }
    fs::create_dir_all(&root).map_err(io_fail)?;
    // one run at a time in this folder (the window, another app through the command line): the others wait
    let _lock = lock(&root, stop)?;
    finish_removals(&root);
    fs::create_dir_all(&tmp).map_err(io_fail)?;
    // what a run cut short (power cut, closed by force) was writing: the files of this folder, and only them
    for e in entries(&tmp) {
        if e.file_type().is_ok_and(|t| t.is_file()) {
            let _ = fs::remove_file(e.path());
        }
    }
    sign(&root, &tmp, me, plan.id);
    let most = crate::sys::biggest_file(dest);
    #[cfg(test)]
    let most = tests::most().or(most);
    let mut cx = Ctx {
        plan,
        root: &root,
        now,
        stop,
        coarse: crate::sys::coarse_dates(dest),
        most,
        tmp: tmp.clone(),
        verify: plan.verify,
        report: Report { stamp: stamp.to_string(), files: scan.files.len() as u64, errors: scan.errors.clone(), ..Default::default() },
        progress: Progress {
            phase: Phase::Copying,
            total: scan.files.len() as u64,
            bytes_total: scan.files.iter().map(|f| f.size).sum(),
            ..Default::default()
        },
    };
    let meta = Meta {
        plan: plan.name.clone(),
        stamp: stamp.to_string(),
        time: now,
        sources: keys.iter().cloned().zip(plan.sources.iter().cloned()).collect(),
        files: scan.files.len() as u64,
        bytes: cx.progress.bytes_total,
        complete: false,
        ..Default::default()
    };
    let done = match plan.mode {
        Mode::Versions => run_versions(&root, &scan, &meta, &mut cx, progress),
        Mode::Mirror => run_mirror(&root, &scan, &meta, &mut cx, progress),
    };
    // empty again (each temporary file is renamed into place or removed): the folder goes until the next run
    let _ = fs::remove_dir(&tmp);
    done?;
    cx.progress.phase = Phase::Cleaning;
    progress(&cx.progress);
    // (by its name: the clock of the PC may have gone back since the version before)
    let made = root.join(VERSIONS).join(&cx.report.stamp);
    cx.report.pruned += prune(plan, &root, now, Some(&made));
    Ok(cx.report)
}

/// Takes the plan folder for a run: the lock file, opened without sharing, until the run ends. Waits while another
/// run holds it.
fn lock(root: &Path, stop: &AtomicBool) -> Result<fs::File, Fail> {
    use std::os::windows::fs::OpenOptionsExt;
    loop {
        match fs::File::options().read(true).write(true).create(true).truncate(false).share_mode(0).open(root.join(LOCK)) {
            Ok(f) => return Ok(f),
            // 32: ERROR_SHARING_VIOLATION, another run holds it
            Err(e) if e.raw_os_error() == Some(32) => {
                if stop.load(Ordering::Relaxed) {
                    return Err(Fail::Stopped);
                }
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
            Err(e) => return Err(io_fail(e)),
        }
    }
}

/// The folder of each source in the last run, finished or not (`source_keys`).
fn last_sources(root: &Path, mode: Mode) -> Vec<(String, PathBuf)> {
    let vdir = root.join(VERSIONS);
    let partial = entries(&vdir).find(|e| e.file_name().to_string_lossy().ends_with(PARTIAL)).map(|e| e.path());
    let newest = versions(root).pop().map(|v| v.1);
    let current = Some(root.join(CURRENT));
    let order = if mode == Mode::Versions { [partial, newest, current] } else { [current, partial, newest] };
    order.into_iter().flatten().find_map(|p| read_meta(&p)).map(|m| m.sources).unwrap_or_default()
}

/// When a snapshot was made (one that does not say it: when its folder last changed).
fn made_at(p: &Path) -> u64 {
    read_meta(p).map(|m| m.time).unwrap_or_else(|| fs::metadata(p).and_then(|m| m.modified()).map(unix).unwrap_or(0))
}

/// Complete versions, oldest first: (folder name, path). By the moment they were made: the names are in local time,
/// which goes back at the end of the summer and in a plane flying west.
fn versions(root: &Path) -> Vec<(String, PathBuf)> {
    let mut v: Vec<(String, PathBuf)> = entries(root.join(VERSIONS))
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .filter(|(n, _)| !n.ends_with(PARTIAL) && !n.ends_with(GOING))
        .collect();
    v.sort_by_cached_key(|(n, p)| (made_at(p), n.clone()));
    v
}

/// Removes a version, or a folder of removed files: renamed first (`GOING`). False: it is still there, whole (a file
/// of it is open).
fn remove_snapshot(path: &Path) -> bool {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else { return false };
    let going = free_name(dir, &format!("{}{GOING}", name.to_string_lossy()));
    if fs::rename(path, &going).is_err() {
        return false;
    }
    let _ = fs::remove_dir_all(&going);
    true
}

/// Ends the removals that were cut short.
fn finish_removals(root: &Path) {
    for dir in [root.join(VERSIONS), root.join(DELETED)] {
        for e in entries(dir) {
            if e.file_name().to_string_lossy().ends_with(GOING) && e.file_type().is_ok_and(|t| t.is_dir()) {
                let _ = fs::remove_dir_all(e.path());
            }
        }
    }
}

/// A folder name not taken yet in `dir`.
fn free_name(dir: &Path, name: &str) -> PathBuf {
    let mut p = dir.join(name);
    let mut n = 2;
    while p.exists() {
        p = dir.join(format!("{name} ({n})"));
        n += 1;
    }
    p
}

fn run_versions(root: &Path, scan: &Scan, meta: &Meta, cx: &mut Ctx, progress: &mut dyn FnMut(&Progress)) -> Result<(), Fail> {
    let vdir = root.join(VERSIONS);
    fs::create_dir_all(&vdir).map_err(io_fail)?;
    let prev = versions(root).pop().map(|(_, p)| p);
    // an interrupted run: carry on in its folder (a real folder only: a junction would lead the run elsewhere)
    let mut partial = None;
    for e in entries(&vdir) {
        if !e.file_name().to_string_lossy().ends_with(PARTIAL) {
            continue;
        }
        if e.file_type().is_ok_and(|t| t.is_symlink()) {
            return Err(Fail::Link(e.path()));
        }
        if partial.is_none() && e.file_type().is_ok_and(|t| t.is_dir()) {
            partial = Some(e.path());
        }
    }
    let (work, mut ddir_name) = match partial {
        Some(p) => {
            // what is already there gets compared, replaced or removed: only through real folders
            no_link_under(&p)?;
            cx.report.resumed = true;
            // the folder of removed files the interrupted run had begun to fill, if it had
            let d = read_meta(&p).map(|m| m.deleted).unwrap_or_default();
            (p, d)
        }
        None => (free_name(&vdir, &format!("{}{PARTIAL}", meta.stamp)), String::new()),
    };
    // (one plain name, a real folder of this plan's "deleted", nothing else)
    if !ddir_name.is_empty() {
        let d = root.join(DELETED).join(&ddir_name);
        if plain(Path::new(&ddir_name)) && Path::new(&ddir_name).components().count() == 1 && fs::symlink_metadata(&d).is_ok_and(|m| m.is_dir()) {
            no_link_under(&d)?;
        } else {
            ddir_name.clear();
        }
    }
    let mut wmeta = Meta { deleted: ddir_name.clone(), ..meta.clone() };
    fs::create_dir_all(&work).map_err(io_fail)?;
    let _ = write_meta(&work, &wmeta);
    for d in &scan.dirs {
        // (a resumed run: a file it wrote where the sources now have a folder is its own, it goes)
        if fs::symlink_metadata(work.join(d)).is_ok_and(|m| m.is_file()) {
            let _ = fs::remove_file(work.join(d));
        }
        let _ = fs::create_dir_all(work.join(d));
        set_hidden(&work.join(d), scan.hidden_dirs.contains(&norm(d)));
    }
    let mut seen: HashSet<String> = HashSet::with_capacity(scan.files.len());
    for it in &scan.files {
        if cx.stopped() {
            return Err(Fail::Stopped);
        }
        seen.insert(norm(&it.rel));
        let dst = work.join(&it.rel);
        // already done by the interrupted run
        if cx.report.resumed {
            match same(&it.src, it.size, it.mtime, Some(it.hidden), &dst, cx.coarse, cx.stop) {
                Same::Yes | Same::YesButDate => {
                    cx.report.unchanged += 1;
                    cx.tick(it, progress);
                    continue;
                }
                Same::No => {
                    if dst.is_file() {
                        let _ = fs::remove_file(&dst);
                    }
                }
            }
        }
        let old = prev.as_ref().map(|p| p.join(&it.rel));
        let unchanged = match &old {
            Some(o) => match same(&it.src, it.size, it.mtime, Some(it.hidden), o, cx.coarse, cx.stop) {
                Same::Yes => true,
                Same::YesButDate => {
                    // same content: the shared copy takes the source's date (it is the same content in every version)
                    if let Ok(f) = fs::File::options().write(true).open(o) {
                        let _ = f.set_modified(it.mtime);
                    }
                    true
                }
                Same::No => false,
            },
            None => false,
        };
        if cx.stopped() {
            return Err(Fail::Stopped);
        }
        if unchanged && let Some(o) = &old {
            if cx.link(o, &dst, progress)?.is_none() {
                cx.report.unchanged += 1;
                cx.report.linked += 1;
            } else {
                cx.copy(it, &dst, progress)?;
            }
        } else if !cx.copy(it, &dst, progress)? {
            // not readable now (which is said): the previous copy, if any, stays in this version
            if let Some(o) = &old
                && o.is_file()
            {
                cx.link(o, &dst, progress)?;
            }
        }
        cx.tick(it, progress);
    }
    // a resumed run: what the interrupted one wrote for files that have left the sources since then goes away
    if cx.report.resumed {
        for (rel, _) in files_under(&work) {
            let n = norm(&rel);
            if !seen.contains(&n) && !under(&n, &scan.unreadable) {
                let _ = fs::remove_file(work.join(&rel));
            }
        }
        // and the folders that have left the sources (only empty ones can go: what an unreadable folder holds stays)
        let dirs: HashSet<String> = scan.dirs.iter().map(|d| norm(d)).collect();
        let mut all = dirs_under(&work);
        all.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
        for d in all {
            let n = norm(&d);
            if !dirs.contains(&n) && !under(&n, &scan.unreadable) {
                let _ = fs::remove_dir(work.join(&d));
            }
        }
    }
    // what disappeared from the sources since the previous version
    let mut removed = Vec::new();
    if let Some(prev) = &prev {
        // (a folder of it that cannot be read may hold files to keep: it is said)
        let (files, unread) = walk(prev);
        cx.report.errors.extend(unread);
        for (rel, _) in files {
            let n = norm(&rel);
            if seen.contains(&n) {
                continue;
            }
            if under(&n, &scan.unreadable) {
                // a folder that could not be read: its last copy carries on
                cx.carry(&prev.join(&rel), &work.join(&rel), progress)?;
                continue;
            }
            removed.push(rel);
        }
    }
    if let Some(prev) = &prev
        && (!removed.is_empty() || !ddir_name.is_empty())
    {
        let ddir = if ddir_name.is_empty() {
            let d = free_name(&root.join(DELETED), &meta.stamp);
            // said before the first file goes in: the run that carries on after an interruption fills this same folder
            wmeta.deleted = d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let _ = write_meta(&work, &wmeta);
            d
        } else {
            root.join(DELETED).join(&ddir_name)
        };
        fs::create_dir_all(&ddir).map_err(io_fail)?;
        let _ = write_meta(&ddir, &Meta { files: removed.len() as u64, ..meta.clone() });
        for rel in &removed {
            if cx.stopped() {
                return Err(Fail::Stopped);
            }
            if cx.carry(&prev.join(rel), &ddir.join(rel), progress)? {
                cx.report.removed += 1;
            }
            cx.progress.current = prev.join(rel).display().to_string();
            progress(&cx.progress);
        }
        cx.describe(&ddir, &Meta { complete: true, files: files_under(&ddir).len() as u64, ..meta.clone() }, progress)?;
    }
    // (a run that carried on counts only its own part: the restore page then compares the two versions itself)
    let known = |n: u64| (!cx.report.resumed).then_some(n);
    let done = Meta { complete: true, changed: known(cx.report.copied), removed: known(cx.report.removed), ..meta.clone() };
    cx.describe(&work, &done, progress)?;
    let fin = free_name(&vdir, &meta.stamp);
    fs::rename(&work, &fin).map_err(io_fail)?;
    if let Some(n) = fin.file_name() {
        cx.report.stamp = n.to_string_lossy().into_owned();
    }
    Ok(())
}

/// A file shared with an older version: a hard link when the drive allows it, otherwise a copy. If neither worked, the
/// reason (the caller copies from the source instead, or says it).
fn link_or_copy(from: &Path, to: &Path, tmp: &Path, stop: &AtomicBool) -> Result<Option<String>, Fail> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(io_fail)?;
    }
    if to.exists() {
        let _ = fs::remove_file(to);
    }
    #[cfg(test)]
    let linked = !tests::no_links() && fs::hard_link(from, to).is_ok();
    #[cfg(not(test))]
    let linked = fs::hard_link(from, to).is_ok();
    if linked {
        return Ok(None);
    }
    let md = fs::metadata(from).ok();
    let mtime = md.as_ref().and_then(|m| m.modified().ok());
    match copy_file(from, to, mtime, md.as_ref().is_some_and(hidden), Some(tmp), stop) {
        Ok(_) => Ok(None),
        Err(CopyErr::Stopped) => Err(Fail::Stopped),
        Err(CopyErr::Dest(e)) if is_full(&e) => Err(Fail::DestFull),
        Err(CopyErr::Dest(e) | CopyErr::Source(e)) => Ok(Some(e.to_string())),
    }
}

/// The folder of `deleted` a mirror run fills, made with the first file that goes there. It says what it is from that
/// moment on: a run cut short leaves files that can go back to their place.
struct Aside<'a> {
    root: &'a Path,
    meta: &'a Meta,
    dir: Option<PathBuf>,
    files: u64,
}

impl Aside<'_> {
    /// Moves a file or a folder of the mirror there (same drive: a rename). False: it stays where it is.
    fn take(&mut self, from: &Path, rel: &Path) -> bool {
        let dir = self.dir.clone().unwrap_or_else(|| free_name(&self.root.join(DELETED), &self.meta.stamp));
        let to = dir.join(rel);
        if let Some(parent) = to.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if fs::rename(from, &to).is_err() {
            // (the folders made for it go again: only empty ones can)
            for d in to.ancestors().skip(1).take_while(|d| d.starts_with(&dir)) {
                if fs::remove_dir(d).is_err() {
                    break;
                }
            }
            return false;
        }
        self.files += if to.is_dir() { files_under(&to).len() as u64 } else { 1 };
        if self.dir.is_none() {
            self.dir = Some(dir);
            self.close(false);
        }
        true
    }

    fn close(&self, complete: bool) {
        if let Some(d) = &self.dir {
            let _ = write_meta(d, &Meta { complete, files: self.files, ..self.meta.clone() });
        }
    }
}

/// The folders of removed files that a mirror run left without their count (power cut, drive pulled out) get it.
fn count_asides(root: &Path) {
    for e in entries(root.join(DELETED)) {
        let p = e.path();
        // (only through real folders, like all that a run writes)
        if let Some(m) = read_meta(&p).filter(|m| !m.complete)
            && no_link_under(&p).is_ok()
        {
            let _ = write_meta(&p, &Meta { complete: true, files: files_under(&p).len() as u64, ..m });
        }
    }
}

fn run_mirror(root: &Path, scan: &Scan, meta: &Meta, cx: &mut Ctx, progress: &mut dyn FnMut(&Progress)) -> Result<(), Fail> {
    let cur = root.join(CURRENT);
    no_link_under(&cur)?;
    fs::create_dir_all(&cur).map_err(io_fail)?;
    count_asides(root);
    cx.report.resumed = read_meta(&cur).is_some_and(|m| !m.complete);
    let said = write_meta(&cur, meta).is_ok();
    let mut aside = Aside { root, meta, dir: None, files: 0 };
    let done = mirror(&cur, scan, cx, &mut aside, progress);
    // (stopped or failed too: what went there is counted)
    aside.close(done.is_ok());
    done?;
    cx.report.removed = aside.files;
    // only a mirror that says it is finished is a good backup: the drive may have gone after the last copy
    match write_meta(&cur, &Meta { complete: true, ..meta.clone() }) {
        Err(e) if said || cx.gone().is_err() => Err(io_fail(e)),
        _ => Ok(()),
    }
}

/// Makes `cur` the same as the sources.
fn mirror(cur: &Path, scan: &Scan, cx: &mut Ctx, aside: &mut Aside, progress: &mut dyn FnMut(&Progress)) -> Result<(), Fail> {
    let mut seen: HashSet<String> = HashSet::with_capacity(scan.files.len());
    // a file where the sources now have a folder: it goes to "deleted" first, so the folder can be made
    for d in &scan.dirs {
        let at = cur.join(d);
        if fs::symlink_metadata(&at).is_ok_and(|m| m.is_file()) {
            aside.take(&at, d);
        }
    }
    for it in &scan.files {
        if cx.stopped() {
            return Err(Fail::Stopped);
        }
        seen.insert(norm(&it.rel));
        let dst = cur.join(&it.rel);
        match same(&it.src, it.size, it.mtime, Some(it.hidden), &dst, cx.coarse, cx.stop) {
            Same::Yes => cx.report.unchanged += 1,
            Same::YesButDate => {
                if let Ok(f) = fs::File::options().write(true).open(&dst) {
                    let _ = f.set_modified(it.mtime);
                }
                cx.report.unchanged += 1;
            }
            Same::No => {
                if cx.stopped() {
                    return Err(Fail::Stopped);
                }
                // a folder where the source now has a file: it goes to "deleted" first
                if dst.is_dir() {
                    aside.take(&dst, &it.rel);
                }
                cx.copy(it, &dst, progress)?;
            }
        }
        cx.tick(it, progress);
    }
    let dirs: HashSet<String> = scan.dirs.iter().map(|d| norm(d)).collect();
    // files gone from the sources: moved to "deleted" (same drive: a rename), never simply removed
    for (rel, _) in files_under(cur) {
        if cx.stopped() {
            return Err(Fail::Stopped);
        }
        let n = norm(&rel);
        if seen.contains(&n) || under(&n, &scan.unreadable) {
            continue;
        }
        aside.take(&cur.join(&rel), &rel);
    }
    // then the folders left empty that no source has any more (only empty folders can be removed this way)
    let mut all_dirs = Vec::new();
    let mut stack = vec![(cur.to_path_buf(), PathBuf::new())];
    while let Some((dir, rel)) = stack.pop() {
        for e in entries(&dir) {
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                let r = rel.join(e.file_name());
                all_dirs.push(r.clone());
                stack.push((e.path(), r));
            }
        }
    }
    all_dirs.sort_by_key(|d| std::cmp::Reverse(d.components().count()));
    for d in all_dirs {
        let n = norm(&d);
        if !dirs.contains(&n) && !under(&n, &scan.unreadable) && !scan.unreadable.contains(&n) {
            let _ = fs::remove_dir(cur.join(&d));
        }
    }
    // the folders there are hidden or shown as the sources' are
    for d in &scan.dirs {
        set_hidden(&cur.join(d), scan.hidden_dirs.contains(&norm(d)));
    }
    Ok(())
}

/// Applies the retention rules; returns how many folders were removed. Only folders inside the plan's own folder at
/// the destination are ever removed, and the newest version always stays, as does the one just `made`.
fn prune(plan: &Plan, root: &Path, now: u64, made: Option<&Path>) -> u64 {
    let mut n = 0;
    if plan.mode == Mode::Versions {
        let v = versions(root);
        let count = v.len();
        for (i, (name, path)) in v.iter().enumerate() {
            if i + 1 == count || made == Some(path.as_path()) {
                continue;
            }
            let newer = count - i - 1;
            let time = read_meta(path).map(|m| m.time).unwrap_or(now);
            let too_many = plan.keep_versions > 0 && newer >= plan.keep_versions as usize;
            let too_old = plan.keep_days > 0 && now.saturating_sub(time) > plan.keep_days as u64 * 86_400;
            if (too_many || too_old) && path.starts_with(root.join(VERSIONS)) && !name.is_empty() && remove_snapshot(path) {
                n += 1;
            }
        }
    }
    if plan.deleted_days > 0 {
        for e in entries(root.join(DELETED)) {
            let p = e.path();
            let time = read_meta(&p).map(|m| m.time).unwrap_or(now);
            if p.is_dir() && now.saturating_sub(time) > plan.deleted_days as u64 * 86_400 && remove_snapshot(&p) {
                n += 1;
            }
        }
    }
    n
}

// ───────────────────────── browsing and restoring ─────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Version,
    Mirror,
    Deleted,
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub kind: Kind,
    pub stamp: String,
    pub time: u64,
    pub path: PathBuf,
    pub files: u64,
    /// False for a mirror whose last run was interrupted: partly updated.
    pub complete: bool,
    /// Files written and files gone since the version before, when the version says so.
    pub changed: Option<u64>,
    pub removed: Option<u64>,
}

/// What can be restored from a plan's folder, newest first.
pub fn snapshots(root: &Path) -> Vec<Snapshot> {
    let mut out = Vec::new();
    let time_of = |p: &Path| -> (u64, u64, bool) {
        match read_meta(p) {
            Some(m) => (m.time, m.files, m.complete),
            None => (fs::metadata(p).and_then(|m| m.modified()).map(unix).unwrap_or(0), 0, true),
        }
    };
    let none = (None, None);
    for (name, path) in versions(root) {
        let (time, files, _) = time_of(&path);
        let (changed, removed) = read_meta(&path).map_or(none, |m| (m.changed, m.removed));
        // (only a finished run is renamed from .partial to its date)
        out.push(Snapshot { kind: Kind::Version, stamp: name, time, path, files, complete: true, changed, removed });
    }
    let cur = root.join(CURRENT);
    if fs::symlink_metadata(&cur).is_ok_and(|m| m.is_dir()) {
        let (time, files, complete) = time_of(&cur);
        out.push(Snapshot { kind: Kind::Mirror, stamp: CURRENT.into(), time, path: cur, files, complete, changed: None, removed: None });
    }
    for e in entries(root.join(DELETED)) {
        if e.file_type().is_ok_and(|t| t.is_dir()) && !e.file_name().to_string_lossy().ends_with(GOING) {
            // (whole files moved aside: what an interrupted run put there is complete in itself)
            let (time, files, _) = time_of(&e.path());
            out.push(Snapshot {
                kind: Kind::Deleted,
                stamp: e.file_name().to_string_lossy().into_owned(),
                time,
                path: e.path(),
                files,
                complete: true,
                changed: None,
                removed: None,
            });
        }
    }
    out.sort_by(|a, b| b.time.cmp(&a.time).then(b.stamp.cmp(&a.stamp)));
    out
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    pub size: u64,
    pub modified: u64,
}

/// A folder of a snapshot: folders first, then files, by name.
pub fn list(dir: &Path) -> Vec<Entry> {
    let mut out: Vec<Entry> = entries(dir)
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if name == META {
                return None;
            }
            // a link or a junction was not made by a backup: it is not offered (nor opened, nor restored)
            if e.file_type().ok()?.is_symlink() {
                return None;
            }
            let md = e.metadata().ok()?;
            Some(Entry { name, dir: md.is_dir(), size: if md.is_dir() { 0 } else { md.len() }, modified: md.modified().map(unix).unwrap_or(0) })
        })
        .collect();
    out.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    out
}

/// What the plan's folder at the destination holds, read quickly (one list, one small file).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Held {
    pub versions: u64,
    /// Files and bytes of the newest copy.
    pub files: u64,
    pub bytes: u64,
}

pub fn held(root: &Path) -> Held {
    let v = versions(root);
    let newest = v.last().map(|(_, p)| p.clone()).unwrap_or_else(|| root.join(CURRENT));
    let m = read_meta(&newest).unwrap_or_default();
    Held { versions: v.len() as u64, files: m.files, bytes: m.bytes }
}

/// What became of a file between two versions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    New,
    Changed,
    Removed,
}

/// A file found in the backups: its path inside `snap`, the snapshot that holds it.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub rel: PathBuf,
    pub size: u64,
    pub modified: u64,
    pub change: Option<Change>,
    pub snap: PathBuf,
}

/// Every file of a snapshot with its size and date (links are not followed). None when stopped.
fn tree(root: &Path, stop: &AtomicBool) -> Option<Vec<(PathBuf, u64, u64)>> {
    let mut out = Vec::new();
    let mut stack = vec![(root.to_path_buf(), PathBuf::new())];
    while let Some((dir, rel)) = stack.pop() {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        for e in entries(&dir) {
            let name = e.file_name();
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() || (rel.as_os_str().is_empty() && name == META) {
                continue;
            }
            if ft.is_dir() {
                stack.push((e.path(), rel.join(&name)));
            } else if let Ok(m) = e.metadata() {
                out.push((rel.join(&name), m.len(), m.modified().map(unix).unwrap_or(0)));
            }
        }
    }
    Some(out)
}

/// The files that differ between a version and the one before it (`prev`; none: everything is new), by path. A file
/// that did not change is shared by the two versions: same size, same date. None when stopped.
pub fn changes(snap: &Path, prev: Option<&Path>, stop: &AtomicBool) -> Option<Vec<Found>> {
    let mut before: std::collections::HashMap<String, (PathBuf, u64, u64)> = std::collections::HashMap::new();
    if let Some(p) = prev {
        before.extend(tree(p, stop)?.into_iter().map(|(rel, size, at)| (norm(&rel), (rel, size, at))));
    }
    let mut out = Vec::new();
    for (rel, size, modified) in tree(snap, stop)? {
        let change = match before.remove(&norm(&rel)) {
            // (a FAT drive keeps dates to two seconds)
            Some((_, s, at)) if s == size && at.abs_diff(modified) <= 2 => continue,
            Some(_) => Change::Changed,
            None => Change::New,
        };
        out.push(Found { rel, size, modified, change: Some(change), snap: snap.to_path_buf() });
    }
    // what is gone is still in the version before
    if let Some(p) = prev {
        out.extend(before.into_values().map(|(rel, size, modified)| Found { rel, size, modified, change: Some(Change::Removed), snap: p.to_path_buf() }));
    }
    out.sort_by_cached_key(|f| norm(&f.rel));
    Some(out)
}

/// Looks for files by name in all that is kept. The newest copy and the files gone from the sources since hold nearly
/// every name without reading every version (they share their files; the other contents of a file come from
/// `history`). When there is more to read, `said` gets what they hold at once; then come the versions made just
/// before removed files that are not kept any more, and, as long as nothing has that name, all the others. `snaps`:
/// as `snapshots` gives them, newest first. None when stopped.
pub fn find(query: &str, snaps: &[Snapshot], limit: usize, stop: &AtomicBool, said: &mut dyn FnMut(Vec<Found>)) -> Option<Vec<Found>> {
    let words: Vec<String> = query.to_lowercase().split_whitespace().map(String::from).collect();
    if words.is_empty() {
        return Some(Vec::new());
    }
    let mut seen = HashSet::new();
    let mut out: Vec<Found> = Vec::new();
    let mut look = |s: &Snapshot, change: Option<Change>, out: &mut Vec<Found>| -> Option<()> {
        for (rel, size, modified) in tree(&s.path, stop)? {
            let name = rel.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            if words.iter().all(|w| name.contains(w.as_str())) && seen.insert(norm(&rel)) {
                out.push(Found { rel, size, modified, change, snap: s.path.clone() });
            }
        }
        Some(())
    };
    // the names that start with what was typed first
    let sorted = |mut v: Vec<Found>| {
        v.sort_by_cached_key(|f| {
            let name = f.rel.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
            (!name.starts_with(words[0].as_str()), name, norm(&f.rel))
        });
        v.truncate(limit);
        v
    };
    let (gone, copies): (Vec<&Snapshot>, Vec<&Snapshot>) = snaps.iter().partition(|s| s.kind == Kind::Deleted);
    if let Some(s) = copies.first() {
        look(s, None, &mut out)?;
    }
    for s in &gone {
        look(s, Some(Change::Removed), &mut out)?;
    }
    // (a version and the files it saw go are written at the same moment)
    let lost = |s: &Snapshot| s.removed.is_some_and(|n| n > 0) && !gone.iter().any(|g| g.time == s.time);
    let version_before = |i: usize| copies[i + 1..].iter().find(|s| s.kind == Kind::Version).copied();
    let before: Vec<&Snapshot> = (0..copies.len()).filter(|&i| lost(copies[i])).filter_map(version_before).collect();
    if !before.is_empty() && !out.is_empty() {
        said(sorted(out.clone()));
    }
    for s in &before {
        look(s, Some(Change::Removed), &mut out)?;
    }
    for s in copies.iter().skip(1).filter(|s| !before.iter().any(|b| b.path == s.path)) {
        if !out.is_empty() {
            break;
        }
        look(s, Some(Change::Removed), &mut out)?;
    }
    Some(sorted(out))
}

/// The plan that backs up a file or a folder of this PC (its place in the list): the one whose folder is the nearest.
pub fn plan_of(plans: &[Plan], path: &Path) -> Option<usize> {
    let p = parts(path);
    let depth = |plan: &Plan| plan.sources.iter().map(|s| parts(s)).filter(|s| inside(&p, s)).map(|s| s.len()).max();
    plans.iter().enumerate().filter_map(|(i, plan)| Some((depth(plan)?, std::cmp::Reverse(i)))).max().map(|(_, i)| i.0)
}

/// Where a file or a folder of this PC is in the backups: the newest snapshot that holds it (its place in `snaps`) and
/// its path there. `sources`: the plan's folders.
pub fn locate(snaps: &[Snapshot], sources: &[PathBuf], path: &Path) -> Option<(usize, PathBuf)> {
    let p = parts(path);
    // (the files removed from the sources are looked at last)
    let mut order: Vec<usize> = (0..snaps.len()).collect();
    order.sort_by_key(|&i| (snaps[i].kind == Kind::Deleted, i));
    order.into_iter().find_map(|i| {
        origins(&snaps[i].path, sources).into_iter().filter(|(_, from)| inside(&p, &parts(from))).find_map(|(key, from)| {
            let below = path.components().count().checked_sub(from.components().count())?;
            let rel: PathBuf = std::iter::once(PathBuf::from(key))
                .chain(path.components().rev().take(below).collect::<Vec<_>>().into_iter().rev().map(|c| c.as_os_str().into()))
                .collect();
            (plain(&rel) && fs::symlink_metadata(snaps[i].path.join(&rel)).is_ok_and(|m| !m.file_type().is_symlink())).then_some((i, rel))
        })
    })
}

/// The different contents kept of one file, newest first: (its place in `snaps`, size, date). Each is given by the
/// newest snapshot that holds it.
pub fn history(snaps: &[Snapshot], rel: &Path) -> Vec<(usize, u64, u64)> {
    if !plain(rel) {
        return Vec::new();
    }
    let mut out: Vec<(usize, u64, u64)> = Vec::new();
    for (i, s) in snaps.iter().enumerate() {
        let Ok(m) = fs::symlink_metadata(s.path.join(rel)) else { continue };
        // (a link on the way was not made by a backup: nothing is read through it)
        let mut way = s.path.clone();
        let linked = rel.components().any(|c| {
            way.push(c);
            is_link(&way)
        });
        if !m.is_file() || linked {
            continue;
        }
        let (size, at) = (m.len(), m.modified().map(unix).unwrap_or(0));
        if !out.iter().any(|o| o.1 == size && o.2.abs_diff(at) <= 2) {
            out.push((i, size, at));
        }
    }
    out.sort_by_key(|o| std::cmp::Reverse(o.2));
    out
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// Where it came from: each folder of the snapshot and its place on this PC, as `origins` gives them.
    Original(Vec<(String, PathBuf)>),
    /// Into this folder.
    Folder(PathBuf),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Restored {
    pub files: u64,
    /// Already identical where it goes.
    pub same: u64,
    /// Different files that were there: kept under another name, next to it.
    pub kept: u64,
    /// Asked to stop: what was put back stays.
    pub stopped: bool,
    pub to: PathBuf,
    pub errors: Vec<(String, String)>,
}

/// Names only (`Documents\sub\a.txt`): no drive, no root, no `..`. Paths inside a snapshot are made of the names
/// the restore view listed; anything else is refused.
fn plain(rel: &Path) -> bool {
    !rel.as_os_str().is_empty() && rel.components().all(|c| matches!(c, Component::Normal(_)))
}

/// A folder of this PC as text that compares: lower case, `\`, no trailing separator.
fn folder_key(p: &Path) -> String {
    let s = p.to_string_lossy().replace('/', "\\").to_lowercase();
    s.trim_end_matches('\\').to_string()
}

/// Each folder of a snapshot and where it goes back on this PC. Only the plan's own sources (`plan_sources`, from
/// this PC's settings) can be a place: the snapshot's file, written at the destination, only says which of them a
/// folder came from. A folder whose source is not one of them (the plan changed, or the file was edited by someone
/// else, or names a share or a relative path) has no place here: it can only be restored to a folder the person
/// picks. The place returned is the plan's own path, never the file's.
pub fn origins(snap: &Path, plan_sources: &[PathBuf]) -> Vec<(String, PathBuf)> {
    let Some(meta) = read_meta(snap) else { return Vec::new() };
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    for (key, from) in meta.sources {
        if !plain(Path::new(&key)) || Path::new(&key).components().count() != 1 || out.iter().any(|(k, _)| k.eq_ignore_ascii_case(&key)) {
            continue;
        }
        if let Some(mine) = plan_sources.iter().find(|p| folder_key(p) == folder_key(&from)) {
            out.push((key, mine.clone()));
        }
    }
    out
}

/// Where a path of a snapshot (`<source key>\…`) goes back to, from `origins`: None if it has no place on this PC.
pub fn place(origins: &[(String, PathBuf)], rel: &Path) -> Option<PathBuf> {
    if !plain(rel) {
        return None;
    }
    let mut comps = rel.components();
    let key = comps.next()?.as_os_str().to_string_lossy().into_owned();
    let rest: PathBuf = comps.collect();
    let src = origins.iter().find(|(k, _)| k.eq_ignore_ascii_case(&key)).map(|(_, p)| p.clone())?;
    Some(if rest.as_os_str().is_empty() { src } else { src.join(rest) })
}

/// Where a path of a snapshot goes back to.
pub fn restore_target(rel: &Path, to: &Target) -> Option<PathBuf> {
    if !plain(rel) {
        return None;
    }
    match to {
        Target::Folder(d) => Some(d.join(rel.file_name()?)),
        Target::Original(origins) => place(origins, rel),
    }
}

/// Text from the destination as it is shown: the controls that reorder text (a name that reads "invoice.pdf" but is
/// "…\u{202E}fdp.exe") and other control characters are shown as "�".
pub fn shown(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_control() || matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}') { '\u{FFFD}' } else { c }
        })
        .collect()
}

/// Gives a file written under a temporary name its real one. A file that has that name is kept first, under another
/// (`aside`). If anything fails the name still holds what it held. True: a file was kept.
fn put_in_place(part: &Path, dst: &Path, aside: &str) -> io::Result<bool> {
    let kept = dst.exists().then(|| aside_name(dst, aside));
    let r = match &kept {
        Some(k) => fs::rename(dst, k).map_err(|_| io::Error::other("could not keep the file that is there")).and_then(|_| {
            fs::rename(part, dst).inspect_err(|_| {
                let _ = fs::rename(k, dst);
            })
        }),
        None => fs::rename(part, dst),
    };
    if r.is_err() {
        let _ = fs::remove_file(part);
    }
    r.map(|_| kept.is_some())
}

/// Puts a file or a folder of a snapshot back. Nothing is overwritten: a different file already there is renamed
/// ("… (before restore <label>)") once the one to restore is whole on the disk, an identical one is left alone.
pub fn restore(snap: &Path, rel: &Path, to: &Target, label: &str, stop: &AtomicBool, progress: &mut dyn FnMut(&Progress)) -> Result<Restored, Fail> {
    if !plain(rel) {
        return Err(Fail::Io("not in the backup".into()));
    }
    let from = snap.join(rel);
    let target = restore_target(rel, to).ok_or(Fail::Io("unknown source".into()))?;
    // what is read must be the backup's own: no link on the way from the snapshot to it
    let mut on_the_way = snap.to_path_buf();
    no_link(&on_the_way)?;
    for c in rel.components() {
        on_the_way.push(c);
        no_link(&on_the_way)?;
    }
    if !from.exists() {
        return Err(Fail::Io("not in the backup".into()));
    }
    let mut out = Restored { to: target.clone(), ..Default::default() };
    let list: Vec<(PathBuf, u64)> = if from.is_dir() {
        let (files, unread) = walk(&from);
        out.errors = unread;
        files
    } else {
        vec![(PathBuf::new(), fs::metadata(&from).map(|m| m.len()).unwrap_or(0))]
    };
    let mut prog = Progress { phase: Phase::Copying, total: list.len() as u64, bytes_total: list.iter().map(|f| f.1).sum(), ..Default::default() };
    progress(&prog);
    if from.is_dir() {
        // the folders come back too, the empty ones included; a folder made here is hidden when the saved one is
        // (parents first: `dirs_under` gives a folder before what it holds)
        for d in std::iter::once(PathBuf::new()).chain(dirs_under(&from)) {
            let (saved, t) = if d.as_os_str().is_empty() { (from.clone(), target.clone()) } else { (from.join(&d), target.join(&d)) };
            if !t.exists() {
                let _ = fs::create_dir_all(&t);
                if fs::symlink_metadata(&saved).is_ok_and(|m| hidden(&m)) {
                    set_hidden(&t, true);
                }
            }
        }
    }
    let aside = format!("before restore {label}");
    let (mut files_seen, mut bytes_seen) = (0u64, 0u64);
    for (r, size) in list {
        // (what came before this file is done, however it went)
        (prog.done, prog.bytes_done) = (files_seen, bytes_seen);
        files_seen += 1;
        bytes_seen += size;
        if stop.load(Ordering::Relaxed) {
            out.stopped = true;
            break;
        }
        let (src, dst) = if r.as_os_str().is_empty() { (from.clone(), target.clone()) } else { (from.join(&r), target.join(&r)) };
        let md = match fs::metadata(&src) {
            Ok(m) => m,
            Err(e) => {
                out.errors.push((src.display().to_string(), e.to_string()));
                continue;
            }
        };
        let mtime = md.modified().ok();
        prog.current = dst.display().to_string();
        progress(&prog);
        if dst.exists() {
            match same(&src, md.len(), mtime.unwrap_or(UNIX_EPOCH), None, &dst, false, stop) {
                Same::Yes | Same::YesButDate => {
                    out.same += 1;
                    continue;
                }
                Same::No if dst.is_dir() => {
                    out.errors.push((dst.display().to_string(), "could not keep the file that is there".into()));
                    continue;
                }
                Same::No => {}
            }
        }
        let mut said = |n: u64| {
            prog.bytes_done = bytes_seen - size + n.min(size);
            progress(&prog);
        };
        let done =
            write_part(&src, &dst, mtime, hidden(&md), None, stop, &mut said).and_then(|(part, _, _)| put_in_place(&part, &dst, &aside).map_err(CopyErr::Dest));
        match done {
            Ok(kept) => {
                out.files += 1;
                out.kept += kept as u64;
            }
            Err(CopyErr::Stopped) => {
                out.stopped = true;
                break;
            }
            Err(CopyErr::Source(e) | CopyErr::Dest(e)) => out.errors.push((dst.display().to_string(), e.to_string())),
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::atomic::AtomicUsize, time::Duration};

    static N: AtomicUsize = AtomicUsize::new(0);

    thread_local! {
        /// The next writes of this test that find the disk full.
        static FULL: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
        /// The biggest file the drive of this test can hold.
        static MOST: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
        /// The drive of this test has no hard links (exFAT, FAT32, some shares).
        static NO_LINKS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    pub(super) fn most() -> Option<u64> {
        MOST.get()
    }
    pub(super) fn no_links() -> bool {
        NO_LINKS.get()
    }

    /// Called before each write of a copy.
    pub(super) fn disk_full() -> io::Result<()> {
        FULL.with(|f| match f.get() {
            0 => Ok(()),
            n => {
                f.set(n - 1);
                Err(io::Error::from_raw_os_error(112))
            }
        })
    }

    /// Names of the versions kept, oldest first.
    fn kept(s: &Setup) -> Vec<String> {
        versions(&s.plan.root(&s.dest)).into_iter().map(|v| v.0).collect()
    }

    /// Five versions, each with its own `a.txt`, then a sixth content waiting for its backup.
    fn five() -> Setup {
        let s = setup(Mode::Versions);
        for i in 1..=5 {
            put(&s.src.join("a.txt"), &format!("alpha {i}"));
            go(&s, &format!("v{i}"), 1000 * i);
        }
        put(&s.src.join("a.txt"), "alpha 6");
        s
    }

    #[test]
    fn a_full_disk_frees_what_the_plan_no_longer_keeps_and_carries_on() {
        let mut s = five();
        s.plan.keep_versions = 2;
        FULL.set(1);
        let r = go(&s, "v6", 6000);
        assert_eq!((r.pruned, r.room, r.errors.len()), (4, 0, 0));
        assert_eq!(kept(&s), vec!["v5", "v6"]);
        assert_eq!(read(&vdir(&s, "v6").join("a.txt")), "alpha 6");
        assert_eq!(read(&vdir(&s, "v5").join("a.txt")), "alpha 5");
        assert_eq!(read(&vdir(&s, "v6").join("sub/deep/c.txt")), "charlie", "shared files survive");
    }

    #[test]
    fn a_full_disk_never_costs_a_version_the_plan_keeps_unless_asked() {
        let mut s = five();
        let stop = AtomicBool::new(false);
        FULL.set(u32::MAX);
        assert_eq!(run(&s.plan, &s.dest, "v6", 6000, &stop, &mut |_| {}), Err(Fail::DestFull));
        assert_eq!(kept(&s), vec!["v1", "v2", "v3", "v4", "v5"]);
        let root = s.plan.root(&s.dest);
        assert!(!files_under(&root).iter().any(|(f, _)| f.to_string_lossy().ends_with(PART)), "no half-written file stays");
        // asked: the oldest go, one at a time, no more than needed; the interrupted run is carried on
        s.plan.make_room = true;
        FULL.set(2);
        let r = go(&s, "v6", 6000);
        assert_eq!((r.room, r.pruned), (2, 0));
        assert_eq!(kept(&s), vec!["v3", "v4", "v5", "v6"]);
        assert_eq!(read(&vdir(&s, "v6").join("a.txt")), "alpha 6");
        // never the last three, however full the disk is
        put(&s.src.join("a.txt"), "alpha 7");
        FULL.set(u32::MAX);
        assert_eq!(run(&s.plan, &s.dest, "v7", 7000, &stop, &mut |_| {}), Err(Fail::DestFull));
        assert_eq!(kept(&s), vec!["v4", "v5", "v6"]);
        assert_eq!(read(&vdir(&s, "v4").join("a.txt")), "alpha 4");
        FULL.set(0);
    }

    #[test]
    fn a_drive_that_rounds_the_dates_is_not_read_again() {
        let t = Tmp::new();
        let (a, b) = (t.0.join("a.bin"), t.0.join("b.bin"));
        put(&a, "same size 1");
        put(&b, "same size 2");
        let at = UNIX_EPOCH + Duration::from_millis(1_700_000_001_300);
        fs::File::options().write(true).open(&a).unwrap().set_modified(at).unwrap();
        set_time(&b, 1_700_000_002);
        // (stopped: a file that would be read answers No)
        let stop = AtomicBool::new(true);
        assert!(matches!(same(&a, 11, at, None, &b, true, &stop), Same::Yes));
        assert!(matches!(same(&a, 11, at, None, &b, false, &stop), Same::No));
        set_time(&b, 1_700_000_005);
        assert!(matches!(same(&a, 11, at, None, &b, true, &stop), Same::No), "four seconds: another date");
        // Windows' own drive is NTFS: its dates are exact
        assert!(!crate::sys::coarse_dates(Path::new(&format!("{}\\", std::env::var("SystemDrive").unwrap_or("C:".into())))));
    }

    #[test]
    fn the_newest_version_is_the_last_one_made_whatever_its_name() {
        let mut s = setup(Mode::Versions);
        go(&s, "2026-10-25 02-50-00", 1000);
        put(&s.src.join("a.txt"), "alpha 2");
        // the clocks went back: an earlier name, a later moment
        go(&s, "2026-10-25 02-10-00", 2000);
        assert_eq!(kept(&s), vec!["2026-10-25 02-50-00", "2026-10-25 02-10-00"]);
        assert_eq!(held(&s.plan.root(&s.dest)).versions, 2);
        s.plan.keep_versions = 1;
        // nothing changed since the newest: everything is shared with it
        let r = go(&s, "2026-10-25 02-20-00", 3000);
        assert_eq!((r.copied, r.linked), (0, 3));
        assert_eq!(kept(&s), vec!["2026-10-25 02-20-00"]);
        // a PC whose clock is wrong: the version just made stays
        put(&s.src.join("a.txt"), "alpha 3");
        go(&s, "2001-01-01 00-00-00", 5);
        assert!(kept(&s).contains(&"2001-01-01 00-00-00".to_string()));
        assert_eq!(read(&vdir(&s, "2001-01-01 00-00-00").join("a.txt")), "alpha 3");
    }

    #[test]
    fn taking_a_source_out_never_moves_another_into_its_folder() {
        for mode in [Mode::Mirror, Mode::Versions] {
            let t = Tmp::new();
            let (a, b, c) = (t.0.join("one").join("Photos"), t.0.join("two").join("Photos"), t.0.join("three").join("Photos"));
            put(&a.join("x.jpg"), "a");
            put(&b.join("y.jpg"), "b");
            put(&c.join("z.jpg"), "c");
            let dest = t.0.join("dest");
            fs::create_dir_all(&dest).unwrap();
            let mut plan = Plan { name: "P".into(), sources: vec![a, b.clone()], dest: dest.clone(), mode, ..Default::default() };
            let stop = AtomicBool::new(false);
            run(&plan, &dest, "r1", 1000, &stop, &mut |_| {}).unwrap();
            plan.sources = vec![b.clone()];
            let r = run(&plan, &dest, "r2", 2000, &stop, &mut |_| {}).unwrap();
            assert_eq!((r.copied, r.unchanged, r.removed), (0, 1, 1), "{mode:?}: only the source taken out goes to the removed files");
            let snap = if mode == Mode::Mirror { plan.root(&dest).join(CURRENT) } else { plan.root(&dest).join(VERSIONS).join("r2") };
            assert_eq!(read(&snap.join("Photos (2)/y.jpg")), "b");
            assert_eq!(read(&plan.root(&dest).join(DELETED).join("r2").join("Photos/x.jpg")), "a");
            // a new source of the same name takes the free one
            plan.sources = vec![c, b];
            run(&plan, &dest, "r3", 3000, &stop, &mut |_| {}).unwrap();
            let snap = if mode == Mode::Mirror { snap } else { plan.root(&dest).join(VERSIONS).join("r3") };
            assert_eq!((read(&snap.join("Photos (2)/y.jpg")), read(&snap.join("Photos/z.jpg"))), ("b".into(), "c".into()));
        }
        // names written by someone else at the destination are not followed
        let p = PathBuf::from(r"C:\Photos");
        for bad in ["..", r"..\..\x", r"C:\Windows", "a/b", "", META] {
            assert_eq!(source_keys(std::slice::from_ref(&p), &[(bad.into(), p.clone())]), vec!["Photos"], "{bad}");
        }
        assert_eq!(
            source_keys(&[p.clone(), PathBuf::from(r"D:\Photos")], &[("X".into(), p.clone()), ("X".into(), PathBuf::from(r"D:\Photos"))]),
            vec!["X", "Photos"]
        );
    }

    #[test]
    fn a_file_of_the_pc_is_found_in_the_backups() {
        let s = five();
        fs::remove_file(s.src.join("sub/b.txt")).unwrap();
        go(&s, "v6", 6000);
        let snaps = snapshots(&s.plan.root(&s.dest));
        let at = |rel: &str| locate(&snaps, &s.plan.sources, &s.src.join(rel)).map(|(i, r)| (snaps[i].stamp.clone(), norm(&r)));
        assert_eq!(at("a.txt"), Some(("v6".into(), "documents/a.txt".into())));
        assert_eq!(at("sub/b.txt"), Some(("v5".into(), "documents/sub/b.txt".into())), "gone since: the newest version that has it");
        assert_eq!(at("sub"), Some(("v6".into(), "documents/sub".into())));
        assert_eq!(at("nowhere.txt"), None);
        assert_eq!(locate(&snaps, &s.plan.sources, &s.src), Some((0, PathBuf::from("Documents"))));
        assert_eq!(locate(&snaps, &s.plan.sources, &s.dest), None);
        // the plan whose folder is the nearest
        let inner = Plan { sources: vec![s.src.join("SUB")], ..Default::default() };
        let plans = [s.plan.clone(), inner];
        assert_eq!((plan_of(&plans, &s.src.join("sub/x.txt")), plan_of(&plans, &s.src.join("a.txt")), plan_of(&plans, &s.dest)), (Some(1), Some(0), None));
    }

    #[test]
    fn a_removal_cut_short_never_passes_for_a_version() {
        let mut s = five();
        let root = s.plan.root(&s.dest);
        // cut short: renamed, some of its files gone
        fs::rename(root.join(VERSIONS).join("v1"), root.join(VERSIONS).join(format!("v1{GOING}"))).unwrap();
        fs::create_dir_all(root.join(DELETED).join(format!("d1{GOING}"))).unwrap();
        assert_eq!(kept(&s), vec!["v2", "v3", "v4", "v5"]);
        assert_eq!(snapshots(&root).len(), 4);
        go(&s, "v6", 6000);
        assert!(!root.join(VERSIONS).join(format!("v1{GOING}")).exists() && !root.join(DELETED).join(format!("d1{GOING}")).exists());
        // a version of which a file is open stays whole
        use std::os::windows::fs::OpenOptionsExt;
        let open = fs::File::options().read(true).share_mode(1).open(vdir(&s, "v2").join("a.txt")).unwrap();
        s.plan.keep_versions = 1;
        assert_eq!(prune(&s.plan, &root, 7000, None), 3);
        assert_eq!(kept(&s), vec!["v2", "v6"]);
        assert_eq!(read(&vdir(&s, "v2").join("sub/b.txt")), "bravo");
        drop(open);
        assert_eq!(prune(&s.plan, &root, 7000, None), 1);
    }

    #[test]
    fn a_restore_that_fails_leaves_the_file_in_place() {
        let s = setup(Mode::Versions);
        go(&s, "v1", 1000);
        put(&s.src.join("a.txt"), "alpha now");
        let snap = s.plan.root(&s.dest).join(VERSIONS).join("v1");
        let here = Target::Original(origins(&snap, &s.plan.sources));
        let stop = AtomicBool::new(false);
        let names = |d: &Path| list(d).into_iter().map(|e| e.name).collect::<Vec<_>>();
        let before = names(&s.src);
        FULL.set(1);
        let r = restore(&snap, Path::new("Documents/a.txt"), &here, "v1", &stop, &mut |_| {}).unwrap();
        assert_eq!((r.files, r.kept, r.errors.len()), (0, 0, 1));
        assert_eq!(read(&s.src.join("a.txt")), "alpha now");
        assert_eq!(names(&s.src), before, "nothing is left behind");
        // the file in place is held by a program: it stays, nothing half done
        use std::os::windows::fs::OpenOptionsExt;
        let open = fs::File::options().read(true).share_mode(1).open(s.src.join("a.txt")).unwrap();
        let r = restore(&snap, Path::new("Documents/a.txt"), &here, "v1", &stop, &mut |_| {}).unwrap();
        assert_eq!((r.files, r.kept, r.errors.len()), (0, 0, 1));
        drop(open);
        assert_eq!((read(&s.src.join("a.txt")), names(&s.src)), ("alpha now".into(), before));
    }

    #[test]
    fn a_restore_says_how_far_it_is_and_stops_when_asked() {
        let s = setup(Mode::Versions);
        for i in 0..10 {
            put(&s.src.join(format!("many/f{i}.txt")), "0123456789");
        }
        go(&s, "v1", 1000);
        let snap = s.plan.root(&s.dest).join(VERSIONS).join("v1");
        let out = s.dest.with_file_name("Restored");
        let stop = AtomicBool::new(false);
        let mut last = Progress::default();
        let r = restore(&snap, Path::new("Documents/many"), &Target::Folder(out.clone()), "v1", &stop, &mut |p| {
            assert!(p.bytes_done >= last.bytes_done && p.bytes_done <= p.bytes_total);
            last = p.clone();
            if p.done == 4 {
                stop.store(true, Ordering::Relaxed);
            }
        })
        .unwrap();
        assert_eq!((last.total, last.bytes_total), (10, 100));
        assert!(r.stopped && r.files == 4, "{r:?}");
        assert_eq!(files_under(&out).len(), 4, "whole files only");
    }

    /// A folder nobody can list, until the end of the test (a right taken away in the test's own temp folder).
    struct Denied(PathBuf);
    impl Denied {
        fn new(p: &Path) -> Denied {
            let ok = std::process::Command::new("icacls").arg(p).args(["/deny", "*S-1-1-0:(RD)"]).output().unwrap().status.success();
            assert!(ok && fs::read_dir(p).is_err(), "icacls {}", p.display());
            Denied(p.to_path_buf())
        }
    }
    impl Drop for Denied {
        fn drop(&mut self) {
            let _ = std::process::Command::new("icacls").arg(&self.0).args(["/remove:d", "*S-1-1-0"]).output();
        }
    }

    #[test]
    fn a_new_plan_never_takes_the_folder_of_a_deleted_one() {
        let t = Tmp::new();
        let (photos, docs, music, dest) = (t.0.join("Photos"), t.0.join("Documents"), t.0.join("Music"), t.0.join("USB"));
        put(&photos.join("x.jpg"), "x");
        put(&docs.join("a.txt"), "a");
        fs::create_dir_all(&dest).unwrap();
        let both = [photos.clone(), docs.clone()];
        let old = Plan { id: 1, name: "Backup 1".into(), folder: "Backup 1".into(), sources: both.to_vec(), dest: dest.clone(), ..Default::default() };
        let stop = AtomicBool::new(false);
        run_as(&old, &dest, "v1", 1000, "me", &stop, &mut |_| {}).unwrap();
        // the plan is deleted; another one gets the same name
        let folder = |sources: &[PathBuf]| free_folder(&dest, "Backup 1", sources, "me", |_| false);
        assert_eq!(folder(std::slice::from_ref(&music)), "Backup 1 (2)", "other folders");
        assert_eq!(folder(std::slice::from_ref(&docs)), "Backup 1 (2)", "one of its two folders: the photos would leave");
        assert_eq!(folder(&both), "Backup 1", "the same folders carry on");
        assert_eq!(folder(&[both.to_vec(), vec![music.clone()]].concat()), "Backup 1", "and more");
        // a mirror, and files removed long ago, count too
        let root = dest.join(ROOT).join("Backup 1");
        fs::rename(root.join(VERSIONS).join("v1"), root.join(CURRENT)).unwrap();
        assert_eq!(folder(std::slice::from_ref(&docs)), "Backup 1 (2)");
        fs::create_dir_all(root.join(DELETED)).unwrap();
        fs::rename(root.join(CURRENT), root.join(DELETED).join("d1")).unwrap();
        assert_eq!(folder(std::slice::from_ref(&docs)), "Backup 1 (2)");
        // a copy that does not say where it comes from may be anybody's
        fs::remove_file(root.join(DELETED).join("d1").join(META)).unwrap();
        assert_eq!(folder(&both), "Backup 1 (2)");
    }

    /// The drive was away when the plan was saved: the name could not be compared with what is there. The first run does.
    #[test]
    fn a_plan_finds_out_at_its_first_run_that_a_folder_is_another_ones() {
        let t = Tmp::new();
        let (photos, docs, dest) = (t.0.join("Photos"), t.0.join("Documents"), t.0.join("USB"));
        put(&photos.join("x.jpg"), "x");
        put(&docs.join("a.txt"), "a");
        fs::create_dir_all(&dest).unwrap();
        let plan = |id, sources: &[&PathBuf]| Plan {
            id,
            name: "Backup 1".into(),
            folder: "Backup 1".into(),
            sources: sources.iter().map(|p| p.to_path_buf()).collect(),
            dest: dest.clone(),
            keep_versions: 1,
            ..Default::default()
        };
        let stop = AtomicBool::new(false);
        let go = |p: &Plan, stamp: &str, now| run_as(p, &dest, stamp, now, "me", &stop, &mut |_| {}).unwrap();
        let own = |p: &Plan, runs: &[u64]| own_folder(p, &dest, "me", &[], runs);
        let old = plan(1, &[&photos, &docs]);
        go(&old, "v1", 1000);
        let root = old.root(&dest);
        assert_eq!(read_owner(&root), Some(Owner { machine: "me".into(), plan: 1 }));
        for sources in [vec![&docs], vec![&photos]] {
            let mut new = plan(2, &sources);
            assert_eq!(own(&new, &[]).as_deref(), Some("Backup 1 (2)"));
            // (nor when it already worked elsewhere, before its destination was changed)
            assert_eq!(own(&new, &[500]).as_deref(), Some("Backup 1 (2)"));
            new.folder = "Backup 1 (2)".into();
            go(&new, "w1", 2000);
            go(&new, "w2", 3000);
            assert_eq!(read(&root.join(VERSIONS).join("v1/Photos/x.jpg")), "x");
            assert!(!root.join(DELETED).exists());
            fs::remove_dir_all(new.root(&dest)).unwrap();
        }
        // the plan's own folder stays its own whatever its sources become
        let less = plan(1, &[&docs]);
        assert_eq!(own(&less, &[1000]), None);
        assert_eq!(own(&less, &[]), None);

        // a folder made before 2.3.1 does not name its plan: the runs of the plan are found in it
        fs::write(root.join(OWNER), r#"{ "machine": "me" }"#).unwrap();
        assert_eq!(own(&less, &[1000]), None);
        assert_eq!(own(&plan(2, &[&docs]), &[]).as_deref(), Some("Backup 1 (2)"));
        // (a copy that lost its description does not send a plan that has always run there to another folder)
        fs::remove_file(root.join(VERSIONS).join("v1").join(META)).unwrap();
        assert_eq!(own(&less, &[1000]), None);
        assert_eq!(own(&plan(2, &[&docs]), &[]).as_deref(), Some("Backup 1 (2)"));
        go(&less, "v2", 4000);
        assert_eq!(read_owner(&root), Some(Owner { machine: "me".into(), plan: 1 }), "named from now on");
        assert!(!root.join(SCRATCH).exists());
        // an older Plume Backup still reads it
        #[derive(Deserialize)]
        struct Before {
            machine: String,
        }
        assert_eq!(serde_json::from_slice::<Before>(&fs::read(root.join(OWNER)).unwrap()).unwrap().machine, "me");
    }

    #[test]
    fn a_file_too_big_for_the_drive_is_left_out_and_costs_nothing() {
        let mut s = five();
        s.plan.make_room = true;
        put(&s.src.join("film.mp4"), "twelve bytes");
        MOST.set(Some(8));
        // (what such a drive answers when the file is tried anyway)
        FULL.set(0);
        let r = go(&s, "v6", 6000);
        MOST.set(None);
        assert_eq!((r.copied, r.room, r.pruned), (1, 0, 0), "a.txt is copied, no version goes");
        assert_eq!(r.errors.len(), 1);
        assert!(r.errors[0].0.ends_with("film.mp4"));
        assert_eq!(kept(&s).len(), 6);
        assert_eq!(read(&vdir(&s, "v6").join("a.txt")), "alpha 6");
        assert!(!vdir(&s, "v6").join("film.mp4").exists());
    }

    #[test]
    fn a_drive_that_goes_away_midway_is_not_a_good_backup() {
        for (mode, at) in [(Mode::Mirror, 1), (Mode::Mirror, 3), (Mode::Versions, 1)] {
            let s = setup(mode);
            // (the "drive": a junction to the destination, taken away while the run writes)
            let drive = s._t.0.join("drive");
            junction(&drive, &s.dest);
            let stop = AtomicBool::new(false);
            let r = run(&s.plan, &drive, "r1", 1000, &stop, &mut |p| {
                if p.phase == Phase::Copying && p.done == at {
                    let _ = fs::remove_dir(&drive);
                }
            });
            assert!(matches!(r, Err(Fail::Io(_))), "{mode:?} {at}: {r:?}");
            assert!(snapshots(&s.plan.root(&s.dest)).iter().all(|x| !x.complete), "{mode:?} {at}");
            // back: the next run finishes the work
            assert!(go(&s, "r2", 2000).errors.is_empty());
            assert!(snapshots(&s.plan.root(&s.dest)).iter().all(|x| x.complete));
        }
        // one file the destination refuses: the others are backed up, the run is done
        let s = setup(Mode::Mirror);
        go(&s, "m1", 1000);
        put(&s.src.join("a.txt"), "alpha 2");
        put(&s.src.join("sub/b.txt"), "bravo 2");
        let cur = s.plan.root(&s.dest).join(CURRENT).join("Documents");
        use std::os::windows::fs::OpenOptionsExt;
        let open = fs::File::options().read(true).share_mode(1).open(cur.join("a.txt")).unwrap();
        let r = go(&s, "m2", 2000);
        drop(open);
        assert_eq!((r.copied, r.errors.len()), (1, 1), "{:?}", r.errors);
        assert_eq!((read(&cur.join("a.txt")), read(&cur.join("sub/b.txt"))), ("alpha".into(), "bravo 2".into()));
    }

    #[test]
    fn a_file_only_an_older_version_holds_is_found() {
        let s = setup(Mode::Versions);
        put(&s.src.join("x-ray.png"), "x");
        go(&s, "v1", 1000);
        go(&s, "v2", 2000);
        fs::remove_file(s.src.join("x-ray.png")).unwrap();
        go(&s, "v3", 3000);
        go(&s, "v4", 4000);
        let root = s.plan.root(&s.dest);
        let stop = AtomicBool::new(false);
        let hits = |q: &str| find(q, &snapshots(&root), 100, &stop, &mut |_| {}).unwrap();
        assert_eq!(hits("x-ray")[0].snap, root.join(DELETED).join("v3"));
        // the removed files are kept fewer days than the versions
        assert!(remove_snapshot(&root.join(DELETED).join("v3")));
        let h = hits("x-ray");
        assert_eq!(h.len(), 1, "{h:?}");
        assert_eq!((h[0].change, h[0].snap.clone()), (Some(Change::Removed), root.join(VERSIONS).join("v2")), "the newest version that has it");
        assert!(h[0].snap.join(&h[0].rel).is_file());
        assert!(hits("nowhere").is_empty());
        assert_eq!(hits("a.txt")[0].change, None);
        // one name found in the newest copy, the other one in an older version: the first is said at once
        put(&s.src.join("x-ray notes.txt"), "n");
        go(&s, "v5", 5000);
        let mut first = Vec::new();
        let all = find("x-ray", &snapshots(&root), 100, &stop, &mut |f| first.push(f)).unwrap();
        let names = |v: &[Found]| v.iter().map(|f| f.rel.file_name().unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert_eq!((first.len(), names(&first[0]), names(&all)), (1, vec!["x-ray notes.txt".into()], vec!["x-ray notes.txt".into(), "x-ray.png".into()]));
        // versions made before 2.0 do not say what they saw go
        for (_, v) in versions(&root) {
            write_meta(&v, &Meta { changed: None, removed: None, ..read_meta(&v).unwrap() }).unwrap();
        }
        assert_eq!(names(&hits("ray png")), ["x-ray.png"]);
    }

    #[test]
    fn a_folder_that_cannot_be_carried_over_never_passes_for_kept() {
        let s = setup(Mode::Versions);
        go(&s, "v1", 1000);
        let denied = Denied::new(&s.src.join("sub"));
        NO_LINKS.set(true);
        // the drive is full, or Stop is pressed, once every file that can be read is done
        for (full, why) in [(true, Fail::DestFull), (false, Fail::Stopped)] {
            let stop = AtomicBool::new(false);
            let r = run(&s.plan, &s.dest, "v2", 2000, &stop, &mut |p| {
                if p.phase == Phase::Copying && p.total > 0 && p.done == p.total {
                    if full { FULL.set(u32::MAX) } else { stop.store(true, Ordering::Relaxed) }
                }
            });
            FULL.set(0);
            assert_eq!(r, Err(why));
            assert_eq!(kept(&s), vec!["v1"], "no version without these files");
        }
        // a copy that cannot be read is said
        use std::os::windows::fs::OpenOptionsExt;
        let held = fs::File::options().read(true).share_mode(0).open(vdir(&s, "v1").join("sub/b.txt")).unwrap();
        let r = go(&s, "v3", 3000);
        drop(held);
        assert!(r.errors.iter().any(|(p, _)| p.ends_with("b.txt")), "{:?}", r.errors);
        assert_eq!(read(&vdir(&s, "v3").join("sub/deep/c.txt")), "charlie");
        NO_LINKS.set(false);
        drop(denied);
    }

    #[test]
    fn what_a_mirror_cut_short_set_aside_says_what_it_is() {
        let s = setup(Mode::Mirror);
        go(&s, "m1", 1000);
        // a file that became a folder: it goes to the removed files before the first copy
        fs::remove_file(s.src.join("a.txt")).unwrap();
        put(&s.src.join("a.txt/inner.txt"), "inside");
        let stop = AtomicBool::new(false);
        let r = run(&s.plan, &s.dest, "m2", 2000, &stop, &mut |p| {
            if p.phase == Phase::Copying && p.done > 0 {
                stop.store(true, Ordering::Relaxed);
            }
        });
        assert_eq!(r, Err(Fail::Stopped));
        let root = s.plan.root(&s.dest);
        let aside = root.join(DELETED).join("m2");
        assert_eq!(read(&aside.join("Documents/a.txt")), "alpha");
        assert_eq!(origins(&aside, &s.plan.sources), vec![("Documents".to_string(), s.src.clone())], "it can go back to its place");
        let d = snapshots(&root).into_iter().find(|x| x.kind == Kind::Deleted).unwrap();
        assert_eq!((d.files, d.time), (1, 2000));
        // the next run finishes; nothing more is set aside, and no empty folder is made
        go(&s, "m3", 3000);
        assert_eq!(fs::read_dir(root.join(DELETED)).unwrap().count(), 1);
    }

    /// What an interrupted mirror left is counted at the next run, never through a link.
    #[test]
    fn removed_files_are_counted_only_in_real_folders() {
        let s = setup(Mode::Mirror);
        go(&s, "m1", 1000);
        let del = s.plan.root(&s.dest).join(DELETED);
        let begun = Meta { time: 500, ..Default::default() };
        let (real, linked, away) = (del.join("cut"), del.join("linked"), s._t.0.join("elsewhere"));
        for d in [&real, &away] {
            put(&d.join("Documents/x.txt"), "x");
            write_meta(d, &begun).unwrap();
        }
        junction(&linked, &away);
        // (a real folder that holds a link)
        let held = del.join("held");
        put(&held.join("Documents/y.txt"), "y");
        write_meta(&held, &begun).unwrap();
        junction(&held.join("Documents/link"), &away);
        go(&s, "m2", 2000);
        let of = |d: &Path| read_meta(d).map(|m| (m.complete, m.files, m.time)).unwrap();
        assert_eq!(of(&real), (true, 1, 500));
        assert_eq!((of(&away), of(&held)), ((false, 0, 500), (false, 0, 500)));
    }

    /// A folder of the version before that cannot be read may hold files that left the sources: it is said.
    #[test]
    fn a_folder_of_the_version_before_that_does_not_read_is_said() {
        let s = setup(Mode::Versions);
        go(&s, "v1", 1000);
        let denied = Denied::new(&vdir(&s, "v1").join("sub"));
        let r = go(&s, "v2", 2000);
        drop(denied);
        assert_eq!(r.errors.len(), 1, "{:?}", r.errors);
        assert!(Path::new(&r.errors[0].0).ends_with("v1/Documents/sub"), "{:?}", r.errors);
        assert_eq!(read(&vdir(&s, "v2").join("sub/b.txt")), "bravo");
        assert!(go(&s, "v3", 3000).errors.is_empty(), "once");
    }

    #[test]
    fn a_restore_says_what_it_could_not_read() {
        let s = setup(Mode::Versions);
        go(&s, "v1", 1000);
        let snap = s.plan.root(&s.dest).join(VERSIONS).join("v1");
        let denied = Denied::new(&snap.join("Documents/sub"));
        let out = s._t.0.join("Restored");
        let stop = AtomicBool::new(false);
        let r = restore(&snap, Path::new("Documents"), &Target::Folder(out.clone()), "v1", &stop, &mut |_| {}).unwrap();
        drop(denied);
        assert_eq!((r.files, r.errors.len()), (1, 1), "{r:?}");
        assert!(Path::new(&r.errors[0].0).ends_with("Documents/sub"), "{r:?}");
        assert_eq!(read(&out.join("Documents/a.txt")), "alpha");
    }

    /// A fresh folder in the system's temp folder (removed at the end of the test).
    struct Tmp(PathBuf);
    impl Tmp {
        fn new() -> Tmp {
            let p = std::env::temp_dir().join(format!("plume-backup-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).unwrap();
            Tmp(p)
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn put(p: &Path, text: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    fn read(p: &Path) -> String {
        fs::read_to_string(p).unwrap_or_else(|_| panic!("missing {}", p.display()))
    }
    fn set_time(p: &Path, secs: u64) {
        fs::File::options().write(true).open(p).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(secs)).unwrap();
    }

    struct Setup {
        _t: Tmp,
        src: PathBuf,
        dest: PathBuf,
        plan: Plan,
    }

    fn setup(mode: Mode) -> Setup {
        let t = Tmp::new();
        let src = t.0.join("Documents");
        let dest = t.0.join("USB");
        put(&src.join("a.txt"), "alpha");
        put(&src.join("sub/b.txt"), "bravo");
        put(&src.join("sub/deep/c.txt"), "charlie");
        fs::create_dir_all(src.join("empty")).unwrap();
        fs::create_dir_all(&dest).unwrap();
        let plan = Plan { id: 1, name: "Docs".into(), sources: vec![src.clone()], dest: dest.clone(), mode, ..Default::default() };
        Setup { _t: t, src, dest, plan }
    }

    fn go(s: &Setup, stamp: &str, now: u64) -> Report {
        let stop = AtomicBool::new(false);
        run(&s.plan, &s.dest, stamp, now, &stop, &mut |_| {}).unwrap()
    }

    fn vdir(s: &Setup, stamp: &str) -> PathBuf {
        s.plan.root(&s.dest).join(VERSIONS).join(stamp).join("Documents")
    }

    /// The cost of putting each copy on the disk before it takes its name: `cargo test -p plume-backup --profile fast
    /// many_small_files -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn many_small_files() {
        let s = setup(Mode::Versions);
        for i in 0..3000 {
            put(&s.src.join(format!("many/{}/f{i}.txt", i % 30)), "a small file");
        }
        let t0 = std::time::Instant::now();
        let r = go(&s, "2026-01-01 10-00-00", 1000);
        eprintln!("{} files copied in {:.2} s", r.copied, t0.elapsed().as_secs_f64());
    }

    #[test]
    fn a_file_that_became_a_folder_is_backed_up_in_the_same_run() {
        let s = setup(Mode::Mirror);
        go(&s, "m1", 1000);
        fs::remove_file(s.src.join("a.txt")).unwrap();
        put(&s.src.join("a.txt/inner.txt"), "inside");
        let r = go(&s, "m2", 2000);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        let cur = s.plan.root(&s.dest).join(CURRENT).join("Documents");
        assert_eq!(read(&cur.join("a.txt/inner.txt")), "inside");
        assert_eq!(read(&s.plan.root(&s.dest).join(DELETED).join("m2").join("Documents").join("a.txt")), "alpha");
    }

    #[test]
    fn a_plan_folder_belongs_to_one_pc() {
        let s = setup(Mode::Mirror);
        let stop = AtomicBool::new(false);
        run_as(&s.plan, &s.dest, "m1", 1000, "pc-a", &stop, &mut |_| {}).unwrap();
        let root = s.plan.root(&s.dest);
        assert_eq!(owner_of(&root).as_deref(), Some("pc-a"));
        // the same plan name on another PC: refused, nothing touched
        let other = Plan { sources: vec![s.dest.parent().unwrap().join("Other")], ..s.plan.clone() };
        fs::create_dir_all(&other.sources[0]).unwrap();
        assert_eq!(run_as(&other, &s.dest, "m2", 2000, "pc-b", &stop, &mut |_| {}), Err(Fail::OtherPc));
        assert_eq!(read(&root.join(CURRENT).join("Documents").join("a.txt")), "alpha");
        // a new plan there gets its own folder; a plan whose folder turns out to be another PC's takes one by itself
        assert_eq!(free_folder(&s.dest, "Docs", &other.sources, "pc-b", |_| false), "Docs (2)");
        assert_eq!(own_folder(&other, &s.dest, "pc-b", &[], &[]).as_deref(), Some("Docs (2)"));
        assert_eq!(own_folder(&other, &s.dest, "pc-b", &["Docs (2)".into()], &[]).as_deref(), Some("Docs (3)"));
        assert_eq!(own_folder(&s.plan, &s.dest, "pc-a", &[], &[]), None);
        let moved = Plan { folder: own_folder(&other, &s.dest, "pc-b", &[], &[]).unwrap(), ..other.clone() };
        assert!(run_as(&moved, &s.dest, "m2", 2000, "pc-b", &stop, &mut |_| {}).is_ok(), "a first backup in its own folder");
        assert_eq!(owner_of(&moved.root(&s.dest)).as_deref(), Some("pc-b"));
        fs::remove_dir_all(moved.root(&s.dest)).unwrap();
        assert_eq!(free_folder(&s.dest, "Docs", &s.plan.sources, "pc-a", |_| false), "Docs");
        // a folder made before owners were written (1.9.0): adopted by the plan whose sources it holds, quietly
        fs::remove_file(root.join(OWNER)).unwrap();
        assert_eq!(run_as(&other, &s.dest, "m2", 2000, "pc-b", &stop, &mut |_| {}), Err(Fail::OtherPc));
        assert!(run_as(&s.plan, &s.dest, "m3", 3000, "pc-a", &stop, &mut |_| {}).is_ok());
        assert_eq!(owner_of(&root).as_deref(), Some("pc-a"));
    }

    #[test]
    fn one_run_at_a_time_in_a_plan_folder() {
        use std::os::windows::fs::OpenOptionsExt;
        let s = setup(Mode::Versions);
        let root = s.plan.root(&s.dest);
        fs::create_dir_all(&root).unwrap();
        // another run (another process) holds the folder
        let held = fs::File::options().read(true).write(true).create(true).truncate(false).share_mode(0).open(root.join(LOCK)).unwrap();
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let (plan, dest, st) = (s.plan.clone(), s.dest.clone(), stop.clone());
        let waiting = std::thread::spawn(move || run(&plan, &dest, "v1", 1000, &st, &mut |_| {}));
        std::thread::sleep(Duration::from_millis(900));
        assert!(!root.join(VERSIONS).exists(), "it waits, writing nothing");
        drop(held);
        let r = waiting.join().unwrap();
        assert!(r.is_ok(), "{r:?}");
        assert!(vdir(&s, "v1").join("a.txt").exists());
        let _ = stop;
    }

    #[test]
    fn first_run_copies_everything_and_the_next_only_what_changed() {
        let s = setup(Mode::Versions);
        let r = go(&s, "2026-01-01 10-00-00", 1000);
        assert_eq!((r.files, r.copied, r.linked), (3, 3, 0));
        let v1 = vdir(&s, "2026-01-01 10-00-00");
        assert_eq!(read(&v1.join("sub/deep/c.txt")), "charlie");
        assert!(v1.join("empty").is_dir(), "empty folders are kept");

        let r = go(&s, "2026-01-01 11-00-00", 2000);
        assert_eq!((r.copied, r.linked, r.unchanged), (0, 3, 3), "nothing changed: everything shared");

        put(&s.src.join("a.txt"), "alpha 2");
        put(&s.src.join("new.txt"), "new");
        let r = go(&s, "2026-01-01 12-00-00", 3000);
        assert_eq!((r.copied, r.linked), (2, 2));
        // the old version still has the old content, the new one the new
        assert_eq!(read(&v1.join("a.txt")), "alpha");
        let v3 = vdir(&s, "2026-01-01 12-00-00");
        assert_eq!(read(&v3.join("a.txt")), "alpha 2");
        assert_eq!(read(&v3.join("new.txt")), "new");
        assert_eq!(read(&v3.join("sub/b.txt")), "bravo");
        // the copy has the source's date
        let t = |p: &Path| fs::metadata(p).unwrap().modified().unwrap();
        assert_eq!(t(&v3.join("a.txt")), t(&s.src.join("a.txt")));
        assert_eq!(snapshots(&s.plan.root(&s.dest)).len(), 3);
    }

    #[test]
    fn unchanged_files_are_shared_not_copied() {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::{
            Foundation::HANDLE,
            Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle},
        };
        let links = |p: &Path| {
            let f = fs::File::open(p).unwrap();
            let mut info = BY_HANDLE_FILE_INFORMATION::default();
            unsafe { GetFileInformationByHandle(HANDLE(f.as_raw_handle()), &mut info).unwrap() };
            info.nNumberOfLinks
        };
        let s = setup(Mode::Versions);
        go(&s, "v1", 1000);
        go(&s, "v2", 2000);
        // the temp folder is on NTFS: one file, two names
        assert_eq!(links(&vdir(&s, "v2").join("a.txt")), 2);
        assert_eq!(links(&s.src.join("a.txt")), 1, "the source is never linked");
    }

    #[test]
    fn a_hash_decides_when_only_the_date_differs() {
        let s = setup(Mode::Versions);
        go(&s, "v1", 1000);
        // same size, same content, another date: not copied again
        set_time(&s.src.join("a.txt"), 1_600_000_000);
        // same size, other content, another date: copied
        put(&s.src.join("sub/b.txt"), "BRAVO");
        set_time(&s.src.join("sub/b.txt"), 1_600_000_000);
        let r = go(&s, "v2", 2000);
        assert_eq!(r.copied, 1);
        assert_eq!(read(&vdir(&s, "v2").join("sub/b.txt")), "BRAVO");
        assert_eq!(read(&vdir(&s, "v1").join("sub/b.txt")), "bravo");
    }

    #[test]
    fn mirror_keeps_removed_files_in_deleted_and_never_touches_the_source() {
        let s = setup(Mode::Mirror);
        let r = go(&s, "m1", 1000);
        assert_eq!(r.copied, 3);
        let cur = s.plan.root(&s.dest).join(CURRENT).join("Documents");
        assert_eq!(read(&cur.join("sub/b.txt")), "bravo");

        fs::remove_file(s.src.join("sub/b.txt")).unwrap();
        fs::remove_dir_all(s.src.join("sub/deep")).unwrap();
        put(&s.src.join("a.txt"), "alpha 2");
        let r = go(&s, "m2", 2000);
        assert_eq!((r.copied, r.removed), (1, 2));
        assert!(!cur.join("sub/b.txt").exists());
        assert!(!cur.join("sub/deep").exists(), "an empty folder gone from the source goes too");
        assert_eq!(read(&cur.join("a.txt")), "alpha 2");
        let del = s.plan.root(&s.dest).join(DELETED).join("m2").join("Documents");
        assert_eq!(read(&del.join("sub/b.txt")), "bravo");
        assert_eq!(read(&del.join("sub/deep/c.txt")), "charlie");
        // the source is as the test left it
        assert_eq!(read(&s.src.join("a.txt")), "alpha 2");
        assert!(s.src.join("empty").is_dir());
        let kinds: Vec<Kind> = snapshots(&s.plan.root(&s.dest)).iter().map(|x| x.kind).collect();
        assert_eq!(kinds, vec![Kind::Deleted, Kind::Mirror]);
    }

    #[test]
    fn versions_keep_removed_files_too() {
        let s = setup(Mode::Versions);
        go(&s, "v1", 1000);
        fs::remove_file(s.src.join("a.txt")).unwrap();
        let r = go(&s, "v2", 2000);
        assert_eq!(r.removed, 1);
        assert!(!vdir(&s, "v2").join("a.txt").exists());
        assert_eq!(read(&s.plan.root(&s.dest).join(DELETED).join("v2").join("Documents").join("a.txt")), "alpha");
    }

    #[test]
    fn retention_by_number_and_by_age() {
        let mut s = setup(Mode::Versions);
        s.plan.keep_versions = 2;
        for (i, st) in ["v1", "v2", "v3", "v4"].iter().enumerate() {
            put(&s.src.join("a.txt"), &format!("alpha {i}"));
            go(&s, st, 1000 + i as u64);
        }
        let names: Vec<String> = versions(&s.plan.root(&s.dest)).into_iter().map(|v| v.0).collect();
        assert_eq!(names, vec!["v3", "v4"]);
        assert_eq!(read(&vdir(&s, "v4").join("a.txt")), "alpha 3");
        assert_eq!(read(&vdir(&s, "v3").join("sub/b.txt")), "bravo", "shared files survive the removal of an old version");

        s.plan.keep_versions = 0;
        s.plan.keep_days = 10;
        let day = 86_400;
        go(&s, "v5", 1000 + 20 * day);
        // v3 and v4 are 20 days old: removed; v5 stays
        let names: Vec<String> = versions(&s.plan.root(&s.dest)).into_iter().map(|v| v.0).collect();
        assert_eq!(names, vec!["v5"]);
        // the newest version stays even when it is old
        go(&s, "v6", 1000 + 21 * day);
        let r = prune(&s.plan, &s.plan.root(&s.dest), 1000 + 400 * day, None);
        assert_eq!(r, 1);
        assert_eq!(versions(&s.plan.root(&s.dest)).len(), 1);
    }

    #[test]
    fn deleted_files_expire_after_their_days() {
        let mut s = setup(Mode::Mirror);
        s.plan.deleted_days = 5;
        go(&s, "m1", 1000);
        fs::remove_file(s.src.join("a.txt")).unwrap();
        go(&s, "m2", 2000);
        assert!(s.plan.root(&s.dest).join(DELETED).join("m2").is_dir());
        go(&s, "m3", 2000 + 6 * 86_400);
        assert!(!s.plan.root(&s.dest).join(DELETED).join("m2").exists());
    }

    #[test]
    fn an_interrupted_run_resumes_where_it_stopped() {
        let s = setup(Mode::Versions);
        for i in 0..20 {
            put(&s.src.join(format!("many/f{i:02}.txt")), &format!("file {i}"));
        }
        let stop = AtomicBool::new(false);
        let mut seen = 0;
        let r = run(&s.plan, &s.dest, "v1", 1000, &stop, &mut |p| {
            if p.phase == Phase::Copying && p.done > 0 {
                seen += 1;
                if seen == 10 {
                    stop.store(true, Ordering::Relaxed);
                }
            }
        });
        assert_eq!(r, Err(Fail::Stopped));
        let vd = s.plan.root(&s.dest).join(VERSIONS);
        assert!(vd.join(format!("v1{PARTIAL}")).is_dir(), "the work so far is kept");
        assert!(versions(&s.plan.root(&s.dest)).is_empty());

        let r = go(&s, "v2", 2000);
        assert!(r.resumed);
        assert_eq!(r.files, 23);
        assert!(r.copied <= 13, "files already done are not copied again ({})", r.copied);
        assert_eq!(r.copied + r.unchanged, 23);
        assert!(!vd.join(format!("v1{PARTIAL}")).exists());
        assert_eq!(read(&vdir(&s, "v2").join("many/f19.txt")), "file 19");
        assert!(read_meta(&vd.join("v2")).unwrap().complete);
    }

    #[test]
    fn a_half_written_file_is_never_left_under_its_name() {
        let s = setup(Mode::Mirror);
        let stop = AtomicBool::new(true);
        assert_eq!(run(&s.plan, &s.dest, "m1", 1000, &stop, &mut |_| {}), Err(Fail::Stopped));
        let cur = s.plan.root(&s.dest).join(CURRENT).join("Documents");
        assert!(!cur.join("a.txt").exists());
        // a leftover temporary file is cleaned at the next run
        put(&cur.join(format!("a.txt{PART}")), "half");
        let r = go(&s, "m2", 2000);
        assert_eq!(r.copied, 3);
        assert!(!cur.join(format!("a.txt{PART}")).exists());
    }

    #[test]
    fn excludes_and_temporary_files() {
        let mut s = setup(Mode::Mirror);
        put(&s.src.join("x.tmp"), "t");
        put(&s.src.join("~$report.docx"), "lock");
        put(&s.src.join("Thumbs.db"), "t");
        put(&s.src.join("big.iso"), "iso");
        put(&s.src.join("node_modules/pkg/i.js"), "js");
        put(&s.src.join("sub/cache/c.bin"), "c");
        put(&s.src.join("keep/cache/c.bin"), "c");
        s.plan.excludes = parse_patterns("*.ISO; node_modules, sub/cache");
        let r = go(&s, "m1", 1000);
        assert_eq!(r.files, 4, "a.txt, b.txt, c.txt, keep/cache/c.bin");
        let cur = s.plan.root(&s.dest).join(CURRENT).join("Documents");
        for gone in ["x.tmp", "~$report.docx", "Thumbs.db", "big.iso", "node_modules", "sub/cache"] {
            assert!(!cur.join(gone).exists(), "{gone} should be left out");
        }
        assert!(cur.join("keep/cache/c.bin").exists());
        // temporary files are kept when asked
        s.plan.skip_temp = false;
        s.plan.excludes.clear();
        let r = go(&s, "m2", 2000);
        assert_eq!(r.files, 10);
    }

    #[test]
    fn patterns() {
        assert!(glob("*.tmp", "A.TMP"));
        assert!(glob("~$*", "~$doc.docx"));
        assert!(glob("a?c", "abc") && !glob("a?c", "abbc"));
        assert!(glob("photos/*/raw", "photos/2024/raw"));
        assert!(!glob("*.tmp", "tmp.txt"));
        assert!(glob("*", ""));
        assert_eq!(parse_patterns(" *.iso ;\nnode_modules, a\\b "), vec!["*.iso", "node_modules", "a/b"]);
    }

    #[test]
    fn a_missing_source_stops_everything() {
        let s = setup(Mode::Mirror);
        go(&s, "m1", 1000);
        let moved = s.src.with_file_name("Documents-away");
        fs::rename(&s.src, &moved).unwrap();
        let stop = AtomicBool::new(false);
        let r = run(&s.plan, &s.dest, "m2", 2000, &stop, &mut |_| {});
        assert_eq!(r, Err(Fail::SourceMissing(s.src.clone())));
        // the mirror is untouched, nothing went to "deleted"
        assert_eq!(read(&s.plan.root(&s.dest).join(CURRENT).join("Documents").join("a.txt")), "alpha");
        assert!(!s.plan.root(&s.dest).join(DELETED).exists());
    }

    #[test]
    fn unsafe_plans_are_refused() {
        let s = setup(Mode::Mirror);
        let mut p = s.plan.clone();
        p.sources.clear();
        assert_eq!(check(&p, &s.dest), Err(Fail::NoSources));
        // the destination inside the source
        let inner = s.src.join("backup");
        fs::create_dir_all(&inner).unwrap();
        assert_eq!(check(&s.plan, &inner), Err(Fail::Overlap));
        // a source inside the backup folder
        let mut p = s.plan.clone();
        p.sources = vec![s.plan.root(&s.dest).join("x")];
        assert_eq!(check(&p, &s.dest), Err(Fail::Overlap));
        // the destination is gone (drive unplugged)
        assert_eq!(check(&s.plan, &s.dest.join("nope")), Err(Fail::DestMissing));
        assert_eq!(check(&s.plan, &s.dest), Ok(()));
        // what the paths alone tell: no disk, no share is asked
        let away = Path::new(r"\\no-such-pc\Backups");
        assert_eq!(check_paths(&s.plan, away), Ok(()));
        let mut p = s.plan.clone();
        p.sources = vec![away.join(ROOT).join("Docs")];
        assert_eq!(check_paths(&p, away), Err(Fail::Overlap));
        p.sources = vec![PathBuf::from(r"\\no-such-pc\Backups")];
        assert_eq!(check_paths(&p, away), Err(Fail::Overlap));
    }

    #[test]
    fn restore_to_its_place_keeps_what_is_there() {
        let s = setup(Mode::Versions);
        go(&s, "v1", 1000);
        put(&s.src.join("a.txt"), "alpha changed");
        fs::remove_file(s.src.join("sub/b.txt")).unwrap();
        go(&s, "v2", 2000);
        let snap = s.plan.root(&s.dest).join(VERSIONS).join("v1");
        let stop = AtomicBool::new(false);
        // one file
        let here = Target::Original(origins(&snap, &s.plan.sources));
        let r = restore(&snap, Path::new("Documents/a.txt"), &here, "v1", &stop, &mut |_| {}).unwrap();
        assert_eq!((r.files, r.kept), (1, 1));
        assert_eq!(read(&s.src.join("a.txt")), "alpha");
        assert_eq!(read(&s.src.join("a (before restore v1).txt")), "alpha changed");
        // a folder: the missing file comes back, the identical ones are left alone
        let r = restore(&snap, Path::new("Documents/sub"), &here, "v1", &stop, &mut |_| {}).unwrap();
        assert_eq!((r.files, r.same, r.kept), (1, 1, 0));
        assert_eq!(read(&s.src.join("sub/b.txt")), "bravo");
        // again: nothing to do
        let r = restore(&snap, Path::new("Documents/a.txt"), &here, "v1", &stop, &mut |_| {}).unwrap();
        assert_eq!((r.files, r.same), (0, 1));
    }

    #[test]
    fn restore_elsewhere() {
        let s = setup(Mode::Mirror);
        go(&s, "m1", 1000);
        let other = s.dest.with_file_name("Restored");
        let snap = s.plan.root(&s.dest).join(CURRENT);
        let stop = AtomicBool::new(false);
        let r = restore(&snap, Path::new("Documents/sub"), &Target::Folder(other.clone()), "x", &stop, &mut |_| {}).unwrap();
        assert_eq!(r.files, 2);
        assert_eq!(r.to, other.join("sub"));
        assert_eq!(read(&other.join("sub/deep/c.txt")), "charlie");
        let r = restore(&snap, Path::new("Documents"), &Target::Folder(other.clone()), "x", &stop, &mut |_| {}).unwrap();
        assert_eq!(r.files, 3);
        assert_eq!(read(&other.join("Documents/a.txt")), "alpha");
    }

    /// A big file moves the progress while it is copied, and is counted once.
    #[test]
    fn a_big_file_says_how_far_it_is() {
        let t = Tmp::new();
        let (src, dest) = (t.0.join("Films"), t.0.join("usb"));
        fs::create_dir_all(&src).unwrap();
        fs::create_dir_all(&dest).unwrap();
        fs::write(src.join("film.mp4"), vec![7u8; 6 << 20]).unwrap();
        put(&src.join("small.txt"), "small");
        let plan = Plan { id: 1, name: "P".into(), folder: "P".into(), sources: vec![src], dest: dest.clone(), ..Default::default() };
        let mut seen: Vec<(u64, u64, u64)> = Vec::new();
        let stop = AtomicBool::new(false);
        run_as(&plan, &dest, "2026-01-01 10-00-00", 1000, "me", &stop, &mut |p| seen.push((p.done, p.bytes_done, p.bytes_total))).unwrap();
        let total = (6 << 20) + 5;
        assert!(seen.iter().any(|p| p.1 > 1 << 20 && p.1 < 6 << 20), "in the middle of the film: {seen:?}");
        assert!(seen.windows(2).all(|w| w[0].1 <= w[1].1), "never backwards: {seen:?}");
        assert_eq!(*seen.last().unwrap(), (2, total, total));
    }

    /// 2.0: a version says what it changed; the restore page lists it, finds a file by its name in all that is kept,
    /// and gives the different contents of one file.
    #[test]
    fn what_changed_and_where_a_file_is() {
        let t = Tmp::new();
        let (src, dest) = (t.0.join("Docs"), t.0.join("usb"));
        fs::create_dir_all(&dest).unwrap();
        put(&src.join("report.txt"), "one");
        put(&src.join("sub/notes.txt"), "notes");
        put(&src.join("old report.txt"), "leaves");
        let plan = Plan { id: 1, name: "P".into(), folder: "P".into(), sources: vec![src.clone()], dest: dest.clone(), ..Default::default() };
        let stop = AtomicBool::new(false);
        let go = |stamp: &str, now: u64| run_as(&plan, &dest, stamp, now, "me", &stop, &mut |_| {}).unwrap();
        go("2026-01-01 10-00-00", 1000);
        put(&src.join("report.txt"), "two, longer");
        put(&src.join("sub/new.txt"), "new");
        fs::remove_file(src.join("old report.txt")).unwrap();
        go("2026-01-02 10-00-00", 2000);
        go("2026-01-03 10-00-00", 3000);
        let snaps = snapshots(&plan.root(&dest));
        let versions: Vec<&Snapshot> = snaps.iter().filter(|s| s.kind == Kind::Version).collect();
        let counts: Vec<_> = versions.iter().map(|s| (s.changed, s.removed)).collect();
        assert_eq!(counts, [(Some(0), Some(0)), (Some(2), Some(1)), (Some(3), Some(0))]);
        assert_eq!(held(&plan.root(&dest)), Held { versions: 3, files: 3, bytes: 11 + 3 + 5 });
        // the list of the second version, against the first
        let list = changes(&versions[1].path, Some(&versions[2].path), &stop).unwrap();
        let seen: Vec<(String, Change)> = list.iter().map(|f| (f.rel.display().to_string(), f.change.unwrap())).collect();
        let want = [(r"Docs\old report.txt", Change::Removed), (r"Docs\report.txt", Change::Changed), (r"Docs\sub\new.txt", Change::New)];
        assert_eq!(seen, want.map(|(p, c)| (p.to_string(), c)));
        assert_eq!(list[0].snap, versions[2].path, "a removed file is found where it still is");
        assert!(changes(&versions[0].path, Some(&versions[1].path), &stop).unwrap().is_empty());
        assert_eq!(changes(&versions[2].path, None, &stop).unwrap().len(), 3);
        // by name: the newest copy, and what left the sources
        let hits = find("REPORT", &snaps, 100, &stop, &mut |_| {}).unwrap();
        let names: Vec<(String, bool)> = hits.iter().map(|f| (f.rel.display().to_string(), f.change.is_some())).collect();
        assert_eq!(names, [(r"Docs\report.txt".to_string(), false), (r"Docs\old report.txt".to_string(), true)]);
        assert!(hits[1].snap.join(&hits[1].rel).is_file());
        assert_eq!(find("report old", &snaps, 100, &stop, &mut |_| {}).unwrap().len(), 1);
        assert_eq!(find("report", &snaps, 1, &stop, &mut |_| {}).unwrap().len(), 1);
        assert!(find("  ", &snaps, 100, &stop, &mut |_| {}).unwrap().is_empty());
        // two contents of the same file, each from the newest version that has it
        let h = history(&snaps, Path::new(r"Docs\report.txt"));
        assert_eq!(h.len(), 2);
        assert_eq!((snaps[h[0].0].stamp.as_str(), h[0].1), ("2026-01-03 10-00-00", 11));
        assert_eq!((snaps[h[1].0].stamp.as_str(), h[1].1), ("2026-01-01 10-00-00", 3));
        assert!(history(&snaps, Path::new(r"..\x")).is_empty());
        // stopped: nothing is said
        stop.store(true, Ordering::Relaxed);
        assert!(find("report", &snaps, 100, &stop, &mut |_| {}).is_none() && changes(&versions[1].path, None, &stop).is_none());
    }

    /// A version made before 2.0 has no such counts, and still reads.
    #[test]
    fn an_older_version_has_no_counts() {
        let t = Tmp::new();
        let v = t.0.join("versions").join("2025-01-01 10-00-00");
        put(&v.join("Docs/a.txt"), "a");
        put(&v.join(META), r#"{"plan":"P","stamp":"2025-01-01 10-00-00","time":5,"sources":[["Docs","C:\\\\Docs"]],"files":1,"bytes":1,"complete":true}"#);
        let s = snapshots(&t.0);
        assert_eq!((s.len(), s[0].files, s[0].changed, s[0].removed), (1, 1, None, None));
        // and the counts are not written when they are not known
        assert!(!serde_json::to_string(&Meta::default()).unwrap().contains("changed"));
    }

    #[test]
    fn browsing_a_snapshot() {
        let s = setup(Mode::Versions);
        go(&s, "v1", 1000);
        let snap = &snapshots(&s.plan.root(&s.dest))[0];
        assert_eq!((snap.kind, snap.time, snap.files), (Kind::Version, 1000, 3));
        let top = list(&snap.path);
        assert_eq!(top.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), vec!["Documents"], "the meta file is hidden");
        let docs = list(&snap.path.join("Documents"));
        assert_eq!(docs.iter().map(|e| (e.name.as_str(), e.dir)).collect::<Vec<_>>(), vec![("empty", true), ("sub", true), ("a.txt", false)]);
        assert_eq!(docs[2].size, 5);
    }

    #[test]
    fn two_sources_with_the_same_name() {
        let t = Tmp::new();
        let a = t.0.join("one").join("Photos");
        let b = t.0.join("two").join("Photos");
        put(&a.join("x.jpg"), "a");
        put(&b.join("x.jpg"), "b");
        assert_eq!(source_keys(&[a.clone(), b.clone()], &[]), vec!["Photos", "Photos (2)"]);
        assert_eq!(source_keys(&[PathBuf::from(r"D:\")], &[]), vec!["D"]);
        let dest = t.0.join("dest");
        fs::create_dir_all(&dest).unwrap();
        let plan = Plan { name: "P".into(), sources: vec![a, b.clone()], dest: dest.clone(), ..Default::default() };
        let stop = AtomicBool::new(false);
        run(&plan, &dest, "v1", 1, &stop, &mut |_| {}).unwrap();
        let snap = plan.root(&dest).join(VERSIONS).join("v1");
        assert_eq!(read(&snap.join("Photos (2)/x.jpg")), "b");
        assert_eq!(restore_target(Path::new("Photos (2)/x.jpg"), &Target::Original(origins(&snap, &plan.sources))), Some(b.join("x.jpg")));
    }

    #[test]
    fn verification_reads_the_copy_back() {
        let mut s = setup(Mode::Mirror);
        s.plan.verify = true;
        let r = go(&s, "m1", 1000);
        assert_eq!((r.copied, r.verified), (3, 3));
        assert!(r.errors.is_empty());
    }

    /// A junction (what a store prepared on another PC can hold): `link` → `target`. No admin rights needed.
    fn junction(link: &Path, target: &Path) {
        let ok = std::process::Command::new("cmd").arg("/C").arg("mklink").arg("/J").arg(link).arg(target).output().unwrap().status.success();
        assert!(ok, "mklink /J {}", link.display());
        assert!(fs::symlink_metadata(link).unwrap().file_type().is_symlink(), "Rust sees a junction as a link");
    }

    /// Every file under `dir`, with its content (links not followed).
    fn tree(dir: &Path) -> Vec<(PathBuf, String)> {
        let mut v: Vec<(PathBuf, String)> = files_under(dir).into_iter().map(|(r, _)| (r.clone(), read(&dir.join(&r)))).collect();
        v.sort();
        v
    }

    /// B1: the snapshot's own `.plume-backup.json` sits in the store; whoever can write there must not choose where
    /// "Restore to its place" writes on this PC.
    #[test]
    fn a_tampered_store_cannot_choose_where_a_restore_writes() {
        let s = setup(Mode::Versions);
        go(&s, "v1", 1000);
        let pc = s._t.0.join("PC");
        let startup = pc.join("Startup");
        fs::create_dir_all(&startup).unwrap();
        let snap = s.plan.root(&s.dest).join(VERSIONS).join("v1");
        // the stranger's version of the snapshot: Documents now "comes from" the Startup folder, with a program in it
        let mut m = read_meta(&snap).unwrap();
        m.sources = vec![("Documents".into(), startup.clone())];
        write_meta(&snap, &m).unwrap();
        put(&snap.join("Documents/update.exe"), "MZ evil");
        let stop = AtomicBool::new(false);
        let here = Target::Original(origins(&snap, &s.plan.sources));
        assert_eq!(here, Target::Original(vec![]), "Startup is not one of this plan's folders: Documents has no place here");
        assert_eq!(restore_target(Path::new("Documents/update.exe"), &here), None);
        assert!(restore(&snap, Path::new("Documents/update.exe"), &here, "v1", &stop, &mut |_| {}).is_err());
        assert!(restore(&snap, Path::new("Documents"), &here, "v1", &stop, &mut |_| {}).is_err());
        assert!(tree(&startup).is_empty(), "nothing may land in the folder the store names");
        assert!(!s.src.join("update.exe").exists(), "nor anywhere else");

        // a share or a relative folder named by the store is never used
        for evil in [PathBuf::from(r"\\attacker\share\Documents"), PathBuf::from(r"Documents"), PathBuf::from(r"..\..\Startup")] {
            m.sources = vec![("Documents".into(), evil.clone())];
            write_meta(&snap, &m).unwrap();
            let here = Target::Original(origins(&snap, &s.plan.sources));
            assert_eq!(restore_target(Path::new("Documents/a.txt"), &here), None, "{}", evil.display());
            assert!(restore(&snap, Path::new("Documents/a.txt"), &here, "v1", &stop, &mut |_| {}).is_err());
        }
        // the plan's own folder, named by the store in another case: the place is the plan's path, as this PC spells it
        m.sources = vec![("Documents".into(), PathBuf::from(s.src.to_string_lossy().to_uppercase()))];
        write_meta(&snap, &m).unwrap();
        let here = Target::Original(origins(&snap, &s.plan.sources));
        assert_eq!(restore_target(Path::new("Documents/a.txt"), &here), Some(s.src.join("a.txt")));
        // keys that are not one plain name are ignored
        m.sources = vec![("..".into(), s.src.clone()), (r"Documents\..\..".into(), s.src.clone()), ("C:".into(), s.src.clone())];
        write_meta(&snap, &m).unwrap();
        assert_eq!(origins(&snap, &s.plan.sources), vec![]);
        // a folder this plan no longer backs up has no "place" here: only "Restore to…" (a folder the person picks)
        m.sources = vec![("Documents".into(), s.src.clone())];
        write_meta(&snap, &m).unwrap();
        assert_eq!(origins(&snap, &[pc.join("Elsewhere")]), vec![]);
        // a path that climbs out of the snapshot is refused whatever the target
        let here = Target::Original(origins(&snap, &s.plan.sources));
        let out = s._t.0.join("Chosen");
        for bad in ["Documents/../../../../PC/Startup/x", "../v1/Documents/a.txt", r"C:\Windows", r"\\server\share", ""] {
            assert!(restore(&snap, Path::new(bad), &Target::Folder(out.clone()), "v1", &stop, &mut |_| {}).is_err(), "{bad}");
            assert!(restore(&snap, Path::new(bad), &here, "v1", &stop, &mut |_| {}).is_err(), "{bad}");
        }
        assert!(!out.exists());
        assert!(tree(&startup).is_empty());
        // names that reorder text are shown as they are
        assert_eq!(shown("invoice\u{202E}fdp.exe"), "invoice\u{FFFD}fdp.exe");
        assert_eq!(shown("Photos été 2026"), "Photos été 2026");
    }

    /// B1: what a stranger can plant inside a snapshot: a junction to a folder of this PC.
    #[test]
    fn a_junction_planted_in_a_snapshot_is_neither_read_nor_followed() {
        let s = setup(Mode::Mirror);
        go(&s, "m1", 1000);
        let pc = s._t.0.join("PC");
        put(&pc.join("Secret/key.txt"), "private");
        let root = s.plan.root(&s.dest);
        let cur = root.join(CURRENT);
        junction(&cur.join("Documents/link"), &pc.join("Secret"));
        let out = s._t.0.join("Chosen");
        fs::create_dir_all(&out).unwrap();
        let stop = AtomicBool::new(false);
        // the link itself, picked by name
        assert!(restore(&cur, Path::new("Documents/link"), &Target::Folder(out.clone()), "x", &stop, &mut |_| {}).is_err());
        assert!(tree(&out).is_empty(), "the PC's own folder is not copied out through the link");
        // the folder that holds it: the link is skipped
        let r = restore(&cur, Path::new("Documents"), &Target::Folder(out.clone()), "x", &stop, &mut |_| {}).unwrap();
        assert_eq!(r.files, 3);
        assert!(!out.join("Documents/link").exists());
        // the list shows it as a link, not as a folder to open
        assert!(list(&cur.join("Documents")).iter().all(|e| e.name != "link"), "a link is not listed");
        // a whole "current" that is a junction is not offered as a backup
        fs::remove_dir(cur.join("Documents/link")).unwrap();
        let moved = root.join("current-real");
        fs::rename(&cur, &moved).unwrap();
        junction(&cur, &pc.join("Secret"));
        assert!(snapshots(&root).iter().all(|x| x.kind != Kind::Mirror));
        assert!(restore(&cur, Path::new("key.txt"), &Target::Folder(out.clone()), "x", &stop, &mut |_| {}).is_err());
        assert_eq!(read(&pc.join("Secret/key.txt")), "private");
    }

    /// A store written by Plume Backup 1.7.0 (its `.plume-backup.json` as that version wrote it) restores as before.
    #[test]
    fn a_store_made_by_1_7_0_restores_as_before() {
        let t = Tmp::new();
        let docs = t.0.join("PC").join("Documents");
        let photos = t.0.join("PC").join("Photos");
        put(&docs.join("a.txt"), "alpha changed");
        fs::create_dir_all(&photos).unwrap();
        let snap = t.0.join("USB").join(ROOT).join("Docs").join(VERSIONS).join("2026-12-01 10-00-00");
        put(&snap.join("Documents/a.txt"), "alpha");
        put(&snap.join("Documents/sub/b.txt"), "bravo");
        put(&snap.join("Photos/x.jpg"), "jpg");
        // byte for byte what 1.7.0's `write_meta` produces (serde_json pretty, Windows paths)
        let json = format!(
            "{{\n  \"plan\": \"Docs\",\n  \"stamp\": \"2026-12-01 10-00-00\",\n  \"time\": 1764583200,\n  \"sources\": [\n    [\n      \"Documents\",\n      {}\n    ],\n    [\n      \"Photos\",\n      {}\n    ]\n  ],\n  \"files\": 3,\n  \"bytes\": 13,\n  \"complete\": true\n}}",
            serde_json::to_string(&docs).unwrap(),
            serde_json::to_string(&photos).unwrap()
        );
        fs::write(snap.join(META), json).unwrap();
        let here = Target::Original(origins(&snap, &[docs.clone(), photos.clone()]));
        let stop = AtomicBool::new(false);
        let r = restore(&snap, Path::new("Documents"), &here, "v1", &stop, &mut |_| {}).unwrap();
        assert_eq!((r.files, r.kept, r.to.clone()), (2, 1, docs.clone()));
        assert_eq!(read(&docs.join("a.txt")), "alpha");
        assert_eq!(read(&docs.join("a (before restore v1).txt")), "alpha changed", "the file that was there is kept");
        assert_eq!(read(&docs.join("sub/b.txt")), "bravo");
        let r = restore(&snap, Path::new("Photos/x.jpg"), &here, "v1", &stop, &mut |_| {}).unwrap();
        assert_eq!((r.files, r.to), (1, photos.join("x.jpg")));
        // the plan's folders typed another way (case, a trailing slash) are the same folders
        let typed = PathBuf::from(docs.to_string_lossy().to_uppercase() + "\\");
        let other_case = Target::Original(origins(&snap, std::slice::from_ref(&typed)));
        assert_eq!(restore_target(Path::new("Documents/a.txt"), &other_case), Some(typed.join("a.txt")));
        // the list of what can be restored and where it goes, for the restore view
        let o = origins(&snap, &[docs.clone(), photos.clone()]);
        assert_eq!(o, vec![("Documents".to_string(), docs.clone()), ("Photos".to_string(), photos.clone())]);
        assert_eq!(place(&o, Path::new("Documents/sub/b.txt")), Some(docs.join("sub").join("b.txt")));
        assert_eq!(place(&o, Path::new("Music/c.mp3")), None);
    }

    /// B2: a junction planted where a run writes (an interrupted run's folder, the mirror) is refused.
    #[test]
    fn a_run_never_writes_through_a_junction_in_the_store() {
        // versions: an "interrupted run" that is a junction to a folder of this PC
        let s = setup(Mode::Versions);
        let victim = s._t.0.join("PC").join("Victim");
        put(&victim.join("Documents/a.txt"), "the owner's other file");
        fs::create_dir_all(victim.join("Documents/old")).unwrap();
        let vd = s.plan.root(&s.dest).join(VERSIONS);
        fs::create_dir_all(&vd).unwrap();
        junction(&vd.join(format!("x{PARTIAL}")), &victim);
        let before = tree(&victim);
        let stop = AtomicBool::new(false);
        let r = run(&s.plan, &s.dest, "v1", 1000, &stop, &mut |_| {});
        assert!(matches!(r, Err(Fail::Link(_))), "{r:?}");
        assert_eq!(tree(&victim), before, "nothing written, replaced or removed there");
        assert!(victim.join("Documents/old").is_dir());

        // mirror: "current" is a junction
        let s = setup(Mode::Mirror);
        let victim = s._t.0.join("PC").join("Victim");
        put(&victim.join("Documents/a.txt"), "the owner's other file");
        fs::create_dir_all(victim.join("Documents/old")).unwrap();
        let root = s.plan.root(&s.dest);
        fs::create_dir_all(&root).unwrap();
        junction(&root.join(CURRENT), &victim);
        let before = tree(&victim);
        let r = run(&s.plan, &s.dest, "m1", 1000, &stop, &mut |_| {});
        assert!(matches!(r, Err(Fail::Link(_))), "{r:?}");
        assert_eq!(tree(&victim), before);
        assert!(victim.join("Documents/old").is_dir(), "an empty folder there is not removed");

        // mirror: a junction deeper in "current"
        fs::remove_dir(root.join(CURRENT)).unwrap();
        go(&s, "m1", 1000);
        let deep = root.join(CURRENT).join("Documents").join("sub");
        fs::remove_dir_all(&deep).unwrap();
        junction(&deep, &victim);
        let r = run(&s.plan, &s.dest, "m2", 2000, &stop, &mut |_| {});
        assert!(matches!(r, Err(Fail::Link(_))), "{r:?}");
        assert_eq!(tree(&victim), before);

        // the plan's folder itself
        let s = setup(Mode::Versions);
        let victim = s._t.0.join("PC").join("Victim");
        fs::create_dir_all(&victim).unwrap();
        fs::create_dir_all(s.dest.join(ROOT)).unwrap();
        junction(&s.plan.root(&s.dest), &victim);
        let r = run(&s.plan, &s.dest, "v1", 1000, &stop, &mut |_| {});
        assert!(matches!(r, Err(Fail::Link(_))), "{r:?}");
        assert!(tree(&victim).is_empty());
    }

    #[test]
    fn a_long_name_is_backed_up_and_restored() {
        let s = setup(Mode::Versions);
        // 250 characters: Windows allows 255 in one name
        let long = format!("{}.txt", "n".repeat(246));
        put(&s.src.join("sub").join(&long), "long");
        let r = go(&s, "v1", 1000);
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        assert_eq!(r.copied, 4);
        let saved = vdir(&s, "v1").join("sub").join(&long);
        assert_eq!(read(&saved), "long");
        let t = |p: &Path| fs::metadata(p).unwrap().modified().unwrap();
        assert_eq!(t(&saved), t(&s.src.join("sub").join(&long)), "with its date");
        // back to its place, where a different file of that name now is: that one is kept aside, under a name that fits
        put(&s.src.join("sub").join(&long), "changed");
        let snap = s.plan.root(&s.dest).join(VERSIONS).join("v1");
        let here = Target::Original(origins(&snap, &s.plan.sources));
        let stop = AtomicBool::new(false);
        let r = restore(&snap, &Path::new("Documents/sub").join(&long), &here, "2026-01-01 10-00-00", &stop, &mut |_| {}).unwrap();
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        assert_eq!((r.files, r.kept), (1, 1));
        assert_eq!(read(&s.src.join("sub").join(&long)), "long");
        assert_eq!(t(&s.src.join("sub").join(&long)), t(&saved), "the restored file has the saved date");
        let aside: Vec<String> = fs::read_dir(s.src.join("sub"))
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains("before restore"))
            .collect();
        assert_eq!(aside.len(), 1, "{aside:?}");
        assert!(aside[0].ends_with(").txt") && aside[0].encode_utf16().count() <= 255, "{}", aside[0]);
        assert_eq!(read(&s.src.join("sub").join(&aside[0])), "changed");
        // and in a mirror
        let mut plan = s.plan.clone();
        plan.mode = Mode::Mirror;
        let stop = AtomicBool::new(false);
        let r = run(&plan, &s.dest, "m1", 2000, &stop, &mut |_| {}).unwrap();
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        assert_eq!(read(&plan.root(&s.dest).join(CURRENT).join("Documents/sub").join(&long)), "long");
    }

    #[test]
    fn a_resumed_run_holds_only_what_the_sources_hold() {
        let s = setup(Mode::Versions);
        for i in 0..20 {
            put(&s.src.join(format!("many/f{i:02}.txt")), &format!("file {i}"));
        }
        let stop = AtomicBool::new(false);
        let mut seen = 0;
        let r = run(&s.plan, &s.dest, "v1", 1000, &stop, &mut |p| {
            if p.phase == Phase::Copying && p.done > 0 {
                seen += 1;
                if seen == 10 {
                    stop.store(true, Ordering::Relaxed);
                }
            }
        });
        assert_eq!(r, Err(Fail::Stopped));
        let partial = s.plan.root(&s.dest).join(VERSIONS).join(format!("v1{PARTIAL}")).join("Documents");
        assert!(partial.join("a.txt").is_file() && partial.join("many/f00.txt").is_file(), "copied before the stop");
        // between the stop and the next run, files leave the sources
        fs::remove_file(s.src.join("a.txt")).unwrap();
        fs::remove_file(s.src.join("many/f00.txt")).unwrap();
        let r = go(&s, "v2", 2000);
        assert!(r.resumed);
        let v2 = vdir(&s, "v2");
        assert!(!v2.join("a.txt").exists(), "a file that is no longer in the sources is not in the version");
        assert!(!v2.join("many/f00.txt").exists());
        assert_eq!(files_under(&v2).len() as u64, r.files, "the version holds exactly the files of the sources");
        assert_eq!(read_meta(v2.parent().unwrap()).map(|m| m.files), Some(r.files));
    }

    #[test]
    fn a_restored_folder_has_its_empty_folders() {
        let s = setup(Mode::Versions);
        fs::create_dir_all(s.src.join("sub/empty too")).unwrap();
        go(&s, "v1", 1000);
        let snap = s.plan.root(&s.dest).join(VERSIONS).join("v1");
        assert!(snap.join("Documents/sub/empty too").is_dir(), "saved");
        let other = s.dest.with_file_name("Restored");
        let stop = AtomicBool::new(false);
        let r = restore(&snap, Path::new("Documents"), &Target::Folder(other.clone()), "x", &stop, &mut |_| {}).unwrap();
        assert_eq!(r.files, 3);
        assert!(other.join("Documents/empty").is_dir(), "an empty folder comes back");
        assert!(other.join("Documents/sub/empty too").is_dir());
        // to its place too
        fs::remove_dir_all(s.src.join("empty")).unwrap();
        let here = Target::Original(origins(&snap, &s.plan.sources));
        restore(&snap, Path::new("Documents"), &here, "x", &stop, &mut |_| {}).unwrap();
        assert!(s.src.join("empty").is_dir());
    }

    #[test]
    fn an_interrupted_mirror_never_passes_for_a_finished_one() {
        let s = setup(Mode::Mirror);
        go(&s, "m1", 1000);
        let root = s.plan.root(&s.dest);
        let mirror = || snapshots(&root).into_iter().find(|x| x.kind == Kind::Mirror).unwrap();
        assert!(mirror().complete);
        put(&s.src.join("a.txt"), "alpha 2");
        put(&s.src.join("sub/b.txt"), "bravo 2");
        let stop = AtomicBool::new(false);
        let r = run(&s.plan, &s.dest, "m2", 2000, &stop, &mut |p| {
            if p.phase == Phase::Copying && p.done > 0 {
                stop.store(true, Ordering::Relaxed);
            }
        });
        assert_eq!(r, Err(Fail::Stopped));
        assert!(!mirror().complete, "half updated: shown as unfinished");
        // versions: an interrupted run is never listed
        go(&s, "m3", 3000);
        assert!(mirror().complete);
        assert!(snapshots(&root).iter().all(|x| x.complete));
    }

    /// Every entry under `dir`, with the content of the files, read without changing anything (links not followed).
    fn raw(dir: &Path) -> Vec<(PathBuf, Option<Vec<u8>>)> {
        let mut out = Vec::new();
        let mut stack = vec![(dir.to_path_buf(), PathBuf::new())];
        while let Some((d, rel)) = stack.pop() {
            for e in fs::read_dir(&d).unwrap().flatten() {
                let r = rel.join(e.file_name());
                let ft = e.file_type().unwrap();
                if ft.is_dir() && !ft.is_symlink() {
                    out.push((r.clone(), None));
                    stack.push((e.path(), r));
                } else {
                    out.push((r, Some(fs::read(e.path()).unwrap())));
                }
            }
        }
        out.sort();
        out
    }

    fn is_hidden_now(p: &Path) -> bool {
        use std::os::windows::fs::MetadataExt;
        fs::symlink_metadata(p).unwrap_or_else(|_| panic!("missing {}", p.display())).file_attributes() & 0x2 != 0
    }

    fn hide(p: &Path, on: bool) {
        use std::os::windows::fs::MetadataExt;
        use windows::{
            Win32::Storage::FileSystem::{FILE_FLAGS_AND_ATTRIBUTES, SetFileAttributesW},
            core::HSTRING,
        };
        let a = fs::symlink_metadata(p).unwrap().file_attributes() & !0x10;
        let a = if on { a | 0x2 } else { a & !0x2 };
        unsafe { SetFileAttributesW(&HSTRING::from(p), FILE_FLAGS_AND_ATTRIBUTES(if a == 0 { 0x80 } else { a })).unwrap() };
    }

    /// W2-a: a file of the sources whose own name ends like a temporary file is a file like any other: backed up,
    /// kept, shown, and never taken for a temporary file (nor overwritten by one) at the destination or on this PC.
    #[test]
    fn a_file_named_like_a_temporary_file_is_backed_up_kept_and_shown() {
        let odd = format!("notes{PART}");
        // the name Plume Backup 1.8.1 gave to b.txt's own temporary file
        let twin = format!("sub/b.txt{PART}");
        for mode in [Mode::Versions, Mode::Mirror] {
            let s = setup(mode);
            put(&s.src.join(&odd), "mine");
            put(&s.src.join(&twin), "also mine");
            let root = s.plan.root(&s.dest);
            let base = |st: &str| match mode {
                Mode::Versions => vdir(&s, st),
                Mode::Mirror => root.join(CURRENT).join("Documents"),
            };
            let r = go(&s, "r1", 1000);
            assert_eq!((r.files, r.copied), (5, 5), "{mode:?}");
            assert_eq!(read(&base("r1").join(&odd)), "mine");
            assert_eq!(read(&base("r1").join(&twin)), "also mine");
            assert!(list(&base("r1")).iter().any(|e| e.name == odd), "shown in the restore view");
            // b.txt changes: writing its new copy must not touch its twin
            put(&s.src.join("sub/b.txt"), "bravo 2");
            // what a run cut short by a power cut left being written: only that is removed, at the next run
            put(&root.join(SCRATCH).join(format!("0{PART}")), "half");
            let r = go(&s, "r2", 2000);
            assert!(r.errors.is_empty(), "{:?}", r.errors);
            assert_eq!(r.removed, 0, "{mode:?}");
            assert_eq!(read(&base("r2").join(&odd)), "mine", "{mode:?}");
            assert_eq!(read(&base("r2").join(&twin)), "also mine", "{mode:?}");
            assert_eq!(read(&base("r2").join("sub/b.txt")), "bravo 2");
            if mode == Mode::Versions {
                assert_eq!(read(&base("r1").join(&odd)), "mine", "the older version keeps it");
            }
            assert!(!root.join(DELETED).exists(), "{mode:?}: nothing was removed from the sources");
            let left: Vec<String> = fs::read_dir(&root).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            assert!(left.iter().all(|n| [VERSIONS, CURRENT, OWNER, LOCK].contains(&n.as_str())), "nothing else left in the plan's folder: {left:?}");
            // back to its place: the twin that is there on this PC stays as it is
            put(&s.src.join("sub/b.txt"), "bravo 3");
            let snap = match mode {
                Mode::Versions => root.join(VERSIONS).join("r2"),
                Mode::Mirror => root.join(CURRENT),
            };
            let here = Target::Original(origins(&snap, &s.plan.sources));
            let stop = AtomicBool::new(false);
            let r = restore(&snap, Path::new("Documents/sub/b.txt"), &here, "r2", &stop, &mut |_| {}).unwrap();
            assert_eq!((r.files, r.kept), (1, 1));
            assert_eq!(read(&s.src.join("sub/b.txt")), "bravo 2");
            assert_eq!(read(&s.src.join(&twin)), "also mine", "{mode:?}: a file of this PC is never used as a temporary file");
        }
    }

    /// W2-b: a restore only reads the backup.
    #[test]
    fn a_restore_never_writes_to_the_backup() {
        let s = setup(Mode::Mirror);
        go(&s, "m1", 1000);
        let snap = s.plan.root(&s.dest).join(CURRENT);
        // what an older Plume Backup may have left there, or a file of the PC that has such a name
        put(&snap.join(format!("Documents/sub/x{PART}")), "kept");
        let before = raw(&snap);
        let out = s._t.0.join("Restored");
        let stop = AtomicBool::new(false);
        restore(&snap, Path::new("Documents"), &Target::Folder(out.clone()), "x", &stop, &mut |_| {}).unwrap();
        restore(&snap, Path::new("Documents/sub"), &Target::Original(origins(&snap, &s.plan.sources)), "x", &stop, &mut |_| {}).unwrap();
        assert_eq!(raw(&snap), before, "the backup is exactly as it was");
        assert_eq!(read(&out.join(format!("Documents/sub/x{PART}"))), "kept", "and what it holds comes back");
    }

    /// W2-c: a run stopped while it keeps the files removed from the sources finishes that same folder the next time.
    #[test]
    fn removed_files_are_kept_once_even_when_that_step_was_interrupted() {
        let s = setup(Mode::Versions);
        for i in 0..10 {
            put(&s.src.join(format!("old/f{i}.txt")), &format!("old {i}"));
        }
        go(&s, "v1", 1000);
        fs::remove_dir_all(s.src.join("old")).unwrap();
        let stop = AtomicBool::new(false);
        let mut after = 0;
        let r = run(&s.plan, &s.dest, "v2", 2000, &stop, &mut |p| {
            // every file is done: the removed ones are being kept; stopped in the middle of that
            if p.phase == Phase::Copying && p.total > 0 && p.done == p.total {
                after += 1;
                if after == 4 {
                    stop.store(true, Ordering::Relaxed);
                }
            }
        });
        assert_eq!(r, Err(Fail::Stopped));
        let del = s.plan.root(&s.dest).join(DELETED);
        let so_far = files_under(&del.join("v2")).len();
        assert!(so_far > 0 && so_far < 10, "stopped in the middle ({so_far})");
        let r = go(&s, "v3", 3000);
        assert!(r.resumed);
        assert_eq!(r.removed, 10);
        let folders: Vec<PathBuf> = fs::read_dir(&del).unwrap().flatten().map(|e| e.path()).collect();
        assert_eq!(folders.len(), 1, "one folder for the removed files: {folders:?}");
        assert_eq!(files_under(&folders[0]).len(), 10);
        for i in 0..10 {
            assert_eq!(read(&folders[0].join(format!("Documents/old/f{i}.txt"))), format!("old {i}"));
        }
        let m = read_meta(&folders[0]).expect("the folder says what it is");
        assert!(m.complete);
        assert_eq!(m.files, 10);
        assert_eq!(snapshots(&s.plan.root(&s.dest)).iter().filter(|x| x.kind == Kind::Deleted).count(), 1);
        // the finished version's file reads exactly as the older Plume Backup wrote it
        let json = fs::read_to_string(s.plan.root(&s.dest).join(VERSIONS).join("v3").join(META)).unwrap();
        assert!(!json.contains("\"deleted\""), "{json}");
    }

    /// W2-d: a resumed run keeps no folder that has left the sources since the interruption.
    #[test]
    fn a_resumed_run_drops_the_folders_gone_from_the_sources() {
        let s = setup(Mode::Versions);
        put(&s.src.join("gone/inner/x.txt"), "x");
        fs::create_dir_all(s.src.join("gone/empty")).unwrap();
        for i in 0..20 {
            put(&s.src.join(format!("many/f{i:02}.txt")), &format!("file {i}"));
        }
        let stop = AtomicBool::new(false);
        let mut seen = 0;
        let r = run(&s.plan, &s.dest, "v1", 1000, &stop, &mut |p| {
            if p.phase == Phase::Copying && p.done > 0 {
                seen += 1;
                if seen == 10 {
                    stop.store(true, Ordering::Relaxed);
                }
            }
        });
        assert_eq!(r, Err(Fail::Stopped));
        let partial = s.plan.root(&s.dest).join(VERSIONS).join(format!("v1{PARTIAL}")).join("Documents");
        assert!(partial.join("gone/empty").is_dir() && partial.join("gone/inner").is_dir(), "made before the stop");
        fs::remove_dir_all(s.src.join("gone")).unwrap();
        let r = go(&s, "v2", 2000);
        assert!(r.resumed);
        let v2 = vdir(&s, "v2");
        assert!(!v2.join("gone").exists(), "a folder no longer in the sources is not in the version");
        let mut dirs: Vec<String> = dirs_under(&v2).iter().map(|d| norm(d)).collect();
        dirs.sort();
        assert_eq!(dirs, vec!["empty", "many", "sub", "sub/deep"], "the folders of the sources, the empty one included");
    }

    /// W2-e: a hidden file or folder is saved hidden and comes back hidden.
    #[test]
    fn hidden_files_and_folders_stay_hidden() {
        for mode in [Mode::Versions, Mode::Mirror] {
            let s = setup(mode);
            put(&s.src.join("secret.txt"), "s");
            hide(&s.src.join("secret.txt"), true);
            put(&s.src.join(".cache/c.bin"), "c");
            hide(&s.src.join(".cache"), true);
            let root = s.plan.root(&s.dest);
            let base = |st: &str| match mode {
                Mode::Versions => vdir(&s, st),
                Mode::Mirror => root.join(CURRENT).join("Documents"),
            };
            go(&s, "r1", 1000);
            assert!(is_hidden_now(&base("r1").join("secret.txt")), "{mode:?}: saved hidden");
            assert!(is_hidden_now(&base("r1").join(".cache")), "{mode:?}: a hidden folder too");
            assert!(!is_hidden_now(&base("r1").join("a.txt")) && !is_hidden_now(&base("r1").join("sub")));
            assert!(!is_hidden_now(&base("r1")), "the source's own folder is never hidden");
            // hidden or shown since, same content: the next backup follows
            hide(&s.src.join("a.txt"), true);
            hide(&s.src.join("secret.txt"), false);
            hide(&s.src.join(".cache"), false);
            let r = go(&s, "r2", 2000);
            assert!(r.errors.is_empty(), "{:?}", r.errors);
            assert!(is_hidden_now(&base("r2").join("a.txt")), "{mode:?}");
            assert!(!is_hidden_now(&base("r2").join("secret.txt")), "{mode:?}");
            assert!(!is_hidden_now(&base("r2").join(".cache")), "{mode:?}");
            if mode == Mode::Versions {
                assert!(!is_hidden_now(&base("r1").join("a.txt")) && is_hidden_now(&base("r1").join("secret.txt")), "the older version as it was");
            }
            // a hidden file that changes is replaced in the mirror
            put(&s.src.join("a.txt"), "alpha 2");
            let r = go(&s, "r3", 3000);
            assert!(r.errors.is_empty(), "{:?}", r.errors);
            assert_eq!(read(&base("r3").join("a.txt")), "alpha 2");
            assert!(is_hidden_now(&base("r3").join("a.txt")));
            // back from the backup, elsewhere and to its place
            let snap = match mode {
                Mode::Versions => root.join(VERSIONS).join("r1"),
                Mode::Mirror => root.join(CURRENT),
            };
            hide(&snap.join("Documents/.cache"), true);
            let out = s._t.0.join("Restored");
            let stop = AtomicBool::new(false);
            restore(&snap, Path::new("Documents"), &Target::Folder(out.clone()), "x", &stop, &mut |_| {}).unwrap();
            let back = out.join("Documents");
            assert_eq!(is_hidden_now(&back.join("a.txt")), mode == Mode::Mirror, "{mode:?}");
            assert_eq!(is_hidden_now(&back.join("secret.txt")), mode == Mode::Versions, "{mode:?}");
            assert!(is_hidden_now(&back.join(".cache")), "{mode:?}: a folder the restore makes is hidden like the saved one");
            assert!(!is_hidden_now(&back.join("sub")));
            fs::remove_file(s.src.join("secret.txt")).unwrap();
            restore(&snap, Path::new("Documents/secret.txt"), &Target::Original(origins(&snap, &s.plan.sources)), "x", &stop, &mut |_| {}).unwrap();
            assert_eq!(is_hidden_now(&s.src.join("secret.txt")), mode == Mode::Versions, "{mode:?}");
            fs::remove_dir_all(&out).unwrap();
        }
    }

    #[test]
    fn names() {
        assert_eq!(safe_name("My: docs?"), "My_ docs_");
        assert_eq!(safe_name("  ..  "), "Backup");
        assert_eq!(aside_name(Path::new("C:/x/r.docx"), "t").file_name().unwrap(), "r (t).docx");
    }
}
