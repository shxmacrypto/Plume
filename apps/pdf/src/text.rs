//! The text of each page with the place of every character, read from the page's drawing instructions: what
//! search finds and highlights, and what the highlighter snaps to. Positions are in PDF coordinates.

use crate::edit::{helv_bold_width, helv_width};
use lopdf::{Dictionary, Document, Encoding, Object, ObjectId, content::Content};
use std::collections::HashMap;

/// A page's characters, with a box (x0, y0, x1, y1) for each. Spaces and line breaks added between pieces of
/// text get the box of the character before them, with no width.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageText {
    pub chars: Vec<char>,
    pub boxes: Vec<[f32; 4]>,
}

impl PageText {
    #[cfg(any(test, feature = "test-hook"))]
    pub fn string(&self) -> String {
        self.chars.iter().collect()
    }
}

/// A match: page, first character, number of characters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    pub page: usize,
    pub start: usize,
    pub len: usize,
}

type M = [f32; 6];
const ID: M = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// a × b (PDF's row-vector convention: a is applied first).
fn mul(a: &M, b: &M) -> M {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

fn apply(m: &M, x: f32, y: f32) -> (f32, f32) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}

fn num(o: &Object) -> f32 {
    match o {
        Object::Integer(i) => *i as f32,
        Object::Real(r) => *r,
        _ => 0.0,
    }
}

/// Character codes are at most two bytes: a width table never needs more entries than that.
const MAX_WIDTHS: usize = 65_536;
/// The most a font's encoding table (ToUnicode) may take once inflated: real ones are a few hundred KB.
const MAX_ENCODING: usize = 8 << 20;

/// Records a width, for codes that fit two bytes, until the table is full.
fn put_width(widths: &mut HashMap<u32, f32>, code: Option<u32>, w: f32) {
    if let Some(c) = code.filter(|c| *c <= 0xFFFF)
        && (widths.len() < MAX_WIDTHS || widths.contains_key(&c))
    {
        widths.insert(c, w);
    }
}

struct Font<'a> {
    enc: Option<Encoding<'a>>,
    two_bytes: bool,
    widths: HashMap<u32, f32>,
    default: f32,
    helvetica: bool,
    bold: bool,
}

impl Font<'_> {
    fn width(&self, code: u32, ch: Option<char>) -> f32 {
        if let Some(w) = self.widths.get(&code) {
            return *w;
        }
        match (self.helvetica, ch) {
            (true, Some(c)) if self.bold => helv_bold_width(c),
            (true, Some(c)) => helv_width(c),
            _ => self.default,
        }
    }
}

fn deref<'a>(doc: &'a Document, o: &'a Object) -> &'a Object {
    doc.dereference(o).map(|x| x.1).unwrap_or(o)
}

#[cfg(test)]
thread_local! {
    /// How many times a font was read (tests count it).
    static FONTS_READ: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn font<'a>(doc: &'a Document, d: &'a Dictionary) -> Font<'a> {
    #[cfg(test)]
    FONTS_READ.with(|n| n.set(n.get() + 1));
    let name = |k: &[u8]| d.get(k).and_then(Object::as_name).map(|n| String::from_utf8_lossy(n).to_lowercase()).unwrap_or_default();
    let base = name(b"BaseFont");
    let two_bytes = name(b"Subtype") == "type0";
    let mut widths = HashMap::new();
    let mut default = if base.contains("courier") || base.contains("mono") { 600.0 } else { 520.0 };
    if two_bytes {
        default = 1000.0;
        if let Some(desc) =
            d.get(b"DescendantFonts").ok().and_then(|f| deref(doc, f).as_array().ok()).and_then(|a| a.first()).and_then(|f| deref(doc, f).as_dict().ok())
        {
            if let Ok(dw) = desc.get(b"DW") {
                default = num(deref(doc, dw));
            }
            // /W: [c [w1 w2 …]] or [c_first c_last w]
            if let Some(w) = desc.get(b"W").ok().and_then(|w| deref(doc, w).as_array().ok()) {
                let mut i = 0;
                while i + 1 < w.len() {
                    let first = num(deref(doc, &w[i])) as u32;
                    match deref(doc, &w[i + 1]) {
                        Object::Array(list) => {
                            for (k, v) in list.iter().enumerate().take(MAX_WIDTHS) {
                                put_width(&mut widths, u32::try_from(k).ok().and_then(|k| first.checked_add(k)), num(deref(doc, v)));
                            }
                            i += 2;
                        }
                        last if i + 2 < w.len() => {
                            let v = num(deref(doc, &w[i + 2]));
                            // codes above two bytes never occur: the range stops at 0xFFFF
                            for c in first..=(num(last) as u32).min(0xFFFF) {
                                if widths.len() >= MAX_WIDTHS {
                                    break;
                                }
                                put_width(&mut widths, Some(c), v);
                            }
                            i += 3;
                        }
                        _ => break,
                    }
                }
            }
        }
    } else if let Some(w) = d.get(b"Widths").ok().and_then(|w| deref(doc, w).as_array().ok()) {
        let first = d.get(b"FirstChar").map(|f| num(deref(doc, f)) as u32).unwrap_or(0);
        for (k, v) in w.iter().enumerate().take(MAX_WIDTHS) {
            put_width(&mut widths, u32::try_from(k).ok().and_then(|k| first.checked_add(k)), num(deref(doc, v)));
        }
    }
    let helvetica = widths.is_empty() && (base.contains("helvetica") || base.contains("arial"));
    // standard fonts drawn without a width table: Helvetica's own metrics (Arial shares them)
    let bold = base.contains("bold") || base.contains("black");
    // bounded: a ToUnicode stream that inflates past the limit leaves the standard letters
    Font { enc: d.get_font_encoding_with_limit(doc, MAX_ENCODING).ok(), two_bytes, widths, default, helvetica, bold }
}

#[derive(Clone)]
struct Gs {
    ctm: M,
    tc: f32,
    tw: f32,
    th: f32,
    tl: f32,
    rise: f32,
    font: Option<Vec<u8>>,
    size: f32,
}

/// The characters drawn on a page, in drawing order, each with its box. `fonts`: the page's fonts by name, already read.
fn page_text(doc: &Document, page: ObjectId, fonts: &HashMap<&[u8], &Font>) -> PageText {
    let mut glyphs: Vec<(char, [f32; 4], f32)> = Vec::new();
    let Ok(data) = doc.get_page_content_with_limit(page, 64 << 20) else { return PageText::default() };
    let Ok(content) = Content::decode(&data) else { return PageText::default() };
    let mut gs = Gs { ctm: ID, tc: 0.0, tw: 0.0, th: 1.0, tl: 0.0, rise: 0.0, font: None, size: 12.0 };
    let mut stack: Vec<Gs> = Vec::new();
    let (mut tm, mut tlm) = (ID, ID);
    for op in &content.operations {
        let a = &op.operands;
        let f = |i: usize| a.get(i).map(num).unwrap_or(0.0);
        match op.operator.as_str() {
            "q" => stack.push(gs.clone()),
            "Q" => {
                if let Some(g) = stack.pop() {
                    gs = g;
                }
            }
            "cm" if a.len() == 6 => gs.ctm = mul(&[f(0), f(1), f(2), f(3), f(4), f(5)], &gs.ctm),
            "BT" => {
                tm = ID;
                tlm = ID;
            }
            "Tf" => {
                gs.font = a.first().and_then(|n| n.as_name().ok()).map(<[u8]>::to_vec);
                gs.size = f(1);
            }
            "Tc" => gs.tc = f(0),
            "Tw" => gs.tw = f(0),
            "Tz" => gs.th = f(0) / 100.0,
            "TL" => gs.tl = f(0),
            "Ts" => gs.rise = f(0),
            "Td" | "TD" => {
                if op.operator == "TD" {
                    gs.tl = -f(1);
                }
                tlm = mul(&[1.0, 0.0, 0.0, 1.0, f(0), f(1)], &tlm);
                tm = tlm;
            }
            "Tm" if a.len() == 6 => {
                tlm = [f(0), f(1), f(2), f(3), f(4), f(5)];
                tm = tlm;
            }
            "T*" => {
                tlm = mul(&[1.0, 0.0, 0.0, 1.0, 0.0, -gs.tl], &tlm);
                tm = tlm;
            }
            "Tj" | "'" | "\"" | "TJ" => {
                if op.operator != "Tj" && op.operator != "TJ" {
                    if op.operator == "\"" {
                        gs.tw = f(0);
                        gs.tc = f(1);
                    }
                    tlm = mul(&[1.0, 0.0, 0.0, 1.0, 0.0, -gs.tl], &tlm);
                    tm = tlm;
                }
                let Some(fo) = gs.font.as_deref().and_then(|n| fonts.get(n)) else { continue };
                let items: Vec<&Object> = match op.operator.as_str() {
                    "TJ" => a.first().and_then(|x| x.as_array().ok()).map(|v| v.iter().collect()).unwrap_or_default(),
                    _ => a.last().into_iter().collect(),
                };
                for it in items {
                    match it {
                        Object::String(bytes, _) => show(bytes, fo, &gs, &mut tm, &mut glyphs),
                        o => {
                            let tx = -num(o) / 1000.0 * gs.size * gs.th;
                            tm = mul(&[1.0, 0.0, 0.0, 1.0, tx, 0.0], &tm);
                        }
                    }
                }
            }
            _ => {}
        }
    }
    arrange(glyphs)
}

fn show(bytes: &[u8], fo: &Font, gs: &Gs, tm: &mut M, out: &mut Vec<(char, [f32; 4], f32)>) {
    let step = if fo.two_bytes { 2 } else { 1 };
    for code in bytes.chunks(step) {
        let c = code.iter().fold(0u32, |v, b| v << 8 | *b as u32);
        let text: Vec<char> = match &fo.enc {
            Some(enc) => enc.bytes_to_string(code).map(|s| s.chars().collect()).unwrap_or_default(),
            None => vec![char::from_u32(c).unwrap_or('?')],
        };
        let w0 = fo.width(c, text.first().copied()) / 1000.0;
        let adv = (w0 * gs.size + gs.tc + if step == 1 && c == 32 { gs.tw } else { 0.0 }) * gs.th;
        let trm = mul(tm, &gs.ctm);
        let (lo, hi) = (gs.rise - 0.22 * gs.size, gs.rise + 0.78 * gs.size);
        let gw = w0 * gs.size * gs.th;
        let n = text.len().max(1) as f32;
        for (k, ch) in text.iter().enumerate() {
            if ch.is_control() {
                continue;
            }
            let (xa, xb) = (gw * k as f32 / n, gw * (k + 1) as f32 / n);
            let pts = [apply(&trm, xa, lo), apply(&trm, xb, lo), apply(&trm, xa, hi), apply(&trm, xb, hi)];
            let x0 = pts.iter().map(|p| p.0).fold(f32::MAX, f32::min);
            let x1 = pts.iter().map(|p| p.0).fold(f32::MIN, f32::max);
            let y0 = pts.iter().map(|p| p.1).fold(f32::MAX, f32::min);
            let y1 = pts.iter().map(|p| p.1).fold(f32::MIN, f32::max);
            // the font size as drawn (for spacing)
            let em = (trm[2] * trm[2] + trm[3] * trm[3]).sqrt() * gs.size;
            out.push((*ch, [x0, y0, x1, y1], em.abs().max(1.0)));
        }
        *tm = mul(&[1.0, 0.0, 0.0, 1.0, adv, 0.0], tm);
    }
}

/// Spaces between words drawn apart and line breaks between lines.
fn arrange(glyphs: Vec<(char, [f32; 4], f32)>) -> PageText {
    let mut t = PageText::default();
    let mut prev: Option<([f32; 4], f32)> = None;
    for (ch, b, em) in glyphs {
        if let Some((p, pem)) = prev {
            let mid = (b[1] + b[3]) / 2.0;
            let pmid = (p[1] + p[3]) / 2.0;
            let last = t.chars.last().copied().unwrap_or(' ');
            if (mid - pmid).abs() > 0.5 * em.max(pem) {
                if last != '\n' {
                    t.chars.push('\n');
                    t.boxes.push([p[2], p[1], p[2], p[3]]);
                }
            } else if b[0] - p[2] > 0.2 * em && !last.is_whitespace() && ch != ' ' {
                t.chars.push(' ');
                t.boxes.push([p[2], p[1], p[2], p[3]]);
            }
        }
        t.chars.push(ch);
        t.boxes.push(b);
        prev = Some((b, em));
    }
    t
}

fn fold(c: char) -> char {
    match c {
        '\n' | '\t' | '\u{a0}' => ' ',
        '’' | '‘' => '\'',
        c => c.to_lowercase().next().unwrap_or(c),
    }
}

/// Every place `query` appears (ignoring case), page after page.
pub fn find(pages: &[PageText], query: &str) -> Vec<Found> {
    let q: Vec<char> = query.trim().chars().map(fold).collect();
    let mut out = Vec::new();
    if q.is_empty() {
        return out;
    }
    for (page, t) in pages.iter().enumerate() {
        let s: Vec<char> = t.chars.iter().map(|&c| fold(c)).collect();
        let mut i = 0;
        while i + q.len() <= s.len() {
            if s[i..i + q.len()] == q[..] {
                out.push(Found { page, start: i, len: q.len() });
                i += q.len();
            } else {
                i += 1;
            }
        }
    }
    out
}

/// The boxes covering characters `start..start+len`, one per line.
pub fn line_boxes(t: &PageText, start: usize, len: usize) -> Vec<[f32; 4]> {
    let mut out: Vec<[f32; 4]> = Vec::new();
    for i in start..(start + len).min(t.chars.len()) {
        let b = t.boxes[i];
        if b[2] - b[0] <= 0.0 {
            continue;
        }
        match out.last_mut() {
            Some(l) if ((l[1] + l[3]) / 2.0 - (b[1] + b[3]) / 2.0).abs() < 0.5 * (l[3] - l[1]).max(b[3] - b[1]) => {
                *l = [l[0].min(b[0]), l[1].min(b[1]), l[2].max(b[2]), l[3].max(b[3])];
            }
            _ => out.push(b),
        }
    }
    out
}

/// The characters whose middle is inside `area` (x0, y0, x1, y1), as (first, count) — what a highlight drag covers.
pub fn chars_in(t: &PageText, area: [f32; 4]) -> Option<(usize, usize)> {
    let inside: Vec<usize> = (0..t.chars.len())
        .filter(|&i| {
            let b = t.boxes[i];
            let (cx, cy) = ((b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0);
            b[2] > b[0] && cx >= area[0] && cx <= area[2] && cy >= area[1] && cy <= area[3]
        })
        .collect();
    Some((*inside.first()?, inside.last()? - inside.first()? + 1))
}

/// Where a press at `p` puts the selection's end: before character `i` (0 to the number of characters). `boxes`: the
/// characters' boxes as shown (x, y, w, h, downwards; no width: not drawn). None when nothing is drawn.
pub fn caret(boxes: impl Iterator<Item = [f32; 4]>, p: (f32, f32)) -> Option<usize> {
    let away = |v: f32, a: f32, len: f32| (a - v).max(v - a - len).max(0.0);
    let mut best: Option<(f32, usize)> = None;
    for (i, b) in boxes.enumerate() {
        if b[2] <= 0.0 {
            continue;
        }
        // the right line first, then the nearest character on it
        let far = away(p.1, b[1], b[3]) * 8.0 + away(p.0, b[0], b[2]);
        if best.is_none_or(|(f, _)| far < f) {
            best = Some((far, if p.0 < b[0] + b[2] / 2.0 { i } else { i + 1 }));
        }
    }
    best.map(|b| b.1)
}

/// The word around position `i` of `chars`, as (first, count); the character itself when it is not part of a word.
pub fn word_at(chars: &[char], i: usize) -> (usize, usize) {
    if chars.is_empty() {
        return (0, 0);
    }
    let i = i.min(chars.len() - 1);
    let part = |c: char| c.is_alphanumeric() || matches!(c, '_' | '\'' | '’');
    // (a press on the second half of the last letter is after it)
    let i = if !part(chars[i]) && i > 0 && part(chars[i - 1]) { i - 1 } else { i };
    if !part(chars[i]) {
        return (i, 1);
    }
    let a = (0..i).rev().take_while(|&k| part(chars[k])).last().unwrap_or(i);
    let b = (i..chars.len()).take_while(|&k| part(chars[k])).last().unwrap_or(i);
    (a, b - a + 1)
}

/// All pages' text. A font object shared by several pages (the usual case) is read once, not once per page, and let
/// go after the last page that uses it.
pub fn all(doc: &Document) -> Vec<PageText> {
    // a font is known by the address of its dictionary in the document: one object, one address
    let key = |d: &Dictionary| std::ptr::from_ref(d);
    // each page with its fonts by name
    let pages: Vec<_> = crate::edit::page_ids(doc).into_iter().map(|p| (p, doc.get_page_fonts(p).unwrap_or_default())).collect();
    let mut uses: HashMap<*const Dictionary, usize> = HashMap::new();
    for (_, fonts) in &pages {
        for d in fonts.values() {
            *uses.entry(key(d)).or_default() += 1;
        }
    }
    let mut read: HashMap<*const Dictionary, Font> = HashMap::new();
    let mut out = Vec::with_capacity(pages.len());
    for (page, fonts) in &pages {
        for d in fonts.values() {
            read.entry(key(d)).or_insert_with(|| font(doc, d));
        }
        {
            let named: HashMap<&[u8], &Font> = fonts.iter().filter_map(|(n, d)| Some((n.as_slice(), read.get(&key(d))?))).collect();
            out.push(page_text(doc, *page, &named));
        }
        for d in fonts.values() {
            if let Some(n) = uses.get_mut(&key(d)) {
                *n -= 1;
                if *n == 0 {
                    read.remove(&key(d));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{sample, to_bytes};

    fn texts() -> Vec<PageText> {
        let doc = lopdf::Document::load_mem(&to_bytes(&sample(&["Hello World\nsecond line here", "nothing", "WORLD again, world"]), None).unwrap()).unwrap();
        all(&doc)
    }

    #[test]
    fn where_a_press_falls_in_the_text() {
        // "ab" on a line, a line break (not drawn), "cd" on the next
        let b = [[10.0, 10.0, 10.0, 12.0], [20.0, 10.0, 10.0, 12.0], [0.0; 4], [10.0, 30.0, 10.0, 12.0], [20.0, 30.0, 10.0, 12.0]];
        let at = |x: f32, y: f32| caret(b.iter().copied(), (x, y));
        assert_eq!((at(12.0, 15.0), at(18.0, 15.0), at(22.0, 15.0), at(28.0, 15.0)), (Some(0), Some(1), Some(1), Some(2)));
        // far to the right of a line: its end, not the other line's; above and below everything: the nearest line
        assert_eq!((at(300.0, 14.0), at(300.0, 36.0), at(11.0, -50.0), at(29.0, 500.0)), (Some(2), Some(5), Some(0), Some(5)));
        assert_eq!(caret([[0.0; 4]].into_iter(), (1.0, 1.0)), None);
    }

    #[test]
    fn the_word_around_a_press() {
        let c: Vec<char> = "the captain's log, 12".chars().collect();
        assert_eq!(word_at(&c, 6), (4, 9));
        assert_eq!((word_at(&c, 0), word_at(&c, 3), word_at(&c, 20), word_at(&c, 99)), ((0, 3), (0, 3), (19, 2), (19, 2)));
        assert_eq!((word_at(&c, 18), word_at(&[], 3)), ((18, 1), (0, 0)));
    }

    #[test]
    fn text_comes_out_with_its_lines() {
        let t = texts();
        assert_eq!(t[0].string(), "Hello World\nsecond line here");
        assert_eq!(t[0].chars.len(), t[0].boxes.len());
        // "H" sits at x 60 (Td), baseline 760, size 14: its box starts there
        let h = t[0].boxes[0];
        assert!((h[0] - 60.0).abs() < 0.01 && h[1] < 760.0 && h[3] > 760.0 + 9.0, "{h:?}");
        // and is as wide as Helvetica's H (722/1000 × 14)
        assert!((h[2] - h[0] - 10.108).abs() < 0.01);
    }

    #[test]
    fn search_ignores_case_and_finds_every_match() {
        let t = texts();
        let hits = find(&t, "world");
        assert_eq!(hits.iter().map(|h| (h.page, h.start)).collect::<Vec<_>>(), vec![(0, 6), (2, 0), (2, 13)]);
        assert!(find(&t, "  ").is_empty());
        // across the line break, a space in the query matches
        assert_eq!(find(&t, "world second").len(), 1);
        let boxes = line_boxes(&t[0], 6, 12);
        assert_eq!(boxes.len(), 2, "{boxes:?}");
        assert!(boxes[0][1] > boxes[1][1]);
    }

    #[test]
    fn a_drag_selects_the_characters_under_it() {
        let t = texts();
        // the first line's band, from x 55 to 92: "Hello" ends at 91.9, the space after it is centered at 93.8
        let (s, n) = chars_in(&t[0], [55.0, 755.0, 92.0, 775.0]).unwrap();
        assert_eq!(s, 0);
        assert_eq!(t[0].chars[s..s + n].iter().collect::<String>(), "Hello");
        assert!(chars_in(&t[0], [0.0, 0.0, 10.0, 10.0]).is_none());
    }

    /// P1: a font's ToUnicode table that inflates far beyond any real one is not read whole (the text falls back to
    /// the standard letters), and a /W table cannot ask for millions of widths.
    #[test]
    fn hostile_fonts_stay_bounded() {
        use lopdf::{Stream, dictionary};
        let mut doc = Document::with_version("1.7");
        // a valid CMap padded with 40 MB of spaces, deflated twice (a few KB on disk)
        let mut cmap = b"/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n1 begincodespacerange\n<00> <FF>\nendcodespacerange\n1 beginbfchar\n<41> <0042>\nendbfchar\nendcmap\n".to_vec();
        cmap.resize(cmap.len() + (40 << 20), b' ');
        let mut s = Stream::new(dictionary! {}, cmap);
        s.compress().unwrap();
        let mut s2 = Stream::new(dictionary! {}, s.content.clone());
        s2.compress().unwrap();
        s2.dict.set("Filter", vec![Object::Name(b"FlateDecode".to_vec()), Object::Name(b"FlateDecode".to_vec())]);
        assert!(s2.content.len() < 200_000, "{}", s2.content.len());
        let tu = doc.add_object(s2);
        let f = dictionary! {"Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Bomb", "ToUnicode" => tu};
        assert!(font(&doc, &f).enc.is_none(), "the 40 MB table was read");
    }

    #[test]
    fn width_tables_stay_bounded() {
        use lopdf::dictionary;
        let doc = Document::with_version("1.7");
        // /W: 100 ranges of 65 536 codes each, and codes near the top of u32
        let mut w: Vec<Object> = Vec::new();
        for k in 0..100i64 {
            w.extend([Object::Integer(k * 65_536), Object::Integer(k * 65_536 + 65_535), Object::Integer(500)]);
        }
        w.extend([Object::Integer(u32::MAX as i64 - 1), Object::Array(vec![Object::Integer(1), Object::Integer(2), Object::Integer(3)])]);
        let desc = dictionary! {"Type" => "Font", "Subtype" => "CIDFontType2", "W" => w};
        let t0 = dictionary! {"Type" => "Font", "Subtype" => "Type0", "BaseFont" => "Many", "DescendantFonts" => vec![Object::Dictionary(desc)]};
        let fw = font(&doc, &t0);
        assert!(fw.widths.len() <= MAX_WIDTHS, "{} widths", fw.widths.len());
        assert_eq!(fw.width(10, None), 500.0);
    }

    /// `pages` pages that all share two fonts: a two-byte font with a large /W table (single widths, a long list
    /// and a range up to the last code) and a ToUnicode table of a few thousand entries, and Helvetica with /Widths.
    /// Saved and read back, as a file is.
    fn shared_fonts_doc(pages: usize) -> Document {
        use lopdf::{Stream, StringFormat, content::Operation, dictionary};
        let mut doc = Document::with_version("1.7");
        let pages_id = doc.new_object_id();
        let mut cmap = String::from(
            "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CMapName /Shared def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n1 beginbfrange\n<0020> <007E> <0020>\nendbfrange\n",
        );
        // codes 0x0100.. → CJK letters from U+4E00, in blocks of 100 as the specification asks
        for block in 0..30u32 {
            cmap.push_str("100 beginbfchar\n");
            for k in 0..100u32 {
                let c = 0x0100 + block * 100 + k;
                cmap.push_str(&format!("<{c:04X}> <{:04X}>\n", 0x4E00 + block * 100 + k));
            }
            cmap.push_str("endbfchar\n");
        }
        cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
        let tu = doc.add_object(Stream::new(dictionary! {}, cmap.into_bytes()));
        let mut w: Vec<Object> = Vec::new();
        for c in 0x20..0x7Fi64 {
            w.extend([Object::Integer(c), Object::Array(vec![Object::Integer(400 + c)])]);
        }
        w.extend([Object::Integer(0x0100), Object::Array((0..3000i64).map(|k| Object::Integer(900 + k % 100)).collect())]);
        w.extend([Object::Integer(0x0C00), Object::Integer(0xFFFF), Object::Integer(1000)]);
        let desc = doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => "SharedSans", "DW" => 1000, "W" => w,
            "CIDSystemInfo" => dictionary! { "Registry" => Object::string_literal("Adobe"), "Ordering" => Object::string_literal("Identity"), "Supplement" => 0 },
        });
        let f1 = doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "SharedSans", "Encoding" => "Identity-H",
            "DescendantFonts" => vec![Object::Reference(desc)], "ToUnicode" => tu,
        });
        let widths: Vec<Object> = (32..127u8).map(|c| Object::Integer(helv_width(c as char) as i64)).collect();
        let f2 = doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding",
            "FirstChar" => 32, "LastChar" => 126, "Widths" => widths,
        });
        let resources = doc.add_object(dictionary! { "Font" => dictionary! { "F1" => f1, "F2" => f2 } });
        let two = |s: &str, page: usize| -> Vec<u8> {
            let mut out = Vec::new();
            for (k, ch) in s.chars().enumerate() {
                out.extend_from_slice(&(ch as u16).to_be_bytes());
                // a letter of the CJK part after each word
                if ch == ' ' {
                    out.extend_from_slice(&(0x0100 + ((page * 7 + k) % 3000) as u16).to_be_bytes());
                }
            }
            out
        };
        let mut kids = Vec::new();
        for p in 0..pages {
            let mut ops =
                vec![Operation::new("BT", vec![]), Operation::new("Tf", vec!["F1".into(), 11.into()]), Operation::new("Td", vec![50.into(), 790.into()])];
            for line in 0..40 {
                if line > 0 {
                    ops.push(Operation::new("Td", vec![0.into(), (-18).into()]));
                }
                let s = format!("Page {} line {} of the shared font test", p + 1, line + 1);
                ops.push(Operation::new("Tj", vec![Object::String(two(&s, p + line), StringFormat::Hexadecimal)]));
            }
            ops.push(Operation::new("Tf", vec!["F2".into(), 9.into()]));
            ops.push(Operation::new("Td", vec![0.into(), (-24).into()]));
            ops.push(Operation::new("Tj", vec![Object::string_literal(format!("Footer of page {}", p + 1))]));
            ops.push(Operation::new("ET", vec![]));
            let content = doc.add_object(Stream::new(dictionary! {}, Content { operations: ops }.encode().unwrap()));
            kids.push(Object::Reference(doc.add_object(dictionary! { "Type" => "Page", "Parent" => pages_id, "Contents" => content })));
        }
        let n = kids.len() as i64;
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => kids, "Count" => n, "Resources" => resources,
                "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            }),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog);
        Document::load_mem(&to_bytes(&doc, None).unwrap()).unwrap()
    }

    /// A fingerprint of every character and every box (their exact bits), page after page.
    fn digest(pages: &[PageText]) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let mut eat = |bytes: &[u8]| {
            for b in bytes {
                h = (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
            }
        };
        for t in pages {
            for (c, b) in t.chars.iter().zip(&t.boxes) {
                eat(&u32::from(*c).to_le_bytes());
                for v in b {
                    eat(&v.to_bits().to_le_bytes());
                }
            }
            eat(b"|page|");
        }
        h
    }

    /// G: a font shared by every page is read once per document, not once per page (its /W table walked and its
    /// ToUnicode table parsed again for each of 500 pages). Prints the time and a fingerprint of the text found,
    /// which must stay the same.
    #[test]
    fn a_font_shared_by_every_page_is_read_once() {
        let doc = shared_fonts_doc(500);
        FONTS_READ.with(|n| n.set(0));
        let t0 = std::time::Instant::now();
        let texts = all(&doc);
        let ms = t0.elapsed().as_millis();
        let read = FONTS_READ.with(std::cell::Cell::get);
        let chars: usize = texts.iter().map(|t| t.chars.len()).sum();
        println!("500 pages: {ms} ms, fonts read {read}, characters {chars}, fingerprint {:016x}", digest(&texts));
        assert_eq!(texts.len(), 500);
        // the CJK letters drawn after each word come out too; without them, the words of the page
        let latin: String = texts[499].string().chars().filter(|c| *c < '\u{4E00}').collect();
        assert!(latin.starts_with("Page 500 line 1 of the shared font test\n"), "{}", latin.lines().next().unwrap_or(""));
        assert!(texts[0].string().chars().any(|c| ('\u{4E00}'..'\u{5A00}').contains(&c)));
        assert!(texts[0].string().ends_with("Footer of page 1"));
        // the other documents of the tests: their fingerprints too
        for (name, d) in
            [("sample", sample(&["Hello World\nsecond line here", "nothing"])), ("report", crate::samples::report()), ("form", crate::samples::form())]
        {
            let d = Document::load_mem(&to_bytes(&d, None).unwrap()).unwrap();
            println!("{name}: fingerprint {:016x}", digest(&all(&d)));
        }
        assert_eq!(read, 2, "two fonts in the whole document, read {read} times");
    }

    #[test]
    fn matrices() {
        let m = mul(&[1.0, 0.0, 0.0, 1.0, 10.0, 0.0], &[2.0, 0.0, 0.0, 2.0, 0.0, 5.0]);
        assert_eq!(apply(&m, 1.0, 1.0), (22.0, 7.0));
    }
}
