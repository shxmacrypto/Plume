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
    let mut dec = crate::opus::codecs().make(&track.codec_params, &DecoderOptions::default()).map_err(|e| format!("codec: {e}"))?;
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

/// The clip's sound made ready for pieces of `piece` samples.
fn haystack(planner: &mut RealFftPlanner<f32>, clip: &[f32], piece: usize) -> Haystack {
    let n = (clip.len() + piece).next_power_of_two();
    let fwd = planner.plan_fft_forward(n);
    let mean = clip.iter().sum::<f32>() / clip.len().max(1) as f32;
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
    if fwd.process(&mut buf, &mut spec).is_err() {
        spec.iter_mut().for_each(|s| *s = Complex::new(0.0, 0.0));
    }
    Haystack { spec, energy, len: clip.len(), n }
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
    let mut planner = RealFftPlanner::<f32>::new();
    let hay = haystack(&mut planner, clip, piece);
    let slack = (SLACK * RATE) as i64;
    let longer = clip.len() as i64 - song.len() as i64;
    // (a clip cut shorter: what follows the cut comes earlier in it)
    let back = slack + (-longer).max(0);
    // pieces from a fifth to four fifths of the song
    let mut found: Vec<f64> = Vec::new();
    for i in 1..=5 {
        let start = ((song.len() - piece) as f64 * i as f64 / 6.0) as usize;
        let from = (start as i64 - back).max(0) as usize;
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

/// Where the song is in its clip, piece by piece: a clip is sometimes cut differently along the way (a scene added in
/// the middle, a pause), so one offset may hold for its start and be a second off at its end. The pieces looked at.
const STEP: f64 = 3.0;
const SHORT: f64 = 6.0;

/// How alike the song and the clip are at `lag` samples (the song from `at`, `len` samples): -1 to 1.
fn alike_at(song: &[f32], clip: &[f32], at: usize, len: usize, lag: i64) -> Option<f32> {
    let c0 = at as i64 + lag;
    if c0 < 0 || c0 as usize + len > clip.len() || at + len > song.len() {
        return None;
    }
    let (a, b) = (&song[at..at + len], &clip[c0 as usize..c0 as usize + len]);
    let (ma, mb) = (a.iter().sum::<f32>() / len as f32, b.iter().sum::<f32>() / len as f32);
    let (mut ab, mut aa, mut bb) = (0f64, 0f64, 0f64);
    for (x, y) in a.iter().zip(b) {
        let (x, y) = ((x - ma) as f64, (y - mb) as f64);
        ab += x * y;
        aa += x * x;
        bb += y * y;
    }
    (aa > 1e-9 && bb > 1e-9).then(|| (ab / (aa * bb).sqrt()) as f32)
}

/// The best of the lags `lag` ± 3 samples there.
fn alike_near(song: &[f32], clip: &[f32], at: usize, len: usize, lag: i64) -> Option<(i64, f32)> {
    (-3..=3).filter_map(|d| alike_at(song, clip, at, len, lag + d).map(|c| (lag + d, c))).max_by(|a, b| a.1.total_cmp(&b.1))
}

/// The offset all along the song: from each song time on (seconds), how far ahead of the song its clip plays. The
/// first part starts at 0. None: the clip's sound is not the song's recording (see `offset`).
pub fn offsets(song: &[f32], clip: &[f32]) -> Option<Vec<(f64, f64)>> {
    let main = offset(song, clip)?;
    let len = (SHORT * RATE) as usize;
    let step = (STEP * RATE) as usize;
    if song.len() < len * 2 {
        return Some(vec![(0.0, main)]);
    }
    let main_lag = (main * RATE).round() as i64;
    let slack = (SLACK * RATE) as i64;
    let longer = clip.len() as i64 - song.len() as i64;
    let back = slack + (-longer).max(0);
    let mut planner = RealFftPlanner::<f32>::new();
    let mut hay: Option<Haystack> = None;
    let mut searched = 0;
    // each piece: the main offset when it fits there, else where it fits best (a cut of the clip)
    let mut pieces: Vec<(usize, i64)> = Vec::new();
    let mut at = 0;
    while at + len <= song.len() {
        match alike_near(song, clip, at, len, main_lag) {
            Some((lag, c)) if c >= 0.5 => pieces.push((at, lag)),
            _ if searched < 40 => {
                searched += 1;
                let h = hay.get_or_insert_with(|| haystack(&mut planner, clip, len));
                let from = (at as i64 - back).max(0) as usize;
                let to = (at as i64 + longer.max(0) + slack).max(0) as usize;
                if let Some((k, c)) = best_fit(&mut planner, h, &song[at..at + len], from, to)
                    && c >= ALIKE
                {
                    pieces.push((at, k as i64 - at as i64));
                }
            }
            _ => {}
        }
        at += step;
    }
    // runs of pieces that agree (within 30 ms); another offset is believed when two pieces in a row say it
    let near = (0.03 * RATE) as i64;
    let mut runs: Vec<(usize, usize, i64, usize)> = Vec::new(); // first piece start, last piece start, lag, count
    for &(at, lag) in &pieces {
        match runs.last_mut() {
            Some(r) if (r.2 - lag).abs() <= near => {
                r.1 = at;
                r.3 += 1;
            }
            _ => runs.push((at, at, lag, 1)),
        }
    }
    runs.retain(|r| r.3 >= 2 || (r.2 - main_lag).abs() <= near);
    let mut merged: Vec<(usize, usize, i64, usize)> = Vec::new();
    for r in runs {
        match merged.last_mut() {
            Some(m) if (m.2 - r.2).abs() <= near => m.1 = r.1,
            _ => merged.push(r),
        }
    }
    if merged.len() <= 1 {
        return Some(vec![(0.0, merged.first().map(|r| r.2 as f64 / RATE).unwrap_or(main))]);
    }
    // where one part ends and the next begins: the first place the next offset fits better (2 s looked at, every 0.25 s)
    let mut out = vec![(0.0, merged[0].2 as f64 / RATE)];
    let win = (2.0 * RATE) as usize;
    for w in merged.windows(2) {
        let (a, b) = (&w[0], &w[1]);
        let mut cut = b.0;
        let mut x = a.1;
        while x + win <= b.0 + len && x + win <= song.len() {
            let ca = alike_at(song, clip, x, win, a.2).unwrap_or(-1.0);
            let cb = alike_at(song, clip, x, win, b.2).unwrap_or(-1.0);
            if cb > ca {
                cut = x + win / 2;
                break;
            }
            x += (0.25 * RATE) as usize;
        }
        out.push((cut as f64 / RATE, b.2 as f64 / RATE));
    }
    Some(out)
}

/// The offset at song time `t` in such a list.
pub fn offset_at(map: &[(f64, f64)], t: f64) -> f64 {
    map.iter().take_while(|(from, _)| *from <= t).last().or(map.first()).map(|(_, o)| *o).unwrap_or(0.0)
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
    fn follows_a_cut_in_the_clip() {
        let song = music(150.0, 7);
        // 5 s of a scene, the song up to 90 s, 1.5 s of silence-and-noise inserted, then the rest of the song
        let mut clip = music(5.0, 99);
        let cut = (90.0 * RATE) as usize;
        clip.extend_from_slice(&song[..cut]);
        clip.extend(music(1.5, 3));
        clip.extend_from_slice(&song[cut..]);
        let map = offsets(&song, &clip).expect("found");
        assert_eq!(map.len(), 2, "{map:?}");
        assert!((map[0].1 - 5.0).abs() < 0.01 && (map[1].1 - 6.5).abs() < 0.01, "{map:?}");
        assert!((map[1].0 - 90.0).abs() < 1.5, "{map:?}");
        assert!((offset_at(&map, 30.0) - 5.0).abs() < 0.01 && (offset_at(&map, 120.0) - 6.5).abs() < 0.01);
        // no cut: one part
        let mut plain = music(5.0, 99);
        plain.extend_from_slice(&song);
        assert_eq!(offsets(&song, &plain).map(|m| m.len()), Some(1));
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
