//! The tempo and the key of a song, estimated from its sound (given piece by piece while the song's shape is made,
//! `wave::Maker`). The tempo: where the sound rises, compared with itself later. The key: how much of each of the twelve
//! notes there is, compared with what major and minor songs hold (Krumhansl and Kessler's figures). An estimate, said as
//! such: when the sound gives no clear answer, there is none.

use realfft::{RealFftPlanner, RealToComplex, num_complex::Complex};
use std::sync::Arc;

/// The rises are listened to in pieces of this many samples, one every `HOP`.
const WINDOW: usize = 2048;
const HOP: usize = 512;
/// The notes want longer pieces (a low note next to another).
const LONG: usize = 8192;
/// Bands of the rises, from low to high.
const BANDS: usize = 24;
/// Nothing more is learned after this long (seconds).
const MOST: u64 = 600;
/// The tempos looked for (beats a minute).
const TEMPO: (f64, f64) = (60.0, 200.0);

/// How major and minor songs use the twelve notes, from the key's own (Krumhansl and Kessler, 1982).
const MAJOR: [f64; 12] = [6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88];
const MINOR: [f64; 12] = [6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17];
/// Below this likeness the key is not said, nor when the second best is this close.
const LIKE: f64 = 0.55;
const APART: f64 = 0.02;

pub struct Finder {
    rate: f64,
    left: u64,
    buf: Vec<f32>,
    /// Samples taken since the last long piece.
    since: usize,
    short: Arc<dyn RealToComplex<f32>>,
    long: Arc<dyn RealToComplex<f32>>,
    hann: [Vec<f32>; 2],
    /// Which band each line of the short pieces is in, and which note each line of the long ones is.
    band: Vec<u8>,
    note: Vec<u8>,
    before: [f32; BANDS],
    rises: Vec<f32>,
    notes: [f64; 12],
    work: [Vec<f32>; 2],
    out: [Vec<Complex<f32>>; 2],
}

fn hann(n: usize) -> Vec<f32> {
    (0..n).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos()).collect()
}

impl Finder {
    pub fn new(rate: u32) -> Finder {
        let mut p = RealFftPlanner::<f32>::new();
        let rate = rate as f64;
        let band = |i: usize| {
            let hz = i as f64 * rate / WINDOW as f64;
            if !(30.0..=11_000.0).contains(&hz) {
                return u8::MAX;
            }
            (((hz / 30.0).ln() / (11_000.0f64 / 30.0).ln() * BANDS as f64) as u8).min(BANDS as u8 - 1)
        };
        // (65 Hz to 2 kHz: lower, two notes are the same line; higher, mostly the harmonics of others)
        let note = |i: usize| {
            let hz = i as f64 * rate / LONG as f64;
            if !(65.0..=2_000.0).contains(&hz) {
                return u8::MAX;
            }
            ((12.0 * (hz / 440.0).log2()).round() as i64 + 9).rem_euclid(12) as u8
        };
        let (short, long) = (p.plan_fft_forward(WINDOW), p.plan_fft_forward(LONG));
        Finder {
            rate,
            left: MOST * rate as u64,
            buf: Vec::with_capacity(LONG * 2),
            since: 0,
            band: (0..=WINDOW / 2).map(band).collect(),
            note: (0..=LONG / 2).map(note).collect(),
            hann: [hann(WINDOW), hann(LONG)],
            before: [0.0; BANDS],
            rises: Vec::new(),
            notes: [0.0; 12],
            work: [short.make_input_vec(), long.make_input_vec()],
            out: [short.make_output_vec(), long.make_output_vec()],
            short,
            long,
        }
    }

    /// One moment of the song (both channels together).
    #[inline]
    pub fn sample(&mut self, x: f32) {
        if self.left == 0 {
            return;
        }
        self.left -= 1;
        self.buf.push(if x.is_finite() { x } else { 0.0 });
        self.since += 1;
        if self.since.is_multiple_of(HOP) {
            self.rise();
        }
        if self.since == LONG / 2 {
            self.since = 0;
            self.chord();
            let keep = self.buf.len().saturating_sub(LONG);
            self.buf.drain(..keep);
        }
    }

    fn rise(&mut self) {
        let Some(from) = self.buf.len().checked_sub(WINDOW) else { return };
        for ((w, x), h) in self.work[0].iter_mut().zip(&self.buf[from..]).zip(&self.hann[0]) {
            *w = x * h;
        }
        if self.short.process(&mut self.work[0], &mut self.out[0]).is_err() {
            return;
        }
        let mut now = [0.0f32; BANDS];
        for (c, b) in self.out[0].iter().zip(&self.band) {
            if let Some(n) = now.get_mut(*b as usize) {
                *n += c.norm_sqr();
            }
        }
        let mut up = 0.0;
        for (n, b) in now.iter_mut().zip(&mut self.before) {
            *n = (1.0 + *n).ln();
            up += (*n - *b).max(0.0);
            *b = *n;
        }
        self.rises.push(up);
    }

    fn chord(&mut self) {
        let Some(from) = self.buf.len().checked_sub(LONG) else { return };
        for ((w, x), h) in self.work[1].iter_mut().zip(&self.buf[from..]).zip(&self.hann[1]) {
            *w = x * h;
        }
        if self.long.process(&mut self.work[1], &mut self.out[1]).is_err() {
            return;
        }
        let mut now = [0.0f64; 12];
        // (only the lines higher than their neighbours: the notes, not the noise between them)
        for i in 1..self.note.len() - 1 {
            let (a, b, c) = (self.out[1][i - 1].norm(), self.out[1][i].norm(), self.out[1][i + 1].norm());
            if b > a
                && b >= c
                && let Some(n) = now.get_mut(self.note[i] as usize)
            {
                *n += b as f64;
            }
        }
        let sum: f64 = now.iter().sum();
        if sum > 1.0 {
            for (all, n) in self.notes.iter_mut().zip(now) {
                *all += n / sum;
            }
        }
    }

    /// Beats a minute (0: no clear beat), and the key (0 to 11: C to B major; 12 to 23: C to B minor; None: not clear).
    pub fn end(&self) -> (f32, Option<u8>) {
        (tempo(&self.rises, self.rate / HOP as f64), key(&self.notes))
    }
}

/// The tempo of rises measured `hz` times a second.
fn tempo(rises: &[f32], hz: f64) -> f32 {
    // (under 10 seconds nothing is sure)
    if (rises.len() as f64) < hz * 10.0 {
        return 0.0;
    }
    // what stands out of the half second around it
    let half = (hz * 0.25) as usize;
    let mut sums = vec![0.0f64];
    for r in rises {
        sums.push(sums[sums.len() - 1] + *r as f64);
    }
    let env: Vec<f64> = rises
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let (a, b) = (i.saturating_sub(half), (i + half + 1).min(rises.len()));
            (*r as f64 - (sums[b] - sums[a]) / (b - a) as f64).max(0.0)
        })
        .collect();
    let zero: f64 = env.iter().map(|x| x * x).sum::<f64>() / env.len() as f64;
    if zero < 1e-6 {
        return 0.0;
    }
    let most = (hz * 60.0 / TEMPO.0 * 4.0) as usize + 2;
    let same: Vec<f64> =
        (0..most.min(env.len() / 2)).map(|lag| env.iter().zip(&env[lag..]).map(|(a, b)| a * b).sum::<f64>() / (env.len() - lag) as f64 / zero).collect();
    let at = |lag: f64| {
        let i = lag as usize;
        let f = lag - i as f64;
        match (same.get(i), same.get(i + 1)) {
            (Some(a), Some(b)) => a + (b - a) * f,
            _ => 0.0,
        }
    };
    // one beat later, two, four: a true beat comes again at each; and people hear a beat around 120 a minute sooner than
    // its half or its double
    let score = |bpm: f64| {
        let lag = hz * 60.0 / bpm;
        let near = (-0.5 * ((bpm / 120.0).log2() / 0.9).powi(2)).exp();
        (at(lag) + at(2.0 * lag) + 0.8 * at(3.0 * lag) + at(4.0 * lag)) / 3.8 * near
    };
    let mut best = (0.0, 0.0);
    let mut bpm = TEMPO.0;
    while bpm <= TEMPO.1 {
        let s = score(bpm);
        if s > best.0 {
            best = (s, bpm);
        }
        bpm += 0.25;
    }
    if best.0 < 0.08 { 0.0 } else { best.1 as f32 }
}

fn key(notes: &[f64; 12]) -> Option<u8> {
    let mean = |v: &[f64; 12]| v.iter().sum::<f64>() / 12.0;
    let m = mean(notes);
    let like = |shape: &[f64; 12], root: usize| {
        let s = mean(shape);
        let (mut ab, mut aa, mut bb) = (0.0, 0.0, 0.0);
        for (i, n) in notes.iter().enumerate() {
            let (a, b) = (n - m, shape[(i + 12 - root) % 12] - s);
            (ab, aa, bb) = (ab + a * b, aa + a * a, bb + b * b);
        }
        if aa <= 0.0 { 0.0 } else { ab / (aa * bb).sqrt() }
    };
    let mut all: Vec<(f64, u8)> = (0..24u8).map(|k| (like(if k < 12 { &MAJOR } else { &MINOR }, k as usize % 12), k)).collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    (all[0].0 >= LIKE && all[0].0 - all[1].0 >= APART).then_some(all[0].1)
}

/// The key as musicians write it: "C", "F♯", "A♭"; minor with an m.
pub fn key_name(k: u8) -> String {
    const NAMES: [&str; 12] = ["C", "D♭", "D", "E♭", "E", "F", "F♯", "G", "A♭", "A", "B♭", "B"];
    const MINORS: [&str; 12] = ["C", "C♯", "D", "E♭", "E", "F", "F♯", "G", "G♯", "A", "B♭", "B"];
    let n = k as usize % 12;
    if k < 12 { NAMES[n].into() } else { format!("{}m", MINORS[n]) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A drum on each beat and chords of a key: a kick, a hat between two, the chord held.
    fn played(rate: u32, bpm: f64, secs: f64, chords: &[[f64; 3]]) -> (f32, Option<u8>) {
        let mut f = Finder::new(rate);
        let beat = 60.0 / bpm;
        let mut noise = 1u32;
        for i in 0..(secs * rate as f64) as usize {
            let t = i as f64 / rate as f64;
            let k = t % beat;
            let kick = (std::f64::consts::TAU * (50.0 + 60.0 * (-k * 30.0).exp()) * k).sin() * (-k * 14.0).exp() * 0.6;
            noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let hat = ((noise >> 16) as f64 / 32_768.0 - 1.0) * (-((t + beat / 2.0) % beat) * 50.0).exp() * 0.1;
            let c = &chords[(t / (beat * 4.0)) as usize % chords.len()];
            let chord: f64 = c.iter().map(|m| (std::f64::consts::TAU * 440.0 * 2f64.powf((m - 69.0) / 12.0) * t).sin() * 0.12).sum();
            f.sample((kick + hat + chord) as f32);
        }
        f.end()
    }

    #[test]
    fn a_steady_beat_and_its_key_are_found() {
        // C, F, G, C: C major; A minor, D minor, E minor: A minor
        let major = [[60.0, 64.0, 67.0], [65.0, 69.0, 72.0], [67.0, 71.0, 74.0], [60.0, 64.0, 67.0]];
        let minor = [[57.0, 60.0, 64.0], [62.0, 65.0, 69.0], [64.0, 68.0, 71.0], [57.0, 60.0, 64.0]];
        for (rate, bpm) in [(44_100, 90.0), (48_000, 124.0), (44_100, 150.0)] {
            let (t, k) = played(rate, bpm, 40.0, &major);
            assert!((t as f64 - bpm).abs() < 1.0, "{bpm}: {t}");
            assert_eq!(k.map(key_name).as_deref(), Some("C"), "{bpm}");
        }
        assert_eq!(played(48_000, 110.0, 40.0, &minor).1.map(key_name).as_deref(), Some("Am"));
    }

    #[test]
    fn nothing_is_said_of_a_silence_or_a_few_seconds() {
        let mut f = Finder::new(48_000);
        (0..48_000 * 20).for_each(|_| f.sample(0.0));
        assert_eq!(f.end(), (0.0, None));
        assert_eq!(Finder::new(44_100).end(), (0.0, None));
        assert_eq!(played(48_000, 120.0, 5.0, &[[60.0, 64.0, 67.0]]).0, 0.0);
    }
}
