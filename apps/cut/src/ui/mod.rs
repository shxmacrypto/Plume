//! Plume Cut's window, drawn by hand (Direct2D): the start screen (new project, recent projects) and the editor —
//! media bin on the left, the preview in the middle, the selected clip's properties on the right, the timeline
//! below. Probing, thumbnails, frames and the export run on worker threads and report here.

pub mod draw;
mod panels;
mod props;
mod timeline;

use crate::{
    captions,
    export::{self, Spec},
    ffmpeg::{self, Ctl, Frame},
    i18n::tr,
    model::{self, History, Id, MediaKind, Project, TextStyle, TrackKind},
    preview::{Cache, Grabber, Key, Player},
    project::{self, Card},
    quiet,
    render::Codec,
    settings::Settings,
    source, tools,
    voice::{Recorder, Take},
};
use plume_ui::{Area, Button, Canvas, Color, Cursor, Cx, Event, Gfx, Handler, Hits, Mods, PaintCx, Pt, Rect, Window};
use std::{
    any::Any,
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, Condvar, Mutex},
    time::{Duration, Instant},
};
use windows::Win32::Graphics::Imaging::IWICImagingFactory;

pub const TICK: usize = 1;
/// Runs while the mouse holds something past an end of the timeline (`App::edge_step`).
pub const EDGE: usize = 2;
/// Moves on a film that plays while the window is minimised: nothing is painted then.
pub const AWAY: usize = 3;
/// The pictures of a video's filmstrip.
pub const STRIP: usize = 24;
pub const TOP_H: f32 = plume_ui::parts::TITLE_H;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Start,
    Edit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialog {
    Export,
    Help,
    Settings,
    /// "Remove this track?" for a track holding clips (its id).
    RemoveTrack(Id),
    /// The project could not be written: save it elsewhere, leave without it, or stay (`App::then`).
    Unsaved,
    /// Closing while an export runs: go on with it, or stop it.
    Exporting,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinTab {
    Media,
    Text,
    Transitions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tab {
    Picture,
    Sound,
    Speed,
    Colour,
    Text,
    Style,
    Motion,
}

/// A value of a clip (or of the project) set with a slider.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Prop {
    Scale,
    X,
    Y,
    Rotation,
    Opacity,
    CropL,
    CropT,
    CropR,
    CropB,
    Volume,
    FadeIn,
    FadeOut,
    Speed,
    Brightness,
    Contrast,
    Saturation,
    TextSize,
    BgOpacity,
    AnimLen,
    TransLen,
}

/// Handles of the picture selected in the preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    Body,
    Corner(u8),
    Rotate,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    Min,
    Max,
    Close,
    Home,
    Help,
    Gear,
    Export,
    Undo,
    Redo,
    // start screen
    NewProject,
    OpenProject,
    Recent(usize),
    // bin
    Import,
    Media(Id),
    MediaAdd(Id),
    MediaMusic(Id),
    /// Shows where a file that was not found is now.
    MediaFind(Id),
    /// An entry of the menu of a file of the bin (right click).
    MediaMenu(&'static str, Id),
    TextPreset(usize),
    TransPreset(usize),
    InstallTools,
    // preview
    PreviewArea,
    Handle(Handle),
    Play,
    StepBack,
    StepFwd,
    Aspect,
    // properties
    Slider(Prop),
    /// The number of a slider (a click types another), and the arrow back to its usual value.
    Value(Prop),
    Reset(Prop),
    Chip(&'static str, usize),
    Toggle(&'static str),
    Swatch(&'static str, usize),
    Field(&'static str),
    Action(&'static str),
    // timeline
    Tool(&'static str),
    ZoomBar,
    Ruler,
    TrackArea,
    TrackMute(usize),
    TrackHide(usize),
    /// Opens the menu of tracks: from the tools (None) or from a track's name (its id).
    TrackMenu(Option<Id>),
    TrackAdd(TrackKind),
    TrackRemove(Id),
    Clip(Id),
    TrimL(Id),
    TrimR(Id),
    TransMark(Id),
    /// The name of the project, in the title bar: opens its menu; an entry of it.
    Project,
    ProjectMenu(&'static str),
    /// An entry of the menu of a clip (right click).
    ClipMenu(&'static str),
    // dialogs
    DialogBg,
    DialogCard,
    Toast,
}

/// The menu open over the window, and what it opened under.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Menu {
    /// The languages: the line under the mouse or the arrow keys.
    Lang(usize),
    /// The shape of the frame.
    Aspect(Rect),
    /// The tracks: the track it was opened on (None: from the tools).
    Track(Option<Id>, Rect),
    /// What can be done with the clips selected.
    Clip(Pt),
    /// The project: save it elsewhere, its captions.
    Project(Rect),
    /// A file of the bin.
    Media(Id, Pt),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Tools {
    Ready,
    Missing,
    /// Another program is fetching it (Plume Suite, right after it installed this app): it will be there soon.
    Coming,
    /// Download progress, 0..1.
    Installing(f32),
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum ExportState {
    Idle,
    Running { frac: f64, note: String, started: Instant },
    Done { path: PathBuf, size: u64 },
    Failed(String),
}

/// What was asked for when the project could not be saved: done once the question is answered (`Dialog::Unsaved`).
#[derive(Clone, Debug, PartialEq)]
pub enum Then {
    Close,
    Home,
    New,
    Open(PathBuf),
    /// A command line (files from File Explorer, another program).
    Args(String),
}

/// One autosave of `p` into `file`: written, `dirty` cleared; not written, it stays changed (tried again a moment
/// later). What to tell the person comes back: the failure once (`failed` remembers it was said), then "Saved" when it
/// works again.
pub fn autosave(p: &Project, file: &Path, dirty: &mut Option<Instant>, failed: &mut bool) -> Option<String> {
    match project::save(p, file) {
        Ok(()) => {
            *dirty = None;
            std::mem::take(failed).then(|| tr("Saved").to_string())
        }
        Err(e) => {
            *dirty = Some(Instant::now());
            (!std::mem::replace(failed, true)).then(|| crate::i18n::fill(tr("Could not save: {a}"), &[&e.to_string()]))
        }
    }
}

/// A project of the start screen. Its place in `App::cards` never changes while the screen is shown (`Hit::Recent`).
pub struct Recent {
    pub file: PathBuf,
    pub card: Look,
}

/// What a thread found of a recent project.
#[derive(Clone, Debug, PartialEq)]
pub enum Look {
    /// Not known yet: it is shown under the name of its file.
    Waiting,
    Gone,
    There(Card),
}

/// A file read for an import.
struct Read {
    path: PathBuf,
    media: Result<model::Media, String>,
    /// It is not as it was when it was last read.
    changed: bool,
}

/// An answer that waits for the mouse to let go of the project (`App::later`).
type Later = Box<dyn FnOnce(&mut App, &mut Cx)>;

/// A project read from its file, or why it is not.
type Loaded = Result<Project, String>;

/// How long the window waits for a project it opens: nearly all are read by then, and the others come later without
/// holding it.
const READ_WAIT: Duration = Duration::from_millis(250);

/// What the mouse is doing after a press.
pub enum Drag {
    None,
    Scrub,
    Move {
        ids: Vec<Id>,
        grab: i64,
        grab_track: usize,
        before: Box<Project>,
        moved: bool,
        start: Pt,
    },
    /// `off`: from the mouse to the edge when it was pressed, in frames.
    TrimL {
        id: Id,
        off: i64,
        start: Pt,
        before: Box<Project>,
    },
    TrimR {
        id: Id,
        off: i64,
        start: Pt,
        before: Box<Project>,
    },
    FromBin {
        media: Id,
        start: Pt,
        on: bool,
    },
    Slider {
        prop: Prop,
        track: Rect,
        before: Box<Project>,
    },
    Handle {
        handle: Handle,
        id: Id,
        start: Pt,
        orig: Box<model::Clip>,
        before: Box<Project>,
    },
    ZoomBar {
        track: Rect,
    },
}

impl Drag {
    /// The project as it was at the press, when the mouse holds a part of it: until the button is let go, that one is
    /// the person's, and `App::project` is only what is shown.
    pub fn before(&self) -> Option<&Project> {
        match self {
            Drag::Move { before, .. } | Drag::TrimL { before, .. } | Drag::TrimR { before, .. } | Drag::Slider { before, .. } | Drag::Handle { before, .. } => {
                Some(before)
            }
            Drag::None | Drag::Scrub | Drag::FromBin { .. } | Drag::ZoomBar { .. } => None,
        }
    }
}

/// Plume Cut's colours: the suite's (plume_ui::Theme), with the magenta of its icon.
#[derive(Clone)]
pub struct Pal {
    /// What the shared controls draw with.
    pub skin: plume_ui::Theme,
    pub bg: Color,
    pub card: Color,
    pub solid2: Color,
    pub fill: Color,
    pub line: Color,
    pub ring: Color,
    pub t1: Color,
    pub t2: Color,
    pub t3: Color,
    pub t4: Color,
    pub accent: Color,
    pub green: Color,
    pub red: Color,
    pub orange: Color,
}

impl Pal {
    pub fn new(dark: bool) -> Pal {
        let t = plume_ui::Theme::new(dark, plume_ui::look::accent(Some(if dark { Color::hex(0xee3fa6) } else { Color::hex(0xc2187e) })));
        Pal {
            bg: t.bg,
            card: t.card,
            solid2: t.solid2,
            fill: t.fill,
            line: t.sep,
            ring: t.ring,
            t1: t.t1,
            t2: t.t2,
            t3: t.t3,
            t4: t.t4,
            accent: t.accent,
            green: t.green,
            red: t.red,
            orange: t.orange,
            skin: t,
        }
    }
}

pub struct App {
    pub win: Window,
    #[allow(dead_code)]
    pub gfx: Rc<Gfx>,
    pub wic: IWICImagingFactory,
    pub pal: Pal,
    pub set: Settings,
    pub screen: Screen,
    pub dialog: Option<Dialog>,
    pub project: Project,
    pub file: Option<PathBuf>,
    pub history: History,
    pub dirty: Option<Instant>,
    pub selected: Vec<Id>,
    pub media_sel: Option<Id>,
    pub playhead: i64,
    pub tools: Tools,
    pub importing: usize,
    pub add_after_import: bool,
    pub thumbs: HashMap<Id, Arc<Frame>>,
    pub strips: HashMap<Id, Vec<Arc<Frame>>>,
    pub waves: HashMap<Id, Vec<f32>>,
    pub cache: Cache,
    pub grabber: Option<Grabber>,
    pub player: Option<Player>,
    /// J/K/L shuttle: frames a second (negative backwards); 0 still.
    pub shuttle: f64,
    pub shuttle_at: (Instant, i64),
    pub hits: Hits<Hit>,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
    pub mouse: Pt,
    pub drag: Drag,
    /// What came while the mouse held the project: done once it lets go.
    later: Vec<Later>,
    pub bin_tab: BinTab,
    pub tab: Tab,
    pub bin_scroll: f32,
    pub bin_h: f32,
    pub props_scroll: f32,
    pub props_h: f32,
    /// Timeline: pixels per frame, scroll (pixels), vertical scroll.
    pub zoom: f32,
    pub tl_scroll: f32,
    pub tl_vscroll: f32,
    pub tl_rect: Rect,
    /// Where the preview's frame is on screen.
    pub frame_rect: Rect,
    pub snap_line: Option<i64>,
    pub edit_for: Option<&'static str>,
    pub edit_shown: Option<&'static str>,
    pub toast: Option<(String, Instant)>,
    /// The file the toast is about: it can be shown in its folder.
    pub toast_file: Option<PathBuf>,
    /// A frame is being saved as a picture: one at a time.
    picturing: bool,
    /// The keys held at the last move of the mouse, and whether `EDGE` runs.
    pub held: Mods,
    pub edge_on: bool,
    pub export: ExportState,
    pub export_ctl: Option<Arc<Ctl>>,
    pub hw_label: Option<String>,
    pub log: Vec<String>,
    pub max_px: u32,
    pub slider_rects: HashMap<Prop, Rect>,
    /// The timeline's rows on screen: track index, top, height; and the x of frame 0 before scrolling.
    pub tl_rows: Vec<(usize, f32, f32)>,
    pub tl_x0: f32,
    /// Changes with each project opened: media ids start again in every project, so what was made for the
    /// last one (thumbnails, filmstrips, frames on their way) is told apart by it.
    pub generation: u64,
    assets: crate::assets::Assets,
    /// The recent projects as the start screen shows them, looked at on threads (`ask_cards`).
    pub cards: Vec<Recent>,
    /// The start screen was just opened: its projects are to be looked at.
    pub cards_new: bool,
    /// The number of the last look at them.
    cards_asked: u64,
    /// The last number given (to such a look, to a project asked for).
    asked: u64,
    /// The project being read (its number): the last one asked for is the one that opens.
    opening: Option<u64>,
    /// Counts the edits.
    edits: u64,
    /// Several edits under way that are one step of undo (`as_one`).
    one_step: bool,
    /// The playhead as last drawn, for the timeline to follow it.
    pub head_drawn: i64,
    /// Files to import once FFmpeg is there: in which project (`generation`), and on its timeline or not.
    waiting: Vec<(Vec<PathBuf>, bool, u64)>,
    /// Media drawn again: the timeline's small pictures of before are to be forgotten at the next drawing.
    pub redrawn: Vec<Id>,
    pub trim_left: bool,
    /// Typing in a field since this id was set: one undo step for it all.
    pub typing: Option<Id>,
    pub menu: Option<Menu>,
    /// The Language drop-down, as last drawn.
    pub lang_at: Rect,
    /// Clips copied (with their tracks), to paste in this project.
    pub clipboard: Vec<(Id, TrackKind, model::Clip)>,
    /// The slider whose value is being typed.
    pub value_prop: Option<Prop>,
    /// Pictures of the recent projects (None: asked for, or there is none).
    pub covers: HashMap<PathBuf, Option<Arc<Frame>>>,
    /// A thread is making some.
    pub covers_busy: bool,
    /// Small pictures as bitmaps of the window's surface (its identity first).
    pub bitmaps: (usize, HashMap<u64, windows::Win32::Graphics::Direct2D::ID2D1Bitmap>),
    /// The last save failed (said once; said again when it works).
    pub save_failed: bool,
    /// What waits for the answer to `Dialog::Unsaved`.
    pub then: Option<Then>,
    /// The window may close: the project is saved, or the person chose to leave it.
    pub closing: bool,
    /// The height of the timeline's rows as last drawn (to bring a new track into sight).
    pub tl_rows_h: f32,
    /// Where the texts of the frame shown were drawn.
    pub text_boxes: Vec<(Id, Rect)>,
    /// The voice being recorded.
    pub voice: Option<Take>,
    /// The person chose to stop the export and close.
    pub stop_export: bool,
}

pub const OTHER_KIND: &str = "This file is not of the same kind: a video replaces a video, a picture a picture, a sound a sound.";

/// The choices of the Language setting: Like Windows, then every language of Plume under its own name (code, label).
pub fn lang_choices() -> Vec<(&'static str, &'static str)> {
    std::iter::once(("system", tr("Like Windows"))).chain(plume_ui::lang::ALL.iter().map(|&(_, code, name)| (code, name))).collect()
}

/// Where a stored Language setting is in `lang_choices`; anything that is not a language of Plume is the first choice.
pub fn lang_index(code: &str) -> usize {
    let l = plume_ui::lang::Lang::parse(code);
    plume_ui::lang::ALL.iter().position(|a| Some(a.0) == l).map_or(0, |i| i + 1)
}

pub fn with_app(h: &mut dyn Handler) -> Option<&mut App> {
    h.as_any().downcast_mut::<App>()
}

pub fn muted() -> bool {
    std::env::var_os("PLUME_CUT_MUTE").is_some()
}

impl App {
    pub fn new(win: Window, gfx: Rc<Gfx>, dark_system: bool) -> App {
        let set = Settings::load();
        crate::i18n::set(&set.lang);
        let dark = match set.theme.as_str() {
            "dark" => true,
            "light" => false,
            _ => dark_system,
        };
        let wic: IWICImagingFactory = unsafe {
            windows::Win32::System::Com::CoCreateInstance(
                &windows::Win32::Graphics::Imaging::CLSID_WICImagingFactory,
                None,
                windows::Win32::System::Com::CLSCTX_INPROC_SERVER,
            )
        }
        .expect("WIC");
        let sender = win.sender();
        let assets = Self::asset_workers(win.sender());
        let grabber = Grabber::new(move |key, frame| {
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    match frame {
                        Some(f) if app.cache.pending.contains(&key) => app.cache.put(key, f),
                        Some(_) => {}
                        None => app.cache.failed(key),
                    }
                    cx.repaint();
                }
            });
        });
        let app = App {
            win,
            gfx,
            wic,
            pal: Pal::new(dark),
            screen: Screen::Start,
            dialog: None,
            project: Project::default(),
            file: None,
            history: History::default(),
            dirty: None,
            selected: Vec::new(),
            media_sel: None,
            playhead: 0,
            tools: if tools::ready() { Tools::Ready } else { Tools::Missing },
            importing: 0,
            add_after_import: false,
            thumbs: HashMap::new(),
            strips: HashMap::new(),
            waves: HashMap::new(),
            cache: Cache::default(),
            grabber: Some(grabber),
            player: None,
            shuttle: 0.0,
            shuttle_at: (Instant::now(), 0),
            hits: Hits::default(),
            hover: None,
            pressed: None,
            mouse: Pt::default(),
            drag: Drag::None,
            later: Vec::new(),
            bin_tab: BinTab::Media,
            tab: Tab::Picture,
            bin_scroll: 0.0,
            bin_h: 0.0,
            props_scroll: 0.0,
            props_h: 0.0,
            zoom: 3.0,
            tl_scroll: 0.0,
            tl_vscroll: 0.0,
            tl_rect: Rect::default(),
            frame_rect: Rect::default(),
            snap_line: None,
            edit_for: None,
            edit_shown: None,
            toast: None,
            toast_file: None,
            picturing: false,
            held: Mods::default(),
            edge_on: false,
            export: ExportState::Idle,
            export_ctl: None,
            hw_label: None,
            log: Vec::new(),
            max_px: 640,
            slider_rects: HashMap::new(),
            tl_rows: Vec::new(),
            tl_x0: 0.0,
            generation: 0,
            assets,
            cards: Vec::new(),
            cards_new: true,
            cards_asked: 0,
            asked: 0,
            opening: None,
            edits: 0,
            one_step: false,
            head_drawn: 0,
            waiting: Vec::new(),
            redrawn: Vec::new(),
            trim_left: false,
            typing: None,
            menu: None,
            lang_at: Rect::default(),
            clipboard: Vec::new(),
            value_prop: None,
            covers: HashMap::new(),
            covers_busy: false,
            bitmaps: (0, HashMap::new()),
            save_failed: false,
            then: None,
            closing: false,
            tl_rows_h: 0.0,
            text_boxes: Vec::new(),
            voice: None,
            stop_export: false,
            set,
        };
        app.win.timer(TICK, Some(250));
        app
    }

    pub fn note(&mut self, s: impl Into<String>) {
        if self.log.len() > 300 {
            self.log.remove(0);
        }
        self.log.push(s.into());
    }

    pub fn say(&mut self, text: impl Into<String>, cx: &mut Cx) {
        self.toast = Some((text.into(), Instant::now()));
        self.toast_file = None;
        cx.repaint();
    }

    pub fn set_theme(&mut self) {
        let dark = match self.set.theme.as_str() {
            "dark" => true,
            "light" => false,
            _ => crate::system_dark(),
        };
        self.pal = Pal::new(dark);
        self.win.set_dark(dark);
    }

    pub fn settings_changed(&mut self, cx: &mut Cx) {
        self.set.save();
        crate::i18n::set(&self.set.lang);
        self.set_theme();
        cx.repaint();
    }

    // ───────────────────────── projects ─────────────────────────

    fn reset_view(&mut self) {
        self.stop_play();
        // nothing held or typed goes from the project before into this one
        self.drag = Drag::None;
        self.pressed = None;
        self.snap_line = None;
        self.edit_for = None;
        self.opening = None;
        self.history.clear();
        self.selected.clear();
        self.media_sel = None;
        self.clipboard.clear();
        self.menu = None;
        self.playhead = 0;
        self.tl_scroll = 0.0;
        self.tl_vscroll = 0.0;
        self.cache.clear();
        self.thumbs.clear();
        self.strips.clear();
        self.waves.clear();
        self.assets.clear();
        self.generation += 1;
        self.dirty = None;
    }

    /// A new, empty project saved at once in the projects folder.
    pub fn new_project(&mut self, cx: &mut Cx) -> bool {
        if !self.may_leave(Then::New, cx) {
            return false;
        }
        let dir = project::projects_dir();
        let file = match project::new_file(&dir, tr("Project")) {
            Ok(f) => f,
            Err(e) => {
                self.say(format!("{}: {e}", tr("Cannot create the project")), cx);
                return false;
            }
        };
        self.reset_view();
        self.project = Project { name: file.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), ..Project::default() };
        let _ = project::save(&self.project, &file);
        self.set.opened(&file);
        self.file = Some(file);
        self.screen = Screen::Edit;
        self.fit_zoom();
        cx.repaint();
        true
    }

    /// Opens a project. It is read on a thread: on a network disk that is off, that lasts.
    pub fn open_project(&mut self, file: &Path, cx: &mut Cx) {
        // the open project's last edits first: it may be the file opened now
        if !self.may_leave(Then::Open(file.to_path_buf()), cx) {
            cx.repaint();
            return;
        }
        self.asked += 1;
        let (n, edits, file, sender) = (self.asked, self.edits, file.to_path_buf(), cx.sender());
        self.opening = Some(n);
        let answer: Arc<(Mutex<Option<Loaded>>, Condvar)> = Arc::default();
        let (theirs, from) = (answer.clone(), file.clone());
        std::thread::spawn(move || {
            let read = project::load(&from);
            *theirs.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(read);
            theirs.1.notify_one();
            sender.send(move |h, cx| {
                // (nothing is left there when the window had the answer at once)
                let read = theirs.0.lock().unwrap_or_else(|e| e.into_inner()).take();
                if let (Some(app), Some(read)) = (with_app(h), read) {
                    app.read_late(n, from, read, edits, cx);
                }
            });
        });
        let g = answer.0.lock().unwrap_or_else(|e| e.into_inner());
        let read = answer.1.wait_timeout_while(g, READ_WAIT, |a| a.is_none()).unwrap_or_else(|e| e.into_inner()).0.take();
        match read {
            Some(read) => self.opened(&file, read, cx),
            None => self.say(crate::i18n::fill(tr("Reading {} file(s)…"), &["1"]), cx),
        }
    }

    /// A project that took long to read. `edits`: how many there had been when it was asked for.
    fn read_late(&mut self, n: u64, file: PathBuf, read: Loaded, edits: u64, cx: &mut Cx) {
        if self.opening != Some(n) {
            // something else was asked for meanwhile
            return;
        }
        // (what was done to the open project meanwhile is saved first)
        if read.is_ok() && !self.may_leave(Then::Open(file.clone()), cx) {
            self.opening = None;
            return cx.repaint();
        }
        if self.file.as_ref() == Some(&file) && self.edits != edits {
            // it is that one, and what was read is older
            return self.open_project(&file, cx);
        }
        self.toast = None;
        self.opened(&file, read, cx);
    }

    fn opened(&mut self, file: &Path, read: Loaded, cx: &mut Cx) {
        self.opening = None;
        match read {
            Ok(p) => {
                self.reset_view();
                let missing = p.media.iter().filter(|m| m.missing).count();
                self.project = p;
                self.file = Some(file.to_path_buf());
                self.set.opened(file);
                self.screen = Screen::Edit;
                self.fit_zoom();
                for m in self.project.media.clone() {
                    if !m.missing {
                        self.assets.ask(&m, self.generation);
                    }
                }
                if missing > 0 {
                    self.say(crate::i18n::fill(tr("{} file(s) of this project cannot be found"), &[&missing.to_string()]), cx);
                }
            }
            Err(e) => self.say(format!("{}: {e}", tr("Cannot open the project")), cx),
        }
        cx.repaint();
    }

    pub fn pick_project(&mut self, cx: &mut Cx) {
        let files = plume_ui::dialogs::pick_files(self.win.hwnd, tr("Open a project"));
        if let Some(f) = files.into_iter().find(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case(project::EXT))) {
            self.open_project(&f, cx);
        }
    }

    /// Writes the project now (when it changed). False: it could not be written, it stays changed.
    pub fn save_now(&mut self) -> bool {
        if self.dirty.is_none() {
            return true;
        }
        let Some(f) = self.file.clone() else {
            self.dirty = None;
            return true;
        };
        // (not what the mouse holds: it may be put back)
        let project = self.drag.before().unwrap_or(&self.project);
        if let Some(msg) = autosave(project, &f, &mut self.dirty, &mut self.save_failed) {
            self.note(format!("autosave: {msg}"));
            self.toast = Some((msg, Instant::now()));
            self.toast_file = None;
            self.win.repaint();
        }
        self.dirty.is_none()
    }

    /// Before leaving the project (closing, home, another one): true when it is saved; else the question is asked and
    /// `then` is done once it is answered.
    pub fn may_leave(&mut self, then: Then, cx: &mut Cx) -> bool {
        // (what the mouse still holds goes back to its place, and what waited for it joins the project)
        self.cancel_drag(cx);
        self.end_voice();
        if self.closing || self.save_now() {
            return true;
        }
        self.stop_play();
        self.then = Some(then);
        self.dialog = Some(Dialog::Unsaved);
        false
    }

    /// The window is about to close (WM_CLOSE): true keeps it open (the project could not be saved: asked first).
    pub fn ask_close(&mut self, cx: &mut Cx) -> bool {
        let busy = matches!(self.export, ExportState::Running { .. }) && !self.stop_export;
        if busy {
            self.dialog = Some(Dialog::Exporting);
        }
        let stay = busy || !self.may_leave(Then::Close, cx);
        if stay {
            if std::env::var_os("PLUME_CUT_NOACTIVATE").is_none() {
                self.win.bring_to_front();
            }
            cx.repaint();
        }
        stay
    }

    /// What was asked for before `Dialog::Unsaved`.
    fn go_on(&mut self, then: Then, cx: &mut Cx) {
        match then {
            Then::Close => {
                self.closing = true;
                cx.after(|w| w.close());
            }
            Then::Home => self.go_home(cx),
            Then::New => {
                self.new_project(cx);
            }
            Then::Open(f) => self.open_project(&f, cx),
            Then::Args(t) => self.open_args(&t, cx),
        }
    }

    /// The answer to `Dialog::Exporting`: the export goes on, or stops and the window closes.
    pub fn exporting_answer(&mut self, stop: bool, cx: &mut Cx) {
        // (it may have ended while the question was there: what it says is shown)
        self.dialog = Some(Dialog::Export);
        if stop {
            self.stop_export = true;
            cx.after(|w| w.close());
        }
        cx.repaint();
    }

    /// "Save project as…": another file, which is the one worked on from now on. The one before stays as it was last
    /// saved. False: cancelled, or it could not be written (said).
    pub fn save_as(&mut self, cx: &mut Cx) -> bool {
        self.end_voice();
        let name = format!("{}.{}", self.project.name, project::EXT);
        let folder = self.file.as_ref().and_then(|f| f.parent()).map(Path::to_path_buf);
        let Some(p) =
            plume_ui::dialogs::save_as_in(self.win.hwnd, tr("Save project as…"), &name, project::EXT, &[("Plume Cut", "*.plumecut")], folder.as_deref())
        else {
            return false;
        };
        let p = if p.extension().is_some_and(|e| e.eq_ignore_ascii_case(project::EXT)) { p } else { p.with_extension(project::EXT) };
        // a project still named after its file takes the new name
        let stem = |f: &Path| f.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut project = self.project.clone();
        if self.file.as_ref().is_some_and(|f| stem(f) == project.name) {
            project.name = stem(&p);
        }
        if let Err(e) = project::save(&project, &p) {
            self.say(crate::i18n::fill(tr("Could not save: {a}"), &[&e.to_string()]), cx);
            return false;
        }
        self.project = project;
        self.set.opened(&p);
        self.file = Some(p);
        self.dirty = None;
        self.save_failed = false;
        cx.repaint();
        true
    }

    /// The answer to `Dialog::Unsaved`: `save_as` (in another place) or leave without the changes.
    pub fn unsaved_answer(&mut self, save_as: bool, cx: &mut Cx) {
        if save_as && !self.save_as(cx) {
            return;
        }
        self.dirty = None;
        self.save_failed = false;
        self.dialog = None;
        if let Some(t) = self.then.take() {
            self.go_on(t, cx);
        }
        cx.repaint();
    }

    /// The start screen shows: its projects are looked at, each on a thread of its own (one on a network disk that is off
    /// holds neither the window nor the others). Until then, what was known of them stays.
    pub fn ask_cards(&mut self) {
        if !std::mem::take(&mut self.cards_new) {
            return;
        }
        self.asked += 1;
        let n = self.asked;
        let known: HashMap<PathBuf, Look> = std::mem::take(&mut self.cards).into_iter().map(|r| (r.file, r.card)).collect();
        for file in self.set.recent.clone() {
            let card = known.get(&file).filter(|k| **k != Look::Gone).cloned().unwrap_or(Look::Waiting);
            let (sender, f) = (self.win.sender(), file.clone());
            self.cards.push(Recent { file, card });
            std::thread::spawn(move || {
                let card = project::card(&f).map_or(Look::Gone, Look::There);
                sender.send(move |h, cx| {
                    if let Some(app) = with_app(h)
                        && app.cards_asked == n
                        && let Some(r) = app.cards.iter_mut().find(|r| r.file == f)
                    {
                        r.card = card;
                        cx.repaint();
                    }
                });
            });
        }
        self.cards_asked = n;
    }

    pub fn go_home(&mut self, cx: &mut Cx) {
        self.stop_play();
        if !self.may_leave(Then::Home, cx) {
            cx.repaint();
            return;
        }
        self.opening = None;
        // (the files that wait for FFmpeg were for the project that is left)
        self.waiting.clear();
        self.cards_new = true;
        self.covers.clear();
        self.menu = None;
        self.screen = Screen::Start;
        self.dialog = None;
        self.edit_for = None;
        cx.repaint();
    }

    /// What waits: answers for the mouse to let go, lists of files for FFmpeg, and is a project being read?
    #[cfg(feature = "test-hook")]
    pub fn waits(&self) -> (usize, usize, bool) {
        (self.later.len(), self.waiting.len(), self.opening.is_some())
    }

    // ───────────────────────── edits ─────────────────────────

    /// Runs an edit; when it changed something, it can be undone and the project will be saved.
    pub fn edit<R>(&mut self, f: impl FnOnce(&mut Project) -> R) -> R {
        let before = self.project.clone();
        let r = f(&mut self.project);
        if self.project != before {
            if !self.one_step {
                self.history.push(&before);
            }
            self.changed();
        }
        r
    }

    /// Several edits that are undone together.
    fn as_one<R>(&mut self, f: impl FnOnce(&mut App) -> R) -> R {
        let before = self.project.clone();
        self.one_step = true;
        let r = f(self);
        self.one_step = false;
        if self.project != before {
            self.history.push(&before);
        }
        r
    }

    /// Something in the project changed (already in the history).
    pub fn changed(&mut self) {
        self.edits += 1;
        self.dirty = Some(Instant::now());
        self.selected.retain(|id| self.project.find(*id).is_some());
        if self.player.is_some() {
            let at = self.playhead;
            self.stop_play();
            self.playhead = at;
        }
    }

    pub fn commit(&mut self, before: Project) {
        if self.project != before {
            self.history.push(&before);
            self.changed();
        }
    }

    pub fn undo(&mut self, cx: &mut Cx) {
        if self.history.undo(&mut self.project) {
            self.changed();
        }
        cx.repaint();
    }

    pub fn redo(&mut self, cx: &mut Cx) {
        if self.history.redo(&mut self.project) {
            self.changed();
        }
        cx.repaint();
    }

    pub fn split(&mut self, cx: &mut Cx) {
        let at = self.playhead;
        let among = self.selected.clone();
        let made = self.edit(|p| p.split(at, if among.is_empty() { None } else { Some(&among) }));
        if made.is_empty() {
            self.say(tr("Nothing to split under the playhead"), cx);
        }
        cx.repaint();
    }

    pub fn delete(&mut self, ripple: bool, cx: &mut Cx) {
        let ids = self.selected.clone();
        if ids.is_empty() {
            // nothing selected: the gap under the playhead on the main track closes
            let at = self.playhead;
            let main = self.project.first_track(TrackKind::Video);
            if let Some(t) = main
                && self.project.tracks[t].clips.iter().all(|c| !(c.start <= at && at < c.end()))
                && self.edit(|p| p.close_gap(t, at))
            {
                self.say(tr("Gap closed"), cx);
            }
            return;
        }
        self.edit(|p| if ripple { p.ripple_delete(&ids) } else { p.delete(&ids) });
        self.selected.clear();
        cx.repaint();
    }

    /// Keeps the selected clips to paste them.
    pub fn copy_clips(&mut self) {
        let list: Vec<_> = self
            .selected
            .iter()
            .filter_map(|id| Some((self.project.track_of(*id)?, self.project.clip(*id)?)))
            .map(|(t, c)| (t.id, t.kind, c.clone()))
            .collect();
        if !list.is_empty() {
            self.clipboard = list;
        }
    }

    /// Puts the clips kept at the playhead, which goes to their end (to paste again after them).
    pub fn paste_clips(&mut self, cx: &mut Cx) {
        if self.clipboard.is_empty() {
            return;
        }
        // (not those whose file was taken out of the project since)
        let there = |c: &model::Clip| c.text.is_some() || self.project.media_of(c).is_some();
        let list: Vec<_> = self.clipboard.iter().filter(|(_, _, c)| there(c)).cloned().collect();
        let at = self.playhead;
        self.selected = self.edit(|p| p.paste(&list, at));
        if let Some(end) = self.selected.iter().filter_map(|id| self.project.clip(*id)).map(model::Clip::end).max() {
            self.seek(end, cx);
        }
    }

    /// The sound of a clip as the timeline knows it (None: it has none, or it is still being read).
    fn wave_of(&self, id: Id) -> Option<(&model::Clip, &Vec<f32>)> {
        let clip = self.project.clip(id)?;
        let m = self.project.media_of(clip).filter(|m| m.has_audio)?;
        self.waves.get(&m.id).filter(|w| !w.is_empty()).map(|w| (clip, w))
    }

    /// Can the silences of what is selected be looked for? None: nothing there has a sound.
    pub fn has_silences(&self) -> Option<bool> {
        let mut sounds =
            self.selected.iter().filter(|id| self.project.clip(**id).and_then(|c| self.project.media_of(c)).is_some_and(|m| m.has_audio)).peekable();
        sounds.peek()?;
        Some(sounds.any(|id| self.wave_of(*id).is_some()))
    }

    /// Takes the silences out of the clips selected; what follows them on their tracks comes nearer. One step of undo.
    pub fn cut_silences(&mut self, cx: &mut Cx) {
        let fps = self.project.fps();
        let found: Vec<_> = self.selected.iter().filter_map(|id| self.wave_of(*id).map(|(c, w)| (*id, quiet::silences(w, c, fps)))).collect();
        let list = found.iter().flat_map(|(_, gaps)| gaps);
        let (count, frames) = (list.clone().count(), list.map(|(a, b)| b - a).sum::<i64>());
        if count == 0 {
            return self.say(tr("No silence long enough to cut out"), cx);
        }
        self.selected = self.edit(|p| found.iter().flat_map(|(id, gaps)| p.cut_out(*id, gaps)).collect());
        self.playhead = self.playhead.min(self.project.duration());
        self.show_playhead();
        let words = crate::i18n::fill(tr("Silences cut out: {} ({} shorter)"), &[&count.to_string(), &model::length(frames as f64 / fps)]);
        self.say(words, cx);
    }

    pub fn duplicate_clips(&mut self) {
        let ids = self.selected.clone();
        let made = self.edit(|p| p.duplicate(&ids));
        if !made.is_empty() {
            self.selected = made;
        }
    }

    pub fn add_text(&mut self, style: TextStyle, cx: &mut Cx) -> Id {
        let at = self.playhead;
        let id = self.edit(|p| p.add_text(at, style));
        self.selected = vec![id];
        self.tab = Tab::Text;
        self.screen = Screen::Edit;
        cx.repaint();
        id
    }

    /// The selected clip (exactly one).
    pub fn sel(&self) -> Option<&model::Clip> {
        match self.selected.as_slice() {
            [id] => self.project.clip(*id),
            _ => None,
        }
    }

    pub fn set_transition(&mut self, kind: Option<model::TransKind>, cx: &mut Cx) {
        let Some(id) = self.selected.first().copied() else {
            self.say(tr("Select the clip a transition leads into"), cx);
            return;
        };
        let len = self.project.clip(id).and_then(|c| c.trans).map_or(self.project.fps as i64 / 2, |t| t.len);
        let r = self.edit(|p| p.set_transition(id, kind.map(|k| model::Transition { kind: k, len })));
        if let Err(e) = r {
            self.say(tr(e), cx);
        }
        cx.repaint();
    }

    // ───────────────────────── tracks by hand ─────────────────────────

    /// A new empty track of `kind` (from the menu of tracks), brought into sight.
    pub fn add_track(&mut self, kind: TrackKind, cx: &mut Cx) {
        self.menu = None;
        match self.edit(|p| p.add_track(kind)) {
            Ok(t) => self.reveal_track(t),
            Err(e) => self.say(tr(e), cx),
        }
        cx.repaint();
    }

    /// "Remove this track": an empty track goes at once, one holding clips asks first. Never the main track.
    pub fn ask_remove_track(&mut self, id: Id, cx: &mut Cx) {
        self.menu = None;
        let Some(t) = self.project.tracks.iter().position(|x| x.id == id) else { return };
        if self.project.is_main(t) {
            self.say(tr(model::MAIN_STAYS), cx);
        } else if self.project.tracks[t].clips.is_empty() {
            self.remove_track(id, cx);
        } else {
            self.dialog = Some(Dialog::RemoveTrack(id));
        }
        cx.repaint();
    }

    /// Removes a track and its clips (one step of undo).
    pub fn remove_track(&mut self, id: Id, cx: &mut Cx) {
        let Some(t) = self.project.tracks.iter().position(|x| x.id == id) else { return };
        if let Err(e) = self.edit(|p| p.remove_track(t)) {
            self.say(tr(e), cx);
        }
        cx.repaint();
    }

    /// Scrolls the timeline's rows so that track `t` is in sight.
    fn reveal_track(&mut self, t: usize) {
        let top: f32 = self.project.tracks.iter().take(t).map(|x| timeline::row_h(x.kind) + 6.0).sum();
        let bottom = top + self.project.tracks.get(t).map_or(0.0, |x| timeline::row_h(x.kind));
        if top < self.tl_vscroll {
            self.tl_vscroll = top;
        } else if bottom > self.tl_vscroll + self.tl_rows_h && self.tl_rows_h > 0.0 {
            self.tl_vscroll = bottom - self.tl_rows_h;
        }
    }

    // ───────────────────────── media ─────────────────────────

    /// Probes files on a thread; they join the bin (and the timeline, with `append`). A project file opens.
    pub fn import(&mut self, paths: Vec<PathBuf>, append: bool, cx: &mut Cx) {
        if let Some(pf) = paths.iter().find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(project::EXT))) {
            let pf = pf.clone();
            self.open_project(&pf, cx);
            return;
        }
        if let Some(srt) = paths.iter().find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(captions::EXT))) {
            if self.screen == Screen::Edit || self.new_project(cx) {
                self.import_captions(srt, cx);
            }
            let rest: Vec<PathBuf> = paths.iter().filter(|p| !p.extension().is_some_and(|e| e.eq_ignore_ascii_case(captions::EXT))).cloned().collect();
            return self.import(rest, append, cx);
        }
        let mut files = Vec::new();
        for p in paths {
            if p.is_dir() {
                if let Ok(rd) = std::fs::read_dir(&p) {
                    let mut inner: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
                    inner.sort();
                    files.extend(inner);
                }
            } else if p.is_file() {
                files.push(p);
            }
        }
        if files.is_empty() {
            return;
        }
        if self.tools != Tools::Ready {
            // they are taken up when it is there (`tools_ready`); the same ones given again count once
            let files = (files, append, self.generation);
            if !self.waiting.contains(&files) {
                self.waiting.push(files);
            }
            self.say(tr("Plume Cut needs FFmpeg to read videos: install it first"), cx);
            self.install_tools(cx);
            return;
        }
        if self.screen == Screen::Start && !self.new_project(cx) {
            return;
        }
        self.importing += files.len();
        self.add_after_import |= append;
        let sender = cx.sender();
        let born = self.generation;
        std::thread::spawn(move || {
            // one after the other, in the order given (the timeline keeps it)
            let read = |path: PathBuf| {
                let was = source::of(&path);
                let media = ffmpeg::probe(&path);
                let changed = was.is_some() && source::of(&path) != was;
                Read { path, media, changed }
            };
            let results: Vec<Read> = files.into_iter().map(read).collect();
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.imported(results, append, born, cx);
                }
            });
        });
        cx.repaint();
    }

    fn imported(&mut self, results: Vec<Read>, append: bool, born: u64, cx: &mut Cx) {
        if self.drag.before().is_some() {
            // the mouse holds the project, and puts back the one of before
            return self.later.push(Box::new(move |app, cx| app.imported(results, append, born, cx)));
        }
        self.importing = self.importing.saturating_sub(results.len());
        if self.generation != born {
            // they were for the project open then
            self.note(format!("import dropped: {}", results.len()));
            return cx.repaint();
        }
        // (hundreds of files are one step of undo)
        self.as_one(|app| app.join(results, append, cx));
        cx.repaint();
    }

    /// Files just read join the project.
    fn join(&mut self, results: Vec<Read>, append: bool, cx: &mut Cx) {
        let mut failed = Vec::new();
        let mut added = Vec::new();
        let mut back = false;
        for Read { path, media, changed } in results {
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            match media {
                Ok(mut m) => {
                    // the same file twice is one media
                    if let Some(old) = self.project.media.iter().find(|o| o.path == path).cloned() {
                        if old.kind != m.kind {
                            failed.push(format!("{name}: {}", tr(OTHER_KIND)));
                            continue;
                        }
                        let id = old.id;
                        if old.missing || changed || !old.same_file(&m) {
                            // there again, or made again: as it is now
                            back |= old.missing;
                            self.replace_media(&[(id, m)]);
                        }
                        added.push(id);
                        continue;
                    }
                    m.id = self.project.new_id();
                    self.assets.ask(&m, self.generation);
                    added.push(m.id);
                    self.project.media.push(m);
                    self.changed();
                }
                Err(e) => {
                    failed.push(format!("{name}: {}", crate::i18n::tr_dyn(&e)));
                }
            }
        }
        if append {
            for id in &added {
                if let Err(e) = self.project.append(*id) {
                    self.note(format!("append: {e}"));
                }
            }
            self.changed();
            self.fit_zoom();
        }
        if let Some(e) = failed.first() {
            self.say(e.clone(), cx);
        } else if back {
            self.say_missing(cx);
        }
        self.note(format!("imported {} failed {}", added.len(), failed.len()));
    }

    /// Takes a file out of the project, with its clips (one step of undo). The file itself is not touched.
    pub fn remove_media(&mut self, id: Id, cx: &mut Cx) {
        let clips = self.edit(|p| p.remove_media(id));
        self.media_sel = self.media_sel.filter(|m| *m != id);
        self.note(format!("removed media {id} and {clips} clips"));
        cx.repaint();
    }

    // ───────────────────────── files moved, captions, voice ─────────────────────────

    /// A file of the project that was not found: the person shows where it is now. The other missing ones are looked
    /// for beside it.
    pub fn find_media(&mut self, id: Id, cx: &mut Cx) {
        let Some(m) = self.project.media(id).filter(|m| m.missing).cloned() else { return };
        if self.tools != Tools::Ready {
            self.say(tr("Plume Cut needs FFmpeg to read videos: install it first"), cx);
            return self.install_tools(cx);
        }
        let title = crate::i18n::fill(tr("Where is {a} now?"), &[&m.name()]);
        let Some(chosen) = plume_ui::dialogs::pick_files(self.win.hwnd, &title).into_iter().next() else { return };
        let others: Vec<model::Media> = self.project.media.iter().filter(|o| o.missing && o.id != id).cloned().collect();
        let (sender, born) = (cx.sender(), self.generation);
        std::thread::spawn(move || {
            let first = ffmpeg::probe(&chosen);
            let mut found: Vec<(Id, model::Media)> = Vec::new();
            if first.as_ref().is_ok_and(|f| f.kind == m.kind) {
                for o in others {
                    if let Some(file) = project::beside(&m, &chosen, &o)
                        && let Ok(f) = ffmpeg::probe(&file)
                        && f.kind == o.kind
                    {
                        found.push((o.id, f));
                    }
                }
            }
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.found_media(id, first, found, born, cx);
                }
            });
        });
    }

    fn found_media(&mut self, id: Id, first: Result<model::Media, String>, mut found: Vec<(Id, model::Media)>, born: u64, cx: &mut Cx) {
        if self.generation != born {
            return;
        }
        if self.drag.before().is_some() {
            // (as in `imported`)
            return self.later.push(Box::new(move |app, cx| app.found_media(id, first, found, born, cx)));
        }
        match first {
            Err(e) => return self.say(crate::i18n::tr_dyn(&e), cx),
            Ok(f) if self.project.media(id).is_some_and(|m| m.kind != f.kind) => {
                return self.say(tr(OTHER_KIND), cx);
            }
            Ok(f) => found.insert(0, (id, f)),
        }
        self.replace_media(&found);
        self.say_missing(cx);
    }

    /// The files of these media, as they were just read (one step of undo).
    fn replace_media(&mut self, found: &[(Id, model::Media)]) {
        self.edit(|p| {
            for (id, f) in found {
                if let Some(m) = p.media.iter_mut().find(|m| m.id == *id) {
                    *m = model::Media { id: *id, ..f.clone() };
                }
            }
        });
        // (the frames read before may be of another file)
        self.cache.clear();
        for (id, _) in found {
            if let Some(m) = self.project.media(*id).cloned() {
                self.assets.ask(&m, self.generation);
            }
        }
    }

    /// Files were found again: how many are still missing.
    fn say_missing(&mut self, cx: &mut Cx) {
        let left = self.project.media.iter().filter(|m| m.missing).count();
        if left > 0 {
            self.say(crate::i18n::fill(tr("{} file(s) of this project cannot be found"), &[&left.to_string()]), cx);
        } else {
            self.say(tr("Every file of this project is there again"), cx);
        }
    }

    /// The captions of a `.srt` file, on a new track of texts.
    pub fn import_captions(&mut self, file: &Path, cx: &mut Cx) {
        let cues = match captions::read(file) {
            Ok(c) => c,
            Err(e) => return self.say(crate::i18n::fill(tr("Could not read the captions: {a}"), &[&e.to_string()]), cx),
        };
        let made = self.edit(|p| captions::add(p, &cues));
        if made.is_empty() {
            return self.say(tr("There are no captions in this file"), cx);
        }
        self.tl_vscroll = 0.0;
        self.fit_zoom();
        self.say(crate::i18n::fill(tr("Captions added: {}"), &[&made.len().to_string()]), cx);
    }

    fn pick_captions(&mut self, cx: &mut Cx) {
        if let Some(f) = plume_ui::dialogs::pick_files(self.win.hwnd, tr("Import captions (.srt)")).into_iter().next() {
            self.import_captions(&f, cx);
        }
    }

    /// Writes the texts of the timeline to a `.srt` file.
    fn export_captions(&mut self, cx: &mut Cx) {
        let cues = captions::from_project(&self.project);
        if cues.is_empty() {
            return self.say(tr("There is no text on the timeline"), cx);
        }
        let name = format!("{}.{}", self.project.name, captions::EXT);
        let Some(f) = plume_ui::dialogs::save_as(self.win.hwnd, tr("Save the texts as captions (.srt)"), &name, captions::EXT, &[("SubRip", "*.srt")]) else {
            return;
        };
        let f = if f.extension().is_some() { f } else { f.with_extension(captions::EXT) };
        match std::fs::write(&f, captions::write(&cues)) {
            Ok(()) => self.say(tr("Saved"), cx),
            Err(e) => self.say(crate::i18n::fill(tr("Could not save: {a}"), &[&e.to_string()]), cx),
        }
    }

    /// The menu of the project.
    pub fn project_menu(&mut self, what: &str, cx: &mut Cx) {
        self.menu = None;
        match what {
            "new" => {
                self.new_project(cx);
            }
            "open" => self.pick_project(cx),
            "save_as" => {
                if self.save_as(cx) {
                    self.say(tr("Saved"), cx);
                }
            }
            "srt_in" => self.pick_captions(cx),
            "srt_out" => self.export_captions(cx),
            _ => {}
        }
    }

    /// Starts recording a voice at the playhead, over the film played without its sound; or ends it.
    pub fn toggle_voice(&mut self, cx: &mut Cx) {
        if self.voice.is_some() {
            self.end_voice();
            return cx.repaint();
        }
        self.stop_play();
        let Some(dir) = self.file.as_ref().and_then(|f| f.parent()).map(Path::to_path_buf) else { return };
        // beside the project: "Trip - voice 1.wav"
        let base = self.file.as_ref().and_then(|f| f.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let Some(file) = (1..10_000).map(|n| dir.join(format!("{base} - {} {n}.wav", tr("voice")))).find(|f| !f.exists()) else { return };
        if self.playhead >= self.project.duration() - 1 && self.project.duration() > 0 {
            self.playhead = self.project.duration();
        }
        match Recorder::start(&file) {
            Ok(rec) => {
                let (w, h) = self.play_size();
                if self.tools == Tools::Ready {
                    // (without its sound: the microphone would hear it)
                    self.player = Player::start(&self.project, self.playhead, w, h, true);
                }
                let lead = rec.seconds();
                self.voice = Some(Take { rec, at: self.playhead, lead });
            }
            Err(e) => {
                self.note(format!("voice: {e}"));
                self.say(tr("No microphone answers. Look at Windows' Settings, Privacy, Microphone."), cx);
            }
        }
        cx.repaint();
    }

    /// Ends the recording: the voice goes on a sound track, where it was spoken.
    pub fn end_voice(&mut self) {
        let Some(Take { rec, at, lead }) = self.voice.take() else { return };
        self.stop_play();
        let file = rec.file.clone();
        let secs = rec.finish();
        let len = ((secs - lead) * self.project.fps()).floor() as i64;
        if len < 1 {
            // nothing said yet: the file made a moment ago goes
            let _ = std::fs::remove_file(&file);
            return;
        }
        let media = model::Media { path: file.clone(), kind: MediaKind::Audio, duration: secs, has_audio: true, ..model::Media::default() };
        let (id, clip) = self.edit(|p| p.add_voice(media, lead, at, len));
        self.selected = vec![clip];
        self.tab = Tab::Sound;
        self.playhead = (at + len).min(self.project.duration());
        self.note(format!("voice: {} {secs:.2}", file.display()));
        if let Some(m) = self.project.media(id).cloned() {
            self.assets.ask(&m, self.generation);
        }
        self.win.repaint();
    }

    fn asset_workers(sender: plume_ui::Sender) -> crate::assets::Assets {
        use crate::assets::{Assets, Step};
        Assets::new(move |step, job, ctl| {
            let m = &job.media;
            if step == Step::Look {
                if m.visual() {
                    let _ = source::look(&m.path);
                }
                return;
            }
            let read_otherwise =
                source::of(&m.path).is_some_and(|s| Some(&s) != job.known.as_ref() && (s.input != m.path || s.light != source::Light::default()));
            let strip = if m.visual() {
                let picture = m.kind == MediaKind::Image;
                ffmpeg::filmstrip(&m.path, m.duration, picture, if picture { 1 } else { STRIP }, (96, 54), ctl)
            } else {
                Vec::new()
            };
            let wave = if m.has_audio { ffmpeg::waveform(&m.path, quiet::RATE, ctl) } else { Vec::new() };
            if ctl.cancelled() {
                return;
            }
            let (id, born) = (m.id, job.born);
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h)
                    && app.generation == born
                {
                    // (kept even when an undo took the media away meanwhile: a redo brings it back, and asks for nothing)
                    if read_otherwise {
                        // the frames shown until now were read without it
                        app.cache.clear();
                    }
                    let strip: Vec<Arc<Frame>> = strip.into_iter().map(Arc::new).collect();
                    if let Some(f) = strip.get(strip.len() / 3) {
                        app.thumbs.insert(id, f.clone());
                    } else {
                        app.thumbs.remove(&id);
                    }
                    if app.strips.insert(id, strip).is_some() {
                        // (the bin's now: it is drawn before the timeline)
                        app.bitmaps.1.remove(&panels::thumb_key(born, id, panels::THUMB));
                        app.redrawn.push(id);
                    }
                    app.waves.insert(id, wave);
                    cx.repaint();
                }
            });
        })
    }

    pub fn pick_media(&mut self, cx: &mut Cx) {
        let files = plume_ui::dialogs::pick_files(self.win.hwnd, tr("Import media"));
        if !files.is_empty() {
            self.import(files, false, cx);
        }
    }

    /// Adds a media of the bin at the end of its track.
    pub fn append_media(&mut self, id: Id, cx: &mut Cx) {
        let r = self.edit(|p| p.append(id));
        match r {
            Ok(c) => self.selected = vec![c],
            Err(e) => self.say(tr(e), cx),
        }
        cx.repaint();
    }

    pub fn install_tools(&mut self, cx: &mut Cx) {
        if matches!(self.tools, Tools::Installing(_) | Tools::Ready) {
            return;
        }
        self.tools = Tools::Installing(0.0);
        let sender = cx.sender();
        std::thread::spawn(move || {
            let s2 = sender;
            let r = tools::install(&mut |f| {
                s2.send(move |h, cx| {
                    if let Some(app) = with_app(h)
                        && matches!(app.tools, Tools::Installing(_))
                    {
                        app.tools = Tools::Installing(f);
                        cx.repaint();
                    }
                });
            });
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    match r {
                        Ok(()) => app.tools_ready(cx),
                        // (the files given meanwhile wait for the next try)
                        Err(e) => app.tools = Tools::Failed(e),
                    }
                    cx.repaint();
                }
            });
        });
        cx.repaint();
    }

    /// FFmpeg is there: the files given before it are imported, in the order they came.
    fn tools_ready(&mut self, cx: &mut Cx) {
        self.tools = Tools::Ready;
        let mut lists: Vec<(Vec<PathBuf>, bool)> = Vec::new();
        for (files, append, born) in std::mem::take(&mut self.waiting) {
            if born != self.generation {
                continue;
            }
            // (those that go to the same place are read one after the other, by one thread)
            match lists.last_mut() {
                Some((all, a)) if *a == append => all.extend(files),
                _ => lists.push((files, append)),
            }
        }
        for (files, append) in lists {
            self.import(files, append, cx);
        }
        cx.repaint();
    }

    // ───────────────────────── playing ─────────────────────────

    pub fn playing(&self) -> bool {
        self.player.is_some() || self.shuttle != 0.0
    }

    pub fn stop_play(&mut self) {
        self.end_voice();
        if let Some(mut p) = self.player.take() {
            p.stop();
        }
        self.shuttle = 0.0;
    }

    pub fn toggle_play(&mut self, cx: &mut Cx) {
        if self.playing() {
            self.stop_play();
        } else {
            self.play(cx);
        }
        cx.repaint();
    }

    pub fn play(&mut self, cx: &mut Cx) {
        self.stop_play();
        if self.tools != Tools::Ready {
            return;
        }
        let end = self.project.duration();
        if self.playhead >= end - 1 {
            self.playhead = 0;
        }
        let (w, h) = self.play_size();
        match Player::start(&self.project, self.playhead, w, h, muted()) {
            Some(p) => self.player = Some(p),
            None => self.say(tr("Nothing to play"), cx),
        }
        cx.repaint();
    }

    /// The size the preview plays at (reduced: the shorter side at most 360).
    pub fn play_size(&self) -> (u32, u32) {
        let r = self.project.ratio();
        let even = |v: f64| ((v / 2.0).round() as u32 * 2).max(2);
        let long = self.max_px.clamp(256, 640) as f64;
        if r >= 1.0 { (even(long), even(long / r)) } else { (even(long * r), even(long)) }
    }

    /// J / L: backwards or forwards, faster each press; K stops.
    pub fn shuttle_key(&mut self, dir: i32, cx: &mut Cx) {
        let fps = self.project.fps();
        if dir == 0 {
            self.stop_play();
        } else if dir > 0 && self.shuttle == 0.0 && self.player.is_none() {
            self.play(cx);
        } else {
            let cur = if self.player.is_some() { fps } else { self.shuttle };
            self.stop_play();
            let next = if cur.signum() as i32 == dir { (cur.abs() * 2.0).min(fps * 8.0) * dir as f64 } else { fps * dir as f64 };
            self.shuttle = next;
            self.shuttle_at = (Instant::now(), self.playhead);
        }
        cx.repaint();
    }

    pub fn seek(&mut self, frame: i64, cx: &mut Cx) {
        let was = self.player.is_some();
        self.stop_play();
        self.playhead = frame.clamp(0, self.project.duration().max(0));
        self.show_playhead();
        if was {
            self.play(cx);
        }
        cx.repaint();
    }

    /// The width of the timeline's tracks on screen.
    pub fn lanes_w(&self) -> f32 {
        (self.tl_rect.right() - 12.0 - self.tl_x0).max(1.0)
    }

    /// The farthest the timeline scrolls: its end, with some empty place after it.
    pub fn scroll_end(&self) -> f32 {
        (self.project.duration() as f32 * self.zoom - self.lanes_w() * 0.7).max(0.0)
    }

    /// Scrolls the timeline for the playhead to be in sight: near the edge it comes from.
    pub fn show_playhead(&mut self) {
        let (w, x) = (self.lanes_w(), self.x_of(self.playhead) - self.tl_x0);
        if x < 0.0 || x > w {
            let at = if x > w { 0.08 } else { 0.92 } * w;
            self.tl_scroll = (self.playhead as f32 * self.zoom - at).clamp(0.0, self.scroll_end());
        }
    }

    /// Timeline zoom that shows the whole edit.
    pub fn fit_zoom(&mut self) {
        let w = (self.tl_rect.w - 160.0).max(300.0);
        let d = (self.project.duration().max(self.project.fps as i64 * 10)) as f32;
        self.zoom = (w / d).clamp(0.02, 40.0);
        self.tl_scroll = 0.0;
    }

    // ───────────────────────── export ─────────────────────────

    pub fn spec(&self) -> Spec {
        Spec {
            short: self.set.export_res,
            aspect: export::aspect_of(&self.set.export_aspect),
            codec: Codec::from_key(&self.set.export_codec),
            hw: self.set.hw,
            dir: self.set.out_dir(),
        }
    }

    pub fn start_export(&mut self, cx: &mut Cx) {
        if matches!(self.export, ExportState::Running { .. }) {
            return;
        }
        if self.project.duration() <= 0 {
            self.say(tr("The timeline is empty"), cx);
            return;
        }
        if self.tools != Tools::Ready {
            self.install_tools(cx);
            return;
        }
        self.stop_play();
        self.save_now();
        let spec = self.spec();
        let proj = self.project.clone();
        let ctl = Arc::new(Ctl::default());
        let (made, how, began) = (proj.clone(), spec.clone(), Instant::now());
        self.export_ctl = Some(ctl.clone());
        self.export = ExportState::Running { frac: 0.0, note: String::new(), started: Instant::now() };
        crate::today::publish(Some((&self.project.name, 0.0)), None);
        self.dialog = Some(Dialog::Export);
        let sender = cx.sender();
        std::thread::spawn(move || {
            let s2 = sender;
            let r = export::run(&proj, &spec, &ctl, &mut |msg| {
                s2.send(move |h, cx| {
                    if let Some(app) = with_app(h)
                        && let ExportState::Running { frac, note, .. } = &mut app.export
                    {
                        match msg {
                            export::Msg::Progress(f) => {
                                *frac = f;
                                crate::today::publish(Some((&app.project.name, f)), None);
                            }
                            export::Msg::Note(n) => *note = n,
                        }
                        cx.repaint();
                    }
                });
            });
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.export_ctl = None;
                    app.export = match r {
                        Ok((path, size)) => {
                            export::learn(&made, &how, size, began.elapsed().as_secs_f64(), &mut app.set.learned);
                            app.set.save();
                            app.note(format!("exported {}", path.display()));
                            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                            crate::today::publish(None, Some((&name, true, app.file.as_deref())));
                            ExportState::Done { path, size }
                        }
                        Err(e) if e == ffmpeg::CANCELLED => {
                            crate::today::publish(None, None);
                            ExportState::Idle
                        }
                        Err(e) => {
                            app.note(format!("export failed: {e}"));
                            crate::today::publish(None, Some((&app.project.name, false, app.file.as_deref())));
                            ExportState::Failed(e)
                        }
                    };
                    cx.repaint();
                }
            });
        });
        cx.repaint();
    }

    /// The frame shown, as a picture beside the videos exported, as large as the next one.
    pub fn save_picture(&mut self, cx: &mut Cx) {
        if self.project.duration() <= 0 {
            return self.say(tr("The timeline is empty"), cx);
        }
        if self.tools != Tools::Ready {
            return self.install_tools(cx);
        }
        if std::mem::replace(&mut self.picturing, true) {
            return;
        }
        self.stop_play();
        let (proj, sender) = (self.project.clone(), cx.sender());
        // (the shape of the frame shown, whatever the last export was)
        let spec = Spec { aspect: None, ..self.spec() };
        let frame = self.playhead.min(proj.duration() - 1);
        std::thread::spawn(move || {
            let made = export::picture(&proj, &spec, frame);
            sender.send(move |h, cx| {
                let Some(app) = with_app(h) else { return };
                app.picturing = false;
                match made {
                    Ok(file) => {
                        app.note(format!("picture {}", file.display()));
                        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        app.say(crate::i18n::fill(tr("Picture saved: {}"), &[&name]), cx);
                        app.toast_file = Some(file);
                    }
                    Err(e) => app.say(crate::i18n::fill(tr("Could not save: {a}"), &[crate::i18n::tr_dyn(&e)]), cx),
                }
            });
        });
    }

    pub fn cancel_export(&mut self) {
        if let Some(c) = &self.export_ctl {
            c.cancel();
        }
    }

    /// The exported file, selected in the user's folder app (Plume FEx when it is theirs, else Explorer).
    pub fn show_in_folder(&self, path: &Path) {
        plume_ui::folder::show(path);
    }

    pub fn check_hw(&mut self, cx: &mut Cx) {
        if self.hw_label.is_some() || self.tools != Tools::Ready {
            return;
        }
        if let Some(k) = ffmpeg::hw_known() {
            self.hw_label = Some(k.map_or_else(|| tr("None found: the processor encodes").to_string(), |h| h.label().to_string()));
            return;
        }
        self.hw_label = Some(tr("Looking…").to_string());
        let sender = cx.sender();
        std::thread::spawn(move || {
            let hw = ffmpeg::hw_cached();
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.hw_label = Some(hw.map_or_else(|| tr("None found: the processor encodes").to_string(), |h| h.label().to_string()));
                    cx.repaint();
                }
            });
        });
    }

    // ───────────────────────── frames for the preview ─────────────────────────

    /// Asks for the frames the preview needs now that are not there yet.
    pub fn request_frames(&mut self, wanted: Vec<(Key, PathBuf)>) {
        let missing = self.cache.ask_for(wanted);
        if missing.is_empty() {
            return;
        }
        if let Some(g) = &self.grabber {
            g.want(missing);
        }
    }

    fn tick(&mut self, cx: &mut Cx) {
        if self.voice.as_ref().is_some_and(|v| v.rec.ended()) {
            // the microphone was unplugged, or the disk is full: what was said is kept
            self.end_voice();
            self.say(tr("The recording stopped: the microphone no longer answers, or the disk is full."), cx);
        }
        if self.opening.is_none() && self.toast.as_ref().is_some_and(|(_, at)| at.elapsed() > Duration::from_millis(4500)) {
            self.toast = None;
            cx.repaint();
        }
        if self.dirty.is_some_and(|d| d.elapsed() > Duration::from_millis(1500)) {
            self.save_now();
        }
        if self.shuttle != 0.0 || matches!(self.export, ExportState::Running { .. }) {
            cx.repaint();
        }
        // FFmpeg fetched by another program meanwhile (Plume Suite, right after it installed this app): found when it
        // is there, said while it comes
        if matches!(self.tools, Tools::Missing | Tools::Coming | Tools::Failed(_)) {
            let now = if tools::ready() {
                Tools::Ready
            } else if tools::coming() {
                Tools::Coming
            } else if self.tools == Tools::Coming {
                Tools::Missing
            } else {
                self.tools.clone()
            };
            if now == Tools::Ready {
                self.tools_ready(cx);
            } else if now != self.tools {
                self.tools = now;
                cx.repaint();
            }
        }
    }

    pub fn open_args(&mut self, text: &str, cx: &mut Cx) {
        if split_args(text).iter().any(|a| !a.starts_with("--")) && !self.may_leave(Then::Args(text.to_string()), cx) {
            cx.repaint();
            return;
        }
        let args = split_args(text);
        let mut files: Vec<PathBuf> = Vec::new();
        let mut add = false;
        for a in args {
            if a == "--add" {
                add = true;
            } else if !a.starts_with("--") {
                files.push(PathBuf::from(a));
            }
        }
        if files.is_empty() {
            return;
        }
        if let Some(pf) = files.iter().find(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case(project::EXT))) {
            let pf = pf.clone();
            self.open_project(&pf, cx);
            return;
        }
        // "--add" (Plume Media's "Open in Plume Cut") and plain files: a new project holding them
        let _ = add;
        if self.new_project(cx) {
            self.import(files, true, cx);
        }
    }

    /// Files dropped on the window at `p`: into the bin, and at the end of their tracks when dropped on the timeline.
    pub fn dropped(&mut self, files: Vec<PathBuf>, p: Option<Pt>, cx: &mut Cx) {
        let on_timeline = p.is_some_and(|p| self.screen == Screen::Edit && self.tl_rect.contains(p));
        if self.screen == Screen::Start {
            self.open_args(&files.iter().map(|f| format!("\"{}\"", f.display())).collect::<Vec<_>>().join(" "), cx);
        } else {
            self.import(files, on_timeline, cx);
        }
    }
}

impl Handler for App {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        self.paint_all(c, cx);
        #[cfg(feature = "test-hook")]
        crate::test_hook::shoot(c);
    }

    fn event(&mut self, ev: Event, cx: &mut Cx) {
        self.handle(ev, cx);
    }

    fn area(&self, p: Pt) -> Area {
        match self.hits.at(p) {
            Some(Hit::Max) => Area::MaxButton,
            Some(Hit::Min | Hit::Close) => Area::Control,
            Some(_) => Area::Client,
            None if p.y < TOP_H && self.dialog.is_none() => Area::Caption,
            None => Area::Client,
        }
    }

    fn cursor(&self, p: Pt) -> Cursor {
        match self.hits.at(p) {
            Some(Hit::TrimL(_) | Hit::TrimR(_)) => Cursor::SizeWE,
            Some(Hit::Min | Hit::Max | Hit::Close | Hit::Field(_) | Hit::TrackArea | Hit::Ruler | Hit::PreviewArea | Hit::DialogBg | Hit::DialogCard)
            | None => Cursor::Arrow,
            Some(_) => Cursor::Hand,
        }
    }

    /// (the button was let go where this window hears nothing: as Esc)
    fn drag_lost(&mut self, cx: &mut Cx) {
        self.cancel_drag(cx);
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

impl App {
    fn handle(&mut self, ev: Event, cx: &mut Cx) {
        match ev {
            Event::MouseMove { p, mods } => {
                self.mouse = p;
                if !matches!(self.drag, Drag::None) {
                    self.held = mods;
                    self.drag_to(p, mods, cx);
                    self.edge_watch();
                    return;
                }
                let h = self.hits.at(p).cloned();
                if let Some(Hit::Chip("lang", k)) = h {
                    self.menu = Some(Menu::Lang(k));
                }
                if h != self.hover {
                    self.hover = h;
                    cx.repaint();
                }
            }
            Event::MouseLeave => {
                self.hover = None;
                cx.repaint();
            }
            Event::MouseDown { p, button: Button::Left, clicks, mods } => {
                self.mouse = p;
                if !matches!(self.drag, Drag::None) {
                    // (its release never came)
                    self.cancel_drag(cx);
                }
                self.pressed = self.hits.at(p).cloned();
                // while a voice is recorded, a click only ends it (its own button does that too)
                if self.voice.is_some() && !matches!(self.pressed, None | Some(Hit::Tool("voice") | Hit::Min | Hit::Max | Hit::Close)) {
                    self.pressed = None;
                    self.end_voice();
                    return cx.repaint();
                }
                cx.capture(true);
                if let Some(h) = self.pressed.clone() {
                    self.press(h, p, clicks, mods, cx);
                }
                cx.repaint();
            }
            Event::MouseDown { p, button: Button::Right, .. } => {
                self.mouse = p;
                self.clip_menu(p);
                cx.repaint();
            }
            Event::MouseUp { p, button: Button::Left, .. } => {
                cx.capture(false);
                let dragged = self.end_drag(p, cx);
                let up = self.hits.at(p).cloned();
                if !dragged
                    && let (Some(a), Some(b)) = (self.pressed.take(), up)
                    && a == b
                {
                    self.act(a, cx);
                }
                self.pressed = None;
                cx.repaint();
            }
            Event::Wheel { p, dx, dy, mods } => self.wheel(p, dx, dy, mods, cx),
            // (held down, these would add texts, stop the voice just begun or save pictures by the dozen)
            Event::Key { vk: 0x50 | 0x52 | 0x54, mods, repeat: true } if !mods.ctrl => {}
            Event::Key { vk, mods, .. } => self.key(vk, mods, cx),
            Event::EditChanged(text) => {
                self.edit_text(text, cx);
            }
            Event::EditKey { vk: vk @ (0x0D | 0x1B | 0x09), .. } => {
                // Ctrl+Enter ends a text; Enter alone in the one-line fields
                self.end_edit(vk != 0x1B);
                cx.repaint();
            }
            Event::EditBlur => {
                self.end_edit(true);
                cx.repaint();
            }
            Event::Timer(TICK) => self.tick(cx),
            Event::Timer(EDGE) => self.edge_step(cx),
            Event::Opened(text) => {
                self.win.bring_to_front();
                self.open_args(&text, cx);
            }
            Event::Close | Event::EndSession => {
                self.cancel_drag(cx);
                self.stop_play();
                // no half-made video left behind
                if let Some(c) = &self.export_ctl {
                    c.abandon(std::time::Duration::from_secs(3));
                }
                self.save_now();
                self.set.save();
                self.grabber = None;
            }
            Event::SystemTheme => {
                if self.set.theme == "system" {
                    self.set_theme();
                }
                cx.repaint();
            }
            Event::Resized if self.win.is_minimized() => cx.timer(AWAY, Some(33)),
            Event::Timer(AWAY) => {
                if !(self.win.is_minimized() && self.advance_play()) {
                    cx.timer(AWAY, None);
                    cx.repaint();
                }
            }
            Event::Resized | Event::Scale | Event::Active(_) => cx.repaint(),
            _ => {}
        }
    }

    fn key(&mut self, vk: u16, mods: Mods, cx: &mut Cx) {
        if self.edit_for.is_some() {
            return;
        }
        // the mouse holds something: Esc puts it back, the other keys wait (they would change what it holds)
        if !matches!(self.drag, Drag::None) {
            if vk == 0x1B {
                self.cancel_drag(cx);
            }
            return cx.handled();
        }
        if self.voice.is_some() {
            // Space, Enter, Esc, K end the recording; nothing else happens meanwhile
            if matches!(vk, 0x20 | 0x0D | 0x1B | 0x4B) {
                self.end_voice();
                cx.repaint();
            }
            return cx.handled();
        }
        let fps = self.project.fps as i64;
        match self.menu {
            Some(Menu::Lang(hi)) => {
                self.lang_key(hi, vk, cx);
                return cx.handled();
            }
            // (Tab and Enter go through its entries: the window does that)
            Some(_) => {
                if vk == 0x1B {
                    self.menu = None;
                    cx.handled();
                    cx.repaint();
                }
                return;
            }
            None => {}
        }
        if let Some(d) = self.dialog {
            if vk == 0x1B {
                if d == Dialog::Exporting {
                    self.exporting_answer(false, cx);
                    return cx.handled();
                }
                if d == Dialog::Export && matches!(self.export, ExportState::Running { .. }) {
                    return;
                }
                self.dialog = None;
                if !matches!(self.export, ExportState::Running { .. }) {
                    self.export = ExportState::Idle;
                }
                cx.handled();
                cx.repaint();
            }
            return;
        }
        if self.screen == Screen::Start {
            match vk {
                0x4E if mods.ctrl => {
                    self.new_project(cx);
                }
                0x4F if mods.ctrl => self.pick_project(cx),
                0x70 => self.dialog = Some(Dialog::Help),
                _ => return,
            }
            cx.handled();
            cx.repaint();
            return;
        }
        match vk {
            0x20 => self.toggle_play(cx),
            0x4A => self.shuttle_key(-1, cx),
            0x4B => self.shuttle_key(0, cx),
            0x4C => self.shuttle_key(1, cx),
            0x53 if !mods.ctrl => self.split(cx),
            0x53 if mods.shift => self.project_menu("save_as", cx),
            0x53 if mods.ctrl => {
                // said every time: done, or why not
                self.dirty = Some(Instant::now());
                self.save_failed = false;
                if self.save_now() {
                    self.say(tr("Saved"), cx);
                }
            }
            0x2E | 0x08 => self.delete(mods.shift, cx),
            0x5A if mods.ctrl && mods.shift => self.redo(cx),
            0x5A if mods.ctrl => self.undo(cx),
            0x59 if mods.ctrl => self.redo(cx),
            0x41 if mods.ctrl => self.selected = self.project.all_ids(),
            0x43 if mods.ctrl => self.copy_clips(),
            0x58 if mods.ctrl => {
                self.copy_clips();
                if !self.selected.is_empty() {
                    self.delete(false, cx);
                }
            }
            0x56 if mods.ctrl => self.paste_clips(cx),
            0x44 if mods.ctrl => self.duplicate_clips(),
            0x45 if mods.ctrl => {
                self.dialog = Some(Dialog::Export);
                self.check_hw(cx);
            }
            0x49 if mods.ctrl => self.pick_media(cx),
            0x4E if mods.ctrl => {
                self.new_project(cx);
            }
            0x4F if mods.ctrl => self.pick_project(cx),
            0x54 => {
                self.add_text(TextStyle { text: tr("Your text").into(), ..TextStyle::default() }, cx);
            }
            0x50 if !mods.ctrl => self.save_picture(cx),
            0x52 if !mods.ctrl => self.toggle_voice(cx),
            0x4E => {
                self.set.snap = !self.set.snap;
                self.set.save();
                self.say(if self.set.snap { tr("Snapping on") } else { tr("Snapping off") }, cx);
            }
            0x25 => self.seek(self.playhead - if mods.shift { fps } else { 1 }, cx),
            0x27 => self.seek(self.playhead + if mods.shift { fps } else { 1 }, cx),
            0x24 => self.seek(0, cx),
            0x23 => self.seek(self.project.duration(), cx),
            0x26 => self.jump_cut(-1, cx),
            0x28 => self.jump_cut(1, cx),
            0xBB | 0x6B => self.zoom_by(1.25, None),
            0xBD | 0x6D => self.zoom_by(0.8, None),
            0x5A => self.fit_zoom(),
            0x1B => self.selected.clear(),
            0x70 => self.dialog = Some(Dialog::Help),
            _ => return,
        }
        cx.handled();
        cx.repaint();
    }

    /// Up / Down: the previous or next clip edge.
    fn jump_cut(&mut self, dir: i64, cx: &mut Cx) {
        let pts = self.project.snap_points(&[], -1);
        let next = if dir > 0 { pts.iter().copied().find(|p| *p > self.playhead) } else { pts.iter().rev().copied().find(|p| *p < self.playhead && *p >= 0) };
        if let Some(f) = next {
            self.seek(f, cx);
        }
    }

    pub fn zoom_by(&mut self, k: f32, around: Option<f32>) {
        // the point that stays still: the mouse, the playhead, or the middle when the playhead is out of sight
        let end = (self.tl_rect.right() - 12.0).max(self.tl_x0 + 1.0);
        let head = self.x_of(self.playhead);
        let x = around.unwrap_or(if (self.tl_x0..=end).contains(&head) { head } else { (self.tl_x0 + end) / 2.0 });
        let frame = (x - self.tl_x0 + self.tl_scroll) / self.zoom;
        self.zoom = (self.zoom * k).clamp(0.02, 40.0);
        self.tl_scroll = (frame * self.zoom - (x - self.tl_x0)).max(0.0);
    }

    fn wheel(&mut self, p: Pt, dx: f32, dy: f32, mods: Mods, cx: &mut Cx) {
        if self.dialog.is_some() {
            return;
        }
        // the menu of tracks stays with what it opened on: scrolling closes it
        self.menu = None;
        if self.tl_rect.contains(p) {
            if mods.ctrl {
                self.zoom_by(if dy > 0.0 { 1.2 } else { 1.0 / 1.2 }, Some(p.x));
            } else if mods.shift || dx != 0.0 {
                // (sideways, on a touchpad: Windows counts to the right)
                self.tl_scroll = (self.tl_scroll + (dx - dy) * 80.0).max(0.0);
            } else {
                self.tl_vscroll = (self.tl_vscroll - dy * 40.0).max(0.0);
            }
        } else if self.screen == Screen::Edit && p.x < panels::PAD + panels::BIN_W {
            self.bin_scroll = (self.bin_scroll - dy * 60.0).clamp(0.0, self.bin_h.max(0.0));
        } else {
            self.props_scroll = (self.props_scroll - dy * 60.0).clamp(0.0, self.props_h.max(0.0));
        }
        cx.repaint();
    }

    fn edit_text(&mut self, text: String, cx: &mut Cx) {
        match self.edit_for {
            Some("text") => {
                if let Some(id) = self.selected.first().copied() {
                    let before = self.project.clone();
                    if let Some(st) = self.project.clip_mut(id).and_then(|c| c.text.as_mut()) {
                        st.text = text;
                    }
                    // one undo step for a whole typing session
                    if !self.history.can_undo() || self.typing.is_none() {
                        self.typing = Some(id);
                        self.commit(before);
                    } else {
                        self.changed();
                    }
                }
            }
            Some("name") => {
                let before = self.project.clone();
                self.project.name = text;
                if self.typing.is_none() {
                    self.typing = Some(0);
                    self.commit(before);
                } else {
                    self.changed();
                }
            }
            _ => {}
        }
        cx.repaint();
    }
}

/// Splits a command line into its arguments (quotes group words).
pub fn split_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut any = false;
    for ch in s.chars() {
        match ch {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any {
                    out.push(std::mem::take(&mut cur));
                    any = false;
                }
            }
            c => {
                cur.push(c);
                any = true;
            }
        }
    }
    if any {
        out.push(cur);
    }
    out
}

/// Colours offered for texts and their boxes.
pub const SWATCHES: [&str; 10] = ["#ffffff", "#000000", "#ffd60a", "#ff375f", "#ee3fa6", "#bf5af2", "#0a84ff", "#64d2ff", "#30d158", "#ff9f0a"];

pub fn swatch_color(s: &str) -> Color {
    Color::parse(s).unwrap_or(Color::hex(0xffffff))
}

/// Ready-made texts of the bin: (name, style).
pub fn text_presets() -> Vec<(&'static str, TextStyle)> {
    vec![
        (tr("Title"), TextStyle { text: tr("Title").into(), size: 0.1, ..TextStyle::default() }),
        (tr("Subtitle"), TextStyle { text: tr("Subtitle").into(), size: 0.055, bold: false, ..TextStyle::default() }),
        (
            tr("Caption on a box"),
            TextStyle { text: tr("Your caption").into(), size: 0.05, bold: true, bg_opacity: 0.65, anim_in: model::Anim::Rise, ..TextStyle::default() },
        ),
        (
            tr("Big and bold"),
            TextStyle {
                text: tr("WOW").into(),
                font: "Impact".into(),
                size: 0.16,
                color: "#ffd60a".into(),
                anim_in: model::Anim::Slide,
                ..TextStyle::default()
            },
        ),
    ]
}

pub fn track_label(k: TrackKind) -> &'static str {
    match k {
        TrackKind::Video => tr("Main"),
        TrackKind::Overlay => tr("Overlay"),
        TrackKind::Text => tr("Text"),
        TrackKind::Audio => tr("Sound"),
        TrackKind::Music => tr("Music"),
    }
}

#[cfg(test)]
mod tests {
    /// A project that cannot be written stays marked changed (tried again later, never dropped); the failure is said
    /// once, and "Saved" is said when it works again.
    #[test]
    fn a_failed_save_keeps_the_changes_and_says_so_once() {
        use std::os::windows::fs::OpenOptionsExt;
        let _l = crate::i18n::LANG.lock();
        crate::i18n::set("en");
        let dir = std::env::temp_dir().join(format!("plume-cut-autosave-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("a.plumecut");
        let p = crate::model::Project::default();
        crate::project::save(&p, &f).unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&f).unwrap();
        let (mut dirty, mut failed) = (Some(std::time::Instant::now()), false);
        let said = super::autosave(&p, &f, &mut dirty, &mut failed);
        assert!(dirty.is_some() && failed);
        assert!(said.is_some_and(|s| s.starts_with("Could not save")));
        // tried again: still failing, not said again
        assert_eq!(super::autosave(&p, &f, &mut dirty, &mut failed), None);
        assert!(dirty.is_some());
        drop(held);
        assert_eq!(super::autosave(&p, &f, &mut dirty, &mut failed).as_deref(), Some("Saved"));
        assert!(dirty.is_none() && !failed);
        // a save that works as usual says nothing
        dirty = Some(std::time::Instant::now());
        assert_eq!(super::autosave(&p, &f, &mut dirty, &mut failed), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn args() {
        assert_eq!(super::split_args(r#"--add "C:\a b\c.mp4" "d.png"  e"#), vec!["--add", r"C:\a b\c.mp4", "d.png", "e"]);
        assert!(super::split_args("  ").is_empty());
    }
}

#[cfg(test)]
mod lang_tests {
    use super::*;

    #[test]
    fn every_language_is_offered() {
        let choices = lang_choices();
        assert_eq!(choices.len(), plume_ui::lang::ALL.len() + 1);
        assert_eq!((choices[0].0, lang_index("system")), ("system", 0));
        for (i, (_, code, name)) in plume_ui::lang::ALL.iter().enumerate() {
            assert_eq!(choices[i + 1], (*code, *name));
            // a settings file with that code keeps it, and the list finds it
            let set: crate::settings::Settings = serde_json::from_str(&format!(r#"{{"lang":"{code}"}}"#)).unwrap();
            assert_eq!((set.lang.as_str(), lang_index(&set.lang)), (*code, i + 1));
        }
        // an older file ("en", "fr", "system") still works; an unknown code is Like Windows
        assert_eq!((lang_index("en"), lang_index("fr")), (1, 2));
        for unknown in ["", "auto", "xx", "klingon"] {
            assert_eq!(lang_index(unknown), 0, "{unknown}");
        }
    }
}
