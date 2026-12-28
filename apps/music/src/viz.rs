//! What the visualizer hears. The audio thread drops the mixed sound (after the equalizer, before the volume) into a
//! ring of atomics: no lock, no allocation, nothing it could ever wait for. Another thread reads the ring, takes the
//! spectrum (a windowed FFT), smooths it and finds the beats. The window only copies the result.

use std::{
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

/// Bands of the spectrum, from 40 Hz to 16 kHz, spaced like notes.
pub const BANDS: usize = 64;
/// Points of the waveform.
pub const WAVE: usize = 256;
/// Samples under the window of the FFT (85 ms at 48 kHz: its middle is what the sound card plays now).
pub const SIZE: usize = 4096;
const LOW: f32 = 40.0;
const HIGH: f32 = 16_000.0;
const RING: usize = 1 << 14;

/// This thread works behind everything else (the sound and the window come first).
pub fn quietly() {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
    }
}

// ───────────────────────── the ring ─────────────────────────

/// The last third of a second of sound (mono). One writer (the audio thread), one reader.
pub struct Tap {
    ring: Box<[AtomicU32]>,
    at: AtomicUsize,
    on: AtomicBool,
    rate: AtomicU32,
}

impl Tap {
    pub fn new() -> Tap {
        Tap { ring: (0..RING).map(|_| AtomicU32::new(0)).collect(), at: AtomicUsize::new(0), on: AtomicBool::new(false), rate: AtomicU32::new(48_000) }
    }

    /// For one block of sound. None: nobody looks at the visualizer.
    #[inline]
    pub fn writer(&self, rate: u32) -> Option<Writer<'_>> {
        if !self.on.load(Ordering::Relaxed) {
            return None;
        }
        self.rate.store(rate, Ordering::Relaxed);
        Some(Writer { tap: self, at: self.at.load(Ordering::Relaxed) })
    }

    /// The newest samples, oldest first.
    fn latest(&self, out: &mut [f32]) {
        let end = self.at.load(Ordering::Acquire);
        let start = end.wrapping_sub(out.len());
        for (i, o) in out.iter_mut().enumerate() {
            *o = f32::from_bits(self.ring[start.wrapping_add(i) & (RING - 1)].load(Ordering::Relaxed));
        }
    }
}

pub struct Writer<'a> {
    tap: &'a Tap,
    at: usize,
}

impl Writer<'_> {
    #[inline]
    pub fn push(&mut self, x: f32) {
        self.tap.ring[self.at & (RING - 1)].store(x.to_bits(), Ordering::Relaxed);
        self.at = self.at.wrapping_add(1);
    }
}

impl Drop for Writer<'_> {
    fn drop(&mut self) {
        self.tap.at.store(self.at, Ordering::Release);
    }
}

// ───────────────────────── the spectrum ─────────────────────────

/// One picture of the sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// 0..1, smoothed.
    pub bands: [f32; BANDS],
    pub wave: [f32; WAVE],
    /// How loud, 0..1, smoothed.
    pub level: f32,
    pub bass: f32,
    /// 1 on a beat, then fading.
    pub beat: f32,
    /// The loudest note (0: silence).
    pub peak_hz: f32,
    /// How many times the spectrum was taken.
    pub seq: u64,
}

impl Default for Frame {
    fn default() -> Self {
        Frame { bands: [0.0; BANDS], wave: [0.0; WAVE], level: 0.0, bass: 0.0, beat: 0.0, peak_hz: 0.0, seq: 0 }
    }
}

impl Frame {
    /// Nothing moves any more.
    pub fn still(&self) -> bool {
        self.level < 0.002 && self.beat < 0.01 && self.bands.iter().all(|b| *b < 0.002)
    }
}

/// The band a frequency falls in.
#[cfg(any(test, feature = "test-hook"))]
pub fn band_of(hz: f32) -> usize {
    let t = (hz.max(LOW) / LOW).ln() / (HIGH / LOW).ln();
    ((t * BANDS as f32) as usize).min(BANDS - 1)
}

fn edge(i: usize) -> f32 {
    LOW * (HIGH / LOW).powf(i as f32 / BANDS as f32)
}

/// Keeps a value in step with another: fast up, slow down, the same at any frame rate.
fn follow(v: &mut f32, to: f32, dt: f32, up: f32, down: f32) {
    let tau = if to > *v { up } else { down };
    *v += (to - *v) * (1.0 - (-dt / tau.max(0.001)).exp());
    if *v < 0.0005 && to < 0.0005 {
        *v = 0.0;
    }
}

/// Everything is allocated once, in `new`.
pub struct Analyzer {
    window: Vec<f32>,
    /// Twiddles of the half-size complex FFT, and of the step that makes it a real one.
    tw: Vec<(f32, f32)>,
    tw_real: Vec<(f32, f32)>,
    buf: Vec<(f32, f32)>,
    mag: Vec<f32>,
    edges: [f32; BANDS + 1],
    /// Slow automatic gain (dB): a quiet record still moves.
    auto: f32,
    low_avg: f32,
    since_beat: f32,
}

impl Analyzer {
    pub fn new() -> Analyzer {
        use std::f32::consts::TAU;
        let half = SIZE / 2;
        let mut edges = [0.0; BANDS + 1];
        for (i, e) in edges.iter_mut().enumerate() {
            *e = edge(i);
        }
        Analyzer {
            window: (0..SIZE).map(|i| 0.5 - 0.5 * (TAU * i as f32 / (SIZE - 1) as f32).cos()).collect(),
            tw: (0..half / 2).map(|i| (TAU * i as f32 / half as f32).sin_cos()).map(|(s, c)| (c, -s)).collect(),
            tw_real: (0..=half).map(|i| (TAU * i as f32 / SIZE as f32).sin_cos()).map(|(s, c)| (c, -s)).collect(),
            buf: vec![(0.0, 0.0); half],
            mag: vec![0.0; half + 1],
            edges,
            auto: 0.0,
            low_avg: 0.0,
            since_beat: 1.0,
        }
    }

    /// The size of each frequency of `x` (a sine of 1 gives 1 in its bin), in `self.mag`.
    fn transform(&mut self, x: &[f32]) {
        let half = SIZE / 2;
        let bits = half.trailing_zeros();
        for i in 0..half {
            let j = (i as u32).reverse_bits() >> (32 - bits);
            self.buf[j as usize] = (x[i * 2] * self.window[i * 2], x[i * 2 + 1] * self.window[i * 2 + 1]);
        }
        let mut len = 2;
        while len <= half {
            let step = half / len;
            for block in (0..half).step_by(len) {
                for k in 0..len / 2 {
                    let (wr, wi) = self.tw[k * step];
                    let (ar, ai) = self.buf[block + k];
                    let (br, bi) = self.buf[block + k + len / 2];
                    let (tr, ti) = (br * wr - bi * wi, br * wi + bi * wr);
                    self.buf[block + k] = (ar + tr, ai + ti);
                    self.buf[block + k + len / 2] = (ar - tr, ai - ti);
                }
            }
            len *= 2;
        }
        // two real halves were packed in one complex transform: unpacked here. The window halves the size of a sine.
        let scale = 4.0 / SIZE as f32;
        for k in 0..=half {
            let (ar, ai) = self.buf[k % half];
            let (br, bi) = self.buf[(half - k) % half];
            let (er, ei) = ((ar + br) * 0.5, (ai - bi) * 0.5);
            let (or, oi) = ((ai + bi) * 0.5, (br - ar) * 0.5);
            let (wr, wi) = self.tw_real[k];
            let (re, im) = (er + or * wr - oi * wi, ei + or * wi + oi * wr);
            self.mag[k] = (re * re + im * im).sqrt() * scale;
        }
    }

    /// The next picture of the sound: `x` are the newest `SIZE` samples, `dt` the time since the last picture.
    /// `sensitivity` and `smoothing`: 0..1.
    pub fn step(&mut self, x: &[f32], rate: u32, dt: f32, sensitivity: f32, smoothing: f32, f: &mut Frame) {
        f.seq += 1;
        let recent = &x[SIZE - 2048..];
        let rms = (recent.iter().map(|s| s * s).sum::<f32>() / recent.len() as f32).sqrt();
        // (-76 dB; samples that are no sound, no number or far too large, are a silence too)
        let power: f32 = x.iter().map(|s| s * s).sum();
        let silent = rms < 1.5e-4 || power.is_nan() || power > 1e20;
        if silent {
            self.mag.fill(0.0);
        } else {
            self.transform(x);
        }
        let hz = rate as f32 / SIZE as f32;
        let boost = (sensitivity.clamp(0.0, 1.0) - 0.5) * 28.0 + self.auto;
        let release = 0.07 + smoothing.clamp(0.0, 1.0) * 0.45;
        let attack = 0.012 + smoothing.clamp(0.0, 1.0) * 0.04;
        let mut top = -120.0f32;
        for b in 0..BANDS {
            let (lo, hi) = (self.edges[b] / hz, self.edges[b + 1] / hz);
            let mut amp = 0.0f32;
            let (i0, i1) = (lo.ceil() as usize, (hi.floor() as usize).min(SIZE / 2));
            if i0 <= i1 {
                for m in &self.mag[i0..=i1] {
                    amp = amp.max(*m);
                }
            } else if lo < (SIZE / 2) as f32 {
                // (above half the output's rate there is no sound to show)
                // a band narrower than a bin: between its two neighbours
                let mid = (lo + hi) * 0.5;
                let i = (mid as usize).min(SIZE / 2 - 1);
                let t = (mid - i as f32).clamp(0.0, 1.0);
                amp = self.mag[i] * (1.0 - t) + self.mag[i + 1] * t;
            }
            // music fades toward the highs: 3 dB per octave given back
            let center = (self.edges[b] * self.edges[b + 1]).sqrt();
            let db = 20.0 * amp.max(1e-7).log10() + (3.0 * (center / 1000.0).log2()).clamp(-10.0, 12.0);
            top = top.max(db);
            let v = if silent { 0.0 } else { ((db + boost + 60.0) / 50.0).clamp(0.0, 1.0).powf(1.25) };
            follow(&mut f.bands[b], v, dt, attack, release);
        }
        // the loudest band near the top of the scale, whatever the record: slowly, at most -8 … +14 dB
        if !silent {
            let want = (-14.0 - top).clamp(-8.0, 14.0);
            let tau = if want < self.auto { 1.2 } else { 5.0 };
            self.auto += (want - self.auto) * (1.0 - (-dt / tau).exp());
        }
        // the loudest frequency
        f.peak_hz = if silent {
            0.0
        } else {
            let (mut best, mut at) = (0.0f32, 1usize);
            for (i, m) in self.mag.iter().enumerate().skip(1) {
                if *m > best {
                    best = *m;
                    at = i;
                }
            }
            let (l, r) = (self.mag[at - 1], self.mag[(at + 1).min(SIZE / 2)]);
            let d = l - 2.0 * best + r;
            (at as f32 + if d.abs() > 1e-9 { (0.5 * (l - r) / d).clamp(-0.5, 0.5) } else { 0.0 }) * hz
        };
        // loudness, bass, beats
        let loud = if silent { 0.0 } else { ((20.0 * rms.log10() + boost + 46.0) / 46.0).clamp(0.0, 1.0) };
        follow(&mut f.level, loud, dt, 0.03, 0.18 + smoothing * 0.3);
        let n_low = (150.0 / hz) as usize;
        let low: f32 = if silent { 0.0 } else { self.mag[(40.0 / hz) as usize..=n_low].iter().map(|m| m * m).sum::<f32>().sqrt() };
        let bass = ((20.0 * low.max(1e-6).log10() + boost + 40.0) / 40.0).clamp(0.0, 1.0);
        follow(&mut f.bass, if silent { 0.0 } else { bass }, dt, 0.015, 0.16 + smoothing * 0.2);
        self.since_beat += dt;
        f.beat = if f.beat < 0.004 { 0.0 } else { f.beat * (-dt / 0.2).exp() };
        if low > 0.012 && low > self.low_avg * 1.3 && self.since_beat > 0.2 {
            self.since_beat = 0.0;
            f.beat = 1.0;
        }
        self.low_avg += (low - self.low_avg) * (1.0 - (-dt / 0.6).exp());
        // the waveform of the last 21 ms
        let tail = &x[SIZE - WAVE * 4..];
        for (i, w) in f.wave.iter_mut().enumerate() {
            let s = if silent { 0.0 } else { tail[i * 4..i * 4 + 4].iter().sum::<f32>() * 0.25 };
            follow_signed(w, s, dt);
        }
    }
}

fn follow_signed(v: &mut f32, to: f32, dt: f32) {
    *v += (to - *v) * (1.0 - (-dt / 0.02).exp());
    if v.abs() < 0.0005 && to.abs() < 0.0005 {
        *v = 0.0;
    }
}

// ───────────────────────── its thread ─────────────────────────

struct Shared {
    /// Pictures per second wanted (0: asleep).
    fps: Mutex<u32>,
    cv: Condvar,
    frame: Mutex<Frame>,
    sensitivity: AtomicU32,
    smoothing: AtomicU32,
    /// Time spent on the spectrum, in microseconds (for the measures).
    busy_us: AtomicU64,
}

/// The analysis thread. It sleeps (no wake-up at all) until a visualizer is on screen.
pub struct Viz {
    tap: Arc<Tap>,
    sh: Arc<Shared>,
}

impl Viz {
    /// `ready`: called on the analysis thread after each picture (the window draws it at once).
    pub fn start(tap: Arc<Tap>, ready: impl Fn() + Send + 'static) -> Viz {
        let sh = Arc::new(Shared {
            fps: Mutex::new(0),
            cv: Condvar::new(),
            frame: Mutex::new(Frame::default()),
            sensitivity: AtomicU32::new(0.5f32.to_bits()),
            smoothing: AtomicU32::new(0.5f32.to_bits()),
            busy_us: AtomicU64::new(0),
        });
        let (t2, s2) = (tap.clone(), sh.clone());
        std::thread::Builder::new().name("spectrum".into()).spawn(move || run(&t2, &s2, &ready)).expect("spectrum thread");
        Viz { tap, sh }
    }

    /// Wakes the analysis (`fps` pictures per second) or puts it to sleep (0).
    pub fn set(&self, fps: u32) {
        // the sound of last time is forgotten first
        if fps > 0 && !self.tap.on.load(Ordering::Relaxed) {
            self.tap.ring.iter().for_each(|s| s.store(0, Ordering::Relaxed));
        }
        self.tap.on.store(fps > 0, Ordering::Relaxed);
        let mut g = self.sh.fps.lock().unwrap();
        if *g != fps {
            *g = fps;
            self.sh.cv.notify_all();
        }
    }

    pub fn tune(&self, sensitivity: f32, smoothing: f32) {
        self.sh.sensitivity.store(sensitivity.to_bits(), Ordering::Relaxed);
        self.sh.smoothing.store(smoothing.to_bits(), Ordering::Relaxed);
    }

    /// The last picture of the sound.
    pub fn frame(&self) -> Frame {
        *self.sh.frame.lock().unwrap()
    }

    #[cfg(feature = "test-hook")]
    pub fn busy_us(&self) -> u64 {
        self.sh.busy_us.load(Ordering::Relaxed)
    }

    #[cfg(feature = "test-hook")]
    pub fn fps(&self) -> u32 {
        *self.sh.fps.lock().unwrap()
    }
}

fn run(tap: &Tap, sh: &Shared, ready: &dyn Fn()) {
    let mut an = Analyzer::new();
    let mut x = vec![0.0f32; SIZE];
    let mut f = Frame::default();
    let mut last = Instant::now();
    let mut due = last;
    loop {
        let fps = {
            let mut g = sh.fps.lock().unwrap();
            while *g == 0 {
                g = sh.cv.wait(g).unwrap();
            }
            *g
        };
        let start = Instant::now();
        // after a sleep, the old sound is forgotten
        let dt = (start - last).as_secs_f32();
        last = start;
        if dt > 0.5 {
            f = Frame { seq: f.seq, ..Frame::default() };
        }
        tap.latest(&mut x);
        let (se, sm) = (f32::from_bits(sh.sensitivity.load(Ordering::Relaxed)), f32::from_bits(sh.smoothing.load(Ordering::Relaxed)));
        an.step(&x, tap.rate.load(Ordering::Relaxed), dt.min(0.1), se, sm, &mut f);
        *sh.frame.lock().unwrap() = f;
        sh.busy_us.fetch_add(start.elapsed().as_micros() as u64, Ordering::Relaxed);
        ready();
        // a steady beat: the time of the work does not add up
        due += Duration::from_secs_f32(1.0 / fps as f32);
        let now = Instant::now();
        match due.checked_duration_since(now) {
            Some(wait) => std::thread::sleep(wait),
            None => due = now,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(hz: f32, amp: f32, rate: u32) -> Vec<f32> {
        (0..SIZE).map(|i| (i as f32 * hz * std::f32::consts::TAU / rate as f32).sin() * amp).collect()
    }

    fn settle(an: &mut Analyzer, x: &[f32], rate: u32, f: &mut Frame, seconds: f32) {
        for _ in 0..(seconds * 60.0) as usize {
            an.step(x, rate, 1.0 / 60.0, 0.5, 0.5, f);
        }
    }

    #[test]
    fn a_tone_peaks_in_its_band() {
        for rate in [44_100, 48_000, 96_000] {
            for hz in [100.0, 440.0, 1000.0, 5000.0] {
                let mut an = Analyzer::new();
                let mut f = Frame::default();
                settle(&mut an, &tone(hz, 0.3, rate), rate, &mut f, 1.0);
                assert!((f.peak_hz - hz).abs() < hz * 0.02 + 3.0, "{hz} Hz at {rate}: {}", f.peak_hz);
                let best = (0..BANDS).max_by(|a, b| f.bands[*a].total_cmp(&f.bands[*b])).unwrap();
                assert!(best.abs_diff(band_of(hz)) <= 1, "{hz} Hz at {rate}: band {best}, wanted {}", band_of(hz));
                assert!(f.bands[best] > 0.6, "{}", f.bands[best]);
                // far from it, next to nothing
                let far = if hz < 800.0 { band_of(8000.0) } else { band_of(60.0) };
                assert!(f.bands[far] < 0.25, "{hz} Hz at {rate}: {}", f.bands[far]);
            }
        }
    }

    #[test]
    fn a_sine_has_its_true_size() {
        let mut an = Analyzer::new();
        // exactly on a bin
        let hz = 48_000.0 / SIZE as f32 * 100.0;
        an.transform(&tone(hz, 0.5, 48_000));
        assert!((an.mag[100] - 0.5).abs() < 0.01, "{}", an.mag[100]);
        assert!(an.mag[200] < 0.001);
    }

    #[test]
    fn silence_settles_to_nothing() {
        let mut an = Analyzer::new();
        let mut f = Frame::default();
        settle(&mut an, &tone(1000.0, 0.5, 48_000), 48_000, &mut f, 1.0);
        assert!(!f.still());
        let quiet = vec![0.0; SIZE];
        settle(&mut an, &quiet, 48_000, &mut f, 5.0);
        assert!(f.still() && f.bands.iter().all(|b| *b == 0.0) && f.wave.iter().all(|w| *w == 0.0) && f.peak_hz == 0.0, "{f:?}");
        // and nothing changes after that (but the counter)
        let a = f;
        settle(&mut an, &quiet, 48_000, &mut f, 1.0);
        assert_eq!(Frame { seq: 0, ..a }, Frame { seq: 0, ..f });
    }

    /// Samples that are no number, or far too large: a silence like any other, and the sound after them is seen as if
    /// they had never been there.
    #[test]
    fn samples_that_are_no_sound() {
        for bad in [f32::NAN, f32::INFINITY, f32::MAX, 1e12] {
            for at in [0, 1000, SIZE - 1] {
                let mut an = Analyzer::new();
                let mut f = Frame::default();
                let good = tone(1000.0, 0.3, 48_000);
                let mut x = good.clone();
                x[at] = bad;
                settle(&mut an, &x, 48_000, &mut f, 0.1);
                let all = |f: &Frame| f.bands.iter().chain(&f.wave).chain([&f.level, &f.bass, &f.beat, &f.peak_hz]).all(|v| v.is_finite());
                assert!(all(&f), "{bad} at {at}: {f:?}");
                settle(&mut an, &good, 48_000, &mut f, 1.0);
                assert!(all(&f) && f.level > 0.3 && (f.peak_hz - 1000.0).abs() < 23.0, "{bad} at {at}: {f:?}");
            }
        }
    }

    /// An output of a low rate has no sound above half of it: those bars stay down, whatever the sound.
    #[test]
    fn nothing_above_half_the_rate() {
        for rate in [8_000u32, 16_000, 24_000, 44_100, 48_000] {
            let mut an = Analyzer::new();
            let mut f = Frame::default();
            let mut n = 1u32;
            for _ in 0..60 {
                let x: Vec<f32> = (0..SIZE)
                    .map(|_| {
                        n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        (n >> 16) as f32 / 65_536.0 - 0.5
                    })
                    .collect();
                an.step(&x, rate, 1.0 / 60.0, 1.0, 0.5, &mut f);
                for b in 0..BANDS {
                    if edge(b) >= rate as f32 / 2.0 {
                        assert_eq!(f.bands[b], 0.0, "band {b} at {rate}");
                    }
                }
            }
            assert!(f.bands[..40].iter().all(|v| *v > 0.0), "{rate}: {:?}", f.bands);
        }
    }

    #[test]
    fn sensitivity_and_smoothing() {
        let x = tone(1000.0, 0.05, 48_000);
        let run = |s: f32| {
            let mut an = Analyzer::new();
            let mut f = Frame::default();
            for _ in 0..10 {
                an.step(&x, 48_000, 1.0 / 60.0, s, 0.0, &mut f);
            }
            f.bands[band_of(1000.0)]
        };
        assert!(run(0.9) > run(0.5) && run(0.5) > run(0.1));
        // smoother: slower to fall
        let fall = |sm: f32| {
            let mut an = Analyzer::new();
            let mut f = Frame::default();
            for _ in 0..90 {
                an.step(&x, 48_000, 1.0 / 60.0, 0.5, sm, &mut f);
            }
            for _ in 0..12 {
                an.step(&[0.0; SIZE], 48_000, 1.0 / 60.0, 0.5, sm, &mut f);
            }
            f.bands[band_of(1000.0)]
        };
        assert!(fall(1.0) > fall(0.0) + 0.1);
    }

    #[test]
    fn beats_of_a_kick() {
        // a 60 Hz thump every half second over a steady tone
        let rate = 48_000u32;
        let sound: Vec<f32> = (0..rate as usize * 4)
            .map(|i| {
                let t = i as f32 / rate as f32;
                let k = t % 0.5;
                let kick = if k < 0.12 { (k * 60.0 * std::f32::consts::TAU).sin() * (1.0 - k / 0.12) * 0.8 } else { 0.0 };
                kick + (t * 900.0 * std::f32::consts::TAU).sin() * 0.05
            })
            .collect();
        let mut an = Analyzer::new();
        let mut f = Frame::default();
        let mut beats = 0;
        let mut at = SIZE;
        while at < sound.len() {
            let before = f.beat;
            an.step(&sound[at - SIZE..at], rate, 1.0 / 60.0, 0.5, 0.5, &mut f);
            if f.beat > before + 0.5 {
                beats += 1;
            }
            at += rate as usize / 60;
        }
        assert!((6..=9).contains(&beats), "{beats} beats");
    }

    #[test]
    fn the_ring_gives_the_newest_samples() {
        let tap = Tap::new();
        assert!(tap.writer(48_000).is_none(), "asleep: nothing is written");
        tap.on.store(true, Ordering::Relaxed);
        let mut n = 0;
        for _ in 0..50 {
            let mut w = tap.writer(44_100).unwrap();
            for _ in 0..480 {
                w.push(n as f32);
                n += 1;
            }
        }
        let mut x = vec![0.0; SIZE];
        tap.latest(&mut x);
        assert_eq!(x[SIZE - 1], (n - 1) as f32);
        assert_eq!(x[0], (n - SIZE as i32) as f32);
        assert_eq!(tap.rate.load(Ordering::Relaxed), 44_100);
    }
}
