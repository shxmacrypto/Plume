//! Pictures in memory: pixels, PNG and JPEG through Windows Imaging Component, and what the window draws from them.

use std::cell::RefCell;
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

/// Pixels, 4 bytes each (blue, green, red, alpha), rows from the top. Pictures of a video are opaque.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pix {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

/// Larger pictures are not opened (a damaged file can claim any size).
const MAX_PIXELS: u64 = 64 * 1024 * 1024;

impl Pix {
    pub fn new(w: u32, h: u32) -> Pix {
        Pix { w, h, px: vec![0; w as usize * h as usize * 4] }
    }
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

fn wic() -> Option<IWICImagingFactory> {
    WIC.with(|w| {
        let mut w = w.borrow_mut();
        if w.is_none() {
            *w = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.ok();
        }
        w.clone()
    })
}

/// A PNG or a JPEG, as pixels.
pub fn decode(bytes: &[u8]) -> Option<Pix> {
    let f = wic()?;
    unsafe {
        let stream = f.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let s: IStream = stream.cast().ok()?;
        let dec = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnLoad).ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 || w as u64 * h as u64 > MAX_PIXELS {
            return None;
        }
        let conv = f.CreateFormatConverter().ok()?;
        conv.Initialize(&frame, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut b = Pix::new(w, h);
        conv.CopyPixels(std::ptr::null(), w * 4, &mut b.px).ok()?;
        Some(b)
    }
}

/// `jpeg`: its quality, 1 to 100 (the alpha is lost). None: PNG, which keeps every pixel.
pub fn encode(b: &Pix, jpeg: Option<u8>) -> Option<Vec<u8>> {
    let f = wic()?;
    unsafe {
        let bmp = f.CreateBitmapFromMemory(b.w, b.h, &GUID_WICPixelFormat32bppBGRA, b.w * 4, &b.px).ok()?;
        let src: IWICBitmapSource = bmp.cast().ok()?;
        let stream: IStream = SHCreateMemStream(None)?;
        let id = if jpeg.is_none() { GUID_ContainerFormatPng } else { GUID_ContainerFormatJpeg };
        let enc = f.CreateEncoder(&id, std::ptr::null()).ok()?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache).ok()?;
        let mut frame: Option<IWICBitmapFrameEncode> = None;
        let mut opts: Option<IPropertyBag2> = None;
        enc.CreateNewFrame(&mut frame, &mut opts).ok()?;
        let frame = frame?;
        if let (Some(q), Some(bag)) = (jpeg, &opts) {
            let mut name: Vec<u16> = "ImageQuality\0".encode_utf16().collect();
            let opt = PROPBAG2 { pstrName: PWSTR(name.as_mut_ptr()), ..Default::default() };
            let _ = bag.Write(1, &opt, &VARIANT::from(q.clamp(1, 100) as f32 / 100.0));
        }
        frame.Initialize(opts.as_ref()).ok()?;
        frame.SetSize(b.w, b.h).ok()?;
        let mut fmt = if jpeg.is_none() { GUID_WICPixelFormat32bppBGRA } else { GUID_WICPixelFormat24bppBGR };
        frame.SetPixelFormat(&mut fmt).ok()?;
        frame.WriteSource(&src, std::ptr::null()).ok()?;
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

/// Another size, smoothly.
pub fn scaled(b: &Pix, w: u32, h: u32) -> Option<Pix> {
    let f = wic()?;
    unsafe {
        let bmp = f.CreateBitmapFromMemory(b.w, b.h, &GUID_WICPixelFormat32bppBGRA, b.w * 4, &b.px).ok()?;
        let s = f.CreateBitmapScaler().ok()?;
        s.Initialize(&bmp, w.max(1), h.max(1), WICBitmapInterpolationModeFant).ok()?;
        let conv = f.CreateFormatConverter().ok()?;
        conv.Initialize(&s, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut out = Pix::new(w.max(1), h.max(1));
        conv.CopyPixels(std::ptr::null(), out.w * 4, &mut out.px).ok()?;
        Some(out)
    }
}

/// Pixels as a source for `Canvas::image` (premultiplied).
pub fn source(b: &Pix) -> Option<IWICBitmapSource> {
    let f = wic()?;
    unsafe {
        let bmp = f.CreateBitmapFromMemory(b.w, b.h, &GUID_WICPixelFormat32bppBGRA, b.w * 4, &b.px).ok()?;
        let conv = f.CreateFormatConverter().ok()?;
        conv.Initialize(&bmp, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        // (made whole now: the pixels given may go before the drawing)
        f.CreateBitmapFromSource(&conv, WICBitmapCacheOnLoad).ok()?.cast().ok()
    }
}

/// A PNG in the program (its logo) as a source for `Canvas::image`.
pub fn png_source(bytes: &'static [u8]) -> Option<IWICBitmapSource> {
    source(&decode(bytes)?)
}

/// Opaque pixels given to a surface of Direct2D.
pub fn upload(rt: &ID2D1RenderTarget, b: &Pix) -> Option<ID2D1Bitmap> {
    if b.w == 0 || b.h == 0 || b.px.len() < b.w as usize * b.h as usize * 4 {
        return None;
    }
    let props = D2D1_BITMAP_PROPERTIES {
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
        dpiX: 96.0,
        dpiY: 96.0,
    };
    unsafe { rt.CreateBitmap(D2D_SIZE_U { width: b.w, height: b.h }, Some(b.px.as_ptr() as _), b.w * 4, &props) }.ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_come_back_the_same() {
        init_thread();
        let mut b = Pix::new(61, 33);
        for (i, p) in b.px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            *p = [i as u8, (i / 7) as u8, (i / 3) as u8, 255];
        }
        assert_eq!(decode(&encode(&b, None).unwrap()).unwrap(), b, "PNG keeps every pixel");
        let (hi, lo) = (encode(&b, Some(95)).unwrap(), encode(&b, Some(20)).unwrap());
        assert!(lo.len() < hi.len(), "the quality counts");
        let s = scaled(&b, 30, 16).unwrap();
        assert_eq!((s.w, s.h, s.px.len()), (30, 16, 30 * 16 * 4));
        assert!(decode(b"not a picture").is_none() && decode(&hi[..40]).is_none());
        assert!(source(&b).is_some());
    }
}
