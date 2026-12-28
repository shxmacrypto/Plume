//! The equalizer: ten peaking bands an octave apart (31 Hz … 16 kHz) and a preamp. The bands overlap, so the gains
//! really applied are fitted until the curve passes through every slider (what is shown is what is heard). Changes
//! glide (no click while a slider moves), flat bands cost nothing, and an automatic headroom lowers the preamp by as
//! much as the curve rises: the equalizer itself never pushes the sound over full scale. The limiter after the volume
//! catches the rest (ReplayGain, loud masters).

/// Center of each band (Hz).
pub const FREQS: [f32; 10] = [31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0];
/// One octave wide.
const Q: f64 = std::f64::consts::SQRT_2;
/// The sliders go from -12 to +12 dB.
pub const RANGE: f32 = 12.0;

/// What the settings ask of the equalizer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub on: bool,
    /// The sliders (dB).
    pub gains: [f32; 10],
    pub preamp: f32,
    /// Lowers the preamp by as much as the curve goes over 0 dB.
    pub auto: bool,
}

impl Default for Params {
    fn default() -> Self {
        Params { on: false, gains: [0.0; 10], preamp: 0.0, auto: true }
    }
}

#[derive(Clone, Copy, Debug, Default)]
struct Coefs {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
}

/// A peaking band (Robert Bristow-Johnson's formulas), normalised.
fn peak(f: f32, db: f32, rate: f32) -> Coefs {
    let a = 10f64.powf(db as f64 / 40.0);
    let w = 2.0 * std::f64::consts::PI * (f as f64 / rate as f64).min(0.49);
    let alpha = w.sin() / (2.0 * Q);
    let a0 = 1.0 + alpha / a;
    Coefs { b0: (1.0 + alpha * a) / a0, b1: -2.0 * w.cos() / a0, b2: (1.0 - alpha * a) / a0, a1: -2.0 * w.cos() / a0, a2: (1.0 - alpha / a) / a0 }
}

/// How much a band raises or lowers `f` (dB).
fn band_db(c: &Coefs, f: f64, rate: f64) -> f64 {
    let w = 2.0 * std::f64::consts::PI * (f / rate).min(0.4999);
    let (c1, s1, c2, s2) = (w.cos(), w.sin(), (2.0 * w).cos(), (2.0 * w).sin());
    // H(e^jw) = (b0 + b1 e^-jw + b2 e^-2jw) / (1 + a1 e^-jw + a2 e^-2jw)
    let (nr, ni) = (c.b0 + c.b1 * c1 + c.b2 * c2, -(c.b1 * s1 + c.b2 * s2));
    let (dr, di) = (1.0 + c.a1 * c1 + c.a2 * c2, -(c.a1 * s1 + c.a2 * s2));
    10.0 * ((nr * nr + ni * ni) / (dr * dr + di * di).max(1e-30)).log10()
}

/// The curve at `f` (dB) for these band gains (already fitted).
pub fn response(gains: &[f32; 10], f: f32, rate: f32) -> f32 {
    gains.iter().zip(FREQS).filter(|(g, _)| g.abs() > 1e-4).map(|(g, bf)| band_db(&peak(bf, *g, rate), f as f64, rate as f64)).sum::<f64>() as f32
}

/// The band gains that make the curve pass through the sliders at each center (the neighbours add up otherwise).
pub fn fit(target: &[f32; 10], rate: f32) -> [f32; 10] {
    let mut g = *target;
    if target.iter().all(|t| *t == 0.0) {
        return g;
    }
    for _ in 0..24 {
        let mut worst = 0f32;
        let r: Vec<f32> = FREQS.iter().map(|f| response(&g, *f, rate)).collect();
        for k in 0..10 {
            let e = target[k] - r[k];
            worst = worst.max(e.abs());
            g[k] = (g[k] + e * 0.9).clamp(-RANGE * 1.75, RANGE * 1.75);
        }
        if worst < 0.02 {
            break;
        }
    }
    g
}

/// The highest point of the curve between 20 Hz and 20 kHz (dB).
pub fn top(gains: &[f32; 10], rate: f32) -> f32 {
    if gains.iter().all(|g| *g == 0.0) {
        return 0.0;
    }
    let hi = 20_000f32.min(rate * 0.48);
    (0..=160).map(|i| 20.0 * (hi / 20.0).powf(i as f32 / 160.0)).map(|f| response(gains, f, rate)).fold(f32::MIN, f32::max)
}

/// The preamp really applied (dB): the user's, lowered as much as preamp and curve together go over 0 dB.
pub fn applied_preamp(p: &Params, fitted: &[f32; 10], rate: f32) -> f32 {
    if !p.on {
        return 0.0;
    }
    if !p.auto {
        return p.preamp;
    }
    p.preamp - (p.preamp + top(fitted, rate)).max(0.0)
}

/// The equalizer on the output thread.
pub struct Eq {
    rate: f32,
    params: Params,
    /// Fitted band gains: where they go, where they are now.
    target: [f32; 10],
    cur: [f32; 10],
    coefs: [Coefs; 10],
    /// Filter state per band and channel (transposed direct form II).
    z: [[[f64; 2]; 2]; 10],
    gain: f64,
    gain_target: f64,
    gain_step: f64,
}

impl Eq {
    pub fn new(rate: u32) -> Eq {
        Eq {
            rate: rate as f32,
            params: Params::default(),
            target: [0.0; 10],
            cur: [0.0; 10],
            coefs: [Coefs::default(); 10],
            z: [[[0.0; 2]; 2]; 10],
            gain: 1.0,
            gain_target: 1.0,
            gain_step: 1.0 - (-1.0 / (0.015 * rate as f64)).exp(),
        }
    }

    pub fn set(&mut self, p: Params) {
        self.params = p;
        self.target = if p.on { fit(&p.gains, self.rate) } else { [0.0; 10] };
        self.gain_target = 10f64.powf(applied_preamp(&p, &self.target, self.rate) as f64 / 20.0);
    }

    /// The sound card changed its rate: everything again for it.
    pub fn set_rate(&mut self, rate: u32) {
        if rate as f32 == self.rate {
            return;
        }
        *self = Eq { params: self.params, ..Eq::new(rate) };
        let p = self.params;
        self.set(p);
        self.cur = self.target;
        self.gain = self.gain_target;
        for (k, f) in FREQS.iter().enumerate() {
            self.coefs[k] = peak(*f, self.cur[k], self.rate);
        }
    }

    /// Something to do (off and settled: the sound passes untouched).
    pub fn active(&self) -> bool {
        self.gain != 1.0 || self.gain_target != 1.0 || self.cur.iter().chain(self.target.iter()).any(|g| *g != 0.0)
    }

    /// Before each block of `n` frames: the bands glide toward their new gains (about 30 ms).
    pub fn block(&mut self, n: usize) {
        let k = (n as f32 / (0.03 * self.rate)).min(1.0);
        #[allow(clippy::needless_range_loop)] // four arrays by band
        for b in 0..10 {
            let (c, t) = (self.cur[b], self.target[b]);
            if c == t {
                continue;
            }
            let next = if (t - c).abs() < 0.02 { t } else { c + (t - c) * k };
            if c == 0.0 {
                // a band waking up starts from silence of its own
                self.z[b] = [[0.0; 2]; 2];
            }
            self.cur[b] = next;
            self.coefs[b] = peak(FREQS[b], next, self.rate);
        }
    }

    /// One stereo frame.
    #[inline]
    pub fn frame(&mut self, l: f32, r: f32) -> (f32, f32) {
        if self.gain != self.gain_target {
            self.gain += (self.gain_target - self.gain) * self.gain_step;
            if (self.gain - self.gain_target).abs() < 1e-4 {
                self.gain = self.gain_target;
            }
        }
        let mut x = [l as f64 * self.gain, r as f64 * self.gain];
        for b in 0..10 {
            if self.cur[b] == 0.0 {
                continue;
            }
            let c = self.coefs[b];
            for (ch, v) in x.iter_mut().enumerate() {
                let z = &mut self.z[b][ch];
                let y = c.b0 * *v + z[0];
                z[0] = c.b1 * *v - c.a1 * y + z[1];
                z[1] = c.b2 * *v - c.a2 * y;
                *v = y;
            }
        }
        // (a sample that is no number goes by without staying in the filters)
        if !x[0].is_finite() || !x[1].is_finite() {
            self.z = [[[0.0; 2]; 2]; 10];
            return (0.0, 0.0);
        }
        (x[0] as f32, x[1] as f32)
    }
}

/// A peak limiter after the volume: never above `CEILING`, the gain coming back softly (about 80 ms).
pub struct Limiter {
    g: f32,
    release: f32,
}

pub const CEILING: f32 = 0.98;

impl Limiter {
    pub fn new(rate: u32) -> Limiter {
        Limiter { g: 1.0, release: 1.0 - (-1.0 / (0.08 * rate as f32)).exp() }
    }

    #[inline]
    pub fn frame(&mut self, l: f32, r: f32) -> (f32, f32) {
        if !l.is_finite() || !r.is_finite() {
            return (0.0, 0.0);
        }
        let peak = l.abs().max(r.abs());
        if peak * self.g > CEILING {
            self.g = CEILING / peak;
        }
        let out = (l * self.g, r * self.g);
        if self.g < 1.0 {
            self.g = (self.g + (1.0 - self.g) * self.release).min(1.0);
        }
        out
    }
}

/// Presets: id (English name, translated when shown) and the 10 sliders. The headroom is automatic: no preamp needed.
pub const PRESETS: [(&str, [f32; 10]); 13] = [
    ("Flat", [0.0; 10]),
    ("Bass boost", [6.0, 5.5, 4.5, 2.5, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Bass reducer", [-6.0, -5.0, -3.5, -2.0, -0.5, 0.0, 0.0, 0.0, 0.0, 0.0]),
    ("Treble boost", [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.5, 4.0, 5.0, 5.5]),
    ("Vocal", [-2.0, -1.5, -1.0, 1.0, 3.0, 3.5, 3.0, 1.5, 0.0, -1.0]),
    ("Loudness", [5.0, 4.0, 1.5, 0.0, -1.0, -1.0, 0.0, 1.5, 3.5, 4.0]),
    ("Electronic", [5.0, 4.0, 1.5, 0.0, -1.5, 1.0, 0.5, 1.5, 4.0, 5.0]),
    ("Rock", [4.5, 3.5, 2.0, 0.5, -1.0, -0.5, 1.0, 2.5, 3.5, 4.0]),
    ("Hip-hop", [5.5, 4.5, 1.5, 2.5, -1.0, -1.0, 1.0, -0.5, 2.0, 3.0]),
    ("Acoustic", [3.5, 3.0, 2.5, 1.0, 1.5, 1.5, 3.0, 3.5, 3.0, 2.0]),
    ("Classical", [3.0, 2.5, 1.5, 0.5, 0.0, 0.0, 0.0, 1.0, 2.0, 2.5]),
    ("Small speakers", [-4.0, -1.0, 3.0, 2.5, 1.0, 0.0, 1.0, 2.0, 1.5, 0.0]),
    ("Late night", [-3.0, -2.0, -0.5, 0.5, 1.5, 2.0, 1.5, 0.0, -1.5, -3.0]),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(f: f32, rate: f32, n: usize, amp: f32) -> Vec<f32> {
        (0..n).map(|i| (2.0 * std::f32::consts::PI * f * i as f32 / rate).sin() * amp).collect()
    }

    /// Runs a mono signal through the equalizer (both channels), the glide done first.
    fn run(eq: &mut Eq, x: &[f32]) -> Vec<f32> {
        for _ in 0..100 {
            eq.block(480);
        }
        x.iter().map(|s| eq.frame(*s, *s).0).collect()
    }

    #[test]
    fn flat_is_identity() {
        for on in [false, true] {
            let mut eq = Eq::new(48_000);
            eq.set(Params { on, gains: [0.0; 10], preamp: 0.0, auto: true });
            assert!(!eq.active());
            let x = sine(440.0, 48_000.0, 4800, 0.7);
            for (a, b) in x.iter().zip(run(&mut eq, &x)) {
                assert_eq!(*a, b);
            }
        }
        // after a boost then flat again: back to untouched, bit for bit
        let mut eq = Eq::new(48_000);
        eq.set(Params { on: true, gains: [6.0; 10], preamp: 0.0, auto: true });
        run(&mut eq, &[0.1; 100]);
        eq.set(Params { on: false, ..Params::default() });
        // (it glides back for a few milliseconds)
        run(&mut eq, &[0.1; 9600]);
        assert!(!eq.active());
        let x = sine(1000.0, 48_000.0, 4800, 0.5);
        assert_eq!(run(&mut eq, &x), x);
    }

    /// A sample that is no number does not stay in the filters.
    #[test]
    fn a_bad_sample_goes_by() {
        let p = Params { on: true, gains: [6.0; 10], preamp: 0.0, auto: true };
        let x = sine(440.0, 48_000.0, 48_000, 0.5);
        let (mut alone, mut after) = (Eq::new(48_000), Eq::new(48_000));
        alone.set(p);
        after.set(p);
        for bad in [f32::NAN, f32::INFINITY] {
            assert_eq!(run(&mut after, &[0.2, bad])[1], 0.0);
        }
        // (the glide of the start is over in both, the filters settle in a moment)
        let (a, b) = (run(&mut alone, &x), run(&mut after, &x));
        assert!(b.iter().all(|v| v.is_finite()));
        assert!(a[24_000..].iter().zip(&b[24_000..]).all(|(a, b)| (a - b).abs() < 1e-3));
    }

    #[test]
    fn curve_goes_through_the_sliders() {
        let cases = [
            [6.0, 5.0, 4.0, 2.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0],
            [12.0, -12.0, 12.0, -12.0, 12.0, -12.0, 12.0, -12.0, 12.0, -12.0],
            [12.0; 10],
            [-3.0, 0.0, 4.5, 0.0, -6.0, 2.0, 0.0, 9.0, 0.0, -2.5],
        ];
        for rate in [44_100.0, 48_000.0, 96_000.0] {
            for t in &cases {
                let g = fit(t, rate);
                for k in 0..10 {
                    let got = response(&g, FREQS[k], rate);
                    assert!((got - t[k]).abs() < 0.35, "rate {rate} band {k}: {got} for {}", t[k]);
                }
            }
        }
    }

    #[test]
    fn the_filter_does_what_the_curve_says() {
        let rate = 48_000.0;
        let gains = [0.0, 0.0, 0.0, 0.0, 0.0, 6.0, 0.0, 0.0, 0.0, 0.0];
        let mut eq = Eq::new(48_000);
        eq.set(Params { on: true, gains, preamp: 0.0, auto: false });
        let x = sine(1000.0, rate, 48_000, 0.1);
        let y = run(&mut eq, &x);
        let rms = |v: &[f32]| (v.iter().map(|s| s * s).sum::<f32>() / v.len() as f32).sqrt();
        let db = 20.0 * (rms(&y[24_000..]) / rms(&x[24_000..])).log10();
        assert!((db - 6.0).abs() < 0.3, "{db}");
    }

    #[test]
    fn never_clips() {
        // the loudest boost on a full-scale tone at its frequency: the automatic headroom keeps it under full scale
        let rate = 48_000;
        let mut eq = Eq::new(rate);
        let mut gains = [0.0; 10];
        gains[2] = 12.0;
        eq.set(Params { on: true, gains, preamp: 0.0, auto: true });
        let x = sine(125.0, rate as f32, 96_000, 1.0);
        let y = run(&mut eq, &x);
        let peak = y[48_000..].iter().fold(0f32, |m, s| m.max(s.abs()));
        assert!(peak <= 1.02, "{peak}");
        // every preset, with a full-scale sweep of tones
        for (_, g) in PRESETS {
            let mut eq = Eq::new(rate);
            eq.set(Params { on: true, gains: g, preamp: 0.0, auto: true });
            for f in FREQS {
                let y = run(&mut eq, &sine(f, rate as f32, 24_000, 1.0));
                let peak = y[12_000..].iter().fold(0f32, |m, s| m.max(s.abs()));
                assert!(peak <= 1.03, "{f} Hz: {peak}");
            }
        }
        // the limiter: whatever comes in, nothing goes over its ceiling
        let mut lim = Limiter::new(rate);
        for i in 0..48_000 {
            let s = (i as f32 * 0.05).sin() * 4.0;
            let (l, r) = lim.frame(s, -s * 0.5);
            assert!(l.abs() <= CEILING + 1e-6 && r.abs() <= CEILING + 1e-6);
        }
        assert_eq!(lim.frame(f32::NAN, 0.0), (0.0, 0.0));
        // and quiet sound passes through it untouched
        let mut lim = Limiter::new(rate);
        assert_eq!(lim.frame(0.5, -0.25), (0.5, -0.25));
    }

    #[test]
    fn headroom() {
        let flat = Params { on: true, ..Params::default() };
        assert_eq!(applied_preamp(&flat, &[0.0; 10], 48_000.0), 0.0);
        let p = Params { on: true, gains: [6.0; 10], preamp: 0.0, auto: true };
        let g = fit(&p.gains, 48_000.0);
        let a = applied_preamp(&p, &g, 48_000.0);
        assert!((-7.0..=-5.5).contains(&a), "{a}");
        assert_eq!(applied_preamp(&Params { auto: false, preamp: 2.0, ..p }, &g, 48_000.0), 2.0);
        // a cut alone needs no headroom
        let cut = Params { on: true, gains: [-6.0; 10], preamp: 0.0, auto: true };
        assert_eq!(applied_preamp(&cut, &fit(&cut.gains, 48_000.0), 48_000.0), 0.0);
    }

    #[test]
    fn glides_without_jumps() {
        // a slider pulled from 0 to +12 while a tone plays: the output never jumps
        let rate = 48_000;
        let mut eq = Eq::new(rate);
        let mut gains = [0.0; 10];
        eq.set(Params { on: true, gains, preamp: 0.0, auto: true });
        let x = sine(500.0, rate as f32, 48_000, 0.3);
        let mut last = 0f32;
        let mut worst = 0f32;
        for (i, chunk) in x.chunks(480).enumerate() {
            if i == 10 {
                gains[4] = 12.0;
                eq.set(Params { on: true, gains, preamp: 0.0, auto: true });
            }
            eq.block(chunk.len());
            for s in chunk {
                let y = eq.frame(*s, *s).0;
                worst = worst.max((y - last).abs());
                last = y;
            }
        }
        // a 500 Hz tone at 0.3 moves at most ~0.02 per sample; at +12 dB, ~4 times that
        assert!(worst < 0.1, "{worst}");
    }
}
