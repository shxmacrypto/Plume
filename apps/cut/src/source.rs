//! What FFmpeg is given for a media file. Most files are read as they are. Some need help:
//!
//! - a picture FFmpeg cannot loop (HEIC, HEIF, AVIF), one the camera turned (EXIF orientation: FFmpeg turns it, its
//!   probe does not say so, and the picture came out stretched), or one in another colour space (Display P3, Adobe
//!   RGB…): Windows decodes it once, upright and in sRGB, into a PNG of `Stills` in the app's folder;
//! - an HDR film (HDR10, HLG): its frames are brought to the ordinary range by `Hdr::filter`;
//! - an HD film that does not say how its colours are written (`Light::hd`).
//!
//! `look` finds out (on a worker thread) and remembers it for the file as it is now; `of` answers at once.

use crate::{
    ffmpeg::{self, is_picture},
    settings, tools,
};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{LazyLock, Mutex},
    time::SystemTime,
};
use windows::{
    Win32::{
        Foundation::GENERIC_READ,
        Graphics::Imaging::*,
        System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
    },
    core::{HSTRING, Interface},
};

/// The two ways films carry a high dynamic range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hdr {
    Pq,
    Hlg,
}

impl Hdr {
    /// ffprobe's `color_transfer`.
    pub fn from_transfer(s: &str) -> Option<Hdr> {
        match s {
            "smpte2084" => Some(Hdr::Pq),
            "arib-std-b67" => Some(Hdr::Hlg),
            _ => None,
        }
    }
    /// The filters that bring it to the ordinary range (BT.709, 8 bits). The colours are said here: some files only
    /// name their transfer.
    pub fn filter(self) -> String {
        let from = match self {
            Hdr::Pq => "smpte2084",
            Hdr::Hlg => "arib-std-b67",
        };
        format!(
            "zscale=tin={from}:pin=bt2020:min=bt2020nc:t=linear:npl=100,format=gbrpf32le,zscale=p=bt709,tonemap=tonemap=hable:desat=0,zscale=t=bt709:m=bt709:r=tv,format=yuv420p"
        )
    }
}

/// How the light and the colours of a film are written, as its probe said (`ffmpeg::light`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Light {
    pub hdr: Option<Hdr>,
    /// An HD film that does not say how its colours are written (many screen recorders): as HD does (BT.709), which is
    /// how players show it. FFmpeg would take it for old television, and its colours would change.
    pub hd: bool,
    /// It has transparent parts (ProRes 4444…).
    pub clear: bool,
}

/// What was found out about a file.
#[derive(Clone, Debug, PartialEq)]
pub struct Source {
    /// The file to give FFmpeg: the file itself, or its PNG.
    pub input: PathBuf,
    /// The size of the PNG (None: the file's own).
    pub size: Option<(u32, u32)>,
    pub light: Light,
    /// The file it was found out for: its length and date.
    stamp: (u64, Option<SystemTime>),
}

static KNOWN: LazyLock<Mutex<HashMap<PathBuf, Source>>> = LazyLock::new(Mutex::default);

fn stamp(path: &Path) -> (u64, Option<SystemTime>) {
    fs::metadata(path).map_or((0, None), |m| (m.len(), m.modified().ok()))
}

/// What is known of a file (None: nothing yet, or nothing special: it is read as it is).
pub fn of(path: &Path) -> Option<Source> {
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).get(path).cloned()
}

/// The file FFmpeg reads for this one.
pub fn input(path: &Path) -> PathBuf {
    of(path).map_or_else(|| path.to_path_buf(), |s| s.input)
}

pub fn hdr(path: &Path) -> Option<Hdr> {
    of(path).and_then(|s| s.light.hdr)
}

/// What to tell FFmpeg of the colours of a film, before any other filter (it ends with a comma), or nothing.
pub fn colours(path: &Path) -> &'static str {
    if of(path).is_some_and(|s| s.light.hd) { "setparams=colorspace=bt709," } else { "" }
}

/// A film with transparent parts.
pub fn clear(path: &Path) -> bool {
    of(path).is_some_and(|s| s.light.clear)
}

/// The probe of a film said how its light and its colours are.
pub fn film(path: &Path, light: Light) {
    let s = Source { input: path.to_path_buf(), size: None, light, stamp: stamp(path) };
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).insert(path.to_path_buf(), s);
}

/// Finds out what a file needs, once for the file as it is now. An error: it is a picture nothing here can read.
pub fn look(path: &Path) -> Result<(), String> {
    let now = stamp(path);
    if of(path).is_some_and(|s| s.stamp == now && s.input.is_file()) {
        return Ok(());
    }
    if !is_picture(path) {
        film(path, light(path));
        return Ok(());
    }
    let s = match still(path, now)? {
        Some((input, size)) => Source { input, size: Some(size), light: Light::default(), stamp: now },
        None => Source { input: path.to_path_buf(), size: None, light: Light::default(), stamp: now },
    };
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).insert(path.to_path_buf(), s);
    Ok(())
}

fn light(path: &Path) -> Light {
    let out = ffmpeg::command(&tools::ffprobe())
        .args(ffmpeg::MEDIA)
        .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=color_transfer,color_space,pix_fmt,width,height", "-of", "json"])
        .arg(path)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output();
    out.map_or_else(|_| Light::default(), |o| ffmpeg::light(&String::from_utf8_lossy(&o.stdout)))
}

// ───────────────────────── pictures ─────────────────────────

/// The longest side of a PNG: more than any export shows.
const MAX_SIDE: u32 = 8192;
/// What the PNGs may take on the disk; past it the oldest go (they are made again when needed).
const KEPT_BYTES: u64 = 1 << 30;

pub fn stills_dir() -> PathBuf {
    settings::data_dir().join("Stills")
}

/// FFmpeg cannot repeat these: they are made into a PNG whatever they hold.
fn modern(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    matches!(ext.as_str(), "heic" | "heif" | "avif")
}

/// A stable name for a file as it is now (FNV-1a over its path, length and date).
fn name_of(path: &Path, (len, date): (u64, Option<SystemTime>)) -> String {
    let secs = date.and_then(|d| d.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos());
    let text = format!("{}|{len}|{secs}", path.to_string_lossy().to_lowercase());
    let h = text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    format!("{h:016x}.png")
}

/// A picture and its size.
type Still = (PathBuf, (u32, u32));

/// The PNG of a picture that needs one, and its size.
fn still(path: &Path, now: (u64, Option<SystemTime>)) -> Result<Option<Still>, String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let needs = |e: String| if modern(path) { Err(e) } else { Ok(None) };
    let wic: IWICImagingFactory = match unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) } {
        Ok(w) => w,
        Err(e) => return needs(e.message()),
    };
    let dir = stills_dir();
    let out = dir.join(name_of(path, now));
    if let Some(size) = out.is_file().then(|| size_of(&wic, &out)).flatten() {
        return Ok(Some((out, size)));
    }
    let opened = open(&wic, path);
    if let Ok((frame, turn)) = &opened
        && *turn <= 1
        && !modern(path)
        && !plume_ui::colour::has_profile(&wic, frame)
    {
        return Ok(None);
    }
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    make_room(&dir);
    let tmp = dir.join(format!("{}.{:?}.tmp", name_of(path, now), std::thread::current().id()).replace(['(', ')'], ""));
    let made = opened.and_then(|(frame, turn)| write_png(&wic, &frame, turn, &tmp)).or_else(|e| {
        // no codec in Windows for it: FFmpeg reads some of them (AVIF)
        if modern(path) { through_ffmpeg(path, &tmp).ok_or(e) } else { Err(e) }
    });
    let size = made.and_then(|_| size_of(&wic, &tmp).ok_or_else(|| "empty".to_string()));
    match size {
        Ok(size) => {
            fs::rename(&tmp, &out).map_err(|e| e.to_string())?;
            Ok(Some((out, size)))
        }
        Err(_) => {
            let _ = fs::remove_file(&tmp);
            needs("Windows cannot read this picture (its codec may be missing)".into())
        }
    }
}

fn through_ffmpeg(path: &Path, out: &Path) -> Option<()> {
    let ok = ffmpeg::command(&tools::ffmpeg())
        .args(["-hide_banner", "-v", "error", "-y"])
        .args(ffmpeg::MEDIA)
        .arg("-i")
        .arg(path)
        .args(["-frames:v", "1", "-f", "image2", "-update", "1", "-c:v", "png"])
        .arg(out)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    ok.then_some(())
}

/// The first picture of a file, and how much is left to turn it (EXIF, 1 to 8).
fn open(wic: &IWICImagingFactory, path: &Path) -> Result<(IWICBitmapFrameDecode, u16), String> {
    unsafe {
        let dec = wic.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).map_err(|e| e.message())?;
        let frame = dec.GetFrame(0).map_err(|e| e.message())?;
        let turn = plume_ui::colour::turn(&dec, &frame);
        Ok((frame, turn))
    }
}

fn size_of(wic: &IWICImagingFactory, path: &Path) -> Option<(u32, u32)> {
    let (frame, _) = open(wic, path).ok()?;
    let (mut w, mut h) = (0, 0);
    unsafe { frame.GetSize(&mut w, &mut h).ok()? };
    (w > 0 && h > 0).then_some((w, h))
}

/// The picture upright, in sRGB, at most `MAX_SIDE` on its long side.
fn write_png(wic: &IWICImagingFactory, frame: &IWICBitmapFrameDecode, turn: u16, out: &Path) -> Result<(), String> {
    let err = |e: windows::core::Error| e.message();
    unsafe {
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h).map_err(err)?;
        let mut src: IWICBitmapSource = frame.cast().map_err(err)?;
        if w.max(h) > MAX_SIDE {
            let k = MAX_SIDE as f64 / w.max(h) as f64;
            let s = wic.CreateBitmapScaler().map_err(err)?;
            s.Initialize(&src, ((w as f64 * k) as u32).max(1), ((h as f64 * k) as u32).max(1), WICBitmapInterpolationModeFant).map_err(err)?;
            src = s.into();
        }
        src = plume_ui::colour::to_srgb(wic, frame, &src).unwrap_or(src);
        let how = match turn {
            2 => WICBitmapTransformFlipHorizontal.0,
            3 => WICBitmapTransformRotate180.0,
            4 => WICBitmapTransformFlipVertical.0,
            5 => WICBitmapTransformRotate90.0 | WICBitmapTransformFlipHorizontal.0,
            6 => WICBitmapTransformRotate90.0,
            7 => WICBitmapTransformRotate270.0 | WICBitmapTransformFlipHorizontal.0,
            8 => WICBitmapTransformRotate270.0,
            _ => WICBitmapTransformRotate0.0,
        };
        if how != 0 {
            let r = wic.CreateBitmapFlipRotator().map_err(err)?;
            r.Initialize(&src, WICBitmapTransformOptions(how)).map_err(err)?;
            src = r.into();
        }
        save_png(wic, &src, out).map_err(err)
    }
}

/// Writes a picture as PNG (32 bits, its transparency kept).
pub fn save_png(wic: &IWICImagingFactory, src: &IWICBitmapSource, out: &Path) -> windows::core::Result<()> {
    unsafe {
        let conv = wic.CreateFormatConverter()?;
        conv.Initialize(src, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let (mut w, mut h) = (0u32, 0u32);
        conv.GetSize(&mut w, &mut h)?;
        // in memory first: a turned picture read line by line is decoded over and over
        let whole = wic.CreateBitmapFromSource(&conv, WICBitmapCacheOnLoad)?;
        let stream = wic.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(out), windows::Win32::Foundation::GENERIC_WRITE.0)?;
        let enc = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let (mut frame, mut bag) = (None, None);
        enc.CreateNewFrame(&mut frame, &mut bag)?;
        let frame: IWICBitmapFrameEncode = frame.ok_or_else(windows::core::Error::from_win32)?;
        frame.Initialize(bag.as_ref())?;
        frame.SetSize(w, h)?;
        let mut fmt = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut fmt)?;
        frame.WriteSource(&whole, std::ptr::null())?;
        frame.Commit()?;
        enc.Commit()
    }
}

/// Keeps `Stills` under `KEPT_BYTES`: the oldest PNGs that no open project uses go first.
fn make_room(dir: &Path) {
    let used: Vec<PathBuf> = KNOWN.lock().unwrap_or_else(|e| e.into_inner()).values().map(|s| s.input.clone()).collect();
    let mut list: Vec<(SystemTime, u64, PathBuf)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.metadata().ok().map(|m| (m.modified().unwrap_or(SystemTime::UNIX_EPOCH), m.len(), e.path())))
        .collect();
    let mut total: u64 = list.iter().map(|x| x.1).sum();
    list.sort();
    for (_, len, path) in list {
        if total <= KEPT_BYTES {
            break;
        }
        if !used.contains(&path) && fs::remove_file(&path).is_ok() {
            total -= len;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A JPEG that says it was turned (EXIF 6), the size of the picture and which of its corners is red.
    #[test]
    fn a_turned_photo_is_read_upright_and_an_ordinary_one_as_it_is() {
        let dir = std::env::temp_dir().join(format!("plume-cut-stills-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let wic: IWICImagingFactory = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }.unwrap();
        // 4 × 2, its left half red, its right half blue
        let px: Vec<u8> = (0..8).flat_map(|i| if i % 4 < 2 { [0, 0, 255, 255] } else { [255, 0, 0, 255] }).collect();
        let bmp = unsafe { wic.CreateBitmapFromMemory(4, 2, &GUID_WICPixelFormat32bppBGRA, 16, &px) }.unwrap();
        let plain = dir.join("plain.png");
        save_png(&wic, &bmp.cast().unwrap(), &plain).unwrap();
        assert_eq!(still(&plain, stamp(&plain)), Ok(None), "an ordinary picture is given as it is");
        let (frame, turn) = open(&wic, &plain).unwrap();
        assert_eq!(turn, 1);
        // turned a quarter clockwise: 2 × 4, what was on the left is now on top
        let up = dir.join("up.png");
        write_png(&wic, &frame, 6, &up).unwrap();
        assert_eq!(size_of(&wic, &up), Some((2, 4)));
        let (f, _) = open(&wic, &up).unwrap();
        let conv = unsafe { wic.CreateFormatConverter() }.unwrap();
        let mut got = [0u8; 32];
        unsafe {
            conv.Initialize(&f, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).unwrap();
            conv.CopyPixels(std::ptr::null(), 8, &mut got).unwrap();
        }
        assert_eq!((&got[..4], &got[28..]), (&[0u8, 0, 255, 255][..], &[255u8, 0, 0, 255][..]));
        // of the two pictures that say they are to be turned a quarter, Windows gives one as it was taken (TIFF), and one
        // already turned (AVIF): both come out upright, turned once
        for name in ["turned.tif", "turned.avif"] {
            let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates/plume-ui/testdata").join(name);
            let Ok((frame, turn)) = open(&wic, &file) else {
                assert!(name.ends_with("avif"), "{name}");
                println!("skipped: this PC has no AVIF codec");
                continue;
            };
            let up = dir.join(name).with_extension("png");
            write_png(&wic, &frame, turn, &up).unwrap();
            assert_eq!(size_of(&wic, &up), Some((32, 64)), "{name}");
            let (f, _) = open(&wic, &up).unwrap();
            let mut got = vec![0u8; 32 * 64 * 4];
            unsafe { f.CopyPixels(std::ptr::null(), 32 * 4, &mut got).unwrap() };
            let (top, bottom) = (&got[..4], &got[got.len() - 4..]);
            assert!(top[2] > 200 && top[0] < 60 && bottom[0] > 200 && bottom[2] < 60, "{name}: red above blue: {top:?} {bottom:?}");
        }
        // a file that is no picture at all: read as before, unless only Windows could have read it
        let bad = dir.join("bad.jpg");
        fs::write(&bad, b"not a picture").unwrap();
        assert_eq!(still(&bad, stamp(&bad)), Ok(None));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_light_of_a_film() {
        assert_eq!(Hdr::from_transfer("smpte2084"), Some(Hdr::Pq));
        assert_eq!(Hdr::from_transfer("arib-std-b67"), Some(Hdr::Hlg));
        assert_eq!(Hdr::from_transfer("bt709"), None);
        assert!(Hdr::Hlg.filter().contains("tin=arib-std-b67"));
    }
}
