//! Pictures: album covers (downloaded once into the cache, or taken from the file's tags), their main colors (for
//! the backgrounds and the accent), animated covers (Apple Music's motion artwork, turned by FFmpeg into a few
//! seconds of small JPEG frames) and animated GIF backgrounds. Decoding is Windows' own (WIC).

use crate::{
    library::{self, Track, data_dir},
    net, there, yt,
};
use plume_ui::Color;
use std::{
    collections::{HashMap, HashSet},
    fs::Metadata,
    os::windows::{fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant, SystemTime},
};
use windows::{
    Win32::{
        Graphics::Imaging::*,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    },
    core::{GUID, Interface},
};

#[cfg(test)]
thread_local! {
    /// A test's own folder for what is kept (never the person's).
    static TEST_DIR: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Where the covers and the animated covers are kept.
fn home() -> PathBuf {
    #[cfg(test)]
    if let Some(d) = TEST_DIR.with(|d| d.borrow().clone()) {
        return d;
    }
    data_dir()
}

pub fn covers_dir() -> PathBuf {
    home().join("covers")
}

/// The source of the picture of a music file.
pub fn file_source(p: &Path) -> String {
    format!("file:{}", p.display())
}

/// The names of the kept pictures a song can have, its file there or away (without extension).
pub fn stems(t: &Track) -> impl Iterator<Item = String> {
    t.path.as_deref().map(file_source).into_iter().chain(t.cover.clone()).map(|s| cover_stem(&s))
}

/// The cover source of a song: its URL, or "file:<path>" for a picture inside the file.
pub fn source(t: &Track) -> Option<String> {
    if let Some(p) = t.path.as_ref().filter(|p| there::file(p)) {
        // a downloaded song carries its cover; a scanned one maybe
        return Some(file_source(p));
    }
    t.cover.clone()
}

pub fn key(src: &str) -> u64 {
    yt::fnv(src)
}

/// The cached picture of a source, if it is there.
pub fn cached(src: &str) -> Option<PathBuf> {
    let p = covers_dir().join(format!("{:016x}.img", key(src)));
    p.is_file().then_some(p)
}

/// The picture of a source is not what it was: the kept one goes. False: none was kept.
pub fn forget(src: &str) -> bool {
    let had = cached(src).is_some_and(|p| std::fs::remove_file(p).is_ok());
    let _ = std::fs::remove_file(made_from(src));
    std::fs::remove_file(none_marker(src)).is_ok() || had
}

fn none_marker(src: &str) -> PathBuf {
    covers_dir().join(format!("{:016x}.none", key(src)))
}

/// What the kept picture of a music file (or "it has none") was made from: see `stamp`.
fn made_from(src: &str) -> PathBuf {
    covers_dir().join(format!("{:016x}.from", key(src)))
}

/// Pictures beside a music file, the best first.
const BESIDE: [&str; 5] = ["cover.jpg", "folder.jpg", "cover.png", "front.jpg", "album.jpg"];

/// This file is a picture for the songs beside it.
pub fn is_beside(p: &Path) -> bool {
    p.file_name().and_then(|n| n.to_str()).is_some_and(|n| BESIDE.iter().any(|b| b.eq_ignore_ascii_case(n)))
}

/// The picture for the songs of a folder, among the files read in it.
pub fn beside(files: &[(PathBuf, Metadata)]) -> Option<&Metadata> {
    let named = |b: &str| files.iter().find(|(p, m)| p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(b)) && !library::online(m));
    BESIDE.iter().find_map(|b| named(b)).map(|f| &f.1)
}

/// The same, asked for one song.
fn beside_file(path: &Path) -> Option<(PathBuf, Metadata)> {
    let dir = path.parent()?;
    BESIDE.iter().map(|n| dir.join(n)).find_map(|p| std::fs::metadata(&p).ok().filter(|m| m.is_file() && !library::online(m)).map(|m| (p, m)))
}

/// A music file and the picture beside it, by their sizes and dates: another stamp, another picture maybe.
fn stamp(file: &Metadata, beside: Option<&Metadata>) -> String {
    let one = |m: &Metadata| format!("{} {}", m.file_size(), m.last_write_time());
    format!("{}\n{}", one(file), beside.map(one).unwrap_or_default())
}

/// The pictures kept now, read in one go (a big library is compared with them at each launch).
#[derive(Default)]
pub struct Kept(HashMap<String, KeptOne>);

#[derive(Default)]
struct KeptOne {
    /// When the picture was kept, or found missing.
    at: Option<SystemTime>,
    none: bool,
    /// It says what it was made from (versions before 2.3.1 did not).
    from: bool,
}

impl Kept {
    pub fn read() -> Kept {
        let mut all: HashMap<String, KeptOne> = HashMap::new();
        for e in std::fs::read_dir(covers_dir()).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Some((stem, kind)) = name.split_once('.') else { continue };
            let one = all.entry(stem.to_string()).or_default();
            match kind {
                "from" => one.from = true,
                "img" | "none" => {
                    one.at = e.metadata().and_then(|m| m.modified()).ok();
                    one.none = kind == "none";
                }
                _ => {}
            }
        }
        Kept(all)
    }

    /// What is kept for this music file is not what it, or the picture beside it, says now.
    pub fn old(&self, p: &Path, file: &Metadata, beside: Option<&Metadata>) -> bool {
        let src = file_source(p);
        let Some((one, at)) = self.0.get(&cover_stem(&src)).and_then(|k| Some((k, k.at?))) else { return false };
        if one.from {
            return std::fs::read_to_string(made_from(&src)).is_ok_and(|s| s != stamp(file, beside));
        }
        // (kept by an older version: by the dates, and "none" cannot be with a picture beside)
        one.none && beside.is_some() || [Some(file), beside].into_iter().flatten().any(|m| m.modified().is_ok_and(|t| t > at))
    }
}

/// What asking for a cover gave.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Got {
    There,
    /// This song has none.
    None,
    /// Not known now (no network, a file held or away).
    NotNow,
}

/// The covers asked for that did not come, in this session.
#[derive(Default)]
pub struct Missing {
    none: HashSet<String>,
    later: HashMap<String, Instant>,
}

impl Missing {
    /// One that could not be asked for is asked for again after this long.
    const AGAIN: Duration = Duration::from_secs(60);

    pub fn answered(&mut self, src: &str, got: Got, now: Instant) {
        self.forget(src);
        match got {
            Got::There => {}
            Got::None => drop(self.none.insert(src.into())),
            Got::NotNow => drop(self.later.insert(src.into(), now)),
        }
    }

    /// Not worth asking for now.
    pub fn holds(&self, src: &str, now: Instant) -> bool {
        self.none.contains(src) || self.later.get(src).is_some_and(|t| now.saturating_duration_since(*t) < Self::AGAIN)
    }

    pub fn forget(&mut self, src: &str) {
        self.none.remove(src);
        self.later.remove(src);
    }

    /// The music folders are there again.
    pub fn forget_files(&mut self) {
        self.none.retain(|s| !s.starts_with("file:"));
        self.later.retain(|s, _| !s.starts_with("file:"));
    }
}

/// Fetches a cover into the cache (blocking).
pub fn fetch(src: &str) -> Got {
    if cached(src).is_some() {
        return Got::There;
    }
    if none_marker(src).exists() {
        return Got::None;
    }
    let _ = std::fs::create_dir_all(covers_dir());
    let mut from = None;
    let data = if let Some(path) = src.strip_prefix("pic:") {
        // (the picture chosen in the dialog of a song's information)
        std::fs::read(path).ok()
    } else if let Some(path) = src.strip_prefix("file:") {
        // (away, only online, held by another program: not known now, asked again another time)
        let path = Path::new(path);
        if !there::file(path) || std::fs::File::open(path).is_err() {
            return Got::NotNow;
        }
        let Some(m) = std::fs::metadata(path).ok().filter(|m| !library::online(m)) else { return Got::NotNow };
        let beside = beside_file(path);
        from = Some(stamp(&m, beside.as_ref().map(|b| &b.1)));
        match (embedded(path), beside) {
            (None, Some((p, _))) => match std::fs::read(p) {
                Ok(d) => Some(d),
                Err(_) => return Got::NotNow,
            },
            (d, _) => d,
        }
    } else if src.starts_with("http") {
        match net::get(src) {
            Ok(d) => Some(d).filter(|d| d.len() > 100),
            // the server answered "no such picture": remembered; no network (or it failed): asked again another time
            Err(e) if e.starts_with("HTTP 4") && !["HTTP 408", "HTTP 429"].contains(&e.as_str()) => None,
            Err(_) => return Got::NotNow,
        }
    } else {
        None
    };
    if let Some(f) = from {
        let _ = std::fs::write(made_from(src), f);
    }
    match data {
        Some(d) => {
            let p = covers_dir().join(format!("{:016x}.img", key(src)));
            let tmp = p.with_extension("tmp");
            if std::fs::write(&tmp, d).is_ok() && std::fs::rename(&tmp, &p).is_ok() { Got::There } else { Got::NotNow }
        }
        None => {
            let _ = std::fs::write(none_marker(src), b"");
            Got::None
        }
    }
}

/// The front cover inside a music file.
pub fn embedded(path: &Path) -> Option<Vec<u8>> {
    use lofty::{file::TaggedFileExt, picture::PictureType};
    let f = lofty::read_from_path(path).ok()?;
    let tag = f.primary_tag().or_else(|| f.first_tag())?;
    let pics = tag.pictures();
    pics.iter().find(|p| p.pic_type() == PictureType::CoverFront).or(pics.first()).map(|p| p.data().to_vec())
}

pub fn wic() -> Option<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok() }
}

/// A picture file, scaled to fit `px` on its longer side (premultiplied BGRA, ready for Direct2D).
pub fn decode_file(wic: &IWICImagingFactory, path: &Path, px: u32) -> Option<IWICBitmapSource> {
    unsafe {
        let dec = wic
            .CreateDecoderFromFilename(&windows::core::HSTRING::from(path), None, windows::Win32::Foundation::GENERIC_READ, WICDecodeMetadataCacheOnDemand)
            .ok()?;
        scaled(wic, &dec.GetFrame(0).ok()?.cast().ok()?, px, false)
    }
}

/// The same in the shape of a video (16:9): its middle, without the black bars of an old thumbnail.
pub fn decode_wide(wic: &IWICImagingFactory, path: &Path, px: u32) -> Option<IWICBitmapSource> {
    unsafe {
        let dec = wic
            .CreateDecoderFromFilename(&windows::core::HSTRING::from(path), None, windows::Win32::Foundation::GENERIC_READ, WICDecodeMetadataCacheOnDemand)
            .ok()?;
        scaled(wic, &dec.GetFrame(0).ok()?.cast().ok()?, px, true)
    }
}

/// A picture in memory (`bytes` must live until Direct2D has copied it: the next draw).
pub fn decode_bytes(wic: &IWICImagingFactory, bytes: &[u8], px: u32) -> Option<IWICBitmapSource> {
    unsafe {
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let dec = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        scaled(wic, &dec.GetFrame(0).ok()?.cast().ok()?, px, false)
    }
}

fn scaled(wic: &IWICImagingFactory, src: &IWICBitmapSource, px: u32, wide: bool) -> Option<IWICBitmapSource> {
    unsafe {
        let (mut w, mut h) = (0u32, 0u32);
        src.GetSize(&mut w, &mut h).ok()?;
        // covers are drawn square: a wide picture (a video's) keeps its middle
        let cropped: IWICBitmapSource;
        let (cw, ch) = match wide {
            false => (w.min(h), w.min(h)),
            true if w * 9 > h * 16 => (h * 16 / 9, h),
            true => (w, w * 9 / 16),
        };
        let src = if (cw, ch) != (w, h) && cw > 0 && ch > 0 {
            let clip = wic.CreateBitmapClipper().ok()?;
            let r = WICRect { X: ((w - cw) / 2) as i32, Y: ((h - ch) / 2) as i32, Width: cw as i32, Height: ch as i32 };
            clip.Initialize(src, &r).ok()?;
            cropped = clip.cast().ok()?;
            (w, h) = (cw, ch);
            &cropped
        } else {
            src
        };
        let k = (px as f32 / w.max(h).max(1) as f32).min(1.0);
        let (nw, nh) = (((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1));
        let input: IWICBitmapSource = if k < 1.0 {
            let s = wic.CreateBitmapScaler().ok()?;
            s.Initialize(src, nw, nh, WICBitmapInterpolationModeFant).ok()?;
            s.cast().ok()?
        } else {
            src.clone()
        };
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&input, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
        // decoded now, into memory: the file can go, and drawing does not decode again
        let bmp = wic.CreateBitmapFromSource(&conv, WICBitmapCacheOnLoad).ok()?;
        bmp.cast().ok()
    }
}

/// Pixels of a decoded picture (BGRA).
fn pixels(src: &IWICBitmapSource) -> Option<(u32, u32, Vec<u8>)> {
    unsafe {
        let (mut w, mut h) = (0u32, 0u32);
        src.GetSize(&mut w, &mut h).ok()?;
        let mut buf = vec![0u8; (w * h * 4) as usize];
        src.CopyPixels(std::ptr::null(), w * 4, &mut buf).ok()?;
        Some((w, h, buf))
    }
}

/// A picture from its pixels (premultiplied BGRA).
pub fn from_pixels(wic: &IWICImagingFactory, (w, h, px): &Pixels) -> Option<IWICBitmapSource> {
    unsafe { wic.CreateBitmapFromMemory(*w, *h, &GUID_WICPixelFormat32bppPBGRA, w * 4, px).ok()?.cast().ok() }
}

/// Width, height, premultiplied BGRA.
pub type Pixels = (u32, u32, Vec<u8>);

/// A cover made ready for "Now playing" on another thread: nothing is left to decode or to blur when it is shown.
pub struct Prepared {
    pub big_key: u64,
    /// Until the graphics card has it (2 MB a cover): nothing reads it after.
    big: std::cell::RefCell<Option<Pixels>>,
    path: PathBuf,
    /// Small and softly blurred, to fill the window.
    pub blur_key: u64,
    pub blur: Pixels,
    pub palette: Vec<Color>,
    /// How much of the cover is near black (see [`palette`]).
    pub dark: f32,
    pub at: std::time::Instant,
}

impl Prepared {
    /// The big picture, for the graphics card: its pixels the first time, decoded again if the card lost it since.
    pub fn big(&self, wic: &IWICImagingFactory) -> Option<IWICBitmapSource> {
        match self.big.take() {
            Some(p) => from_pixels(wic, &p),
            None => decode_file(wic, &self.path, BIG),
        }
    }
}

/// The side of the cover of "Now playing" (pixels).
const BIG: u32 = 720;

/// Prepares the cached cover of a source (blocking; COM must be initialised on this thread).
pub fn prepare(src: &str) -> Option<Prepared> {
    let path = cached(src)?;
    let wic = wic()?;
    let big = pixels(&decode_file(&wic, &path, BIG)?)?;
    let mut blur = pixels(&decode_file(&wic, &path, 256)?)?;
    soften(&mut blur);
    let (palette, dark) = palette(&wic, &path);
    let k = key(src);
    Some(Prepared {
        big_key: k ^ 0x0B16_0000_0000_0001,
        big: Some(big).into(),
        path,
        blur_key: k ^ 0x0B1A_0000_0000_0002,
        blur,
        palette,
        dark,
        at: std::time::Instant::now(),
    })
}

/// A soft blur: three passes of a box make a bell.
fn soften((w, h, px): &mut Pixels) {
    let (w, h) = (*w as usize, *h as usize);
    let r = (w.max(h) / 75).max(1);
    let mut line = vec![0u8; w.max(h) * 4];
    let mut pass = |px: &mut [u8], start: usize, step: usize, n: usize| {
        for ch in 0..4 {
            let at = |i: usize| start + i * step + ch;
            let mut sum = px[at(0)] as u32 * (r as u32 + 1);
            for i in 0..r {
                sum += px[at((i + 1).min(n - 1))] as u32;
            }
            for i in 0..n {
                line[i * 4 + ch] = (sum / (2 * r as u32 + 1)) as u8;
                sum += px[at((i + r + 1).min(n - 1))] as u32;
                sum -= px[at(i.saturating_sub(r))] as u32;
            }
        }
        for i in 0..n {
            px[start + i * step..start + i * step + 4].copy_from_slice(&line[i * 4..i * 4 + 4]);
        }
    };
    for _ in 0..3 {
        for y in 0..h {
            pass(px, y * w * 4, 4, w);
        }
        for x in 0..w {
            pass(px, x * 4, w * 4, h);
        }
    }
}

/// The main colors of a cover, the most colorful first (for gradients, the accent and the animated background).
/// Also how much of it is near black (0..1): a black cover with a little skin or a little color gets a dark background,
/// not a bright one in that little color.
pub fn palette(wic: &IWICImagingFactory, path: &Path) -> (Vec<Color>, f32) {
    let Some(src) = decode_file(wic, path, 48) else { return (Vec::new(), 0.0) };
    let Some((_, _, px)) = pixels(&src) else { return (Vec::new(), 0.0) };
    let rgb: Vec<[f32; 3]> = px.as_chunks::<4>().0.iter().map(|p| [p[2] as f32 / 255.0, p[1] as f32 / 255.0, p[0] as f32 / 255.0]).collect();
    (colors(&rgb), darkness(&rgb))
}

/// The share of near-black pixels.
fn darkness(px: &[[f32; 3]]) -> f32 {
    if px.is_empty() {
        return 0.0;
    }
    px.iter().filter(|p| p[0].max(p[1]).max(p[2]) < 0.2).count() as f32 / px.len() as f32
}

/// How much a background drawn from a cover should go toward black: nothing under half dark, all of it from 90 %.
pub fn dimming(dark: f32) -> f32 {
    ((dark - 0.5) / 0.4).clamp(0.0, 1.0)
}

fn colors(rgb: &[[f32; 3]]) -> Vec<Color> {
    let mut out = hues(rgb);
    if out.is_empty() {
        return boxes(rgb);
    }
    // a cover mostly white or grey: its light counts too, after its colors (white and icy blue, not blue alone)
    let colored = rgb.iter().filter(|p| saturation(p[0], p[1], p[2]) >= 0.12).count() as f32 / rgb.len() as f32;
    if colored < 0.3 {
        for c in boxes(rgb) {
            if out.len() >= 4 {
                break;
            }
            if saturation(c.r, c.g, c.b) < 0.12 && out.iter().all(|o| (o.r - c.r).abs() + (o.g - c.g).abs() + (o.b - c.b).abs() > 0.25) {
                out.push(c);
            }
        }
    }
    out
}

fn saturation(r: f32, g: f32, b: f32) -> f32 {
    let max = r.max(g).max(b);
    if max > 0.0 { (max - r.min(g).min(b)) / max } else { 0.0 }
}

/// Where a color sits on the color wheel (0..1, red at 0).
fn hue(r: f32, g: f32, b: f32) -> f32 {
    let max = r.max(g).max(b);
    let d = max - r.min(g).min(b);
    if d <= 0.0 {
        return 0.0;
    }
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h / 6.0
}

/// Up to five colors from different parts of the color wheel, each covering a real part of the picture, the
/// strongest first: a cover in red, yellow and blue gives the three, not three reds. Empty when it has no color.
fn hues(px: &[[f32; 3]]) -> Vec<Color> {
    const N: usize = 36;
    // each pixel weighs as much as it is colorful and bright: greys and shadows weigh nothing
    let mut bins = [(0.0f32, [0.0f32; 3]); N];
    for &[r, g, b] in px {
        let max = r.max(g).max(b);
        let sat = if max > 0.0 { (max - r.min(g).min(b)) / max } else { 0.0 };
        if sat < 0.12 || max < 0.15 {
            continue;
        }
        let i = ((hue(r, g, b) * N as f32) as usize).min(N - 1);
        let w = sat * max;
        bins[i].0 += w;
        bins[i].1[0] += r * w;
        bins[i].1[1] += g * w;
        bins[i].1[2] += b * w;
    }
    let total: f32 = bins.iter().map(|b| b.0).sum();
    // a few tinted pixels are enough (an icy blue on a grey cover); none: no color at all
    let tinted = px.iter().filter(|p| saturation(p[0], p[1], p[2]) >= 0.12 && p[0].max(p[1]).max(p[2]) >= 0.15).count();
    if tinted < (px.len() / 200).max(4) || total <= 0.0 {
        return Vec::new();
    }
    let mut taken = [false; N];
    let mut out = Vec::new();
    while out.len() < 5 {
        // the strongest hue left, with its two neighbours
        let around = |i: usize| [(i + N - 1) % N, i, (i + 1) % N];
        let Some(i) = (0..N).filter(|i| !taken[*i]).max_by(|a, b| {
            let w = |i: usize| around(i).iter().map(|j| bins[*j].0).sum::<f32>();
            w(*a).partial_cmp(&w(*b)).unwrap_or(std::cmp::Ordering::Equal)
        }) else {
            break;
        };
        let (w, s) = around(i).iter().fold((0.0, [0.0; 3]), |(w, s), j| {
            let b = bins[*j];
            (w + b.0, [s[0] + b.1[0], s[1] + b.1[1], s[2] + b.1[2]])
        });
        if w < total * 0.04 {
            break;
        }
        out.push(Color { r: s[0] / w, g: s[1] / w, b: s[2] / w, a: 1.0 });
        // the next one is at least 30° further round the wheel (blue and teal stay two)
        for d in 0..=2 {
            taken[(i + d) % N] = true;
            taken[(i + N - d) % N] = true;
        }
    }
    out
}

/// The main colors of a picture without color (black and white, greys): by boxes of color.
fn boxes(px: &[[f32; 3]]) -> Vec<Color> {
    // 4×4×4 color boxes, weighted by how many pixels and how colorful
    let mut bins = vec![(0u32, [0u32; 3]); 64];
    for p in px {
        let (r, g, b) = ((p[0] * 255.0) as u32, (p[1] * 255.0) as u32, (p[2] * 255.0) as u32);
        let i = ((r >> 6) << 4 | (g >> 6) << 2 | (b >> 6)) as usize;
        bins[i].0 += 1;
        bins[i].1[0] += r;
        bins[i].1[1] += g;
        bins[i].1[2] += b;
    }
    let mut cols: Vec<(f32, Color)> = bins
        .into_iter()
        .filter(|b| b.0 > 0)
        .map(|(n, s)| {
            let (r, g, b) = (s[0] as f32 / n as f32 / 255.0, s[1] as f32 / n as f32 / 255.0, s[2] as f32 / n as f32 / 255.0);
            let max = r.max(g).max(b);
            let min = r.min(g).min(b);
            let sat = if max > 0.0 { (max - min) / max } else { 0.0 };
            let weight = n as f32 * (0.25 + sat) * (0.3 + max.min(0.85));
            (weight, Color { r, g, b, a: 1.0 })
        })
        .collect();
    cols.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    let mut out: Vec<Color> = Vec::new();
    for (_, c) in cols {
        if out.iter().all(|o| (o.r - c.r).abs() + (o.g - c.g).abs() + (o.b - c.b).abs() > 0.25) {
            out.push(c);
        }
        if out.len() == 4 {
            break;
        }
    }
    out
}

/// A color bright enough to glow in the backgrounds, that keeps a pale cover pale: a nearly grey color stays silver,
/// its tint a little clearer (an icy blue stays blue), never Plume's rose.
pub fn lively(c: Color) -> Color {
    let max = c.r.max(c.g).max(c.b).max(0.01);
    let k = (0.88 / max).min(5.0);
    let (r, g, b) = ((c.r * k).min(1.0), (c.g * k).min(1.0), (c.b * k).min(1.0));
    let mean = (r + g + b) / 3.0;
    let spread = r.max(g).max(b) - r.min(g).min(b);
    let boost = if spread > 0.02 && spread < 0.25 { (0.25 / spread).min(2.5) } else { 1.0 };
    let f = |v: f32| (mean + (v - mean) * boost).clamp(0.0, 1.0);
    Color { r: f(r), g: f(g), b: f(b), a: 1.0 }
}

/// A color bright enough for buttons and text on a dark background.
pub fn vivid(c: Color) -> Color {
    let max = c.r.max(c.g).max(c.b).max(0.01);
    let k = (0.85 / max).min(5.0);
    let mut v = Color { r: (c.r * k).min(1.0), g: (c.g * k).min(1.0), b: (c.b * k).min(1.0), a: 1.0 };
    // too grey: Plume Music's rose
    let min = v.r.min(v.g).min(v.b);
    if v.r.max(v.g).max(v.b) - min < 0.18 {
        v = Color::hex(0xfb3e6e);
    }
    v
}

// ───────────────────────── animated covers ─────────────────────────

/// Frames of an animated cover (JPEG each) and their rate.
pub struct Motion {
    pub frames: Vec<Vec<u8>>,
    pub fps: f32,
}

fn motion_file(album_key: &str) -> PathBuf {
    data_dir().join("motion").join(format!("{:016x}.mjpg", yt::fnv(album_key)))
}

/// Splits FFmpeg's MJPEG stream into its JPEG frames.
fn split_jpegs(d: &[u8]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 4 < d.len() {
        if d[i] == 0xff && d[i + 1] == 0xd8 {
            let start = i;
            let mut j = i + 2;
            while j + 1 < d.len() && !(d[j] == 0xff && d[j + 1] == 0xd9) {
                j += 1;
            }
            out.push(d[start..(j + 2).min(d.len())].to_vec());
            i = j + 2;
        } else {
            i += 1;
        }
    }
    out
}

/// The animated cover of an album, if Apple Music has one (blocking: a search, a page, FFmpeg; a few seconds).
/// The album key of a song's animated cover (first artist and album, lower case).
fn motion_key(t: &Track) -> String {
    let artist = t.artist.split(',').next().unwrap_or("").trim().to_string();
    let album = if t.album.is_empty() { t.title.clone() } else { t.album.clone() };
    format!("{}\u{1}{}", artist.to_lowercase(), album.to_lowercase())
}

/// The name (without its extension) of a song's animated cover file, and of a cover source's file.
pub fn motion_stem(t: &Track) -> String {
    format!("{:016x}", yt::fnv(&motion_key(t)))
}
pub fn cover_stem(src: &str) -> String {
    format!("{:016x}", key(src))
}

pub fn motion(t: &Track) -> Option<Motion> {
    // (a song that never came out has no album: the one of that name is another's)
    if t.upload.is_some() {
        return None;
    }
    let artist = t.artist.split(',').next().unwrap_or("").trim().to_string();
    let album = if t.album.is_empty() { t.title.clone() } else { t.album.clone() };
    let akey = motion_key(t);
    let file = motion_file(&akey);
    let none = file.with_extension("none");
    if let Ok(d) = std::fs::read(&file) {
        let frames = split_jpegs(&d);
        return (frames.len() > 4).then_some(Motion { frames, fps: 15.0 });
    }
    if !yt::have_ffmpeg() || artist.is_empty() || none_lately(&none) {
        return None;
    }
    // (nobody could be asked: this album rests a few minutes, not every song of it asks again)
    static LATER: std::sync::Mutex<Option<HashMap<String, Instant>>> = std::sync::Mutex::new(None);
    let mut later = LATER.lock().unwrap_or_else(|e| e.into_inner());
    if later.get_or_insert_with(HashMap::new).get(&akey).is_some_and(|t| t.elapsed() < MOTION_LATER) {
        return None;
    }
    drop(later);
    let _ = std::fs::create_dir_all(file.parent()?);
    let found = motion_video(&artist, &album, &net::get_text).and_then(|v| {
        let Some(video) = v else { return Ok(None) };
        let mut cmd = Command::new(yt::ffmpeg());
        cmd.creation_flags(0x0800_0000).args(motion_args(&video));
        // (never more than 40 s: a site that stalls does not hold this thread)
        output_within(cmd, Duration::from_secs(40)).filter(|out| out.len() > 10_000).map(Some).ok_or(())
    });
    match found {
        Ok(Some(d)) => {
            let _ = std::fs::write(&file, &d);
            let frames = split_jpegs(&d);
            (frames.len() > 4).then_some(Motion { frames, fps: 15.0 })
        }
        Ok(None) => {
            mark_none(&none);
            None
        }
        Err(()) => {
            LATER.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(HashMap::new).insert(akey, Instant::now());
            None
        }
    }
}

/// An album whose animated cover could not be asked for is asked about again after this long.
const MOTION_LATER: Duration = Duration::from_secs(300);
/// "This album has none" is believed this long: one may come out since.
const MOTION_NONE: Duration = Duration::from_secs(30 * 86_400);

/// Written down, with today's date. (The old one goes first: nothing written over an empty file leaves it its date.)
fn mark_none(marker: &Path) {
    let _ = std::fs::remove_file(marker);
    let _ = std::fs::write(marker, b"");
}

fn none_lately(marker: &Path) -> bool {
    let at = std::fs::metadata(marker).and_then(|m| m.modified());
    // (a date to come, the clock was changed: believed)
    at.is_ok_and(|t| t.elapsed().map_or(true, |d| d < MOTION_NONE))
}

/// The video of an album's animated cover at Apple Music. Ok(None): the album has none. Err: it could not be asked (no
/// network, Apple refuses for now, an answer that is not one).
fn motion_video(artist: &str, album: &str, get: &dyn Fn(&str) -> Result<String, String>) -> Result<Option<String>, ()> {
    let page_of = |url: &str| match get(url) {
        Ok(p) => Ok(Some(p)),
        Err(e) if net::no_such_page(&e) => Ok(None),
        Err(_) => Err(()),
    };
    let q = net::enc(&format!("{artist} {album}"));
    let found = get(&format!("https://itunes.apple.com/search?term={q}&entity=album&limit=5")).map_err(|_| ())?;
    let v: serde_json::Value = serde_json::from_str(&found).map_err(|_| ())?;
    let want = Track { title: album.into(), artist: artist.into(), ..Default::default() };
    let it = v["results"].as_array().ok_or(())?.iter().find(|r| {
        let title = r["collectionName"].as_str().unwrap_or("").into();
        yt::score(&want, &Track { title, artist: r["artistName"].as_str().unwrap_or("").into(), ..Default::default() }) > 0.6
    });
    let Some(page) = it.and_then(|r| r["collectionViewUrl"].as_str()?.split('?').next()) else { return Ok(None) };
    let Some(html) = page_of(page)? else { return Ok(None) };
    let video = html.find("editorial-video--cover").and_then(|i| html[i..].split("src=\"").nth(1)?.split('"').next());
    let Some((src, slash)) = video.and_then(|s| Some((s, s.rfind('/')?))) else { return Ok(None) };
    // the smallest variant at least 400 px wide (the master lists up to 4K)
    let Some(master) = page_of(src)? else { return Ok(None) };
    let base = &src[..slash + 1];
    let mut best: Option<(u32, String)> = None;
    let mut lines = master.lines();
    while let Some(l) = lines.next() {
        if let Some(info) = l.strip_prefix("#EXT-X-STREAM-INF:") {
            let w = info.split("RESOLUTION=").nth(1).and_then(|r| r.split('x').next()).and_then(|w| w.parse::<u32>().ok()).unwrap_or(0);
            let Some(uri) = lines.next().map(str::trim) else { break };
            let full = if uri.starts_with("http") { uri.to_string() } else { format!("{base}{uri}") };
            if w >= 400 && best.as_ref().is_none_or(|b| w < b.0) {
                best = Some((w, full));
            }
        }
    }
    let variant = best.map_or_else(|| src.to_string(), |b| b.1);
    Ok(Some(variant).filter(|v| motion_source_ok(v)))
}

// ───────────────────────── animated GIF ─────────────────────────

/// An animated GIF, decoded frame after frame onto one canvas (GIF frames only redraw part of the picture).
pub struct Gif {
    dec: IWICBitmapDecoder,
    pub count: u32,
    pub index: u32,
    pub w: u32,
    pub h: u32,
    canvas: Vec<u8>,
    /// Delay of the current frame, in ms.
    pub delay: u32,
    prev_rect: Option<(u32, u32, u32, u32, u32)>,
}

fn prop_u32(r: &IWICMetadataQueryReader, name: &str) -> Option<u32> {
    use windows::Win32::System::{
        Com::StructuredStorage::PROPVARIANT,
        Variant::{VT_I4, VT_UI1, VT_UI2, VT_UI4},
    };
    unsafe {
        let mut v = PROPVARIANT::default();
        r.GetMetadataByName(&windows::core::HSTRING::from(name), &mut v).ok()?;
        let a = &v.Anonymous.Anonymous;
        match a.vt {
            VT_UI1 => Some(a.Anonymous.bVal as u32),
            VT_UI2 => Some(a.Anonymous.uiVal as u32),
            VT_UI4 => Some(a.Anonymous.ulVal),
            VT_I4 => Some(a.Anonymous.lVal.max(0) as u32),
            _ => None,
        }
    }
}

impl Gif {
    pub fn open(wic: &IWICImagingFactory, path: &Path) -> Option<Gif> {
        unsafe {
            let dec = wic
                .CreateDecoderFromFilename(&windows::core::HSTRING::from(path), None, windows::Win32::Foundation::GENERIC_READ, WICDecodeMetadataCacheOnDemand)
                .ok()?;
            let count = dec.GetFrameCount().ok()?;
            let (mut w, mut h) = (0, 0);
            if let Ok(m) = dec.GetMetadataQueryReader() {
                w = prop_u32(&m, "/logscrdesc/Width").unwrap_or(0);
                h = prop_u32(&m, "/logscrdesc/Height").unwrap_or(0);
            }
            if w == 0 || h == 0 {
                let f = dec.GetFrame(0).ok()?;
                f.GetSize(&mut w, &mut h).ok()?;
            }
            if w == 0 || h == 0 || w > 4096 || h > 4096 {
                return None;
            }
            let mut g = Gif { dec, count, index: u32::MAX, w, h, canvas: vec![0; (w * h * 4) as usize], delay: 100, prev_rect: None };
            g.advance(wic)?;
            Some(g)
        }
    }

    /// Draws the next frame onto the canvas; returns it ready for Direct2D.
    pub fn advance(&mut self, wic: &IWICImagingFactory) -> Option<IWICBitmapSource> {
        unsafe {
            let next = if self.index == u32::MAX || self.index + 1 >= self.count { 0 } else { self.index + 1 };
            if next == 0 {
                self.canvas.fill(0);
                self.prev_rect = None;
            }
            // "restore to background" of the frame before
            // (only the part of it on the canvas: a frame may say it lies partly or wholly outside the picture)
            if let Some((x, y, w, h, 2)) = self.prev_rect {
                let (x0, x1) = (x.min(self.w), x.saturating_add(w).min(self.w));
                for row in y..y.saturating_add(h).min(self.h) {
                    let a = ((row * self.w + x0) * 4) as usize;
                    let b = ((row * self.w + x1) * 4) as usize;
                    self.canvas[a..b].fill(0);
                }
            }
            let frame = self.dec.GetFrame(next).ok()?;
            let (mut fx, mut fy, mut disposal, mut delay) = (0, 0, 0, 10);
            if let Ok(m) = frame.GetMetadataQueryReader() {
                fx = prop_u32(&m, "/imgdesc/Left").unwrap_or(0);
                fy = prop_u32(&m, "/imgdesc/Top").unwrap_or(0);
                disposal = prop_u32(&m, "/grctlext/Disposal").unwrap_or(0);
                delay = prop_u32(&m, "/grctlext/Delay").unwrap_or(10);
            }
            let conv = wic.CreateFormatConverter().ok()?;
            conv.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
            let (mut fw, mut fh) = (0, 0);
            conv.GetSize(&mut fw, &mut fh).ok()?;
            // only the part of the frame on the canvas is read (a frame may say it is far bigger than the picture)
            let (vw, vh) = (fw.min(self.w.saturating_sub(fx)), fh.min(self.h.saturating_sub(fy)));
            if vw > 0 && vh > 0 {
                let mut buf = vec![0u8; (vw * vh * 4) as usize];
                let part = WICRect { X: 0, Y: 0, Width: vw as i32, Height: vh as i32 };
                conv.CopyPixels(&part, vw * 4, &mut buf).ok()?;
                for row in 0..vh {
                    for col in 0..vw {
                        let s = ((row * vw + col) * 4) as usize;
                        if buf[s + 3] == 0 {
                            continue; // transparent: what was there stays
                        }
                        let d = (((fy + row) * self.w + fx + col) * 4) as usize;
                        self.canvas[d..d + 4].copy_from_slice(&buf[s..s + 4]);
                    }
                }
            }
            self.prev_rect = Some((fx, fy, fw, fh, disposal));
            self.index = next;
            self.delay = if delay < 2 { 100 } else { delay * 10 };
            let bmp = wic.CreateBitmapFromMemory(self.w, self.h, &GUID_WICPixelFormat32bppPBGRA, self.w * 4, &self.canvas).ok()?;
            bmp.cast().ok()
        }
    }
}

#[allow(dead_code)]
const _G: GUID = GUID::zeroed();

/// An address of a motion cover that FFmpeg may open: a web address (http or https) with a host, nothing else (no
/// file, no "concat:" or other protocol of FFmpeg's, no space or control character).
fn motion_source_ok(u: &str) -> bool {
    let low = u.to_ascii_lowercase();
    let rest = low.strip_prefix("https://").or_else(|| low.strip_prefix("http://"));
    rest.is_some_and(|r| !r.is_empty() && !r.starts_with('/')) && !u.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// FFmpeg's arguments for the first 8 s of a motion cover, as small pictures: only web protocols may be opened (the
/// playlist's own entries too), and a site silent for 15 s ends the read.
fn motion_args(variant: &str) -> Vec<String> {
    [
        "-v",
        "error",
        "-y",
        "-protocol_whitelist",
        "http,https,tls,tcp,crypto,hls",
        "-rw_timeout",
        "15000000",
        "-t",
        "8",
        "-i",
        variant,
        "-vf",
        "fps=15,scale=480:-2",
        "-q:v",
        "4",
        "-f",
        "image2pipe",
        "-c:v",
        "mjpeg",
        "-",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// Runs FFmpeg and gives what it wrote, or None when it takes longer than `limit` (it is stopped then).
fn output_within(mut cmd: Command, limit: std::time::Duration) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut child = cmd.stdin(Stdio::null()).stderr(Stdio::null()).stdout(Stdio::piped()).spawn().ok()?;
    let mut out = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = out.read_to_end(&mut v);
        v
    });
    let end = std::time::Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if std::time::Instant::now() < end => std::thread::sleep(std::time::Duration::from_millis(100)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return None;
            }
        }
    }
    reader.join().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only a web address goes to FFmpeg, which may only open web protocols and gives up when the site stalls
    /// (audit #13).
    #[test]
    fn what_ffmpeg_may_open_for_a_motion_cover() {
        for ok in ["https://mvod.itunes.apple.com/itunes-assets/x/P1080.m3u8", "http://127.0.0.1:5000/m/x.m3u8", "HTTPS://a.example/x.m3u8"] {
            assert!(motion_source_ok(ok), "{ok}");
        }
        for no in [
            "file:///C:/Windows/win.ini",
            "C:\\Windows\\win.ini",
            "concat:a|b",
            "-i",
            "subfile,,start,0,end,0,,:x",
            "https://a.example/x y",
            "data:x",
            "",
            "https://",
        ] {
            assert!(!motion_source_ok(no), "{no}");
        }
        let a = motion_args("https://a.example/x.m3u8");
        let at = |k: &str| a.iter().position(|x| x == k);
        let i = at("-i").unwrap();
        assert!(at("-protocol_whitelist").is_some_and(|w| w < i && a[w + 1] == "http,https,tls,tcp,crypto,hls"), "{a:?}");
        assert!(at("-rw_timeout").is_some_and(|w| w < i), "{a:?}");
    }

    fn kept_in(name: &str) -> PathBuf {
        let d = crate::files::tests::scratch(name);
        TEST_DIR.with(|x| *x.borrow_mut() = Some(d.join("data")));
        d
    }

    /// A picture changed, added or removed while the app was closed is seen by the look at the folders, and only then.
    #[test]
    fn a_picture_that_changed_is_asked_again() {
        let d = kept_in("covers");
        let song = d.join("a.wav");
        std::fs::write(&song, include_bytes!("testdata/tone.wav")).unwrap();
        let src = file_source(&song);
        let look = || {
            let mut seen = library::Seen::default();
            library::scan(std::slice::from_ref(&d), Some(&Kept::read()), &mut seen);
            assert_eq!(seen.found.len(), 1);
            seen.covers
        };
        assert!(look().is_empty(), "nothing kept yet: nothing to forget");
        assert_eq!(fetch(&src), Got::None);
        assert!(none_marker(&src).exists() && look().is_empty());
        // a picture put beside it
        std::fs::write(d.join("Folder.JPG"), b"first").unwrap();
        assert_eq!(look(), [src.as_str()]);
        assert!(forget(&src) && fetch(&src) == Got::There);
        assert_eq!(std::fs::read(cached(&src).unwrap()).unwrap(), b"first");
        assert!(look().is_empty());
        // another one
        std::fs::write(d.join("folder.jpg"), b"the second").unwrap();
        assert_eq!(look(), [src.as_str()]);
        assert!(forget(&src) && fetch(&src) == Got::There && look().is_empty());
        // none any more
        std::fs::remove_file(d.join("folder.jpg")).unwrap();
        assert_eq!(look(), [src.as_str()]);
        // kept by a version that did not say from what: only a file newer than the picture
        std::fs::remove_file(made_from(&src)).unwrap();
        assert!(look().is_empty());
        let later = SystemTime::now() + Duration::from_secs(60);
        std::fs::File::options().write(true).open(&song).unwrap().set_modified(later).unwrap();
        assert_eq!(look(), [src]);
        TEST_DIR.with(|x| *x.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A file held by another program, or not there: "no picture" is not written down for it.
    #[test]
    fn a_file_that_cannot_be_read_is_not_without_a_picture() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = kept_in("covers-held");
        let song = d.join("a.wav");
        let src = file_source(&song);
        assert!(fetch(&src) == Got::NotNow && !none_marker(&src).exists());
        std::fs::write(&song, include_bytes!("testdata/tone.wav")).unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&song).unwrap();
        assert!(fetch(&src) == Got::NotNow && !none_marker(&src).exists());
        drop(held);
        // only online (OneDrive): not opened, not known
        let offline = |on: bool| {
            use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_OFFLINE, SetFileAttributesW};
            unsafe {
                SetFileAttributesW(&windows::core::HSTRING::from(song.as_path()), if on { FILE_ATTRIBUTE_OFFLINE } else { FILE_ATTRIBUTE_NORMAL }).unwrap()
            }
        };
        offline(true);
        assert!(fetch(&src) == Got::NotNow && !none_marker(&src).exists());
        offline(false);
        assert!(fetch(&src) == Got::None && none_marker(&src).exists());
        TEST_DIR.with(|x| *x.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A cover asked for while the network is away, or refused for a moment, is asked for again a minute later; one the
    /// server does not have is not.
    #[test]
    fn a_cover_that_could_not_come_is_asked_again_later() {
        use std::io::{Read, Write};
        let d = kept_in("covers-net");
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            for answer in ["503 Busy", "429 Slow down", "200 OK", "404 Not found"] {
                let (mut s, _) = l.accept().unwrap();
                let _ = s.read(&mut [0u8; 4096]);
                let body = "x".repeat(200);
                let _ = write!(s, "HTTP/1.1 {answer}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        let (busy, gone) = (format!("{base}/busy.jpg"), format!("{base}/gone.jpg"));
        let (mut missing, t0) = (Missing::default(), Instant::now());
        for wait in [0, 60] {
            let now = t0 + Duration::from_secs(wait);
            assert!(!missing.holds(&busy, now));
            let got = fetch(&busy);
            assert!(got == Got::NotNow && !none_marker(&busy).exists());
            missing.answered(&busy, got, now);
            assert!(missing.holds(&busy, now) && missing.holds(&busy, now + Duration::from_secs(59)));
        }
        let later = t0 + Duration::from_secs(120);
        assert!(!missing.holds(&busy, later));
        assert_eq!(fetch(&busy), Got::There);
        missing.answered(&busy, Got::There, later);
        assert!(!missing.holds(&busy, later));
        let got = fetch(&gone);
        assert!(got == Got::None && none_marker(&gone).exists());
        missing.answered(&gone, got, later);
        assert!(missing.holds(&gone, later + Duration::from_secs(86_400)));
        server.join().unwrap();
        TEST_DIR.with(|x| *x.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Apple refusing for a moment, or no network, is not "this album has no animated cover".
    #[test]
    fn an_animated_cover_not_asked_for_is_not_missing() {
        let album = r#"{"results":[{"collectionName":"Harbour","artistName":"Mira Holt","collectionViewUrl":"https://apple.test/a?x=1"}]}"#;
        let page = r#"<div class="editorial-video--cover"><x src="https://apple.test/v/m.m3u8">"#;
        let list = "#EXTM3U\n#EXT-X-STREAM-INF:RESOLUTION=300x300\ns.m3u8\n#EXT-X-STREAM-INF:RESOLUTION=480x480\nb.m3u8\n";
        let ask = |search: Result<&str, &str>, html: Result<&str, &str>| {
            motion_video("Mira Holt", "Harbour", &|url: &str| {
                let r = if url.contains("/search?") {
                    search
                } else if url.ends_with(".m3u8") {
                    Ok(list)
                } else {
                    html
                };
                r.map(String::from).map_err(String::from)
            })
        };
        assert_eq!(ask(Ok(album), Ok(page)), Ok(Some("https://apple.test/v/b.m3u8".into())));
        assert_eq!(ask(Ok(r#"{"results":[]}"#), Ok(page)), Ok(None));
        assert_eq!(ask(Ok(album), Ok("<html>no video</html>")), Ok(None));
        assert_eq!(ask(Ok(album), Err("HTTP 404")), Ok(None));
        for e in ["HTTP 403", "HTTP 429", "HTTP 503", "no network"] {
            assert_eq!(ask(Err(e), Ok(page)), Err(()), "{e}");
            assert_eq!(ask(Ok(album), Err(e)), Err(()), "{e}");
        }
        assert_eq!(ask(Ok("<html>sign in to this Wi-Fi</html>"), Ok(page)), Err(()));
        // believed for a month
        let d = crate::files::tests::scratch("motion-none");
        let m = d.join("x.none");
        assert!(!none_lately(&m));
        std::fs::write(&m, b"").unwrap();
        assert!(none_lately(&m));
        std::fs::File::options().write(true).open(&m).unwrap().set_modified(SystemTime::now() - MOTION_NONE - Duration::from_secs(60)).unwrap();
        assert!(!none_lately(&m));
        // asked again, still none: believed for another month
        mark_none(&m);
        assert!(none_lately(&m));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn jpeg_split() {
        let d = [0u8, 0xff, 0xd8, 1, 2, 0xff, 0xd9, 9, 0xff, 0xd8, 3, 0xff, 0xd9];
        let f = split_jpegs(&d);
        assert_eq!(f.len(), 2);
        assert_eq!(f[0], vec![0xff, 0xd8, 1, 2, 0xff, 0xd9]);
    }

    #[test]
    fn vivid_colors() {
        let v = vivid(Color { r: 0.2, g: 0.05, b: 0.05, a: 1.0 });
        assert!(v.r > 0.8 && v.g < 0.3);
        let grey = vivid(Color { r: 0.4, g: 0.4, b: 0.41, a: 1.0 });
        assert!(grey.r > 0.9); // rose
    }

    #[test]
    fn a_cover_of_many_colors_gives_many_colors() {
        // a dark cover with red, yellow, blue and green on it, red the biggest
        let mut px = vec![[0.04, 0.04, 0.06]; 1000];
        let parts = [([0.95, 0.25, 0.30], 220), ([1.0, 0.82, 0.25], 120), ([0.24, 0.65, 1.0], 120), ([0.18, 0.77, 0.71], 90)];
        let mut at = 0;
        for (c, n) in parts {
            px[at..at + n].fill(c);
            at += n;
        }
        let pal = hues(&px);
        assert_eq!(pal.len(), 4, "{pal:?}");
        assert!(pal[0].r > 0.9 && pal[0].g < 0.4, "red first: {:?}", pal[0]);
        assert!(pal.iter().any(|c| c.b > 0.9 && c.r < 0.4), "blue: {pal:?}");
        assert!(pal.iter().any(|c| c.r > 0.9 && c.g > 0.7), "yellow: {pal:?}");
    }

    #[test]
    fn a_black_cover_with_a_little_skin_gets_a_dark_background() {
        // mostly black, a hand in pink and skin tones (a glove on black)
        let mut px = vec![[0.02, 0.02, 0.03]; 2304];
        px[..300].fill([0.80, 0.62, 0.60]);
        px[300..500].fill([0.55, 0.38, 0.33]);
        let dark = darkness(&px);
        assert!(dark > 0.75, "{dark}");
        assert!(dimming(dark) > 0.6);
        // its colors are still found (the accent keeps them), only the background goes dark
        assert!(!colors(&px).is_empty());
        // a colorful cover is not dimmed
        assert_eq!(dimming(darkness(&vec![[0.9, 0.3, 0.2]; 2304])), 0.0);
    }

    #[test]
    fn a_white_cover_with_icy_blue_stays_white_and_blue() {
        // nearly all light grey, a little pale blue (a statue cover)
        let mut px = vec![[0.75, 0.75, 0.76]; 2304];
        px[..300].fill([0.42, 0.42, 0.43]);
        px[300..330].fill([0.62, 0.72, 0.82]);
        let pal = hues(&px);
        assert_eq!(pal.len(), 1, "{pal:?}");
        assert!(pal[0].b > pal[0].r + 0.1, "blue: {:?}", pal[0]);
        let shown: Vec<Color> = pal.iter().map(|c| lively(*c)).collect();
        assert!(shown.iter().all(|c| !(c.r > 0.8 && c.b < 0.6)), "never rose: {shown:?}");
        assert!(lively(Color { r: 0.75, g: 0.75, b: 0.76, a: 1.0 }).r > 0.8, "grey stays silver");
    }

    /// A GIF of `screen` (width, height) whose frames are (left, top, width, height, disposal), every pixel of color 1.
    fn gif_bytes(screen: (u16, u16), frames: &[(u16, u16, u16, u16, u8)]) -> Vec<u8> {
        let mut b = b"GIF89a".to_vec();
        b.extend(screen.0.to_le_bytes());
        b.extend(screen.1.to_le_bytes());
        // a global table of two colors: black, red
        b.extend([0x80, 0, 0, 0, 0, 0, 255, 0, 0]);
        for &(left, top, w, h, disposal) in frames {
            // graphic control: the disposal, 10 hundredths
            b.extend([0x21, 0xF9, 4, disposal << 2, 10, 0, 0, 0]);
            b.push(0x2C);
            for v in [left, top, w, h] {
                b.extend(v.to_le_bytes());
            }
            b.push(0);
            // LZW of 2-bit colors, 3-bit codes: "clear" before each pixel keeps the table from growing
            let codes: Vec<u16> = (0..w as usize * h as usize).flat_map(|_| [4u16, 1]).chain([5]).collect();
            let (mut data, mut acc, mut bits) = (Vec::new(), 0u32, 0);
            for c in codes {
                acc |= (c as u32) << bits;
                bits += 3;
                while bits >= 8 {
                    data.push(acc as u8);
                    acc >>= 8;
                    bits -= 8;
                }
            }
            if bits > 0 {
                data.push(acc as u8);
            }
            b.push(2);
            for chunk in data.chunks(255) {
                b.push(chunk.len() as u8);
                b.extend(chunk);
            }
            b.push(0);
        }
        b.push(0x3B);
        b
    }

    /// A GIF whose frame sits right of its picture (a damaged or oddly made file chosen as the background) is shown, it
    /// never stops the app: clearing that frame ("restore to background") used to cut the canvas backwards.
    #[test]
    fn a_gif_frame_outside_its_picture_does_not_crash() {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let wic = wic().expect("WIC");
        let d = std::env::temp_dir().join(format!("plume-music-test-gif-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        // a 4 x 4 picture; its first frame 6 pixels from the left edge, cleared after it is shown; then a normal frame
        let path = d.join("outside.gif");
        std::fs::write(&path, gif_bytes((4, 4), &[(6, 0, 2, 2, 2), (0, 0, 2, 2, 0)])).unwrap();
        let mut g = Gif::open(&wic, &path).expect("the GIF opens");
        assert_eq!((g.w, g.h, g.count), (4, 4, 2));
        // its frames go round, twice; the one on the picture is drawn where it says (red, 2 x 2 at the top left)
        let px = |g: &Gif, x: usize, y: usize| g.canvas[(y * 4 + x) * 4..(y * 4 + x) * 4 + 4].to_vec();
        for _ in 0..2 {
            assert!(g.advance(&wic).is_some());
            assert_eq!(g.index, 1);
            assert_eq!((px(&g, 0, 0), px(&g, 1, 1), px(&g, 2, 0), px(&g, 0, 2)), (vec![0, 0, 255, 255], vec![0, 0, 255, 255], vec![0; 4], vec![0; 4]));
            assert!(g.advance(&wic).is_some());
            assert_eq!(g.index, 0);
            assert!(g.canvas.iter().all(|b| *b == 0), "the frame outside the picture draws nothing");
        }
        // a frame cleared at the right edge, and one far below: the same
        let path = d.join("edges.gif");
        std::fs::write(&path, gif_bytes((4, 4), &[(4, 1, 3, 3, 2), (1, 9, 2, 2, 2), (0, 0, 4, 4, 0)])).unwrap();
        let mut g = Gif::open(&wic, &path).expect("the GIF opens");
        for _ in 0..6 {
            assert!(g.advance(&wic).is_some());
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A frame that says it is huge (16000 x 16000) on a small picture, with almost no data: only what shows on the
    /// canvas is read. The whole frame was read at each of its turns (a gigabyte asked for, about a second on the
    /// window's thread each time; more than the PC has free and the app stops).
    #[test]
    fn a_gif_frame_far_bigger_than_its_picture_is_read_only_where_it_shows() {
        use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let wic = wic().expect("WIC");
        let d = std::env::temp_dir().join(format!("plume-music-test-gif-big-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        let mut b = gif_bytes((4, 4), &[(0, 0, 2, 2, 0)]);
        // the same file with a second frame of 16000 x 16000 whose data stops at once (clear, end)
        b.pop();
        b.extend([0x21, 0xF9, 4, 0, 10, 0, 0, 0, 0x2C, 0, 0, 0, 0]);
        b.extend(16000u16.to_le_bytes());
        b.extend(16000u16.to_le_bytes());
        b.extend([0, 2, 1, 0x2C, 0, 0x3B]);
        let path = d.join("huge.gif");
        std::fs::write(&path, b).unwrap();
        let mut g = Gif::open(&wic, &path).expect("the GIF opens");
        let t0 = std::time::Instant::now();
        // the huge frame comes twice
        for k in 0..4 {
            assert!(g.advance(&wic).is_some(), "frame {k}");
        }
        let took = t0.elapsed();
        eprintln!("4 frames, 2 of them 16000 x 16000: {took:?}");
        assert!(took < std::time::Duration::from_millis(800), "{took:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_grey_cover_still_has_colors() {
        let px: Vec<[f32; 3]> = (0..400).map(|i| [i as f32 / 400.0; 3]).collect();
        assert!(hues(&px).is_empty());
        assert!(!boxes(&px).is_empty());
    }
}

#[cfg(test)]
mod soft_tests {
    use super::*;

    #[test]
    fn softening_keeps_the_light_and_removes_the_edges() {
        let (w, h) = (150u32, 150u32);
        let mut px = (w, h, vec![0u8; (w * h * 4) as usize]);
        for y in 0..150usize {
            for x in 75..150usize {
                px.2[(y * 150 + x) * 4..(y * 150 + x) * 4 + 4].copy_from_slice(&[200, 200, 200, 255]);
            }
        }
        soften(&mut px);
        let at = |x: usize| px.2[(70 * 150 + x) * 4];
        assert!(at(0) < 3 && at(149) > 197);
        assert!((80..120).contains(&at(75)), "{}", at(75));
        // no step bigger than a small part of the edge
        assert!((1..150).all(|x| at(x).abs_diff(at(x - 1)) < 60));
    }
}
