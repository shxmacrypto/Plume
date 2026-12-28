//! Pictures through Windows' own codecs (WIC): JPEG, PNG, GIF (animated too), BMP, TIFF, WebP, HEIC and camera RAW
//! when their codec is installed. Decoding happens off the interface thread and gives plain pixels ([`Px`]); the
//! window turns them into Direct2D bitmaps. Also: thumbnails cached on disk, and rotation written into the file
//! (JPEG: only the EXIF orientation changes, the picture itself is not re-encoded).

use crate::{exif_info, files::long, settings::data_dir};
use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};
use windows::{
    Win32::{
        Foundation::GENERIC_READ,
        Graphics::Imaging::*,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, StructuredStorage::PROPVARIANT},
    },
    core::{GUID, HSTRING, PCWSTR},
};

/// Pixels: BGRA premultiplied, `w * 4` bytes per row.
#[derive(Clone, Default)]
pub struct Px {
    pub w: u32,
    pub h: u32,
    pub data: Vec<u8>,
}

impl std::fmt::Debug for Px {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Px({}x{})", self.w, self.h)
    }
}

impl Px {
    /// The same picture, at most `max` pixels on its long side (Windows' high quality scaler).
    pub fn scaled_to(self, max: u32) -> Px {
        if self.w.max(self.h) <= max || self.w == 0 || self.h == 0 {
            return self;
        }
        let k = max as f64 / self.w.max(self.h) as f64;
        let (nw, nh) = (((self.w as f64 * k).round() as u32).max(1), ((self.h as f64 * k).round() as u32).max(1));
        let scaled = (|| unsafe {
            let wic = wic()?;
            let bmp = wic.CreateBitmapFromMemory(self.w, self.h, &GUID_WICPixelFormat32bppPBGRA, self.w * 4, &self.data).ok()?;
            let s = wic.CreateBitmapScaler().ok()?;
            s.Initialize(&bmp, nw, nh, WICBitmapInterpolationModeFant).ok()?;
            pixels(&s.into())
        })();
        scaled.unwrap_or(self)
    }
    pub fn bytes(&self) -> usize {
        self.data.len()
    }
}

pub fn wic() -> Option<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok() }
}

/// The pixels of a WIC source, converted to BGRA premultiplied.
fn pixels(src: &IWICBitmapSource) -> Option<Px> {
    unsafe {
        let wic = wic()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(src, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
        let (mut w, mut h) = (0, 0);
        conv.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 {
            return None;
        }
        let mut data = vec![0u8; w as usize * h as usize * 4];
        conv.CopyPixels(std::ptr::null(), w * 4, &mut data).ok()?;
        Some(Px { w, h, data })
    }
}

pub const PHOTO_EXT: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "png", "gif", "bmp", "dib", "tif", "tiff", "webp", "heic", "heif", "avif", "ico", "jxr", "wdp", "cr2", "cr3", "nef", "nrw",
    "arw", "dng", "orf", "rw2", "raf", "pef", "srw",
];
pub const VIDEO_EXT: &[&str] = &["mp4", "m4v", "mov", "mkv", "avi", "wmv", "webm", "mpg", "mpeg", "ts", "m2ts", "mts", "3gp", "3g2", "asf"];

fn ext(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}
pub fn is_photo(path: &Path) -> bool {
    PHOTO_EXT.contains(&ext(path).as_str())
}
pub fn is_video(path: &Path) -> bool {
    VIDEO_EXT.contains(&ext(path).as_str())
}
pub fn is_media(path: &Path) -> bool {
    is_photo(path) || is_video(path)
}
pub fn is_jpeg(path: &Path) -> bool {
    matches!(ext(path).as_str(), "jpg" | "jpeg" | "jpe" | "jfif")
}

/// A decoded picture: one frame, or the frames of an animated GIF and how long each one shows.
#[derive(Clone, Debug, Default)]
pub struct Decoded {
    pub frames: Vec<Px>,
    pub delays: Vec<Duration>,
    /// Size of the whole picture as shown (after its orientation), even when `frames` are smaller.
    pub full_w: u32,
    pub full_h: u32,
    /// The decoded frames are the picture at full size.
    pub full: bool,
}

impl Decoded {
    pub fn w(&self) -> u32 {
        self.frames.first().map_or(0, |f| f.w)
    }
    pub fn h(&self) -> u32 {
        self.frames.first().map_or(0, |f| f.h)
    }
    pub fn bytes(&self) -> usize {
        self.frames.iter().map(|f| f.bytes()).sum()
    }
}

/// EXIF orientation (1…8) → WIC's turn and flip (WIC turns first, then flips).
fn transform_of(o: u32) -> WICBitmapTransformOptions {
    match o {
        2 => WICBitmapTransformFlipHorizontal,
        3 => WICBitmapTransformRotate180,
        4 => WICBitmapTransformFlipVertical,
        5 => WICBitmapTransformOptions(WICBitmapTransformRotate90.0 | WICBitmapTransformFlipHorizontal.0),
        6 => WICBitmapTransformRotate90,
        7 => WICBitmapTransformOptions(WICBitmapTransformRotate270.0 | WICBitmapTransformFlipHorizontal.0),
        8 => WICBitmapTransformRotate270,
        _ => WICBitmapTransformRotate0,
    }
}

/// Orientations that swap width and height.
pub fn swaps(o: u32) -> bool {
    matches!(o, 5..=8)
}

fn decoder(wic: &IWICImagingFactory, path: &Path) -> Result<IWICBitmapDecoder, String> {
    unsafe {
        wic.CreateDecoderFromFilename(&HSTRING::from(long(path).as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).map_err(|e| {
            // WINCODEC_ERR_COMPONENTNOTFOUND: no codec for this format on this PC
            if e.code().0 as u32 == 0x8898_2F50 {
                "no codec".to_string()
            } else if std::fs::metadata(path).is_err() {
                "no file".to_string()
            } else {
                e.message()
            }
        })
    }
}

/// The picture with its colours converted to sRGB, the one of the window, when it says its colours are of another space:
/// a photo of a phone (Display P3) or of a camera (Adobe RGB), a scan, a CMYK JPEG. None: nothing to convert.
unsafe fn to_srgb(wic: &IWICImagingFactory, frame: &IWICBitmapFrameDecode, src: &IWICBitmapSource) -> Option<IWICBitmapSource> {
    unsafe {
        let list = color_contexts(wic, frame);
        let said: Vec<(i32, Vec<u8>, u32)> = list.iter().map(|c| profile_of(c)).collect();
        // the profile itself says more than EXIF's colour space beside it
        let at = said
            .iter()
            .position(|(kind, b, _)| *kind == WICColorContextProfile.0 && b.len() >= 128)
            .or_else(|| said.iter().position(|(_, _, exif)| *exif == ADOBE_RGB))?;
        if is_srgb(&said[at].1) {
            return None;
        }
        let srgb = wic.CreateColorContext().ok()?;
        srgb.InitializeFromExifColorSpace(1).ok()?;
        let t = wic.CreateColorTransformer().ok()?;
        t.Initialize(src, &list[at], &srgb, &GUID_WICPixelFormat32bppBGRA).ok()?;
        windows::core::Interface::cast(&t).ok()
    }
}

/// EXIF's colour space for Adobe RGB.
const ADOBE_RGB: u32 = 2;

/// An ICC profile which is sRGB itself, by its name (most pictures that carry a profile carry this one).
fn is_srgb(icc: &[u8]) -> bool {
    let wide: Vec<u8> = b"sRGB".iter().flat_map(|b| [0, *b]).collect();
    let head = &icc[..icc.len().min(4096)];
    head.windows(4).any(|w| w == b"sRGB") || head.windows(8).any(|w| w == wide)
}

/// The date and the size of a file: another program that saves it again changes them.
pub type Stamp = (SystemTime, u64);

pub fn stamp(path: &Path) -> Option<Stamp> {
    let m = std::fs::metadata(path).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// A picture decoded, and what its file was just before.
pub type Reading = (Option<Stamp>, Result<Decoded, String>);

pub fn read(path: &Path, max: u32) -> Reading {
    let was = stamp(path);
    (was, decode(path, max))
}

/// Decodes a picture with at most `max` pixels on its long side (`u32::MAX`: full size), turned as its EXIF says.
pub fn decode(path: &Path, max: u32) -> Result<Decoded, String> {
    let wic = wic().ok_or("WIC")?;
    let dec = decoder(&wic, path)?;
    unsafe {
        let count = dec.GetFrameCount().map_err(|e| e.message())?;
        let gif = dec.GetContainerFormat().ok() == Some(GUID_ContainerFormatGif);
        if gif && count > 1 {
            return gif_frames(&wic, &dec, count, max);
        }
        let frame = dec.GetFrame(0).map_err(|e| e.message())?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h).map_err(|e| e.message())?;
        if w == 0 || h == 0 {
            return Err("empty".into());
        }
        let o = exif_info::orientation(path);
        let mut src: IWICBitmapSource = windows::core::Interface::cast(&frame).map_err(|e: windows::core::Error| e.message())?;
        let big = w.max(h);
        let full = big <= max;
        if !full {
            let k = max as f64 / big as f64;
            let (nw, nh) = (((w as f64 * k).round() as u32).max(1), ((h as f64 * k).round() as u32).max(1));
            let s = wic.CreateBitmapScaler().map_err(|e| e.message())?;
            s.Initialize(&src, nw, nh, WICBitmapInterpolationModeFant).map_err(|e| e.message())?;
            src = s.into();
        }
        if o > 1 {
            let r = wic.CreateBitmapFlipRotator().map_err(|e| e.message())?;
            r.Initialize(&src, transform_of(o)).map_err(|e| e.message())?;
            src = r.into();
        }
        // (a profile Windows cannot follow: the picture shows with its colours as they are)
        let px = to_srgb(&wic, &frame, &src).and_then(|s| pixels(&s)).or_else(|| pixels(&src)).ok_or("pixels")?;
        let (full_w, full_h) = if swaps(o) { (h, w) } else { (w, h) };
        Ok(Decoded { frames: vec![px], delays: vec![], full_w, full_h, full })
    }
}

fn meta_u32(r: &IWICMetadataQueryReader, name: &str) -> Option<u32> {
    let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    let mut v = PROPVARIANT::default();
    unsafe {
        r.GetMetadataByName(PCWSTR(wide.as_ptr()), &mut v).ok()?;
    }
    u32::try_from(&v).ok()
}

/// Largest canvas of an animated GIF, in pixels (256 MB).
const GIF_MAX_PX: u64 = 64 << 20;

/// The frames of an animated GIF, composed as they show (each frame only paints part of the picture).
fn gif_frames(wic: &IWICImagingFactory, dec: &IWICBitmapDecoder, count: u32, max: u32) -> Result<Decoded, String> {
    unsafe {
        let meta = dec.GetMetadataQueryReader().ok();
        let first = dec.GetFrame(0).map_err(|e| e.message())?;
        let (mut fw, mut fh) = (0, 0);
        let _ = first.GetSize(&mut fw, &mut fh);
        let w = meta.as_ref().and_then(|m| meta_u32(m, "/logscrdesc/Width")).filter(|v| *v > 0).unwrap_or(fw).max(1);
        let h = meta.as_ref().and_then(|m| meta_u32(m, "/logscrdesc/Height")).filter(|v| *v > 0).unwrap_or(fh).max(1);
        // a damaged file can claim a picture of up to 65535 x 65535 (17 GB of canvas: failing to get it stops the
        // app): past GIF_MAX_PX, the canvas is only what the frames cover, read from their headers
        let (w, h) = if w as u64 * h as u64 <= GIF_MAX_PX {
            (w, h)
        } else {
            let (mut uw, mut uh) = (1u32, 1u32);
            for i in 0..count {
                let Ok(f) = dec.GetFrame(i) else { break };
                let fm = f.GetMetadataQueryReader().ok();
                let get = |n: &str| fm.as_ref().and_then(|m| meta_u32(m, n)).unwrap_or(0);
                let (mut a, mut b) = (0u32, 0u32);
                let _ = f.GetSize(&mut a, &mut b);
                uw = uw.max(get("/imgdesc/Left").saturating_add(a));
                uh = uh.max(get("/imgdesc/Top").saturating_add(b));
            }
            (uw.min(w), uh.min(h))
        };
        if w as u64 * h as u64 > GIF_MAX_PX {
            return Err("too big".into());
        }
        let (cw, ch) = (w as usize, h as usize);
        let mut canvas = vec![0u8; cw * ch * 4];
        let mut frames = vec![];
        let mut delays = vec![];
        // at most ~300 MB of frames: a very long GIF shows its beginning
        let budget = 300usize << 20;
        let mut used = 0usize;
        for i in 0..count {
            let Ok(frame) = dec.GetFrame(i) else { break };
            let fm = frame.GetMetadataQueryReader().ok();
            let get = |n: &str| fm.as_ref().and_then(|m| meta_u32(m, n));
            let (left, top) = (get("/imgdesc/Left").unwrap_or(0) as usize, get("/imgdesc/Top").unwrap_or(0) as usize);
            let delay = get("/grctlext/Delay").unwrap_or(10);
            let disposal = get("/grctlext/Disposal").unwrap_or(0);
            let (mut sw, mut sh) = (0u32, 0u32);
            if frame.GetSize(&mut sw, &mut sh).is_err() || sw as u64 * sh as u64 > GIF_MAX_PX {
                break;
            }
            let saved = (disposal == 3).then(|| canvas.clone());
            let Some(px) = windows::core::Interface::cast::<IWICBitmapSource>(&frame).ok().and_then(|s| pixels(&s)) else { break };
            for y in 0..px.h as usize {
                let cy = top + y;
                if cy >= ch {
                    break;
                }
                for x in 0..px.w as usize {
                    let cxp = left + x;
                    if cxp >= cw {
                        break;
                    }
                    let s = (y * px.w as usize + x) * 4;
                    if px.data[s + 3] > 0 {
                        let d = (cy * cw + cxp) * 4;
                        canvas[d..d + 4].copy_from_slice(&px.data[s..s + 4]);
                    }
                }
            }
            let shot = Px { w, h, data: canvas.clone() };
            let shot = if w.max(h) > max { shot.scaled_to(max) } else { shot };
            used += shot.bytes();
            frames.push(shot);
            // browsers show 0 or 1 (hundredths) as 0.1 s
            delays.push(Duration::from_millis(if delay <= 1 { 100 } else { delay as u64 * 10 }));
            match disposal {
                2 => {
                    for y in top..(top + px.h as usize).min(ch) {
                        let a = (y * cw + left.min(cw)) * 4;
                        let b = (y * cw + (left + px.w as usize).min(cw)) * 4;
                        canvas[a..b].fill(0);
                    }
                }
                3 => {
                    if let Some(s) = saved {
                        canvas = s;
                    }
                }
                _ => {}
            }
            if used > budget {
                break;
            }
        }
        if frames.is_empty() {
            return Err("gif".into());
        }
        let full = w.max(h) <= max;
        let _ = wic;
        Ok(Decoded { frames, delays, full_w: w, full_h: h, full })
    }
}

/// Size of a picture as shown (after its orientation), read from the header only.
pub fn size_of(path: &Path) -> Option<(u32, u32)> {
    let (w, h) = stored_size(path)?;
    Some(if swaps(exif_info::orientation(path)) { (h, w) } else { (w, h) })
}

/// Width / height of a photo as shown, `turn` being its orientation; 1 (a square) when it cannot be read.
pub fn ratio(path: &Path, turn: u32) -> f32 {
    match stored_size(path) {
        Some((w, h)) if w > 0 && h > 0 => {
            let r = w as f32 / h as f32;
            if swaps(turn) { 1.0 / r } else { r }
        }
        _ => 1.0,
    }
}

fn stored_size(path: &Path) -> Option<(u32, u32)> {
    let wic = wic()?;
    let dec = decoder(&wic, path).ok()?;
    unsafe {
        let f = dec.GetFrame(0).ok()?;
        let (mut w, mut h) = (0, 0);
        f.GetSize(&mut w, &mut h).ok()?;
        Some((w, h))
    }
}

/// FNV-1a: stable keys for cache files and bitmaps.
pub fn fnv(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

pub fn thumbs_dir() -> PathBuf {
    data_dir().join("thumbs2")
}

/// The thumbnails of versions 1 are of no use any more (their colours were not converted, some HEIC were turned twice).
/// Away from the window's thread.
pub fn remove_old_thumbs() {
    let old = data_dir().join("thumbs");
    if old.is_dir() {
        let _ = std::fs::remove_dir_all(old);
    }
}

/// Long side of a thumbnail, in pixels.
pub const THUMB: u32 = 360;

/// The cache key of a file's thumbnail: it changes when the file does.
pub fn thumb_key(path: &Path, mtime: i64, size: u64) -> u64 {
    fnv(&format!("{}|{mtime}|{size}", path.display().to_string().to_lowercase()))
}

/// A thumbnail from the cache, made (and cached) the first time. Videos also give their length.
pub fn thumbnail(path: &Path, key: u64, video: bool) -> Option<(Px, f64)> {
    let dir = thumbs_dir();
    let file = dir.join(format!("{key:016x}.jpg"));
    let dur_file = dir.join(format!("{key:016x}.len"));
    if file.is_file()
        && let Ok(d) = decode(&file, THUMB)
        && let Some(px) = d.frames.into_iter().next()
    {
        let dur = std::fs::read_to_string(&dur_file).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0.0);
        return Some((px, dur));
    }
    let (px, dur) = if video {
        crate::video::thumbnail(path, THUMB)?
    } else {
        let d = decode(path, THUMB).ok()?;
        (d.frames.into_iter().next()?, 0.0)
    };
    let _ = std::fs::create_dir_all(&dir);
    save(&px, &file, Format::Jpeg);
    if video {
        let _ = std::fs::write(&dur_file, format!("{dur:.2}"));
    }
    Some((px, dur))
}

/// Size of the thumbnail cache, in bytes.
pub fn cache_size() -> u64 {
    std::fs::read_dir(thumbs_dir()).map(|rd| rd.flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()).unwrap_or(0)
}

pub fn clear_cache() {
    if let Ok(rd) = std::fs::read_dir(thumbs_dir()) {
        for e in rd.flatten() {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Jpeg,
    Png,
    Bmp,
    Tiff,
}

impl Format {
    fn container(self) -> GUID {
        match self {
            Format::Jpeg => GUID_ContainerFormatJpeg,
            Format::Png => GUID_ContainerFormatPng,
            Format::Bmp => GUID_ContainerFormatBmp,
            Format::Tiff => GUID_ContainerFormatTiff,
        }
    }
}

/// A new empty file beside `path`, to be written whole before it takes `path`'s place: "~name.ext.<pid>-<n>.plume-tmp",
/// made with `create_new`, so a file already there (whatever its name) is never written over.
pub fn temp_beside(path: &Path) -> std::io::Result<PathBuf> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    for n in 0..100 {
        let t = path.with_file_name(format!("~{name}.{}-{n}.plume-tmp", std::process::id()));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&t) {
            Ok(_) => return Ok(t),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("no free name"))
}

/// Writes pixels into a file (through a temporary file, so a failure leaves nothing half written).
pub fn save(px: &Px, path: &Path, format: Format) -> bool {
    let Ok(tmp) = temp_beside(path) else { return false };
    let ok = (|| unsafe {
        let wic = wic()?;
        let bmp = wic.CreateBitmapFromMemory(px.w, px.h, &GUID_WICPixelFormat32bppPBGRA, px.w * 4, &px.data).ok()?;
        write_source(&wic, &bmp.into(), &tmp, format)
    })()
    .is_some();
    if ok && std::fs::rename(&tmp, path).is_ok() {
        return true;
    }
    let _ = std::fs::remove_file(&tmp);
    false
}

unsafe fn write_source(wic: &IWICImagingFactory, src: &IWICBitmapSource, path: &Path, format: Format) -> Option<()> {
    unsafe {
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromFilename(&HSTRING::from(long(path).as_os_str()), windows::Win32::Foundation::GENERIC_WRITE.0).ok()?;
        let enc = wic.CreateEncoder(&format.container(), std::ptr::null()).ok()?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache).ok()?;
        let mut frame = None;
        enc.CreateNewFrame(&mut frame, std::ptr::null_mut()).ok()?;
        let frame = frame?;
        frame.Initialize(None).ok()?;
        let (mut w, mut h) = (0, 0);
        src.GetSize(&mut w, &mut h).ok()?;
        frame.SetSize(w, h).ok()?;
        // JPEG has no transparency: 24 bits; the others keep it
        let mut fmt = if format == Format::Jpeg { GUID_WICPixelFormat24bppBGR } else { GUID_WICPixelFormat32bppBGRA };
        frame.SetPixelFormat(&mut fmt).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(src, &fmt, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
        frame.WriteSource(&conv, std::ptr::null()).ok()?;
        frame.Commit().ok()?;
        enc.Commit().ok()?;
        Some(())
    }
}

/// Bits a pixel takes in a WIC pixel format.
fn bits_per_pixel(wic: &IWICImagingFactory, format: &GUID) -> Option<u32> {
    unsafe {
        let info: IWICPixelFormatInfo = windows::core::Interface::cast(&wic.CreateComponentInfo(format).ok()?).ok()?;
        info.GetBitsPerPixel().ok()
    }
}

/// How a rotation was kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rotated {
    /// In the file, without touching the picture (JPEG's EXIF orientation).
    Lossless,
    /// The file was rewritten (PNG, BMP, TIFF: lossless formats), with its pixel format, colour profile,
    /// resolution and metadata.
    Rewritten,
    /// Only in Plume Media (formats it cannot write).
    ViewOnly,
    /// Nothing was written: rewriting the file would lose this (the person chooses; see `rotate_file_with`).
    WouldLose(Losses),
}

/// What a file rewritten by a rotation could not keep.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Losses {
    /// Its pixel format (16 bits a channel, a palette…): the file format cannot write it back.
    pub depth: bool,
    /// Its colour profile.
    pub profile: bool,
    /// Its metadata (EXIF, XMP, text…).
    pub metadata: bool,
}

impl Losses {
    pub fn any(self) -> bool {
        self.depth || self.profile || self.metadata
    }
}

/// EXIF orientation ↔ (quarter turns clockwise, mirrored first).
pub fn orientation_parts(o: u32) -> (u32, bool) {
    match o {
        2 => (0, true),
        3 => (2, false),
        4 => (2, true),
        5 => (3, true),
        6 => (1, false),
        7 => (1, true),
        8 => (3, false),
        _ => (0, false),
    }
}
pub fn orientation_from(turns: u32, mirrored: bool) -> u32 {
    match (turns % 4, mirrored) {
        (0, false) => 1,
        (1, false) => 6,
        (2, false) => 3,
        (3, false) => 8,
        (0, true) => 2,
        (1, true) => 7,
        (2, true) => 4,
        _ => 5,
    }
}

/// Turns a picture by `turns` quarter turns clockwise, in the file when its format allows it without loss.
/// The file keeps its modification date (the timeline does not move it).
#[cfg_attr(not(test), allow(dead_code))]
pub fn rotate_file(path: &Path, turns: u32) -> Result<Rotated, String> {
    rotate_file_with(path, turns, false)
}

/// As `rotate_file`; `accept_loss`: the person agreed to lose what `Rotated::WouldLose` named.
pub fn rotate_file_with(path: &Path, turns: u32, accept_loss: bool) -> Result<Rotated, String> {
    let turns = turns % 4;
    if turns == 0 {
        return Ok(Rotated::Lossless);
    }
    let modified = std::fs::metadata(path).and_then(|m| m.modified()).ok();
    let keep_date = |p: &Path| {
        if let (Some(t), Ok(f)) = (modified, std::fs::OpenOptions::new().write(true).open(p)) {
            let _ = f.set_modified(t);
        }
    };
    if is_jpeg(path) {
        let data = std::fs::read(path).map_err(|e| e.to_string())?;
        let (t0, m) = orientation_parts(jpeg_orientation(&data).unwrap_or(1));
        let o = orientation_from(t0 + turns, m);
        let out = jpeg_set_orientation(&data, o as u16).ok_or("EXIF")?;
        let tmp = temp_beside(path).map_err(|e| e.to_string())?;
        if let Err(e) = std::fs::write(&tmp, out) {
            let _ = std::fs::remove_file(&tmp);
            return Err(e.to_string());
        }
        // the new file must still open as a picture before it takes the original's place
        if let Err(e) = decode(&tmp, 64) {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
        std::fs::rename(&tmp, path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            e.to_string()
        })?;
        keep_date(path);
        return Ok(Rotated::Lossless);
    }
    let format = match ext(path).as_str() {
        "png" => Format::Png,
        "bmp" | "dib" => Format::Bmp,
        "tif" | "tiff" => Format::Tiff,
        _ => return Ok(Rotated::ViewOnly),
    };
    let wic = wic().ok_or("WIC")?;
    let tmp = temp_beside(path).map_err(|e| e.to_string())?;
    let done = unsafe { rewrite_turned(&wic, path, &tmp, turns, format, accept_loss) };
    match done {
        Turned::Written => {}
        Turned::WouldLose(l) => {
            let _ = std::fs::remove_file(&tmp);
            return Ok(Rotated::WouldLose(l));
        }
        Turned::Failed => {
            let _ = std::fs::remove_file(&tmp);
            return Ok(Rotated::ViewOnly);
        }
        Turned::Bad(e) => {
            let _ = std::fs::remove_file(&tmp);
            return Err(e);
        }
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })?;
    keep_date(path);
    Ok(Rotated::Rewritten)
}

/// How a turned PNG/BMP/TIFF was written.
enum Turned {
    Written,
    /// Not written: this would be lost.
    WouldLose(Losses),
    /// Not a picture WIC can turn and write (several frames, no codec…): turned in Plume Media only.
    Failed,
    /// Written, but what was written is not the picture turned: the original stays.
    Bad(String),
}

/// The colour profiles of a frame (ICC, or EXIF's colour space).
unsafe fn color_contexts(wic: &IWICImagingFactory, frame: &IWICBitmapFrameDecode) -> Vec<IWICColorContext> {
    unsafe {
        let mut n = 0;
        if frame.GetColorContexts(&mut [], &mut n).is_err() || n == 0 {
            return Vec::new();
        }
        let mut cc: Vec<Option<IWICColorContext>> = (0..n.min(16)).map(|_| wic.CreateColorContext().ok()).collect();
        if cc.iter().any(|c| c.is_none()) || frame.GetColorContexts(&mut cc, &mut n).is_err() {
            return Vec::new();
        }
        cc.into_iter().flatten().take(n as usize).collect()
    }
}

/// What a colour profile says, to compare two of them.
unsafe fn profile_of(c: &IWICColorContext) -> (i32, Vec<u8>, u32) {
    unsafe {
        let kind = c.GetType().map_or(-1, |t| t.0);
        let mut len = 0;
        let _ = c.GetProfileBytes(&mut [], &mut len);
        let mut b = vec![0u8; len.min(64 << 20) as usize];
        if !b.is_empty() && c.GetProfileBytes(&mut b, &mut len).is_err() {
            b.clear();
        }
        (kind, b, c.GetExifColorSpace().unwrap_or(0))
    }
}

/// The kinds of metadata blocks of a frame (EXIF, XMP, tEXt, IFD…).
unsafe fn block_kinds(frame: &IWICBitmapFrameDecode) -> (Option<IWICMetadataBlockReader>, Vec<GUID>) {
    unsafe {
        let Ok(r) = windows::core::Interface::cast::<IWICMetadataBlockReader>(frame) else { return (None, Vec::new()) };
        let n = r.GetCount().unwrap_or(0);
        let kinds = (0..n).filter_map(|i| r.GetReaderByIndex(i).ok()?.GetMetadataFormat().ok()).collect();
        (Some(r), kinds)
    }
}

/// TIFF's compression tag → the TIFF encoder's `TiffCompressionMethod` option (WICTiffCompressionOption).
fn tiff_compression(tag: u32) -> Option<u8> {
    Some(match tag {
        1 => 1,
        3 => 2,
        4 => 3,
        5 => 4,
        32773 => 5,
        8 | 32946 => 6,
        _ => return None,
    })
}

/// Sets one option of an encoder frame.
unsafe fn set_option(props: &windows::Win32::System::Com::StructuredStorage::IPropertyBag2, name: &str, v: windows::Win32::System::Variant::VARIANT) {
    use windows::Win32::System::Com::StructuredStorage::PROPBAG2;
    let mut wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    let bag = PROPBAG2 { pstrName: windows::core::PWSTR(wide.as_mut_ptr()), ..Default::default() };
    unsafe {
        let _ = props.Write(1, &bag, &v);
    }
}

/// The picture of `path` turned by `turns` quarter turns, written to `tmp` in the same format with what the
/// original holds besides its pixels: the pixel format (16 bits a channel stays 16 bits, a palette stays a
/// palette), the colour profiles, the resolution (its two values swapped by a quarter turn) and every metadata
/// block (EXIF, XMP, IPTC, PNG text, TIFF tags), copied block by block (IWICMetadataBlockWriter::
/// InitializeFromBlockReader). If the format cannot keep one of them, nothing is written unless `accept_loss`.
/// Then the file written is decoded and compared with the picture turned (size, pixel format, every pixel,
/// profiles, resolution, metadata kinds) before it may replace the original.
unsafe fn rewrite_turned(wic: &IWICImagingFactory, path: &Path, tmp: &Path, turns: u32, format: Format, accept_loss: bool) -> Turned {
    unsafe {
        let Ok(dec) = decoder(wic, path) else { return Turned::Failed };
        if dec.GetFrameCount().ok() != Some(1) {
            return Turned::Failed;
        }
        let Ok(frame) = dec.GetFrame(0) else { return Turned::Failed };
        let Ok(src_fmt) = frame.GetPixelFormat() else { return Turned::Failed };
        let (mut dx, mut dy) = (0.0f64, 0.0f64);
        let _ = frame.GetResolution(&mut dx, &mut dy);
        if turns % 2 == 1 {
            std::mem::swap(&mut dx, &mut dy);
        }
        let contexts = color_contexts(wic, &frame);
        let (blocks, kinds) = block_kinds(&frame);
        let palette = wic.CreatePalette().ok().filter(|p| frame.CopyPalette(p).is_ok());
        let compression = if format == Format::Tiff {
            frame.GetMetadataQueryReader().ok().and_then(|q| meta_u32(&q, "/ifd/{ushort=259}")).and_then(tiff_compression)
        } else {
            None
        };
        let Ok(r) = wic.CreateBitmapFlipRotator() else { return Turned::Failed };
        let t = [WICBitmapTransformRotate0, WICBitmapTransformRotate90, WICBitmapTransformRotate180, WICBitmapTransformRotate270][turns as usize % 4];
        if r.Initialize(&frame, t).is_err() {
            return Turned::Failed;
        }
        // read fully before the file is replaced
        let Ok(bmp) = wic.CreateBitmapFromSource(&r, WICBitmapCacheOnLoad) else { return Turned::Failed };
        let (mut w, mut h) = (0, 0);
        if bmp.GetSize(&mut w, &mut h).is_err() || w == 0 || h == 0 {
            return Turned::Failed;
        }

        let mut loss = Losses::default();
        let fmt = {
            let Ok(stream) = wic.CreateStream() else { return Turned::Failed };
            if stream.InitializeFromFilename(&HSTRING::from(long(tmp).as_os_str()), windows::Win32::Foundation::GENERIC_WRITE.0).is_err() {
                return Turned::Failed;
            }
            let Ok(enc) = wic.CreateEncoder(&format.container(), std::ptr::null()) else { return Turned::Failed };
            if enc.Initialize(&stream, WICBitmapEncoderNoCache).is_err() {
                return Turned::Failed;
            }
            let (mut f, mut props) = (None, None);
            if enc.CreateNewFrame(&mut f, &mut props).is_err() {
                return Turned::Failed;
            }
            let Some(f) = f else { return Turned::Failed };
            if let Some(props) = &props {
                if format == Format::Bmp {
                    // BMP keeps an alpha channel only with this header
                    set_option(props, "EnableV5Header32bppBGRA", true.into());
                }
                if let Some(c) = compression {
                    set_option(props, "TiffCompressionMethod", c.into());
                }
            }
            if f.Initialize(props.as_ref()).is_err() || f.SetSize(w, h).is_err() {
                return Turned::Failed;
            }
            if dx > 0.0 && dy > 0.0 {
                let _ = f.SetResolution(dx, dy);
            }
            let mut fmt = src_fmt;
            if f.SetPixelFormat(&mut fmt).is_err() {
                return Turned::Failed;
            }
            loss.depth = fmt != src_fmt;
            if let Some(p) = &palette
                && fmt == src_fmt
                && f.SetPalette(p).is_err()
            {
                loss.depth = true;
            }
            if !contexts.is_empty() {
                let list: Vec<Option<IWICColorContext>> = contexts.iter().cloned().map(Some).collect();
                loss.profile = f.SetColorContexts(&list).is_err();
            }
            if let Some(b) = &blocks
                && !kinds.is_empty()
            {
                loss.metadata = match windows::core::Interface::cast::<IWICMetadataBlockWriter>(&f) {
                    Ok(wr) => wr.InitializeFromBlockReader(b).is_err(),
                    Err(_) => true,
                };
            }
            if loss.any() && !accept_loss {
                return Turned::WouldLose(loss);
            }
            let src: IWICBitmapSource = if fmt == src_fmt {
                bmp.clone().into()
            } else {
                let Ok(conv) = wic.CreateFormatConverter() else { return Turned::Failed };
                if conv.Initialize(&bmp, &fmt, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).is_err() {
                    return Turned::Failed;
                }
                conv.into()
            };
            if f.WriteSource(&src, std::ptr::null()).is_err() || f.Commit().is_err() || enc.Commit().is_err() {
                return Turned::Failed;
            }
            fmt
        };
        drop(blocks);
        drop(frame);
        drop(dec);
        // the file written, read back
        let want: IWICBitmapSource = if fmt == src_fmt {
            bmp.into()
        } else {
            match wic.CreateFormatConverter() {
                Ok(conv) if conv.Initialize(&bmp, &fmt, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).is_ok() => conv.into(),
                _ => return Turned::Bad("check".into()),
            }
        };
        let profiles: Vec<_> = if loss.profile { Vec::new() } else { contexts.iter().map(|c| profile_of(c)).collect() };
        let kinds = if loss.metadata { Vec::new() } else { kinds };
        match check_written(wic, tmp, &want, fmt, (w, h), (dx, dy), &profiles, &kinds) {
            Ok(()) => Turned::Written,
            Err(e) => Turned::Bad(e),
        }
    }
}

/// The file at `tmp` holds exactly `want` (pixel for pixel, in `fmt`), with these profiles, this resolution and
/// at least these kinds of metadata blocks.
#[allow(clippy::too_many_arguments)]
unsafe fn check_written(
    wic: &IWICImagingFactory,
    tmp: &Path,
    want: &IWICBitmapSource,
    fmt: GUID,
    size: (u32, u32),
    dpi: (f64, f64),
    profiles: &[(i32, Vec<u8>, u32)],
    kinds: &[GUID],
) -> Result<(), String> {
    unsafe {
        let bad = |what: &str| Err(format!("the rotated file differs: {what}"));
        let dec = decoder(wic, tmp)?;
        if dec.GetFrameCount().ok() != Some(1) {
            return bad("frames");
        }
        let f = dec.GetFrame(0).map_err(|e| e.message())?;
        let (mut w, mut h) = (0, 0);
        f.GetSize(&mut w, &mut h).map_err(|e| e.message())?;
        if (w, h) != size {
            return bad("size");
        }
        if f.GetPixelFormat().ok() != Some(fmt) {
            return bad("pixel format");
        }
        let (mut dx, mut dy) = (0.0f64, 0.0f64);
        let _ = f.GetResolution(&mut dx, &mut dy);
        if dpi.0 > 0.0 && dpi.1 > 0.0 && ((dx - dpi.0).abs() > 0.05 || (dy - dpi.1).abs() > 0.05) {
            return bad("resolution");
        }
        let got: Vec<_> = color_contexts(wic, &f).iter().map(|c| profile_of(c)).collect();
        if got != profiles {
            return bad("colour profile");
        }
        let (_, got) = block_kinds(&f);
        if kinds.iter().any(|k| !got.contains(k)) {
            return bad("metadata");
        }
        let bpp = bits_per_pixel(wic, &fmt).ok_or("pixel format")?;
        let stride = (w as u64 * bpp as u64).div_ceil(8);
        let band = (((8u64 << 20) / stride.max(1)).max(1)).min(h as u64) as u32;
        let stride = u32::try_from(stride).map_err(|_| "too big")?;
        let (mut a, mut b) = (vec![0u8; stride as usize * band as usize], vec![0u8; stride as usize * band as usize]);
        let mut y = 0;
        while y < h {
            let n = band.min(h - y);
            let rc = WICRect { X: 0, Y: y as i32, Width: w as i32, Height: n as i32 };
            let len = stride as usize * n as usize;
            want.CopyPixels(&rc, stride, &mut a[..len]).map_err(|e| e.message())?;
            f.CopyPixels(&rc, stride, &mut b[..len]).map_err(|e| e.message())?;
            if a[..len] != b[..len] {
                return bad("pixels");
            }
            y += n;
        }
        Ok(())
    }
}

/// Where the EXIF block (TIFF header onward) of a JPEG starts and ends, and where its APP1 segment starts.
fn jpeg_exif(data: &[u8]) -> Option<(usize, usize, usize)> {
    if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
        return None;
    }
    let mut i = 2;
    while i + 4 <= data.len() {
        if data[i] != 0xFF {
            return None;
        }
        let marker = data[i + 1];
        if marker == 0xDA || marker == 0xD9 {
            return None; // picture data: no EXIF before it
        }
        let len = u16::from_be_bytes([data[i + 2], data[i + 3]]) as usize;
        if len < 2 || i + 2 + len > data.len() {
            return None;
        }
        let body = &data[i + 4..i + 2 + len];
        if marker == 0xE1 && body.starts_with(b"Exif\0\0") {
            return Some((i, i + 10, i + 2 + len));
        }
        i += 2 + len;
    }
    None
}

struct Tiff<'a> {
    d: &'a [u8],
    le: bool,
}
impl Tiff<'_> {
    fn u16(&self, at: usize) -> Option<u16> {
        let b = self.d.get(at..at + 2)?;
        Some(if self.le { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) })
    }
    fn u32(&self, at: usize) -> Option<u32> {
        let b = self.d.get(at..at + 4)?;
        Some(if self.le { u32::from_le_bytes([b[0], b[1], b[2], b[3]]) } else { u32::from_be_bytes([b[0], b[1], b[2], b[3]]) })
    }
}

fn tiff(d: &[u8]) -> Option<Tiff<'_>> {
    let le = match d.get(0..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    Some(Tiff { d, le })
}

/// The orientation written in a JPEG's EXIF.
pub fn jpeg_orientation(data: &[u8]) -> Option<u32> {
    let (_, a, b) = jpeg_exif(data)?;
    let t = tiff(&data[a..b])?;
    let ifd = t.u32(4)? as usize;
    let n = t.u16(ifd)? as usize;
    (0..n).find_map(|k| {
        let e = ifd + 2 + k * 12;
        (t.u16(e)? == 0x0112).then(|| t.u16(e + 8).map(|v| v as u32)).flatten()
    })
}

/// A copy of the JPEG with its EXIF orientation set to `o`: in place when the tag is there; otherwise the first
/// directory is copied, with the tag, to the end of the EXIF block (nothing else moves, so no offset breaks);
/// and a JPEG without EXIF gets a minimal one.
pub fn jpeg_set_orientation(data: &[u8], o: u16) -> Option<Vec<u8>> {
    let Some((app1, a, b)) = jpeg_exif(data) else {
        if data.len() < 4 || data[0] != 0xFF || data[1] != 0xD8 {
            return None;
        }
        // after a JFIF APP0 if there is one
        let mut at = 2;
        if data[2] == 0xFF && data[3] == 0xE0 && data.len() > 6 {
            at = 4 + u16::from_be_bytes([data[4], data[5]]) as usize;
        }
        // the segment must end inside the file, on the next marker: a lying length is not spliced into
        if data.get(at) != Some(&0xFF) {
            return None;
        }
        let mut seg = vec![0xFF, 0xE1, 0, 0];
        seg.extend_from_slice(b"Exif\0\0II*\0\x08\0\0\0\x01\0");
        seg.extend_from_slice(&[0x12, 0x01, 3, 0, 1, 0, 0, 0]);
        seg.extend_from_slice(&o.to_le_bytes());
        seg.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
        let len = (seg.len() - 2) as u16;
        seg[2..4].copy_from_slice(&len.to_be_bytes());
        let mut out = Vec::with_capacity(data.len() + seg.len());
        out.extend_from_slice(&data[..at]);
        out.extend_from_slice(&seg);
        out.extend_from_slice(&data[at..]);
        return Some(out);
    };
    let block = &data[a..b];
    let t = tiff(block)?;
    let le = t.le;
    let w16 = |v: u16| if le { v.to_le_bytes() } else { v.to_be_bytes() };
    let w32 = |v: u32| if le { v.to_le_bytes() } else { v.to_be_bytes() };
    let ifd = t.u32(4)? as usize;
    let n = t.u16(ifd)? as usize;
    let mut entries = Vec::with_capacity(n + 1);
    for k in 0..n {
        let e = ifd + 2 + k * 12;
        let tag = t.u16(e)?;
        if tag == 0x0112 {
            // already there: just the value changes (the whole entry inside the EXIF block, or nothing)
            if e + 12 > block.len() {
                return None;
            }
            let mut out = data.to_vec();
            let at = a + e;
            out[at + 2..at + 4].copy_from_slice(&w16(3));
            out[at + 4..at + 8].copy_from_slice(&w32(1));
            out[at + 8..at + 10].copy_from_slice(&w16(o));
            out[at + 10..at + 12].copy_from_slice(&[0, 0]);
            return Some(out);
        }
        entries.push((tag, block.get(e..e + 12)?.to_vec()));
    }
    let next = t.u32(ifd + 2 + n * 12)?;
    let mut ent = Vec::with_capacity(12);
    ent.extend_from_slice(&w16(0x0112));
    ent.extend_from_slice(&w16(3));
    ent.extend_from_slice(&w32(1));
    ent.extend_from_slice(&w16(o));
    ent.extend_from_slice(&[0, 0]);
    entries.push((0x0112, ent));
    entries.sort_by_key(|e| e.0);
    let mut new_block = block.to_vec();
    // directories start on an even offset
    if new_block.len() % 2 == 1 {
        new_block.push(0);
    }
    let at = new_block.len() as u32;
    new_block.extend_from_slice(&w16(entries.len() as u16));
    for (_, e) in &entries {
        new_block.extend_from_slice(e);
    }
    new_block.extend_from_slice(&w32(next));
    new_block[4..8].copy_from_slice(&w32(at));
    let seg_len = new_block.len() + 8;
    if seg_len > 0xFFFF {
        return None;
    }
    let mut out = Vec::with_capacity(data.len() + 16 + entries.len() * 12);
    out.extend_from_slice(&data[..app1]);
    out.extend_from_slice(&[0xFF, 0xE1]);
    out.extend_from_slice(&(seg_len as u16).to_be_bytes());
    out.extend_from_slice(b"Exif\0\0");
    out.extend_from_slice(&new_block);
    out.extend_from_slice(&data[b..]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bare_jpeg() -> Vec<u8> {
        // SOI, a JFIF APP0, then the end: enough for the EXIF code (it stops at SOS or EOI)
        let mut d = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 16];
        d.extend_from_slice(b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
        d.extend_from_slice(&[0xFF, 0xDA, 0, 2, 0xFF, 0xD9]);
        d
    }

    #[test]
    fn orientation_round_trip() {
        for o in 1..=8 {
            let (t, m) = orientation_parts(o);
            assert_eq!(orientation_from(t, m), o);
        }
        // four quarter turns come back
        let (t, m) = orientation_parts(6);
        assert_eq!(orientation_from(t + 3, m), 1);
    }

    #[test]
    fn exif_inserted_then_patched() {
        let d = bare_jpeg();
        assert_eq!(jpeg_orientation(&d), None);
        let d2 = jpeg_set_orientation(&d, 6).unwrap();
        assert_eq!(jpeg_orientation(&d2), Some(6));
        // the JFIF segment stays first
        assert_eq!(&d2[2..4], &[0xFF, 0xE0]);
        let d3 = jpeg_set_orientation(&d2, 3).unwrap();
        assert_eq!(d3.len(), d2.len());
        assert_eq!(jpeg_orientation(&d3), Some(3));
    }

    #[test]
    fn exif_without_orientation_gets_the_tag() {
        // EXIF with one tag (Make → offset to "Plume\0"), big endian
        let mut tiffb = b"MM\0*\0\0\0\x08".to_vec();
        tiffb.extend_from_slice(&[0, 1, 0x01, 0x0F, 0, 2, 0, 0, 0, 6, 0, 0, 0, 26, 0, 0, 0, 0]);
        tiffb.extend_from_slice(b"Plume\0");
        let mut d = vec![0xFF, 0xD8, 0xFF, 0xE1];
        d.extend_from_slice(&((tiffb.len() + 8) as u16).to_be_bytes());
        d.extend_from_slice(b"Exif\0\0");
        d.extend_from_slice(&tiffb);
        d.extend_from_slice(&[0xFF, 0xDA, 0, 2, 0xFF, 0xD9]);
        assert_eq!(jpeg_orientation(&d), None);
        let out = jpeg_set_orientation(&d, 8).unwrap();
        assert_eq!(jpeg_orientation(&out), Some(8));
        // the Make string is still where its offset says
        let (_, a, b) = jpeg_exif(&out).unwrap();
        assert_eq!(&out[a..b][26..31], b"Plume");
        assert!(out.ends_with(&[0xFF, 0xDA, 0, 2, 0xFF, 0xD9]));
    }

    /// M2: a JPEG whose segment lengths lie is refused (no rotation written), never cut past its end or patched
    /// outside its EXIF block.
    #[test]
    fn lying_jpeg_lengths_are_refused() {
        // APP0 says 16 KB, the file is 30 bytes
        let mut d = bare_jpeg();
        d[4..6].copy_from_slice(&0x4000u16.to_be_bytes());
        assert_eq!(jpeg_set_orientation(&d, 6), None);
        // APP0 length lands inside the file but not on a marker
        let mut d = bare_jpeg();
        d[4..6].copy_from_slice(&9u16.to_be_bytes());
        assert_eq!(jpeg_set_orientation(&d, 6), None);
        // an orientation entry cut by the end of its APP1 segment: the bytes after it are not touched
        let mut tiffb = b"MM\0*\0\0\0\x08".to_vec();
        tiffb.extend_from_slice(&[0, 1, 0x01, 0x12, 0, 3]);
        let mut d = vec![0xFF, 0xD8, 0xFF, 0xE1];
        d.extend_from_slice(&((tiffb.len() + 8) as u16).to_be_bytes());
        d.extend_from_slice(b"Exif\0\0");
        d.extend_from_slice(&tiffb);
        d.extend_from_slice(&[0xFF, 0xDA, 0, 2, 0xFF, 0xD9]);
        assert_eq!(jpeg_set_orientation(&d, 6), None);
    }

    /// M2: turning a real JPEG still writes the orientation, and what replaces the file decodes.
    #[test]
    fn rotating_a_jpeg_keeps_a_good_file() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let dir = std::env::temp_dir().join(format!("plume-media-test-rot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.jpg");
        let px = Px { w: 8, h: 4, data: vec![200; 8 * 4 * 4] };
        assert!(save(&px, &p, Format::Jpeg));
        assert_eq!(rotate_file(&p, 1), Ok(Rotated::Lossless));
        assert_eq!(jpeg_orientation(&std::fs::read(&p).unwrap()), Some(6));
        assert!(decode(&p, 64).is_ok());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// T5: rotating writes a temporary file of a new name of its own: files beside the picture, whatever their
    /// name, are never written over or taken away (JPEG, PNG, and a thumbnail written by `save`).
    #[test]
    fn rotating_never_touches_other_files() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let dir = std::env::temp_dir().join(format!("plume-media-test-rot-tmp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let px = Px { w: 8, h: 4, data: vec![200; 8 * 4 * 4] };
        let mut mine = vec![];
        for (name, f) in [("a.jpg", Format::Jpeg), ("b.png", Format::Png)] {
            let p = dir.join(name);
            let stem = p.file_stem().unwrap().to_string_lossy().to_string();
            for other in [dir.join(format!("{stem}.plume-tmp")), dir.join(format!("~{name}.{}-0.plume-tmp", std::process::id()))] {
                std::fs::write(&other, b"someone's file").unwrap();
                mine.push(other);
            }
            assert!(save(&px, &p, f));
            assert!(matches!(rotate_file(&p, 1), Ok(Rotated::Lossless | Rotated::Rewritten)), "{name}");
        }
        for f in &mine {
            assert_eq!(std::fs::read(f).unwrap(), b"someone's file", "{}", f.display());
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2 + mine.len());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// More than 260 characters: decoded, shown small, turned in its file as any other.
    #[test]
    fn a_long_path_is_a_path() {
        com();
        let root = std::env::temp_dir().join(format!("plume-media-long-{}", std::process::id()));
        let dir = (0..4).fold(root.clone(), |d, i| d.join(format!("{i} {}", "x".repeat(60))));
        std::fs::create_dir_all(&dir).unwrap();
        let px = Px { w: 4, h: 2, data: vec![255; 32] };
        for (name, format, how) in [("a.png", Format::Png, Rotated::Rewritten), ("a.jpg", Format::Jpeg, Rotated::Lossless)] {
            let p = dir.join(name);
            assert!(p.as_os_str().len() > 260);
            assert!(save(&px, &p, format), "{name}");
            let d = decode(&p, 100).unwrap();
            assert_eq!((d.full_w, d.full_h), (4, 2), "{name}");
            assert_eq!(size_of(&p), Some((4, 2)), "{name}");
            assert_eq!(rotate_file(&p, 1), Ok(how), "{name}");
            assert_eq!(size_of(&p), Some((2, 4)), "{name}");
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    // ---- M1: a PNG/TIFF turned keeps its depth, colour profile, resolution and metadata ----

    fn crc32(data: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFFu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    }
    /// zlib with "stored" blocks (no compression): enough for PNG.
    fn zlib(data: &[u8]) -> Vec<u8> {
        let mut out = vec![0x78, 0x01];
        let chunks: Vec<&[u8]> = if data.is_empty() { vec![&[]] } else { data.chunks(65535).collect() };
        for (i, c) in chunks.iter().enumerate() {
            out.push(u8::from(i + 1 == chunks.len()));
            out.extend_from_slice(&(c.len() as u16).to_le_bytes());
            out.extend_from_slice(&(!(c.len() as u16)).to_le_bytes());
            out.extend_from_slice(c);
        }
        let (mut a, mut b) = (1u32, 0u32);
        for &x in data {
            a = (a + x as u32) % 65521;
            b = (b + a) % 65521;
        }
        out.extend_from_slice(&((b << 16) | a).to_be_bytes());
        out
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        let mut c = kind.to_vec();
        c.extend_from_slice(body);
        out.extend_from_slice(&c);
        out.extend_from_slice(&crc32(&c).to_be_bytes());
    }
    /// A small ICC profile (header only, no tags): what matters is that its bytes come back.
    fn icc() -> Vec<u8> {
        let mut p = vec![0u8; 132];
        p[0..4].copy_from_slice(&132u32.to_be_bytes());
        p[8] = 2;
        p[12..16].copy_from_slice(b"mntr");
        p[16..20].copy_from_slice(b"RGB ");
        p[20..24].copy_from_slice(b"XYZ ");
        p[36..40].copy_from_slice(b"acsp");
        p[44..48].copy_from_slice(b"Plum");
        p
    }
    /// 16-bit RGB, 3 x 2 pixels, all different.
    fn samples16() -> Vec<u16> {
        (0..18u16).map(|i| i * 3000 + 17).collect()
    }
    /// A 16-bit PNG with an ICC profile, two text chunks and a resolution of 300 x 150 dpi.
    fn png16() -> Vec<u8> {
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&3u32.to_be_bytes());
        ihdr.extend_from_slice(&2u32.to_be_bytes());
        ihdr.extend_from_slice(&[16, 2, 0, 0, 0]);
        chunk(&mut out, b"IHDR", &ihdr);
        let mut iccp = b"Plume test\0\0".to_vec();
        iccp.extend_from_slice(&zlib(&icc()));
        chunk(&mut out, b"iCCP", &iccp);
        let mut phys = Vec::new();
        phys.extend_from_slice(&11811u32.to_be_bytes());
        phys.extend_from_slice(&5906u32.to_be_bytes());
        phys.push(1);
        chunk(&mut out, b"pHYs", &phys);
        chunk(&mut out, b"tEXt", b"Title\0Plume test picture");
        chunk(&mut out, b"tEXt", b"Author\0Plume Media test");
        let s = samples16();
        let mut raw = Vec::new();
        for row in s.chunks(9) {
            raw.push(0);
            for v in row {
                raw.extend_from_slice(&v.to_be_bytes());
            }
        }
        chunk(&mut out, b"IDAT", &zlib(&raw));
        chunk(&mut out, b"IEND", &[]);
        out
    }
    /// A 16-bit RGB TIFF (little endian, uncompressed), 3 x 2, with 300 x 150 dpi, a Make, an ICC profile and an
    /// EXIF directory with the date the picture was taken.
    fn tiff16() -> Vec<u8> {
        let p = icc();
        let pixels: Vec<u8> = samples16().iter().flat_map(|v| v.to_le_bytes()).collect();
        // layout: header 8, IFD at 8 (15 entries), then the values
        let n = 15u16;
        let ifd_end = 8 + 2 + n as u32 * 12 + 4;
        let (bps, make, xres, yres, exif, iccat) = (ifd_end, ifd_end + 6, ifd_end + 12, ifd_end + 20, ifd_end + 28, ifd_end + 28 + 18);
        let date_at = iccat + p.len() as u32;
        let data_at = date_at + 20;
        let mut d = b"II*\0".to_vec();
        d.extend_from_slice(&8u32.to_le_bytes());
        d.extend_from_slice(&n.to_le_bytes());
        let mut e = |tag: u16, typ: u16, count: u32, val: u32| {
            d.extend_from_slice(&tag.to_le_bytes());
            d.extend_from_slice(&typ.to_le_bytes());
            d.extend_from_slice(&count.to_le_bytes());
            d.extend_from_slice(&val.to_le_bytes());
        };
        e(256, 3, 1, 3);
        e(257, 3, 1, 2);
        e(258, 3, 3, bps);
        e(259, 3, 1, 1);
        e(262, 3, 1, 2);
        e(271, 2, 6, make);
        e(273, 4, 1, data_at);
        e(277, 3, 1, 3);
        e(278, 3, 1, 2);
        e(279, 4, 1, pixels.len() as u32);
        e(282, 5, 1, xres);
        e(283, 5, 1, yres);
        e(296, 3, 1, 2);
        e(34665, 4, 1, exif);
        e(34675, 7, p.len() as u32, iccat);
        d.extend_from_slice(&0u32.to_le_bytes());
        assert_eq!(d.len() as u32, bps);
        for _ in 0..3 {
            d.extend_from_slice(&16u16.to_le_bytes());
        }
        d.extend_from_slice(b"Plume\0");
        d.extend_from_slice(&300u32.to_le_bytes());
        d.extend_from_slice(&1u32.to_le_bytes());
        d.extend_from_slice(&150u32.to_le_bytes());
        d.extend_from_slice(&1u32.to_le_bytes());
        // EXIF directory: one entry, DateTimeOriginal
        d.extend_from_slice(&1u16.to_le_bytes());
        d.extend_from_slice(&36867u16.to_le_bytes());
        d.extend_from_slice(&2u16.to_le_bytes());
        d.extend_from_slice(&20u32.to_le_bytes());
        d.extend_from_slice(&date_at.to_le_bytes());
        d.extend_from_slice(&0u32.to_le_bytes());
        assert_eq!(d.len() as u32, iccat);
        d.extend_from_slice(&p);
        d.extend_from_slice(b"2024:01:02 03:04:05\0");
        d.extend_from_slice(&pixels);
        d
    }

    /// What a picture file holds, read back through WIC.
    #[derive(Debug, PartialEq)]
    struct Snap {
        size: (u32, u32),
        format: GUID,
        dpi: (i64, i64),
        profiles: Vec<Vec<u8>>,
        meta: Vec<(String, Option<String>)>,
        pixels: Vec<u8>,
    }

    fn snap(path: &Path, queries: &[&str]) -> Snap {
        unsafe {
            let wic = wic().unwrap();
            let dec = decoder(&wic, path).unwrap();
            let f = dec.GetFrame(0).unwrap();
            let (mut w, mut h) = (0, 0);
            f.GetSize(&mut w, &mut h).unwrap();
            let format = f.GetPixelFormat().unwrap();
            let (mut dx, mut dy) = (0.0, 0.0);
            f.GetResolution(&mut dx, &mut dy).unwrap();
            let mut n = 0;
            let _ = f.GetColorContexts(&mut [], &mut n);
            let mut cc: Vec<Option<IWICColorContext>> = (0..n).map(|_| wic.CreateColorContext().ok()).collect();
            if n > 0 {
                f.GetColorContexts(&mut cc, &mut n).unwrap();
            }
            let profiles = cc
                .iter()
                .flatten()
                .map(|c| {
                    let mut len = 0;
                    let _ = c.GetProfileBytes(&mut [], &mut len);
                    let mut b = vec![0u8; len as usize];
                    let _ = c.GetProfileBytes(&mut b, &mut len);
                    b
                })
                .collect();
            let q = f.GetMetadataQueryReader().ok();
            let meta = queries
                .iter()
                .map(|name| {
                    let v = q.as_ref().and_then(|q| {
                        let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
                        let mut v = PROPVARIANT::default();
                        q.GetMetadataByName(PCWSTR(wide.as_ptr()), &mut v).ok()?;
                        windows::core::BSTR::try_from(&v).ok().map(|b| b.to_string())
                    });
                    (name.to_string(), v)
                })
                .collect();
            let stride = (w * bits_per_pixel(&wic, &format).unwrap()).div_ceil(8);
            let mut pixels = vec![0u8; (stride * h) as usize];
            f.CopyPixels(std::ptr::null(), stride, &mut pixels).unwrap();
            Snap { size: (w, h), format, dpi: ((dx * 10.0).round() as i64, (dy * 10.0).round() as i64), profiles, meta, pixels }
        }
    }

    fn com() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
    }

    /// The Display P3 profile: its primaries (adapted to D50) and a gamma of 2.2.
    fn display_p3() -> Vec<u8> {
        let xyz = |v: [f64; 3]| -> Vec<u8> {
            let mut b = b"XYZ \0\0\0\0".to_vec();
            v.iter().for_each(|x| b.extend_from_slice(&((x * 65536.0).round() as i32).to_be_bytes()));
            b
        };
        let mut desc = b"desc\0\0\0\0\0\0\0\x0bDisplay P3\0".to_vec();
        desc.resize(12 + 11 + 78, 0);
        let gamma = b"curv\0\0\0\0\0\0\0\x01\x02\x33".to_vec();
        let tags: [(&[u8; 4], Vec<u8>); 9] = [
            (b"desc", desc),
            (b"cprt", b"text\0\0\0\0none\0".to_vec()),
            (b"wtpt", xyz([0.9642, 1.0, 0.8249])),
            (b"rXYZ", xyz([0.51512, 0.2412, -0.00105])),
            (b"gXYZ", xyz([0.29198, 0.69225, 0.04189])),
            (b"bXYZ", xyz([0.1571, 0.06657, 0.78407])),
            (b"rTRC", gamma.clone()),
            (b"gTRC", gamma.clone()),
            (b"bTRC", gamma),
        ];
        let mut head = icc()[..128].to_vec();
        head[44..48].fill(0);
        head[8..12].copy_from_slice(&[2, 0x40, 0, 0]);
        // the light of the profile connection space, D50
        head[68..80].copy_from_slice(&xyz([0.9642, 1.0, 0.8249])[8..]);
        let (mut table, mut body) = ((tags.len() as u32).to_be_bytes().to_vec(), vec![]);
        for (name, mut b) in tags {
            table.extend_from_slice(name);
            table.extend_from_slice(&((128 + 4 + 9 * 12 + body.len()) as u32).to_be_bytes());
            table.extend_from_slice(&(b.len() as u32).to_be_bytes());
            b.resize(b.len().next_multiple_of(4), 0);
            body.extend(b);
        }
        let mut p = [head, table, body].concat();
        let n = (p.len() as u32).to_be_bytes();
        p[..4].copy_from_slice(&n);
        p
    }

    /// One grey-red pixel, (200, 100, 100), in a PNG with this profile.
    fn one_pixel(profile: Option<&[u8]>) -> Vec<u8> {
        let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
        chunk(&mut out, b"IHDR", &[0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0]);
        if let Some(p) = profile {
            chunk(&mut out, b"iCCP", &[b"p\0\0".to_vec(), zlib(p)].concat());
        }
        chunk(&mut out, b"IDAT", &zlib(&[0, 200, 100, 100]));
        chunk(&mut out, b"IEND", &[]);
        out
    }

    /// A photo of a phone (Display P3) shows with its true colours, more vivid than the same numbers read as sRGB; a
    /// picture without a profile, or with one Windows cannot follow, shows as it is.
    #[test]
    fn colours_of_another_space_are_converted() {
        com();
        let p = std::env::temp_dir().join(format!("plume-media-p3-{}.png", std::process::id()));
        let shown = |profile: Option<&[u8]>| {
            std::fs::write(&p, one_pixel(profile)).unwrap();
            let d = decode(&p, 64).unwrap();
            let q = &d.frames[0].data;
            [q[2], q[1], q[0]]
        };
        assert_eq!(shown(None), [200, 100, 100]);
        assert_eq!(shown(Some(&icc())), [200, 100, 100]);
        // (by the matrices of the two spaces: about 212, 94, 97)
        let [r, g, b] = shown(Some(&display_p3()));
        assert!((207..=217).contains(&r) && (88..=98).contains(&g) && (91..=101).contains(&b), "{r} {g} {b}");
        let _ = std::fs::remove_file(&p);
    }

    /// A file of the HEIF family (HEIC, AVIF) says how it is turned twice: Windows follows the first, the copy in its
    /// EXIF must not turn it again. 64 x 32, red on the left, to be turned a quarter to the right.
    #[test]
    fn a_heif_picture_is_turned_once() {
        com();
        let hex = [
            "00000020667479706176696600000000617669666d6966316d6961664d413142000001366d657461000000000000002168646c7200000000000000007069637400",
            "0000000000000000000000000000000e7069746d0000000000010000002c696c6f6300000000440000020001000000010000018200000033000200000001000001",
            "5e000000240000004169696e660000000000020000001a696e6665020000000001000061763031436f6c6f720000000019696e6665020000000002000045786966",
            "45786966000000001a69726566000000000000000e636473630002000100010000007469707270000000546970636f000000146973706500000000000000400000",
            "0020000000107069786900000000030808080000000c6176314381000c0000000013636f6c726e636c780001000d0006800000000969726f74030000001869706d",
            "61000000000000000100010501028304850000005f6d646174000000064578696600004d4d002a0000000800010112000300000001000600000000000012000a09",
            "18153ffb4404341a10322417878786218492493e400000dcab517016fce28e8a80ddc7b794bdcefae9f27fae0da498",
        ]
        .concat();
        let bytes: Vec<u8> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect();
        let p = std::env::temp_dir().join(format!("plume-media-turned-{}.avif", std::process::id()));
        std::fs::write(&p, bytes).unwrap();
        assert_eq!(exif_info::copied_turn(&p), Some(6), "the test file itself");
        assert_eq!(exif_info::orientation(&p), 1);
        match decode(&p, 512) {
            Err(e) if e == "no codec" => println!("skipped: this PC has no AVIF codec"),
            d => {
                let d = d.unwrap();
                assert_eq!((d.full_w, d.full_h), (32, 64));
                assert_eq!(size_of(&p), Some((32, 64)));
                let (first, last) = (&d.frames[0].data[..4], d.frames[0].data.last_chunk::<4>().unwrap());
                assert!(first[2] > 200 && first[0] < 60 && last[0] > 200 && last[2] < 60, "red above blue: {first:?} {last:?}");
            }
        }
        let _ = std::fs::remove_file(&p);
    }

    fn turn_checks(name: &str, bytes: &[u8], queries: &[&str]) {
        com();
        let dir = std::env::temp_dir().join(format!("plume-media-m1-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        let before = snap(&p, queries);
        assert!(before.meta.iter().all(|m| m.1.is_some()), "the test file itself: {:?}", before.meta);
        assert_eq!(before.profiles, vec![icc()], "the test file itself");
        assert_eq!(rotate_file(&p, 1), Ok(Rotated::Rewritten), "{name}");
        let once = snap(&p, queries);
        assert_eq!(once.size, (before.size.1, before.size.0), "{name}: size");
        assert_eq!(once.format, before.format, "{name}: pixel format (bit depth)");
        assert_eq!(once.dpi, (before.dpi.1, before.dpi.0), "{name}: resolution");
        assert_eq!(once.profiles, before.profiles, "{name}: colour profile");
        assert_eq!(once.meta, before.meta, "{name}: metadata");
        // the pixels, turned: 16-bit RGB, 6 bytes a pixel; new (x, y) = (h - 1 - y, x)
        let (w, h) = before.size;
        let bpp = 6;
        for y in 0..h {
            for x in 0..w {
                let (nx, ny) = (h - 1 - y, x);
                let a = ((y * w + x) * bpp) as usize;
                let b = ((ny * h + nx) * bpp) as usize;
                assert_eq!(once.pixels[b..b + 6], before.pixels[a..a + 6], "{name}: pixel {x},{y}");
            }
        }
        for _ in 0..3 {
            assert_eq!(rotate_file(&p, 1), Ok(Rotated::Rewritten), "{name}");
        }
        assert_eq!(snap(&p, queries), before, "{name}: four turns bring the picture back as it was");
        // nothing left beside it
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn m1_png16_keeps_depth_profile_resolution_and_text() {
        turn_checks("a.png", &png16(), &["/[0]tEXt/{str=Title}", "/[1]tEXt/{str=Author}"]);
    }

    #[test]
    fn m1_tiff16_keeps_depth_profile_resolution_and_exif() {
        turn_checks("a.tif", &tiff16(), &["/ifd/{ushort=271}", "/ifd/exif/{ushort=36867}"]);
    }

    /// M1: a format that cannot keep something is not rewritten without the person's word.
    #[test]
    fn m1_a_loss_is_asked_never_silent() {
        com();
        // a 32-bit floating point grey TIFF: WIC reads it, its TIFF encoder cannot write it
        let n = 9u16;
        let px: Vec<u8> = [0.0f32, 0.25, 0.5, 0.75, 1.0, 0.125].iter().flat_map(|v| v.to_le_bytes()).collect();
        let data_at = 8 + 2 + n as u32 * 12 + 4;
        let mut d = b"II*\0".to_vec();
        d.extend_from_slice(&8u32.to_le_bytes());
        d.extend_from_slice(&n.to_le_bytes());
        for (tag, typ, val) in
            [(256u16, 3u16, 3u32), (257, 3, 2), (258, 3, 32), (259, 3, 1), (262, 3, 1), (273, 4, data_at), (277, 3, 1), (279, 4, 24), (339, 3, 3)]
        {
            d.extend_from_slice(&tag.to_le_bytes());
            d.extend_from_slice(&typ.to_le_bytes());
            d.extend_from_slice(&1u32.to_le_bytes());
            d.extend_from_slice(&val.to_le_bytes());
        }
        d.extend_from_slice(&0u32.to_le_bytes());
        d.extend_from_slice(&px);
        let dir = std::env::temp_dir().join(format!("plume-media-m1-loss-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("f.tif");
        std::fs::write(&p, &d).unwrap();
        assert!(decode(&p, 64).is_ok(), "the test file itself");
        let r = rotate_file(&p, 1).unwrap();
        assert_eq!(r, Rotated::WouldLose(Losses { depth: true, profile: false, metadata: false }));
        assert_eq!(std::fs::read(&p).unwrap(), d, "the file is untouched until the person says so");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        // the person agreed: rewritten, and what was written decodes turned
        assert_eq!(rotate_file_with(&p, 1, true).unwrap(), Rotated::Rewritten);
        let s = snap(&p, &[]);
        assert_eq!(s.size, (2, 3));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An animated GIF whose "logical screen" is `w` x `h`, with two black 2 x 2 frames at (1, 1).
    fn gif(w: u16, h: u16) -> Vec<u8> {
        let mut d = b"GIF89a".to_vec();
        d.extend_from_slice(&w.to_le_bytes());
        d.extend_from_slice(&h.to_le_bytes());
        d.extend_from_slice(&[0x80, 0, 0, 0, 0, 0, 255, 255, 255]);
        // 3-bit codes, a clear code before each pixel (the table never grows): clear, 0, ×4, end
        let codes = [4u32, 0, 4, 0, 4, 0, 4, 0, 5];
        let (mut bits, mut n, mut lzw) = (0u32, 0, vec![]);
        for c in codes {
            bits |= c << n;
            n += 3;
            while n >= 8 {
                lzw.push(bits as u8);
                bits >>= 8;
                n -= 8;
            }
        }
        if n > 0 {
            lzw.push(bits as u8);
        }
        for _ in 0..2 {
            d.extend_from_slice(&[0x21, 0xF9, 4, 0, 10, 0, 0, 0]);
            d.extend_from_slice(&[0x2C, 1, 0, 1, 0, 2, 0, 2, 0, 0, 2, lzw.len() as u8]);
            d.extend_from_slice(&lzw);
            d.push(0);
        }
        d.push(0x3B);
        d
    }

    /// A damaged GIF that claims an enormous picture around small frames: no canvas of that size is made (65535 x
    /// 65535 would be 17 GB, and failing to get it stops the app), the frames show.
    #[test]
    fn gif_with_a_lying_size() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let dir = std::env::temp_dir().join(format!("plume-media-gif-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // a normal one first: the logical screen is kept when it is a sane size
        let ok = dir.join("ok.gif");
        std::fs::write(&ok, gif(40, 30)).unwrap();
        let d = decode(&ok, 1920).expect("normal gif");
        assert_eq!((d.frames.len(), d.full_w, d.full_h), (2, 40, 30));
        // 12000 x 12000 (576 MB a canvas): the frames' own area is used
        let big = dir.join("big.gif");
        std::fs::write(&big, gif(12000, 12000)).unwrap();
        let t = std::time::Instant::now();
        let d = decode(&big, 1920);
        let took = t.elapsed();
        let _ = std::fs::remove_dir_all(&dir);
        let d = d.expect("damaged gif");
        assert_eq!((d.frames.len(), d.full_w, d.full_h), (2, 3, 3), "took {took:?}");
        assert_eq!((d.frames[0].data[3], d.frames[0].data[(3 + 1) * 4 + 3]), (0, 255), "the frame is drawn at (1, 1)");
    }

    #[test]
    fn kinds() {
        assert!(is_photo(Path::new("a.JPG")));
        assert!(is_video(Path::new("b.mkv")));
        assert!(!is_media(Path::new("c.txt")));
    }
}
