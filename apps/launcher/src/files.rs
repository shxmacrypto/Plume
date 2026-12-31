//! Files and folders: a light index of the user's own folders (Desktop, Documents, Downloads, Pictures, Music,
//! Videos, OneDrive), built with Plume FEx's index and searched with its search, without admin rights.
//! Plume FEx's own index covers whole disks and needs its service to stay current: the launcher keeps its own,
//! smaller one, kept on disk for a quick start. The folders are watched (`watch.rs`): what came, went or was renamed is
//! put right the next time the box opens. The whole is read again in the background when that is not enough (a folder
//! that cannot be watched, too much at once), and a few times a day for the dates.
//!
//! Developer folders full of generated files (node_modules, Rust's target, dot folders) are left out.

use crate::{
    apps::known_folder,
    watch::{Changes, Watch},
};
use fex_core::{
    index::{DirSync, F_DELETED, F_DIR, F_HIDDEN, F_LINK, F_SYSTEM, Index, Listed, NO_PARENT},
    listing::{ATTR_HIDDEN, ATTR_SYSTEM, Entry, read_dir},
    query::{Clock, Order, Query},
};
use std::{
    collections::{BTreeSet, VecDeque},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use windows::Win32::{
    System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL},
    UI::Shell::{FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Videos},
};

/// At most this many files and folders in the index (about 55 bytes each).
const MAX_ENTRIES: usize = 1_500_000;
/// The whole is read again this often when something was not told, else this often.
const REBUILD_EVERY: Duration = Duration::from_secs(30 * 60);
const REBUILD_CALM: Duration = Duration::from_secs(6 * 3600);
/// Something was not told and the box opens: the whole is read again, if this many times what the last reading took is past.
const REBUILD_REST: u32 = 20;
/// Putting the index right may take this long, while the person begins to type; what takes longer is read in the background.
const CATCH_UP: Duration = Duration::from_millis(400);

#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub path: PathBuf,
    pub name: String,
    pub dir: bool,
    /// Seconds since 1970.
    pub mtime: u64,
}

/// Takes the number of a search and what it found. Number 0: the folders have been read, what is typed is to be searched again.
pub type Deliver = Box<dyn Fn(u64, Vec<Hit>) + Send>;

enum Req {
    Search(u64, String),
    Rebuild,
    /// The switch "Files and folders" was turned.
    Switched,
    /// The box opens: what changed since is put right.
    Shown,
    /// The whole was read (or dropped on the way).
    Built,
}

pub struct Files {
    index: RwLock<Index>,
    tx: Mutex<mpsc::Sender<Req>>,
    pub building: AtomicBool,
    pub count: AtomicUsize,
    /// When the index was last built (seconds since 1970; 0: never).
    pub built: AtomicU64,
    /// "Files and folders" is searched. Off: nothing is read, and nothing of an earlier index is kept.
    on: AtomicBool,
    stop: AtomicBool,
}

impl Files {
    /// Asks for the files matching `q`; the answer comes through `deliver` with the same `generation`.
    pub fn search(&self, generation: u64, q: &str) {
        let _ = self.tx.lock().unwrap().send(Req::Search(generation, q.to_string()));
    }
    pub fn rebuild(&self) {
        let _ = self.tx.lock().unwrap().send(Req::Rebuild);
    }
    /// Files are searched from now on, or no longer (their names are then forgotten, on the disk too).
    pub fn set_on(&self, on: bool) {
        self.on.store(on, Ordering::Relaxed);
        let _ = self.tx.lock().unwrap().send(Req::Switched);
    }
    /// The box, or the settings, are about to say what there is.
    pub fn shown(&self) {
        let _ = self.tx.lock().unwrap().send(Req::Shown);
    }
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.tx.lock().unwrap().send(Req::Switched);
    }
    /// A reading of the folders under way must end.
    fn cancelled(&self) -> bool {
        self.stop.load(Ordering::Relaxed) || !self.on.load(Ordering::Relaxed)
    }
    fn forget(&self, file: &Path) {
        *self.index.write().unwrap() = Index::default();
        self.count.store(0, Ordering::Relaxed);
        self.built.store(0, Ordering::Relaxed);
        for f in [file.to_path_buf(), file.with_extension("tmp")] {
            let _ = std::fs::remove_file(f);
        }
    }
}

/// The folders to index (tests: PLUME_LAUNCHER_FILE_ROOTS, folders separated by ";"; empty: none).
pub fn roots() -> Vec<PathBuf> {
    if let Some(v) = std::env::var_os("PLUME_LAUNCHER_FILE_ROOTS") {
        return std::env::split_paths(&v).filter(|p| p.is_dir()).collect();
    }
    let mut all: Vec<PathBuf> = [FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Pictures, FOLDERID_Music, FOLDERID_Videos]
        .iter()
        .filter_map(known_folder)
        .chain(std::env::var_os("OneDrive").map(PathBuf::from))
        .filter(|p| p.is_dir())
        .collect();
    nest(&mut all);
    all
}

/// Keeps only the outermost folders (Documents inside OneDrive is indexed once, with OneDrive).
fn nest(all: &mut Vec<PathBuf>) {
    let low = |p: &Path| p.display().to_string().to_lowercase().trim_end_matches('\\').to_string() + "\\";
    let keys: Vec<String> = all.iter().map(|p| low(p)).collect();
    let mut keep = vec![];
    for (i, p) in all.iter().enumerate() {
        let inside = keys.iter().enumerate().any(|(j, k)| j != i && keys[i].starts_with(k.as_str()) && (keys[i] != *k || j < i));
        if !inside {
            keep.push(p.clone());
        }
    }
    *all = keep;
}

/// Folders that are left out: generated, hidden-by-convention or system ones.
pub fn skip_dir(name: &str, rust_project: bool) -> bool {
    name.starts_with('.')
        || name.starts_with('$')
        || name.eq_ignore_ascii_case("node_modules")
        || name.eq_ignore_ascii_case("__pycache__")
        || name.eq_ignore_ascii_case("AppData")
        || (rust_project && name.eq_ignore_ascii_case("target"))
}

/// A folder whose own list of contents is not on the disk: opening it would ask a server for it.
const ATTR_RECALL_ON_OPEN: u32 = 0x0004_0000;

/// Is what this folder holds read too? Not through a link or a junction ("My Music" in Documents: its files would come
/// twice, or in a loop); a folder that OneDrive keeps in step carries a mark of the same family and is a folder.
fn entered(e: &Entry) -> bool {
    e.is_dir() && !e.is_link() && e.attrs & ATTR_RECALL_ON_OPEN == 0
}

/// What is indexed of a folder. None: it cannot be read (it is gone).
fn kids(path: &Path) -> Option<Vec<Entry>> {
    let mut kids: Vec<Entry> = vec![];
    let read = read_dir(path, None, &mut |e| kids.push(e.into()));
    if read.is_err() && kids.is_empty() {
        return None;
    }
    let rust_project = kids.iter().any(|k| k.name.eq_ignore_ascii_case("Cargo.toml"));
    kids.retain(|e| e.attrs & (ATTR_HIDDEN | ATTR_SYSTEM) == 0 && !(e.is_dir() && skip_dir(&e.name, rust_project)));
    Some(kids)
}

fn flags(e: &Entry) -> u8 {
    match (e.is_dir(), entered(e)) {
        (true, true) => F_DIR,
        (true, false) => F_DIR | F_LINK,
        _ if e.is_link() => F_LINK,
        _ => 0,
    }
}

/// Puts the index right for `dirs`, the folders in which something came or went, and reads the folders that are new.
/// False: there is too much of it to be done before `until`; what is done is right.
fn catch_up(ix: &mut Index, dirs: &BTreeSet<PathBuf>, until: Instant) -> bool {
    let listed = |dir: u32, path: &Path, fresh: bool| {
        let listing = kids(path)?.into_iter().map(|e| Listed { flags: flags(&e), name: e.name, size: e.size, mtime: e.mtime, file_id: e.file_id }).collect();
        Some(DirSync { dir, listing, fresh })
    };
    let mut batch = vec![];
    for d in dirs {
        if Instant::now() > until {
            return false;
        }
        // (one that is not known yet is new, and is read with the folder it is in)
        if let Some(id) = ix.find(d).filter(|i| ix.flags[*i as usize] & (F_DIR | F_LINK) == F_DIR) {
            batch.extend(listed(id, d, false));
        }
    }
    while !batch.is_empty() {
        let (new, _) = ix.sync_dirs(&batch);
        batch.clear();
        for id in new {
            if Instant::now() > until || ix.len() >= MAX_ENTRIES {
                return false;
            }
            batch.extend(listed(id, &ix.path(id), true));
        }
    }
    true
}

/// Reads the folders `roots` into an index (breadth first: a folder is always before what it contains).
pub fn build(roots: &[PathBuf], cancelled: &dyn Fn() -> bool) -> Index {
    let mut ix = Index::default();
    let mut queue = VecDeque::new();
    for r in roots {
        let name = r.display().to_string();
        let id = ix.push(name.trim_end_matches('\\'), NO_PARENT, 0, 0, F_DIR);
        queue.push_back((id, r.clone(), 0u32));
    }
    while let Some((id, path, depth)) = queue.pop_front() {
        if cancelled() || ix.len() >= MAX_ENTRIES {
            break;
        }
        for e in kids(&path).unwrap_or_default() {
            let child = ix.push(&e.name, id, e.size, e.mtime, flags(&e));
            if entered(&e) && depth < 24 {
                queue.push_back((child, path.join(&e.name), depth + 1));
            }
        }
    }
    ix.compute_rank(std::thread::available_parallelism().map_or(2, |n| n.get()).clamp(1, 4));
    ix
}

/// Keeps only letters, digits and plain punctuation: Plume FEx's search syntax (`ext:`, `|`, `!`, quotes, wildcards)
/// is not something a launcher user means to type.
fn sanitize(q: &str) -> String {
    q.chars().map(|c| if matches!(c, '"' | '|' | '!' | '<' | '>' | '*' | '?' | ':' | '(' | ')' | '\\' | '/') { ' ' } else { c }).collect()
}

/// The files and folders matching `q`: at most `limit` by their name (those which start with it first), and as many of
/// the last ones changed. Of five hundred "invoice", the one of today is among them.
pub fn search_index(ix: &Index, q: &str, limit: usize) -> Vec<Hit> {
    let s = sanitize(q);
    if s.trim().chars().count() < 2 {
        return vec![];
    }
    let query = Query::parse(&s, &Clock::system());
    let shown = |i: &u32| ix.flags[*i as usize] & (F_HIDDEN | F_SYSTEM | F_DELETED) == 0 && ix.parent[*i as usize] != NO_PARENT;
    let first = |order, descending| {
        let found = ix.search(&query, None, order, descending, limit * 3, 2, &AtomicBool::new(false));
        found.ids.into_iter().filter(shown).take(limit)
    };
    let mut ids: Vec<u32> = first(Order::Name, false).collect();
    if ids.len() == limit {
        let by_name: std::collections::HashSet<u32> = ids.iter().copied().collect();
        ids.extend(first(Order::Modified, true).filter(|i| !by_name.contains(i)));
    }
    ids.into_iter()
        .map(|i| Hit { path: ix.path(i), name: ix.name(i).to_string(), dir: ix.is_dir(i), mtime: (ix.mtime_of(i) / 10_000_000).saturating_sub(11_644_473_600) })
        .collect()
}

fn now() -> u64 {
    crate::rank::now()
}

/// Starts the index service. `dir`: the launcher's data folder (the index is kept there); `on`: files are searched.
pub fn start(dir: PathBuf, on: bool, deliver: Deliver) -> Arc<Files> {
    let (tx, rx) = mpsc::channel();
    let files = Arc::new(Files {
        index: RwLock::new(Index::default()),
        tx: Mutex::new(tx),
        building: AtomicBool::new(false),
        count: AtomicUsize::new(0),
        built: AtomicU64::new(0),
        on: AtomicBool::new(on),
        stop: AtomicBool::new(false),
    });
    let f = files.clone();
    std::thread::spawn(move || service(f, dir, rx, deliver));
    files
}

fn rebuild(files: &Arc<Files>, file: &Path) {
    if files.cancelled() || files.building.swap(true, Ordering::Relaxed) {
        return;
    }
    let f = files.clone();
    let file = file.to_path_buf();
    std::thread::spawn(move || {
        unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
        }
        let roots = roots();
        // (off, then on again while this reads: what it has is not whole)
        let dropped = std::cell::Cell::new(false);
        let ix = build(&roots, &|| {
            dropped.set(dropped.get() || f.cancelled());
            dropped.get()
        });
        if !dropped.get() && !f.cancelled() {
            let volumes: Vec<(String, u64, i64)> = roots.iter().map(|r| (r.display().to_string(), 0, 0)).collect();
            if let Some(parent) = file.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = ix.save(&file, &volumes);
            f.count.store(ix.len(), Ordering::Relaxed);
            *f.index.write().unwrap() = ix;
            f.built.store(now(), Ordering::Relaxed);
        }
        f.building.store(false, Ordering::Relaxed);
        let _ = f.tx.lock().unwrap().send(Req::Built);
        // turned off while this was written; or off and on again, which this reading knew nothing of
        if !f.on.load(Ordering::Relaxed) {
            f.forget(&file);
        } else if dropped.get() {
            let _ = f.tx.lock().unwrap().send(Req::Rebuild);
        }
    });
}

fn service(files: Arc<Files>, dir: PathBuf, rx: mpsc::Receiver<Req>, deliver: Deliver) {
    let file = dir.join("files.bin");
    let on = || files.on.load(Ordering::Relaxed);
    let watched = |roots: Vec<PathBuf>| if on() { Watch::start(roots) } else { None };
    // watched before the folders are read: what happens meanwhile is told
    let mut roots = roots();
    let mut watch = watched(roots.clone());
    // the index of last time, if it covers the same folders: searches work at once
    let mut fresh = false;
    if !on() {
        files.forget(&file);
    } else if let Ok((ix, saved)) = Index::load(&file)
        && saved.iter().map(|v| v.0.clone()).eq(roots.iter().map(|r| r.display().to_string()))
    {
        files.count.store(ix.len(), Ordering::Relaxed);
        *files.index.write().unwrap() = ix;
        let age = std::fs::metadata(&file).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).unwrap_or(Duration::MAX);
        files.built.store(now().saturating_sub(age.as_secs().min(now())), Ordering::Relaxed);
        fresh = age < Duration::from_secs(10 * 60);
    }
    // (what happened since that file was written was told to nobody)
    let mut missed = fresh;
    if !fresh {
        rebuild(&files, &file);
    }
    let mut last = Instant::now();
    let mut took = Duration::from_secs(5);
    // the folders changed while the whole is being read: it may have read them before
    let mut during = BTreeSet::new();
    while !files.stop.load(Ordering::Relaxed) {
        let (mut latest, mut again, mut catch, mut built) = (None, false, false, false);
        let told = !missed && watch.as_ref().is_some_and(|w| w.whole && !w.lost());
        let left = if told { REBUILD_CALM } else { REBUILD_EVERY }.saturating_sub(last.elapsed());
        match rx.recv_timeout(left.clamp(Duration::from_secs(60), REBUILD_EVERY)) {
            // (something may have been lost since, or a folder be there that was not: OneDrive installed)
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let other = || watch.as_ref().is_none_or(Watch::lost) || self::roots() != roots;
                again = left.is_zero() || on() && last.elapsed() >= REBUILD_EVERY && other();
            }
            Err(_) => return,
            Ok(_) if files.stop.load(Ordering::Relaxed) => return,
            Ok(req) => {
                // only the latest search counts: the ones typed over are dropped
                for r in std::iter::once(req).chain(rx.try_iter()) {
                    match r {
                        Req::Search(g, q) => latest = Some((g, q)),
                        Req::Rebuild => again = true,
                        Req::Shown => catch = true,
                        Req::Built => {
                            if let Some(w) = &watch {
                                w.give_back(std::mem::take(&mut during));
                            }
                            built = true;
                            took = last.elapsed();
                        }
                        Req::Switched if on() => again = true,
                        Req::Switched => {
                            watch = None;
                            during.clear();
                            files.forget(&file);
                        }
                    }
                }
            }
        }
        if (catch || latest.is_some())
            && let Some(w) = &watch
        {
            let Changes { dirs, lost } = w.take();
            let building = files.building.load(Ordering::Relaxed);
            let mut whole = !lost;
            if !dirs.is_empty() {
                let mut ix = files.index.write().unwrap();
                whole = catch_up(&mut ix, &dirs, Instant::now() + CATCH_UP);
                files.count.store(ix.len() - ix.deleted(), Ordering::Relaxed);
                if building {
                    during.extend(dirs);
                }
            }
            if !whole {
                w.lose();
            }
            if !whole || missed {
                again |= catch && last.elapsed() > took * REBUILD_REST;
            } else if w.whole && !building && files.count.load(Ordering::Relaxed) > 0 {
                // (as good as read again)
                files.built.store(now(), Ordering::Relaxed);
            }
        }
        if again && !files.building.load(Ordering::Relaxed) {
            last = Instant::now();
            // watched anew: a folder may have moved elsewhere, or be another one of the same name (deleted, then made again)
            roots = self::roots();
            watch = watched(roots.clone());
            missed = false;
            during.clear();
            rebuild(&files, &file);
        }
        if let Some((g, q)) = latest {
            let hits = search_index(&files.index.read().unwrap(), &q, 60);
            deliver(g, hits);
        }
        if built {
            deliver(0, vec![]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outermost_roots() {
        let mut v = vec![PathBuf::from(r"C:\Users\a\OneDrive\Documents"), PathBuf::from(r"C:\Users\a\Downloads"), PathBuf::from(r"C:\Users\a\OneDrive")];
        nest(&mut v);
        assert_eq!(v, [PathBuf::from(r"C:\Users\a\Downloads"), PathBuf::from(r"C:\Users\a\OneDrive")]);
        let mut same = vec![PathBuf::from(r"C:\x"), PathBuf::from(r"c:\X\")];
        nest(&mut same);
        assert_eq!(same.len(), 1);
    }

    /// Hundreds of files of the same name: the last one changed is found too.
    #[test]
    fn the_newest_of_a_common_name() {
        let mut ix = Index::default();
        let root = ix.push(r"C:\Docs", NO_PARENT, 0, 0, F_DIR);
        for i in 0..500u64 {
            ix.push(&format!("invoice {i:03}.pdf"), root, 1, 1_000 + i, 0);
        }
        ix.push("zz invoice of today.pdf", root, 1, 9_000, 0);
        ix.compute_rank(1);
        let hits = search_index(&ix, "invoice", 60);
        let names: Vec<&str> = hits.iter().map(|h| h.name.as_str()).collect();
        assert!(names.contains(&"zz invoice of today.pdf") && names.contains(&"invoice 499.pdf") && names.contains(&"invoice 000.pdf"), "{names:?}");
        assert_eq!(names.iter().collect::<std::collections::HashSet<_>>().len(), names.len(), "each one once");
    }

    /// "Files and folders" off: nothing is read, and the names an earlier index kept are gone from the disk.
    #[test]
    fn turned_off_nothing_is_kept() {
        let dir = std::env::temp_dir().join(format!("plume-launcher-off-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("files.bin");
        std::fs::write(&file, b"names").unwrap();
        let files = start(dir.clone(), false, Box::new(|_, _| {}));
        let wait = |what: &str, ok: &dyn Fn() -> bool| {
            let t = Instant::now();
            while !ok() {
                assert!(t.elapsed() < Duration::from_secs(20), "{what}");
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        wait("removed at the start", &|| !file.exists());
        files.rebuild();
        std::thread::sleep(Duration::from_millis(200));
        assert!(!file.exists() && !files.building.load(Ordering::Relaxed) && files.count.load(Ordering::Relaxed) == 0);
        files.stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// What is saved, renamed, deleted or unpacked is found as it is now, without reading the whole again; a search typed
    /// while the folders are being read for the first time is answered when they are.
    #[test]
    fn what_happens_on_the_disk_is_known() {
        let dir = std::env::temp_dir().join(format!("plume-launcher-live-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (docs, data) = (dir.join("docs"), dir.join("data"));
        std::fs::create_dir_all(docs.join("Été")).unwrap();
        std::fs::write(docs.join("Été").join("budget one.txt"), b"x").unwrap();
        // (no other test reads this variable: "Files and folders" is off in the one that starts the service)
        unsafe { std::env::set_var("PLUME_LAUNCHER_FILE_ROOTS", &docs) };
        let (tx, rx) = mpsc::channel();
        let files = start(data.clone(), true, Box::new(move |g, hits| tx.send((g, hits)).unwrap()));
        let names = |g: u64, want: &[&str]| {
            let t = Instant::now();
            loop {
                let (n, hits) = rx.recv_timeout(Duration::from_secs(20)).expect("an answer");
                let mut got: Vec<String> = hits.into_iter().map(|h| h.name).collect();
                got.sort();
                if n == g && got == want {
                    return;
                }
                assert!(t.elapsed() < Duration::from_secs(20), "{want:?}, not {got:?}");
                // (the first reading is waited for; then asked again and again: Windows tells a moment later)
                if n == 0 && g == 1 {
                    files.search(g, "budget");
                } else if g > 1 {
                    std::thread::sleep(Duration::from_millis(20));
                    files.shown();
                    files.search(g, "budget");
                }
            }
        };
        files.search(1, "budget");
        names(1, &["budget one.txt"]);
        let read = files.built.load(Ordering::Relaxed);
        std::fs::write(docs.join("Budget two.txt"), b"x").unwrap();
        files.search(2, "budget");
        names(2, &["Budget two.txt", "budget one.txt"]);
        std::fs::rename(docs.join("Budget two.txt"), docs.join("Été").join("budget 2.txt")).unwrap();
        files.search(3, "budget");
        names(3, &["budget 2.txt", "budget one.txt"]);
        // a folder unpacked, with what is in it; what a program generates stays out
        let deep = docs.join("project").join("budget");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::create_dir_all(docs.join("project").join("node_modules")).unwrap();
        std::fs::write(deep.join("budget 3.txt"), b"x").unwrap();
        std::fs::write(docs.join("project").join("node_modules").join("budget.js"), b"x").unwrap();
        files.search(4, "budget");
        names(4, &["budget", "budget 2.txt", "budget 3.txt", "budget one.txt"]);
        // a folder renamed takes what it holds with it; one deleted too
        std::fs::rename(docs.join("project"), docs.join("other")).unwrap();
        std::fs::remove_dir_all(docs.join("Été")).unwrap();
        files.search(5, "budget");
        names(5, &["budget", "budget 3.txt"]);
        files.shown();
        files.search(6, "budget 3");
        let hit = loop {
            let (n, mut hits) = rx.recv_timeout(Duration::from_secs(20)).unwrap();
            if n == 6 {
                break hits.remove(0);
            }
        };
        assert_eq!(hit.path, docs.join("other").join("budget").join("budget 3.txt"));
        // (docs, other, budget, budget 3.txt)
        assert_eq!(files.count.load(Ordering::Relaxed), 4);
        assert!(files.built.load(Ordering::Relaxed) >= read);
        files.stop();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Too much to put right while the person waits: it is said, and nothing wrong is left.
    #[test]
    fn too_much_at_once_is_left_for_later() {
        let dir = std::env::temp_dir().join(format!("plume-launcher-much-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a").join("b")).unwrap();
        std::fs::write(dir.join("a").join("gone.txt"), b"x").unwrap();
        let mut ix = build(std::slice::from_ref(&dir), &|| false);
        std::fs::remove_file(dir.join("a").join("gone.txt")).unwrap();
        std::fs::write(dir.join("a").join("came.txt"), b"x").unwrap();
        let dirs = BTreeSet::from([dir.join("a"), dir.join("not known")]);
        assert!(!catch_up(&mut ix, &dirs, Instant::now() - Duration::from_millis(1)));
        assert!(catch_up(&mut ix, &dirs, Instant::now() + Duration::from_secs(20)));
        assert!(search_index(&ix, "gone", 9).is_empty() && search_index(&ix, "came", 9).len() == 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A folder that OneDrive keeps in step is read; a link or a junction is not, nor a folder whose list is on a server.
    #[test]
    fn folders_of_a_cloud_are_read_and_links_are_not() {
        let folder = |attrs: u32, reparse_tag: u32| Entry { attrs: attrs | 0x10, reparse_tag, ..Entry::default() };
        assert!(entered(&folder(0, 0)));
        assert!(entered(&folder(0x421, 0x9000_e01a)) && entered(&folder(0x420, 0x9000_001a)));
        assert!(!entered(&folder(0x400, 0xA000_0003)) && !entered(&folder(0x400, 0xA000_000C)));
        assert!(!entered(&folder(0x4_0420, 0x9000_e01a)));
        assert!(!entered(&Entry { attrs: 0x20, ..Entry::default() }), "a file");
        // a junction to the folder it is in: named, not entered
        let dir = std::env::temp_dir().join(format!("plume-launcher-loop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("inside")).unwrap();
        std::fs::write(dir.join("inside").join("budget.txt"), b"x").unwrap();
        let link = dir.join("budget again");
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).args([&link, &dir]).output().unwrap();
        assert!(made.status.success(), "{made:?}");
        let ix = build(std::slice::from_ref(&dir), &|| false);
        let mut names: Vec<String> = search_index(&ix, "budget", 10).into_iter().map(|h| h.name).collect();
        names.sort();
        assert_eq!(names, ["budget again", "budget.txt"]);
        // (the junction alone, not what it leads to)
        std::fs::remove_dir(&link).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn index_and_search() {
        let dir = std::env::temp_dir().join(format!("plume-launcher-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let proj = dir.join("project");
        std::fs::create_dir_all(proj.join("target").join("debug")).unwrap();
        std::fs::create_dir_all(proj.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("node_modules").join("left")).unwrap();
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::create_dir_all(dir.join("Holiday photos")).unwrap();
        std::fs::write(proj.join("Cargo.toml"), b"x").unwrap();
        std::fs::write(proj.join("target").join("debug").join("budget-build.txt"), b"x").unwrap();
        std::fs::write(proj.join("src").join("budget.rs"), b"x").unwrap();
        std::fs::write(dir.join("Budget 2026.xlsx"), b"x").unwrap();
        std::fs::write(dir.join("node_modules").join("left").join("budget.js"), b"x").unwrap();
        std::fs::write(dir.join("Holiday photos").join("beach.jpg"), b"x").unwrap();
        let ix = build(std::slice::from_ref(&dir), &|| false);
        let hits = search_index(&ix, "budget", 10);
        let names: Vec<&str> = hits.iter().map(|h| h.name.as_str()).collect();
        assert!(names.contains(&"Budget 2026.xlsx"), "{names:?}");
        assert!(names.contains(&"budget.rs"), "{names:?}");
        // generated folders are not indexed
        assert!(!names.contains(&"budget-build.txt") && !names.contains(&"budget.js"), "{names:?}");
        let h = search_index(&ix, "holiday", 10);
        assert_eq!(h.len(), 1);
        assert!(h[0].dir && h[0].path.ends_with("Holiday photos"));
        // the search syntax of Plume FEx is not interpreted, and one letter finds nothing
        assert!(search_index(&ix, "b", 10).is_empty());
        assert!(!search_index(&ix, "beach!", 10).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
