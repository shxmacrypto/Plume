//! Word tags inside a line of LRC ("enhanced" LRC): `[00:12.00]<00:12.00>The <00:12.40>kettle <00:13.10>hums <00:14.00>`.
//! A tag is the time the text after it starts; a tag with no text after it ends the word before (or the line).

use super::{Word, parse_time, weight};

/// A line once its word tags are read.
#[derive(Debug, Default, PartialEq)]
pub struct Tagged {
    /// The line without its tags.
    pub text: String,
    /// Its words, timed: empty when no tag times a word (a line with only its end tagged, or none).
    pub words: Vec<Word>,
    /// When the last word ends, when a tag says it.
    pub end: Option<f64>,
}

/// Reads the word tags of a line's text; `start` is the line's own time.
pub fn read(rest: &str, start: f64) -> Tagged {
    // (time of the tag before it, text) pieces
    let mut segs: Vec<(Option<f64>, String)> = vec![(None, String::new())];
    let mut s = rest;
    while let Some(i) = s.find('<') {
        let tag = s[i + 1..].find('>').and_then(|j| parse_time(&s[i + 1..i + 1 + j]).map(|t| (t, i + 1 + j + 1)));
        let last = segs.len() - 1;
        match tag {
            Some((t, after)) => {
                segs[last].1.push_str(&s[..i]);
                segs.push((Some(t), String::new()));
                s = &s[after..];
            }
            // "<3": not a tag
            None => {
                segs[last].1.push_str(&s[..=i]);
                s = &s[i + 1..];
            }
        }
    }
    let last = segs.len() - 1;
    segs[last].1.push_str(s);
    if segs.len() == 1 {
        return Tagged { text: normal(rest), ..Default::default() };
    }
    // words: (text, start from a tag, end from a tag)
    let mut words: Vec<(String, Option<f64>, Option<f64>)> = Vec::new();
    let mut open = false;
    for (time, text) in &segs {
        // a tag followed by nothing but spaces closes the word before it
        if let Some(t) = time
            && text.trim().is_empty()
            && let Some(w) = words.last_mut()
            && w.2.is_none()
        {
            w.2 = Some(*t);
        }
        let mut fresh = true;
        for c in text.chars() {
            if c.is_whitespace() {
                open = false;
                continue;
            }
            if !open {
                words.push((String::new(), if fresh { *time } else { None }, None));
                open = true;
            }
            fresh = false;
            if let Some(w) = words.last_mut() {
                w.0.push(c);
            }
        }
    }
    let text = words.iter().map(|w| w.0.as_str()).collect::<Vec<_>>().join(" ");
    let end = words.last().and_then(|w| w.2);
    // timed: at least one word placed by a tag of its own (the first word at the line's time tells nothing)
    let timed = words.iter().enumerate().any(|(k, w)| w.1.is_some_and(|t| k > 0 || (t - start).abs() > 0.005));
    if !timed {
        return Tagged { text, words: Vec::new(), end };
    }
    // words without a tag share the time between the tagged ones around them, longer words longer
    let n = words.len();
    let mut starts: Vec<Option<f64>> = words.iter().map(|w| w.1).collect();
    if starts[0].is_none() {
        starts[0] = Some(start);
    }
    let mut k = 0;
    while k < n {
        let a = starts[k].unwrap_or(start);
        let next = (k + 1..n).find(|j| starts[*j].is_some());
        let (stop, b) = match next {
            Some(j) => (j, starts[j]),
            None => (n, end),
        };
        if stop > k + 1
            && let Some(b) = b
        {
            let total: f64 = (k..stop).map(|j| weight(&words[j].0)).sum();
            let mut at = a;
            for j in k..stop {
                starts[j] = Some(at);
                at += (b - a).max(0.0) * weight(&words[j].0) / total;
            }
        } else if stop > k + 1 {
            // after the last tag and no end: at a singer's pace
            let mut at = a;
            for j in k..stop {
                starts[j] = Some(at);
                at += weight(&words[j].0) * 0.11;
            }
        }
        k = stop;
    }
    let starts: Vec<f64> = starts.into_iter().map(|s| s.unwrap_or(start)).collect();
    let out = (0..n)
        .map(|k| {
            let s = starts[k];
            let e = words[k].2.or_else(|| starts.get(k + 1).copied()).unwrap_or(f64::NAN);
            Word { start: s, end: e, text: words[k].0.clone() }
        })
        .collect();
    Tagged { text, words: out, end }
}

fn normal(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn starts(t: &Tagged) -> Vec<f64> {
        t.words.iter().map(|w| (w.start * 100.0).round() / 100.0).collect()
    }

    #[test]
    fn word_tags() {
        let t = read("<00:12.00>The <00:12.40>kettle <00:13.10>hums <00:14.00>", 12.0);
        assert_eq!(t.text, "The kettle hums");
        assert_eq!(starts(&t), vec![12.0, 12.4, 13.1]);
        assert_eq!(t.words[2].end, 14.0);
        assert_eq!(t.words[0].end, 12.4);
        assert_eq!(t.end, Some(14.0));
        // the first word at the line's time without a tag of its own, syllables tagged inside a word
        let t = read("Paper <00:05.50>lan<00:05.80>terns <00:06.60>", 5.0);
        assert_eq!(t.text, "Paper lanterns");
        assert_eq!(starts(&t), vec![5.0, 5.5]);
        // a gap: "glow" ends before "softly" starts
        let t = read("<00:01.00>glow <00:01.60> <00:02.50>softly", 1.0);
        assert_eq!(starts(&t), vec![1.0, 2.5]);
        assert_eq!(t.words[0].end, 1.6);
        assert!(t.words[1].end.is_nan());
    }

    #[test]
    fn untagged_words_share_the_time() {
        // two words between tags: shared by their letters
        let t = read("<00:10.00>a lantern <00:12.00>sways", 10.0);
        assert_eq!(t.words.len(), 3);
        assert!(t.words[1].start > 10.0 && t.words[1].start < 11.0, "{:?}", t.words);
        assert_eq!(t.words[2].start, 12.0);
    }

    #[test]
    fn lines_without_word_times() {
        // only the end of the line: no words, but the end
        let t = read("The kettle hums <00:14.00>", 12.0);
        assert_eq!((t.text.as_str(), t.words.len(), t.end), ("The kettle hums", 0, Some(14.0)));
        // nothing, and things that look like tags
        assert_eq!(read("I <3 tea  <b>", 1.0), Tagged { text: "I <3 tea <b>".into(), ..Default::default() });
        // only the line's own time on the first word
        assert!(read("<00:01.00>Hello there", 1.0).words.is_empty());
    }
}
