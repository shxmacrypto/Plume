//! What Plume Notepad keeps on disk, in %LOCALAPPDATA%\Plume\Notepad (PLUME_NOTEPAD_DIR in tests):
//! settings.json, session.json (the open tabs), tabs\<id>.txt (the text of tabs not saved yet, written a moment
//! after each change, so nothing is lost on close or crash) and pads.json (the sticky pads).

use crate::codec::{Encoding, Eol};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::path::{Path, PathBuf};

pub fn dir() -> PathBuf {
    if let Some(d) = std::env::var_os("PLUME_NOTEPAD_DIR") {
        return PathBuf::from(d);
    }
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Plume").join("Notepad")
}

/// The data folder this Plume Notepad works in: no other one uses it as long as this lives.
pub struct Held {
    pub dir: PathBuf,
    _lock: Option<std::fs::File>,
}

/// A file held open in `dir`, that no other process can open meanwhile. Ok(None): it cannot be made at all (a folder
/// nothing can be written in), so nobody else has it either. Err: another one has it.
fn lock(dir: &Path, tries: u32) -> Result<Option<std::fs::File>, ()> {
    use std::os::windows::fs::OpenOptionsExt;
    const SHARING_VIOLATION: i32 = 32;
    let _ = std::fs::create_dir_all(dir);
    for n in 0.. {
        // (the system closes it if the program crashes; the file itself stays, empty)
        match std::fs::OpenOptions::new().write(true).create(true).truncate(false).share_mode(0).open(dir.join("in-use")) {
            Ok(f) => return Ok(Some(f)),
            Err(e) if e.raw_os_error() != Some(SHARING_VIOLATION) => return Ok(None),
            Err(_) if n + 1 >= tries => return Err(()),
            // (one that is quitting, or an antivirus looking at the file)
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(100)),
        }
    }
    Err(())
}

/// What to do about another Plume Notepad, that has the folder or may have it.
pub enum Other {
    /// It does this launch's work: nothing is left to do here.
    Done,
    /// It may let the folder go, or show its window, in a moment.
    Wait,
    /// It keeps it: this one works in a folder of its own.
    Apart,
}

/// Two Plume Notepads at once (one as administrator, one not: neither sees nor can call the other) must not write over
/// each other's tabs: the first one has the folder, the next one `second` in it, then `second-3`…
/// `tries`: how many times to try for the first one, 0.1 s apart (one that is quitting lets it go in a moment). `other` is
/// asked before each of them: one that has just started takes the files as soon as it has a window. None: `Other::Done`.
pub fn hold(main: &Path, tries: u32, mut other: impl FnMut() -> Other) -> Option<Held> {
    for n in 0..tries.max(1) {
        let o = other();
        if matches!(o, Other::Done) {
            return None;
        }
        if let Ok(f) = lock(main, 1) {
            return Some(Held { dir: main.to_path_buf(), _lock: f });
        }
        if matches!(o, Other::Apart) {
            break;
        }
        if n + 1 < tries {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    Some(apart(main))
}

/// The folder of a second Plume Notepad.
fn apart(main: &Path) -> Held {
    for n in 2..50 {
        let dir = main.join(if n == 2 { "second".to_string() } else { format!("second-{n}") });
        if let Ok(f) = lock(&dir, 1) {
            return Held { dir, _lock: f };
        }
    }
    Held { dir: main.join(format!("second-{}", std::process::id())), _lock: None }
}

/// What a second Plume Notepad left in its own folder (texts not saved in a file, pads) comes back in the main one's, so
/// nothing waits there unseen. Only what was written here is removed there. How many texts and pads came.
pub fn adopt(main: &Path) -> usize {
    let Ok(list) = std::fs::read_dir(main) else { return 0 };
    let mut dirs: Vec<PathBuf> = list.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("second")).map(|e| e.path()).collect();
    dirs.sort();
    let mut came = 0;
    for dir in dirs {
        // (one that still runs keeps its own)
        if let Ok(_lock) = lock(&dir, 1) {
            came += adopt_tabs(main, &dir) + adopt_pads(main, &dir);
        }
    }
    came
}

fn adopt_tabs(main: &Path, from: &Path) -> usize {
    if backup_ids(from).is_empty() {
        return 0;
    }
    let mut mine = match read_patiently(&main.join("session.json")) {
        // (no list but texts: the start that follows brings them back, and these wait for the next one)
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !backup_ids(main).is_empty() => return 0,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Session::default(),
        // (not readable: the start that follows deals with it; these wait for the next one)
        r => match r.ok().and_then(|b| serde_json::from_slice::<Session>(&b).ok()) {
            Some(s) => s,
            None => return 0,
        },
    };
    let theirs = open_session(from);
    let lost = theirs.orphans.iter().map(|&id| TabInfo { id, unsaved: true, ..Default::default() });
    let next = mine.tabs.iter().map(|t| t.id).chain(backup_ids(main)).max().unwrap_or(0) + 1;
    let mut done = Vec::new();
    for t in theirs.session.tabs.iter().filter(|t| t.unsaved).cloned().chain(lost) {
        let id = next + done.len() as u64;
        // ("Untitled 2": a number nobody has here)
        let number = if t.path.is_some() { 0 } else { (1..).find(|n| mine.tabs.iter().all(|m| m.path.is_some() || m.number != *n)).unwrap_or(1) };
        if read_backup(from, t.id).is_some_and(|text| write_backup(main, id, &text)) {
            done.push((t.id, id));
            mine.tabs.push(TabInfo { id, number, ..t });
        }
    }
    if done.is_empty() || !mine.save(main) {
        done.iter().for_each(|&(_, id)| drop_backup(main, id));
        return 0;
    }
    done.iter().for_each(|&(id, _)| drop_backup(from, id));
    let mut left = theirs.session;
    left.tabs.retain(|t| !done.iter().any(|d| d.0 == t.id));
    left.save(from);
    done.len()
}

fn adopt_pads(main: &Path, from: &Path) -> usize {
    let theirs = Pads::load(from).list;
    if theirs.is_empty() {
        return 0;
    }
    let mut mine = Pads::load(main);
    if mine.held {
        return 0;
    }
    let mut n = 0;
    for p in theirs.into_iter().filter(|p| !p.text.is_empty()) {
        let id = mine.next_id.max(1);
        mine.next_id = id + 1;
        mine.list.push(Pad { id, ..p });
        n += 1;
    }
    if (n == 0 || mine.save(main)) && std::fs::remove_file(from.join("pads.json")).is_ok() { n } else { 0 }
}

/// Writes a file whole or not at all (a temporary file renamed over it).
pub fn write_atomic(path: &Path, bytes: &[u8]) -> bool {
    write_atomic_with(path, bytes, std::fs::File::sync_all)
}

/// `flush` sends the temporary file's bytes to the disk (tests watch it, or make it fail). Only once they are
/// there does it take the old file's place: a power cut right after the rename finds the new text, not an empty
/// file whose bytes were still waiting in the cache.
fn write_atomic_with(path: &Path, bytes: &[u8], flush: impl FnOnce(&std::fs::File) -> std::io::Result<()>) -> bool {
    use std::io::Write;
    if let Some(p) = path.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let tmp = path.with_extension("tmp");
    let written = std::fs::File::create(&tmp).and_then(|mut f| {
        f.write_all(bytes)?;
        flush(&f)
    });
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    std::fs::rename(&tmp, path).is_ok()
}

/// What a file on disk was when a tab last read or wrote it: its size and modification time (in 100 ns steps
/// since 1970). Another program writing the file changes one or both.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    pub len: u64,
    pub time: u64,
}

/// The file's stamp now; None when it is not there (or not a file, or cannot be read).
pub fn stamp(path: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(path).ok()?;
    if !m.is_file() {
        return None;
    }
    let t = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    Some(Stamp { len: m.len(), time: u64::try_from(t.as_nanos() / 100).unwrap_or(u64::MAX) })
}

/// What Windows says of a file one wants to open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum There {
    Yes,
    /// Its folder is there, not the file.
    No,
    /// Nothing can be said: a drive or a server that is not there, a folder one may not read.
    Unknown,
}

pub fn there(path: &Path) -> There {
    const FILE_NOT_FOUND: i32 = 2;
    const PATH_NOT_FOUND: i32 = 3;
    let code = |p: &Path| std::fs::metadata(p).err().map(|e| e.raw_os_error().unwrap_or(-1));
    match code(path) {
        None => There::Yes,
        Some(FILE_NOT_FOUND) => There::No,
        // its folder is not there: gone too if the drive is
        Some(PATH_NOT_FOUND) if path.ancestors().last().is_some_and(|root| root != path && code(root).is_none()) => There::No,
        Some(_) => There::Unknown,
    }
}

/// The same, given up after `ms`: a server that does not answer can take most of a minute, and the window waits.
pub fn there_within(path: &Path, ms: u64) -> There {
    let (tx, rx) = std::sync::mpsc::channel();
    let p = path.to_path_buf();
    std::thread::spawn(move || tx.send(there(&p)));
    rx.recv_timeout(std::time::Duration::from_millis(ms)).unwrap_or(There::Unknown)
}

/// How many names the file has on its disk (hard links): 1 for nearly every file.
fn names(path: &Path) -> u32 {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle},
    };
    let mut i = BY_HANDLE_FILE_INFORMATION::default();
    let ok = std::fs::File::open(path).is_ok_and(|f| unsafe { GetFileInformationByHandle(HANDLE(f.as_raw_handle()), &mut i) }.is_ok());
    if ok { i.nNumberOfLinks } else { 1 }
}

/// Writes a document the user saves.
pub fn save_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    save_file_with(path, bytes, std::io::Write::write_all)
}

/// A file name beside `path` nobody uses: "~notes.txt.1234-0.plume-tmp".
fn beside(path: &Path, n: u32, ext: &str) -> PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    path.with_file_name(format!("~{name}.{}-{n}.{ext}", std::process::id()))
}

/// Puts `tmp` in the place of `path`, which keeps its attributes, permissions and creation date (ReplaceFileW).
/// Err: nothing was replaced, `path` is still the old file (put back by name if Windows had moved it).
fn replace_with(path: &Path, tmp: &Path) -> std::io::Result<()> {
    use windows::Win32::Storage::FileSystem::{REPLACE_FILE_FLAGS, ReplaceFileW};
    use windows::core::HSTRING;
    let old = (0..100).map(|n| beside(path, n, "plume-old")).find(|p| !p.exists()).ok_or_else(|| std::io::Error::other("no free name"))?;
    let r = unsafe { ReplaceFileW(&HSTRING::from(path), &HSTRING::from(tmp), &HSTRING::from(old.as_path()), REPLACE_FILE_FLAGS(0), None, None) };
    match r {
        Ok(()) => {
            let _ = std::fs::remove_file(&old);
            Ok(())
        }
        Err(e) => {
            // ERROR_UNABLE_TO_MOVE_REPLACEMENT_2: the old file was moved to `old`, the new one stayed where it was
            if !path.exists() && old.exists() {
                std::fs::rename(&old, path)?;
            }
            Err(std::io::Error::other(e.message()))
        }
    }
}

/// `write` puts the bytes in an open file (tests make it fail half-way, as a full disk would).
/// The text goes to a new file beside the original first; only once it is whole on disk does it take the
/// original's place. A failure before that leaves the original untouched. Writing into the original itself is
/// the last resort, for a file Windows will not replace (held open by another program, a folder where no new
/// file can be made), and the only way for a file that has several names (hard links) or is reached through a link:
/// a new file in its place would leave the other names with the old text.
fn save_file_with(path: &Path, bytes: &[u8], write: impl Fn(&mut std::fs::File, &[u8]) -> std::io::Result<()>) -> std::io::Result<()> {
    let mut made = None;
    for n in 0..100 {
        let t = beside(path, n, "plume-tmp");
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&t) {
            Ok(f) => {
                made = Some((t, f));
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => break,
        }
    }
    let in_place = || -> std::io::Result<()> {
        let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(false).open(path)?;
        write(&mut f, bytes)?;
        f.set_len(bytes.len() as u64)?;
        f.sync_all()
    };
    let Some((tmp, mut f)) = made else { return in_place() };
    let whole = write(&mut f, bytes).and_then(|_| f.sync_all());
    drop(f);
    if let Err(e) = whole {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    let linked = names(path) > 1 || std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink());
    let placed = if linked {
        Err(std::io::Error::other("several names"))
    } else if path.exists() {
        replace_with(path, &tmp)
    } else {
        std::fs::rename(&tmp, path)
    };
    if placed.is_ok() {
        return Ok(());
    }
    let _ = std::fs::remove_file(&tmp);
    in_place()
}

fn load<T: DeserializeOwned + Default>(path: &Path) -> T {
    std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save<T: Serialize>(path: &Path, v: &T) -> bool {
    serde_json::to_vec_pretty(v).is_ok_and(|b| write_atomic(path, &b))
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// "system", "dark", "light".
    pub theme: String,
    /// "system" (Plume's or Windows' language) or a code of `plume_ui::lang::ALL` ("en", "fr", "es"…).
    pub lang: String,
    pub wrap: bool,
    pub numbers: bool,
    /// Text size, 1.0 = 14 px.
    pub zoom: f32,
    /// "mono" or "sans".
    pub font: String,
    pub status: bool,
    /// Wrong words are underlined.
    pub spell: bool,
    /// The window's place: x, y, w, h, maximized.
    pub placement: Option<(i32, i32, i32, i32, bool)>,
    /// The files opened or saved last, the newest first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub recent: Vec<PathBuf>,
}

/// How many recent files are kept.
const RECENT: usize = 12;

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "system".into(),
            lang: "system".into(),
            wrap: true,
            numbers: false,
            zoom: 1.0,
            font: "mono".into(),
            status: true,
            spell: true,
            placement: None,
            recent: Vec::new(),
        }
    }
}

impl Settings {
    /// A file was opened or saved: first of the recent ones. False if it already was.
    pub fn used(&mut self, path: &Path) -> bool {
        let same = |p: &PathBuf| p.as_os_str().eq_ignore_ascii_case(path.as_os_str());
        if self.recent.first().is_some_and(same) {
            return false;
        }
        self.recent.retain(|p| !same(p));
        self.recent.insert(0, path.to_path_buf());
        self.recent.truncate(RECENT);
        true
    }

    pub fn load(dir: &Path) -> Settings {
        let mut s: Settings = load(&dir.join("settings.json"));
        s.zoom = s.zoom.clamp(0.5, 4.0);
        s
    }
    pub fn save(&self, dir: &Path) -> bool {
        save(&dir.join("settings.json"), self)
    }
}

/// A tab as it is remembered.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TabInfo {
    pub id: u64,
    pub path: Option<PathBuf>,
    pub enc: Encoding,
    pub eol: Eol,
    pub caret: (usize, usize),
    pub top: (usize, usize),
    /// The text is in tabs\<id>.txt, not (or not only) in the file.
    pub unsaved: bool,
    /// "Untitled 2".
    pub number: u32,
    /// A UTF-16 file without a byte order mark (written back without one).
    pub no_bom: bool,
    /// The file as the tab last read or wrote it (to see that another program changed it since).
    pub disk: Option<Stamp>,
    /// The file was not there when the tab was opened with its name.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub fresh: bool,
    /// The file had bytes not valid in its encoding when the text not saved yet was read from it: saving asks first.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub lossy: bool,
    /// How many starts in a row its drive or its server was not there.
    #[serde(skip_serializing_if = "is_zero")]
    pub away: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// A saved tab whose drive is not there is kept in the list this many starts, then forgotten.
pub const AWAY_MAX: u32 = 30;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Session {
    pub tabs: Vec<TabInfo>,
    pub active: usize,
}

impl Session {
    pub fn save(&self, dir: &Path) -> bool {
        save(&dir.join("session.json"), self)
    }
}

pub fn backup_path(dir: &Path, id: u64) -> PathBuf {
    dir.join("tabs").join(format!("{id}.txt"))
}

pub fn write_backup(dir: &Path, id: u64, text: &str) -> bool {
    write_atomic(&backup_path(dir, id), text.as_bytes())
}

pub fn read_backup(dir: &Path, id: u64) -> Option<String> {
    read_patiently(&backup_path(dir, id)).ok().map(|b| String::from_utf8_lossy(&b).into_owned())
}

pub fn drop_backup(dir: &Path, id: u64) {
    let _ = std::fs::remove_file(backup_path(dir, id));
}

/// Backups no tab refers to any more (left by a crash between two writes).
pub fn sweep_backups(dir: &Path, keep: &[u64]) {
    let Ok(list) = std::fs::read_dir(dir.join("tabs")) else { return };
    for e in list.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let id = name.strip_suffix(".txt").and_then(|n| n.parse::<u64>().ok());
        if id.is_some_and(|id| !keep.contains(&id)) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

/// What the window starts from: the remembered tabs, and the backups to bring back on their own.
pub struct Restored {
    pub session: Session,
    /// session.json was there but could not be read, or it is not there and texts not saved are.
    pub lost: bool,
    /// Backups no remembered tab refers to, to reopen as unsaved tabs (only when the session was lost).
    pub orphans: Vec<u64>,
}

/// Reads a file that may be held for a moment by an antivirus or a sync program (at sign-in above all): a few
/// tries before giving up. NotFound at once.
fn read_patiently(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut tries = 0;
    loop {
        match std::fs::read(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound && tries < 5 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
            r => return r,
        }
    }
}

/// Moves a file that could not be read out of the way (`session.json.bad`, `session.json.bad2`…), so the next
/// save does not write over it. None if it could not be moved.
pub fn keep_aside(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_string_lossy().to_string();
    for n in 1..100 {
        let aside = path.with_file_name(if n == 1 { format!("{name}.bad") } else { format!("{name}.bad{n}") });
        if aside.exists() {
            continue;
        }
        return std::fs::rename(path, &aside).ok().map(|_| aside);
    }
    None
}

/// The ids of every tab backup on disk, in order.
pub fn backup_ids(dir: &Path) -> Vec<u64> {
    let Ok(list) = std::fs::read_dir(dir.join("tabs")) else { return Vec::new() };
    let mut ids: Vec<u64> = list.flatten().filter_map(|e| e.file_name().to_string_lossy().strip_suffix(".txt").and_then(|n| n.parse().ok())).collect();
    ids.sort_unstable();
    ids
}

/// The remembered tabs. A session.json that is there but cannot be read or understood is kept aside, and every
/// tab backup is then brought back as an unsaved tab: nothing is deleted on a guess. The same without a session.json (a
/// start that found it damaged, and ended before it wrote a new one).
pub fn open_session(dir: &Path) -> Restored {
    let path = dir.join("session.json");
    let bad = match read_patiently(&path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        Err(_) => true,
        Ok(b) => match serde_json::from_slice::<Session>(&b) {
            Ok(session) => return Restored { session, lost: false, orphans: Vec::new() },
            Err(_) => true,
        },
    };
    if bad {
        keep_aside(&path);
    }
    let orphans = backup_ids(dir);
    Restored { session: Session::default(), lost: bad || !orphans.is_empty(), orphans }
}

/// After the tabs are back: removes the backups nothing uses, unless the session was lost (then they are all
/// tabs again, or kept for the next start).
pub fn end_restore(dir: &Path, keep: &[u64], r: &Restored) {
    if !r.lost {
        sweep_backups(dir, keep);
    }
}

/// A sticky pad.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Pad {
    pub id: u64,
    pub text: String,
    /// Index in the pad colours.
    pub color: usize,
    /// Place on screen, in pixels.
    pub rect: (i32, i32, i32, i32),
    /// Stays over the other windows.
    pub on_top: bool,
    /// Shown (closed pads stay listed near the clock).
    pub open: bool,
}

impl Pad {
    /// The first line, for the list near the clock.
    pub fn title(&self) -> String {
        let first = self.text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
        let mut t: String = first.chars().take(40).collect();
        if first.chars().count() > 40 {
            t.push('…');
        }
        t
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Pads {
    pub list: Vec<Pad>,
    pub next_id: u64,
    /// pads.json is there but could not be read, and could not be moved aside yet: never written over.
    #[serde(skip)]
    pub held: bool,
}

impl Pads {
    /// The pads. A pads.json that is there but cannot be read (after a few tries) or understood is kept aside
    /// (`pads.json.bad`), as session.json is: the next save does not write over the pads in it.
    pub fn load(dir: &Path) -> Pads {
        let path = dir.join("pads.json");
        let mut p: Pads = match read_patiently(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Pads::default(),
            Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|_| Pads { held: true, ..Default::default() }),
            Err(_) => Pads { held: true, ..Default::default() },
        };
        if p.held && keep_aside(&path).is_some() {
            p.held = false;
        }
        p.next_id = p.next_id.max(p.list.iter().map(|p| p.id + 1).max().unwrap_or(1));
        p
    }
    pub fn save(&mut self, dir: &Path) -> bool {
        let path = dir.join("pads.json");
        if self.held {
            // the file that could not be read: moved aside first (once it is free), never written over
            if path.exists() && keep_aside(&path).is_none() {
                return false;
            }
            self.held = false;
        }
        save(&path, self)
    }
    pub fn get_mut(&mut self, id: u64) -> Option<&mut Pad> {
        self.list.iter_mut().find(|p| p.id == id)
    }
    pub fn get(&self, id: u64) -> Option<&Pad> {
        self.list.iter().find(|p| p.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The folder, or another one after two tries.
    fn hold_now(main: &Path) -> Held {
        hold(main, 2, || Other::Wait).expect("never done")
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plume-notepad-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    /// A power cut just after the rename must not find an empty session.json (or pads, settings, backup): the new
    /// bytes reach the disk while they are still in the temporary file, before it takes the old file's place.
    #[test]
    fn recent_files() {
        let mut s = Settings::default();
        assert!(s.used(Path::new(r"C:\a.txt")) && s.used(Path::new(r"C:\b.txt")));
        assert!(!s.used(Path::new(r"C:\B.TXT")), "already the last one");
        assert!(s.used(Path::new(r"c:\A.txt")));
        assert_eq!(s.recent, [PathBuf::from(r"c:\A.txt"), PathBuf::from(r"C:\b.txt")]);
        for i in 0..40 {
            s.used(&PathBuf::from(format!(r"C:\{i}.txt")));
        }
        assert_eq!(s.recent.len(), RECENT);
        // settings of an older version have none; none is not written
        let old: Settings = serde_json::from_str(r#"{"theme":"dark","zoom":1.2}"#).unwrap();
        assert!(old.recent.is_empty() && !serde_json::to_string(&old).unwrap().contains("recent"));
    }

    #[test]
    fn write_atomic_flushes_before_the_rename() {
        let d = tmp("flush");
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("session.json");
        std::fs::write(&p, b"old").unwrap();
        let seen = std::cell::RefCell::new(None);
        let ok = write_atomic_with(&p, b"new whole text", |f: &std::fs::File| {
            // when it is flushed: the temporary file holds every byte, the real one is still the old one
            *seen.borrow_mut() = Some((f.metadata()?.len(), std::fs::read(&p)?));
            Ok(())
        });
        assert!(ok);
        assert_eq!(seen.into_inner(), Some((14, b"old".to_vec())));
        assert_eq!(std::fs::read(&p).unwrap(), b"new whole text");
        // the flush fails (the disk went away): the old file stays as it was, no temporary file is left
        assert!(!write_atomic_with(&p, b"lost", |_| Err(std::io::Error::other("flush failed"))));
        assert_eq!(std::fs::read(&p).unwrap(), b"new whole text");
        assert!(!p.with_extension("tmp").exists());
        // the real one
        assert!(write_atomic(&p, b"{}"));
        assert_eq!(std::fs::read(&p).unwrap(), b"{}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn session_and_backups_round_trip() {
        let d = tmp("session");
        let s = Session {
            tabs: vec![TabInfo {
                id: 3,
                path: Some("C:\\x.txt".into()),
                enc: Encoding::Utf16Le,
                eol: Eol::Lf,
                caret: (2, 4),
                unsaved: true,
                ..Default::default()
            }],
            active: 0,
        };
        assert!(s.save(&d));
        assert_eq!(open_session(&d).session, s);
        assert!(write_backup(&d, 3, "unsaved\ntext"));
        assert!(write_backup(&d, 9, "left over"));
        assert_eq!(read_backup(&d, 3).as_deref(), Some("unsaved\ntext"));
        sweep_backups(&d, &[3]);
        assert!(read_backup(&d, 9).is_none());
        assert!(read_backup(&d, 3).is_some());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// NOTE-1: a second Plume Notepad (as administrator, or not) never works in the folder the first one has.
    #[test]
    fn two_at_once_have_each_their_folder() {
        let d = tmp("hold");
        let first = hold_now(&d);
        assert_eq!(first.dir, d);
        let second = hold_now(&d);
        assert_eq!(second.dir, d.join("second"));
        let third = hold_now(&d);
        assert_eq!(third.dir, d.join("second-3"));
        // what the second one leaves is not taken while it runs, and comes back once it has quit
        assert!(write_backup(&second.dir, 1, "written as administrator"));
        let tabs =
            vec![TabInfo { id: 1, unsaved: true, number: 1, ..Default::default() }, TabInfo { id: 2, path: Some("C:\\x.txt".into()), ..Default::default() }];
        assert!(Session { tabs, active: 0 }.save(&second.dir));
        let mut p = Pads::default();
        p.list.push(Pad { id: 1, text: "a pad".into(), ..Default::default() });
        assert!(p.save(&second.dir));
        assert!(write_backup(&d, 1, "mine"));
        assert!(Session { tabs: vec![TabInfo { id: 1, unsaved: true, number: 1, ..Default::default() }], active: 0 }.save(&d));
        assert_eq!(adopt(&d), 0);
        drop(second);
        assert_eq!(adopt(&d), 2);
        let s = open_session(&d).session;
        assert_eq!(s.tabs.iter().map(|t| (t.id, t.number)).collect::<Vec<_>>(), [(1, 1), (2, 2)]);
        assert_eq!((read_backup(&d, 1).as_deref(), read_backup(&d, 2).as_deref()), (Some("mine"), Some("written as administrator")));
        assert_eq!(Pads::load(&d).list[0].text, "a pad");
        // once
        assert_eq!(adopt(&d), 0);
        assert_eq!((backup_ids(&d), backup_ids(&d.join("second"))), (vec![1, 2], vec![]));
        // the first one quits: its folder is free again
        drop(first);
        assert_eq!(hold_now(&d).dir, d);
        drop(third);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The texts of a second Plume Notepad stay where they are when they cannot be written here.
    #[test]
    fn nothing_is_taken_from_the_second_folder_when_the_disk_is_full() {
        let d = tmp("adoptfull");
        let second = d.join("second");
        assert!(write_backup(&second, 1, "draft"));
        assert!(Session { tabs: vec![TabInfo { id: 1, unsaved: true, ..Default::default() }], active: 0 }.save(&second));
        std::fs::write(d.join("tabs"), "a file where the folder goes").unwrap();
        assert_eq!(adopt(&d), 0);
        assert_eq!(read_backup(&second, 1).as_deref(), Some("draft"));
        std::fs::remove_file(d.join("tabs")).unwrap();
        // its list could not be read: its texts come back all the same
        std::fs::write(second.join("session.json"), "{\"tabs\": [").unwrap();
        assert_eq!(adopt(&d), 1);
        assert_eq!(open_session(&d).session.tabs.len(), 1);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// NOTE-10, NOTE-11: "not there" is said only of a file whose drive answers.
    #[test]
    fn a_missing_file_and_a_missing_drive_are_told_apart() {
        let d = tmp("there");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a.txt"), "x").unwrap();
        assert_eq!(there(&d.join("a.txt")), There::Yes);
        assert_eq!(there(&d.join("b.txt")), There::No);
        assert_eq!(there(&d.join("no folder").join("b.txt")), There::No);
        let free = (b'D'..=b'Z').rev().map(|c| format!("{}:\\", c as char)).find(|r| std::fs::metadata(r).is_err()).expect("a drive letter not used");
        assert_eq!(there(&Path::new(&free).join("notes").join("a.txt")), There::Unknown);
        assert_eq!(there(&Path::new(&free).join("a.txt")), There::Unknown);
        assert_eq!(there_within(&d.join("a.txt"), 5000), There::Yes);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// NOTE-12: a file that has two names keeps both on the same text.
    #[test]
    fn a_file_with_two_names_stays_one_file() {
        let d = tmp("links");
        std::fs::create_dir_all(&d).unwrap();
        let (a, b) = (d.join("a.txt"), d.join("b.txt"));
        std::fs::write(&a, "the old text, longer").unwrap();
        std::fs::hard_link(&a, &b).unwrap();
        assert_eq!((names(&a), names(&d.join("none"))), (2, 1));
        save_file(&a, b"new").unwrap();
        assert_eq!((std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap()), (b"new".to_vec(), b"new".to_vec()));
        assert_eq!(names(&b), 2);
        // through a symbolic link (Windows lets an ordinary account make one only in developer mode)
        let l = d.join("link.txt");
        if std::os::windows::fs::symlink_file(&a, &l).is_ok() {
            save_file(&l, b"by the link").unwrap();
            assert_eq!(std::fs::read(&b).unwrap(), b"by the link");
            assert!(std::fs::symlink_metadata(&l).unwrap().file_type().is_symlink());
            std::fs::remove_file(&l).unwrap();
        } else {
            println!("no symbolic link could be made here");
        }
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2, "a temporary file was left behind");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// X1/N2: a session.json that is there but cannot be read must not cost the unsaved tabs.
    #[test]
    fn unreadable_session_keeps_unsaved_tabs() {
        let d = tmp("badsession");
        assert!(write_backup(&d, 4, "draft"));
        assert!(write_backup(&d, 9, "other draft"));
        std::fs::write(d.join("session.json"), b"{\"tabs\": [{\"id\": 4, \"unsa").unwrap();
        let r = open_session(&d);
        // restore brings back what the session listed (nothing here), then ends
        end_restore(&d, &[], &r);
        assert_eq!(read_backup(&d, 4).as_deref(), Some("draft"), "the unsaved tab was deleted");
        assert_eq!(read_backup(&d, 9).as_deref(), Some("other draft"));
        assert!(r.lost, "a broken session.json is not an absent one");
        assert_eq!(r.orphans, vec![4, 9]);
        // the broken file is kept aside, and the next save does not write over that copy
        let aside = d.join("session.json.bad");
        assert_eq!(std::fs::read(&aside).unwrap(), b"{\"tabs\": [{\"id\": 4, \"unsa");
        assert!(Session::default().save(&d));
        assert!(aside.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// N3: a save that fails half-way (full disk, share gone) leaves the file as it was, and no stray file.
    #[test]
    fn failed_save_keeps_the_original() {
        let d = tmp("failsave");
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("notes.txt");
        std::fs::write(&p, "the old text, all of it").unwrap();
        let r = save_file_with(&p, b"the new text, longer than the old one", |f, b| {
            std::io::Write::write_all(f, &b[..5])?;
            Err(std::io::Error::other("disk full"))
        });
        assert!(r.is_err());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "the old text, all of it");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "a temporary file was left behind");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// N3: saving keeps the file's attributes, creates new files, and still works when the file cannot be
    /// replaced (another program holds it open without letting it be renamed).
    #[test]
    fn save_replaces_and_falls_back() {
        use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
        let d = tmp("save");
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("new.txt");
        save_file(&p, b"first").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"first");
        // hidden + archive: kept
        let hidden = d.join("hidden.txt");
        std::fs::write(&hidden, "old").unwrap();
        let st = std::process::Command::new("attrib").arg("+h").arg(&hidden).status().unwrap();
        assert!(st.success());
        save_file(&hidden, b"new text").unwrap();
        assert_eq!(std::fs::read(&hidden).unwrap(), b"new text");
        assert!(std::fs::metadata(&hidden).unwrap().file_attributes() & 0x2 != 0, "the hidden attribute was lost");
        // held open by someone who shares reading and writing, not deleting
        let held = d.join("held.txt");
        std::fs::write(&held, "a long old text that is longer").unwrap();
        let h = std::fs::OpenOptions::new().read(true).share_mode(0x1 | 0x2).open(&held).unwrap();
        save_file(&held, b"short").unwrap();
        drop(h);
        assert_eq!(std::fs::read(&held).unwrap(), b"short");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 3, "a temporary file was left behind");
        let _ = std::process::Command::new("attrib").arg("-h").arg(&hidden).status();
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Texts not saved and no list of tabs: they come back, and are not deleted.
    #[test]
    fn absent_session_brings_the_texts_back() {
        let d = tmp("nosession");
        // the very first start has nothing to say
        let r = open_session(&d);
        assert!(!r.lost && r.orphans.is_empty() && r.session.tabs.is_empty());
        assert!(write_backup(&d, 5, "a draft"));
        let r = open_session(&d);
        assert!(r.lost && r.session.tabs.is_empty());
        assert_eq!(r.orphans, [5]);
        end_restore(&d, &[5], &r);
        assert_eq!(read_backup(&d, 5).as_deref(), Some("a draft"));
        // a list that can be read still sweeps what it does not name
        assert!(Session::default().save(&d));
        let r = open_session(&d);
        assert!(!r.lost && r.orphans.is_empty());
        end_restore(&d, &[], &r);
        assert!(read_backup(&d, 5).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A damaged session.json is moved aside, then the program ends before it wrote a new one (the power goes): the next
    /// start finds no list at all, and the texts are still there.
    #[test]
    fn a_damaged_session_and_a_power_cut_lose_nothing() {
        let d = tmp("badtwice");
        assert!(write_backup(&d, 4, "draft") && write_backup(&d, 9, "other draft"));
        std::fs::write(d.join("session.json"), b"{\"tabs\": [{").unwrap();
        for start in 0..3 {
            let r = open_session(&d);
            assert!(r.lost, "start {start}");
            assert_eq!(r.orphans, [4, 9], "start {start}");
            end_restore(&d, &r.orphans, &r);
        }
        assert_eq!((read_backup(&d, 4).as_deref(), read_backup(&d, 9).as_deref()), (Some("draft"), Some("other draft")));
        // what a second Plume Notepad left waits too: a list with its texts alone would condemn the others
        let second = d.join("second");
        assert!(write_backup(&second, 1, "of the second"));
        assert_eq!(adopt(&d), 0);
        let r = open_session(&d);
        assert_eq!(r.orphans, [4, 9]);
        end_restore(&d, &r.orphans, &r);
        let tabs = r.orphans.iter().map(|&id| TabInfo { id, unsaved: true, ..Default::default() }).collect();
        assert!(Session { tabs, active: 0 }.save(&d));
        // (its own list was not there either)
        assert_eq!(adopt(&d), 1);
        assert_eq!(open_session(&d).session.tabs.len(), 3);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// While another one has the folder, it is asked again and again whether it takes the files.
    #[test]
    fn the_one_that_has_the_folder_is_asked_again() {
        let d = tmp("holdask");
        let first = hold_now(&d);
        let start = std::time::Instant::now();
        // its window shows after a moment
        let mut asked = 0;
        let r = hold(&d, 50, || {
            asked += 1;
            if asked == 4 { Other::Done } else { Other::Wait }
        });
        assert!(r.is_none() && asked == 4 && !d.join("second").exists());
        // it does not take them: a folder of its own at once
        let r = hold(&d, 50, || Other::Apart).unwrap();
        assert_eq!(r.dir, d.join("second"));
        assert!(start.elapsed().as_secs_f32() < 3.0, "{:?}", start.elapsed());
        // it quits meanwhile
        let mut first = Some(first);
        let mut asked = 0;
        let r = hold(&d, 50, || {
            asked += 1;
            if asked == 3 {
                first = None;
            }
            Other::Wait
        });
        assert_eq!(r.unwrap().dir, d);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Bytes that would be lost are remembered with the tab; the list of an older version has none.
    #[test]
    fn a_tab_remembers_the_bytes_it_would_lose() {
        let t = TabInfo { id: 1, unsaved: true, lossy: true, ..Default::default() };
        let s = serde_json::to_string(&t).unwrap();
        assert_eq!(serde_json::from_str::<TabInfo>(&s).unwrap(), t);
        let old = serde_json::to_string(&TabInfo { lossy: false, ..t }).unwrap();
        assert!(!old.contains("lossy") && !serde_json::from_str::<TabInfo>(&old).unwrap().lossy);
    }

    #[test]
    fn settings_defaults_and_old_files() {
        let d = tmp("settings");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("settings.json"), r#"{"wrap":false,"zoom":99}"#).unwrap();
        let s = Settings::load(&d);
        assert!(!s.wrap && s.status && s.zoom == 4.0);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn pads_ids_and_titles() {
        let d = tmp("pads");
        let mut p = Pads::default();
        p.list.push(Pad { id: 7, text: "\n  Groceries \nmilk".into(), ..Default::default() });
        assert!(p.save(&d));
        let p = Pads::load(&d);
        assert_eq!(p.next_id, 8);
        assert_eq!(p.list[0].title(), "Groceries");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A pads.json that cannot be read or understood must not cost the pads in it: the next save (at quit, or a
    /// new pad) never writes over it.
    #[test]
    fn unreadable_pads_are_not_written_over() {
        // cut short (a crash while it was written by another program, a disk error)
        let d = tmp("badpads");
        std::fs::create_dir_all(&d).unwrap();
        let broken = b"{\"list\": [{\"id\": 1, \"text\": \"Call the plumber\"}, {\"id\": 2, \"te";
        std::fs::write(d.join("pads.json"), broken).unwrap();
        let mut p = Pads::load(&d);
        assert!(p.list.is_empty());
        p.list.push(Pad { id: p.next_id, text: "new pad".into(), ..Default::default() });
        assert!(p.save(&d));
        let aside = d.join("pads.json.bad");
        assert_eq!(std::fs::read(&aside).ok().as_deref(), Some(&broken[..]), "the pads that could not be read were written over");
        assert_eq!(Pads::load(&d).list.len(), 1);
        let _ = std::fs::remove_dir_all(&d);

        // held for a moment by another program (an antivirus or a sync program at sign-in): read once it is free
        use std::os::windows::fs::OpenOptionsExt;
        let d = tmp("heldpads");
        let mut keep = Pads::default();
        keep.list.push(Pad { id: 4, text: "Dentist on Friday".into(), open: true, ..Default::default() });
        assert!(keep.save(&d));
        let h = std::fs::OpenOptions::new().read(true).share_mode(0).open(d.join("pads.json")).unwrap();
        let free = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(h);
        });
        let mut p = Pads::load(&d);
        free.join().unwrap();
        assert_eq!(p.list.len(), 1, "pads held for a moment were read as none");
        assert!(p.save(&d));
        assert_eq!(Pads::load(&d).list[0].text, "Dentist on Friday");

        // held all along: nothing is read, and nothing is written over once it is free
        let h = std::fs::OpenOptions::new().read(true).share_mode(0).open(d.join("pads.json")).unwrap();
        let mut p = Pads::load(&d);
        drop(h);
        assert!(p.list.is_empty());
        let _ = p.save(&d);
        let all: Vec<Pad> = std::fs::read_dir(&d)
            .unwrap()
            .flatten()
            .filter_map(|e| serde_json::from_slice::<Pads>(&std::fs::read(e.path()).ok()?).ok())
            .flat_map(|p| p.list)
            .collect();
        assert!(all.iter().any(|p| p.text == "Dentist on Friday"), "the pads were written over: {all:?}");
        let _ = std::fs::remove_dir_all(&d);
    }
}
