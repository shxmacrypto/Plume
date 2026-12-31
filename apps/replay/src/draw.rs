//! Drawing beyond plume-ui's basics: text in any size, pictures with round corners, and Plume Replay's own icons.

use plume_ui::{
    Align, Canvas, Color, Rect,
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
use windows_numerics::Matrix3x2;

pub fn col(c: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a }
}
pub fn rf(q: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: q.x, top: q.y, right: q.right(), bottom: q.bottom() }
}

/// The accent, dark or light enough to be read on the page.
pub fn accent_ink(t: &plume_ui::Theme) -> Color {
    plume_ui::parts::readable(t.accent, t.bg)
}

thread_local! {
    static FORMATS: RefCell<HashMap<(u32, u32, u8), IDWriteTextFormat>> = RefCell::new(HashMap::new());
}

/// One line of text in any size and weight (400 regular, 600 semibold, 700 bold), vertically centred in `q`.
pub fn text(c: &mut Canvas, s: &str, q: Rect, size: f32, weight: u32, color: Color, align: Align) {
    if s.is_empty() || q.w <= 0.0 || color.a <= 0.0 {
        return;
    }
    let key = ((size * 4.0) as u32, weight, align as u8);
    let known = FORMATS.with(|m| m.borrow().get(&key).cloned());
    let Some(f) = known.or_else(|| {
        let f = unsafe {
            let (family, fonts) = (HSTRING::from(c.gfx.ui_font), c.gfx.ui_fonts.as_ref());
            let (style, stretch) = (DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL);
            let f = c.gfx.dw.CreateTextFormat(&family, fonts, DWRITE_FONT_WEIGHT(weight as i32), style, stretch, size, &HSTRING::from("en-us")).ok()?;
            let _ = f.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            f
        };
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

/// A bitmap that fills `q` (cut to its shape, never stretched), with round corners.
pub fn cover(rt: &ID2D1RenderTarget, b: &ID2D1Bitmap, q: Rect, radius: f32, opacity: f32) {
    let s = unsafe { b.GetSize() };
    if s.width <= 0.0 || s.height <= 0.0 || q.is_empty() {
        return;
    }
    let k = (q.w / s.width).max(q.h / s.height);
    place(rt, b, q, Rect { x: q.x + (q.w - s.width * k) / 2.0, y: q.y + (q.h - s.height * k) / 2.0, w: s.width * k, h: s.height * k }, radius, opacity);
}

/// A bitmap laid over `at`, seen through the window `q` with round corners.
pub fn place(rt: &ID2D1RenderTarget, b: &ID2D1Bitmap, q: Rect, at: Rect, radius: f32, opacity: f32) {
    let s = unsafe { b.GetSize() };
    if s.width <= 0.0 || s.height <= 0.0 || q.is_empty() || at.is_empty() {
        return;
    }
    let how = D2D1_BITMAP_BRUSH_PROPERTIES {
        extendModeX: D2D1_EXTEND_MODE_CLAMP,
        extendModeY: D2D1_EXTEND_MODE_CLAMP,
        interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    };
    let look = D2D1_BRUSH_PROPERTIES { opacity, transform: Matrix3x2 { M11: at.w / s.width, M12: 0.0, M21: 0.0, M22: at.h / s.height, M31: at.x, M32: at.y } };
    unsafe {
        let Ok(brush) = rt.CreateBitmapBrush(b, Some(&how), Some(&look)) else { return };
        if radius > 0.0 {
            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rf(q), radiusX: radius, radiusY: radius }, &brush);
        } else {
            rt.FillRectangle(&rf(q), &brush);
        }
    }
}

/// "0:09", "12:34", "1:02:03".
pub fn clock(secs: f64) -> String {
    let s = if secs.is_finite() { secs.max(0.0) as u64 } else { 0 };
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// Plume Replay's icons (16 × 16, round strokes like Plume's).
pub mod ic {
    use super::*;
    use Part::{C, P, R};

    macro_rules! icons {
        ($($id:ident = [$($part:expr),+ $(,)?];)+) => {
            $(pub const $id: Icon = Icon { name: concat!("replay_", stringify!($id)), vb: 16.0, parts: &[$($part),+] };)+
        };
    }

    icons! {
        // what the app does
        CLIPS = [R(2.0, 3.0, 12.0, 10.0, 1.8), P("M6.8 5.9v4.2L10.2 8z")];
        // the player
        PLAY = [P("M5 3.2v9.6L12.5 8z")];
        PAUSE = [P("M5.5 3.5v9M10.5 3.5v9")];
        SOUND = [P("M2.5 6.3v3.4h2.3L8 12.5v-9L4.8 6.3zM10.3 6a3 3 0 0 1 0 4M12.2 4.2a5.5 5.5 0 0 1 0 7.6")];
        MUTE = [P("M2.5 6.3v3.4h2.3L8 12.5v-9L4.8 6.3zM10.8 6.4l3.2 3.2M14 6.4l-3.2 3.2")];
        LOOP = [P("M4 6.2V6a2 2 0 0 1 2-2h6.5M10.6 2 12.6 4l-2 2M12 9.8v.2a2 2 0 0 1-2 2H3.5M5.4 14l-2-2 2-2")];
        FULL = [P("M9.8 2.8h3.4v3.4M6.2 13.2H2.8V9.8M13 3 9.6 6.4M3 13l3.4-3.4")];
        // what is done with a clip
        SCISSORS = [C(4.0, 4.2, 1.9), C(4.0, 11.8, 1.9), P("M5.6 5.3 13.5 11.5M5.6 10.7 13.5 4.5")];
        SMALLER = [P("M13 3 9.3 6.7M9.3 3.6v3.1h3.1M3 13l3.7-3.7M6.7 12.4V9.3H3.6")];
        PHONE = [R(4.6, 1.8, 6.8, 12.4, 1.6), P("M7.2 12.1h1.6")];
        STAR = [P("M8 2.2l1.75 3.6 3.95.55-2.87 2.77.7 3.93L8 11.2l-3.53 1.85.7-3.93L2.3 6.35l3.95-.55z")];
        OPEN = [P("M9 2.8h4.2V7M13 3 7.5 8.5M11.5 9.5v3a1 1 0 0 1-1 1h-7a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1h3")];
        PICTURE = [R(2.0, 3.0, 12.0, 10.0, 1.8), C(5.6, 6.3, 1.1), P("M2.8 11.8 6.6 8.7l2.1 1.7 2.1-2 2.6 2.1")];
        // the storage, the states
        DISK = [R(2.0, 3.5, 12.0, 9.0, 1.8), P("M4.5 10h3M11.5 10h.01")];
        WARN = [P("M8 2.6 14 13H2zM8 6.6v3M8 11.3h.01")];
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn times() {
        for (a, b) in [(0.0, "0:00"), (9.99, "0:09"), (754.0, "12:34"), (3723.0, "1:02:03"), (-1.0, "0:00"), (f64::NAN, "0:00")] {
            assert_eq!(super::clock(a), b);
        }
    }
}
