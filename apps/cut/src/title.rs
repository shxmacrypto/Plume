//! The texts of the film as pictures: each one is drawn by DirectWrite, as the preview draws it (the same letters, line
//! spacing, colour emoji and box), into a transparent PNG that FFmpeg lays over the film. What is seen while editing
//! is then what is exported, whatever the script or the font.

use crate::{model::TextStyle, source, ui::swatch_color};
use std::path::Path;
use windows::{
    Win32::{
        Graphics::{
            Direct2D::{
                Common::{D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT},
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
                D2D1CreateFactory, ID2D1Factory,
            },
            DirectWrite::{
                DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_TEXT_ALIGNMENT_CENTER,
                DWRITE_TEXT_METRICS, DWriteCreateFactory, IDWriteFactory,
            },
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Imaging::{CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory, WICBitmapCacheOnLoad},
        },
        System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
    },
    core::{HSTRING, Interface, Result, w},
};
use windows_numerics::Vector2;

/// The largest side of a picture Windows draws in one piece.
const MAX_SIDE: u32 = 16_000;

/// A text to draw for one run of FFmpeg.
#[derive(Clone, Debug, PartialEq)]
pub struct Title {
    /// The file, in the run's folder.
    pub name: String,
    pub style: TextStyle,
    /// The frame it goes on.
    pub frame: (u32, u32),
}

/// The space around the letters in their box, for letters `size` pixels high.
pub fn pad(size: f32) -> f32 {
    (size * 0.3).round()
}

/// The height of a text's letters on a frame `h` pixels high.
pub fn size(st: &TextStyle, h: f32) -> f32 {
    (st.size as f32 * h).max(2.0)
}

/// What draws them.
pub struct Painter {
    dw: IDWriteFactory,
    d2d: ID2D1Factory,
    wic: IWICImagingFactory,
}

impl Painter {
    pub fn new() -> Result<Painter> {
        unsafe {
            // (does nothing on the window's thread, which has its own)
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            Ok(Painter {
                dw: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?,
                d2d: D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?,
                wic: CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?,
            })
        }
    }

    /// Draws a text into `out`: its middle is the middle of the picture. A text far larger than the frame loses what
    /// could never be seen.
    pub fn draw(&self, t: &Title, out: &Path) -> Result<()> {
        let st = &t.style;
        let size = size(st, t.frame.1 as f32);
        unsafe {
            let fmt = self.dw.CreateTextFormat(
                &HSTRING::from(&st.font),
                None,
                DWRITE_FONT_WEIGHT(if st.bold { 700 } else { 400 }),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size,
                w!("en-us"),
            )?;
            fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            let text: Vec<u16> = st.text.encode_utf16().collect();
            let layout = self.dw.CreateTextLayout(&text, &fmt, 100_000.0, 100_000.0)?;
            let mut m = DWRITE_TEXT_METRICS::default();
            layout.GetMetrics(&mut m)?;
            let (tw, th) = (m.widthIncludingTrailingWhitespace, m.height);
            layout.SetMaxWidth(tw + 4.0)?;
            layout.SetMaxHeight(th)?;
            // letters may reach past their box (italics, tall accents)
            let o = layout.GetOverhangMetrics().unwrap_or_default();
            let room = pad(size).max(o.left).max(o.right).max(o.top).max(o.bottom).max(0.0) + 2.0;
            // an even size: its middle falls between two pixels, as the frame's does
            let side = |v: f32, frame: u32| (((v + 2.0 * room) / 2.0).ceil() as u32 * 2).min(frame.max(2) / 2 * 6).clamp(2, MAX_SIDE);
            let (pw, ph) = (side(tw, t.frame.0), side(th, t.frame.1));
            let bmp = self.wic.CreateBitmap(pw, ph, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let rt = self.d2d.CreateWicBitmapRenderTarget(&bmp, &props)?;
            rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            rt.BeginDraw();
            rt.Clear(Some(&D2D1_COLOR_F::default()));
            let brush = |hex: &str, a: f32| {
                let c = swatch_color(hex);
                rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a }, None)
            };
            let (cx, cy) = (pw as f32 / 2.0, ph as f32 / 2.0);
            if st.bg_opacity > 0.01 {
                let (hw, hh) = (tw / 2.0 + pad(size), th / 2.0 + pad(size));
                rt.FillRectangle(&D2D_RECT_F { left: cx - hw, top: cy - hh, right: cx + hw, bottom: cy + hh }, &brush(&st.bg, st.bg_opacity.min(1.0) as f32)?);
            }
            let at = Vector2 { X: cx - (tw + 4.0) / 2.0, Y: cy - th / 2.0 };
            rt.DrawTextLayout(at, &layout, &brush(&st.color, 1.0)?, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
            rt.EndDraw(None, None)?;
            source::save_png(&self.wic, &bmp.cast::<IWICBitmapSource>()?, out)
        }
    }
}
