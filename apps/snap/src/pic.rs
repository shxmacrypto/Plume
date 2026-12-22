//! Pictures: pixels in memory, files (PNG, JPEG) through Windows Imaging Component, thumbnails, the clipboard's form,
//! and bitmaps for Direct2D.

use crate::area::Px;
use std::{cell::RefCell, path::Path};
use windows::{
    Win32::{
        Graphics::{
            Direct2D::{Common::*, *},
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Imaging::*,
        },
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, IStream, STREAM_SEEK_END, STREAM_SEEK_SET, StructuredStorage::*,
            },
            Variant::VARIANT,
        },
        UI::Shell::SHCreateMemStream,
    },
    core::{Interface, PWSTR},
};
use windows_numerics::Matrix3x2;

/// Pixels, 4 bytes each (blue, green, red, alpha not premultiplied), rows from the top.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Bgra {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

/// Larger pictures are not opened (a file from outside can claim any size): 128 Mi pixels, 512 MB of pixels. Eight 4K
/// screens side by side are half of it.
const MAX_PIXELS: u64 = 128 * 1024 * 1024;
/// The longest side of a thumbnail.
pub const THUMB: u32 = 480;

pub fn fits(w: u32, h: u32) -> bool {
    w > 0 && h > 0 && w as u64 * h as u64 <= MAX_PIXELS
}

impl Bgra {
    pub fn new(w: u32, h: u32) -> Bgra {
        Bgra { w, h, px: vec![0; w as usize * h as usize * 4] }
    }

    pub fn filled(w: u32, h: u32, bgr: [u8; 3]) -> Bgra {
        let mut b = Bgra::new(w, h);
        for p in b.px.as_chunks_mut::<4>().0 {
            *p = [bgr[0], bgr[1], bgr[2], 255];
        }
        b
    }

    /// Red, green, blue at a point (None: outside).
    pub fn at(&self, x: i32, y: i32) -> Option<(u8, u8, u8)> {
        if x < 0 || y < 0 || x as u32 >= self.w || y as u32 >= self.h {
            return None;
        }
        let i = (y as usize * self.w as usize + x as usize) * 4;
        Some((self.px[i + 2], self.px[i + 1], self.px[i]))
    }

    /// Lays `o` with its corner at (x, y); what falls outside is left out.
    pub fn paste(&mut self, o: &Bgra, x: i32, y: i32) {
        let r = Px { x, y, w: o.w as i32, h: o.h as i32 }.intersect(&Px { x: 0, y: 0, w: self.w as i32, h: self.h as i32 });
        if r.is_empty() {
            return;
        }
        let n = r.w as usize * 4;
        for row in 0..r.h {
            let from = ((r.y - y + row) as usize * o.w as usize + (r.x - x) as usize) * 4;
            let to = ((r.y + row) as usize * self.w as usize + r.x as usize) * 4;
            self.px[to..to + n].copy_from_slice(&o.px[from..from + n]);
        }
    }

    pub fn opaque(&mut self) {
        for p in self.px.as_chunks_mut::<4>().0 {
            p[3] = 255;
        }
    }
}

/// A picture and where it lies: a screen on the desktop, or the picture itself at (0, 0).
#[derive(Clone, Debug)]
pub struct Tile {
    pub at: Px,
    pub pic: std::sync::Arc<Bgra>,
}

/// The part `r` of what the tiles show (the last one on top), black where there is none. None: no size.
pub fn compose(tiles: &[Tile], r: Px) -> Option<Bgra> {
    if r.is_empty() || !fits(r.w as u32, r.h as u32) {
        return None;
    }
    let mut out = Bgra::filled(r.w as u32, r.h as u32, [0; 3]);
    for t in tiles {
        out.paste(&t.pic, t.at.x - r.x, t.at.y - r.y);
    }
    Some(out)
}

thread_local! {
    static WIC: RefCell<Option<IWICImagingFactory>> = const { RefCell::new(None) };
}

/// For a worker thread: COM, before anything here.
pub fn init_thread() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

pub fn wic() -> Option<IWICImagingFactory> {
    WIC.with(|w| {
        let mut w = w.borrow_mut();
        if w.is_none() {
            *w = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.ok();
        }
        w.clone()
    })
}

/// A picture file as pixels (None: missing, damaged, too large, or not a picture).
pub fn load(path: &Path) -> Option<Bgra> {
    decode(&std::fs::read(path).ok()?)
}

pub fn decode(bytes: &[u8]) -> Option<Bgra> {
    let f = wic()?;
    unsafe {
        let stream = f.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let s: IStream = stream.cast().ok()?;
        let dec = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnLoad).ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h).ok()?;
        if !fits(w, h) {
            return None;
        }
        let conv = f.CreateFormatConverter().ok()?;
        conv.Initialize(&frame, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut b = Bgra::new(w, h);
        conv.CopyPixels(std::ptr::null(), w * 4, &mut b.px).ok()?;
        Some(b)
    }
}

/// Where a file goes and how: PNG keeps every pixel; JPEG is smaller (`quality`: 1 to 100).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg(u8),
}

impl Format {
    pub fn ext(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpeg(_) => "jpg",
        }
    }
    /// The format a file name asks for (PNG unless it ends like a JPEG).
    pub fn of(path: &Path, quality: u8) -> Format {
        let e = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        if matches!(e.as_str(), "jpg" | "jpeg" | "jpe" | "jfif") { Format::Jpeg(quality) } else { Format::Png }
    }
}

fn encode_source(f: &IWICImagingFactory, src: &IWICBitmapSource, w: u32, h: u32, how: Format) -> Option<Vec<u8>> {
    unsafe {
        let stream: IStream = SHCreateMemStream(None)?;
        let id = if how == Format::Png { GUID_ContainerFormatPng } else { GUID_ContainerFormatJpeg };
        let enc = f.CreateEncoder(&id, std::ptr::null()).ok()?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache).ok()?;
        let mut frame: Option<IWICBitmapFrameEncode> = None;
        let mut opts: Option<IPropertyBag2> = None;
        enc.CreateNewFrame(&mut frame, &mut opts).ok()?;
        let frame = frame?;
        if let (Format::Jpeg(q), Some(bag)) = (how, &opts) {
            let mut name: Vec<u16> = "ImageQuality\0".encode_utf16().collect();
            let opt = PROPBAG2 { pstrName: PWSTR(name.as_mut_ptr()), ..Default::default() };
            let _ = bag.Write(1, &opt, &VARIANT::from(q.clamp(1, 100) as f32 / 100.0));
        }
        frame.Initialize(opts.as_ref()).ok()?;
        frame.SetSize(w, h).ok()?;
        let mut fmt = if how == Format::Png { GUID_WICPixelFormat32bppBGRA } else { GUID_WICPixelFormat24bppBGR };
        frame.SetPixelFormat(&mut fmt).ok()?;
        frame.WriteSource(src, std::ptr::null()).ok()?;
        frame.Commit().ok()?;
        enc.Commit().ok()?;
        let mut size = 0u64;
        stream.Seek(0, STREAM_SEEK_END, Some(&mut size)).ok()?;
        stream.Seek(0, STREAM_SEEK_SET, None).ok()?;
        let mut out = vec![0u8; size as usize];
        let mut read = 0u32;
        stream.Read(out.as_mut_ptr() as _, size as u32, Some(&mut read)).ok().ok()?;
        out.truncate(read as usize);
        (!out.is_empty()).then_some(out)
    }
}

pub fn encode(b: &Bgra, how: Format) -> Option<Vec<u8>> {
    let f = wic()?;
    // (a JPEG has no transparency: over white)
    let flat;
    let b = if how == Format::Png || b.px.as_chunks::<4>().0.iter().all(|p| p[3] == 255) {
        b
    } else {
        flat = over_white(b);
        &flat
    };
    let bmp = unsafe { f.CreateBitmapFromMemory(b.w, b.h, &GUID_WICPixelFormat32bppBGRA, b.w * 4, &b.px) }.ok()?;
    encode_source(&f, &bmp.cast().ok()?, b.w, b.h, how)
}

fn over_white(b: &Bgra) -> Bgra {
    let mut o = b.clone();
    for p in o.px.as_chunks_mut::<4>().0 {
        let a = p[3] as u32;
        for c in &mut p[..3] {
            *c = ((*c as u32 * a + 255 * (255 - a)) / 255) as u8;
        }
        p[3] = 255;
    }
    o
}

/// Its longest side brought down to `max` (the same picture when it is already smaller).
pub fn smaller(b: &Bgra, max: u32) -> Option<Bgra> {
    let long = b.w.max(b.h);
    if long <= max {
        return Some(b.clone());
    }
    let side = |v: u32| ((v as u64 * max as u64 / long as u64) as u32).max(1);
    scaled(b, side(b.w), side(b.h))
}

pub fn scaled(b: &Bgra, w: u32, h: u32) -> Option<Bgra> {
    if !fits(w, h) {
        return None;
    }
    let f = wic()?;
    unsafe {
        let bmp = f.CreateBitmapFromMemory(b.w, b.h, &GUID_WICPixelFormat32bppBGRA, b.w * 4, &b.px).ok()?;
        let s = f.CreateBitmapScaler().ok()?;
        s.Initialize(&bmp, w, h, WICBitmapInterpolationModeFant).ok()?;
        let conv = f.CreateFormatConverter().ok()?;
        conv.Initialize(&s, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut out = Bgra::new(w, h);
        conv.CopyPixels(std::ptr::null(), w * 4, &mut out.px).ok()?;
        Some(out)
    }
}

/// The clipboard's DIB: a BITMAPINFOHEADER, 32 bits, rows from the bottom, opaque (over white).
pub fn to_dib(b: &Bgra) -> Vec<u8> {
    let b = over_white(b);
    let row = b.w as usize * 4;
    let mut out = Vec::with_capacity(40 + b.px.len());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(b.w as i32).to_le_bytes());
    out.extend_from_slice(&(b.h as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // BI_RGB
    out.extend_from_slice(&(b.px.len() as u32).to_le_bytes());
    out.extend_from_slice(&[0u8; 16]); // resolution, colours
    for y in (0..b.h as usize).rev() {
        out.extend_from_slice(&b.px[y * row..(y + 1) * row]);
    }
    out
}

/// A PNG in the program (its logo) as a source for `Canvas::image`.
pub fn png_source(bytes: &'static [u8]) -> Option<IWICBitmapSource> {
    source(&decode(bytes)?)
}

/// Pixels as a source for `Canvas::image` (premultiplied).
pub fn source(b: &Bgra) -> Option<IWICBitmapSource> {
    let f = wic()?;
    unsafe {
        let bmp = f.CreateBitmapFromMemory(b.w, b.h, &GUID_WICPixelFormat32bppBGRA, b.w * 4, &b.px).ok()?;
        let conv = f.CreateFormatConverter().ok()?;
        conv.Initialize(&bmp, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        // (made whole now: the pixels given may go before the drawing)
        f.CreateBitmapFromSource(&conv, WICBitmapCacheOnLoad).ok()?.cast().ok()
    }
}

/// A picture held by the graphics card for one window. Direct2D can lose its surface at any time: the bitmap is made
/// again when the surface is not the one it was made for.
#[derive(Default)]
pub struct Gpu {
    made: Option<(isize, ID2D1Bitmap)>,
}

impl Gpu {
    pub fn get(&mut self, rt: &ID2D1RenderTarget, b: &Bgra) -> Option<ID2D1Bitmap> {
        let key = rt.as_raw() as isize;
        if self.made.as_ref().is_none_or(|(k, _)| *k != key) {
            self.made = Some((key, upload(rt, b)?));
        }
        self.made.as_ref().map(|(_, b)| b.clone())
    }
}

/// Pixels given to a surface. A picture larger than the card accepts is made smaller (it is only shown).
pub fn upload(rt: &ID2D1RenderTarget, b: &Bgra) -> Option<ID2D1Bitmap> {
    let max = unsafe { rt.GetMaximumBitmapSize() };
    let small;
    let b = if b.w > max || b.h > max {
        small = smaller(b, max)?;
        &small
    } else {
        b
    };
    let premul;
    let px = if b.px.as_chunks::<4>().0.iter().all(|p| p[3] == 255) {
        &b.px
    } else {
        let mut v = b.px.clone();
        for p in v.as_chunks_mut::<4>().0 {
            let a = p[3] as u32;
            for c in &mut p[..3] {
                *c = (*c as u32 * a / 255) as u8;
            }
        }
        premul = v;
        &premul
    };
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    unsafe { rt.CreateBitmap(D2D_SIZE_U { width: b.w, height: b.h }, Some(px.as_ptr() as _), b.w * 4, &props) }.ok()
}

/// Draws a bitmap over the pixels `at`, on a surface aimed at the pictures.
pub fn draw_bitmap(rt: &ID2D1RenderTarget, b: Option<ID2D1Bitmap>, at: Px) {
    draw_bitmap_as(rt, b, at, false);
}

/// The same; `smooth`: its pixels are not those of the screen.
pub fn draw_bitmap_as(rt: &ID2D1RenderTarget, b: Option<ID2D1Bitmap>, at: Px, smooth: bool) {
    let how = if smooth { D2D1_BITMAP_INTERPOLATION_MODE_LINEAR } else { D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR };
    let to = D2D_RECT_F { left: at.x as f32, top: at.y as f32, right: at.right() as f32, bottom: at.bottom() as f32 };
    if let Some(b) = b {
        unsafe { rt.DrawBitmap(&b, Some(&to), 1.0, how, None) };
    }
}

/// Draws on a picture with Direct2D, off screen: `f` receives a surface whose unit is one pixel of the picture.
pub fn draw_on(b: &Bgra, d2d: &ID2D1Factory, f: impl FnOnce(&ID2D1RenderTarget)) -> Option<Bgra> {
    let wic = wic()?;
    unsafe {
        let bmp = wic.CreateBitmap(b.w, b.h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad).ok()?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let rt = d2d.CreateWicBitmapRenderTarget(&bmp, &props).ok()?;
        let base = upload(&rt, b)?;
        rt.BeginDraw();
        rt.Clear(None);
        rt.SetTransform(&Matrix3x2::identity());
        rt.DrawBitmap(
            &base,
            Some(&D2D_RECT_F { left: 0.0, top: 0.0, right: b.w as f32, bottom: b.h as f32 }),
            1.0,
            D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
            None,
        );
        f(&rt);
        rt.EndDraw(None, None).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&bmp, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut out = Bgra::new(b.w, b.h);
        conv.CopyPixels(std::ptr::null(), b.w * 4, &mut out.px).ok()?;
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::area::px;

    fn checks(w: u32, h: u32) -> Bgra {
        let mut b = Bgra::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                b.px[i..i + 4].copy_from_slice(&[(x * 7) as u8, (y * 5) as u8, ((x + y) * 3) as u8, 255]);
            }
        }
        b
    }

    #[test]
    fn a_picture_laid_on_another() {
        let b = checks(40, 30);
        let mut d = Bgra::filled(10, 10, [1, 2, 3]);
        d.paste(&b, -35, 8);
        assert_eq!(d.at(0, 8), b.at(35, 0));
        assert_eq!(d.at(5, 8), Some((3, 2, 1)));
        assert_eq!(b.at(40, 0), None);
    }

    #[test]
    fn two_screens_in_one_picture() {
        let tile = |x, y, c| Tile { at: px(x, y, 10, 10), pic: std::sync::Arc::new(Bgra::filled(10, 10, c)) };
        let t = [tile(-10, 0, [1, 1, 1]), tile(0, 5, [2, 2, 2])];
        let b = compose(&t, px(-5, 0, 10, 15)).unwrap();
        assert_eq!([b.at(0, 0), b.at(5, 5), b.at(5, 0), b.at(0, 14)], [Some((1, 1, 1)), Some((2, 2, 2)), Some((0, 0, 0)), Some((0, 0, 0))]);
        assert!(compose(&t, px(0, 0, 0, 5)).is_none());
    }

    #[test]
    fn files_come_back_the_same() {
        init_thread();
        let b = checks(61, 33);
        let png = encode(&b, Format::Png).unwrap();
        assert_eq!(decode(&png).unwrap(), b, "PNG keeps every pixel");
        let (hi, lo) = (encode(&b, Format::Jpeg(95)).unwrap(), encode(&b, Format::Jpeg(20)).unwrap());
        assert!(lo.len() < hi.len(), "the quality counts");
        let back = decode(&hi).unwrap();
        assert_eq!((back.w, back.h), (61, 33));
        // transparent over white in a JPEG
        let mut t = Bgra::new(16, 16);
        t.px[3] = 0;
        let j = decode(&encode(&t, Format::Jpeg(90)).unwrap()).unwrap();
        assert!(j.at(8, 8).unwrap().0 > 250);
        assert!(decode(b"not a picture").is_none());
        assert!(decode(&png[..40]).is_none());
        assert_eq!(Format::of(Path::new("a.JPEG"), 80), Format::Jpeg(80));
        assert_eq!(Format::of(Path::new("a"), 80), Format::Png);
    }

    #[test]
    fn thumbnails_and_dib() {
        init_thread();
        let b = checks(1000, 10);
        let t = smaller(&b, 100).unwrap();
        assert_eq!((t.w, t.h), (100, 1));
        assert_eq!(smaller(&t, 100).unwrap(), t);
        let d = to_dib(&checks(3, 2));
        assert_eq!(d.len(), 40 + 24);
        assert_eq!(&d[40..44], &checks(3, 2).px[12..16], "rows from the bottom");
    }

    #[test]
    fn huge_sizes_are_refused() {
        assert!(!fits(1 << 20, 1 << 20) && !fits(0, 5) && fits(7680, 4320));
    }
}
