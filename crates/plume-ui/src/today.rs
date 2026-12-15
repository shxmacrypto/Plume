//! Today: what an app has to say right now, for the "Today" page of Plume Suite.
//!
//! The contract is one small file, `today.json`, in the app's own data folder (`%LOCALAPPDATA%\Plume\<App>\`, or
//! the folder its test variable gives). The app writes it with [`publish`] when what it says changes (a song
//! starts, a backup ends, a file comes in), never on a timer, and [`publish`] with no lines removes it. The hub reads
//! it with [`read`] while its Today page shows.
//!
//! - **One file, a few lines, in order of preference.** The hub shows the first line that still holds: a "running"
//!   line first (it needs the app alive), then what stays true after the app closed (the last result).
//! - **Data, not words.** A line carries a [`Kind`] and the person's own texts as they are (a song title, an event's
//!   name, a file name, a device name). Words such as "Next event" or "5 min ago" are chosen by the hub from the kind
//!   and the moments, in the hub's language, so the page speaks one language whatever language each app was opened in.
//! - **A stale file must not lie.** The file holds the writer's process id and when it was written: a line whose kind
//!   [needs the app alive](Kind::live) is dropped (or, for music, shown as "last played") when that process is gone.
//!   Lines also carry their own end (`until`): an event that ended, a song that should have ended.
//! - **Cheap.** [`publish`] compares with what it wrote last and writes nothing when nothing changed; a change of the
//!   progress alone is written at most every [`PROGRESS_EVERY`] seconds. Written to a temporary file, then renamed:
//!   the hub never reads half a file.
//! - **The click.** `arg` is what the hub passes to the app when its line is clicked: only one of the app's existing
//!   command-line arguments that opens something (a project file), never a switch: the hub refuses anything that
//!   starts with `-` or `/`.
//!
//! **Privacy rule.** A line never holds a secret: no password, no vault entry, nothing about Plume Passwords at all,
//! no mail subject or sender, no clipboard content, no message text. Counts, and the names of the person's own songs,
//! events, files, projects and devices only. The file stays on this PC; nothing of it goes online.

use serde_json::{Map, Value, json};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Mutex,
    time::Instant,
};

/// The file's name in the app's data folder.
pub const FILE: &str = "today.json";
/// The version of the file's shape: a file of another version is ignored.
pub const VERSION: u64 = 1;
/// A change of the progress alone is written at most this often (seconds).
pub const PROGRESS_EVERY: u64 = 15;
/// Longest text kept from a file (characters), and longest argument.
const MAX_TEXT: usize = 160;
const MAX_ARG: usize = 1024;
/// Largest file read (bytes): anything bigger is not a Today file.
const MAX_FILE: u64 = 64 * 1024;

/// What a line is about: the hub chooses the words and the picture from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A song playing: `title`, `text` = artist, `at` = when it started, `until` = when it should end.
    MusicPlaying,
    /// A song paused: `title`, `text` = artist, `at` = when it was paused.
    MusicPaused,
    /// The last song played: `title`, `text` = artist, `at` = when it stopped.
    MusicPlayed,
    /// An event today or tomorrow: `title`, `at` = start, `until` = end, `all_day`, `due` = when its reminder rings.
    CalendarEvent,
    /// A backup running: `title` = the plan's name, `progress`.
    BackupRunning,
    /// The last backup: `title` = the plan's name, `at` = when, `ok`, `next` = the next one planned.
    BackupDone,
    /// Unread mail in the inboxes kept on this PC: `n`.
    MailUnread,
    /// The last file received: `title` = its name, `text` = the device, `at` = when.
    DropReceived,
    /// A device connected to this PC: `title` = its name, `at` = since when.
    ViewerConnected,
    /// Tabs whose text is not saved in a file yet: `n`.
    NotepadUnsaved,
    /// A video export running: `title` = the project, `progress`, `at` = when it started.
    CutExporting,
    /// The last export: `title` = the file, `at` = when, `ok`, `arg` = the project to open.
    CutExported,
    /// A conversion running: `title` = the file, `progress`, `n` = files waiting after it.
    ConvertRunning,
    /// The last conversion: `title` = the file made, `at` = when, `ok`.
    ConvertDone,
}

const KINDS: [(Kind, &str); 14] = [
    (Kind::MusicPlaying, "music.playing"),
    (Kind::MusicPaused, "music.paused"),
    (Kind::MusicPlayed, "music.played"),
    (Kind::CalendarEvent, "calendar.event"),
    (Kind::BackupRunning, "backup.running"),
    (Kind::BackupDone, "backup.done"),
    (Kind::MailUnread, "mail.unread"),
    (Kind::DropReceived, "drop.received"),
    (Kind::ViewerConnected, "viewer.connected"),
    (Kind::NotepadUnsaved, "notepad.unsaved"),
    (Kind::CutExporting, "cut.exporting"),
    (Kind::CutExported, "cut.exported"),
    (Kind::ConvertRunning, "convert.running"),
    (Kind::ConvertDone, "convert.done"),
];

impl Kind {
    pub fn name(self) -> &'static str {
        KINDS.iter().find(|(k, _)| *k == self).map_or("", |(_, n)| n)
    }
    pub fn from_name(s: &str) -> Option<Kind> {
        KINDS.iter().find(|(_, n)| *n == s).map(|(k, _)| *k)
    }
    /// The line is only true while the app that wrote it runs.
    pub fn live(self) -> bool {
        matches!(self, Kind::MusicPlaying | Kind::MusicPaused | Kind::BackupRunning | Kind::ViewerConnected | Kind::CutExporting | Kind::ConvertRunning)
    }
}

/// One line of an app.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub kind: Kind,
    pub title: String,
    pub text: String,
    /// The moment of the line (Unix seconds): a start, an end, when it happened.
    pub at: Option<i64>,
    /// When the line stops holding as written (Unix seconds).
    pub until: Option<i64>,
    /// A reminder's moment (Unix seconds).
    pub due: Option<i64>,
    /// The next time something is planned (Unix seconds).
    pub next: Option<i64>,
    pub all_day: bool,
    pub ok: Option<bool>,
    pub n: Option<u64>,
    /// 0 to 1.
    pub progress: Option<f32>,
    /// Passed to the app when the line is clicked (an existing argument of its command line, never a switch).
    pub arg: Option<String>,
}

impl Line {
    pub fn new(kind: Kind) -> Line {
        Line {
            kind,
            title: String::new(),
            text: String::new(),
            at: None,
            until: None,
            due: None,
            next: None,
            all_day: false,
            ok: None,
            n: None,
            progress: None,
            arg: None,
        }
    }
    pub fn title(mut self, s: &str) -> Line {
        self.title = clean(s, MAX_TEXT);
        self
    }
    pub fn text(mut self, s: &str) -> Line {
        self.text = clean(s, MAX_TEXT);
        self
    }
    pub fn at(mut self, t: i64) -> Line {
        self.at = Some(t);
        self
    }
    pub fn until(mut self, t: i64) -> Line {
        self.until = Some(t);
        self
    }
    pub fn due(mut self, t: i64) -> Line {
        self.due = Some(t);
        self
    }
    pub fn next(mut self, t: i64) -> Line {
        self.next = Some(t);
        self
    }
    pub fn all_day(mut self, b: bool) -> Line {
        self.all_day = b;
        self
    }
    pub fn ok(mut self, b: bool) -> Line {
        self.ok = Some(b);
        self
    }
    pub fn n(mut self, n: u64) -> Line {
        self.n = Some(n);
        self
    }
    pub fn progress(mut self, p: f64) -> Line {
        self.progress = p.is_finite().then(|| p.clamp(0.0, 1.0) as f32);
        self
    }
    pub fn arg(mut self, s: &str) -> Line {
        self.arg = Some(clean(s, MAX_ARG)).filter(|a| !a.is_empty());
        self
    }

    fn to_json(&self) -> Value {
        let mut m = Map::new();
        m.insert("kind".into(), self.kind.name().into());
        if !self.title.is_empty() {
            m.insert("title".into(), self.title.clone().into());
        }
        if !self.text.is_empty() {
            m.insert("text".into(), self.text.clone().into());
        }
        for (k, v) in [("at", self.at), ("until", self.until), ("due", self.due), ("next", self.next)] {
            if let Some(v) = v {
                m.insert(k.into(), v.into());
            }
        }
        if self.all_day {
            m.insert("all_day".into(), true.into());
        }
        if let Some(b) = self.ok {
            m.insert("ok".into(), b.into());
        }
        if let Some(n) = self.n {
            m.insert("n".into(), n.into());
        }
        if let Some(p) = self.progress {
            // two decimals: a file that says the same thing is the same file
            m.insert("progress".into(), ((p as f64 * 100.0).round() / 100.0).into());
        }
        if let Some(a) = &self.arg {
            m.insert("arg".into(), a.clone().into());
        }
        Value::Object(m)
    }

    fn from_json(v: &Value) -> Option<Line> {
        let kind = Kind::from_name(v.get("kind")?.as_str()?)?;
        let text = |k: &str, max: usize| v.get(k).and_then(Value::as_str).map(|s| clean(s, max)).unwrap_or_default();
        let time = |k: &str| v.get(k).and_then(Value::as_i64);
        Some(Line {
            kind,
            title: text("title", MAX_TEXT),
            text: text("text", MAX_TEXT),
            at: time("at"),
            until: time("until"),
            due: time("due"),
            next: time("next"),
            all_day: v.get("all_day").and_then(Value::as_bool).unwrap_or(false),
            ok: v.get("ok").and_then(Value::as_bool),
            n: v.get("n").and_then(Value::as_u64),
            progress: v.get("progress").and_then(Value::as_f64).filter(|p| p.is_finite()).map(|p| p.clamp(0.0, 1.0) as f32),
            arg: Some(text("arg", MAX_ARG)).filter(|a| !a.is_empty()),
        })
    }
}

/// What a `today.json` holds: the writer's process, when it was written, its lines in order of preference.
#[derive(Clone, Debug, PartialEq)]
pub struct Today {
    pub pid: u32,
    pub written: i64,
    pub lines: Vec<Line>,
}

/// One line of text, without control characters, at most `max` characters.
fn clean(s: &str, max: usize) -> String {
    let mut out: Vec<char> = s.chars().map(|c| if c.is_control() { ' ' } else { c }).take(max + 1).collect();
    if out.len() > max {
        // the cut goes before the whole letter or emoji it would split: a sign that goes on the one before it
        // (accent, skin tone, emoji variant), a join (U+200D), or the second letter of a flag
        let mut keep = max.saturating_sub(1);
        while keep > 0 {
            let (last, next) = (out[keep - 1], out[keep]);
            let flag = |c: char| ('\u{1F1E6}'..='\u{1F1FF}').contains(&c);
            let split_flag = flag(last) && flag(next) && out[..keep].iter().rev().take_while(|&&c| flag(c)).count() % 2 == 1;
            if !(goes_on_previous(next) || last == '\u{200D}' || split_flag) {
                break;
            }
            keep -= 1;
        }
        out.truncate(keep);
        if max > 0 {
            out.push('…');
        }
    }
    out.into_iter().collect::<String>().trim().to_string()
}

/// A character drawn with the one before it: combining accents (also the Japanese voicing marks), variation
/// selectors, skin tones, the keycap and tag signs of emojis.
fn goes_on_previous(c: char) -> bool {
    matches!(c,
        '\u{0300}'..='\u{036F}' | '\u{1AB0}'..='\u{1AFF}' | '\u{1DC0}'..='\u{1DFF}' | '\u{20D0}'..='\u{20FF}'
        | '\u{FE00}'..='\u{FE0F}' | '\u{FE20}'..='\u{FE2F}' | '\u{3099}'..='\u{309A}' | '\u{200D}'
        | '\u{1F3FB}'..='\u{1F3FF}' | '\u{E0020}'..='\u{E007F}' | '\u{E0100}'..='\u{E01EF}')
}

/// Now, in Unix seconds.
pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// The file of an app whose data folder is `dir`.
pub fn path(dir: &Path) -> PathBuf {
    dir.join(FILE)
}

/// What the last [`publish`] of each folder wrote (the lines, without the process and the time), and when.
static LAST: Mutex<Option<HashMap<PathBuf, (Value, Instant)>>> = Mutex::new(None);
/// The key of the last [`publish_keyed`] of each folder.
static KEYS: Mutex<Option<HashMap<PathBuf, String>>> = Mutex::new(None);

/// What `lines` would write, and whether it differs from `before` only by the progress of its lines.
fn only_progress(a: &Value, b: &Value) -> bool {
    let strip = |v: &Value| {
        let mut v = v.clone();
        if let Some(list) = v.as_array_mut() {
            for l in list {
                if let Some(m) = l.as_object_mut() {
                    m.remove("progress");
                }
            }
        }
        v
    };
    a != b && strip(a) == strip(b)
}

/// Says what the app has to say now (the lines in order of preference; none: removes the file). Writes only when it
/// changed since the last call for this folder; a change of the progress alone at most every [`PROGRESS_EVERY`] s.
/// Returns true when the file was written or removed.
pub fn publish(dir: &Path, lines: &[Line]) -> bool {
    write_lines(dir, lines).unwrap_or(false)
}

/// [`publish`], telling "nothing to write" (`Ok(false)`) from a write that failed (`Err`).
fn write_lines(dir: &Path, lines: &[Line]) -> Result<bool, ()> {
    let body = Value::Array(lines.iter().map(Line::to_json).collect());
    let file = path(dir);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let map = last.get_or_insert_with(HashMap::new);
    if let Some((before, at)) = map.get(&file) {
        if *before == body {
            return Ok(false);
        }
        if only_progress(before, &body) && at.elapsed().as_secs() < PROGRESS_EVERY {
            return Ok(false);
        }
    }
    let done = if lines.is_empty() {
        match std::fs::remove_file(&file) {
            Ok(()) => true,
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        }
    } else {
        let doc = json!({ "v": VERSION, "pid": std::process::id(), "written": now(), "lines": body });
        write_atomic(&file, doc.to_string().as_bytes())
    };
    if !done {
        return Err(());
    }
    map.insert(file, (body, Instant::now()));
    Ok(true)
}

/// [`publish`], but `make` is only asked for the lines when `key` changed since the last call for this folder: for
/// a hook called often (each tick of a player) whose lines hold moments that move by a second at each call. A write
/// that failed is tried again at the next call, even with the same key.
pub fn publish_keyed(dir: &Path, key: &str, make: impl FnOnce() -> Vec<Line>) -> bool {
    {
        let mut keys = KEYS.lock().unwrap_or_else(|e| e.into_inner());
        let map = keys.get_or_insert_with(HashMap::new);
        if map.get(&path(dir)).is_some_and(|k| k == key) {
            return false;
        }
    }
    let written = write_lines(dir, &make());
    if written.is_ok() {
        KEYS.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(path(dir), key.to_string());
    }
    written.unwrap_or(false)
}

/// Writes a temporary file next to `file`, then puts it in its place: a reader sees the old file or the new one.
fn write_atomic(file: &Path, bytes: &[u8]) -> bool {
    let Some(dir) = file.parent() else { return false };
    let _ = std::fs::create_dir_all(dir);
    let tmp = dir.join(format!("{FILE}.{}.tmp", std::process::id()));
    if std::fs::write(&tmp, bytes).is_err() {
        return false;
    }
    // MoveFileExW with MOVEFILE_REPLACE_EXISTING: atomic on the same volume
    if std::fs::rename(&tmp, file).is_err() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    true
}

/// Reads an app's file. A missing, too big, broken or other-version file is None; lines of unknown kinds are left out.
pub fn read(dir: &Path) -> Option<Today> {
    let file = path(dir);
    if std::fs::metadata(&file).ok()?.len() > MAX_FILE {
        return None;
    }
    parse(&std::fs::read_to_string(&file).ok()?)
}

/// The text of a `today.json`.
pub fn parse(text: &str) -> Option<Today> {
    let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    if v.get("v")?.as_u64()? != VERSION {
        return None;
    }
    let lines: Vec<Line> = v.get("lines")?.as_array()?.iter().filter_map(Line::from_json).take(16).collect();
    Some(Today {
        pid: v.get("pid").and_then(Value::as_u64).and_then(|p| u32::try_from(p).ok()).unwrap_or(0),
        written: v.get("written").and_then(Value::as_i64).unwrap_or(0),
        lines,
    })
}

/// A moment said relative to now, for the hub to put in words ("5 min ago", "in 2 h", "tomorrow at 9:00").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum When {
    /// Within a minute.
    Now,
    MinAgo(u32),
    HoursAgo(u32),
    /// The day before, at this local time (hours, minutes).
    Yesterday(u32, u32),
    DaysAgo(u32),
    InMin(u32),
    InHours(u32),
    /// Later today, at this local time.
    TodayAt(u32, u32),
    TomorrowAt(u32, u32),
    InDays(u32),
}

/// `at` relative to `now` (Unix seconds), with the PC's offset from UTC (seconds, `local = utc + offset`) for the
/// days. Past: minutes, then hours the same day, yesterday, days. Future: minutes, hours up to 3 h the same day, then
/// the time of the day, tomorrow, days.
pub fn when(at: i64, now: i64, offset: i64) -> When {
    let d = at - now;
    let day = |t: i64| (t + offset).div_euclid(86_400);
    let clock = |t: i64| {
        let s = (t + offset).rem_euclid(86_400);
        ((s / 3600) as u32, ((s % 3600) / 60) as u32)
    };
    let days = (day(at) - day(now)).unsigned_abs() as u32;
    if d.abs() < 60 {
        return When::Now;
    }
    if d < 0 {
        let ago = -d;
        if ago < 3600 {
            When::MinAgo((ago / 60) as u32)
        } else if days == 0 {
            When::HoursAgo((ago / 3600) as u32)
        } else if days == 1 {
            let (h, m) = clock(at);
            When::Yesterday(h, m)
        } else {
            When::DaysAgo(days)
        }
    } else if d < 3600 - 59 {
        // "in 2 min" for 61 to 120 s: rounded up, a start is never said later than it is
        When::InMin(((d + 59) / 60) as u32)
    } else if days == 0 && d < 3 * 3600 {
        When::InHours(((d + 1800) / 3600) as u32)
    } else if days == 0 {
        let (h, m) = clock(at);
        When::TodayAt(h, m)
    } else if days == 1 {
        let (h, m) = clock(at);
        When::TomorrowAt(h, m)
    } else {
        When::InDays(days)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plume-today-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn write_and_read_back() {
        let dir = temp("rw");
        let song = Line::new(Kind::MusicPlaying).title("A song\nwith a line break").text("Someone").at(1000).until(1200);
        let last = Line::new(Kind::MusicPlayed).title("Before").at(900);
        assert!(publish(&dir, &[song.clone(), last.clone()]));
        let t = read(&dir).unwrap();
        assert_eq!(t.pid, std::process::id());
        assert!(t.written > 1_700_000_000);
        assert_eq!(t.lines.len(), 2);
        assert_eq!(t.lines[0].title, "A song with a line break");
        assert_eq!(t.lines[0], song);
        assert_eq!(t.lines[1], last);
        // the same again: nothing written
        std::fs::write(path(&dir), "changed behind its back").unwrap();
        assert!(!publish(&dir, &[song.clone(), last.clone()]));
        assert_eq!(std::fs::read_to_string(path(&dir)).unwrap(), "changed behind its back");
        // nothing to say: the file goes
        assert!(publish(&dir, &[]));
        assert!(!path(&dir).exists() && read(&dir).is_none());
        // no temporary file left behind
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn atomic_replace() {
        let dir = temp("atomic");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(path(&dir), "{\"v\":1,\"lines\":[]}").unwrap();
        // a reader sees the old file or the new one, never a half
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let reader = {
            let (dir, stop) = (dir.clone(), stop.clone());
            std::thread::spawn(move || {
                let mut seen = 0;
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    if let Ok(t) = std::fs::read_to_string(path(&dir)) {
                        assert!(parse(&t).is_some(), "half a file: {t}");
                        seen += 1;
                    }
                }
                seen
            })
        };
        for i in 0..200 {
            assert!(publish(&dir, &[Line::new(Kind::MailUnread).n(i + 1)]));
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(reader.join().unwrap() > 0);
        assert_eq!(read(&dir).unwrap().lines[0].n, Some(200));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn progress_alone_waits() {
        let dir = temp("progress");
        let line = |p: f64| Line::new(Kind::CutExporting).title("Holidays").at(5).progress(p);
        assert!(publish(&dir, &[line(0.1)]));
        // only the progress moved, a moment later: kept for later
        assert!(!publish(&dir, &[line(0.2)]));
        assert_eq!(read(&dir).unwrap().lines[0].progress, Some(0.1));
        // anything else changes: written at once
        assert!(publish(&dir, &[line(0.3).title("Holidays 2")]));
        assert_eq!(read(&dir).unwrap().lines[0].progress, Some(0.3));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keyed_asks_once_per_key() {
        let dir = temp("keyed");
        let mut asked = 0;
        for at in [100, 101, 102] {
            publish_keyed(&dir, "song-a playing", || {
                asked += 1;
                vec![Line::new(Kind::MusicPlaying).title("A").at(at)]
            });
        }
        assert_eq!(asked, 1);
        assert!(publish_keyed(&dir, "song-a paused", || vec![Line::new(Kind::MusicPaused).title("A").at(110)]));
        assert_eq!(read(&dir).unwrap().lines[0].kind, Kind::MusicPaused);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keyed_tries_again_after_a_failed_write() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = temp("keyed-retry");
        let playing = |song: &str| vec![Line::new(Kind::MusicPlaying).title(song).at(100)];
        assert!(publish_keyed(&dir, "song-a", || playing("A")));
        // another program holds the file open without letting it be replaced (an antivirus, a backup tool)
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(path(&dir)).unwrap();
        assert!(!publish_keyed(&dir, "song-b", || playing("B")), "the file cannot be replaced while held");
        drop(held);
        // the next call with the same key writes what could not be written
        assert!(publish_keyed(&dir, "song-b", || playing("B")));
        assert_eq!(read(&dir).unwrap().lines[0].title, "B");
        // and once written, the same key is not asked again
        assert!(!publish_keyed(&dir, "song-b", || panic!("asked again for the same key")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bad_files_are_ignored() {
        assert!(parse("").is_none());
        assert!(parse("{not json").is_none());
        assert!(parse("[1,2]").is_none());
        assert!(parse(r#"{"v":2,"lines":[{"kind":"mail.unread","n":3}]}"#).is_none());
        assert!(parse(r#"{"lines":[{"kind":"mail.unread","n":3}]}"#).is_none());
        // unknown kinds and lines without a kind are left out; wrong types are dropped field by field
        let t = parse(
            r#"{"v":1,"pid":"x","lines":[{"kind":"passwords.vault","title":"x"},{"title":"y"},7,
            {"kind":"mail.unread","n":-3,"at":"soon","progress":7.5,"title":42}]}"#,
        )
        .unwrap();
        assert_eq!(t.pid, 0);
        assert_eq!(t.lines.len(), 1);
        let l = &t.lines[0];
        assert_eq!((l.kind, l.n, l.at, l.progress, l.title.as_str()), (Kind::MailUnread, None, None, Some(1.0), ""));
        // a long text is cut, a file with a BOM is read
        let long = "é".repeat(500);
        let t = parse(&format!("\u{feff}{{\"v\":1,\"lines\":[{{\"kind\":\"drop.received\",\"title\":\"{long}\"}}]}}")).unwrap();
        assert_eq!(t.lines[0].title.chars().count(), MAX_TEXT);
        assert!(t.lines[0].title.ends_with('…'));
        // the cut never leaves half a letter or half an emoji before the "…": an accent written as a sign of its
        // own stays with its letter, a family emoji (joined by U+200D) and a flag (two letters) go whole
        let cut = |tail: &str, at: usize| clean(&("a".repeat(at) + tail + &"z".repeat(200)), MAX_TEXT);
        assert_eq!(cut("e\u{301}", MAX_TEXT - 2), "a".repeat(MAX_TEXT - 2) + "…", "the accent stays with its e");
        assert_eq!(cut("👨\u{200d}👩\u{200d}👧", MAX_TEXT - 3), "a".repeat(MAX_TEXT - 3) + "…", "the family goes whole");
        assert_eq!(cut("🇫🇷", MAX_TEXT - 2), "a".repeat(MAX_TEXT - 2) + "…", "the flag goes whole");
        assert_eq!(cut("🇫🇷🇫🇷", MAX_TEXT - 3), "a".repeat(MAX_TEXT - 3) + "🇫🇷…", "a whole flag stays");
        assert_eq!(cut("👍\u{1f3fd}", MAX_TEXT - 2), "a".repeat(MAX_TEXT - 2) + "…", "a skin tone stays with its hand");
        assert_eq!(clean("ab", 0), "", "no room at all: nothing, and no crash");
        // a huge file is not read
        let dir = temp("huge");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(path(&dir), format!("{{\"v\":1,\"lines\":[],\"pad\":\"{}\"}}", "x".repeat(70_000))).unwrap();
        assert!(read(&dir).is_none());
        let _ = std::fs::remove_dir_all(&dir);
        for (k, n) in KINDS {
            assert_eq!(Kind::from_name(n), Some(k));
            assert_eq!(k.name(), n);
        }
    }

    #[test]
    fn relative_moments() {
        // 2026-12-05 14:00 local in Paris (UTC+1)
        let off = 3600;
        let now = 1_796_475_600; // 13:00 UTC
        assert_eq!(when(now - 30, now, off), When::Now);
        assert_eq!(when(now + 30, now, off), When::Now);
        assert_eq!(when(now - 5 * 60, now, off), When::MinAgo(5));
        assert_eq!(when(now - 2 * 3600 - 100, now, off), When::HoursAgo(2));
        assert_eq!(when(now - 13 * 3600, now, off), When::HoursAgo(13));
        // 14:00 - 15 h = 23:00 the day before
        assert_eq!(when(now - 15 * 3600, now, off), When::Yesterday(23, 0));
        assert_eq!(when(now - 3 * 86_400, now, off), When::DaysAgo(3));
        assert_eq!(when(now + 90, now, off), When::InMin(2));
        assert_eq!(when(now + 45 * 60, now, off), When::InMin(45));
        // never "in 60 min"
        assert_eq!(when(now + 3590, now, off), When::InHours(1));
        assert_eq!(when(now + 2 * 3600, now, off), When::InHours(2));
        assert_eq!(when(now + 5 * 3600 + 30 * 60, now, off), When::TodayAt(19, 30));
        assert_eq!(when(now + 19 * 3600, now, off), When::TomorrowAt(9, 0));
        assert_eq!(when(now + 3 * 86_400, now, off), When::InDays(3));
        // the same instant is another day elsewhere: 23:30 UTC is tomorrow at 0:30 in Paris, still today in London
        let late = now + 10 * 3600 + 30 * 60;
        assert_eq!(when(late, now, off), When::TomorrowAt(0, 30));
        assert_eq!(when(late, now, 0), When::TodayAt(23, 30));
    }
}
