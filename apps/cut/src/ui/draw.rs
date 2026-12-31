//! Drawing helpers: text in any font, size and weight (the text helpers are Plume Convert's, with a font family),
//! raw frames as Direct2D bitmaps (straight, cropped, turned, see-through), and Plume Cut's own icons.

use crate::ffmpeg::Frame;
use plume_ui::{Align, Canvas, Color, Rect, icons::Icon, icons::Part};
use std::{cell::RefCell, collections::HashMap};
use windows::{
    Win32::Graphics::{
        Direct2D::{
            Common::{D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT},
            D2D1_BITMAP_BRUSH_PROPERTIES, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES, D2D1_BRUSH_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS,
            D2D1_EXTEND_MODE_CLAMP, D2D1_ROUNDED_RECT, ID2D1Bitmap,
        },
        DirectWrite::{
            DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
            DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS, DWRITE_TRIMMING,
            DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP, IDWriteInlineObject, IDWriteTextFormat,
            IDWriteTextLayout,
        },
        Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
        Imaging::{GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory},
    },
    core::{HSTRING, Interface},
};
use windows_numerics::{Matrix3x2, Vector2};

fn col(c: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a }
}
pub fn rf(q: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: q.x, top: q.y, right: q.x + q.w, bottom: q.y + q.h }
}

/// Family, size (quarter points), weight, alignment, wrapped.
type FormatKey = (String, u32, u32, u8, bool);

thread_local! {
    static FORMATS: RefCell<HashMap<FormatKey, IDWriteTextFormat>> = RefCell::new(HashMap::new());
}

fn format(c: &Canvas, family: &str, size: f32, weight: u32, align: Align, wrap: bool) -> Option<IDWriteTextFormat> {
    let family = if family.is_empty() { c.gfx.ui_font } else { family };
    let key = (family.to_string(), (size * 4.0) as u32, weight, align as u8, wrap);
    if let Some(f) = FORMATS.with(|m| m.borrow().get(&key).cloned()) {
        return Some(f);
    }
    let f = unsafe {
        let f = c
            .gfx
            .dw
            .CreateTextFormat(
                &HSTRING::from(family),
                c.gfx.fonts_for(family),
                DWRITE_FONT_WEIGHT(weight as i32),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size.max(1.0),
                &HSTRING::from("en-us"),
            )
            .ok()?;
        let _ = f.SetTextAlignment(match align {
            Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
            Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
            Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
        });
        if wrap {
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
        } else {
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let sign: Option<IDWriteInlineObject> = c.gfx.dw.CreateEllipsisTrimmingSign(&f).ok();
            let _ = f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, sign.as_ref());
        }
        f
    };
    if FORMATS.with(|m| m.borrow().len()) > 200 {
        FORMATS.with(|m| m.borrow_mut().clear());
    }
    FORMATS.with(|m| m.borrow_mut().insert(key, f.clone()));
    Some(f)
}

/// A text laid out, its width and height. The last ones are kept: a panel, a preset, a text of the preview are drawn again
/// image after image while a video plays, and laying letters out is what costs in them.
type Laid = (IDWriteTextLayout, f32, f32);

fn laid(c: &mut Canvas, s: &str, family: &str, size: f32, weight: u32) -> Option<Laid> {
    thread_local! {
        static KEPT: RefCell<HashMap<(String, String, u32, u32), Laid>> = RefCell::new(HashMap::new());
    }
    let key = (s.to_string(), family.to_string(), size.to_bits(), weight);
    if let Some(l) = KEPT.with(|k| k.borrow().get(&key).cloned()) {
        return Some(l);
    }
    let f = format(c, family, size, weight, Align::Center, true)?;
    let w: Vec<u16> = s.encode_utf16().collect();
    let made = unsafe {
        let layout = c.gfx.dw.CreateTextLayout(&w, &f, 100_000.0, 100_000.0).ok()?;
        let mut m = DWRITE_TEXT_METRICS::default();
        layout.GetMetrics(&mut m).ok()?;
        let (tw, th) = (m.widthIncludingTrailingWhitespace, m.height);
        // as wide as its longest line (a hair more: a rounding must not send the last word to another line)
        layout.SetMaxWidth(tw + 4.0).ok()?;
        (layout, tw, th)
    };
    KEPT.with(|k| {
        let mut k = k.borrow_mut();
        if k.len() >= 200 {
            k.clear();
        }
        k.insert(key, made.clone());
    });
    Some(made)
}

/// Width and height of a text (several lines) in a font family.
pub fn measure(c: &mut Canvas, s: &str, family: &str, size: f32, weight: u32) -> (f32, f32) {
    laid(c, s, family, size, weight).map_or((0.0, 0.0), |l| (l.1, l.2))
}

/// A text of the video (several lines, centred) in the middle of the top of `q`, in its family, size and colour.
pub fn video_text(c: &mut Canvas, s: &str, q: Rect, family: &str, size: f32, weight: u32, color: Color) {
    let Some((layout, w, _)) = laid(c, s, family, size, weight) else { return };
    let rt = c.target();
    unsafe {
        if let Ok(b) = rt.CreateSolidColorBrush(&col(color), None) {
            rt.DrawTextLayout(Vector2 { X: q.x + (q.w - w - 4.0) / 2.0, Y: q.y }, &layout, &b, D2D1_DRAW_TEXT_OPTIONS(4));
        }
    }
}

// ───────────────────────── frames ─────────────────────────

/// A frame as a Direct2D bitmap of this surface.
pub fn bitmap(c: &mut Canvas, f: &Frame) -> Option<ID2D1Bitmap> {
    let rt = c.target();
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    unsafe { rt.CreateBitmap(D2D_SIZE_U { width: f.w, height: f.h }, Some(f.data.as_ptr() as _), f.w * 4, &props).ok() }
}

/// Identity of the window's surface: bitmaps belong to one and are made again when it is replaced.
pub fn target_id(c: &mut Canvas) -> usize {
    c.target().as_raw() as usize
}

/// A picture covering `dest`, cropped to its proportions, with rounded corners.
pub fn cover(c: &mut Canvas, bmp: &ID2D1Bitmap, dest: Rect, radius: f32, opacity: f32) {
    let s = unsafe { bmp.GetPixelSize() };
    let (bw, bh) = (s.width.max(1) as f32, s.height.max(1) as f32);
    let k = (dest.w / bw).max(dest.h / bh);
    let at = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: dest.x + (dest.w - bw * k) / 2.0, M32: dest.y + (dest.h - bh * k) / 2.0 };
    let how = D2D1_BITMAP_BRUSH_PROPERTIES {
        extendModeX: D2D1_EXTEND_MODE_CLAMP,
        extendModeY: D2D1_EXTEND_MODE_CLAMP,
        interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    };
    let rt = c.target();
    unsafe {
        if let Ok(b) = rt.CreateBitmapBrush(bmp, Some(&how), Some(&D2D1_BRUSH_PROPERTIES { opacity, transform: at })) {
            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rf(dest), radiusX: radius, radiusY: radius }, &b);
        }
    }
}

/// Many bars of one colour (the outline of a sound), with one brush for all of them.
pub fn bars(c: &mut Canvas, list: &[Rect], color: Color) {
    let rt = c.target();
    unsafe {
        if let Ok(b) = rt.CreateSolidColorBrush(&col(color), None) {
            for q in list {
                rt.FillRectangle(&rf(*q), &b);
            }
        }
    }
}

/// A frame as a WIC picture (for `Canvas::image`, which keeps it).
pub fn wic_source(wic: &IWICImagingFactory, f: &Frame) -> Option<IWICBitmapSource> {
    unsafe { wic.CreateBitmapFromMemory(f.w, f.h, &GUID_WICPixelFormat32bppPBGRA, f.w * 4, &f.data).ok().and_then(|b| b.cast().ok()) }
}

/// Draws `bmp` (its part `src`, in pixels) into `dst`, turned by `deg` around `dst`'s centre.
pub fn draw_bitmap(c: &mut Canvas, bmp: &ID2D1Bitmap, dst: Rect, src: Option<Rect>, opacity: f32, deg: f32) {
    let rt = c.target();
    unsafe {
        if deg.abs() > 0.01 {
            let (cx, cy) = (dst.x + dst.w / 2.0, dst.y + dst.h / 2.0);
            rt.SetTransform(&rotation(deg, cx, cy));
        }
        let s = src.map(rf);
        rt.DrawBitmap(bmp, Some(&rf(dst)), opacity.clamp(0.0, 1.0), D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, s.as_ref().map(|r| r as *const _));
        if deg.abs() > 0.01 {
            rt.SetTransform(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 });
        }
    }
}

pub fn rotation(deg: f32, cx: f32, cy: f32) -> Matrix3x2 {
    let (s, co) = deg.to_radians().sin_cos();
    Matrix3x2 { M11: co, M12: s, M21: -s, M22: co, M31: cx - co * cx + s * cy, M32: cy - s * cx - co * cy }
}

/// The outline of a rectangle turned by `deg` around its centre.
pub fn outline_turned(c: &mut Canvas, q: Rect, deg: f32, color: Color, width: f32) {
    let rt = c.target();
    unsafe {
        let Ok(b) = rt.CreateSolidColorBrush(&col(color), None) else { return };
        rt.SetTransform(&rotation(deg, q.x + q.w / 2.0, q.y + q.h / 2.0));
        rt.DrawRectangle(&rf(q), &b, width, None);
        rt.SetTransform(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 });
    }
}

pub fn line(c: &mut Canvas, x1: f32, y1: f32, x2: f32, y2: f32, color: Color, width: f32) {
    let rt = c.target();
    unsafe {
        if let Ok(b) = rt.CreateSolidColorBrush(&col(color), None) {
            rt.DrawLine(Vector2 { X: x1, Y: y1 }, Vector2 { X: x2, Y: y2 }, &b, width, None);
        }
    }
}

/// A point turned by `deg` around (`cx`, `cy`).
pub fn turn(x: f32, y: f32, cx: f32, cy: f32, deg: f32) -> (f32, f32) {
    let (s, co) = deg.to_radians().sin_cos();
    let (dx, dy) = (x - cx, y - cy);
    (cx + dx * co - dy * s, cy + dx * s + dy * co)
}

/// Plume Cut's icons (16 × 16, round strokes like Plume's).
pub mod ic {
    use super::*;
    use Part::{C, P, R};

    macro_rules! icons {
        ($($id:ident = [$($part:expr),+ $(,)?];)+) => {
            $(pub const $id: Icon = Icon { name: concat!("cut_", stringify!($id)), vb: 16.0, parts: &[$($part),+] };)+
        };
    }

    icons! {
        PLAY = [P("M5 3.2v9.6c0 .6.6.9 1.1.6l7.3-4.8a.7.7 0 0 0 0-1.2L6.1 2.6C5.6 2.3 5 2.6 5 3.2z")];
        PAUSE = [R(4.0, 3.0, 2.6, 10.0, 1.0), R(9.4, 3.0, 2.6, 10.0, 1.0)];
        STEP_BACK = [P("M4 3.5v9M12.5 4 7 8l5.5 4z")];
        STEP_FWD = [P("M12 3.5v9M3.5 4 9 8l-5.5 4z")];
        SCISSORS = [C(4.5, 4.5, 2.0), C(4.5, 11.5, 2.0), P("M6.2 5.7 13.5 12M6.2 10.3 13.5 4")];
        UNDO = [P("M5.5 3 2.5 6l3 3"), P("M2.5 6h7a4 4 0 0 1 0 8H7")];
        REDO = [P("m10.5 3 3 3-3 3"), P("M13.5 6h-7a4 4 0 0 0 0 8H9")];
        RIPPLE = [P("M2.5 4h4v8h-4zM9.5 8h4M11.5 6l-2 2 2 2")];
        MAGNET = [P("M3.5 2.5v5.5a4.5 4.5 0 0 0 9 0V2.5h-3V8a1.5 1.5 0 0 1-3 0V2.5z"), P("M3.5 5h3M9.5 5h3")];
        ZOOM_IN = [C(7.0, 7.0, 4.5), P("m10.5 10.5 3 3M5 7h4M7 5v4")];
        ZOOM_OUT = [C(7.0, 7.0, 4.5), P("m10.5 10.5 3 3M5 7h4")];
        FIT = [P("M2.5 6V2.5H6M10 2.5h3.5V6M13.5 10v3.5H10M6 13.5H2.5V10")];
        TEXT = [P("M3 4V2.5h10V4M8 2.5v11M6 13.5h4")];
        FILM = [R(2.0, 2.5, 12.0, 11.0, 2.0), P("M5 2.5v11M11 2.5v11M2 6h3M2 10h3M11 6h3M11 10h3")];
        NOTE = [P("M6 12V3.5l7-1.5v8.5"), C(4.3, 12.0, 1.7), C(11.3, 10.5, 1.7)];
        IMAGE = [R(2.0, 3.0, 12.0, 10.0, 2.0), C(6.0, 6.5, 1.2), P("m2.5 11.5 3.5-3.5 3 3 2-2 2.5 2.5")];
        SPEAKER = [P("M2.5 6h2.5L8.5 3v10L5 10H2.5z"), P("M11 5.5a3.5 3.5 0 0 1 0 5")];
        MUTE = [P("M2.5 6h2.5L8.5 3v10L5 10H2.5z"), P("m11 6 3.5 4M14.5 6 11 10")];
        EYE = [P("M1.5 8S4 3.5 8 3.5 14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8z"), C(8.0, 8.0, 2.0)];
        EYE_OFF = [P("M1.5 8S4 3.5 8 3.5 14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8z"), P("M2.5 13.5l11-11")];
        EXPORT = [P("M8 10V2.5M5 5.5l3-3 3 3"), P("M2.5 9.5v3a1 1 0 0 0 1 1h9a1 1 0 0 0 1-1v-3")];
        IMPORT = [P("M8 2.5V10M5 7l3 3 3-3"), P("M2.5 9.5v3a1 1 0 0 0 1 1h9a1 1 0 0 0 1-1v-3")];
        KEYBOARD = [R(1.5, 4.0, 13.0, 8.5, 1.8), P("M4 7h.01M6.5 7h.01M9 7h.01M11.5 7h.01M5 10h6")];
        MIC = [R(5.75, 1.5, 4.5, 8.0, 2.25), P("M3 7.5a5 5 0 0 0 10 0M8 12.5v2M5.5 14.5h5")];
        CAMERA = [R(1.5, 4.5, 13.0, 9.0, 2.0), P("M5.2 4.5 6.4 2.5h3.2l1.2 2"), C(8.0, 9.0, 2.5)];
        SILENCE = [P("M2 8h.01M14 8h.01M4.5 6.5v3M7 3.5v9M9.5 8h.01M11.8 6v4")];
        STOP = [R(3.5, 3.5, 9.0, 9.0, 2.0)];
        TRANSITION = [R(1.5, 4.0, 6.0, 8.0, 1.5), R(8.5, 4.0, 6.0, 8.0, 1.5), P("M7.5 6.5 8.5 8l-1 1.5")];
    }
}
