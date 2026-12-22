//! A picture of the clipboard (a screenshot, a picture copied in a browser) as a PNG file.

use std::path::Path;
use windows::{
    Win32::{
        Foundation::{GENERIC_WRITE, HGLOBAL, HWND},
        Graphics::Imaging::{GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA, IWICImagingFactory, WICBitmapEncoderNoCache, WICDecodeMetadataCacheOnLoad},
        System::{
            Com::StructuredStorage::IPropertyBag2,
            DataExchange::{CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW},
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        },
    },
    core::{HSTRING, w},
};

const CF_DIB: u32 = 8;
const CF_DIBV5: u32 = 17;
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

/// The bytes of a format of the clipboard, already open.
unsafe fn bytes(format: u32) -> Option<Vec<u8>> {
    unsafe {
        let mem = HGLOBAL(GetClipboardData(format).ok()?.0);
        let n = GlobalSize(mem);
        let p = GlobalLock(mem) as *const u8;
        if p.is_null() {
            return None;
        }
        let v = std::slice::from_raw_parts(p, n).to_vec();
        let _ = GlobalUnlock(mem);
        (!v.is_empty()).then_some(v)
    }
}

/// The picture of the clipboard: a PNG as it is, or a BMP file made of the pixels Windows keeps. None: no picture.
pub fn read(owner: HWND) -> Option<Vec<u8>> {
    // (test builds: a file stands for the clipboard, the person's is not touched)
    #[cfg(feature = "test-hook")]
    if let Some(f) = std::env::var_os("PLUME_FEX_TEST_CLIP") {
        return std::fs::read(f).ok();
    }
    unsafe {
        let png = RegisterClipboardFormatW(w!("PNG"));
        let has = |f: u32| f != 0 && IsClipboardFormatAvailable(f).is_ok();
        if !has(png) && !has(CF_DIB) {
            return None;
        }
        OpenClipboard(Some(owner)).ok()?;
        let r = if has(png) { bytes(png).filter(|b| b.starts_with(PNG)) } else { None };
        let r = r.or_else(|| bytes(CF_DIB).or_else(|| bytes(CF_DIBV5)).and_then(|d| bmp(&d)));
        let _ = CloseClipboard();
        r
    }
}

/// A BMP file from the pixels of the clipboard (a DIB: the same without its file header).
fn bmp(dib: &[u8]) -> Option<Vec<u8>> {
    let u32_at = |i: usize| dib.get(i..i + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    let header = u32_at(0)?;
    if !(40..=1024).contains(&header) {
        return None;
    }
    let bits = u16::from_le_bytes(dib.get(14..16)?.try_into().ok()?);
    let (compression, used) = (u32_at(16)?, u32_at(32)?);
    // three masks follow the short header of a bitmap "with fields"; a palette follows a picture of few colours
    let masks = if header == 40 && compression == 3 { 12 } else { 0 };
    let palette = match (used, bits) {
        (0, 1..=8) => 1u32 << bits,
        (n, _) if n <= 256 => n,
        _ => 0,
    };
    let at = 14 + header + masks + palette * 4;
    let total = 14 + dib.len();
    if at as usize > total {
        return None;
    }
    let mut out = Vec::with_capacity(total);
    out.extend(b"BM");
    out.extend((total as u32).to_le_bytes());
    out.extend([0; 4]);
    out.extend(at.to_le_bytes());
    out.extend(dib);
    Some(out)
}

/// Writes the picture as a new PNG file. Fails if the file exists.
pub fn save(wic: &IWICImagingFactory, picture: &[u8], to: &Path) -> std::io::Result<()> {
    use std::io::{Error, Write};
    let mut file = std::fs::File::options().write(true).create_new(true).open(to)?;
    if picture.starts_with(PNG) {
        let done = file.write_all(picture);
        drop(file);
        if done.is_err() {
            // (the drive is full: nothing half written stays)
            let _ = std::fs::remove_file(to);
        }
        return done;
    }
    drop(file);
    let go = || unsafe {
        let stream = wic.CreateStream()?;
        stream.InitializeFromMemory(picture)?;
        let frame = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)?.GetFrame(0)?;
        let out = wic.CreateStream()?;
        out.InitializeFromFilename(&HSTRING::from(to), GENERIC_WRITE.0)?;
        let encoder = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&out, WICBitmapEncoderNoCache)?;
        let mut new = None;
        let mut bag: Option<IPropertyBag2> = None;
        encoder.CreateNewFrame(&mut new, &mut bag)?;
        let new = new.ok_or_else(windows::core::Error::empty)?;
        new.Initialize(None)?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        new.SetPixelFormat(&mut format)?;
        new.WriteSource(&frame, std::ptr::null())?;
        new.Commit()?;
        encoder.Commit()
    };
    go().map_err(|e| {
        // (nothing half written stays)
        let _ = std::fs::remove_file(to);
        Error::other(e.message())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::{
        Graphics::Imaging::CLSID_WICImagingFactory,
        System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx},
    };

    /// A screenshot as Windows puts it in the clipboard: 32 bits, from the bottom up, the fourth byte at zero.
    fn dib(w: i32, h: i32) -> Vec<u8> {
        let mut d = vec![];
        d.extend(40u32.to_le_bytes());
        d.extend(w.to_le_bytes());
        d.extend(h.to_le_bytes());
        d.extend(1u16.to_le_bytes());
        d.extend(32u16.to_le_bytes());
        d.extend([0u8; 24]);
        for y in 0..h {
            for _ in 0..w {
                d.extend(if y == h - 1 { [0, 0, 255, 0] } else { [255, 0, 0, 0] });
            }
        }
        d
    }

    #[test]
    fn a_screenshot_becomes_a_png_file() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let wic: IWICImagingFactory = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.unwrap();
        let d = std::env::temp_dir().join(format!("fex-clip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let file = d.join("Pasted image.png");
        save(&wic, &bmp(&dib(5, 3)).unwrap(), &file).unwrap();
        let png = std::fs::read(&file).unwrap();
        assert!(png.starts_with(PNG));
        // 5 x 3, the first line red and opaque
        assert_eq!((u32::from_be_bytes(png[16..20].try_into().unwrap()), u32::from_be_bytes(png[20..24].try_into().unwrap())), (5, 3));
        let mut px = [0u8; 4 * 5 * 3];
        unsafe {
            let frame =
                wic.CreateDecoderFromFilename(&HSTRING::from(file.as_path()), None, windows::Win32::Foundation::GENERIC_READ, WICDecodeMetadataCacheOnLoad);
            let frame = frame.unwrap().GetFrame(0).unwrap();
            frame.CopyPixels(std::ptr::null(), 20, &mut px).unwrap();
        }
        assert_eq!((&px[..4], &px[20..24]), (&[0, 0, 255, 255][..], &[255, 0, 0, 255][..]));
        // a file already there is never written over, a PNG goes as it is
        assert!(save(&wic, &png, &file).is_err());
        save(&wic, &png, &d.join("b.png")).unwrap();
        assert_eq!(std::fs::read(d.join("b.png")).unwrap(), png);
        // bytes that are not a picture leave no file
        assert!(save(&wic, b"BMnot a picture", &d.join("c.png")).is_err() && !d.join("c.png").exists());
        assert!(bmp(&[1, 2, 3]).is_none() && bmp(&[0; 60]).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}
