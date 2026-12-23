//! How loud a song is, so that every song plays at the same level ("Normalize volume"): measured on its whole sound
//! as ITU-R BS.1770 says (what YouTube, the televisions and ReplayGain 2 do), and what to correct to reach the level
//! YouTube plays at. Used for the songs that carry no ReplayGain and whose loudness YouTube does not say.

use std::{fs::File, path::Path};
use symphonia::core::{
    audio::SampleBuffer, codecs::DecoderOptions, errors::Error as SymError, formats::FormatOptions, io::MediaSourceStream, meta::MetadataOptions, probe::Hint,
};

/// The level every song is brought to (LUFS): YouTube's own.
pub const LEVEL: f32 = -14.0;
/// ReplayGain brings songs to -18 LUFS: this much below.
const REPLAYGAIN: f32 = 4.0;
/// A song made louder keeps this much room under full scale (dB): never distorted.
const ROOM: f32 = 1.0;
/// The most a song is lowered and raised (dB).
const MOST: (f32, f32) = (-15.0, 9.0);

/// What was measured of a song.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Loud {
    /// Integrated loudness, in LUFS.
    pub lufs: f32,
    /// Highest sample (1: full scale).
    pub peak: f32,
}

impl Loud {
    /// The correction to `LEVEL`, in dB: raised only as far as its peaks allow.
    pub fn correction(&self) -> f32 {
        let room = -20.0 * self.peak.max(1e-6).log10() - ROOM;
        (LEVEL - self.lufs).min(room.max(0.0)).clamp(MOST.0, MOST.1)
    }
}

/// The correction of a song YouTube says is `over` dB above its level. A quieter song is not raised: its peaks are not
/// known, and it could distort (None: to be measured once its sound is here).
pub fn from_youtube(over: f32) -> Option<f32> {
    (over >= -0.5).then(|| (-over).clamp(MOST.0, 0.0))
}

/// The correction of a file's ReplayGain (made for a level 4 dB lower): the same as if it had been measured, without
/// ever raising more than the tag itself asks.
pub fn from_replaygain(gain: f32) -> f32 {
    (gain + REPLAYGAIN).min(gain.max(0.0)).clamp(MOST.0, 6.0)
}

/// A second-order filter, one channel.
#[derive(Clone, Copy)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Biquad {
    #[inline]
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// The two filters of BS.1770 ("K-weighting": the head, then the low end) at this rate.
fn weighting(rate: f64) -> [Biquad; 2] {
    let made = |f0: f64, q: f64, b: &dyn Fn(f64) -> [f64; 3]| {
        let k = (std::f64::consts::PI * f0 / rate).tan();
        let a0 = 1.0 + k / q + k * k;
        let b = b(k).map(|x| x / a0);
        Biquad { b, a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0], z: [0.0; 2] }
    };
    let q = 0.707_175_236_955_419_6;
    let vh = 10f64.powf(3.999_843_853_973_347 / 20.0);
    let vb = vh.powf(0.499_666_774_154_541_6);
    let shelf = made(1_681.974_450_955_533, q, &|k| [vh + vb * k / q + k * k, 2.0 * (k * k - vh), vh - vb * k / q + k * k]);
    let mut low = made(38.135_470_876_024_44, 0.500_327_037_323_877_3, &|_| [0.0; 3]);
    // (the standard gives this filter's numerator as 1, -2, 1 at every rate)
    low.b = [1.0, -2.0, 1.0];
    [shelf, low]
}

/// Measures a sound given piece by piece (stereo; mono is given twice).
pub struct Meter {
    filters: [[Biquad; 2]; 2],
    /// Frames in a tenth of a second, those of the current one, and its energy.
    step: usize,
    n: usize,
    sum: f64,
    /// Energy of each tenth of a second.
    tenths: Vec<f64>,
    peak: f32,
}

impl Meter {
    pub fn new(rate: u32) -> Meter {
        Meter { filters: [weighting(rate as f64); 2], step: (rate as usize / 10).max(1), n: 0, sum: 0.0, tenths: Vec::new(), peak: 0.0 }
    }

    #[inline]
    pub fn frame(&mut self, l: f32, r: f32) {
        self.peak = self.peak.max(l.abs()).max(r.abs());
        for (f, x) in self.filters.iter_mut().zip([l, r]) {
            let y = f[0].run(x as f64);
            let y = f[1].run(y);
            self.sum += y * y;
        }
        self.n += 1;
        if self.n == self.step {
            self.tenths.push(self.sum / self.step as f64);
            (self.n, self.sum) = (0, 0.0);
        }
    }

    /// None: too short, or silent.
    pub fn end(&self) -> Option<Loud> {
        // blocks of 0.4 s, one every 0.1 s; silence left out, then what is 10 dB under the rest
        let blocks: Vec<f64> = self.tenths.windows(4).map(|w| w.iter().sum::<f64>() / 4.0).collect();
        let lufs = |e: f64| -0.691 + 10.0 * e.log10();
        let mean = |min: f64| {
            let (sum, n) = blocks.iter().filter(|e| **e > 0.0 && lufs(**e) > min).fold((0.0, 0u32), |a, e| (a.0 + e, a.1 + 1));
            (n > 0).then(|| lufs(sum / n as f64))
        };
        let all = mean(mean(-70.0)? - 10.0)?;
        (all.is_finite() && self.peak.is_finite()).then_some(Loud { lufs: all as f32, peak: self.peak })
    }
}

/// Measures a whole file (under a second for a song, in a release build). Blocking: call it on a thread.
pub fn measure(path: &Path) -> Result<Loud, String> {
    let mss = MediaSourceStream::new(crate::header::source(File::open(path).map_err(|e| e.to_string())?)?, Default::default());
    let mut hint = Hint::new();
    if let Some(e) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(e);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions { enable_gapless: true, ..Default::default() }, &MetadataOptions::default())
        .map_err(|e| format!("format: {e}"))?;
    let mut format = probed.format;
    let track = format.default_track().ok_or("no audio track")?.clone();
    let rate = track.codec_params.sample_rate.filter(|r| crate::header::good_rate(*r)).ok_or("no sample rate")?;
    let mut dec = crate::opus::codecs().make(&track.codec_params, &DecoderOptions::default()).map_err(|e| format!("codec: {e}"))?;
    let mut meter = Meter::new(rate);
    let mut sbuf: Option<SampleBuffer<f32>> = None;
    // (at most 30 minutes of a mix)
    let most = 1800 * rate as u64;
    let mut done = 0u64;
    while done < most {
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
        let ch = spec.channels.count();
        let frames = decoded.frames();
        if ch == 0 || frames == 0 {
            continue;
        }
        if sbuf.as_ref().is_none_or(|b| b.capacity() < frames * ch) {
            sbuf = Some(SampleBuffer::new(decoded.capacity() as u64, spec));
        }
        let Some(sb) = sbuf.as_mut() else { continue };
        sb.copy_interleaved_ref(decoded);
        // (as the player plays it: mono twice, of more channels the first two)
        for f in sb.samples().chunks_exact(ch).take(frames) {
            meter.frame(f[0], if ch > 1 { f[1] } else { f[0] });
        }
        done += frames as u64;
    }
    meter.end().ok_or_else(|| "nothing to hear".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(rate: u32, hz: f64, amp: f64, secs: f64, m: &mut Meter) {
        for i in 0..(rate as f64 * secs) as usize {
            let x = ((i as f64 * hz * std::f64::consts::TAU / rate as f64).sin() * amp) as f32;
            m.frame(x, x);
        }
    }

    /// EBU Tech 3341: a stereo 1 kHz sine at -23 dBFS measures -23 LUFS, at any rate.
    #[test]
    fn a_reference_tone_measures_what_the_standard_says() {
        for rate in [44_100, 48_000, 96_000] {
            let mut m = Meter::new(rate);
            sine(rate, 1000.0, 10f64.powf(-23.0 / 20.0), 20.0, &mut m);
            let l = m.end().unwrap();
            assert!((l.lufs + 23.0).abs() < 0.1, "{rate}: {l:?}");
            assert!((l.peak - 10f32.powf(-23.0 / 20.0)).abs() < 0.001);
        }
    }

    /// EBU Tech 3341, test 3: the quiet ends (13 dB lower) do not count.
    #[test]
    fn quiet_passages_are_left_out() {
        let mut m = Meter::new(48_000);
        for (db, secs) in [(-36.0, 10.0), (-23.0, 60.0), (-36.0, 10.0)] {
            sine(48_000, 1000.0, 10f64.powf(db / 20.0), secs, &mut m);
        }
        assert!((m.end().unwrap().lufs + 23.0).abs() < 0.1, "{:?}", m.end());
        let mut m = Meter::new(48_000);
        sine(48_000, 1000.0, 0.0, 5.0, &mut m);
        assert_eq!(m.end(), None);
        assert_eq!(Meter::new(48_000).end(), None);
    }

    #[test]
    fn corrections() {
        let c = |lufs, peak| Loud { lufs, peak }.correction();
        // a loud modern song: lowered
        assert!((c(-8.0, 1.0) + 6.0).abs() < 1e-4);
        // a quiet one: raised as far as its peaks allow, and not at all when they are at the top
        assert!((c(-20.0, 0.5) - 5.0206).abs() < 1e-3);
        assert_eq!(c(-20.0, 1.0), 0.0);
        assert_eq!(c(-60.0, 0.001), 9.0);
        // YouTube's word for it
        assert_eq!((from_youtube(7.0), from_youtube(-0.2), from_youtube(-3.0)), (Some(-7.0), Some(0.0), None));
        // ReplayGain, 4 dB lower: a song at -10 LUFS has -8 dB, and is lowered by 4 like the others
        assert_eq!((from_replaygain(-8.0), from_replaygain(-2.0), from_replaygain(3.0), from_replaygain(20.0)), (-4.0, 0.0, 3.0, 6.0));
    }

    /// A real song against YouTube's own figure: PLUME_LOUD_FILES="file|file" (release build for the time).
    #[test]
    #[ignore]
    fn measures_files() {
        for f in std::env::var("PLUME_LOUD_FILES").unwrap_or_default().split('|').filter(|f| !f.is_empty()) {
            let t = std::time::Instant::now();
            println!("{f}: {:?} in {:?}", measure(Path::new(f)), t.elapsed());
        }
    }
}
