//! Makes a file from a clip: a part of it with nothing encoded again, a smaller one that fits under a limit, or a tall
//! one for phones. In the background, on what the game does not use.
//!
//! Every file made here is laid out by [`head`]: the index first, no "edit list" (players do not agree on them), the
//! first picture and the first sound at 0. The original is only read.

use crate::{
    engine::{
        self,
        card::Card,
        clock::SECOND,
        convert,
        encode::{self, Care, Encoder},
        mf::{self, Video},
        mp4::{self, AAC, PICTURE, SOUND, Shape, Sound, be16, be32, be64, boxed, full, matrix},
        sound::{Aac, Lane},
    },
    files,
    mp4read::{Facts, Movie, Picture, Track, boxes},
    video::{self, Hold},
};
use std::{
    fs::{File, OpenOptions},
    io::{ErrorKind, Read, Seek, SeekFrom, Write},
    mem::ManuallyDrop,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{GENERIC_READ, GENERIC_WRITE, HANDLE, RECT},
        Graphics::{
            Direct3D11::*,
            Dxgi::Common::{DXGI_FORMAT_NV12, DXGI_RATIONAL, DXGI_SAMPLE_DESC},
            Gdi::HMONITOR,
        },
        Media::{MediaFoundation::*, timeBeginPeriod, timeEndPeriod},
        Storage::FileSystem::{DELETE, FILE_DISPOSITION_INFO, FILE_SHARE_READ, FileDispositionInfo, SetFileInformationByHandle},
        System::{
            Com::{COINIT_MULTITHREADED, CoInitializeEx, StructuredStorage::PROPVARIANT},
            Threading::*,
        },
    },
    core::{GUID, Interface},
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Make {
    /// The pictures and the sound as they are, from a whole picture: a copy.
    Part,
    /// Encoded again to weigh less than this many bytes.
    Under(u64),
    /// A picture taller than wide (9:16), cut in the original: `at` goes from its left (0) to its right (1).
    Tall { at: f32 },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub file: PathBuf,
    /// The part, in seconds.
    pub from: f64,
    pub until: f64,
    pub make: Make,
    /// The new file: never the original. It has its name only once it is whole.
    pub to: PathBuf,
    /// Written in it.
    pub title: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fail {
    /// The clip cannot be read.
    Read,
    /// The graphics card refused.
    Encoder,
    /// The part is too long to be watchable under that limit.
    TooLong,
    /// The disk is full, or refuses.
    Write,
    /// It was asked to stop.
    Stopped,
}

type Res<T> = Result<T, Fail>;

/// The graphics card refused, at this step.
fn refused(step: &'static str) -> impl Fn(windows::core::Error) -> Fail {
    move |e| {
        engine::encode::gave_up(step, &e);
        Fail::Encoder
    }
}

/// What the worker and its owner tell each other.
#[derive(Default)]
struct Link {
    stop: AtomicBool,
    /// In thousandths; and where what goes on now started (something had to be done before).
    done: AtomicU32,
    from: AtomicU32,
}

impl Link {
    fn check(&self) -> Res<()> {
        if self.stop.load(Relaxed) { Err(Fail::Stopped) } else { Ok(()) }
    }

    fn tell(&self, part: f64) {
        let from = self.from.load(Relaxed);
        self.done.store(from + (part.clamp(0.0, 1.0) * (1000 - from.min(1000)) as f64) as u32, Relaxed);
    }
}

/// A job going on; it stops when this is dropped.
pub struct Work(Arc<Link>);

impl Work {
    /// `done` is called once, from the worker's thread.
    pub fn start(job: Job, done: impl FnOnce(Result<PathBuf, Fail>) + Send + 'static) -> Work {
        let link = Arc::new(Link::default());
        let l = link.clone();
        // (kept here too: it is answered even when Windows has no thread left)
        let done = Arc::new(Mutex::new(Some(done)));
        let kept = done.clone();
        let answer = move |r| {
            if let Some(f) = done.lock().unwrap_or_else(|e| e.into_inner()).take() {
                f(r);
            }
        };
        let thread = std::thread::Builder::new().name("made".into()).spawn(move || {
            crate::sys::gently();
            // (Windows' sound encoder is one of its COM objects)
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            answer(run(&job, &l));
            #[cfg(feature = "test-hook")]
            if std::env::var_os("PLUME_REPLAY_TIMES").is_some() {
                crate::bench::cost(1.0);
            }
        });
        if thread.is_err()
            && let Some(f) = kept.lock().unwrap_or_else(|e| e.into_inner()).take()
        {
            f(Err(Fail::Encoder));
        }
        Work(link)
    }

    /// 0 to 1.
    pub fn progress(&self) -> f32 {
        self.0.done.load(Relaxed) as f32 / 1000.0
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        self.0.stop.store(true, Relaxed);
    }
}

/// About how many bytes a job would give, for a clip of `size` bytes.
pub fn guess(f: &Facts, size: u64, from: f64, until: f64, make: Make) -> u64 {
    let secs = (until.min(f.secs) - from.max(0.0)).max(0.0);
    // the bytes before a moment: known at each whole picture, about even between two
    let before = |t: f64| {
        let i = f.whole.partition_point(|w| *w <= t).max(1) - 1;
        let (Some(a), Some(b), Some(at)) = (f.heavy.get(i), f.heavy.get(i + 1), f.whole.get(i)) else { return size as f64 * t / f.secs.max(0.1) };
        let next = f.whole.get(i + 1).copied().unwrap_or(f.secs);
        *a as f64 + b.saturating_sub(*a) as f64 * ((t - at) / (next - at).max(0.001)).clamp(0.0, 1.0)
    };
    // (a part starts with a whole picture)
    let start = f.whole.iter().rev().find(|w| **w <= from + SAME).copied().unwrap_or(from);
    let sounds = f.sounds.len() as f64;
    let index = 800.0 + 600.0 * sounds + secs * (4.0 * f.fps + 60.0 + 240.0 * sounds);
    let part = (before(until.min(f.secs)) - before(start) + index).max(0.0) as u64;
    let part = if secs > 0.0 { part.min(size) } else { 0 };
    match make {
        Make::Part => part,
        Make::Under(limit) => part.min(aim(limit)),
        Make::Tall { .. } => {
            let (w, h) = tall_size(f.w, f.h);
            ((encode::bits(w, h, rate(f.fps, 60.0).1, TALL) as f64 + 160_000.0) / 8.0 * secs) as u64
        }
    }
}

/// What is aimed at for a limit: a place that counts its megabytes another way must take the file too.
fn aim(limit: u64) -> u64 {
    limit / 100 * 95
}

/// The bits a second `limit` leaves for all.
fn room(limit: u64, secs: f64) -> u64 {
    (aim(limit) as f64 * 8.0 / secs.max(0.1)) as u64
}

/// Two moments closer than this are the same, in seconds (no picture lasts so little).
const SAME: f64 = 0.002;
/// The sound when bits are counted.
const THIN: u32 = 96_000;
/// How sharp the pictures for phones are (see [`encode::bits`]): 12 Mbit/s for 1080 × 1920.
const TALL: &str = "light";
/// A turn of the file: each track has this much of a second in turn, so that a player finds them side by side.
const TURN: f64 = 0.5;
/// Copied at once.
const BLOCK: usize = 4 << 20;

fn units(v: i64, from: u32, to: u32) -> i64 {
    let (v, from, to) = (v as i128 * to as i128, from.max(1) as i128, 2);
    ((v * to + from).div_euclid(from * to)) as i64
}

fn run(job: &Job, link: &Link) -> Res<PathBuf> {
    link.check()?;
    if job.to == job.file {
        return Err(Fail::Write);
    }
    let mut source = File::open(&job.file).map_err(|_| Fail::Read)?;
    let movie = Movie::read(&mut source).ok_or(Fail::Read)?;
    // Resolve "to the end" from the opened file before converting seconds to track ticks.
    let job = &Job { until: job.until.min(movie.facts().secs), ..job.clone() };
    let (tmp, out) = new_file(&job.to)?;
    let r = make(job, &movie, &mut source, out, &tmp, link).and_then(|f| {
        f.sync_all().map_err(|_| Fail::Write)?;
        link.check()?;
        fleeting(&f, false);
        drop(f);
        // (a file that took this name meanwhile keeps it)
        let to = if job.to.exists() {
            let stem = job.to.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            files::free_path(job.to.parent().unwrap_or(Path::new("")), &stem, "mp4")
        } else {
            job.to.clone()
        };
        files::name_patiently(&tmp, &to, 30).map_err(|_| Fail::Write)?;
        Ok(to)
    });
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    link.tell(1.0);
    r
}

/// The file that is written before it has its name. No other job has it: one that was asked to stop may still be there
/// when the next one, of the same name, starts.
fn new_file(to: &Path) -> Res<(PathBuf, File)> {
    for n in 1..100 {
        let mut p = to.as_os_str().to_owned();
        if n > 1 {
            p.push(format!(".{n}"));
        }
        let p = files::undone(Path::new(&p));
        let open = || {
            let access = GENERIC_READ.0 | GENERIC_WRITE.0 | DELETE.0;
            OpenOptions::new().write(true).create_new(true).access_mode(access).share_mode(FILE_SHARE_READ.0).open(&p)
        };
        let f = match open() {
            // (left by a PC that was turned off: one that is being written cannot be removed)
            Err(e) if e.kind() == ErrorKind::AlreadyExists && std::fs::remove_file(&p).is_ok() => open(),
            r => r,
        };
        match f {
            Ok(f) => {
                fleeting(&f, true);
                return Ok((p, f));
            }
            Err(e) if matches!(e.kind(), ErrorKind::AlreadyExists | ErrorKind::PermissionDenied) => {}
            Err(_) => break,
        }
    }
    Err(Fail::Write)
}

/// `on`: Windows removes the file when it is closed, even if this program ends in the middle of it.
fn fleeting(f: &File, on: bool) {
    let d = FILE_DISPOSITION_INFO { DeleteFile: on };
    unsafe {
        let _ = SetFileInformationByHandle(HANDLE(f.as_raw_handle()), FileDispositionInfo, &d as *const _ as _, size_of_val(&d) as u32);
    }
}

/// Writes in `out`, whose name is `tmp` for now.
fn make(job: &Job, movie: &Movie, source: &mut File, mut out: File, tmp: &Path, link: &Link) -> Res<File> {
    let about = |from: f64| About {
        title: &job.title,
        when: if movie.when == 0 { 0 } else { movie.when.saturating_add(from as u32) },
        first: first_box(movie, matches!(job.make, Make::Tall { .. })),
    };
    match job.make {
        Make::Part => {
            let (from, lines) = part(movie, job.from, job.until, true)?;
            copy(lines, &about(from), source, out, WRITTEN, link)
        }
        Make::Under(limit) => {
            // as it is, if it fits: nothing is encoded for nothing
            let (from, mut lines) = part(movie, job.from, job.until, false)?;
            if lay(&mut lines, &about(from)).1 <= limit {
                return copy(lines, &about(from), source, out, WRITTEN, link);
            }
            drop(lines);
            if movie.pieces {
                return plain(job, movie, source, out, tmp, link);
            }
            let about = About { first: first_box(movie, true), ..about(job.from) };
            under(job, movie, source, &about, limit, out, link)
        }
        Make::Tall { .. } if movie.pieces => plain(job, movie, source, out, tmp, link),
        Make::Tall { at } => {
            let show = Show::of(movie, job.from, job.until, 60.0)?;
            let t = &movie.picture;
            let (w, h) = tall_size(t.w, t.h);
            let mut sound = movie.heard().and_then(|s| Line::sound(s, show.from, show.until));
            let _media = mf::Session::start().map_err(|_| Fail::Encoder)?;
            // (phones play this kind of sound, not all the others)
            if let Some(s) = movie.heard().filter(|s| s.code != *b"mp4a")
                && let Ok(l) = new_sound(&job.file, movie, s, &show, 160_000, link)
            {
                sound = Some(l);
            }
            // (bits enough for a phone: quick rather than fine; it can be cut again at each second)
            let care = Care { fine: 0, whole: show.fps, last: true };
            let want = Want { w, h, bits: encode::bits(w, h, show.fps, TALL), care, crop: tall_crop(t.w, t.h, at), most: None };
            remake(job, movie, source, &show, &want, sound.as_ref(), &about(job.from), &mut out, link)?;
            Ok(out)
        }
    }
}

/// Windows plays a file written in pieces, but does not always find a moment in it: it is given a plain copy.
fn plain(job: &Job, movie: &Movie, source: &mut File, out: File, tmp: &Path, link: &Link) -> Res<File> {
    let side = files::undone(&tmp.with_extension("plain"));
    let go = || {
        // (from its beginning: sound is cut between two packets, and this must not happen twice; a little more than is asked,
        // for it ends where the pictures allow it)
        let (from, lines) = part(movie, 0.0, job.until + 0.5, false)?;
        let about = About { title: "", when: if movie.when == 0 { 0 } else { movie.when.saturating_add(from as u32) }, first: first_box(movie, false) };
        // (closed, then only read: Windows refuses a file that is still being written)
        drop(copy(lines, &about, source, File::create(&side).map_err(|_| Fail::Write)?, 0.05, link)?);
        link.from.store(50, Relaxed);
        let mut source = File::open(&side).map_err(|_| Fail::Read)?;
        let movie = Movie::read(&mut source).filter(|m| !m.pieces).ok_or(Fail::Read)?;
        make(&Job { file: side.clone(), from: job.from - from, until: job.until - from, ..job.clone() }, &movie, &mut source, out, tmp, link)
    };
    let r = go();
    let _ = std::fs::remove_file(&side);
    r
}

// ---- a new file: its tracks, its index ----

/// Where bytes of a track are: in the clip, or in [`Line::own`].
type Bytes = (u64, u64);

/// Packets that are side by side in the new file.
#[derive(Clone, Debug, Default)]
struct Stretch {
    turn: u32,
    n: u32,
    kind: u32,
    bytes: Vec<Bytes>,
    /// Where it is in the new file.
    out: u64,
}

/// A track of the new file.
#[derive(Clone, Debug, Default)]
struct Line {
    /// The track's box it follows: all that is not said here is copied from it.
    like: Vec<u8>,
    scale: u32,
    end: i64,
    /// How many last how long; how many are shown how much later than they are decoded; the whole ones, from 1.
    times: Vec<(u32, u32)>,
    late: Vec<(u32, u32)>,
    keys: Option<Vec<u32>>,
    /// The size of each packet, or of all.
    same: u32,
    sizes: Vec<u32>,
    n: u32,
    stretches: Vec<Stretch>,
    /// Bytes that are not in the clip.
    own: Option<Vec<u8>>,
}

fn count<T: PartialEq + Copy>(v: impl IntoIterator<Item = T>) -> Vec<(u32, T)> {
    let mut out: Vec<(u32, T)> = vec![];
    for x in v {
        match out.last_mut() {
            Some(l) if l.1 == x => l.0 += 1,
            _ => out.push((1, x)),
        }
    }
    out
}

impl Line {
    /// Packets `a` to `b` of the clip follow, in this turn.
    fn follow(&mut self, t: &Track, a: u32, b: u32, turn: u32) {
        for p in t.places(a, b) {
            match self.stretches.last_mut() {
                Some(s) if s.turn == turn && s.kind == p.kind => {
                    s.n += p.n;
                    match s.bytes.last_mut() {
                        Some(l) if l.0 + l.1 == p.at => l.1 += p.len,
                        _ => s.bytes.push((p.at, p.len)),
                    }
                }
                _ => self.stretches.push(Stretch { turn, n: p.n, kind: p.kind, bytes: vec![(p.at, p.len)], out: 0 }),
            }
        }
        let (same, each) = t.sizes(a, b);
        self.same = same;
        self.sizes.extend_from_slice(each.unwrap_or(&[]));
        self.n += b - a;
    }

    /// The pictures from `key` (its number) to the last one shown before `until` ([`SAME`] is off it already). Also when the first is shown and
    /// where the last ends, in the track's units.
    fn pictures(t: &Track, all: &[Picture], key: usize, until: i64) -> Res<(Line, i64, i64)> {
        let from = all[key].at;
        // (some encoders lay after a whole picture a few that are shown before it, and need what is before)
        let kept: Vec<usize> = (key..all.len()).filter(|i| *i == key || all[*i].at > from).collect();
        // it can end only where nothing that is left out is shown before something that is kept: nearest to `until`
        let mut soonest = vec![i64::MAX; kept.len() + 1];
        for (n, i) in kept.iter().enumerate().rev() {
            soonest[n] = soonest[n + 1].min(all[*i].at);
        }
        let (mut last, mut best, mut off) = (i64::MIN, 1, i64::MAX);
        for (n, i) in kept.iter().enumerate() {
            last = last.max(all[*i].at);
            let next = soonest[n + 1];
            if last < next {
                let end = if next == i64::MAX { last } else { next };
                // (the pictures from `until` on are left out; a few of them stay when others need them)
                let d = if last < until && next >= until { 0 } else { (end - until).abs().max(1) };
                if d < off {
                    (best, off) = (n + 1, d);
                }
            }
        }
        let kept = &kept[..best];
        last = kept.iter().map(|i| all[*i].at).max().unwrap_or(from);
        let next = soonest[best];
        let end = if next == i64::MAX { t.end().max(last + 1) } else { next };
        let end = stay(last, end, until + (SAME * t.scale as f64) as i64, t.scale);

        // when each is decoded: never after it is shown, always after the one before. The first is shown at 0, so that
        // no player has a beginning to leave out.
        let plain = kept.windows(2).all(|w| all[w[0]].at < all[w[1]].at);
        let fine = if plain { 1 } else { (PICTURE / t.scale.max(1) + 1) * 8 };
        let scale = t.scale.checked_mul(fine).ok_or(Fail::Read)?;
        let long = (end - from).checked_mul(fine as i64).filter(|l| *l < i64::MAX / 4).ok_or(Fail::Read)?;
        let shown: Vec<i64> = kept.iter().map(|i| (all[*i].at - from) * fine as i64).collect();
        let mut done = shown.clone();
        for i in (0..done.len().saturating_sub(1)).rev() {
            done[i] = done[i].min(done[i + 1] - 1);
        }
        if done[0] != 0 {
            return Err(Fail::Read);
        }
        let step = |i: usize| u32::try_from(done.get(i + 1).copied().unwrap_or(long) - done[i]).unwrap_or(0);
        let mut l = Line { like: t.boxed.clone(), scale, end: long, times: count((0..done.len()).map(step)), ..Default::default() };
        if !plain {
            l.late = count(shown.iter().zip(&done).map(|(s, d)| (s - d) as u32));
        }
        l.keys = Some(kept.iter().enumerate().filter(|(_, i)| all[**i].key).map(|(n, _)| n as u32 + 1).collect());
        // side by side as long as nothing is left out between two, and the turn is the same
        let turn = |n: usize| (done[n] as f64 / scale as f64 / TURN) as u32;
        let mut n = 0;
        while n < kept.len() {
            let mut m = n + 1;
            while m < kept.len() && kept[m] == kept[m - 1] + 1 && turn(m) == turn(n) {
                m += 1;
            }
            l.follow(t, kept[n] as u32, kept[m - 1] as u32 + 1, turn(n));
            n = m;
        }
        Ok((l, from, end))
    }

    /// The packets of a sound between two moments of the clip (seconds), to half a packet.
    fn sound(t: &Track, from: f64, until: f64) -> Option<Line> {
        let at = |s: f64| (s * t.scale as f64).round() as i64 + t.shift;
        let (a, b) = (nearest(t, at(from)), nearest(t, at(until)));
        if a >= b {
            return None;
        }
        let mut l = Line { like: t.boxed.clone(), scale: t.scale, ..Default::default() };
        let mut turns: Vec<(u32, u32, u32)> = vec![];
        let start = at(from);
        for (i, r) in t.runs().iter().enumerate() {
            let last = t.runs().get(i + 1).map_or(t.count(), |n| n.first).min(b);
            let mut n = r.first.max(a);
            if n >= last {
                continue;
            }
            if l.times.is_empty() {
                // it starts later than the picture: its first packet lasts until the second one's place
                let gap = r.at + (n - r.first) as i64 * r.each as i64 - start;
                if gap > r.each as i64 / 2 {
                    l.times.push((1, u32::try_from(gap + r.each as i64).ok()?));
                    l.times.push((last - n - 1, r.each));
                } else {
                    l.times.push((last - n, r.each));
                }
            } else {
                l.times.push((last - n, r.each));
            }
            // (a stretch of the file for each turn)
            while n < last {
                let at = (r.at + (n - r.first) as i64 * r.each as i64 - start).max(0) as f64 / t.scale as f64;
                let turn = (at / TURN) as u32;
                let end = start + ((turn as f64 + 1.0) * TURN * t.scale as f64) as i64;
                let more = (end - r.at + r.each.max(1) as i64 - 1).max(0) / r.each.max(1) as i64;
                let m = (r.first as i64 + more).clamp(n as i64 + 1, last as i64) as u32;
                turns.push((n, m, turn));
                n = m;
            }
        }
        l.times.retain(|t| t.0 > 0);
        l.end = l.times.iter().map(|t| t.0 as i64 * t.1 as i64).sum();
        for (n, m, turn) in turns {
            l.follow(t, n, m, turn);
        }
        Some(l)
    }

    /// Bytes of its packets.
    fn bytes(&self) -> u64 {
        self.stretches.iter().flat_map(|s| &s.bytes).map(|b| b.1).sum()
    }
}

/// Where the last picture ends: when the next one comes, or with the part when it stays longer.
fn stay(last: i64, next: i64, until: i64, scale: u32) -> i64 {
    next.min(until.max(last + scale as i64 / 30)).max(last + 1)
}

/// The first packet of a sound that starts at `at` or later, to half a packet.
fn nearest(t: &Track, at: i64) -> u32 {
    let mut end = 0;
    for (i, r) in t.runs().iter().enumerate() {
        end = t.runs().get(i + 1).map_or(t.count(), |n| n.first);
        let each = r.each as i64;
        let late = at - each / 2 - r.at;
        if late <= 0 {
            return r.first;
        }
        if each > 0 && (late + each - 1) / each < (end - r.first) as i64 {
            return r.first + ((late + each - 1) / each) as u32;
        }
    }
    end
}

/// A part of a clip as it is: when it starts, and its tracks. `every`: all its sounds, not only the one that is heard.
fn part(m: &Movie, from: f64, until: f64, every: bool) -> Res<(f64, Vec<Line>)> {
    let t = &m.picture;
    let of = |s: f64| (s * t.scale as f64).round() as i64;
    let all = t.pictures();
    // (the last whole picture that is not after; at worst the first one)
    let first = all.iter().enumerate().filter(|(_, p)| p.key && p.at <= of(from + SAME)).max_by_key(|(_, p)| p.at);
    let (key, _) = first.or_else(|| all.iter().enumerate().find(|(_, p)| p.key)).ok_or(Fail::Read)?;
    let until = of((until - SAME).max(0.0)).max(all[key].at + 1);
    let (line, start, end) = Line::pictures(t, &all, key, until)?;
    let secs = |v: i64| v as f64 / t.scale as f64;
    let mut lines = vec![line];
    let heard = m.heard().into_iter();
    let sounds: Vec<&Track> = if every { m.sounds.iter().collect() } else { heard.collect() };
    lines.extend(sounds.into_iter().filter_map(|s| Line::sound(s, secs(start), secs(end))));
    Ok((secs(start).max(0.0), lines))
}

/// What is written about the new file.
struct About<'a> {
    title: &'a str,
    when: u32,
    /// Its first box.
    first: Vec<u8>,
}

/// `new`: its pictures are encoded again.
fn first_box(m: &Movie, new: bool) -> Vec<u8> {
    if let Some(b) = m.quicktime.as_ref().filter(|_| !new) {
        return b.clone();
    }
    let mut o = vec![];
    boxed(&mut o, b"ftyp", |o| {
        o.extend(b"isom");
        be32(o, 0x200);
        o.extend(if new || matches!(&m.picture.code, b"avc1" | b"avc3") { &b"isomiso2avc1mp41"[..] } else { &b"isomiso2mp41"[..] });
    });
    o
}

/// The index of a file: all that is before its data.
fn head(lines: &[Line], a: &About) -> Vec<u8> {
    let mut o = a.first.clone();
    let long = |l: &Line| (l.end as i128 * 1000 / l.scale.max(1) as i128) as u32;
    boxed(&mut o, b"moov", |o| {
        full(o, b"mvhd", 0, 0, |o| {
            be32(o, a.when);
            be32(o, a.when);
            be32(o, 1000);
            be32(o, lines.iter().map(long).max().unwrap_or(0));
            be32(o, 0x1_0000);
            be16(o, 0x100);
            o.extend([0; 10]);
            matrix(o);
            o.extend([0; 24]);
            be32(o, lines.len() as u32 + 1);
        });
        for (k, l) in lines.iter().enumerate() {
            boxed(o, b"trak", |o| track(o, l, k as u32 + 1, a.when, long(l)));
        }
        if !a.title.is_empty() {
            boxed(o, b"udta", |o| {
                full(o, b"meta", 0, 0, |o| {
                    full(o, b"hdlr", 0, 0, |o| {
                        be32(o, 0);
                        o.extend(b"mdirappl");
                        o.extend([0; 9]);
                    });
                    boxed(o, b"ilst", |o| {
                        boxed(o, &[0xa9, b'n', b'a', b'm'], |o| {
                            boxed(o, b"data", |o| {
                                be32(o, 1);
                                be32(o, 0);
                                o.extend(a.title.as_bytes());
                            })
                        })
                    });
                })
            });
        }
    });
    o
}

/// A track's box: the one it follows, with other times and other places.
fn track(o: &mut Vec<u8>, l: &Line, id: u32, when: u32, long: u32) {
    for (name, d, whole) in boxes(&l.like) {
        match &name {
            b"tkhd" => {
                let flags = d.get(1..4).map_or(0, |f| u32::from_be_bytes([0, f[0], f[1], f[2]]));
                full(o, b"tkhd", 0, flags, |o| {
                    be32(o, when);
                    be32(o, when);
                    be32(o, id);
                    be32(o, 0);
                    be32(o, long);
                    // (the rest is the same whatever the version: how it is laid on the screen, its size)
                    o.extend(d.len().checked_sub(60).map_or(&[0; 60][..], |n| &d[n..]));
                });
            }
            b"udta" => o.extend(whole),
            b"mdia" => boxed(o, b"mdia", |o| {
                for (name, d, whole) in boxes(d) {
                    match &name {
                        b"mdhd" => full(o, b"mdhd", 1, 0, |o| {
                            be64(o, when as u64);
                            be64(o, when as u64);
                            be32(o, l.scale);
                            be64(o, l.end as u64);
                            // the language
                            o.extend(d.len().checked_sub(4).map_or(&[0x55, 0xc4, 0, 0][..], |n| &d[n..]));
                        }),
                        b"minf" => boxed(o, b"minf", |o| {
                            for (name, d, whole) in boxes(d) {
                                match &name {
                                    b"stbl" => boxed(o, b"stbl", |o| tables(o, l, d)),
                                    _ => o.extend(whole),
                                }
                            }
                        }),
                        _ => o.extend(whole),
                    }
                }
            }),
            // (what is left out at the beginning is told in "edts", what goes with another track in "tref": no longer
            // true)
            _ => {}
        }
    }
}

fn tables(o: &mut Vec<u8>, l: &Line, like: &[u8]) {
    let table = |o: &mut Vec<u8>, name: &[u8; 4], rows: &mut dyn Iterator<Item = [u32; 2]>, n: usize| {
        full(o, name, 0, 0, |o| {
            be32(o, n as u32);
            rows.for_each(|r| r.iter().for_each(|v| be32(o, *v)));
        });
    };
    boxes(like).filter(|b| b.0 == *b"stsd").for_each(|b| o.extend(b.2));
    table(o, b"stts", &mut l.times.iter().map(|t| [t.0, t.1]), l.times.len());
    if !l.late.is_empty() {
        table(o, b"ctts", &mut l.late.iter().map(|t| [t.0, t.1]), l.late.len());
    }
    if let Some(k) = &l.keys {
        full(o, b"stss", 0, 0, |o| {
            be32(o, k.len() as u32);
            k.iter().for_each(|v| be32(o, *v));
        });
    }
    let mut rows: Vec<[u32; 3]> = vec![];
    for (i, s) in l.stretches.iter().enumerate() {
        if rows.last().is_none_or(|r| r[1..] != [s.n, s.kind]) {
            rows.push([i as u32 + 1, s.n, s.kind]);
        }
    }
    full(o, b"stsc", 0, 0, |o| {
        be32(o, rows.len() as u32);
        rows.iter().flatten().for_each(|v| be32(o, *v));
    });
    full(o, b"stsz", 0, 0, |o| {
        be32(o, l.same);
        be32(o, l.n);
        l.sizes.iter().for_each(|v| be32(o, *v));
    });
    full(o, b"co64", 0, 0, |o| {
        be32(o, l.stretches.len() as u32);
        l.stretches.iter().for_each(|s| be64(o, s.out));
    });
    // each packet of AAC needs the one before to sound right: said again when the clip says it of all of them
    let group = |name: &[u8; 4]| boxes(like).find(|b| b.0 == *name && b.1.get(4..8) == Some(b"roll"));
    if let (Some(what), Some(who)) = (group(b"sgpd"), group(b"sbgp"))
        && who.1.first() == Some(&0)
        && who.1.get(8..12) == Some(&[0, 0, 0, 1])
        && who.1.get(16..20) == Some(&[0, 0, 0, 1])
    {
        o.extend(what.2);
        full(o, b"sbgp", 0, 0, |o| {
            o.extend(b"roll");
            be32(o, 1);
            be32(o, l.n);
            be32(o, 1);
        });
    }
}

/// Gives each stretch its place, in turns. The head of the file, and how long the whole file is.
fn lay(lines: &mut [Line], a: &About) -> (Vec<u8>, u64, Vec<(usize, usize)>) {
    // (the index has the same size whatever the places it tells)
    let mut at = head(lines, a).len() as u64 + 16;
    let start = at;
    let mut order: Vec<(u32, usize, usize)> =
        lines.iter().enumerate().flat_map(|(k, l)| l.stretches.iter().enumerate().map(move |(i, s)| (s.turn, k, i))).collect();
    order.sort_unstable();
    for (_, k, i) in &order {
        let s = &mut lines[*k].stretches[*i];
        s.out = at;
        at += s.bytes.iter().map(|b| b.1).sum::<u64>();
    }
    let mut h = head(lines, a);
    data_box(&mut h, at - start);
    (h, at, order.into_iter().map(|(_, k, i)| (k, i)).collect())
}

/// The head of the box of the data, its size on eight bytes.
fn data_box(o: &mut Vec<u8>, bytes: u64) {
    be32(o, 1);
    o.extend(b"mdat");
    be64(o, bytes + 16);
}

/// Copies bytes of the clip in large blocks.
struct Pipe<'a> {
    source: &'a mut File,
    /// Where the clip is read next.
    at: u64,
    out: &'a mut File,
    buf: Vec<u8>,
    written: u64,
}

impl<'a> Pipe<'a> {
    fn new(source: &'a mut File, out: &'a mut File) -> Pipe<'a> {
        Pipe { source, at: u64::MAX, out, buf: Vec::with_capacity(BLOCK), written: 0 }
    }

    fn put(&mut self, mut d: &[u8]) -> Res<()> {
        while !d.is_empty() {
            let (a, b) = d.split_at(d.len().min(BLOCK - self.buf.len()));
            self.buf.extend_from_slice(a);
            d = b;
            if self.buf.len() == BLOCK {
                self.flush()?;
            }
        }
        Ok(())
    }

    fn copy(&mut self, (at, mut len): Bytes) -> Res<()> {
        if self.at != at {
            self.source.seek(SeekFrom::Start(at)).map_err(|_| Fail::Read)?;
        }
        self.at = at + len;
        while len > 0 {
            let have = self.buf.len();
            let n = len.min((BLOCK - have) as u64) as usize;
            self.buf.resize(have + n, 0);
            self.source.read_exact(&mut self.buf[have..]).map_err(|_| Fail::Read)?;
            len -= n as u64;
            if self.buf.len() == BLOCK {
                self.flush()?;
            }
        }
        Ok(())
    }

    fn stretch(&mut self, l: &Line, s: &Stretch) -> Res<()> {
        s.bytes.iter().try_for_each(|b| match &l.own {
            Some(own) => self.put(own.get(b.0 as usize..(b.0 + b.1) as usize).ok_or(Fail::Read)?),
            None => self.copy(*b),
        })
    }

    fn flush(&mut self) -> Res<()> {
        self.out.write_all(&self.buf).map_err(|_| Fail::Write)?;
        self.written += self.buf.len() as u64;
        self.buf.clear();
        Ok(())
    }
}

/// What of a copy is done once all is written: the disk still has to take it for good.
const WRITTEN: f64 = 0.9;

/// Writes a file of which nothing is encoded. `share`: what it is of all there is to do.
fn copy(mut lines: Vec<Line>, a: &About, source: &mut File, mut out: File, share: f64, link: &Link) -> Res<File> {
    let (h, total, order) = lay(&mut lines, a);
    // (a disk that is full says so now)
    out.set_len(total).map_err(|_| Fail::Write)?;
    let mut p = Pipe::new(source, &mut out);
    p.put(&h)?;
    for (k, i) in order {
        link.check()?;
        p.stretch(&lines[k], &lines[k].stretches[i])?;
        link.tell(p.written as f64 / total as f64 * share);
    }
    p.flush()?;
    Ok(out)
}

/// The box of a track that is not in the clip.
fn fresh(name: &str, size: Option<(u32, u32)>, kind: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut o = vec![];
    full(&mut o, b"tkhd", 0, 3, |o| {
        o.extend([0; 30]);
        // (sounds: one replaces the other, full volume)
        be16(o, if size.is_some() { 0 } else { 1 });
        be16(o, if size.is_some() { 0 } else { 0x100 });
        be16(o, 0);
        matrix(o);
        let (w, h) = size.unwrap_or_default();
        be32(o, w << 16);
        be32(o, h << 16);
    });
    boxed(&mut o, b"mdia", |o| {
        full(o, b"mdhd", 1, 0, |o| {
            o.extend([0; 28]);
            // "und"
            be32(o, 0x55c4_0000);
        });
        full(o, b"hdlr", 0, 0, |o| {
            be32(o, 0);
            o.extend(if size.is_some() { b"vide" } else { b"soun" });
            o.extend([0; 12]);
            o.extend(name.bytes().filter(|b| *b != 0));
            o.push(0);
        });
        boxed(o, b"minf", |o| {
            if size.is_some() {
                full(o, b"vmhd", 0, 1, |o| o.extend([0; 8]));
            } else {
                full(o, b"smhd", 0, 0, |o| o.extend([0; 4]));
            }
            boxed(o, b"dinf", |o| {
                full(o, b"dref", 0, 0, |o| {
                    be32(o, 1);
                    full(o, b"url ", 0, 1, |_| {});
                })
            });
            boxed(o, b"stbl", |o| {
                full(o, b"stsd", 0, 0, |o| {
                    be32(o, 1);
                    kind(o);
                })
            });
        });
    });
    o
}

// ---- encoded again ----

/// The size of the picture and its rate for so many bits a second. None: too few to be watched.
fn ladder(w: u32, h: u32, fps: f64, bits: f64) -> Option<Step> {
    // (how high, how many a second at most, and the bits it takes at 16:9; half the pictures take a little more than
    // half the bits)
    const FAST: [(u32, f64, f64); 4] = [(1080, 60.0, 8.0), (720, 60.0, 3.5), (720, 30.0, 1.8), (540, 30.0, 0.8)];
    const SLOW: [(u32, f64, f64); 3] = [(1080, 30.0, 5.0), (720, 30.0, 1.8), (540, 30.0, 0.8)];
    let steps = if fps > 35.0 { &FAST[..] } else { &SLOW[..] };
    steps.iter().find_map(|(tall, most, need)| {
        let (w, h) = convert::size_for(w, h, 1.0, *tall);
        let full = (tall * tall) as f64 * 16.0 / 9.0;
        (bits >= need * 1e6 * (w * h) as f64 / full).then_some((w, h, *most))
    })
}

/// How many pictures a second are kept of `fps`, at most about `most`: exactly, and rounded. A clip of 144 gives 60.
fn rate(fps: f64, most: f64) -> (f64, u32) {
    let r = if fps > most * 1.05 { most } else { fps };
    (r, (r.round() as u32).clamp(1, 60))
}

fn tall_size(w: u32, h: u32) -> (u32, u32) {
    if w.min(h) <= 720 { (720, 1280) } else { (1080, 1920) }
}

/// The part of a picture that is 9:16, as large as it can be.
fn tall_crop(w: u32, h: u32, at: f32) -> RECT {
    let even = |v: f64| v.round() as u32 & !1;
    let cw = even(h as f64 * 9.0 / 16.0).min(w);
    // (a picture that is thinner than that is cut in its height, in the middle)
    let ch = if (cw as f64) < h as f64 * 9.0 / 16.0 - 2.0 { even(w as f64 * 16.0 / 9.0).min(h) } else { h };
    let (x, y) = (even((w - cw) as f64 * at.clamp(0.0, 1.0) as f64), even((h - ch) as f64 / 2.0));
    RECT { left: x as i32, top: y as i32, right: (x + cw) as i32, bottom: (y + ch) as i32 }
}

/// The pictures of the clip that are shown again.
struct Show {
    /// When the first is shown and where the last ends, in seconds of the clip.
    from: f64,
    until: f64,
    fps: u32,
    /// For each one: when it is in the clip (its units), when it is in the new file ([`PICTURE`]).
    list: Vec<(i64, i64)>,
}

impl Show {
    /// `most`: pictures a second.
    fn of(m: &Movie, from: f64, until: f64, most: f64) -> Res<Show> {
        let t = &m.picture;
        let of = |s: f64| (s * t.scale as f64).round() as i64;
        let mut all: Vec<i64> = t.pictures().iter().map(|p| p.at).collect();
        all.sort_unstable();
        all.dedup();
        let (a, b) = (all.partition_point(|p| *p < of(from - SAME)), all.partition_point(|p| *p < of(until - SAME)));
        // (shorter than a picture: the one that is shown then)
        let b = b.max(1);
        let kept = all.get(a.min(b - 1)..b).ok_or(Fail::Read)?;
        let end = stay(kept[kept.len() - 1], all.get(b).copied().unwrap_or(t.end()), of(until), t.scale);
        let first = kept[0];
        let was = m.facts().fps;
        let (exact, fps) = rate(was, most);
        let thin = exact < was;
        let mut list: Vec<(i64, i64)> = Vec::with_capacity(kept.len());
        let mut last = -1;
        for p in kept {
            let place = units(p - first, t.scale, PICTURE);
            if !thin {
                list.push((*p, place));
                continue;
            }
            // one for each of the new, fewer places
            let n = ((p - first) as f64 / t.scale as f64 * exact + 0.02) as i64;
            if n > last {
                last = n;
                list.push((*p, (n as f64 * PICTURE as f64 / exact).round() as i64));
            }
        }
        let secs = |v: i64| v as f64 / t.scale as f64;
        Ok(Show { from: secs(first), until: secs(end), fps, list })
    }

    fn secs(&self) -> f64 {
        self.until - self.from
    }

    /// The end of the last picture ([`PICTURE`]).
    fn end(&self) -> i64 {
        ((self.secs() * PICTURE as f64).round() as i64).max(self.list.last().map_or(0, |l| l.1) + 1)
    }
}

/// What is asked of the encoder.
#[derive(Clone, Copy, Debug)]
struct Want {
    w: u32,
    h: u32,
    bits: u32,
    care: Care,
    /// The part of the clip's picture that is taken.
    crop: RECT,
    /// The bytes its pictures are meant to take in all, and those they cannot go over.
    most: Option<(u64, u64)>,
}

/// Encodes a part again so that it weighs less than `limit`.
fn under(job: &Job, movie: &Movie, source: &mut File, about: &About, limit: u64, mut file: File, link: &Link) -> Res<File> {
    let t = &movie.picture;
    let show = Show::of(movie, job.from, job.until, 60.0)?;
    let secs = show.secs();
    let all = room(limit, secs) as f64;
    // the sound as it is when it takes little of what there is
    let mut sound = movie.heard().and_then(|s| Line::sound(s, show.from, show.until));
    let heavy = |l: &Line| l.bytes() as f64 * 8.0 / secs;
    let _media = mf::Session::start().map_err(|_| Fail::Encoder)?;
    let asked = |bits: f64| ladder(t.w, t.h, movie.facts().fps, bits);
    if asked(all - THIN as f64).is_none() {
        return Err(Fail::TooLong);
    }
    if let (Some(s), Some(l)) = (movie.heard(), &sound)
        && (s.code != *b"mp4a" || heavy(l) > all * 0.08 && heavy(l) > THIN as f64 * 1.15)
        && let Ok(l) = new_sound(&job.file, movie, s, &show, THIN, link)
    {
        sound = Some(l);
    }
    let around = |n: usize| (n * 8 + 4000 + sound.as_ref().map_or(0, |l| l.sizes.len() * 4 + 2000)) as u64;
    let rest = (all - sound.as_ref().map_or(0.0, heavy) - around(show.list.len()) as f64 * 8.0 / secs).max(1.0);
    let mut step = asked(rest).ok_or(Fail::TooLong)?;
    let (mut bits, mut bytes) = (rest, (rest * secs / 8.0) as u64);
    let crop = RECT { left: 0, top: 0, right: t.w as i32, bottom: t.h as i32 };
    for n in 0..3 {
        // (once more: as much again to do as what was done)
        if n > 0 {
            link.from.store(1000 * n / (n + 1), Relaxed);
        }
        let (w, h, most) = step;
        let show = Show::of(movie, job.from, job.until, most)?;
        let hard = limit.saturating_sub(sound.as_ref().map_or(0, Line::bytes) + around(show.list.len()));
        // (a picture that is already perfect does not need all the bits there are)
        let want = Want {
            w,
            h,
            bits: (bits as u32).min(encode::bits(w, h, show.fps, "best")),
            care: Care { fine: 100, whole: show.fps * 2, last: true },
            crop,
            most: Some((bytes, hard)),
        };
        file.set_len(0).and_then(|_| file.seek(SeekFrom::Start(0))).map_err(|_| Fail::Write)?;
        let got = remake(job, movie, source, &show, &want, sound.as_ref(), about, &mut file, link)?;
        if got.all && got.size <= limit {
            return Ok(file);
        }
        // too heavy: once more, with as many bits less as it went over
        let over = got.pictures as f64 / hard.max(1) as f64;
        bits = want.bits as f64 / over.max(1.0) * 0.93;
        bytes = bytes / 100 * 95;
        // (a picture so busy that it cannot weigh less at this size: a smaller one, when there is one)
        if n > 0 {
            step = smaller(step, rest, &asked);
        }
    }
    Err(Fail::TooLong)
}

type Step = (u32, u32, f64);

/// The step under this one, or the same when it is the last.
fn smaller(step: Step, bits: f64, asked: &dyn Fn(f64) -> Option<Step>) -> Step {
    (1..40).map_while(|n| asked(bits * 0.9f64.powi(n))).find(|s| *s != step).unwrap_or(step)
}

/// What an encoding gave.
struct Got {
    /// It went to the end: false when it was already too heavy before.
    all: bool,
    size: u64,
    /// The bytes of its pictures, or what they would have taken.
    pictures: u64,
}

/// A clip as Windows reads it: its pictures or its sound, decoded.
struct Reader {
    r: IMFSourceReader,
    stream: u32,
    /// What Windows adds to the times of the clip's index (100 ns): it does not always leave out what the file asks to.
    add: i64,
    first: Option<(i64, IMFSample)>,
}

fn ticks(v: i64, scale: u32) -> i64 {
    units(v, scale, SECOND as u32)
}

impl Reader {
    /// The `nth` track of a sort. `kind`: what is wanted of it (None: as it is in the file).
    fn open(path: &Path, at: Option<&IMFAttributes>, kind: Option<&IMFMediaType>, sort: &GUID, nth: usize) -> Option<Reader> {
        // (the one that stops by itself on a damaged file: Windows' own can read the same place for ever, see `video::Reading`)
        let ours = || video::reader(&Hold::new(path), &at.cloned().or_else(|| mf::attributes().ok())?, false).ok();
        let r = ours().or_else(|| mf::reader(path, at).ok())?;
        unsafe {
            let is = |i: &u32| r.GetNativeMediaType(*i, 0).and_then(|t| t.GetGUID(&MF_MT_MAJOR_TYPE)).is_ok_and(|g| g == *sort);
            let stream = (0..64).filter(is).nth(nth)?;
            r.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false).ok()?;
            r.SetStreamSelection(stream, true).ok()?;
            if let Some(k) = kind {
                r.SetCurrentMediaType(stream, None, k).ok()?;
            }
            Some(Reader { r, stream, add: 0, first: None })
        }
    }

    /// The next piece, and when it is (100 ns, the clip's time). None: the end.
    fn next(&mut self) -> Res<Option<(i64, IMFSample)>> {
        if let Some((t, s)) = self.first.take() {
            return Ok(Some((t - self.add, s)));
        }
        loop {
            let (mut flags, mut at, mut s) = (0u32, 0i64, None);
            unsafe { self.r.ReadSample(self.stream, 0, None, Some(&mut flags), Some(&mut at), Some(&mut s)) }.map_err(|_| Fail::Read)?;
            if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                return Err(Fail::Read);
            }
            if let Some(s) = s {
                return Ok(Some((at - self.add, s)));
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return Ok(None);
            }
        }
    }

    /// Reads the first piece and sees whether its time is the one the index says it has (`raw`), or the one it has once
    /// what the file asks to leave out is (`raw - shift`).
    fn learn(&mut self, raw: i64, shift: i64, scale: u32, known: Option<bool>) -> Res<()> {
        let (t, s) = self.next()?.ok_or(Fail::Read)?;
        let (raw, left) = (ticks(raw, scale), ticks(raw - shift, scale));
        let obeys = known.unwrap_or(raw != left && (t - left).abs() < (t - raw).abs());
        self.add = if obeys { 0 } else { ticks(shift, scale) };
        self.first = Some((t, s));
        Ok(())
    }

    /// Goes to the last whole piece before `at` (100 ns, the clip's time).
    fn go(&mut self, at: i64) -> Res<()> {
        self.first = None;
        let p = PROPVARIANT::from((at + self.add).max(0));
        unsafe { self.r.SetCurrentPosition(&GUID::zeroed(), &p) }.map_err(|_| Fail::Read)
    }
}

/// Windows leaves out what the file asks to. It says it on the pictures, not on the sound: sound starts at 0 either way.
fn obeys(path: &Path, t: &Track) -> Option<bool> {
    let raw = t.pictures().iter().map(|p| p.at).min()? + t.shift;
    let mut r = Reader::open(path, None, None, &MFMediaType_Video, 0)?;
    let at = r.next().ok()??.0;
    let (raw, left) = (ticks(raw, t.scale), ticks(raw - t.shift, t.scale));
    (raw != left).then_some((at - left).abs() < (at - raw).abs())
}

/// The sound of a clip, encoded again.
fn new_sound(path: &Path, movie: &Movie, t: &Track, show: &Show, bits: u32, link: &Link) -> Res<Line> {
    let bad = |_| Fail::Read;
    let kind = mf::media_type().map_err(bad)?;
    let set = || unsafe {
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        kind.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)?;
        kind.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, SOUND)?;
        kind.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
        kind.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        kind.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
        kind.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, SOUND * 4)
    };
    set().map_err(bad)?;
    let nth = movie.sounds.iter().position(|s| std::ptr::eq(s, t)).unwrap_or(0);
    let mut r = Reader::open(path, None, Some(&kind), &MFMediaType_Audio, nth).ok_or(Fail::Read)?;
    r.learn(0, t.shift, t.scale, obeys(path, &movie.picture))?;
    let start = (show.from * SECOND as f64) as i64;
    if show.from > 0.5 {
        // (a little before: the first packets after a jump are not whole)
        r.go(start - SECOND / 5)?;
    }
    let total = (show.secs() * SOUND as f64) as i64;
    let mut aac = Aac::new(bits).map_err(bad)?;
    let (mut own, mut sizes) = (vec![], vec![]);
    let packets = (total + AAC - 1) / AAC;
    let mut keep = |at: i64, d: &[u8]| {
        if at / AAC < packets {
            own.extend_from_slice(d);
            sizes.push(d.len() as u32);
        }
    };
    let mut lane = Lane::default();
    let mut given = 0;
    while given < total {
        link.check()?;
        let next = r.next()?;
        let until = match &next {
            Some((at, s)) => {
                let at = units(at - start, SECOND as u32, SOUND);
                let n = mf::bytes_of(s, |d| {
                    let piece: Vec<[i16; 2]> =
                        d.as_chunks::<4>().0.iter().map(|f| [i16::from_le_bytes([f[0], f[1]]), i16::from_le_bytes([f[2], f[3]])]).collect();
                    lane.push(at, &piece);
                    piece.len() as i64
                })
                .map_err(bad)?;
                (at + n).clamp(given, total)
            }
            None => total,
        };
        aac.push(&lane.take(until), &mut keep).map_err(bad)?;
        given = until;
    }
    // (silence pushes the last ones out)
    aac.push(&vec![[0; 2]; AAC as usize * 4], &mut keep).map_err(bad)?;
    if sizes.is_empty() {
        return Err(Fail::Read);
    }
    let n = sizes.len() as u32;
    let about = Sound { track: 0, name: t.name.clone(), bits };
    let like = fresh(&t.name, None, |o| mp4::sound_kind(o, &about));
    let mut l = Line { like, scale: SOUND, end: n as i64 * AAC, times: vec![(n, AAC as u32)], sizes, n, own: Some(own), ..Default::default() };
    let (mut at, mut i) = (0, 0);
    while i < l.sizes.len() {
        let turn = |i: usize| (i as f64 * AAC as f64 / SOUND as f64 / TURN) as u32;
        let m = (i..l.sizes.len()).find(|m| turn(*m) != turn(i)).unwrap_or(l.sizes.len());
        let len = l.sizes[i..m].iter().map(|s| *s as u64).sum();
        l.stretches.push(Stretch { turn: turn(i), n: (m - i) as u32, kind: 1, bytes: vec![(at, len)], out: 0 });
        (at, i) = (at + len, m);
    }
    Ok(l)
}

/// From a decoded picture to one the encoder reads: cut and made smaller by the graphics card, the same colours.
struct Press {
    card: Card,
    dev: ID3D11VideoDevice,
    ctx: ID3D11VideoContext,
    samples: IMFVideoSampleAllocatorEx,
    size: (u32, u32),
    fps: u32,
    /// Of the whole picture as decoded: its size, where the clip's picture is in it, and its colours.
    kind: Kind,
    crop: RECT,
    /// Made for one size of texture.
    tools: Option<((u32, u32), ID3D11VideoProcessorEnumerator, ID3D11VideoProcessor)>,
    /// For pictures decoded by the processor.
    up: Option<ID3D11Texture2D>,
}

#[derive(Clone, Copy, Debug)]
struct Kind {
    size: (u32, u32),
    seen: RECT,
    colour: D3D11_VIDEO_PROCESSOR_COLOR_SPACE,
}

impl Kind {
    fn of(r: &Reader, h: u32) -> Option<Kind> {
        unsafe {
            let t = r.r.GetCurrentMediaType(r.stream).ok()?;
            let size = t.GetUINT64(&MF_MT_FRAME_SIZE).ok()?;
            let size = ((size >> 32) as u32, size as u32);
            let mut seen = RECT { left: 0, top: 0, right: size.0 as i32, bottom: size.1 as i32 };
            // (the decoder's pictures are often a few lines larger than the video)
            let mut a = MFVideoArea::default();
            let raw = std::slice::from_raw_parts_mut(&mut a as *mut _ as *mut u8, size_of::<MFVideoArea>());
            if t.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, raw, None).is_ok() && a.Area.cx > 0 && a.Area.cy > 0 {
                let (x, y) = (a.OffsetX.value as i32, a.OffsetY.value as i32);
                seen = RECT { left: x, top: y, right: (x + a.Area.cx).min(seen.right), bottom: (y + a.Area.cy).min(seen.bottom) };
            }
            let matrix = t.GetUINT32(&MF_MT_YUV_MATRIX).unwrap_or(0) as i32;
            // (nothing said: what is expected of a video of this size)
            let old = matrix == MFVideoTransferMatrix_BT601.0 || matrix == 0 && h < 720;
            let wide = t.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE).unwrap_or(0) as i32 == MFNominalRange_0_255.0;
            let colour = D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: (!old as u32) << 2 | if wide { 2 } else { 1 } << 4 };
            Some(Kind { size, seen, colour })
        }
    }
}

impl Drop for Press {
    fn drop(&mut self) {
        self.tools = None;
        unsafe {
            let _ = self.samples.UninitializeSampleAllocator();
        }
    }
}

type Win<T> = windows::core::Result<T>;

/// The picture of the graphics card that is in a sample, and which one of its table.
unsafe fn texture(s: &IMFSample) -> Win<(ID3D11Texture2D, u32)> {
    unsafe {
        let buf: IMFDXGIBuffer = s.GetBufferByIndex(0)?.cast()?;
        let mut raw = std::ptr::null_mut();
        buf.GetResource(&ID3D11Texture2D::IID, &mut raw)?;
        // SAFETY: GetResource succeeded and gave this reference away
        Ok((ID3D11Texture2D::from_raw(raw), buf.GetSubresourceIndex()?))
    }
}

impl Press {
    fn new(card: Card, manager: &IMFDXGIDeviceManager, v: &Video, kind: Kind, crop: RECT) -> Win<Press> {
        unsafe {
            let samples = mf::allocator()?;
            samples.SetDirectXManager(manager)?;
            let at = mf::attributes()?;
            at.SetUINT32(&MF_SA_D3D11_BINDFLAGS, (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_VIDEO_ENCODER.0) as u32)?;
            let ty = mf::nv12(v)?;
            if samples.InitializeSampleAllocatorEx(2, POOL, &at, &ty).is_err() {
                at.SetUINT32(&MF_SA_D3D11_BINDFLAGS, D3D11_BIND_RENDER_TARGET.0 as u32)?;
                samples.InitializeSampleAllocatorEx(2, POOL, &at, &ty)?;
            }
            Ok(Press { dev: card.dev.cast()?, ctx: card.ctx.cast()?, card, samples, size: (v.w, v.h), fps: v.fps, kind, crop, tools: None, up: None })
        }
    }

    fn tool(&mut self, from: (u32, u32)) -> Win<()> {
        if self.tools.as_ref().is_some_and(|t| t.0 == from) {
            return Ok(());
        }
        let rate = DXGI_RATIONAL { Numerator: self.fps, Denominator: 1 };
        let d = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: from.0,
            InputHeight: from.1,
            OutputFrameRate: rate,
            OutputWidth: self.size.0,
            OutputHeight: self.size.1,
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_QUALITY,
        };
        unsafe {
            let all = self.dev.CreateVideoProcessorEnumerator(&d)?;
            let p = self.dev.CreateVideoProcessor(&all, 0)?;
            self.ctx.VideoProcessorSetStreamColorSpace(&p, 0, &self.kind.colour);
            // BT.709, the usual range of a video (bits: usage, range, matrix, xvYCC, nominal range)
            self.ctx.VideoProcessorSetOutputColorSpace(&p, &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 1 << 2 | 1 << 4 });
            // no "improvement" of the card's driver
            self.ctx.VideoProcessorSetStreamAutoProcessingMode(&p, 0, false);
            self.ctx.VideoProcessorSetStreamFrameFormat(&p, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
            self.ctx.VideoProcessorSetStreamSourceRect(&p, 0, true, Some(&self.crop));
            let to = RECT { left: 0, top: 0, right: self.size.0 as i32, bottom: self.size.1 as i32 };
            self.ctx.VideoProcessorSetStreamDestRect(&p, 0, true, Some(&to));
            self.tools = Some((from, all, p));
        }
        Ok(())
    }

    /// A picture the processor decoded, given to the graphics card.
    fn lift(&mut self, s: &IMFSample) -> Win<ID3D11Texture2D> {
        let (w, h) = self.kind.size;
        unsafe {
            if self.up.is_none() {
                let d = D3D11_TEXTURE2D_DESC {
                    Width: w,
                    Height: h,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_NV12,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: D3D11_BIND_DECODER.0 as u32,
                    ..Default::default()
                };
                self.card.dev.CreateTexture2D(&d, None, Some(&mut self.up))?;
            }
            let up = self.up.clone().ok_or(MF_E_UNEXPECTED)?;
            mf::bytes_of(s, |d| {
                if d.len() < (w * h / 2 * 3) as usize {
                    return Err(windows::core::Error::from_hresult(MF_E_UNEXPECTED));
                }
                self.card.ctx.UpdateSubresource(&up, 0, None, d.as_ptr() as _, w, 0);
                Ok(())
            })??;
            Ok(up)
        }
    }

    /// None: all its pictures wait for the encoder.
    fn picture(&mut self, s: &IMFSample) -> Win<Option<IMFSample>> {
        let out = match unsafe { self.samples.AllocateSample() } {
            Ok(s) => s,
            Err(e) if e.code() == MF_E_SAMPLEALLOCATOR_EMPTY => return Ok(None),
            Err(e) => return Err(e),
        };
        let (from, slice) = match unsafe { texture(s) } {
            Ok(t) => t,
            Err(_) => (self.lift(s)?, 0),
        };
        unsafe {
            let mut d = D3D11_TEXTURE2D_DESC::default();
            from.GetDesc(&mut d);
            self.tool((d.Width, d.Height))?;
            let Some((_, all, p)) = &self.tools else { return Err(MF_E_UNEXPECTED.into()) };
            let (to, at) = texture(&out)?;
            // (views cost little beside a picture that is decoded, scaled and encoded: made each time, nothing kept)
            let (mut a, mut b) = (None, None);
            let d = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                FourCC: 0,
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: slice } },
            };
            self.dev.CreateVideoProcessorInputView(&from, all, &d, Some(&mut a))?;
            let d = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: if at == 0 { D3D11_VPOV_DIMENSION_TEXTURE2D } else { D3D11_VPOV_DIMENSION_TEXTURE2DARRAY },
                Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                    Texture2DArray: D3D11_TEX2D_ARRAY_VPOV { MipSlice: 0, FirstArraySlice: at, ArraySize: 1 },
                },
            };
            self.dev.CreateVideoProcessorOutputView(&to, all, &d, Some(&mut b))?;
            let b = b.ok_or(MF_E_UNEXPECTED)?;
            let mut stream = [D3D11_VIDEO_PROCESSOR_STREAM { Enable: true.into(), pInputSurface: ManuallyDrop::new(a), ..Default::default() }];
            let r = self.ctx.VideoProcessorBlt(p, &b, 0, &stream);
            ManuallyDrop::drop(&mut stream[0].pInputSurface);
            r?;
        }
        Ok(Some(out))
    }
}

/// While this lives, a thread of this program that naps for a thousandth of a second does. An encoder's driver naps
/// between two looks at the card: at Windows' usual pace (sixty-four times a second) a clip took four times longer.
pub struct Awake;

/// How many of them there are: a job that was stopped may still be there when the next one starts.
static AWAKE: Mutex<u32> = Mutex::new(0);

impl Awake {
    /// `on`: also when no window of ours is seen. Else Windows decides, as usual.
    fn even_hidden(on: bool) {
        let s = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ControlMask: if on { PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION } else { 0 },
            StateMask: 0,
        };
        unsafe {
            let _ = SetProcessInformation(GetCurrentProcess(), ProcessPowerThrottling, &s as *const _ as _, size_of_val(&s) as u32);
        }
    }

    pub fn new() -> Awake {
        let mut n = AWAKE.lock().unwrap_or_else(|e| e.into_inner());
        *n += 1;
        Awake::even_hidden(true);
        unsafe { timeBeginPeriod(1) };
        Awake
    }
}

impl Drop for Awake {
    fn drop(&mut self) {
        let mut n = AWAKE.lock().unwrap_or_else(|e| e.into_inner());
        *n -= 1;
        unsafe { timeEndPeriod(1) };
        Awake::even_hidden(*n > 0);
    }
}

/// Pictures that may wait for the encoder at once.
const POOL: u32 = 12;
/// An encoder that says nothing for this long has given up.
const PATIENCE: Duration = Duration::from_secs(15);
/// The same in seconds, for one that never gave anything: there may be another one, that does.
const DUMB: i64 = 6;
/// How many times a part is begun again when the graphics card gives up.
const AGAIN: u32 = 2;

/// What the encoder gave and is not written yet: each picture, and whether it is a whole one.
type Baked = Arc<Mutex<Vec<(bool, Vec<u8>)>>>;

/// Decodes a part of the clip and encodes it again, into `file`, with a sound that is not touched.
///
/// A game can take the whole graphics card for a few seconds. Intel's encoder gives up when nothing of its own is done for two
/// of them ("unspecified error"), and takes the same clip whole a moment later: it is begun again.
#[allow(clippy::too_many_arguments)]
fn remake(
    job: &Job,
    movie: &Movie,
    source: &mut File,
    show: &Show,
    want: &Want,
    sound: Option<&Line>,
    about: &About,
    file: &mut File,
    link: &Link,
) -> Res<Got> {
    let falls = Card::falls();
    let mut n = 0;
    loop {
        match encoded(job, movie, source, show, want, sound, about, file, link) {
            // (a card that stopped answering because of this is left alone)
            Err(Fail::Encoder) if n < AGAIN && Card::falls() == falls => {
                n += 1;
                link.check()?;
                std::thread::sleep(Duration::from_millis(300));
                // (what is shown does not go back)
                link.from.store(link.done.load(Relaxed), Relaxed);
                file.set_len(0).and_then(|_| file.seek(SeekFrom::Start(0))).map_err(|_| Fail::Write)?;
            }
            r => return r,
        }
    }
}

/// One try. (With the usual rights to the graphics card. After everything else, it got nothing at all beside a game that fills
/// the card, and a game does not lose less.)
#[allow(clippy::too_many_arguments)]
fn encoded(
    job: &Job,
    movie: &Movie,
    source: &mut File,
    show: &Show,
    want: &Want,
    sound: Option<&Line>,
    about: &About,
    file: &mut File,
    link: &Link,
) -> Res<Got> {
    let t = &movie.picture;
    let card = Card::of(HMONITOR(engine::main_screen() as _)).map_err(refused("card"))?;
    let manager = card.unknown().and_then(|u| mf::manager(&u)).map_err(refused("manager"))?;
    let mut reader = open_pictures(&job.file, &manager).ok_or(Fail::Read)?;
    let raw = t.pictures().iter().map(|p| p.at).min().unwrap_or(0) + t.shift;
    reader.learn(raw, t.shift, t.scale, None)?;
    // (once a picture was decoded: what it is made of is known only then)
    let kind = Kind::of(&reader, t.h).ok_or(Fail::Read)?;
    let first = show.list.first().ok_or(Fail::Read)?.0;
    if first > raw - t.shift {
        reader.go(ticks(first, t.scale))?;
    }

    // what is cut in the clip's picture, in the decoder's
    let (sx, sy) = ((kind.seen.right - kind.seen.left) as f64 / t.w.max(1) as f64, (kind.seen.bottom - kind.seen.top) as f64 / t.h.max(1) as f64);
    let crop = RECT {
        left: kind.seen.left + (want.crop.left as f64 * sx).round() as i32,
        top: kind.seen.top + (want.crop.top as f64 * sy).round() as i32,
        right: kind.seen.left + (want.crop.right as f64 * sx).round() as i32,
        bottom: kind.seen.top + (want.crop.bottom as f64 * sy).round() as i32,
    };
    let v = Video { w: want.w, h: want.h, fps: show.fps, bits: want.bits, wide: 1.0 };
    // (made before the encoder: it goes after it)
    let mut press = Press::new(card, &manager, &v, kind, crop).map_err(refused("pictures"))?;
    let baked: Baked = Arc::default();
    let shape = Arc::new(Mutex::new(Shape { w: v.w, h: v.h, fps: v.fps, ..Default::default() }));
    let out = {
        let (baked, shape) = (baked.clone(), shape.clone());
        Box::new(move |_: i64, key: bool, d: &[u8]| {
            let mut b = Vec::with_capacity(d.len() + 16);
            mp4::lay(d, &mut b, &mut shape.lock().unwrap_or_else(|e| e.into_inner()));
            baked.lock().unwrap_or_else(|e| e.into_inner()).push((key, b));
        })
    };
    let encoder = Encoder::open_with(&press.card, &v, want.care, &manager, out).map_err(refused("encoder"))?;

    let _awake = Awake::new();
    let mut film = Film::new(show, want, sound, about, source, file)?;
    let (mut next, mut given, mut told) = (0, 0usize, want.bits);
    let step = SECOND / show.fps as i64;
    // what the encoder gave goes to the file; when it gave nothing, it is waited for. Only the waits count: the disk may
    // be slow, a game may take all of the processor, the PC may sleep
    let mut idle = Duration::ZERO;
    let mut pump = |film: &mut Film, wait: &dyn Fn()| -> Res<()> {
        link.check()?;
        let got = std::mem::take(&mut *baked.lock().unwrap_or_else(|e| e.into_inner()));
        if !got.is_empty() {
            idle = Duration::ZERO;
        } else if encoder.broken() || idle > PATIENCE || !encoder.works() && encoder.silent(DUMB) {
            return Err(Fail::Encoder);
        } else {
            let t = Instant::now();
            wait();
            idle += t.elapsed().min(Duration::from_millis(100));
        }
        got.into_iter().try_for_each(|(key, d)| film.take(key, &d))?;
        link.tell(film.line.n as f64 / show.list.len() as f64 * 0.98);
        Ok(())
    };
    let something = || encoder.wait(50);
    while next < show.list.len() {
        let read = reader.next().map_err(|f| if unsafe { press.card.dev.GetDeviceRemovedReason() }.is_err() { Fail::Encoder } else { f });
        let Some((at, s)) = read? else { break };
        // which one it is: a quarter of a picture away at most
        while next < show.list.len() && ticks(show.list[next].0, t.scale) < at - step / 4 {
            next += 1;
        }
        if next >= show.list.len() || ticks(show.list[next].0, t.scale) > at + step / 4 {
            link.check()?;
            continue;
        }
        let picture = loop {
            if !encoder.ready() {
                pump(&mut film, &something)?;
            } else if let Some(p) = press.picture(&s).map_err(refused("picture"))? {
                break p;
            } else {
                // (it wants more, but still holds all there are: nothing tells when it gives one back)
                pump(&mut film, &|| std::thread::sleep(Duration::from_millis(1)))?;
            }
        };
        drop(s);
        let place = show.list[next].1;
        let key = given.is_multiple_of(want.care.whole as usize);
        if key && let Some((most, _)) = want.most {
            // (the driver's own count is not to be trusted: what is left of the bits is shared out again)
            let bits = film.share(most, want.bits);
            if bits.abs_diff(told) > told / 50 {
                encoder.bits(bits);
                told = bits;
            }
        }
        film.keep.push(place);
        encoder.push(&picture, ticks(place, PICTURE), step, key).map_err(refused("push"))?;
        (given, next) = (given + 1, next + 1);
        pump(&mut film, &|| {})?;
        if film.over() {
            let done = film.line.n.max(1) as f64 / show.list.len() as f64;
            return Ok(Got { all: false, size: 0, pictures: (film.bytes as f64 / done) as u64 });
        }
    }
    // (a clip that is damaged: what could be decoded is not what was asked)
    if given == 0 || (given + 3) * 10 < show.list.len() * 9 {
        return Err(Fail::Read);
    }
    encoder.end().map_err(refused("end"))?;
    while !encoder.over() {
        pump(&mut film, &something)?;
    }
    pump(&mut film, &|| {})?;
    let shape = shape.lock().unwrap_or_else(|e| e.into_inner()).clone();
    if film.line.n as usize != given || shape.sps.is_empty() {
        return Err(Fail::Encoder);
    }
    film.end(&shape)
}

/// Windows' own decoder does it, on the card it is given. (Those of the drivers, that have to be asked for, are not: on a PC
/// with two chips of one maker, Windows may pick the other's.)
fn open_pictures(path: &Path, manager: &IMFDXGIDeviceManager) -> Option<Reader> {
    let at = mf::attributes().ok()?;
    let kind = mf::media_type().ok()?;
    unsafe {
        at.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, manager).ok()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).ok()?;
        kind.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12).ok()?;
    }
    Reader::open(path, Some(&at), Some(&kind), &MFMediaType_Video, 0)
}

/// A file written while its pictures are being encoded. Its index comes first all the same: how many pictures there will
/// be is known, so is the most room it can take.
struct Film<'a> {
    line: Line,
    sound: Option<Line>,
    about: &'a About<'a>,
    size: (u32, u32),
    end: i64,
    /// When each picture given to the encoder is shown.
    keep: Vec<i64>,
    /// The pictures of this turn, and how many.
    now: Vec<u8>,
    bytes: u64,
    /// The bytes the pictures may take: once over it, going on is worth nothing.
    most: Option<u64>,
    /// The room kept for the index, and the next stretch of sound.
    room: u64,
    said: usize,
    pipe: Pipe<'a>,
}

impl<'a> Film<'a> {
    fn new(show: &Show, want: &Want, sound: Option<&Line>, about: &'a About, source: &'a mut File, out: &'a mut File) -> Res<Film<'a>> {
        let n = show.list.len() as u32;
        let turns = (show.secs() / TURN) as u32 + 2;
        // (as large as it can be: every picture whole, every time another, every turn of another size; more than the
        // decoder's own words take)
        let blank = Line {
            like: fresh("Video", Some((want.w, want.h)), |o| o.extend([0; 1024])),
            times: (0..n).map(|i| (1, i)).collect(),
            keys: Some(vec![0; n as usize]),
            sizes: vec![0; n as usize],
            stretches: (0..turns).map(|i| Stretch { n: i, ..Default::default() }).collect(),
            ..Default::default()
        };
        let mut all = vec![blank];
        all.extend(sound.cloned());
        let room = head(&all, about).len() as u64 + 8;
        let mut pipe = Pipe::new(source, out);
        // (its place is kept: zeros for now)
        let zeros = vec![0; room as usize + 16];
        pipe.put(&zeros)?;
        Ok(Film {
            line: Line { scale: PICTURE, keys: Some(vec![]), ..Default::default() },
            sound: sound.cloned(),
            about,
            size: (want.w, want.h),
            end: show.end(),
            keep: vec![],
            now: vec![],
            bytes: 0,
            most: want.most.map(|m| m.1),
            room,
            said: 0,
            pipe,
        })
    }

    /// The next picture, encoded.
    fn take(&mut self, key: bool, d: &[u8]) -> Res<()> {
        let at = *self.keep.get(self.line.n as usize).ok_or(Fail::Encoder)?;
        let turn = (at as f64 / PICTURE as f64 / TURN) as u32;
        if self.line.stretches.last().is_some_and(|s| s.turn != turn) {
            self.turn()?;
        }
        match self.line.stretches.last_mut() {
            Some(s) if s.turn == turn => s.n += 1,
            _ => self.line.stretches.push(Stretch { turn, n: 1, kind: 1, ..Default::default() }),
        }
        self.line.n += 1;
        self.line.sizes.push(d.len() as u32);
        if key && let Some(k) = &mut self.line.keys {
            k.push(self.line.n);
        }
        self.bytes += d.len() as u64;
        self.now.extend_from_slice(d);
        Ok(())
    }

    fn at(&self) -> u64 {
        self.pipe.written + self.pipe.buf.len() as u64
    }

    /// The pictures of a turn are written, then its sound.
    fn turn(&mut self) -> Res<()> {
        let at = self.at();
        let Some(s) = self.line.stretches.last_mut() else { return Ok(()) };
        s.out = at;
        let turn = s.turn;
        self.pipe.put(&self.now)?;
        self.now.clear();
        self.say(turn)
    }

    /// The sound up to a turn.
    fn say(&mut self, turn: u32) -> Res<()> {
        let Some(mut l) = self.sound.take() else { return Ok(()) };
        while l.stretches.get(self.said).is_some_and(|s| s.turn <= turn) {
            l.stretches[self.said].out = self.at();
            self.pipe.stretch(&l, &l.stretches[self.said])?;
            self.said += 1;
        }
        self.sound = Some(l);
        Ok(())
    }

    /// The bits a second for what is left, so that all of it takes `most` bytes. Not more than half again of what was
    /// first meant: a quiet beginning must not make a wasteful end.
    fn share(&self, most: u64, bits: u32) -> u32 {
        let done = self.keep.get(self.line.n as usize).copied().unwrap_or(0);
        if done < PICTURE as i64 * 2 {
            return bits;
        }
        let left = ((self.end - done) as f64 / PICTURE as f64).max(1.0);
        let fair = most.saturating_sub(self.bytes) as f64 * 8.0 / left;
        fair.clamp(bits as f64 * 0.4, bits as f64 * 1.5) as u32
    }

    /// It already weighs more than all of it may.
    fn over(&self) -> bool {
        self.most.is_some_and(|m| self.bytes > m)
    }

    /// The last pictures, the last sound, then the index, in the room it was kept.
    fn end(mut self, shape: &Shape) -> Res<Got> {
        self.turn()?;
        self.say(u32::MAX)?;
        self.pipe.flush()?;
        let l = &mut self.line;
        l.like = fresh("Video", Some(self.size), |o| mp4::picture_kind(o, shape));
        l.end = self.end;
        l.times = count(self.keep.iter().enumerate().map(|(i, t)| (self.keep.get(i + 1).copied().unwrap_or(self.end) - t).max(1) as u32));
        let mut all = vec![self.line];
        all.extend(self.sound);
        let mut h = head(&all, self.about);
        let size = self.pipe.written;
        // what is left of the room: a box that says it is empty
        let free = self.room.checked_sub(h.len() as u64).filter(|n| *n >= 8).ok_or(Fail::Write)?;
        be32(&mut h, free as u32);
        h.extend(b"free");
        h.resize(self.room as usize, 0);
        data_box(&mut h, size - self.room - 16);
        self.pipe.out.seek(SeekFrom::Start(0)).and_then(|_| self.pipe.out.write_all(&h)).map_err(|_| Fail::Write)?;
        Ok(Got { all: true, size, pictures: self.bytes })
    }
}

/// `--make <part|tall|bytes> <clip> <new file> [from] [until] [at] [stop after]`: one job, and what it cost (the tests).
#[cfg(feature = "test-hook")]
pub fn bench(a: &[String]) {
    let n = |i: usize, d: f64| a.get(i).and_then(|v| v.parse().ok()).unwrap_or(d);
    let (Some(what), Some(file), Some(to)) = (a.first(), a.get(1), a.get(2)) else { return };
    let t = Instant::now();
    let f = crate::mp4read::facts(Path::new(file));
    println!("read in {:?}", t.elapsed());
    let Some(f) = f else { return println!("no clip") };
    println!(
        "{:.3} s, {} x {}, {:.2} a second, sounds {:?}, {} whole pictures: {:.3?}",
        f.secs,
        f.w,
        f.h,
        f.fps,
        f.sounds,
        f.whole.len(),
        &f.whole[..f.whole.len().min(6)]
    );
    let make = match what.as_str() {
        "part" => Make::Part,
        "tall" => Make::Tall { at: n(5, 0.5) as f32 },
        b => Make::Under(b.parse().unwrap_or(10_000_000)),
    };
    let job = Job { file: file.into(), from: n(3, 0.0), until: n(4, f.secs), make, to: to.into(), title: "A title: \u{e9}".into() };
    let size = std::fs::metadata(file).map_or(0, |m| m.len());
    println!("guessed {} bytes", guess(&f, size, job.from, job.until, make));
    let (tx, rx) = std::sync::mpsc::channel();
    let t = Instant::now();
    let w = Work::start(job, move |r| {
        let _ = tx.send(r);
    });
    let stop = n(6, 0.0);
    let (mut w, mut seen) = (Some(w), vec![]);
    let r = loop {
        if let Ok(r) = rx.recv_timeout(Duration::from_millis(100)) {
            break r;
        }
        seen.extend(w.as_ref().map(|w| (w.progress() * 100.0) as u32));
        if stop > 0.0 && t.elapsed().as_secs_f64() > stop {
            w = None;
        }
    };
    let took = t.elapsed();
    println!(
        "{:?} in {took:.2?}, {} bytes, progress {seen:?}",
        r.as_ref().map(|_| ()),
        r.as_ref().ok().and_then(|p| std::fs::metadata(p).ok()).map_or(0, |m| m.len())
    );
    crate::bench::cost(took.as_secs_f64());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mp4read::sample::{Dice, clip, pieces, spoil};
    use std::io::Cursor;

    fn movie(d: &[u8]) -> Movie {
        Movie::read(&mut Cursor::new(d)).unwrap()
    }

    const PLAIN: About = About { title: "T", when: 7, first: vec![] };

    /// The new file these tracks make.
    fn made(mut lines: Vec<Line>, d: &[u8]) -> Vec<u8> {
        let (mut out, total, order) = lay(&mut lines, &About { first: first_box(&movie(d), false), ..PLAIN });
        for (k, i) in order {
            let s = &lines[k].stretches[i];
            assert_eq!(s.out, out.len() as u64);
            s.bytes.iter().for_each(|b| out.extend(&d[b.0 as usize..(b.0 + b.1) as usize]));
        }
        assert_eq!(total, out.len() as u64);
        out
    }

    #[test]
    fn a_part_is_what_was_there() {
        let d = clip(8, 60, |n| 200 + (n % 90) as usize);
        let m = movie(&d);
        let (from, lines) = part(&m, 2.7, 6.5, true).unwrap();
        assert_eq!(from, 2.0, "from the whole picture before");
        let new = made(lines, &d);
        let n = movie(&new);
        let f = n.facts();
        assert_eq!((f.whole, f.sounds.len(), n.picture.count()), (vec![0.0, 1.0, 2.0, 3.0, 4.0], 2, 270));
        assert!((n.picture.end() - 90_000 * 9 / 2).abs() < 2 && !new.windows(4).any(|w| w == b"elst"));
        // the same bytes, picture by picture; and each sound beside the picture it was beside, to half a packet
        let bytes =
            |d: &[u8], t: &Track, i: u32| t.places(i, i + 1).iter().flat_map(|p| d[p.at as usize..(p.at + p.len) as usize].to_vec()).collect::<Vec<u8>>();
        for i in [0, 1, 59, 60, 269] {
            assert_eq!(bytes(&new, &n.picture, i), bytes(&d, &m.picture, 120 + i));
        }
        for k in 0..2 {
            let b = bytes(&new, &n.sounds[k], 40);
            let was = (b[1] as i64 | (b[2] as i64) << 8) * AAC;
            assert_eq!(b[0] as usize, k);
            assert!((was - 40 * AAC - 2 * SOUND as i64).abs() <= AAC / 2, "{was}");
        }
        // all of it
        let (_, lines) = part(&m, 0.0, m.facts().secs, true).unwrap();
        assert_eq!(movie(&made(lines, &d)).facts(), Facts { when: 7, ..m.facts() });
    }

    #[test]
    fn pictures_that_are_not_in_the_order_they_are_shown() {
        // as many encoders do: each fourth picture first, then the three before it, that need it; a whole one each 12
        let at = |n: i64| if n % 4 == 0 { n } else { n - n % 4 + [0, 4, 2, 3][(n % 4) as usize] - 1 };
        let mut order: Vec<i64> = vec![0];
        for g in 0..12 {
            order.extend([4, 1, 2, 3].map(|n| g * 4 + n));
        }
        let all: Vec<Picture> = order.iter().map(|n| Picture { at: n * 512, key: n % 12 == 0 }).collect();
        assert_eq!(at(4), 4);
        let mut t = movie(&clip(2, 30, |_| 30)).picture;
        t.scale = 512 * 30;
        let whole: Vec<usize> = (0..all.len()).filter(|i| all[*i].key).collect();
        for key in whole {
            for until in [1, 5, 13, 18, 30, 49, 99] {
                let until = all[key].at + until * 512 - 100;
                let Ok((l, from, end)) = Line::pictures(&t, &all, key, until) else { panic!("{key} {until}") };
                assert_eq!(from, all[key].at);
                // when each is decoded, and shown
                let (mut done, mut d) = (vec![], 0i64);
                l.times.iter().for_each(|(n, long)| (0..*n).for_each(|_| (done.push(d), d += *long as i64).0));
                assert_eq!(d, l.end);
                let late: Vec<u32> = if l.late.is_empty() { vec![0; done.len()] } else { l.late.iter().flat_map(|(n, by)| vec![*by; *n as usize]).collect() };
                let fine = (l.scale / t.scale) as i64;
                let mut shown: Vec<i64> = done.iter().zip(&late).map(|(d, l)| d + *l as i64).collect();
                assert_eq!((shown[0], done[0]), (0, 0));
                assert!(done.windows(2).all(|w| w[0] < w[1]) && late.iter().all(|l| *l < 1 << 30));
                shown.sort_unstable();
                // none is missing between the first and the end, and the end is where it was asked, to three pictures
                assert!(shown.iter().enumerate().all(|(i, s)| *s == i as i64 * 512 * fine), "{shown:?}");
                assert!((end - until).abs() <= 4 * 512 || end >= 48 * 512, "{until} {end}");
            }
        }
    }

    #[test]
    fn a_sound_that_starts_late_stays_in_its_place() {
        let d = clip(4, 30, |_| 30);
        let mut m = movie(&d);
        // (its own file says: a second later)
        m.sounds[0].shift = -(SOUND as i64);
        let l = Line::sound(&m.sounds[0], 0.0, 3.0).unwrap();
        assert_eq!(l.times[0], (1, SOUND + AAC as u32));
        assert!((l.end - 3 * SOUND as i64).abs() <= AAC && l.times.len() == 2);
        assert!(Line::sound(&m.sounds[0], 0.0, 0.5).is_none(), "nothing is heard there");
        assert_eq!(l.stretches.iter().map(|s| s.n).sum::<u32>(), l.n);
        assert!(l.stretches.is_sorted_by_key(|s| s.turn));
    }

    #[test]
    fn the_guess_is_about_right() {
        // quiet, then busy
        let d = clip(20, 60, |n| if n < 600 { 300 } else { 6000 });
        let m = movie(&d);
        let f = m.facts();
        for (from, until) in [(0.0, 20.0), (0.0, 8.0), (9.0, 11.0), (12.0, 19.5), (3.0, 3.5)] {
            let (_, mut lines) = part(&m, from, until, true).unwrap();
            let real = lay(&mut lines, &PLAIN).1 as f64;
            let told = guess(&f, d.len() as u64, from, until, Make::Part) as f64;
            assert!((told / real - 1.0).abs() < 0.05, "{from} {until}: {told} {real}");
        }
        let all = d.len() as u64;
        assert_eq!(guess(&f, all, 0.0, 20.0, Make::Under(1_000_000)), 950_000);
        assert!(guess(&f, all, 0.0, 1.0, Make::Under(1_000_000)) < 60_000, "it fits as it is");
        // (nothing known, nothing kept)
        assert_eq!(guess(&Facts::default(), 0, 3.0, 1.0, Make::Part), 0);
    }

    #[test]
    fn the_picture_follows_the_bits() {
        let s = |fps, bits: f64| ladder(1920, 1080, fps, bits * 1e6);
        assert_eq!(s(60.0, 9.0), Some((1920, 1080, 60.0)));
        assert_eq!(s(60.0, 4.6), Some((1280, 720, 60.0)));
        assert_eq!(s(60.0, 2.4), Some((1280, 720, 30.0)));
        assert_eq!(s(60.0, 1.1), Some((960, 540, 30.0)));
        assert_eq!(s(60.0, 0.7), None);
        assert_eq!(s(30.0, 6.0), Some((1920, 1080, 30.0)));
        assert_eq!(ladder(1280, 720, 60.0, 9e6), Some((1280, 720, 60.0)), "never larger");
        assert_eq!(ladder(2560, 1440, 144.0, 9e6), Some((1920, 1080, 60.0)));
        assert_eq!(ladder(3440, 1440, 60.0, 9e6), Some((1720, 720, 60.0)), "a wide one has more to show");
        // (what is too busy for its size gets the next one down)
        let asked = |bits| ladder(1920, 1080, 60.0, bits);
        let down = smaller((1920, 1080, 60.0), 20e6, &asked);
        assert_eq!((down, smaller((960, 540, 30.0), 1e6, &asked)), ((1280, 720, 60.0), (960, 540, 30.0)));
        assert_eq!((rate(144.0, 60.0), rate(59.94, 60.0), rate(60.0, 30.0), rate(24.0, 30.0)), ((60.0, 60), (59.94, 60), (30.0, 30), (24.0, 24)));
    }

    #[test]
    fn tall_pictures() {
        let c = |w, h, at| {
            let r = tall_crop(w, h, at);
            assert!(
                r.left >= 0 && r.top >= 0 && r.right <= w as i32 && r.bottom <= h as i32 && [r.left, r.top, r.right, r.bottom].iter().all(|v| v % 2 == 0),
                "{r:?}"
            );
            (r.left, r.top, r.right - r.left, r.bottom - r.top)
        };
        assert_eq!((c(1920, 1080, 0.0), c(1920, 1080, 1.0), c(1920, 1080, 0.5)), ((0, 0, 608, 1080), (1312, 0, 608, 1080), (656, 0, 608, 1080)));
        assert_eq!(c(1080, 1920, 0.3), (0, 0, 1080, 1920));
        assert_eq!(c(1000, 2000, 0.3).2, 1000, "a thinner one is cut in its height");
        assert_eq!((tall_size(1280, 720), tall_size(2560, 1440)), ((720, 1280), (1080, 1920)));
    }

    #[test]
    fn fewer_pictures_are_evenly_spread() {
        let d = clip(3, 144, |_| 30);
        let m = movie(&d);
        let s = Show::of(&m, 1.0, 3.0, 60.0).unwrap();
        assert_eq!((s.fps, s.list.len(), s.list[0]), (60, 120, (90_000, 0)));
        assert!(s.list.windows(2).all(|w| w[1].1 - w[0].1 == 1500), "a regular pace");
        assert!(s.list.iter().all(|(was, new)| (was - 90_000 - new).abs() <= 700), "each beside its own time");
        let all = Show::of(&m, 0.0, 0.5, 144.0).unwrap();
        assert_eq!((all.list.len(), all.end()), (72, 45_000));
        assert_eq!(Show::of(&m, 1.001, 1.002, 60.0).unwrap().list.len(), 1, "shorter than a picture: the one shown then");
    }

    #[test]
    fn a_damaged_clip_never_breaks_the_app() {
        let d = clip(4, 30, |n| 40 + n as usize % 5);
        let mut dice = Dice(4);
        for _ in 0..4000 {
            let bad = spoil(&d, &mut dice);
            let Some(m) = Movie::read(&mut Cursor::new(&bad)) else { continue };
            let from = dice.roll(40) as f64 / 10.0;
            if let Ok((_, mut lines)) = part(&m, from, from + dice.roll(30) as f64 / 10.0, true) {
                lay(&mut lines, &PLAIN);
            }
            let _ = Show::of(&m, from, from + 1.0, 60.0);
        }
    }

    #[test]
    fn to_the_end_whatever_is_known_of_the_length() {
        let dir = std::env::temp_dir().join(format!("plume-replay-test-end-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for (n, d) in [clip(6, 60, |_| 200), pieces()].iter().enumerate() {
            let file = dir.join(format!("{n}.mp4"));
            std::fs::write(&file, d).unwrap();
            let whole = movie(d).facts();
            for make in [Make::Part, Make::Under(d.len() as u64 * 2)] {
                let go = |from: f64, until: f64| {
                    let job = Job { file: file.clone(), from, until, make, to: dir.join("new.mp4"), title: String::new() };
                    std::fs::read(run(&job, &Link::default()).unwrap()).unwrap()
                };
                // (the list does not know the length of a clip that it could not open yet)
                let all = go(0.0, f64::INFINITY);
                assert_eq!(movie(&all).facts().secs, whole.secs, "{n} {make:?}");
                assert_eq!(movie(&all).picture.count(), movie(d).picture.count());
                assert!(all == go(0.0, whole.secs) && all == go(0.0, 1e300));
                assert_eq!(movie(&go(1.0, f64::INFINITY)).facts().secs, movie(&go(1.0, whole.secs)).facts().secs);
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_has_its_name_once_it_is_whole() {
        let dir = std::env::temp_dir().join(format!("plume-replay-test-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (file, to) = (dir.join("a.mp4"), dir.join("b.mp4"));
        let d = clip(6, 60, |_| 20_000);
        std::fs::write(&file, &d).unwrap();
        let job = Job { file: file.clone(), from: 1.0, until: 5.0, make: Make::Part, to: to.clone(), title: "New".into() };
        let go = |j: &Job| {
            let (tx, rx) = std::sync::mpsc::channel();
            let w = Work::start(j.clone(), move |r| tx.send(r).unwrap());
            let r = rx.recv().unwrap();
            assert!(rx.recv().is_err(), "it answers once");
            (r, w.progress())
        };
        assert_eq!(go(&job), (Ok(to.clone()), 1.0));
        let f = crate::mp4read::facts(&to).unwrap();
        assert_eq!((f.secs.round(), f.when), (4.0, 3_800_000_001), "its date is the one of its first picture");
        assert_eq!(go(&job).0, Ok(dir.join("b (2).mp4")), "a name that is taken is not written over");
        assert_eq!(go(&Job { to: file.clone(), ..job.clone() }).0, Err(Fail::Write));
        assert_eq!(go(&Job { file: dir.join("none.mp4"), to: dir.join("c.mp4"), ..job.clone() }).0, Err(Fail::Read));
        assert_eq!(go(&Job { to: dir.join("no folder").join("c.mp4"), ..job.clone() }).0, Err(Fail::Write));
        // one that was asked to stop is still there when the next one, of the same name, starts
        let (name, f) = new_file(&dir.join("e.mp4")).unwrap();
        assert_eq!(go(&Job { to: dir.join("e.mp4"), ..job.clone() }).0, Ok(dir.join("e.mp4")));
        assert!(name.exists() && std::fs::remove_file(&name).is_err(), "each has its own");
        drop(f);
        assert!(!name.exists(), "gone by itself, even when the program ends there");
        // (left by a PC that was turned off)
        std::fs::write(&name, "old").unwrap();
        assert_eq!(new_file(&dir.join("e.mp4")).unwrap().0, name);
        // stopped at once
        let (tx, rx) = std::sync::mpsc::channel();
        let link = Link::default();
        link.stop.store(true, Relaxed);
        assert_eq!(run(&Job { to: dir.join("d.mp4"), ..job.clone() }, &link), Err(Fail::Stopped));
        drop(Work::start(Job { to: dir.join("d.mp4"), ..job }, move |r| tx.send(r).unwrap()));
        assert!(rx.recv().unwrap().is_ok_and(|p| p.exists()) || !dir.join("d.mp4").exists());
        assert_eq!(std::fs::read(&file).unwrap(), d, "the clip is as it was");
        assert!(std::fs::read_dir(&dir).unwrap().flatten().all(|e| e.path().extension().is_some_and(|x| x == "mp4")), "nothing is left behind");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
