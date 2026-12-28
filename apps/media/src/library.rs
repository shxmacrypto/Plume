//! The library: every photo and video under the chosen folders, newest first, with the date each was taken
//! (EXIF for photos, otherwise the file's date). The list is kept in the data folder so the window opens on it
//! at once; a scan in the background then brings it up to date, reading again only the files that changed.
//! Also the small things remembered about files: favorites, where each video stopped, view-only rotations.

use crate::{exif_info, image, settings::data_dir};
use serde::{Deserialize, Serialize};
use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering as AtOrd},
    },
    time::UNIX_EPOCH,
};
use windows::Win32::{
    Foundation::{FILETIME, SYSTEMTIME},
    System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub path: PathBuf,
    pub video: bool,
    /// When it was taken: local wall-clock seconds since 1970.
    pub taken: i64,
    /// The file's modification time (seconds since 1970, UTC) and size: they tell when it changed.
    pub mtime: i64,
    pub size: u64,
    /// Width / height as shown (0: not read yet; a video: from its first thumbnail).
    pub ratio: f32,
    /// The camera and the place written in a photo, for the search.
    pub camera: String,
    pub place: String,
    /// `camera` and `place` were read (a list kept by an older version has none).
    pub read: bool,
    /// Its folder could not be read by the last scan (a disk unplugged, a network folder out of reach): the file may still be there.
    pub away: bool,
}

impl Item {
    pub fn key(&self) -> u64 {
        image::thumb_key(&self.path, self.mtime, self.size)
    }
    pub fn folder(&self) -> PathBuf {
        self.path.parent().map(Path::to_path_buf).unwrap_or_default()
    }
}

/// The key of a file's thumbnail (0 when it is not there).
pub fn file_key(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |m| image::thumb_key(path, mtime_of(&m), m.len()))
}

/// Days since 1970-01-01 of a calendar date.
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The calendar date of a day number.
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { yoe + era * 400 + 1 } else { yoe + era * 400 }, m, d)
}

/// (year, month, day, hour, minute) of local wall-clock seconds.
pub fn parts(t: i64) -> (i64, u32, u32, u32, u32) {
    let (y, m, d) = civil_from_days(t.div_euclid(86400));
    let s = t.rem_euclid(86400);
    (y, m, d, (s / 3600) as u32, ((s / 60) % 60) as u32)
}

/// UTC seconds since 1970 → local wall-clock seconds (with the daylight saving time of that date).
pub fn local(utc: i64) -> i64 {
    let ft100 = (utc + 11_644_473_600) * 10_000_000;
    let ft = FILETIME { dwLowDateTime: ft100 as u32, dwHighDateTime: (ft100 >> 32) as u32 };
    let (mut st, mut lt) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        if FileTimeToSystemTime(&ft, &mut st).is_err() || SystemTimeToTzSpecificLocalTime(None, &st, &mut lt).is_err() {
            return utc;
        }
    }
    days_from_civil(lt.wYear as i64, lt.wMonth as u32, lt.wDay as u32) * 86400 + lt.wHour as i64 * 3600 + lt.wMinute as i64 * 60 + lt.wSecond as i64
}

fn mtime_of(m: &std::fs::Metadata) -> i64 {
    m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64)
}

/// One file, read from scratch.
pub fn read_item(path: &Path) -> Option<Item> {
    let m = std::fs::metadata(path).ok()?;
    let video = image::is_video(path);
    if !video && !image::is_photo(path) {
        return None;
    }
    let mtime = mtime_of(&m);
    let f = if video { None } else { Some(exif_info::facts(path)) };
    let ratio = f.as_ref().map_or(0.0, |f| image::ratio(path, f.turn));
    let taken = f.as_ref().and_then(|f| f.taken).unwrap_or_else(|| local(mtime));
    let (camera, place) = f.map(|f| (f.camera, f.place)).unwrap_or_default();
    Some(Item { path: path.to_path_buf(), video, taken, mtime, size: m.len(), ratio, camera, place, read: true, away: false })
}

fn skip_dir(name: &str, attrs: u32) -> bool {
    // hidden or system folders, and the usual places that are not anyone's photos
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    attrs & (HIDDEN | SYSTEM) != 0 || name.starts_with('.') || name.starts_with('$') || name.eq_ignore_ascii_case("node_modules")
}

/// Progress of a scan, read by the window.
#[derive(Default)]
pub struct Progress {
    pub files: AtomicUsize,
    pub stop: AtomicBool,
    /// The files deleted from Plume Media since it began: it may have seen them before.
    pub deleted: Mutex<HashSet<PathBuf>>,
}

/// What a scan found, with what was done while it ran: the files deleted since stay out, and those it knows as they are
/// `now` keep their proportions (a photo turned meanwhile, a video whose thumbnail came).
pub fn merge<'a>(mut items: Vec<Item>, now: impl Iterator<Item = &'a Item>, deleted: &HashSet<PathBuf>) -> Vec<Item> {
    items.retain(|i| !deleted.contains(&i.path));
    let now: HashMap<&Path, &Item> = now.filter(|i| i.ratio > 0.0).map(|i| (i.path.as_path(), i)).collect();
    for it in &mut items {
        if let Some(n) = now.get(it.path.as_path()).filter(|n| n.mtime == it.mtime && n.size == it.size) {
            it.ratio = n.ratio;
        }
    }
    items
}

/// Why a folder gave no list: true when it is only out of reach (a disk unplugged, a network folder, no right to read it),
/// false when it is not there any more.
fn out_of_reach(dir: &Path, e: &std::io::Error) -> bool {
    e.kind() != std::io::ErrorKind::NotFound || !gone(dir)
}

/// Every photo and video under `folders`, newest first. Files unchanged since `old` are not read again; those of a folder
/// that cannot be read now stay as `old` knew them, marked `away`.
pub fn scan(folders: &[PathBuf], old: &HashMap<PathBuf, Item>, progress: &Arc<Progress>) -> Vec<Item> {
    scan_depth(folders, old, progress, 32)
}

/// Like [`scan`], `max_depth` levels of subfolders down (0: the folders themselves only).
pub fn scan_depth(folders: &[PathBuf], old: &HashMap<PathBuf, Item>, progress: &Arc<Progress>, max_depth: u32) -> Vec<Item> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let mut stack: Vec<(PathBuf, u32)> = folders.iter().map(|f| (f.clone(), 0)).collect();
    let mut away: Vec<(PathBuf, u32)> = vec![];
    while let Some((dir, depth)) = stack.pop() {
        if progress.stop.load(AtOrd::Relaxed) {
            break;
        }
        let rd = match std::fs::read_dir(&dir) {
            Ok(rd) => rd,
            Err(e) => {
                if out_of_reach(&dir, &e) {
                    away.push((dir, depth));
                }
                continue;
            }
        };
        for e in rd {
            let Ok(e) = e else {
                // (the list cut short: the connection was lost)
                away.push((dir.clone(), depth));
                break;
            };
            let Ok(m) = e.metadata() else { continue };
            let path = e.path();
            if m.is_dir() {
                let name = e.file_name().to_string_lossy().to_string();
                if depth < max_depth && !skip_dir(&name, m.file_attributes()) {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            if !image::is_media(&path) || !seen.insert(path.to_string_lossy().to_lowercase()) {
                continue;
            }
            let (mtime, size) = (mtime_of(&m), m.len());
            let item = match old.get(&path) {
                // (a list kept by an older version does not say everything: its photos are read again, once)
                Some(o) if o.mtime == mtime && o.size == size && (o.read || o.video) => Some(Item { away: false, ..o.clone() }),
                _ => read_item(&path),
            };
            if let Some(it) = item {
                out.push(it);
                progress.files.fetch_add(1, AtOrd::Relaxed);
            }
        }
    }
    if !away.is_empty() {
        for it in old.values() {
            // within the depth asked for, and not in a folder left out of the library
            let below = |(dir, depth): &(PathBuf, u32)| {
                it.path.strip_prefix(dir).is_ok_and(|rest| depth + (rest.components().count() as u32).saturating_sub(1) <= max_depth)
            };
            if away.iter().any(below) && seen.insert(it.path.to_string_lossy().to_lowercase()) {
                out.push(Item { away: true, ..it.clone() });
            }
        }
    }
    sort(&mut out);
    out
}

pub fn sort(items: &mut [Item]) {
    items.sort_by(|a, b| b.taken.cmp(&a.taken).then_with(|| natural_cmp(&a.path.to_string_lossy(), &b.path.to_string_lossy())));
}

fn index_file() -> PathBuf {
    data_dir().join("library.tsv")
}

/// The list kept from last time.
pub fn load_index() -> Vec<Item> {
    let Ok(text) = std::fs::read_to_string(index_file()) else { return vec![] };
    let mut items: Vec<Item> = text
        .lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            let path = PathBuf::from(f.next()?);
            let video = f.next()? == "v";
            let taken = f.next()?.parse().ok()?;
            let mtime = f.next()?.parse().ok()?;
            let size = f.next()?.parse().ok()?;
            let ratio = f.next().and_then(|r| r.parse().ok()).unwrap_or(0.0);
            let camera = f.next();
            let (camera, place, read) = (camera.unwrap_or("").to_string(), f.next().unwrap_or("").to_string(), camera.is_some());
            Some(Item { path, video, taken, mtime, size, ratio, camera, place, read, away: false })
        })
        .collect();
    sort(&mut items);
    items
}

/// The number of a list to be saved: the later the list, the higher.
pub fn save_number() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, AtOrd::Relaxed) + 1
}

/// Keeps the list for the next start. `number` ([`save_number`]) is taken when the list is: one that was overtaken by a
/// later one is not written.
pub fn save_index(items: &[Item], number: u64) {
    // (after a scan, a rotation, a deletion: never two at once)
    static WRITTEN: Mutex<u64> = Mutex::new(0);
    let mut written = WRITTEN.lock().unwrap_or_else(|e| e.into_inner());
    if number < *written {
        return;
    }
    *written = number;
    let plain = |s: &str| s.replace(['\t', '\n', '\r'], " ");
    let mut s = String::with_capacity(items.len() * 80);
    for it in items {
        let p = it.path.to_string_lossy();
        if p.contains(['\t', '\n']) {
            continue;
        }
        let kind = if it.video { "v" } else { "p" };
        s.push_str(&format!("{p}\t{kind}\t{}\t{}\t{}\t{:.3}", it.taken, it.mtime, it.size, it.ratio));
        // (not read yet: it is read by the next scan)
        if it.read {
            s.push_str(&format!("\t{}\t{}", plain(&it.camera), plain(&it.place)));
        }
        s.push('\n');
    }
    let _ = std::fs::create_dir_all(data_dir());
    let tmp = index_file().with_extension("tmp");
    if std::fs::write(&tmp, s).is_ok() {
        let _ = std::fs::rename(&tmp, index_file());
    }
}

/// Compares names the way File Explorer orders them: "IMG_2" before "IMG_10", case aside.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (x.peek().copied(), y.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, _) => return Ordering::Less,
            (_, None) => return Ordering::Greater,
            (Some(c), Some(d)) if c.is_ascii_digit() && d.is_ascii_digit() => {
                let mut na = String::new();
                while let Some(c) = x.peek().copied().filter(char::is_ascii_digit) {
                    na.push(c);
                    x.next();
                }
                let mut nb = String::new();
                while let Some(c) = y.peek().copied().filter(char::is_ascii_digit) {
                    nb.push(c);
                    y.next();
                }
                let (ta, tb) = (na.trim_start_matches('0'), nb.trim_start_matches('0'));
                let o = ta.len().cmp(&tb.len()).then_with(|| ta.cmp(tb));
                if o != Ordering::Equal {
                    return o;
                }
            }
            (Some(c), Some(d)) => {
                let o = c.to_lowercase().cmp(d.to_lowercase());
                if o != Ordering::Equal {
                    return o;
                }
                x.next();
                y.next();
            }
        }
    }
}

/// The photos and videos of a folder, in File Explorer's order (for ← → after opening a file from Explorer).
pub fn folder_files(dir: &Path) -> Vec<PathBuf> {
    // (the list says what each one is: only a link is asked about, on its own; a question per file is long on a network)
    let file = |e: &std::fs::DirEntry| e.file_type().is_ok_and(|t| t.is_file() || t.is_symlink() && e.path().is_file());
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| rd.flatten().filter(|e| image::is_media(Path::new(&e.file_name())) && file(e)).map(|e| e.path()).collect())
        .unwrap_or_default();
    v.sort_by(|a, b| {
        let n = |p: &PathBuf| p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        natural_cmp(&n(a), &n(b))
    });
    v
}

/// What Plume Media remembers about files.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Store {
    /// Paths, lowercase.
    pub favorites: HashSet<String>,
    /// Where each video stopped, in seconds.
    pub resume: HashMap<String, f64>,
    /// The videos of `resume`, the one stopped last at the end: past [`RESUME_MAX`] the oldest are forgotten.
    resume_order: Vec<String>,
    /// Quarter turns of pictures that cannot be turned in their file.
    pub rotations: HashMap<String, u32>,
    /// The turns that only undid versions 1's second turn of a HEIC were taken away.
    heif_checked: bool,
    /// The file is there but could not be read: it is not written over until it can be.
    #[serde(skip)]
    held: bool,
}

pub fn norm(p: &Path) -> String {
    p.to_string_lossy().to_lowercase()
}

/// The most videos whose stopping point is kept.
pub const RESUME_MAX: usize = 500;

/// A file that is not there, on a fixed drive of this PC that is.
fn gone(p: &Path) -> bool {
    const DRIVE_FIXED: u32 = 3;
    let Some(std::path::Component::Prefix(pre)) = p.components().next() else { return false };
    let (std::path::Prefix::Disk(l) | std::path::Prefix::VerbatimDisk(l)) = pre.kind() else { return false };
    let root = windows::core::HSTRING::from(format!("{}:\\", l as char));
    let fixed = unsafe { windows::Win32::Storage::FileSystem::GetDriveTypeW(&root) } == DRIVE_FIXED;
    fixed && std::fs::symlink_metadata(p).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}

/// The store file as found on disk.
enum Disk {
    Missing,
    Read(Store),
    /// Not valid JSON (cut short, written over by something else).
    Damaged,
    /// There but not readable now (another program holds it, no rights).
    Held,
}

fn read_disk(f: &Path) -> Disk {
    match std::fs::read(f) {
        Ok(b) => serde_json::from_slice(&b).map_or(Disk::Damaged, Disk::Read),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Disk::Missing,
        Err(_) => Disk::Held,
    }
}

/// Moves a damaged file to the first free name of "store.json.bad", "store.json.bad1"…; false when it stayed.
pub fn keep_aside(f: &Path) -> bool {
    let name = f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    (0..100)
        .map(|i| f.with_file_name(if i == 0 { format!("{name}.bad") } else { format!("{name}.bad{i}") }))
        .find(|to| !to.exists())
        .is_some_and(|to| std::fs::rename(f, to).is_ok())
}

impl Store {
    fn file() -> PathBuf {
        data_dir().join("store.json")
    }
    /// The store kept from last time. A file held by another program is waited for a moment; one that stays
    /// unreadable is never written over (see [`Store::save`]); a damaged one is kept aside as "store.json.bad".
    pub fn load() -> Store {
        let f = Self::file();
        for _ in 0..10 {
            match read_disk(&f) {
                Disk::Read(mut s) => {
                    s.forget_gone();
                    s.bound_resume();
                    s.forget_corrections();
                    return s;
                }
                Disk::Missing => return Store::default(),
                Disk::Damaged => return Store { held: !keep_aside(&f), ..Store::default() },
                Disk::Held => std::thread::sleep(std::time::Duration::from_millis(100)),
            }
        }
        Store { held: true, ..Store::default() }
    }
    /// Writes the store. When the file could not be read at start, it is read now and what it held is kept; while
    /// it still cannot be read, nothing is written.
    pub fn save(&mut self) {
        let f = Self::file();
        if self.held {
            match read_disk(&f) {
                Disk::Read(disk) => self.take_missing(disk),
                Disk::Missing => {}
                Disk::Damaged if keep_aside(&f) => {}
                Disk::Damaged | Disk::Held => return,
            }
            self.held = false;
        }
        let _ = std::fs::create_dir_all(data_dir());
        if let Ok(b) = serde_json::to_vec(self) {
            let _ = crate::settings::write_whole(&f, &b);
        }
    }
    /// Adds what the file held that this session never saw (it could not be read at start).
    fn take_missing(&mut self, disk: Store) {
        self.favorites.extend(disk.favorites);
        for (k, v) in disk.resume {
            self.resume.entry(k).or_insert(v);
        }
        // the file's points are older than this session's
        let mut order: Vec<String> = disk.resume_order.into_iter().filter(|k| !self.resume_order.contains(k)).collect();
        order.append(&mut self.resume_order);
        self.resume_order = order;
        self.bound_resume();
        for (k, v) in disk.rotations {
            self.rotations.entry(k).or_insert(v);
        }
    }
    /// Keeps at most [`RESUME_MAX`] points: those from before the order was kept go first, then the oldest.
    fn bound_resume(&mut self) {
        self.resume_order.retain(|k| self.resume.contains_key(k));
        let mut over = self.resume.len().saturating_sub(RESUME_MAX);
        if over == 0 {
            return;
        }
        let ordered: HashSet<&String> = self.resume_order.iter().collect();
        let unordered: Vec<String> = self.resume.keys().filter(|k| !ordered.contains(k)).take(over).cloned().collect();
        over -= unordered.len();
        let oldest: Vec<String> = self.resume_order.drain(..over).collect();
        for k in unordered.iter().chain(&oldest) {
            self.resume.remove(k);
        }
    }
    /// Forgets the points of videos deleted or moved: files missing from a drive of this PC that is there. Other
    /// drives are left alone (a USB disk unplugged, a network share out of reach: their videos may come back).
    fn forget_gone(&mut self) {
        let gone: HashSet<String> = self.resume.keys().filter(|k| gone(Path::new(k))).cloned().collect();
        if !gone.is_empty() {
            self.resume.retain(|k, _| !gone.contains(k));
            self.resume_order.retain(|k| !gone.contains(k));
        }
    }
    /// Versions 1 turned some HEIC twice; a person who set one right by hand would now see it turned the other way.
    fn forget_corrections(&mut self) {
        if std::mem::replace(&mut self.heif_checked, true) {
            return;
        }
        self.rotations.retain(|k, r| {
            let undone = exif_info::copied_turn(Path::new(k)).map(|o| image::orientation_parts(o).0).filter(|t| *t > 0);
            undone.is_none_or(|t| (t + *r) % 4 != 0)
        });
    }
    pub fn is_favorite(&self, p: &Path) -> bool {
        self.favorites.contains(&norm(p))
    }
    /// Toggles; true when it became a favorite.
    pub fn toggle_favorite(&mut self, p: &Path) -> bool {
        let k = norm(p);
        if !self.favorites.remove(&k) {
            self.favorites.insert(k);
            return true;
        }
        false
    }
    pub fn rotation(&self, p: &Path) -> u32 {
        self.rotations.get(&norm(p)).copied().unwrap_or(0)
    }
    /// Remembers where a video stopped; forgets it near the start or the end.
    pub fn set_resume(&mut self, p: &Path, pos: f64, dur: f64) {
        let k = norm(p);
        self.resume_order.retain(|o| *o != k);
        if pos > 10.0 && dur > 60.0 && pos < dur - 15.0 {
            self.resume.insert(k.clone(), pos);
            self.resume_order.push(k);
            self.bound_resume();
        } else {
            self.resume.remove(&k);
        }
    }
    pub fn resume_at(&self, p: &Path) -> Option<f64> {
        self.resume.get(&norm(p)).copied()
    }
}

/// "1:05", "1:02:03".
pub fn clock(t: f64) -> String {
    let s = if t.is_finite() { t.max(0.0) as u64 } else { 0 };
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, (s / 60) % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// "3.4 MB" ("3,4 Mo" in French, "3,4 MB" in German).
pub fn bytes(n: u64) -> String {
    let (v, unit) = match n {
        0..1024 => (n as f64, "B"),
        1024..1_048_576 => (n as f64 / 1024.0, "KB"),
        1_048_576..1_073_741_824 => (n as f64 / 1_048_576.0, "MB"),
        _ => (n as f64 / 1_073_741_824.0, "GB"),
    };
    let s = if v < 10.0 && n >= 1024 { format!("{v:.1} {unit}") } else { format!("{v:.0} {unit}") };
    plume_ui::lang::size(plume_ui::dates::lang(crate::i18n::french()), &s)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    #[test]
    fn calendar() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        for d in [-1000, 0, 365, 10_957, 20_000, 30_000] {
            let (y, m, dd) = civil_from_days(d);
            assert_eq!(days_from_civil(y, m, dd), d);
        }
        assert_eq!(civil_from_days(days_from_civil(2024, 2, 29)), (2024, 2, 29));
        let t = days_from_civil(2026, 11, 11) * 86400 + 18 * 3600 + 5 * 60;
        assert_eq!(parts(t), (2026, 11, 11, 18, 5));
    }

    #[test]
    fn natural_order() {
        assert_eq!(natural_cmp("IMG_2.jpg", "IMG_10.jpg"), Ordering::Less);
        assert_eq!(natural_cmp("a.jpg", "B.jpg"), Ordering::Less);
        assert_eq!(natural_cmp("x01", "x1"), Ordering::Equal);
    }

    #[test]
    fn resume_rules() {
        let mut s = Store::default();
        let p = Path::new("C:/v/a.mp4");
        s.set_resume(p, 125.0, 600.0);
        assert_eq!(s.resume_at(p), Some(125.0));
        s.set_resume(p, 595.0, 600.0);
        assert_eq!(s.resume_at(p), None);
        assert!(s.toggle_favorite(Path::new("C:/A.jpg")));
        assert!(s.is_favorite(Path::new("c:/a.jpg")));
    }

    /// The store tests share one data folder (PLUME_MEDIA_DIR, set once to a temp folder, never the real one).
    pub static STORE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn store_dir() -> PathBuf {
        static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
        DIR.get_or_init(|| {
            let d = std::env::temp_dir().join(format!("plume-media-store-{}", std::process::id()));
            // SAFETY: set once, before any store test reads it; it only ever points away from the real profile
            unsafe { std::env::set_var("PLUME_MEDIA_DIR", &d) };
            d
        })
        .clone()
    }

    /// A fresh data folder; the store file's path.
    pub fn fresh_store() -> PathBuf {
        let d = store_dir();
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(data_dir(), d);
        d.join("store.json")
    }

    /// The file opened with no sharing at all (as a backup tool or an antivirus can hold it).
    pub fn hold(p: &Path) -> std::fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().read(true).share_mode(0).open(p).unwrap()
    }

    /// A store as written by the app (its video on a share out of reach: its point is kept all the same).
    const GOOD: &str = r#"{"favorites":["c:/p/a.jpg","c:/p/b.jpg"],"resume":{"\\\\nas\\v\\film.mp4":125.0},"rotations":{"c:/p/c.heic":1}}"#;

    #[test]
    fn a_damaged_store_is_kept_aside() {
        let _l = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let f = fresh_store();
        // cut short (a disk full, a crash of another program): unreadable as it is, precious all the same
        let damaged = &GOOD[..60];
        std::fs::write(&f, damaged).unwrap();
        let mut s = Store::load();
        assert!(s.favorites.is_empty());
        s.toggle_favorite(Path::new("C:/p/new.jpg"));
        s.save();
        let kept: Vec<String> = std::fs::read_dir(store_dir())
            .unwrap()
            .flatten()
            .filter(|e| std::fs::read(e.path()).is_ok_and(|b| b == damaged.as_bytes()))
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(kept, ["store.json.bad"], "the damaged file is kept aside, under a name of its own");
        assert!(Store::load().is_favorite(Path::new("C:/p/new.jpg")), "and the new store is written");
        // a second damaged file does not replace the first one kept
        std::fs::write(&f, "{oops").unwrap();
        Store::load().save();
        assert_eq!(std::fs::read(store_dir().join("store.json.bad")).unwrap(), damaged.as_bytes());
        assert_eq!(std::fs::read(store_dir().join("store.json.bad1")).unwrap(), b"{oops");
    }

    #[test]
    fn a_store_held_for_a_moment_is_read() {
        let _l = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let f = fresh_store();
        std::fs::write(&f, GOOD).unwrap();
        let held = hold(&f);
        let t = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(held);
        });
        let s = Store::load();
        t.join().unwrap();
        assert_eq!(s.favorites.len(), 2, "read once the other program let go of it");
        assert_eq!(s.resume_at(Path::new(r"\\nas\v\film.mp4")), Some(125.0));
    }

    #[test]
    fn a_store_that_cannot_be_read_is_never_written_over() {
        let _l = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let f = fresh_store();
        std::fs::write(&f, GOOD).unwrap();
        let held = hold(&f);
        let mut s = Store::load();
        s.toggle_favorite(Path::new("C:/p/new.jpg"));
        s.save();
        drop(held);
        assert_eq!(std::fs::read_to_string(&f).unwrap(), GOOD, "still held when saving: left alone");
        s.toggle_favorite(Path::new("C:/p/new.jpg"));
        // the session goes on: a favorite, a video stopped halfway
        s.toggle_favorite(Path::new("C:/p/new.jpg"));
        s.set_resume(Path::new(r"\\nas\v\other.mp4"), 300.0, 900.0);
        s.save();
        let back = Store::load();
        for p in ["C:/p/a.jpg", "C:/p/b.jpg", "C:/p/new.jpg"] {
            assert!(back.is_favorite(Path::new(p)), "{p}: {:?}", back.favorites);
        }
        assert_eq!(back.resume_at(Path::new(r"\\nas\v\film.mp4")), Some(125.0));
        assert_eq!(back.resume_at(Path::new(r"\\nas\v\other.mp4")), Some(300.0));
        assert_eq!(back.rotation(Path::new("C:/p/c.heic")), 1);
    }

    /// Points are not kept for ever: past a number of videos the oldest go.
    #[test]
    fn resume_points_are_bounded() {
        let mut s = Store::default();
        let v = |i: usize| PathBuf::from(format!("C:/v/{i}.mp4"));
        for i in 0..2000 {
            s.set_resume(&v(i), 100.0, 1000.0);
        }
        // the first one watched again: it becomes recent
        s.set_resume(&v(0), 200.0, 1000.0);
        s.set_resume(&v(2000), 100.0, 1000.0);
        assert!(s.resume.len() <= 500, "{} points kept", s.resume.len());
        assert_eq!(s.resume_at(&v(0)), Some(200.0));
        assert_eq!(s.resume_at(&v(2000)), Some(100.0));
        assert_eq!(s.resume_at(&v(1999)), Some(100.0));
        assert_eq!(s.resume_at(&v(1)), None);
        // a store written before the order was kept: those points go first, the newer ones stay
        let mut old: Store =
            serde_json::from_str(&format!("{{\"resume\":{{{}}}}}", (0..500).map(|i| format!("\"c:/old/{i}.mp4\":50.0")).collect::<Vec<_>>().join(",")))
                .unwrap();
        old.set_resume(Path::new("C:/new/a.mp4"), 100.0, 1000.0);
        assert_eq!(old.resume.len(), 500);
        assert_eq!(old.resume_at(Path::new("C:/new/a.mp4")), Some(100.0));
    }

    /// The point of a video deleted or moved is forgotten at the next start; one on a drive that is not there now
    /// (a USB disk unplugged) is kept for when it comes back.
    #[test]
    fn resume_points_of_gone_videos_are_forgotten() {
        let _l = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let f = fresh_store();
        let (here, gone) = (store_dir().join("here.mp4"), store_dir().join("gone.mp4"));
        std::fs::write(&here, b"x").unwrap();
        let drives = unsafe { windows::Win32::Storage::FileSystem::GetLogicalDrives() };
        let absent = (b'D'..=b'Z').find(|l| drives & (1 << (l - b'A')) == 0).map(|l| format!("{}:\\films\\a.mp4", l as char)).unwrap();
        let mut s = Store::default();
        for p in [here.clone(), gone.clone(), PathBuf::from(&absent)] {
            s.set_resume(&p, 100.0, 1000.0);
        }
        s.save();
        assert!(f.exists());
        let back = Store::load();
        assert_eq!(back.resume_at(&here), Some(100.0));
        assert_eq!(back.resume_at(&gone), None);
        assert_eq!(back.resume_at(Path::new(&absent)), Some(100.0), "{absent}");
    }

    #[test]
    fn formats() {
        let _l = crate::i18n::TEST_LOCK.lock();
        crate::i18n::set("en");
        assert_eq!(clock(65.0), "1:05");
        assert_eq!(clock(3723.0), "1:02:03");
        assert_eq!(bytes(3_565_158), "3.4 MB");
    }

    #[test]
    fn scans_a_folder() {
        let dir = std::env::temp_dir().join(format!("plume-media-scan-{}", std::process::id()));
        let sub = dir.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(dir.join("a.jpg"), b"x").unwrap();
        std::fs::write(sub.join("b.mp4"), b"x").unwrap();
        std::fs::write(dir.join("c.txt"), b"x").unwrap();
        let items = scan(std::slice::from_ref(&dir), &HashMap::new(), &Arc::new(Progress::default()));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(items.len(), 2);
        assert!(items.iter().any(|i| i.video));
    }

    fn drive_not_there() -> char {
        let drives = unsafe { windows::Win32::Storage::FileSystem::GetLogicalDrives() };
        (b'D'..=b'Z').find(|l| drives & (1 << (l - b'A')) == 0).map(|l| l as char).unwrap()
    }

    /// A disk unplugged, a network folder out of reach: its photos stay in the library. A folder really deleted does not.
    #[test]
    fn a_folder_out_of_reach_keeps_its_photos() {
        let dir = std::env::temp_dir().join(format!("plume-media-away-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("here.jpg"), b"x").unwrap();
        let usb = PathBuf::from(format!("{}:\\photos", drive_not_there()));
        let deleted = dir.join("deleted");
        let item = |p: PathBuf| Item {
            path: p,
            video: false,
            taken: 5,
            mtime: 1,
            size: 1,
            ratio: 1.5,
            camera: "X".into(),
            place: String::new(),
            read: true,
            away: false,
        };
        let known = [usb.join("a.jpg"), usb.join("trip").join("b.jpg"), deleted.join("c.jpg")];
        let old: HashMap<PathBuf, Item> = known.iter().map(|p| (p.clone(), item(p.clone()))).collect();
        let names = |v: &[Item], away: bool| {
            let mut n: Vec<String> = v.iter().filter(|i| i.away == away).map(|i| i.path.file_name().unwrap().to_string_lossy().to_string()).collect();
            n.sort();
            n
        };
        let go = |roots: &[PathBuf], depth: u32| scan_depth(roots, &old, &Arc::new(Progress::default()), depth);
        let all = go(&[dir.clone(), usb.clone(), deleted.clone()], 32);
        assert_eq!((names(&all, false), names(&all, true)), (vec!["here.jpg".into()], vec!["a.jpg".into(), "b.jpg".to_string()]));
        // the folder alone, without its subfolders; the folder taken out of the library
        assert_eq!(names(&go(std::slice::from_ref(&usb), 0), true), ["a.jpg"]);
        assert!(names(&go(std::slice::from_ref(&dir), 32), true).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What was done while a scan ran is not undone by what the scan had read before.
    #[test]
    fn a_scan_does_not_undo_what_was_done_meanwhile() {
        let item = |name: &str, video: bool, size: u64, ratio: f32| Item {
            path: PathBuf::from(format!(r"C:\p\{name}")),
            video,
            taken: 5,
            mtime: 1,
            size,
            ratio,
            camera: "X".into(),
            place: String::new(),
            read: true,
            away: false,
        };
        let found =
            vec![item("deleted.jpg", false, 1, 1.5), item("turned.jpg", false, 1, 1.5), item("film.mp4", true, 1, 0.0), item("saved.jpg", false, 9, 2.0)];
        let now = [item("turned.jpg", false, 1, 0.5), item("film.mp4", true, 1, 0.56), item("saved.jpg", false, 1, 1.0), item("gone.jpg", false, 1, 1.0)];
        let deleted = HashSet::from([PathBuf::from(r"C:\p\deleted.jpg")]);
        let list: Vec<(String, f32)> =
            merge(found, now.iter(), &deleted).iter().map(|i| (i.path.file_name().unwrap().to_string_lossy().to_string(), i.ratio)).collect();
        assert_eq!(list, [("turned.jpg".into(), 0.5), ("film.mp4".into(), 0.56), ("saved.jpg".to_string(), 2.0)]);
    }

    #[test]
    fn the_photos_beside_a_file_in_their_order() {
        let dir = std::env::temp_dir().join(format!("plume-media-beside-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("folder.jpg")).unwrap();
        for f in ["IMG_10.jpg", "IMG_2.JPG", "film.mp4", "notes.txt"] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        let mut want = vec!["film.mp4", "IMG_2.JPG", "IMG_10.jpg"];
        // (links need a right that not everyone has)
        if std::os::windows::fs::symlink_file(dir.join("IMG_2.JPG"), dir.join("link.jpg")).is_ok() {
            want.push("link.jpg");
            std::os::windows::fs::symlink_file(dir.join("none.jpg"), dir.join("nowhere.jpg")).unwrap();
        }
        let got: Vec<String> = folder_files(&dir).iter().map(|p| p.file_name().unwrap().to_string_lossy().to_string()).collect();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(got, want);
    }

    #[test]
    fn the_list_is_kept_with_what_the_search_needs() {
        let _l = STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        fresh_store();
        let it = Item {
            path: PathBuf::from(r"C:\p\a.jpg"),
            video: false,
            taken: 5,
            mtime: 6,
            size: 7,
            ratio: 1.5,
            camera: "Canon EOS R6".into(),
            place: "Porto, Portugal".into(),
            read: true,
            away: false,
        };
        let (first, second) = (save_number(), save_number());
        save_index(std::slice::from_ref(&it), second);
        assert_eq!(load_index(), std::slice::from_ref(&it));
        // an earlier list whose turn comes late does not replace it
        save_index(&[], first);
        assert_eq!(load_index(), std::slice::from_ref(&it));
        // a list of an older version: to be read again
        std::fs::write(index_file(), "C:\\p\\a.jpg\tp\t5\t6\t7\t1.500\n").unwrap();
        assert_eq!(load_index(), [Item { camera: String::new(), place: String::new(), read: false, ..it }]);
    }
}
