//! The part of a name that answers the search, to show it in the list.

use fex_core::query::{KINDS, Options, plain};
use std::ops::Range;

/// Prefixes that are followed by text of the name (the others, `size:`, `dm:`…, are about something else).
const TEXT: [&str; 11] = ["case", "diacritics", "ww", "wfn", "startwith", "endwith", "file", "folder", "path", "nopath", "child"];

/// The pieces of text a name must hold to answer `query`, as names are compared (no case, no accents).
pub fn terms(query: &str, o: &Options) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = vec![];
    if o.regex || o.content {
        return out;
    }
    let mut add = |word: &str| {
        let word = word.trim_start_matches('<');
        if word.starts_with('!') {
            return;
        }
        let word = match word.split_once(':') {
            Some((p, rest)) if TEXT.contains(&p.to_ascii_lowercase().as_str()) || KINDS.iter().any(|k| k.0.eq_ignore_ascii_case(p)) => rest,
            Some(_) => return,
            None => word,
        };
        for piece in word.split(['*', '?', '\\', '/']) {
            let p = plain(piece);
            if !p.is_empty() && !out.contains(&p) {
                out.push(p);
            }
        }
    };
    let mut word = String::new();
    let mut quoted = false;
    for ch in query.chars() {
        match ch {
            '"' => quoted = !quoted,
            // (in "size:>10mb" the sign belongs to the filter)
            c if !quoted && (c.is_whitespace() || c == '|' || (matches!(c, '<' | '>') && !word.contains(':'))) => add(&std::mem::take(&mut word)),
            c => word.push(c),
        }
    }
    add(&word);
    out
}

/// Where these pieces are in `name` (bytes), from left to right, joined when they touch.
pub fn ranges(name: &str, terms: &[Vec<u8>]) -> Vec<Range<usize>> {
    if terms.is_empty() {
        return vec![];
    }
    // the name as it is compared, and for each of its bytes the letter of `name` it comes from
    let (mut flat, mut from) = (vec![], vec![]);
    let mut buf = [0u8; 4];
    for (i, ch) in name.char_indices() {
        let p = plain(ch.encode_utf8(&mut buf));
        from.extend(p.iter().map(|_| i..i + ch.len_utf8()));
        flat.extend(p);
    }
    let mut found: Vec<Range<usize>> = vec![];
    for t in terms {
        let mut at = 0;
        while let Some(k) = flat.get(at..).and_then(|rest| rest.windows(t.len()).position(|w| w == t)) {
            let (a, b) = (at + k, at + k + t.len() - 1);
            found.push(from[a].start..from[b].end);
            at = b + 1;
        }
    }
    found.sort_by_key(|r| r.start);
    let mut out: Vec<Range<usize>> = vec![];
    for r in found {
        match out.last_mut() {
            Some(last) if r.start <= last.end => last.end = last.end.max(r.end),
            _ => out.push(r),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn marked(query: &str, name: &str) -> Vec<String> {
        ranges(name, &terms(query, &Options::default())).into_iter().map(|r| name[r].to_string()).collect()
    }

    #[test]
    fn the_matched_part_is_found() {
        assert_eq!(marked("report", "Annual Report 2025.pdf"), ["Report"]);
        assert_eq!(marked("report 2025", "Report 2025, report.pdf"), ["Report", "2025", "report"]);
        assert_eq!(marked("ete", "Été 2026.jpg"), ["Été"]);
        assert_eq!(marked("\"final v2\"", "Report final v2.doc"), ["final v2"]);
        assert_eq!(marked("photo??.jpg", "photo12.jpg"), ["photo", ".jpg"]);
        assert_eq!(marked("abc bcd", "xabcdx"), ["abcd"], "pieces that overlap make one");
        assert_eq!(marked("<jpg|png> img", "img.png"), ["img", "png"]);
    }

    #[test]
    fn filters_and_exclusions_mark_nothing() {
        for q in ["size:>10mb", "dm:today", "ext:jpg;png", "!draft", "", "   "] {
            assert!(marked(q, "draft today 10mb.jpg").is_empty(), "{q}");
        }
        assert_eq!(marked("file:draft !x", "draft x.txt"), ["draft"]);
        assert!(terms(r"^img_\d+", &Options { regex: true, ..Default::default() }).is_empty());
        // an emoji, letters that become two ("ß"): never cut in the middle of a character
        assert_eq!(marked("strasse", "🎵 Straße.mp3"), ["Straße"]);
    }
}
