//! The shape of a song: how strong its sound is from its start to its end, for the seek bar. Made once, from the whole
//! file, on a thread that works behind everything else, and kept in the data folder (`waves`, about half a kilobyte a
//! song). The same reading gives the song's loudness (loud.rs), its tempo and its key (beat.rs): a file is never decoded
//! twice for them.

use crate::{
    beat,
    library::{self, Track},
    loud,
    loud::Loud,
};
use std::{
    path::{Path, PathBuf},
    sync::{Mutex, MutexGuard},
};

/// How finely a song is cut.
pub const BINS: usize = 480;
/// The first bytes of a file of the folder: what it is, and how it was made (another number: made again).
const MARK: &[u8; 4] = b"PWS1";
/// Mark, five numbers, the key.
const HEAD: usize = 4 + 5 * 4 + 1;

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    /// Seconds of sound.
    pub dur: f32,
    pub loud: Option<Loud>,
    /// Beats a minute (0: no clear beat).
    pub bpm: f32,
    /// See `beat::key_name`.
    pub key: Option<u8>,
    /// How strong the sound is, `BINS` times from the start to the end (255: the strongest passages).
    pub bins: Vec<u8>,
}

impl Shape {
    /// There is something to show (not a silence).
    pub fn heard(&self) -> bool {
        self.bins.iter().any(|b| *b > 0)
    }

    /// The strengths of `n` bars side by side (0 to 1), whatever `n` is.
    pub fn bars(&self, n: usize) -> Vec<f32> {
        let len = self.bins.len();
        if n == 0 || len == 0 {
            return Vec::new();
        }
        let of = |i: usize| i * len / n;
        (0..n)
            .map(|i| {
                let (a, b) = (of(i).min(len - 1), of(i + 1).clamp(of(i) + 1, len));
                let part = &self.bins[a..b.max(a + 1)];
                part.iter().map(|b| *b as f32).sum::<f32>() / part.len() as f32 / 255.0
            })
            .collect()
    }

    fn bytes(&self) -> Vec<u8> {
        let mut v = MARK.to_vec();
        let l = self.loud.unwrap_or(Loud { lufs: f32::NAN, peak: f32::NAN });
        for x in [self.dur, l.lufs, l.peak, self.bpm, 0.0] {
            v.extend(x.to_le_bytes());
        }
        v.push(self.key.unwrap_or(u8::MAX));
        v.extend(&self.bins);
        v
    }

    fn read(b: &[u8]) -> Option<Shape> {
        if b.len() != HEAD + BINS || &b[..4] != MARK {
            return None;
        }
        let n = |i: usize| f32::from_le_bytes([b[4 + i * 4], b[5 + i * 4], b[6 + i * 4], b[7 + i * 4]]);
        let (dur, lufs, peak, bpm) = (n(0), n(1), n(2), n(3));
        if !(dur.is_finite() && dur > 0.0 && (0.0..=400.0).contains(&bpm)) {
            return None;
        }
        Some(Shape {
            dur,
            loud: (lufs.is_finite() && peak.is_finite()).then_some(Loud { lufs, peak }),
            bpm,
            key: Some(b[HEAD - 1]).filter(|k| *k < 24),
            bins: b[HEAD..].to_vec(),
        })
    }
}

/// Makes a shape from the sound, given moment by moment.
struct Maker {
    rate: u32,
    /// Moments in a twentieth of a second, those of the current one, and its energy.
    step: usize,
    n: usize,
    sum: f64,
    parts: Vec<f32>,
    frames: u64,
    meter: loud::Meter,
    beat: beat::Finder,
}

impl Maker {
    fn new(rate: u32) -> Maker {
        let step = (rate as usize / 20).max(1);
        Maker { rate, step, n: 0, sum: 0.0, parts: Vec::new(), frames: 0, meter: loud::Meter::new(rate), beat: beat::Finder::new(rate) }
    }

    #[inline]
    fn frame(&mut self, l: f32, r: f32) {
        self.frames += 1;
        self.meter.frame(l, r);
        self.beat.sample((l + r) * 0.5);
        let e = (l * l + r * r) as f64 * 0.5;
        self.sum += if e.is_finite() { e } else { 0.0 };
        self.n += 1;
        if self.n == self.step {
            self.parts.push((self.sum / self.step as f64).sqrt() as f32);
            (self.n, self.sum) = (0, 0.0);
        }
    }

    fn end(self) -> Option<Shape> {
        if self.frames == 0 || self.parts.is_empty() {
            return None;
        }
        let (bpm, key) = self.beat.end();
        Some(Shape { dur: self.frames as f32 / self.rate as f32, loud: self.meter.end(), bpm, key, bins: bins(&self.parts) })
    }
}

/// `BINS` strengths out of as many parts as there are: the strongest passages fill the height, whatever the level of the
/// song, and the quiet ones can still be told apart.
fn bins(parts: &[f32]) -> Vec<u8> {
    let len = parts.len() as f64;
    let raw: Vec<f32> = (0..BINS)
        .map(|i| {
            let (a, b) = (i as f64 * len / BINS as f64, (i + 1) as f64 * len / BINS as f64);
            let (a, b) = (a as usize, (b.ceil() as usize).min(parts.len()).max(a as usize + 1));
            // between the mean and the top of the passage: a drum is seen, one click is not all there is
            let p = &parts[a.min(parts.len() - 1)..b];
            let mean = p.iter().sum::<f32>() / p.len() as f32;
            0.5 * (mean + p.iter().copied().fold(0.0, f32::max))
        })
        .collect();
    let mut order = raw.clone();
    order.sort_by(f32::total_cmp);
    let top = order[BINS * 97 / 100];
    if top < 1e-5 {
        return vec![0; BINS];
    }
    raw.iter().map(|x| ((x / top).min(1.0).powf(1.25) * 255.0).round() as u8).collect()
}

/// Where the shape of a song is kept.
fn file(key: &str) -> PathBuf {
    library::data_dir().join("waves").join(format!("{:016x}.shape", crate::yt::fnv(key)))
}

/// The shape kept of a song. A file of the person may have been replaced by another: then it is made again.
pub fn kept(t: &Track) -> Option<Shape> {
    let s = Shape::read(&std::fs::read(file(&t.key)).ok()?)?;
    (!t.local() || t.dur <= 0.0 || (s.dur as f64 - t.dur).abs() < 3.0).then_some(s)
}

/// The most of a song that is read (`loud::walk`), in seconds.
const LONGEST: f64 = 1800.0;

/// The songs whose sound is worth reading now: the one on screen, the one played, the next one. A song skipped before
/// its turn is not read at all, one being read is left there: songs skipped quickly leave no thread behind them.
static WANTED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn wanted_now() -> MutexGuard<'static, Vec<String>> {
    WANTED.lock().unwrap_or_else(|e| e.into_inner())
}

/// These songs only are wanted from now on.
pub fn want<'a>(keys: impl Iterator<Item = &'a String> + Clone) {
    let mut now = wanted_now();
    if !now.iter().eq(keys.clone()) {
        *now = keys.cloned().collect();
    }
}

/// This one too, until the next `want`.
pub fn want_too(key: &str) {
    let mut now = wanted_now();
    if !now.iter().any(|k| k == key) {
        now.push(key.into());
    }
}

pub fn wanted(key: &str) -> bool {
    wanted_now().iter().any(|k| k == key)
}

/// One song is read at a time.
fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}

/// The shape of a song, from what is kept or from its whole file. Blocking (under a second for a song): call it on a
/// thread, which goes behind the others. `going`: false once it is not worth it any more (`loud::GIVEN_UP`).
pub fn of(t: &Track, path: &Path, going: impl Fn() -> bool) -> Result<Shape, String> {
    if let Some(s) = kept(t) {
        return Ok(s);
    }
    crate::viz::quietly();
    let _turn = turn();
    // (made meanwhile by the one that had the turn)
    if let Some(s) = kept(t) {
        return Ok(s);
    }
    let s = read(path, going)?;
    // (a song that long has only its beginning: no shape to keep)
    if (s.dur as f64) < LONGEST - 1.0 {
        let f = file(&t.key);
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = library::write_atomic(&f, &s.bytes());
    }
    Ok(s)
}

fn read(path: &Path, going: impl Fn() -> bool) -> Result<Shape, String> {
    let mut m: Option<Maker> = None;
    loud::walk(path, going, |rate, l, r| m.get_or_insert_with(|| Maker::new(rate)).frame(l, r))?;
    m.and_then(Maker::end).ok_or_else(|| "nothing to hear".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shape_follows_the_song_and_survives_the_disk() {
        // quiet, loud, silent
        let mut m = Maker::new(48_000);
        for i in 0..48_000 * 30 {
            let amp = if i < 480_000 {
                0.1
            } else if i < 960_000 {
                0.5
            } else {
                0.0
            };
            let x = (i as f32 * 0.05).sin() * amp;
            m.frame(x, x);
        }
        let s = m.end().unwrap();
        assert!((s.dur - 30.0).abs() < 0.01 && s.bins.len() == BINS && s.heard());
        assert!(s.bins[300] > 250 && s.bins[60] < 60 && s.bins[60] > 10 && s.bins[400] == 0, "{:?}", (s.bins[60], s.bins[300], s.bins[400]));
        assert_eq!(Shape::read(&s.bytes()), Some(s.clone()));
        // any number of bars, wider or finer than what is kept
        for n in [1, 7, 90, BINS, 700] {
            let b = s.bars(n);
            assert!(b.len() == n && b.iter().all(|x| (0.0..=1.0).contains(x)), "{n}");
        }
        assert_eq!((s.bars(0).len(), s.bars(3)[2]), (0, 0.0));
    }

    #[test]
    fn a_damaged_file_is_no_shape() {
        let mut m = Maker::new(44_100);
        (0..44_100 * 12).for_each(|i| m.frame((i as f32 * 0.1).sin(), 0.0));
        let good = m.end().unwrap().bytes();
        assert!(Shape::read(&good).is_some());
        for bad in [&good[..good.len() - 1], &good[1..], b"", &[&good[..4], &f32::NAN.to_le_bytes()[..], &good[8..]].concat()] {
            assert_eq!(Shape::read(bad), None);
        }
        // a silence has a shape, with nothing in it
        let mut m = Maker::new(44_100);
        (0..44_100 * 2).for_each(|_| m.frame(0.0, 0.0));
        assert!(!m.end().unwrap().heard());
        assert_eq!(Maker::new(44_100).end(), None);
    }

    #[test]
    fn a_song_nobody_waits_for_is_not_read() {
        let (a, b) = ("yt:one".to_string(), "yt:two".to_string());
        want([&a].into_iter());
        want_too(&b);
        want_too(&b);
        assert!(wanted(&a) && wanted(&b) && wanted_now().len() == 2);
        want([&b].into_iter());
        assert!(!wanted(&a) && wanted(&b));
        // a file of ten seconds: left as soon as it is not wanted, read to its end otherwise
        let f = std::env::temp_dir().join(format!("plume-wave-{}.wav", std::process::id()));
        let sound: Vec<u8> = (0..441_000).flat_map(|i| (((i as f32 * 0.05).sin() * 9000.0) as i16).to_le_bytes()).collect();
        let n = sound.len() as u32;
        let head = [&b"RIFF"[..], &(n + 36).to_le_bytes(), b"WAVEfmt ", &16u32.to_le_bytes(), &[1, 0, 1, 0], &44_100u32.to_le_bytes()].concat();
        let head = [&head[..], &88_200u32.to_le_bytes(), &[2, 0, 16, 0], b"data", &n.to_le_bytes()].concat();
        std::fs::write(&f, [head, sound].concat()).unwrap();
        let asked = std::cell::Cell::new(0);
        let some = read(&f, || asked.replace(asked.get() + 1) < 5);
        let all = read(&f, || true);
        let _ = std::fs::remove_file(&f);
        assert_eq!((some, asked.get()), (Err(loud::GIVEN_UP.to_string()), 6));
        assert!((all.unwrap().dur - 10.0).abs() < 0.05);
    }

    /// The time and the figures for real files: PLUME_LOUD_FILES="file|file" (release build for the time).
    #[test]
    #[ignore]
    fn reads_files() {
        for f in std::env::var("PLUME_LOUD_FILES").unwrap_or_default().split('|').filter(|f| !f.is_empty()) {
            let t = std::time::Instant::now();
            let s = read(Path::new(f), || true);
            println!("{f}: {:?} in {:?}", s.map(|s| (s.dur, s.loud, s.bpm, s.key.map(beat::key_name))), t.elapsed());
        }
    }
}
