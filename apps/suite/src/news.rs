//! Les nouveautés d'une version : le manifeste (titres, phrases, images), lu dans le dépôt au tag de la version, et à
//! défaut le texte des notes de version. Voir docs/whatsnew/README.md pour le format.
//!
//! Tout ce qui vient d'Internet est traité comme hostile : textes nettoyés, coupés et dessinés tels quels ; images PNG
//! ou JPEG seulement, dimensions lues dans l'en-tête avant tout décodage, décodées une première fois hors de la fenêtre
//! par le décodeur attendu de Windows. Rien d'ici ne touche à ce que la mise à jour télécharge et vérifie.

use crate::apps::{self, ALL, App};
use plume_update::whatsnew::{self as remote, MANIFEST, MANIFEST_MAX, PICTURE_MAX, TOTAL_MAX, clean_version, picture_name};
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

/// Un morceau des nouveautés, dans l'ordre où il arrive.
pub enum Part {
    Manifest(Manifest),
    Notes(String),
    Picture(usize, Picture),
    End,
}

/// Les nouveautés d'une version, telles qu'elles sont arrivées jusqu'ici.
pub struct News {
    pub version: String,
    pub manifest: Option<Manifest>,
    pub notes: Option<String>,
    pub pictures: Vec<Option<Picture>>,
    /// Tout est arrivé (ou n'arrivera pas).
    pub done: bool,
}

impl News {
    pub fn new(version: &str) -> News {
        News { version: version.into(), manifest: None, notes: None, pictures: vec![], done: false }
    }

    pub fn add(&mut self, part: Part) {
        match part {
            Part::Manifest(m) => {
                self.pictures = vec![None; m.items.len()];
                self.manifest = Some(m);
            }
            Part::Notes(n) => self.notes = Some(n),
            Part::Picture(i, p) if i < self.pictures.len() => self.pictures[i] = Some(p),
            Part::Picture(..) => {}
            Part::End => self.done = true,
        }
    }

    pub fn items(&self) -> &[Item] {
        self.manifest.as_ref().map_or(&[], |m| &m.items)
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
    Ok(Manifest { apps, items })
}

impl Item {
    /// L'image du thème, sinon celle de l'autre.
    fn picture(&self, dark: bool) -> Option<&str> {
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
/// appeler hors du fil de la fenêtre : cela prend quelques secondes, au plus [`BUDGET`].
pub fn load(version: &str, dark: bool, on: &mut dyn FnMut(Part)) {
    if clean_version(version).as_deref() == Some(version) {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        clean(&folder(), &[version, plume_update::VERSION]);
        load_from(&folder().join(version), version, dark, on);
    }
    on(Part::End);
}

fn load_from(dir: &Path, version: &str, dark: bool, on: &mut dyn FnMut(Part)) {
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
    on(Part::Manifest(manifest));
    let mut total = 0usize;
    for (i, name) in wanted.into_iter().enumerate() {
        let Some(name) = name else { continue };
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
            on(Part::Picture(i, p));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
