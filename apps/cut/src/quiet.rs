//! The silences of a clip, found on the outline of its sound that the timeline draws already (`ffmpeg::waveform`): nothing
//! is read again. What is quiet is measured against the clip itself, its voice and the noise of its room; a doubt leaves
//! the clip as it is.

use crate::model::Clip;

/// Peaks a second of the outlines the timeline keeps.
pub const RATE: u32 = 20;
/// Left around what is heard: a word begins softly, and ends slower still. Seconds.
const BEFORE: f64 = 0.15;
const AFTER: f64 = 0.25;
/// The shortest piece worth taking out: the pauses between two sentences stay (with what is left around it, a silence is cut from
/// 0.8 s on). Seconds.
const SHORTEST: f64 = 0.4;

/// The level under which this part of an outline is silent; None: nothing is heard in it, or its noise covers its silences.
fn level(part: &[f32]) -> Option<f32> {
    let mut sorted = part.to_vec();
    sorted.sort_by(f32::total_cmp);
    let at = |k: f64| sorted.get(((sorted.len() as f64 * k) as usize).min(sorted.len().saturating_sub(1))).copied().unwrap_or(0.0);
    let (noise, voice) = (at(0.05), at(0.95).max(at(0.99) * 0.5));
    // (22 dB under the voice, a little over the noise of the room)
    let level = (voice * 0.08).max(noise * 1.6);
    (voice > 0.02 && level < voice * 0.25).then_some(level)
}

/// The silences of a clip: from, to, in frames after its start, in order.
pub fn silences(wave: &[f32], clip: &Clip, fps: f64) -> Vec<(i64, i64)> {
    let rate = RATE as f64;
    let (from, to) = (clip.src_in, clip.src_in + clip.src_len(fps));
    let (first, last) = ((from * rate).floor().max(0.0) as usize, (to * rate).ceil().max(0.0) as usize);
    // (a sound that ends before its film is silent from there)
    let part: Vec<f32> = (first..last).map(|i| wave.get(i).copied().unwrap_or(0.0)).collect();
    let Some(level) = level(&part) else { return Vec::new() };
    let mut loud: Vec<bool> = part.iter().map(|v| *v >= level).collect();
    // a click of the mouse alone in a silence is no word
    for i in 0..loud.len() {
        let alone = |a: usize, b: usize| (a..b.min(loud.len())).all(|k| k == i || !loud[k]);
        if loud[i] && alone(i.saturating_sub(5), i + 6) {
            loud[i] = false;
        }
    }
    let frame = |secs: f64| (secs - clip.src_in) / clip.speed * fps;
    let mut out = Vec::new();
    let mut i = 0;
    while i < loud.len() {
        if loud[i] {
            i += 1;
            continue;
        }
        let j = loud[i..].iter().position(|l| *l).map_or(loud.len(), |k| i + k);
        // (at either end of the clip there is no word to spare on that side)
        let a = if i == 0 { from } else { (first + i) as f64 / rate + AFTER };
        let b = if j == loud.len() { to } else { (first + j) as f64 / rate - BEFORE };
        let (x, y) = (frame(a).ceil().max(0.0) as i64, (frame(b).floor() as i64).min(clip.len));
        if (b - a) / clip.speed >= SHORTEST && y > x {
            out.push((x, y));
        }
        i = j;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An outline: seconds at a level, one after the other (a voice goes up and down).
    fn wave(list: &[(f64, f32)]) -> Vec<f32> {
        let mut out = Vec::new();
        for (secs, v) in list {
            for k in 0..(secs * RATE as f64).round() as usize {
                out.push(if *v > 0.1 { v * [1.0, 0.6, 0.35, 0.8][k % 4] } else { *v });
            }
        }
        out
    }

    fn clip(secs: f64) -> Clip {
        Clip { len: (secs * 30.0) as i64, ..Clip::default() }
    }

    #[test]
    fn silences_are_found_and_short_pauses_stay() {
        // 1 s of nothing, 2 s of voice, a breath of 0.5 s, 2 s, 3 s of nothing, 1 s, 2 s of nothing
        let w = wave(&[(1.0, 0.004), (2.0, 0.5), (0.5, 0.004), (2.0, 0.4), (3.0, 0.004), (1.0, 0.5), (2.0, 0.004)]);
        let c = clip(11.5);
        // 0..0.85 s, 5.75..8.35 s, 9.75..11.5 s
        assert_eq!(silences(&w, &c, 30.0), [(0, 25), (173, 250), (293, 345)]);
        // a part of it, at twice the speed: 4 s to 9 s of the file are 2.5 s of the film
        let half = Clip { src_in: 4.0, speed: 2.0, len: 75, ..Clip::default() };
        assert_eq!(silences(&w, &half, 30.0), [(27, 65)]);
        // a click of the mouse in the middle of the long silence changes nothing
        let mut click = w.clone();
        click[(7.0 * RATE as f64) as usize] = 0.3;
        assert_eq!(silences(&click, &c, 30.0), silences(&w, &c, 30.0));
        // a word does
        for k in 0..6 {
            click[(7.0 * RATE as f64) as usize + k] = 0.3;
        }
        assert_eq!(silences(&click, &c, 30.0).len(), 4);
    }

    #[test]
    fn a_doubt_leaves_the_clip_as_it_is() {
        let none: [(i64, i64); 0] = [];
        // nothing is heard at all, or no sound is known
        assert_eq!(silences(&wave(&[(10.0, 0.004)]), &clip(10.0), 30.0), none);
        assert_eq!(silences(&[], &clip(10.0), 30.0), none);
        // a loud noise all along: what is under it is not known
        assert_eq!(silences(&wave(&[(3.0, 0.35), (3.0, 0.099), (3.0, 0.35)]), &clip(9.0), 30.0), none);
        // someone who does not stop, music
        assert_eq!(silences(&wave(&[(30.0, 0.5)]), &clip(30.0), 30.0), none);
        // the noise of a room under a voice does not hide its silences
        assert_eq!(silences(&wave(&[(3.0, 0.5), (3.0, 0.02), (3.0, 0.5)]), &clip(9.0), 30.0).len(), 1);
    }
}
