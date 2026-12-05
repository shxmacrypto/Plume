//! The Recap as a picture to share: 1080 × 1920 (portrait), drawn by Direct2D into a picture in memory (no window, so
//! it works behind a locked screen too), then written as a PNG by Windows' own encoder. Nothing leaves the PC.

use crate::art;
use plume_ui::{Align, Color, Gfx, Rect, rect};
use std::path::{Path, PathBuf};
use windows::{
    Win32::{
        Foundation::GENERIC_WRITE,
        Graphics::{
            Direct2D::{
                Common::{D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT},
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_DRAW_TEXT_OPTIONS, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP,
                D2D1_FEATURE_LEVEL_DEFAULT, D2D1_GAMMA_2_2, D2D1_LAYER_OPTIONS_NONE, D2D1_LAYER_PARAMETERS, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
                D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE,
                D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, ID2D1RenderTarget,
            },
            DirectWrite::{
                DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
                DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING,
                DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, IDWriteInlineObject, IDWriteTextFormat,
            },
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Imaging::{
                GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA, GUID_WICPixelFormat32bppPBGRA, IWICBitmapFrameEncode, IWICImagingFactory,
                WICBitmapCacheOnLoad, WICBitmapEncoderNoCache,
            },
        },
        System::Com::StructuredStorage::IPropertyBag2,
    },
    core::{HSTRING, Interface},
};
use windows_numerics::{Matrix3x2, Vector2};

pub const W: u32 = 1080;
pub const H: u32 = 1920;

/// A song of the card: its title, its artist, its cover in the cache.
pub struct Line {
    pub title: String,
    pub sub: String,
    pub cover: Option<PathBuf>,
}

/// What the card says, in the interface's language.
pub struct Data {
    pub heading: String,
    pub period: String,
    pub time: String,
    pub time_label: String,
    pub stats: String,
    pub artists_label: String,
    pub artists: Vec<String>,
    pub songs_label: String,
    pub songs: Vec<Line>,
    pub genre_label: String,
    pub genre: Option<String>,
    /// The color of the cover of the song listened to most.
    pub tint: Color,
}

fn col(c: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: c.a }
}
fn rf(q: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: q.x, top: q.y, right: q.x + q.w, bottom: q.y + q.h }
}

struct Pic<'a> {
    gfx: &'a Gfx,
    rt: ID2D1RenderTarget,
}

impl Pic<'_> {
    fn format(&self, size: f32, weight: u32, align: Align) -> Option<IDWriteTextFormat> {
        unsafe {
            let f = self
                .gfx
                .dw
                .CreateTextFormat(
                    &HSTRING::from(self.gfx.ui_font),
                    self.gfx.ui_fonts.as_ref(),
                    DWRITE_FONT_WEIGHT(weight as i32),
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    &HSTRING::from("en-us"),
                )
                .ok()?;
            let _ = f.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let sign: Option<IDWriteInlineObject> = self.gfx.dw.CreateEllipsisTrimmingSign(&f).ok();
            let _ = f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, sign.as_ref());
            Some(f)
        }
    }

    /// One line of text, centered in the height of `q`, ending in "…" when too long.
    fn text(&self, s: &str, q: Rect, size: f32, weight: u32, color: Color, align: Align) {
        let Some(f) = self.format(size, weight, align) else { return };
        let w: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            if let Ok(b) = self.rt.CreateSolidColorBrush(&col(color), None) {
                self.rt.DrawText(&w, &f, &rf(q), &b, D2D1_DRAW_TEXT_OPTIONS(2 | 4), DWRITE_MEASURING_MODE_NATURAL);
            }
        }
    }

    fn round(&self, q: Rect, radius: f32, color: Color) {
        unsafe {
            if let Ok(b) = self.rt.CreateSolidColorBrush(&col(color), None) {
                self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rf(q), radiusX: radius, radiusY: radius }, &b);
            }
        }
    }

    fn gradient_v(&self, q: Rect, top: Color, bottom: Color) {
        unsafe {
            let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: col(top) }, D2D1_GRADIENT_STOP { position: 1.0, color: col(bottom) }];
            let Ok(coll) = self.rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: 0.0, Y: q.y }, endPoint: Vector2 { X: 0.0, Y: q.y + q.h } };
            if let Ok(b) = self.rt.CreateLinearGradientBrush(&props, None, &coll) {
                self.rt.FillRectangle(&rf(q), &b);
            }
        }
    }

    fn glow(&self, cx: f32, cy: f32, r: f32, color: Color) {
        unsafe {
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: col(color) },
                D2D1_GRADIENT_STOP { position: 0.55, color: col(color.fade(0.45)) },
                D2D1_GRADIENT_STOP { position: 1.0, color: col(color.fade(0.0)) },
            ];
            let Ok(coll) = self.rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
            let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: Vector2 { X: cx, Y: cy },
                gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 },
                radiusX: r,
                radiusY: r,
            };
            if let Ok(b) = self.rt.CreateRadialGradientBrush(&props, None, &coll) {
                self.rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: r, radiusY: r }, &b);
            }
        }
    }

    /// A picture in `q` with round corners (nothing when it cannot be read).
    fn image(&self, src: Option<windows::Win32::Graphics::Imaging::IWICBitmapSource>, q: Rect, radius: f32) -> bool {
        let Some(src) = src else { return false };
        unsafe {
            let Ok(bmp) = self.rt.CreateBitmapFromWicBitmap(&src, None) else { return false };
            let geo = self.gfx.d2d.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT { rect: rf(q), radiusX: radius, radiusY: radius });
            let Ok(geo) = geo else { return false };
            let params = D2D1_LAYER_PARAMETERS {
                contentBounds: rf(q),
                geometricMask: std::mem::ManuallyDrop::new(Some(geo.cast().expect("geometry"))),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 },
                opacity: 1.0,
                opacityBrush: std::mem::ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS_NONE,
            };
            self.rt.PushLayer(&params, None);
            self.rt.DrawBitmap(&bmp, Some(&rf(q)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            self.rt.PopLayer();
            let mut p = params;
            std::mem::ManuallyDrop::drop(&mut p.geometricMask);
        }
        true
    }
}

/// The card's pixels (premultiplied BGRA, opaque). None: Direct2D could not make it.
pub fn render(gfx: &Gfx, wic: &IWICImagingFactory, d: &Data) -> Option<art::Pixels> {
    unsafe {
        let bmp = wic.CreateBitmap(W, H, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad).ok()?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            // one DIP is one pixel
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let rt = gfx.d2d.CreateWicBitmapRenderTarget(&bmp, &props).ok()?;
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let pic = Pic { gfx, rt: rt.cast().ok()? };
        pic.rt.BeginDraw();
        draw(&pic, wic, d);
        pic.rt.EndDraw(None, None).ok()?;
        let mut px = vec![0u8; (W * H * 4) as usize];
        bmp.CopyPixels(std::ptr::null(), W * 4, &mut px).ok()?;
        Some((W, H, px))
    }
}

fn draw(p: &Pic, wic: &IWICImagingFactory, d: &Data) {
    let (w, h) = (W as f32, H as f32);
    let ink = Color::hex(0xffffff);
    let soft = ink.fade(0.72);
    let faint = ink.fade(0.5);
    // the cover's color at the top, going down to night
    let night = Color::hex(0x0b0b10);
    let deep = d.tint.mix(night, 0.55);
    unsafe { p.rt.Clear(Some(&col(night))) };
    p.gradient_v(rect(0.0, 0.0, w, h * 0.62), deep, night);
    p.glow(w * 0.86, 170.0, 620.0, d.tint.fade(0.55));
    p.glow(w * 0.05, h * 0.72, 520.0, d.tint.fade(0.18));
    let x = 84.0;
    let iw = w - 2.0 * x;
    // the heading and the period
    p.text(&d.heading, rect(x, 120.0, iw, 60.0), 44.0, 700, soft, Align::Left);
    p.text(&d.period, rect(x, 178.0, iw, 96.0), 76.0, 800, ink, Align::Left);
    // the time listened
    p.text(&d.time_label, rect(x, 330.0, iw, 44.0), 34.0, 600, soft, Align::Left);
    let size = if d.time.chars().count() > 12 { 104.0 } else { 128.0 };
    p.text(&d.time, rect(x - 4.0, 372.0, iw + 8.0, 160.0), size, 800, ink, Align::Left);
    p.text(&d.stats, rect(x, 534.0, iw, 48.0), 32.0, 600, d.tint.mix(ink, 0.55), Align::Left);
    // the top artists
    let mut y = 640.0;
    p.text(&d.artists_label, rect(x, y, iw, 44.0), 32.0, 700, soft, Align::Left);
    y += 52.0;
    for (i, a) in d.artists.iter().take(5).enumerate() {
        p.text(&format!("{}", i + 1), rect(x, y, 56.0, 54.0), 38.0, 800, d.tint.mix(ink, 0.35), Align::Left);
        p.text(a, rect(x + 64.0, y, iw - 64.0, 54.0), 42.0, if i == 0 { 800 } else { 700 }, ink, Align::Left);
        y += 58.0;
    }
    // the top songs, with their covers (five artists and five songs end above the genre's pill)
    y += 30.0;
    p.text(&d.songs_label, rect(x, y, iw, 44.0), 32.0, 700, soft, Align::Left);
    y += 56.0;
    for s in d.songs.iter().take(5) {
        let q = rect(x, y, 100.0, 100.0);
        let src = s.cover.as_deref().and_then(|c| art::decode_file(wic, c, 208));
        if !p.image(src, q, 16.0) {
            p.round(q, 16.0, d.tint.mix(night, 0.3));
            p.text("♪", q, 54.0, 700, ink.fade(0.8), Align::Center);
        }
        p.text(&s.title, rect(x + 128.0, y + 6.0, iw - 128.0, 50.0), 38.0, 700, ink, Align::Left);
        p.text(&s.sub, rect(x + 128.0, y + 54.0, iw - 128.0, 40.0), 30.0, 400, soft, Align::Left);
        y += 116.0;
    }
    // the top genre
    if let Some(g) = &d.genre {
        let q = rect(x, h - 244.0, iw, 88.0);
        p.round(q, 44.0, ink.fade(0.1));
        p.text(&d.genre_label, rect(q.x + 40.0, q.y, 360.0, q.h), 30.0, 600, soft, Align::Left);
        p.text(g, rect(q.x + 300.0, q.y, q.w - 340.0, q.h), 38.0, 800, ink, Align::Right);
    }
    // the mark, small, at the bottom
    let logo = art::decode_bytes(wic, crate::LOGO, 96);
    let lq = rect(w / 2.0 - 132.0, h - 110.0, 48.0, 48.0);
    let _ = p.image(logo, lq, 12.0);
    p.text("Plume Music", rect(lq.right() + 14.0, lq.y, 240.0, 48.0), 30.0, 700, faint, Align::Left);
}

/// Writes the pixels as a PNG file. False: it could not be written.
pub fn save_png(wic: &IWICImagingFactory, (w, h, px): &art::Pixels, path: &Path) -> bool {
    let tmp = path.with_extension("png.tmp");
    let ok = (|| -> Option<()> {
        unsafe {
            let stream = wic.CreateStream().ok()?;
            stream.InitializeFromFilename(&HSTRING::from(tmp.as_os_str()), GENERIC_WRITE.0).ok()?;
            let enc = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()).ok()?;
            enc.Initialize(&stream, WICBitmapEncoderNoCache).ok()?;
            let mut frame: Option<IWICBitmapFrameEncode> = None;
            let mut bag: Option<IPropertyBag2> = None;
            enc.CreateNewFrame(&mut frame, &mut bag).ok()?;
            let frame = frame?;
            frame.Initialize(bag.as_ref()).ok()?;
            frame.SetSize(*w, *h).ok()?;
            // opaque: premultiplied and straight are the same pixels
            let mut fmt = GUID_WICPixelFormat32bppBGRA;
            frame.SetPixelFormat(&mut fmt).ok()?;
            if fmt != GUID_WICPixelFormat32bppBGRA {
                return None;
            }
            frame.WritePixels(*h, w * 4, px).ok()?;
            frame.Commit().ok()?;
            enc.Commit().ok()?;
            Some(())
        }
    })()
    .is_some();
    ok && std::fs::rename(&tmp, path).is_ok() || {
        let _ = std::fs::remove_file(&tmp);
        false
    }
}
