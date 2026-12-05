//! Where the voice is in a song, from its own sound: 100 times a second, how much of the sound sits in the middle of
//! the stereo image in the voice's frequencies (singers are mixed in the middle, most instruments are spread) and how
//! much that sound just changed (a syllable starting). Then, within each line, its words placed on those changes.
//! Not in the app: measured against YouTube's word times on real songs it was no better than the even spread (see
//! `eval`), so it only lives in the tests, for the next attempt.

use super::{Lyrics, Word, weight};
use realfft::RealFftPlanner;
use std::{fs::File, path::Path};
use symphonia::core::{
    audio::SampleBuffer, codecs::DecoderOptions, errors::Error as SymError, formats::FormatOptions, io::MediaSourceStream, meta::MetadataOptions, probe::Hint,
};

/// Measures a second.
pub const FPS: f64 = 100.0;
/// How much earlier than its line's time a line's first word may start (seconds).
const LEAD: f64 = 0.3;
const N: usize = 2048;

/// The voice of a song, `FPS` measures a second.
#[derive(Clone, Debug, Default)]
pub struct Voice {
    /// How much the middle of the sound changed (rises only), 0 to about 1.
    pub onset: Vec<f32>,
    /// How loud the middle of the sound is, 0 (silence) to 1 (its loudest), on a log scale.
    pub level: Vec<f32>,
}

/// Listens to a song file (blocking: a few seconds for a song).
pub fn listen(path: &Path) -> Result<Voice, String> {
    let file = File::open(path).map_err(|e| e.to_string())?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(e) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(e);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions { enable_gapless: true, ..Default::default() }, &MetadataOptions::default())
        .map_err(|e| format!("format: {e}"))?;
    let mut format = probed.format;
    let track = format.default_track().ok_or("no audio track")?.clone();
    let mut dec = symphonia::default::get_codecs().make(&track.codec_params, &DecoderOptions::default()).map_err(|e| format!("codec: {e}"))?;
    let rate = track.codec_params.sample_rate.unwrap_or(44_100) as f64;
    let mut ear = Ear::new(rate);
    let mut sbuf: Option<SampleBuffer<f32>> = None;
    loop {
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymError::IoError(_)) | Err(SymError::ResetRequired) => break,
            Err(e) => return Err(format!("read: {e}")),
        };
        if packet.track_id() != track.id {
            continue;
        }
        let decoded = match dec.decode(&packet) {
            Ok(d) => d,
            Err(SymError::DecodeError(_)) => continue,
            Err(e) => return Err(format!("decode: {e}")),
        };
        let spec = *decoded.spec();
        let frames = decoded.frames();
        if sbuf.as_ref().is_none_or(|b| b.capacity() < frames * spec.channels.count()) {
            sbuf = Some(SampleBuffer::new(decoded.capacity() as u64, spec));
        }
        let Some(sb) = sbuf.as_mut() else { continue };
        sb.copy_interleaved_ref(decoded);
        let ch = spec.channels.count().max(1);
        for f in sb.samples().chunks_exact(ch).take(frames) {
            ear.push(f[0], if ch > 1 { f[1] } else { f[0] });
        }
        // (at most 20 minutes)
        if ear.onset.len() > 20 * 60 * FPS as usize {
            break;
        }
    }
    Ok(ear.done())
}

/// Turns the sound into measures as it is decoded (nothing of the song is kept but the measures).
pub struct Ear {
    left: Vec<f32>,
    right: Vec<f32>,
    hop: f64,
    next: f64,
    count: f64,
    window: Vec<f32>,
    bins: (usize, usize),
    planner: RealFftPlanner<f32>,
    prev: Vec<f32>,
    onset: Vec<f32>,
    energy: Vec<f32>,
}

impl Ear {
    pub fn new(rate: f64) -> Ear {
        let window = (0..N).map(|i| (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / N as f64).cos()) as f32).collect();
        // the voice's frequencies: above the bass, below the cymbals
        let bin = |hz: f64| ((hz * N as f64 / rate) as usize).min(N / 2);
        let bins = (bin(180.0), bin(4000.0));
        Ear {
            left: Vec::with_capacity(N * 2),
            right: Vec::with_capacity(N * 2),
            hop: rate / FPS,
            next: N as f64,
            count: 0.0,
            window,
            bins,
            planner: RealFftPlanner::new(),
            prev: vec![0.0; bins.1 - bins.0],
            onset: Vec::new(),
            energy: Vec::new(),
        }
    }

    pub fn push(&mut self, l: f32, r: f32) {
        self.left.push(l);
        self.right.push(r);
        self.count += 1.0;
        if self.count >= self.next && self.left.len() >= N {
            self.measure();
            self.next += self.hop;
            // keep only what the next windows need
            if self.left.len() >= N * 2 {
                let cut = self.left.len() - N;
                self.left.drain(..cut);
                self.right.drain(..cut);
            }
        }
    }

    fn measure(&mut self) {
        let at = self.left.len() - N;
        let fft = self.planner.plan_fft_forward(N);
        let mut a: Vec<f32> = self.left[at..].iter().zip(&self.window).map(|(x, w)| x * w).collect();
        let mut b: Vec<f32> = self.right[at..].iter().zip(&self.window).map(|(x, w)| x * w).collect();
        let mut sa = fft.make_output_vec();
        let mut sb = fft.make_output_vec();
        if fft.process(&mut a, &mut sa).is_err() || fft.process(&mut b, &mut sb).is_err() {
            return;
        }
        let (mut flux, mut energy) = (0f32, 0f32);
        for (k, p) in (self.bins.0..self.bins.1).zip(self.prev.iter_mut()) {
            let mid = (sa[k] + sb[k]) * 0.5;
            let side = (sa[k] - sb[k]) * 0.5;
            let (m2, s2) = (mid.norm_sqr(), side.norm_sqr());
            // how much of this frequency is in the middle (1: only there, 0: spread or opposed)
            let middle = ((m2 - s2) / (m2 + s2 + 1e-12)).max(0.0);
            let c = m2.sqrt() * middle;
            energy += c * c;
            let v = (1.0 + 20.0 * c).ln();
            flux += (v - *p).max(0.0);
            *p = v;
        }
        self.onset.push(flux);
        self.energy.push(energy);
    }

    pub fn done(self) -> Voice {
        let mut onset = self.onset;
        // each measure against the song's own scale: its loud parts near 1
        let top = |v: &[f32]| {
            let mut s: Vec<f32> = v.iter().copied().filter(|x| *x > 0.0).collect();
            s.sort_by(f32::total_cmp);
            s.get(s.len() * 98 / 100).copied().unwrap_or(1.0).max(1e-9)
        };
        let t = top(&onset);
        for x in onset.iter_mut() {
            *x = (*x / t).min(1.5);
        }
        let db: Vec<f32> = self.energy.iter().map(|e| 10.0 * (e + 1e-12).log10()).collect();
        let loud = {
            let mut s = db.clone();
            s.sort_by(f32::total_cmp);
            s.get(s.len() * 98 / 100).copied().unwrap_or(0.0)
        };
        // 40 dB under its loudest: nothing
        let level = db.iter().map(|d| ((d - loud + 40.0) / 40.0).clamp(0.0, 1.0)).collect();
        Voice { onset, level }
    }
}

/// Word times of every line from the voice. `None` for a line where the voice says nothing clear.
pub fn place(l: &Lyrics, v: &Voice) -> Vec<Vec<Word>> {
    (0..l.lines.len()).map(|i| place_line(l, i, v).unwrap_or_default()).collect()
}

/// One line: its words on the syllable starts heard in its time.
fn place_line(l: &Lyrics, i: usize, v: &Voice) -> Option<Vec<Word>> {
    let (start, text) = l.lines.get(i)?;
    let parts: Vec<&str> = text.split_whitespace().collect();
    if parts.is_empty() || !l.synced {
        return None;
    }
    let next = l.lines[i + 1..].iter().map(|x| x.0).find(|t| t > start).unwrap_or(start + 8.0);
    let weights: Vec<f64> = parts.iter().map(|p| weight(p)).collect();
    let starts = assign(*start, next, &weights, v)?;
    let n = parts.len();
    Some((0..n).map(|k| Word { start: starts[k], end: starts[k + 1], text: parts[k].to_string() }).collect())
}

/// The starts of `weights.len()` words (and the end of the last) between `start` and `next` (seconds), on the voice's
/// syllable starts: a dynamic programme that trades how strong a start is against how far each word's length is
/// from its share of the line (longer words longer).
pub fn assign(start: f64, next: f64, weights: &[f64], v: &Voice) -> Option<Vec<f64>> {
    let n = weights.len();
    // the lyrics' line times are a little early or late: the first word may start a little before
    let f0 = ((start - LEAD).max(0.0) * FPS).round() as i64;
    let lead = start - f0 as f64 / FPS;
    let f1 = ((next * FPS).round() as i64).min(v.onset.len() as i64 - 1);
    if n == 0 || f1 - f0 < 10 || f0 < 0 {
        return None;
    }
    // frames of the line, at 20 ms (cheaper, and finer is not heard)
    const STEP: i64 = 2;
    let frames = ((f1 - f0) / STEP + 1) as usize;
    let on: Vec<f64> = (0..frames)
        .map(|j| {
            let f = (f0 + j as i64 * STEP) as usize;
            (f.saturating_sub(1)..=(f + 1).min(v.onset.len() - 1)).map(|g| v.onset[g] as f64).fold(0.0, f64::max)
        })
        .collect();
    let lvl: Vec<f64> = (0..frames).map(|j| v.level[((f0 + j as i64 * STEP) as usize).min(v.level.len() - 1)] as f64).collect();
    let dt = STEP as f64 / FPS;
    let total: f64 = weights.iter().sum();
    let mut best: Option<(f64, Vec<f64>)> = None;
    // the pace is not known: a few are tried, the usual ones cost less
    for pace in [0.045, 0.055, 0.07, 0.085, 0.1, 0.12, 0.145, 0.175] {
        let sung = total * pace;
        if sung > (next - start) + 0.2 {
            continue;
        }
        let prior = 0.6 * ((pace / 0.1f64).ln()).powi(2);
        if let Some((cost, cuts)) = programme(&on, &lvl, weights, pace, dt, lead) {
            let cost = cost + prior;
            if best.as_ref().is_none_or(|b| cost < b.0) {
                best = Some((cost, cuts.iter().map(|c| start - lead + *c as f64 * dt).collect()));
            }
        }
    }
    best.map(|b| b.1)
}

/// The best cuts (frame of each word's start, then the end of the last) for one pace.
fn programme(on: &[f64], lvl: &[f64], weights: &[f64], pace: f64, dt: f64, lead: f64) -> Option<(f64, Vec<usize>)> {
    let n = weights.len();
    let frames = on.len();
    let inf = f64::INFINITY;
    // cost[k][f]: the first k words placed, word k starting at frame f
    let mut cost = vec![inf; (n + 1) * frames];
    let mut from = vec![usize::MAX; (n + 1) * frames];
    // the first word starts near the line's time (the lyrics' own timing, a little early or late)
    for f in 0..frames.min(((lead + 0.6) / dt) as usize) {
        cost[f] = 0.8 * (f as f64 * dt - lead).abs() - 1.0 * on[f];
    }
    for k in 0..n {
        let want = weights[k] * pace;
        let lo = ((want * 0.35) / dt).max(1.0) as usize;
        let hi = ((want * 2.8) / dt).ceil() as usize + 1;
        for f in 0..frames {
            let c = cost[k * frames + f];
            if !c.is_finite() {
                continue;
            }
            for g in (f + lo)..=(f + hi).min(frames - 1) {
                let d = (g - f) as f64 * dt;
                let mut step = 1.2 * (d / want).ln().powi(2);
                if k + 1 < n {
                    // the next word starts on a syllable start, where the voice is
                    step -= on[g] * (0.4 + 0.6 * lvl[g]);
                } else {
                    // the last word ends where the voice falls
                    step += 0.6 * lvl[g.min(frames - 1)];
                }
                let t = c + step;
                if t < cost[(k + 1) * frames + g] {
                    cost[(k + 1) * frames + g] = t;
                    from[(k + 1) * frames + g] = f;
                }
            }
        }
    }
    let (g, c) = (0..frames).map(|g| (g, cost[n * frames + g])).min_by(|a, b| a.1.total_cmp(&b.1))?;
    if !c.is_finite() {
        return None;
    }
    let mut cuts = vec![g];
    let mut f = g;
    for k in (1..=n).rev() {
        f = from[k * frames + f];
        if f == usize::MAX {
            return None;
        }
        cuts.push(f);
    }
    cuts.reverse();
    Some((c, cuts))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A voice with syllables starting at `starts` (seconds), each loud until `end`.
    fn voice(len: f64, starts: &[f64], end: f64) -> Voice {
        let n = (len * FPS) as usize;
        let mut v = Voice { onset: vec![0.02; n], level: vec![0.1; n] };
        for (k, s) in starts.iter().enumerate() {
            let f = (s * FPS) as usize;
            v.onset[f] = 1.0;
            let stop = starts.get(k + 1).copied().unwrap_or(end);
            for x in v.level[f..(stop * FPS) as usize].iter_mut() {
                *x = 0.9;
            }
        }
        v
    }

    #[test]
    fn words_land_on_syllable_starts() {
        // four words, then silence until the next line
        let starts = [10.05, 10.6, 11.3, 12.0];
        let v = voice(30.0, &starts, 12.6);
        let w = [6.0, 7.0, 6.0, 5.0];
        let got = assign(10.0, 16.0, &w, &v).expect("placed");
        for (g, s) in got.iter().zip(starts) {
            assert!((g - s).abs() < 0.05, "{got:?}");
        }
        // the end: where the voice stops, not at the next line
        assert!((got[4] - 12.6).abs() < 0.3, "{got:?}");
    }

    #[test]
    fn a_quiet_line_keeps_the_proportions() {
        // nothing heard: the words still come in order, longer words longer
        let v = Voice { onset: vec![0.0; 3000], level: vec![0.0; 3000] };
        let got = assign(5.0, 9.0, &[3.0, 9.0, 3.0], &v).expect("placed");
        assert!(got.windows(2).all(|p| p[1] > p[0]), "{got:?}");
        assert!(got[2] - got[1] > got[1] - got[0], "{got:?}");
        assert!(assign(5.0, 4.0, &[3.0], &v).is_none());
    }

    #[test]
    fn the_ear_hears_the_middle() {
        let rate = 16_000.0;
        let mut ear = Ear::new(rate);
        // 1 s of a tone spread wide (opposed in the two sides), then 1 s of a tone in the middle
        for i in 0..(2.0 * rate) as usize {
            let t = i as f64 / rate;
            let x = (t * 440.0 * std::f64::consts::TAU).sin() as f32 * 0.3;
            if t < 1.0 { ear.push(x, -x) } else { ear.push(x, x) }
        }
        let v = ear.done();
        let at = |s: f64| v.level[((s * FPS) as usize).min(v.level.len() - 1)];
        assert!(at(0.5) < 0.1 && at(1.6) > 0.9, "{} {}", at(0.5), at(1.6));
        // the onset where the middle tone starts
        let peak = v.onset.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1)).map(|p| p.0 as f64 / FPS).unwrap();
        assert!((peak - 0.9).abs() < 0.15, "{peak}");
    }
}
