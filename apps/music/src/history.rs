//! The listening history: one line per song heard (when it started, how many seconds were really heard, the song's
//! key, title and artist), kept in history.tsv next to the library, on this PC. It is sent only where the person switched
//! it on: ListenBrainz (ui/accounts.rs), the Plume account (ui/account.rs).
//! Lines are only added at the end; a line cut by a crash is skipped, and the file keeps the last `KEEP` songs.

use crate::library::data_dir;
use std::{
    collections::HashMap,
    fs,
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

/// Songs kept (about ten years of listening for most people, 8 to 12 MB).
pub const KEEP: usize = 100_000;
/// Past this size the file is cut back to the last `KEEP` songs before the next one is added.
const MAX_BYTES: u64 = 16 * 1024 * 1024;
/// A title or an artist longer than this is cut (one odd tag must not swell the file).
const FIELD: usize = 200;

/// One song heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Play {
    /// When it started (seconds since 1970, UTC).
    pub at: u64,
    /// Seconds really heard (pauses not counted).
    pub heard: u32,
    /// Its place in `History::songs`.
    pub song: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Song {
    pub key: String,
    pub title: String,
    pub artist: String,
}

#[derive(Default)]
pub struct History {
    /// Oldest first.
    pub plays: Vec<Play>,
    pub songs: Vec<Song>,
    index: HashMap<String, u32>,
    path: PathBuf,
    keep: usize,
    max_bytes: u64,
    /// history.tsv was there but could not be read (another program held it): this session only adds its lines at
    /// the end, it never writes the file again from what it has in memory (that would drop every song before it).
    frozen: bool,
}

fn clean(s: &str, most: usize) -> String {
    s.chars().map(|c| if c == '\t' || c.is_control() { ' ' } else { c }).take(most).collect::<String>().trim().to_string()
}

/// A song's key, whole: it holds the path of a file, and two long paths can begin alike.
fn whole(key: &str) -> String {
    clean(key, usize::MAX)
}

/// One line of the file: "at \t heard \t key \t title \t artist".
fn line(at: u64, heard: u32, key: &str, title: &str, artist: &str) -> String {
    format!("{at}\t{heard}\t{}\t{}\t{}\n", whole(key), clean(title, FIELD), clean(artist, FIELD))
}

fn parse(l: &str) -> Option<(u64, u32, &str, &str, &str)> {
    let mut f = l.splitn(5, '\t');
    let at: u64 = f.next()?.parse().ok()?;
    let heard: u32 = f.next()?.parse().ok()?;
    let key = f.next()?;
    let title = f.next()?;
    let artist = f.next()?;
    // (a year 2001 or later, under a day heard, a key: anything else is not a line of ours)
    (at >= 1_000_000_000 && heard <= 86_400 && !key.is_empty()).then_some((at, heard, key, title, artist))
}

impl History {
    pub fn file() -> PathBuf {
        data_dir().join("history.tsv")
    }

    pub fn load() -> History {
        Self::load_from(&Self::file(), KEEP, MAX_BYTES)
    }

    /// Reads a history file (none: an empty history). Lines that do not read are skipped, and so is a last line
    /// without its end (written when the PC stopped). Too long: cut back to the last `keep` songs, for good.
    pub fn load_from(path: &Path, keep: usize, max_bytes: u64) -> History {
        let mut h = History { path: path.to_path_buf(), keep, max_bytes, ..Default::default() };
        // (a file held by another program a moment, a backup or an antivirus: a few tries, as for the library)
        let mut tries = 0;
        let bytes = loop {
            match fs::read(path) {
                Ok(b) => break b,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => break Vec::new(),
                Err(_) if tries < 4 => {
                    tries += 1;
                    std::thread::sleep(std::time::Duration::from_millis(150));
                }
                Err(_) => {
                    h.frozen = true;
                    return h;
                }
            }
        };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let mut lines: Vec<&str> = text.split('\n').collect();
        // after the last '\n' there is "" (a whole file) or a line cut in the middle
        lines.pop();
        for l in lines {
            if let Some((at, heard, key, title, artist)) = parse(l.trim_end_matches('\r')) {
                h.push(at, heard, key, title, artist);
            }
        }
        if h.plays.len() > keep + keep / 10 {
            h.trim();
            h.rewrite();
        }
        h
    }

    fn push(&mut self, at: u64, heard: u32, key: &str, title: &str, artist: &str) {
        let song = match self.index.get(key) {
            Some(i) => {
                // the newest title and artist win (a song renamed by its tags)
                let s = &mut self.songs[*i as usize];
                if !title.is_empty() {
                    s.title = title.to_string();
                }
                if !artist.is_empty() {
                    s.artist = artist.to_string();
                }
                *i
            }
            None => {
                let i = self.songs.len() as u32;
                self.songs.push(Song { key: key.to_string(), title: title.to_string(), artist: artist.to_string() });
                self.index.insert(key.to_string(), i);
                i
            }
        };
        self.plays.push(Play { at, heard, song });
    }

    /// Only the last `keep` songs heard.
    fn trim(&mut self) {
        if self.plays.len() > self.keep {
            let cut = self.plays.len() - self.keep;
            self.plays.drain(..cut);
        }
    }

    /// The file written again from what is in memory (through a temporary file: never half a history).
    fn rewrite(&self) {
        if let Some(dir) = self.path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        let mut out = String::with_capacity(self.plays.len() * 80);
        for p in &self.plays {
            let s = &self.songs[p.song as usize];
            out.push_str(&line(p.at, p.heard, &s.key, &s.title, &s.artist));
        }
        let tmp = self.path.with_extension("tmp");
        if fs::write(&tmp, out).is_ok() {
            let _ = fs::rename(&tmp, &self.path);
        }
    }

    /// A song heard: in memory, and one line at the end of the file.
    pub fn add(&mut self, at: u64, heard: u32, key: &str, title: &str, artist: &str) {
        let (key, title, artist) = (whole(key), clean(title, FIELD), clean(artist, FIELD));
        if key.is_empty() {
            return;
        }
        self.push(at, heard, &key, &title, &artist);
        let size = fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0);
        if !self.frozen && (size > self.max_bytes || self.plays.len() > self.keep + self.keep / 10) {
            self.trim();
            self.rewrite();
            return;
        }
        let _ = append(&self.path, &line(at, heard, &key, &title, &artist));
    }

    /// Songs heard elsewhere (when, how many seconds, key, title, artist; oldest first), put at their place in time.
    /// Those already here (the same song within a minute) are left out. Returns how many came in.
    pub fn bring(&mut self, heard: Vec<(u64, u32, String, String, String)>) -> usize {
        if self.frozen {
            return 0;
        }
        let have: std::collections::HashSet<(u32, u64)> =
            self.plays.iter().flat_map(|p| [(p.song, p.at / 60), (p.song, p.at / 60 + 1), (p.song, (p.at / 60).saturating_sub(1))]).collect();
        let before = self.plays.len();
        for (at, secs, key, title, artist) in heard {
            let (key, title, artist) = (whole(&key), clean(&title, FIELD), clean(&artist, FIELD));
            // (only what `parse` reads back)
            if key.is_empty() || at < 1_000_000_000 || secs > 86_400 || self.index.get(&key).is_some_and(|i| have.contains(&(*i, at / 60))) {
                continue;
            }
            self.push(at, secs, &key, &title, &artist);
        }
        let new = self.plays.len() - before;
        if new > 0 {
            self.plays.sort_by_key(|p| p.at);
            self.trim();
            self.rewrite();
        }
        new
    }

    /// Everything forgotten, the file deleted. False: another program holds it, and nothing was forgotten.
    pub fn erase(&mut self) -> bool {
        // (the history last: when it says no, nothing of it is gone)
        if ![self.path.with_extension("tmp"), self.path.clone()].iter().all(|p| emptied(p)) {
            return false;
        }
        self.plays.clear();
        self.songs.clear();
        self.index.clear();
        // (nothing left to keep: the file is this session's again)
        self.frozen = false;
        true
    }

    /// These songs have another key (old to new: their files were moved): what was heard of them follows.
    pub fn rekey(&mut self, moved: &HashMap<String, String>) {
        let mut any = false;
        for (from, to) in moved {
            let (from, to) = (whole(from), whole(to));
            let Some(i) = self.index.remove(&from) else { continue };
            any = true;
            match self.index.get(&to).copied() {
                // (heard under both: one song from now on)
                Some(n) => self.plays.iter_mut().filter(|p| p.song == i).for_each(|p| p.song = n),
                None => {
                    self.songs[i as usize].key.clone_from(&to);
                    self.index.insert(to, i);
                }
            }
        }
        if any && !self.frozen {
            self.rewrite();
        }
    }

    /// Versions before 2.3.1 cut a file's key: whole again when one song only of the library (`known`) begins with it.
    pub fn complete<'a>(&mut self, known: impl Iterator<Item = &'a String> + Clone) {
        let cut: Vec<String> = self.songs.iter().map(|s| &s.key).filter(|k| k.starts_with("f:") && k.chars().count() == FIELD).cloned().collect();
        let whole = |c: String| {
            let mut like = known.clone().filter(|k| k.starts_with(&c));
            match (like.next(), like.next()) {
                (Some(k), None) if *k != c => Some((c, k.clone())),
                _ => None,
            }
        };
        self.rekey(&cut.into_iter().filter_map(whole).collect());
    }

    pub fn song(&self, p: &Play) -> &Song {
        &self.songs[p.song as usize]
    }
}

/// The file is not there any more, or is empty when it cannot be deleted. A few tries, as to read it: another program
/// holds it a moment. (Under half a second: the window waits.)
fn emptied(p: &Path) -> bool {
    for n in 0..4 {
        if n > 0 {
            std::thread::sleep(std::time::Duration::from_millis(120));
        }
        match fs::remove_file(p) {
            Ok(()) => return true,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return true,
            Err(_) => {}
        }
        if fs::OpenOptions::new().write(true).truncate(true).open(p).is_ok() {
            return true;
        }
    }
    false
}

/// Adds a line at the end of the file; a last line left without its end gets one first, so the new line stays whole.
fn append(path: &Path, l: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let mut f = fs::OpenOptions::new().read(true).append(true).create(true).open(path)?;
    let len = f.metadata()?.len();
    let mut out = String::new();
    if len > 0 {
        let mut last = [0u8; 1];
        f.seek(SeekFrom::Start(len - 1))?;
        f.read_exact(&mut last)?;
        if last[0] != b'\n' {
            out.push('\n');
        }
    }
    out.push_str(l);
    f.write_all(out.as_bytes())
}

// ───────────────────────── the time of day where the PC is ─────────────────────────

/// Seconds to add to a UTC time to get the PC's local time at that moment (Windows' rules, summer time included).
pub fn local_offset(at: u64) -> i64 {
    use std::cell::RefCell;
    use windows::Win32::{
        Foundation::{FILETIME, SYSTEMTIME},
        System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
    };
    thread_local! {
        // by the hour: the offset only changes twice a year
        static SEEN: RefCell<HashMap<u64, i64>> = RefCell::new(HashMap::new());
    }
    let hour = at / 3600;
    if let Some(o) = SEEN.with(|s| s.borrow().get(&hour).copied()) {
        return o;
    }
    let t = (hour * 3600 + 11_644_473_600) * 10_000_000;
    let ft = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    let off = unsafe {
        if FileTimeToSystemTime(&ft, &mut utc).is_ok() && SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).is_ok() {
            let days = crate::recap::days_from_civil(local.wYear as i64, local.wMonth as u32, local.wDay as u32);
            days * 86_400 + local.wHour as i64 * 3600 + local.wMinute as i64 * 60 + local.wSecond as i64 - (hour * 3600) as i64
        } else {
            0
        }
    };
    SEEN.with(|s| {
        let mut s = s.borrow_mut();
        if s.len() > 50_000 {
            s.clear();
        }
        s.insert(hour, off);
    });
    off
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plume-music-history-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    const T: u64 = 1_780_000_000;

    #[test]
    fn append_and_reload() {
        let d = dir("reload");
        let f = d.join("history.tsv");
        let mut h = History::load_from(&f, 1000, 1 << 20);
        assert!(h.plays.is_empty());
        h.add(T, 200, "yt:a", "Paper\tCrowns", "Dee Ombre");
        h.add(T + 300, 12, "yt:b", "Tin Halo", "Dee Ombre");
        h.add(T + 600, 180, "yt:a", "Paper Crowns (Live)", "Dee Ombre");
        assert_eq!(h.plays.len(), 3);
        assert_eq!(h.songs.len(), 2);
        let again = History::load_from(&f, 1000, 1 << 20);
        assert_eq!(again.plays, h.plays);
        // a tab in a title never breaks a line; the newest title wins
        assert_eq!(again.song(&again.plays[0]).title, "Paper Crowns (Live)");
        assert_eq!(again.song(&again.plays[1]), &Song { key: "yt:b".into(), title: "Tin Halo".into(), artist: "Dee Ombre".into() });
        let text = fs::read_to_string(&f).unwrap();
        assert_eq!(text.lines().count(), 3);
        assert!(text.starts_with(&format!("{T}\t200\tyt:a\tPaper Crowns\tDee Ombre\n")));
        // erased: nothing left, not even the file
        let mut again = again;
        fs::write(d.join("history.tmp"), b"left by a rename that was refused").unwrap();
        assert!(again.erase() && again.plays.is_empty() && !f.exists() && !d.join("history.tmp").exists());
        assert!(again.erase(), "nothing there: a success");
        assert!(History::load_from(&f, 1000, 1 << 20).plays.is_empty());
    }

    /// What was heard elsewhere takes its place in time, once, and is still there at the next start.
    #[test]
    fn heard_elsewhere() {
        let d = dir("bring");
        let f = d.join("history.tsv");
        let mut h = History::load_from(&f, 1000, 1 << 20);
        h.add(T + 600, 180, "yt:a", "Paper Crowns", "Dee Ombre");
        let song = |at: u64, key: &str| (at, 200u32, key.to_string(), "Tin Halo".to_string(), "Dee Ombre".to_string());
        assert_eq!(h.bring(vec![song(T, "in:1"), song(T + 300, "in:2")]), 2);
        assert_eq!(h.plays.iter().map(|p| p.at).collect::<Vec<_>>(), [T, T + 300, T + 600]);
        // the same file again, the same minute, a date that is none: nothing more
        assert_eq!(h.bring(vec![song(T, "in:1"), song(T + 330, "in:2"), song(T + 620, "yt:a"), song(12, "in:3")]), 0);
        // the same song another day is another time it was heard
        assert_eq!(h.bring(vec![song(T + 86_400, "in:1")]), 1);
        let again = History::load_from(&f, 1000, 1 << 20);
        let told = |h: &History| h.plays.iter().map(|p| (p.at, p.heard, h.song(p).key.clone())).collect::<Vec<_>>();
        assert_eq!(told(&again), told(&h));
        assert_eq!(told(&h)[3], (T + 86_400, 200, "in:1".to_string()));
        let _ = fs::remove_dir_all(&d);
    }

    /// "Listening history erased" is only said when it is: a file held by another program would come back.
    #[test]
    fn erased_or_not_at_all() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = dir("erase");
        let f = d.join("history.tsv");
        let mut h = History::load_from(&f, 1000, 1 << 20);
        h.add(T, 200, "yt:a", "A", "B");
        // held against writing and deleting
        let held = fs::OpenOptions::new().read(true).share_mode(1).open(&f).unwrap();
        assert!(!h.erase());
        assert_eq!(h.plays.len(), 1, "still in memory");
        drop(held);
        // held against deleting alone: emptied
        let held = fs::OpenOptions::new().read(true).share_mode(3).open(&f).unwrap();
        assert!(h.erase() && h.plays.is_empty());
        drop(held);
        assert!(History::load_from(&f, 1000, 1 << 20).plays.is_empty());
    }

    /// Two files deep in folders of the same long name are two songs.
    #[test]
    fn a_long_path_is_kept_whole() {
        let d = dir("long");
        let f = d.join("history.tsv");
        let key = |n: &str| format!("f:C:\\Music\\{}\\{n}.mp3", "a very long album name ".repeat(12));
        let mut h = History::load_from(&f, 1000, 1 << 20);
        h.add(T, 200, &key("one"), "One", "B");
        h.add(T + 300, 200, &key("two"), &"t".repeat(900), "B");
        let again = History::load_from(&f, 1000, 1 << 20);
        for h in [&h, &again] {
            assert_eq!(h.songs.iter().map(|s| s.key.clone()).collect::<Vec<_>>(), [key("one"), key("two")]);
            assert_eq!(h.songs[1].title.len(), FIELD);
        }
        // written by an older version, cut: found again when one song only can be it
        let cut: String = key("one").chars().take(FIELD).collect();
        fs::write(&f, format!("{T}\t200\t{cut}\tOne\tB\n")).unwrap();
        let mut h = History::load_from(&f, 1000, 1 << 20);
        h.complete([key("one"), key("two")].iter());
        assert_eq!(h.songs[0].key, cut);
        h.complete([key("one"), "f:other".into(), "yt:a".into()].iter());
        assert_eq!(History::load_from(&f, 1000, 1 << 20).songs[0].key, key("one"));
    }

    /// A file moved keeps what was heard of it, on the disk too.
    #[test]
    fn a_song_moved_keeps_its_plays() {
        let d = dir("rekey");
        let f = d.join("history.tsv");
        let mut h = History::load_from(&f, 1000, 1 << 20);
        for (i, k) in ["f:a", "f:b", "f:a", "f:c"].iter().enumerate() {
            h.add(T + i as u64 * 300, 200, k, k, "B");
        }
        h.rekey(&HashMap::from([("f:a".into(), "f:z".into()), ("f:b".into(), "f:c".into()), ("f:none".into(), "f:x".into())]));
        let again = History::load_from(&f, 1000, 1 << 20);
        for h in [&h, &again] {
            assert_eq!(h.plays.iter().map(|p| h.song(p).key.as_str()).collect::<Vec<_>>(), ["f:z", "f:c", "f:z", "f:c"]);
        }
    }

    #[test]
    fn a_damaged_line_is_skipped() {
        let d = dir("damaged");
        let f = d.join("history.tsv");
        // a good line, rubbish, a line with a missing field, a good line, then a line cut by a crash (no end)
        fs::write(&f, format!("{T}\t200\tyt:a\tA\tB\nnot a line at all\n{T}\t20\tyt:x\tno artist field\n{}\t30\tyt:c\tC\tD\n{}\t4", T + 10, T + 20)).unwrap();
        let mut h = History::load_from(&f, 1000, 1 << 20);
        assert_eq!(h.plays.len(), 2);
        assert_eq!(h.song(&h.plays[1]).key, "yt:c");
        // the next line is written whole, on a line of its own
        h.add(T + 30, 99, "yt:e", "E", "F");
        let again = History::load_from(&f, 1000, 1 << 20);
        assert_eq!(again.plays.len(), 3);
        assert_eq!(again.plays[2], Play { at: T + 30, heard: 99, song: again.plays[2].song });
        assert_eq!(again.song(&again.plays[2]).title, "E");
        // a time from before 2001 or a day-long "heard" is not ours either
        fs::write(&f, format!("12\t200\tyt:a\tA\tB\n{T}\t99999\tyt:a\tA\tB\n{T}\t1\t\tA\tB\n")).unwrap();
        assert!(History::load_from(&f, 1000, 1 << 20).plays.is_empty());
    }

    #[test]
    fn bounded() {
        let d = dir("bound");
        let f = d.join("history.tsv");
        let mut h = History::load_from(&f, 50, 1 << 20);
        for i in 0..200u64 {
            h.add(T + i * 60, 100, &format!("yt:{}", i % 7), "Song", "Band");
        }
        // never more than the bound and a tenth in memory or in the file, and always the newest ones
        assert!(h.plays.len() <= 55, "{}", h.plays.len());
        assert_eq!(h.plays.last().unwrap().at, T + 199 * 60);
        let again = History::load_from(&f, 50, 1 << 20);
        assert!(again.plays.len() <= 55 && again.plays.len() >= 50);
        assert_eq!(again.plays.last().unwrap().at, T + 199 * 60);
        // a file grown past the bound (an older version, another PC): cut back when read
        let big: String = (0..300u64).map(|i| line(T + i, 100, "yt:z", "Z", "Y")).collect();
        fs::write(&f, big).unwrap();
        let cut = History::load_from(&f, 50, 1 << 20);
        assert_eq!(cut.plays.len(), 50);
        assert_eq!(cut.plays[0].at, T + 250);
        assert_eq!(fs::read_to_string(&f).unwrap().lines().count(), 50);
        // too many bytes: cut back too
        let mut h = History::load_from(&f, 50, 1_000);
        h.add(T + 999, 1, "yt:q", &"x".repeat(150), "Y");
        let text = fs::read_to_string(&f).unwrap();
        assert_eq!(text.lines().count(), 50);
        assert!(text.ends_with(&format!("{}\t1\tyt:q\t{}\tY\n", T + 999, "x".repeat(150))));
    }

    /// A history another program held when it was read (a backup, an antivirus) is never replaced by the few songs of
    /// this session, even when the file is past its size and would be written again.
    #[test]
    fn a_history_held_by_another_program_is_not_written_over() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = dir("held");
        let f = d.join("history.tsv");
        let old: String = (0..40u64).map(|i| line(T + i * 60, 100, &format!("yt:old{i}"), "Old Song", "Band")).collect();
        fs::write(&f, &old).unwrap();
        let held = fs::OpenOptions::new().read(true).share_mode(0).open(&f).unwrap();
        // (a small bound: the next song would write the whole file again)
        let mut h = History::load_from(&f, 50, 1_000);
        drop(held);
        assert!(h.plays.is_empty(), "nothing could be read");
        h.add(T + 9_000, 120, "yt:new", "New Song", "Band");
        let text = fs::read_to_string(&f).unwrap();
        assert!(text.starts_with(&old), "the 40 songs heard before are still there: {} lines", text.lines().count());
        assert!(text.ends_with(&line(T + 9_000, 120, "yt:new", "New Song", "Band")), "and the new one follows them");
        // erased on purpose: gone, even then
        h.erase();
        assert!(!f.exists());
    }

    /// 50,000 songs: read in well under a second, about 4 MB.
    #[test]
    fn fifty_thousand() {
        let d = dir("big");
        let f = d.join("history.tsv");
        let big: String =
            (0..50_000u64).map(|i| line(T + i * 200, 180, &format!("yt:song{:05}", i % 3000), &format!("Song number {}", i % 3000), "Some Band")).collect();
        fs::write(&f, &big).unwrap();
        let t0 = std::time::Instant::now();
        let h = History::load_from(&f, KEEP, MAX_BYTES);
        assert_eq!(h.plays.len(), 50_000);
        assert_eq!(h.songs.len(), 3000);
        assert!(t0.elapsed().as_secs_f32() < 2.0, "{:?}", t0.elapsed());
        assert!(big.len() < 5_000_000);
    }

    #[test]
    fn local_time_is_a_whole_number_of_quarter_hours() {
        let o = local_offset(T);
        assert_eq!(o % 900, 0);
        assert!(o.abs() <= 14 * 3600);
    }
}
