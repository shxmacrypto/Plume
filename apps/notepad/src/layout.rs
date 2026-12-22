//! Where characters go on screen: their widths, tab stops, and how a line is cut into rows when the text wraps.
//! Widths come from DirectWrite (each character measured once per font and size); tests use fixed widths.
//!
//! In most rows a character's place is the sum of the widths before it. Not in Arabic or Hebrew (right to left, letters
//! that join), nor with accents typed apart or joined emoji: such a row ([`complex`]) is laid out whole by DirectWrite,
//! which then says where its characters are ([`Shaped`]).

use std::{cell::RefCell, collections::HashMap, rc::Rc};
use windows::{
    Win32::Graphics::DirectWrite::{
        DWRITE_CLUSTER_METRICS, DWRITE_FONT_FEATURE, DWRITE_FONT_FEATURE_TAG_CONTEXTUAL_ALTERNATES, DWRITE_FONT_FEATURE_TAG_KERNING,
        DWRITE_FONT_FEATURE_TAG_REQUIRED_LIGATURES, DWRITE_FONT_FEATURE_TAG_STANDARD_LIGATURES, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
        DWRITE_FONT_WEIGHT_NORMAL, DWRITE_HIT_TEST_METRICS, DWRITE_LINE_METRICS, DWRITE_LINE_SPACING_METHOD_UNIFORM, DWRITE_TEXT_METRICS,
        DWRITE_WORD_WRAPPING_NO_WRAP, IDWriteFactory, IDWriteFontCollection, IDWriteTextFormat, IDWriteTextLayout, IDWriteTypography,
    },
    core::{BOOL, HSTRING},
};

/// Spaces per tab stop.
pub const TAB: f32 = 4.0;

/// What is drawn for a character: control characters get their visible picture (␀, ␛…).
pub fn shown(c: char) -> char {
    match c {
        '\u{0}'..='\u{8}' | '\u{b}'..='\u{1f}' | '\n' => char::from_u32(0x2400 + c as u32).unwrap_or('?'),
        '\u{7f}' => '\u{2421}',
        _ => c,
    }
}

/// Characters drawn two cells wide in a fixed-width font (CJK, emoji, full-width forms).
pub fn is_wide(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x115F | 0x2E80..=0x303E | 0x3041..=0x33FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xA000..=0xA4CF
        | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x1F300..=0x1F64F
        | 0x1F900..=0x1F9FF | 0x20000..=0x3FFFD)
}

/// A row DirectWrite must lay out whole: its characters join, combine, or go from right to left.
pub fn complex(s: &str) -> bool {
    !s.is_ascii()
        && s.chars().any(|c| {
            matches!(c as u32,
                0x300..=0x36F | 0x483..=0x489 | 0x590..=0x109F | 0x1100..=0x11FF | 0x135D..=0x135F | 0x1700..=0x18AF
                | 0x1900..=0x1CFF | 0x1DC0..=0x1DFF | 0x200C..=0x200F | 0x202A..=0x202E | 0x2060..=0x2069 | 0x20D0..=0x20FF
                | 0x302A..=0x302F | 0x3099..=0x309A | 0xA66F..=0xA69F | 0xA800..=0xABFF | 0xD7B0..=0xD7FF | 0xFB1D..=0xFDFF
                | 0xFE00..=0xFE0F | 0xFE20..=0xFE2F | 0xFE70..=0xFEFC | 0x10800..=0x11FFF | 0x1E800..=0x1EFFF
                | 0x1F1E6..=0x1F1FF | 0x1F3FB..=0x1F3FF | 0xE0000..=0xE0FFF)
        })
}

/// A longer row (without word wrap) is not laid out whole: its characters are placed one by one.
const SHAPED_MAX: usize = 20_000;

/// A row laid out by DirectWrite. Positions are bytes of the row.
pub struct Shaped {
    pub layout: IDWriteTextLayout,
    /// The byte each UTF-16 unit belongs to, then the length of the row.
    bytes: Vec<usize>,
}

impl Shaped {
    fn unit(&self, col: usize) -> usize {
        self.bytes.partition_point(|&b| b < col)
    }

    /// Where the caret goes before the character at `col` (at the end: after the last one, on its left when it is read
    /// from right to left).
    fn x_at(&self, col: usize) -> f32 {
        let n = self.bytes.len() - 1;
        if n == 0 {
            return 0.0;
        }
        let u = self.unit(col);
        let (at, after) = if u >= n { (n - 1, true) } else { (u, false) };
        let (mut x, mut y, mut m) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
        unsafe {
            let _ = self.layout.HitTestTextPosition(at as u32, after, &mut x, &mut y, &mut m);
        }
        x
    }

    fn col_at(&self, x: f32) -> usize {
        let (mut after, mut inside, mut m) = (BOOL(0), BOOL(0), DWRITE_HIT_TEST_METRICS::default());
        unsafe {
            let _ = self.layout.HitTestPoint(x, 1.0, &mut after, &mut inside, &mut m);
        }
        let u = m.textPosition as usize + if after.as_bool() { m.length as usize } else { 0 };
        self.bytes[u.min(self.bytes.len() - 1)]
    }

    /// The pieces of the row (left, right) that `a..b` covers: several when it mixes the two directions.
    fn spans(&self, a: usize, b: usize) -> Vec<(f32, f32)> {
        let (ua, ub) = (self.unit(a) as u32, self.unit(b) as u32);
        if ua >= ub {
            return Vec::new();
        }
        let mut m = vec![DWRITE_HIT_TEST_METRICS::default(); 16];
        let mut n = 0u32;
        unsafe {
            if self.layout.HitTestTextRange(ua, ub - ua, 0.0, 0.0, Some(&mut m), &mut n).is_err() {
                m = vec![DWRITE_HIT_TEST_METRICS::default(); n as usize];
                if self.layout.HitTestTextRange(ua, ub - ua, 0.0, 0.0, Some(&mut m), &mut n).is_err() {
                    return Vec::new();
                }
            }
        }
        let mut out: Vec<(f32, f32)> = m.iter().take(n as usize).filter(|m| m.width > 0.0).map(|m| (m.left, m.left + m.width)).collect();
        // (pieces side by side are one: no seam between two half-transparent rectangles)
        out.sort_by(|a, b| a.0.total_cmp(&b.0));
        out.dedup_by(|next, last| {
            let joined = next.0 <= last.1 + 0.5;
            if joined {
                last.1 = last.1.max(next.1);
            }
            joined
        });
        out
    }
}

/// The font and size of a text area, and the width of every character met so far.
pub struct Measure {
    pub family: String,
    pub size: f32,
    /// Height of a row.
    pub line_h: f32,
    /// Where the text of a row starts below the top of the row.
    pub text_y: f32,
    pub tab_w: f32,
    ascii: [f32; 128],
    others: RefCell<HashMap<char, f32>>,
    /// The rows laid out whole that were asked for last.
    shaped: RefCell<HashMap<String, Rc<Shaped>>>,
    /// Height of a line of the font alone, and where its letters stand in it.
    natural: (f32, f32),
    pub dw: Option<IDWriteFactory>,
    pub format: Option<IDWriteTextFormat>,
    pub typography: Option<IDWriteTypography>,
}

impl Measure {
    /// Fixed widths, for tests: every character `w` wide (wide ones twice).
    pub fn fixed(w: f32) -> Measure {
        Measure {
            family: String::new(),
            size: w / 0.6,
            line_h: (w / 0.6 * 1.45).ceil(),
            text_y: 0.0,
            tab_w: w * TAB,
            ascii: [w; 128],
            others: RefCell::new(HashMap::new()),
            shaped: RefCell::new(HashMap::new()),
            natural: (0.0, 0.0),
            dw: None,
            format: None,
            typography: None,
        }
    }

    /// `fonts` : où trouver `family` (les polices livrées avec l'app, voir `Gfx::fonts_for`), `None` pour celles de Windows.
    pub fn new(dw: &IDWriteFactory, fonts: Option<&IDWriteFontCollection>, family: &str, size: f32) -> Measure {
        let mut m = Measure::fixed(size * 0.6);
        m.family = family.to_string();
        m.size = size;
        unsafe {
            let Ok(f) = dw.CreateTextFormat(
                &HSTRING::from(family),
                fonts,
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                &HSTRING::from("en-us"),
            ) else {
                return m;
            };
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            m.dw = Some(dw.clone());
            m.format = Some(f);
            // no kerning or ligatures: each character keeps its own width, so the caret falls where it should
            if let Ok(t) = dw.CreateTypography() {
                for tag in [
                    DWRITE_FONT_FEATURE_TAG_KERNING,
                    DWRITE_FONT_FEATURE_TAG_STANDARD_LIGATURES,
                    DWRITE_FONT_FEATURE_TAG_REQUIRED_LIGATURES,
                    DWRITE_FONT_FEATURE_TAG_CONTEXTUAL_ALTERNATES,
                ] {
                    let _ = t.AddFontFeature(DWRITE_FONT_FEATURE { nameTag: tag, parameter: 0 });
                }
                m.typography = Some(t);
            }
        }
        // the row: a little air above and below the font's own height
        let natural = m.measure_str("Ag").1;
        m.natural = (natural, m.baseline().unwrap_or(natural * 0.8));
        m.line_h = (natural * 1.18).max(size * 1.3).ceil();
        m.text_y = ((m.line_h - natural) / 2.0).floor();
        for i in 32..127u8 {
            m.ascii[i as usize] = m.measure_str(&(i as char).to_string()).0;
        }
        let space = m.ascii[32];
        for i in (0..32).chain(127..128) {
            m.ascii[i] = m.measure_str(&shown(char::from(i as u8)).to_string()).0.max(space);
        }
        m.tab_w = space * TAB;
        m
    }

    fn baseline(&self) -> Option<f32> {
        let w: Vec<u16> = "Ag".encode_utf16().collect();
        let mut m = [DWRITE_LINE_METRICS::default()];
        let mut n = 0;
        unsafe {
            let l = self.dw.as_ref()?.CreateTextLayout(&w, self.format.as_ref()?, 10_000.0, 1_000.0).ok()?;
            l.GetLineMetrics(Some(&mut m), &mut n).ok()?;
        }
        Some(m[0].baseline)
    }

    /// The row laid out whole by DirectWrite, if its characters cannot be placed one by one.
    pub fn shaped(&self, row: &str) -> Option<Rc<Shaped>> {
        if row.len() > SHAPED_MAX || !complex(row) {
            return None;
        }
        if let Some(s) = self.shaped.borrow().get(row) {
            return Some(s.clone());
        }
        let (dw, f) = (self.dw.as_ref()?, self.format.as_ref()?);
        let (mut units, mut bytes) = (Vec::with_capacity(row.len()), Vec::with_capacity(row.len() + 1));
        for (i, c) in row.char_indices() {
            let mut b = [0u16; 2];
            // (a picture takes the place of a control character, one unit for one)
            for &u in (if c == '\t' { c } else { shown(c) }).encode_utf16(&mut b).iter() {
                units.push(u);
                bytes.push(i);
            }
        }
        bytes.push(row.len());
        let layout = unsafe {
            let l = dw.CreateTextLayout(&units, f, 1_000_000.0, self.line_h).ok()?;
            let _ = l.SetIncrementalTabStop(self.tab_w);
            // (another font's height, for Arabic or emoji, must not move the row)
            let _ = l.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, self.natural.0, self.natural.1);
            l
        };
        let s = Rc::new(Shaped { layout, bytes });
        let mut all = self.shaped.borrow_mut();
        if all.len() > 256 {
            all.clear();
        }
        all.insert(row.to_string(), s.clone());
        Some(s)
    }

    /// Widths measured on another device (a printer): `w` gives the width of a character in its units. Every
    /// character of `text` is measured once here, so that `wrap` cuts the rows as that device will draw them.
    pub fn with_widths(text: &str, w: impl Fn(char) -> f32) -> Measure {
        let mut m = Measure::fixed(w('M'));
        for i in 32..127u8 {
            m.ascii[i as usize] = w(i as char);
        }
        let space = m.ascii[32];
        for i in (0..32).chain(127..128) {
            m.ascii[i] = w(shown(char::from(i as u8))).max(space);
        }
        m.tab_w = space * TAB;
        {
            let mut others = m.others.borrow_mut();
            for c in text.chars() {
                if !c.is_ascii() && !others.contains_key(&c) {
                    others.insert(c, w(shown(c)));
                }
            }
        }
        m
    }

    /// (width, height) of a short text in this font.
    fn measure_str(&self, s: &str) -> (f32, f32) {
        let (Some(dw), Some(f)) = (&self.dw, &self.format) else { return (self.size * 0.6 * s.chars().count() as f32, self.line_h) };
        let w: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let mut m = DWRITE_TEXT_METRICS::default();
            match dw.CreateTextLayout(&w, f, 10_000.0, 1_000.0) {
                Ok(l) => {
                    if let Some(t) = &self.typography {
                        let _ = l.SetTypography(t, windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_RANGE { startPosition: 0, length: w.len() as u32 });
                    }
                    if l.GetMetrics(&mut m).is_ok() {
                        return (m.widthIncludingTrailingWhitespace, m.height);
                    }
                    (self.size * 0.6, self.line_h)
                }
                Err(_) => (self.size * 0.6, self.line_h),
            }
        }
    }

    /// The width of a character (not a tab).
    pub fn adv(&self, c: char) -> f32 {
        if (c as u32) < 128 {
            return self.ascii[c as usize];
        }
        if let Some(w) = self.others.borrow().get(&c) {
            return *w;
        }
        let w = if self.dw.is_some() {
            self.measure_str(&shown(c).to_string()).0
        } else if is_wide(c) {
            self.ascii[b'M' as usize] * 2.0
        } else if matches!(c as u32, 0x300..=0x36F) {
            0.0
        } else {
            self.ascii[b'M' as usize]
        };
        self.others.borrow_mut().insert(c, w);
        w
    }

    /// The width of a character at `x` from the start of its row (tabs go to the next stop).
    pub fn w_at(&self, c: char, x: f32) -> f32 {
        if c == '\t' { ((x / self.tab_w).floor() + 1.0) * self.tab_w - x } else { self.adv(c) }
    }

    /// The width of a row.
    pub fn width(&self, s: &str) -> f32 {
        if let Some(r) = self.shaped(s) {
            let mut m = DWRITE_TEXT_METRICS::default();
            unsafe {
                let _ = r.layout.GetMetrics(&mut m);
            }
            return m.widthIncludingTrailingWhitespace;
        }
        self.sum(s)
    }

    /// Where the caret goes in a row, before the character at byte `col`.
    pub fn x_at(&self, row: &str, col: usize) -> f32 {
        self.shaped(row).map_or_else(|| self.sum(&row[..col]), |r| r.x_at(col))
    }

    /// The pieces of a row (left, right) its bytes `a..b` cover, one but in a row that mixes two directions.
    pub fn spans(&self, row: &str, a: usize, b: usize) -> Vec<(f32, f32)> {
        match self.shaped(row) {
            Some(r) => r.spans(a, b),
            None if a < b => vec![(self.sum(&row[..a]), self.sum(&row[..b]))],
            None => Vec::new(),
        }
    }

    /// The width of a piece of a row (starting at the row's start), its characters one by one.
    fn sum(&self, s: &str) -> f32 {
        let mut x = 0.0;
        for c in s.chars() {
            x += self.w_at(c, x);
        }
        x
    }

    /// The byte in `s` nearest to `x` (from the start of the row).
    pub fn col_at(&self, s: &str, x: f32) -> usize {
        if let Some(r) = self.shaped(s) {
            return r.col_at(x);
        }
        let mut cur = 0.0;
        for (i, c) in s.char_indices() {
            let w = self.w_at(c, cur);
            if x < cur + w / 2.0 {
                return i;
            }
            cur += w;
        }
        s.len()
    }

    /// Where the rows of a line start (byte offsets, the first is 0), cut at the last space that fits in `width`.
    pub fn wrap(&self, line: &str, width: f32) -> Vec<usize> {
        let mut rows = vec![0];
        if width <= 0.0 || line.len() < 2 {
            return rows;
        }
        // short ASCII lines that surely fit: no work
        if line.is_ascii() && !line.contains('\t') && line.len() as f32 * self.ascii[b'W' as usize].max(self.ascii[b'm' as usize]) <= width {
            return rows;
        }
        if let Some(s) = self.shaped(line) {
            self.wrap_shaped(line, &s, width, &mut rows);
            return rows;
        }
        let mut start = 0;
        let mut x = 0.0;
        let mut brk: Option<usize> = None;
        for (i, c) in line.char_indices() {
            let w = self.w_at(c, x);
            // spaces may hang past the edge; anything else goes to the next row
            if x + w > width && i > start && c != ' ' && c != '\t' {
                let at = match brk {
                    Some(b) if b > start && b <= i => b,
                    _ => i,
                };
                rows.push(at);
                start = at;
                brk = None;
                x = self.sum(&line[at..i]);
            }
            x += self.w_at(c, x);
            if c == ' ' || c == '\t' || c == '-' || is_wide(c) {
                brk = Some(i + c.len_utf8());
            }
        }
        rows
    }

    /// The same for a line laid out by DirectWrite: cut where it says a line can be, never inside a joined character.
    fn wrap_shaped(&self, line: &str, s: &Shaped, width: f32, rows: &mut Vec<usize>) {
        let mut m = vec![DWRITE_CLUSTER_METRICS::default(); s.bytes.len()];
        let mut n = 0u32;
        unsafe {
            if s.layout.GetClusterMetrics(Some(&mut m), &mut n).is_err() {
                return;
            }
        }
        m.truncate(n as usize);
        let mut firsts = Vec::with_capacity(m.len());
        let mut unit = 0;
        for c in &m {
            firsts.push(unit);
            unit += c.length as usize;
        }
        // (a tab goes to the next stop of its own row)
        let is_tab = |i: usize| line.as_bytes().get(s.bytes[firsts[i]]) == Some(&b'\t');
        // (what DWRITE_CLUSTER_METRICS says in bits: 0, a line can be cut after; 1, a space)
        let step = |i: usize, x: f32| if is_tab(i) { ((x / self.tab_w).floor() + 1.0) * self.tab_w - x } else { m[i].width };
        let (mut start, mut x, mut cut) = (0, 0.0, None);
        for (i, c) in m.iter().enumerate() {
            if x + step(i, x) > width && i > start && c._bitfield & 2 == 0 {
                let at = cut.filter(|&k| k > start).unwrap_or(i);
                rows.push(s.bytes[firsts[at]]);
                (start, cut) = (at, None);
                x = (at..i).fold(0.0, |x, k| x + step(k, x));
            }
            x += step(i, x);
            if c._bitfield & 1 != 0 {
                cut = Some(i + 1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_and_tabs() {
        let m = Measure::fixed(10.0);
        assert_eq!(m.width("abc"), 30.0);
        assert_eq!(m.width("\tx"), 50.0);
        assert_eq!(m.width("ab\tx"), 50.0);
        assert_eq!(m.width("abcd\tx"), 90.0);
        assert_eq!(m.width("中a"), 30.0);
        assert_eq!(m.col_at("abcd", 14.0), 1);
        assert_eq!(m.col_at("abcd", 16.0), 2);
        assert_eq!(m.col_at("abcd", 999.0), 4);
        assert_eq!(m.col_at("é", 6.0), 2);
    }

    /// A real font: what only DirectWrite knows (letters that join, right to left) must be right.
    fn real(size: f32) -> Measure {
        use windows::Win32::Graphics::DirectWrite::{DWRITE_FACTORY_TYPE_ISOLATED, DWriteCreateFactory};
        let dw: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED) }.unwrap();
        Measure::new(&dw, None, "Consolas", size)
    }

    #[test]
    fn arabic_and_hebrew_are_where_they_are_drawn() {
        let m = real(16.0);
        let one_by_one = |s: &str| s.chars().map(|c| m.adv(c)).sum::<f32>();
        for word in ["\u{627}\u{644}\u{633}\u{644}\u{627}\u{645}", "\u{5E9}\u{5DC}\u{5D5}\u{5DD}"] {
            // from right to left: the start is on the right, the end on the left
            assert!((m.x_at(word, 0) - m.width(word)).abs() < 1.0 && m.x_at(word, word.len()).abs() < 1.0, "{word}");
            let xs: Vec<f32> = word.char_indices().map(|(i, _)| m.x_at(word, i)).collect();
            assert!(xs.windows(2).all(|w| w[1] <= w[0]), "{word}: {xs:?}");
            // between two words read from left to right
            let row = format!("abc {word} def");
            let (a, b) = (4, 4 + word.len());
            let sp = m.spans(&row, a, b);
            assert_eq!(sp.len(), 1, "{sp:?}");
            let before = one_by_one("abc ");
            assert!((sp[0].0 - before).abs() < 1.0 && (sp[0].1 - before - m.width(word)).abs() < 1.0, "{sp:?}");
            // a click in the first third of the word is near its end
            let c = m.col_at(&row, sp[0].0 + 2.0);
            assert!(c > a + word.len() / 2 && c <= b, "{c}");
            assert_eq!(m.col_at(&row, m.width(&row) + 50.0), row.len());
            assert_eq!(m.col_at(&row, -5.0), 0);
            // half of the word and what is before it: two pieces
            assert_eq!(m.spans(&row, 0, a + 4).len(), 2);
        }
        // joined letters are narrower than each alone: positions summed one by one were off
        let salam = "\u{627}\u{644}\u{633}\u{644}\u{627}\u{645}";
        assert!(m.width(salam) < one_by_one(salam) - 4.0, "{} {}", m.width(salam), one_by_one(salam));
    }

    #[test]
    fn joined_emoji_and_accents_are_one_character() {
        let m = real(16.0);
        let row = "ab\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467} e\u{301}x";
        assert!(m.x_at(row, 2) > 0.0 && m.x_at(row, row.len()) > m.x_at(row, 20));
        assert!((m.x_at("e\u{301}x", 3) - m.adv('e')).abs() < 1.0, "the accent takes room of its own");
        // the tab stops are those of the other rows
        assert!((m.x_at("e\u{301}\tx", 4) - m.tab_w).abs() < 0.6);
        assert!((m.width("e\u{301}bc") - m.width("ebc")).abs() < 1.0);
        for plain in ["plain", "caf\u{e9} \u{4e2d}\u{6587} \u{20ac}", "\u{1F600}"] {
            assert!(!complex(plain), "{plain}");
        }
    }

    #[test]
    fn rows_of_arabic_are_cut_between_words() {
        let m = real(16.0);
        let line = "\u{627}\u{644}\u{633}\u{644}\u{627}\u{645} \u{639}\u{644}\u{64A}\u{643}\u{645} ".repeat(12);
        let rows = m.wrap(&line, 200.0);
        assert!(rows.len() > 3);
        for (i, &s) in rows.iter().enumerate() {
            let row = &line[s..rows.get(i + 1).copied().unwrap_or(line.len())];
            assert!(m.width(row.trim_end()) <= 201.0, "{}", m.width(row));
            assert!(s == 0 || line[..s].ends_with(' '), "cut inside a word");
        }
        // a family is not cut in two
        let family = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}";
        if m.width(family) < m.adv('\u{1F468}') * 1.5 {
            let line = family.repeat(20);
            assert!(m.wrap(&line, 100.0).iter().all(|r| r % family.len() == 0));
        }
    }

    #[test]
    fn wrap_at_spaces() {
        let m = Measure::fixed(10.0);
        // 10 characters per row
        assert_eq!(m.wrap("short", 100.0), vec![0]);
        assert_eq!(m.wrap("hello world again", 100.0), vec![0, 6, 12]);
        // no space: cut anywhere
        assert_eq!(m.wrap("abcdefghijklmnopqrstuvwxyz", 100.0), vec![0, 10, 20]);
        // spaces hang at the end of a row
        assert_eq!(m.wrap("abcdefghij     klm", 100.0), vec![0, 15]);
        assert_eq!(m.wrap("x", 0.0), vec![0]);
        // every row fits
        let line = "the quick brown fox jumps over the lazy dog ".repeat(5);
        let rows = m.wrap(&line, 120.0);
        for w in rows.windows(2) {
            assert!(m.width(line[w[0]..w[1]].trim_end()) <= 120.0);
        }
    }
}
