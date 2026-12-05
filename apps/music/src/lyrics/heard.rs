//! The words YouTube's speech recognition heard in a video (its automatic captions, json3: a time per word). Never shown:
//! they are often wrong on singing. Only the heard words that are also, in the same order and about the same place,
//! in the lyrics give those lyric words their time; the other lyric words are placed between them.

use super::{Lyrics, Word, weight};
use serde_json::Value;

/// A word heard, and when it starts (seconds in the video).
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    pub at: f64,
    pub text: String,
}

/// The words of automatic captions (json3).
pub fn json3(s: &str) -> Vec<Heard> {
    let Ok(v) = serde_json::from_str::<Value>(s) else { return Vec::new() };
    let mut out = Vec::new();
    for e in v["events"].as_array().into_iter().flatten() {
        let start = e["tStartMs"].as_f64().unwrap_or(0.0);
        for seg in e["segs"].as_array().into_iter().flatten() {
            let text = seg["utf8"].as_str().unwrap_or("");
            let at = (start + seg["tOffsetMs"].as_f64().unwrap_or(0.0)) / 1000.0;
            for w in text.split_whitespace() {
                let n = norm(w);
                if !n.is_empty() && !w.starts_with('[') {
                    out.push(Heard { at, text: n });
                }
            }
        }
    }
    out.sort_by(|a, b| a.at.total_cmp(&b.at));
    out
}

/// A word as compared: lower case, letters and digits only.
pub fn norm(w: &str) -> String {
    w.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// How alike two compared words are: 1 the same, 0.6 one letter apart (long words), else 0.
fn alike(a: &str, b: &str) -> f64 {
    if a == b {
        return 1.0;
    }
    let (la, lb) = (a.chars().count(), b.chars().count());
    if la < 4 || lb < 4 || la.abs_diff(lb) > 1 {
        return 0.0;
    }
    if edits(a, b) <= 1 { 0.6 } else { 0.0 }
}

fn edits(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let here = row[j + 1];
            row[j + 1] = (prev + usize::from(ca != *cb)).min(row[j] + 1).min(here + 1);
            prev = here;
        }
    }
    row[b.len()]
}

/// A lyric word to pair: its compared text and the time it may be heard in (its line's start to the next line's).
pub struct Slot {
    pub text: String,
    pub lo: f64,
    pub hi: f64,
}

/// Pairs lyric words with heard words, in order (the best total likeness): for each lyric word, the heard word that is
/// it and how alike they are.
pub fn pair(slots: &[Slot], heard: &[Heard]) -> Vec<Option<(usize, f64)>> {
    let (n, m) = (slots.len(), heard.len());
    // score[i][j]: best with the first i lyric words and the first j heard words
    let mut score = vec![0f64; (n + 1) * (m + 1)];
    let at = |i: usize, j: usize| i * (m + 1) + j;
    for i in 1..=n {
        let s = &slots[i - 1];
        for j in 1..=m {
            let h = &heard[j - 1];
            let mut best = score[at(i - 1, j)].max(score[at(i, j - 1)]);
            if h.at >= s.lo - 1.0 && h.at <= s.hi + 1.0 && !s.text.is_empty() {
                let a = alike(&s.text, &h.text);
                if a > 0.0 {
                    best = best.max(score[at(i - 1, j - 1)] + a);
                }
            }
            score[at(i, j)] = best;
        }
    }
    let mut out = vec![None; n];
    let (mut i, mut j) = (n, m);
    while i > 0 && j > 0 {
        let here = score[at(i, j)];
        if here == score[at(i - 1, j)] {
            i -= 1;
        } else if here == score[at(i, j - 1)] {
            j -= 1;
        } else {
            out[i - 1] = Some((j - 1, here - score[at(i - 1, j - 1)]));
            i -= 1;
            j -= 1;
        }
    }
    out
}

/// The lyric words of every line, ready to be paired.
pub fn slots(l: &Lyrics) -> Vec<(usize, usize, Slot)> {
    let mut out = Vec::new();
    for (i, (start, text)) in l.lines.iter().enumerate() {
        let next = l.lines[i + 1..].iter().map(|x| x.0).find(|t| t > start).unwrap_or(start + 8.0);
        for (k, w) in text.split_whitespace().enumerate() {
            out.push((i, k, Slot { text: norm(w), lo: *start, hi: next }));
        }
    }
    out
}

/// Word times for every line from the words heard (`offset`: how far ahead of the song the video plays). None when
/// too few lyric words were heard for the times to mean anything.
pub fn anchor(l: &Lyrics, heard: &[Heard], offset: f64) -> Option<Vec<Vec<Word>>> {
    let heard: Vec<Heard> = heard.iter().map(|h| Heard { at: h.at - offset, text: h.text.clone() }).collect();
    let slots = slots(l);
    let pairs = pair(&slots.iter().map(|s| Slot { text: s.2.text.clone(), lo: s.2.lo, hi: s.2.hi }).collect::<Vec<_>>(), &heard);
    // only sure pairs: the same word
    let sure: Vec<Option<f64>> = pairs.iter().map(|p| p.filter(|p| p.1 >= 1.0).map(|p| heard[p.0].at)).collect();
    let found = sure.iter().filter(|s| s.is_some()).count();
    if found < 8 || (found as f64) < slots.len() as f64 * 0.2 {
        return None;
    }
    let mut out: Vec<Vec<Word>> = vec![Vec::new(); l.lines.len()];
    let mut s = 0;
    for (i, (start, text)) in l.lines.iter().enumerate() {
        let parts: Vec<&str> = text.split_whitespace().collect();
        let n = parts.len();
        let times: Vec<Option<f64>> = sure[s..s + n].to_vec();
        s += n;
        if n == 0 {
            continue;
        }
        // the spread of the line, for the words not heard
        let even = l.words_of(i);
        let next = l.lines[i + 1..].iter().map(|x| x.0).find(|t| t > start).unwrap_or(start + 8.0);
        let mut starts: Vec<f64> = vec![f64::NAN; n];
        // heard words that do not keep their order inside the line are dropped
        let mut last = f64::NEG_INFINITY;
        for k in 0..n {
            if let Some(t) = times[k]
                && t > last
                && t < next
            {
                starts[k] = t.max(*start - 0.5);
                last = starts[k];
            }
        }
        if starts.iter().all(|t| t.is_nan()) {
            continue;
        }
        // the first word: heard, else the line's start
        if starts[0].is_nan() {
            starts[0] = (*start).min(starts.iter().copied().find(|t| !t.is_nan()).unwrap_or(*start));
        }
        // the end of the line: where the spread ends, but never before the last heard word
        let last_heard = starts.iter().copied().filter(|t| !t.is_nan()).fold(f64::NEG_INFINITY, f64::max);
        let even_end = even.last().map(|w| w.end).unwrap_or(*start + 1.0);
        let mut k = 0;
        while k < n {
            let a = starts[k];
            let j = (k + 1..n).find(|j| !starts[*j].is_nan());
            let b = match j {
                Some(j) => starts[j],
                None => {
                    // after the last heard word: at the spread's pace, ending before the next line
                    let rest: f64 = parts[k..].iter().map(|p| weight(p)).sum();
                    (a + rest * 0.115 + 0.2).min(next - 0.5).max(even_end.min(next)).max(last_heard + 0.1)
                }
            };
            let stop = j.unwrap_or(n);
            let total: f64 = parts[k..stop].iter().map(|p| weight(p)).sum();
            let mut at = a;
            for q in k..stop {
                starts[q] = at;
                at += (b - a).max(0.0) * weight(parts[q]) / total;
            }
            if j.is_none() {
                starts.push(b);
            }
            k = stop;
        }
        let end = if starts.len() > n { starts[n] } else { next };
        out[i] = (0..n)
            .map(|k| Word { start: starts[k], end: starts.get(k + 1).copied().unwrap_or(end).max(starts[k] + 0.02), text: parts[k].to_string() })
            .collect();
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lyrics::parse;

    #[test]
    fn heard_words() {
        let s = r#"{"events":[{"tStartMs":1000,"dDurationMs":3000,"segs":[{"utf8":"the"},{"utf8":" kettle","tOffsetMs":400},{"utf8":" Hums!","tOffsetMs":900}]},
                   {"tStartMs":2000,"segs":[{"utf8":"\n"}]},{"tStartMs":5000,"segs":[{"utf8":"[Music]"}]}]}"#;
        let h = json3(s);
        assert_eq!(h.iter().map(|h| (h.at, h.text.as_str())).collect::<Vec<_>>(), vec![(1.0, "the"), (1.4, "kettle"), (1.9, "hums")]);
        assert!(json3("not json").is_empty());
        assert_eq!(edits("lantern", "lanterns"), 1);
        assert_eq!(alike("lantern", "lanterns"), 0.6);
        assert_eq!(alike("the", "tea"), 0.0);
    }

    #[test]
    fn heard_words_place_the_lyrics() {
        let l = parse("[00:10.00]Paper lanterns drifting slowly\n[00:16.00]over the quiet harbour\n[00:30.00]end");
        let h = |at: f64, t: &str| Heard { at, text: t.into() };
        // heard 2 s late in the video, with mistakes, a word of the next line too early, and noise
        let heard = vec![
            h(12.1, "paper"),
            h(12.9, "lantern"),
            h(14.6, "slowly"),
            h(15.0, "harbour"),
            h(18.4, "over"),
            h(19.0, "uh"),
            h(19.5, "the"),
            h(20.4, "quiet"),
            h(21.3, "harbour"),
            h(32.0, "end"),
            h(33.0, "paper"),
        ];
        // too few words heard
        assert!(anchor(&l, &heard, 2.0).is_none());
        let mut more = heard.clone();
        for k in 0..8 {
            more.push(h(40.0 + k as f64, "noise"));
        }
        let l2 = parse(&format!(
            "[00:10.00]Paper lanterns drifting slowly\n[00:16.00]over the quiet harbour\n[00:30.00]end\n{}",
            (0..8).map(|k| format!("[00:{:02}.00]noise\n", 38 + k)).collect::<String>()
        ));
        let w = anchor(&l2, &more, 2.0).expect("anchored");
        let s = |i: usize| w[i].iter().map(|w| (w.start * 100.0).round() / 100.0).collect::<Vec<_>>();
        // "paper" heard; "lanterns" only nearly (not sure: placed between); "slowly" heard
        assert_eq!(s(0)[0], 10.1);
        assert_eq!(s(0)[3], 12.6);
        assert!(s(0)[1] > 10.1 && s(0)[1] < s(0)[2] && s(0)[2] < 12.6, "{:?}", s(0));
        // "harbour" heard too early (in the line before) is not taken for the second line's
        assert_eq!(s(1), vec![16.4, 17.5, 18.4, 19.3]);
        assert_eq!(s(2), vec![30.0]);
        let _ = l;
    }
}
