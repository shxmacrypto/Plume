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

/// Writes a file whole or not at all (a temporary file renamed over it).
pub fn write_atomic(path: &Path, bytes: &[u8]) -> bool {
    if let Some(p) = path.parent() {
        let _ = std::fs::create_dir_all(p);
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(&tmp, path).is_ok()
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
/// file can be made).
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
    let placed = if path.exists() { replace_with(path, &tmp) } else { std::fs::rename(&tmp, path) };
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
    /// The window's place: x, y, w, h, maximized.
    pub placement: Option<(i32, i32, i32, i32, bool)>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { theme: "system".into(), lang: "system".into(), wrap: true, numbers: false, zoom: 1.0, font: "mono".into(), status: true, placement: None }
    }
}

impl Settings {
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
}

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
    /// session.json was there but could not be read.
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
/// tab backup is then brought back as an unsaved tab: nothing is deleted on a guess.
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
        return Restored { session: Session::default(), lost: true, orphans: backup_ids(dir) };
    }
    Restored { session: Session::default(), lost: false, orphans: Vec::new() }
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
}

impl Pads {
    pub fn load(dir: &Path) -> Pads {
        let mut p: Pads = load(&dir.join("pads.json"));
        p.next_id = p.next_id.max(p.list.iter().map(|p| p.id + 1).max().unwrap_or(1));
        p
    }
    pub fn save(&self, dir: &Path) -> bool {
        save(&dir.join("pads.json"), self)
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

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plume-notepad-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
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

    #[test]
    fn absent_session_still_sweeps() {
        let d = tmp("nosession");
        assert!(write_backup(&d, 5, "left over"));
        let r = open_session(&d);
        assert!(!r.lost && r.orphans.is_empty() && r.session.tabs.is_empty());
        end_restore(&d, &[], &r);
        assert!(read_backup(&d, 5).is_none());
        let _ = std::fs::remove_dir_all(&d);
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
}
