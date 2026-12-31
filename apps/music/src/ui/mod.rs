//! Plume Music's window. Everything is drawn by hand (Direct2D): a sidebar (library and playlists), the page in the
//! middle, the player bar at the bottom, a side panel (lyrics or queue) and the full-window "Now playing" with its
//! animated background. Network, decoding and covers run on other threads and report here.

pub mod account;
pub mod accounts;
pub mod anim;
mod artist;
pub mod calendar;
mod clips;
pub mod community;
mod covers;
mod cross;
mod devices;
pub mod draw;
mod eq_view;
mod folders;
pub mod foryou;
pub mod homemix;
pub mod jam;
mod keep;
mod liquid;
mod lyrics;
pub mod mini;
mod now;
mod order;
pub mod overlay;
mod paint;
pub mod phone;
pub mod phone_tray;
mod player;
mod queue;
pub mod recap;
mod recap_card;
mod settings_view;
pub mod smart;
pub mod song;
pub mod stage;
pub mod tags;
mod views;
mod viz;
mod wait;
pub mod wave;

use crate::{
    art,
    audio::{Engine, Note, Status},
    i18n::tr,
    library::{Library, Track},
    lyrics::Answer,
    order::Sort,
    settings::Settings,
    viz::Viz,
    yt,
};
use plume_ui::{Area, Button, Canvas, Color, Cursor, Cx, Event, Gfx, Handler, Hits, Mods, PaintCx, Pt, Rect, Theme, Window, parts, rect};
use std::{
    any::Any,
    collections::{BTreeSet, HashMap, HashSet},
    rc::Rc,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use windows::Win32::Graphics::Imaging::IWICImagingFactory;

pub const TICK: usize = 1;
pub const ANIM: usize = 2;
pub const TYPED: usize = 3;
pub const JAM: usize = 4;
/// The sidebar, as in every Plume app.
pub const SIDEBAR_W: f32 = plume_ui::parts::SIDEBAR_W;
pub const SIDEBAR_SMALL: f32 = 76.0;
pub const PLAYER_H: f32 = 92.0;
pub const TOP_H: f32 = 64.0;
/// The side panel (lyrics, queue, Jam) is this wide at the least, and takes this much of a wide window at most.
pub const PANEL_W: f32 = 340.0;
pub const PANEL_MAX: f32 = 440.0;
pub const ROW_H: f32 = 58.0;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum View {
    Home,
    Search,
    Songs,
    Albums,
    Artists,
    Liked,
    Downloads,
    Playlist(String),
    /// Album key (artist \1 album).
    Album(String),
    /// An artist: its name, or "name \u{1} page id" (ui/artist.rs).
    Artist(String),
    /// An album of YouTube Music, by its page id ("MPREb_…").
    Release(String),
    Settings,
    /// A mix made for the person ("For you" on the Search page), by its id.
    Made(String),
    /// What the person listened to (ui/recap.rs).
    Recap,
    /// Other services, files brought, songs being found (ui/accounts.rs).
    Accounts,
    /// The Plume account (ui/account.rs).
    Account,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Lyrics,
    Queue,
    Jam,
}

#[derive(Clone, Debug, PartialEq)]
pub enum CardKind {
    Playlist(String),
    Album(String),
    Artist(String),
    /// An album of YouTube Music (its page id).
    Release(String),
    /// A song's radio ("Made for you").
    Mix(String),
    Liked,
    Track(String),
    /// A mix of "For you" (its id).
    Made(String),
    /// An album saved in another service (its title, its artist): its page is looked for when it is opened.
    Saved(String, String),
}

#[derive(Clone, Debug)]
pub struct Card {
    pub kind: CardKind,
    pub title: String,
    pub sub: String,
    pub cover: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    Min,
    Max,
    Close,
    Back,
    Forward,
    SearchBox,
    Suggestion(usize),
    Recent(usize),
    Nav(View),
    NavPlaylist(String),
    NewPlaylist,
    ImportOpen,
    SidebarToggle,
    Row(usize),
    RowPlay(usize),
    RowLike(usize),
    RowMore(usize),
    RowDownload(usize),
    Card(usize),
    CardPlay(usize),
    PlayAll,
    ShuffleAll,
    DownloadAll,
    HeaderMore,
    /// A list of songs: the field that finds in it, its cross, how it is sorted (the list of ways, a column's title).
    Find,
    FindClear,
    SortBy,
    SortCol(Sort),
    // player bar
    PlayPause,
    Next,
    Prev,
    Shuffle,
    Repeat,
    Seek,
    Volume,
    Mute,
    LikeNow,
    LyricsBtn,
    QueueBtn,
    NowOpen,
    /// The mini player, opened or closed.
    Mini,
    NowClose,
    NowTab(Panel),
    NowTitle,
    /// The big cover (a click goes back).
    NowCover,
    NowBackground,
    /// The stage (the video and the words alone) on and off, and its two ways of showing the words.
    Stage,
    StageStyle,
    /// The Jam's button, its panel's buttons, and the people in it.
    JamBtn,
    Jam(&'static str),
    JamPerson(usize),
    LyricLine(usize),
    LyricsMore,
    /// A button of the lyrics ("again", "others", "import", "hide", "auto", "earlier", "later").
    Lyrics(&'static str),
    /// One of the lyrics to choose from.
    LyricsPick(usize),
    QueueRow(usize),
    QueueRemove(usize),
    QueueClear,
    Timer,
    /// "Play on": where the sound goes.
    Outputs,
    // menus and dialogs
    MenuItem(usize),
    /// The message at the bottom: its "Undo".
    ToastUndo,
    ModalOk,
    ModalCancel,
    ModalField,
    Toast,
    // settings
    Choice(&'static str, usize),
    Toggle(&'static str),
    Slider(&'static str),
    EqBand(usize),
    Preset(usize),
    /// A group of the settings (the row at the top of the page goes there).
    Group(usize),
    Action(&'static str),
    /// "For you": "refresh", "save" (a mix as a playlist), "switch" (its setting).
    ForYou(&'static str),
    /// The share dialog's fields ("desc", "by").
    Share(&'static str),
    /// The song info dialog: a field, "pick" or "remove" (its picture).
    Tags(&'static str),
    /// Smart playlists: their dialog, and the way to it (ui/smart.rs).
    Smart(smart::On),
    /// The Recap: a period ("month", "year", "all"), "save", "show", "on"; its setting: "history", "erase".
    Recap(&'static str),
    /// A day of the listening calendar (days since 1970).
    Day(i64),
    FolderRemove(usize),
    Scrollbar,
    /// An artist's name (a link): the name, and the song it is on (or its page id).
    ArtistLink(String, String),
    /// "Show all" of a long list of an artist's page.
    More(&'static str),
    ArtistRetry,
    /// The page of the accounts (ui/accounts.rs).
    Acc(accounts::On),
    /// The Plume account.
    Me(account::On),
    /// Behind a dialog: clicks stop there.
    Nothing,
}

/// What a drag holds.
#[derive(Clone, Debug, PartialEq)]
pub enum Drag {
    Seek(f32),
    Volume,
    Slider(&'static str),
    EqBand(usize),
    Scrollbar(f32, f32),
    /// Songs of a playlist (their rows), and where the pointer is.
    Rows(Vec<usize>, Pt),
    /// A song of the queue (its place when the drag began), where the pointer is, and the song's key (the queue may
    /// change during the drag).
    Queue(usize, Pt, String),
}

#[derive(Clone, Debug)]
pub enum MenuAct {
    PlayNext(String),
    AddQueue(String),
    AddTo(String, String),
    /// The song's menu again, with the playlists from this one on, where it was opened (too many for one menu).
    MorePlaylists(String, usize, f32, f32),
    NewPlaylistWith(String),
    Like(String),
    Download(String),
    GoAlbum(String),
    GoArtist(String),
    /// An artist of a song by several: its name and the song.
    GoArtistNamed(String, String),
    Radio(String),
    /// A song of the queue: to play next, out of the queue (its place when the menu opened, and its key: the queue
    /// may change while the menu is open).
    QueueNext(usize, String),
    QueueRemove(usize, String),
    RemoveFrom(String, usize),
    ShowFile(String),
    /// "Song details" (its key).
    Details(String),
    /// "Edit song info", of one or several songs.
    EditTags(Vec<String>),
    /// "Save as a playlist file…" (a playlist's id).
    Export(String),
    CopyLink(String),
    Rename(String),
    /// A smart playlist: its rules; an ordinary playlist from now on; a choice of a list of its dialog.
    SmartEdit(String),
    SmartKeep(String),
    Smart(smart::Pick),
    DeletePlaylist(String),
    DownloadPlaylist(String),
    Sleep(u32),
    SleepEnd,
    SleepOff,
    /// How the list of songs on screen is sorted, and whether it is the way in use (ticked).
    Sort(Sort, bool),
    /// Songs of a playlist (their rows) to its top, or its bottom.
    MoveEnd(String, Vec<usize>, bool),
    RemoveMany(String, Vec<usize>),
    QueueMany(Vec<String>),
    Lyrics(&'static str),
    Background(&'static str),
    /// The language of the interface ("system", or a code of `plume_ui::lang::ALL`).
    Lang(&'static str),
    /// The host's: give the role, remove someone (a person's id).
    JamHost(String),
    JamKick(String),
    /// "Share on Plume Music" (a playlist's id).
    Share(String),
    /// "Play on": an output (None: "Like Windows"), and whether it is the one in use (ticked).
    Output(Option<String>, bool),
    /// A paired Bluetooth audio device to connect (its endpoint id, its name).
    BtConnect(String, String),
    /// Windows' Bluetooth settings (after a connection that did not work), Windows' panel for other devices.
    BtSettings,
    OtherDevices,
    Header,
}

pub struct Menu {
    pub x: f32,
    pub y: f32,
    pub items: Vec<(String, MenuAct)>,
}

#[derive(Clone, Debug)]
pub enum Modal {
    Import {
        stage: ImportStage,
    },
    NewPlaylist {
        with: Option<String>,
    },
    Rename(String),
    /// "Delete playlist": asked first (its id).
    DeletePlaylist(String),
    Tools,
    /// "Other lyrics…".
    Lyrics,
    Jam(jam::Ask),
    /// "Share on Plume Music".
    Share(community::ShareAsk),
    /// "Edit song info".
    Tags(tags::TagAsk),
    /// "Song details".
    Song(Box<song::Card>),
    /// The rules of a smart playlist.
    Smart(smart::Ask),
}

#[derive(Clone, Debug, PartialEq)]
pub enum ImportStage {
    Link,
    Reading,
    /// A long Spotify playlist's public page, read in a hidden page: `done` songs of `total`.
    Scrolling {
        done: usize,
        total: usize,
    },
    Matching {
        done: usize,
        total: usize,
        name: String,
    },
    /// `missing`: the songs not found ("Title — Artist"); `capped`: a Spotify link whose songs could not all be read
    /// (the result then says how to copy the rest); `again`: the
    /// playlist was already here, and this many songs are new in it; `listed`: the songs the link gave, `declared`:
    /// how many the service says the list has.
    Done {
        playlist: String,
        found: usize,
        missing: Vec<String>,
        capped: bool,
        again: Option<usize>,
        listed: usize,
        declared: Option<usize>,
    },
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Dl {
    Queued,
    Running,
    Done,
    Failed(String),
}

/// Colors of Plume Music (dark like a stage, or light).
/// The colours of the window: plume-ui's theme (the same as every Plume app) with Plume Music's accent.
#[derive(Clone)]
pub struct Pal {
    /// What the shared controls are drawn with (`Canvas::skin`).
    pub skin: Theme,
    pub dark: bool,
    pub bg: Color,
    pub side: Color,
    /// Dialogs, menus, toasts (opaque).
    pub solid: Color,
    pub solid2: Color,
    pub fill: Color,
    pub fill2: Color,
    pub line: Color,
    pub ring: Color,
    pub t1: Color,
    pub t2: Color,
    pub t3: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub bar: Color,
}

impl Pal {
    pub fn new(dark: bool, accent: Color) -> Pal {
        let t = plume_ui::Theme::new(dark, Some(accent));
        Pal {
            dark,
            bg: t.bg,
            side: t.bg2,
            solid: t.solid,
            solid2: t.solid2,
            fill: t.fill,
            fill2: t.fill2,
            line: t.sep,
            ring: t.ring,
            t1: t.t1,
            t2: t.t2,
            t3: t.t3,
            accent,
            on_accent: parts::ink_on(accent),
            bar: if dark { t.bg2 } else { t.solid },
            skin: t,
        }
    }

    /// Another accent: the palette's and the controls'.
    fn set_accent(&mut self, a: Color) {
        self.accent = a;
        self.on_accent = parts::ink_on(a);
        self.skin.accent = a;
    }

    /// The controls over the picture of "Now playing": white, whatever the theme.
    pub fn over() -> Theme {
        let white = Color::hex(0xffffff);
        Theme {
            accent: white,
            fill: white.fade(0.14),
            fill2: white.fade(0.24),
            hover: white.fade(0.09),
            t2: white.fade(0.72),
            t3: white.fade(0.6),
            ..Theme::dark()
        }
    }
}

pub fn accent_named(name: &str, dark: bool) -> Color {
    let hex = match (name, dark) {
        ("teal", _) => 0x14b8a6,
        ("blue", _) => 0x3b82f6,
        ("green", _) => 0x22c55e,
        ("orange", _) => 0xf97316,
        ("violet", _) => 0x8b5cf6,
        (_, true) => 0xfb3e6e,
        (_, false) => 0xe11d48,
    };
    let own = Color::hex(hex);
    // the rose is Plume Music's default: the colour chosen in Plume Suite (Appearance) replaces it
    match name {
        "teal" | "blue" | "green" | "orange" | "violet" | "cover" => own,
        _ => plume_ui::look::accent(Some(own)).unwrap_or(own),
    }
}

/// A few background jobs at a time (covers, lyrics, searches), so a page full of covers does not open 200 threads.
type Job = Box<dyn FnOnce() + Send>;

pub struct Pool {
    busy: Arc<AtomicUsize>,
    waiting: Arc<Mutex<Vec<Job>>>,
}

impl Pool {
    fn new() -> Pool {
        Pool { busy: Arc::new(AtomicUsize::new(0)), waiting: Arc::new(Mutex::new(Vec::new())) }
    }
    pub fn run(&self, f: impl FnOnce() + Send + 'static) {
        self.waiting.lock().unwrap().push(Box::new(f));
        if self.busy.load(Ordering::SeqCst) < 6 {
            let (busy, waiting) = (self.busy.clone(), self.waiting.clone());
            busy.fetch_add(1, Ordering::SeqCst);
            std::thread::spawn(move || {
                unsafe {
                    let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
                }
                loop {
                    // newest first: what was just scrolled into view
                    let job = waiting.lock().unwrap().pop();
                    match job {
                        Some(j) => j(),
                        None => break,
                    }
                }
                busy.fetch_sub(1, Ordering::SeqCst);
            });
        }
    }
}

/// The main window at the start of a movement, as a picture, and what answers clicks in it.
pub struct Snap {
    pub bmp: windows::Win32::Graphics::Direct2D::ID2D1Bitmap,
    pub hits: Vec<(Rect, Hit)>,
    pub size: (f32, f32),
}

/// `App::lib_stamp`: songs, playlists, what the playlists hold (in order), liked songs.
pub(crate) type LibStamp = (usize, usize, u64, usize);

pub struct App {
    pub win: Window,
    /// Kept alive with the window (Direct2D and DirectWrite factories).
    #[allow(dead_code)]
    pub gfx: Rc<Gfx>,
    pub wic: IWICImagingFactory,
    pub pal: Pal,
    pub lib: Library,
    pub set: Settings,
    pub engine: Engine,
    pub st: Status,
    pub pool: Pool,
    // the player
    pub queue: Vec<String>,
    pub qpos: usize,
    pub unshuffled: Option<Vec<String>>,
    pub context: String,
    /// The playlist this queue plays (its new order is followed).
    pub queue_from: Option<String>,
    pub next_id: u64,
    pub cur: Option<(u64, String)>,
    pub prepared: Option<(u64, String)>,
    pub load_gen: u64,
    pub loading: Option<String>,
    /// Where the song being loaded starts (seconds).
    pub start_pos: f64,
    /// The song ready to go on when Play is pressed, and its place (last time's; a song stopped while the network was away).
    pub resume: Option<(String, f64)>,
    /// The queue was heard to its end: nothing is loaded in the engine any more.
    pub queue_over: bool,
    pub trouble: wait::Trouble,
    /// The files opened last from outside, when they just were.
    opened: Option<Opened>,
    pub sleep_at: Option<Instant>,
    pub sleep_end_of_song: bool,
    // pages
    pub view: View,
    pub back: Vec<View>,
    pub fwd: Vec<View>,
    /// Where each page of `back` and `fwd` was scrolled.
    pub back_y: Vec<f32>,
    pub fwd_y: Vec<f32>,
    /// Artists' pages and albums of YouTube Music (ui/artist.rs).
    pub artists: artist::Artists,
    /// The queue's list: scrolled, picked, dragged (ui/queue.rs).
    pub qs: queue::QueueUi,
    /// The item of the open menu chosen by the keyboard.
    pub menu_sel: Option<usize>,
    /// "Play on" (ui/devices.rs).
    pub outs: devices::Outputs,
    /// A song asked for from a search: its radio is on its way (the load, the song, what follows if it fails).
    pub radio_wait: Option<(u64, String, Vec<String>)>,
    pub scroll: f32,
    pub scroll_to: f32,
    pub content_h: f32,
    pub view_h: f32,
    /// The songs of the page as they are shown: found by the page's field, sorted (ui/order.rs `arrange_rows`).
    pub rows: Vec<String>,
    /// The same page's songs all, in the list's own order; where each row is in it; how the rows were made.
    pub rows_all: Vec<String>,
    pub rows_at: Vec<usize>,
    rows_how: Option<(String, Sort)>,
    /// What the page's field looks for, and where that field is drawn.
    pub find: String,
    pub find_rect: Option<Rect>,
    pub rows_for: Option<View>,
    /// The day the smart playlists were last filled for (days since 1970: "in the last 30 days" moves with it).
    pub smart_day: u64,
    /// The library's `lib_stamp` when the rows were made: they are made again when it changes (before, at every image
    /// while a change was not saved yet, up to 5 s after each song started: a look at the disk for each song).
    rows_stamp: LibStamp,
    /// The page's songs: their total length and whether all are on this PC. Counted again when the songs are (before,
    /// every 2 s: a look at the disk for each song, a stop of a big library's page).
    pub rows_sum: Option<(f64, bool)>,
    /// The albums and artists of the library as the pages show them (views.rs).
    shelf: views::Shelf,
    pub cards: Vec<Card>,
    pub hits: Hits<Hit>,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
    pub drag: Option<Drag>,
    /// The row in hand, the others selected with it, and the far end of a Shift selection.
    pub sel: Option<usize>,
    pub sel_end: usize,
    pub picked: BTreeSet<usize>,
    pub press_at: Option<Pt>,
    pub press_mods: Mods,
    /// Where the rows of the page are: first row, how many, and their top in the page.
    pub row_tops: Vec<(usize, usize, f32)>,
    /// The playlist as it was when the drag began, and the time of its last scroll.
    pub drag_list: Vec<String>,
    pub drag_tick: Instant,
    /// The row where Tab stops was drawn in this image (one for the page).
    pub row_stop: bool,
    /// What Ctrl+Z can undo, the latest last: moves, songs taken out of a playlist or of the queue.
    pub undos: Vec<order::Undo>,
    // search
    pub query: String,
    pub results: Vec<String>,
    pub local_results: Vec<String>,
    /// The songs that never came out among the videos found, and whether they come before the songs (asked for).
    pub loose: Vec<String>,
    pub loose_first: bool,
    pub suggestions: Vec<String>,
    pub searching: bool,
    pub search_gen: u64,
    pub search_error: Option<String>,
    pub edit_for: Option<&'static str>,
    pub edit_shown: Option<&'static str>,
    pub search_rect: Option<Rect>,
    // overlays
    pub now_open: bool,
    /// Full screen (F11, on "Now playing"): the window as it was before.
    pub full: Option<now::Full>,
    /// How far "Now playing" is open, and how far its panel is.
    pub now_p: anim::Spring,
    pub side_p: anim::Spring,
    pub now_art: now::NowArt,
    /// Since when nothing moves in it.
    pub now_still: Instant,
    pub now_cover_rect: Option<Rect>,
    pub snap: Option<Snap>,
    /// The panel chosen in it, and the one drawn (the last one, while it goes away).
    pub now_panel: Option<Panel>,
    pub now_tab: Panel,
    pub over_now: bool,
    pub panel: Option<Panel>,
    pub menu: Option<Menu>,
    pub modal: Option<Modal>,
    pub modal_text: String,
    pub toast: Option<(String, Instant)>,
    /// The message has an "Undo".
    pub toast_undo: bool,
    /// The groups of the settings page as drawn last: their titles and their tops in the page.
    pub groups: Vec<(&'static str, f32)>,
    // lyrics
    pub lyrics: Option<(String, Answer)>,
    pub lyrics_loading: Option<String>,
    /// The song whose word times were asked for (once per song and session).
    pub words_asked: Option<String>,
    pub lyric_y: f32,
    pub lyr_gen: u64,
    pub lyr_layout: Option<lyrics::Layout>,
    /// The lyrics translated under their lines (asked by the person, for one song).
    pub translated: Option<lyrics::Translated>,
    /// Where they are drawn, when, and when the wheel last moved them.
    pub lyr_rect: Rect,
    pub lyr_at: Instant,
    pub lyr_manual: Option<Instant>,
    /// The line the keyboard is on.
    pub lyr_sel: Option<usize>,
    pub others: Option<lyrics::Others>,
    // the visualizer
    pub viz: Viz,
    pub viz_res: Option<viz::Res>,
    /// The shape of the song in the seek bar.
    pub waves: wave::Waves,
    /// The shape drawn in "Song details", and the listening calendar.
    pub song_masks: wave::Masks,
    pub calendar: calendar::Calendar,
    /// The mini player's window, while it is open.
    pub mini: Option<Window>,
    pub motion_viz: viz::Motion,
    /// The lyrics over games (its window is made at the first tick).
    pub overlay: Option<overlay::Overlay>,
    overlay_tried: bool,
    /// The covers prepared for "Now playing", the latest last, and those on their way.
    pub arts: HashMap<String, Rc<art::Prepared>>,
    pub arts_order: Vec<String>,
    pub arts_pending: HashSet<String>,
    /// Minimised, or wholly behind another window: nothing is animated.
    pub hidden: bool,
    /// Windows says "fewer animations".
    pub win_reduce: bool,
    /// The timer of the animations, when it runs, and its beat (ms).
    pub anim_on: bool,
    pub anim_ms: u32,
    /// The liquid glass (pointer light, springs), when it is on.
    pub liquid: liquid::Liquid,
    /// Images drawn; and, while something travels, (seconds since the last one, seconds to draw it).
    pub paints: u64,
    pub paint_at: Instant,
    pub frames: Vec<(f32, f32)>,
    pub queue_dirty: bool,
    /// Off in tests: their window is always behind others.
    pub cover_check: bool,
    // pictures
    pub covers_pending: HashSet<String>,
    /// Covers asked for that have no picture in this session (not asked again) or could not come (asked again later, when
    /// something is drawn): nothing redrawn for them (before, each answer repainted the window, whose paint asked again: a loop of 30 to 120 images a
    /// second while such a song was on screen).
    pub covers_missing: art::Missing,
    pub palettes: HashMap<u64, Vec<Color>>,
    /// How much of each cover is near black (`art::palette`), by `art::key`.
    pub darks: HashMap<u64, f32>,
    /// The covers the graphics card holds.
    pub covers: covers::Covers,
    /// Since when nobody sees the window, and whether its pictures were given back since.
    away: Option<Instant>,
    put_away: bool,
    pub motion: Option<(String, art::Motion)>,
    pub motion_loading: Option<String>,
    pub motion_last: Option<u64>,
    pub gif: Option<art::Gif>,
    pub gif_due: Instant,
    pub gif_frame: u64,
    pub gif_failed: bool,
    pub t0: Instant,
    pub downloads: HashMap<String, Dl>,
    pub dl_running: usize,
    pub tools_busy: bool,
    /// The import under way: set to stop it (its songs found so far are kept).
    pub import_stop: Option<Arc<AtomicBool>>,
    /// yt-dlp is missing and comes by itself: when it is asked for again (None: not to be, a test).
    pub tools_auto: Option<Instant>,
    /// The song that waits for yt-dlp to arrive (its place in the queue).
    pub tools_then: Option<usize>,
    pub scanning: bool,
    /// The folders changed while they were scanned.
    scan_again: bool,
    watcher: Option<crate::watch::Watcher>,
    /// Changes of the folders being read now (a file gone may be in one of them, at its new place).
    folder_reads: Arc<AtomicUsize>,
    /// The playlist file being read, by number (an older answer is not listened to).
    list_import: u32,
    /// Pictures that changed: dropped at the next drawing.
    stale_images: Vec<u64>,
    pub resolving: HashSet<String>,
    /// Songs heard once, waiting to leave the cache; the size it reported after clearing it.
    pub cache_offs: crate::cache::OneOffs,
    pub cache_cleared: bool,
    /// The replacement of songs by their other version (explicit or clean), while it runs.
    pub versions: Option<keep::Versions>,
    /// The music video behind "Now playing", and the songs that have none.
    pub clip: Option<clips::ClipBg>,
    pub clips_none: HashSet<String>,
    /// How far the big cover of "Now playing" has faded away for the music video (0 shown, 1 gone), and when.
    pub clip_hide: (f32, Instant),
    /// A crossfade of two songs on screen (the picture and the words go over with the sound), see cross.rs.
    pub xf: Option<cross::Crossing>,
    /// The other song's music video: the next one (opened a few seconds before it is heard, then during the
    /// crossfade), or, in the last moment of a crossfade, the one going away.
    pub clip_other: Option<clips::ClipBg>,
    /// The other song's lyrics, likewise (fetched ahead for the next song).
    pub lyr_other: lyrics::Side,
    /// The song whose words are being drawn when they are not the current song's, and where it is (seconds).
    pub words_for: Option<(String, f64)>,
    /// How far the lines of the lyrics are moved down (a crossfade: the song going's go up, the coming one's come up).
    pub lyr_dy: f32,
    /// How much the lines after the one sung are there (a crossfade: the song going's fade sooner, the coming song's
    /// lines take their place).
    pub lyr_rest: f32,
    /// For the tests: when the crossfade began to be heard, what happened to it, and each image drawn meanwhile.
    #[cfg(feature = "test-hook")]
    pub xf_audio_start: Option<Instant>,
    #[cfg(feature = "test-hook")]
    pub xf_events: Vec<(String, f64)>,
    #[cfg(feature = "test-hook")]
    pub xf_frame: Option<[f64; 8]>,
    #[cfg(feature = "test-hook")]
    pub xf_log: Vec<[f64; 9]>,
    pub smtc: Option<crate::smtc::Smtc>,
    pub stage: stage::Stage,
    /// The buttons under the window's preview in the taskbar.
    pub thumb: Option<crate::taskbar::Thumb>,
    /// "For you": the genres learned, the rows and mixes made.
    pub foryou: foryou::ForYou,
    /// The home's mixes made for the person, and the community playlists.
    pub homemix: homemix::HomeMixes,
    pub community: community::Community,
    /// The listening history and the Recap made from it.
    pub recap: recap::RecapState,
    /// The accounts of other services, and the search of the songs they bring.
    pub accounts: accounts::Accounts,
    /// The Plume account, and the covers its first page shows.
    pub me: account::Me,
    me_covers: Option<Vec<Option<String>>>,
    // the Jam
    pub jam: Option<jam::Live>,
    pub jam_trouble: Option<jam::Trouble>,
    /// Why a song just asked was not added (told instead of "Added").
    pub jam_said: Option<&'static str>,
    pub jam_scroll: f32,
    /// Settings > Phone: the link with the person's own phone (ui/phone.rs, crate::link).
    pub phone: phone::PhoneUi,
    pub jam_h: f32,
    pub jam_rect: Rect,
    /// The sidebar below its name (pages, playlists): where it is drawn, how far it is scrolled, how far it can be (paint.rs).
    pub side_room: Rect,
    pub side_scroll: f32,
    pub side_max: f32,
    /// What a test copied (it never touches the clipboard).
    #[cfg(feature = "test-hook")]
    pub jam_copied: String,
    /// The images drawn while the page scrolls (tests: seconds since the one before, seconds to draw it).
    #[cfg(feature = "test-hook")]
    pub scroll_frames: Vec<(f32, f32)>,
    /// The texts the open dialog drew in its last image (tests: what the person reads), and its box.
    #[cfg(feature = "test-hook")]
    pub modal_texts: (Vec<String>, Rect),
    /// Texts laid out in the last image, for the tests of long languages: (what, the text, its box, its measured
    /// width, or height for a block).
    #[cfg(feature = "test-hook")]
    pub laid: Vec<(&'static str, String, Rect, f32)>,
    pub presence: Option<crate::jam::discord::Presence>,
    /// Tests: where the next image is to be written, and the size of what was.
    #[cfg(feature = "test-hook")]
    pub shoot: Option<(std::path::PathBuf, Option<(u32, u32)>)>,
    pub win_w: f32,
    pub win_h: f32,
    pub log: Vec<String>,
}

pub fn with_app(h: &mut dyn Handler) -> Option<&mut App> {
    h.as_any().downcast_mut::<App>()
}

impl App {
    pub fn new(win: Window, gfx: Rc<Gfx>, dark_system: bool) -> App {
        // (first: the window never waits for a network share)
        let sender = win.sender();
        crate::there::window(move || {
            sender.send(|h, cx| {
                if let Some(app) = with_app(h) {
                    app.rows_for = None;
                    // (a picture not found because its share was away)
                    app.covers_missing.forget_files();
                    cx.repaint();
                }
            });
        });
        let lib = Library::load();
        let set = Settings::load();
        crate::i18n::set(&set.lang);
        // (the hidden browser's folders left by a Plume Music killed during an import: removed, out of the way)
        std::thread::spawn(|| crate::import::sweep_page_readers(&crate::library::data_dir(), &crate::import::process_alive));
        // (library.json held by another program: the session never writes over it, and says so)
        let held = lib.frozen.then(|| {
            (
                tr("Your library could not be read (another program is using it). Changes will not be saved until Plume Music is restarted.").to_string(),
                Instant::now(),
            )
        });
        let dark = match set.theme.as_str() {
            "dark" => true,
            "light" => false,
            _ => dark_system,
        };
        let sender = win.sender();
        let engine = Engine::start(move |n: Note| {
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.on_note(n, cx);
                }
            });
        });
        engine.send(crate::audio::Cmd::Volume(set.volume));
        engine.send(crate::audio::Cmd::Eq(set.eq_cmd()));
        engine.send(crate::audio::Cmd::Crossfade(set.crossfade));
        // the output chosen in "Play on", when it is there
        engine.send(crate::audio::Cmd::Output(crate::devices::restore(&set.output, &crate::devices::is_active)));
        let wic = art::wic().expect("WIC");
        let hwnd = win.hwnd.0 as usize;
        let viz = Viz::start(engine.tap.clone(), move || unsafe {
            // the next image, as soon as the spectrum is known
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(windows::Win32::Foundation::HWND(hwnd as _)), None, false);
        });
        viz.tune(set.viz_sensitivity, set.viz_smoothing);
        let accent = accent_named(&set.accent, dark);
        let now_panel = match set.now_panel.as_str() {
            "lyrics" => Some(Panel::Lyrics),
            "queue" => Some(Panel::Queue),
            _ => None,
        };
        let mut app = App {
            win,
            gfx,
            wic,
            pal: Pal::new(dark, accent),
            lib,
            set,
            engine,
            st: Status::default(),
            pool: Pool::new(),
            queue: Vec::new(),
            qpos: 0,
            unshuffled: None,
            context: String::new(),
            queue_from: None,
            next_id: 1,
            cur: None,
            prepared: None,
            load_gen: 0,
            loading: None,
            start_pos: 0.0,
            resume: None,
            queue_over: false,
            trouble: Default::default(),
            opened: None,
            sleep_at: None,
            sleep_end_of_song: false,
            view: View::Home,
            back: Vec::new(),
            fwd: Vec::new(),
            back_y: Vec::new(),
            fwd_y: Vec::new(),
            artists: Default::default(),
            qs: Default::default(),
            menu_sel: None,
            outs: Default::default(),
            radio_wait: None,
            scroll: 0.0,
            scroll_to: 0.0,
            content_h: 0.0,
            view_h: 0.0,
            rows: Vec::new(),
            rows_all: Vec::new(),
            rows_at: Vec::new(),
            rows_how: None,
            find: String::new(),
            find_rect: None,
            rows_for: None,
            smart_day: 0,
            rows_stamp: LibStamp::default(),
            rows_sum: None,
            shelf: Default::default(),
            cards: Vec::new(),
            hits: Hits::default(),
            hover: None,
            pressed: None,
            drag: None,
            sel: None,
            sel_end: 0,
            picked: BTreeSet::new(),
            press_at: None,
            press_mods: Mods::default(),
            row_tops: Vec::new(),
            drag_list: Vec::new(),
            drag_tick: Instant::now(),
            row_stop: false,
            undos: Vec::new(),
            query: String::new(),
            results: Vec::new(),
            local_results: Vec::new(),
            loose: Vec::new(),
            loose_first: false,
            suggestions: Vec::new(),
            searching: false,
            search_gen: 0,
            search_error: None,
            edit_for: None,
            edit_shown: None,
            search_rect: None,
            now_open: false,
            full: None,
            now_p: anim::Spring::new(0.0, now::OPEN),
            side_p: anim::Spring::new(if now_panel.is_some() { 1.0 } else { 0.0 }, now::GLIDE),
            now_art: now::NowArt::new(),
            now_still: Instant::now(),
            now_cover_rect: None,
            snap: None,
            now_panel,
            now_tab: now_panel.unwrap_or(Panel::Lyrics),
            over_now: false,
            panel: None,
            menu: None,
            modal: None,
            modal_text: String::new(),
            toast: held,
            toast_undo: false,
            groups: Vec::new(),
            lyrics: None,
            lyrics_loading: None,
            words_asked: None,
            lyric_y: 0.0,
            lyr_gen: 0,
            lyr_layout: None,
            translated: None,
            lyr_rect: Rect::default(),
            lyr_at: Instant::now(),
            lyr_manual: None,
            lyr_sel: None,
            others: None,
            viz,
            viz_res: None,
            waves: Default::default(),
            song_masks: Default::default(),
            calendar: Default::default(),
            mini: None,
            motion_viz: viz::Motion::new(accent),
            overlay: None,
            overlay_tried: false,
            arts: HashMap::new(),
            arts_order: Vec::new(),
            arts_pending: HashSet::new(),
            hidden: false,
            win_reduce: windows_reduces_motion(),
            anim_on: false,
            anim_ms: 0,
            liquid: liquid::Liquid::new(),
            paints: 0,
            paint_at: Instant::now(),
            frames: Vec::new(),
            queue_dirty: false,
            cover_check: true,
            covers_pending: HashSet::new(),
            covers_missing: Default::default(),
            palettes: HashMap::new(),
            darks: HashMap::new(),
            covers: Default::default(),
            away: None,
            put_away: false,
            motion: None,
            motion_loading: None,
            motion_last: None,
            gif: None,
            gif_due: Instant::now(),
            gif_frame: 0,
            gif_failed: false,
            t0: Instant::now(),
            downloads: HashMap::new(),
            dl_running: 0,
            tools_busy: false,
            import_stop: None,
            tools_auto: None,
            tools_then: None,
            scanning: false,
            scan_again: false,
            watcher: None,
            folder_reads: Default::default(),
            list_import: 0,
            stale_images: Vec::new(),
            resolving: HashSet::new(),
            cache_offs: Default::default(),
            cache_cleared: false,
            versions: None,
            clip: None,
            clips_none: HashSet::new(),
            clip_hide: (0.0, Instant::now()),
            xf: None,
            clip_other: None,
            lyr_other: Default::default(),
            words_for: None,
            lyr_dy: 0.0,
            lyr_rest: 1.0,
            #[cfg(feature = "test-hook")]
            xf_audio_start: None,
            #[cfg(feature = "test-hook")]
            xf_events: Vec::new(),
            #[cfg(feature = "test-hook")]
            xf_frame: None,
            #[cfg(feature = "test-hook")]
            xf_log: Vec::new(),
            smtc: None,
            stage: stage::Stage::new(),
            thumb: None,
            foryou: foryou::ForYou::new(),
            homemix: homemix::HomeMixes::new(),
            community: community::Community::new(),
            recap: recap::RecapState::new(),
            accounts: Default::default(),
            me: Default::default(),
            me_covers: None,
            jam: None,
            jam_trouble: None,
            jam_said: None,
            jam_scroll: 0.0,
            phone: Default::default(),
            jam_h: 0.0,
            jam_rect: Rect::default(),
            side_room: Rect::default(),
            side_scroll: 0.0,
            side_max: 0.0,
            #[cfg(feature = "test-hook")]
            jam_copied: String::new(),
            #[cfg(feature = "test-hook")]
            scroll_frames: Vec::new(),
            #[cfg(feature = "test-hook")]
            modal_texts: (Vec::new(), Rect::default()),
            #[cfg(feature = "test-hook")]
            laid: Vec::new(),
            presence: None,
            #[cfg(feature = "test-hook")]
            shoot: None,
            win_w: 1240.0,
            win_h: 760.0,
            log: Vec::new(),
        };
        if app.set.show_lyrics_panel {
            app.panel = Some(Panel::Lyrics);
        }
        app.restore_queue();
        app.homemix_load();
        app.community_load();
        // the cache measures itself and makes room on its own thread; the settings page shows what it found
        let sender = app.win.sender();
        crate::cache::on_report(move || {
            sender.send(|_, cx| cx.repaint());
        });
        app.cache_refresh(Some(crate::cache::Job::Trim));
        app.folders_trim();
        app.rescan();
        yt::update_tools_weekly();
        // yt-dlp comes by itself at the first launch (20 MB, in the background): nothing to press before the first
        // song from YouTube. A test starts without it on purpose, unless it asks for this.
        if std::env::var_os("PLUME_MUSIC_TEST_PORT").is_none() || std::env::var_os("PLUME_MUSIC_AUTO_TOOLS").is_some() {
            app.tools_auto = Some(Instant::now());
        }
        app.win.timer(TICK, Some(250));
        if app.set.notify {
            app.smtc = crate::smtc::Smtc::new(&app.win);
        }
        app.thumb = crate::taskbar::Thumb::new(&app.win);
        app
    }

    /// A click on a button under the window's preview in the taskbar.
    pub fn thumb_click(&mut self, button: u32, cx: &mut Cx) {
        match button {
            crate::taskbar::PREV => self.skip(-1, cx),
            crate::taskbar::NEXT => self.skip(1, cx),
            crate::taskbar::MINI => self.mini_toggle(cx),
            _ => self.toggle_play(cx),
        }
        let any = !self.queue.is_empty();
        if let Some(t) = &mut self.thumb {
            t.update(self.st.playing, any);
        }
    }

    pub fn note(&mut self, s: String) {
        if self.log.len() > 300 {
            self.log.remove(0);
        }
        self.log.push(s);
    }

    pub fn say(&mut self, text: impl Into<String>, cx: &mut Cx) {
        let text = self.jam_said.take().map_or_else(|| text.into(), String::from);
        plume_ui::access::say(self.win.hwnd, &text);
        self.toast = Some((text, Instant::now()));
        self.toast_undo = false;
        cx.repaint();
    }

    /// The same, with "Undo" at its end (what Ctrl+Z does); it stays a little longer.
    pub fn say_undo(&mut self, text: impl Into<String>, cx: &mut Cx) {
        self.say(text, cx);
        self.toast_undo = true;
    }

    /// How long the message stays.
    pub fn toast_time(&self) -> Duration {
        Duration::from_secs(if self.toast_undo { 8 } else { 4 })
    }

    pub fn current(&self) -> Option<&Track> {
        self.cur
            .as_ref()
            .and_then(|(_, k)| self.lib.tracks.get(k))
            .or_else(|| self.loading.as_ref().or(self.resuming().map(|r| &r.0)).and_then(|k| self.lib.tracks.get(k)))
    }

    /// The accent: the cover's color when chosen, else the fixed one.
    pub fn refresh_accent(&mut self) {
        let mut a = accent_named(&self.set.accent, self.pal.dark);
        if self.set.accent == "cover"
            && let Some(p) = self.current().and_then(art::source).and_then(|s| self.palette_of(&s)).and_then(|p| p.first().copied())
        {
            a = art::vivid(p);
            if !self.pal.dark {
                a = a.mix(Color::hex(0), 0.25);
            }
        }
        self.pal.set_accent(a);
    }

    pub fn set_theme(&mut self) {
        let dark = match self.set.theme.as_str() {
            "dark" => true,
            "light" => false,
            _ => crate::system_dark(),
        };
        self.pal = Pal::new(dark, self.pal.accent);
        self.win.set_dark(dark);
        self.refresh_accent();
    }

    /// The colors of a cover (computed once it is in the cache).
    pub fn palette_of(&self, src: &str) -> Option<Vec<Color>> {
        self.palettes.get(&art::key(src)).cloned()
    }

    /// The colors of a cover, found on another thread (the window is repainted when they are known).
    pub fn ensure_palette(&mut self, src: &str) {
        let k = art::key(src);
        if self.palettes.contains_key(&k) || self.arts_pending.contains(&format!("pal:{src}")) {
            return;
        }
        let Some(path) = art::cached(src) else {
            self.request_cover(src);
            return;
        };
        let tag = format!("pal:{src}");
        self.arts_pending.insert(tag.clone());
        let sender = self.win.sender();
        self.pool.run(move || {
            let (pal, dark) = art::wic().map(|w| art::palette(&w, &path)).unwrap_or_default();
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.arts_pending.remove(&tag);
                    app.palettes.insert(k, pal);
                    app.darks.insert(k, dark);
                    app.refresh_accent();
                    cx.repaint();
                }
            });
        });
    }

    /// Makes a cover ready for "Now playing" on another thread: decoded, blurred for the background, its colors.
    pub fn prepare_art(&mut self, src: &str) {
        if self.arts.contains_key(src) || self.arts_pending.contains(src) {
            return;
        }
        if art::cached(src).is_none() {
            self.request_cover(src);
            return;
        }
        self.arts_pending.insert(src.to_string());
        let s = src.to_string();
        let sender = self.win.sender();
        self.pool.run(move || {
            let made = art::prepare(&s);
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.arts_pending.remove(&s);
                    if let Some(a) = made {
                        app.palettes.insert(art::key(&s), a.palette.clone());
                        app.darks.insert(art::key(&s), a.dark);
                        app.arts_order.push(s.clone());
                        app.arts.insert(s, Rc::new(a));
                        app.refresh_accent();
                        cx.repaint();
                    }
                }
            });
        });
    }

    /// Gives the prepared covers to the graphics card before they are needed (one per image), and drops the old ones.
    fn upload_art(&mut self, c: &mut Canvas) {
        self.arts_keep(3);
        for k in self.stale_images.drain(..) {
            c.forget_image(k);
        }
        let wic = self.wic.clone();
        for a in self.arts.values() {
            let nowhere = rect(-10.0, -10.0, 1.0, 1.0);
            c.image(a.big_key, nowhere, 0.0, || a.big(&wic));
            c.image(a.blur_key, nowhere, 0.0, || art::from_pixels(&wic, &a.blur));
        }
    }

    /// Drops the oldest prepared covers past `most`, never those on screen.
    fn arts_keep(&mut self, most: usize) {
        while self.arts_order.len() > most {
            let seen = [&self.now_art.shown, &self.now_art.before];
            let Some(i) = self.arts_order.iter().position(|s| !seen.iter().any(|x| x.as_ref() == Some(s))) else { return };
            let old = self.arts_order.remove(i);
            if let Some(a) = self.arts.remove(&old) {
                self.stale_images.extend([a.big_key, a.blur_key]);
            }
        }
    }

    /// Fewer animations: Plume Music's setting, or Windows'.
    pub fn reduced(&self) -> bool {
        self.set.reduce_motion || self.win_reduce
    }

    /// Asks for a cover (downloaded or taken from the file); the window is repainted when it arrives.
    pub fn request_cover(&mut self, src: &str) {
        if self.covers_pending.contains(src) || self.covers_missing.holds(src, Instant::now()) || art::cached(src).is_some() {
            return;
        }
        self.covers_pending.insert(src.to_string());
        let s = src.to_string();
        let sender = self.win.sender();
        self.pool.run(move || {
            let got = art::fetch(&s);
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.covers_pending.remove(&s);
                    app.covers_missing.answered(&s, got, Instant::now());
                    if got != art::Got::There {
                        // the placeholder already on screen stays: nothing to redraw
                        return;
                    }
                    // (the current song's cover, or the next one's: ready before a crossfade shows it)
                    let next = app.prepared.as_ref().and_then(|p| app.lib.tracks.get(&p.1)).and_then(art::source);
                    let cur = app.current().and_then(art::source);
                    if cur.as_deref() == Some(s.as_str()) || next.as_deref() == Some(s.as_str()) {
                        app.prepare_art(&s);
                    }
                    cx.repaint();
                }
            });
        });
    }

    // ───────────────────────── pages ─────────────────────────

    pub fn go(&mut self, v: View, cx: &mut Cx) {
        if v == self.view {
            self.scroll_to = 0.0;
            cx.repaint();
            return;
        }
        self.back.push(std::mem::replace(&mut self.view, v));
        self.back_y.push(self.scroll_to);
        self.fwd.clear();
        self.fwd_y.clear();
        self.enter(cx);
    }

    fn enter(&mut self, cx: &mut Cx) {
        self.liquid_page();
        self.scroll = 0.0;
        self.scroll_to = 0.0;
        // (a new page: its long lists shown short again)
        self.artists.open.clear();
        self.artists.stamp += 1;
        self.pick_none();
        self.rows_for = None;
        self.find.clear();
        if self.edit_for.is_some_and(|f| f == "find" || accounts::FIELDS.contains(&f)) {
            self.edit_for = None;
        }
        self.menu = None;
        self.show_now(false);
        if self.view == View::Account {
            self.me_page();
        }
        if self.view == View::Search {
            self.focus_search();
        }
        cx.repaint();
    }

    pub fn nav_back(&mut self, cx: &mut Cx) {
        if let Some(v) = self.back.pop() {
            let y = self.back_y.pop().unwrap_or(0.0);
            self.fwd.push(std::mem::replace(&mut self.view, v));
            self.fwd_y.push(self.scroll_to);
            self.enter(cx);
            // back where the person was
            self.scroll = y;
            self.scroll_to = y;
        }
    }

    pub fn nav_forward(&mut self, cx: &mut Cx) {
        if let Some(v) = self.fwd.pop() {
            let y = self.fwd_y.pop().unwrap_or(0.0);
            self.back.push(std::mem::replace(&mut self.view, v));
            self.back_y.push(self.scroll_to);
            self.enter(cx);
            self.scroll = y;
            self.scroll_to = y;
        }
    }

    /// A cheap sign that the library's lists changed (nothing read from the disk): its songs, playlists, the songs
    /// in them and the likes. Changes it does not see set `rows_for` to None themselves, and the library's save does.
    pub(super) fn lib_stamp(&self) -> LibStamp {
        // (the playlists' songs in their order, not only how many: a song swapped for another version or moved is
        // seen at once, not at the next save)
        let mut listed: u64 = 0xcbf2_9ce4_8422_2325;
        for p in &self.lib.playlists {
            for b in p.id.bytes().chain([0xff]).chain(p.tracks.iter().flat_map(|k| k.bytes().chain([0xfe]))) {
                listed = (listed ^ b as u64).wrapping_mul(0x0100_0000_01b3);
            }
        }
        let liked = self.lib.tracks.values().filter(|t| t.liked).count();
        (self.lib.tracks.len(), self.lib.playlists.len(), listed, liked)
    }

    /// The songs of the current page (kept until the library changes).
    pub fn refresh_rows(&mut self) {
        let stamp = self.lib_stamp();
        if self.rows_for.as_ref() == Some(&self.view) && self.rows_stamp == stamp {
            self.arrange_rows();
            return;
        }
        if let View::Playlist(id) = &self.view
            && self.smart_of(id).is_some()
        {
            self.smart_fill();
        }
        self.rows_stamp = stamp;
        self.rows_all = match &self.view {
            View::Songs => self.lib.songs().into_iter().map(|t| t.key.clone()).collect(),
            View::Liked => self.lib.liked(),
            View::Downloads => {
                let mut v: Vec<String> = self.downloads.iter().filter(|(_, d)| !matches!(d, Dl::Done)).map(|(k, _)| k.clone()).collect();
                v.sort();
                v.extend(self.lib.downloaded());
                v.dedup();
                v
            }
            View::Playlist(id) => self.lib.playlist(id).map(|p| p.tracks.clone()).unwrap_or_default(),
            View::Album(k) => self
                .lib
                .albums()
                .into_iter()
                .find(|(ar, al, _)| format!("{}\u{1}{}", ar.split([',', '&']).next().unwrap_or("").trim().to_lowercase(), al.to_lowercase()) == *k)
                .map(|a| a.2)
                .unwrap_or_default(),
            View::Artist(v) => self.artist_rows(&v.clone()).all(),
            View::Release(id) => self.release_keys(&id.clone()),
            View::Made(id) => self.made_keys(id),
            View::Recap => self.recap_keys(),
            _ => Vec::new(),
        };
        self.rows_for = Some(self.view.clone());
        self.rows_sum = None;
        self.rows_how = None;
        self.arrange_rows();
    }

    // ───────────────────────── search ─────────────────────────

    pub fn focus_search(&mut self) {
        self.edit_for = Some("search");
    }

    pub fn search_typed(&mut self, text: String, cx: &mut Cx) {
        self.query = text;
        if self.view != View::Search {
            self.go(View::Search, cx);
        }
        self.local_results = self.lib.search(&self.query);
        self.pick_none();
        cx.timer(TYPED, Some(350));
        cx.repaint();
    }

    pub fn run_search(&mut self, cx: &mut Cx) {
        let q = self.query.trim().to_string();
        if q.is_empty() {
            self.results.clear();
            self.loose.clear();
            self.suggestions.clear();
            cx.repaint();
            return;
        }
        // a link: import it
        if crate::import::service(&q).is_some() {
            self.open_import(Some(q), cx);
            return;
        }
        self.search_gen += 1;
        let g = self.search_gen;
        self.searching = true;
        self.search_error = None;
        let sender = self.win.sender();
        // the suggestions are asked at the same time, not after the songs (they came one after the other)
        let q2 = q.clone();
        std::thread::spawn(move || {
            let sug = yt::suggest(&q2);
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h)
                    && app.search_gen == g
                {
                    app.suggestions = sug;
                    cx.repaint();
                }
            });
        });
        let later = self.win.sender();
        std::thread::spawn(move || {
            // the songs that never came out are among the videos only: asked for at the same time when the words say
            // so, else once no song found holds the words typed
            let asked = crate::uploads::asked(&q);
            let videos = asked.then(|| {
                let q = q.clone();
                std::thread::spawn(move || yt::search_uploads(&q))
            });
            let res = yt::search(&q);
            let songs = res.clone().unwrap_or_default();
            let holds = |t: &Track| crate::uploads::holds(&q, &format!("{} {}", t.title, t.album), &t.artist);
            let look = asked || !songs.is_empty() && !songs.iter().any(holds);
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h)
                    && app.search_gen == g
                {
                    app.searching = false;
                    if !look {
                        app.loose.clear();
                    }
                    match res {
                        Ok(list) => {
                            app.results = app
                                .versions_in(list)
                                .into_iter()
                                .map(|t| {
                                    let k = t.key.clone();
                                    if !app.lib.tracks.contains_key(&k) {
                                        // known for display, not saved until played, liked or added
                                        app.lib.tracks.insert(k.clone(), Track { added: 0, ..t });
                                    }
                                    k
                                })
                                .collect();
                        }
                        Err(e) => app.search_error = Some(e),
                    }
                    cx.repaint();
                }
            });
            if !look {
                return;
            }
            let found = match videos {
                Some(j) => j.join().unwrap_or_else(|_| Err("stopped".into())),
                None => yt::search_uploads(&q),
            };
            // ("juice wrld snippet" finds songs by nobody of that name: who is meant is asked for without that word)
            let mut songs = songs;
            let plain = crate::uploads::plain(&q);
            if asked && !plain.is_empty() && !crate::artist::named_in(&q, &songs) {
                songs.splice(0..0, yt::search(&plain).unwrap_or_default());
            }
            let list = crate::artist::loose_in(&q, &found.unwrap_or_default(), &songs);
            later.send(move |h, cx| {
                if let Some(app) = with_app(h)
                    && app.search_gen == g
                {
                    // (nothing is pushed down under the pointer)
                    app.loose_first = asked && !matches!(app.hover, Some(Hit::Row(_) | Hit::RowPlay(_)));
                    app.loose = list.into_iter().map(|t| app.lib.settle(t)).collect();
                    cx.repaint();
                }
            });
        });
        cx.repaint();
    }

    pub fn remember_search(&mut self) {
        let q = self.query.trim().to_string();
        if q.len() > 1 {
            self.lib.searches.retain(|s| !s.eq_ignore_ascii_case(&q));
            self.lib.searches.insert(0, q);
            self.lib.searches.truncate(12);
            self.lib.dirty = true;
        }
    }

    // ───────────────────────── import ─────────────────────────

    pub fn open_import(&mut self, link: Option<String>, cx: &mut Cx) {
        self.modal = Some(Modal::Import { stage: ImportStage::Link });
        self.modal_text = link.clone().unwrap_or_default();
        self.edit_for = Some("modal");
        if link.is_some() {
            self.start_import(cx);
        }
        cx.repaint();
    }

    /// The songs copied in Spotify (Ctrl+A, Ctrl+C in a playlist), taken from the clipboard.
    pub fn import_clipboard(&mut self, cx: &mut Cx) {
        let text = clipboard_text(self.win.hwnd).unwrap_or_default();
        if crate::import::spotify_track_ids(&text).is_empty() {
            self.modal = Some(Modal::Import {
                stage: ImportStage::Failed(tr("No Spotify songs were copied. In Spotify, open the playlist, press Ctrl+A then Ctrl+C, and try again.").into()),
            });
            cx.repaint();
            return;
        }
        self.modal_text = text;
        self.start_import(cx);
    }

    pub fn start_import(&mut self, cx: &mut Cx) {
        let link = self.modal_text.trim().to_string();
        // song links copied from Spotify (more than one): every song, read one by one
        let copied = crate::import::spotify_track_ids(&link);
        let copied = if copied.len() > 1 || (copied.len() == 1 && !link.contains("/playlist/")) { copied } else { Vec::new() };
        if copied.is_empty() && crate::import::service(&link).is_none() {
            self.modal = Some(Modal::Import {
                stage: ImportStage::Failed(
                    tr("Paste a link to a playlist, an album or a song from Spotify, Apple Music, Deezer, SoundCloud or YouTube.").into(),
                ),
            });
            cx.repaint();
            return;
        }
        let needs_tool = matches!(crate::import::service(&link), Some(crate::import::Service::SoundCloud | crate::import::Service::YouTube));
        if needs_tool && !yt::have_ytdlp() {
            self.modal = Some(Modal::Tools);
            cx.repaint();
            return;
        }
        self.modal = Some(Modal::Import { stage: ImportStage::Reading });
        self.edit_for = None;
        let sender = self.win.sender();
        let prefer = self.set.want_explicit();
        // (Cancel stops it: no new song is looked for, those found so far are kept)
        let stop = Arc::new(AtomicBool::new(false));
        if let Some(old) = self.import_stop.replace(stop.clone()) {
            old.store(true, Ordering::SeqCst);
        }
        std::thread::spawn(move || {
            let from_link = copied.is_empty();
            let found = if copied.is_empty() {
                crate::import::read(&link)
            } else {
                // the songs are read while they are matched (below)
                let n = copied.len();
                Ok(crate::import::Found {
                    name: if n == 1 { tr("Songs from Spotify").to_string() } else { format!("{} ({n})", tr("Songs from Spotify")) },
                    cover: None,
                    tracks: copied.iter().map(|id| Track { key: format!("sp:{id}"), ..Default::default() }).collect(),
                    service: crate::import::Service::Spotify,
                    declared: None,
                })
            };
            let found = match found {
                Ok(f) => f,
                Err(e) => {
                    sender.send(move |h, cx| {
                        if let Some(app) = with_app(h)
                            && matches!(app.modal, Some(Modal::Import { stage: ImportStage::Reading }))
                        {
                            app.modal = Some(Modal::Import { stage: ImportStage::Failed(e) });
                            cx.repaint();
                        }
                    });
                    return;
                }
            };
            if stop.load(Ordering::SeqCst) {
                return;
            }
            let mut found = found;
            // a Spotify playlist longer than its links show: its public page, read as a visitor sees it
            if found.service == crate::import::Service::Spotify
                && from_link
                && let Some(d) = found.declared.filter(|d| *d > found.tracks.len())
            {
                let first = found.tracks.len();
                sender.send(move |h, cx| {
                    if let Some(app) = with_app(h)
                        && matches!(app.modal, Some(Modal::Import { stage: ImportStage::Reading }))
                    {
                        app.modal = Some(Modal::Import { stage: ImportStage::Scrolling { done: first, total: d } });
                        cx.repaint();
                    }
                });
                let out = crate::import::spotify_more(&link, &mut found, &stop, &mut |n, _| {
                    sender.send(move |h, cx| {
                        if let Some(app) = with_app(h)
                            && let Some(Modal::Import { stage: ImportStage::Scrolling { done, .. } }) = &mut app.modal
                        {
                            *done = n.max(*done);
                            cx.repaint();
                        }
                    });
                });
                let said = match &out {
                    crate::webpage::Outcome::Rows { rows, ended } => format!("page rows {} ended {ended}", rows.len()),
                    o => format!("{o:?}"),
                };
                sender.send(move |h, _| {
                    if let Some(app) = with_app(h) {
                        app.note(format!("import page reader: {said}"));
                        if matches!(app.modal, Some(Modal::Import { stage: ImportStage::Scrolling { .. } })) {
                            app.modal = Some(Modal::Import { stage: ImportStage::Reading });
                        }
                    }
                });
                if stop.load(Ordering::SeqCst) {
                    return;
                }
            }
            let total = found.tracks.len();
            let declared = found.declared;
            // a Spotify list not read whole: fewer songs than its count, after the hidden page (it could not be read, or
            // stopped early); or no count at all (then the hidden page was not tried) and exactly 100 songs, the most the
            // embed page lists
            let capped = found.service == crate::import::Service::Spotify && from_link && declared.map_or(total == 100, |d| d > total);
            let name = found.name.clone();
            let n2 = name.clone();
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h)
                    && matches!(app.modal, Some(Modal::Import { stage: ImportStage::Reading }))
                {
                    app.modal = Some(Modal::Import { stage: ImportStage::Matching { done: 0, total, name: n2 } });
                    cx.repaint();
                }
            });
            // Spotify and Apple songs: their YouTube Music twin, 4 at a time, in order
            let needs_match = matches!(found.service, crate::import::Service::Spotify | crate::import::Service::Apple | crate::import::Service::Deezer);
            let results: Arc<Mutex<Vec<Option<Track>>>> = Arc::new(Mutex::new(vec![None; total]));
            let labels: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(vec![String::new(); total]));
            let next = Arc::new(AtomicUsize::new(0));
            let done = Arc::new(AtomicUsize::new(0));
            let tracks = Arc::new(found.tracks);
            let workers: Vec<_> = (0..4)
                .map(|_| {
                    let (results, next, done, tracks, name, labels, stop) =
                        (results.clone(), next.clone(), done.clone(), tracks.clone(), name.clone(), labels.clone(), stop.clone());
                    std::thread::spawn(move || {
                        // (YouTube Music says "too many requests": this thread waits and asks again)
                        yt::be_patient();
                        loop {
                            if stop.load(Ordering::SeqCst) {
                                break;
                            }
                            let i = next.fetch_add(1, Ordering::SeqCst);
                            if i >= tracks.len() {
                                break;
                            }
                            // a copied Spotify song: its page first
                            let read;
                            let want = match tracks[i].key.strip_prefix("sp:") {
                                Some(id) => {
                                    read = crate::import::spotify_track(id)
                                        .unwrap_or_else(|| Track { title: format!("spotify:track:{id}"), ..Default::default() });
                                    &read
                                }
                                None => &tracks[i],
                            };
                            labels.lock().unwrap()[i] = if want.artist.is_empty() { want.title.clone() } else { format!("{} — {}", want.title, want.artist) };
                            let got = if want.title.starts_with("spotify:track:") {
                                None
                            } else if needs_match {
                                yt::find_match(want, prefer).map(|mut m| {
                                    // the service's names, YouTube's sound and cover
                                    if !want.album.is_empty() {
                                        m.album = want.album.clone();
                                    }
                                    if m.cover.is_none() {
                                        m.cover = want.cover.clone();
                                    }
                                    m.explicit |= want.explicit;
                                    m
                                })
                            } else {
                                Some(want.clone())
                            };
                            results.lock().unwrap()[i] = got;
                            let d = done.fetch_add(1, Ordering::SeqCst) + 1;
                            let name = name.clone();
                            sender.send(move |h, cx| {
                                if let Some(app) = with_app(h)
                                    && let Some(Modal::Import { stage: ImportStage::Matching { done, .. } }) = &mut app.modal
                                {
                                    *done = d.max(*done);
                                    let _ = name;
                                    cx.repaint();
                                }
                            });
                        }
                    })
                })
                .collect();
            for w in workers {
                let _ = w.join();
            }
            let list = std::mem::take(&mut *results.lock().unwrap());
            let wanted: Vec<String> = std::mem::take(&mut *labels.lock().unwrap());
            let cover = found.cover.clone();
            let stopped = stop.load(Ordering::SeqCst);
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    if app.import_stop.as_ref().is_some_and(|s| Arc::ptr_eq(s, &stop)) {
                        app.import_stop = None;
                    }
                    let kept = list.iter().flatten().count();
                    if stopped && kept == 0 {
                        app.say(tr("Import stopped."), cx);
                        return;
                    }
                    // imported before: the same playlist is completed, in the person's order
                    let known =
                        app.lib.playlists.iter().find(|p| p.source.as_deref().is_some_and(|s| crate::import::same_source(s, &link))).map(|p| p.id.clone());
                    let id = known.clone().unwrap_or_else(|| app.lib.new_playlist(&name));
                    let mut keys = Vec::new();
                    let mut missing = Vec::new();
                    let mut seen = std::collections::HashSet::new();
                    for (i, t) in list.into_iter().enumerate() {
                        match t {
                            Some(t) => {
                                let k = app.lib.upsert(t);
                                if seen.insert(k.clone()) {
                                    keys.push(k);
                                }
                            }
                            // (stopped: the songs not reached are not "not found")
                            None if !stopped => missing.push(wanted.get(i).cloned().unwrap_or_default()),
                            None => {}
                        }
                    }
                    let mut again = None;
                    if known.is_some() {
                        // the same song found again under another video is not new
                        let names: HashMap<String, String> = app
                            .lib
                            .playlist(&id)
                            .map(|p| p.tracks.clone())
                            .unwrap_or_default()
                            .iter()
                            .chain(keys.iter())
                            .filter_map(|k| app.lib.tracks.get(k).map(|t| (k.clone(), format!("{}\u{1}{}", t.title.to_lowercase(), t.artist.to_lowercase()))))
                            .collect();
                        let mine = app.lib.playlist(&id).map(|p| p.tracks.clone()).unwrap_or_default();
                        let (list, new) = crate::order::merge(&mine, &keys, |a, b| names.get(a).is_some_and(|n| names.get(b) == Some(n)));
                        again = Some(new);
                        if let Some(p) = app.lib.playlist_mut(&id) {
                            p.tracks = list;
                        }
                    } else if let Some(p) = app.lib.playlist_mut(&id) {
                        p.tracks = keys.clone();
                        p.source = Some(link.clone());
                        p.cover = cover;
                    }
                    app.rows_for = None;
                    app.lib.recognise();
                    app.lib.save();
                    app.note(format!("imported {} {} missing {:?} again {:?} stopped {stopped}", name, keys.len(), missing, again));
                    if stopped {
                        // the dialog was closed: a word, and the playlist as far as it got
                        app.say(crate::i18n::filled("Import stopped: {n} songs kept in {name}.", &[&keys.len().to_string(), &name]), cx);
                    } else if matches!(
                        app.modal,
                        None | Some(Modal::Import { stage: ImportStage::Matching { .. } | ImportStage::Reading | ImportStage::Scrolling { .. } })
                    ) {
                        app.modal = Some(Modal::Import {
                            stage: ImportStage::Done { playlist: id, found: keys.len(), missing, capped, again, listed: total, declared },
                        });
                    } else {
                        app.say(crate::i18n::fill(tr("Imported: {a} songs"), &[&keys.len().to_string()]), cx);
                    }
                    cx.repaint();
                }
            });
        });
        cx.repaint();
    }

    pub fn install_tools(&mut self, ffmpeg: bool, cx: &mut Cx) {
        self.fetch_tools(ffmpeg, false);
        cx.repaint();
    }

    /// Downloads yt-dlp (and FFmpeg if asked) in the background. `quiet`: by itself, nobody asked: it says nothing,
    /// and tries again later when the network is not there.
    fn fetch_tools(&mut self, ffmpeg: bool, quiet: bool) {
        if self.tools_busy {
            return;
        }
        self.tools_busy = true;
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let r = yt::install(ffmpeg);
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.tools_busy = false;
                    match r {
                        Ok(()) => {
                            if matches!(app.modal, Some(Modal::Tools)) {
                                app.modal = None;
                            }
                            app.jam_retry(cx);
                            // the song that was asked for meanwhile starts now
                            match app.tools_then.take() {
                                Some(i) if app.cur.is_none() && app.loading.is_none() && i < app.queue.len() => {
                                    let at = app.resuming().map_or(0.0, |r| r.1);
                                    app.play_from(i, at, cx);
                                }
                                _ if !quiet => app.say(tr("Installed"), cx),
                                _ => {}
                            }
                        }
                        Err(e) if !quiet => app.say(e, cx),
                        Err(e) => app.note(format!("yt-dlp not fetched: {e}")),
                    }
                    cx.repaint();
                }
            });
        });
    }

    /// Every tick: yt-dlp, when it is missing, is fetched without being asked (again every two minutes while the
    /// network is away).
    fn tools_tick(&mut self) {
        let Some(at) = self.tools_auto else { return };
        if yt::have_ytdlp() {
            self.tools_auto = None;
        } else if !self.tools_busy && Instant::now() >= at {
            self.tools_auto = Some(Instant::now() + Duration::from_secs(120));
            self.fetch_tools(false, true);
        }
    }

    // ───────────────────────── library ─────────────────────────

    pub fn rescan(&mut self) {
        self.watch_folders();
        if self.scanning {
            // (a folder added meanwhile)
            self.scan_again = true;
            return;
        }
        let (folders, files) = (self.lib.folders.clone(), self.lib.files());
        if folders.is_empty() && files.is_empty() {
            return;
        }
        self.scanning = true;
        let sender = self.win.sender();
        std::thread::spawn(move || {
            use crate::library;
            let mut seen = library::Seen::default();
            library::scan(&folders, Some(&art::Kept::read()), &mut seen);
            let read: HashSet<&std::path::Path> = seen.found.iter().chain(&seen.named).filter_map(|t| t.path.as_deref()).collect();
            let rest = files.into_iter().filter(|p| !read.contains(p.as_path())).collect();
            seen.missing = library::missing(rest, &folders);
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.scanning = false;
                    app.note(format!("scanned {}", seen.found.len() + seen.named.len()));
                    app.disk_told(seen, cx);
                    app.rows_for = None;
                    if std::mem::take(&mut app.scan_again) {
                        app.rescan();
                    }
                    cx.repaint();
                }
            });
        });
    }

    pub fn toggle_like(&mut self, key: &str, cx: &mut Cx) {
        if self.jam_only(key, cx) {
            return;
        }
        if let Some(t) = self.lib.tracks.get_mut(key) {
            t.liked = !t.liked;
            if t.added == 0 {
                t.added = crate::library::now();
            }
            self.lib.dirty = true;
            self.rows_for = None;
        }
        cx.repaint();
    }

    /// Deletes a playlist (once the person said yes).
    pub fn delete_playlist(&mut self, id: &str, cx: &mut Cx) {
        self.lib.playlists.retain(|p| p.id != id);
        self.lib.dirty = true;
        self.rows_for = None;
        if self.view == View::Playlist(id.to_string()) {
            self.go(View::Home, cx);
        }
        cx.repaint();
    }

    pub fn add_to_playlist(&mut self, key: &str, id: &str, cx: &mut Cx) {
        if self.jam_only(key, cx) || self.smart_refuses(id, cx) {
            return;
        }
        if let Some(t) = self.lib.tracks.get_mut(key)
            && t.added == 0
        {
            t.added = crate::library::now();
        }
        let name = match self.lib.playlist_mut(id) {
            Some(p) => {
                if !p.tracks.iter().any(|k| k == key) {
                    p.tracks.push(key.to_string());
                }
                p.name.clone()
            }
            None => return,
        };
        self.rows_for = None;
        self.say(crate::i18n::fill(tr("Added to {s}"), &[&name]), cx);
    }

    /// Saves a song to the download folder (in the background, two at a time).
    pub fn download(&mut self, key: &str, cx: &mut Cx) {
        if self.jam_only(key, cx) {
            return;
        }
        let Some(t) = self.lib.tracks.get(key).cloned() else { return };
        if t.local() || matches!(self.downloads.get(key), Some(Dl::Queued | Dl::Running)) {
            return;
        }
        if !t.playable() {
            self.say(tr("This song is still being looked for. Try again in a moment."), cx);
            return;
        }
        if !yt::can_fetch(&t) {
            self.modal = Some(Modal::Tools);
            cx.repaint();
            return;
        }
        if let Some(tr_) = self.lib.tracks.get_mut(key)
            && tr_.added == 0
        {
            tr_.added = crate::library::now();
        }
        self.downloads.insert(key.to_string(), Dl::Queued);
        self.rows_for = None;
        self.pump_downloads();
        cx.repaint();
    }

    pub fn pump_downloads(&mut self) {
        while self.dl_running < 2 {
            let Some(key) = self.downloads.iter().find(|(_, d)| **d == Dl::Queued).map(|(k, _)| k.clone()) else { return };
            let Some(t) = self.lib.tracks.get(&key).cloned() else {
                self.downloads.remove(&key);
                continue;
            };
            self.downloads.insert(key.clone(), Dl::Running);
            self.dl_running += 1;
            let folder = self.set.download_dir.clone();
            let mp3 = self.set.format == "mp3" && yt::have_ffmpeg();
            let sender = self.win.sender();
            std::thread::spawn(move || {
                let cover = art::source(&t).and_then(|s| {
                    art::fetch(&s);
                    art::cached(&s).and_then(|p| std::fs::read(p).ok())
                });
                let r = yt::download(&t, &folder, mp3, cover);
                sender.send(move |h, cx| {
                    if let Some(app) = with_app(h) {
                        app.dl_running -= 1;
                        match r {
                            Ok(path) => {
                                if let Some(tr_) = app.lib.tracks.get_mut(&key) {
                                    tr_.path = Some(path);
                                }
                                app.lib.dirty = true;
                                app.downloads.insert(key.clone(), Dl::Done);
                                app.note(format!("downloaded {key}"));
                            }
                            Err(e) => {
                                app.note(format!("download failed {key}: {e}"));
                                app.downloads.insert(key.clone(), Dl::Failed(e));
                            }
                        }
                        app.rows_for = None;
                        app.pump_downloads();
                        cx.repaint();
                    }
                });
            });
        }
    }

    pub fn settings_changed(&mut self, cx: &mut Cx) {
        self.set.settle_glass(plume_ui::look::suite_glass());
        self.set.save();
        self.viz.tune(self.set.viz_sensitivity, self.set.viz_smoothing);
        crate::i18n::set(&self.set.lang);
        self.cache_refresh(None);
        self.clip_update();
        self.engine.send(crate::audio::Cmd::Eq(self.set.eq_cmd()));
        self.engine.send(crate::audio::Cmd::Crossfade(self.set.crossfade));
        self.set_theme();
        cx.repaint();
    }

    /// Bitmaps not drawn for a while are dropped (a long list of covers would fill the graphics memory).
    pub fn forget_old_bitmaps(&mut self, c: &mut Canvas) {
        for k in self.stale_images.drain(..) {
            c.forget_image(k);
        }
        for k in self.covers.done(covers::KEPT) {
            c.forget_image(k);
        }
    }

    /// Nobody has seen the window for a while: what it kept to go faster is given back to Windows. What its last image
    /// showed stays, so that it comes back as it was, at once. (Its drawing surface too, even in the tray: 3 MB, against
    /// 0.2 s more to come back.)
    fn away_tick(&mut self) {
        if !self.hidden {
            (self.away, self.put_away) = (None, false);
            // (seen, but still for a few seconds: the pages scrolled past)
            let gone = self.covers.still();
            if !gone.is_empty() {
                self.win.forget_images(&gone);
            }
            return;
        }
        let since = self.away.get_or_insert_with(Instant::now).elapsed();
        // (only behind another window: it may be back any moment)
        let wait = if self.win.is_minimized() || phone_tray::IN_TRAY.load(Ordering::SeqCst) { 10 } else { 60 };
        if self.put_away || since < Duration::from_secs(wait) {
            return;
        }
        self.put_away = true;
        self.viz_res = None;
        self.arts_keep(1);
        let mut gone = self.covers.rest();
        gone.append(&mut self.stale_images);
        self.win.forget_images(&gone);
        #[cfg(feature = "test-hook")]
        self.note(format!("put away {} pictures", gone.len()));
    }

    /// Something moves by itself.
    pub fn animating(&self) -> bool {
        if self.hidden {
            return false;
        }
        let reduce = self.reduced();
        let lyrics = self.st.playing || self.lyr_manual.is_some();
        self.now_moving()
            || self.drag.is_some()
            || (self.scroll - self.scroll_to).abs() > 0.5
            // (the stage paused, its way out faded: a still picture)
            || (self.now_open && !reduce && self.now_living() && !(self.staged() && !self.st.playing && !self.stage.stirring()))
            || (self.staged() && (self.st.playing || self.stage.stirring() || self.stage.making))
            || (self.now_open && self.now_panel == Some(Panel::Lyrics) && lyrics)
            || (!self.now_open && self.set.gif_everywhere && self.gif.is_some() && !reduce)
            || (!self.now_open && self.panel == Some(Panel::Lyrics) && self.st.playing)
            || self.toast.is_some()
            || self.liquid_moving()
            // (a crossfade of the songs: the picture and the words go over with the sound)
            || (self.xf.is_some() && (self.now_open || self.panel == Some(Panel::Lyrics)))
    }

    /// The background of "Now playing" moves now.
    fn now_living(&self) -> bool {
        match self.set.background.as_str() {
            "plain" | "blur" => self.motion.is_some(),
            "cover" | "gif" | "video" => true,
            // the visualizer stops with the sound
            _ => self.motion.is_some() || self.st.playing || !self.viz.frame().still() || self.motion_viz.energy > 0.0,
        }
    }

    /// Starts or stops the timer of the animations and the analysis of the sound.
    pub fn kick(&mut self, cx: &mut Cx) {
        let on = self.animating();
        // (the stage listens too: a heavy bass shakes its letters)
        let viz = on && self.now_open && ((self.viz_style().is_some() && self.now_living()) || (self.staged() && self.st.playing && !self.reduced()));
        self.viz.set(if viz { 60 } else { 0 });
        // the visualizer gives the beat itself; the glass's background alone drifts slowly: a slower beat
        // (Windows' timers tick every 15.6 ms: 16 waits two ticks, about 32 images a second, enough for a background;
        // the stage's words land in a quarter of a second and want every tick, about 64)
        let ms = if on && !viz {
            if self.staged() { 15 } else { 16 }
        } else if !on && self.ambient_drifting() {
            66
        } else {
            0
        };
        if ms != self.anim_ms {
            self.anim_ms = ms;
            self.anim_on = ms == 16 || ms == 15;
            cx.timer(ANIM, (ms > 0).then_some(ms));
            cx.repaint();
        }
    }

    /// After an image: the next one at once while something travels (Direct2D waits for the screen by itself).
    fn after_paint(&mut self) {
        // (asked again by each image that draws the bars: the seek bar may leave the screen while they rise)
        let rising = std::mem::take(&mut self.waves.rising);
        if (self.now_moving() || rising) && !self.hidden {
            self.win.repaint();
        }
        self.paints += 1;
    }

    /// Minimised, in the tray, on another desktop, or wholly behind another window (a game, a film): nothing to animate for.
    fn check_hidden(&mut self) {
        self.hidden = if self.win.is_minimized() || phone_tray::IN_TRAY.load(Ordering::SeqCst) { true } else { self.cover_check && covered(self.win.hwnd) };
    }
}

/// Windows' "show animations" is off.
fn windows_reduces_motion() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW};
    let mut on = windows::core::BOOL(1);
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some(&mut on as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    !on.as_bool()
}

/// The window is not on screen at all: cloaked (another desktop), or behind the window in front.
fn covered(hwnd: windows::Win32::Foundation::HWND) -> bool {
    use windows::Win32::{
        Foundation::RECT,
        Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
        UI::WindowsAndMessaging::{GWL_EXSTYLE, GetClassNameW, GetForegroundWindow, GetWindowLongW, IsWindowVisible, WS_EX_LAYERED, WS_EX_TRANSPARENT},
    };
    unsafe {
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4);
        if cloaked != 0 || !IsWindowVisible(hwnd).as_bool() {
            return true;
        }
        let front = GetForegroundWindow();
        if front == hwnd || front.is_invalid() || !IsWindowVisible(front).as_bool() {
            return false;
        }
        // the desktop is behind everything; what can be seen through does not hide
        let mut name = [0u16; 64];
        let n = GetClassNameW(front, &mut name) as usize;
        let class = String::from_utf16_lossy(&name[..n]);
        let style = GetWindowLongW(front, GWL_EXSTYLE) as u32;
        if matches!(class.as_str(), "Progman" | "WorkerW" | "XamlExplorerHostIslandWindow" | "ForegroundStaging")
            || style & (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) != 0
        {
            return false;
        }
        let bounds = |h| {
            let mut r = RECT::default();
            DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as *mut _, size_of::<RECT>() as u32).is_ok().then_some(r)
        };
        match (bounds(hwnd), bounds(front)) {
            (Some(a), Some(b)) => b.left <= a.left && b.top <= a.top && b.right >= a.right && b.bottom >= a.bottom,
            _ => false,
        }
    }
}

impl Handler for App {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        // (minimised, Windows still asks for an image, of the size of a title: no page can be laid out in it)
        if self.win.is_minimized() {
            c.clear(self.pal.bg);
            return;
        }
        let start = Instant::now();
        let moving = self.now_moving();
        let since = (start - self.paint_at).as_secs_f32();
        self.paint_at = start;
        #[cfg(feature = "test-hook")]
        let scrolling = (self.scroll - self.scroll_to).abs() > 0.5;
        self.paint_all(c, cx);
        #[cfg(feature = "test-hook")]
        if let Some((path, size @ None)) = &mut self.shoot
            && let Some((w, h, px)) = c.picture()
            && std::fs::write(path, &px).is_ok()
        {
            *size = Some((w, h));
        }
        self.forget_old_bitmaps(c);
        #[cfg(feature = "test-hook")]
        if let Some(mut f) = self.xf_frame.take()
            && self.xf_log.len() < 4000
        {
            // (each image of a crossfade, or of a late music video fading in: its numbers, then the time to draw it)
            // [ms since the window started, the mix heard (engine), the mix used, picture, words, words with lines on
            //  screen, the late video's own fade-in, that video drawn, ms to draw]
            f[0] = (start.saturating_duration_since(self.t0).as_secs_f64() * 1000.0 * 10.0).round() / 10.0;
            let mut row = [0.0; 9];
            row[..8].copy_from_slice(&f);
            row[8] = (start.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0;
            self.xf_log.push(row);
        }
        if moving && self.frames.len() < 600 {
            self.frames.push((since, start.elapsed().as_secs_f32()));
        }
        #[cfg(feature = "test-hook")]
        if scrolling && self.scroll_frames.len() < 600 {
            self.scroll_frames.push((since, start.elapsed().as_secs_f32()));
        }
    }

    fn event(&mut self, ev: Event, cx: &mut Cx) {
        self.handle(ev, cx);
        self.kick(cx);
    }

    fn area(&self, p: Pt) -> Area {
        match self.hits.at(p) {
            Some(Hit::Max) => Area::MaxButton,
            Some(Hit::Min | Hit::Close) => Area::Control,
            Some(_) => Area::Client,
            None if p.y < 40.0 && !self.now_open && self.modal.is_none() => Area::Caption,
            None if self.full.is_some() => Area::Client,
            None if self.now_open && p.y < 40.0 => Area::Caption,
            None => Area::Client,
        }
    }

    fn cursor(&self, p: Pt) -> Cursor {
        match self.hits.at(p) {
            Some(Hit::Min | Hit::Max | Hit::Close) | None => Cursor::Arrow,
            Some(Hit::SearchBox | Hit::ModalField | Hit::Find | Hit::Nothing) => Cursor::Arrow,
            Some(_) => Cursor::Hand,
        }
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

impl App {
    fn handle(&mut self, ev: Event, cx: &mut Cx) {
        self.me_event(&ev);
        match ev {
            Event::MouseMove { p, .. } => {
                self.artists.mouse = Some(p);
                if self.staged() {
                    // the way out of the stage comes back with the pointer
                    self.stage.stirred = Instant::now();
                    cx.repaint();
                }
                if self.liquid_mouse(Some(p)) {
                    cx.repaint();
                }
                if let Some(d) = self.drag.clone() {
                    self.drag_to(d, p, cx);
                    return;
                }
                if !self.maybe_drag_queue(p, cx) {
                    self.maybe_drag_rows(p, cx);
                }
                if self.drag.is_some() {
                    return;
                }
                let h = self.hits.at(p).cloned();
                // (the seek bar tells the time under the pointer)
                if h != self.hover || h == Some(Hit::Seek) {
                    self.hover = h;
                    cx.repaint();
                }
            }
            Event::MouseLeave => {
                self.artists.mouse = None;
                self.liquid_mouse(None);
                self.hover = None;
                cx.repaint();
            }
            Event::MouseDown { p, button: Button::Left, clicks, mods } => {
                let h = self.hits.at(p).cloned();
                self.press_mods = mods;
                self.press_at = Some(p);
                // a menu closes on any click outside it
                if self.menu.is_some() && !matches!(h, Some(Hit::MenuItem(_))) {
                    self.menu = None;
                    cx.repaint();
                    return;
                }
                // (a press elsewhere closes the field of the list; what it found stays)
                if self.edit_for == Some("find") && !matches!(h, Some(Hit::Find | Hit::FindClear)) {
                    self.edit_for = None;
                }
                if self.edit_for.is_some_and(|f| accounts::FIELDS.contains(&f) && h != Some(Hit::Acc(accounts::On::Field(f)))) {
                    self.edit_for = None;
                }
                self.pressed = h.clone();
                self.press_squish(h.as_ref());
                if let Some(h) = &h
                    && let Some(d) = self.drag_start(h, p)
                {
                    if matches!(d, Drag::Volume) {
                        self.set.keep_volume();
                    }
                    self.drag = Some(d.clone());
                    cx.capture(true);
                    self.drag_to(d, p, cx);
                    return;
                }
                if clicks == 2
                    && let Some(Hit::Row(i)) = h
                {
                    self.play_rows(i, cx);
                    self.pressed = None;
                    self.press_at = None;
                }
                cx.capture(true);
                cx.repaint();
            }
            Event::MouseUp { p, button: Button::Left, .. } => {
                cx.capture(false);
                self.release_squish();
                self.press_at = None;
                if let Some(d) = self.drag.take() {
                    self.pressed = None;
                    self.drag_end(d, p, cx);
                    cx.repaint();
                    return;
                }
                let up = self.hits.at(p).cloned();
                if let (Some(a), Some(b)) = (self.pressed.take(), up)
                    && a == b
                {
                    self.act(a, p, cx);
                }
                cx.repaint();
            }
            Event::MouseDown { p, button: Button::Right, .. } => {
                let h = self.hits.at(p).cloned();
                match h {
                    Some(Hit::Row(i) | Hit::RowMore(i) | Hit::RowPlay(i)) => self.row_menu(i, p, cx),
                    Some(Hit::NavPlaylist(id)) => self.playlist_menu(&id, p, cx),
                    Some(Hit::QueueRow(i)) => self.queue_menu(i, p, cx),
                    _ => {}
                }
            }
            Event::MouseDown { button: Button::Back, .. } => self.nav_back(cx),
            Event::MouseDown { button: Button::Forward, .. } => self.nav_forward(cx),
            Event::Wheel { p, dy, mods, .. } => self.wheel(p, dy, mods.ctrl, cx),
            Event::Key { vk, mods, .. } => self.key(vk, mods, cx),
            Event::EditChanged(text) => match self.edit_for {
                Some("search") => self.search_typed(text, cx),
                Some("find") => self.find_typed(text, cx),
                Some("modal") => {
                    self.modal_text = text;
                    cx.repaint();
                }
                Some("share_desc" | "share_by") => self.share_typed(text, cx),
                Some(f) if tags::FIELDS.contains(&f) => self.tags_typed(&text, cx),
                Some(f) if smart::FIELDS.contains(&f) => self.smart_typed(&text, cx),
                Some(f) if accounts::FIELDS.contains(&f) => self.acc_typed(text, cx),
                _ => {}
            },
            Event::EditKey { vk: 0x0D, .. } => match self.edit_for {
                Some("search") => {
                    cx.timer(TYPED, None);
                    self.remember_search();
                    self.run_search(cx);
                }
                Some("modal") => self.act(Hit::ModalOk, Pt { x: 0.0, y: 0.0 }, cx),
                Some(f) if tags::FIELDS.contains(&f) || smart::FIELDS.contains(&f) => self.act(Hit::ModalOk, Pt { x: 0.0, y: 0.0 }, cx),
                Some(f) if accounts::FIELDS.contains(&f) => self.acc_enter(cx),
                // (the first song found)
                Some("find") if !self.rows.is_empty() => self.play_rows(0, cx),
                _ => {}
            },
            Event::EditKey { vk: 0x1B, .. } if self.edit_for == Some("find") && self.modal.is_none() => self.find_clear(cx),
            Event::EditKey { vk: 0x09, mods } if self.edit_for.is_some_and(|f| tags::FIELDS.contains(&f)) => {
                self.tags_tab(mods.shift, cx);
                cx.handled();
            }
            Event::EditKey { vk: 0x09, .. } if self.edit_for.is_some_and(|f| accounts::FIELDS.contains(&f)) => {
                self.acc_tab(cx);
                cx.handled();
            }
            // (Tab, from a field of the page or of a smart playlist's rules: it goes to the next control, and this field closes)
            Event::EditKey { vk: 0x09, .. } if self.edit_for.is_some_and(|f| matches!(f, "find" | "search") || smart::FIELDS.contains(&f)) => {
                self.edit_for = None;
                cx.repaint();
            }
            // (down, from the field: into the songs found)
            Event::EditKey { vk: 0x28, .. } if self.edit_for == Some("find") => {
                cx.after(|w| w.edit_hide());
                self.edit_for = None;
                self.pick_none();
                self.pick_step(true, false, cx);
                cx.handled();
            }
            Event::EditKey { vk: 0x1B, .. } => {
                if self.modal.is_some() {
                    self.close_modal(cx);
                } else {
                    cx.after(|w| w.edit_hide());
                    self.edit_for = None;
                }
            }
            Event::Timer(TICK) => self.tick(cx),
            Event::Timer(JAM) => self.jam_pump(cx),
            Event::Timer(ANIM) => {
                self.drag_scroll(cx);
                self.queue_drag_scroll(cx);
                cx.repaint();
            }
            Event::Timer(overlay::TIMER) => self.overlay_tick(cx),
            Event::Timer(TYPED) => {
                cx.timer(TYPED, None);
                self.run_search(cx);
            }
            Event::TaskbarCreated => phone_tray::again(self.win.hwnd),
            Event::Opened(text) => {
                self.win.bring_to_front();
                self.open_args(&text, cx);
            }
            Event::Close => {
                self.mini_close(cx);
                crate::today::closing(self.current());
                self.recap_finish();
                self.acc_close();
                self.save_queue();
                if let Some(j) = &mut self.jam {
                    j.s.leave();
                }
                self.lib.save();
                self.acc_saved();
                self.set.save();
            }
            Event::SystemTheme => {
                self.win_reduce = windows_reduces_motion();
                if self.set.theme == "system" {
                    self.set_theme();
                }
                cx.repaint();
            }
            Event::Active(false) => {
                // a drag cannot end in another window
                self.cancel_row_drag(cx);
                self.cancel_queue_drag(cx);
                cx.repaint();
            }
            Event::Resized | Event::Scale | Event::Active(true) => {
                self.check_hidden();
                cx.repaint();
            }
            _ => {}
        }
    }

    /// Files given on the command line (or dropped on the icon): played.
    pub fn open_args(&mut self, text: &str, cx: &mut Cx) {
        // an invite link (a page, Discord): nothing else of the line counts
        let parts = split_args(text);
        if parts.iter().any(|p| !p.starts_with(STARTED)) {
            self.me_skip();
        }
        if let Some(link) = parts.iter().find(|p| p.starts_with("plume-music:")) {
            self.jam_opened(link, cx);
            return;
        }
        let at = parts.iter().find_map(|p| p.strip_prefix(STARTED)?.parse().ok());
        // (else now, on the same clock: since 1601)
        let at = at.unwrap_or_else(|| (std::time::UNIX_EPOCH.elapsed().unwrap_or_default().as_millis() as u64) + 11_644_473_600_000);
        let mut keys = Vec::new();
        for part in parts {
            let p = std::path::PathBuf::from(&part);
            if p.is_file() && crate::m3u::is_list(&p) {
                self.import_list(&p, cx);
                return;
            }
            if p.is_file()
                && let Some(t) = crate::library::read_file(&p)
            {
                // (its tags as they are now; the song known by this file, whatever its capitals)
                if self.lib.tracks.contains_key(&t.key) {
                    self.lib.upsert(t.clone());
                }
                keys.extend(self.lib.take_in(vec![t]));
            }
        }
        if keys.is_empty() {
            return;
        }
        // several files opened from Explorer come one by one, each from its own copy of the program: one queue
        let same = self.opened.take().filter(|o| at + BURST > o.from && at < o.to + BURST && !self.in_jam() && self.queue.len() == o.len);
        if same.is_some() {
            self.open_more(keys, cx);
        } else {
            self.play_list(keys, 0, String::new(), cx);
        }
        self.opened = Some(Opened { from: same.as_ref().map_or(at, |o| o.from.min(at)), to: same.map_or(at, |o| o.to.max(at)), len: self.queue.len() });
    }

    fn tick(&mut self, cx: &mut Cx) {
        self.check_hidden();
        self.away_tick();
        self.stage_tick();
        self.waves_wanted();
        self.phone_tick();
        phone_tray::tick(self.win.hwnd);
        if !self.overlay_tried {
            self.overlay_tried = true;
            self.overlay_init();
        }
        self.overlay_keys_tick(cx);
        let st = self.engine.status();
        let changed = (st.pos - self.st.pos).abs() > 0.2 || st.playing != self.st.playing || st.buffering != self.st.buffering || st.dur != self.st.dur;
        self.st = st;
        self.cross_frame();
        self.words_ahead();
        self.clip_update();
        let any = !self.queue.is_empty();
        if let Some(t) = &mut self.thumb {
            t.update(self.st.playing, any);
        }
        self.tools_tick();
        self.output_tick(cx);
        self.wait_tick(cx);
        self.ahead_tick();
        self.words_tick();
        self.foryou_tick(cx);
        self.homemix_tick();
        self.community_tick(cx);
        self.recap_tick();
        self.acc_tick(cx);
        self.me_tick(cx);
        self.mini_tick();
        if changed {
            // (the animations repaint by themselves)
            if !self.hidden {
                cx.repaint();
            }
            self.update_smtc();
        }
        // sleep timer
        if let Some(at) = self.sleep_at
            && Instant::now() >= at
        {
            self.sleep_at = None;
            // (in a Jam: this person goes, the others go on)
            self.jam_leave(cx);
            self.set_playing(false, cx);
        }
        if self.toast.as_ref().is_some_and(|(_, at)| at.elapsed() > self.toast_time()) {
            self.toast = None;
            cx.repaint();
        }
        // files are written when nothing travels on screen
        if self.queue_dirty && !self.now_moving() {
            self.queue_dirty = false;
            self.save_queue();
        }
        if self.lib.dirty && !self.now_moving() {
            static LAST: Mutex<Option<Instant>> = Mutex::new(None);
            let mut l = LAST.lock().unwrap();
            if l.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
                *l = Some(Instant::now());
                self.rows_for = None;
                self.smart_fill();
                self.lib.save();
                self.acc_saved();
                self.me_changed();
            }
        }
        let day = crate::library::now() / 86_400;
        if self.smart_day != day {
            self.smart_day = day;
            self.smart_fill();
        }
        self.kick(cx);
    }

    pub fn close_modal(&mut self, cx: &mut Cx) {
        // closing an import under way stops it
        if matches!(self.modal, Some(Modal::Import { stage: ImportStage::Reading | ImportStage::Scrolling { .. } | ImportStage::Matching { .. } }))
            && let Some(stop) = &self.import_stop
        {
            stop.store(true, Ordering::SeqCst);
        }
        self.modal = None;
        self.others = None;
        if self.edit_for.is_some_and(|f| matches!(f, "modal" | "share_desc" | "share_by") || tags::FIELDS.contains(&f) || smart::FIELDS.contains(&f)) {
            self.edit_for = None;
            cx.after(|w| w.edit_hide());
        }
        cx.repaint();
    }

    fn key(&mut self, vk: u16, mods: plume_ui::Mods, cx: &mut Cx) {
        // (the page of the first start: Tab and Enter are the window's own)
        if self.me.first {
            return;
        }
        self.ring_list();
        // (the window has the keyboard: the field of the list has not any more)
        if self.edit_for == Some("find") {
            self.edit_for = None;
        }
        // an open menu takes the arrows and Enter; the queue, once chosen, its own keys
        if self.menu.is_some() && self.menu_key(vk, cx) {
            cx.handled();
            return;
        }
        if self.modal.is_none() && !mods.ctrl && !mods.alt && self.lyrics_key(vk, cx) {
            cx.handled();
            return;
        }
        if self.modal.is_none() && self.queue_key(vk, mods, cx) {
            cx.handled();
            return;
        }
        match (vk, mods.ctrl, mods.shift) {
            // Tab: first the queue, when it is shown; then every control in turn (the window's own Tab)
            (0x09, false, false)
                if self.modal.is_none()
                    && self.menu.is_none()
                    && self.win.ring().is_none()
                    && self.qs.sel.is_none()
                    && self.queue_shown()
                    && self.queue.len() > self.qpos + 1 =>
            {
                self.qs.sel = Some(self.qpos + 1);
                self.pick_none();
                cx.handled();
            }
            (0x09, false, _) => self.qs.sel = None,
            // the menu key, Shift+F10: the menu of the song picked (or playing)
            (0x5D, false, _) | (0x79, false, true) if self.modal.is_none() && self.menu.is_none() => {
                self.menu_for_selection(cx);
                cx.handled();
            }
            // Alt + Enter: what is known of the song picked, else of the one playing
            (0x0D, false, false) if mods.alt => {
                if self.modal.is_none() {
                    self.song_open_picked(cx);
                }
                cx.handled();
            }
            (0x20, false, _) => self.toggle_play(cx),
            (0x27, true, _) | (0xB0, _, _) => self.skip(1, cx),
            (0x25, true, _) | (0xB1, _, _) => self.skip(-1, cx),
            // Alt + up, down: the selected songs in their playlist; up, down: the selection
            (0x26 | 0x28, false, false) if mods.alt && !self.now_open => {
                self.nudge(vk == 0x28, cx);
                cx.handled();
            }
            (0x26 | 0x28, false, _) if !mods.alt && !self.now_open && self.modal.is_none() => self.pick_step(vk == 0x28, mods.shift, cx),
            (0x0D, false, _) if !self.now_open && self.modal.is_none() => {
                if let Some(i) = self.sel {
                    self.play_rows(i, cx);
                }
            }
            (0x41, true, _) if !self.now_open => self.pick_all(cx), // Ctrl+A
            (0x5A, true, _) => self.undo_last(cx),                  // Ctrl+Z
            (0xB3, _, _) => self.toggle_play(cx),
            (0x27, false, true) => self.seek_by(10.0),
            (0x25, false, true) => self.seek_by(-10.0),
            (0x26, true, _) => self.change_volume(0.05),
            (0x28, true, _) => self.change_volume(-0.05),
            (0x4C, true, _) if self.now_open => self.toggle_now_panel(Panel::Lyrics), // Ctrl+L
            (0x4C, true, _) => self.toggle_panel(Panel::Lyrics, cx),
            // Ctrl+Shift+F: the field of the list on screen
            (0x46, true, true) if self.list_name().is_some() && !self.now_open && self.modal.is_none() => self.act(Hit::Find, Pt { x: 0.0, y: 0.0 }, cx),
            (0x4D, true, _) => self.mini_toggle(cx), // Ctrl+M
            (0x46, true, _) | (0x4B, true, _) => {
                // Ctrl+F, Ctrl+K: search
                self.go(View::Search, cx);
                self.focus_search();
            }
            (0x53, true, _) => {
                // Ctrl+S: shuffle
                self.toggle_shuffle(cx);
            }
            (0x52, true, _) => self.cycle_repeat(cx),
            // (the field shown again with this dialog's text: one already open kept its own, which OK then took)
            (0x49, true, _) => {
                // Ctrl+I
                self.open_import(None, cx);
                self.edit_shown = None;
            }
            (0x4E, true, _) => {
                self.modal = Some(Modal::NewPlaylist { with: None });
                self.modal_text = crate::i18n::fill(tr("My playlist #{n}"), &[&(self.lib.playlists.len() + 1).to_string()]);
                self.edit_for = Some("modal");
                self.edit_shown = None;
            }
            (0x7A, _, _) => {
                // F11: "Now playing" in full screen, and back to the window (still on "Now playing")
                if self.full.is_some() {
                    self.set_fullscreen(false);
                } else {
                    self.show_now(true);
                    self.set_fullscreen(true);
                    cx.after(|w| w.edit_hide());
                }
            }
            (0x1B, _, _) => {
                if self.cancel_row_drag(cx) || self.cancel_queue_drag(cx) {
                } else if self.menu.is_some() {
                    self.menu = None;
                } else if self.modal.is_some() {
                    self.close_modal(cx);
                } else if self.staged() {
                    self.toggle_stage();
                } else if self.full.is_some() {
                    self.set_fullscreen(false);
                } else if self.qs.sel.is_some() {
                    self.qs.sel = None;
                } else if self.now_open {
                    self.show_now(false);
                } else if self.picked.len() > 1 {
                    self.pick_none();
                }
            }
            (0x25, false, false) if mods.alt => self.nav_back(cx),
            (0x27, false, false) if mods.alt => self.nav_forward(cx),
            // K: the stage (the video and the words alone)
            (0x4B, false, false) if !mods.alt && self.now_open => self.toggle_stage(),
            (0x4C, false, false) if !mods.alt => {
                if let Some((_, k)) = self.cur.clone() {
                    self.toggle_like(&k, cx);
                }
            }
            _ => {}
        }
        cx.repaint();
    }

    fn wheel(&mut self, p: Pt, dy: f32, ctrl: bool, cx: &mut Cx) {
        if ctrl || self.me.first {
            return;
        }
        // over the volume: the volume
        if matches!(self.hits.at(p), Some(Hit::Volume | Hit::Mute)) {
            self.change_volume(dy * 0.05);
            cx.repaint();
            return;
        }
        if matches!(self.modal, Some(Modal::Lyrics)) {
            self.scroll_others(dy);
            cx.repaint();
            return;
        }
        if self.share_wheel(p, dy) {
            cx.repaint();
            return;
        }
        // over the sidebar, when it holds more than it shows: the sidebar (paint.rs `paint_sidebar`)
        if self.modal.is_none() && !self.now_open && self.side_max > 0.0 && self.side_room.contains(p) {
            self.side_scroll = (self.side_scroll - dy * 54.0).clamp(0.0, self.side_max);
            cx.repaint();
            return;
        }
        let shown = if self.now_open { self.now_panel } else { self.panel };
        if shown == Some(Panel::Jam) && self.modal.is_none() && self.jam_rect.contains(p) {
            self.jam_wheel(dy);
            cx.repaint();
            return;
        }
        if shown == Some(Panel::Queue) && self.modal.is_none() && self.qs.rect.contains(p) {
            self.queue_wheel(dy);
            cx.repaint();
            return;
        }
        let lyrics = shown == Some(Panel::Lyrics);
        if lyrics && self.modal.is_none() && self.lyr_rect.contains(p) {
            self.scroll_lyrics(dy);
            cx.repaint();
            return;
        }
        if self.now_open || self.modal.is_some() {
            return;
        }
        let max = (self.content_h - self.view_h).max(0.0);
        self.scroll_to = (self.scroll_to - dy * 120.0).clamp(0.0, max);
        // (Tab scrolls to the control it goes to: there at once)
        if self.reduced() || self.win.ring().is_some() {
            self.scroll = self.scroll_to;
        }
        cx.repaint();
    }
}

/// The text in the clipboard.
pub fn clipboard_text(hwnd: windows::Win32::Foundation::HWND) -> Option<String> {
    use windows::Win32::{
        Foundation::{HANDLE, HGLOBAL},
        System::{
            DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard},
            Memory::{GlobalLock, GlobalUnlock},
        },
    };
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        OpenClipboard(Some(hwnd)).ok()?;
        let text = (|| {
            let h: HANDLE = GetClipboardData(CF_UNICODETEXT).ok()?;
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if p.is_null() {
                return None;
            }
            let mut n = 0;
            while *p.add(n) != 0 && n < 4_000_000 {
                n += 1;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
            let _ = GlobalUnlock(g);
            Some(s)
        })();
        let _ = CloseClipboard();
        text
    }
}

/// Files opened from outside: when their copies of the program were started, and the queue they made.
struct Opened {
    /// The first and the last one.
    from: u64,
    to: u64,
    len: usize,
}

/// Files opened one after the other within this are one selection (milliseconds, `STARTED`).
const BURST: u64 = 1500;
/// Written before the moment a copy of the program was started, in what it hands over: on a slow PC the files of one
/// selection arrive seconds apart.
pub const STARTED: &str = "started:";

/// Splits a command line into its arguments (quotes kept together).
pub fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for ch in s.chars() {
        match ch {
            '"' => quoted = !quoted,
            ' ' if !quoted => {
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
