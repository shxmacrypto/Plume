//! Writing text into an appearance. Latin text uses Helvetica, which every reader has. Any other text (Polish,
//! Turkish, Greek, Japanese, Chinese, emoji…) is laid out by DirectWrite, as the window shows it, and written with a
//! subset of the Windows fonts it chose, embedded in the file (CIDFontType2, Identity-H) with a /ToUnicode table: it
//! shows the same everywhere, prints, and can be searched and copied. A font whose licence forbids embedding, or
//! without TrueType outlines, gives its letters as drawings instead.

use crate::edit::{Res, latin, op, op_o, real, winansi, wrap};
use lopdf::{Dictionary, Document, Object, Stream, StringFormat, content::Operation, dictionary};
use std::{
    cell::{OnceCell, RefCell},
    collections::HashMap,
    rc::Rc,
};
use windows::{
    Win32::Graphics::{
        Direct2D::Common::{
            D2D1_BEZIER_SEGMENT, D2D1_FIGURE_BEGIN, D2D1_FIGURE_END, D2D1_FILL_MODE, D2D1_PATH_SEGMENT, ID2D1SimplifiedGeometrySink,
            ID2D1SimplifiedGeometrySink_Impl,
        },
        DirectWrite::{
            DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_GLYPH_OFFSET, DWRITE_GLYPH_RUN,
            DWRITE_GLYPH_RUN_DESCRIPTION, DWRITE_LINE_SPACING_METHOD_UNIFORM, DWRITE_MATRIX, DWRITE_MEASURING_MODE, DWRITE_STRIKETHROUGH, DWRITE_TEXT_METRICS,
            DWRITE_UNDERLINE, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteFontFace,
            IDWriteInlineObject, IDWritePixelSnapping_Impl, IDWriteTextLayout, IDWriteTextRenderer, IDWriteTextRenderer_Impl,
        },
    },
    core::{BOOL, HSTRING, IUnknown, Ref, implement, w},
};
use windows_numerics::Vector2;

/// The height of the first line above its baseline, in font sizes (the same for both ways of writing).
pub const ASCENT: f32 = 0.9;

/// The language the letters shared by Chinese, Japanese and Korean are drawn for: what the text itself shows, else
/// the interface's.
pub fn locale_of(text: &str) -> &'static str {
    use plume_ui::lang::{Lang, current};
    let has = |r: std::ops::RangeInclusive<u32>| text.chars().any(|c| r.contains(&(c as u32)));
    if has(0x3040..=0x30ff) {
        "ja-JP"
    } else if has(0xac00..=0xd7af) {
        "ko-KR"
    } else {
        match current() {
            Lang::Ja => "ja-JP",
            _ if has(0x3400..=0x9fff) => "zh-CN",
            _ => "en-US",
        }
    }
}

fn factory() -> Res<IDWriteFactory> {
    thread_local! { static FACTORY: OnceCell<Option<IDWriteFactory>> = const { OnceCell::new() }; }
    FACTORY.with(|f| f.get_or_init(|| unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok() }).clone()).ok_or_else(|| "DirectWrite".to_string())
}

/// `text` as DirectWrite sets it: lines `lead` apart, cut at `width` (None: never), the first baseline at `ASCENT`.
pub fn layout(text: &str, width: Option<f32>, size: f32, lead: f32) -> windows::core::Result<IDWriteTextLayout> {
    let dw = factory().map_err(|_| windows::core::Error::empty())?;
    unsafe {
        let f = dw.CreateTextFormat(
            w!("Arial"),
            None,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            &HSTRING::from(locale_of(text)),
        )?;
        f.SetWordWrapping(if width.is_some() { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP })?;
        f.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, lead, size * ASCENT)?;
        let units: Vec<u16> = text.encode_utf16().collect();
        dw.CreateTextLayout(&units, &f, width.unwrap_or(1e6).max(1.0), 1e6)
    }
}

/// How many lines `text` takes in `width` points, as [`Pen::text`] writes it.
pub fn line_count(text: &str, width: f32, size: f32) -> usize {
    if latin(text) {
        return wrap(text, width, size).len();
    }
    let mut m = DWRITE_TEXT_METRICS::default();
    let known = layout(text, Some(width), size, size * 1.2).and_then(|l| unsafe { l.GetMetrics(&mut m) }).is_ok();
    if known { m.lineCount.max(1) as usize } else { text.lines().count().max(1) }
}

/// A piece of a line in one font, as DirectWrite places it (y down).
struct Run {
    face: IDWriteFontFace,
    size: f32,
    /// (glyph, x, y, the text it stands for)
    glyphs: Vec<(u16, f32, f32, String)>,
}

#[implement(IDWriteTextRenderer)]
struct Collector {
    runs: Rc<RefCell<Vec<Run>>>,
}

impl IDWritePixelSnapping_Impl for Collector_Impl {
    fn IsPixelSnappingDisabled(&self, _: *const core::ffi::c_void) -> windows::core::Result<BOOL> {
        Ok(true.into())
    }
    fn GetCurrentTransform(&self, _: *const core::ffi::c_void, m: *mut DWRITE_MATRIX) -> windows::core::Result<()> {
        // SAFETY: DirectWrite gives a place for the matrix.
        unsafe { *m = DWRITE_MATRIX { m11: 1.0, m22: 1.0, ..Default::default() } };
        Ok(())
    }
    fn GetPixelsPerDip(&self, _: *const core::ffi::c_void) -> windows::core::Result<f32> {
        Ok(1.0)
    }
}

/// The slice DirectWrite points to; nothing when it gives none.
///
/// SAFETY: `p` is null or holds `n` items for as long as the slice is used.
unsafe fn slice<'a, T>(p: *const T, n: usize) -> &'a [T] {
    if p.is_null() || n == 0 { &[] } else { unsafe { std::slice::from_raw_parts(p, n) } }
}

impl IDWriteTextRenderer_Impl for Collector_Impl {
    fn DrawGlyphRun(
        &self,
        _: *const core::ffi::c_void,
        x: f32,
        y: f32,
        _: DWRITE_MEASURING_MODE,
        run: *const DWRITE_GLYPH_RUN,
        words: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        _: Ref<'_, IUnknown>,
    ) -> windows::core::Result<()> {
        // SAFETY: both are valid during the call, with as many items as they say.
        unsafe {
            let run = &*run;
            let Some(face) = run.fontFace.as_ref() else { return Ok(()) };
            let n = run.glyphCount as usize;
            let (ids, adv) = (slice(run.glyphIndices, n), slice(run.glyphAdvances, n));
            let off: &[DWRITE_GLYPH_OFFSET] = slice(run.glyphOffsets, n);
            // the characters each glyph stands for: those of its group go to the group's first glyph
            let mut texts: Vec<Vec<u16>> = vec![Vec::new(); n];
            if let Some(d) = words.as_ref() {
                let len = d.stringLength as usize;
                for (&unit, &g) in slice(d.string.0, len).iter().zip(slice(d.clusterMap, len)) {
                    if let Some(t) = texts.get_mut(g as usize) {
                        t.push(unit);
                    }
                }
            }
            let rtl = run.bidiLevel % 2 == 1;
            let mut pen = x;
            let mut glyphs = Vec::with_capacity(n);
            for (k, &id) in ids.iter().enumerate() {
                let a = adv.get(k).copied().unwrap_or(0.0);
                let o = off.get(k).copied().unwrap_or_default();
                if rtl {
                    pen -= a;
                }
                let gx = if rtl { pen - o.advanceOffset } else { pen + o.advanceOffset };
                glyphs.push((id, gx, y - o.ascenderOffset, String::from_utf16_lossy(&texts[k])));
                if !rtl {
                    pen += a;
                }
            }
            if rtl {
                glyphs.reverse();
            }
            self.runs.borrow_mut().push(Run { face: face.clone(), size: run.fontEmSize, glyphs });
        }
        Ok(())
    }
    fn DrawUnderline(&self, _: *const core::ffi::c_void, _: f32, _: f32, _: *const DWRITE_UNDERLINE, _: Ref<'_, IUnknown>) -> windows::core::Result<()> {
        Ok(())
    }
    fn DrawStrikethrough(
        &self,
        _: *const core::ffi::c_void,
        _: f32,
        _: f32,
        _: *const DWRITE_STRIKETHROUGH,
        _: Ref<'_, IUnknown>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
    fn DrawInlineObject(
        &self,
        _: *const core::ffi::c_void,
        _: f32,
        _: f32,
        _: Ref<'_, IDWriteInlineObject>,
        _: BOOL,
        _: BOOL,
        _: Ref<'_, IUnknown>,
    ) -> windows::core::Result<()> {
        Ok(())
    }
}

/// The outline of glyphs as path operators, moved to (x, y) and turned y up.
#[implement(ID2D1SimplifiedGeometrySink)]
struct Outline {
    ops: Rc<RefCell<Vec<Operation>>>,
    at: (f32, f32),
}

impl Outline_Impl {
    fn p(&self, v: &Vector2) -> [f32; 2] {
        [self.at.0 + v.X, self.at.1 - v.Y]
    }
}

impl ID2D1SimplifiedGeometrySink_Impl for Outline_Impl {
    fn SetFillMode(&self, _: D2D1_FILL_MODE) {}
    fn SetSegmentFlags(&self, _: D2D1_PATH_SEGMENT) {}
    fn BeginFigure(&self, start: &Vector2, _: D2D1_FIGURE_BEGIN) {
        self.ops.borrow_mut().push(op("m", &self.p(start)));
    }
    fn AddLines(&self, points: *const Vector2, n: u32) {
        // SAFETY: DirectWrite gives `n` points.
        for v in unsafe { slice(points, n as usize) } {
            self.ops.borrow_mut().push(op("l", &self.p(v)));
        }
    }
    fn AddBeziers(&self, curves: *const D2D1_BEZIER_SEGMENT, n: u32) {
        // SAFETY: DirectWrite gives `n` curves.
        for b in unsafe { slice(curves, n as usize) } {
            let v = |p: &windows_numerics::Vector2| self.p(p);
            let (a, b, c) = (v(&b.point1), v(&b.point2), v(&b.point3));
            self.ops.borrow_mut().push(op("c", &[a[0], a[1], b[0], b[1], c[0], c[1]]));
        }
    }
    fn EndFigure(&self, _: D2D1_FIGURE_END) {
        self.ops.borrow_mut().push(op("h", &[]));
    }
    fn Close(&self) -> windows::core::Result<()> {
        Ok(())
    }
}

/// A copy of a font's table (None: it has none).
fn table(face: &IDWriteFontFace, tag: &[u8; 4]) -> Option<Vec<u8>> {
    let (mut data, mut size, mut held, mut there) = (std::ptr::null_mut(), 0u32, std::ptr::null_mut(), BOOL(0));
    // SAFETY: the table is valid until it is released; it is copied before.
    unsafe {
        face.TryGetFontTable(u32::from_le_bytes(*tag), &mut data, &mut size, &mut held, &mut there).ok()?;
        let copy = there.as_bool().then(|| slice(data as *const u8, size as usize).to_vec());
        if there.as_bool() {
            face.ReleaseFontTable(held);
        }
        copy
    }
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(*b.get(at..)?.first_chunk()?))
}

fn i16_at(b: &[u8], at: usize) -> Option<i16> {
    u16_at(b, at).map(|v| v as i16)
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(*b.get(at..)?.first_chunk()?))
}

/// The font's PostScript name, from its table of names.
fn post_script_name(names: &[u8]) -> Option<String> {
    let (n, base) = (u16_at(names, 2)? as usize, u16_at(names, 4)? as usize);
    (0..n).find_map(|k| {
        let r = 6 + k * 12;
        let field = |i: usize| u16_at(names, r + i * 2);
        if (field(0)?, field(3)?) != (3, 6) {
            return None;
        }
        let at = base + field(5)? as usize;
        let raw = names.get(at..at + field(4)? as usize)?;
        let s: String = raw.as_chunks::<2>().0.iter().map(|&c| u16::from_be_bytes(c)).filter_map(|u| char::from_u32(u as u32)).collect();
        let s: String = s.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect();
        (!s.is_empty()).then_some(s)
    })
}

/// A font used by the text written.
struct Face {
    name: String,
    face: IDWriteFontFace,
    units: f32,
    /// Its letters go into the file as a font (else as drawings).
    embed: bool,
    /// The number each (glyph, text it stands for) has in the subset, from 1; and the glyphs in that order.
    numbers: HashMap<(u16, String), u16>,
    used: Vec<(u16, String)>,
    widths: Vec<f32>,
    hmtx: Vec<u8>,
    hmtx_n: u16,
}

impl Face {
    fn new(face: &IDWriteFontFace, name: String) -> Face {
        let head = table(face, b"head").unwrap_or_default();
        let (hhea, hmtx) = (table(face, b"hhea").unwrap_or_default(), table(face, b"hmtx").unwrap_or_default());
        // the licence: 2 = no embedding, 0x100 = no subset, 0x200 = pictures only
        let free = table(face, b"OS/2").and_then(|t| u16_at(&t, 8)).is_none_or(|f| f & 0x0300 == 0 && f & 0x000e != 2);
        let outlines = [b"glyf", b"loca", b"maxp"].iter().all(|t| table(face, t).is_some_and(|b| !b.is_empty()));
        Face {
            name,
            face: face.clone(),
            units: u16_at(&head, 18).filter(|u| *u > 0).unwrap_or(1000) as f32,
            embed: free && outlines && !hmtx.is_empty() && head.len() >= 54 && hhea.len() >= 36,
            numbers: HashMap::new(),
            used: Vec::new(),
            widths: Vec::new(),
            hmtx_n: u16_at(&hhea, 34).unwrap_or(0),
            hmtx,
        }
    }

    /// Advance and left bearing of a glyph, in the font's units.
    fn metrics(&self, g: u16) -> (u16, i16) {
        let (g, n) = (g as usize, self.hmtx_n.max(1) as usize);
        if g < n {
            (u16_at(&self.hmtx, g * 4).unwrap_or(0), i16_at(&self.hmtx, g * 4 + 2).unwrap_or(0))
        } else {
            (u16_at(&self.hmtx, (n - 1) * 4).unwrap_or(0), i16_at(&self.hmtx, n * 4 + (g - n) * 2).unwrap_or(0))
        }
    }

    /// The number of a glyph in the subset, and its width (thousandths of the size).
    fn number(&mut self, g: u16, text: &str) -> (u16, f32) {
        if let Some(&n) = self.numbers.get(&(g, text.to_string())) {
            return (n, self.widths[n as usize - 1]);
        }
        self.used.push((g, text.to_string()));
        let n = self.used.len() as u16;
        let w = self.metrics(g).0 as f32 * 1000.0 / self.units;
        self.widths.push(w);
        self.numbers.insert((g, text.to_string()), n);
        (n, w)
    }

    /// A TrueType file with only the glyphs used (numbered as `used`), and the parts composed letters are made of.
    fn subset(&self) -> Option<Vec<u8>> {
        let t = |tag: &[u8; 4]| table(&self.face, tag);
        let (mut head, mut hhea, mut maxp) = (t(b"head")?, t(b"hhea")?, t(b"maxp")?);
        let (loca, glyf) = (t(b"loca")?, t(b"glyf")?);
        let long = i16_at(&head, 50)? != 0;
        let place = |g: usize| if long { u32_at(&loca, g * 4).map(|v| v as usize) } else { u16_at(&loca, g * 2).map(|v| v as usize * 2) };
        let mut order: Vec<u16> = std::iter::once(0).chain(self.used.iter().map(|u| u.0)).collect();
        let mut parts: HashMap<u16, u16> = HashMap::new();
        let (mut glyphs, mut places) = (Vec::new(), vec![0u32]);
        let mut i = 0;
        while i < order.len() {
            let g = order[i] as usize;
            let mut one = glyf.get(place(g)?..place(g + 1)?)?.to_vec();
            if i16_at(&one, 0).is_some_and(|contours| contours < 0) {
                let mut at = 10;
                loop {
                    let (flags, part) = (u16_at(&one, at)?, u16_at(&one, at + 2)?);
                    let new = *parts.entry(part).or_insert_with(|| {
                        order.push(part);
                        (order.len() - 1) as u16
                    });
                    one[at + 2..at + 4].copy_from_slice(&new.to_be_bytes());
                    at += 4 + if flags & 1 != 0 { 4 } else { 2 };
                    at += match flags {
                        f if f & 0x08 != 0 => 2,
                        f if f & 0x40 != 0 => 4,
                        f if f & 0x80 != 0 => 8,
                        _ => 0,
                    };
                    if flags & 0x20 == 0 {
                        break;
                    }
                }
            }
            glyphs.extend_from_slice(&one);
            glyphs.resize(glyphs.len().next_multiple_of(4), 0);
            places.push(glyphs.len() as u32);
            i += 1;
            if order.len() > 0xfff0 {
                return None;
            }
        }
        let n = (order.len() as u16).to_be_bytes();
        head.get_mut(50..52)?.copy_from_slice(&1u16.to_be_bytes());
        head.get_mut(8..12)?.fill(0);
        hhea.get_mut(34..36)?.copy_from_slice(&n);
        maxp.get_mut(4..6)?.copy_from_slice(&n);
        let hmtx: Vec<u8> = order
            .iter()
            .flat_map(|&g| {
                let (a, l) = self.metrics(g);
                let (a, l) = (a.to_be_bytes(), l.to_be_bytes());
                [a[0], a[1], l[0], l[1]]
            })
            .collect();
        let mut tables: Vec<([u8; 4], Vec<u8>)> = vec![
            (*b"glyf", glyphs),
            (*b"head", head),
            (*b"hhea", hhea),
            (*b"hmtx", hmtx),
            (*b"loca", places.iter().flat_map(|p| p.to_be_bytes()).collect()),
            (*b"maxp", maxp),
        ];
        // (what the glyphs' own instructions call)
        for tag in [b"cvt ", b"fpgm", b"prep"] {
            tables.extend(t(tag).map(|b| (*tag, b)));
        }
        tables.sort_by_key(|x| x.0);
        Some(font_file(&tables))
    }

    /// The font's objects in the document: the reference to its /Type0 dictionary.
    fn write(&self, doc: &mut Document) -> Res<Object> {
        let file = self.subset().ok_or("the font could not be embedded")?;
        let k = 1000.0 / self.units;
        let (head, hhea) = (table(&self.face, b"head").unwrap_or_default(), table(&self.face, b"hhea").unwrap_or_default());
        let em = |b: &[u8], at: usize| real(i16_at(b, at).unwrap_or(0) as f32 * k);
        let ascent = em(&hhea, 4);
        let cap = table(&self.face, b"OS/2").filter(|t| u16_at(t, 0).is_some_and(|v| v >= 2)).map_or(ascent.clone(), |t| em(&t, 88));
        // six letters before the name say that this is a part of the font
        let mut h = self.used.iter().fold(self.name.len() as u64, |h, u| h.wrapping_mul(0x100_0000_01b3) ^ u.0 as u64);
        let tag: String = (0..6)
            .map(|_| {
                let c = (b'A' + (h % 26) as u8) as char;
                h /= 26;
                c
            })
            .collect();
        let name = Object::Name(format!("{tag}+{}", self.name).into_bytes());
        let len = file.len() as i64;
        let file = doc.add_object(Stream::new(dictionary! { "Length1" => len }, file));
        let descriptor = doc.add_object(dictionary! {
            "Type" => "FontDescriptor", "FontName" => name.clone(), "Flags" => 4, "ItalicAngle" => 0, "StemV" => 80,
            "FontBBox" => vec![em(&head, 36), em(&head, 38), em(&head, 40), em(&head, 42)],
            "Ascent" => ascent, "Descent" => em(&hhea, 6), "CapHeight" => cap, "FontFile2" => file,
        });
        let widths: Vec<Object> = self.widths.iter().map(|&w| real(w)).collect();
        let descendant = doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => name.clone(),
            "CIDSystemInfo" => dictionary! { "Registry" => Object::string_literal("Adobe"), "Ordering" => Object::string_literal("Identity"), "Supplement" => 0 },
            "FontDescriptor" => descriptor, "DW" => 1000, "W" => vec![1.into(), Object::Array(widths)], "CIDToGIDMap" => "Identity",
        });
        let map = doc.add_object(Stream::new(Dictionary::new(), self.to_unicode().into_bytes()));
        Ok(Object::Reference(doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type0", "BaseFont" => name, "Encoding" => "Identity-H",
            "DescendantFonts" => vec![Object::Reference(descendant)], "ToUnicode" => map,
        })))
    }

    /// What each number stands for, for search and copy.
    fn to_unicode(&self) -> String {
        let mut s = String::from(
            "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
             /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
        );
        let known: Vec<(usize, &str)> = self.used.iter().enumerate().filter(|(_, u)| !u.1.is_empty()).map(|(k, u)| (k + 1, u.1.as_str())).collect();
        for part in known.chunks(100) {
            s += &format!("{} beginbfchar\n", part.len());
            for (n, text) in part {
                let hex: String = text.encode_utf16().map(|u| format!("{u:04X}")).collect();
                s += &format!("<{n:04X}> <{hex}>\n");
            }
            s += "endbfchar\n";
        }
        s + "endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n"
    }
}

/// Tables put together as a TrueType file (`tables` in the order of their names).
fn font_file(tables: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
    let sum = |b: &[u8]| {
        b.chunks(4).fold(0u32, |s, c| {
            let mut w = [0; 4];
            w[..c.len()].copy_from_slice(c);
            s.wrapping_add(u32::from_be_bytes(w))
        })
    };
    let n = tables.len() as u16;
    let power = n.ilog2() as u16;
    let mut out = vec![0, 1, 0, 0];
    for v in [n, 16 << power, power, n * 16 - (16 << power)] {
        out.extend(v.to_be_bytes());
    }
    let mut at = 12 + 16 * tables.len();
    for (tag, b) in tables {
        out.extend(tag);
        for v in [sum(b), at as u32, b.len() as u32] {
            out.extend(v.to_be_bytes());
        }
        at += b.len().next_multiple_of(4);
    }
    let mut head = 0;
    for (tag, b) in tables {
        if tag == b"head" {
            head = out.len();
        }
        out.extend(b);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    let whole = 0xB1B0_AFBAu32.wrapping_sub(sum(&out));
    out[head + 8..head + 12].copy_from_slice(&whole.to_be_bytes());
    out
}

/// Writes texts into one appearance, and gathers the fonts they need.
#[derive(Default)]
pub struct Pen {
    faces: Vec<Face>,
    helvetica: bool,
    /// Tests: as if no font could be embedded.
    #[cfg(test)]
    pub draw_only: bool,
}

impl Pen {
    /// Adds `text` to `ops`: its first baseline starts at `at`, its lines are `lead` apart and cut at `width` (None:
    /// one line). The colour is the one in use.
    pub fn text(&mut self, ops: &mut Vec<Operation>, text: &str, width: Option<f32>, size: f32, lead: f32, at: (f32, f32)) -> Res<()> {
        if latin(text) {
            self.helvetica = true;
            ops.extend([op("BT", &[]), op_o("Tf", vec![Object::Name(b"Helv".to_vec()), real(size)]), op("Td", &[at.0, at.1])]);
            let lines = width.map_or_else(|| vec![text.replace('\n', " ")], |w| wrap(text, w, size));
            for (k, line) in lines.iter().enumerate() {
                if k > 0 {
                    ops.push(op("Td", &[0.0, -lead]));
                }
                ops.push(op_o("Tj", vec![Object::String(winansi(line), StringFormat::Hexadecimal)]));
            }
            ops.push(op("ET", &[]));
            return Ok(());
        }
        let one_line;
        let text = if width.is_some() {
            text
        } else {
            one_line = text.replace('\n', " ");
            &one_line
        };
        let runs = Rc::new(RefCell::new(Vec::new()));
        let l = layout(text, width, size, lead).map_err(|e| e.message())?;
        let sink: IDWriteTextRenderer = Collector { runs: runs.clone() }.into();
        unsafe { l.Draw(None, &sink, 0.0, 0.0) }.map_err(|e| e.message())?;
        for run in runs.take() {
            // y down from the top of the text → y up from its first baseline
            let place = |x: f32, y: f32| (at.0 + x, at.1 + size * ASCENT - y);
            let f = self.face(&run.face);
            if self.faces[f].embed {
                self.show(ops, f, &run, place);
            } else {
                draw(ops, &run, place).map_err(|e| e.message())?;
            }
        }
        Ok(())
    }

    fn face(&mut self, face: &IDWriteFontFace) -> usize {
        let name = table(face, b"name").and_then(|t| post_script_name(&t)).unwrap_or_else(|| "Font".into());
        if let Some(i) = self.faces.iter().position(|f| f.name == name) {
            return i;
        }
        #[allow(unused_mut)]
        let mut f = Face::new(face, name);
        #[cfg(test)]
        if self.draw_only {
            f.embed = false;
        }
        self.faces.push(f);
        self.faces.len() - 1
    }

    /// A run in an embedded font: its glyphs one after the other, moved where the layout puts them.
    fn show(&mut self, ops: &mut Vec<Operation>, f: usize, run: &Run, place: impl Fn(f32, f32) -> (f32, f32)) {
        let face = &mut self.faces[f];
        ops.extend([op("BT", &[]), op_o("Tf", vec![Object::Name(format!("F{f}").into_bytes()), real(run.size)])]);
        let mut row: Vec<Object> = Vec::new();
        let mut line = f32::NAN;
        let mut pen = 0.0;
        for (g, x, y, text) in &run.glyphs {
            let (x, y) = place(*x, *y);
            if (y - line).abs() > 0.001 || line.is_nan() {
                if !row.is_empty() {
                    ops.push(op_o("TJ", vec![Object::Array(std::mem::take(&mut row))]));
                }
                ops.push(op("Tm", &[1.0, 0.0, 0.0, 1.0, x, y]));
                (line, pen) = (y, x);
            }
            let (n, w) = face.number(*g, text);
            if (x - pen).abs() > run.size * 0.002 {
                row.push(real(-(x - pen) * 1000.0 / run.size));
                pen = x;
            }
            match row.last_mut() {
                Some(Object::String(s, _)) => s.extend(n.to_be_bytes()),
                _ => row.push(Object::String(n.to_be_bytes().to_vec(), StringFormat::Hexadecimal)),
            }
            pen += w * run.size / 1000.0;
        }
        if !row.is_empty() {
            ops.push(op_o("TJ", vec![Object::Array(row)]));
        }
        ops.push(op("ET", &[]));
    }

    /// The fonts used, as the /Font resources of the appearance.
    pub fn fonts(self, doc: &mut Document) -> Res<Dictionary> {
        let mut d = Dictionary::new();
        if self.helvetica {
            d.set("Helv", crate::edit::helv());
        }
        for (i, f) in self.faces.iter().enumerate().filter(|(_, f)| f.embed) {
            d.set(format!("F{i}"), f.write(doc)?);
        }
        Ok(d)
    }
}

/// A run drawn as outlines.
fn draw(ops: &mut Vec<Operation>, run: &Run, place: impl Fn(f32, f32) -> (f32, f32)) -> windows::core::Result<()> {
    let out = Rc::new(RefCell::new(Vec::new()));
    for (g, x, y, _) in &run.glyphs {
        let sink: ID2D1SimplifiedGeometrySink = Outline { ops: out.clone(), at: place(*x, *y) }.into();
        unsafe { run.face.GetGlyphRunOutline(run.size, g, None, None, 1, false, false, &sink)? };
    }
    let out = out.take();
    if !out.is_empty() {
        ops.extend(out);
        ops.push(op("f", &[]));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::edit::{self, Annot, FieldValue, Kind, page_ids};
    use lopdf::content::Content;

    const SAMPLES: [&str; 6] = [
        "Zażółć gęślą jaźń, Łódź",
        "Işığı kapatmayı unutma, ğüşiöç İSTANBUL",
        "吾輩は猫である。名前はまだ無い。カタカナ",
        "天下大同，人人为公。学习中文",
        "Привет, Ελλάδα, 안녕하세요",
        "Merci 🎉 ça marche ✓",
    ];

    fn text_box(text: &str, rect: [f32; 4]) -> Annot {
        Annot { kind: Kind::Text, page: 0, rect, boxes: vec![], strokes: vec![], text: text.into(), color: [0.0; 3], width: 14.0 }
    }

    fn reload(doc: &Document) -> Document {
        edit::load(&edit::to_bytes(doc, None).unwrap(), None).unwrap()
    }

    fn name_of(d: &Dictionary, key: &[u8]) -> String {
        String::from_utf8_lossy(d.get(key).unwrap().as_name().unwrap()).into_owned()
    }

    /// The text of an appearance, as a program that copies it reads it: each code through the font's /ToUnicode.
    fn text_of(doc: &Document, look: &Stream) -> String {
        let fonts = look.dict.get(b"Resources").unwrap().as_dict().unwrap().get(b"Font").unwrap().as_dict().unwrap();
        let (mut out, mut map, mut wide) = (String::new(), HashMap::new(), false);
        for o in Content::decode(&look.decompressed_content().unwrap_or(look.content.clone())).unwrap().operations {
            let show = |s: &[u8], out: &mut String| {
                if !wide {
                    out.extend(s.iter().map(|b| *b as char));
                    return;
                }
                for c in s.as_chunks::<2>().0 {
                    out.push_str(map.get(&u16::from_be_bytes(*c)).map_or("", |s: &String| s.as_str()));
                }
            };
            match o.operator.as_str() {
                "Tf" => {
                    let f = edit::deref(doc, fonts.get(o.operands[0].as_name().unwrap()).unwrap()).as_dict().unwrap();
                    wide = name_of(f, b"Subtype") == "Type0";
                    if wide {
                        let t = edit::deref(doc, f.get(b"ToUnicode").unwrap()).as_stream().unwrap();
                        let t = String::from_utf8(t.decompressed_content().unwrap_or(t.content.clone())).unwrap();
                        map = t
                            .lines()
                            .filter(|l| l.starts_with('<') && !l.contains("FFFF"))
                            .map(|l| {
                                let hex: Vec<&str> = l.split(['<', '>', ' ']).filter(|s| !s.is_empty()).collect();
                                let units: Vec<u16> =
                                    hex[1].as_bytes().chunks(4).map(|c| u16::from_str_radix(std::str::from_utf8(c).unwrap(), 16).unwrap()).collect();
                                (u16::from_str_radix(hex[0], 16).unwrap(), String::from_utf16(&units).unwrap())
                            })
                            .collect();
                    }
                }
                "Tj" => show(o.operands[0].as_str().unwrap(), &mut out),
                "TJ" => o.operands[0].as_array().unwrap().iter().filter_map(|x| x.as_str().ok()).for_each(|s| show(s, &mut out)),
                _ => {}
            }
        }
        out
    }

    fn look_of(doc: &Document, at: usize) -> Stream {
        let a = doc.get_page_annotations(page_ids(doc)[0]).unwrap()[at].clone();
        let n = a.get(b"AP").unwrap().as_dict().unwrap().get(b"N").unwrap();
        edit::deref(doc, n).as_stream().unwrap().clone()
    }

    fn squeezed(s: &str) -> String {
        s.chars().filter(|c| !c.is_whitespace()).collect()
    }

    /// The first page as Windows draws it, as grey levels.
    fn shown(doc: &Document) -> Vec<u8> {
        use windows::Win32::{
            Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory},
            System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
        };
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
            let pdf = crate::render::open(&edit::to_bytes(doc, None).unwrap(), None).unwrap();
            let px = crate::render::draw(&pdf, &wic, 0, 1190, 1684, false, &mut true).unwrap();
            px.data.as_chunks::<4>().0.iter().map(|p| p[1]).collect()
        }
    }

    fn ink(px: &[u8]) -> f64 {
        px.iter().map(|&v| 255.0 - v as f64).sum::<f64>() / 255.0
    }

    /// P1: text Helvetica has no letters for is written with an embedded font: read back it is the text typed, and
    /// Windows draws the very letters (the same as their outlines drawn by hand).
    #[test]
    fn any_language_is_written_and_read_back() {
        let blank = edit::sample(&[""]);
        let none = ink(&shown(&blank));
        for text in SAMPLES {
            let mut doc = blank.clone();
            edit::add_annots(&mut doc, &[text_box(text, [60.0, 100.0, 420.0, 40.0])]).unwrap();
            let back = reload(&doc);
            let read = text_of(&back, &look_of(&back, 0));
            // (an emoji's font has its outlines in another form: drawn, not written)
            assert_eq!(squeezed(&read), squeezed(text), "{text}");
            let written = shown(&back);
            assert!(ink(&written) - none > 200.0, "{text}: nothing shows ({})", ink(&written) - none);
            // the same, every letter as a drawing
            let mut drawn = blank.clone();
            let (size, mut pen) = (14.0, Pen { draw_only: true, ..Pen::default() });
            let mut ops = vec![op("rg", &[0.0; 3])];
            pen.text(&mut ops, text, Some(416.0), size, size * 1.2, (62.0, 842.0 - 102.0 - size * ASCENT)).unwrap();
            let page = page_ids(&drawn)[0];
            let content = drawn.add_object(Stream::new(Dictionary::new(), Content { operations: ops }.encode().unwrap()));
            drawn.get_dictionary_mut(page).unwrap().set("Contents", content);
            let drawn = shown(&reload(&drawn));
            let apart: f64 = written.iter().zip(&drawn).map(|(a, b)| (*a as f64 - *b as f64).abs()).sum::<f64>() / 255.0;
            let all = ink(&drawn);
            assert!(apart < all * 0.35, "{text}: {apart:.0} apart of {all:.0}");
        }
    }

    /// P1 in a form: a text field and a list say the text typed, in their value and on the page.
    #[test]
    fn a_form_filled_in_another_alphabet_shows_it() {
        let mut doc = edit::sample_form();
        let f = edit::fields(&doc).into_iter().find(|f| f.name == "name").unwrap();
        edit::fill(&mut doc, &[(f.id, FieldValue::Text("Łukasz 山田".into()))]).unwrap();
        let back = reload(&doc);
        assert_eq!(edit::fields(&back).iter().find(|f| f.name == "name").unwrap().value, "Łukasz 山田");
        let look = back.get_dictionary(f.widget).unwrap().get(b"AP").unwrap().as_dict().unwrap().get(b"N").unwrap();
        let look = edit::deref(&back, look).as_stream().unwrap().clone();
        assert_eq!(squeezed(&text_of(&back, &look)), "Łukasz山田");
    }

    /// The part of a font embedded is a font of its own, small, with the letters used only.
    #[test]
    fn a_subset_is_small_and_whole() {
        let mut pen = Pen::default();
        pen.text(&mut Vec::new(), "Łódź łódź", Some(300.0), 12.0, 14.0, (0.0, 0.0)).unwrap();
        let f = &pen.faces[0];
        assert!(f.embed, "Arial may be embedded");
        let file = f.subset().unwrap();
        assert!(file.len() < 60_000, "{}", file.len());
        let n = u16_at(&file, 4).unwrap() as usize;
        let mut names = Vec::new();
        for k in 0..n {
            let at = 12 + k * 16;
            let (from, len) = (u32_at(&file, at + 8).unwrap() as usize, u32_at(&file, at + 12).unwrap() as usize);
            assert!(from % 4 == 0 && from + len <= file.len());
            names.push(file[at..at + 4].to_vec());
        }
        assert!(names.is_sorted() && [b"glyf", b"head", b"hhea", b"hmtx", b"loca", b"maxp"].iter().all(|t| names.contains(&t.to_vec())));
    }

    /// A text higher than the box drawn for it is not cut: the box takes the height it needs.
    #[test]
    fn a_text_box_is_as_high_as_its_text() {
        for text in [
            "one two three four five six seven eight nine ten",
            "https://example.org/a/very/long/address/that/has/no/space",
            "名前はまだ無い。どこで生れたかとんと見当がつかぬ。",
        ] {
            let mut doc = edit::sample(&[""]);
            edit::add_annots(&mut doc, &[text_box(text, [60.0, 100.0, 80.0, 14.0])]).unwrap();
            let r = edit::read_annots(&reload(&doc))[0].rect;
            let lines = line_count(text, 76.0, 14.0);
            assert!(lines >= 3, "{text}: {lines}");
            assert!((r[3] - r[1] - (lines as f32 * 16.8 + 4.0)).abs() < 0.1 && (r[3] - 742.0).abs() < 0.01, "{r:?}");
        }
    }
}
