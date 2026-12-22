//! Drawing beyond plume-ui's basics: text in any size, lines and shapes in Direct2D, and Plume Snap's own icons.

use plume_ui::{
    Align, Canvas, Color, Gfx, Rect,
    icons::{Icon, Part},
};
use std::{cell::RefCell, collections::HashMap};
use windows::{
    Win32::Graphics::{
        Direct2D::{Common::*, *},
        DirectWrite::*,
    },
    core::HSTRING,
};
use windows_numerics::Vector2;

pub fn col(c: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a }
}
pub fn rf(q: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: q.x, top: q.y, right: q.right(), bottom: q.bottom() }
}
pub fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

thread_local! {
    static FORMATS: RefCell<HashMap<(u32, u32, u8), IDWriteTextFormat>> = RefCell::new(HashMap::new());
}

/// Draws the pictures of a stage: the unit is one of their pixels, and nothing goes out of `all`.
pub fn aim_clip(rt: &ID2D1RenderTarget, v: &crate::stage::View, all: &crate::area::Px, f: impl FnOnce(&ID2D1RenderTarget)) {
    let old = crate::board::render::aim(rt, v.at.x - v.from.0 * v.k, v.at.y - v.from.1 * v.k, v.k);
    let r = D2D_RECT_F { left: all.x as f32, top: all.y as f32, right: all.right() as f32, bottom: all.bottom() as f32 };
    unsafe { rt.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED) };
    f(rt);
    unsafe {
        rt.PopAxisAlignedClip();
        rt.SetTransform(&old);
    }
}

/// One line of text in any size and weight (400 regular, 600 semibold, 700 bold).
pub fn text(c: &mut Canvas, s: &str, q: Rect, size: f32, weight: u32, color: Color, align: Align) {
    if s.is_empty() || q.w <= 0.0 || color.a <= 0.0 {
        return;
    }
    let key = ((size * 4.0) as u32, weight, align as u8);
    let known = FORMATS.with(|m| m.borrow().get(&key).cloned());
    let Some(f) = known.or_else(|| {
        let f = font(c.gfx.ui_font, c.gfx.ui_fonts.as_ref(), &c.gfx.dw, size, weight)?;
        unsafe {
            let _ = f.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        }
        FORMATS.with(|m| m.borrow_mut().insert(key, f.clone()));
        Some(f)
    }) else {
        return;
    };
    let rt = c.target();
    let w: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        let Ok(b) = rt.CreateSolidColorBrush(&col(color), None) else { return };
        rt.DrawText(&w, &f, &rf(q), &b, D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, DWRITE_MEASURING_MODE_NATURAL);
    }
}

pub fn font(family: &str, fonts: Option<&IDWriteFontCollection>, dw: &IDWriteFactory, size: f32, weight: u32) -> Option<IDWriteTextFormat> {
    unsafe {
        dw.CreateTextFormat(
            &HSTRING::from(family),
            fonts,
            DWRITE_FONT_WEIGHT(weight as i32),
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            &HSTRING::from("en-us"),
        )
        .ok()
    }
}

/// The accent, dark or light enough to be read on the page.
pub fn accent_ink(t: &plume_ui::Theme) -> Color {
    plume_ui::parts::readable(t.accent, t.bg)
}

/// The room a text takes in a width `w` (as wide as it needs when `w` is 0).
pub fn room(gfx: &Gfx, s: &str, size: f32, weight: u32, w: f32) -> (f32, f32) {
    let Some(f) = font(gfx.ui_font, gfx.ui_fonts.as_ref(), &gfx.dw, size, weight) else { return (0.0, 0.0) };
    let t: Vec<u16> = s.encode_utf16().collect();
    let mut m = DWRITE_TEXT_METRICS::default();
    unsafe {
        let _ = f.SetWordWrapping(if w > 0.0 { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
        let ok = gfx.dw.CreateTextLayout(&t, &f, if w > 0.0 { w } else { 10_000.0 }, 10_000.0).is_ok_and(|l| l.GetMetrics(&mut m).is_ok());
        if ok { (m.widthIncludingTrailingWhitespace.ceil(), m.height.ceil()) } else { (0.0, 0.0) }
    }
}

/// A text on as many lines as it takes in the width of `q`, from its top.
pub fn block(c: &mut Canvas, s: &str, q: Rect, size: f32, weight: u32, color: Color, align: Align) {
    let Some(f) = font(c.gfx.ui_font, c.gfx.ui_fonts.as_ref(), &c.gfx.dw, size, weight) else { return };
    let rt = c.target();
    let t: Vec<u16> = s.encode_utf16().collect();
    unsafe {
        if align == Align::Center {
            let _ = f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
        }
        let Ok(b) = rt.CreateSolidColorBrush(&col(color), None) else { return };
        rt.DrawText(&t, &f, &rf(q), &b, D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, DWRITE_MEASURING_MODE_NATURAL);
    }
}

/// A shape through points, open or closed, straight or smoothed (a line drawn by hand).
pub fn path(d2d: &ID2D1Factory, pts: &[(f32, f32)], closed: bool, smooth: bool) -> Option<ID2D1PathGeometry> {
    let (first, rest) = pts.split_first()?;
    unsafe {
        let g = d2d.CreatePathGeometry().ok()?;
        let sink = g.Open().ok()?;
        sink.BeginFigure(v2(first.0, first.1), if closed { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
        if smooth && pts.len() > 2 {
            // each point pulls the curve, which passes in the middle of two
            for w in rest.windows(2) {
                let mid = ((w[0].0 + w[1].0) / 2.0, (w[0].1 + w[1].1) / 2.0);
                sink.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: v2(w[0].0, w[0].1), point2: v2(mid.0, mid.1) });
            }
        }
        if smooth && pts.len() > 2 {
            if let Some(l) = rest.last() {
                sink.AddLine(v2(l.0, l.1));
            }
        } else {
            for p in rest {
                sink.AddLine(v2(p.0, p.1));
            }
        }
        sink.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
        sink.Close().ok()?;
        Some(g)
    }
}

/// Plume Snap's icons (16 × 16, round strokes like Plume's).
pub mod ic {
    use super::*;
    use Part::{C, P, R};

    macro_rules! icons {
        ($($id:ident = [$($part:expr),+ $(,)?];)+) => {
            $(pub const $id: Icon = Icon { name: concat!("snap_", stringify!($id)), vb: 16.0, parts: &[$($part),+] };)+
        };
    }

    icons! {
        AREA = [P("M2.5 5.5v-2a1 1 0 0 1 1-1h2M10.5 2.5h2a1 1 0 0 1 1 1v2M13.5 10.5v2a1 1 0 0 1-1 1h-2M5.5 13.5h-2a1 1 0 0 1-1-1v-2"), P("M8 6v4M6 8h4")];
        WINDOW = [R(2.0, 3.0, 12.0, 10.0, 1.8), P("M2 6h12M4 4.5h.01M6 4.5h.01")];
        SCREEN = [R(1.8, 2.8, 12.4, 8.4, 1.5), P("M5.8 13.7h4.4M8 11.2v2.5")];
        SCREENS = [R(1.5, 3.0, 8.0, 6.0, 1.2), R(6.5, 6.5, 8.0, 6.0, 1.2)];
        AGAIN = [P("M13 8a5 5 0 1 1-1.5-3.6M13 2.5v3h-3"), C(8.0, 8.0, 1.0)];
        TEXT = [P("M3 5V3h10v2M8 3v10M6.2 13h3.6")];
        DROPPER = [P("M9 4.3 11.7 7M8.2 5.2l2.6 2.6L6 12.6l-3 .4.4-3z"), P("M10 3.4l1-1a1.5 1.5 0 0 1 2.6 0 1.5 1.5 0 0 1 0 2.2l-1 1")];
        RECORD = [C(8.0, 8.0, 5.8), C(8.0, 8.0, 2.4)];
        STOP = [R(4.0, 4.0, 8.0, 8.0, 1.6)];
        PAUSE = [P("M5.5 3.5v9M10.5 3.5v9")];
        PLAY = [P("M5 3.2v9.6L12.5 8z")];
        CAMERA = [R(1.8, 4.3, 12.4, 8.7, 1.8), P("M5.2 4.3 6.3 2.6h3.4l1.1 1.7"), C(8.0, 8.6, 2.4)];
        HISTORY = [P("M2.7 6.2a5.6 5.6 0 1 1-.3 2.3M2.4 3.2v3.1h3.1M8 5.2V8l2 1.4")];
        SAVE = [P("M3 3h8l2 2v8H3zM5.2 3v3.2h4.6V3M5 13V9.3h6V13")];
        SOUND = [P("M2.5 6.3v3.4h2.3L8 12.5v-9L4.8 6.3zM10.3 6a3 3 0 0 1 0 4M12.2 4.2a5.5 5.5 0 0 1 0 7.6")];
        MIC = [R(6.0, 2.0, 4.0, 7.2, 2.0), P("M3.8 7.5a4.2 4.2 0 0 0 8.4 0M8 11.7V14M6 14h4")];
        POINTER = [P("M4 2.5l8.5 5-3.7 1L7 12.3z")];
        FILM = [R(2.0, 3.0, 12.0, 10.0, 1.8), P("M5 3v10M11 3v10M2 6.3h3M2 9.7h3M11 6.3h3M11 9.7h3")];
        ARROW = [P("M3 13 12.5 3.5M6.5 3.5h6v6")];
        LINE = [P("M3 13 13 3")];
        BOX = [R(2.5, 3.5, 11.0, 9.0, 1.2)];
        ELLIPSE = [P("M8 3.5c3.3 0 6 2 6 4.5s-2.7 4.5-6 4.5S2 10.5 2 8s2.7-4.5 6-4.5z")];
        PEN = [P("M2.5 11.5c1.5-5 3.5-7.5 4.8-6.5S5 10 6.8 10.5 9.5 6 11 6.5 10 10.5 13.5 10")];
        MARKER = [P("M9.5 2.8l3.7 3.7-5.7 5.2-3-3zM4.5 8.7l-1.3 3 1.3 1.3 3-1.3M2.5 14h6")];
        STEP = [C(8.0, 8.0, 5.8), P("M6.8 6.3 8.3 5.3v5.4")];
        BLUR = [P("M8 2.3c2.5 3 4 5 4 7a4 4 0 0 1-8 0c0-2 1.5-4 4-7z"), P("M9.7 9.7A1.9 1.9 0 0 1 8 11.4")];
        PIXELS = [R(2.5, 2.5, 11.0, 11.0, 1.6), P("M8 2.5v11M2.5 8h11M4.6 4.5h1.6M4.6 6h1.6M9.9 10h1.6M9.9 11.5h1.6")];
        UNDO = [P("M5.5 3 2.5 6l3 3M2.8 6h6.7a4 4 0 0 1 0 8H6")];
        OPEN = [P("M9 2.8h4.2V7M13 3 7.5 8.5M11.5 9.5v3a1 1 0 0 1-1 1h-7a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1h3")];
        KEYS = [R(1.5, 4.0, 13.0, 8.0, 1.5), P("M4 6.7h.01M6.7 6.7h.01M9.3 6.7h.01M12 6.7h.01M5 9.5h6")];
        FILLED = [R(2.5, 3.5, 11.0, 9.0, 1.2), P("M4.5 5.7h7M4.5 8h7M4.5 10.3h7")];
        READ = [P("M2.5 5v-1.5a1 1 0 0 1 1-1H5M11 2.5h1.5a1 1 0 0 1 1 1V5M13.5 11v1.5a1 1 0 0 1-1 1H11M5 13.5H3.5a1 1 0 0 1-1-1V11"), P("M5.5 6V5.3h5V6M8 5.3v5.4M7 10.7h2")];
        PRINT = [P("M4.5 6V2.5h7V6"), P("M4.5 11.5h-1a1.2 1.2 0 0 1-1.2-1.2V7.2A1.2 1.2 0 0 1 3.5 6h9a1.2 1.2 0 0 1 1.2 1.2v3.1a1.2 1.2 0 0 1-1.2 1.2h-1"), P("M4.5 9.5h7v4h-7z")];
        SHARE = [P("M6.7 9.3a2.6 2.6 0 0 0 3.7 0l2.3-2.3a2.6 2.6 0 0 0-3.7-3.7L8 4.3"), P("M9.3 6.7a2.6 2.6 0 0 0-3.7 0L3.3 9A2.6 2.6 0 0 0 7 12.7l1-1")];
        DROP = [R(5.0, 2.0, 6.0, 12.0, 1.5), P("M8 5v5M6.3 8.3 8 10l1.7-1.7")];
        DRAG = [P("M8 2v12M2 8h12M6.3 3.7 8 2l1.7 1.7M6.3 12.3 8 14l1.7-1.7M3.7 6.3 2 8l1.7 1.7M12.3 6.3 14 8l-1.7 1.7")];
    }
}
