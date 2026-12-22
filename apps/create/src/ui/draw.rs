//! Drawing beyond plume-ui's basics: bitmaps from pixels (the canvas, thumbnails), turned pictures, lines and
//! outlines (handles, guides, selections), dashed lines, a checkerboard under transparent pixels.

use plume_ui::{Canvas, Color, Rect};
use windows::{
    Win32::Graphics::Direct2D::{
        Common::{
            D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN,
            D2D1_PIXEL_FORMAT,
        },
        D2D1_BITMAP_BRUSH_PROPERTIES, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, D2D1_BITMAP_PROPERTIES,
        D2D1_BRUSH_PROPERTIES, D2D1_CAP_STYLE_FLAT, D2D1_DASH_STYLE_CUSTOM, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_LINE_JOIN_MITER, D2D1_ROUNDED_RECT,
        D2D1_STROKE_STYLE_PROPERTIES, ID2D1Bitmap, ID2D1RenderTarget, ID2D1StrokeStyle,
    },
    Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
    Win32::Graphics::Imaging::{
        GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
        WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
    },
    core::Interface,
};
use windows_numerics::{Matrix3x2, Vector2};

fn col(c: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a }
}
pub fn rf(q: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: q.x, top: q.y, right: q.x + q.w, bottom: q.y + q.h }
}
const ID: Matrix3x2 = Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 };

/// Identity of the Direct2D surface: bitmaps belong to it and must be made again when it is replaced.
pub fn target_id(rt: &ID2D1RenderTarget) -> usize {
    rt.as_raw() as usize
}

/// A bitmap from BGRA premultiplied pixels.
pub fn bitmap(rt: &ID2D1RenderTarget, w: u32, h: u32, bgra: &[u8]) -> Option<ID2D1Bitmap> {
    if w == 0 || h == 0 {
        return None;
    }
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    unsafe { rt.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(bgra.as_ptr() as *const _), w * 4, &props).ok() }
}

/// Draws a bitmap into `dest`, turned by `deg` degrees around the point (`px`, `py`).
pub fn bitmap_at(c: &mut Canvas, bmp: &ID2D1Bitmap, dest: Rect, opacity: f32, smooth: bool, turn: Option<(f32, f32, f32)>) {
    let rt = c.target();
    unsafe {
        if let Some((deg, px, py)) = turn {
            let (s, co) = deg.to_radians().sin_cos();
            rt.SetTransform(&Matrix3x2 { M11: co, M12: s, M21: -s, M22: co, M31: px - px * co + py * s, M32: py - px * s - py * co });
        }
        rt.DrawBitmap(
            bmp,
            Some(&rf(dest)),
            opacity,
            if smooth { D2D1_BITMAP_INTERPOLATION_MODE_LINEAR } else { D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR },
            None,
        );
        if turn.is_some() {
            rt.SetTransform(&ID);
        }
    }
}

fn brush(rt: &ID2D1RenderTarget, color: Color) -> Option<windows::Win32::Graphics::Direct2D::ID2D1SolidColorBrush> {
    unsafe { rt.CreateSolidColorBrush(&col(color), None).ok() }
}

pub fn line(c: &mut Canvas, x0: f32, y0: f32, x1: f32, y1: f32, color: Color, width: f32) {
    let rt = c.target();
    if let Some(b) = brush(&rt, color) {
        unsafe { rt.DrawLine(Vector2 { X: x0, Y: y0 }, Vector2 { X: x1, Y: y1 }, &b, width, None) };
    }
}

fn dash_style(c: &mut Canvas, phase: f32) -> Option<ID2D1StrokeStyle> {
    let props = D2D1_STROKE_STYLE_PROPERTIES {
        startCap: D2D1_CAP_STYLE_FLAT,
        endCap: D2D1_CAP_STYLE_FLAT,
        dashCap: D2D1_CAP_STYLE_FLAT,
        lineJoin: D2D1_LINE_JOIN_MITER,
        miterLimit: 10.0,
        dashStyle: D2D1_DASH_STYLE_CUSTOM,
        dashOffset: phase,
    };
    unsafe { c.gfx.d2d.CreateStrokeStyle(&props, Some(&[4.0, 4.0])).ok() }
}

/// A closed or open outline through points; `dashes`: black and white "marching ants" moved by `phase`.
pub fn poly(c: &mut Canvas, pts: &[(f32, f32)], closed: bool, color: Color, width: f32, dashes: Option<f32>) {
    if pts.len() < 2 {
        return;
    }
    let rt = c.target();
    unsafe {
        let Ok(geo) = c.gfx.d2d.CreatePathGeometry() else { return };
        let Ok(sink) = geo.Open() else { return };
        sink.BeginFigure(Vector2 { X: pts[0].0, Y: pts[0].1 }, D2D1_FIGURE_BEGIN_FILLED);
        for p in &pts[1..] {
            sink.AddLine(Vector2 { X: p.0, Y: p.1 });
        }
        sink.EndFigure(if closed { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
        let _ = sink.Close();
        match dashes {
            Some(phase) => {
                if let Some(b) = brush(&rt, Color::hex(0xffffff)) {
                    rt.DrawGeometry(&geo, &b, width, None);
                }
                let style = dash_style(c, phase);
                if let Some(b) = brush(&rt, Color::hex(0x000000)) {
                    rt.DrawGeometry(&geo, &b, width, style.as_ref());
                }
            }
            None => {
                if let Some(b) = brush(&rt, color) {
                    rt.DrawGeometry(&geo, &b, width, None);
                }
            }
        }
    }
}

/// A filled polygon (crop shade, rotated boxes).
pub fn fill_poly(c: &mut Canvas, pts: &[(f32, f32)], color: Color) {
    if pts.len() < 3 {
        return;
    }
    let rt = c.target();
    unsafe {
        let Ok(geo) = c.gfx.d2d.CreatePathGeometry() else { return };
        let Ok(sink) = geo.Open() else { return };
        sink.BeginFigure(Vector2 { X: pts[0].0, Y: pts[0].1 }, D2D1_FIGURE_BEGIN_FILLED);
        for p in &pts[1..] {
            sink.AddLine(Vector2 { X: p.0, Y: p.1 });
        }
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        let _ = sink.Close();
        if let Some(b) = brush(&rt, color) {
            rt.FillGeometry(&geo, &b, None);
        }
    }
}

pub fn circle(c: &mut Canvas, x: f32, y: f32, r: f32, fill: Option<Color>, stroke: Option<(Color, f32)>) {
    let rt = c.target();
    let e = D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: r, radiusY: r };
    unsafe {
        if let Some(f) = fill
            && let Some(b) = brush(&rt, f)
        {
            rt.FillEllipse(&e, &b);
        }
        if let Some((s, w)) = stroke
            && let Some(b) = brush(&rt, s)
        {
            rt.DrawEllipse(&e, &b, w, None);
        }
    }
}

/// A picture covering `dest`, cropped to its proportions, with rounded corners.
pub fn cover(c: &mut Canvas, bmp: &ID2D1Bitmap, dest: Rect, radius: f32) {
    let s = unsafe { bmp.GetPixelSize() };
    let (bw, bh) = (s.width.max(1) as f32, s.height.max(1) as f32);
    let k = (dest.w / bw).max(dest.h / bh);
    fill_bitmap(c, bmp, dest, radius, (k, k));
}

/// Fills a rounded rectangle with a bitmap scaled by `k` around its middle.
fn fill_bitmap(c: &mut Canvas, bmp: &ID2D1Bitmap, dest: Rect, radius: f32, k: (f32, f32)) {
    let s = unsafe { bmp.GetPixelSize() };
    let (w, h) = (s.width as f32 * k.0, s.height as f32 * k.1);
    let at = Matrix3x2 { M11: k.0, M12: 0.0, M21: 0.0, M22: k.1, M31: dest.x + (dest.w - w) / 2.0, M32: dest.y + (dest.h - h) / 2.0 };
    let how = D2D1_BITMAP_BRUSH_PROPERTIES {
        extendModeX: D2D1_EXTEND_MODE_CLAMP,
        extendModeY: D2D1_EXTEND_MODE_CLAMP,
        interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    };
    let rt = c.target();
    unsafe {
        if let Ok(b) = rt.CreateBitmapBrush(bmp, Some(&how), Some(&D2D1_BRUSH_PROPERTIES { opacity: 1.0, transform: at })) {
            rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rf(dest), radiusX: radius, radiusY: radius }, &b);
        }
    }
}

/// A rounded rectangle shaded by a function of the place in it (0 to 1 across and down), worked out on `n` points and
/// smoothed between them: the colour picker's square and bars.
pub fn shade(c: &mut Canvas, r: Rect, radius: f32, n: (u32, u32), f: impl Fn(f32, f32) -> [f32; 3]) {
    let mut px = Vec::with_capacity((n.0 * n.1 * 4) as usize);
    let at = |i: u32, n: u32| if n > 1 { i as f32 / (n - 1) as f32 } else { 0.5 };
    for y in 0..n.1 {
        for x in 0..n.0 {
            let v = f(at(x, n.0), at(y, n.1)).map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
            px.extend([v[2], v[1], v[0], 255]);
        }
    }
    if let Some(b) = bitmap(&c.target(), n.0, n.1, &px) {
        // (the first and last points on the edges)
        let k = |len: f32, n: u32| if n > 1 { len / (n - 1) as f32 } else { len };
        fill_bitmap(c, &b, r, radius, (k(r.w, n.0), k(r.h, n.1)));
    }
}

/// A colour in a rounded rectangle, over a checkerboard where it is see-through.
pub fn colour(c: &mut Canvas, r: Rect, v: crate::engine::doc::Rgba) {
    let f = v.f();
    let radius = 8.0f32.min(r.h / 2.0);
    if v.0[3] == 255 {
        return c.fill_round(r, radius, Color { r: f[0], g: f[1], b: f[2], a: 1.0 });
    }
    // two points a square: its edges stay sharp enough
    let n = ((r.w / 3.0).ceil() as u32 + 1, (r.h / 3.0).ceil() as u32 + 1);
    let (w, h) = (r.w, r.h);
    shade(c, r, radius, n, |x, y| {
        let square = ((x * w / 6.0) as i32 + (y * h / 6.0) as i32) % 2 == 0;
        let under = if square { 1.0 } else { 0.78 };
        [0, 1, 2].map(|k| under + (f[k] - under) * f[3])
    });
}

/// The app's logo as a picture source, scaled well.
pub fn png(wic: &IWICImagingFactory, bytes: &[u8]) -> Option<IWICBitmapSource> {
    unsafe {
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let dec = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let small = wic.CreateBitmapScaler().ok()?;
        small.Initialize(&conv, 64, 64, WICBitmapInterpolationModeFant).ok()?;
        small.cast().ok()
    }
}

/// A grey and white checkerboard: where the picture is transparent.
pub fn checker(c: &mut Canvas, r: Rect, size: f32, dark: bool) {
    let (a, b) = if dark { (Color::hex(0x3a3a3c), Color::hex(0x2c2c2e)) } else { (Color::hex(0xffffff), Color::hex(0xe5e5ea)) };
    c.fill(r, a);
    c.clip(r);
    let cols = (r.w / size).ceil() as i32 + 1;
    let rows = (r.h / size).ceil() as i32 + 1;
    // at most a few thousand squares: big cells when the canvas is large
    let step = if cols * rows > 6000 { (((cols * rows) as f32 / 6000.0).sqrt().ceil()) as i32 } else { 1 };
    let s = size * step as f32;
    let mut y = 0;
    while (y as f32) * s < r.h {
        let mut x = y % 2;
        while (x as f32) * s < r.w {
            c.fill(Rect { x: r.x + x as f32 * s, y: r.y + y as f32 * s, w: s, h: s }, b);
            x += 2;
        }
        y += 1;
    }
    c.unclip();
}
