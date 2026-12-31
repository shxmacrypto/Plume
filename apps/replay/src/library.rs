//! The clips on the disk. There is no database: the list is made from the files of the folder (one folder per game),
//! so clips moved, renamed or deleted elsewhere are simply seen as they are.
//!
//! Three files of the app's own folder help: `library.json` remembers how long and how large each file is, so that
//! nothing is opened twice (it may be deleted at any time), `stars.json` keeps the favourites, and `guests.json` the
//! places of the clips that were saved out of the folder while it could not be reached.
//!
//! A worker reads the folder (`Job`) and answers with `Msg::Library`; the window's thread alone changes the list. What
//! is done here meanwhile (a clip added, renamed, binned) counts in `edits`: a reading that began before is read again
//! instead of being believed.

use crate::{
    files::{self, When},
    mp4read::{self, Facts},
    msg::{self, Msg},
};
use serde::{Deserialize, Serialize};
use std::{
    cmp::Ordering,
    collections::{HashMap, HashSet},
    ffi::OsString,
    io,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows::{
    Win32::{
        Foundation::{ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS, FILETIME, SYSTEMTIME},
        Storage::FileSystem::{
            FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN,
            MOVE_FILE_FLAGS, MoveFileExW,
        },
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
            Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
        },
    },
    core::HSTRING,
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Clip {
    /// Its number while the app runs: it stays the same when the clip is renamed.
    pub id: u64,
    pub path: PathBuf,
    /// The name the person gave it, else the game's.
    pub title: String,
    /// The person named it.
    pub named: bool,
    /// The folder it is in ("": directly in the folder of the clips).
    pub game: String,
    pub when: When,
    /// 0: not known. The file is damaged, only in the cloud, or not read yet.
    pub secs: f64,
    pub size: u64,
    pub w: u32,
    pub h: u32,
    pub star: bool,
}

/// Why a clip could not be renamed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Nothing is left of the name once the characters Windows refuses are taken off.
    Empty,
    /// Another file has it.
    Taken,
    /// The file is open somewhere, or the disk refuses.
    Busy,
    /// The file is no longer there, or its disk is not.
    Gone,
}

/// What the worker found: for [`Library::heard`].
pub struct Found {
    run: u64,
    edits: u64,
    step: Step,
    /// Each with the time its file was changed.
    clips: Vec<(Clip, u64)>,
    known: Option<Arc<Known>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// What was there last time, while the folder is read.
    Cached,
    /// All the files, some not opened yet.
    Part,
    Whole,
    /// Nothing changed since the last time.
    Same,
    /// The folder cannot be reached.
    Lost,
}

type Read = fn(&Path) -> Option<Facts>;
type Tell = Arc<dyn Fn(Found) + Send + Sync>;

pub struct Library {
    folder: PathBuf,
    data: PathBuf,
    /// The newest first.
    clips: Vec<Clip>,
    /// When the file of each was changed (with the size, it tells a file whatever its name).
    changed: HashMap<u64, u64>,
    games: Vec<(String, usize)>,
    total: u64,
    ready: bool,
    lost: bool,
    version: u64,
    stars: Stars,
    known: Arc<Known>,
    /// Clips saved elsewhere, because the folder could not be reached.
    guests: Vec<PathBuf>,
    /// Which library this is: what the worker of an older one says is not listened to.
    run: u64,
    alive: Arc<AtomicBool>,
    edits: u64,
    busy: bool,
    again: bool,
    last: Option<Instant>,
    read: Read,
    tell: Tell,
    /// Clips that do not exist, to draw the library with (tests).
    sample: bool,
}

/// The folder is not read more often than this.
const PACE: Duration = Duration::from_secs(1);

/// Numbers are never used again, even once another folder is chosen: an old one finds nothing, never another clip.
static NEXT: AtomicU64 = AtomicU64::new(1);
static RUN: AtomicU64 = AtomicU64::new(1);
static VERSION: AtomicU64 = AtomicU64::new(1);

impl Default for Library {
    fn default() -> Library {
        Library::blank(Path::new(""), Path::new(""), mp4read::facts, Arc::new(|_| {}))
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        self.alive.store(false, Relaxed);
        finish(&self.stars.file);
        finish(&self.data.join(GUESTS));
    }
}

/// The clips that are not in the folder: their whole paths.
const GUESTS: &str = "guests.json";

#[derive(Serialize, Deserialize)]
struct Guests {
    v: u32,
    files: Vec<PathBuf>,
}

impl Library {
    /// The clips of a folder. They are read by a worker, which sends `Msg::Library` once or several times. `data`: the
    /// app's own folder.
    pub fn open(folder: &Path, data: &Path) -> Library {
        #[cfg(feature = "test-hook")]
        if let Ok(n) = std::env::var("PLUME_REPLAY_SAMPLE") {
            let mut l = Library::blank(folder, data, mp4read::facts, Arc::new(|_| {}));
            l.sample = true;
            l.clips = sample(folder, n.parse().ok().filter(|n| *n > 1).unwrap_or(14));
            l.changed = l.clips.iter().map(|c| (c.id, c.id)).collect();
            NEXT.fetch_max(l.clips.len() as u64 + 1, Relaxed);
            l.ready = true;
            l.counted();
            return l;
        }
        Library::open_with(folder, data, mp4read::facts, Arc::new(|f| msg::post(Msg::Library(f))))
    }

    fn open_with(folder: &Path, data: &Path, read: Read, tell: Tell) -> Library {
        let mut l = Library::blank(folder, data, read, tell);
        l.stars = Stars::load(data);
        // (those of a folder that was chosen since are found with the others, unless they are too deep in it)
        l.guests = read_guests(data).into_iter().filter(|p| inside(p, folder).is_none_or(|i| i.components().count() > 2)).collect();
        l.start(Duration::ZERO);
        l
    }

    fn blank(folder: &Path, data: &Path, read: Read, tell: Tell) -> Library {
        Library {
            folder: folder.into(),
            data: data.into(),
            clips: vec![],
            changed: HashMap::new(),
            games: vec![],
            total: 0,
            ready: false,
            lost: false,
            version: VERSION.fetch_add(1, Relaxed),
            stars: Stars::default(),
            known: Arc::default(),
            guests: vec![],
            run: RUN.fetch_add(1, Relaxed),
            alive: Arc::new(AtomicBool::new(true)),
            edits: 0,
            busy: false,
            again: false,
            last: None,
            read,
            tell,
            sample: false,
        }
    }

    /// The worker's answer.
    pub fn heard(&mut self, f: Found) {
        if f.run != self.run || self.sample {
            return;
        }
        let stale = f.edits != self.edits;
        if let Some(mut k) = f.known {
            if stale {
                // (what was learnt here meanwhile is kept too)
                let all = Arc::make_mut(&mut k);
                for (key, r) in &self.known.rows {
                    all.rows.entry(key.clone()).or_insert_with(|| r.clone());
                }
                // (this list is not shown: the next reading has to tell all, even when it finds the same files)
                all.dirty = true;
            }
            self.known = k;
        }
        match f.step {
            Step::Cached => {
                self.more(f.clips);
                self.ready = true;
                return;
            }
            Step::Part => {
                if !stale {
                    self.take(f.clips, true);
                    self.ready = true;
                }
                return;
            }
            Step::Whole if !stale => self.take(f.clips, true),
            Step::Lost if !stale => self.more(f.clips),
            _ => {}
        }
        (self.busy, self.last) = (false, Some(Instant::now()));
        self.lost = f.step == Step::Lost;
        let again = std::mem::take(&mut self.again);
        if stale && !(self.lost && self.guests.is_empty()) {
            return self.start(Duration::ZERO);
        }
        self.ready = true;
        if again {
            self.start(PACE);
        }
    }

    /// Clips are added to what is shown, or take the place of the same ones.
    fn more(&mut self, mut list: Vec<(Clip, u64)>) {
        if list.is_empty() {
            return;
        }
        let there: HashSet<OsString> = list.iter().map(|c| key(&c.0.path)).collect();
        list.extend(self.clips.iter().filter(|c| !there.contains(&key(&c.path))).map(|c| (c.clone(), self.changed.get(&c.id).copied().unwrap_or(0))));
        self.take(list, false);
    }

    /// A new list takes the place of the old one: each clip keeps its number and its star. `whole`: it is what the
    /// folder holds now, so what is not in it is no longer there.
    fn take(&mut self, mut list: Vec<(Clip, u64)>, whole: bool) {
        list.sort_by(|a, b| order(&a.0, &b.0));
        let new: Vec<Mark> = list.iter().map(|(c, t)| Mark::of(&c.path, c.size, *t)).collect();
        let old: Vec<Mark> = self.clips.iter().map(|c| Mark::of(&c.path, c.size, self.changed.get(&c.id).copied().unwrap_or(0))).collect();
        for (c, at) in self.clips.iter().zip(pair(&old, &new, |_, _| true)) {
            if let Some(i) = at {
                list[i].0.id = c.id;
            }
        }
        for (c, _) in &mut list {
            if c.id == 0 {
                c.id = NEXT.fetch_add(1, Relaxed);
            }
        }
        if self.stars.meet(&self.folder, &mut list, &new, whole) {
            self.stars.save();
        }
        self.changed = list.iter().map(|(c, t)| (c.id, *t)).collect();
        let list: Vec<Clip> = list.into_iter().map(|c| c.0).collect();
        if list.len() != self.clips.len() || !list.iter().zip(&self.clips).all(|(a, b)| alike(a, b)) {
            self.clips = list;
            self.counted();
        }
    }

    /// After any change of the list.
    fn counted(&mut self) {
        self.version = VERSION.fetch_add(1, Relaxed);
        self.total = self.clips.iter().map(|c| c.size).sum();
        self.games.clear();
        let mut at: HashMap<&str, usize> = HashMap::new();
        for c in self.clips.iter().filter(|c| !c.game.is_empty()) {
            let i = *at.entry(&c.game).or_insert_with(|| {
                self.games.push((c.game.clone(), 0));
                self.games.len() - 1
            });
            self.games[i].1 += 1;
        }
    }

    /// The size of each clip and when it was changed, when the folder was read whole and nothing is being read.
    pub fn marks(&self) -> Option<HashSet<(u64, u64)>> {
        let sure = self.ready && !self.busy && !self.lost && !self.sample;
        sure.then(|| self.clips.iter().filter_map(|c| Some((c.size, *self.changed.get(&c.id)?))).collect())
    }

    /// False while the folder is read for the first time.
    pub fn ready(&self) -> bool {
        self.ready
    }

    /// The folder cannot be reached (its disk is not plugged in): the list is empty, or the one read before.
    pub fn lost(&self) -> bool {
        self.lost
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Another number each time the list changes, is ready or lost, or another folder is chosen: what a page made from
    /// the clips is still right while it is the same.
    pub fn version(&self) -> u64 {
        self.version * 4 + self.ready as u64 * 2 + self.lost as u64
    }

    /// Something may have changed in the folder (the window comes back to the front): it is read again.
    pub fn look(&mut self) {
        if self.sample || self.folder.as_os_str().is_empty() {
            return;
        }
        if self.busy {
            self.again = true;
            return;
        }
        self.start(self.last.map_or(Duration::ZERO, |t| PACE.saturating_sub(t.elapsed())));
    }

    fn start(&mut self, wait: Duration) {
        let job = Job {
            folder: self.folder.clone(),
            data: self.data.clone(),
            guests: self.guests.clone(),
            known: self.known.clone(),
            first: !self.ready,
            run: self.run,
            edits: self.edits,
            alive: self.alive.clone(),
            read: self.read,
            tell: self.tell.clone(),
        };
        self.busy = std::thread::Builder::new()
            .name("library".into())
            .spawn(move || {
                std::thread::sleep(wait);
                job.run();
            })
            .is_ok();
    }

    /// The newest first.
    pub fn clips(&self) -> &[Clip] {
        &self.clips
    }

    /// The games that have clips, those of the newest clips first, and how many each has.
    pub fn games(&self) -> Vec<(String, usize)> {
        self.games.clone()
    }

    pub fn get(&self, id: u64) -> Option<&Clip> {
        self.clips.iter().find(|c| c.id == id)
    }

    /// The file of a clip can be found now. (On a disk that does not answer nobody waits for it.)
    pub fn there(&self, c: &Clip) -> bool {
        self.sample || !self.cut_off(&c.path) && c.path.is_file()
    }

    /// It is on the disk that does not answer: asking for it could stop the window for half a minute.
    fn cut_off(&self, p: &Path) -> bool {
        self.lost && inside(p, &self.folder).is_some()
    }

    /// The bytes they all take.
    pub fn total(&self) -> u64 {
        self.total
    }

    /// A clip was just written there: its number. None: there is no such file.
    pub fn add(&mut self, path: &Path) -> Option<u64> {
        let m = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
        // (written as the worker would find it)
        let inside = inside(path, &self.folder);
        let path = inside.as_ref().map_or_else(|| path.to_path_buf(), |p| self.folder.join(p));
        let mut r = Row { game: game_of(&path, &self.folder), size: m.len(), changed: m.last_write_time(), seen: None, path };
        if !far(m.file_attributes()) {
            r.open(self.read);
        }
        let k = key(&r.path);
        let mut c = r.clip();
        match self.clips.iter().position(|o| key(&o.path) == k) {
            Some(i) => {
                (c.id, c.star) = (self.clips[i].id, self.clips[i].star);
                self.clips.remove(i);
            }
            None => c.id = NEXT.fetch_add(1, Relaxed),
        }
        let id = c.id;
        self.changed.insert(id, r.changed);
        // (or too deep in the folder to be found with the others, as in `open_with`)
        if inside.is_none_or(|i| i.components().count() > 2) && !self.guests.contains(&r.path) {
            // (they are all in the usual folder, that was just written in: asking for them is not long)
            self.guests.retain(|g| g.is_file());
            self.guests.push(r.path.clone());
            self.keep_guests();
        }
        let known = Arc::make_mut(&mut self.known);
        known.rows.insert(k, r);
        known.dirty = true;
        self.clips.insert(self.clips.partition_point(|o| order(o, &c) == Ordering::Less), c);
        self.edits += 1;
        self.counted();
        Some(id)
    }

    fn keep_guests(&self) {
        if let Ok(b) = serde_json::to_vec(&Guests { v: 1, files: self.guests.clone() }) {
            write_later(&self.data.join(GUESTS), b);
        }
    }

    pub fn star(&mut self, id: u64, on: bool) {
        let Some(c) = self.clips.iter_mut().find(|c| c.id == id && c.star != on) else { return };
        c.star = on;
        let mark = Mark::of(&c.path, c.size, self.changed.get(&id).copied().unwrap_or(0));
        if !self.sample {
            self.stars.set(&self.folder, &c.path, &mark, on);
            self.stars.save();
        }
        self.version = VERSION.fetch_add(1, Relaxed);
    }

    /// Gives its file another name, in the same folder.
    pub fn rename(&mut self, id: u64, title: &str) -> Result<(), Refused> {
        let i = self.clips.iter().position(|c| c.id == id).ok_or(Refused::Gone)?;
        let (from, sample) = (self.clips[i].path.clone(), self.sample);
        if self.cut_off(&from) {
            return Err(Refused::Gone);
        }
        let dir = from.parent().ok_or(Refused::Busy)?;
        // (many programs still stop at 260 letters for the whole path)
        let room = 254usize.saturating_sub(dir.as_os_str().len() + ".mp4".len()).clamp(40, 200);
        let name = files::clean(title, room);
        if name.is_empty() {
            return Err(Refused::Empty);
        }
        // what is shown was left as it is: a clip without a name of its own keeps its date
        if name == self.clips[i].title || from.file_stem().is_some_and(|s| s == name.as_str()) {
            return Ok(());
        }
        let mut file = OsString::from(&name);
        if let Some(e) = from.extension() {
            file.push(".");
            file.push(e);
        }
        let to = dir.join(file);
        if sample {
            if self.clips.iter().any(|c| c.id != id && key(&c.path) == key(&to)) {
                return Err(Refused::Taken);
            }
        } else {
            if let Err(e) = give_name(&from, &to) {
                if !from.exists() {
                    self.look();
                    return Err(Refused::Gone);
                }
                let taken = [ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS].iter().any(|t| e.code() == t.to_hresult());
                return Err(if taken { Refused::Taken } else { Refused::Busy });
            }
            if self.stars.moved(&self.folder, &from, &to) {
                self.stars.save();
            }
            if let Some(g) = self.guests.iter_mut().find(|g| **g == from) {
                *g = to.clone();
                self.keep_guests();
            }
        }
        let mut c = self.clips.remove(i);
        let when;
        (c.title, c.named, when) = called(&name, &c.game);
        c.when = when.unwrap_or(c.when);
        c.path = to;
        self.clips.insert(self.clips.partition_point(|o| order(o, &c) == Ordering::Less), c);
        self.edits += 1;
        self.counted();
        Ok(())
    }

    /// Sends clips to the Recycle Bin; those that stayed (no bin on that disk, or the file is open).
    pub fn bin(&mut self, ids: &[u64]) -> Vec<u64> {
        let picked: Vec<(u64, PathBuf)> = self.clips.iter().filter(|c| ids.contains(&c.id)).map(|c| (c.id, c.path.clone())).collect();
        let mut stayed: Vec<u64> = vec![];
        if !self.sample {
            // (a file that is not found because its disk is unplugged is not gone)
            let sure = |p: &Path| !self.cut_off(p) && p.try_exists().is_ok_and(|there| there || disk(p));
            let (go, away): (Vec<_>, Vec<_>) = picked.iter().partition(|(_, p)| sure(p));
            stayed.extend(away.iter().map(|p| p.0));
            let paths: Vec<PathBuf> = go.iter().map(|p| p.1.clone()).collect();
            let left = to_bin(&paths);
            stayed.extend(go.iter().filter(|p| left.contains(&p.1)).map(|p| p.0));
        }
        let gone: HashSet<u64> = picked.iter().map(|p| p.0).filter(|id| !stayed.contains(id)).collect();
        if !gone.is_empty() {
            self.clips.retain(|c| !gone.contains(&c.id));
            self.changed.retain(|id, _| !gone.contains(id));
            self.edits += 1;
            self.counted();
        }
        stayed
    }

    /// The file `new`, just written beside a clip, takes its place; the clip goes to the Recycle Bin. Its number, its name
    /// and its star stay. `Err`: the clip is gone, or does not leave its place; `new` is then one more clip (its number).
    pub fn replace(&mut self, id: u64, new: &Path) -> Result<u64, Option<u64>> {
        let Some(c) = self.get(id).filter(|c| self.there(c)).cloned() else { return Err(self.add(new)) };
        let away = || to_bin(std::slice::from_ref(&c.path)).is_empty();
        // (what makes its small pictures may still read it: a moment later it no longer does)
        if !away() {
            std::thread::sleep(Duration::from_millis(300));
            if !away() {
                return Err(self.add(new));
            }
        }
        // (another program may hold the new file for a moment, and take the free name: the clip then has the name of `new`)
        let mut tries = 0;
        while give_name(new, &c.path).is_err() && !c.path.exists() && tries < 10 {
            tries += 1;
            std::thread::sleep(Duration::from_millis(100));
        }
        let path = if new.exists() { new.to_path_buf() } else { c.path.clone() };
        if let Some(o) = self.clips.iter_mut().find(|o| o.id == id) {
            o.path = path.clone();
        }
        let old = Mark::of(&c.path, c.size, self.changed.get(&id).copied().unwrap_or(0));
        let Some(now) = self.add(&path) else {
            self.look();
            return Err(None);
        };
        if c.star
            && let Some(n) = self.get(now)
        {
            let mark = Mark::of(&n.path, n.size, self.changed.get(&now).copied().unwrap_or(0));
            self.stars.set(&self.folder, &c.path, &old, false);
            self.stars.set(&self.folder, &path, &mark, true);
            self.stars.save();
        }
        Ok(now)
    }
}

/// Never over another file (`std::fs::rename` would).
fn give_name(from: &Path, to: &Path) -> windows::core::Result<()> {
    unsafe { MoveFileExW(&HSTRING::from(long(from).as_os_str()), &HSTRING::from(long(to).as_os_str()), MOVE_FILE_FLAGS(0)) }
}

/// [`files::to_bin`] on a thread of its own: Windows handles messages while it moves a file, and the key that saves a clip
/// could be read there, in the middle of an event, and be lost.
fn to_bin(paths: &[PathBuf]) -> Vec<PathBuf> {
    std::thread::scope(|s| {
        s.spawn(|| unsafe {
            let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            let left = files::to_bin(paths);
            if com {
                CoUninitialize();
            }
            left
        })
        .join()
    })
    .unwrap_or_else(|_| paths.to_vec())
}

/// The newest first; made in the same second: by name.
fn order(a: &Clip, b: &Clip) -> Ordering {
    let t = |w: &When| (w.y, w.mo, w.d, w.h, w.mi, w.s);
    t(&b.when).cmp(&t(&a.when)).then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())).then_with(|| a.path.as_os_str().cmp(b.path.as_os_str()))
}

/// The same clip in every way. (Letters are compared: two `Path` are taken apart for it, which costs ten times more on a
/// large library.)
fn alike(a: &Clip, b: &Clip) -> bool {
    let rest = |c: &Clip| (c.id, c.size, c.star, c.named, c.when, c.w, c.h);
    rest(a) == rest(b) && a.secs == b.secs && a.title == b.title && a.game == b.game && a.path.as_os_str() == b.path.as_os_str()
}

/// A path as Windows compares them (near enough: accents keep their case).
fn key(p: &Path) -> OsString {
    p.as_os_str().to_ascii_lowercase()
}

/// The path inside the folder; None: it is elsewhere.
fn inside(path: &Path, folder: &Path) -> Option<PathBuf> {
    let (p, f) = (PathBuf::from(key(path)), PathBuf::from(key(folder)));
    p.strip_prefix(&f).ok()?;
    Some(path.components().skip(f.components().count()).collect())
}

/// The disk of this path (or its place on the network) is there, whether the path is or not.
fn disk(p: &Path) -> bool {
    p.ancestors().last().is_none_or(|root| root.as_os_str().is_empty() || root.is_dir())
}

fn game_of(path: &Path, folder: &Path) -> String {
    let dir = path.parent().unwrap_or(folder);
    if key(dir) == key(folder) { String::new() } else { dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() }
}

/// Paths over 260 letters are only taken when written this way.
fn long(p: &Path) -> PathBuf {
    let s = p.as_os_str().to_string_lossy();
    match () {
        _ if s.len() < 240 || s.starts_with(r"\\?\") => p.into(),
        _ if s.starts_with(r"\\") => PathBuf::from(format!(r"\\?\UNC\{}", &s[2..])),
        _ => PathBuf::from(format!(r"\\?\{s}")),
    }
}

/// What a file's name says: the title, whether the person gave it, and the date.
fn called(stem: &str, game: &str) -> (String, bool, Option<When>) {
    let Some((before, when)) = files::date_of(stem) else { return (stem.into(), true, None) };
    // (words before the date that are not the game's name: a clip put in another folder, or a name that ends by a date)
    let own = !before.is_empty() && before.to_lowercase() != game.to_lowercase();
    match () {
        _ if own => (before.into(), !game.is_empty(), Some(when)),
        _ if !game.is_empty() => (game.into(), false, Some(when)),
        _ => (stem.into(), false, Some(when)),
    }
}

/// The content of this file is not on this PC (OneDrive and others): opening it would download it.
fn far(attributes: u32) -> bool {
    attributes & (FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0 | FILE_ATTRIBUTE_RECALL_ON_OPEN.0 | FILE_ATTRIBUTE_OFFLINE.0) != 0
}

/// From Windows' time (tenths of a microsecond since 1601, universal) to the date shown on this PC.
fn local(t: u64) -> When {
    let ft = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
    let (mut utc, mut here) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc).is_err() || SystemTimeToTzSpecificLocalTime(None, &utc, &mut here).is_err() {
            return When { y: 1601, mo: 1, d: 1, ..Default::default() };
        }
    }
    When { y: here.wYear as i64, mo: here.wMonth as u32, d: here.wDay as u32, h: here.wHour as u32, mi: here.wMinute as u32, s: here.wSecond as u32 }
}

/// Seconds from 1601 (Windows) to 1904 (MP4), and to 1970.
const TO_1904: u64 = 9_561_628_800;
const TO_1970: u64 = 11_644_473_600;

/// The date written in a file, as Windows' time. None: not said, or impossible (some programs write anything there).
fn inner(when: u32) -> Option<u64> {
    let t = TO_1904 + when as u64;
    let now = TO_1970 + SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    const Y2000: u64 = TO_1970 + 946_684_800;
    (when != 0 && t > Y2000 && t < now + 2 * 24 * 3600).then_some(t * 10_000_000)
}

// ---- which file is which ----

/// A file: its place, and what stays the same when it is moved or renamed (its size, when it was changed).
struct Mark {
    key: OsString,
    same: (u64, u64),
}

impl Mark {
    fn of(path: &Path, size: u64, changed: u64) -> Mark {
        Mark { key: key(path), same: (size, changed) }
    }

    fn name(&self) -> Option<&std::ffi::OsStr> {
        Path::new(&self.key).file_name()
    }
}

/// Where each old file is among the new ones: the same file at the same place, else the same file elsewhere (moved or
/// renamed), else what is at its place now, when `stays` accepts it (the file was changed).
fn pair(old: &[Mark], new: &[Mark], stays: impl Fn(usize, usize) -> bool) -> Vec<Option<usize>> {
    let at: HashMap<&OsString, usize> = new.iter().enumerate().map(|(i, m)| (&m.key, i)).collect();
    let mut free = vec![true; new.len()];
    let mut out: Vec<Option<usize>> = old.iter().map(|o| at.get(&o.key).copied().filter(|i| new[*i].same == o.same)).collect();
    for i in out.iter().flatten() {
        free[*i] = false;
    }
    if out.iter().all(Option::is_some) {
        return out;
    }
    let mut same: HashMap<(u64, u64), Vec<usize>> = HashMap::new();
    for (i, m) in new.iter().enumerate().filter(|(i, _)| free[*i]) {
        same.entry(m.same).or_default().push(i);
    }
    for (o, place) in old.iter().zip(&mut out).filter(|(_, p)| p.is_none()) {
        let all = || same.get(&o.same).into_iter().flatten().copied().filter(|i| free[*i]);
        *place = all().find(|i| new[*i].name() == o.name()).or_else(|| all().next());
        if let Some(i) = *place {
            free[i] = false;
        }
    }
    for (n, (o, place)) in old.iter().zip(&mut out).enumerate().filter(|(_, (_, p))| p.is_none()) {
        *place = at.get(&o.key).copied().filter(|i| free[*i] && stays(n, *i));
        if let Some(i) = *place {
            free[i] = false;
        }
    }
    out
}

// ---- the favourites ----

/// A favourite: where it was seen last, and what tells the file when it is somewhere else.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Star {
    /// Inside the folder of the clips.
    file: String,
    size: u64,
    changed: u64,
    /// It was not in the folder the last time: another folder was chosen, or the clip is in the Recycle Bin. It counts
    /// again when it comes back; another file that takes its name is not a favourite.
    away: bool,
}

#[derive(Default, Serialize, Deserialize)]
struct StarFile {
    v: u32,
    stars: Vec<Star>,
}

#[derive(Default)]
struct Stars {
    file: PathBuf,
    list: Vec<Star>,
    /// The file could be neither read nor moved aside: it is not written over.
    hold: bool,
}

impl Stars {
    fn load(data: &Path) -> Stars {
        let mut s = Stars { file: data.join("stars.json"), ..Default::default() };
        finish(&s.file);
        match files::read_patiently(&s.file) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            r => match r.ok().and_then(|b| serde_json::from_slice::<StarFile>(&b).ok()) {
                Some(f) => s.list = f.stars,
                None => s.hold = !files::set_aside(&s.file),
            },
        }
        s
    }

    fn save(&self) {
        if !self.hold
            && let Ok(b) = serde_json::to_vec(&StarFile { v: 1, stars: self.list.clone() })
        {
            write_later(&self.file, b);
        }
    }

    fn set(&mut self, folder: &Path, path: &Path, mark: &Mark, on: bool) {
        self.list.retain(|s| key(&folder.join(&s.file)) != mark.key && !(s.away && (s.size, s.changed) == mark.same));
        if on {
            self.list.push(Star { file: place(path, folder), size: mark.same.0, changed: mark.same.1, away: false });
        }
    }

    /// A clip has another name. True: that changes what is kept.
    fn moved(&mut self, folder: &Path, from: &Path, to: &Path) -> bool {
        let (from, new) = (key(from), key(to));
        let mut any = false;
        for s in &mut self.list {
            let at = key(&folder.join(&s.file));
            if at == from {
                s.file = place(to, folder);
                any = true;
            } else if at == new && !s.away {
                // (a favourite that had this name was deleted elsewhere: the clip that takes it is not one)
                s.away = true;
                any = true;
            }
        }
        any
    }

    /// Gives their stars to the clips of a list. True: what is kept has changed (`whole` only).
    fn meet(&mut self, folder: &Path, list: &mut [(Clip, u64)], marks: &[Mark], whole: bool) -> bool {
        let own: Vec<Mark> = self.list.iter().map(|s| Mark::of(&folder.join(&s.file), s.size, s.changed)).collect();
        // (a disk of another kind rounds the times: the same name and the same size are enough for what comes back)
        let at = pair(&own, marks, |s, i| !self.list[s].away || self.list[s].size == marks[i].same.0);
        let mut new = false;
        for (s, at) in self.list.iter_mut().zip(at) {
            let now = match at {
                Some(i) => {
                    let c = &mut list[i].0;
                    c.star = true;
                    let file = if key(&folder.join(&s.file)) == marks[i].key { s.file.clone() } else { place(&c.path, folder) };
                    Star { file, size: marks[i].same.0, changed: marks[i].same.1, away: false }
                }
                None => Star { away: true, ..s.clone() },
            };
            if whole && now != *s {
                *s = now;
                new = true;
            }
        }
        new
    }
}

/// The place of a file, as it is written down: inside the folder of the clips, or whole when it is elsewhere.
fn place(path: &Path, folder: &Path) -> String {
    inside(path, folder).unwrap_or_else(|| path.into()).to_string_lossy().into_owned()
}

// ---- small files written without making the window wait ----

#[derive(Default)]
struct Later {
    list: Vec<(PathBuf, Vec<u8>)>,
    now: Option<PathBuf>,
    going: bool,
}

static LATER: Mutex<Later> = Mutex::new(Later { list: vec![], now: None, going: false });
static WRITTEN: Condvar = Condvar::new();

fn later() -> MutexGuard<'static, Later> {
    LATER.lock().unwrap_or_else(|e| e.into_inner())
}

/// Writes a file on another thread. When many changes follow each other, only the last one is written.
fn write_later(file: &Path, bytes: Vec<u8>) {
    let mut l = later();
    match l.list.iter_mut().find(|f| f.0 == file) {
        Some(f) => f.1 = bytes,
        None => l.list.push((file.into(), bytes)),
    }
    if !l.going {
        l.going = true;
        if std::thread::Builder::new().spawn(write_all).is_err() {
            drop(l);
            write_all();
        }
    }
}

fn write_all() {
    loop {
        let mut l = later();
        l.now = None;
        l.going = !l.list.is_empty();
        WRITTEN.notify_all();
        if !l.going {
            return;
        }
        let (file, bytes) = l.list.remove(0);
        l.now = Some(file.clone());
        drop(l);
        // (an antivirus can hold a file for a moment)
        for wait in [0, 100, 400, 2000] {
            std::thread::sleep(Duration::from_millis(wait));
            if files::write_whole(&file, &bytes).is_ok() {
                break;
            }
        }
    }
}

/// Waits until this file is written.
fn finish(file: &Path) {
    let mut l = later();
    while l.list.iter().any(|f| f.0 == file) || l.now.as_deref() == Some(file) {
        l = WRITTEN.wait(l).unwrap_or_else(|e| e.into_inner());
    }
}

// ---- reading the folder ----

/// What the inside of a file says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Seen {
    secs: f64,
    w: u32,
    h: u32,
    when: u32,
}

/// A file of the folder.
#[derive(Clone, Debug, Default, PartialEq)]
struct Row {
    path: PathBuf,
    game: String,
    size: u64,
    changed: u64,
    /// None: it was never opened. (All zero: it was, and cannot be read.)
    seen: Option<Seen>,
}

impl Row {
    fn same(&self) -> (u64, u64) {
        (self.size, self.changed)
    }

    fn alike(&self, r: &Row) -> bool {
        self.same() == r.same() && self.seen == r.seen && self.path.as_os_str() == r.path.as_os_str()
    }

    fn open(&mut self, read: Read) {
        self.seen = match read(&self.path) {
            Some(f) => Some(Seen { secs: if f.secs.is_finite() { f.secs.max(0.0) } else { 0.0 }, w: f.w, h: f.h, when: f.when }),
            // damaged, or only held by another program for now? The first is remembered, the second tried again
            None => std::fs::File::open(&self.path).is_ok().then(Seen::default),
        };
    }

    fn clip(&self) -> Clip {
        let stem = self.path.file_stem().map(|s| s.to_string_lossy()).unwrap_or_default();
        let (title, named, when) = called(&stem, &self.game);
        let seen = self.seen.unwrap_or_default();
        Clip {
            id: 0,
            path: self.path.clone(),
            title,
            named,
            game: self.game.clone(),
            when: when.unwrap_or_else(|| local(inner(seen.when).unwrap_or(self.changed))),
            secs: seen.secs,
            size: self.size,
            w: seen.w,
            h: seen.h,
            star: false,
        }
    }
}

/// What is remembered of the files, by their path (see [`key`]).
#[derive(Clone, Debug, Default)]
struct Known {
    rows: HashMap<OsString, Row>,
    /// It is not in `library.json` as it is here.
    dirty: bool,
}

/// `library.json`. Each file: its place in the folder, its size, when it was changed, what is inside.
#[derive(Serialize, Deserialize)]
struct Cache {
    v: u32,
    /// The version of Plume Replay that wrote it: another one may read what this one could not.
    app: String,
    folder: String,
    files: Vec<(String, u64, u64, Option<Seen>)>,
}

impl Known {
    fn load(data: &Path, folder: &Path) -> Known {
        let read = files::read_patiently(&data.join("library.json")).ok().and_then(|b| serde_json::from_slice::<Cache>(&b).ok());
        let Some(c) = read.filter(|c| c.v == 1 && c.folder == folder.to_string_lossy()) else { return Known::default() };
        let old = c.app != env!("CARGO_PKG_VERSION");
        let row = |(file, size, changed, seen): (String, u64, u64, Option<Seen>)| {
            let path = folder.join(file);
            Row { game: game_of(&path, folder), size, changed, seen: seen.filter(|s| !old || s.secs > 0.0), path }
        };
        Known { rows: c.files.into_iter().map(row).map(|r| (key(&r.path), r)).collect(), dirty: false }
    }

    fn save(&self, data: &Path, folder: &Path) {
        let files = self.rows.values().filter_map(|r| Some((inside(&r.path, folder)?.to_string_lossy().into_owned(), r.size, r.changed, r.seen))).collect();
        let c = Cache { v: 1, app: env!("CARGO_PKG_VERSION").into(), folder: folder.to_string_lossy().into_owned(), files };
        if let Ok(b) = serde_json::to_vec(&c) {
            let _ = files::write_whole(&data.join("library.json"), &b);
        }
    }
}

/// One reading of the folder, on its own thread.
struct Job {
    folder: PathBuf,
    data: PathBuf,
    guests: Vec<PathBuf>,
    known: Arc<Known>,
    first: bool,
    run: u64,
    edits: u64,
    alive: Arc<AtomicBool>,
    read: Read,
    tell: Tell,
}

/// A long first reading shows what it has after this long, then less and less often.
const NEWS: Duration = Duration::from_millis(700);

/// `library.json` is written by one thread at a time.
static CACHE: Mutex<()> = Mutex::new(());

impl Job {
    fn say(&self, step: Step, rows: &[Row], known: Option<Arc<Known>>) {
        (self.tell)(Found { run: self.run, edits: self.edits, step, clips: rows.iter().map(|r| (r.clip(), r.changed)).collect(), known });
    }

    fn run(mut self) {
        // (a game may be starting)
        crate::sys::gently();
        if self.first && self.known.rows.is_empty() {
            self.known = Arc::new(Known::load(&self.data, &self.folder));
            if !self.known.rows.is_empty() {
                let rows: Vec<Row> = self.known.rows.values().cloned().collect();
                self.say(Step::Cached, &rows, Some(self.known.clone()));
            }
        }
        let mut guests = guests(&self.guests, &self.folder);
        let Ok(mut list) = list(&self.folder, &self.known) else {
            // (those saved elsewhere are there all the same)
            let known = (!guests.is_empty()).then(|| self.known.clone());
            let Some(rows) = self.fill(guests, false) else { return };
            let known = known.map(|mut k| {
                Arc::make_mut(&mut k).rows.extend(rows.iter().map(|r| (key(&r.path), r.clone())));
                k
            });
            return self.say(Step::Lost, &rows, known);
        };
        list.append(&mut guests);
        let Some(rows) = self.fill(list, true) else { return };
        let same = rows.len() == self.known.rows.len() && rows.iter().all(|r| self.known.rows.get(&key(&r.path)).is_some_and(|k| k.alike(r)));
        if same && !self.known.dirty {
            // (the first time, the favourites have to meet the clips that are really there)
            return if self.first { self.say(Step::Whole, &rows, None) } else { self.say(Step::Same, &[], None) };
        }
        let known = Known { rows: rows.iter().map(|r| (key(&r.path), r.clone())).collect(), dirty: false };
        {
            let _one = CACHE.lock().unwrap_or_else(|e| e.into_inner());
            if self.alive.load(Relaxed) {
                known.save(&self.data, &self.folder);
            }
        }
        self.say(Step::Whole, &rows, Some(Arc::new(known)));
    }

    /// Opens the files that are new or changed, the newest first. `all`: they are all the clips there are, and what is known of
    /// them is shown when it takes long. None: the library was closed meanwhile.
    fn fill(&self, list: Vec<(Row, bool)>, all: bool) -> Option<Vec<Row>> {
        let mut moved: Option<HashMap<(u64, u64), Option<Seen>>> = None;
        let (mut rows, mut todo) = (Vec::with_capacity(list.len()), vec![]);
        for (mut r, open) in list {
            r.seen = match self.known.rows.get(&key(&r.path)).filter(|k| k.same() == r.same()) {
                Some(k) => k.seen,
                // (the same file under another name)
                None => moved.get_or_insert_with(|| self.known.rows.values().map(|k| (k.same(), k.seen)).collect()).get(&r.same()).copied().flatten(),
            };
            if r.seen.is_none() && open {
                todo.push(rows.len());
            }
            rows.push(r);
        }
        todo.sort_by_key(|i| std::cmp::Reverse(rows[*i].changed));
        let (mut news, mut wait) = (Instant::now(), NEWS);
        for i in todo {
            if !self.alive.load(Relaxed) {
                return None;
            }
            if all && news.elapsed() > wait {
                self.say(Step::Part, &rows, None);
                (news, wait) = (Instant::now(), (wait * 2).min(8 * NEWS));
            }
            rows[i].open(self.read);
        }
        Some(rows)
    }
}

/// Those saved out of the folder, as they were last written down.
fn read_guests(data: &Path) -> Vec<PathBuf> {
    let file = data.join(GUESTS);
    finish(&file);
    let read = files::read_patiently(&file).ok().and_then(|b| serde_json::from_slice::<Guests>(&b).ok());
    read.map(|g| g.files).unwrap_or_default()
}

/// A clip was written out of the folder while the app ends: the next start lists it.
pub fn one_more(data: &Path, clip: PathBuf) {
    // (one at a time: the clips tried once more and the last one of the key are written by two threads)
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = read_guests(data);
    if all.contains(&clip) {
        return;
    }
    all.push(clip);
    if let Ok(b) = serde_json::to_vec(&Guests { v: 1, files: all }) {
        let _ = files::write_whole(&data.join(GUESTS), &b);
    }
}

/// The clips that are not in the folder and are still where they were, and whether each may be opened.
fn guests(all: &[PathBuf], folder: &Path) -> Vec<(Row, bool)> {
    let row = |g: &PathBuf| {
        let m = std::fs::metadata(g).ok().filter(|m| m.is_file())?;
        Some((Row { path: g.clone(), game: game_of(g, folder), size: m.len(), changed: m.last_write_time(), seen: None }, !far(m.file_attributes())))
    };
    all.iter().filter_map(row).collect()
}

/// The files of the folder and of the folders in it, and whether each may be opened. Err: it cannot be reached.
fn list(folder: &Path, known: &Known) -> io::Result<Vec<(Row, bool)>> {
    let (mut out, mut games) = (vec![], vec![]);
    match level(folder, "", Some(&mut games), &mut out) {
        // not made yet; but when even its disk is not there, it is lost
        Err(e) if e.kind() == io::ErrorKind::NotFound && disk(folder) => {}
        r => r?,
    }
    for (dir, game) in games {
        let n = out.len();
        if level(&dir, &game, None, &mut out).is_err_and(|e| e.kind() != io::ErrorKind::NotFound) {
            // (it does not answer for now: what was there still is)
            out.truncate(n);
            out.extend(known.rows.values().filter(|r| r.path.parent() == Some(&dir)).map(|r| (r.clone(), false)));
        }
    }
    Ok(out)
}

/// A clip still not whole after that long will never be.
const UNDONE_FOR: Duration = Duration::from_secs(3600);

/// The clips of one folder; the folders in it go in `games`. Nothing is opened: Windows gives all this with the names.
fn level(dir: &Path, game: &str, mut games: Option<&mut Vec<(PathBuf, String)>>, out: &mut Vec<(Row, bool)>) -> io::Result<()> {
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        let Ok(mut m) = e.metadata() else { continue };
        if m.file_attributes() & FILE_ATTRIBUTE_HIDDEN.0 != 0 {
            continue;
        }
        if m.file_attributes() & FILE_ATTRIBUTE_DIRECTORY.0 != 0 {
            // (the tests' Recycle Bin)
            if cfg!(any(test, feature = "test-hook")) && e.file_name() == "bin" {
                continue;
            }
            if let Some(g) = &mut games {
                g.push((e.path(), e.file_name().to_string_lossy().into_owned()));
            }
            continue;
        }
        let path = e.path();
        if !path.extension().is_some_and(|x| x.eq_ignore_ascii_case("mp4")) {
            // (a clip that was being written when the PC stopped)
            if e.file_name().to_string_lossy().ends_with(files::UNDONE) && m.modified().is_ok_and(|t| t.elapsed().is_ok_and(|d| d > UNDONE_FOR)) {
                let _ = std::fs::remove_file(&path);
            }
            continue;
        }
        if m.is_symlink() {
            match std::fs::metadata(&path) {
                Ok(real) if real.is_file() => m = real,
                _ => continue,
            }
        }
        out.push((Row { path, game: game.into(), size: m.len(), changed: m.last_write_time(), seen: None }, !far(m.file_attributes())));
    }
    Ok(())
}

/// Clips that do not exist, to draw the library with: the first 14 are always the same.
#[cfg(feature = "test-hook")]
fn sample(folder: &Path, n: u64) -> Vec<Clip> {
    use windows::Win32::System::Time::SystemTimeToFileTime;
    // (games and scenes made up together: see scenes.rs)
    let games = ["Island Days", "Comet Cup", "Neon Drive", "Castle Watch", "Deep Signal II", "Old Town"];
    let first = [0, 1, 2, 4, 3, 1, 5, 2, 2, 0, 4, 1, 3, 5];
    let more = ["Harbour Lights", "Moon Garden", "The Long Road to the Winter Mountains - Complete Edition", "Paper Rally"];
    let titles = [(1, "Goal in the last second"), (2, "Between the two buses"), (4, "The dragon left"), (9, "Found the lighthouse")];
    let today = files::When::now();
    (0..n)
        .map(|i| {
            let game = match first.get(i as usize) {
                Some(g) => games[*g],
                None if i % 3 > 0 => games[i as usize % 4],
                None => more[i as usize / 3 % more.len()],
            };
            let mut t = SYSTEMTIME { wYear: today.y as u16, wMonth: today.mo as u16, wDay: today.d as u16, ..Default::default() };
            // (four clips a day, today and before)
            let mut f = FILETIME::default();
            let _ = unsafe { SystemTimeToFileTime(&t, &mut f) };
            let days = ((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64).saturating_sub(i / 4 * 864_000_000_000);
            let _ = unsafe { FileTimeToSystemTime(&FILETIME { dwLowDateTime: days as u32, dwHighDateTime: (days >> 32) as u32 }, &mut t) };
            let when = When { y: t.wYear as i64, mo: t.wMonth as u32, d: t.wDay as u32, h: 22 - i as u32 % 4, mi: (54 - i * 17 % 50) as u32, s: 5 };
            let title = titles.iter().find(|t| t.0 == i).map(|t| t.1);
            Clip {
                id: i + 1,
                path: folder.join(game).join(format!(
                    "{}{}.mp4",
                    files::name_for(game, when),
                    if i < 14 { String::new() } else { format!(" ({})", i % 4 + 2) }
                )),
                title: title.unwrap_or(game).into(),
                named: title.is_some(),
                game: game.into(),
                when,
                secs: 30.0 + 7.3 * (i % 40) as f64,
                size: 75_000_000 + i % 40 * 9_000_000,
                w: 1920,
                h: 1080,
                star: i % 5 == 1,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, sync::mpsc};

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plume-replay-test-library-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("clips")).unwrap();
        d
    }

    static OPENED: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);

    /// The tests' clips hold their length and their date in words.
    fn read(p: &Path) -> Option<Facts> {
        OPENED.lock().unwrap().push(p.into());
        let mut start = [0; 8];
        if io::Read::read_exact(&mut fs::File::open(p).ok()?, &mut start).is_ok() && start[4..] == *b"ftyp" {
            return mp4read::facts(p);
        }
        let text = fs::read_to_string(p).ok()?;
        let mut n = text.split(' ').map(|n| n.trim().parse::<u32>().ok());
        Some(Facts { secs: n.next()?? as f64, when: n.next().flatten().unwrap_or(0), w: 1920, h: 1080, ..Default::default() })
    }

    /// How many files of this folder were opened since the last time.
    fn opened(dir: &Path) -> usize {
        let mut all = OPENED.lock().unwrap();
        let n = all.len();
        all.retain(|p| !p.starts_with(dir));
        n - all.len()
    }

    /// A library, and what its worker says.
    struct Lib {
        l: Library,
        rx: mpsc::Receiver<Found>,
        steps: Vec<Step>,
    }

    fn open(d: &Path) -> Lib {
        open_at(&d.join("clips"), &d.join("data"))
    }

    fn open_at(folder: &Path, data: &Path) -> Lib {
        opening(folder, data, read).settled()
    }

    fn opening(folder: &Path, data: &Path, read: Read) -> Lib {
        let (tx, rx) = mpsc::channel();
        let l = Library::open_with(folder, data, read, Arc::new(move |f| drop(tx.send(f))));
        Lib { l, rx, steps: vec![] }
    }

    impl Lib {
        /// Until the worker has nothing more to say.
        fn settled(mut self) -> Lib {
            self.wait();
            self
        }

        fn wait(&mut self) {
            self.steps.clear();
            while self.l.busy {
                let f = self.rx.recv_timeout(Duration::from_secs(20)).expect("the worker answers");
                self.steps.push(f.step);
                self.l.heard(f);
            }
        }

        fn look(&mut self) {
            self.l.last = None;
            self.l.look();
            self.wait();
        }

        fn titles(&self) -> Vec<&str> {
            self.l.clips().iter().map(|c| c.title.as_str()).collect()
        }

        fn id(&self, title: &str) -> u64 {
            self.l.clips().iter().find(|c| c.title == title).unwrap_or_else(|| panic!("no {title} in {:?}", self.titles())).id
        }
    }

    fn put(d: &Path, file: &str, text: &str) -> PathBuf {
        let p = d.join("clips").join(file);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, text).unwrap();
        p
    }

    #[test]
    fn titles_and_dates_from_names() {
        let t = When { y: 2026, mo: 12, d: 24, h: 21, mi: 14, s: 5 };
        for (stem, game, title, named, when) in [
            ("Valorant 2026-12-24 21.14.05", "Valorant", "Valorant", false, Some(t)),
            ("Valorant 2026-12-24 21.14.05 (2)", "Valorant", "Valorant", false, Some(t)),
            ("Ace on Ascent", "Valorant", "Ace on Ascent", true, None),
            ("Valorant 2026-12-24 21.14.05", "", "Valorant", false, Some(t)),
            ("2026-12-24 21.14.05", "Valorant", "Valorant", false, Some(t)),
            ("2026-12-24 21.14.05", "", "2026-12-24 21.14.05", false, Some(t)),
            // put in a folder of the person's own
            ("Valorant 2026-12-24 21.14.05", "The best", "Valorant", true, Some(t)),
        ] {
            assert_eq!(called(stem, game), (title.to_string(), named, when), "{stem} in {game}");
        }
    }

    #[test]
    fn dates_of_files() {
        // 2026-07-01 12:00:00 and 2026-01-01 12:00:00, universal time: summer and winter are each told with their own hour
        let hours = |secs: u64| {
            let w = local((TO_1970 + secs) * 10_000_000);
            assert_eq!((w.y, w.mi, w.s), (2026, w.mi, 0));
            w.h
        };
        let (summer, winter) = (hours(1_782_907_200), hours(1_767_268_800));
        assert!(summer.abs_diff(winter) <= 1);
        let now = files::When::now();
        let mp4 = crate::engine::mp4::now();
        let w = local(inner(mp4).unwrap());
        assert_eq!((w.y, w.mo, w.d, w.h), (now.y, now.mo, now.d, now.h));
        assert_eq!([0, 1000, u32::MAX, mp4 + 10 * 24 * 3600].map(inner), [None; 4], "dates that cannot be");
    }

    #[test]
    fn the_folder_is_the_truth() {
        let d = temp("truth");
        put(&d, "Valorant/Valorant 2026-12-20 21.14.05.mp4", "60");
        // (each has another size: files written in the same instant are told apart by it)
        put(&d, "Valorant/Valorant 2026-12-20 21.14.05 (2).MP4", "30 ");
        put(&d, "Rocket League/Été à deux.mp4", &format!("15 {}", crate::engine::mp4::now()));
        put(&d, "Loose 2026-12-19 08.00.00.mp4", "5");
        put(&d, "Valorant/damaged 2026-12-18 08.00.00.mp4", "not a clip");
        for other in ["a.mov", "a.mkv", "Valorant/x.mp4.tmp", "Valorant/notes.txt", "Valorant/deeper/too deep.mp4", "Empty/x.txt"] {
            put(&d, other, "9");
        }
        let hidden = put(&d, "hidden.mp4", "9");
        unsafe { windows::Win32::Storage::FileSystem::SetFileAttributesW(&HSTRING::from(hidden.as_path()), FILE_ATTRIBUTE_HIDDEN) }.unwrap();
        let far = put(&d, "Valorant/far 2026-12-17 08.00.00.mp4", "50  ");
        unsafe { windows::Win32::Storage::FileSystem::SetFileAttributesW(&HSTRING::from(far.as_path()), FILE_ATTRIBUTE_OFFLINE) }.unwrap();
        let undone = [1, 2].map(|n| put(&d, &format!("Valorant/{n}.mp4{}", files::UNDONE), "9"));
        fs::File::options().write(true).open(&undone[0]).unwrap().set_modified(SystemTime::now() - 2 * UNDONE_FOR).unwrap();
        let mut b = open(&d);
        assert_eq!(undone.map(|p| p.exists()), [false, true], "left behind long ago, being written");
        assert_eq!(b.titles(), ["Été à deux", "Valorant", "Valorant", "Loose", "damaged", "far"]);
        let secs: Vec<f64> = b.l.clips().iter().map(|c| c.secs).collect();
        assert_eq!((secs[0], secs[1] + secs[2], secs[3], secs[4], secs[5]), (15.0, 90.0, 5.0, 0.0, 0.0));
        assert_eq!(opened(&d), 5, "what is only in the cloud is not opened");
        assert_eq!(b.l.games(), [("Rocket League".to_string(), 1), ("Valorant".to_string(), 4)]);
        assert!(b.l.ready() && !b.l.lost() && b.l.total() > 0);
        assert!(b.l.marks().is_some_and(|m| m.len() == 6 && m.contains(&(b.l.clips()[0].size, b.l.changed[&b.l.clips()[0].id]))));
        // nothing changed: nothing is opened, the list is not touched
        let v = b.l.version();
        b.look();
        assert_eq!((b.steps.as_slice(), opened(&d), b.l.version()), (&[Step::Same][..], 0, v));
        // deleted elsewhere
        fs::remove_dir_all(d.join("clips").join("Rocket League")).unwrap();
        b.look();
        assert!(b.l.clips().len() == 5 && b.l.version() != v);
        drop(b);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn what_was_read_is_remembered() {
        let d = temp("cache");
        for i in 0..5 {
            put(&d, &format!("Game/Game 2026-12-0{} 10.00.00.mp4", i + 1), "60");
        }
        let bad = put(&d, "Game/bad 2026-12-01 09.00.00.mp4", "?");
        drop(open(&d));
        assert_eq!(opened(&d), 6);
        let b = open(&d);
        assert_eq!((b.steps.as_slice(), opened(&d)), (&[Step::Cached, Step::Whole][..], 0), "the next start opens nothing");
        assert_eq!(b.l.clips().iter().map(|c| c.secs).sum::<f64>(), 300.0);
        drop(b);
        // another file takes the name of one, another is renamed: only the first is read
        let other = put(&d, "Game/Game 2026-12-03 10.00.00.mp4", "45 ");
        fs::File::options().write(true).open(&other).unwrap().set_modified(SystemTime::now() + Duration::from_secs(5)).unwrap();
        fs::rename(d.join("clips/Game/Game 2026-12-01 10.00.00.mp4"), d.join("clips/Game/First.mp4")).unwrap();
        let b = open(&d);
        assert_eq!(b.l.clips().iter().map(|c| c.secs).sum::<f64>(), 285.0);
        assert_eq!(opened(&d), 1);
        drop(b);
        // a newer Plume Replay tries again what an older one could not read
        let cache = d.join("data/library.json");
        let text = fs::read_to_string(&cache).unwrap();
        fs::write(&cache, text.replace(env!("CARGO_PKG_VERSION"), "0.0.1")).unwrap();
        drop(open(&d));
        assert_eq!(opened(&d), 1, "{}", bad.display());
        // damaged or deleted, it is made again
        for text in ["{\"v\":1,", ""] {
            fs::write(&cache, text).unwrap();
            assert_eq!((open(&d).l.clips().len(), opened(&d)), (6, 6));
        }
        fs::remove_file(&cache).unwrap();
        assert_eq!((open(&d).l.clips().len(), opened(&d)), (6, 6));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_clip_moved_elsewhere_keeps_its_number_and_its_star() {
        let d = temp("moved");
        let a = put(&d, "Game/Game 2026-12-01 10.00.00.mp4", "10");
        let b = put(&d, "Game/Game 2026-12-02 10.00.00.mp4", "200");
        put(&d, "Game/Game 2026-12-03 10.00.00.mp4", "3000");
        let mut l = open(&d);
        let [c3, c2, c1] = [0, 1, 2].map(|i| l.l.clips()[i].id);
        l.l.star(c1, true);
        l.l.star(c2, true);
        // renamed, and another file takes its old name; moved to another game
        fs::rename(&a, a.with_file_name("My ace.mp4")).unwrap();
        put(&d, "Game/Game 2026-12-01 10.00.00.mp4", "40000");
        fs::create_dir_all(d.join("clips/Best")).unwrap();
        fs::rename(&b, d.join("clips/Best/Game 2026-12-02 10.00.00.mp4")).unwrap();
        l.look();
        let c = l.l.get(c1).unwrap();
        assert_eq!((c.title.as_str(), c.star, c.secs), ("My ace", true, 10.0));
        assert_eq!((l.l.get(c2).unwrap().game.as_str(), l.l.get(c2).unwrap().star), ("Best", true));
        assert!(!l.l.get(c3).unwrap().star);
        let new = l.l.clips().iter().find(|c| c.secs == 40000.0).unwrap();
        assert!(!new.star && ![c1, c2, c3].contains(&new.id), "the file that took the name is another clip");
        // the same while the app was closed
        drop(l);
        fs::rename(d.join("clips/Game/My ace.mp4"), d.join("clips/Best/Really mine.mp4")).unwrap();
        let mut l = open(&d);
        assert_eq!(l.l.clips().iter().filter(|c| c.star).count(), 2);
        let id = l.id("Really mine");
        assert!(l.l.get(id).unwrap().star);
        // in the bin and back; meanwhile another file with its name is nobody's favourite
        let p = l.l.get(id).unwrap().path.clone();
        fs::rename(&p, d.join("kept")).unwrap();
        l.look();
        fs::write(&p, "another file").unwrap();
        l.look();
        assert!(!l.l.get(l.id("Really mine")).unwrap().star);
        fs::remove_file(&p).unwrap();
        fs::rename(d.join("kept"), &p).unwrap();
        l.look();
        assert!(l.l.get(l.id("Really mine")).unwrap().star);
        // no longer a favourite: it stays so
        l.l.star(l.id("Really mine"), false);
        drop(l);
        assert_eq!(open(&d).l.clips().iter().filter(|c| c.star).count(), 1);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn a_disk_that_is_not_there() {
        let d = temp("lost");
        let Some(root) = ('G'..='Z').rev().map(|c| PathBuf::from(format!("{c}:\\"))).find(|p| !p.exists()) else { return };
        let (gone, data) = (root.join("Clips"), d.join("data"));
        // never seen before
        let l = open_at(&gone, &data);
        assert!(l.l.lost() && l.l.ready() && l.l.clips().is_empty());
        drop(l);
        // known: the clips of the last time are shown, with their stars
        put(&d, "Game/Game 2026-12-01 10.00.00.mp4", "10");
        let mut l = open(&d);
        l.l.star(l.l.clips()[0].id, true);
        drop(l);
        as_if(&data, &d.join("clips"), &gone);
        let stars = fs::read(data.join("stars.json")).unwrap();
        let mut l = open_at(&gone, &data);
        assert!(l.l.lost() && l.l.clips().len() == 1 && l.l.clips()[0].star && l.l.marks().is_none());
        let id = l.l.clips()[0].id;
        assert!(!l.l.there(&l.l.clips()[0].clone()));
        assert_eq!(l.l.bin(&[id]), [id], "it is not said to be in the bin");
        assert_eq!(l.l.rename(id, "x"), Err(Refused::Gone));
        // a clip saved meanwhile in the usual folder is there too, and stays
        let guest = put(&d, "Game/Game 2026-12-24 10.00.00.mp4", "7");
        let g = l.l.add(&guest).unwrap();
        l.look();
        assert!(l.l.lost() && l.l.clips().len() == 2 && l.l.there(&l.l.get(g).unwrap().clone()));
        drop(l);
        assert_eq!(fs::read(data.join("stars.json")).unwrap(), stars);
        // ... after a restart too, whether the disk came back or not, under another name, and until it is deleted
        opened(&d);
        let mut l = open_at(&gone, &data);
        assert!(l.l.lost() && l.l.clips().len() == 2 && l.l.clips().iter().filter(|c| c.star).count() == 1);
        l.look();
        assert_eq!((l.l.clips().len(), opened(&d)), (2, 1), "it is opened once");
        let g = l.l.clips().iter().find(|c| c.path == guest).unwrap().id;
        assert_eq!(l.l.rename(g, "Kept"), Ok(()));
        drop(l);
        let back = d.join("back");
        fs::create_dir_all(back.join("Game")).unwrap();
        fs::write(back.join("Game/Other.mp4"), "9").unwrap();
        for all in [&["Kept", "Other"][..], &["Kept", "Other"], &["Other"]] {
            if all.len() == 1 {
                fs::remove_file(guest.with_file_name("Kept.mp4")).unwrap();
            }
            let l = open_at(&back, &data);
            let mut titles = l.titles();
            titles.sort();
            assert_eq!((titles.as_slice(), l.l.lost()), (all, false));
        }
        assert!(open(&d).l.clips().iter().any(|c| c.star), "the favourites are still known");
        // a folder that is only not made yet
        let l = open_at(&d.join("later").join("Clips"), &d.join("data2"));
        assert!(!l.l.lost() && l.l.ready() && l.l.clips().is_empty() && !d.join("data2").exists());
        drop(l);
        // the whole folder vanishes while it is shown
        let mut l = open(&d);
        fs::remove_dir_all(d.join("clips")).unwrap();
        l.look();
        assert!(!l.l.lost() && l.l.clips().is_empty());
        drop(l);
        let _ = fs::remove_dir_all(&d);
    }

    /// What was remembered of a folder is said to be of another one.
    fn as_if(data: &Path, was: &Path, now: &Path) {
        let cache = data.join("library.json");
        let text = fs::read_to_string(&cache).unwrap();
        let escaped = |p: &Path| p.display().to_string().replace('\\', "\\\\");
        assert!(text.contains(&escaped(was)));
        fs::write(&cache, text.replace(&escaped(was), &escaped(now))).unwrap();
    }

    /// The disk is away, and several clips were saved in the usual folder meanwhile.
    #[test]
    fn clips_saved_elsewhere() {
        let d = temp("elsewhere");
        let Some(root) = ('G'..='Z').rev().map(|c| PathBuf::from(format!("{c}:\\"))).find(|p| !p.exists()) else { return };
        let (gone, data) = (root.join("Clips"), d.join("data"));
        put(&d, "Game/Known.mp4", "10     ");
        drop(open(&d));
        as_if(&data, &d.join("clips"), &gone);
        let usual = d.join("Videos").join("Plume Replay");
        fs::create_dir_all(usual.join("Game")).unwrap();
        let clip = |name: &str, text: &str| {
            let p = usual.join("Game").join(format!("{name}.mp4"));
            fs::write(&p, text).unwrap();
            p
        };
        let mut l = open_at(&gone, &data);
        for (name, text) in [("One", "11"), ("Two", "12 ")] {
            assert!(l.l.add(&clip(name, text)).is_some());
        }
        l.l.star(l.id("One"), true);
        drop(l);
        let all = |l: &Lib| {
            let mut t: Vec<String> = l.titles().iter().map(|t| t.to_string()).collect();
            t.sort();
            t
        };
        // on a disk that was asleep, which takes long to open each: those of the folder stay in the list
        let slow: Read = |p| {
            std::thread::sleep(NEWS + Duration::from_millis(100));
            read(p)
        };
        let l = opening(&gone, &data, slow).settled();
        assert_eq!((all(&l), l.l.lost()), (["Known", "One", "Two"].map(String::from).to_vec(), true), "{:?}", l.steps);
        drop(l);
        // one more is saved while the folder is looked for: those of before are there too
        let mut l = opening(&gone, &data, read);
        assert!(l.l.add(&clip("Three", "13  ")).is_some());
        l.wait();
        assert_eq!(all(&l), ["Known", "One", "Three", "Two"], "{:?}", l.steps);
        drop(l);
        // the app ends while another one is being written
        one_more(&data, clip("Last", "14   "));
        let there = ["Last", "One", "Three", "Two"];
        // the folder chosen next is above them (they are too deep in it to be found with the others), or is theirs
        for folder in [d.join("Videos"), usual.clone()] {
            let l = open_at(&folder, &data);
            assert_eq!((all(&l), l.l.lost()), (there.map(String::from).to_vec(), false), "{folder:?}");
            assert!(l.l.clips().iter().all(|c| c.game == "Game" && c.star == (c.title == "One")), "{folder:?}");
        }
        // a part of one of them is saved beside it, in the folder above
        let mut l = open_at(&d.join("Videos"), &data);
        assert!(l.l.add(&clip("Part", "15    ")).is_some());
        l.look();
        assert_eq!(all(&l), ["Last", "One", "Part", "Three", "Two"], "it stays in the list");
        drop(l);
        assert_eq!(all(&open_at(&d.join("Videos"), &data)), ["Last", "One", "Part", "Three", "Two"], "and is there again the next time");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn renaming() {
        let d = temp("rename");
        let a = put(&d, "Game/Game 2026-12-01 10.00.00.mp4", "10");
        put(&d, "Game/Taken.mp4", "77");
        let mut l = open(&d);
        let id = l.id("Game");
        l.l.star(id, true);
        assert_eq!(l.l.rename(id, "Game"), Ok(()));
        assert!(a.exists(), "the name shown was left as it is: the date stays");
        for (title, why) in [("", Refused::Empty), (" .:?.. ", Refused::Empty), ("taken", Refused::Taken), ("Taken?", Refused::Taken)] {
            assert_eq!(l.l.rename(id, title), Err(why), "{title}");
        }
        assert_eq!(fs::read_to_string(d.join("clips/Game/Taken.mp4")).unwrap(), "77");
        for (title, file) in [("Ace: 3/4 d'été.", "Ace 3 4 d'été"), ("ACE 3 4 D'été", "ACE 3 4 D'été"), ("nul", "nul -"), ("原神 👑", "原神 👑")]
        {
            assert_eq!(l.l.rename(id, title), Ok(()), "{title}");
            let c = l.l.get(id).unwrap();
            assert_eq!((c.title.as_str(), c.named, c.star, c.when.d), (file, true, true, 1));
            assert!(fs::read_dir(d.join("clips/Game")).unwrap().any(|e| e.unwrap().file_name() == format!("{file}.mp4").as_str()), "{file}");
        }
        l.l.rename(id, "Old 2025-02-03 04.05.06").unwrap();
        assert_eq!(l.l.get(id).unwrap().when.y, 2025, "a date typed at the end counts at once, as it will be read later");
        l.l.rename(id, &"long ".repeat(100)).unwrap();
        assert!(l.l.get(id).unwrap().path.as_os_str().len() < 260);
        l.look();
        assert!(l.l.get(id).is_some_and(|c| c.star && c.named), "the same clip for the worker");
        // open in a program that does not let go of it
        let held = fs::File::options().read(true).custom_share(1).open(&l.l.get(id).unwrap().path).unwrap();
        assert_eq!(l.l.rename(id, "Other"), Err(Refused::Busy));
        assert_eq!(l.l.bin(&[id]), [id]);
        assert!(l.l.get(id).is_some());
        drop(held);
        let other = l.id("Taken");
        assert_eq!(l.l.bin(&[id, other]), [0u64; 0]);
        assert!(l.l.clips().is_empty());
        l.look();
        assert!(l.l.clips().is_empty() && d.join("clips/Game/bin/Taken.mp4").exists());
        drop(l);
        let _ = fs::remove_dir_all(&d);
    }

    /// A part that takes the place of its clip: the same clip for the library, the whole one in the Recycle Bin.
    #[test]
    fn a_part_in_the_place_of_its_clip() {
        let d = temp("replace");
        let a = put(&d, "Game/Game 2026-12-01 10.00.00.mp4", "10");
        let mut l = open(&d);
        let id = l.id("Game");
        l.l.star(id, true);
        let part = put(&d, "Game/Game 2026-12-01 10.00.00 (2).mp4", "4");
        // it is open in a program that does not let go of it: nothing is lost, and there is one more clip
        let held = fs::File::options().read(true).custom_share(1).open(&a).unwrap();
        let other = l.l.replace(id, &part).unwrap_err().unwrap();
        assert!(other != id && l.l.clips().len() == 2 && part.exists() && fs::read_to_string(&a).unwrap() == "10");
        drop(held);
        l.l.bin(&[other]);
        let part = put(&d, "Game/Game 2026-12-01 10.00.00 (2).mp4", "4");
        assert_eq!(l.l.replace(id, &part), Ok(id));
        assert_eq!((fs::read_to_string(&a).unwrap().as_str(), part.exists()), ("4", false));
        assert_eq!(fs::read_to_string(d.join("clips/Game/bin/Game 2026-12-01 10.00.00.mp4")).unwrap(), "10", "the whole one can be taken back");
        let c = l.l.get(id).unwrap().clone();
        assert_eq!((c.title.as_str(), c.star, c.when.d, c.secs, c.path == a, l.l.clips().len()), ("Game", true, 1, 4.0, true, 1));
        l.look();
        assert_eq!(l.l.get(id), Some(&c), "the same for the worker");
        drop(l);
        assert!(open(&d).l.clips()[0].star, "and at the next start");
        // the clip was deleted meanwhile
        let mut l = open(&d);
        let id = l.id("Game");
        fs::remove_file(&a).unwrap();
        let part = put(&d, "Game/Part.mp4", "3");
        assert!(l.l.replace(id, &part).is_err_and(|n| n.is_some_and(|n| n != id)) && part.exists());
        drop(l);
        let _ = fs::remove_dir_all(&d);
    }

    trait Share {
        fn custom_share(&mut self, mode: u32) -> &mut Self;
    }
    impl Share for fs::OpenOptions {
        fn custom_share(&mut self, mode: u32) -> &mut Self {
            std::os::windows::fs::OpenOptionsExt::share_mode(self, mode)
        }
    }

    /// What is done while the folder is being read is not undone by a reading that began before.
    #[test]
    fn a_late_reading_undoes_nothing() {
        let d = temp("late");
        put(&d, "Game/Game 2020-12-01 10.00.00.mp4", "10");
        let old = put(&d, "Game/Game 2026-12-02 10.00.00.mp4", &format!("20 {}", crate::engine::mp4::now() - 9 * 24 * 3600));
        let mut l = open(&d);
        l.l.last = None;
        l.l.look();
        let stale = l.rx.recv_timeout(Duration::from_secs(20)).unwrap();
        let stale = Found { step: Step::Whole, clips: vec![], ..stale };
        let new = l.l.add(&put(&d, "Game/Game 2099-12-24 10.00.00.mp4", "30")).unwrap();
        let id = l.l.clips()[1].id;
        l.l.rename(id, "Named").unwrap();
        assert!(!old.exists());
        l.l.heard(stale);
        assert_eq!(l.titles(), ["Game", "Named", "Game"]);
        l.wait();
        assert_eq!(l.titles(), ["Game", "Named", "Game"]);
        assert_eq!((l.l.clips()[0].id, l.l.clips()[1].id), (new, id));
        // added twice: one clip; not there: none; from a library that is closed: nothing
        assert_eq!(l.l.add(&l.l.get(new).unwrap().path.clone()), Some(new));
        assert_eq!(l.l.add(&d.join("clips/no.mp4")), None);
        l.l.heard(Found { run: 0, edits: l.l.edits, step: Step::Whole, clips: vec![], known: None });
        assert_eq!(l.l.clips().len(), 3);
        drop(l);
        let _ = fs::remove_dir_all(&d);
    }

    /// A reading that is not believed still leaves nothing out: a new file, and only the case of a name changed meanwhile.
    #[test]
    fn a_reading_that_is_redone_forgets_no_file() {
        let d = temp("redone");
        put(&d, "Game/ace.mp4", "10");
        let mut l = open(&d);
        l.l.rename(l.id("ace"), "Ace").unwrap();
        put(&d, "Game/new.mp4", "20");
        l.l.last = None;
        l.l.look();
        let f = l.rx.recv_timeout(Duration::from_secs(20)).unwrap();
        l.l.heard(Found { edits: f.edits - 1, ..f });
        l.wait();
        assert!(l.titles().contains(&"new") && l.titles().contains(&"Ace"), "{:?}", l.titles());
        drop(l);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn clips_deleted_with_their_folder() {
        let d = temp("folder-gone");
        put(&d, "Game/a.mp4", "10");
        put(&d, "Other/b.mp4", "20");
        let mut l = open(&d);
        fs::remove_dir_all(d.join("clips/Game")).unwrap();
        assert_eq!(l.l.bin(&[l.id("a")]), [0u64; 0], "it is gone: nobody says that the disk is not there");
        assert_eq!(l.titles(), ["b"]);
        drop(l);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn the_name_of_a_favourite_that_is_gone() {
        let d = temp("name-of-star");
        let a = put(&d, "Game/ace.mp4", "10");
        put(&d, "Game/b.mp4", "200");
        let mut l = open(&d);
        l.l.star(l.id("ace"), true);
        fs::remove_file(&a).unwrap();
        l.l.rename(l.id("b"), "ace").unwrap();
        l.look();
        assert_eq!(l.l.clips().iter().map(|c| c.star).collect::<Vec<_>>(), [false], "the clip that takes the name is not a favourite");
        drop(l);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn damaged_favourites_are_kept_aside() {
        let d = temp("stars");
        fs::create_dir_all(d.join("data")).unwrap();
        fs::write(d.join("data/stars.json"), "{\"v\":1,\"st").unwrap();
        put(&d, "Game/a.mp4", "1");
        let mut l = open(&d);
        l.l.star(l.id("a"), true);
        drop(l);
        assert!(d.join("data/stars.json.bad").exists());
        assert!(open(&d).l.clips()[0].star);
        let _ = fs::remove_dir_all(&d);
    }

    /// `cargo test … -- --ignored --nocapture two_thousand`: the times of a large library (PLUME_REPLAY_SEED: a small
    /// MP4 file, to have 2,000 real ones).
    #[test]
    #[ignore = "a measure"]
    fn two_thousand() {
        use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
        let cpu = || unsafe {
            let mut t = [FILETIME::default(); 4];
            let [a, b, k, u] = &mut t;
            GetProcessTimes(GetCurrentProcess(), a, b, k, u).unwrap();
            [t[2], t[3]].iter().map(|t| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64).sum::<u64>() as f64 / 10_000.0
        };
        let d = temp("many");
        let seed = std::env::var_os("PLUME_REPLAY_SEED").and_then(|f| fs::read(f).ok());
        for i in 0..2000 {
            let day = format!("2026-{:02}-{:02} {:02}.{:02}.00", i % 12 + 1, i / 12 % 28 + 1, i / 336, i % 60);
            let p = put(&d, &format!("Game {}/Game {0} {day}.mp4", i % 20), &format!("{}", i % 300 + 1));
            if let Some(b) = &seed {
                fs::write(p, b).unwrap();
            }
        }
        opened(&d);
        let run = |what: &str, f: &mut dyn FnMut() -> Vec<Step>| {
            let (t, c) = (Instant::now(), cpu());
            let steps = f();
            println!("{what}: {:.1} ms, processor {:.1} ms, {} files opened, {steps:?}", t.elapsed().as_secs_f64() * 1e3, cpu() - c, opened(&d));
        };
        let mut l = None;
        run("first start", &mut || l.insert(open(&d)).steps.clone());
        l = None;
        fs::remove_file(d.join("data/library.json")).unwrap();
        run("without library.json", &mut || l.insert(open(&d)).steps.clone());
        l = None;
        run("next start", &mut || l.insert(open(&d)).steps.clone());
        let mut l = l.unwrap();
        assert!(l.l.clips().len() == 2000 && l.l.clips().iter().all(|c| c.secs > 0.0));
        let mut looks = || {
            (0..100).for_each(|_| l.look());
            l.steps.clone()
        };
        run("100 looks, nothing changed", &mut looks);
        let t = Instant::now();
        let folder = d.join("clips");
        drop(Library::open_with(&folder, &d.join("data"), read, Arc::new(|_| {})));
        println!("open() returns after {:.2} ms", t.elapsed().as_secs_f64() * 1e3);
        let (tx, rx) = mpsc::channel();
        let (t, mut lib) = (Instant::now(), Library::open_with(&folder, &d.join("data"), read, Arc::new(move |f| drop(tx.send(f)))));
        let f = rx.recv().unwrap();
        let (at, t) = (t.elapsed(), Instant::now());
        lib.heard(f);
        println!("the list of last time is there after {:.1} ms; {:.2} ms of the window's thread", at.as_secs_f64() * 1e3, t.elapsed().as_secs_f64() * 1e3);
        let f = rx.recv().unwrap();
        let t = Instant::now();
        lib.heard(f);
        println!("a whole list compared: {:.2} ms of the window's thread", t.elapsed().as_secs_f64() * 1e3);
        let new = put(&d, "Game 1/Game 1 2026-12-31 23.59.59.mp4", "60");
        let t = Instant::now();
        lib.add(&new).unwrap();
        println!("add: {:.2} ms", t.elapsed().as_secs_f64() * 1e3);
        println!("library.json: {} KB", fs::metadata(d.join("data/library.json")).unwrap().len() / 1024);
        let _ = fs::remove_dir_all(&d);
    }
}
