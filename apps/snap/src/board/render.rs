//! Drawing the marks: on the screen while they are made, and for good in the picture that leaves.

use super::model::{Bx, Doc, Note, P, Shape, letters, step_radius};
use crate::{
    area::Px,
    draw::{col, font, path, v2},
    pic::{self, Bgra, Tile},
    redact,
};
use plume_ui::{Color, Gfx, parts::ink_on};
use windows::Win32::Graphics::{
    Direct2D::{Common::*, *},
    DirectWrite::*,
};
use windows_numerics::Matrix3x2;

const TEXT_WEIGHT: u32 = 650;

fn layout(gfx: &Gfx, s: &str, size: f32) -> Option<IDWriteTextLayout> {
    let f = font(gfx.ui_font, gfx.ui_fonts.as_ref(), &gfx.dw, size, TEXT_WEIGHT)?;
    let w: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        gfx.dw.CreateTextLayout(&w, &f, 20_000.0, 20_000.0).ok()
    }
}

/// The room a text takes.
pub fn measure(gfx: &Gfx, s: &str, thick: f32) -> P {
    let mut m = DWRITE_TEXT_METRICS::default();
    let size = letters(thick);
    let ok = layout(gfx, s, size).is_some_and(|l| unsafe { l.GetMetrics(&mut m) }.is_ok());
    if ok { (m.widthIncludingTrailingWhitespace.max(size * 0.4), m.height) } else { (size, size) }
}

/// Where the caret stands after the `n`th UTF-16 unit of a text: x, y, height.
pub fn caret(gfx: &Gfx, s: &str, thick: f32, n: usize) -> (f32, f32, f32) {
    let (mut x, mut y, mut m) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
    let ok = layout(gfx, s, letters(thick)).is_some_and(|l| unsafe { l.HitTestTextPosition(n as u32, false, &mut x, &mut y, &mut m) }.is_ok());
    if ok { (x, y, m.height) } else { (0.0, 0.0, letters(thick)) }
}

/// The outline of an arrow: thin where it starts, a full head where it points.
pub fn arrow(a: P, b: P, thick: f32) -> Vec<P> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx.hypot(dy).max(0.01);
    let (ux, uy) = (dx / len, dy / len);
    let head = (thick * 3.4 + 6.0).min(len * 0.7);
    let wide = head * 0.52;
    // along the arrow, and to its side
    let at = |l: f32, s: f32| (a.0 + ux * l - uy * s, a.1 + uy * l + ux * s);
    let neck = len - head * 0.86;
    let t = (thick / 2.0).min(wide * 0.7);
    vec![at(0.0, t * 0.35), at(neck, t), at(len - head, wide), b, at(len - head, -wide), at(neck, -t), at(0.0, -t * 0.35)]
}

/// One mark (not what hides: that is made of pixels). `number`: the rank of a step.
fn note(rt: &ID2D1RenderTarget, gfx: &Gfx, n: &Note, number: usize) {
    let c = Color::hex(n.color);
    unsafe {
        let Ok(b) = rt.CreateSolidColorBrush(&col(c), None) else { return };
        match &n.shape {
            Shape::Arrow(from, to) => {
                if let Some(g) = path(&gfx.d2d, &arrow(*from, *to, n.thick), true, false) {
                    // (a thin line around rounds the corners)
                    rt.FillGeometry(&g, &b, None);
                    rt.DrawGeometry(&g, &b, (n.thick * 0.35).clamp(0.8, 4.0), &gfx.round);
                }
            }
            Shape::Line(p, q) => rt.DrawLine(v2(p.0, p.1), v2(q.0, q.1), &b, n.thick, &gfx.round),
            Shape::Box(r, full) => {
                let k = (n.thick * 0.9).min(r.w / 2.0).min(r.h / 2.0);
                let rr = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: r.x, top: r.y, right: r.x + r.w, bottom: r.y + r.h }, radiusX: k, radiusY: k };
                if *full {
                    rt.FillRoundedRectangle(&rr, &b);
                } else {
                    rt.DrawRoundedRectangle(&rr, &b, n.thick, None);
                }
            }
            Shape::Ellipse(r) => {
                let e = D2D1_ELLIPSE { point: v2(r.x + r.w / 2.0, r.y + r.h / 2.0), radiusX: r.w / 2.0, radiusY: r.h / 2.0 };
                rt.DrawEllipse(&e, &b, n.thick, None);
            }
            Shape::Pen(v) if v.len() == 1 => rt.FillEllipse(&D2D1_ELLIPSE { point: v2(v[0].0, v[0].1), radiusX: n.thick / 2.0, radiusY: n.thick / 2.0 }, &b),
            Shape::Pen(v) => {
                if let Some(g) = path(&gfx.d2d, v, false, true) {
                    rt.DrawGeometry(&g, &b, n.thick, &gfx.round);
                }
            }
            Shape::Marker(v) => {
                let Some(first) = v.first() else { return };
                // one stroke, so that it is not darker where it crosses itself
                b.SetOpacity(0.38);
                let dot = [*first, (first.0 + n.thick * 4.0, first.1)];
                if let Some(g) = path(&gfx.d2d, if v.len() == 1 { &dot } else { v }, false, true) {
                    rt.DrawGeometry(&g, &b, n.thick * 4.0, None);
                }
            }
            Shape::Text { at, text, .. } => {
                let size = letters(n.thick);
                let Some(l) = layout(gfx, text, size) else { return };
                // a fine edge of the opposite tone: it can be read on anything
                let edge = if ink_on(c).r > 0.5 { Color::hexa(0xffffff, 0.9) } else { Color::hexa(0x000000, 0.75) };
                if let Ok(e) = rt.CreateSolidColorBrush(&col(edge), None) {
                    let d = (size / 18.0).max(1.0);
                    for i in 0..12 {
                        let (s, k) = (i as f32 * std::f32::consts::TAU / 12.0).sin_cos();
                        rt.DrawTextLayout(v2(at.0 + k * d, at.1 + s * d), &l, &e, D2D1_DRAW_TEXT_OPTIONS_NONE);
                    }
                }
                rt.DrawTextLayout(v2(at.0, at.1), &l, &b, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
            }
            Shape::Step(p) => {
                let r = step_radius(n.thick);
                let disc = |r: f32| D2D1_ELLIPSE { point: v2(p.0, p.1), radiusX: r, radiusY: r };
                if let Ok(w) = rt.CreateSolidColorBrush(&col(Color::hex(0xffffff)), None) {
                    rt.FillEllipse(&disc(r), &w);
                }
                rt.FillEllipse(&disc(r * 0.88), &b);
                let label = number.to_string();
                if let (Some(l), Ok(i)) = (layout(gfx, &label, r * if number > 9 { 0.95 } else { 1.15 }), rt.CreateSolidColorBrush(&col(ink_on(c)), None)) {
                    let mut m = DWRITE_TEXT_METRICS::default();
                    let _ = l.GetMetrics(&mut m);
                    rt.DrawTextLayout(v2(p.0 - m.width / 2.0, p.1 - m.height / 2.0), &l, &i, D2D1_DRAW_TEXT_OPTIONS_NONE);
                }
            }
            Shape::Hide(..) => {}
        }
    }
}

/// Every mark, in its order.
pub fn marks(rt: &ID2D1RenderTarget, gfx: &Gfx, doc: &Doc) {
    for n in &doc.notes {
        note(rt, gfx, n, if matches!(n.shape, Shape::Step(_)) { doc.number(n.id) } else { 0 });
    }
}

/// A part that hides, as it was asked for, and the pixels that cover it.
#[derive(Clone, Debug)]
pub struct Patch {
    of: (Bx, redact::Hide, f32),
    pub at: Px,
    pub px: Bgra,
}

/// The pixels of what hides, from the picture itself and the ones hidden before. Those of `known` that are still right
/// are used again.
pub fn patches(tiles: &[Tile], doc: &Doc, known: &mut Vec<Patch>) {
    let mut out: Vec<Patch> = vec![];
    let mut same = true;
    for n in &doc.notes {
        let Shape::Hide(r, how) = &n.shape else { continue };
        let of = (*r, *how, n.thick);
        // (one that changed changes those above it)
        if same && let Some(p) = known.get(out.len()).filter(|p| p.of == of) {
            out.push(p.clone());
            continue;
        }
        same = false;
        let at = r.px();
        let Some(mut under) = pic::compose(tiles, at) else { continue };
        for p in &out {
            under.paste(&p.px, p.at.x - at.x, p.at.y - at.y);
        }
        if let Some((_, px)) = redact::cover(&under, Px { x: 0, y: 0, w: at.w, h: at.h }, *how, n.thick, n.id.wrapping_mul(0x9E37_79B9)) {
            out.push(Patch { of, at, px });
        }
    }
    *known = out;
}

/// The part `area` of the pictures with its marks, as it leaves Plume Snap: what was hidden is gone from its pixels.
pub fn export(tiles: &[Tile], doc: &Doc, area: Px, gfx: &Gfx) -> Option<Bgra> {
    let mut out = pic::compose(tiles, area)?;
    let mut hides = vec![];
    patches(tiles, doc, &mut hides);
    for p in &hides {
        out.paste(&p.px, p.at.x - area.x, p.at.y - area.y);
    }
    if doc.notes.iter().any(|n| !matches!(n.shape, Shape::Hide(..))) {
        out = pic::draw_on(&out, &gfx.d2d, |rt| {
            aim(rt, -area.x as f32, -area.y as f32, 1.0);
            marks(rt, gfx, doc);
        })?;
        out.opaque();
    }
    Some(out)
}

/// Makes the unit of a surface one pixel of the pictures: the pixel (0, 0) goes to (x, y), `k`: units per pixel. Returns
/// what was there, for `rt.SetTransform` afterwards.
pub fn aim(rt: &ID2D1RenderTarget, x: f32, y: f32, k: f32) -> Matrix3x2 {
    let mut old = Matrix3x2::identity();
    unsafe {
        rt.GetTransform(&mut old);
        rt.SetTransform(&(Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: x, M32: y } * old));
    }
    old
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{area::px, redact::Hide};
    use std::sync::Arc;

    fn gfx() -> Gfx {
        pic::init_thread();
        Gfx::new().unwrap()
    }

    /// The picture that leaves has every mark at its place, on a screen left of the main one too, and nothing of what
    /// was hidden.
    #[test]
    fn exported_picture() {
        let g = gfx();
        let mut base = Bgra::filled(300, 200, [255, 255, 255]);
        // a "text" to hide: black pixels in a corner
        for y in 20..40 {
            for x in 200..280 {
                if (x + y) % 2 == 0 {
                    let i = (y * 300 + x) * 4;
                    base.px[i..i + 3].fill(0);
                }
            }
        }
        let (ox, oy) = (-1920, 300);
        let (fx, fy) = (ox as f32, oy as f32);
        let whole = px(ox, oy, 300, 200);
        let tiles = [Tile { at: whole, pic: Arc::new(base.clone()) }];
        let mut d = Doc::default();
        d.add(Shape::Box(Bx { x: fx + 20.0, y: fy + 20.0, w: 100.0, h: 60.0 }, false), 0xff0000, 6.0);
        d.add(Shape::Arrow((fx + 30.0, fy + 150.0), (fx + 130.0, fy + 150.0)), 0x0000ff, 6.0);
        d.add(Shape::Step((fx + 200.0, fy + 150.0)), 0x00aa00, 6.0);
        d.add(Shape::Box(Bx { x: fx + 240.0, y: fy + 120.0, w: 40.0, h: 40.0 }, true), 0x222222, 6.0);
        d.add(Shape::Hide(Bx { x: fx + 195.0, y: fy + 15.0, w: 90.0, h: 30.0 }, Hide::Pixels), 0, 4.0);
        let out = export(&tiles, &d, whole, &g).unwrap();
        assert_eq!((out.w, out.h), (300, 200));
        let near = |p: (u8, u8, u8), c: (u8, u8, u8)| p.0.abs_diff(c.0) < 30 && p.1.abs_diff(c.1) < 30 && p.2.abs_diff(c.2) < 30;
        assert!(near(out.at(20, 50).unwrap(), (255, 0, 0)), "{:?}", out.at(20, 50));
        assert!(near(out.at(70, 50).unwrap(), (255, 255, 255)), "the inside of the box is empty");
        assert!(near(out.at(115, 150).unwrap(), (0, 0, 255)), "the head of the arrow");
        assert!(near(out.at(188, 150).unwrap(), (0, 170, 0)), "{:?}", out.at(188, 150));
        assert!(near(out.at(260, 140).unwrap(), (0x22, 0x22, 0x22)));
        for y in 20..40 {
            for x in 200..280 {
                assert!(out.at(x, y).unwrap().0 >= 60, "a hidden pixel can be guessed at {x} {y}");
            }
        }
        // a part only: the same pixels
        let c = export(&tiles, &d, px(ox + 10, oy + 10, 50, 40), &g).unwrap();
        assert_eq!((c.w, c.h, c.at(10, 30)), (50, 40, out.at(20, 40)));
        assert_eq!(export(&tiles, &Doc::default(), whole, &g).unwrap(), base, "nothing drawn: nothing changed");
    }

    #[test]
    fn hidden_parts_are_made_once() {
        let tiles = [Tile { at: px(0, 0, 100, 100), pic: Arc::new(Bgra::filled(100, 100, [10, 200, 90])) }];
        let mut d = Doc::default();
        d.add(Shape::Hide(Bx { x: 0.0, y: 0.0, w: 50.0, h: 50.0 }, Hide::Blur), 0, 4.0);
        let b = d.add(Shape::Hide(Bx { x: 40.0, y: 40.0, w: 50.0, h: 50.0 }, Hide::Blur), 0, 4.0);
        let mut known = vec![];
        patches(&tiles, &d, &mut known);
        let first = known.clone();
        assert_eq!(first.len(), 2);
        d.get_mut(b).unwrap().shift(5.0, 0.0);
        patches(&tiles, &d, &mut known);
        assert_eq!((known[0].px == first[0].px, known[1].at), (true, px(45, 40, 50, 50)));
        d.notes.clear();
        patches(&tiles, &d, &mut known);
        assert!(known.is_empty());
    }

    #[test]
    fn a_text_is_measured() {
        let g = gfx();
        let (a, b) = (measure(&g, "Hi", 4.0), measure(&g, "Hi there\nyou", 4.0));
        assert!(b.0 > a.0 && b.1 > a.1 * 1.8, "{a:?} {b:?}");
        assert!(caret(&g, "Hi", 4.0, 2).0 > caret(&g, "Hi", 4.0, 0).0);
    }

    #[test]
    fn an_arrow_ends_where_it_points() {
        let v = arrow((0.0, 0.0), (100.0, 0.0), 6.0);
        assert!(v.iter().all(|p| p.0 <= 100.0 && p.0 >= 0.0));
        assert!(v.contains(&(100.0, 0.0)));
        assert_eq!(arrow((5.0, 5.0), (5.0, 5.0), 6.0).len(), 7, "no division by zero");
    }
}
