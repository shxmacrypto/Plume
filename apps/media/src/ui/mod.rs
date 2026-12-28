//! Plume Media's window: the library (timeline, videos, folders, favorites, settings), the photo viewer and the
//! video player. All state lives in [`App`]; painting is in `library_view`, `viewer` and `settings_view`.

pub mod draw;
mod justify;
mod library_view;
pub mod pins;
mod pool;
pub mod scrub;
mod search;
mod select;
mod settings_view;
mod viewer;

use crate::{
    i18n::{fill, tr},
    image::{self, Decoded, Px},
    library::{self, Item, Progress, Store},
    settings::{self, Settings},
    srt::{self, Cue},
    video::{self, AudioTrack, Ev, Player},
};
use draw::Bitmaps;
use plume_ui::{Area, Button, Canvas, Color, Cursor, Cx, Event, Gfx, Handler, Mods, PaintCx, Pt, Rect, Theme, Window};
pub use pool::Pool;
use std::{
    any::Any,
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, Mutex, atomic::Ordering, mpsc},
    time::{Duration, Instant},
};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;

pub const TICK: usize = 1;
pub const TOP_H: f32 = plume_ui::parts::TITLE_H;
pub const SIDEBAR_W: f32 = 216.0;
pub const INFO_W: f32 = 320.0;
pub const CONTROLS_H: f32 = 104.0;
/// The strip of thumbnails under a photo.
pub const STRIP_H: f32 = 76.0;
/// How far one notch of the wheel moves the pins.
const PIN_SCROLL: f32 = pins::PIN_STEP;

#[derive(Clone, Debug, PartialEq)]
pub enum Page {
    Timeline,
    Videos,
    Folders,
    Folder(PathBuf),
    Favorites,
    Settings,
    /// A folder pinned to the sidebar.
    Pin(PathBuf),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    Min,
    Max,
    Close,
    Nav(Page),
    AddFolder,
    Rescan,
    /// A tile of the grid: its place in the page's list.
    Tile(usize),
    /// The tick of a tile, and its star.
    Pick(usize),
    TileFav(usize),
    /// What can be done with what is selected.
    SelAll,
    SelFav,
    SelCopy,
    SelDelete,
    SelClear,
    FolderCard(usize),
    Scrollbar,
    EmptyAdd,
    /// The search field of a timeline, and its cross.
    Search,
    SearchClear,
    /// A pin of the sidebar (its place among the pins).
    Pin(usize),
    PinAdd,
    /// "Pin to sidebar" on a folder's page.
    PinHere,
    /// The date rail of a timeline.
    Rail,
    Show(&'static str),
    Sort(&'static str),
    Subfolders,
    // the viewer and the player
    Back,
    Prev,
    Next,
    ZoomIn,
    ZoomOut,
    ZoomFit,
    RotL,
    RotR,
    Fav,
    Info,
    /// "Show in File Explorer" beside the folder in the info panel.
    InfoFolder,
    Slideshow,
    /// A thumbnail of the strip, and the button that shows the strip.
    Strip(usize),
    StripToggle,
    /// To the Recycle Bin.
    Trash,
    Fullscreen,
    Stage,
    Panel,
    PlayPause,
    Seek,
    Mute,
    Volume,
    Speed,
    Subs,
    Audio,
    Controls,
    Menu(usize),
    /// A button of the rotation question, and the dimmed window behind it.
    Ask(usize),
    AskScrim,
    /// The answer to "Move to the Recycle Bin?".
    Delete(bool),
    // settings
    Theme(&'static str),
    Lang(&'static str),
    /// The language button: opens the list of languages.
    LangMenu,
    Zoom(&'static str),
    SlideSpeed(u32),
    Tiles(u8),
    RemoveFolder(usize),
    OpenWith,
    ClearCache,
}

#[derive(Clone, Debug)]
pub enum Drag {
    Pan {
        from: Pt,
        ox: f32,
        oy: f32,
        moved: bool,
    },
    Seek,
    Volume,
    Scroll {
        from_y: f32,
        scroll: f32,
    },
    Rail,
    /// A pin dragged to another place.
    Pin {
        i: usize,
        from: Pt,
        moved: bool,
    },
    /// A folder card dragged to the sidebar (to pin it).
    Card {
        path: PathBuf,
        from: Pt,
        moved: bool,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum MenuAct {
    Speed(f64),
    Audio(u32),
    Subs(Option<usize>),
    /// The subtitles sooner or later, in seconds.
    SubShift(f64),
    /// (a picture is known by its path: the list can change while the menu is open)
    Open(PathBuf),
    Favorite(PathBuf),
    Explorer(PathBuf),
    /// Selects a tile, copies its file, or sends it to the Recycle Bin.
    Pick(PathBuf),
    Copy(PathBuf),
    Delete(PathBuf),
    PinPath(PathBuf),
    Unpin(PathBuf),
    Rename(PathBuf),
    MovePin(PathBuf, i32),
    ExplorerPath(PathBuf),
    OpenFolder(PathBuf),
    Cut(PathBuf),
    /// A language of the settings' list ("system" or a code of `plume_ui::lang::ALL`).
    Lang(&'static str),
}

/// The title and the text of the rotation question.
pub fn rotate_question(a: &RotateAsk) -> (String, String) {
    let mut lost = Vec::new();
    if a.losses.depth {
        lost.push(tr("its colour depth"));
    }
    if a.losses.profile {
        lost.push(tr("its colour profile"));
    }
    if a.losses.metadata {
        lost.push(tr("its metadata (date taken, camera, text)"));
    }
    let name = a.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let text = fill(
        tr(
            "Rotating rewrites {name}, and this format can't keep: {lost}. Rotate it in Plume Media only (the file stays as it is), or rewrite the file anyway?",
        ),
        &[&name, &lost.join(", ")],
    );
    (tr("Rotate the file itself?").to_string(), text)
}

/// The question asked when turning a picture would rewrite its file and lose something.
#[derive(Clone, Debug)]
pub struct RotateAsk {
    pub path: PathBuf,
    /// Quarter turns clockwise, not written yet.
    pub turns: u32,
    pub key: Option<u64>,
    pub losses: image::Losses,
}

#[derive(Clone, Debug)]
pub struct Menu {
    pub items: Vec<(String, bool, MenuAct)>,
    /// The button it opened from: the menu shows above it (player) or below (elsewhere).
    pub anchor: Rect,
    pub up: bool,
}

/// A row of the grid: a month's title, or tiles.
#[derive(Clone, Debug)]
pub enum Row {
    Head { y: f32, title: String, n: usize, ym: (i64, u32) },
    Tiles { y: f32, first: usize, count: usize, h: f32 },
}

impl Row {
    pub fn y(&self) -> f32 {
        match self {
            Row::Head { y, .. } | Row::Tiles { y, .. } => *y,
        }
    }
    pub fn bottom(&self) -> f32 {
        match self {
            Row::Head { y, .. } => y + HEAD_H,
            Row::Tiles { y, h, .. } => y + h,
        }
    }
}

/// A month's title.
const HEAD_H: f32 = 48.0;

/// The photo on screen.
pub struct Photo {
    pub dec: Option<Arc<Decoded>>,
    pub error: Option<String>,
    pub full_requested: bool,
    pub frame: usize,
    pub next_frame: Instant,
    pub bmps: Vec<Option<ID2D1Bitmap>>,
    pub bmp_rt: usize,
    /// Physical pixels per picture pixel (1.0: 100 %).
    pub zoom: f32,
    pub fit: bool,
    /// Offset of the picture's center from the stage's center, in DIP.
    pub ox: f32,
    pub oy: f32,
    /// Quarter turns shown on top of the decoded picture.
    pub turns: u32,
    /// Quarter turns written into the file and not yet in `dec`.
    pub written: u32,
    /// Its file was changed by another program since `dec` was read: the next picture decoded replaces it.
    pub changed: bool,
    pub opened: Instant,
}

impl Photo {
    fn new(turns: u32) -> Photo {
        Photo {
            dec: None,
            error: None,
            full_requested: false,
            frame: 0,
            next_frame: Instant::now(),
            bmps: vec![],
            bmp_rt: 0,
            zoom: 1.0,
            fit: true,
            ox: 0.0,
            oy: 0.0,
            turns,
            written: 0,
            changed: false,
            opened: Instant::now(),
        }
    }
    /// An animated picture starts at its first frame, shown for as long as it says.
    fn start_frames(&mut self) {
        self.frame = 0;
        self.next_frame = Instant::now() + self.dec.as_ref().and_then(|d| d.delays.first().copied()).unwrap_or_default();
    }
    /// Size of the whole picture as shown, turns included, in its own pixels.
    pub fn dims(&self) -> Option<(f32, f32)> {
        let d = self.dec.as_ref()?;
        let (w, h) = (d.full_w as f32, d.full_h as f32);
        Some(if self.turns % 2 == 1 { (h, w) } else { (w, h) })
    }
    /// How many of its turns a picture just decoded brings (it was read once `written` of them were in the file); None: what
    /// shows is better. Those counted already, or before the photo was left and seen again, do not count twice.
    fn brings(&self, full: bool, written: u32) -> Option<u32> {
        let written = written.min(self.written);
        self.dec.as_ref().is_none_or(|old| full || !old.full || written > 0 || self.changed).then_some(written)
    }
}

/// A picture decoded ahead, and what its file was then.
pub struct Kept {
    pub path: PathBuf,
    pub dec: Arc<Decoded>,
    pub stamp: Option<image::Stamp>,
}

/// The video on screen.
pub struct Video {
    pub player: Option<Player>,
    pub vgen: u64,
    pub error: Option<String>,
    pub loaded: bool,
    pub rate: f64,
    pub tracks: Vec<AudioTrack>,
    pub track: Option<u32>,
    pub subs: Vec<PathBuf>,
    pub sub: Option<usize>,
    pub cues: Vec<Cue>,
    /// How much later than their file says the subtitles show, in seconds (sooner: below 0); for this film, until it is closed.
    pub sub_delay: f64,
    pub bmp: Option<ID2D1Bitmap>,
    pub bmp_size: (u32, u32),
    pub bmp_rt: usize,
    /// The frame above the seek bar: its time and its picture.
    pub preview: Option<(f64, Px)>,
    pub preview_bmp: Option<(f64, ID2D1Bitmap)>,
    pub preview_asked: Option<f64>,
    /// Where the seek bar is being dragged to.
    pub seeking: Option<f64>,
    pub frames: u64,
}

pub struct Open {
    pub seq: Vec<PathBuf>,
    /// The key of each one's thumbnail (0: not known yet).
    pub keys: Vec<u64>,
    pub pos: usize,
    pub photo: Option<Photo>,
    pub video: Option<Video>,
}

impl Open {
    pub fn path(&self) -> &Path {
        &self.seq[self.pos]
    }
}

pub struct InfoData {
    pub path: PathBuf,
    pub exif: crate::exif_info::Info,
    pub size: u64,
    pub modified: i64,
    pub dims: Option<(u32, u32)>,
    pub duration: f64,
}

/// The gold of Plume Media's icon: the accent.
pub const GOLD: u32 = 0xeab308;

/// Colors of Plume Media: plume-ui's theme with the icon's gold as accent.
#[derive(Clone)]
pub struct Pal {
    /// What the shared controls draw with.
    pub skin: Theme,
    pub dark: bool,
    pub bg: Color,
    /// Hairlines.
    pub line: Color,
    pub t1: Color,
    pub t2: Color,
    pub t3: Color,
    pub fill: Color,
    pub hover: Color,
    pub solid: Color,
    pub solid2: Color,
    pub ring: Color,
    pub accent: Color,
    /// Around pictures and videos: always dark.
    pub stage: Color,
    pub tile: Color,
    /// The title bar's band (viewer).
    pub bar: Color,
}

impl Pal {
    pub fn new(dark: bool) -> Pal {
        // the icon's gold, unless another colour is chosen in Plume Suite (Appearance)
        let accent = plume_ui::look::accent(Some(Color::hex(GOLD))).unwrap_or(Color::hex(GOLD));
        let t = Theme::new(dark, Some(accent));
        Pal {
            dark,
            bg: t.bg,
            line: t.sep,
            t1: t.t1,
            t2: t.t2,
            t3: t.t3,
            fill: t.fill,
            hover: t.hover,
            solid: t.solid,
            solid2: t.solid2,
            ring: t.ring,
            accent,
            stage: Theme::dark().bg2.mix(Color::hex(0x000000), 0.5),
            tile: t.fill,
            bar: t.hdr2,
            skin: t,
        }
    }
}

/// Pictures decoded for the viewer at the same time: the one shown and its two neighbours.
const DECODERS: usize = 3;

/// Thumbnails made at the same time.
fn thumb_workers() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 6)
}

pub fn com_mta() {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Thumb {
    Pending,
    Failed,
}

/// Window state saved while in full screen.
pub struct Saved {
    style: isize,
    placement: windows::Win32::UI::WindowsAndMessaging::WINDOWPLACEMENT,
}

pub struct App {
    pub win: Window,
    #[allow(dead_code)]
    pub gfx: Rc<Gfx>,
    pub pal: Pal,
    pub set: Settings,
    pub store: Store,
    pub lib: Vec<Item>,
    pub page: Page,
    /// Items of the page: indexes into `lib`, or past its end into `extra` (a pinned folder's items).
    pub list: Vec<usize>,
    /// The date each item of `list` is sorted (and grouped by month) by.
    pub list_dates: Vec<i64>,
    /// The items of the pinned folder shown, read from it.
    pub extra: Vec<Item>,
    pub pin_cache: HashMap<String, Vec<Item>>,
    pub pin_scanning: Option<Arc<Progress>>,
    /// The pin being renamed, the field's place, and whether the field is open.
    pub renaming: Option<PathBuf>,
    pub rename_rect: Option<Rect>,
    pub rename_open: bool,
    /// What is searched for in the page shown, and what each item (library, then `extra`) can be found by.
    pub query: String,
    pub words: Vec<String>,
    /// The keyboard is in the search field; the real field is open; its place in this image.
    pub search_on: bool,
    pub search_shown: bool,
    pub search_rect: Option<Rect>,
    /// Where the pins are in the sidebar, and how far they are scrolled.
    pub pins_area: Rect,
    pub pin_scroll: f32,
    pub rows: Vec<Row>,
    /// Where each item of the list is in its row: x, width.
    pub places: Vec<(f32, f32)>,
    /// The files selected in the page, the item a Shift+click extends from, and the one the keyboard is on.
    pub sel: HashSet<PathBuf>,
    pub sel_from: Option<usize>,
    pub cur: Option<usize>,
    /// The tile where Tab stops, at this image.
    pub stop: Option<usize>,
    /// "Move to the Recycle Bin?": these files.
    pub deleting: Option<Vec<PathBuf>>,
    /// The keys held when the mouse was pressed.
    pub mods: Mods,
    pub rows_w: f32,
    pub tile: f32,
    pub cols: usize,
    pub content_h: f32,
    pub scroll: f32,
    pub scroll_to: f32,
    pub view_h: f32,
    pub folders: Vec<(PathBuf, Vec<usize>)>,
    pub scanning: Option<Arc<Progress>>,
    pub scanned_once: bool,
    pub thumbs: HashMap<u64, Thumb>,
    pub thumb_px: HashMap<u64, Px>,
    pub durs: HashMap<u64, f64>,
    pub bitmaps: Bitmaps,
    pub wanted: Arc<Mutex<HashSet<u64>>>,
    pub pool: Pool<()>,
    /// The pictures being decoded for the viewer: (file, at full size).
    pub decodes: Pool<(PathBuf, bool)>,
    /// How many times each file was turned, or found changed: a picture decoded before the last time is not shown.
    pub turned: HashMap<PathBuf, u32>,
    /// Quarter turns asked for and not settled yet: neither written, nor kept by Plume Media, nor given up.
    pub turning: HashMap<PathBuf, u32>,
    /// The screen stays on while a film or a slideshow plays.
    pub awake: Option<plume_ui::awake::Awake>,
    pub hits: plume_ui::Hits<Hit>,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
    pub drag: Option<Drag>,
    pub mouse: Pt,
    pub open: Option<Open>,
    /// Pictures decoded ahead (the neighbours), newest last.
    pub decoded: Vec<Kept>,
    pub decoding: HashSet<(PathBuf, bool)>,
    pub info: Option<InfoData>,
    pub menu: Option<Menu>,
    /// "Rotate the file itself?" (see `ask_choose`).
    pub ask: Option<RotateAsk>,
    pub toast: Option<(String, Instant)>,
    pub full: Option<Saved>,
    pub slideshow: Option<Instant>,
    pub last_move: Instant,
    pub preview_tx: Option<mpsc::Sender<Option<Preview>>>,
    pub video_gen: u64,
    pub size: (f32, f32),
    pub scale: f32,
    /// The stage (and the scale) the photo was last placed on.
    pub staged: (Rect, f32),
    /// The bars and the controls were there in the last image (they go by themselves).
    pub timed: (bool, bool),
    pub log: Vec<String>,
    pub frames: u64,
    pub openwith: bool,
    pub cache_bytes: Option<u64>,
    /// The window is in front (the title is dimmed otherwise).
    pub active: bool,
}

pub fn with_app(h: &mut dyn Handler) -> Option<&mut App> {
    h.as_any().downcast_mut::<App>()
}

/// Runs `f` on the window's thread, with the app.
pub fn post(s: &plume_ui::Sender, f: impl FnOnce(&mut App, &mut Cx) + Send + 'static) {
    s.send(move |h, cx| {
        if let Some(app) = with_app(h) {
            f(app, cx);
        }
    });
}

pub fn theme_dark(set: &Settings) -> bool {
    match set.theme.as_str() {
        "dark" => true,
        "light" => false,
        _ => crate::system_dark(),
    }
}

impl App {
    pub fn new(win: Window, gfx: Rc<Gfx>, set: Settings) -> App {
        let pal = Pal::new(theme_dark(&set));
        let lib = library::load_index();
        let mut app = App {
            win,
            gfx,
            pal,
            set,
            store: Store::load(),
            lib,
            page: Page::Timeline,
            list: vec![],
            list_dates: vec![],
            extra: vec![],
            pin_cache: HashMap::new(),
            pin_scanning: None,
            renaming: None,
            rename_rect: None,
            rename_open: false,
            query: String::new(),
            words: vec![],
            search_on: false,
            search_shown: false,
            search_rect: None,
            pins_area: Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 },
            pin_scroll: 0.0,
            rows: vec![],
            places: vec![],
            sel: HashSet::new(),
            sel_from: None,
            cur: None,
            stop: None,
            deleting: None,
            mods: Mods::default(),
            rows_w: 0.0,
            tile: 160.0,
            cols: 1,
            content_h: 0.0,
            scroll: 0.0,
            scroll_to: 0.0,
            view_h: 600.0,
            folders: vec![],
            scanning: None,
            scanned_once: false,
            thumbs: HashMap::new(),
            thumb_px: HashMap::new(),
            durs: HashMap::new(),
            bitmaps: Bitmaps::default(),
            wanted: Arc::new(Mutex::new(HashSet::new())),
            pool: Pool::new(thumb_workers()),
            decodes: Pool::new(DECODERS),
            turned: HashMap::new(),
            turning: HashMap::new(),
            awake: None,
            hits: Default::default(),
            hover: None,
            pressed: None,
            drag: None,
            mouse: Pt { x: -1.0, y: -1.0 },
            open: None,
            decoded: vec![],
            decoding: HashSet::new(),
            info: None,
            menu: None,
            ask: None,
            toast: None,
            full: None,
            slideshow: None,
            last_move: Instant::now(),
            preview_tx: None,
            video_gen: 0,
            size: (1200.0, 800.0),
            scale: 1.0,
            staged: (Rect::default(), 0.0),
            timed: (true, true),
            log: vec![],
            frames: 0,
            openwith: crate::openwith::is_registered(),
            cache_bytes: None,
            active: true,
        };
        app.refresh_list();
        app
    }

    pub fn note(&mut self, s: impl Into<String>) {
        self.log.push(s.into());
        if self.log.len() > 60 {
            self.log.remove(0);
        }
    }

    pub fn say(&mut self, text: impl Into<String>, cx: &mut Cx) {
        self.toast = Some((text.into(), Instant::now()));
        cx.timer(TICK, Some(200));
        cx.repaint();
    }

    pub fn hovered(&self, h: &Hit) -> bool {
        self.hover.as_ref() == Some(h)
    }

    // ---------------------------------------------------------------- library

    /// Starts a scan of the library folders in the background.
    pub fn rescan(&mut self) {
        if let Some(p) = &self.scanning {
            p.stop.store(true, Ordering::Relaxed);
        }
        let progress = Arc::new(Progress::default());
        self.scanning = Some(progress.clone());
        self.scanned_once = true;
        let folders = self.set.folders.clone();
        let old: HashMap<PathBuf, Item> = self.lib.iter().map(|i| (i.path.clone(), i.clone())).collect();
        let s = self.win.sender();
        std::thread::spawn(move || {
            com_mta();
            let items = library::scan(&folders, &old, &progress);
            if progress.stop.load(Ordering::Relaxed) {
                return;
            }
            post(&s, move |app, cx| {
                if app.scanning.as_ref().is_some_and(|p| Arc::ptr_eq(p, &progress)) {
                    app.scanning = None;
                    app.lib = app.merged(items, &progress);
                    app.save_list();
                    app.words.clear();
                    app.refresh_list();
                    app.note(format!("scan: {} items", app.lib.len()));
                    cx.repaint();
                }
            });
        });
    }

    /// What a scan found, with what was done while it ran.
    pub fn merged(&self, items: Vec<Item>, progress: &Progress) -> Vec<Item> {
        let now = self.lib.iter().chain(self.pin_cache.values().flatten()).chain(&self.extra);
        library::merge(items, now, &progress.deleted.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// Keeps the library's list for the next start, away from the window.
    fn save_list(&self) {
        let (lib, number) = (self.lib.clone(), library::save_number());
        std::thread::spawn(move || library::save_index(&lib, number));
    }

    /// Makes the page's list (and the folders) again from the library.
    pub fn refresh_list(&mut self) {
        let fav = &self.store;
        self.list = match &self.page {
            Page::Timeline => (0..self.lib.len()).collect(),
            Page::Videos => (0..self.lib.len()).filter(|&i| self.lib[i].video).collect(),
            Page::Favorites => (0..self.lib.len()).filter(|&i| fav.is_favorite(&self.lib[i].path)).collect(),
            Page::Folder(dir) => {
                let d = library::norm(dir);
                (0..self.lib.len()).filter(|&i| library::norm(&self.lib[i].folder()) == d).collect()
            }
            Page::Folders | Page::Settings | Page::Pin(_) => vec![],
        };
        self.list_dates = self.list.iter().map(|&i| self.lib[i].taken).collect();
        if matches!(self.page, Page::Pin(_)) {
            (self.list, self.list_dates) = self.pin_list();
        }
        self.filter_list();
        let mut by: HashMap<String, (PathBuf, Vec<usize>)> = HashMap::new();
        for (i, it) in self.lib.iter().enumerate() {
            let f = it.folder();
            by.entry(library::norm(&f)).or_insert_with(|| (f, vec![])).1.push(i);
        }
        let mut folders: Vec<(PathBuf, Vec<usize>)> = by.into_values().collect();
        folders.sort_by(|a, b| {
            let n = |p: &PathBuf| p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            library::natural_cmp(&n(&a.0), &n(&b.0))
        });
        self.folders = folders;
        self.cur = None;
        if !self.sel.is_empty() {
            let here: HashSet<&PathBuf> = self.list.iter().map(|&i| &self.item(i).path).collect();
            let keep: HashSet<PathBuf> = self.sel.iter().filter(|p| here.contains(p)).cloned().collect();
            self.sel = keep;
        }
        self.rows_w = 0.0; // layout again at the next image
    }

    /// An item of the page's list (from the library, or from the pinned folder shown).
    pub fn item(&self, i: usize) -> &Item {
        if i < self.lib.len() { &self.lib[i] } else { &self.extra[i - self.lib.len()] }
    }

    /// Where a file is in the page's list.
    fn place_of(&self, path: &Path) -> Option<usize> {
        self.list.iter().position(|&k| self.item(k).path == path)
    }

    pub fn go(&mut self, page: Page, cx: &mut Cx) {
        if self.renaming.is_some() {
            self.end_rename(true, cx);
        }
        if self.page != page {
            self.page = page;
            self.leave_search(cx);
            self.query.clear();
            self.sel.clear();
            self.scroll = 0.0;
            self.scroll_to = 0.0;
        }
        if matches!(self.page, Page::Pin(_)) {
            self.scan_pin();
            cx.timer(TICK, Some(200));
        }
        if matches!(self.page, Page::Settings) {
            self.openwith = crate::openwith::is_registered();
            self.cache_bytes = None;
            let s = self.win.sender();
            self.pool.run((), move || {
                let n = image::cache_size();
                post(&s, move |app, cx| {
                    app.cache_bytes = Some(n);
                    cx.repaint();
                });
            });
        }
        self.menu = None;
        self.refresh_list();
        cx.repaint();
    }

    /// Width / height of an item as it shows (its turn kept by the app included).
    fn ratio(&self, i: usize) -> f32 {
        let it = self.item(i);
        let r = if it.ratio > 0.0 {
            it.ratio
        } else if it.video {
            16.0 / 9.0
        } else {
            1.0
        };
        if self.store.rotation(&it.path) % 2 == 1 { 1.0 / r } else { r }
    }

    /// Lays the grid out for a width: a title per month, then rows of pictures in their own proportions.
    pub fn layout(&mut self, w: f32) {
        let target = [118.0, 164.0, 232.0][self.set.tiles.min(2) as usize];
        self.cols = (w / (target * 1.3)).ceil().max(2.0) as usize;
        self.tile = target;
        self.rows.clear();
        self.places.clear();
        let mut y = 0.0;
        let month = |d: i64| {
            let (y, m, _) = library::civil_from_days(d.div_euclid(86400));
            (y, m)
        };
        let mut i = 0;
        while i < self.list.len() {
            let m = month(self.list_dates[i]);
            let end = i + self.list_dates[i..].iter().take_while(|&&d| month(d) == m).count();
            self.rows.push(Row::Head { y, title: crate::i18n::month_year(m.0, m.1), n: end - i, ym: m });
            y += HEAD_H;
            let ratios: Vec<f32> = self.list[i..end].iter().map(|&k| self.ratio(k)).collect();
            for line in justify::rows(&ratios, w, target) {
                self.rows.push(Row::Tiles { y, first: self.places.len(), count: line.widths.len(), h: line.h });
                let mut x = 0.0;
                for tw in line.widths {
                    self.places.push((x, tw));
                    x += tw + justify::GAP;
                }
                y += line.h + justify::GAP;
            }
            y += 10.0;
            i = end;
        }
        self.content_h = y + 24.0;
        self.rows_w = w;
    }

    pub fn max_scroll(&self) -> f32 {
        (self.content_h - self.view_h).max(0.0)
    }

    /// Asks for a thumbnail (it arrives in `thumb_px`).
    pub fn request_thumb(&mut self, idx: usize) {
        let it = self.item(idx);
        self.request_thumb_of(it.key(), it.path.clone(), it.video);
    }

    pub fn request_thumb_of(&mut self, key: u64, path: PathBuf, video: bool) {
        if self.thumbs.contains_key(&key) || self.thumb_px.contains_key(&key) {
            return;
        }
        self.thumbs.insert(key, Thumb::Pending);
        let (wanted, s) = (self.wanted.clone(), self.win.sender());
        self.pool.run((), move || {
            // scrolled away meanwhile: asked again when seen again
            if !wanted.lock().unwrap().contains(&key) {
                post(&s, move |app, cx| {
                    app.thumbs.remove(&key);
                    // (already back in sight)
                    if app.wanted.lock().unwrap().contains(&key) {
                        cx.repaint();
                    }
                });
                return;
            }
            let r = image::thumbnail(&path, key, video);
            post(&s, move |app, cx| {
                match r {
                    Some((px, dur)) => {
                        app.thumbs.remove(&key);
                        let ratio = px.w as f32 / px.h.max(1) as f32;
                        app.thumb_px.insert(key, px);
                        if video {
                            // (its proportions count from the next time the page is laid out)
                            let all = app.lib.iter_mut().chain(&mut app.extra).chain(app.pin_cache.values_mut().flatten());
                            for it in all.filter(|i| i.path == path) {
                                it.ratio = ratio;
                            }
                            app.durs.insert(key, dur);
                        }
                    }
                    None => {
                        app.thumbs.insert(key, Thumb::Failed);
                    }
                }
                cx.repaint();
            });
        });
    }

    /// The thumbnail bitmap of a library item, if it is ready (made from waiting pixels if needed).
    pub fn thumb_bitmap(&mut self, c: &mut Canvas, key: u64) -> Option<ID2D1Bitmap> {
        if let Some(b) = self.bitmaps.get(key) {
            return Some(b);
        }
        let px = self.thumb_px.remove(&key)?;
        let rt = c.target();
        self.bitmaps.put(&rt, key, &px)
    }

    pub fn add_folder(&mut self, dir: PathBuf, cx: &mut Cx) {
        let n = library::norm(&dir);
        if self.set.folders.iter().any(|f| library::norm(f) == n) {
            self.say(tr("Already in the library"), cx);
            return;
        }
        self.set.folders.push(dir);
        self.set.save();
        self.rescan();
        self.say(tr("Folder added"), cx);
    }

    pub fn pick_folder(&mut self, cx: &mut Cx) {
        cx.after(|w| {
            if let Some(dir) = plume_ui::dialogs::pick_folder(w.hwnd, tr("Add a folder")) {
                w.with(|h, cx| {
                    if let Some(app) = with_app(h) {
                        app.add_folder(dir, cx);
                    }
                });
            }
        });
    }

    pub fn settings_changed(&mut self, cx: &mut Cx) {
        crate::i18n::set(&self.set.lang);
        self.words.clear();
        let dark = theme_dark(&self.set);
        if dark != self.pal.dark {
            self.pal = Pal::new(dark);
            self.win.set_dark(dark);
        }
        self.set.save();
        self.rows_w = 0.0;
        self.refresh_list();
        if let Some(v) = self.open.as_ref().and_then(|o| o.video.as_ref())
            && let Some(p) = &v.player
        {
            let (vol, muted) = self.sound();
            p.set_volume(vol, muted);
        }
        cx.repaint();
    }

    /// Volume and mute as the player must use them (always silent in tests).
    pub fn sound(&self) -> (f64, bool) {
        if settings::sound_allowed() { (self.set.volume as f64, self.set.muted) } else { (0.0, true) }
    }

    // ---------------------------------------------------------------- opening files

    /// Opens a file given on the command line: its folder becomes the sequence for ← →.
    /// A folder that takes long to list (a network one) comes later: the file shows alone meanwhile.
    pub fn open_file(&mut self, path: PathBuf, early: Option<std::thread::JoinHandle<image::Reading>>, cx: &mut Cx) {
        self.slideshow = None;
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let (s, p) = (self.win.sender(), path.clone());
        let listed = soon(SOON, move || library::folder_files(&dir), move |seq| post(&s, move |app, cx| app.folder_listed(p, seq, cx)));
        let (seq, pos) = among(listed.unwrap_or_default(), &path);
        if let Some(h) = early {
            // decoded while the window was being made
            self.decoding.insert((path.clone(), false));
            let s = self.win.sender();
            let p = path.clone();
            std::thread::spawn(move || {
                let r = h.join().unwrap_or_else(|_| (None, Err("decode".into())));
                post(&s, move |app, cx| app.decoded_arrived(p, false, 0, 0, r, cx));
            });
        }
        self.open_seq(seq, pos, vec![], cx);
        self.read_keys();
    }

    /// The files beside the one opened: they came after it.
    fn folder_listed(&mut self, path: PathBuf, seq: Vec<PathBuf>, cx: &mut Cx) {
        let Some(o) = self.open.as_mut().filter(|o| o.seq.len() == 1 && o.path() == path) else { return };
        (o.seq, o.pos) = among(seq, &path);
        // (what is being read for it goes by this name)
        let pos = o.pos;
        o.seq[pos] = path;
        o.keys.clear();
        if o.photo.is_some() {
            self.preload();
        }
        self.read_keys();
        cx.repaint();
    }

    /// The keys of the thumbnails of what is open: read from the files, away from the window.
    fn read_keys(&mut self) {
        let Some(seq) = self.open.as_ref().map(|o| o.seq.clone()) else { return };
        let s = self.win.sender();
        std::thread::spawn(move || {
            let keys: Vec<u64> = seq.iter().map(|p| library::file_key(p)).collect();
            post(&s, move |app, cx| {
                if let Some(o) = app.open.as_mut().filter(|o| o.seq == seq) {
                    o.keys = keys;
                    cx.repaint();
                }
            });
        });
    }

    /// Opens the item at `pos` of a sequence (a page of the library, a folder). `keys`: of their thumbnails, if known.
    pub fn open_seq(&mut self, seq: Vec<PathBuf>, pos: usize, keys: Vec<u64>, cx: &mut Cx) {
        if seq.is_empty() {
            return;
        }
        self.leave_current();
        self.open = Some(Open { seq, keys, pos, photo: None, video: None });
        self.show_current(cx);
    }

    /// Saves what must be (where a video stopped) and stops the current video.
    fn leave_current(&mut self) {
        if self.video().is_some()
            && let Some(tx) = &self.preview_tx
        {
            let _ = tx.send(None);
        }
        if let Some(o) = &mut self.open
            && let Some(v) = o.video.take()
            && let Some(p) = &v.player
        {
            // a video left before it loaded, or one that cannot play, has no position: what was remembered stays
            if v.loaded && v.error.is_none() {
                let (pos, dur) = (p.position(), p.duration());
                let path = o.seq[o.pos].clone();
                self.store.set_resume(&path, pos, dur);
                self.store.save();
            }
            p.pause();
        }
        self.info = None;
        self.menu = None;
    }

    fn show_current(&mut self, cx: &mut Cx) {
        let Some(o) = &mut self.open else { return };
        o.pos = o.pos.min(o.seq.len() - 1);
        let path = o.seq[o.pos].clone();
        self.win.set_title(&format!("{} - Plume Media", path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()));
        // (whatever brought it here, it has its whole time)
        if self.slideshow.is_some() {
            self.slideshow = Some(self.next_slide());
        }
        if image::is_video(&path) {
            self.open_video(path, cx);
        } else {
            let turns = self.store.rotation(&path) + self.turning.get(&path).copied().unwrap_or(0);
            let mut ph = Photo::new(turns % 4);
            ph.dec = self.decoded.iter().find(|k| k.path == path).map(|k| k.dec.clone());
            ph.start_frames();
            let have = ph.dec.is_some();
            if let Some(o) = &mut self.open {
                o.photo = Some(ph);
                o.video = None;
            }
            // (the newest request is served first: the neighbours are asked for before the picture itself)
            self.forget_far();
            self.preload();
            if have {
                self.check_kept(path);
            } else {
                self.decode(path, false);
            }
            self.fit_photo();
        }
        if self.set.info_open {
            self.load_info();
        }
        cx.timer(TICK, Some(200));
        cx.repaint();
    }

    pub fn close_viewer(&mut self, cx: &mut Cx) {
        self.leave_current();
        self.open = None;
        self.slideshow = None;
        self.decoded.clear();
        self.forget_far();
        if self.full.is_some() {
            self.set_fullscreen(false);
        }
        self.win.set_title("Plume Media");
        if !self.scanned_once {
            self.rescan();
        }
        cx.repaint();
    }

    pub fn step(&mut self, d: i32, cx: &mut Cx) {
        let Some(o) = &self.open else { return };
        let n = o.seq.len() as i32;
        if n <= 1 {
            return;
        }
        let pos = (o.pos as i32 + d).rem_euclid(n) as usize;
        self.leave_current();
        if let Some(o) = &mut self.open {
            o.pos = pos;
        }
        self.show_current(cx);
    }

    /// Long side, in pixels, of a picture decoded for the screen.
    pub fn screen_px(&self) -> u32 {
        let (w, h) = monitor_size(self.win.hwnd);
        w.max(h).clamp(1280, 7680)
    }

    pub fn decode(&mut self, path: PathBuf, full: bool) {
        if !self.decoding.insert((path.clone(), full)) {
            return;
        }
        let max = if full { 16384 } else { self.screen_px() };
        let written =
            self.open.as_ref().and_then(|o| o.photo.as_ref()).filter(|_| self.open.as_ref().is_some_and(|o| o.path() == path)).map_or(0, |p| p.written);
        let turned = self.times_turned(&path);
        let s = self.win.sender();
        self.decodes.run((path.clone(), full), move || {
            let r = image::read(&path, max);
            post(&s, move |app, cx| app.decoded_arrived(path, full, written, turned, r, cx));
        });
    }

    /// Looks, away from the window, whether the file of a picture kept from before was changed since.
    fn check_kept(&mut self, path: PathBuf) {
        let Some(was) = self.decoded.iter().find(|k| k.path == path).map(|k| k.stamp) else { return };
        let turned = self.times_turned(&path);
        let s = self.win.sender();
        self.decodes.run((path.clone(), false), move || {
            let now = image::stamp(&path);
            // (out of reach now: what is kept is all there is)
            if now.is_none() || now == was {
                return;
            }
            let key = library::file_key(&path);
            post(&s, move |app, cx| app.changed_on_disk(path, turned, key, cx));
        });
    }

    /// The file was saved again by another program since it was decoded.
    fn changed_on_disk(&mut self, path: PathBuf, turned: u32, key: u64, cx: &mut Cx) {
        if turned != self.times_turned(&path) {
            // (already being read again)
            return;
        }
        self.note(format!("changed on disk {}", path.display()));
        self.read_again(&path);
        self.decoded.retain(|k| k.path != path);
        let Some(o) = &mut self.open else { return };
        if let Some(i) = o.seq.iter().position(|p| *p == path)
            && let Some(k) = o.keys.get_mut(i)
        {
            *k = key;
        }
        if o.path() == path
            && let Some(ph) = &mut o.photo
        {
            ph.changed = true;
            ph.full_requested = false;
            self.decode(path, false);
        } else {
            self.preload();
        }
        cx.repaint();
    }

    /// What is being decoded of a file, or waits to be, no longer counts.
    fn read_again(&mut self, path: &Path) {
        *self.turned.entry(path.to_path_buf()).or_default() += 1;
        self.decodes.keep(|(p, _)| p != path);
        self.decoding.retain(|(p, _)| p != path);
    }

    fn times_turned(&self, path: &Path) -> u32 {
        self.turned.get(path).copied().unwrap_or(0)
    }

    /// The picture shown, the next one and the one before.
    fn near(&self) -> Vec<PathBuf> {
        let Some(o) = &self.open else { return vec![] };
        let n = o.seq.len();
        vec![o.seq[o.pos].clone(), o.seq[(o.pos + 1) % n].clone(), o.seq[(o.pos + n - 1) % n].clone()]
    }

    /// Takes back what was to be decoded and is no longer near the picture shown.
    fn forget_far(&mut self) {
        let near = self.near();
        for gone in self.decodes.keep(|(p, full)| if *full { near.first() == Some(p) } else { near.contains(p) }) {
            self.decoding.remove(&gone);
        }
    }

    /// `turned`: how many times the file had been turned when its decoding was asked for.
    pub fn decoded_arrived(&mut self, path: PathBuf, full: bool, written: u32, turned: u32, (stamp, r): image::Reading, cx: &mut Cx) {
        if turned != self.times_turned(&path) {
            // read before the file was turned: another decoding was asked for since
            return;
        }
        self.decoding.remove(&(path.clone(), full));
        let current = self.open.as_ref().is_some_and(|o| o.path() == path && o.photo.is_some());
        match r {
            Ok(d) => {
                let d = Arc::new(d);
                // (passed by meanwhile: it would take the place of a neighbour)
                if !full && self.near().contains(&path) {
                    self.decoded.retain(|k| k.path != path);
                    self.decoded.push(Kept { path: path.clone(), dec: d.clone(), stamp });
                    // a few screens' worth kept: the neighbours
                    while self.decoded.len() > 5 || self.decoded.iter().map(|k| k.dec.bytes()).sum::<usize>() > 400 << 20 {
                        self.decoded.remove(0);
                    }
                }
                if current && let Some(ph) = self.open.as_mut().and_then(|o| o.photo.as_mut()) {
                    if let Some(written) = ph.brings(full, written) {
                        let first = ph.dec.is_none();
                        let was = ph.dims();
                        ph.dec = Some(d);
                        ph.bmps.clear();
                        ph.start_frames();
                        ph.error = None;
                        if written > 0 {
                            ph.turns = (ph.turns + 4 - written % 4) % 4;
                            ph.written -= written;
                        }
                        let changed = std::mem::take(&mut ph.changed);
                        if changed && ph.dims() != was {
                            // another picture: placed as when it opens
                            ph.fit = true;
                            ph.zoom = 1.0;
                        }
                        if first || ph.fit {
                            self.fit_photo();
                        } else if changed {
                            self.want_full();
                        }
                    }
                    self.note(format!("decoded {} full={full}", path.display()));
                }
            }
            Err(e) => {
                if current && let Some(ph) = self.open.as_mut().and_then(|o| o.photo.as_mut()) {
                    if ph.dec.is_none() {
                        ph.error = Some(e.clone());
                    }
                    self.note(format!("decode failed: {e}"));
                }
            }
        }
        cx.repaint();
    }

    /// Decodes the next and previous pictures ahead, so ← → show them at once.
    fn preload(&mut self) {
        let Some(o) = &self.open else { return };
        let n = o.seq.len();
        if n < 2 {
            return;
        }
        let mut next = vec![o.seq[(o.pos + 1) % n].clone()];
        if n > 2 {
            next.push(o.seq[(o.pos + n - 1) % n].clone());
        }
        for p in next {
            if self.decoded.iter().any(|k| k.path == p) {
                self.check_kept(p);
            } else if image::is_photo(&p) {
                self.decode(p, false);
            }
        }
    }

    /// The stage: where the picture or the video shows.
    pub fn stage(&self) -> Rect {
        let (w, h) = self.size;
        if self.full.is_some() {
            return Rect { x: 0.0, y: 0.0, w, h };
        }
        let info = if self.set.info_open && self.open.is_some() { INFO_W } else { 0.0 };
        let strip = if self.strip_shown() { STRIP_H } else { 0.0 };
        Rect { x: 0.0, y: TOP_H, w: (w - info).max(100.0), h: (h - TOP_H - strip).max(100.0) }
    }

    /// The strip of thumbnails under a photo that has neighbours.
    pub fn strip_shown(&self) -> bool {
        self.set.strip && self.slideshow.is_none() && self.open.as_ref().is_some_and(|o| o.video.is_none() && o.seq.len() > 1)
    }

    /// The zoom that shows the whole picture.
    pub fn fit_zoom(&self) -> Option<f32> {
        let ph = self.open.as_ref()?.photo.as_ref()?;
        let (iw, ih) = ph.dims()?;
        let st = self.stage();
        let margin = if self.full.is_some() { 0.0 } else { 16.0 };
        let k = ((st.w - margin) * self.scale / iw).min((st.h - margin) * self.scale / ih);
        Some(if self.set.zoom == "fill" { k } else { k.min(1.0) })
    }

    pub fn fit_photo(&mut self) {
        let z = self.fit_zoom();
        let actual = self.set.zoom == "actual";
        if let Some(ph) = self.open.as_mut().and_then(|o| o.photo.as_mut())
            && let Some(z) = z
        {
            if actual && ph.fit && ph.zoom == 1.0 && ph.dec.is_some() {
                // "actual size" opening: 100 %, unless the picture is smaller than the window anyway
                ph.fit = false;
                ph.zoom = 1.0;
                ph.ox = 0.0;
                ph.oy = 0.0;
                return;
            }
            if ph.fit {
                ph.zoom = z;
                ph.ox = 0.0;
                ph.oy = 0.0;
            }
        }
    }

    /// Before each image: when the stage is no longer the one the photo was placed on (another size of the window, full
    /// screen, a panel), a photo shown whole is whole again, and one zoomed by hand keeps its edges on the stage.
    pub fn follow_stage(&mut self, st: Rect) {
        if self.staged == (st, self.scale) {
            return;
        }
        self.staged = (st, self.scale);
        let whole = self.fit_zoom();
        let scale = self.scale;
        let Some(ph) = self.open.as_mut().and_then(|o| o.photo.as_mut()) else { return };
        if let Some(z) = whole.filter(|_| ph.fit) {
            (ph.zoom, ph.ox, ph.oy) = (z, 0.0, 0.0);
        } else if let Some((iw, ih)) = ph.dims() {
            clamp_pan(ph, st, iw, ih, scale);
        }
    }

    /// Zooms by `k` around a point of the window.
    pub fn zoom_at(&mut self, k: f32, p: Pt) {
        let st = self.stage();
        let fit = self.fit_zoom().unwrap_or(1.0);
        let scale = self.scale;
        let Some(ph) = self.open.as_mut().and_then(|o| o.photo.as_mut()) else { return };
        let Some((iw, ih)) = ph.dims() else { return };
        let z1 = ph.zoom;
        let z2 = (z1 * k).clamp(fit.min(0.05), 32.0);
        let (cx, cy) = (st.x + st.w / 2.0, st.y + st.h / 2.0);
        let r = z2 / z1;
        ph.ox = (p.x - cx) - (p.x - cx - ph.ox) * r;
        ph.oy = (p.y - cy) - (p.y - cy - ph.oy) * r;
        ph.zoom = z2;
        ph.fit = (z2 - fit).abs() < 0.001;
        clamp_pan(ph, st, iw, ih, scale);
        self.want_full();
    }

    pub fn zoom_to(&mut self, z: Option<f32>) {
        let st = self.stage();
        match z {
            None => {
                if let Some(ph) = self.open.as_mut().and_then(|o| o.photo.as_mut()) {
                    ph.fit = true;
                }
                self.fit_photo();
            }
            Some(z) => {
                let c = Pt { x: st.x + st.w / 2.0, y: st.y + st.h / 2.0 };
                let z1 = self.open.as_ref().and_then(|o| o.photo.as_ref()).map_or(1.0, |p| p.zoom);
                self.zoom_at(z / z1, c);
            }
        }
    }

    /// Past the decoded size, the picture is decoded again at full size.
    pub fn want_full(&mut self) {
        let Some(o) = &mut self.open else { return };
        let path = o.seq[o.pos].clone();
        let Some(ph) = &mut o.photo else { return };
        let Some(d) = &ph.dec else { return };
        let shown = d.full_w.max(d.full_h) as f32 * ph.zoom;
        if !d.full && !ph.full_requested && shown > d.w().max(d.h()) as f32 * 1.05 {
            ph.full_requested = true;
            self.decode(path, true);
        }
    }

    pub fn rotate(&mut self, cw: bool, cx: &mut Cx) {
        let Some(o) = &mut self.open else { return };
        let path = o.seq[o.pos].clone();
        let Some(ph) = &mut o.photo else { return };
        if ph.dec.is_none() {
            return;
        }
        let t = if cw { 1 } else { 3 };
        ph.turns = (ph.turns + t) % 4;
        ph.fit = true;
        *self.turning.entry(path.clone()).or_default() += t;
        self.fit_photo();
        cx.repaint();
        // the file: in the background, one rotation at a time
        let key = self.lib.iter().find(|i| i.path == path).map(|i| i.key()).or(self.open.as_ref().and_then(|o| o.keys.get(o.pos).copied()).filter(|k| *k != 0));
        self.rotate_in_file(path, t, key, false);
    }

    /// Turns the file in the background, one rotation at a time. `accept_loss`: the person said yes to what the
    /// question listed.
    fn rotate_in_file(&mut self, path: PathBuf, t: u32, key: Option<u64>, accept_loss: bool) {
        let s = self.win.sender();
        std::thread::spawn(move || {
            com_mta();
            static ONE: Mutex<()> = Mutex::new(());
            let _one = ONE.lock();
            let r = image::rotate_file_with(&path, t, accept_loss);
            post(&s, move |app, cx| app.rotated(path, t, key, r, cx));
        });
    }

    /// Turns asked for are settled (whole turns do not count).
    fn settle(&mut self, path: &Path, t: u32) {
        let left = (self.turning.remove(path).unwrap_or(0) + 4 - t % 4) % 4;
        if left > 0 {
            self.turning.insert(path.to_path_buf(), left);
        }
    }

    /// Turns that will not be: the photo shows as it really is.
    fn turn_back(&mut self, path: &Path, t: u32) {
        self.settle(path, t);
        if let Some(ph) = self.open.as_mut().filter(|o| o.path() == path).and_then(|o| o.photo.as_mut()) {
            ph.turns = (ph.turns + 4 - t % 4) % 4;
            self.fit_photo();
        }
    }

    /// The turn is kept by Plume Media (the file is not touched).
    fn rotate_view_only(&mut self, path: &Path, t: u32) {
        self.settle(path, t);
        let k = library::norm(path);
        let v = (self.store.rotation(path) + t) % 4;
        if v == 0 {
            self.store.rotations.remove(&k);
        } else {
            self.store.rotations.insert(k, v);
        }
        self.store.save();
        self.rows_w = 0.0;
    }

    /// The answer to "rotate the file itself?": 0 cancel, 1 in Plume Media only, 2 rewrite anyway.
    pub fn ask_choose(&mut self, i: usize, cx: &mut Cx) {
        let Some(a) = self.ask.take() else { return };
        match i {
            1 => {
                self.rotate_view_only(&a.path, a.turns);
                self.say(tr("Rotated in Plume Media only: the file was not changed."), cx);
            }
            2 => self.rotate_in_file(a.path, a.turns, a.key, true),
            _ => self.turn_back(&a.path, a.turns),
        }
        cx.repaint();
    }

    fn rotated(&mut self, path: PathBuf, t: u32, key: Option<u64>, r: Result<image::Rotated, String>, cx: &mut Cx) {
        self.decoded.retain(|k| k.path != path);
        match r {
            Ok(image::Rotated::ViewOnly) => {
                self.rotate_view_only(&path, t);
                self.say(tr("Rotated in Plume Media only: this format can't be rewritten without loss."), cx);
            }
            Ok(image::Rotated::WouldLose(losses)) => {
                self.note(format!("rotate would lose {losses:?}"));
                // another turn asked while the question is open: one question for all of them
                match &mut self.ask {
                    Some(a) if a.path == path => {
                        a.turns = (a.turns + t) % 4;
                        a.losses.depth |= losses.depth;
                        a.losses.profile |= losses.profile;
                        a.losses.metadata |= losses.metadata;
                    }
                    // (the question about another file goes without an answer)
                    _ => {
                        if let Some(old) = self.ask.replace(RotateAsk { path, turns: t, key, losses }) {
                            self.turn_back(&old.path, old.turns);
                        }
                    }
                }
                self.menu = None;
            }
            Ok(how) => {
                self.note(format!("rotated {how:?}"));
                self.settle(&path, t);
                // what is being decoded was read before the turn
                self.read_again(&path);
                if t % 2 == 1 {
                    let all = self.lib.iter_mut().chain(&mut self.extra).chain(self.pin_cache.values_mut().flatten());
                    for it in all.filter(|i| i.path == path && i.ratio > 0.0) {
                        it.ratio = 1.0 / it.ratio;
                    }
                    self.rows_w = 0.0;
                    // the file kept its date and its size: the next scan would find nothing to read again
                    self.save_list();
                }
                // the thumbnail is made again (the file kept its date)
                if let Some(k) = key {
                    let _ = std::fs::remove_file(image::thumbs_dir().join(format!("{k:016x}.jpg")));
                    self.bitmaps.remove(k);
                    self.thumb_px.remove(&k);
                    self.thumbs.remove(&k);
                }
                let current = self.open.as_ref().is_some_and(|o| o.path() == path && o.photo.is_some());
                if current {
                    if let Some(ph) = self.open.as_mut().and_then(|o| o.photo.as_mut()) {
                        ph.written += t;
                        ph.full_requested = false;
                    }
                    self.decode(path, false);
                    self.info = None;
                    if self.set.info_open {
                        self.load_info();
                    }
                }
            }
            Err(e) => {
                self.note(format!("rotate failed: {e}"));
                self.turn_back(&path, t);
                self.say(tr("Couldn't rotate the file."), cx);
            }
        }
        cx.repaint();
    }

    pub fn toggle_favorite_path(&mut self, path: &Path, cx: &mut Cx) {
        let on = self.store.toggle_favorite(path);
        self.store.save();
        if self.page == Page::Favorites || matches!(self.page, Page::Pin(_)) {
            self.refresh_list();
        }
        self.say(if on { tr("Added to favorites") } else { tr("Removed from favorites") }, cx);
    }

    pub fn load_info(&mut self) {
        let Some(o) = &self.open else { return };
        let path = o.seq[o.pos].clone();
        if self.info.as_ref().is_some_and(|i| i.path == path) {
            return;
        }
        let s = self.win.sender();
        self.pool.run((), move || {
            let m = std::fs::metadata(&path).ok();
            let video = image::is_video(&path);
            let exif = if video { Default::default() } else { crate::exif_info::info(&path) };
            let dims = if video { None } else { image::size_of(&path) };
            let duration = if video { video::duration(&path) } else { 0.0 };
            let modified =
                m.as_ref().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64);
            let data = InfoData { path, exif, size: m.map_or(0, |m| m.len()), modified: library::local(modified), dims, duration };
            post(&s, move |app, cx| {
                if app.open.as_ref().is_some_and(|o| o.path() == data.path) {
                    app.info = Some(data);
                    cx.repaint();
                }
            });
        });
    }

    // ---------------------------------------------------------------- video

    fn open_video(&mut self, path: PathBuf, cx: &mut Cx) {
        self.video_gen += 1;
        let vgen = self.video_gen;
        let s = self.win.sender();
        let on: video::OnEvent = Arc::new(move |ev| post(&s, move |app, cx| app.video_event(vgen, ev, cx)));
        let (vol, muted) = self.sound();
        let (player, error) = match Player::open(&path, on, vol, muted) {
            Ok(p) => (Some(p), None),
            Err(e) => (None, Some(e.message())),
        };
        let (p, on, late) = (path.clone(), self.set.subtitles, self.win.sender());
        let found = soon(SOON, move || subtitles(&p, on), move |f| post(&late, move |app, cx| app.subtitles_found(vgen, f, cx)));
        let (subs, sub, cues) = found.unwrap_or_default();
        let v = Video {
            player,
            vgen,
            error,
            loaded: false,
            rate: 1.0,
            tracks: vec![],
            track: None,
            subs,
            sub,
            cues,
            sub_delay: 0.0,
            bmp: None,
            bmp_size: (0, 0),
            bmp_rt: 0,
            preview: None,
            preview_bmp: None,
            preview_asked: None,
            seeking: None,
            frames: 0,
        };
        if let Some(o) = &mut self.open {
            o.video = Some(v);
            o.photo = None;
        }
        let s = self.win.sender();
        self.pool.run((), move || {
            let tracks = video::audio_tracks(&path);
            post(&s, move |app, cx| {
                if let Some(v) = app.open.as_mut().and_then(|o| o.video.as_mut()).filter(|v| v.vgen == vgen) {
                    v.track = v.player.as_ref().and_then(|p| tracks.iter().find(|t| p.selected(t.index))).or(tracks.first()).map(|t| t.index);
                    v.tracks = tracks;
                    cx.repaint();
                }
            });
        });
        self.last_move = Instant::now();
        cx.repaint();
    }

    /// The subtitles of a video whose folder took long to list.
    fn subtitles_found(&mut self, vgen: u64, found: Subtitles, cx: &mut Cx) {
        if let Some(v) = self.open.as_mut().and_then(|o| o.video.as_mut()).filter(|v| v.vgen == vgen) {
            (v.subs, v.sub, v.cues) = found;
            if !self.set.subtitles {
                // (turned off since)
                (v.sub, v.cues) = (None, vec![]);
            }
            cx.repaint();
        }
    }

    fn video_event(&mut self, vgen: u64, ev: Ev, cx: &mut Cx) {
        let path = self.open.as_ref().map(|o| o.path().to_path_buf());
        let resume = path.as_ref().and_then(|p| self.store.resume_at(p));
        let Some(v) = self.open.as_mut().and_then(|o| o.video.as_mut()).filter(|v| v.vgen == vgen) else { return };
        if !matches!(ev, Ev::Other(_)) {
            self.log.push(format!("video {ev:?}"));
        }
        let mut toast = None;
        match ev {
            Ev::Loaded => {
                v.loaded = true;
                if let Some(p) = &v.player
                    && let Some(t) = v.tracks.iter().find(|t| p.selected(t.index))
                {
                    v.track = Some(t.index);
                }
                if let Some(p) = &v.player {
                    let dur = p.duration();
                    if let Some(t) = resume.filter(|t| *t < dur - 10.0) {
                        p.seek(t);
                        toast = Some(fill(tr("Resuming at {t}"), &[&library::clock(t)]));
                    }
                    p.set_rate(v.rate);
                    p.play();
                }
            }
            Ev::Ended => {
                if let (Some(p), Some(path)) = (&v.player, &path) {
                    self.store.set_resume(path, p.duration(), p.duration());
                    self.store.save();
                }
            }
            Ev::Error(code) => {
                v.error = Some(format!("{code:#x}"));
            }
            _ => {}
        }
        if let Some(t) = toast {
            self.say(t, cx);
        }
        // (nobody touches the mouse during a film: its own news decide, not only the window's)
        self.hold_screen();
        cx.repaint();
    }

    pub fn video(&self) -> Option<&Video> {
        self.open.as_ref()?.video.as_ref()
    }

    pub fn player(&self) -> Option<&Player> {
        self.video()?.player.as_ref()
    }

    pub fn toggle_play(&mut self, cx: &mut Cx) {
        if let Some(p) = self.player() {
            if p.paused() || p.ended() {
                if p.ended() {
                    p.seek(0.0);
                }
                p.play();
            } else {
                p.pause();
                let (path, pos, dur) = (self.open.as_ref().map(|o| o.path().to_path_buf()), p.position(), p.duration());
                if let Some(path) = path {
                    self.store.set_resume(&path, pos, dur);
                    self.store.save();
                }
            }
        }
        self.last_move = Instant::now();
        cx.repaint();
    }

    pub fn seek_by(&mut self, d: f64, cx: &mut Cx) {
        if let Some(p) = self.player() {
            p.seek(moved_to(p.position(), d, p.duration()));
        }
        self.last_move = Instant::now();
        cx.repaint();
    }

    pub fn set_volume(&mut self, v: f32, cx: &mut Cx) {
        self.set.volume = v.clamp(0.0, 1.0);
        if self.set.volume > 0.0 {
            self.set.muted = false;
        }
        let (vol, muted) = self.sound();
        if let Some(p) = self.player() {
            p.set_volume(vol, muted);
        }
        cx.repaint();
    }

    pub fn toggle_mute(&mut self, cx: &mut Cx) {
        self.set.muted = !self.set.muted;
        let (vol, muted) = self.sound();
        if let Some(p) = self.player() {
            p.set_volume(vol, muted);
        }
        self.set.save();
        cx.repaint();
    }

    pub fn set_rate(&mut self, r: f64, cx: &mut Cx) {
        if let Some(v) = self.open.as_mut().and_then(|o| o.video.as_mut()) {
            v.rate = r.clamp(0.5, 2.0);
            if let Some(p) = &v.player {
                p.set_rate(v.rate);
            }
        }
        cx.repaint();
    }

    pub fn choose_subs(&mut self, i: Option<usize>, cx: &mut Cx) {
        if let Some(v) = self.open.as_mut().and_then(|o| o.video.as_mut()) {
            v.sub = i.filter(|&k| k < v.subs.len());
            v.cues = v.sub.map(|k| srt::load(&v.subs[k])).unwrap_or_default();
            self.set.subtitles = v.sub.is_some();
            self.set.save();
        }
        cx.repaint();
    }

    /// The subtitles come sooner or later than the words: they are moved, half a second at a time.
    pub fn shift_subs(&mut self, by: f64, cx: &mut Cx) {
        let Some(v) = self.open.as_mut().and_then(|o| o.video.as_mut()).filter(|v| v.sub.is_some()) else { return };
        v.sub_delay = (v.sub_delay + by).clamp(-60.0, 60.0);
        let words = fill(tr("Subtitles: {n} ms"), &[&format!("{:+}", (v.sub_delay * 1000.0).round() as i64)]);
        self.say(words, cx);
    }

    pub fn choose_audio(&mut self, index: u32, cx: &mut Cx) {
        if let Some(v) = self.open.as_mut().and_then(|o| o.video.as_mut()) {
            let all: Vec<u32> = v.tracks.iter().map(|t| t.index).collect();
            if let Some(p) = &v.player
                && p.choose_audio(index, &all)
            {
                v.track = Some(index);
            }
        }
        cx.repaint();
    }

    /// Asks for the frame shown above the seek bar at `t`.
    pub fn ask_preview(&mut self, t: f64) {
        let Some(o) = &self.open else { return };
        let path = o.seq[o.pos].clone();
        let Some(v) = &self.open.as_ref().and_then(|o| o.video.as_ref()) else { return };
        let dur = v.player.as_ref().map_or(0.0, |p| p.duration());
        if dur <= 0.0 {
            return;
        }
        // one picture per 1/150 of the video
        let step = (dur / 150.0).max(1.0);
        let t = ((t / step).round() * step).clamp(0.0, dur);
        if v.preview_asked == Some(t) {
            return;
        }
        let vgen = v.vgen;
        if let Some(v) = self.open.as_mut().and_then(|o| o.video.as_mut()) {
            v.preview_asked = Some(t);
        }
        if self.preview_tx.is_none() {
            self.preview_tx = Some(preview_thread(self.win.sender()));
        }
        if let Some(tx) = &self.preview_tx {
            let _ = tx.send(Some((path, t, vgen)));
        }
    }

    // ---------------------------------------------------------------- window

    pub fn set_fullscreen(&mut self, on: bool) {
        use windows::Win32::{
            Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
            UI::WindowsAndMessaging::*,
        };
        let hwnd = self.win.hwnd;
        unsafe {
            if on && self.full.is_none() {
                let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
                let mut placement = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
                let _ = GetWindowPlacement(hwnd, &mut placement);
                let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
                let _ = GetMonitorInfoW(mon, &mut mi);
                self.full = Some(Saved { style, placement });
                // (one that stays maximized keeps room at its top, for a frame it no longer has)
                let bare = style & !((WS_OVERLAPPEDWINDOW | WS_MAXIMIZE).0 as isize);
                SetWindowLongPtrW(hwnd, GWL_STYLE, bare | (WS_POPUP | WS_VISIBLE).0 as isize);
                let r = mi.rcMonitor;
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOP),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_FRAMECHANGED | SWP_NOOWNERZORDER | SWP_NOACTIVATE,
                );
            } else if !on && let Some(s) = self.full.take() {
                // (its placement says that it was maximized)
                SetWindowLongPtrW(hwnd, GWL_STYLE, s.style & !(WS_MAXIMIZE.0 as isize));
                let _ = SetWindowPlacement(hwnd, &s.placement);
                let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED | SWP_NOOWNERZORDER | SWP_NOACTIVATE);
            }
        }
        // (the next image places the photo: `follow_stage`)
    }

    pub fn toggle_fullscreen(&mut self, cx: &mut Cx) {
        let on = self.full.is_none();
        self.set_fullscreen(on);
        if !on {
            self.slideshow = None;
        }
        cx.repaint();
    }

    pub fn start_slideshow(&mut self, cx: &mut Cx) {
        if self.open.is_none() {
            return;
        }
        self.slideshow = Some(self.next_slide());
        if self.full.is_none() {
            self.set_fullscreen(true);
        }
        cx.timer(TICK, Some(200));
        self.say(tr("Slideshow: Esc to stop"), cx);
    }

    /// When the slideshow leaves what shows now.
    fn next_slide(&self) -> Instant {
        Instant::now() + Duration::from_secs(self.set.slideshow as u64)
    }

    /// A film on screen has not come to its end (one that cannot play is not waited for).
    fn film_goes_on(&self) -> bool {
        self.video().is_some_and(|v| v.error.is_none() && v.player.as_ref().is_some_and(|p| !p.ended()))
    }

    /// The controls of the player show while the mouse moves, and always when paused.
    pub fn controls_shown(&self) -> bool {
        let Some(p) = self.player() else { return true };
        p.paused() || p.ended() || self.last_move.elapsed() < Duration::from_millis(2600) || self.menu.is_some() || self.drag.is_some()
    }

    /// The bars of the viewer show unless in full screen with the mouse still.
    pub fn bars_shown(&self) -> bool {
        if self.full.is_none() {
            return true;
        }
        if self.slideshow.is_some() {
            return self.last_move.elapsed() < Duration::from_millis(1500);
        }
        if self.video().is_some() {
            return self.controls_shown();
        }
        self.last_move.elapsed() < Duration::from_millis(2600) || (self.mouse.y >= 0.0 && self.mouse.y < TOP_H)
    }

    /// A film that plays or a slideshow keeps the screen on; in pause, at its end or once closed, it no longer does.
    fn hold_screen(&mut self) {
        let playing = self.video().is_some_and(|v| v.loaded && v.error.is_none() && v.player.as_ref().is_some_and(|p| !p.paused() && !p.ended()));
        let on = self.open.is_some() && (playing || self.slideshow.is_some());
        if on != self.awake.is_some() {
            self.awake = on.then(|| plume_ui::awake::screen("Plume Media"));
        }
    }

    fn tick(&mut self, cx: &mut Cx) {
        let mut keep = false;
        if let Some((_, t)) = &self.toast {
            if t.elapsed() > Duration::from_millis(4500) {
                self.toast = None;
                cx.repaint();
            } else {
                keep = true;
            }
        }
        if let Some(due) = self.slideshow {
            keep = true;
            if Instant::now() >= due && !self.film_goes_on() {
                // photos only: videos are skipped
                let n = self.open.as_ref().map_or(0, |o| o.seq.len());
                let mut d = 1;
                while d < n as i32 {
                    let o = self.open.as_ref().unwrap();
                    let p = &o.seq[(o.pos + d as usize) % n];
                    if image::is_photo(p) {
                        break;
                    }
                    d += 1;
                }
                self.step(d, cx);
                self.slideshow = Some(self.next_slide());
            }
        }
        if self.open.is_some() {
            keep = true;
            // the bars and the controls hide by themselves, "Loading…" comes after a moment, a film in pause gives the
            // picture of the time asked for when it has it; nothing else changes by itself
            // (one that plays is drawn image after image already)
            let still = !self.animating();
            let new = still && self.open.as_mut().and_then(|o| o.video.as_mut()).and_then(|v| v.player.as_mut()).is_some_and(Player::tick);
            let waiting = self.open.as_ref().and_then(|o| o.photo.as_ref()).is_some_and(|p| p.dec.is_none() && p.error.is_none());
            if new || waiting || self.timed != (self.bars_shown(), self.controls_shown()) {
                cx.repaint();
            }
        }
        if self.scanning.is_some() || self.pin_scanning.is_some() {
            keep = true;
            cx.repaint();
        }
        if !keep {
            cx.timer(TICK, None);
        }
    }

    fn act(&mut self, h: Hit, p: Pt, clicks: u8, cx: &mut Cx) {
        match h {
            Hit::Min => self.win.minimize(),
            Hit::Max => self.win.toggle_maximize(),
            Hit::Close => self.win.close(),
            Hit::Nav(pg) => {
                if self.open.is_some() {
                    self.close_viewer(cx);
                }
                self.go(pg, cx)
            }
            Hit::AddFolder | Hit::EmptyAdd => self.pick_folder(cx),
            Hit::Rescan => {
                self.rescan();
                cx.timer(TICK, Some(200));
                cx.repaint();
            }
            Hit::Tile(i) if self.mods.shift => self.select_to(i),
            Hit::Tile(i) if self.mods.ctrl || !self.sel.is_empty() => self.pick(i),
            Hit::Pick(i) if self.mods.shift => self.select_to(i),
            Hit::Pick(i) => self.pick(i),
            Hit::Tile(i) => self.open_tile(i, cx),
            Hit::TileFav(i) => {
                if let Some(&k) = self.list.get(i) {
                    let p = self.item(k).path.clone();
                    self.toggle_favorite_path(&p, cx);
                }
            }
            Hit::SelAll => self.sel = self.list.iter().map(|&k| self.item(k).path.clone()).collect(),
            Hit::SelClear => self.sel.clear(),
            Hit::SelFav => self.favorite_selection(cx),
            Hit::SelCopy => {
                let list = self.selection();
                self.copy_files(&list, cx);
            }
            Hit::SelDelete => self.ask_delete(self.selection()),
            Hit::Trash => {
                if let Some(o) = &self.open {
                    let p = o.path().to_path_buf();
                    self.ask_delete(vec![p]);
                }
            }
            Hit::Delete(yes) => self.delete_answer(yes, cx),
            Hit::Strip(i) => {
                let d = self.open.as_ref().map_or(0, |o| i as i32 - o.pos as i32);
                if d != 0 {
                    self.step(d, cx);
                }
            }
            Hit::StripToggle => {
                self.set.strip = !self.set.strip;
                self.set.save();
                self.fit_photo();
            }
            Hit::InfoFolder => {
                if let Some(o) = &self.open {
                    show_in_explorer(o.path());
                }
            }
            Hit::FolderCard(i) => {
                if let Some((dir, _)) = self.folders.get(i) {
                    let d = dir.clone();
                    self.go(Page::Folder(d), cx);
                }
            }
            Hit::Pin(i) => {
                if let Some(pin) = self.set.pins.get(i) {
                    let path = pin.path.clone();
                    if self.open.is_some() {
                        self.close_viewer(cx);
                    }
                    self.go(Page::Pin(path), cx);
                }
            }
            Hit::PinAdd => {
                cx.after(|w| {
                    if let Some(dir) = plume_ui::dialogs::pick_folder(w.hwnd, tr("Pin a folder")) {
                        w.with(|h, cx| {
                            if let Some(app) = with_app(h) {
                                app.pin_folder(dir, cx);
                            }
                        });
                    }
                });
            }
            Hit::PinHere => {
                if let Page::Folder(d) = self.page.clone() {
                    self.pin_folder(d, cx);
                }
            }
            Hit::Show(k) => self.set_pin_option(|p| p.show = k.into(), cx),
            Hit::Sort(k) => self.set_pin_option(|p| p.sort = k.into(), cx),
            Hit::Subfolders => self.set_pin_option(|p| p.subfolders = !p.subfolders, cx),
            Hit::Back => {
                if self.full.is_some() {
                    self.toggle_fullscreen(cx);
                }
                self.close_viewer(cx);
            }
            Hit::Prev => self.step(-1, cx),
            Hit::Next => self.step(1, cx),
            Hit::ZoomIn => {
                self.zoom_at_center(1.25);
                cx.repaint();
            }
            Hit::ZoomOut => {
                self.zoom_at_center(0.8);
                cx.repaint();
            }
            Hit::ZoomFit => {
                let fit = self.open.as_ref().and_then(|o| o.photo.as_ref()).is_some_and(|p| p.fit);
                self.zoom_to(if fit { Some(1.0) } else { None });
                cx.repaint();
            }
            Hit::RotL => self.rotate(false, cx),
            Hit::RotR => self.rotate(true, cx),
            Hit::Fav => {
                if let Some(path) = self.open.as_ref().map(|o| o.path().to_path_buf()) {
                    self.toggle_favorite_path(&path, cx);
                }
            }
            Hit::Info => {
                self.set.info_open = !self.set.info_open;
                self.set.save();
                if self.set.info_open {
                    self.load_info();
                }
                self.fit_photo();
                cx.repaint();
            }
            Hit::Slideshow => {
                if self.slideshow.is_some() {
                    self.slideshow = None;
                } else {
                    self.start_slideshow(cx);
                }
                cx.repaint();
            }
            Hit::Fullscreen => self.toggle_fullscreen(cx),
            Hit::Stage => {
                if self.video().is_some() {
                    self.toggle_play(cx);
                    if clicks == 2 {
                        self.toggle_fullscreen(cx);
                    }
                } else if clicks == 2 {
                    // double click: whole picture ↔ 100 % where clicked
                    let fit = self.open.as_ref().and_then(|o| o.photo.as_ref()).is_some_and(|p| p.fit);
                    if fit {
                        let z1 = self.open.as_ref().and_then(|o| o.photo.as_ref()).map_or(1.0, |p| p.zoom);
                        self.zoom_at(1.0 / z1, p);
                    } else {
                        self.zoom_to(None);
                    }
                    cx.repaint();
                }
            }
            Hit::PlayPause => self.toggle_play(cx),
            Hit::Mute => self.toggle_mute(cx),
            Hit::Speed => {
                let cur = self.video().map_or(1.0, |v| v.rate);
                let items = [0.5f64, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0]
                    .iter()
                    .map(|&r| (if r == 1.0 { tr("Normal").to_string() } else { format!("{r}×") }, (r - cur).abs() < 0.01, MenuAct::Speed(r)))
                    .collect();
                self.open_menu(items, Hit::Speed);
            }
            Hit::Subs => {
                let Some(v) = self.video() else { return };
                let path = self.open.as_ref().map(|o| o.path().to_path_buf()).unwrap_or_default();
                let mut items = vec![(tr("Off").to_string(), v.sub.is_none(), MenuAct::Subs(None))];
                for (i, s) in v.subs.iter().enumerate() {
                    let l = srt::label(&path, s);
                    let name = if l.is_empty() { s.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default() } else { video::language_name(&l) };
                    items.push((name, v.sub == Some(i), MenuAct::Subs(Some(i))));
                }
                if v.sub.is_some() {
                    items.push((tr("Subtitles sooner").to_string(), false, MenuAct::SubShift(-SUB_STEP)));
                    items.push((tr("Subtitles later").to_string(), false, MenuAct::SubShift(SUB_STEP)));
                }
                self.open_menu(items, Hit::Subs);
            }
            Hit::Audio => {
                let Some(v) = self.video() else { return };
                let items = v.tracks.iter().map(|t| (t.label.clone(), v.track == Some(t.index), MenuAct::Audio(t.index))).collect();
                self.open_menu(items, Hit::Audio);
            }
            Hit::Ask(i) => self.ask_choose(i, cx),
            Hit::AskScrim => {}
            Hit::Menu(i) => {
                if let Some(m) = self.menu.take()
                    && let Some((_, _, a)) = m.items.get(i).cloned()
                {
                    self.menu_act(a, cx);
                }
                cx.repaint();
            }
            Hit::Theme(t) => {
                self.set.theme = t.into();
                self.settings_changed(cx);
            }
            Hit::Lang(l) => {
                self.set.lang = l.into();
                self.settings_changed(cx);
            }
            Hit::LangMenu => {
                self.lang_menu();
                cx.repaint();
            }
            Hit::Zoom(z) => {
                self.set.zoom = z.into();
                self.settings_changed(cx);
            }
            Hit::SlideSpeed(s) => {
                self.set.slideshow = s;
                self.settings_changed(cx);
            }
            Hit::Tiles(t) => {
                self.set.tiles = t;
                self.settings_changed(cx);
            }
            Hit::RemoveFolder(i) => {
                if i < self.set.folders.len() {
                    self.set.folders.remove(i);
                    self.set.save();
                    self.rescan();
                    cx.timer(TICK, Some(200));
                }
                cx.repaint();
            }
            Hit::OpenWith => {
                if self.openwith {
                    crate::openwith::unregister();
                    self.openwith = crate::openwith::is_registered();
                    self.say(tr("Removed from \"Open with\""), cx);
                } else {
                    let exe = std::env::current_exe().unwrap_or_default();
                    crate::openwith::register(&exe);
                    self.openwith = crate::openwith::is_registered();
                    self.say(tr("Added to \"Open with\""), cx);
                }
            }
            Hit::ClearCache => {
                image::clear_cache();
                self.thumbs.clear();
                self.thumb_px.clear();
                self.bitmaps = Bitmaps::default();
                self.cache_bytes = Some(image::cache_size());
                self.say(tr("Thumbnails cleared"), cx);
            }
            Hit::Search => self.open_search(cx),
            Hit::SearchClear => self.clear_search(cx),
            Hit::Seek | Hit::Volume | Hit::Scrollbar | Hit::Panel | Hit::Controls | Hit::Rail => {}
        }
    }

    pub fn zoom_at_center(&mut self, k: f32) {
        let st = self.stage();
        self.zoom_at(k, Pt { x: st.x + st.w / 2.0, y: st.y + st.h / 2.0 });
    }

    fn open_menu(&mut self, items: Vec<(String, bool, MenuAct)>, from: Hit) {
        if items.is_empty() {
            return;
        }
        let anchor = self.hits.rect_of(|h| *h == from).unwrap_or(Rect { x: self.mouse.x, y: self.mouse.y, w: 1.0, h: 1.0 });
        let up = self.video().is_some();
        self.menu = Some(Menu { items, anchor, up });
    }

    fn menu_act(&mut self, a: MenuAct, cx: &mut Cx) {
        match a {
            MenuAct::Speed(r) => self.set_rate(r, cx),
            MenuAct::Audio(i) => self.choose_audio(i, cx),
            MenuAct::Subs(i) => self.choose_subs(i, cx),
            MenuAct::SubShift(by) => self.shift_subs(by, cx),
            MenuAct::Open(p) => {
                if let Some(i) = self.place_of(&p) {
                    self.open_tile(i, cx);
                }
            }
            MenuAct::Pick(p) => {
                if let Some(i) = self.place_of(&p) {
                    self.pick(i);
                }
            }
            MenuAct::Copy(p) => {
                let list = self.with_selection(p);
                self.copy_files(&list, cx);
            }
            MenuAct::Delete(p) => self.ask_delete(self.with_selection(p)),
            MenuAct::Favorite(p) => self.toggle_favorite_path(&p, cx),
            MenuAct::Explorer(p) => show_in_explorer(&p),
            MenuAct::PinPath(p) => self.pin_folder(p, cx),
            MenuAct::Unpin(p) => self.unpin(&p, cx),
            MenuAct::Rename(p) => self.start_rename(p, cx),
            MenuAct::MovePin(p, d) => self.move_pin_by(&p, d, cx),
            MenuAct::ExplorerPath(p) => {
                let _ = std::process::Command::new("explorer.exe").arg(&p).spawn();
            }
            MenuAct::OpenFolder(p) => self.go(Page::Folder(p), cx),
            MenuAct::Cut(p) => self.open_in_cut(&p),
            MenuAct::Lang(l) => self.act(Hit::Lang(l), self.mouse, 1, cx),
        }
    }

    /// What a right click offers on a tile, a folder or a pin.
    fn context_menu(&self, p: Pt) -> Option<Vec<(String, bool, MenuAct)>> {
        match self.hits.at(p).cloned()? {
            Hit::Tile(i) | Hit::Pick(i) | Hit::TileFav(i) => {
                let it = self.item(*self.list.get(i)?);
                let fav = self.store.is_favorite(&it.path);
                let folder = it.folder();
                let mut items = vec![
                    (tr("Open").to_string(), false, MenuAct::Open(it.path.clone())),
                    (tr("Select").to_string(), self.sel.contains(&it.path), MenuAct::Pick(it.path.clone())),
                    (if fav { tr("Remove from favorites") } else { tr("Add to favorites") }.to_string(), false, MenuAct::Favorite(it.path.clone())),
                ];
                if it.video && pins::cut_exe().is_some() {
                    items.push((tr("Open in Plume Cut").to_string(), false, MenuAct::Cut(it.path.clone())));
                }
                if settings::pin_index(&self.set.pins, &folder).is_none() {
                    items.push((tr("Pin its folder to the sidebar").to_string(), false, MenuAct::PinPath(folder)));
                }
                items.push((tr("Copy").to_string(), false, MenuAct::Copy(it.path.clone())));
                items.push((tr("Show in File Explorer").to_string(), false, MenuAct::Explorer(it.path.clone())));
                items.push((tr("Move to the Recycle Bin").to_string(), false, MenuAct::Delete(it.path.clone())));
                Some(items)
            }
            Hit::FolderCard(i) => {
                let dir = self.folders.get(i)?.0.clone();
                let pinned = settings::pin_index(&self.set.pins, &dir).is_some();
                Some(vec![
                    (tr("Open").to_string(), false, MenuAct::OpenFolder(dir.clone())),
                    if pinned {
                        (tr("Unpin from sidebar").to_string(), false, MenuAct::Unpin(dir.clone()))
                    } else {
                        (tr("Pin to sidebar").to_string(), false, MenuAct::PinPath(dir.clone()))
                    },
                    (tr("Show in File Explorer").to_string(), false, MenuAct::ExplorerPath(dir)),
                ])
            }
            Hit::Pin(i) => {
                let path = self.set.pins.get(i)?.path.clone();
                let n = self.set.pins.len();
                let mut items = vec![(tr("Rename").to_string(), false, MenuAct::Rename(path.clone()))];
                if i > 0 {
                    items.push((tr("Move up").to_string(), false, MenuAct::MovePin(path.clone(), -1)));
                }
                if i + 1 < n {
                    items.push((tr("Move down").to_string(), false, MenuAct::MovePin(path.clone(), 1)));
                }
                items.push((tr("Show in File Explorer").to_string(), false, MenuAct::ExplorerPath(path.clone())));
                items.push((tr("Unpin from sidebar").to_string(), false, MenuAct::Unpin(path)));
                Some(items)
            }
            _ => None,
        }
    }

    pub fn open_args(&mut self, text: &str, cx: &mut Cx) {
        let args = split_args(text);
        if let Some(p) = args.into_iter().map(PathBuf::from).find(|p| p.is_file()) {
            self.open_file(p, None, cx);
        }
        // a test window never takes the focus
        if std::env::var_os("PLUME_MEDIA_NOACTIVATE").is_none() {
            self.win.bring_to_front();
        }
    }

    fn handle(&mut self, ev: Event, cx: &mut Cx) {
        match ev {
            Event::MouseMove { p, .. } => {
                let moved = (p.x - self.mouse.x).abs() + (p.y - self.mouse.y).abs() > 0.5;
                self.mouse = p;
                if moved {
                    self.last_move = Instant::now();
                    if self.open.is_some() {
                        cx.timer(TICK, Some(200));
                        cx.repaint();
                    }
                }
                if let Some(d) = self.drag.clone() {
                    self.drag_to(d, p, cx);
                    return;
                }
                let h = self.hits.at(p).cloned();
                if h != self.hover {
                    self.hover = h;
                    cx.repaint();
                }
                if self.hover == Some(Hit::Seek) {
                    let t = self.seek_time(p.x);
                    self.ask_preview(t);
                    cx.repaint();
                }
            }
            Event::MouseLeave => {
                self.hover = None;
                self.mouse = Pt { x: -1.0, y: -1.0 };
                cx.repaint();
            }
            Event::MouseDown { p, button: Button::Left, clicks, mods } => {
                self.mods = mods;
                let h = self.hits.at(p).cloned();
                if (self.ask.is_some() && !matches!(h, Some(Hit::Ask(_)))) || (self.deleting.is_some() && !matches!(h, Some(Hit::Delete(_)))) {
                    return;
                }
                if self.menu.is_some() && !matches!(h, Some(Hit::Menu(_))) {
                    self.menu = None;
                    cx.repaint();
                    return;
                }
                self.pressed = h.clone();
                match h {
                    Some(Hit::Seek) => {
                        self.drag = Some(Drag::Seek);
                        cx.capture(true);
                        self.drag_to(Drag::Seek, p, cx);
                    }
                    Some(Hit::Volume) => {
                        self.drag = Some(Drag::Volume);
                        self.drag_to(Drag::Volume, p, cx);
                    }
                    Some(Hit::Scrollbar) => {
                        self.drag = Some(Drag::Scroll { from_y: p.y, scroll: self.scroll });
                    }
                    Some(Hit::Rail) => {
                        self.drag = Some(Drag::Rail);
                        self.rail_to(p.y);
                    }
                    Some(Hit::Pin(i)) if self.renaming.is_none() => {
                        self.drag = Some(Drag::Pin { i, from: p, moved: false });
                    }
                    Some(Hit::FolderCard(i)) => {
                        if let Some((dir, _)) = self.folders.get(i) {
                            self.drag = Some(Drag::Card { path: dir.clone(), from: p, moved: false });
                        }
                    }
                    Some(Hit::Stage) if self.open.as_ref().is_some_and(|o| o.photo.is_some()) => {
                        let (ox, oy) = self.open.as_ref().and_then(|o| o.photo.as_ref()).map_or((0.0, 0.0), |ph| (ph.ox, ph.oy));
                        self.drag = Some(Drag::Pan { from: p, ox, oy, moved: false });
                        if clicks == 2 {
                            self.act(Hit::Stage, p, 2, cx);
                            self.pressed = None;
                        }
                    }
                    Some(Hit::Stage) if clicks == 2 => {
                        self.act(Hit::Stage, p, 2, cx);
                        self.pressed = None;
                    }
                    _ => {}
                }
                cx.repaint();
            }
            Event::MouseUp { p, button: Button::Left, .. } => {
                let drag = self.drag.take();
                cx.capture(false);
                let pressed = self.pressed.take();
                match drag {
                    Some(Drag::Seek) => {
                        if let Some(v) = self.open.as_mut().and_then(|o| o.video.as_mut())
                            && let Some(t) = v.seeking.take()
                            && let Some(pl) = &v.player
                        {
                            pl.seek(t);
                        }
                        cx.repaint();
                        return;
                    }
                    Some(Drag::Volume) => {
                        self.set.save();
                        return;
                    }
                    Some(Drag::Scroll { .. } | Drag::Rail) => {
                        cx.repaint();
                        return;
                    }
                    Some(Drag::Pan { moved: true, .. }) => return,
                    Some(Drag::Pin { i, moved: true, .. }) => {
                        let to = self.pin_slot(p.y);
                        settings::move_pin(&mut self.set.pins, i, to);
                        self.set.save();
                        cx.repaint();
                        return;
                    }
                    Some(Drag::Card { path, moved: true, .. }) => {
                        if p.x < SIDEBAR_W {
                            self.pin_folder(path, cx);
                        }
                        cx.repaint();
                        return;
                    }
                    _ => {}
                }
                let h = self.hits.at(p).cloned();
                if let Some(h) = h.filter(|h| Some(h) == pressed.as_ref()) {
                    // the double click of the stage was handled on its press
                    self.act(h, p, 1, cx);
                }
                cx.repaint();
            }
            Event::MouseDown { p, button: Button::Right, .. } => {
                if let Some(items) = self.context_menu(p) {
                    self.menu = Some(Menu { items, anchor: Rect { x: p.x, y: p.y, w: 1.0, h: 1.0 }, up: false });
                    cx.repaint();
                }
            }
            Event::MouseDown { button: Button::Back, .. } => {
                if self.open.is_some() {
                    self.close_viewer(cx);
                }
            }
            Event::Wheel { p, dy, mods, .. } => self.wheel(p, dy, mods, cx),
            Event::Key { vk, mods, .. } => self.key(vk, mods, cx),
            Event::Timer(TICK) => self.tick(cx),
            // (the next image knows the new size, and places the photo: `follow_stage`)
            Event::Resized | Event::Scale => cx.repaint(),
            Event::SystemTheme => {
                if self.set.theme == "system" {
                    let dark = crate::system_dark();
                    if dark != self.pal.dark {
                        self.pal = Pal::new(dark);
                        self.win.set_dark(dark);
                        cx.repaint();
                    }
                }
            }
            Event::Opened(text) => self.open_args(&text, cx),
            Event::EditChanged(text) if self.search_on => self.set_query(text, cx),
            Event::EditKey { vk, .. } if self.search_on => match vk {
                0x0D => self.search_enter(cx),
                0x1B => self.clear_search(cx),
                0x09 | 0x28 => self.leave_search(cx),
                _ => {}
            },
            Event::EditKey { vk, .. } => match vk {
                0x0D => self.end_rename(true, cx),
                0x1B => self.end_rename(false, cx),
                _ => {}
            },
            Event::EditBlur if self.search_on => self.leave_search(cx),
            Event::EditBlur => self.end_rename(true, cx),
            Event::Close | Event::EndSession => {
                self.leave_current();
                if let Some(p) = &self.scanning {
                    p.stop.store(true, Ordering::Relaxed);
                }
                self.set.save();
            }
            _ => {}
        }
    }

    fn drag_to(&mut self, d: Drag, p: Pt, cx: &mut Cx) {
        match d {
            Drag::Pan { from, ox, oy, moved } => {
                let st = self.stage();
                let scale = self.scale;
                let far = (p.x - from.x).abs() + (p.y - from.y).abs() > 3.0;
                if let Some(ph) = self.open.as_mut().and_then(|o| o.photo.as_mut())
                    && let Some((iw, ih)) = ph.dims()
                {
                    ph.ox = ox + p.x - from.x;
                    ph.oy = oy + p.y - from.y;
                    clamp_pan(ph, st, iw, ih, scale);
                }
                self.drag = Some(Drag::Pan { from, ox, oy, moved: moved || far });
                cx.repaint();
            }
            Drag::Seek => {
                let t = self.seek_time(p.x);
                if let Some(v) = self.open.as_mut().and_then(|o| o.video.as_mut()) {
                    v.seeking = Some(t);
                    if let Some(pl) = &v.player {
                        pl.seek_fast(t);
                    }
                }
                self.ask_preview(t);
                cx.repaint();
            }
            Drag::Volume => {
                if let Some(r) = self.hits.rect_of(|h| *h == Hit::Volume) {
                    let v = ((p.x - r.x - 8.0) / (r.w - 16.0)).clamp(0.0, 1.0);
                    self.set_volume(v, cx);
                }
            }
            Drag::Rail => {
                self.rail_to(p.y);
                cx.repaint();
            }
            Drag::Pin { i, from, moved } => {
                let moved = moved || (p.y - from.y).abs() > 4.0;
                self.drag = Some(Drag::Pin { i, from, moved });
                cx.repaint();
            }
            Drag::Card { path, from, moved } => {
                let moved = moved || (p.x - from.x).abs() + (p.y - from.y).abs() > 6.0;
                self.drag = Some(Drag::Card { path, from, moved });
                cx.repaint();
            }
            Drag::Scroll { from_y, scroll } => {
                let track = self.view_h.max(1.0);
                let k = self.content_h / track;
                self.scroll = (scroll + (p.y - from_y) * k).clamp(0.0, self.max_scroll());
                self.scroll_to = self.scroll;
                cx.repaint();
            }
        }
    }

    /// The time under `x` on the seek bar.
    pub fn seek_time(&self, x: f32) -> f64 {
        let Some(r) = self.hits.rect_of(|h| *h == Hit::Seek) else { return 0.0 };
        let dur = self.player().map_or(0.0, |p| p.duration());
        let k = ((x - r.x - 8.0) / (r.w - 16.0)).clamp(0.0, 1.0) as f64;
        k * dur
    }

    fn wheel(&mut self, p: Pt, dy: f32, mods: Mods, cx: &mut Cx) {
        if self.menu.is_some() || self.ask.is_some() || self.deleting.is_some() {
            return;
        }
        if self.open.is_some() && matches!(self.hits.at(p), Some(Hit::Strip(_))) {
            return self.step(if dy > 0.0 { -1 } else { 1 }, cx);
        }
        if let Some(o) = &self.open {
            if o.photo.is_some() {
                // the wheel and the touchpad's pinch (Ctrl + wheel) zoom where the pointer is
                let k = if mods.ctrl { 1.1f32.powf(dy) } else { 1.2f32.powf(dy) };
                self.zoom_at(k, p);
                cx.repaint();
            } else if o.video.is_some() {
                self.set_volume(self.set.volume + dy * 0.05, cx);
                self.last_move = Instant::now();
            }
            return;
        }
        if self.pins_area.contains(p) {
            self.pin_scroll -= dy * PIN_SCROLL;
            cx.repaint();
            return;
        }
        self.scroll_to = (self.scroll_to - dy * 140.0).clamp(0.0, self.max_scroll());
        cx.repaint();
    }

    fn key(&mut self, vk: u16, mods: Mods, cx: &mut Cx) {
        const LEFT: u16 = 0x25;
        const UP: u16 = 0x26;
        const RIGHT: u16 = 0x27;
        const DOWN: u16 = 0x28;
        if self.menu.is_some() && vk == 0x1B {
            self.menu = None;
            cx.repaint();
            cx.handled();
            return;
        }
        // the rotation question: Esc cancels, Enter takes the safe answer (Plume Media only), other keys wait
        if self.ask.is_some() {
            match vk {
                0x1B => self.ask_choose(0, cx),
                0x0D => self.ask_choose(1, cx),
                _ => {}
            }
            cx.handled();
            return;
        }
        if self.deleting.is_some() {
            match vk {
                0x1B => self.delete_answer(false, cx),
                0x0D => self.delete_answer(true, cx),
                _ => {}
            }
            cx.handled();
            return;
        }
        let Some(o) = &self.open else {
            if vk == 0x46 && mods.ctrl {
                self.open_search(cx);
                return cx.handled();
            }
            if vk == 0x1B && self.sel.is_empty() && self.searching() {
                self.clear_search(cx);
                return cx.handled();
            }
            if self.grid_key(vk, mods, cx) {
                cx.handled();
                return cx.repaint();
            }
            match vk {
                0x21 => self.scroll_to = (self.scroll_to - self.view_h * 0.9).max(0.0),
                0x22 => self.scroll_to = (self.scroll_to + self.view_h * 0.9).min(self.max_scroll()),
                0x24 => self.scroll_to = 0.0,
                0x23 => self.scroll_to = self.max_scroll(),
                UP => self.scroll_to = (self.scroll_to - 120.0).max(0.0),
                DOWN => self.scroll_to = (self.scroll_to + 120.0).min(self.max_scroll()),
                0x74 => self.rescan(),
                _ => return,
            }
            cx.handled();
            cx.repaint();
            return;
        };
        let video = o.video.is_some();
        cx.handled();
        match vk {
            0x1B => {
                if self.slideshow.is_some() {
                    self.slideshow = None;
                    self.set_fullscreen(false);
                } else if self.full.is_some() {
                    self.set_fullscreen(false);
                } else {
                    self.close_viewer(cx);
                }
            }
            0x7A | 0x46 => self.toggle_fullscreen(cx), // F11, F
            0x49 => self.act(Hit::Info, self.mouse, 1, cx),
            0x44 if mods.ctrl => self.act(Hit::Fav, self.mouse, 1, cx),
            0x43 if mods.ctrl => {
                let p = o.path().to_path_buf();
                self.copy_files(&[p], cx);
            }
            0x2E => self.act(Hit::Trash, self.mouse, 1, cx),
            0x21 => self.step(-1, cx),
            0x22 => self.step(1, cx),
            _ if video => match vk {
                0x20 | 0x4B => self.toggle_play(cx),
                LEFT => self.seek_by(if mods.shift { -30.0 } else { -5.0 }, cx),
                RIGHT => self.seek_by(if mods.shift { 30.0 } else { 5.0 }, cx),
                UP => self.set_volume(self.set.volume + 0.05, cx),
                DOWN => self.set_volume(self.set.volume - 0.05, cx),
                0x4D => self.toggle_mute(cx),
                0x43 => {
                    // (a video without subtitle files changes nothing: the setting stays for the next videos)
                    let next = self.video().filter(|v| !v.subs.is_empty()).map(|v| match v.sub {
                        None => Some(0),
                        Some(i) if i + 1 < v.subs.len() => Some(i + 1),
                        _ => None,
                    });
                    if let Some(n) = next {
                        self.choose_subs(n, cx);
                    }
                }
                0x47 => self.shift_subs(-SUB_STEP, cx), // G
                0x48 => self.shift_subs(SUB_STEP, cx),  // H
                0xDB => self.set_rate(self.video().map_or(1.0, |v| v.rate) - 0.25, cx),
                0xDD => self.set_rate(self.video().map_or(1.0, |v| v.rate) + 0.25, cx),
                0x24 => self.seek_by(-1e9, cx),
                _ => return,
            },
            LEFT => self.step(-1, cx),
            RIGHT | 0x20 => self.step(1, cx),
            0x24 => {
                let d = -(o.pos as i32);
                self.step(d, cx);
            }
            0x23 => {
                let d = (o.seq.len() - 1 - o.pos) as i32;
                self.step(d, cx);
            }
            0xBB | 0x6B => self.zoom_at_center(1.25),
            0xBD | 0x6D => self.zoom_at_center(0.8),
            0x30 | 0x60 => self.zoom_to(None),
            0x31 | 0x61 => self.zoom_to(Some(1.0)),
            0x52 => self.rotate(!mods.shift, cx),
            0x4C => self.rotate(false, cx),
            0x53 => self.act(Hit::Slideshow, self.mouse, 1, cx),
            0x54 => self.act(Hit::StripToggle, self.mouse, 1, cx),
            _ => return,
        }
        cx.repaint();
    }

    pub fn animating(&self) -> bool {
        // (a page still gliding when a photo opened over it waits for its return: only the page itself moves on)
        if self.open.is_none() && (self.scroll - self.scroll_to).abs() > 0.5 {
            return true;
        }
        if let Some(o) = &self.open {
            if let Some(ph) = &o.photo {
                return ph.dec.as_ref().is_some_and(|d| d.frames.len() > 1);
            }
            if let Some(p) = o.video.as_ref().filter(|v| v.error.is_none()).and_then(|v| v.player.as_ref()) {
                return !(p.paused() || p.ended()) || !o.video.as_ref().is_some_and(|v| v.loaded) || o.video.as_ref().is_some_and(|v| v.frames == 0);
            }
        }
        false
    }
}

/// Where a film goes when moved by `d` seconds: a tenth of a second is left to see at its end (0: a length not known).
fn moved_to(pos: f64, d: f64, dur: f64) -> f64 {
    (pos + d).clamp(0.0, if dur > 0.0 { (dur - 0.1).max(0.0) } else { f64::MAX })
}

/// How long the window waits for a list of files before it goes on without it: enough for any folder of this PC.
const SOON: Duration = Duration::from_millis(150);

/// What `work` gives, on a thread of its own, when it comes within `wait`. None: it takes longer, and `late` gets it.
fn soon<T: Send + 'static>(wait: Duration, work: impl FnOnce() -> T + Send + 'static, late: impl FnOnce(T) + Send + 'static) -> Option<T> {
    // (nothing stays in this channel: what is given is taken here, or comes back to be given to `late`)
    let (tx, rx) = mpsc::sync_channel(0);
    std::thread::spawn(move || {
        if let Err(mpsc::SendError(t)) = tx.send(work()) {
            late(t);
        }
    });
    rx.recv_timeout(wait).ok()
}

/// The files of a folder and the place of `path` among them (first, when it is not of the list).
fn among(mut seq: Vec<PathBuf>, path: &Path) -> (Vec<PathBuf>, usize) {
    let n = library::norm(path);
    let pos = seq.iter().position(|p| library::norm(p) == n).unwrap_or_else(|| {
        seq.insert(0, path.to_path_buf());
        0
    });
    (seq, pos)
}

/// Keeps the picture on the stage: centered when smaller, edges never past the stage's when larger.
pub fn clamp_pan(ph: &mut Photo, st: Rect, iw: f32, ih: f32, scale: f32) {
    let (dw, dh) = (iw * ph.zoom / scale, ih * ph.zoom / scale);
    let mx = ((dw - st.w) / 2.0).max(0.0);
    let my = ((dh - st.h) / 2.0).max(0.0);
    ph.ox = ph.ox.clamp(-mx, mx);
    ph.oy = ph.oy.clamp(-my, my);
}

/// The size in pixels of the screen the window is on.
pub fn monitor_size(hwnd: windows::Win32::Foundation::HWND) -> (u32, u32) {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
    unsafe {
        let mon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(mon, &mut mi).as_bool() {
            let r = mi.rcMonitor;
            return ((r.right - r.left).max(1) as u32, (r.bottom - r.top).max(1) as u32);
        }
    }
    (2560, 1440)
}

/// A frame asked for above the seek bar: the video, the time, and which opening of a video it is for.
type Preview = (PathBuf, f64, u64);

/// A thread that reads frames for the seek bar's preview: only the newest request counts. None: the video was closed, its
/// file is let go.
fn preview_thread(s: plume_ui::Sender) -> mpsc::Sender<Option<Preview>> {
    let (tx, rx) = mpsc::channel::<Option<Preview>>();
    std::thread::spawn(move || {
        com_mta();
        let mut open: Option<(PathBuf, video::Frames)> = None;
        while let Ok(mut job) = rx.recv() {
            while let Ok(j) = rx.try_recv() {
                job = j;
            }
            let Some((path, t, vgen)) = job else {
                open = None;
                continue;
            };
            if open.as_ref().is_none_or(|(p, _)| *p != path) {
                open = video::Frames::open(&path).map(|f| (path.clone(), f));
            }
            let Some((_, f)) = &open else { continue };
            if let Some(px) = f.at(t, 320) {
                post(&s, move |app, cx| {
                    if let Some(v) = app.open.as_mut().and_then(|o| o.video.as_mut()).filter(|v| v.vgen == vgen) {
                        v.preview = Some((t, px));
                        v.preview_bmp = None;
                        cx.repaint();
                    }
                });
            }
        }
    });
    tx
}

/// How much the subtitles are moved at a time, in seconds.
const SUB_STEP: f64 = 0.5;

/// The subtitle files of a video, the one shown, and what it says.
type Subtitles = (Vec<PathBuf>, Option<usize>, Vec<Cue>);

/// Those found beside a video; the one shown first is read when they are wanted (`on`).
fn subtitles(video: &Path, on: bool) -> Subtitles {
    let subs = srt::find(video);
    let sub = (on && !subs.is_empty()).then(|| default_subs(video, &subs));
    let cues = sub.map(|i| srt::load(&subs[i])).unwrap_or_default();
    (subs, sub, cues)
}

/// The subtitles shown first: those in the interface's language, else the plain "<name>.srt", else the first.
fn default_subs(video: &Path, subs: &[PathBuf]) -> usize {
    let lang = plume_ui::lang::current().code();
    let label = |s: &PathBuf| srt::label(video, s).to_lowercase();
    subs.iter().position(|s| label(s).split(['-', '_']).next() == Some(lang)).or_else(|| subs.iter().position(|s| label(s).is_empty())).unwrap_or(0)
}

pub fn show_in_explorer(path: &Path) {
    plume_ui::folder::show(path);
}

/// Splits a command line the way Windows does for simple quoted paths.
pub fn split_args(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut cur = String::new();
    let mut quoted = false;
    for ch in s.chars() {
        match ch {
            '"' => quoted = !quoted,
            ' ' | '\t' if !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

impl Handler for App {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        self.frames += 1;
        self.paint_all(c, cx);
        self.hold_screen();
        if self.animating() {
            cx.animate = true;
        }
    }

    fn event(&mut self, ev: Event, cx: &mut Cx) {
        self.handle(ev, cx);
        self.hold_screen();
        if self.animating() || self.toast.is_some() {
            cx.repaint();
        }
    }

    fn area(&self, p: Pt) -> Area {
        if self.full.is_some() {
            // no edge to resize in full screen
            return if p.y < 6.0 { Area::Control } else { Area::Client };
        }
        match self.hits.at(p) {
            Some(Hit::Max) => Area::MaxButton,
            Some(Hit::Min | Hit::Close) => Area::Control,
            Some(Hit::Stage) => Area::Client,
            Some(_) => Area::Client,
            None if p.y < TOP_H - 6.0 => Area::Caption,
            None => Area::Client,
        }
    }

    fn cursor(&self, p: Pt) -> Cursor {
        match self.hits.at(p) {
            Some(Hit::Min | Hit::Max | Hit::Close | Hit::Stage | Hit::Panel | Hit::Controls) | None => Cursor::Arrow,
            Some(Hit::Scrollbar) => Cursor::Arrow,
            Some(_) => Cursor::Hand,
        }
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args() {
        assert_eq!(split_args(r#""C:\a b\c.jpg" x"#), vec![r"C:\a b\c.jpg".to_string(), "x".to_string()]);
    }

    #[test]
    fn a_film_of_any_length_is_moved() {
        for (pos, d, dur, want) in [
            (0.02, -5.0, 0.033, 0.0),
            (0.02, 5.0, 0.033, 0.0),
            (0.02, -1e9, 0.033, 0.0),
            (0.05, 5.0, 0.1, 0.0),
            (4.0, 5.0, 10.0, 9.0),
            (8.0, 5.0, 10.0, 9.9),
            (8.0, -1e9, 10.0, 0.0),
            // a length not known yet
            (8.0, 5.0, 0.0, 13.0),
        ] {
            assert_eq!(moved_to(pos, d, dur), want, "{pos} {d:+} of {dur}");
        }
    }

    #[test]
    fn what_takes_long_comes_later() {
        let (tx, rx) = mpsc::channel();
        let late = tx.clone();
        assert_eq!(soon(Duration::from_secs(20), || 1, move |n| late.send(n).unwrap()), Some(1));
        let (go, wait) = mpsc::channel::<()>();
        let slow = move || {
            let _ = wait.recv();
            2
        };
        assert_eq!(soon(Duration::from_millis(20), slow, move |n| tx.send(n).unwrap()), None);
        go.send(()).unwrap();
        // given once, to the one or to the other
        assert_eq!(rx.recv_timeout(Duration::from_secs(20)), Ok(2));
        assert!(rx.recv_timeout(Duration::from_secs(20)).is_err());
    }

    #[test]
    fn a_file_has_its_place_in_its_folder() {
        let v = |s: &[&str]| s.iter().map(PathBuf::from).collect::<Vec<_>>();
        assert_eq!(among(v(&[r"C:\p\a.jpg", r"C:\p\B.jpg"]), Path::new(r"c:\p\b.jpg")), (v(&[r"C:\p\a.jpg", r"C:\p\B.jpg"]), 1));
        // not of the list (another extension), or no list yet
        assert_eq!(among(v(&[r"C:\p\a.jpg"]), Path::new(r"C:\p\c.xyz")), (v(&[r"C:\p\c.xyz", r"C:\p\a.jpg"]), 0));
        assert_eq!(among(vec![], Path::new(r"C:\p\c.jpg")), (v(&[r"C:\p\c.jpg"]), 0));
    }

    #[test]
    fn a_turn_written_is_counted_once() {
        let dec = |full| Some(Arc::new(Decoded { frames: vec![], delays: vec![], full_w: 4, full_h: 2, full }));
        let mut ph = Photo::new(1);
        assert_eq!(ph.brings(false, 0), Some(0));
        (ph.dec, ph.written) = (dec(true), 1);
        // read before the turn was in the file: what shows, at full size, is better
        assert_eq!(ph.brings(false, 0), None);
        assert_eq!(ph.brings(false, 1), Some(1));
        // the full size came first, with the turn: the smaller picture of the same file neither replaces it nor turns it again
        ph.written = 0;
        assert_eq!(ph.brings(false, 1), None);
        assert_eq!(ph.brings(true, 1), Some(0));
        ph.dec = dec(false);
        assert_eq!(ph.brings(false, 1), Some(0));
        // another picture in the file
        (ph.dec, ph.changed) = (dec(true), true);
        assert_eq!(ph.brings(false, 0), Some(0));
    }

    #[test]
    fn pan_stays_inside() {
        let mut ph = Photo::new(0);
        ph.dec = Some(Arc::new(Decoded { frames: vec![Px { w: 4, h: 4, data: vec![0; 64] }], delays: vec![], full_w: 2000, full_h: 1000, full: false }));
        ph.zoom = 1.0;
        ph.ox = 5000.0;
        ph.oy = -5000.0;
        clamp_pan(&mut ph, Rect { x: 0.0, y: 0.0, w: 1000.0, h: 800.0 }, 2000.0, 1000.0, 1.0);
        assert_eq!(ph.ox, 500.0);
        assert_eq!(ph.oy, -100.0);
        ph.turns = 1;
        assert_eq!(ph.dims(), Some((1000.0, 2000.0)));
    }
}
