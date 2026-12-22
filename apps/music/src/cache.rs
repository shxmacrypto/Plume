//! The cache of streamed songs (%LOCALAPPDATA%\Plume\Music\cache: `yt-<id>.m4a`, `sc-<hash>.mp3`, and the music video
//! of a song as `<same name>.clip.mp4`). Songs the person downloaded live in their own folder and are never touched
//! here. What stays: the songs played often (their plays, made older by time), up to the room chosen in the settings;
//! songs heard only once can go a few songs after they were heard. The song playing, the next one and the previous one
//! always stay, and a file still open (playing, downloading, being copied) is never deleted. Everything runs on its own
//! thread.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        LazyLock, Mutex, OnceLock,
        mpsc::{Sender, channel},
    },
    time::{SystemTime, UNIX_EPOCH},
};

/// What the library knows of a song in the cache.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub plays: u32,
    /// Last played (seconds since 1970).
    pub last: u64,
    pub liked: bool,
    /// Downloaded for good elsewhere: the copy here is not needed any more.
    pub saved: bool,
}

/// What the cache keeps, as the window last told it.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    /// By cache name (`yt::cache_name`).
    pub infos: HashMap<String, Info>,
    /// Never deleted now (current, next, previous songs).
    pub protect: HashSet<String>,
    /// Bytes (0: no limit).
    pub limit: u64,
    pub keep_plays: u32,
}

/// One song in the cache: its files (sound, video), their size, when it was last written.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub files: Vec<(PathBuf, u64)>,
    pub len: u64,
    pub mtime: u64,
    /// Still downloading.
    pub busy: bool,
}

/// How much a cached song is worth keeping: plays (a like counts as many), halved every 30 days without a play. A
/// song downloaded for good is worth nothing here (it plays from its file), a file the library does not know neither.
pub fn value(i: Option<&Info>, now: u64, keep_plays: u32) -> f64 {
    let Some(i) = i else { return 0.0 };
    if i.saved {
        return -1.0;
    }
    let plays = i.plays as f64 + if i.liked { keep_plays.max(1) as f64 } else { 0.0 };
    let days = now.saturating_sub(i.last) as f64 / 86_400.0;
    (1.0 + plays) * 0.5f64.powf(days / 30.0)
}

/// What to delete to come back under the limit: the least valuable first (the oldest file when equal). Protected and
/// downloading songs stay whatever they cost.
pub fn plan(entries: &[Entry], s: &Snapshot, now: u64) -> Vec<String> {
    let mut total: u64 = entries.iter().map(|e| e.len).sum();
    if s.limit == 0 || total <= s.limit {
        return Vec::new();
    }
    let mut order: Vec<(f64, u64, &Entry)> =
        entries.iter().filter(|e| !e.busy && !s.protect.contains(&e.name)).map(|e| (value(s.infos.get(&e.name), now, s.keep_plays), e.mtime, e)).collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.name.cmp(&b.2.name)));
    let mut out = Vec::new();
    for (_, _, e) in order {
        if total <= s.limit {
            break;
        }
        total -= e.len;
        out.push(e.name.clone());
    }
    out
}

/// Songs heard once, waiting to be deleted a few songs later. Counted in songs started, not in time.
#[derive(Clone, Debug, Default)]
pub struct OneOffs {
    /// Songs started so far.
    pub n: u64,
    /// The song heard now, and the one before it (library keys).
    pub current: Option<String>,
    pub before: Option<String>,
    /// Songs heard once and when they stopped being heard (in songs started).
    pub waiting: Vec<(String, u64)>,
}

impl OneOffs {
    /// A song starts. The one heard before goes on the list if it was heard once (`once`: what the library says of it).
    pub fn started(&mut self, key: &str, once: impl Fn(&str) -> bool) {
        self.n += 1;
        let prev = self.current.replace(key.to_string());
        if prev.as_deref() != Some(key) {
            self.before = prev.clone();
        }
        if let Some(p) = prev
            && p != key
            && once(&p)
            && !self.waiting.iter().any(|(k, _)| *k == p)
        {
            self.waiting.push((p, self.n));
        }
        // played again meanwhile: not a one-off any more for now
        self.waiting.retain(|(k, _)| k != key);
    }

    /// The songs to delete now: heard once, `after` songs ago or more, not protected. Those played often or liked since
    /// are taken off the list (kept). `after` 0: nothing (the setting is off).
    pub fn due(&mut self, after: u32, protected: impl Fn(&str) -> bool, once: impl Fn(&str) -> bool) -> Vec<String> {
        if after == 0 {
            self.waiting.clear();
            return Vec::new();
        }
        let mut out = Vec::new();
        let n = self.n;
        self.waiting.retain(|(k, at)| {
            if !once(k) {
                return false;
            }
            // `at` is the song after it: one song already
            if n + 1 >= at + after as u64 && !protected(k) {
                out.push(k.clone());
                return false;
            }
            true
        });
        out
    }
}

// ───────────────────────── files ─────────────────────────

fn secs(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// The songs in the cache folder, their files grouped by name (what comes before the first dot).
pub fn scan(dir: &Path) -> Vec<Entry> {
    let mut map: HashMap<String, Entry> = HashMap::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let now = secs(SystemTime::now());
    for e in rd.flatten() {
        let Ok(m) = e.metadata() else { continue };
        if !m.is_file() {
            continue;
        }
        let file = e.file_name().to_string_lossy().to_string();
        // only what the player writes there
        if !(file.starts_with("yt-") || file.starts_with("sc-")) {
            continue;
        }
        let name = file.split('.').next().unwrap_or("").to_string();
        let mtime = m.modified().map(secs).unwrap_or(0);
        let en = map.entry(name.clone()).or_insert_with(|| Entry { name, files: Vec::new(), len: 0, mtime: 0, busy: false });
        // a download marker less than two hours old: still on its way (an older one was left by a crash)
        if file.ends_with(".downloading") && now.saturating_sub(mtime) < 7200 {
            en.busy = true;
        }
        en.len += m.len();
        en.mtime = en.mtime.max(mtime);
        en.files.push((e.path(), m.len()));
    }
    let mut v: Vec<Entry> = map.into_values().collect();
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v
}

/// Deletes a file only if nobody has it open (the player, yt-dlp, a copy): opened alone, it goes when closed.
pub fn delete_unused(p: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    const DELETE: u32 = 0x0001_0000;
    const FILE_FLAG_DELETE_ON_CLOSE: u32 = 0x0400_0000;
    let f = std::fs::OpenOptions::new().access_mode(DELETE).share_mode(0).custom_flags(FILE_FLAG_DELETE_ON_CLOSE).open(p);
    match f {
        Ok(f) => {
            drop(f);
            !p.exists()
        }
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    }
}

/// Deletes a song's files (the sound first: if it is in use, nothing goes). Returns the bytes freed.
fn delete_entry(e: &Entry) -> u64 {
    let mut files = e.files.clone();
    // sound, then video, then markers
    files.sort_by_key(|(p, _)| {
        let n = p.to_string_lossy();
        if n.ends_with(".downloading") {
            2
        } else if n.contains(".clip.") {
            1
        } else {
            0
        }
    });
    let mut freed = 0;
    for (p, len) in files {
        if !delete_unused(&p) {
            break;
        }
        freed += len;
    }
    freed
}

// ───────────────────────── the worker ─────────────────────────

pub enum Job {
    /// Back under the limit.
    Trim,
    /// These songs heard once (cache names).
    Drop(Vec<String>),
    /// Everything that is not in use.
    Clear,
    /// The other folders that grow with use (covers, animated covers, artists' pages, translations, lyrics), each
    /// back under its limit; what belongs to the person's songs stays.
    Folders(Box<Keep>),
}

/// What the folders' trimming must leave: file names without extension, by folder.
#[derive(Clone, Debug, Default)]
pub struct Keep {
    pub covers: HashSet<String>,
    pub motion: HashSet<String>,
    pub lyrics: HashSet<String>,
}

/// The limit of each folder of the data folder that grows with use (bytes): generous, a library of thousands of songs
/// stays far under them.
pub const FOLDERS: [(&str, u64); 5] =
    [("covers", 1024 << 20), ("motion", 512 << 20), ("artists", 256 << 20), ("translations", 64 << 20), ("lyrics", 128 << 20)];

/// The part of a file name before its first dot ("0123abcd.words.json" → "0123abcd").
fn stem(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().split('.').next().unwrap_or("").to_string()).unwrap_or_default()
}

/// Deletes the oldest files of `dir` (last written first) until it is under `max` bytes, only those `may_go` lets go
/// and nobody has open. Returns the bytes freed.
pub fn trim_dir(dir: &Path, max: u64, may_go: &dyn Fn(&Path) -> bool) -> u64 {
    let Ok(rd) = std::fs::read_dir(dir) else { return 0 };
    let mut files: Vec<(u64, u64, PathBuf)> = rd
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok().filter(|m| m.is_file())?;
            Some((m.modified().map(secs).unwrap_or(0), m.len(), e.path()))
        })
        .collect();
    let mut total: u64 = files.iter().map(|f| f.1).sum();
    if total <= max {
        return 0;
    }
    files.sort();
    let mut freed = 0;
    for (_, len, p) in files {
        if total <= max {
            break;
        }
        if may_go(&p) && delete_unused(&p) {
            total -= len;
            freed += len;
        }
    }
    freed
}

/// Each folder of `FOLDERS` in the data folder `data` back under its limit.
pub fn trim_folders(data: &Path, keep: &Keep) -> u64 {
    trim_folders_to(data, keep, &FOLDERS)
}

fn trim_folders_to(data: &Path, keep: &Keep, limits: &[(&str, u64)]) -> u64 {
    let mut freed = 0;
    for &(name, max) in limits {
        let may_go = |p: &Path| -> bool {
            let s = stem(p);
            match name {
                "covers" => !keep.covers.contains(&s),
                "motion" => !keep.motion.contains(&s),
                // the names chosen and what was learned of the artists stay
                "artists" => p.file_name().is_none_or(|n| n != "memo.json"),
                // the lyrics of the person's songs, and what the person chose or moved, stay; so do the files of
                // versions before 1.3 (read only)
                "lyrics" => {
                    !keep.lyrics.contains(&s)
                        && p.extension().is_some_and(|e| e == "json")
                        && !std::fs::read(p).is_ok_and(|b| crate::lyrics::made_by_person(&b))
                }
                _ => true,
            }
        };
        freed += trim_dir(&data.join(name), max, &may_go);
    }
    freed
}

/// The cache as last measured.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Report {
    pub bytes: u64,
    pub songs: usize,
    /// Freed by the last clearing.
    pub freed: u64,
}

struct State {
    snap: Snapshot,
    report: Option<Report>,
    notify: Option<Box<dyn Fn() + Send>>,
}

static STATE: LazyLock<Mutex<State>> = LazyLock::new(|| Mutex::new(State { snap: Snapshot::default(), report: None, notify: None }));
static WORKER: OnceLock<Mutex<Sender<Job>>> = OnceLock::new();

pub fn dir() -> PathBuf {
    crate::library::data_dir().join("cache")
}

/// What the library says now (sent at each new song).
pub fn update(s: Snapshot) {
    STATE.lock().unwrap().snap = s;
}

/// Called after each run (on the cache's thread): the window repaints.
pub fn on_report(f: impl Fn() + Send + 'static) {
    STATE.lock().unwrap().notify = Some(Box::new(f));
}

/// The size of the cache as last measured (None: not yet).
pub fn report() -> Option<Report> {
    STATE.lock().unwrap().report
}

/// Asks the cache's thread for some work (it never blocks the caller).
pub fn request(job: Job) {
    let tx = WORKER.get_or_init(|| {
        let (tx, rx) = channel::<Job>();
        std::thread::Builder::new()
            .name("cache".into())
            .spawn(move || {
                while let Ok(first) = rx.recv() {
                    // what piled up meanwhile is done in one go
                    let (mut trim, mut clear, mut drops) = (false, false, Vec::new());
                    for j in std::iter::once(first).chain(rx.try_iter()) {
                        match j {
                            Job::Trim => trim = true,
                            Job::Clear => clear = true,
                            Job::Drop(v) => drops.extend(v),
                            Job::Folders(k) => {
                                trim_folders(&crate::library::data_dir(), &k);
                            }
                        }
                    }
                    let snap = STATE.lock().unwrap().snap.clone();
                    let freed = run(&dir(), &snap, trim, clear, &drops);
                    let entries = scan(&dir());
                    let mut st = STATE.lock().unwrap();
                    // (what a clearing freed stays shown until the next one)
                    let freed = if clear { freed } else { st.report.map_or(0, |r| r.freed) };
                    let r = Report {
                        bytes: entries.iter().map(|e| e.len).sum(),
                        songs: entries.iter().filter(|e| e.files.iter().any(|(p, _)| is_sound(p))).count(),
                        freed,
                    };
                    st.report = Some(r);
                    if let Some(n) = &st.notify {
                        n();
                    }
                }
            })
            .expect("cache thread");
        Mutex::new(tx)
    });
    let _ = tx.lock().unwrap().send(job);
}

fn is_sound(p: &Path) -> bool {
    let n = p.to_string_lossy();
    !n.ends_with(".downloading") && !n.contains(".clip.")
}

/// One run: songs heard once, then everything (clearing), then back under the limit. Returns the bytes freed.
pub fn run(dir: &Path, s: &Snapshot, trim: bool, clear: bool, drops: &[String]) -> u64 {
    let entries = scan(dir);
    let mut freed = 0;
    let mut gone: HashSet<String> = HashSet::new();
    for e in &entries {
        let wanted = clear || drops.contains(&e.name);
        if wanted && !e.busy && !s.protect.contains(&e.name) {
            let f = delete_entry(e);
            if f == e.len {
                gone.insert(e.name.clone());
            }
            freed += f;
        }
    }
    if trim || !drops.is_empty() {
        let left: Vec<Entry> = entries.into_iter().filter(|e| !gone.contains(&e.name)).collect();
        let now = secs(SystemTime::now());
        let names = plan(&left, s, now);
        for e in left.iter().filter(|e| names.contains(&e.name)) {
            freed += delete_entry(e);
        }
    }
    freed
}

/// "1.4 GB", "650 MB" ("1,4 Go", "650 Mo" in French).
pub fn size_text(bytes: u64) -> String {
    let fr = crate::i18n::french();
    let mb = bytes as f64 / (1024.0 * 1024.0);
    let s = if mb >= 1000.0 { format!("{:.1} {}", mb / 1024.0, if fr { "Go" } else { "GB" }) } else { format!("{:.0} {}", mb, if fr { "Mo" } else { "MB" }) };
    if fr { s.replace('.', ",") } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 86_400;

    fn entry(name: &str, len: u64, mtime: u64) -> Entry {
        Entry { name: name.into(), files: vec![(PathBuf::from(format!("{name}.m4a")), len)], len, mtime, busy: false }
    }

    /// The folders that grow with use go back under their limit, oldest first, and keep what they must.
    #[test]
    fn grown_folders_are_trimmed_but_keep_what_they_must() {
        let d = std::env::temp_dir().join(format!("plume-music-test-folders-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let covers = d.join("covers");
        std::fs::create_dir_all(&covers).unwrap();
        // ten covers of 1 KB, the first written first
        for i in 0..10 {
            std::fs::write(covers.join(format!("{i:016x}.img")), vec![0u8; 1024]).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let keep = |p: &Path| stem(p) != format!("{:016x}", 0);
        // under the limit: nothing goes
        assert_eq!(trim_dir(&covers, 20 * 1024, &keep), 0);
        // over it: the oldest go first, the one kept stays
        assert_eq!(trim_dir(&covers, 6 * 1024, &keep), 4 * 1024);
        let left: Vec<String> = std::fs::read_dir(&covers).unwrap().flatten().map(|e| stem(&e.path())).collect();
        assert_eq!(left.len(), 6);
        assert!(left.contains(&format!("{:016x}", 0)) && !left.contains(&format!("{:016x}", 1)) && left.contains(&format!("{:016x}", 9)));
        // lyrics: what the person chose, and the memo of the artists, stay whatever the room
        let lyrics = d.join("lyrics");
        let artists = d.join("artists");
        std::fs::create_dir_all(&lyrics).unwrap();
        std::fs::create_dir_all(&artists).unwrap();
        std::fs::write(lyrics.join("aaaa.json"), br#"{"key":"yt:a","pick":"chosen","text":"x"}"#).unwrap();
        std::fs::write(lyrics.join("bbbb.json"), br#"{"key":"yt:b","shift":0.5}"#).unwrap();
        std::fs::write(lyrics.join("cccc.json"), br#"{"key":"yt:c","text":"found"}"#).unwrap();
        std::fs::write(lyrics.join("dddd.json"), br#"{"key":"yt:d","text":"found"}"#).unwrap();
        std::fs::write(lyrics.join("dddd.words.json"), b"{}").unwrap();
        std::fs::write(lyrics.join("eeee.lrc"), b"[00:01.00]x").unwrap();
        std::fs::write(artists.join("memo.json"), b"{}").unwrap();
        std::fs::write(artists.join("UCx.json"), b"{}").unwrap();
        let mut k = Keep::default();
        k.lyrics.insert("dddd".into());
        k.covers.insert(format!("{:016x}", 9));
        let names = |dir: &Path| -> Vec<String> {
            let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            v.sort();
            v
        };
        // the real limits are far above these few bytes: nothing goes
        assert_eq!(trim_folders(&d, &k), 0);
        assert_eq!(names(&lyrics).len(), 6);
        // every limit at 0 bytes: everything that may go goes, and only that
        let zero: Vec<(&str, u64)> = FOLDERS.iter().map(|(n, _)| (*n, 0)).collect();
        assert!(trim_folders_to(&d, &k, &zero) > 0);
        assert_eq!(names(&lyrics), ["aaaa.json", "bbbb.json", "dddd.json", "dddd.words.json", "eeee.lrc"]);
        assert_eq!(names(&artists), ["memo.json"]);
        assert_eq!(names(&covers), [format!("{:016x}.img", 9)]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_often_played_stay() {
        let now = 1000 * DAY;
        let info = |plays, days_ago: u64, liked| Info { plays, last: now - days_ago * DAY, liked, saved: false };
        // played a lot recently > played once today > played a lot long ago; liked counts; downloaded is worth nothing
        let fav = value(Some(&info(20, 2, false)), now, 3);
        let once = value(Some(&info(1, 0, false)), now, 3);
        let old_fav = value(Some(&info(20, 365, false)), now, 3);
        let liked = value(Some(&info(1, 0, true)), now, 3);
        assert!(fav > once && once > old_fav, "{fav} {once} {old_fav}");
        assert!(liked > once);
        assert_eq!(value(Some(&Info { saved: true, ..info(50, 0, true) }), now, 3), -1.0);
        assert_eq!(value(None, now, 3), 0.0);

        let mut s = Snapshot { limit: 300, keep_plays: 3, ..Default::default() };
        s.infos.insert("yt-fav".into(), info(20, 2, false));
        s.infos.insert("yt-once".into(), info(1, 0, false));
        s.infos.insert("yt-old".into(), info(20, 365, false));
        s.infos.insert("yt-saved".into(), Info { saved: true, ..info(9, 0, false) });
        s.infos.insert("yt-playing".into(), info(1, 0, false));
        let e = [
            entry("yt-fav", 100, 5),
            entry("yt-once", 100, 9),
            entry("yt-old", 100, 1),
            entry("yt-saved", 100, 2),
            entry("yt-unknown", 100, 3),
            entry("yt-playing", 100, 4),
        ];
        s.protect.insert("yt-playing".into());
        // 600 bytes for 300: the downloaded copy, the unknown file, then the old favourite go
        assert_eq!(plan(&e, &s, now), vec!["yt-saved", "yt-unknown", "yt-old"]);
        // under the limit, or no limit: nothing
        assert!(plan(&e, &Snapshot { limit: 600, ..s.clone() }, now).is_empty());
        assert!(plan(&e, &Snapshot { limit: 0, ..s.clone() }, now).is_empty());
        // even a tiny limit never takes the protected song or one still downloading
        let mut busy = e.to_vec();
        busy[1].busy = true;
        let all = plan(&busy, &Snapshot { limit: 1, ..s.clone() }, now);
        assert!(!all.contains(&"yt-playing".to_string()) && !all.contains(&"yt-once".to_string()) && all.len() == 4, "{all:?}");
        // equal value: the oldest file first
        let mut s2 = Snapshot { limit: 100, ..Default::default() };
        s2.infos.clear();
        assert_eq!(plan(&[entry("yt-b", 100, 9), entry("yt-a", 100, 5)], &s2, now), vec!["yt-a"]);
    }

    #[test]
    fn heard_once_goes_a_few_songs_later() {
        let once = |k: &str| k.starts_with('o');
        let none = |_: &str| false;
        // after 3 songs
        let mut o = OneOffs::default();
        for k in ["o1", "f1", "f2"] {
            o.started(k, once);
            assert!(o.due(3, none, once).is_empty(), "{k}");
        }
        o.started("f3", once);
        assert_eq!(o.due(3, none, once), vec!["o1"]);
        assert!(o.waiting.is_empty());
        // "right away" (1): the song just heard is still the previous one (protected); it goes at the next song
        let mut o = OneOffs::default();
        o.started("o1", once);
        o.started("o2", once);
        assert!(o.due(1, |k| k == "o1", once).is_empty());
        o.started("o3", once);
        assert_eq!(o.due(1, |k| k == "o2", once), vec!["o1"]);
        // never the protected ones (the next queued, the current): it waits
        let mut o = OneOffs::default();
        for k in ["o1", "a", "b", "c", "d"] {
            o.started(k, once);
        }
        assert!(o.due(2, |k| k == "o1", once).is_empty());
        assert_eq!(o.due(2, none, once), vec!["o1"]);
        // played often or liked meanwhile: kept, off the list
        let mut o = OneOffs::default();
        for k in ["o1", "a", "b", "c"] {
            o.started(k, once);
        }
        assert!(o.due(1, none, |k: &str| k != "o1" && once(k)).is_empty());
        assert!(o.waiting.is_empty());
        // played again before its time: not on the list any more; repeating one song adds nothing
        let mut o = OneOffs::default();
        o.started("o1", once);
        o.started("a", once);
        o.started("o1", once);
        assert!(o.waiting.iter().all(|(k, _)| k != "o1"));
        let mut o = OneOffs::default();
        o.started("o1", once);
        o.started("o1", once);
        assert!(o.waiting.is_empty());
        // the setting off: nothing, and the list empties
        let mut o = OneOffs::default();
        for k in ["o1", "a", "b", "c", "d"] {
            o.started(k, once);
        }
        assert!(o.due(0, none, once).is_empty() && o.waiting.is_empty());
    }

    #[test]
    fn files_in_use_stay() {
        let dir = std::env::temp_dir().join(format!("plume-music-cache-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let w = |n: &str, len: usize| std::fs::write(dir.join(n), vec![1u8; len]).unwrap();
        w("yt-a.m4a", 1000);
        w("yt-a.clip.mp4", 500);
        w("yt-b.m4a", 1000);
        w("yt-c.m4a", 1000);
        w("yt-c.downloading", 0);
        w("mine.mp3", 1000);
        let e = scan(&dir);
        assert_eq!(e.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["yt-a", "yt-b", "yt-c"]);
        assert_eq!(e[0].len, 1500);
        assert!(e[2].busy && !e[0].busy);
        // "b" is open (as the player holds it): clearing keeps it, the downloading one, and files not of the player
        let held = std::fs::File::open(dir.join("yt-b.m4a")).unwrap();
        let s = Snapshot::default();
        let freed = run(&dir, &s, false, true, &[]);
        assert_eq!(freed, 1500);
        assert!(!dir.join("yt-a.m4a").exists() && !dir.join("yt-a.clip.mp4").exists());
        assert!(dir.join("yt-b.m4a").exists() && dir.join("yt-c.m4a").exists() && dir.join("mine.mp3").exists());
        drop(held);
        // protected: stays
        let mut s = Snapshot::default();
        s.protect.insert("yt-b".into());
        assert_eq!(run(&dir, &s, false, false, &["yt-b".into()]), 0);
        assert!(dir.join("yt-b.m4a").exists());
        assert_eq!(run(&dir, &Snapshot::default(), false, false, &["yt-b".into()]), 1000);
        assert!(!dir.join("yt-b.m4a").exists());
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(size_text(650 * 1024 * 1024), "650 MB");
        assert_eq!(size_text(1536 * 1024 * 1024), "1.5 GB");
    }
}
