//! The commands on whole lines (the "Lines" menu): duplicate, delete, join, sort, remove the repeated ones, trim, and
//! upper or lower case. Each is one undo step, and changes nothing (no step) when there is nothing to do.
//!
//! They work on the lines the selection touches. Without a selection: the caret's line to duplicate, delete or join,
//! the whole text to sort, remove repeated lines or trim, the word at the caret for its case.

use crate::text::{Doc, Pos, Sel, is_word, pos};
use std::collections::HashSet;
use windows::{
    Win32::{
        Foundation::LPARAM,
        Globalization::{LCMAP_LINGUISTIC_CASING, LCMAP_LOWERCASE, LCMAP_SORTKEY, LCMAP_UPPERCASE, LCMapStringEx, SORT_DIGITSASNUMBERS},
    },
    core::PCWSTR,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineCmd {
    Duplicate,
    Delete,
    Join,
    SortUp,
    SortDown,
    Unique,
    Trim,
    Upper,
    Lower,
}

/// Runs a command; how many lines (for a case: pieces of text) it changed or removed, 0 if nothing changed.
pub fn run(d: &mut Doc, cmd: LineCmd) -> usize {
    match cmd {
        LineCmd::Duplicate => duplicate(d),
        LineCmd::Delete => delete(d),
        LineCmd::Join => join(d),
        LineCmd::SortUp => sort(d, false),
        LineCmd::SortDown => sort(d, true),
        LineCmd::Unique => unique(d),
        LineCmd::Trim => trim(d),
        LineCmd::Upper => case(d, true),
        LineCmd::Lower => case(d, false),
    }
}

/// The lines the selection touches, first and last (one selected up to the start of the next one: that next one is
/// not).
fn block(d: &Doc) -> (usize, usize) {
    let (a, b) = (d.sel.start(), d.sel.end());
    (a.line, if b.col == 0 && b.line > a.line { b.line - 1 } else { b.line })
}

/// The lines to sort, or to look for repeated ones in: several selected, else all of them (the empty end of a text that
/// ends with a line break is no line).
fn many(d: &Doc) -> (usize, usize) {
    let (first, last) = block(d);
    if first < last {
        return (first, last);
    }
    let end = d.line_count() - 1;
    (0, if end > 0 && d.line(end).is_empty() { end - 1 } else { end })
}

fn line_end(d: &Doc, line: usize) -> Pos {
    pos(line, d.line(line).len())
}

fn duplicate(d: &mut Doc) -> usize {
    let (first, last) = block(d);
    let sel = d.sel;
    let copy = format!("\n{}", d.slice(pos(first, 0), line_end(d, last)));
    let at = line_end(d, last);
    d.replace_many(&[(at, at, copy)], None);
    let n = last - first + 1;
    // the copy is the one selected: again makes one more
    let down = |p: Pos| pos(p.line + n, p.col);
    d.settle(Sel { anchor: down(sel.anchor), caret: down(sel.caret) });
    n
}

fn delete(d: &mut Doc) -> usize {
    let (first, last) = block(d);
    let col = d.sel.caret.col;
    let (a, b) = if last + 1 < d.line_count() {
        (pos(first, 0), pos(last + 1, 0))
    } else if first > 0 {
        (line_end(d, first - 1), line_end(d, last))
    } else {
        (pos(0, 0), line_end(d, last))
    };
    if a == b {
        return 0;
    }
    d.replace_many(&[(a, b, String::new())], None);
    d.settle(Sel::at(pos(first.min(d.line_count() - 1), col)));
    last - first + 1
}

/// The lines become one, a space between them; the spaces around each line break go.
fn join(d: &mut Doc) -> usize {
    let (first, mut last) = block(d);
    if first == last {
        last += 1;
    }
    if last >= d.line_count() {
        return 0;
    }
    let mut out = d.line(first).trim_end().to_string();
    let mut seam = out.len();
    for l in first + 1..=last {
        // (the end of the last line stays as it is)
        let next = if l == last { d.line(l).trim_start() } else { d.line(l).trim() };
        seam = out.len();
        if !next.is_empty() {
            if !out.trim_start().is_empty() {
                out.push(' ');
            }
            out.push_str(next);
        }
    }
    let end = line_end(d, last);
    d.replace_many(&[(pos(first, 0), end, out)], None);
    d.settle(Sel::at(pos(first, seam)));
    last - first
}

/// Puts `lines` in the place of `first..=last`, the selection (or the caret) staying about where it was.
fn put(d: &mut Doc, first: usize, last: usize, lines: &[&str]) {
    let sel = d.sel;
    let text = lines.join("\n");
    let end = line_end(d, last);
    d.replace_many(&[(pos(first, 0), end, text)], None);
    if sel.is_empty() || sel.start().line == sel.end().line {
        d.settle(Sel::at(sel.caret));
    } else {
        let end = line_end(d, first + lines.len() - 1);
        d.settle(Sel { anchor: pos(first, 0), caret: end });
    }
}

/// In the order of the person's language, as Windows sorts (é beside e), and numbers by their value (2 before 10).
fn sort(d: &mut Doc, down: bool) -> usize {
    let (first, last) = many(d);
    let mut lines: Vec<(Vec<u8>, String)> = d.lines()[first..=last].iter().map(|l| (sort_key(l), l.clone())).collect();
    // (equal ones keep their order, in both directions)
    lines.sort_by(|a, b| {
        let o = a.0.cmp(&b.0);
        if down { o.reverse() } else { o }
    });
    let moved = lines.iter().zip(&d.lines()[first..=last]).filter(|(a, b)| a.1 != **b).count();
    if moved > 0 {
        let lines: Vec<&str> = lines.iter().map(|l| l.1.as_str()).collect();
        put(d, first, last, &lines);
    }
    moved
}

/// Each line kept once, the first time it comes.
fn unique(d: &mut Doc) -> usize {
    let (first, last) = many(d);
    let lines: Vec<String> = d.lines()[first..=last].to_vec();
    let mut seen = HashSet::new();
    let kept: Vec<&str> = lines.iter().map(String::as_str).filter(|l| seen.insert(*l)).collect();
    let gone = lines.len() - kept.len();
    if gone > 0 {
        put(d, first, last, &kept);
    }
    gone
}

/// The spaces and tabs at the end of the lines go.
fn trim(d: &mut Doc) -> usize {
    let (first, last) = if d.sel.is_empty() { (0, d.line_count() - 1) } else { block(d) };
    let sel = d.sel;
    let list: Vec<(Pos, Pos, String)> = (first..=last)
        .filter_map(|l| {
            let s = d.line(l);
            let keep = s.trim_end().len();
            (keep < s.len()).then(|| (pos(l, keep), pos(l, s.len()), String::new()))
        })
        .collect();
    let n = d.replace_many(&list, None);
    if n > 0 {
        d.settle(sel);
    }
    n
}

fn case(d: &mut Doc, upper: bool) -> usize {
    let sel = d.sel;
    let (a, b) = if sel.is_empty() {
        // the word the caret is in, or just after
        let c = sel.caret;
        let at_word = d.line(c.line)[c.col..].chars().next().is_some_and(is_word);
        d.word_at(if at_word || c.col == 0 { c } else { d.prev(c) })
    } else {
        (sel.start(), sel.end())
    };
    let old = d.slice(a, b);
    let new = map_case(&old, upper);
    if new == old {
        return 0;
    }
    // (a letter may take more bytes in the other case)
    let end = new.rfind('\n').map_or(pos(a.line, a.col + new.len()), |i| pos(b.line, new.len() - i - 1));
    d.replace_many(&[(a, b, new)], None);
    d.settle(match sel.is_empty() {
        true => sel,
        false if sel.anchor <= sel.caret => Sel { anchor: a, caret: end },
        false => Sel { anchor: end, caret: a },
    });
    1
}

/// `LCMapStringEx` in the person's language: a text of the same length, or a sort key (bytes, two in each unit).
fn map(s: &[u16], flags: u32) -> Vec<u16> {
    unsafe {
        let ask = |out: Option<&mut [u16]>| LCMapStringEx(PCWSTR::null(), flags, s, out, None, None, LPARAM(0));
        if flags & LCMAP_SORTKEY == 0 {
            let mut out = vec![0u16; s.len()];
            let n = ask(Some(&mut out));
            out.truncate(n.max(0) as usize);
            return out;
        }
        // (a sort key is counted in bytes)
        let n = ask(None).max(0) as usize;
        let mut out = vec![0u16; n];
        ask(Some(&mut out));
        out.truncate(n.div_ceil(2));
        out
    }
}

/// Upper or lower case as Windows does it in the person's language (i and İ in Turkish).
fn map_case(s: &str, upper: bool) -> String {
    let w: Vec<u16> = s.encode_utf16().collect();
    let out = if w.is_empty() { Vec::new() } else { map(&w, LCMAP_LINGUISTIC_CASING | if upper { LCMAP_UPPERCASE } else { LCMAP_LOWERCASE }) };
    if out.len() == w.len() {
        String::from_utf16_lossy(&out)
    } else if upper {
        s.to_uppercase()
    } else {
        s.to_lowercase()
    }
}

/// What a line is compared by. (No key from Windows, for an empty line or one far too long: the text itself.)
fn sort_key(s: &str) -> Vec<u8> {
    let w: Vec<u16> = s.encode_utf16().collect();
    let key = if w.is_empty() { Vec::new() } else { map(&w, LCMAP_SORTKEY | SORT_DIGITSASNUMBERS.0) };
    if key.is_empty() { s.as_bytes().to_vec() } else { key.into_iter().flat_map(u16::to_le_bytes).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text after the command, with the selection asked for; the undo gives the text back in one step.
    fn after(text: &str, sel: (Pos, Pos), cmd: LineCmd) -> (String, Sel, usize) {
        let mut d = Doc::new(text);
        d.sel = Sel { anchor: sel.0, caret: sel.1 };
        let n = run(&mut d, cmd);
        let got = (d.text(), d.sel, n);
        assert_eq!(d.can_undo(), n > 0, "{cmd:?}: a step for nothing, or none for a change");
        if n > 0 {
            d.undo();
            assert_eq!((d.text().as_str(), d.sel), (text, Sel { anchor: sel.0, caret: sel.1 }), "{cmd:?} undone");
            assert!(!d.can_undo());
            d.redo();
            assert_eq!((d.text(), d.sel), (got.0.clone(), got.1), "{cmd:?} done again");
        }
        got
    }

    fn at(l: usize, c: usize) -> (Pos, Pos) {
        (pos(l, c), pos(l, c))
    }

    #[test]
    fn lines_are_duplicated_and_deleted() {
        use LineCmd::{Delete, Duplicate};
        assert_eq!(after("one\ntwo", at(0, 2), Duplicate), ("one\none\ntwo".into(), Sel::at(pos(1, 2)), 1));
        assert_eq!(after("", at(0, 0), Duplicate).0, "\n");
        let two = (pos(0, 1), pos(2, 0));
        assert_eq!(after("a1\nb\nc", two, Duplicate), ("a1\nb\na1\nb\nc".into(), Sel { anchor: pos(2, 1), caret: pos(4, 0) }, 2));
        assert_eq!(after("one\ntwo\nthree", at(1, 3), Delete), ("one\nthree".into(), Sel::at(pos(1, 3)), 1));
        // the last line goes with the line break before it, the only one leaves an empty text
        assert_eq!(after("one\ntwo", at(1, 1), Delete), ("one".into(), Sel::at(pos(0, 1)), 1));
        assert_eq!(after("one", at(0, 1), Delete), (String::new(), Sel::at(pos(0, 0)), 1));
        assert_eq!(after("", at(0, 0), Delete).2, 0);
        assert_eq!(after("a\nb\nc", (pos(0, 0), pos(2, 0)), Delete).0, "c");
    }

    #[test]
    fn lines_are_joined() {
        assert_eq!(after("one  \n\t two \nthree", at(0, 0), LineCmd::Join), ("one two \nthree".into(), Sel::at(pos(0, 3)), 1));
        assert_eq!(after("a\n b\n\n  c \nd", (pos(0, 0), pos(3, 1)), LineCmd::Join).0, "a b c \nd");
        assert_eq!(after("  a\nb", at(0, 0), LineCmd::Join).0, "  a b");
        assert_eq!(after("a\nb", at(1, 0), LineCmd::Join).2, 0, "nothing after the last line");
    }

    #[test]
    fn lines_are_sorted_as_windows_does() {
        use LineCmd::{SortDown, SortUp};
        // numbers by their value, accents beside their letter, the end of the text stays at the end
        let text = "file10\nZoé\nfile2\nzebra\nÉcole\necole\n";
        assert_eq!(after(text, at(3, 2), SortUp), ("ecole\nÉcole\nfile2\nfile10\nzebra\nZoé\n".into(), Sel::at(pos(3, 2)), 5));
        assert_eq!(after(text, at(0, 0), SortDown).0, "Zoé\nzebra\nfile10\nfile2\nÉcole\necole\n");
        // only the lines selected
        let sel = (pos(1, 1), pos(3, 0));
        assert_eq!(after("z\ny\nx\nb\na", sel, SortUp), ("z\nx\ny\nb\na".into(), Sel { anchor: pos(1, 0), caret: pos(2, 1) }, 2));
        assert_eq!(after("a\nb\nc", at(0, 0), SortUp).2, 0);
    }

    #[test]
    fn repeated_lines_and_end_spaces_go() {
        use LineCmd::{Trim, Unique};
        assert_eq!(after("b\na\nb\nB\na\n", at(4, 1), Unique), ("b\na\nB\n".into(), Sel::at(pos(3, 0)), 2));
        assert_eq!(after("a\nb", at(0, 0), Unique).2, 0);
        assert_eq!(after("a  \n\tb\t \n  \nc", at(1, 4), Trim), ("a\n\tb\n\nc".into(), Sel::at(pos(1, 2)), 3));
        assert_eq!(after("a  \nb  ", (pos(0, 0), pos(0, 2)), Trim).0, "a\nb  ");
    }

    #[test]
    fn upper_and_lower_case() {
        use LineCmd::{Lower, Upper};
        assert_eq!(after("un été là", at(0, 5), Upper), ("un ÉTÉ là".into(), Sel::at(pos(0, 5)), 1));
        // the caret just after the word
        assert_eq!(after("one two", at(0, 3), Upper).0, "ONE two");
        assert_eq!(after("ÉTÉ\nLÀ x", (pos(1, 3), pos(0, 0)), Lower), ("été\nlà x".into(), Sel { anchor: pos(1, 3), caret: pos(0, 0) }, 1));
        assert_eq!(after("ABC", at(0, 1), Upper).2, 0);
    }

    /// 200,000 lines: sorting, repeated lines and trimming stay quick, and are still one step.
    #[test]
    fn a_big_file_is_sorted_quickly() {
        let text: String = (0..200_000).map(|i| format!("line {} \n", (i * 7919) % 100_003)).collect();
        let mut d = Doc::new(&text);
        let t = std::time::Instant::now();
        assert!(run(&mut d, LineCmd::SortUp) > 0);
        assert_eq!((d.line(0), d.line(1), d.line(199_999)), ("line 0 ", "line 0 ", "line 100002 "));
        assert_eq!(run(&mut d, LineCmd::Unique), 200_000 - 100_003);
        assert_eq!(run(&mut d, LineCmd::Trim), 100_003);
        for _ in 0..3 {
            assert!(d.undo());
        }
        assert!(d.text() == text && !d.can_undo());
        println!("{:?}", t.elapsed());
        assert!(t.elapsed().as_secs_f32() < 20.0, "{:?}", t.elapsed());
    }
}
