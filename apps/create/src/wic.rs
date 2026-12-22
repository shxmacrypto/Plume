//! Files of pictures. Opening goes through Windows' own codecs (WIC): PNG, JPEG, WebP, BMP, GIF (first frame),
//! TIFF, HEIC and AVIF when their codec is installed, turned as the camera says. Export writes PNG and JPEG with WIC
//! and WebP with the pure-Rust image-webp encoder (lossless; a quality below 100 rounds the colours a little first
//! so the file gets smaller). An export never replaces a file: "name (2).png" and so on.

use crate::engine::img::Img;
use std::{
    borrow::Borrow,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        Foundation::GENERIC_READ,
        Graphics::Imaging::*,
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, StructuredStorage::PROPBAG2},
            Variant::VARIANT,
        },
    },
    core::{GUID, HSTRING, PWSTR},
};

pub const OPEN_EXT: &[&str] = &["png", "jpg", "jpeg", "jpe", "jfif", "webp", "bmp", "dib", "gif", "tif", "tiff", "heic", "heif", "avif", "ico", "jxr"];

/// The long side a picture is brought down to when it is bigger (memory and speed stay reasonable).
pub const MAX_SIDE: u32 = 8192;

pub fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

pub fn is_picture(p: &Path) -> bool {
    OPEN_EXT.contains(&ext(p).as_str())
}

fn wic() -> Result<IWICImagingFactory, String> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(|e| e.message()) }
}

fn transform_of(o: u16) -> WICBitmapTransformOptions {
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

/// Opens a picture: its first frame, the right way up, in sRGB, at most [`MAX_SIDE`] pixels on its long side.
pub fn open(path: &Path) -> Result<Img, String> {
    let wic = wic()?;
    unsafe {
        let dec = wic
            .CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)
            .map_err(|e| if e.code().0 as u32 == 0x8898_2F50 { "no codec".to_string() } else { e.message() })?;
        let frame = dec.GetFrame(0).map_err(|e| e.message())?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h).map_err(|e| e.message())?;
        if w == 0 || h == 0 {
            return Err("empty".into());
        }
        let o = plume_ui::colour::turn(&dec, &frame);
        let mut src: IWICBitmapSource = windows::core::Interface::cast(&frame).map_err(|e: windows::core::Error| e.message())?;
        if w.max(h) > MAX_SIDE {
            let k = MAX_SIDE as f64 / w.max(h) as f64;
            let s = wic.CreateBitmapScaler().map_err(|e| e.message())?;
            s.Initialize(&src, ((w as f64 * k).round() as u32).max(1), ((h as f64 * k).round() as u32).max(1), WICBitmapInterpolationModeFant)
                .map_err(|e| e.message())?;
            src = s.into();
        }
        // a photo in another colour space (Display P3, Adobe RGB, CMYK…) comes in as the colours it means
        src = plume_ui::colour::to_srgb(&wic, &frame, &src).unwrap_or(src);
        if o > 1 {
            let r = wic.CreateBitmapFlipRotator().map_err(|e| e.message())?;
            r.Initialize(&src, transform_of(o)).map_err(|e| e.message())?;
            src = r.into();
        }
        let conv = wic.CreateFormatConverter().map_err(|e| e.message())?;
        conv.Initialize(&src, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).map_err(|e| e.message())?;
        let (mut cw, mut ch) = (0, 0);
        conv.GetSize(&mut cw, &mut ch).map_err(|e| e.message())?;
        let mut data = vec![0u8; cw as usize * ch as usize * 4];
        conv.CopyPixels(std::ptr::null(), cw * 4, &mut data).map_err(|e| e.message())?;
        Ok(Img::from_bgra(cw, ch, &data))
    }
}

/// Decodes a picture held in memory, at most `max` pixels on its long side (the app's logo, the recent photos).
pub fn decode_bytes(bytes: &[u8], max: u32) -> Option<Img> {
    unsafe {
        let wic = wic().ok()?;
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let dec = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = dec.GetFrame(0).ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h).ok()?;
        let mut src: IWICBitmapSource = windows::core::Interface::cast(&frame).ok()?;
        if w.max(h) > max {
            let k = max as f64 / w.max(h) as f64;
            let s = wic.CreateBitmapScaler().ok()?;
            s.Initialize(&src, ((w as f64 * k).round() as u32).max(1), ((h as f64 * k).round() as u32).max(1), WICBitmapInterpolationModeFant).ok()?;
            src = s.into();
        }
        src = plume_ui::colour::to_srgb(&wic, &frame, &src).unwrap_or(src);
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&src, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
        let (mut cw, mut ch) = (0, 0);
        conv.GetSize(&mut cw, &mut ch).ok()?;
        let mut data = vec![0u8; cw as usize * ch as usize * 4];
        conv.CopyPixels(std::ptr::null(), cw * 4, &mut data).ok()?;
        Some(Img::from_bgra(cw, ch, &data))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
pub enum Format {
    #[default]
    Png,
    Jpeg,
    Webp,
}

impl Format {
    pub fn ext(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpeg => "jpg",
            Format::Webp => "webp",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Format::Png => "PNG",
            Format::Jpeg => "JPEG",
            Format::Webp => "WebP",
        }
    }
}

/// A path that does not exist yet: the one given, else "name (2).ext", "name (3).ext"…
pub fn unique(path: &Path) -> PathBuf {
    if !path.exists() {
        return path.to_path_buf();
    }
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "image".into());
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    (2..).map(|n| dir.join(format!("{stem} ({n}){ext}"))).find(|p| !p.exists()).unwrap()
}

/// Writes the picture (never over an existing file). `quality` 1 to 100 (JPEG, WebP). Returns the path written.
#[cfg(test)]
pub fn export(img: &Img, path: &Path, format: Format, quality: u32) -> Result<PathBuf, String> {
    export_bands(img.w, img.h, std::iter::once(img), path, format, quality)
}

/// Writes a picture `w` × `h` handed over in bands of rows, top first, each `w` wide (never over an existing file).
/// PNG and JPEG go to the encoder band by band, so a big export never holds the whole picture; WebP's encoder takes
/// it whole. `quality` 1 to 100 (JPEG, WebP). Returns the path written.
pub fn export_bands<B: Borrow<Img>>(w: u32, h: u32, bands: impl IntoIterator<Item = B>, path: &Path, format: Format, quality: u32) -> Result<PathBuf, String> {
    let path = unique(path);
    let tmp = crate::engine::project::temp_beside(&path).map_err(|e| e.to_string())?;
    let r = match format {
        Format::Webp => whole(w, h, bands).and_then(|img| write_webp(&img, &tmp, quality)),
        _ => write_wic(w, h, bands, &tmp, format, quality),
    };
    if let Err(e) = r {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    // the name is taken now; a file that appeared meanwhile is still not replaced
    let path = unique(&path);
    std::fs::rename(&tmp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })?;
    Ok(path)
}

/// The bands put together.
fn whole<B: Borrow<Img>>(w: u32, h: u32, bands: impl IntoIterator<Item = B>) -> Result<Img, String> {
    let mut img = Img::new(w, h);
    let mut at = 0;
    for b in bands {
        let b = b.borrow();
        if b.w != w || at + b.data.len() > img.data.len() {
            return Err("band size".into());
        }
        img.data[at..at + b.data.len()].copy_from_slice(&b.data);
        at += b.data.len();
    }
    if at != img.data.len() {
        return Err("rows missing".into());
    }
    Ok(img)
}

fn write_webp(img: &Img, path: &Path, quality: u32) -> Result<(), String> {
    // fewer distinct colours compress better: drop low bits when the quality allows it
    let bits = match quality {
        95.. => 0,
        80..=94 => 1,
        60..=79 => 2,
        _ => 3,
    };
    let data: Vec<u8> = if bits == 0 {
        img.data.clone()
    } else {
        let half = 1u16 << (bits - 1);
        img.data.iter().enumerate().map(|(i, v)| if i % 4 == 3 { *v } else { (((*v as u16 + half) >> bits) << bits).min(255) as u8 }).collect()
    };
    let opaque = img.data.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
    let f = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let w = std::io::BufWriter::new(f);
    let enc = image_webp::WebPEncoder::new(w);
    if opaque {
        let rgb: Vec<u8> = data.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
        enc.encode(&rgb, img.w, img.h, image_webp::ColorType::Rgb8).map_err(|e| e.to_string())
    } else {
        enc.encode(&data, img.w, img.h, image_webp::ColorType::Rgba8).map_err(|e| e.to_string())
    }
}

fn write_wic<B: Borrow<Img>>(w: u32, h: u32, bands: impl IntoIterator<Item = B>, path: &Path, format: Format, quality: u32) -> Result<(), String> {
    let wic = wic()?;
    let jpeg = format == Format::Jpeg;
    unsafe {
        let stream = wic.CreateStream().map_err(|e| e.message())?;
        stream.InitializeFromFilename(&HSTRING::from(path), windows::Win32::Foundation::GENERIC_WRITE.0).map_err(|e| e.message())?;
        let container: GUID = if jpeg { GUID_ContainerFormatJpeg } else { GUID_ContainerFormatPng };
        let enc = wic.CreateEncoder(&container, std::ptr::null()).map_err(|e| e.message())?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache).map_err(|e| e.message())?;
        let mut frame = None;
        let mut bag = None;
        enc.CreateNewFrame(&mut frame, &mut bag).map_err(|e| e.message())?;
        let frame = frame.ok_or("frame")?;
        if jpeg && let Some(bag) = &bag {
            let mut name: Vec<u16> = "ImageQuality".encode_utf16().chain(Some(0)).collect();
            let opt = PROPBAG2 { pstrName: PWSTR(name.as_mut_ptr()), ..Default::default() };
            let v = VARIANT::from(quality.clamp(1, 100) as f32 / 100.0);
            let _ = bag.Write(1, &opt, &v);
        }
        frame.Initialize(bag.as_ref()).map_err(|e| e.message())?;
        frame.SetSize(w, h).map_err(|e| e.message())?;
        // the encoders' own formats (PNG and JPEG take these as they are): the rows go in as they are drawn
        let want = if jpeg { GUID_WICPixelFormat24bppBGR } else { GUID_WICPixelFormat32bppBGRA };
        let mut fmt = want;
        frame.SetPixelFormat(&mut fmt).map_err(|e| e.message())?;
        if fmt != want {
            return Err("pixel format".into());
        }
        let mut rows = 0;
        for b in bands {
            let b = b.borrow();
            if b.w != w || rows + b.h > h {
                return Err("band size".into());
            }
            // straight pixels: the colour of faint pixels is not rounded away; JPEG has no transparency: on white
            let px: Vec<u8> = if jpeg {
                b.data
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .flat_map(|p| {
                        let a = p[3] as u32;
                        let on_white = |c: u8| ((c as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
                        [on_white(p[2]), on_white(p[1]), on_white(p[0])]
                    })
                    .collect()
            } else {
                b.to_bgra()
            };
            frame.WritePixels(b.h, w * if jpeg { 3 } else { 4 }, &px).map_err(|e| e.message())?;
            rows += b.h;
        }
        if rows != h {
            return Err("rows missing".into());
        }
        frame.Commit().map_err(|e| e.message())?;
        enc.Commit().map_err(|e| e.message())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn com() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
    }

    /// T5: the temporary file of an export is a new name of its own: files already beside the picture, whatever
    /// their name, are never written over or taken away.
    #[test]
    fn an_export_never_touches_other_files() {
        com();
        let dir = std::env::temp_dir().join(format!("plume-create-wic-tmp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mine = [dir.join("pic.plume-tmp"), dir.join(format!("~pic.png.{}-0.plume-tmp", std::process::id()))];
        for f in &mine {
            std::fs::write(f, b"someone's file").unwrap();
        }
        let p = export(&Img::filled(8, 8, [1, 2, 3, 255]), &dir.join("pic.png"), Format::Png, 90).unwrap();
        assert_eq!(p, dir.join("pic.png"));
        for f in &mine {
            assert_eq!(std::fs::read(f).unwrap(), b"someone's file", "{}", f.display());
        }
        // nothing else left behind
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_formats_and_never_overwrite() {
        com();
        let dir = std::env::temp_dir().join(format!("plume-create-wic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut img = Img::filled(64, 32, [30, 120, 220, 255]);
        for y in 0..32 {
            for x in 0..32 {
                img.set(x, y, [240, 40, 40, 255]);
            }
        }
        for f in [Format::Png, Format::Jpeg, Format::Webp] {
            let p = dir.join(format!("out.{}", f.ext()));
            let written = export(&img, &p, f, 90).unwrap();
            assert_eq!(written, p);
            let back = open(&written).unwrap();
            assert_eq!((back.w, back.h), (64, 32));
            let (l, r) = (back.get(10, 16), back.get(50, 16));
            assert!(l[0] > 200 && l[2] < 80, "{f:?} {l:?}");
            assert!(r[2] > 180 && r[0] < 80, "{f:?} {r:?}");
            // a second export does not replace the first
            let again = export(&img, &p, f, 90).unwrap();
            assert_eq!(again, dir.join(format!("out (2).{}", f.ext())));
        }
        // transparency survives PNG; JPEG goes on white
        let clear = Img::new(8, 8);
        let p = export(&clear, &dir.join("clear.png"), Format::Png, 100).unwrap();
        assert_eq!(open(&p).unwrap().get(3, 3)[3], 0);
        let p = export(&clear, &dir.join("clear.jpg"), Format::Jpeg, 100).unwrap();
        assert!(open(&p).unwrap().get(3, 3)[0] > 250);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// W2b: a picture handed to the encoder in bands of rows is the picture written whole, in every format; bands
    /// that do not make the picture are refused and leave no file.
    #[test]
    fn a_picture_written_in_bands_is_the_whole_picture() {
        com();
        let dir = std::env::temp_dir().join(format!("plume-create-wic-bands-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (w, h) = (37u32, 50u32);
        let mut img = Img::new(w, h);
        for y in 0..h {
            for x in 0..w {
                img.set(x, y, [(x * 7) as u8, (y * 5) as u8, ((x + y) * 3) as u8, if y % 9 == 0 { 255 } else { 40 + (y * 4) as u8 }]);
            }
        }
        let bands: Vec<Img> = (0..h).step_by(7).map(|y| img.crop(0, y, w, 7.min(h - y))).collect();
        assert_eq!(bands.len(), 8);
        for f in [Format::Png, Format::Jpeg, Format::Webp] {
            let whole = open(&export(&img, &dir.join(format!("whole.{}", f.ext())), f, 100).unwrap()).unwrap();
            let p = export_bands(w, h, &bands, &dir.join(format!("bands.{}", f.ext())), f, 100).unwrap();
            let parts = open(&p).unwrap();
            assert_eq!((parts.w, parts.h), (w, h), "{f:?}");
            assert!(parts.data == whole.data, "{f:?}: the bands differ from the whole");
            if f == Format::Png {
                assert!(parts.data == img.data, "png: not the pixels given");
            }
            // bands too narrow, or too few rows: refused, nothing left behind
            let narrow = [img.crop(0, 0, w - 1, h)];
            assert!(export_bands(w, h, &narrow, &dir.join(format!("narrow.{}", f.ext())), f, 100).is_err(), "{f:?}");
            assert!(export_bands(w, h, &bands[..7], &dir.join(format!("short.{}", f.ext())), f, 100).is_err(), "{f:?}");
        }
        let mut left: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
        left.sort();
        assert_eq!(left, ["bands.jpg", "bands.png", "bands.webp", "whole.jpg", "whole.png", "whole.webp"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A photo in Display P3 opens as the colours it means, not as if its numbers were sRGB; without a profile not a
    /// pixel changes.
    #[test]
    fn a_photo_in_another_colour_space_opens_in_its_colours() {
        com();
        let dir = std::env::temp_dir().join(format!("plume-create-wic-p3-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let img = Img::filled(8, 8, [200, 100, 50, 255]);
        let plain = export(&img, &dir.join("plain.png"), Format::Png, 100).unwrap();
        assert_eq!(open(&plain).unwrap().data, img.data);
        // the same file with a P3 profile: an iCCP chunk after IHDR
        let bytes = std::fs::read(&plain).unwrap();
        let icc = include_bytes!("../../../crates/plume-ui/testdata/p3.icc");
        let mut chunk = b"iCCPp3\0\0".to_vec();
        chunk.extend(miniz_oxide::deflate::compress_to_vec_zlib(icc, 6));
        let crc = !chunk.iter().fold(!0u32, |c, b| (0..8).fold(c ^ *b as u32, |c, _| if c & 1 == 1 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 }));
        let mut out = bytes[..33].to_vec();
        out.extend((chunk.len() as u32 - 4).to_be_bytes());
        out.extend(chunk);
        out.extend(crc.to_be_bytes());
        // (what Windows wrote about sRGB would contradict it)
        let mut at = 33;
        while at + 8 <= bytes.len() {
            let len = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize + 12;
            if !matches!(&bytes[at + 4..at + 8], b"sRGB" | b"gAMA" | b"cHRM") {
                out.extend(&bytes[at..at + len]);
            }
            at += len;
        }
        let p3 = dir.join("p3.png");
        std::fs::write(&p3, &out).unwrap();
        for got in [open(&p3).unwrap().get(3, 3), decode_bytes(&out, 64).unwrap().get(3, 3)] {
            assert!(got.iter().zip([215i32, 93, 31, 255]).all(|(a, b)| (*a as i32 - b).abs() <= 2), "{got:?}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Photos that say how they are turned open upright: a TIFF, which Windows gives as it was taken, and an AVIF, which
    /// it gives already turned. 64 x 32, red on the left, to be turned a quarter to the right.
    #[test]
    fn a_turned_photo_opens_upright() {
        com();
        for name in ["turned.tif", "turned.avif"] {
            let img = match open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/plume-ui/testdata").join(name)) {
                Err(e) if name.ends_with("avif") && e == "no codec" => {
                    println!("skipped: this PC has no AVIF codec");
                    continue;
                }
                i => i.unwrap(),
            };
            let (top, bottom) = (img.get(2, 2), img.get(29, 61));
            assert_eq!((img.w, img.h), (32, 64), "{name}");
            assert!(top[0] > 200 && top[2] < 60 && bottom[2] > 200 && bottom[0] < 60, "{name}: red above blue: {top:?} {bottom:?}");
        }
    }

    /// A5: the colour of a faint pixel survives an export and an opening (it went through 8-bit premultiplied
    /// pixels: at alpha 3, red 200 came back as 170); JPEG puts it on white in proportion.
    #[test]
    fn faint_pixels_keep_their_colour() {
        com();
        let dir = std::env::temp_dir().join(format!("plume-create-wic-faint-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut img = Img::filled(4, 2, [200, 100, 50, 3]);
        img.set(1, 0, [10, 240, 130, 20]);
        img.set(2, 0, [255, 255, 255, 1]);
        img.set(3, 0, [90, 60, 30, 255]);
        let p = export(&img, &dir.join("faint.png"), Format::Png, 100).unwrap();
        let back = open(&p).unwrap();
        for (x, y) in [(0, 0), (1, 0), (2, 0), (3, 0), (0, 1)] {
            assert_eq!(back.get(x, y), img.get(x, y), "png {x},{y}");
        }
        // the logo and the clipboard decode the same way
        let bytes = std::fs::read(&p).unwrap();
        assert_eq!(decode_bytes(&bytes, 64).unwrap().data, img.data);
        let p = export(&Img::filled(16, 16, [10, 240, 130, 20]), &dir.join("faint.jpg"), Format::Jpeg, 100).unwrap();
        let j = open(&p).unwrap().get(8, 8);
        // 20/255 of (10, 240, 130) over white: about (236, 254, 245)
        let want = [236i32, 254, 245];
        assert!(j.iter().zip(want).all(|(a, b)| (*a as i32 - b).abs() <= 4), "jpeg {j:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
