//! Files during a session, both ways, on the "files" data channel (opened by the page, once this PC says it can).
//! What the viewer sends is asked about at the PC, saved in Downloads under a cleaned name, marked as coming from
//! elsewhere, and never opened nor put in the place of another file. What goes to the viewer is chosen at the PC only.
//! One transfer at a time. This module knows nothing of the network: `Files` is given what came in (`text`, `bytes`)
//! and says what goes out (`out`) and what the window should know (`events`); the disk is read and written by threads.
//!
//! JSON texts, and the files' bytes one after the other in binary messages:
//!   viewer → PC  put {id, files: [{n, s}]}, stop {id}, ok {id}, no {id}, have {id}
//!   PC → viewer  give {id, files: [{n, s}]}, stop {id}, take {id}, no {id, why}, got {id, n}, done {id}

use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread::JoinHandle,
};

/// The most a viewer may send at once, and the most it is sent (a page keeps it in memory until it is saved).
pub const MAX_IN: u64 = 2 << 30;
pub const MAX_OUT: u64 = 500 << 20;
pub const MAX_FILES: usize = 50;
/// The bytes of one message.
const PIECE: usize = 16 * 1024;
/// What may wait for the disk: the page keeps to 1 MB, one that sends far more is stopped.
const WAITING_MAX: u64 = 4 << 20;
/// The page is told what is written every so many bytes.
const TELL_EVERY: u64 = 128 * 1024;
/// Room that is left on the disk.
const SPARE: u64 = 200 << 20;
/// After so many refusals the viewer is not listened to any more in this session.
const REFUSALS: u8 = 3;

/// A file as it is announced: its name and its size.
pub type Named = (String, u64);

#[derive(Debug, Clone, PartialEq)]
pub enum FileEvent {
    /// The viewer's page can exchange files.
    Ready,
    /// The viewer wants to send these.
    Asked(Vec<Named>),
    /// So many bytes are done.
    At(u64),
    /// The transfer (or the question about it) is over.
    Over(Over),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Over {
    /// These are in Downloads.
    Saved(Vec<PathBuf>),
    /// The viewer has them all.
    Sent,
    /// The viewer did not want them.
    Refused,
    /// One side stopped it; these were already saved.
    Stopped(Vec<PathBuf>),
    /// The disk could not be read or written; these were already saved.
    Disk(Vec<PathBuf>),
}

pub enum Out {
    Text(String),
    Bytes(Vec<u8>),
}

enum Now {
    Idle,
    /// The person at the PC is asked.
    Asked {
        id: String,
        files: Vec<Named>,
    },
    Receiving {
        id: String,
        total: u64,
        came: u64,
        told: u64,
        writer: Writer,
    },
    /// The viewer is asked.
    Offered {
        id: String,
        paths: Vec<(PathBuf, u64)>,
    },
    Sending {
        id: String,
        total: u64,
        sent: u64,
        told: u64,
        reader: mpsc::Receiver<Result<Vec<u8>, ()>>,
    },
}

pub struct Files {
    dir: PathBuf,
    now: Now,
    offers: u32,
    refused: u8,
    pub out: VecDeque<Out>,
    pub events: VecDeque<FileEvent>,
}

impl Files {
    pub fn new(dir: PathBuf) -> Files {
        Files { dir, now: Now::Idle, offers: 0, refused: 0, out: VecDeque::new(), events: VecDeque::new() }
    }

    fn say(&mut self, m: Value) {
        self.out.push_back(Out::Text(m.to_string()));
    }

    fn over(&mut self, o: Over) {
        self.now = Now::Idle;
        // (what was still to leave belongs to a transfer that is over)
        self.out.retain(|o| matches!(o, Out::Text(_)));
        self.events.push_back(FileEvent::Over(o));
    }

    fn id(&self) -> Option<&str> {
        match &self.now {
            Now::Idle => None,
            Now::Asked { id, .. } | Now::Receiving { id, .. } | Now::Offered { id, .. } | Now::Sending { id, .. } => Some(id),
        }
    }

    /// Ends what is going on: the files already saved stay, the one that was coming in is removed.
    fn cut(&mut self) -> Vec<PathBuf> {
        match std::mem::replace(&mut self.now, Now::Idle) {
            Now::Receiving { writer, .. } => writer.end().0,
            _ => Vec::new(),
        }
    }

    // ── what the viewer says ──

    pub fn text(&mut self, data: &[u8]) {
        let Ok(m) = serde_json::from_slice::<Value>(data) else { return };
        let id = m["id"].as_str().unwrap_or("");
        if id.is_empty() || id.len() > 16 {
            return;
        }
        if m["t"] == "put" {
            return self.put(id, &m["files"]);
        }
        if self.id() != Some(id) {
            return;
        }
        match (m["t"].as_str(), &self.now) {
            (Some("stop"), _) => {
                let saved = self.cut();
                self.over(Over::Stopped(saved));
            }
            (Some("no"), Now::Offered { .. }) => self.over(Over::Refused),
            (Some("ok"), Now::Offered { id, paths }) => {
                let (id, paths) = (id.clone(), paths.clone());
                let total = paths.iter().map(|p| p.1).sum();
                self.now = Now::Sending { id, total, sent: 0, told: 0, reader: read(paths) };
            }
            (Some("have"), Now::Sending { total, sent, .. }) if sent == total => self.over(Over::Sent),
            _ => {}
        }
    }

    fn put(&mut self, id: &str, files: &Value) {
        let no = |why: &str| json!({ "t": "no", "id": id, "why": why });
        if !matches!(self.now, Now::Idle) {
            return self.say(no("busy"));
        }
        if self.refused >= REFUSALS {
            return self.say(no("denied"));
        }
        let list: Vec<Named> =
            files.as_array().into_iter().flatten().take(MAX_FILES + 1).filter_map(|f| Some((clean(f["n"].as_str()?), f["s"].as_u64()?))).collect();
        let total = list.iter().try_fold(0u64, |a, f| a.checked_add(f.1));
        if list.is_empty() || list.len() > MAX_FILES || total.is_none_or(|t| t > MAX_IN) {
            return self.say(no("many"));
        }
        self.now = Now::Asked { id: id.into(), files: list.clone() };
        self.events.push_back(FileEvent::Asked(list));
    }

    pub fn bytes(&mut self, data: Vec<u8>) {
        // (what was on its way when the transfer was stopped is dropped)
        let Now::Receiving { total, came, writer, .. } = &mut self.now else { return };
        *came += data.len() as u64;
        if *came > *total || *came - writer.written() > WAITING_MAX {
            return self.stop(); // not what was announced
        }
        writer.give(data);
    }

    /// The channel is gone.
    pub fn close(&mut self) {
        if !matches!(self.now, Now::Idle) {
            let saved = self.cut();
            self.over(Over::Stopped(saved));
        }
    }

    // ── what the person at the PC says ──

    pub fn answer(&mut self, yes: bool) {
        let Now::Asked { id, files } = &self.now else { return };
        let (id, files) = (id.clone(), files.clone());
        let total = files.iter().map(|f| f.1).sum::<u64>();
        if !yes {
            self.refused += 1;
            self.say(json!({ "t": "no", "id": id, "why": "denied" }));
            self.now = Now::Idle;
        } else if free(&self.dir).is_some_and(|f| f < total + SPARE) {
            self.say(json!({ "t": "no", "id": id, "why": "space" }));
            self.over(Over::Disk(Vec::new()));
        } else {
            self.say(json!({ "t": "take", "id": id }));
            self.now = Now::Receiving { id, total, came: 0, told: 0, writer: Writer::start(self.dir.clone(), files) };
        }
    }

    /// Offers files of this PC to the viewer.
    pub fn offer(&mut self, paths: Vec<(PathBuf, u64)>) {
        if !matches!(self.now, Now::Idle) || paths.is_empty() {
            return;
        }
        self.offers += 1;
        let id = format!("pc{}", self.offers);
        let names: Vec<Value> = paths.iter().map(|(p, s)| json!({ "n": name_of(p), "s": s })).collect();
        self.say(json!({ "t": "give", "id": id, "files": names }));
        self.now = Now::Offered { id, paths };
    }

    pub fn stop(&mut self) {
        let Some(id) = self.id().map(str::to_string) else { return };
        let saved = self.cut();
        self.over(Over::Stopped(saved));
        self.say(json!({ "t": "stop", "id": id }));
    }

    // ── the disk ──

    /// Looks at what the disk did, and prepares the next bytes to send when nothing waits.
    pub fn tick(&mut self) {
        match &mut self.now {
            Now::Receiving { id, total, told, writer, .. } => {
                let (n, id) = (writer.written(), id.clone());
                if n >= *told + TELL_EVERY || (n == *total && *told < n) {
                    *told = n;
                    self.say(json!({ "t": "got", "id": id, "n": n }));
                    self.events.push_back(FileEvent::At(n));
                }
                let Now::Receiving { writer, .. } = &self.now else { return };
                if writer.finished()
                    && let Now::Receiving { writer, .. } = std::mem::replace(&mut self.now, Now::Idle)
                {
                    let (saved, all) = writer.end();
                    self.say(if all { json!({ "t": "done", "id": id }) } else { json!({ "t": "no", "id": id, "why": "disk" }) });
                    self.over(if all { Over::Saved(saved) } else { Over::Disk(saved) });
                }
            }
            Now::Sending { id, total, sent, told, reader } if self.out.is_empty() && *sent < *total => match reader.try_recv() {
                Ok(Ok(piece)) => {
                    *sent += piece.len() as u64;
                    if *sent >= *told + TELL_EVERY || sent == total {
                        *told = *sent;
                        self.events.push_back(FileEvent::At(*sent));
                    }
                    self.out.push_back(Out::Bytes(piece));
                }
                Err(mpsc::TryRecvError::Empty) => {}
                // (it changed, or its disk went away)
                Ok(Err(())) | Err(mpsc::TryRecvError::Disconnected) => {
                    let id = id.clone();
                    self.over(Over::Disk(Vec::new()));
                    self.say(json!({ "t": "stop", "id": id }));
                }
            },
            _ => {}
        }
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        self.cut();
    }
}

/// Writes what comes in, away from the session's thread: a slow disk does not slow the screen.
struct Writer {
    give: Option<mpsc::Sender<Vec<u8>>>,
    written: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<(Vec<PathBuf>, bool)>>,
}

impl Writer {
    fn start(dir: PathBuf, files: Vec<Named>) -> Writer {
        let (give, rx) = mpsc::channel();
        let (written, stop) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
        let (w, s) = (written.clone(), stop.clone());
        let thread = std::thread::Builder::new()
            .name("files in".into())
            .spawn(move || {
                let mut saved = Vec::new();
                let mut rest = Vec::new();
                for (name, size) in files {
                    match save(&dir, &name, size, &rx, &mut rest, &w, &s) {
                        Ok(p) => saved.push(p),
                        Err(_) => return (saved, false),
                    }
                }
                (saved, true)
            })
            .ok();
        Writer { give: Some(give), written, stop, thread }
    }

    fn give(&self, data: Vec<u8>) {
        if let Some(g) = &self.give {
            let _ = g.send(data);
        }
    }

    fn written(&self) -> u64 {
        self.written.load(Ordering::SeqCst)
    }

    fn finished(&self) -> bool {
        self.thread.as_ref().is_none_or(|t| t.is_finished())
    }

    /// Ends it (at once if it was not finished): what was saved, and whether that is everything.
    fn end(mut self) -> (Vec<PathBuf>, bool) {
        self.stop.store(true, Ordering::SeqCst);
        self.give = None;
        self.thread.take().and_then(|t| t.join().ok()).unwrap_or_default()
    }
}

/// One file: written under a name of its own, then given the first free one, so that nothing half written is ever
/// taken for the file. `rest`: what came with the end of the file before.
fn save(
    dir: &Path,
    name: &str,
    size: u64,
    rx: &mpsc::Receiver<Vec<u8>>,
    rest: &mut Vec<u8>,
    written: &AtomicU64,
    stop: &AtomicBool,
) -> std::io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let part = dir.join(format!("{}.part", crate::crypto::hex(&crate::crypto::random(8))));
    let mut f = OpenOptions::new().write(true).create_new(true).open(&part)?;
    let mut fill = || -> std::io::Result<()> {
        let mut left = size;
        while left > 0 {
            if rest.is_empty() {
                *rest = rx.recv().map_err(|_| std::io::ErrorKind::BrokenPipe)?;
            }
            if stop.load(Ordering::SeqCst) {
                return Err(std::io::ErrorKind::Interrupted.into());
            }
            let n = (rest.len() as u64).min(left) as usize;
            f.write_all(&rest[..n])?;
            rest.drain(..n);
            left -= n as u64;
            written.fetch_add(n as u64, Ordering::SeqCst);
        }
        f.flush()
    };
    let done = fill();
    drop(f);
    let done = done.and_then(|_| {
        // Windows' mark of a file from elsewhere: a program received this way shows Windows' warning before it runs
        let mut mark = part.clone().into_os_string();
        mark.push(":Zone.Identifier");
        let _ = fs::write(mark, "[ZoneTransfer]\r\nZoneId=3\r\n");
        settle(&part, dir, name)
    });
    if done.is_err() {
        let _ = fs::remove_file(&part);
    }
    done
}

/// Gives `part` its name in `dir`, or "name (2).ext", "name (3).ext"… when it is taken: never in the place of another.
fn settle(part: &Path, dir: &Path, name: &str) -> std::io::Result<PathBuf> {
    use windows::{
        Win32::{
            Foundation::{ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS},
            Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW},
        },
        core::HSTRING,
    };
    let p = Path::new(name);
    let stem = p.file_stem().unwrap_or_default().to_string_lossy();
    let ext = p.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    for i in 1..10_000 {
        let to = dir.join(if i == 1 { name.to_string() } else { format!("{stem} ({i}){ext}") });
        match unsafe { MoveFileExW(&HSTRING::from(part), &HSTRING::from(to.as_path()), MOVE_FILE_FLAGS(0)) } {
            Ok(()) => return Ok(to),
            Err(e) if [ERROR_ALREADY_EXISTS.to_hresult(), ERROR_FILE_EXISTS.to_hresult()].contains(&e.code()) => continue,
            // (a folder of that name: Windows says "access denied")
            Err(_) if to.exists() => continue,
            Err(e) => return Err(std::io::Error::other(e)),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// Reads the files one after the other, a little ahead of the network. Each gives exactly the size that was announced.
fn read(paths: Vec<(PathBuf, u64)>) -> mpsc::Receiver<Result<Vec<u8>, ()>> {
    let (tx, rx) = mpsc::sync_channel(32);
    let _ = std::thread::Builder::new().name("files out".into()).spawn(move || {
        for (p, size) in paths {
            let mut left = size;
            let mut f = File::open(&p);
            while left > 0 {
                let mut piece = vec![0; (left as usize).min(PIECE)];
                let ok = f.as_mut().is_ok_and(|f| f.read_exact(&mut piece).is_ok());
                left -= piece.len() as u64;
                if tx.send(if ok { Ok(piece) } else { Err(()) }).is_err() || !ok {
                    return;
                }
            }
        }
    });
    rx
}

fn name_of(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().to_string()
}

/// The files that can be offered, with their sizes (folders are left out). None: nothing to send, or too much.
pub fn to_offer(paths: Vec<PathBuf>) -> Option<Vec<(PathBuf, u64)>> {
    let list: Vec<_> = paths.into_iter().filter_map(|p| fs::metadata(&p).ok().filter(|m| m.is_file()).map(|m| (p, m.len()))).collect();
    let fits = !list.is_empty() && list.len() <= MAX_FILES && list.iter().map(|f| f.1).sum::<u64>() <= MAX_OUT;
    fits.then_some(list)
}

/// A name the viewer gives, made safe for Windows: no folder, no forbidden or deceiving character, no reserved name.
pub fn clean(raw: &str) -> String {
    // characters that change how a name is shown without being seen (right-to-left marks, invisible joiners)
    let hidden = |c: char| matches!(c, '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{00ad}' | '\u{061c}' | '\u{180e}');
    let last = raw.rsplit(['/', '\\']).next().unwrap_or("");
    let s: String = last.chars().filter(|c| !hidden(*c)).map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c }).collect();
    let mut s = s.trim_start().to_string();
    // too long: its beginning and its extension (counted as Windows counts)
    if s.encode_utf16().count() > 150 {
        let ext = Path::new(&s).extension().map(|e| format!(".{}", e.to_string_lossy())).filter(|e| e.len() <= 13).unwrap_or_default();
        while s.encode_utf16().count() > 130 {
            s.pop();
        }
        s += &ext;
    }
    // (Windows drops the dots and spaces of the end by itself, which would change the name)
    s.truncate(s.trim_end_matches(['.', ' ']).len());
    if s.is_empty() {
        s = "file".into();
    }
    let stem = s.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
    let numbered =
        ["COM", "LPT"].iter().any(|p| stem.strip_prefix(p).is_some_and(|n| matches!(n, "¹" | "²" | "³") || n.len() == 1 && n.as_bytes()[0].is_ascii_digit()));
    if numbered || ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str()) {
        s.insert(0, '_');
    }
    s
}

/// The bytes that can still be written on the disk of `dir` (None: Windows does not say).
fn free(dir: &Path) -> Option<u64> {
    use windows::{Win32::Storage::FileSystem::GetDiskFreeSpaceExW, core::HSTRING};
    let mut n = 0;
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(dir), Some(&mut n), None, None).ok()? };
    Some(n)
}

/// Windows' Downloads folder, wherever it is. Tests: PLUME_VIEWER_DOWNLOADS (test builds only).
pub fn downloads() -> PathBuf {
    use windows::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
    };
    #[cfg(feature = "test-hook")]
    if let Some(d) = std::env::var_os("PLUME_VIEWER_DOWNLOADS") {
        return d.into();
    }
    unsafe {
        if let Ok(p) = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None) {
            let path = PathBuf::from(String::from_utf16_lossy(p.as_wide()));
            CoTaskMemFree(Some(p.0 as _));
            return path;
        }
    }
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Downloads")
}

/// "photo.jpg, notes.txt +3 (12 MB)": files in one line.
pub fn in_words(files: &[Named]) -> String {
    let names: Vec<&str> = files.iter().take(2).map(|f| f.0.as_str()).collect();
    let more = if files.len() > 2 { format!(" +{}", files.len() - 2) } else { String::new() };
    format!("{}{more} ({})", names.join(", "), size(files.iter().map(|f| f.1).sum()))
}

fn size(n: u64) -> String {
    let (mut v, mut u) = (n as f64, 0);
    while v >= 1000.0 && u < 3 {
        v /= 1024.0;
        u += 1;
    }
    let unit = ["B", "KB", "MB", "GB"][u];
    let english = if u > 0 && v < 10.0 { format!("{v:.1} {unit}") } else { format!("{v:.0} {unit}") };
    plume_ui::lang::size(plume_ui::dates::lang(crate::i18n::french()), &english)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    struct Folder(PathBuf);
    impl Folder {
        fn new(name: &str) -> Folder {
            let d = std::env::temp_dir().join(format!("plume-viewer-files-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&d);
            fs::create_dir_all(&d).unwrap();
            Folder(d)
        }
        fn names(&self) -> Vec<String> {
            let mut l: Vec<_> = fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
            l.sort();
            l
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn text(f: &mut Files, m: Value) {
        f.text(m.to_string().as_bytes());
    }
    /// The texts said to the viewer since the last call.
    fn said(f: &mut Files) -> Vec<Value> {
        f.out.drain(..).filter_map(|o| if let Out::Text(t) = o { serde_json::from_str(&t).ok() } else { None }).collect()
    }
    /// Ticks until the transfer is over.
    fn over(f: &mut Files) -> Over {
        let until = Instant::now() + Duration::from_secs(10);
        while Instant::now() < until {
            f.tick();
            while let Some(e) = f.events.pop_front() {
                if let FileEvent::Over(o) = e {
                    return o;
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("not over");
    }

    #[test]
    fn names_are_made_safe() {
        for (raw, want) in [
            ("photo.jpg", "photo.jpg"),
            ("../../evil.txt", "evil.txt"),
            ("C:\\Windows\\x.dll", "x.dll"),
            ("a:b.txt", "a_b.txt"),
            ("invoice\u{202e}fdp.exe", "invoicefdp.exe"),
            ("CON", "_CON"),
            ("con .txt", "_con .txt"),
            ("com1.txt", "_com1.txt"),
            ("trailing. . ", "trailing"),
            ("..", "file"),
            ("", "file"),
            ("日本🙂.png", "日本🙂.png"),
        ] {
            assert_eq!(clean(raw), want, "{raw:?}");
        }
        let long = clean(&format!("{}.jpeg", "🙂".repeat(300)));
        assert!(long.encode_utf16().count() <= 150 && long.ends_with(".jpeg"), "{long}");
    }

    #[test]
    fn files_are_saved_whole_beside_what_is_there() {
        let d = Folder::new("in");
        fs::write(d.0.join("a.txt"), "mine").unwrap();
        let mut f = Files::new(d.0.clone());
        text(&mut f, json!({ "t": "put", "id": "p1", "files": [{ "n": "../a.txt", "s": 5 }, { "n": "empty", "s": 0 }, { "n": "b.bin", "s": 40_000 }] }));
        assert_eq!(f.events.pop_front(), Some(FileEvent::Asked(vec![("a.txt".into(), 5), ("empty".into(), 0), ("b.bin".into(), 40_000)])));
        // nothing before the yes
        f.bytes(b"early".to_vec());
        assert_eq!(d.names(), ["a.txt"]);
        f.answer(true);
        assert_eq!(said(&mut f), [json!({ "t": "take", "id": "p1" })]);
        // (the pieces do not follow the ends of the files)
        let mut all = b"hello".to_vec();
        all.extend((0..40_000).map(|i| i as u8));
        for p in all.chunks(7_000) {
            f.bytes(p.to_vec());
        }
        let Over::Saved(paths) = over(&mut f) else { panic!() };
        assert_eq!(paths.iter().map(|p| name_of(p)).collect::<Vec<_>>(), ["a (2).txt", "empty", "b.bin"]);
        assert_eq!(d.names(), ["a (2).txt", "a.txt", "b.bin", "empty"]);
        assert_eq!(fs::read(d.0.join("a.txt")).unwrap(), b"mine");
        assert_eq!(fs::read(d.0.join("a (2).txt")).unwrap(), b"hello");
        assert_eq!(fs::read(d.0.join("b.bin")).unwrap(), all[5..]);
        assert!(fs::read_to_string(d.0.join("b.bin:Zone.Identifier")).unwrap().contains("ZoneId=3"));
        let s = said(&mut f);
        assert!(s.contains(&json!({ "t": "got", "id": "p1", "n": 40_005 })) && s.last() == Some(&json!({ "t": "done", "id": "p1" })), "{s:?}");
    }

    #[test]
    fn a_stopped_transfer_leaves_nothing_half_written() {
        let d = Folder::new("stop");
        let mut f = Files::new(d.0.clone());
        let put = |id: &str| json!({ "t": "put", "id": id, "files": [{ "n": "one", "s": 3 }, { "n": "two", "s": 100_000 }] });
        // by the PC, by the viewer, by a cut link, by the end of the session, by more than was announced
        for how in 0..5 {
            let id = format!("p{how}");
            text(&mut f, put(&id));
            f.answer(true);
            f.bytes(b"one".to_vec());
            f.bytes(vec![1; 50_000]);
            let until = Instant::now() + Duration::from_secs(10);
            while Instant::now() < until && !matches!(&f.now, Now::Receiving { writer, .. } if writer.written() == 50_003) {
                std::thread::sleep(Duration::from_millis(2));
            }
            match how {
                0 => f.stop(),
                1 => text(&mut f, json!({ "t": "stop", "id": id })),
                2 => f.close(),
                3 => f = Files::new(d.0.clone()),
                _ => f.bytes(vec![1; 60_000]),
            }
            if how != 3 {
                assert!(matches!(over(&mut f), Over::Stopped(saved) if saved.len() == 1), "{how}");
            }
            assert!(!d.names().iter().any(|n| n.contains("two") || n.contains("part")), "{how}: {:?}", d.names());
            // what was still on its way is dropped, and another transfer can begin
            f.bytes(vec![1; 10]);
            f.events.clear();
        }
        assert_eq!(d.names().len(), 5);
    }

    #[test]
    fn what_cannot_be_taken_is_refused() {
        let d = Folder::new("no");
        let mut f = Files::new(d.0.clone());
        let why = |f: &mut Files, files: Value| {
            text(f, json!({ "t": "put", "id": "x", "files": files }));
            said(f).first().map(|m| m["why"].as_str().unwrap_or("").to_string())
        };
        assert_eq!(why(&mut f, json!([])).as_deref(), Some("many"));
        assert_eq!(why(&mut f, json!([{ "n": "a", "s": MAX_IN + 1 }])).as_deref(), Some("many"));
        assert_eq!(why(&mut f, json!([{ "n": "a", "s": u64::MAX }, { "n": "b", "s": 2 }])).as_deref(), Some("many"));
        assert_eq!(why(&mut f, json!(vec![json!({ "n": "a", "s": 1 }); MAX_FILES + 1])).as_deref(), Some("many"));
        assert!(f.events.is_empty());
        // refused three times: not asked any more
        for _ in 0..REFUSALS {
            assert_eq!(why(&mut f, json!([{ "n": "a", "s": 1 }])), None);
            assert_eq!(why(&mut f, json!([{ "n": "a", "s": 1 }])).as_deref(), Some("busy"));
            f.answer(false);
            assert_eq!(said(&mut f)[0]["why"], "denied");
        }
        f.events.clear();
        assert_eq!(why(&mut f, json!([{ "n": "a", "s": 1 }])).as_deref(), Some("denied"));
        assert!(f.events.is_empty() && d.names().is_empty());
    }

    #[test]
    fn files_of_this_pc_leave_whole() {
        let d = Folder::new("out");
        let (a, b) = (d.0.join("a.bin"), d.0.join("b.txt"));
        let bytes: Vec<u8> = (0..100_000u32).map(|i| (i % 251) as u8).collect();
        fs::write(&a, &bytes).unwrap();
        fs::write(&b, "end").unwrap();
        let mut f = Files::new(d.0.clone());
        f.offer(to_offer(vec![a.clone(), d.0.clone(), b]).unwrap());
        assert_eq!(said(&mut f), [json!({ "t": "give", "id": "pc1", "files": [{ "n": "a.bin", "s": 100_000 }, { "n": "b.txt", "s": 3 }] })]);
        // nothing leaves before the viewer's yes
        f.tick();
        assert!(f.out.is_empty());
        text(&mut f, json!({ "t": "ok", "id": "pc1" }));
        // (a viewer that says it has them all too early is not believed)
        text(&mut f, json!({ "t": "have", "id": "pc1" }));
        let mut got = Vec::new();
        let until = Instant::now() + Duration::from_secs(10);
        while got.len() < 100_003 && Instant::now() < until {
            f.tick();
            while let Some(o) = f.out.pop_front() {
                if let Out::Bytes(p) = o {
                    assert!(p.len() <= PIECE);
                    got.extend(p);
                }
            }
        }
        assert!(got[..100_000] == bytes && got[100_000..] == *b"end");
        assert!(!f.events.iter().any(|e| matches!(e, FileEvent::Over(_))));
        text(&mut f, json!({ "t": "have", "id": "pc1" }));
        assert_eq!(over(&mut f), Over::Sent);
        // one that became shorter meanwhile: said, not sent wrong
        f.offer(vec![(a, 100_001)]);
        text(&mut f, json!({ "t": "ok", "id": "pc2" }));
        let mut last = None;
        let until = Instant::now() + Duration::from_secs(10);
        while f.events.iter().all(|e| !matches!(e, FileEvent::Over(_))) && Instant::now() < until {
            f.tick();
            last = said(&mut f).pop().or(last);
        }
        assert_eq!(over(&mut f), Over::Disk(Vec::new()));
        assert_eq!(last, Some(json!({ "t": "stop", "id": "pc2" })));
    }
}
