//! Les nouveautés d'une version : le manifeste (titres, phrases, images), lu dans le dépôt au tag de la version, et à
//! défaut le texte des notes de version. Voir docs/whatsnew/README.md pour le format.
//!
//! Tout ce qui vient d'Internet est traité comme hostile : textes nettoyés, coupés et dessinés tels quels ; images PNG
//! ou JPEG seulement, dimensions lues dans l'en-tête avant tout décodage, décodées une première fois hors de la fenêtre
//! par le décodeur attendu de Windows. Rien d'ici ne touche à ce que la mise à jour télécharge et vérifie.
//!
//! The optional video of a version (the first slide) follows the same rule: its name is checked like a picture's, it
//! is downloaded only when the person plays it (an asset of the release, see plume-update), at most
//! `whatsnew::VIDEO_MAX`, into a file whose MP4 frame is checked before Windows' Media Foundation ever reads it (video.rs);
//! nothing in it is run. A missing or damaged video leaves its poster and one sentence.

use crate::apps::{self, ALL, App};
use plume_update::whatsnew::{self as remote, MANIFEST, MANIFEST_MAX, PICTURE_MAX, TOTAL_MAX, VideoFail, clean_version, picture_name, video_name};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Graphics::Imaging::{
            CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppPBGRA, IWICBitmapFrameDecode, IWICBitmapSource,
            IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapPaletteTypeMedianCut, WICDecodeMetadataCacheOnDemand,
        },
        System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
    },
    core::Interface,
};

const MAX_ITEMS: usize = 12;
const MAX_TITLE: usize = 80;
const MAX_TEXT: usize = 240;
const MAX_NOTES: usize = 8_000;
/// Côtés permis d'une image, en pixels, et nombre de balayages d'un JPEG progressif.
const MIN_SIDE: u32 = 32;
const MAX_W: u32 = 2560;
const MAX_H: u32 = 1600;
const MAX_SCANS: usize = 24;
/// Durée maximale de tout le chargement.
const BUDGET: Duration = Duration::from_secs(45);
/// Les versions manquées montrées au plus, et la durée de leur chargement (avant les images).
pub const MAX_MISSED: usize = 8;
const MISSED_BUDGET: Duration = Duration::from_secs(15);

/// Une nouveauté : un titre et une phrase (anglais, français), l'application concernée, une image (sombre, claire).
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// None : Plume Suite elle-même, ou une application que cette version ne connaît pas.
    pub app: Option<App>,
    pub title: [String; 2],
    pub text: [String; 2],
    dark: Option<String>,
    light: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    pub apps: Vec<App>,
    pub items: Vec<Item>,
    /// The video shown first, when the version has one.
    pub video: Option<Video>,
}

/// A version's video: its file (an asset of the release), its title and sentence (English, French; empty: the
/// screen's own), its poster (dark, light).
#[derive(Clone, Debug, PartialEq)]
pub struct Video {
    pub file: String,
    pub title: [String; 2],
    pub text: [String; 2],
    dark: Option<String>,
    light: Option<String>,
}

/// Why the video cannot be shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoError {
    /// It did not arrive (no network, missing, cut on the way, too slow): trying again may work.
    Download,
    /// What arrived is not a video this screen plays (not an MP4, damaged, too large): trying again would not help.
    Refused,
    /// The person left before the end.
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Png,
    Jpeg,
}

/// Une image vérifiée, encore compressée : la fenêtre la décode quand elle la montre.
#[derive(Clone)]
pub struct Picture {
    bytes: Arc<[u8]>,
    kind: Kind,
    pub w: u32,
    pub h: u32,
}

/// Ce que la personne a manqué : les nouveautés des versions sautées entre la dernière vue et celle de l'écran.
#[derive(Clone, Debug, PartialEq)]
pub struct Missed {
    /// La dernière version vue (ou installée).
    pub since: String,
    /// De la plus récente à la plus ancienne, au plus [`MAX_MISSED`].
    pub versions: Vec<(String, Manifest)>,
    /// Les versions plus anciennes encore, laissées aux notes de version.
    pub more: usize,
}

/// Un morceau des nouveautés, dans l'ordre où il arrive.
pub enum Part {
    Manifest(Manifest),
    Notes(String),
    Missed(Missed),
    Picture(usize, Picture),
    /// The video's poster.
    Poster(Picture),
    End,
}

/// Les nouveautés d'une version, telles qu'elles sont arrivées jusqu'ici.
pub struct News {
    pub version: String,
    pub manifest: Option<Manifest>,
    pub notes: Option<String>,
    pub pictures: Vec<Option<Picture>>,
    /// The poster of the video (shown until it plays).
    pub poster: Option<Picture>,
    pub missed: Option<Missed>,
    /// Tout est arrivé (ou n'arrivera pas).
    pub done: bool,
}

impl News {
    pub fn new(version: &str) -> News {
        News { version: version.into(), manifest: None, notes: None, pictures: vec![], poster: None, missed: None, done: false }
    }

    pub fn add(&mut self, part: Part) {
        match part {
            Part::Manifest(m) => {
                self.pictures = vec![None; m.items.len()];
                self.poster = None;
                self.manifest = Some(m);
            }
            Part::Notes(n) => self.notes = Some(n),
            Part::Missed(m) => self.missed = Some(m),
            Part::Picture(i, p) if i < self.pictures.len() => self.pictures[i] = Some(p),
            Part::Picture(..) => {}
            Part::Poster(p) => self.poster = self.video().is_some().then_some(p),
            Part::End => self.done = true,
        }
    }

    pub fn items(&self) -> &[Item] {
        self.manifest.as_ref().map_or(&[], |m| &m.items)
    }

    /// The video of the version, when it has one.
    pub fn video(&self) -> Option<&Video> {
        self.manifest.as_ref()?.video.as_ref()
    }

    pub fn has_content(&self) -> bool {
        self.manifest.is_some() || self.notes.is_some()
    }
}

// ───────────────────────── le manifeste ─────────────────────────

/// Un texte venu d'Internet : une ligne, sans caractères de contrôle ni d'inversion du sens de lecture, coupé.
fn clean_text(s: &str, max: usize) -> String {
    let bad = |c: char| matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}');
    let mut out = String::new();
    for word in s.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()) {
        let word: String = word.chars().filter(|&c| !bad(c)).collect();
        if !word.is_empty() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&word);
        }
        if out.chars().count() > max {
            break;
        }
    }
    cut(out, max)
}

fn cut(s: String, max: usize) -> String {
    if s.chars().count() <= max {
        return s;
    }
    let mut t: String = s.chars().take(max - 1).collect();
    t.truncate(t.trim_end().len());
    t.push('…');
    t
}

/// Un texte dans les deux langues : `{"en": …, "fr": …}` (l'anglais remplace un français absent), ou un seul texte.
fn both(v: &Value, max: usize) -> [String; 2] {
    let one = |v: &Value| clean_text(v.as_str().unwrap_or(""), max);
    let en = if v.is_string() { one(v) } else { one(&v["en"]) };
    let fr = one(&v["fr"]);
    [en.clone(), if fr.is_empty() { en } else { fr }]
}

fn app(key: &Value) -> Option<App> {
    let key = key.as_str()?;
    ALL.into_iter().find(|a| a.key() == key)
}

fn parse(bytes: &[u8], version: &str) -> Result<Manifest, String> {
    if bytes.len() > MANIFEST_MAX {
        return Err("manifest too large".into());
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "not UTF-8")?;
    let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    if v["schema"].as_u64() != Some(1) {
        return Err("unknown schema".into());
    }
    if v["version"].as_str() != Some(version) {
        return Err("another version's manifest".into());
    }
    let name = |v: &Value| v.as_str().filter(|n| picture_name(n)).map(String::from);
    let mut items = vec![];
    for it in v["items"].as_array().into_iter().flatten().take(MAX_ITEMS) {
        let title = both(&it["title"], MAX_TITLE);
        if title[0].is_empty() {
            continue;
        }
        let p = &it["picture"];
        let (dark, light) = if p.is_string() { (name(p), None) } else { (name(&p["dark"]), name(&p["light"])) };
        items.push(Item { app: app(&it["app"]), title, text: both(&it["text"], MAX_TEXT), dark, light });
    }
    if items.is_empty() {
        return Err("nothing in it".into());
    }
    // les applications concernées : la liste du manifeste, sinon celles des nouveautés
    let mut list: Vec<App> = v["apps"].as_array().into_iter().flatten().take(64).filter_map(app).collect();
    if list.is_empty() {
        list = items.iter().filter_map(|i| i.app).collect();
    }
    let mut apps = vec![];
    for a in list {
        if !apps.contains(&a) {
            apps.push(a);
        }
    }
    // (a key that the suites already released do not read: they show the same items, schema 1 stays)
    Ok(Manifest { apps, items, video: parse_video(&v["video"]) })
}

/// `"video": {"file": "x.mp4", "poster": {"dark": …, "light": …} or "x.jpg", "title": …, "text": …}`. A name that is
/// not a plain .mp4 of the release: no video (the items stay). A poster from elsewhere: no poster.
fn parse_video(v: &Value) -> Option<Video> {
    let file = v["file"].as_str().filter(|f| video_name(f))?.to_string();
    let name = |v: &Value| v.as_str().filter(|n| picture_name(n)).map(String::from);
    let p = &v["poster"];
    let (dark, light) = if p.is_string() { (name(p), None) } else { (name(&p["dark"]), name(&p["light"])) };
    Some(Video { file, title: both(&v["title"], MAX_TITLE), text: both(&v["text"], MAX_TEXT), dark, light })
}

impl Item {
    /// L'image du thème, sinon celle de l'autre.
    fn picture(&self, dark: bool) -> Option<&str> {
        let (a, b) = if dark { (&self.dark, &self.light) } else { (&self.light, &self.dark) };
        a.as_deref().or(b.as_deref())
    }
}

impl Video {
    /// The poster of the theme, else the other one.
    pub fn poster(&self, dark: bool) -> Option<&str> {
        let (a, b) = if dark { (&self.dark, &self.light) } else { (&self.light, &self.dark) };
        a.as_deref().or(b.as_deref())
    }
}

/// Les notes de version (du Markdown) en texte simple : titres, puces et gras sans leurs signes, rien d'interprété.
fn plain_notes(md: &str) -> String {
    let mut out = String::new();
    for line in md.lines().take(400) {
        let t = line.trim();
        let t = t.trim_start_matches('#').trim_start();
        let (bullet, rest) = match t.strip_prefix("- ").or(t.strip_prefix("* ")) {
            Some(r) => (if line.starts_with(' ') { "    • " } else { "• " }, r),
            None => ("", t),
        };
        let rest = clean_text(&rest.replace("**", "").replace('`', ""), 600);
        if rest.is_empty() && (out.is_empty() || out.ends_with("\n\n")) {
            continue;
        }
        out.push_str(bullet);
        out.push_str(&rest);
        out.push('\n');
        if out.chars().count() > MAX_NOTES {
            break;
        }
    }
    cut(out.trim_end().to_string(), MAX_NOTES)
}

// ───────────────────────── ce qui a été manqué ─────────────────────────

/// Depuis quelle version la personne n'a rien vu, pour l'écran de `shown` : la plus ancienne entre la dernière dont
/// les nouveautés ont été montrées (`seen`) et celle qui est installée, si elles sont plus anciennes que `shown`.
/// None : inconnue (une installation d'avant cet écran), ou rien de plus ancien (première installation, même version,
/// retour en arrière).
pub fn since(seen: &str, installed: &str, shown: &str) -> Option<String> {
    let older = |v: &str| (clean_version(v).is_some() && plume_update::newer(shown, v)).then(|| v.to_string());
    match (older(seen), older(installed)) {
        (Some(a), Some(b)) => Some(if plume_update::newer(&a, &b) { b } else { a }),
        (a, b) => a.or(b),
    }
}

/// Les versions sautées : celles de `found` après `since` et avant `shown`, de la plus récente à la plus ancienne, sans
/// doublon. Rend les `cap` premières et le nombre des autres.
pub fn pick_missed(found: &[String], since: &str, shown: &str, cap: usize) -> (Vec<String>, usize) {
    use std::cmp::Ordering;
    let order = |a: &String, b: &String| match (plume_update::newer(a, b), plume_update::newer(b, a)) {
        (true, _) => Ordering::Less,
        (_, true) => Ordering::Greater,
        _ => Ordering::Equal,
    };
    let mut list: Vec<String> = found.iter().filter(|v| plume_update::newer(v, since) && plume_update::newer(shown, v)).cloned().collect();
    list.sort_by(order);
    list.dedup_by(|a, b| order(a, b) == Ordering::Equal);
    let more = list.len().saturating_sub(cap);
    list.truncate(cap);
    (list, more)
}

/// La version qui suit tout juste (1.3.1 puis 1.3.2) : rien n'a pu être sauté, inutile de demander la liste.
fn next_patch(since: &str, shown: &str) -> bool {
    let parts = |v: &str| v.split('.').map(|p| p.parse::<u32>().ok()).collect::<Option<Vec<u32>>>();
    match (parts(since), parts(shown)) {
        (Some(a), Some(b)) if a.len() == 3 && b.len() == 3 => a[..2] == b[..2] && a[2].checked_add(1) == Some(b[2]),
        _ => false,
    }
}

/// Les titres et les phrases des versions sautées (sans leurs images). Une version qui ne vient pas est passée.
fn load_missed(version: &str, since: &str, on: &mut dyn FnMut(Part)) {
    if !plume_update::newer(version, since) || next_patch(since, version) {
        return;
    }
    let end = Instant::now() + MISSED_BUDGET;
    let Ok(found) = remote::versions(version) else { return };
    let (list, more) = pick_missed(&found, since, version, MAX_MISSED);
    let mut versions = vec![];
    for v in list {
        if Instant::now() > end {
            break;
        }
        if let Some(m) = remote::file(&v, MANIFEST, MANIFEST_MAX).ok().and_then(|b| parse(&b, &v).ok()) {
            versions.push((v, m));
        }
    }
    if !versions.is_empty() {
        on(Part::Missed(Missed { since: since.into(), versions, more }));
    }
}

// ───────────────────────── les images ─────────────────────────

/// Le type et les dimensions d'une image, lus dans son en-tête sans rien décoder. None : ni PNG ni JPEG, ou malsaine.
fn header(b: &[u8]) -> Option<(Kind, u32, u32)> {
    let be32 = |i: usize| b.get(i..i + 4).map(|s| u32::from_be_bytes(s.try_into().unwrap()));
    let be16 = |i: usize| b.get(i..i + 2).map(|s| u16::from_be_bytes(s.try_into().unwrap()) as u32);
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        if be32(8)? != 13 || b.get(12..16)? != b"IHDR" {
            return None;
        }
        // entière : les blocs se suivent jusqu'au dernier (Windows montrerait la moitié d'une image coupée)
        let mut i = 8usize;
        while b.get(i + 4..i + 8)? != b"IEND" {
            i = i.checked_add(be32(i)? as usize)?.checked_add(12)?;
        }
        return Some((Kind::Png, be32(16)?, be32(20)?));
    }
    if !b.starts_with(&[0xff, 0xd8, 0xff]) {
        return None;
    }
    // un JPEG progressif de milliers de balayages occuperait le processeur pour rien
    if b.windows(2).filter(|w| w == &[0xff, 0xda]).count() > MAX_SCANS {
        return None;
    }
    // entier : la marque de fin est là
    if !b.windows(2).any(|w| w == [0xff, 0xd9]) {
        return None;
    }
    let mut i = 2;
    for _ in 0..200 {
        if *b.get(i)? != 0xff {
            return None;
        }
        let marker = *b.get(i + 1)?;
        match marker {
            0xff => i += 1,
            // SOF0, SOF1, SOF2 : les JPEG que Windows lit
            0xc0..=0xc2 => return Some((Kind::Jpeg, be16(i + 7)?, be16(i + 5)?)),
            0xc3..=0xcf if !matches!(marker, 0xc4 | 0xc8 | 0xcc) => return None,
            0xd8..=0xda => return None,
            _ => {
                let len = be16(i + 2)? as usize;
                if len < 2 {
                    return None;
                }
                i += 2 + len;
            }
        }
    }
    None
}

/// Vérifie une image : type, dimensions permises, puis un décodage complet (hors de la fenêtre).
pub fn check_picture(bytes: Vec<u8>) -> Option<Picture> {
    if bytes.len() > PICTURE_MAX {
        return None;
    }
    let (kind, w, h) = header(&bytes)?;
    if !(MIN_SIDE..=MAX_W).contains(&w) || !(MIN_SIDE..=MAX_H).contains(&h) {
        return None;
    }
    let p = Picture { bytes: bytes.into(), kind, w, h };
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let src = p.source(&wic)?;
        let mut pixels = vec![0u8; w as usize * h as usize * 4];
        src.CopyPixels(std::ptr::null(), w * 4, &mut pixels).ok()?;
    }
    Some(p)
}

impl Picture {
    /// L'image, prête pour Direct2D. Seul le décodeur de son type est essayé, et ses dimensions doivent être celles lues.
    pub fn source(&self, wic: &IWICImagingFactory) -> Option<IWICBitmapSource> {
        unsafe {
            let stream = wic.CreateStream().ok()?;
            stream.InitializeFromMemory(&self.bytes).ok()?;
            let format = match self.kind {
                Kind::Png => &GUID_ContainerFormatPng,
                Kind::Jpeg => &GUID_ContainerFormatJpeg,
            };
            let decoder = wic.CreateDecoder(format, std::ptr::null()).ok()?;
            decoder.Initialize(&stream, WICDecodeMetadataCacheOnDemand).ok()?;
            let frame: IWICBitmapFrameDecode = decoder.GetFrame(0).ok()?;
            let (mut w, mut h) = (0, 0);
            frame.GetSize(&mut w, &mut h).ok()?;
            if (w, h) != (self.w, self.h) {
                return None;
            }
            let conv = wic.CreateFormatConverter().ok()?;
            conv.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
            conv.cast::<IWICBitmapSource>().ok()
        }
    }
}

// ───────────────────────── la vidéo ─────────────────────────

/// The brands (in the file type box) of the MP4 files Windows plays.
const BRANDS: [&[u8; 4]; 13] = [b"isom", b"iso2", b"iso3", b"iso4", b"iso5", b"iso6", b"mp41", b"mp42", b"avc1", b"M4V ", b"mmp4", b"MSNV", b"dash"];
/// Boxes at the top of a file: a handful in a plain MP4, two per fragment in a fragmented one.
const MAX_BOXES: usize = 4096;

/// Checks the frame of an MP4 file without decoding anything: a file type box first, with a brand Windows plays, then
/// boxes that follow one another up to the exact end of the file, with the index (`moov`) and the media data (`mdat`)
/// among them. A file cut on its way, a web page, a picture or a program does not pass. `read_at` fills a buffer from
/// a place of the file (false: it cannot).
fn mp4_check(len: u64, read_at: &mut dyn FnMut(u64, &mut [u8]) -> bool) -> Result<(), &'static str> {
    let be32 = |b: &[u8]| u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as u64;
    let mut head = [0u8; 8];
    if len < 16 || !read_at(0, &mut head) {
        return Err("too short");
    }
    let size = be32(&head);
    if &head[4..] != b"ftyp" {
        return Err("not an MP4 file");
    }
    if !(16..=4096).contains(&size) || size > len {
        return Err("a strange file type box");
    }
    let mut ftyp = vec![0u8; size as usize];
    if !read_at(0, &mut ftyp) {
        return Err("unreadable");
    }
    // the main brand, then the compatible ones
    let known = |b: &[u8]| BRANDS.iter().any(|k| &k[..] == b);
    if !known(&ftyp[8..12]) && !ftyp[16..].as_chunks::<4>().0.iter().any(|b| known(b)) {
        return Err("not an MP4 brand");
    }
    let (mut pos, mut moov, mut mdat) = (0u64, false, false);
    for _ in 0..MAX_BOXES {
        if pos == len {
            return if moov && mdat { Ok(()) } else { Err("no index or no media data") };
        }
        let left = len - pos;
        if left < 8 {
            return Err("cut");
        }
        let mut h = [0u8; 16];
        let n = if left >= 16 { 16 } else { 8 };
        if !read_at(pos, &mut h[..n]) {
            return Err("unreadable");
        }
        let name = &h[4..8];
        if !name.iter().all(|c| (0x20..=0x7e).contains(c)) {
            return Err("not a box");
        }
        let (size, head_len) = match be32(&h) {
            // up to the end of the file
            0 => (left, 8),
            // a 64-bit size
            1 if n == 16 => (u64::from_be_bytes([h[8], h[9], h[10], h[11], h[12], h[13], h[14], h[15]]), 16),
            1 => return Err("cut"),
            s => (s, 8),
        };
        if size < head_len {
            return Err("a box smaller than its head");
        }
        if size > left {
            return Err("cut");
        }
        moov |= name == b"moov";
        mdat |= name == b"mdat";
        pos += size;
    }
    Err("too many boxes")
}

#[cfg(test)]
fn mp4_bytes(b: &[u8]) -> Result<(), &'static str> {
    mp4_check(b.len() as u64, &mut |at, buf| {
        let start = at as usize;
        b.get(start..start + buf.len()).map(|s| buf.copy_from_slice(s)).is_some()
    })
}

/// The MP4 check of a file on the disk, which must also be at most `max` bytes.
pub fn mp4_file(path: &Path, max: u64) -> Result<(), &'static str> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).map_err(|_| "unreadable")?;
    let len = f.metadata().map_err(|_| "unreadable")?.len();
    if len > max {
        return Err("too large");
    }
    mp4_check(len, &mut |at, buf| f.seek(SeekFrom::Start(at)).is_ok() && f.read_exact(buf).is_ok())
}

/// The name of the kept video in its version's folder (« v- » : a name like con.mp4 never becomes a Windows device).
fn video_file(name: &str) -> String {
    format!("v-{name}")
}

/// The video kept in `dir`, if it is still whole and allowed; a damaged one is removed.
fn kept_video(dir: &Path, name: &str, max: u64) -> Option<PathBuf> {
    let f = dir.join(video_file(name));
    if !f.is_file() {
        return None;
    }
    if mp4_file(&f, max).is_ok() {
        return Some(f);
    }
    let _ = std::fs::remove_file(&f);
    None
}

/// The video of `version` on this PC: the kept one, else downloaded from the release (at most `max` bytes) into the
/// version's folder, then checked. `progress` gets the bytes so far and the size announced; it stops the download by
/// answering false. To call away from the window's thread.
pub fn fetch_video(version: &str, name: &str, max: u64, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<PathBuf, VideoError> {
    fetch_video_in(&folder(), version, name, max, |to, progress| remote::video(version, name, max, to, progress), progress)
}

/// One video download at a time: one given up (its screen closed) may still wait for its server for a few seconds,
/// and when it goes it removes its file, whose name is the same as the next download's.
static FETCHING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// [`fetch_video`] in the folder `root`, `download` filling a file as `remote::video` does (and removing it when it
/// fails).
fn fetch_video_in(
    root: &Path,
    version: &str,
    name: &str,
    max: u64,
    download: impl FnOnce(&Path, &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<u64, VideoFail>,
    progress: &mut dyn FnMut(u64, Option<u64>) -> bool,
) -> Result<PathBuf, VideoError> {
    if clean_version(version).as_deref() != Some(version) || !video_name(name) {
        return Err(VideoError::Refused);
    }
    let _one = FETCHING.lock().unwrap_or_else(|e| e.into_inner());
    // (given up while it waited for the one before)
    if !progress(0, None) {
        return Err(VideoError::Cancelled);
    }
    let dir = root.join(version);
    if let Some(f) = kept_video(&dir, name, max) {
        return Ok(f);
    }
    std::fs::create_dir_all(&dir).map_err(|_| VideoError::Download)?;
    let part = dir.join(format!("{}.part", video_file(name)));
    match download(&part, progress) {
        Ok(_) => {}
        Err(VideoFail::TooLarge) => return Err(VideoError::Refused),
        Err(VideoFail::Cancelled) => return Err(VideoError::Cancelled),
        Err(VideoFail::Other(_)) => return Err(VideoError::Download),
    }
    if mp4_file(&part, max).is_err() {
        let _ = std::fs::remove_file(&part);
        return Err(VideoError::Refused);
    }
    let file = dir.join(video_file(name));
    let _ = std::fs::remove_file(&file);
    if std::fs::rename(&part, &file).is_err() {
        let _ = std::fs::remove_file(&part);
        return Err(VideoError::Download);
    }
    Ok(file)
}

/// A video that Media Foundation could not play: removed, so that it is not kept for nothing.
pub fn forget_video(path: &Path) {
    if path.starts_with(folder()) {
        let _ = std::fs::remove_file(path);
    }
}

// ───────────────────────── le chargement ─────────────────────────

/// Le dossier des nouveautés gardées : un sous-dossier par version.
fn folder() -> PathBuf {
    apps::data_dir().join("whatsnew")
}

fn keep(dir: &Path, name: &str, bytes: &[u8]) {
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(dir.join(name), bytes);
}

fn kept(dir: &Path, name: &str, max: usize) -> Option<Vec<u8>> {
    let f = dir.join(name);
    std::fs::metadata(&f).ok().filter(|m| m.is_file() && m.len() as usize <= max)?;
    std::fs::read(f).ok()
}

/// Oublie les nouveautés des autres versions.
fn clean(root: &Path, keep: &[&str]) {
    for e in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if clean_version(&name).as_deref() == Some(name.as_str()) && !keep.contains(&name.as_str()) && e.file_type().is_ok_and(|t| t.is_dir()) {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
}

/// Charge les nouveautés d'une version (déjà gardées sur ce PC, sinon GitHub) et les donne au fur et à mesure. À
/// appeler hors du fil de la fenêtre : cela prend quelques secondes, au plus [`BUDGET`]. `since` : la dernière
/// version vue (voir [`since`]), pour les nouveautés des versions sautées.
pub fn load(version: &str, since: Option<&str>, dark: bool, on: &mut dyn FnMut(Part)) {
    if clean_version(version).as_deref() == Some(version) {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        clean(&folder(), &[version, plume_update::SUITE_VERSION]);
        load_from(&folder().join(version), version, since, dark, on);
    }
    on(Part::End);
}

fn load_from(dir: &Path, version: &str, since: Option<&str>, dark: bool, on: &mut dyn FnMut(Part)) {
    let end = Instant::now() + BUDGET;
    let local = kept(dir, MANIFEST, MANIFEST_MAX).and_then(|b| parse(&b, version).ok());
    let manifest = local.or_else(|| {
        let bytes = remote::file(version, MANIFEST, MANIFEST_MAX).ok()?;
        let m = parse(&bytes, version).ok()?;
        keep(dir, MANIFEST, &bytes);
        Some(m)
    });
    let Some(manifest) = manifest else {
        // pas de manifeste : le texte des notes de version
        let notes = kept(dir, "notes.txt", MAX_NOTES * 4).and_then(|b| String::from_utf8(b).ok()).or_else(|| {
            let n: String = remote::notes(version).ok()?.chars().take(MAX_NOTES).collect();
            keep(dir, "notes.txt", n.as_bytes());
            Some(n)
        });
        if let Some(n) = notes.map(|n| plain_notes(&n)).filter(|n| !n.is_empty()) {
            on(Part::Notes(n));
        }
        return;
    };
    let wanted: Vec<Option<String>> = manifest.items.iter().map(|i| i.picture(dark).map(String::from)).collect();
    // the video's poster first: the video is the first slide (the video itself waits for the person's click)
    let poster = manifest.video.as_ref().and_then(|v| v.poster(dark)).map(String::from);
    on(Part::Manifest(manifest));
    // les textes des versions sautées, petits : avant les images, pour que l'écran ne bouge plus ensuite
    if let Some(since) = since {
        load_missed(version, since, on);
    }
    let mut total = 0usize;
    let all = poster.map(|p| (None, p)).into_iter().chain(wanted.into_iter().enumerate().filter_map(|(i, n)| n.map(|n| (Some(i), n))));
    for (i, name) in all {
        if Instant::now() > end || total >= TOTAL_MAX {
            return;
        }
        // « p- » : un nom comme con.png ne devient jamais un périphérique de Windows
        let file = format!("p-{name}");
        let local = kept(dir, &file, PICTURE_MAX).and_then(check_picture);
        let picture = local.or_else(|| {
            let bytes = remote::file(version, &name, PICTURE_MAX.min(TOTAL_MAX - total)).ok()?;
            total += bytes.len();
            let p = check_picture(bytes)?;
            keep(dir, &file, &p.bytes);
            Some(p)
        });
        if let Some(p) = picture {
            on(match i {
                Some(i) => Part::Picture(i, p),
                None => Part::Poster(p),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plume_update::whatsnew::VIDEO_MAX;

    const SAMPLE: &str = r#"{"schema":1,"version":"1.3.0","apps":["music","web","music","nope",7],
        "items":[{"app":"music","title":{"en":"Jam","fr":"Jam FR"},"text":{"en":"Listen together."},"picture":{"dark":"jam-dark.png","light":"jam-light.png"}},
                 {"app":"suite","title":"Only one text","picture":"one.jpg"},{"title":""},7,null]}"#;

    #[test]
    fn manifest() {
        let m = parse(SAMPLE.as_bytes(), "1.3.0").unwrap();
        assert_eq!(m.apps, [App::Music, App::Web]);
        assert_eq!(m.items.len(), 2);
        assert_eq!(m.items[0].title, ["Jam", "Jam FR"]);
        assert_eq!(m.items[0].text, ["Listen together.", "Listen together."]);
        assert_eq!((m.items[0].picture(true), m.items[0].picture(false)), (Some("jam-dark.png"), Some("jam-light.png")));
        assert_eq!((m.items[1].app, m.items[1].picture(false)), (None, Some("one.jpg")));
        assert!(parse(SAMPLE.as_bytes(), "1.4.0").is_err());
    }

    /// Le manifeste publié avec cette version est lisible, complet, et ses images existent et sont acceptées.
    #[test]
    fn published_sample() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/whatsnew");
        for e in std::fs::read_dir(root).unwrap().flatten().filter(|e| e.path().is_dir()) {
            let version = e.file_name().to_string_lossy().into_owned();
            assert_eq!(clean_version(&version).as_deref(), Some(version.as_str()));
            let bytes = std::fs::read(e.path().join(MANIFEST)).unwrap();
            let raw: Value = serde_json::from_slice(&bytes).unwrap();
            let m = parse(&bytes, &version).unwrap();
            assert_eq!(raw["items"].as_array().unwrap().len(), m.items.len(), "une nouveauté a été refusée");
            assert_eq!(raw["apps"].as_array().unwrap().len(), m.apps.len(), "une application inconnue");
            for (i, it) in m.items.iter().enumerate() {
                assert!(it.title.iter().chain(&it.text).all(|t| !t.is_empty() && !t.ends_with('…')), "{it:?}");
                assert_ne!(it.text[0], it.text[1], "pas de français : {it:?}");
                for name in [&it.dark, &it.light].into_iter().flatten() {
                    let p = check_picture(std::fs::read(e.path().join(name)).unwrap()).unwrap_or_else(|| panic!("{name} refusée"));
                    assert!((p.w as f32 / p.h as f32 - 16.0 / 9.0).abs() < 0.01, "{name} : {}x{}", p.w, p.h);
                }
                assert!(it.picture(true).is_some() || raw["items"][i]["picture"].is_null());
            }
            // the video: its name accepted, its texts, its posters at 16:9, and the file itself when it is here (it
            // is uploaded with the release, never committed)
            let Some(v) = &m.video else {
                assert!(raw["video"].is_null(), "{version}: the video was refused");
                continue;
            };
            assert!(v.title.iter().chain(&v.text).all(|t| !t.ends_with('…')), "{v:?}");
            assert!(raw["video"]["title"].is_null() || v.title.iter().all(|t| !t.is_empty()), "{v:?}");
            assert!(raw["video"]["text"].is_null() || v.text[0] != v.text[1], "pas de français : {v:?}");
            assert!(raw["video"]["poster"].is_null() || v.poster(true).is_some(), "{version}: the poster was refused");
            for name in [&v.dark, &v.light].into_iter().flatten() {
                let p = check_picture(std::fs::read(e.path().join(name)).unwrap()).unwrap_or_else(|| panic!("{name} refusée"));
                assert!((p.w as f32 / p.h as f32 - 16.0 / 9.0).abs() < 0.01, "{name} : {}x{}", p.w, p.h);
            }
            let local = e.path().join(&v.file);
            if local.exists() {
                assert_eq!(mp4_file(&local, VIDEO_MAX), Ok(()), "{}", local.display());
            }
        }
    }

    #[test]
    fn hostile_manifests() {
        assert!(parse(&vec![b' '; MANIFEST_MAX + 1], "1.3.0").is_err());
        assert!(parse(b"<html>not found</html>", "1.3.0").is_err());
        assert!(parse(b"\xff\xfe", "1.3.0").is_err());
        assert!(parse("[".repeat(30_000).as_bytes(), "1.3.0").is_err()); // pas de débordement de pile
        assert!(parse(br#"{"schema":2,"version":"1.3.0","items":[{"title":"x"}]}"#, "1.3.0").is_err());
        assert!(parse(br#"{"schema":1,"version":"1.3.0","items":[]}"#, "1.3.0").is_err());
        assert!(parse(br#"{"schema":1,"version":"1.3.0","items":{"title":"x"}}"#, "1.3.0").is_err());
        // une image d'ailleurs est ignorée, son texte reste
        for bad in ["https://evil.example/a.png", "../../a.png", "a/b.png", "a.svg", "a.exe"] {
            let m = parse(format!(r#"{{"schema":1,"version":"1.3.0","items":[{{"title":"x","picture":"{bad}"}}]}}"#).as_bytes(), "1.3.0").unwrap();
            assert_eq!(m.items[0].picture(true), None, "{bad}");
        }
        // trop d'entrées, trop de texte, caractères d'inversion et de contrôle
        let many = format!(r#"{{"schema":1,"version":"1.3.0","items":[{}]}}"#, vec![r#"{"title":"x"}"#; 500].join(","));
        assert_eq!(parse(many.as_bytes(), "1.3.0").unwrap().items.len(), MAX_ITEMS);
        let long = format!(r#"{{"schema":1,"version":"1.3.0","items":[{{"title":"{}","text":"{}"}}]}}"#, "a ".repeat(900), "b".repeat(9000));
        let m = parse(long.as_bytes(), "1.3.0").unwrap();
        assert!(m.items[0].title[0].chars().count() <= MAX_TITLE && m.items[0].title[0].ends_with('…'));
        assert_eq!(m.items[0].text[0].chars().count(), MAX_TEXT);
        assert_eq!(clean_text("a\u{202e}gpj\u{0}\n\tb\u{200b}", 80), "agpj b");
        // du texte qui ressemble à du code n'est que du texte
        assert_eq!(clean_text("<script>alert(1)</script>", 80), "<script>alert(1)</script>");
    }

    #[test]
    fn missed_since() {
        // après une mise à jour : la dernière version vue
        assert_eq!(since("1.2.0", "1.3.2", "1.3.2").as_deref(), Some("1.2.0"));
        // une version proposée : l'installée, ou plus ancienne si ses nouveautés n'ont pas été vues
        assert_eq!(since("1.3.0", "1.3.0", "1.3.2").as_deref(), Some("1.3.0"));
        assert_eq!(since("1.2.0", "1.3.0", "1.3.2").as_deref(), Some("1.2.0"));
        assert_eq!(since("", "1.3.0", "1.3.2").as_deref(), Some("1.3.0"));
        // la version d'avant inconnue, déjà vue, ou un retour en arrière : rien de manqué
        assert_eq!(since("", "1.3.2", "1.3.2"), None);
        assert_eq!(since("1.3.2", "1.3.2", "1.3.2"), None);
        assert_eq!(since("1.4.0", "1.3.2", "1.3.2"), None);
        assert_eq!(since("broken", "1.3.2", "1.3.2"), None);
        // 1.10 vient après 1.9
        assert_eq!(since("1.9.0", "1.10.0", "1.10.0").as_deref(), Some("1.9.0"));
        assert_eq!(since("1.10.0", "1.10.0", "1.9.0"), None);
    }

    #[test]
    fn missed_versions() {
        let found: Vec<String> = ["1.3.0", "1.3.1", "1.3.2", "1.2.0", "1.10.0", "1.9.0", "1.9.1", "1.1.0", "1.3.1"].map(String::from).to_vec();
        let pick = |since: &str, shown: &str, cap: usize| pick_missed(&found, since, shown, cap);
        let list = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        // de 1.2.0 à 1.3.2 : celles d'entre les deux, la plus récente d'abord, sans doublon
        assert_eq!(pick("1.2.0", "1.3.2", 8), (list(&["1.3.1", "1.3.0"]), 0));
        // une seule version de plus : rien, et la liste n'est même pas demandée
        assert_eq!(pick("1.3.1", "1.3.2", 8), (list(&[]), 0));
        assert!(next_patch("1.3.1", "1.3.2") && !next_patch("1.2.0", "1.3.2") && !next_patch("1.3.9", "1.4.0") && !next_patch("1.3", "1.4"));
        // la même version, un retour en arrière
        assert_eq!(pick("1.3.2", "1.3.2", 8), (list(&[]), 0));
        assert_eq!(pick("1.10.0", "1.3.2", 8), (list(&[]), 0));
        // 1.10 après 1.9, comparées en nombres
        assert_eq!(pick("1.3.2", "1.10.1", 8), (list(&["1.10.0", "1.9.1", "1.9.0"]), 0));
        // une limite : les plus récentes, et combien d'autres
        assert_eq!(pick("1.0.0", "2.0.0", 3), (list(&["1.10.0", "1.9.1", "1.9.0"]), 5));
        // ni la version d'avant ni celle de l'écran
        assert!(!pick("1.1.0", "1.10.0", 8).0.iter().any(|v| v == "1.1.0" || v == "1.10.0"));
    }

    #[test]
    fn notes_text() {
        let t = plain_notes("## 1.3.0\n\nHello **world**\n\n\n- **A**: `b`\n  - c\n<img src=x onerror=alert(1)>\n");
        assert_eq!(t, "1.3.0\n\nHello world\n\n• A: b\n    • c\n<img src=x onerror=alert(1)>");
        assert!(plain_notes(&"x ".repeat(100_000)).chars().count() <= MAX_NOTES);
        assert!(plain_notes(&"- line of text\n".repeat(5_000)).chars().count() <= MAX_NOTES);
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        b.extend(w.to_be_bytes());
        b.extend(h.to_be_bytes());
        b.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
        b.extend(b"\0\0\0\0IEND\xaeB`\x82");
        b
    }

    #[test]
    fn picture_headers() {
        assert_eq!(header(&png(1600, 900)), Some((Kind::Png, 1600, 900)));
        let mut jpg = vec![0xff, 0xd8, 0xff, 0xe0, 0, 4, 1, 2, 0xff, 0xc0, 0, 11, 8];
        jpg.extend([3, 0x84, 6, 0x40, 1, 1, 0x11, 0, 0xff, 0xd9]); // 900 × 1600
        assert_eq!(header(&jpg), Some((Kind::Jpeg, 1600, 900)));
        for bad in [&b"GIF89a"[..], b"RIFF\0\0\0\0WEBP", b"<svg/>", b"", b"\x89PNG", b"\xff\xd8\xff", b"BM", b"MZ\x90"] {
            assert_eq!(header(bad), None);
        }
        // trop de balayages
        let mut scans = jpg.clone();
        scans.extend([0xff, 0xda].repeat(100));
        assert_eq!(header(&scans), None);
    }

    #[test]
    fn pictures_are_checked_before_decoding() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        assert!(check_picture(png(60_000, 60_000)).is_none()); // bombe
        assert!(check_picture(png(4, 4)).is_none());
        assert!(check_picture(png(1600, 900)).is_none()); // un en-tête sans image
        assert!(check_picture(vec![0; PICTURE_MAX + 1]).is_none());
        let real = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/brand/plume-suite-256.png")).unwrap();
        let p = check_picture(real.clone()).unwrap();
        assert_eq!((p.w, p.h, p.kind), (256, 256, Kind::Png));
        for cut in [real.len() / 2, real.len() - 12, 60, 20] {
            assert!(check_picture(real[..cut].to_vec()).is_none(), "coupée à {cut}");
        }
        // des octets abîmés au hasard ne font jamais paniquer
        for i in 0..200 {
            let mut b = real.clone();
            let k = (i * 7919) % b.len();
            b[k] ^= 0x5a;
            let _ = check_picture(b);
        }
    }

    // ───────────────────────── the video ─────────────────────────

    const VIDEO: &str = r#"{"schema":1,"version":"1.10.0","apps":["web"],
        "video":{"file":"whatsnew-1-10-0.mp4","poster":{"dark":"video-dark.jpg","light":"video-light.jpg"},
                 "title":{"en":"See it move","fr":"Voyez-le bouger"},"text":{"en":"Two minutes.","fr":"Deux minutes."}},
        "items":[{"app":"web","title":{"en":"Tabs","fr":"Onglets"},"text":"Text.","picture":"tabs.jpg"}]}"#;

    #[test]
    fn video_manifest() {
        let m = parse(VIDEO.as_bytes(), "1.10.0").unwrap();
        let v = m.video.as_ref().unwrap();
        assert_eq!(v.file, "whatsnew-1-10-0.mp4");
        assert_eq!(v.title, ["See it move", "Voyez-le bouger"]);
        assert_eq!(v.text, ["Two minutes.", "Deux minutes."]);
        assert_eq!((v.poster(true), v.poster(false)), (Some("video-dark.jpg"), Some("video-light.jpg")));
        assert_eq!((m.items.len(), m.apps.clone()), (1, vec![App::Web]));
        // the title, the sentence and the poster may be left out (one poster for both themes, or none)
        let short = r#"{"schema":1,"version":"1.10.0","video":{"file":"a.mp4","poster":"p.png"},"items":[{"title":"x"}]}"#;
        let v = parse(short.as_bytes(), "1.10.0").unwrap().video.unwrap();
        let none = [String::new(), String::new()];
        assert_eq!((&v.title, &v.text, v.poster(true), v.poster(false)), (&none, &none, Some("p.png"), Some("p.png")));
        let bare = r#"{"schema":1,"version":"1.10.0","video":{"file":"a.mp4"},"items":[{"title":"x"}]}"#;
        assert_eq!(parse(bare.as_bytes(), "1.10.0").unwrap().video.unwrap().poster(true), None);
        // a manifest without a video: none, and nothing else changes
        assert_eq!(parse(SAMPLE.as_bytes(), "1.3.0").unwrap().video, None);
    }

    #[test]
    fn hostile_videos() {
        let with = |video: &str| {
            parse(format!(r#"{{"schema":1,"version":"1.10.0","video":{video},"items":[{{"title":"x","picture":"x.png"}}]}}"#).as_bytes(), "1.10.0")
        };
        // not a plain .mp4 name of this release: no video, the items as before
        for bad in [
            r#""a.mp4""#,
            "7",
            "null",
            "[]",
            "{}",
            r#"{"file":7}"#,
            r#"{"file":"https://evil.example/a.mp4"}"#,
            r#"{"file":"//evil.example/a.mp4"}"#,
            r#"{"file":"../a.mp4"}"#,
            r#"{"file":"a/b.mp4"}"#,
            r#"{"file":"a\\b.mp4"}"#,
            r#"{"file":"a.MP4"}"#,
            r#"{"file":"a.mov"}"#,
            r#"{"file":"a.mp4.exe"}"#,
            r#"{"file":"a.exe"}"#,
            r#"{"file":"a.mp4?x=1"}"#,
            r#"{"file":"con:.mp4"}"#,
        ] {
            let m = with(bad).unwrap();
            assert_eq!(m.video, None, "{bad}");
            assert_eq!((m.items.len(), m.items[0].picture(true)), (1, Some("x.png")), "{bad}");
        }
        // a poster from elsewhere is ignored, the video stays
        let v = with(r#"{"file":"a.mp4","poster":{"dark":"https://evil.example/p.png","light":"../p.png"}}"#).unwrap().video.unwrap();
        assert_eq!((v.file.as_str(), v.poster(true), v.poster(false)), ("a.mp4", None, None));
        let v = with(r#"{"file":"a.mp4","poster":"a.mp4"}"#).unwrap().video.unwrap();
        assert_eq!(v.poster(true), None, "a video is not a poster");
        // texts cleaned and cut like the others
        // (a right-to-left override and a NUL, written by serde_json: no such character in this source)
        let text = serde_json::to_string(&format!("{}b{}c", char::from_u32(0x202e).unwrap(), char::from_u32(0).unwrap())).unwrap();
        let v = with(&format!(r#"{{"file":"a.mp4","title":"{}","text":{text}}}"#, "t ".repeat(300))).unwrap().video.unwrap();
        assert!(v.title[0].chars().count() <= MAX_TITLE && v.title[0].ends_with('…'), "{:?}", v.title);
        assert_eq!(v.text, ["b c", "b c"]);
        // a video alone is not enough: Plume Suite 1.8.1 and older, which do not know videos, would show nothing
        assert!(parse(br#"{"schema":1,"version":"1.10.0","video":{"file":"a.mp4"},"items":[]}"#, "1.10.0").is_err());
    }

    /// How Plume Suite 1.8.1 (and every version before this one) reads a manifest: `parse` as released in v1.8.1
    /// (git show v1.8.1:apps/suite/src/news.rs), unchanged but for what it gives back. Its helpers (`both`, `app`,
    /// `clean_text`, `picture_name`) are the same today.
    fn parse_181(bytes: &[u8], version: &str) -> Result<(Vec<App>, Vec<Item>), String> {
        if bytes.len() > MANIFEST_MAX {
            return Err("manifest too large".into());
        }
        let text = std::str::from_utf8(bytes).map_err(|_| "not UTF-8")?;
        let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
        if v["schema"].as_u64() != Some(1) {
            return Err("unknown schema".into());
        }
        if v["version"].as_str() != Some(version) {
            return Err("another version's manifest".into());
        }
        let name = |v: &Value| v.as_str().filter(|n| picture_name(n)).map(String::from);
        let mut items = vec![];
        for it in v["items"].as_array().into_iter().flatten().take(MAX_ITEMS) {
            let title = both(&it["title"], MAX_TITLE);
            if title[0].is_empty() {
                continue;
            }
            let p = &it["picture"];
            let (dark, light) = if p.is_string() { (name(p), None) } else { (name(&p["dark"]), name(&p["light"])) };
            items.push(Item { app: app(&it["app"]), title, text: both(&it["text"], MAX_TEXT), dark, light });
        }
        if items.is_empty() {
            return Err("nothing in it".into());
        }
        let mut list: Vec<App> = v["apps"].as_array().into_iter().flatten().take(64).filter_map(app).collect();
        if list.is_empty() {
            list = items.iter().filter_map(|i| i.app).collect();
        }
        let mut apps = vec![];
        for a in list {
            if !apps.contains(&a) {
                apps.push(a);
            }
        }
        Ok((apps, items))
    }

    /// A manifest with a video stays schema 1: the suites already released show exactly the same items and pictures
    /// (they never ask for the poster or the video), and this one shows the video first.
    #[test]
    fn released_suites_ignore_the_video() {
        let without: Value = {
            let mut v: Value = serde_json::from_str(VIDEO).unwrap();
            v.as_object_mut().unwrap().remove("video");
            v
        };
        let without = serde_json::to_vec(&without).unwrap();
        let old = parse_181(VIDEO.as_bytes(), "1.10.0").expect("1.8.1 refused a manifest with a video");
        assert_eq!(old, parse_181(&without, "1.10.0").unwrap());
        let new = parse(VIDEO.as_bytes(), "1.10.0").unwrap();
        assert_eq!(old, (new.apps.clone(), new.items.clone()));
        assert!(new.video.is_some());
        // and a manifest without a video reads the same in both
        let m = parse(SAMPLE.as_bytes(), "1.3.0").unwrap();
        assert_eq!(parse_181(SAMPLE.as_bytes(), "1.3.0").unwrap(), (m.apps, m.items));
        // the published manifests too
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/whatsnew");
        for e in std::fs::read_dir(root).unwrap().flatten().filter(|e| e.path().is_dir()) {
            let version = e.file_name().to_string_lossy().into_owned();
            let bytes = std::fs::read(e.path().join(MANIFEST)).unwrap();
            let m = parse(&bytes, &version).unwrap();
            assert_eq!(parse_181(&bytes, &version).unwrap(), (m.apps, m.items), "{version}");
        }
    }

    /// An ISO media file box: its size, its name, its body.
    fn bx(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut b = ((8 + body.len()) as u32).to_be_bytes().to_vec();
        b.extend(name);
        b.extend(body);
        b
    }

    fn ftyp(brands: &[&[u8; 4]]) -> Vec<u8> {
        let mut body = brands[0].to_vec();
        body.extend([0, 0, 2, 0]);
        for b in brands {
            body.extend(*b);
        }
        bx(b"ftyp", &body)
    }

    /// What FFmpeg writes: the file type, the index (moved to the front), the media data.
    fn good_mp4() -> Vec<u8> {
        [ftyp(&[b"isom", b"isom", b"iso2", b"avc1", b"mp41"]), bx(b"moov", &[0; 40]), bx(b"mdat", &[1; 500])].concat()
    }

    #[test]
    fn mp4_structure() {
        let good = good_mp4();
        assert_eq!(mp4_bytes(&good), Ok(()));
        // the media data before the index (as cameras write it), other boxes, a 64-bit size, a box up to the end
        let (f, moov, mdat) = (ftyp(&[b"mp42", b"mp42", b"isom"]), bx(b"moov", &[0; 40]), bx(b"mdat", &[1; 500]));
        assert_eq!(mp4_bytes(&[f.clone(), bx(b"free", &[]), mdat.clone(), moov.clone(), bx(b"uuid", &[3; 20])].concat()), Ok(()));
        let mut wide = vec![0, 0, 0, 1];
        wide.extend(b"mdat");
        wide.extend((16u64 + 300).to_be_bytes());
        wide.extend([5; 300]);
        assert_eq!(mp4_bytes(&[f.clone(), moov.clone(), wide.clone()].concat()), Ok(()));
        let mut to_end = vec![0, 0, 0, 0];
        to_end.extend(b"mdat");
        to_end.extend([6; 100]);
        assert_eq!(mp4_bytes(&[f.clone(), moov.clone(), to_end.clone()].concat()), Ok(()));
        let mut beyond = vec![0, 0, 0, 1];
        beyond.extend(b"mdat");
        beyond.extend(u64::MAX.to_be_bytes());
        let mut small = vec![0, 0, 0, 4];
        small.extend(b"free");
        let many: Vec<u8> = std::iter::repeat_n(bx(b"free", &[]), 20_000).flatten().collect();
        let refused: Vec<(&str, Vec<u8>)> = vec![
            ("nothing", vec![]),
            ("a web page", b"<html><body>404: Not Found</body></html>".to_vec()),
            ("a program", [b"MZ\x90\0".as_slice(), &[0; 300]].concat()),
            ("a picture", [b"\x89PNG\r\n\x1a\n".as_slice(), &[0; 300]].concat()),
            ("the file type not first", [moov.clone(), f.clone(), mdat.clone()].concat()),
            ("a QuickTime movie", [ftyp(&[b"qt  ", b"qt  "]), moov.clone(), mdat.clone()].concat()),
            ("cut in the middle", good[..good.len() / 2].to_vec()),
            ("cut by one byte", good[..good.len() - 1].to_vec()),
            ("bytes after the end", [good.clone(), vec![0, 0, 0]].concat()),
            ("no index", [f.clone(), mdat.clone()].concat()),
            ("no media data", [f.clone(), moov.clone()].concat()),
            ("a box smaller than its head", [f.clone(), small, moov.clone(), mdat.clone()].concat()),
            ("a 64-bit size past the end", [f.clone(), moov.clone(), beyond].concat()),
            ("a name that is not text", [f.clone(), bx(&[0, 1, 2, 3], &[]), moov.clone(), mdat.clone()].concat()),
            ("too many boxes", [f.clone(), moov.clone(), many, mdat.clone()].concat()),
            ("a file type box far too large", [bx(b"ftyp", &[b'i'; 9000]), moov.clone(), mdat.clone()].concat()),
        ];
        for (what, b) in refused {
            assert!(mp4_bytes(&b).is_err(), "{what}");
        }
        // random damage never panics
        for i in 0..400 {
            let mut b = good.clone();
            let k = (i * 7919) % b.len();
            b[k] ^= 0xa5;
            let _ = mp4_bytes(&b);
        }
        // a real video made by FFmpeg, when one is given (PLUME_SUITE_TEST_VIDEO)
        if let Ok(p) = std::env::var("PLUME_SUITE_TEST_VIDEO") {
            assert_eq!(mp4_file(Path::new(&p), VIDEO_MAX), Ok(()), "{p}");
        }
    }

    /// A kept video is used only if it is still whole; a damaged or too large one is removed.
    #[test]
    fn kept_videos() {
        let dir = std::env::temp_dir().join(format!("plume-news-video-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(video_file("good.mp4")), good_mp4()).unwrap();
        assert_eq!(kept_video(&dir, "good.mp4", VIDEO_MAX), Some(dir.join("v-good.mp4")));
        assert_eq!(kept_video(&dir, "good.mp4", 100), None, "larger than the limit");
        std::fs::write(dir.join(video_file("bad.mp4")), &good_mp4()[..300]).unwrap();
        assert_eq!(kept_video(&dir, "bad.mp4", VIDEO_MAX), None);
        assert!(!dir.join("v-bad.mp4").exists(), "a damaged video stays on the disk");
        assert_eq!(kept_video(&dir, "none.mp4", VIDEO_MAX), None);
        assert_eq!(video_file("con.mp4"), "v-con.mp4");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Two downloads of the same video: the first given up while its server still keeps it waiting (the screen was
    /// closed), the second started meanwhile (the screen opened again, Play clicked). The first one, when it finally
    /// goes, must not take the second one's file away: the video plays.
    #[test]
    fn a_video_given_up_spares_the_next_one() {
        use std::sync::mpsc::channel;
        let root = std::env::temp_dir().join(format!("plume-news-video-two-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (started_tx, started) = channel::<()>();
        let (wrote_tx, wrote) = channel::<()>();
        let (gone_tx, gone) = channel::<()>();
        let first = std::thread::spawn({
            let root = root.clone();
            move || {
                let r = fetch_video_in(
                    &root,
                    "1.10.0",
                    "a.mp4",
                    VIDEO_MAX,
                    |to, _| {
                        // a few bytes, then the server keeps it waiting; the person leaves and comes back
                        std::fs::write(to, &good_mp4()[..100]).unwrap();
                        started_tx.send(()).unwrap();
                        let _ = wrote.recv_timeout(Duration::from_secs(2));
                        // the server answers at last: the download given up goes, with its file (as plume-update does)
                        let _ = std::fs::remove_file(to);
                        Err(VideoFail::Cancelled)
                    },
                    &mut |_, _| true,
                );
                let _ = gone_tx.send(());
                r
            }
        });
        started.recv_timeout(Duration::from_secs(5)).unwrap();
        let second = fetch_video_in(
            &root,
            "1.10.0",
            "a.mp4",
            VIDEO_MAX,
            |to, _| {
                std::fs::write(to, good_mp4()).unwrap();
                let _ = wrote_tx.send(());
                let _ = gone.recv_timeout(Duration::from_secs(2));
                Ok(good_mp4().len() as u64)
            },
            &mut |_, _| true,
        );
        assert_eq!(first.join().unwrap(), Err(VideoError::Cancelled));
        let kept = root.join("1.10.0").join("v-a.mp4");
        assert_eq!(second, Ok(kept.clone()), "the second download lost its file");
        assert_eq!(std::fs::read(&kept).unwrap(), good_mp4());
        assert_eq!(std::fs::read_dir(root.join("1.10.0")).unwrap().count(), 1, "a .part file stayed");
        // given up while it waited for the one before: nothing is asked for
        std::fs::remove_file(&kept).unwrap();
        let r = fetch_video_in(&root, "1.10.0", "a.mp4", VIDEO_MAX, |_, _| panic!("downloaded after all"), &mut |_, _| false);
        assert_eq!(r, Err(VideoError::Cancelled));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn old_versions_are_forgotten() {
        let root = std::env::temp_dir().join(format!("plume-news-test-{}", std::process::id()));
        for v in ["1.1.0", "1.2.0", "1.3.0", "keep me", "x"] {
            std::fs::create_dir_all(root.join(v)).unwrap();
        }
        clean(&root, &["1.3.0", "1.2.0"]);
        let mut left: Vec<String> = std::fs::read_dir(&root).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["1.2.0", "1.3.0", "keep me", "x"]);
        let _ = std::fs::remove_dir_all(&root);
    }
}
