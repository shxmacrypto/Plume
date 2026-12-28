//! Le volet d'aperçu (Alt+P, comme dans l'Explorateur) : à droite de la liste, l'élément qui a le focus. Une image est
//! affichée, un fichier texte montre son début, un dossier son nombre d'éléments ; sinon, son icône et ce qu'on en sait.
//! Espace montre le même contenu en grand (le coup d'œil), les flèches passent d'un élément à l'autre.
//! La lecture se fait sur un autre fil : la liste reste fluide pendant qu'une grande photo se décode.

use super::{App, Id, model::Location, view::I_EYE};
use crate::ui::{
    Align, Btn, Canvas, Font, Gfx, Rect, Theme, icons,
    parts::{self, Word, word},
    rect,
};
use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
use windows::{
    Win32::{
        Foundation::GENERIC_READ,
        Graphics::Imaging::{
            CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_ContainerFormatTiff, GUID_MetadataFormatApp1, GUID_MetadataFormatIfd,
            GUID_WICPixelFormat32bppPBGRA, IWICBitmapFrameDecode, IWICBitmapSource, IWICImagingFactory, WICBitmapDitherTypeNone,
            WICBitmapInterpolationModeFant, WICBitmapPaletteTypeMedianCut, WICBitmapTransformFlipHorizontal, WICBitmapTransformFlipVertical,
            WICBitmapTransformOptions, WICBitmapTransformRotate90, WICBitmapTransformRotate180, WICBitmapTransformRotate270, WICDecodeMetadataCacheOnDemand,
        },
        System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, StructuredStorage::PROPVARIANT},
    },
    core::{HSTRING, Interface, PCWSTR, w},
};

/// Côté le plus long d'une image d'aperçu, en pixels.
const IMAGE_MAX: u32 = 1400;
/// Ce qui est lu d'un fichier texte.
const TEXT_BYTES: usize = 48 * 1024;
const TEXT_LINES: usize = 160;
const IMAGES: [&str; 12] = ["jpg", "jpeg", "jfif", "png", "gif", "bmp", "ico", "tif", "tiff", "webp", "heic", "dds"];

pub enum Content {
    Loading,
    /// Pixels prêts pour Direct2D (BGRA prémultiplié), largeur, hauteur, numéro d'image du canevas.
    Image(Arc<Vec<u8>>, u32, u32, u64),
    Text(String),
    /// Un dossier et son nombre d'éléments (None : illisible).
    Folder(Option<usize>),
    /// Un fichier qui n'est qu'en ligne (OneDrive…) : le lire le ferait télécharger.
    Online,
    /// Rien à montrer de plus que l'icône et les renseignements.
    Info,
}

pub struct Preview {
    gfx: Rc<Gfx>,
    pub path: Option<PathBuf>,
    /// Date et taille de l'élément quand son contenu a été lu : s'il change, l'aperçu suit.
    stamp: (u64, u64),
    pub content: Content,
    /// Largeur et hauteur de l'image elle-même (l'aperçu peut être réduit).
    pub dims: Option<(u32, u32)>,
    generation: u64,
    /// Image du canevas à oublier au prochain dessin (l'aperçu précédent).
    forget: Option<u64>,
    /// What the readers have to do (None: they are not started yet).
    desk: Option<Arc<Desk>>,
}

/// The threads that read. Two, so that a video whose thumbnail takes seconds does not hold back the text file after it.
const READERS: usize = 2;

/// Where the interface leaves what is to be read. The place is for one element: when the keyboard runs down a folder of
/// large photos, those that were passed over before a reader was free are never opened.
#[derive(Default)]
struct Desk {
    next: Mutex<Option<(u64, PathBuf)>>,
    ready: Condvar,
    /// Number of the last request: the answer to an older one is of no use.
    last: AtomicU64,
}

impl Desk {
    fn ask(&self, generation: u64, path: PathBuf) {
        self.last.store(generation, Ordering::Relaxed);
        *self.next.lock().unwrap_or_else(|e| e.into_inner()) = Some((generation, path));
        self.ready.notify_one();
    }

    /// The focus is on nothing to read: what was waiting is dropped.
    fn clear(&self, generation: u64) {
        self.last.store(generation, Ordering::Relaxed);
        *self.next.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    fn take(&self) -> (u64, PathBuf) {
        let mut next = self.next.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            match next.take() {
                Some(job) => return job,
                None => next = self.ready.wait(next).unwrap_or_else(|e| e.into_inner()),
            }
        }
    }

    fn current(&self, generation: u64) -> bool {
        self.last.load(Ordering::Relaxed) == generation
    }
}

impl Preview {
    pub fn new(gfx: Rc<Gfx>) -> Preview {
        Preview { gfx, path: None, stamp: (0, 0), content: Content::Info, dims: None, generation: 0, forget: None, desk: None }
    }
}

fn ext_of(p: &Path) -> String {
    p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

/// Pixels, largeur et hauteur de l'aperçu ; largeur et hauteur de l'image.
type Decoded = (Vec<u8>, u32, u32, (u32, u32));

/// Comment tourner une photo pour la voir droite, d'après ce que l'appareil y a noté (JPEG, TIFF ; le décodeur HEIC de
/// Windows la tourne déjà). Vrai : sa largeur et sa hauteur s'échangent.
fn upright(frame: &IWICBitmapFrameDecode) -> Option<(WICBitmapTransformOptions, bool)> {
    const NAMES: [PCWSTR; 2] = [w!("/app1/ifd/{ushort=274}"), w!("/ifd/{ushort=274}")];
    unsafe {
        let reader = frame.GetMetadataQueryReader().ok()?;
        let format = reader.GetContainerFormat().ok()?;
        let name = if format == GUID_ContainerFormatJpeg || format == GUID_MetadataFormatApp1 {
            NAMES[0]
        } else if format == GUID_ContainerFormatTiff || format == GUID_MetadataFormatIfd {
            NAMES[1]
        } else {
            return None;
        };
        let mut v = PROPVARIANT::default();
        reader.GetMetadataByName(name, &mut v).ok()?;
        let both = |a: WICBitmapTransformOptions, b: WICBitmapTransformOptions| WICBitmapTransformOptions(a.0 | b.0);
        Some(match u16::try_from(&v).ok()? {
            2 => (WICBitmapTransformFlipHorizontal, false),
            3 => (WICBitmapTransformRotate180, false),
            4 => (WICBitmapTransformFlipVertical, false),
            5 => (both(WICBitmapTransformRotate90, WICBitmapTransformFlipHorizontal), true),
            6 => (WICBitmapTransformRotate90, true),
            7 => (both(WICBitmapTransformRotate270, WICBitmapTransformFlipHorizontal), true),
            8 => (WICBitmapTransformRotate270, true),
            _ => return None,
        })
    }
}

/// Décode une image, réduite pour l'aperçu : ses pixels, leur taille, celle de l'image. Sur ce fil-ci (COM en appartement, comme les miniatures ; sa propre fabrique WIC).
fn decode(path: &Path) -> Option<Decoded> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let decoder = wic.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 {
            return None;
        }
        let k = (IMAGE_MAX as f32 / w.max(h) as f32).min(1.0);
        let (tw, th) = (((w as f32 * k).round() as u32).max(1), ((h as f32 * k).round() as u32).max(1));
        let scaler = wic.CreateBitmapScaler().ok()?;
        scaler.Initialize(&frame, tw, th, WICBitmapInterpolationModeFant).ok()?;
        let mut src: IWICBitmapSource = scaler.into();
        // une photo aux couleurs d'un autre espace (téléphone, appareil photo) se voit dans celles qu'elle veut dire
        src = plume_ui::colour::to_srgb(&wic, &frame, &src).unwrap_or(src);
        let (mut tw, mut th) = (tw, th);
        if let Some((turn, swaps)) = upright(&frame) {
            let r = wic.CreateBitmapFlipRotator().ok()?;
            r.Initialize(&src, turn).ok()?;
            src = r.into();
            if swaps {
                (w, h, tw, th) = (h, w, th, tw);
            }
        }
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&src, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
        let mut buf = vec![0u8; (tw * th * 4) as usize];
        conv.CopyPixels(std::ptr::null(), tw * 4, &mut buf).ok()?;
        Some((buf, tw, th, (w, h)))
    }
}

/// Le début d'un fichier, s'il ressemble à du texte (UTF-8, ou UTF-16 avec sa marque).
pub fn read_text(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut buf = vec![0u8; TEXT_BYTES];
    let n = f.read(&mut buf).ok()?;
    buf.truncate(n);
    let text = if buf.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = buf[2..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        String::from_utf16_lossy(&units)
    } else {
        // un octet nul au début : un fichier binaire
        if buf.iter().take(8192).any(|&b| b == 0) {
            return None;
        }
        let s = String::from_utf8_lossy(buf.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&buf)).into_owned();
        // trop de caractères de remplacement : ce n'est pas du texte
        if s.chars().take(4000).filter(|&c| c == '\u{FFFD}').count() > 40 {
            return None;
        }
        s
    };
    let mut out = String::new();
    for line in text.lines().take(TEXT_LINES) {
        let line: String = line.chars().take(220).collect();
        out.push_str(&line.replace('\t', "    "));
        out.push('\n');
    }
    Some(out)
}

fn load(path: &Path) -> (Content, Option<(u32, u32)>) {
    #[cfg(feature = "test-hook")]
    crate::test_hook::slow_preview(path);
    if path.is_dir() {
        return (Content::Folder(std::fs::read_dir(path).ok().map(|r| r.take(100_000).count())), None);
    }
    // (ses attributs se lisent sans le télécharger)
    use fex_core::listing::{ATTR_OFFLINE, ATTR_RECALL_ON_DATA_ACCESS};
    use std::os::windows::fs::MetadataExt;
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_attributes() & (ATTR_OFFLINE | ATTR_RECALL_ON_DATA_ACCESS) != 0) {
        return (Content::Online, None);
    }
    if IMAGES.contains(&ext_of(path).as_str())
        && let Some((px, w, h, dims)) = decode(path)
    {
        return (Content::Image(Arc::new(px), w, h, 0), Some(dims));
    }
    // (le code d'un PDF ne dit rien à personne)
    let text = if ext_of(path) == "pdf" { None } else { read_text(path).filter(|t| !t.trim().is_empty()) };
    if let Some(t) = text {
        return (Content::Text(t), None);
    }
    // une vidéo, un PDF… : l'image que Windows en a, s'il en a une
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    match super::thumbs::thumbnail(path, 1024) {
        Some(super::thumbs::Pix(px, w, h)) => (Content::Image(Arc::new(px), w, h, 0), None),
        None => (Content::Info, None),
    }
}

impl App {
    /// La fabrique WIC du fil de l'interface (images faites de pixels en mémoire).
    pub(super) fn preview_wic(&self) -> IWICImagingFactory {
        self.preview.gfx.wic.clone()
    }

    /// Le chemin de l'élément qui a le focus (dans un dossier du PC ou une recherche).
    fn preview_target(&self) -> Option<(PathBuf, (u64, u64))> {
        let tab = self.tab();
        if matches!(tab.loc, Location::Remote { .. } | Location::ThisPc) {
            return None;
        }
        let row = tab.focus.filter(|&r| r < tab.rows())?;
        let it = tab.item(row);
        Some((tab.path_of(row)?, (it.mtime, it.size)))
    }

    /// Suit l'élément qui a le focus ; lance la lecture quand on passe à un autre, ou quand son fichier change (ce qui
    /// était montré reste jusqu'à la nouvelle lecture).
    fn preview_follow(&mut self) {
        let (want, stamp) = self.preview_target().unzip();
        let (same, stamp) = (want == self.preview.path, stamp.unwrap_or_default());
        // (une taille de dossier qui arrive ne change pas ce que montre l'aperçu)
        if same && (stamp == self.preview.stamp || matches!(self.preview.content, Content::Folder(_)) && stamp.0 == self.preview.stamp.0) {
            return;
        }
        self.preview.generation += 1;
        self.preview.stamp = stamp;
        if !same {
            self.preview_forget();
            self.preview.path = want.clone();
            self.preview.content = Content::Loading;
        }
        let generation = self.preview.generation;
        let Some(path) = want else {
            self.preview.content = Content::Info;
            if let Some(desk) = &self.preview.desk {
                desk.clear(generation);
            }
            return;
        };
        if self.preview.desk.is_none() {
            self.preview.desk = Some(self.start_readers());
        }
        if let Some(desk) = &self.preview.desk {
            desk.ask(generation, path);
        }
    }

    fn start_readers(&self) -> Arc<Desk> {
        let desk = Arc::new(Desk::default());
        for _ in 0..READERS {
            let (desk, sender) = (desk.clone(), self.win.sender());
            std::thread::spawn(move || {
                loop {
                    let (generation, path) = desk.take();
                    let (content, dims) = load(&path);
                    if !desk.current(generation) {
                        continue;
                    }
                    let open = sender.send(move |h, cx| {
                        if let Some(app) = h.as_any().downcast_mut::<App>() {
                            app.on_preview(generation, content, dims);
                            cx.repaint();
                        }
                    });
                    if !open {
                        break;
                    }
                }
            });
        }
        desk
    }

    fn on_preview(&mut self, generation: u64, content: Content, dims: Option<(u32, u32)>) {
        if self.preview.generation != generation {
            return;
        }
        self.preview_forget();
        self.preview.dims = dims;
        self.preview.content = match content {
            Content::Image(px, w, h, _) => Content::Image(px, w, h, 0x7072_6576_0000_0000 | generation),
            other => other,
        };
    }

    /// L'image montrée ne servira plus au canevas.
    fn preview_forget(&mut self) {
        if let Content::Image(_, _, _, key) = self.preview.content {
            self.preview.forget = Some(key);
        }
    }

    /// Ouvre le coup d'œil sur la ligne qui a le clavier (la première montrée si aucune ne l'a).
    pub(super) fn open_quick(&mut self) {
        let first = self.first_row;
        let tab = self.tab_mut();
        if tab.stale || tab.rows() == 0 || matches!(tab.loc, Location::ThisPc | Location::Remote { .. }) {
            return;
        }
        if tab.focus.is_none_or(|f| f >= tab.rows()) {
            let r = tab.selected_rows().first().copied().unwrap_or(first.min(tab.rows() - 1));
            tab.select_only(r);
        }
        self.quick = true;
    }

    /// Le contenu de l'élément dans `body`, posé en haut ; rend la hauteur prise.
    fn paint_content(&mut self, c: &mut Canvas, t: &Theme, body: Rect, icon: (i32, bool)) -> f32 {
        match &self.preview.content {
            Content::Image(px, w, h, key) => {
                // jamais plus grand que l'image elle-même (un pixel de l'image = un pixel de l'écran au plus)
                let k = (body.w / *w as f32).min(body.h / *h as f32).min(1.0 / c.scale().max(0.01));
                let (dw, dh) = (*w as f32 * k, *h as f32 * k);
                let r = rect(c.snap(body.x + (body.w - dw) / 2.0), body.y, dw, dh);
                let (px, w, h) = (px.clone(), *w, *h);
                let wic = self.preview.gfx.wic.clone();
                c.image(*key, r, 1.0, move || unsafe {
                    wic.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppPBGRA, w * 4, &px).ok().and_then(|b| b.cast::<IWICBitmapSource>().ok())
                });
                c.stroke_round(r, 0.0, t.sep, 1.0);
                dh
            }
            Content::Text(text) => {
                let h = (c.text_height(text, body.w - 28.0, Font::Small) + 24.0).min(body.h);
                let card = rect(body.x, body.y, body.w, h);
                c.fill_round(card, 12.0, t.fill);
                c.clip(card.inset(1.0));
                c.text_block(text, card.inset_xy(14.0, 12.0), Font::Small, t.t2);
                c.unclip();
                h
            }
            Content::Loading => {
                let h = 120.0f32.min(body.h);
                c.text(self.s.preview_loading, rect(body.x, body.y, body.w, h), Font::Body, t.t3, Align::Center);
                h
            }
            Content::Folder(_) | Content::Online | Content::Info => {
                let big = 96.0f32.min(body.w).min(body.h);
                self.icons.draw(c, icon.0, rect(body.x + (body.w - big) / 2.0, body.y + 8.0, big, big), 1.0, icon.1);
                let mut h = big + 16.0;
                if matches!(self.preview.content, Content::Online) {
                    let text = c.text_height(self.s.preview_online, body.w, Font::Small);
                    c.text_block(self.s.preview_online, rect(body.x, body.y + h, body.w, text), Font::Small, t.t2);
                    h += text;
                }
                h
            }
        }
    }

    /// Ce qu'on sait de l'élément qui a le clavier : son nom, son type et sa taille, puis les renseignements ligne à ligne.
    fn preview_facts(&self) -> Option<Facts> {
        let path = self.preview.path.as_ref()?;
        let s = self.s;
        let tab = self.tab();
        let it = tab.item(tab.focus.filter(|&r| r < tab.rows())?);
        let dir = it.is_dir();
        let (ext_icon, type_name) = self.icons.by_ext(it.ext(), dir);
        let mut sub = type_name.to_string();
        if let Content::Folder(Some(n)) = &self.preview.content {
            sub = format!("{sub}  ·  {}", s.count(*n as u64, s.item));
        }
        if !dir || it.sized {
            sub = format!("{sub}  ·  {}", s.size(it.size));
        }
        let mut rows: Vec<(&'static str, String)> = vec![];
        if let Some((w, h)) = self.preview.dims {
            rows.push((s.dimensions, format!("{} × {}", s.num(w as u64), s.num(h as u64))));
        }
        rows.push((s.col_date, self.dates.get(it.mtime).to_string()));
        rows.push((s.col_created, self.dates.get(it.ctime).to_string()));
        if it.folder.is_some()
            && let Some(p) = path.parent()
        {
            rows.push((s.col_folder, p.display().to_string()));
        }
        rows.retain(|r| !r.1.is_empty());
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string());
        Some(Facts { name, sub, rows, icon: (if it.icon.get() >= 0 { it.icon.get() } else { ext_icon }, it.is_shortcut()) })
    }

    fn preview_ready(&mut self, c: &mut Canvas) {
        self.preview_follow();
        if let Some(key) = self.preview.forget.take() {
            c.forget_image(key);
        }
    }

    pub(super) fn paint_preview(&mut self, c: &mut Canvas, t: &Theme, pane: Rect) {
        self.preview_ready(c);
        c.fill(pane, t.bg2);
        c.vline(pane.x, pane.y, pane.h, t.sep);
        let s = self.s;
        let inner = pane.inset_xy(20.0, 20.0);
        let (x, w) = (inner.x, inner.w);
        c.clip(pane);
        let many = self.tab().sel_count;
        let facts = if many > 1 { None } else { self.preview_facts() };
        let Some(f) = facts else {
            // rien de choisi : le dossier lui-même ; plusieurs éléments : combien, et leur taille
            let tab = self.tab();
            let folder = self.icons.by_ext("", true).0;
            let (title, sub) = if many > 1 {
                let size = if tab.sel_dirs { String::new() } else { s.size(tab.sel_size) };
                (s.count(many as u64, s.selected), size)
            } else {
                (self.title_of(&tab.loc), s.count(tab.rows() as u64, if matches!(tab.loc, Location::Search { .. }) { s.results } else { s.item }))
            };
            let hint = if many > 1 { "" } else { s.preview_none };
            self.icons.draw(c, folder, rect(x + (w - 96.0) / 2.0, inner.y + 8.0, 96.0, 96.0), 1.0, false);
            let y = inner.y + 124.0;
            let h = c.text_height(&title, w, Font::Title).min(44.0);
            c.clip(rect(x, y, w, h));
            c.text_block(&title, rect(x, y, w, h), Font::Title, t.t1);
            c.unclip();
            c.text(&sub, rect(x, y + h + 4.0, w, 18.0), Font::Small, t.t2, Align::Left);
            c.text_block(hint, rect(x, y + h + 34.0, w, 0.0), Font::Small, t.t3);
            c.unclip();
            return;
        };
        // le contenu en haut ; juste dessous le nom, ce qu'on peut faire, et les renseignements
        let nh = c.text_height(&f.name, w, Font::Title).min(60.0);
        let info_h = 16.0 + nh + 4.0 + 18.0 + 14.0 + parts::BTN_H + 16.0 + f.rows.len() as f32 * 26.0;
        let body = rect(x, inner.y, w, (inner.h - info_h).max(60.0));
        let used = self.paint_content(c, t, body, f.icon);
        let mut y = inner.y + used + 16.0;
        c.clip(rect(x, y, w, nh));
        c.text_block(&f.name, rect(x, y, w, nh), Font::Title, t.t1);
        c.unclip();
        y += nh + 4.0;
        c.text(&f.sub, rect(x, y, w, 18.0), Font::Small, t.t2, Align::Left);
        y += 18.0 + 14.0;
        let open = Btn::new(s.open);
        let ow = c.btn_w(&open).max(96.0).min(w - 2.0 * parts::BTN_H - 16.0);
        let st = self.st(Id::PaneOpen);
        self.button(c, rect(x, y, ow, parts::BTN_H), &open, st, Id::PaneOpen);
        for (k, (id, ic, name)) in [(Id::PaneQuick, &I_EYE, s.quick_look), (Id::PaneCopy, &icons::COPY, s.copy_path)].into_iter().enumerate() {
            let st = self.st(id);
            let r = rect(x + ow + 8.0 + k as f32 * (parts::BTN_H + 4.0), y, parts::BTN_H, parts::BTN_H);
            self.button(c, r, &Btn::round(ic, name), st, id);
        }
        y += parts::BTN_H + 16.0;
        let kw = f.rows.iter().map(|r| c.text_width(r.0, Font::Small)).fold(0.0, f32::max).min(w * 0.5) + 12.0;
        for (label, value) in &f.rows {
            c.hline(x, y, w, t.sep);
            c.text(label, rect(x, y, kw, 26.0), Font::Small, t.t3, Align::Left);
            let vr = rect(x + kw, y, w - kw, 26.0);
            c.text(value, vr, Font::Small, t.t1, Align::Right);
            if c.text_width(value, Font::Small) > vr.w {
                c.tip(vr, value, &("fact", *label));
            }
            y += 26.0;
        }
        c.unclip();
    }

    /// Le coup d'œil : le contenu en grand, au milieu de la fenêtre.
    pub(super) fn paint_quick(&mut self, c: &mut Canvas, t: &Theme, w: f32, h: f32) {
        self.preview_ready(c);
        let Some(f) = self.preview_facts() else {
            self.quick = false;
            return;
        };
        let s = self.s;
        // la carte prend la taille du contenu, dans la place de la fenêtre
        let head = 60.0;
        let (mw, mh) = ((w - 64.0).max(200.0), (h - 80.0 - head - 20.0).max(80.0));
        let (bw, bh) = match &self.preview.content {
            Content::Image(_, iw, ih, _) => {
                let (iw, ih) = (*iw as f32 / c.scale(), *ih as f32 / c.scale());
                let k = ((mw - 40.0) / iw).min(mh / ih).min(1.0);
                ((iw * k).max(420.0f32.min(mw - 40.0)), ih * k)
            }
            Content::Text(text) => {
                let bw = 760.0f32.min(mw - 40.0);
                (bw, (c.text_height(text, bw - 28.0, Font::Small) + 24.0).clamp(120.0f32.min(mh), mh))
            }
            _ => (420.0f32.min(mw - 40.0), 128.0f32.min(mh)),
        };
        let veil = c.veil(w, h, &"quick");
        self.hits.add(rect(0.0, 0.0, w, h), Id::QuickDim);
        let (cw, ch) = (bw + 40.0, bh + head + 20.0);
        let card = c.sheet_at(rect(((w - cw) / 2.0).round(), ((h - ch) / 2.0).round(), cw, ch), veil);
        self.hits.add(card, Id::QuickCard);
        // l'en-tête : l'icône, le nom, ce que c'est ; ouvrir, précédent, suivant, fermer
        let open = Btn::new(s.open).primary();
        let ow = c.btn_w(&open);
        let mut bx = card.right() - 14.0;
        let by = card.y + 14.0;
        for (id, ic, name) in
            [(Id::QuickClose, &icons::CLOSE, word(Word::Close)), (Id::QuickNext, &icons::FORWARD, s.next_item), (Id::QuickPrev, &icons::BACK, s.prev_item)]
        {
            bx -= parts::BTN_H;
            let st = self.st(id);
            self.button(c, rect(bx, by, parts::BTN_H, parts::BTN_H), &Btn::round(ic, name), st, id);
            bx -= 4.0;
        }
        bx -= ow + 4.0;
        let st = self.st(Id::QuickOpen);
        self.button(c, rect(bx, by, ow, parts::BTN_H), &open, st, Id::QuickOpen);
        self.icons.draw(c, f.icon.0, rect(card.x + 20.0, card.y + 18.0, 24.0, 24.0), 1.0, f.icon.1);
        let tw = (bx - card.x - 54.0 - 12.0).max(0.0);
        c.text(&f.name, rect(card.x + 54.0, card.y + 10.0, tw, 22.0), Font::Title, t.t1, Align::Left);
        let mut sub = f.sub;
        if let Some((iw, ih)) = self.preview.dims {
            sub = format!("{sub}  ·  {iw} × {ih}");
        }
        c.text(&sub, rect(card.x + 54.0, card.y + 32.0, tw, 18.0), Font::Small, t.t2, Align::Left);
        let body = rect(card.x + 20.0, card.y + head, bw, bh);
        self.paint_content(c, t, body, f.icon);
    }
}

/// Ce que montrent le volet et le coup d'œil à côté du contenu.
struct Facts {
    name: String,
    sub: String,
    rows: Vec<(&'static str, String)>,
    icon: (i32, bool),
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::process::CommandExt;

    /// The keyboard runs down a folder while the readers are busy: what was passed over is never read.
    #[test]
    fn only_the_last_request_waits() {
        let desk = Desk::default();
        (1..=50).for_each(|n| desk.ask(n, PathBuf::from(format!("{n}.jpg"))));
        assert_eq!(desk.take(), (50, PathBuf::from("50.jpg")));
        assert!(desk.next.lock().unwrap().is_none() && desk.current(50));
        // the focus moved again during the read: its answer is of no use
        desk.ask(51, PathBuf::from("51.jpg"));
        assert!(!desk.current(50));
        // and nothing is left to read once the focus is on nothing
        desk.clear(52);
        assert!(desk.next.lock().unwrap().is_none() && !desk.current(51));
    }

    /// A 2 x 1 BMP (red, blue) turned into a JPEG of 32 x 16 with the direction a phone writes for a photo held upright.
    fn phone_photo(dir: &Path, orientation: u8) -> PathBuf {
        use windows::Win32::{
            Foundation::GENERIC_WRITE,
            Graphics::Imaging::{GUID_WICPixelFormat24bppBGR, WICBitmapEncoderNoCache},
        };
        let file = dir.join(format!("photo{orientation}.jpg"));
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
            let out = wic.CreateStream().unwrap();
            out.InitializeFromFilename(&HSTRING::from(file.as_path()), GENERIC_WRITE.0).unwrap();
            let enc = wic.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null()).unwrap();
            enc.Initialize(&out, WICBitmapEncoderNoCache).unwrap();
            let (mut frame, mut bag) = (None, None);
            enc.CreateNewFrame(&mut frame, &mut bag).unwrap();
            let frame = frame.unwrap();
            frame.Initialize(None).unwrap();
            frame.SetSize(32, 16).unwrap();
            let mut format = GUID_WICPixelFormat24bppBGR;
            frame.SetPixelFormat(&mut format).unwrap();
            let line: Vec<u8> = (0..32).flat_map(|x| if x < 16 { [0, 0, 255] } else { [255, 0, 0] }).collect();
            frame.WritePixels(16, 96, &line.repeat(16)).unwrap();
            frame.Commit().unwrap();
            enc.Commit().unwrap();
        }
        // the EXIF block right after the start of the file: one entry, 274 = the direction
        let raw = std::fs::read(&file).unwrap();
        let mut exif = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".to_vec();
        exif.extend([orientation, 0, 0, 0, 0, 0, 0]);
        let mut whole = raw[..2].to_vec();
        whole.extend([0xFF, 0xE1]);
        whole.extend((exif.len() as u16 + 2).to_be_bytes());
        whole.extend(exif);
        whole.extend(&raw[2..]);
        std::fs::write(&file, whole).unwrap();
        file
    }

    #[test]
    fn a_phone_photo_stands_upright() {
        let dir = std::env::temp_dir().join(format!("fex-upright-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let red = |px: &[u8]| px[2] > 180 && px[0] < 80;
        // held as it is: 32 wide, red on the left
        let (px, w, h, dims) = decode(&phone_photo(&dir, 1)).unwrap();
        assert_eq!((w, h, dims), (32, 16, (32, 16)));
        assert!(red(&px) && !red(&px[31 * 4..]));
        // turned a quarter clockwise: 16 wide, red at the top; the other way: red at the bottom
        for (o, top) in [(6, true), (8, false)] {
            let (px, w, h, dims) = decode(&phone_photo(&dir, o)).unwrap();
            assert_eq!((w, h, dims), (16, 32, (16, 32)), "{o}");
            assert_eq!((red(&px), red(&px[31 * 16 * 4..])), (top, !top), "{o}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_that_is_only_online_is_not_read() {
        let dir = std::env::temp_dir().join(format!("fex-online-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.txt");
        std::fs::write(&file, "hello").unwrap();
        assert!(matches!(load(&file).0, Content::Text(_)));
        // the attribute that cloud folders set (`attrib +o` asks for no right)
        let done = std::process::Command::new("attrib").arg("+o").arg(&file).creation_flags(0x0800_0000).status().unwrap();
        assert!(done.success());
        assert!(matches!(load(&file).0, Content::Online));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
