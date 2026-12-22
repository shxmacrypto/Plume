//! What a linked phone may ask, and the answers (LINK-PROTOCOL.md, section 4): hello, library, song, cover, cancel.
//! Nothing else exists. The phone never names a path (song ids are `yt:<id>` or `lib:<16 hex>` made from a keyed
//! hash), never runs anything, never changes the library or the settings. Every request is bounded, and the limits are
//! per phone. A song goes through the app's own fetch and cache (`Source`), then out as it is, rewritten or converted
//! by FFmpeg when the phone cannot play its type.

use super::proof;
use crate::library::Track;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    io::Read,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

pub const MAX_TEXT: usize = 4096;
pub const MAX_SONG: u64 = 100 * 1024 * 1024;
pub const MAX_PICTURE: usize = 4 * 1024 * 1024;
/// One fetched at a time plus one ahead.
pub const SONGS_AT_ONCE: usize = 2;
pub const COVERS_AT_ONCE: usize = 4;
pub const NEW_PER_HOUR: usize = 60;
pub const LIBRARY_PER_MINUTE: usize = 20;
/// About this many bytes of JSON per library page.
const PAGE_BYTES: usize = 40 * 1024;
/// Song ids per part of a list.
const LIST_PART: usize = 1500;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    Unknown,
    Ffmpeg,
    Tools,
    Failed,
    Busy,
    Hour,
    Size,
    Cancel,
    None,
}

impl Why {
    pub fn text(self) -> &'static str {
        match self {
            Why::Unknown => "unknown",
            Why::Ffmpeg => "ffmpeg",
            Why::Tools => "tools",
            Why::Failed => "failed",
            Why::Busy => "busy",
            Why::Hour => "hour",
            Why::Size => "size",
            Why::Cancel => "cancel",
            Why::None => "none",
        }
    }
}

/// The library as the window last had it.
#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub songs: Vec<Track>,
    /// (id, name, song keys)
    pub lists: Vec<(String, String, Vec<String>)>,
    pub liked: Vec<String>,
}

/// What the PC gives the link: its library, its fetch and cache, its FFmpeg. The app's own code behind it.
pub trait Source: Send + Sync {
    fn snapshot(&self) -> Option<Snapshot>;
    /// The PC has this song already (a file, or a finished copy in the cache).
    fn has(&self, t: &Track) -> bool;
    /// The song's whole file, fetched by the app's own pipeline when needed. `progress(bytes)` now and then.
    fn fetch(&self, t: &Track, progress: &dyn Fn(u64), stop: &AtomicBool) -> Result<PathBuf, Why>;
    /// FFmpeg as the app knows it (never downloaded here).
    fn ffmpeg(&self) -> Option<PathBuf>;
    /// Where rewritten and converted copies go.
    fn work_dir(&self) -> PathBuf;
}

pub fn valid_yt(s: &str) -> bool {
    s.len() == 11 && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}

/// The id the phone sees for a song: its YouTube id, else a keyed hash of its library key (which may hold a path).
pub fn song_id(salt: &[u8], t: &Track) -> String {
    match &t.yt {
        Some(y) if valid_yt(y) => format!("yt:{y}"),
        _ => format!("lib:{}", proof::hex(proof::mac(salt, &t.key).get(..8).unwrap_or_default())),
    }
}

/// One line of text, without control characters, cut.
pub fn clean(s: &str, max: usize) -> String {
    let s: String = s.chars().map(|c| if c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') { ' ' } else { c }).collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max).collect()
}

/// What `<audio>` plays, from a file's name.
pub fn mime_of(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref() {
        Some("m4a" | "mp4" | "alac") => "audio/mp4",
        Some("aac") => "audio/aac",
        Some("mp3") => "audio/mpeg",
        Some("flac") => "audio/flac",
        Some("ogg" | "oga") => "audio/ogg",
        Some("opus") => "audio/ogg",
        Some("webm") => "audio/webm",
        Some("wav") => "audio/wav",
        Some("aiff" | "aif" | "aifc") => "audio/aiff",
        _ => "application/octet-stream",
    }
}

/// The types the phone said it plays: `audio/...` only, a few, without their parameters.
pub fn phone_types(v: &Value) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for t in v.as_array().map(|a| a.iter().take(24).collect::<Vec<_>>()).unwrap_or_default() {
        let Some(s) = t.as_str() else { continue };
        let base = s.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
        let good = base.len() <= 40
            && base.strip_prefix("audio/").is_some_and(|r| !r.is_empty() && r.bytes().all(|c| c.is_ascii_alphanumeric() || b".+-".contains(&c)));
        if good && !out.contains(&base) {
            out.push(base);
        }
    }
    out
}

/// A song ready to go: its file, type, size and SHA-256.
#[derive(Clone, Debug, PartialEq)]
pub struct Ready {
    pub path: PathBuf,
    pub mime: &'static str,
    pub size: u64,
    pub sha256: String,
}

const NO_WINDOW: u32 = 0x0800_0000;

/// FFmpeg makes a plain M4A: the sound copied (`copy`) or converted to AAC-LC 192 kb/s. Written aside, then renamed.
fn ffmpeg_m4a(ffmpeg: &Path, src: &Path, dst: &Path, copy: bool) -> bool {
    use std::os::windows::process::CommandExt;
    let tmp = dst.with_extension("part");
    let _ = std::fs::remove_file(&tmp);
    let codec: &[&str] = if copy { &["-c:a", "copy"] } else { &["-c:a", "aac", "-b:a", "192k"] };
    let ok = std::process::Command::new(ffmpeg)
        .creation_flags(NO_WINDOW)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .args(["-v", "error", "-nostdin", "-y", "-i"])
        .arg(src)
        .args(["-vn", "-map", "0:a:0"])
        .args(codec)
        .args(["-movflags", "+faststart", "-f", "mp4"])
        .arg(&tmp)
        .status()
        .is_ok_and(|s| s.success())
        && std::fs::metadata(&tmp).is_ok_and(|m| m.len() > 0);
    if !ok {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    let _ = std::fs::remove_file(dst);
    std::fs::rename(&tmp, dst).is_ok()
}

/// Keeps the folder of converted copies small: the oldest go past `keep`.
fn trim_work(dir: &Path, keep: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> =
        rd.flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).filter(|(_, p)| p.extension().is_some_and(|e| e == "m4a")).collect();
    files.sort();
    let n = files.len();
    for (_, p) in files.into_iter().take(n.saturating_sub(keep)) {
        let _ = std::fs::remove_file(p);
    }
}

pub fn sha256_file(path: &Path) -> Option<String> {
    use sha2::{Digest, Sha256};
    let mut f = std::fs::File::open(path).ok()?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        let n = f.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        h.update(buf.get(..n)?);
    }
    Some(proof::hex(&h.finalize()))
}

/// Gets a song ready for the phone (on a worker thread): its file (fetched when needed), then as it is, rewritten or
/// converted for the types the phone plays.
pub fn prepare_song(src: &dyn Source, t: &Track, types: &[String], progress: &dyn Fn(u64), stop: &AtomicBool) -> Result<Ready, Why> {
    let local = t.path.as_ref().filter(|p| p.is_file()).cloned();
    let from_cache = local.is_none();
    let file = match local {
        Some(p) => p,
        None => src.fetch(t, progress, stop)?,
    };
    if stop.load(std::sync::atomic::Ordering::Acquire) {
        return Err(Why::Cancel);
    }
    let mime = mime_of(&file);
    let plays = types.iter().any(|x| x == mime);
    let ffmpeg = src.ffmpeg();
    // YouTube's stream is a fragmented MP4: rewritten as a plain M4A (the sound untouched) when FFmpeg is there
    let rewrite = from_cache && mime == "audio/mp4" && plays;
    let out = if plays && !(rewrite && ffmpeg.is_some()) {
        file
    } else {
        let Some(ff) = ffmpeg else { return Err(Why::Ffmpeg) };
        // the phone plays AAC in M4A everywhere: a converted copy (kept a little, for a resume)
        if !types.iter().any(|x| x == "audio/mp4") {
            return Err(Why::Ffmpeg);
        }
        let dir = src.work_dir();
        let _ = std::fs::create_dir_all(&dir);
        let stamp =
            std::fs::metadata(&file).ok().and_then(|m| m.modified().ok()).and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
        let name = format!("{:016x}.m4a", crate::yt::fnv(&format!("{}\u{1}{}\u{1}{}\u{1}{stamp}", t.key, rewrite, file.display())));
        let dst = dir.join(name);
        if !dst.is_file() {
            if !ffmpeg_m4a(&ff, &file, &dst, rewrite) {
                // a rewrite that fails: the stream as it is still plays on most phones
                if rewrite {
                    return finish(file);
                }
                return Err(Why::Failed);
            }
            trim_work(&dir, 6);
        }
        dst
    };
    finish(out)
}

fn finish(path: PathBuf) -> Result<Ready, Why> {
    let size = std::fs::metadata(&path).map_err(|_| Why::Failed)?.len();
    if size > MAX_SONG {
        return Err(Why::Size);
    }
    let sha256 = sha256_file(&path).ok_or(Why::Failed)?;
    Ok(Ready { mime: mime_of(&path), path, size, sha256 })
}

/// The picture inside a file of the PC (front cover first).
pub fn prepare_cover(t: &Track) -> Result<(Vec<u8>, &'static str), Why> {
    let p = t.path.as_ref().filter(|p| p.is_file()).ok_or(Why::None)?;
    let b = crate::art::embedded(p).ok_or(Why::None)?;
    if b.len() > MAX_PICTURE {
        return Err(Why::Size);
    }
    let mime = if b.starts_with(&[0x89, b'P', b'N', b'G']) {
        "image/png"
    } else if b.starts_with(&[0xff, 0xd8]) {
        "image/jpeg"
    } else if b.starts_with(b"RIFF") {
        "image/webp"
    } else {
        return Err(Why::None);
    };
    Ok((b, mime))
}

/// The library as pages: songs first, then the lists (liked songs, playlists) in parts. Never a path.
pub fn library_pages(snap: &Snapshot, salt: &[u8]) -> (Vec<Vec<Value>>, String) {
    let id_of: HashMap<&str, String> = snap.songs.iter().map(|t| (t.key.as_str(), song_id(salt, t))).collect();
    let mut entries: Vec<(bool, Value)> = Vec::new();
    for t in &snap.songs {
        let cover = t.cover.as_deref().filter(|c| c.starts_with("https://") && c.len() <= 600 && !c.contains(char::is_whitespace));
        entries.push((
            true,
            json!({
                "id": id_of.get(t.key.as_str()),
                "title": clean(&t.title, 200),
                "artist": clean(&t.artist, 200),
                "album": clean(&t.album, 200),
                "dur": (t.dur.clamp(0.0, 86_400.0) * 10.0).round() / 10.0,
                "cover": cover,
                "liked": t.liked,
                "art": t.local(),
            }),
        ));
    }
    let lists = std::iter::once(("liked".to_string(), "Liked songs".to_string(), snap.liked.clone())).chain(snap.lists.iter().cloned());
    for (id, name, keys) in lists {
        let ids: Vec<&String> = keys.iter().filter_map(|k| id_of.get(k.as_str())).collect();
        for (part, chunk) in ids.chunks(LIST_PART).enumerate().chain(ids.is_empty().then_some((0, &[][..]))) {
            entries.push((false, json!({ "id": clean(&id, 60), "name": clean(&name, 200), "part": part, "songs": chunk })));
        }
    }
    let mut pages: Vec<Vec<Value>> = vec![Vec::new()];
    let mut bytes = 0;
    let mut sum = 0xcbf2_9ce4_8422_2325u64;
    for (_, v) in entries {
        let s = v.to_string();
        sum = (sum ^ crate::yt::fnv(&s)).wrapping_mul(0x100_0000_01b3);
        if bytes + s.len() > PAGE_BYTES && pages.last().is_some_and(|p| !p.is_empty()) {
            pages.push(Vec::new());
            bytes = 0;
        }
        bytes += s.len();
        if let Some(p) = pages.last_mut() {
            p.push(v);
        }
    }
    (pages, format!("{sum:016x}"))
}

/// What the session must do with a request.
#[derive(Debug, PartialEq)]
pub enum Step {
    Reply(Value),
    Hello,
    Pair(String),
    Song {
        id: u32,
        track: Track,
        from: u64,
    },
    Cover {
        id: u32,
        track: Track,
    },
    Cancel(u32),
    Bye,
    /// The phone does not follow the protocol: the session ends.
    Close(&'static str),
}

/// The requests of one phone, and its limits.
pub struct Server {
    salt: Vec<u8>,
    pub hello: bool,
    pub types: Vec<String>,
    snap: Option<Snapshot>,
    /// Requests: a bucket of 40, refilled 10 a second.
    tokens: f64,
    at: Instant,
    refused: u32,
    library: VecDeque<Instant>,
    new_songs: VecDeque<Instant>,
    pub songs: HashSet<u32>,
    pub covers: HashSet<u32>,
}

fn err(why: &str) -> Step {
    Step::Reply(json!({ "t": "err", "why": why }))
}

fn no(t: &str, id: u32, why: Why) -> Step {
    Step::Reply(json!({ "t": t, "id": id, "st": "no", "why": why.text() }))
}

impl Server {
    pub fn new(salt: Vec<u8>) -> Server {
        Server {
            salt,
            hello: false,
            types: Vec::new(),
            snap: None,
            tokens: 40.0,
            at: Instant::now(),
            refused: 0,
            library: VecDeque::new(),
            new_songs: VecDeque::new(),
            songs: HashSet::new(),
            covers: HashSet::new(),
        }
    }

    fn take(&mut self) -> bool {
        let now = Instant::now();
        self.tokens = (self.tokens + now.duration_since(self.at).as_secs_f64() * 10.0).min(40.0);
        self.at = now;
        if self.tokens < 1.0 {
            return false;
        }
        self.tokens -= 1.0;
        true
    }

    fn within(q: &mut VecDeque<Instant>, window: Duration, max: usize) -> bool {
        while q.front().is_some_and(|t| t.elapsed() > window) {
            q.pop_front();
        }
        if q.len() >= max {
            return false;
        }
        q.push_back(Instant::now());
        true
    }

    fn snapshot(&mut self, src: &dyn Source, fresh: bool) -> Option<&Snapshot> {
        if (fresh || self.snap.is_none())
            && let Some(s) = src.snapshot()
        {
            self.snap = Some(s);
        }
        self.snap.as_ref()
    }

    /// A library id or a YouTube id, as a song of this PC (a YouTube id the library does not know is a new song).
    fn find(&mut self, src: &dyn Source, id: &str) -> Option<Track> {
        if let Some(y) = id.strip_prefix("yt:") {
            if !valid_yt(y) {
                return None;
            }
            let snap = self.snapshot(src, false);
            let known = snap.and_then(|s| {
                let mut v: Vec<&Track> = s.songs.iter().filter(|t| t.yt.as_deref() == Some(y)).collect();
                v.sort_by_key(|t| !t.local());
                v.first().map(|t| (*t).clone())
            });
            return Some(known.unwrap_or_else(|| Track { key: format!("yt:{y}"), yt: Some(y.to_string()), ..Default::default() }));
        }
        let h = id.strip_prefix("lib:").filter(|h| proof::is_hex_id(h, 8))?;
        for fresh in [false, true] {
            let salt = self.salt.clone();
            if let Some(t) = self.snapshot(src, fresh).and_then(|s| s.songs.iter().find(|t| song_id(&salt, t) == format!("lib:{h}")).cloned()) {
                return Some(t);
            }
        }
        None
    }

    /// One text message of the phone. `linked`: it is a known phone (not a pairing waiting for its person).
    pub fn request(&mut self, text: &str, linked: bool, src: &dyn Source) -> Step {
        if text.len() > MAX_TEXT {
            return Step::Close("too big");
        }
        if !self.take() {
            self.refused += 1;
            return if self.refused > 200 { Step::Close("flood") } else { err("rate") };
        }
        let Ok(m) = serde_json::from_str::<Value>(text) else { return err("bad") };
        let Some(t) = m["t"].as_str() else { return err("bad") };
        if !self.hello {
            if t != "hello" {
                return err("hello");
            }
            if m["v"].as_u64() != Some(1) {
                return Step::Reply(json!({ "t": "refused", "why": "version" }));
            }
            self.hello = true;
            self.types = phone_types(&m["types"]);
            return Step::Hello;
        }
        if t == "bye" {
            return Step::Bye;
        }
        if t == "pair" {
            return if linked { err("bad") } else { Step::Pair(clean(m["name"].as_str().unwrap_or(""), 40)) };
        }
        if !linked {
            return err("hello");
        }
        let id = match m["id"].as_u64() {
            Some(i) if (1..=0x7fff_ffff).contains(&i) => i as u32,
            _ => return err("bad"),
        };
        match t {
            "library" => {
                if !Self::within(&mut self.library, Duration::from_secs(60), LIBRARY_PER_MINUTE) {
                    return err("rate");
                }
                let page = m["page"].as_u64().unwrap_or(0) as usize;
                let salt = self.salt.clone();
                let fresh = page == 0;
                let Some(snap) = self.snapshot(src, fresh) else { return err("busy") };
                let (pages, rev) = library_pages(snap, &salt);
                let list = pages.get(page).cloned().unwrap_or_default();
                let (songs, lists): (Vec<Value>, Vec<Value>) = list.into_iter().partition(|v| v.get("title").is_some());
                Step::Reply(json!({ "t": "library", "id": id, "page": page, "pages": pages.len(), "rev": rev, "songs": songs, "lists": lists }))
            }
            "song" => {
                if self.songs.contains(&id) || self.covers.contains(&id) {
                    return err("bad");
                }
                if self.songs.len() >= SONGS_AT_ONCE {
                    return no("song", id, Why::Busy);
                }
                let Some(track) = self.find(src, m["song"].as_str().unwrap_or("")) else { return no("song", id, Why::Unknown) };
                if !src.has(&track) && !Self::within(&mut self.new_songs, Duration::from_secs(3600), NEW_PER_HOUR) {
                    return no("song", id, Why::Hour);
                }
                let from = m["from"].as_u64().unwrap_or(0).min(MAX_SONG);
                self.songs.insert(id);
                Step::Song { id, track, from }
            }
            "cover" => {
                if self.songs.contains(&id) || self.covers.contains(&id) {
                    return err("bad");
                }
                if self.covers.len() >= COVERS_AT_ONCE {
                    return no("cover", id, Why::Busy);
                }
                let Some(track) = self.find(src, m["song"].as_str().unwrap_or("")) else { return no("cover", id, Why::Unknown) };
                self.covers.insert(id);
                Step::Cover { id, track }
            }
            "cancel" => Step::Cancel(id),
            _ => err("bad"),
        }
    }

    /// A song or cover request is over (sent, refused, cancelled).
    pub fn done(&mut self, id: u32) {
        self.songs.remove(&id);
        self.covers.remove(&id);
    }
}

/// A binary message: request id, offset (high, low), then the bytes.
pub fn chunk(id: u32, offset: u64, data: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(12 + data.len());
    v.extend_from_slice(&id.to_be_bytes());
    v.extend_from_slice(&((offset >> 32) as u32).to_be_bytes());
    v.extend_from_slice(&(offset as u32).to_be_bytes());
    v.extend_from_slice(data);
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex, atomic::Ordering};

    /// A PC with a library of generated sounds (sine waves, never music), a fake cache and maybe FFmpeg.
    struct Fake {
        dir: PathBuf,
        snap: Snapshot,
        cached: Mutex<HashSet<String>>,
        fetched: Mutex<Vec<String>>,
        ffmpeg: Option<PathBuf>,
    }

    fn sine_wav(path: &Path, secs: f32) {
        let rate = 8000u32;
        let n = (rate as f32 * secs) as u32;
        let mut b = Vec::new();
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&(36 + n * 2).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&[16, 0, 0, 0, 1, 0, 1, 0]);
        b.extend_from_slice(&rate.to_le_bytes());
        b.extend_from_slice(&(rate * 2).to_le_bytes());
        b.extend_from_slice(&[2, 0, 16, 0]);
        b.extend_from_slice(b"data");
        b.extend_from_slice(&(n * 2).to_le_bytes());
        for i in 0..n {
            let v = ((i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin() * 8000.0) as i16;
            b.extend_from_slice(&v.to_le_bytes());
        }
        std::fs::write(path, b).unwrap();
    }

    impl Source for Fake {
        fn snapshot(&self) -> Option<Snapshot> {
            Some(self.snap.clone())
        }
        fn has(&self, t: &Track) -> bool {
            t.local() || self.cached.lock().unwrap().contains(&t.key)
        }
        fn fetch(&self, t: &Track, progress: &dyn Fn(u64), _stop: &AtomicBool) -> Result<PathBuf, Why> {
            let y = t.yt.clone().ok_or(Why::Unknown)?;
            if y.starts_with("broken") {
                return Err(Why::Failed);
            }
            self.fetched.lock().unwrap().push(y.clone());
            let p = self.dir.join(format!("yt-{y}.m4a"));
            // (a fake "m4a": the bytes are a WAV; enough for the paths taken here)
            sine_wav(&p, 0.5);
            progress(1234);
            self.cached.lock().unwrap().insert(t.key.clone());
            Ok(p)
        }
        fn ffmpeg(&self) -> Option<PathBuf> {
            self.ffmpeg.clone()
        }
        fn work_dir(&self) -> PathBuf {
            self.dir.join("phone")
        }
    }

    fn fake(name: &str) -> Fake {
        let dir = std::env::temp_dir().join(format!("plume-link-serve-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Music Folder")).unwrap();
        let wav = dir.join("Music Folder").join("secret name.wav");
        sine_wav(&wav, 1.0);
        let songs = vec![
            Track {
                key: format!("f:{}", wav.display()),
                title: "Sine A\u{202e}gnp.exe".into(),
                artist: "Tone".into(),
                dur: 1.0,
                path: Some(wav.clone()),
                liked: true,
                ..Default::default()
            },
            Track {
                key: "yt:aaaaaaaaaaa".into(),
                yt: Some("aaaaaaaaaaa".into()),
                title: "Sine B".into(),
                artist: "Tone".into(),
                cover: Some("https://i.ytimg.com/x.jpg".into()),
                ..Default::default()
            },
            Track {
                key: "yt:bbbbbbbbbbb".into(),
                yt: Some("bbbbbbbbbbb".into()),
                title: "Sine C".into(),
                cover: Some("file:///C:/x.jpg".into()),
                ..Default::default()
            },
        ];
        let lists = vec![("p1".to_string(), "Mine".to_string(), vec![songs[1].key.clone(), songs[0].key.clone(), "yt:gone".to_string()])];
        let liked = vec![songs[0].key.clone()];
        Fake { dir, snap: Snapshot { songs, lists, liked }, cached: Mutex::new(HashSet::new()), fetched: Mutex::new(Vec::new()), ffmpeg: None }
    }

    fn ffmpeg_here() -> Option<PathBuf> {
        let p = crate::yt::ffmpeg();
        if p.is_file() {
            return Some(p);
        }
        std::env::var_os("PATH").and_then(|path| std::env::split_paths(&path).map(|d| d.join("ffmpeg.exe")).find(|p| p.is_file()))
    }

    fn reply(s: Step) -> Value {
        match s {
            Step::Reply(v) => v,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn hello_first_then_only_the_known_requests() {
        let f = fake("hello");
        let mut s = Server::new(vec![1; 32]);
        assert_eq!(reply(s.request(r#"{"t":"library","id":1}"#, true, &f))["why"], "hello");
        assert_eq!(reply(s.request(r#"{"t":"hello","v":2}"#, true, &f))["why"], "version");
        assert_eq!(s.request(r#"{"t":"hello","v":1,"types":["audio/mp4; codecs=mp4a.40.2","audio/MPEG","video/mp4","audio/<x>",3]}"#, true, &f), Step::Hello);
        assert_eq!(s.types, vec!["audio/mp4", "audio/mpeg"]);
        for bad in [
            r#"{"t":"run","id":1,"cmd":"calc"}"#,
            r#"{"t":"path","id":1,"path":"C:\\Windows"}"#,
            r#"{"t":"set","id":1}"#,
            r#"{"t":"song","id":0,"song":"yt:aaaaaaaaaaa"}"#,
            "not json",
            r#"[1]"#,
        ] {
            assert_eq!(reply(s.request(bad, true, &f))["t"], "err", "{bad}");
        }
        // a phone still waiting for its person to accept can only say hello and pair
        let mut p = Server::new(vec![1; 32]);
        p.request(r#"{"t":"hello","v":1}"#, false, &f);
        assert_eq!(reply(p.request(r#"{"t":"library","id":1,"page":0}"#, false, &f))["why"], "hello");
        assert_eq!(p.request(r#"{"t":"pair","name":"My\nPhone\u0007"}"#, false, &f), Step::Pair("My Phone".into()));
        assert!(matches!(s.request(&"x".repeat(MAX_TEXT + 1), true, &f), Step::Close(_)));
    }

    #[test]
    fn the_library_never_holds_a_path_and_its_ids_lead_back_to_the_songs() {
        let f = fake("lib");
        let mut s = Server::new(vec![2; 32]);
        s.request(r#"{"t":"hello","v":1,"types":["audio/wav"]}"#, true, &f);
        let v = reply(s.request(r#"{"t":"library","id":7,"page":0}"#, true, &f));
        let text = v.to_string();
        assert!(!text.contains("Music Folder") && !text.contains("secret name") && !text.contains(":\\\\") && !text.contains("f:"), "{text}");
        assert!(!text.contains('\u{202e}'), "direction marks removed");
        assert_eq!(v["pages"], 1);
        let songs = v["songs"].as_array().unwrap();
        assert_eq!(songs.len(), 3);
        let local = songs.iter().find(|x| x["title"].as_str().unwrap().starts_with("Sine A")).unwrap();
        assert!(local["id"].as_str().unwrap().starts_with("lib:") && local["art"] == true && local["liked"] == true);
        assert_eq!(songs.iter().find(|x| x["title"] == "Sine B").unwrap()["cover"], "https://i.ytimg.com/x.jpg");
        assert!(songs.iter().find(|x| x["title"] == "Sine C").unwrap()["cover"].is_null(), "only https covers");
        let lists = v["lists"].as_array().unwrap();
        assert_eq!(lists[0]["id"], "liked");
        assert_eq!(lists[1]["songs"].as_array().unwrap().len(), 2, "a song the library does not have is left out");
        // the lib: id leads back to the file
        let id = local["id"].as_str().unwrap();
        match s.request(&format!(r#"{{"t":"song","id":3,"song":"{id}"}}"#), true, &f) {
            Step::Song { track, .. } => assert!(track.local()),
            o => panic!("{o:?}"),
        }
        // a made-up id, a path, a traversal: unknown
        for bad in ["lib:0000000000000000", "C:\\Windows\\win.ini", "lib:../../x", "yt:../../../..", "f:C:\\x.wav"] {
            assert_eq!(reply(s.request(&format!(r#"{{"t":"song","id":9,"song":{}}}"#, json!(bad)), true, &f))["why"], "unknown", "{bad}");
        }
        // the same song, another PC (another salt): another id
        let other = song_id(&[3; 32], &f.snap.songs[0]);
        assert_ne!(other, id);
    }

    #[test]
    fn long_libraries_come_in_pages_and_long_lists_in_parts() {
        let songs: Vec<Track> = (0..3000)
            .map(|i| Track {
                key: format!("f:C:\\Music\\{i}.mp3"),
                title: format!("Song number {i} with a fairly long title"),
                artist: "Someone".into(),
                album: "Somewhere".into(),
                ..Default::default()
            })
            .collect();
        let keys: Vec<String> = songs.iter().map(|t| t.key.clone()).collect();
        let snap = Snapshot { songs, lists: vec![("p".into(), "All".into(), keys)], liked: vec![] };
        let (pages, rev) = library_pages(&snap, &[1; 32]);
        assert!(pages.len() > 5);
        for p in &pages {
            assert!(serde_json::to_string(p).unwrap().len() < 48 * 1024);
        }
        let n: usize = pages.iter().flatten().filter(|v| v.get("title").is_some()).count();
        assert_eq!(n, 3000);
        let parts: Vec<&Value> = pages.iter().flatten().filter(|v| v["id"] == "p").collect();
        assert_eq!(parts.len(), 2);
        assert_eq!(parts.iter().map(|p| p["songs"].as_array().unwrap().len()).sum::<usize>(), 3000);
        assert!(!serde_json::to_string(&pages).unwrap().contains("C:\\\\Music"));
        assert_eq!(library_pages(&snap, &[1; 32]).1, rev, "same library, same rev");
    }

    #[test]
    fn limits_per_phone() {
        let f = fake("limits");
        let mut s = Server::new(vec![1; 32]);
        s.request(r#"{"t":"hello","v":1,"types":["audio/mp4"]}"#, true, &f);
        assert!(matches!(s.request(r#"{"t":"song","id":1,"song":"yt:aaaaaaaaaaa"}"#, true, &f), Step::Song { .. }));
        assert!(matches!(s.request(r#"{"t":"song","id":2,"song":"yt:bbbbbbbbbbb"}"#, true, &f), Step::Song { .. }));
        assert_eq!(reply(s.request(r#"{"t":"song","id":3,"song":"yt:ccccccccccc"}"#, true, &f))["why"], "busy", "one plus one ahead");
        assert_eq!(reply(s.request(r#"{"t":"song","id":1,"song":"yt:ccccccccccc"}"#, true, &f))["why"], "bad", "an id in use");
        s.done(1);
        s.done(2);
        // new songs per hour (songs the PC has already do not count)
        let mut n = 2;
        // (the two above were new songs too)
        for i in 0..NEW_PER_HOUR - 2 {
            s.tokens = 40.0;
            let y = format!("{:0>11}", i);
            n += 1;
            let r = s.request(&format!(r#"{{"t":"song","id":{},"song":"yt:{y}"}}"#, i + 10), true, &f);
            assert!(matches!(r, Step::Song { .. }), "{n}: {r:?}");
            s.done(i as u32 + 10);
        }
        s.tokens = 40.0;
        assert_eq!(reply(s.request(r#"{"t":"song","id":500,"song":"yt:zzzzzzzzzzz"}"#, true, &f))["why"], "hour");
        f.cached.lock().unwrap().insert("yt:aaaaaaaaaaa".into());
        assert!(matches!(s.request(r#"{"t":"song","id":501,"song":"yt:aaaaaaaaaaa"}"#, true, &f), Step::Song { .. }), "a song the PC has: always");
        // a flood of requests
        let mut s = Server::new(vec![1; 32]);
        s.request(r#"{"t":"hello","v":1}"#, true, &f);
        let refused = (0..100).filter(|_| matches!(s.request(r#"{"t":"cancel","id":5}"#, true, &f), Step::Reply(ref v) if v["why"] == "rate")).count();
        assert!(refused >= 50, "{refused}");
        let closed = (0..300).any(|_| matches!(s.request(r#"{"t":"cancel","id":5}"#, true, &f), Step::Close(_)));
        assert!(closed);
        // the library: 20 a minute
        let mut s = Server::new(vec![1; 32]);
        s.request(r#"{"t":"hello","v":1}"#, true, &f);
        let ok = (0..25).filter(|_| matches!(s.request(r#"{"t":"library","id":1,"page":0}"#, true, &f), Step::Reply(ref v) if v["t"] == "library")).count();
        assert_eq!(ok, LIBRARY_PER_MINUTE);
    }

    #[test]
    fn songs_go_as_they_are_or_converted_and_never_without_ffmpeg() {
        let mut f = fake("formats");
        let stop = AtomicBool::new(false);
        let wav = f.snap.songs[0].clone();
        // the phone plays WAV: the file as it is
        let r = prepare_song(&f, &wav, &["audio/wav".into()], &|_| {}, &stop).unwrap();
        assert_eq!((r.mime, r.path.clone()), ("audio/wav", wav.path.clone().unwrap()));
        assert_eq!(r.sha256, sha256_file(wav.path.as_ref().unwrap()).unwrap());
        assert_eq!(r.size, std::fs::metadata(wav.path.as_ref().unwrap()).unwrap().len());
        // it does not, and there is no FFmpeg: "needs FFmpeg"
        assert_eq!(prepare_song(&f, &wav, &["audio/mp4".into()], &|_| {}, &stop), Err(Why::Ffmpeg));
        // a song the PC fetches: the same pipeline as playing it (here a fake), progress said
        let yt = f.snap.songs[1].clone();
        let seen = Mutex::new(0u64);
        f.ffmpeg = None;
        let r = prepare_song(&f, &yt, &["audio/mp4".into()], &|b| *seen.lock().unwrap() = b, &stop).unwrap();
        assert_eq!(r.mime, "audio/mp4");
        assert_eq!(*seen.lock().unwrap(), 1234);
        assert_eq!(f.fetched.lock().unwrap().as_slice(), ["aaaaaaaaaaa"]);
        let broken = Track { key: "yt:broken00000".into(), yt: Some("broken00000".into()), ..Default::default() };
        assert_eq!(prepare_song(&f, &broken, &["audio/mp4".into()], &|_| {}, &stop), Err(Why::Failed));
        stop.store(true, Ordering::Release);
        assert_eq!(prepare_song(&f, &yt, &["audio/mp4".into()], &|_| {}, &stop), Err(Why::Cancel));
        stop.store(false, Ordering::Release);
        // with FFmpeg (this PC's, when there is one): WAV -> AAC in M4A
        let Some(ff) = ffmpeg_here() else {
            eprintln!("(no FFmpeg on this PC: the conversion itself is tried by link_e2e.mjs)");
            return;
        };
        f.ffmpeg = Some(ff);
        let r = prepare_song(&f, &wav, &["audio/mp4".into(), "audio/mpeg".into()], &|_| {}, &stop).unwrap();
        assert_eq!(r.mime, "audio/mp4");
        assert!(r.path.starts_with(f.work_dir()));
        let head = std::fs::read(&r.path).unwrap();
        assert_eq!(head.get(4..8), Some(&b"ftyp"[..]), "an MP4 file");
        assert_eq!(r.sha256, sha256_file(&r.path).unwrap());
        // asked again (a resume): the same bytes
        let again = prepare_song(&f, &wav, &["audio/mp4".into()], &|_| {}, &stop).unwrap();
        assert_eq!(again.sha256, r.sha256);
    }

    #[test]
    fn chunks_carry_their_request_and_offset() {
        let c = chunk(7, (1u64 << 32) + 5, b"abc");
        assert_eq!(c, [0, 0, 0, 7, 0, 0, 0, 1, 0, 0, 0, 5, b'a', b'b', b'c']);
    }

    #[test]
    fn covers_only_from_files_of_the_pc() {
        let f = fake("covers");
        assert_eq!(prepare_cover(&f.snap.songs[1]), Err(Why::None), "a YouTube song: its https address is in the library");
        assert_eq!(prepare_cover(&f.snap.songs[0]), Err(Why::None), "a WAV without a picture");
    }
}
