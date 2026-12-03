//! Where the song is in its music video. A clip often opens on a scene before the music (and may end on one), so its
//! picture is played `offset` seconds ahead of the song. Found by comparing the two sounds: a few pieces of the song
//! looked for in the clip's own sound (cross-correlation of the waveforms at 2 kHz, by FFT). The same recording matches
//! almost perfectly (0.95 and more), another mix or another song hardly at all (under 0.15); a chorus can match
//! somewhere else too, so the offset is only trusted when several pieces agree on it.

use realfft::{RealFftPlanner, num_complex::Complex};
use std::{fs::File, path::Path};
use symphonia::core::{
    audio::SampleBuffer, codecs::DecoderOptions, errors::Error as SymError, formats::FormatOptions, io::MediaSourceStream, meta::MetadataOptions, probe::Hint,
};

/// Samples a second compared.
pub const RATE: f64 = 2000.0;
/// Length of each piece of the song looked for (seconds).
const PIECE: f64 = 15.0;
/// How far before the song's start or after its end in the clip the music may begin (seconds).
const SLACK: f64 = 15.0;
/// How alike a piece must be to its place in the clip.
const ALIKE: f32 = 0.6;

/// The sound of a file in mono at 2 kHz (each sample the mean of those of the file it covers).
pub fn mono(path: &Path) -> Result<Vec<f32>, String> {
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
    let step = track.codec_params.sample_rate.unwrap_or(44_100) as f64 / RATE;
    let (mut sum, mut n, mut at, mut next) = (0f64, 0u32, 0f64, step);
    let mut out = Vec::new();
    let mut sbuf: Option<SampleBuffer<f32>> = None;
    // (at most 20 minutes)
    while out.len() < (1200.0 * RATE) as usize {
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
            sum += f.iter().map(|x| *x as f64).sum::<f64>() / ch as f64;
            n += 1;
            at += 1.0;
            if at >= next {
                out.push((sum / n as f64) as f32);
                (sum, n) = (0.0, 0);
                next += step;
            }
        }
    }
    Ok(out)
}

/// The clip's sound, ready to be searched: its spectrum and the running sums of its energy.
struct Haystack {
    spec: Vec<Complex<f32>>,
    energy: Vec<f64>,
    len: usize,
    n: usize,
}

/// Where `piece` fits best in the clip with its start between `from` and `to` (samples): the place and how alike.
fn best_fit(planner: &mut RealFftPlanner<f32>, hay: &Haystack, piece: &[f32], from: usize, to: usize) -> Option<(usize, f32)> {
    let l = piece.len();
    if hay.len < l || from > to {
        return None;
    }
    let to = to.min(hay.len - l);
    let mean = piece.iter().sum::<f32>() / l as f32;
    let mut buf = vec![0f32; hay.n];
    for (b, p) in buf.iter_mut().zip(piece) {
        *b = p - mean;
    }
    let norm = buf.iter().map(|x| (*x as f64) * (*x as f64)).sum::<f64>().sqrt();
    if norm < 1e-6 {
        return None;
    }
    let fwd = planner.plan_fft_forward(hay.n);
    let inv = planner.plan_fft_inverse(hay.n);
    let mut spec = fwd.make_output_vec();
    fwd.process(&mut buf, &mut spec).ok()?;
    for (s, h) in spec.iter_mut().zip(&hay.spec) {
        *s = h * s.conj();
    }
    let mut corr = inv.make_output_vec();
    inv.process(&mut spec, &mut corr).ok()?;
    let mut best: Option<(usize, f32)> = None;
    for (k, raw) in corr.iter().enumerate().take(to + 1).skip(from) {
        let e = (hay.energy[k + l] - hay.energy[k]).max(0.0).sqrt();
        if e < 1e-6 {
            continue;
        }
        let c = (*raw as f64 / hay.n as f64 / (e * norm)) as f32;
        if best.is_none_or(|b| c > b.1) {
            best = Some((k, c));
        }
    }
    best
}

/// How far ahead of the song its clip must play (seconds): `song` and `clip` sounds as `mono` gives them. None: the
/// clip's sound is not the song's recording (another mix, a cut, another song), or the pieces do not agree.
pub fn offset(song: &[f32], clip: &[f32]) -> Option<f64> {
    let piece = (PIECE * RATE) as usize;
    if song.len() < piece * 2 || clip.len() < piece {
        return None;
    }
    let n = (clip.len() + piece).next_power_of_two();
    let mut planner = RealFftPlanner::<f32>::new();
    let fwd = planner.plan_fft_forward(n);
    let mean = clip.iter().sum::<f32>() / clip.len() as f32;
    let mut buf = vec![0f32; n];
    for (b, c) in buf.iter_mut().zip(clip) {
        *b = c - mean;
    }
    let mut energy = Vec::with_capacity(clip.len() + 1);
    energy.push(0f64);
    let mut acc = 0f64;
    for x in &buf[..clip.len()] {
        acc += (*x as f64) * (*x as f64);
        energy.push(acc);
    }
    let mut spec = fwd.make_output_vec();
    fwd.process(&mut buf, &mut spec).ok()?;
    let hay = Haystack { spec, energy, len: clip.len(), n };
    let slack = (SLACK * RATE) as i64;
    let longer = clip.len() as i64 - song.len() as i64;
    // pieces from a fifth to four fifths of the song
    let mut found: Vec<f64> = Vec::new();
    for i in 1..=5 {
        let start = ((song.len() - piece) as f64 * i as f64 / 6.0) as usize;
        let from = (start as i64 - slack).max(0) as usize;
        let to = (start as i64 + longer.max(0) + slack).max(0) as usize;
        if let Some((k, c)) = best_fit(&mut planner, &hay, &song[start..start + piece], from, to)
            && c >= ALIKE
        {
            found.push((k as f64 - start as f64) / RATE);
        }
    }
    // the offset most pieces agree on (two at least, within 50 ms)
    found
        .iter()
        .map(|o| (found.iter().filter(|x| (*x - o).abs() <= 0.05).count(), *o))
        .filter(|(votes, _)| *votes >= 2)
        .max_by_key(|(votes, _)| *votes)
        .map(|(_, o)| o)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Something like music: notes that change, so that no two places sound the same.
    fn music(seconds: f64, seed: u32) -> Vec<f32> {
        let mut x = seed.wrapping_mul(2_654_435_761) | 1;
        let mut rnd = || {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as f32 / u32::MAX as f32
        };
        let n = (seconds * RATE) as usize;
        let mut out = Vec::with_capacity(n);
        let (mut f, mut left) = (220.0f32, 0usize);
        for i in 0..n {
            if left == 0 {
                f = 80.0 + rnd() * 700.0;
                left = 200 + (rnd() * 600.0) as usize;
            }
            left -= 1;
            let t = i as f32 / RATE as f32;
            out.push((t * f * std::f32::consts::TAU).sin() * 0.5 + (rnd() - 0.5) * 0.2);
        }
        out
    }

    #[test]
    fn finds_the_intro_of_a_clip() {
        let song = music(120.0, 7);
        // 9.5 s of a scene (other sounds) before the music, 20 s after
        let mut clip = music(9.5, 99);
        clip.extend_from_slice(&song);
        clip.extend(music(20.0, 5));
        let o = offset(&song, &clip).expect("found");
        assert!((o - 9.5).abs() < 0.01, "{o}");
        // the music without a scene: right on time
        let o = offset(&song, &song).expect("found");
        assert!(o.abs() < 0.01, "{o}");
    }

    #[test]
    fn another_recording_is_not_trusted() {
        let song = music(120.0, 7);
        let other = music(130.0, 8);
        assert_eq!(offset(&song, &other), None);
        // too short to say
        assert_eq!(offset(&song[..1000], &other), None);
    }

    /// CPU cost of placing a 4 min song in a 4 min 45 s clip (its FFTs).
    /// `cargo test --release -p plume-music speed_of_alignment -- --ignored --nocapture`
    #[test]
    #[ignore] // a measure, not a check: run it in release
    fn speed_of_alignment() {
        let song = music(240.0, 7);
        let mut clip = music(12.25, 99);
        clip.extend_from_slice(&song);
        clip.extend(music(33.0, 5));
        let t = std::time::Instant::now();
        let o = offset(&song, &clip).expect("found");
        let took = t.elapsed().as_secs_f64();
        println!("aligning a 240 s song in a 285 s clip: {:.1} ms", took * 1000.0);
        assert!((o - 12.25).abs() < 0.01, "{o}");
        assert!(took < 5.0, "{took} s");
    }
}
