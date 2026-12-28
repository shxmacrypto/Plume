//! Plume PDF's window. Everything is drawn by hand (Direct2D): the tabs in the title bar, the tools, the page
//! thumbnails or the outline on the left, the pages on a calm grey ground, and over them search matches, form
//! fields and the annotations being made. Pages are drawn by Windows on the render thread and kept as pixels
//! at the zoom in use (sharp again once the zoom settles). Edits go through `edit` (lopdf); nothing is written
//! to disk without being asked, and the original file only after a confirmation.

pub mod draw;
mod paint;
mod settings_view;

use crate::{
    annots::{self, Old},
    edit::{self, Annot, Field, FieldKind, FieldValue, Kind, OutlineItem, PageGeom},
    i18n::{fill, tr},
    render::{Job, LoadFail, Pixels, Renderer, Reply},
    settings::{Memory, Settings, Signature},
    text::{self, Found, PageText},
};
use lopdf::{Document, ObjectId};
use plume_ui::{Area, Button, Canvas, Color, Cursor, Cx, Event, Gfx, Handler, Hits, Mods, PaintCx, Pt, Rect, Window, parts, pt, rect};
use std::{
    any::Any,
    cell::Cell,
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};
use windows::Win32::Graphics::Imaging::IWICImagingFactory;

pub const TITLE_H: f32 = parts::TITLE_H;
pub const BAR_H: f32 = 60.0;
pub const SIDE_W: f32 = parts::SIDEBAR_W;
pub const THUMB_W: f32 = 112.0;
pub const GAP: f32 = 14.0;
pub const MARGIN: f32 = 24.0;
/// Points → DIPs at 100 %.
pub const PT: f32 = 96.0 / 72.0;

pub const SETTLE: usize = 1;
pub const TICK: usize = 2;
pub const TYPED: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Hand,
    /// Select text, to copy it.
    Select,
    Highlight,
    Note,
    Ink,
    Text,
    Sign,
}

impl Tool {
    pub const ALL: [Tool; 7] = [Tool::Hand, Tool::Select, Tool::Highlight, Tool::Note, Tool::Ink, Tool::Text, Tool::Sign];

    /// The key that takes it.
    pub fn key(self) -> char {
        match self {
            Tool::Hand => 'H',
            Tool::Select => 'V',
            Tool::Highlight => 'M',
            Tool::Note => 'N',
            Tool::Ink => 'D',
            Tool::Text => 'T',
            Tool::Sign => 'S',
        }
    }

    /// It changes the file.
    pub fn edits(self) -> bool {
        !matches!(self, Tool::Hand | Tool::Select)
    }
}

/// Text selected on a page: its characters `a`..`b` (`a` is where the press was, so it can be after `b`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextSel {
    pub page: usize,
    pub a: usize,
    pub b: usize,
}

impl TextSel {
    pub fn range(&self) -> (usize, usize) {
        (self.a.min(self.b), self.a.abs_diff(self.b))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    Width,
    Page,
    Free,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Loading,
    Password { wrong: bool },
    Ready,
    Failed(String),
}

#[derive(Clone)]
pub enum Undo {
    Annots(Vec<Annot>),
    Fields(HashMap<ObjectId, FieldValue>),
    /// The whole document before a change of its pages, and the size of its file (bytes).
    Doc(Box<Document>, Vec<Annot>, HashMap<ObjectId, FieldValue>, usize),
    /// The same, before a save wrote the annotations and the values into the document. Nothing changed on screen then:
    /// undoing goes through it, on to the change before.
    Saved(Box<Document>, Vec<Annot>, HashMap<ObjectId, FieldValue>, usize),
    /// What the next save does with the file's protection.
    Protect(Protect),
}

/// What the next save does with the file's protection (it is not a part of what undo gives back once saved).
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Protect {
    #[default]
    Keep,
    Remove,
    /// A new password.
    New(String),
}

/// What else was read in a document: its pages, in order, and whether it has a digital signature.
struct Read {
    pages: Vec<ObjectId>,
    signed: bool,
}

/// A file as it was when read or written here: the time it was changed, its size.
type Stamp = Option<(std::time::SystemTime, u64)>;

fn stamp(p: &Path) -> Stamp {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}

/// Two ways of writing the same file's place ("C:\\a.pdf" and "c:\\x\\..\\A.PDF", a short name, a link…).
fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((std::fs::canonicalize(a), std::fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

/// Undo steps kept per tab.
pub const UNDO_STEPS: usize = 30;
/// What the copies of the whole document kept for undo may weigh together (counted in bytes of the file): a big
/// file keeps fewer steps, so memory never runs out.
pub const UNDO_DOC_BYTES: usize = 384 << 20;

/// Adds an undo step: at most `UNDO_STEPS`, and the oldest steps go while the document copies weigh more than
/// `UNDO_DOC_BYTES` (the newest copy always stays).
pub fn push_undo(undo: &mut Vec<Undo>, u: Undo) {
    undo.push(u);
    if undo.len() > UNDO_STEPS {
        undo.remove(0);
    }
    let weight = |v: &[Undo]| v.iter().map(|u| if let Undo::Doc(_, _, _, n) | Undo::Saved(_, _, _, n) = u { *n } else { 0 }).sum::<usize>();
    while weight(undo) > UNDO_DOC_BYTES && undo.iter().filter(|u| matches!(u, Undo::Doc(..) | Undo::Saved(..))).count() > 1 {
        undo.remove(0);
    }
}

pub struct Tab {
    /// Its own for as long as it is open (`ver` changes with the pages, its place with the tabs beside it).
    pub id: u64,
    pub path: Option<PathBuf>,
    pub name: String,
    /// Changes with every new version of the pages (render cache key).
    pub ver: u64,
    pub bytes: Arc<Vec<u8>>,
    /// Password the bytes need (the original file's; versions made here are kept unprotected in memory).
    pub render_pw: Option<String>,
    /// The file's password: a saved copy is protected with it again.
    pub password: Option<String>,
    /// A change of the protection, made by the next save.
    pub protect: Protect,
    /// The file on disk as this tab knows it (another program may change it meanwhile).
    stamp: Stamp,
    /// The file on disk has a digital signature, which writing it again breaks.
    signed: bool,
    pub doc: Option<Document>,
    /// lopdf could not read it: the pages show, but nothing can be changed.
    pub readonly: Option<String>,
    pub status: Status,
    pub geoms: Vec<PageGeom>,
    /// Page sizes from Windows (points), used until (or if) lopdf has read the file.
    pub win_sizes: Vec<(f32, f32)>,
    pub texts: Vec<PageText>,
    /// The pages `texts` are of.
    text_pages: Vec<ObjectId>,
    pub texts_ready: bool,
    pub outline: Vec<OutlineItem>,
    pub fields: Vec<Field>,
    pub values: HashMap<ObjectId, FieldValue>,
    pub annots: Vec<Annot>,
    /// The annotations already in the document.
    pub old: Vec<Old>,
    pub undo: Vec<Undo>,
    /// What was undone, the last one last; emptied by any new change.
    pub redo: Vec<Undo>,
    /// The field being typed in, whose text before is already the last step back.
    typing: Option<ObjectId>,
    pub dirty: bool,
    pub zoom: f32,
    pub fit: Fit,
    pub sx: f32,
    pub sy: f32,
    /// Page rectangles in content coordinates (DIP), and the content's size.
    pub rects: Vec<Rect>,
    pub content: (f32, f32),
    pub sel: Vec<usize>,
    pub found: Vec<Found>,
    pub found_i: usize,
    pub restore: Option<usize>,
}

impl Tab {
    fn new(path: Option<PathBuf>, name: String, bytes: Vec<u8>, ver: u64, fit: Fit) -> Tab {
        Tab {
            id: ver,
            path,
            name,
            ver,
            bytes: Arc::new(bytes),
            render_pw: None,
            password: None,
            protect: Protect::Keep,
            stamp: None,
            signed: false,
            doc: None,
            readonly: None,
            status: Status::Loading,
            geoms: Vec::new(),
            win_sizes: Vec::new(),
            texts: Vec::new(),
            text_pages: Vec::new(),
            texts_ready: false,
            outline: Vec::new(),
            fields: Vec::new(),
            values: HashMap::new(),
            annots: Vec::new(),
            old: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            typing: None,
            dirty: false,
            zoom: 1.0,
            fit,
            sx: 0.0,
            sy: 0.0,
            rects: Vec::new(),
            content: (0.0, 0.0),
            sel: Vec::new(),
            found: Vec::new(),
            found_i: 0,
            restore: None,
        }
    }

    /// Displayed page sizes in points.
    pub fn sizes(&self) -> Vec<(f32, f32)> {
        if !self.geoms.is_empty() && (self.win_sizes.is_empty() || self.win_sizes.len() == self.geoms.len()) {
            self.geoms.iter().map(|g| g.size()).collect()
        } else {
            self.win_sizes.clone()
        }
    }

    pub fn geom(&self, page: usize) -> PageGeom {
        if let Some(g) = self.geoms.get(page) {
            return *g;
        }
        let (w, h) = self.win_sizes.get(page).copied().unwrap_or((612.0, 792.0));
        PageGeom { x0: 0.0, y0: 0.0, x1: w, y1: h, rotate: 0 }
    }

    pub fn pages(&self) -> usize {
        self.sizes().len()
    }

    pub fn k(&self) -> f32 {
        self.zoom * PT
    }

    pub fn editable(&self) -> bool {
        self.doc.is_some() && self.status == Status::Ready
    }

    /// A change is about to be made: how things are now is a step back, and what was undone is forgotten.
    fn step(&mut self, u: Undo) {
        self.redo.clear();
        self.typing = None;
        push_undo(&mut self.undo, u);
    }

    /// The text typed in field `id` so far. One step back for all that is typed in it while it is open.
    fn typed(&mut self, id: ObjectId, text: String) {
        if self.typing != Some(id) {
            self.step(Undo::Fields(self.values.clone()));
            self.typing = Some(id);
        }
        self.values.insert(id, FieldValue::Text(text));
        self.dirty = true;
    }

    /// The document was written with what was being made in it: `written` takes its place.
    fn saved(&mut self, written: Document) {
        let (annots, values) = (std::mem::take(&mut self.annots), std::mem::take(&mut self.values));
        let before = self.doc.replace(written);
        // (an undo after it finds the document as it was, not the one that already holds the annotations)
        if let Some(before) = before
            && !(annots.is_empty() && values.is_empty())
        {
            push_undo(&mut self.undo, Undo::Saved(Box::new(before), annots, values, self.bytes.len()));
        }
        self.redo.clear();
        self.typing = None;
        self.signed = false;
        self.undo.retain(|u| !matches!(u, Undo::Protect(_)));
        match std::mem::take(&mut self.protect) {
            Protect::Keep => {}
            Protect::Remove => self.password = None,
            Protect::New(p) => self.password = Some(p),
        }
        self.dirty = false;
    }

    /// The password the file is written with (None: none, or the file's own protection is written again as it was).
    fn save_password(&self) -> Option<String> {
        match &self.protect {
            Protect::Keep => self.password.clone(),
            Protect::Remove => None,
            Protect::New(p) => Some(p.clone()),
        }
    }

    /// The file on disk is no longer the one read (or written) here.
    fn changed_outside(&self) -> bool {
        let now = self.path.as_deref().and_then(stamp);
        now.is_some() && now != self.stamp
    }

    /// Takes the last change back (or makes the one taken back again). Some(true): the document itself changed, its
    /// pages are to be drawn again; None: there was nothing to take back.
    fn take_back(&mut self, again: bool) -> Option<bool> {
        let mut drawn = false;
        self.typing = None;
        loop {
            let u = if again { self.redo.pop() } else { self.undo.pop() }?;
            let size = self.bytes.len();
            // (the protection is the file's as it is now, not as it was before a save that changed it)
            let guard = self.doc.as_ref().and_then(|d| d.encryption_state.clone());
            let now = match u {
                Undo::Protect(p) => Undo::Protect(std::mem::replace(&mut self.protect, p)),
                Undo::Annots(a) => Undo::Annots(std::mem::replace(&mut self.annots, a)),
                Undo::Fields(v) => Undo::Fields(std::mem::replace(&mut self.values, v)),
                Undo::Doc(doc, annots, values, _) => {
                    drawn = true;
                    let old = self.doc.replace(*doc)?;
                    self.keep_guard(guard);
                    Undo::Doc(Box::new(old), std::mem::replace(&mut self.annots, annots), std::mem::replace(&mut self.values, values), size)
                }
                Undo::Saved(doc, annots, values, _) => {
                    drawn = true;
                    self.doc = Some(*doc);
                    self.keep_guard(guard);
                    (self.annots, self.values) = (annots, values);
                    continue;
                }
            };
            if again {
                push_undo(&mut self.undo, now);
            } else {
                push_undo(&mut self.redo, now);
            }
            self.dirty = true;
            return Some(drawn);
        }
    }

    fn keep_guard(&mut self, guard: Option<lopdf::EncryptionState>) {
        if let Some(d) = self.doc.as_mut() {
            d.encryption_state = guard;
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    Min,
    Max,
    Close,
    Tab(usize),
    TabClose(usize),
    NewTab,
    Btn(&'static str),
    Tool(Tool),
    Swatch(usize),
    /// The pen's width; the size of the text (places in `INK_WIDTHS`, `TEXT_SIZES`).
    Width(usize),
    /// Highlight, underline or strike out.
    Mark(usize),
    TextSize(usize),
    PageBox,
    SideTab(u8),
    Thumb(usize),
    Outline(usize),
    Page(usize),
    Annot(usize),
    /// An annotation already in the document (a place in `Tab::old`).
    Old(usize),
    Handle(usize),
    Field(usize),
    SearchBox,
    Menu(usize),
    ModalOk,
    ModalAlt,
    ModalCancel,
    ModalField,
    Pad,
    Recent(usize),
    RecentForget(usize),
    /// The dimmed window behind a dialog (catches clicks).
    Shade,
    Choice(&'static str, usize),
    Toggle(&'static str),
    VScroll,
    /// The scroll bar of the column of pages.
    SideScroll,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Drag {
    /// `on`: the annotation of the document pressed; a click without a move selects it.
    Pan {
        start: Pt,
        sx: f32,
        sy: f32,
        on: Option<usize>,
    },
    /// An annotation of the document being moved, by view points.
    MoveOld {
        i: usize,
        start: Pt,
        by: (f32, f32),
    },
    VScroll {
        start: f32,
        sy: f32,
    },
    SideScroll {
        start: f32,
        from: f32,
    },
    /// Text being selected, from this position on this page.
    Select {
        page: usize,
        from: usize,
    },
    Thumb {
        from: usize,
        start: Pt,
        active: bool,
        to: usize,
    },
    Highlight {
        page: usize,
        a: (f32, f32),
        b: (f32, f32),
    },
    Ink {
        page: usize,
        pts: Vec<(f32, f32)>,
    },
    TextBox {
        page: usize,
        a: (f32, f32),
        b: (f32, f32),
    },
    Click {
        page: usize,
        at: (f32, f32),
    },
    Move {
        i: usize,
        start: Pt,
        orig: [f32; 4],
    },
    Resize {
        i: usize,
        start: Pt,
        orig: [f32; 4],
    },
    Pad,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Modal {
    Password {
        wrong: bool,
    },
    /// `changed`: another program changed the file since it was opened. `signed`: it has a digital signature.
    ConfirmSave {
        changed: bool,
        signed: bool,
    },
    ConfirmClose(usize),
    ConfirmQuit,
    Split,
    NoteText {
        i: usize,
        new: bool,
    },
    TextBox {
        i: usize,
        new: bool,
    },
    /// The words of an annotation of the document.
    OldText {
        i: usize,
    },
    /// The file's password: set, changed or removed.
    Protect {
        step: Step,
        wrong: bool,
        first: String,
    },
    Signature {
        strokes: Vec<Vec<(f32, f32)>>,
        pad: Rect,
    },
    /// The file's protection cannot be written again: save without it, or cancel (never a weaker one in silence).
    Unprotected {
        then: Pending,
    },
}

/// Where setting a password is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The author restricted the file: their password first.
    Owner,
    New,
    Again,
}

/// A save waiting for the person's answer about the file's protection.
#[derive(Clone, Debug, PartialEq)]
pub enum Pending {
    Save(PathBuf),
    Extract(Vec<usize>, PathBuf),
    Split(String, PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditFor {
    Search,
    PageBox,
    Modal,
    Field(usize),
}

pub struct Menu {
    pub x: f32,
    pub y: f32,
    pub items: Vec<(String, &'static str)>,
    /// Opened by the toolbar's "more" button (it shows as pressed).
    pub more: bool,
    /// The settings' list of languages: the ids are language codes ("system" or a code of `plume_ui::lang::ALL`),
    /// the current one is checked.
    pub langs: bool,
    /// The options of form field `field` (a drop-down list or a list box): the ids are unused, the items are the
    /// options in order (then "Other value…" for a list one may type in), the chosen ones are checked.
    pub field: Option<usize>,
    /// The first item shown, when they do not all fit (the wheel scrolls them).
    pub top: usize,
    /// The item the arrow keys are on.
    pub hot: Option<usize>,
    /// Opened on this page: what it does is done to it, whatever the pages selected in the sidebar.
    pub page: Option<usize>,
}

impl Menu {
    fn new(x: f32, y: f32, items: Vec<(String, &'static str)>) -> Menu {
        Menu { x, y, items, more: false, langs: false, field: None, top: 0, hot: None, page: None }
    }
}

/// Colours of Plume PDF: plume-ui's theme (`skin`, for the shared controls), with the accent of the app's icon. Only
/// the paper of dark pages is Plume PDF's own (it matches the colours the render thread gives inverted pages).
#[derive(Clone)]
pub struct Pal {
    pub dark: bool,
    pub skin: plume_ui::Theme,
    pub paper_dark: Color,
}

/// The accent: the main colour of Plume PDF's icon.
pub const ACCENT: u32 = 0xe5383b;

impl Pal {
    pub fn new(dark: bool) -> Pal {
        Pal { dark, skin: plume_ui::Theme::new(dark, plume_ui::look::accent(Some(Color::hex(ACCENT)))), paper_dark: Color::hex(0x1e1e1e) }
    }
}

/// Annotation colors offered: highlight, ink and text.
pub const HL_COLORS: [[f32; 3]; 4] = [[1.0, 0.86, 0.2], [0.55, 0.9, 0.45], [0.45, 0.8, 1.0], [1.0, 0.55, 0.75]];
pub const INK_COLORS: [[f32; 3]; 4] = [[0.08, 0.2, 0.55], [0.1, 0.1, 0.1], [0.85, 0.15, 0.2], [0.1, 0.55, 0.3]];
/// The pen's widths and the sizes of a text box, in points.
pub const INK_WIDTHS: [f32; 3] = [1.0, 2.0, 5.0];
pub const TEXT_SIZES: [f32; 4] = [9.0, 12.0, 16.0, 24.0];
pub const NOTE_COLOR: [f32; 3] = [1.0, 0.83, 0.3];

struct PixEntry {
    px: Rc<Pixels>,
    used: u64,
}

pub struct App {
    pub win: Window,
    #[allow(dead_code)]
    pub gfx: Rc<Gfx>,
    pub wic: IWICImagingFactory,
    pub pal: Pal,
    pub set: Settings,
    pub mem: Memory,
    pub sig: Option<Signature>,
    pub renderer: Renderer,
    pub tabs: Vec<Tab>,
    pub cur: usize,
    pub next_gen: u64,
    pix: HashMap<Job, PixEntry>,
    pix_bytes: usize,
    pub inflight: HashSet<Job>,
    uploaded: HashMap<u64, u64>,
    pub frame: u64,
    pub view: Rect,
    pub hits: Hits<Hit>,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
    pub drag: Option<Drag>,
    pub tool: Tool,
    pub text_sel: Option<TextSel>,
    pub selected: Option<usize>,
    /// The annotation of the document selected (a place in `Tab::old`).
    pub selected_old: Option<usize>,
    pub side_tab: u8,
    pub side_scroll: f32,
    pub side_h: f32,
    pub side_view: f32,
    /// The page the column last brought into view, so that it follows the reading and not the wheel.
    pub side_page: usize,
    pub thumb_rects: Vec<(usize, Rect)>,
    pub search_open: bool,
    pub query: String,
    pub edit_for: Option<EditFor>,
    pub edit_shown: Option<EditFor>,
    pub edit_rect: Option<Rect>,
    pub modal: Option<Modal>,
    pub modal_text: String,
    pub menu: Option<Menu>,
    pub toast: Option<(String, Instant)>,
    /// The tab in use closes once it is saved (the question asked when closing it).
    close_after: bool,
    /// The file (its tab's `id`) opened while a question was asked about another: shown once it is answered.
    waiting: Option<u64>,
    /// The page the menu that is answering was opened on.
    menu_page: Option<usize>,
    /// What was undone, put aside while an annotation is held: only a real move forgets it.
    redo_aside: Vec<Undo>,
    pub settings_open: bool,
    pub settings_scroll: f32,
    pub settings_h: f32,
    pub zoom_changed: Instant,
    pub dirty_flag: Rc<Cell<bool>>,
    pub force_close: Rc<Cell<bool>>,
    /// Windows was told that unsaved changes hold back the end of the session (its reason is shown).
    pub blocking: Rc<Cell<bool>>,
    pub log: Vec<String>,
    pub page_box_text: String,
    pub page_box: Rect,
    pub pending_thumbs: Vec<Job>,
}

pub fn with_app(h: &mut dyn Handler) -> Option<&mut App> {
    h.as_any().downcast_mut::<App>()
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "PDF".into())
}

fn job_key(j: &Job) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    j.hash(&mut h);
    h.finish()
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
        let sender = win.sender();
        let renderer = Renderer::start(move |r: Reply| {
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.on_render(r, cx);
                }
            });
        });
        let wic = gfx.wic.clone();
        let dirty_flag = Rc::new(Cell::new(false));
        let force_close = Rc::new(Cell::new(false));
        let blocking = Rc::new(Cell::new(false));
        win.set_dark(dark);
        win.timer(TICK, Some(500));
        App {
            win,
            gfx,
            wic,
            pal: Pal::new(dark),
            set,
            mem: Memory::load(),
            sig: Signature::load(),
            renderer,
            tabs: Vec::new(),
            cur: 0,
            next_gen: 1,
            pix: HashMap::new(),
            pix_bytes: 0,
            inflight: HashSet::new(),
            uploaded: HashMap::new(),
            frame: 0,
            view: rect(0.0, 0.0, 800.0, 600.0),
            hits: Hits::default(),
            hover: None,
            pressed: None,
            drag: None,
            tool: Tool::Hand,
            text_sel: None,
            selected: None,
            selected_old: None,
            side_tab: 0,
            side_scroll: 0.0,
            side_h: 0.0,
            side_view: 0.0,
            side_page: usize::MAX,
            thumb_rects: Vec::new(),
            search_open: false,
            query: String::new(),
            edit_for: None,
            edit_shown: None,
            edit_rect: None,
            modal: None,
            modal_text: String::new(),
            menu: None,
            toast: None,
            close_after: false,
            waiting: None,
            menu_page: None,
            redo_aside: Vec::new(),
            settings_open: false,
            settings_scroll: 0.0,
            settings_h: 0.0,
            zoom_changed: Instant::now() - Duration::from_secs(5),
            dirty_flag,
            force_close,
            blocking,
            log: Vec::new(),
            page_box_text: String::new(),
            page_box: Rect::default(),
            pending_thumbs: Vec::new(),
        }
    }

    /// Files dropped, and closing with changes not saved. To call once the window has this app: before, it takes no hook.
    pub fn listen(&self) {
        install_hook(&self.win, self.dirty_flag.clone(), self.force_close.clone(), self.blocking.clone());
    }

    pub fn note(&mut self, s: impl Into<String>) {
        if self.log.len() > 300 {
            self.log.remove(0);
        }
        self.log.push(s.into());
    }

    pub fn say(&mut self, text: impl Into<String>, cx: &mut Cx) {
        let t = text.into();
        self.note(format!("toast: {t}"));
        self.toast = Some((t, Instant::now()));
        cx.repaint();
    }

    pub fn tab(&self) -> Option<&Tab> {
        self.tabs.get(self.cur)
    }

    pub fn tab_mut(&mut self) -> Option<&mut Tab> {
        self.tabs.get_mut(self.cur)
    }

    fn new_gen(&mut self) -> u64 {
        self.next_gen += 1;
        self.next_gen
    }

    fn sync_dirty(&self) {
        // (the new words of an annotation of the file are a change before they are in it: `ask_quit` keeps them)
        let typing = matches!(self.modal, Some(Modal::OldText { i })
            if self.tab().and_then(|t| t.old.get(i)).is_some_and(|o| o.text.trim_end() != self.modal_text.trim_end()));
        let dirty = typing || self.tabs.iter().any(|t| t.dirty);
        self.dirty_flag.set(dirty);
        // everything saved: the end of the session is no longer held back
        if !dirty && self.blocking.replace(false) {
            unsafe {
                let _ = windows::Win32::System::Shutdown::ShutdownBlockReasonDestroy(self.win.hwnd);
            }
        }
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
        crate::i18n::set(&self.set.lang);
        self.set_theme();
        self.set.save();
        cx.repaint();
    }

    fn default_fit(&self) -> (Fit, f32) {
        match self.set.zoom.as_str() {
            "page" => (Fit::Page, 1.0),
            "100" => (Fit::Free, 1.0),
            _ => (Fit::Width, 1.0),
        }
    }

    // ───────────────────────── opening ─────────────────────────

    /// Files given on the command line, dropped on the window or chosen: each in its own tab.
    pub fn open_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Cx) {
        for p in paths {
            self.open_path(p, cx);
        }
    }

    pub fn open_path(&mut self, p: PathBuf, cx: &mut Cx) {
        if let Some(i) = self.tabs.iter().position(|t| t.path.as_deref().is_some_and(|q| same_file(q, &p))) {
            self.show_opened(i, cx);
            return;
        }
        let seen = stamp(&p);
        let bytes = match std::fs::read(&p) {
            Ok(b) => b,
            Err(_) => {
                self.say(fill(tr("Could not open “{name}”."), &[&file_name(&p)]), cx);
                return;
            }
        };
        let ver = self.new_gen();
        let (fit, zoom) = self.default_fit();
        let mut t = Tab::new(Some(p.clone()), file_name(&p), bytes, ver, fit);
        t.zoom = zoom;
        t.stamp = seen;
        if self.set.remember_page {
            t.restore = self.mem.pages.get(&Memory::key(&p)).copied().filter(|&n| n > 0);
        }
        self.mem.opened(&p);
        self.mem.save();
        self.note(format!("open {}", p.display()));
        self.tabs.push(t);
        self.show_opened(self.tabs.len() - 1, cx);
        self.parse(ver, None, false);
    }

    /// A question is open about the tab in use, which stays the one in use until the answer. (The password's one is
    /// about the tab shown: it comes and goes with it.)
    fn asking(&self) -> bool {
        self.modal.as_ref().is_some_and(|m| !matches!(m, Modal::Password { .. }))
    }

    /// Shows tab `i`, whose file was just opened: now, or once the question open is answered.
    fn show_opened(&mut self, i: usize, cx: &mut Cx) {
        if self.asking() {
            self.waiting = self.tabs.get(i).map(|t| t.id);
            cx.repaint();
            return;
        }
        self.waiting = None;
        self.settings_open = false;
        self.switch_to(i, cx);
    }

    /// Does `f` to the tab `id`, in use again if another file was opened while a dialog of Windows was. Nothing is done
    /// when it is closed.
    pub fn with_tab(&mut self, id: u64, cx: &mut Cx, f: impl FnOnce(&mut App, &mut Cx)) {
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else {
            self.close_after = false;
            return;
        };
        if i != self.cur {
            let after = self.close_after;
            self.settings_open = false;
            self.switch_to(i, cx);
            self.close_after = after;
        }
        f(self, cx);
    }

    /// A document made here (merge): a new tab, not saved yet.
    fn open_doc(&mut self, name: String, doc: Document, cx: &mut Cx) {
        let ver = self.new_gen();
        let (fit, zoom) = self.default_fit();
        let mut t = Tab::new(None, name, Vec::new(), ver, fit);
        t.zoom = zoom;
        t.doc = Some(doc);
        t.dirty = true;
        t.status = Status::Ready;
        self.tabs.push(t);
        self.cur = self.tabs.len() - 1;
        self.settings_open = false;
        self.reload_tab(cx);
        self.sync_dirty();
    }

    pub fn switch_to(&mut self, i: usize, cx: &mut Cx) {
        if i >= self.tabs.len() {
            return;
        }
        self.cur = i;
        self.selected = None;
        self.selected_old = None;
        self.text_sel = None;
        self.side_page = usize::MAX;
        self.menu = None;
        self.drag = None;
        // a field or a page number typed belongs to the tab left
        if matches!(self.edit_for, Some(EditFor::Field(_) | EditFor::PageBox)) {
            self.edit_for = None;
        }
        self.render_tab(i);
        let status = self.tabs[i].status.clone();
        if self.search_open && !self.query.is_empty() {
            self.run_search(false, cx);
        }
        if let Status::Password { wrong } = status {
            self.ask_password(wrong, cx);
        } else if matches!(self.modal, Some(Modal::Password { .. })) {
            self.close_modal(cx);
        }
        cx.repaint();
    }

    /// Gives the render thread the pages of tab `i`. The pages asked for and not drawn yet are forgotten there: those
    /// wanted are asked for again.
    fn render_tab(&mut self, i: usize) {
        if let Some(t) = self.tabs.get(i) {
            self.renderer.load(t.ver, t.bytes.clone(), t.render_pw.clone());
            self.inflight.clear();
        }
    }

    /// Reads the file with lopdf in the background (for editing, text and outline). `text_only`: the document is
    /// already here (a change made in the window), only its text is read again.
    fn parse(&mut self, ver: u64, pw: Option<String>, text_only: bool) {
        let Some(t) = self.tabs.iter().find(|t| t.ver == ver) else { return };
        let bytes = t.bytes.clone();
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let r = edit::load(&bytes, pw.as_deref()).map(|doc| {
                let texts = text::all(&doc);
                let geoms = edit::geometries(&doc);
                let outline = edit::outline(&doc);
                let fields = edit::fields(&doc);
                let old = annots::list(&doc);
                let more = Read { pages: edit::page_ids(&doc), signed: !text_only && edit::is_signed(&doc) };
                (doc, geoms, texts, outline, fields, old, more)
            });
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.parsed(ver, r, text_only, cx);
                }
            });
        });
    }

    #[allow(clippy::type_complexity)]
    fn parsed(
        &mut self,
        ver: u64,
        r: Result<(Document, Vec<PageGeom>, Vec<PageText>, Vec<OutlineItem>, Vec<Field>, Vec<Old>, Read), edit::LoadError>,
        text_only: bool,
        cx: &mut Cx,
    ) {
        let Some(i) = self.tabs.iter().position(|t| t.ver == ver) else { return };
        let t = &mut self.tabs[i];
        match r {
            Ok((doc, geoms, texts, outline, fields, old, more)) => {
                t.texts = texts;
                t.text_pages = more.pages;
                t.texts_ready = true;
                if !text_only {
                    t.doc = Some(doc);
                    t.geoms = geoms;
                    t.outline = outline;
                    t.fields = fields;
                    t.old = old;
                    t.signed = more.signed;
                    t.readonly = None;
                }
                let n = t.texts.len();
                self.note(format!("parsed ver {ver}: {n} pages"));
            }
            Err(edit::LoadError::Password) => password_refused(t),
            Err(edit::LoadError::Other(e)) => {
                t.readonly = Some(e.clone());
                t.texts_ready = true;
                self.note(format!("lopdf: {e}"));
            }
        }
        if i == self.cur && self.search_open && !self.query.is_empty() {
            self.run_search(false, cx);
        }
        cx.repaint();
    }

    fn on_render(&mut self, r: Reply, cx: &mut Cx) {
        match r {
            Reply::Loaded { ver, result } => {
                let Some(i) = self.tabs.iter().position(|t| t.ver == ver) else { return };
                let t = &mut self.tabs[i];
                match result {
                    Ok(sizes) => {
                        t.win_sizes = sizes;
                        t.status = Status::Ready;
                        if i == self.cur && matches!(self.modal, Some(Modal::Password { .. })) {
                            self.close_modal(cx);
                        }
                    }
                    Err(LoadFail::Password) => {
                        let wrong = t.password.is_some();
                        t.status = Status::Password { wrong };
                        if i == self.cur {
                            self.ask_password(wrong, cx);
                        }
                    }
                    Err(LoadFail::Other(e)) => {
                        t.status = Status::Failed(e.clone());
                        self.note(format!("render load failed: {e}"));
                    }
                }
                cx.repaint();
            }
            Reply::Page { job, px } => {
                self.inflight.remove(&job);
                self.pix_bytes += px.data.len();
                if let Some(old) = self.pix.insert(job, PixEntry { px: Rc::new(px), used: self.frame }) {
                    self.pix_bytes -= old.px.data.len();
                }
                cx.repaint();
            }
            Reply::Failed { job } => {
                self.inflight.remove(&job);
            }
        }
    }

    fn ask_password(&mut self, wrong: bool, cx: &mut Cx) {
        self.modal = Some(Modal::Password { wrong });
        self.modal_text.clear();
        self.edit_for = Some(EditFor::Modal);
        self.edit_shown = None;
        cx.repaint();
    }

    fn give_password(&mut self, pw: String, cx: &mut Cx) {
        let Some(t) = self.tabs.get_mut(self.cur) else { return };
        t.password = Some(pw.clone());
        t.render_pw = Some(pw.clone());
        t.status = Status::Loading;
        let ver = t.ver;
        self.render_tab(self.cur);
        self.parse(ver, Some(pw), false);
        self.close_modal(cx);
    }

    pub fn close_tab(&mut self, i: usize, force: bool, cx: &mut Cx) {
        if i >= self.tabs.len() {
            return;
        }
        if self.tabs[i].dirty && !force {
            self.modal = Some(Modal::ConfirmClose(i));
            cx.repaint();
            return;
        }
        self.remember_page_of(i);
        let ver = self.tabs[i].ver;
        self.tabs.remove(i);
        self.drop_pixels(|j| j.ver == ver);
        if self.cur >= self.tabs.len() {
            self.cur = self.tabs.len().saturating_sub(1);
        } else if i < self.cur {
            self.cur -= 1;
        }
        if !self.tabs.is_empty() {
            self.switch_to(self.cur, cx);
        } else if matches!(self.modal, Some(Modal::Password { .. })) {
            self.close_modal(cx);
        }
        self.sync_dirty();
        cx.repaint();
    }

    fn remember_page_of(&mut self, i: usize) {
        // never shown (or its password never given): the page kept for it is still the one it was left on
        if self.tabs[i].rects.is_empty() || self.tabs[i].restore.is_some() {
            return;
        }
        let page = self.current_page_of(i);
        if let Some(p) = self.tabs[i].path.clone() {
            self.mem.pages.insert(Memory::key(&p), page);
            if self.mem.pages.len() > 400 {
                let k = self.mem.pages.keys().next().cloned().unwrap_or_default();
                self.mem.pages.remove(&k);
            }
        }
    }

    fn drop_pixels(&mut self, f: impl Fn(&Job) -> bool) {
        let gone: Vec<Job> = self.pix.keys().filter(|j| f(j)).copied().collect();
        for j in gone {
            if let Some(e) = self.pix.remove(&j) {
                self.pix_bytes -= e.px.data.len();
            }
        }
    }

    // ───────────────────────── layout, zoom, pages ─────────────────────────

    /// Page rectangles for the current zoom (and the zoom itself, for the fitting modes).
    pub fn relayout(&mut self) {
        let (w, h) = (self.view.w, self.view.h);
        if let Some(t) = self.tabs.get_mut(self.cur) {
            lay_out(t, w, h);
        }
    }

    pub fn current_page_of(&self, i: usize) -> usize {
        self.tabs.get(i).map_or(0, |t| page_read(t, self.view.h))
    }

    pub fn current_page(&self) -> usize {
        self.current_page_of(self.cur)
    }

    pub fn go_page(&mut self, p: usize, cx: &mut Cx) {
        self.relayout();
        let view_h = self.view.h;
        if let Some(t) = self.tab_mut()
            && let Some(r) = t.rects.get(p.min(t.rects.len().saturating_sub(1)))
        {
            t.sy = r.y - 8.0;
            clamp_scroll(t, 0.0, view_h);
        }
        cx.repaint();
    }

    /// Screen rectangle of page `i`.
    pub fn page_screen(&self, i: usize) -> Option<Rect> {
        let t = self.tab()?;
        t.rects.get(i).map(|r| rect(r.x - t.sx + self.view.x, r.y - t.sy + self.view.y, r.w, r.h))
    }

    /// The page under a screen point, and the point in that page's view points.
    pub fn page_at(&self, p: Pt) -> Option<(usize, (f32, f32))> {
        let t = self.tab()?;
        let k = t.k();
        (0..t.rects.len()).find_map(|i| {
            let r = self.page_screen(i)?;
            r.contains(p).then(|| (i, ((p.x - r.x) / k, (p.y - r.y) / k)))
        })
    }

    /// Page `i`'s view points → screen.
    pub fn to_screen(&self, i: usize, x: f32, y: f32) -> Pt {
        let k = self.tab().map(|t| t.k()).unwrap_or(1.0);
        let r = self.page_screen(i).unwrap_or_default();
        pt(r.x + x * k, r.y + y * k)
    }

    pub fn view_rect_screen(&self, i: usize, v: [f32; 4]) -> Rect {
        let k = self.tab().map(|t| t.k()).unwrap_or(1.0);
        let p = self.to_screen(i, v[0], v[1]);
        rect(p.x, p.y, v[2] * k, v[3] * k)
    }

    pub fn zoom_to(&mut self, z: f32, anchor: Option<Pt>, cx: &mut Cx) {
        self.relayout();
        let a = anchor.unwrap_or(pt(self.view.x + self.view.w / 2.0, self.view.y + self.view.h / 2.0));
        let under = self.page_at(a).or_else(|| {
            let i = self.current_page();
            let r = self.page_screen(i)?;
            let k = self.tab()?.k();
            Some((i, ((a.x - r.x) / k, (a.y - r.y) / k)))
        });
        let view = self.view;
        let Some(t) = self.tab_mut() else { return };
        t.zoom = z.clamp(0.1, 8.0);
        t.fit = Fit::Free;
        t.rects = layout_rects(t, view.w, view.h);
        t.content = (t.rects.iter().map(|r| r.right()).fold(0.0, f32::max) + MARGIN, t.rects.last().map(|r| r.bottom() + MARGIN).unwrap_or(0.0));
        if let Some((i, (x, y))) = under
            && let Some(r) = t.rects.get(i)
        {
            let k = t.zoom * PT;
            t.sx = r.x + x * k - (a.x - view.x);
            t.sy = r.y + y * k - (a.y - view.y);
        }
        clamp_scroll(t, view.w, view.h);
        self.zoom_changed = Instant::now();
        cx.timer(SETTLE, Some(180));
        cx.repaint();
    }

    pub fn set_fit(&mut self, fit: Fit, cx: &mut Cx) {
        let p = self.current_page();
        if let Some(t) = self.tab_mut() {
            t.fit = fit;
        }
        self.zoom_changed = Instant::now();
        cx.timer(SETTLE, Some(180));
        self.go_page(p, cx);
    }

    pub fn zoom_step(&mut self, up: bool, anchor: Option<Pt>, cx: &mut Cx) {
        const STEPS: [f32; 15] = [0.25, 0.33, 0.5, 0.67, 0.75, 0.9, 1.0, 1.1, 1.25, 1.5, 2.0, 2.5, 3.0, 4.0, 6.0];
        let z = self.tab().map(|t| t.zoom).unwrap_or(1.0);
        let next = if up {
            STEPS.iter().copied().find(|s| *s > z + 0.001).unwrap_or(8.0)
        } else {
            STEPS.iter().rev().copied().find(|s| *s < z - 0.001).unwrap_or(0.1)
        };
        self.zoom_to(next, anchor, cx);
    }

    pub fn scroll_by(&mut self, dx: f32, dy: f32, cx: &mut Cx) {
        let view = self.view;
        if let Some(t) = self.tab_mut() {
            t.sx += dx;
            t.sy += dy;
            clamp_scroll(t, view.w, view.h);
        }
        cx.repaint();
    }

    // ───────────────────────── pixels ─────────────────────────

    pub fn pixels(&mut self, job: &Job) -> Option<Rc<Pixels>> {
        let frame = self.frame;
        self.pix.get_mut(job).map(|e| {
            e.used = frame;
            e.px.clone()
        })
    }

    /// The closest picture of the same page already drawn (shown stretched while the right one comes).
    pub fn fallback(&mut self, job: &Job) -> Option<(Job, Rc<Pixels>)> {
        let frame = self.frame;
        let best = self
            .pix
            .iter()
            .filter(|(j, _)| j.ver == job.ver && j.page == job.page && j.dark == job.dark)
            .min_by_key(|(j, _)| (j.w as i64 - job.w as i64).unsigned_abs())
            .map(|(j, _)| *j)?;
        let e = self.pix.get_mut(&best)?;
        e.used = frame;
        Some((best, e.px.clone()))
    }

    /// Draws a page picture (uploaded to the graphics card once, forgotten when off screen).
    pub fn blit(&mut self, c: &mut Canvas, job: &Job, px: &Pixels, q: Rect) {
        let key = job_key(job);
        self.uploaded.insert(key, self.frame);
        let wic = self.wic.clone();
        c.image(key, q, 1.0, || unsafe {
            use windows::{Win32::Graphics::Imaging::GUID_WICPixelFormat32bppPBGRA, core::Interface};
            wic.CreateBitmapFromMemory(px.w, px.h, &GUID_WICPixelFormat32bppPBGRA, px.w * 4, &px.data).ok().and_then(|b| b.cast().ok())
        });
    }

    /// Asks for the pages wanted now (most wanted last: it is drawn first) and drops the others.
    pub fn want(&mut self, wanted: Vec<Job>) {
        let set: HashSet<Job> = wanted.iter().copied().collect();
        self.renderer.keep_only(|j| set.contains(j));
        self.inflight.retain(|j| set.contains(j));
        for j in wanted {
            if !self.pix.contains_key(&j) && !self.inflight.contains(&j) {
                self.inflight.insert(j);
                self.renderer.request(j);
            }
        }
    }

    /// End of a frame: pictures not on screen leave the graphics card; old pixels go when memory is full.
    pub fn tidy(&mut self, c: &mut Canvas) {
        let frame = self.frame;
        let old: Vec<u64> = self.uploaded.iter().filter(|(_, f)| **f + 1 < frame).map(|(k, _)| *k).collect();
        for k in old {
            c.forget_image(k);
            self.uploaded.remove(&k);
        }
        const BUDGET: usize = 384 << 20;
        if self.pix_bytes > BUDGET {
            let mut by_age: Vec<(u64, Job)> = self.pix.iter().map(|(j, e)| (e.used, *j)).collect();
            by_age.sort_by_key(|x| x.0);
            for (used, j) in by_age {
                if self.pix_bytes <= BUDGET * 3 / 4 || used + 1 >= frame {
                    break;
                }
                if let Some(e) = self.pix.remove(&j) {
                    self.pix_bytes -= e.px.data.len();
                    c.forget_image(job_key(&j));
                    self.uploaded.remove(&job_key(&j));
                }
            }
        }
    }

    // ───────────────────────── changes ─────────────────────────

    /// A new version of the current tab's document: rendered again, text read again.
    fn reload_tab(&mut self, cx: &mut Cx) {
        let ver = self.new_gen();
        let Some(t) = self.tabs.get_mut(self.cur) else { return };
        let Some(doc) = t.doc.as_ref() else { return };
        // in memory only, for Windows' engine that shows the pages: the text as it is now, without protection
        match edit::to_bytes_unprotected(doc) {
            Ok(b) => t.bytes = Arc::new(b),
            Err(e) => {
                self.say(e, cx);
                return;
            }
        }
        let old = t.ver;
        t.ver = ver;
        self.text_sel = None;
        t.render_pw = None;
        // the fields are read again below: options shown for one of them would no longer match
        if self.menu.as_ref().is_some_and(|m| m.field.is_some()) {
            self.menu = None;
        }
        t.geoms = edit::geometries(doc);
        t.outline = edit::outline(doc);
        t.fields = edit::fields(doc);
        t.old = annots::list(doc);
        self.selected_old = None;
        t.win_sizes.clear();
        // until the text is read again: each page keeps its own, wherever it went
        let pages = edit::page_ids(doc);
        t.texts = texts_of(std::mem::take(&mut t.texts), &t.text_pages, &pages);
        t.text_pages = pages;
        t.texts_ready = false;
        t.found.clear();
        let n = t.geoms.len();
        t.sel.retain(|&p| p < n);
        self.render_tab(self.cur);
        self.drop_pixels(|j| j.ver == old);
        self.parse(ver, None, true);
        self.relayout();
        self.sync_dirty();
        cx.repaint();
    }

    /// Changes the document's pages. Annotations and form values being made are written into it first.
    pub fn change(&mut self, what: impl FnOnce(&mut Document) -> edit::Res<()>, cx: &mut Cx) -> bool {
        let Some(t) = self.tabs.get_mut(self.cur) else { return false };
        if let Some(why) = &t.readonly {
            let msg = fill(tr("This file can be read but not changed ({why})."), &[why]);
            self.say(msg, cx);
            return false;
        }
        let Some(doc) = t.doc.as_mut() else {
            self.say(tr("The file is still opening."), cx);
            return false;
        };
        let before = doc.clone();
        let values: Vec<(ObjectId, FieldValue)> = t.values.iter().map(|(k, v)| (*k, v.clone())).collect();
        let r = edit::add_annots(doc, &t.annots).and_then(|_| edit::fill(doc, &values)).and_then(|_| what(doc));
        match r {
            Ok(()) => {
                let annots = std::mem::take(&mut t.annots);
                let vals = std::mem::take(&mut t.values);
                let size = t.bytes.len();
                t.step(Undo::Doc(Box::new(before), annots, vals, size));
                t.dirty = true;
                self.selected = None;
                self.reload_tab(cx);
                true
            }
            Err(e) => {
                *doc = before;
                self.say(e, cx);
                false
            }
        }
    }

    /// The pages an action applies to: the one its menu was opened on, else the ones selected in the sidebar, else the
    /// current one.
    pub fn target_pages(&self) -> Vec<usize> {
        if let Some(p) = self.menu_page {
            return vec![p];
        }
        match self.tab() {
            Some(t) if !t.sel.is_empty() => {
                let mut s = t.sel.clone();
                s.sort_unstable();
                s
            }
            _ => vec![self.current_page()],
        }
    }

    pub fn rotate(&mut self, delta: i32, cx: &mut Cx) {
        let pages = self.target_pages();
        if self.change(|d| edit::rotate_pages(d, &pages, delta), cx) {
            self.note(format!("rotated {pages:?} by {delta}"));
        }
    }

    pub fn delete_pages(&mut self, cx: &mut Cx) {
        let pages = self.target_pages();
        if self.change(|d| edit::delete_pages(d, &pages), cx) {
            let n = pages.len();
            if let Some(t) = self.tab_mut() {
                t.sel.clear();
            }
            self.say(if n == 1 { tr("Page deleted.").to_string() } else { fill(tr("{n} pages deleted."), &[&n.to_string()]) }, cx);
        }
    }

    pub fn move_pages(&mut self, moving: Vec<usize>, to: usize, cx: &mut Cx) {
        let n = self.tab().map(|t| t.pages()).unwrap_or(0);
        let order = edit::moved_order(n, &moving, to);
        if order.iter().enumerate().all(|(i, &o)| i == o) {
            return;
        }
        if self.change(|d| edit::set_order(d, &order), cx) {
            let sel: Vec<usize> = order.iter().enumerate().filter(|(_, o)| moving.contains(o)).map(|(i, _)| i).collect();
            if let Some(t) = self.tab_mut() {
                t.sel = sel;
            }
        }
    }

    /// The current document with what is being made written in (for saving).
    fn finished_doc(&self) -> edit::Res<Document> {
        let t = self.tab().ok_or("")?;
        let mut d = t.doc.clone().ok_or_else(|| tr("This file cannot be changed.").to_string())?;
        edit::add_annots(&mut d, &t.annots)?;
        let values: Vec<(ObjectId, FieldValue)> = t.values.iter().map(|(k, v)| (*k, v.clone())).collect();
        edit::fill(&mut d, &values)?;
        if t.protect != Protect::Keep {
            // another password, or none: the file's own protection is not written again
            d.encryption_state = None;
        }
        Ok(d)
    }

    /// `d` written to `path`, as the tab's file is protected (`plain`: without any protection, as the person chose).
    fn write_pdf(&self, d: &Document, path: &Path, plain: bool) -> edit::Res<()> {
        let pw = self.tab().and_then(Tab::save_password).filter(|_| !plain);
        if plain { edit::write_file(path, &edit::to_bytes_unprotected(d)?) } else { edit::save(d, path, pw.as_deref()) }
    }

    /// Saves the current tab to `path` (a copy, or the original after confirmation). The tab then shows that file.
    pub fn save_to(&mut self, path: PathBuf, cx: &mut Cx) -> bool {
        self.save_to_with(path, false, cx)
    }

    /// The file's protection cannot be written again: the person is asked (save without it, or cancel).
    fn protection_kept(&mut self, d: &Document, plain: bool, then: Pending, cx: &mut Cx) -> bool {
        if plain {
            return true;
        }
        let Some(why) = edit::protection_problem(d) else { return true };
        self.note(format!("protection cannot be kept: {why}"));
        self.modal = Some(Modal::Unprotected { then });
        cx.repaint();
        false
    }

    /// `plain`: the person chose to save without the file's protection.
    pub fn save_to_with(&mut self, path: PathBuf, plain: bool, cx: &mut Cx) -> bool {
        let d = match self.finished_doc() {
            Ok(d) => d,
            Err(e) => {
                self.say(e, cx);
                return false;
            }
        };
        if !self.protection_kept(&d, plain, Pending::Save(path.clone()), cx) {
            return false;
        }
        let mut d = d;
        if plain {
            // what is shown is what was written: no protection any more
            d.encryption_state = None;
        }
        match self.write_pdf(&d, &path, plain) {
            Ok(()) => {
                self.note(format!("saved {}", path.display()));
                if let Some(t) = self.tab_mut() {
                    if plain {
                        t.protect = Protect::Remove;
                    }
                    t.saved(d);
                    t.stamp = stamp(&path);
                    t.name = file_name(&path);
                    t.path = Some(path.clone());
                }
                self.mem.opened(&path);
                self.mem.save();
                self.reload_tab(cx);
                self.say(fill(tr("Saved “{name}”."), &[&file_name(&path)]), cx);
                // asked when closing: saved, the tab goes
                if std::mem::take(&mut self.close_after) {
                    self.close_tab(self.cur, true, cx);
                }
                true
            }
            Err(e) => {
                self.close_after = false;
                self.say(fill(tr("Could not save: {e}"), &[&e]), cx);
                false
            }
        }
    }

    fn suggested_name(&self, suffix: &str) -> String {
        let base = self.tab().map(|t| t.name.trim_end_matches(".pdf").trim_end_matches(".PDF").to_string()).unwrap_or_else(|| "Document".into());
        format!("{base}{suffix}.pdf")
    }

    pub fn ask_save_as(&mut self, cx: &mut Cx) {
        let Some(id) = self.tab().filter(|t| t.editable()).map(|t| t.id) else { return };
        let name = self.suggested_name(if self.tab().is_some_and(|t| t.path.is_some()) { tr(" (edited)") } else { "" });
        let title = tr("Save a copy").to_string();
        cx.after(move |w| {
            if let Some(p) = plume_ui::dialogs::save_as(w.hwnd, &title, &name, "pdf", &[("PDF", "*.pdf")]) {
                w.with(|h, cx| {
                    if let Some(app) = with_app(h) {
                        app.with_tab(id, cx, |app, cx| {
                            app.save_to(p, cx);
                        });
                    }
                });
            } else {
                w.with(|h, _| {
                    if let Some(app) = with_app(h) {
                        app.close_after = false;
                    }
                });
            }
        });
    }

    /// Ctrl+S: a file never saved goes through "Save a copy"; the original is replaced only after a yes.
    pub fn save(&mut self, cx: &mut Cx) {
        let Some(t) = self.tab() else { return };
        if !t.editable() {
            return;
        }
        if t.path.is_none() {
            self.ask_save_as(cx);
        } else if !t.dirty {
            self.say(tr("No changes to save."), cx);
        } else {
            self.modal = Some(Modal::ConfirmSave { changed: t.changed_outside(), signed: t.signed });
            cx.repaint();
        }
    }

    pub fn ask_open(&mut self, cx: &mut Cx) {
        let title = tr("Open PDF files").to_string();
        cx.after(move |w| {
            let files = plume_ui::dialogs::pick_files(w.hwnd, &title);
            if !files.is_empty() {
                w.with(|h, cx| {
                    if let Some(app) = with_app(h) {
                        app.open_paths(files, cx);
                    }
                });
            }
        });
    }

    pub fn ask_merge(&mut self, cx: &mut Cx) {
        let title = tr("PDF files to add").to_string();
        let tab = self.tab().map(|t| t.id);
        cx.after(move |w| {
            let files = plume_ui::dialogs::pick_files(w.hwnd, &title);
            if !files.is_empty() {
                w.with(|h, cx| {
                    if let Some(app) = with_app(h) {
                        match tab {
                            Some(id) => app.with_tab(id, cx, |app, cx| app.merge_paths(files, cx)),
                            None => app.merge_files(files, false, cx),
                        }
                    }
                });
            }
        });
    }

    /// Adds files at the end of the open document, or merges them into a new one.
    pub fn merge_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Cx) {
        self.merge_files(paths, self.tab().is_some_and(Tab::editable), cx);
    }

    /// `here`: at the end of the document in use.
    fn merge_files(&mut self, paths: Vec<PathBuf>, here: bool, cx: &mut Cx) {
        let mut docs = Vec::new();
        for p in &paths {
            let read = std::fs::read(p).map_err(|e| e.to_string()).and_then(|b| {
                edit::load(&b, None).map_err(|e| match e {
                    edit::LoadError::Password => tr("it is protected by a password").to_string(),
                    edit::LoadError::Other(e) => e,
                })
            });
            match read {
                Ok(d) => docs.push(d),
                Err(e) => {
                    self.say(fill(tr("Could not add “{name}”: {e}"), &[&file_name(p), &e]), cx);
                    return;
                }
            }
        }
        if docs.is_empty() {
            return;
        }
        let n = docs.len();
        if here {
            if self.change(
                move |d| {
                    for o in docs {
                        edit::append(d, o)?;
                    }
                    Ok(())
                },
                cx,
            ) {
                self.say(fill(tr("{n} files added at the end."), &[&n.to_string()]), cx);
            }
        } else {
            match edit::merge(docs) {
                Ok(d) => {
                    self.open_doc(tr("Merged.pdf").to_string(), d, cx);
                    self.say(fill(tr("{n} files merged. Save to keep the result."), &[&n.to_string()]), cx);
                }
                Err(e) => self.say(e, cx),
            }
        }
    }

    /// Writes the chosen pages to a new file.
    pub fn extract_to(&mut self, pages: &[usize], path: PathBuf, cx: &mut Cx) -> bool {
        self.extract_to_with(pages, path, false, cx)
    }

    pub fn extract_to_with(&mut self, pages: &[usize], path: PathBuf, plain: bool, cx: &mut Cx) -> bool {
        if let Ok(d) = self.finished_doc()
            && !self.protection_kept(&d, plain, Pending::Extract(pages.to_vec(), path.clone()), cx)
        {
            return false;
        }
        let r = self.finished_doc().and_then(|d| edit::extract(&d, pages)).and_then(|x| self.write_pdf(&x, &path, plain));
        match r {
            Ok(()) => {
                self.say(fill(tr("Saved “{name}”."), &[&file_name(&path)]), cx);
                true
            }
            Err(e) => {
                self.say(fill(tr("Could not save: {e}"), &[&e]), cx);
                false
            }
        }
    }

    pub fn ask_extract(&mut self, cx: &mut Cx) {
        let Some(id) = self.tab().filter(|t| t.editable()).map(|t| t.id) else { return };
        let pages = self.target_pages();
        let label = if pages.len() == 1 { format!("{}", pages[0] + 1) } else { format!("{}-{}", pages[0] + 1, pages[pages.len() - 1] + 1) };
        let name = self.suggested_name(&format!(" ({} {label})", tr("pages")));
        let title = tr("Save the pages as").to_string();
        cx.after(move |w| {
            if let Some(p) = plume_ui::dialogs::save_as(w.hwnd, &title, &name, "pdf", &[("PDF", "*.pdf")]) {
                w.with(|h, cx| {
                    if let Some(app) = with_app(h) {
                        app.with_tab(id, cx, |app, cx| {
                            app.extract_to(&pages, p, cx);
                        });
                    }
                });
            }
        });
    }

    /// Splits into files in `folder`, one per range ("1-3, 4-6").
    pub fn split_to(&mut self, ranges_text: &str, folder: &Path, cx: &mut Cx) -> usize {
        self.split_to_with(ranges_text, folder, false, cx)
    }

    pub fn split_to_with(&mut self, ranges_text: &str, folder: &Path, plain: bool, cx: &mut Cx) -> usize {
        if let Ok(d) = self.finished_doc()
            && !self.protection_kept(&d, plain, Pending::Split(ranges_text.to_string(), folder.to_path_buf()), cx)
        {
            return 0;
        }
        let n = self.tab().map(|t| t.pages()).unwrap_or(0);
        let ranges = match edit::parse_ranges(ranges_text, n) {
            Ok(r) => r,
            Err(e) => {
                self.say(fill(tr("Pages not understood: {part}"), &[&e]), cx);
                return 0;
            }
        };
        let base = self.suggested_name("").trim_end_matches(".pdf").to_string();
        let r = self.finished_doc().and_then(|d| edit::split(&d, &ranges)).and_then(|parts| {
            for (part, (a, b)) in parts.iter().zip(&ranges) {
                let label = if a == b { format!("{}", a + 1) } else { format!("{}-{}", a + 1, b + 1) };
                // a free name: an earlier split or the user's own file of that name stays as it is
                let path = edit::reserve_file(folder, &format!("{base} ({} {label})", tr("pages")))?;
                if let Err(err) = self.write_pdf(part, &path, plain) {
                    let _ = std::fs::remove_file(&path);
                    return Err(err);
                }
            }
            Ok(parts.len())
        });
        match r {
            Ok(k) => {
                self.say(fill(tr("{n} files written."), &[&k.to_string()]), cx);
                k
            }
            Err(e) => {
                self.say(fill(tr("Could not save: {e}"), &[&e]), cx);
                0
            }
        }
    }

    pub fn print(&mut self, cx: &mut Cx) {
        let Some(t) = self.tab() else { return };
        if t.status != Status::Ready {
            return;
        }
        // what is being made is printed too
        let bytes = if t.annots.is_empty() && t.values.is_empty() {
            t.bytes.clone()
        } else {
            // (in memory only, for Windows' engine)
            match self.finished_doc().and_then(|d| edit::to_bytes_unprotected(&d)) {
                Ok(b) => Arc::new(b),
                Err(_) => t.bytes.clone(),
            }
        };
        let pw = if Arc::ptr_eq(&bytes, &t.bytes) { t.render_pw.clone() } else { None };
        let (name, n) = (t.name.clone(), t.pages());
        let sender = self.win.sender();
        let turn = self.set.turn_pages;
        cx.after(move |w| {
            crate::print::run(w.hwnd, &name, bytes, pw, n, turn, move |r| {
                sender.send(move |h, cx| {
                    if let Some(app) = with_app(h) {
                        match r {
                            Ok(k) if k.missing.is_empty() => app.say(fill(tr("{n} pages sent to the printer."), &[&k.pages.to_string()]), cx),
                            Ok(k) => {
                                let words = tr("{n} pages sent to the printer. Not printed: {pages}.");
                                app.say(fill(words, &[&k.pages.to_string(), &crate::print::page_list(&k.missing)]), cx);
                            }
                            Err(e) => {
                                app.note(format!("print: {e}"));
                                app.say(fill(tr("Could not print: {e}"), &[&e]), cx);
                            }
                        }
                    }
                });
            });
        });
    }

    // ───────────────────────── annotations ─────────────────────────

    fn push_undo_annots(&mut self) {
        if let Some(t) = self.tab_mut() {
            let snap = Undo::Annots(t.annots.clone());
            t.step(snap);
        }
    }

    /// The same, before a drag that may move nothing (see `redo_aside`).
    fn push_undo_drag(&mut self) {
        self.redo_aside = self.tab_mut().map(|t| std::mem::take(&mut t.redo)).unwrap_or_default();
        self.push_undo_annots();
    }

    pub fn add_annot(&mut self, a: Annot, cx: &mut Cx) -> usize {
        self.push_undo_annots();
        let Some(t) = self.tab_mut() else { return 0 };
        t.annots.push(a);
        t.dirty = true;
        let i = t.annots.len() - 1;
        self.sync_dirty();
        cx.repaint();
        i
    }

    pub fn remove_annot(&mut self, i: usize, cx: &mut Cx) {
        self.push_undo_annots();
        if let Some(t) = self.tab_mut()
            && i < t.annots.len()
        {
            t.annots.remove(i);
        }
        self.selected = None;
        cx.repaint();
    }

    // ───────────────────────── annotations of the document ─────────────────────────

    pub fn delete_old(&mut self, i: usize, cx: &mut Cx) {
        let Some((page, at, ok)) = self.tab().and_then(|t| t.old.get(i)).map(|o| (o.page, o.at, o.can_delete)) else { return };
        if !ok {
            self.say(tr("This annotation can't be changed."), cx);
        } else if self.change(|d| annots::delete(d, page, at), cx) {
            self.note(format!("annotation {at} of page {page} deleted"));
        }
    }

    pub fn edit_old(&mut self, i: usize, cx: &mut Cx) {
        let Some(o) = self.tab().and_then(|t| t.old.get(i)) else { return };
        if !o.can_edit {
            self.say(tr("This annotation can't be changed."), cx);
            return;
        }
        self.modal_text = o.text.clone();
        self.modal = Some(Modal::OldText { i });
        self.edit_for = Some(EditFor::Modal);
        self.edit_shown = None;
        cx.repaint();
    }

    /// How far annotation `i` may go for a move of `by` view points: it stays on its page.
    fn old_shift(&self, i: usize, by: (f32, f32)) -> (f32, f32) {
        let Some((o, t)) = self.tab().and_then(|t| Some((t.old.get(i)?, t))) else { return (0.0, 0.0) };
        let (w, h) = t.geom(o.page).size();
        let hold = |at: f32, len: f32, room: f32, d: f32| if len >= room { d } else { (at + d).clamp(at.min(0.0), (room - len).max(at)) - at };
        (hold(o.rect[0], o.rect[2], w, by.0), hold(o.rect[1], o.rect[3], h, by.1))
    }

    // ───────────────────────── password ─────────────────────────

    fn set_protect(&mut self, p: Protect, cx: &mut Cx) {
        let Some(t) = self.tab_mut() else { return };
        let was = t.protect.clone();
        t.step(Undo::Protect(was));
        t.protect = p;
        t.dirty = true;
        self.sync_dirty();
        cx.repaint();
    }

    /// The document has a protection to remove (its own, or one asked for since).
    pub fn has_protection(&self) -> bool {
        self.tab().is_some_and(|t| match &t.protect {
            Protect::Keep => t.password.is_some() || t.doc.as_ref().is_some_and(|d| d.encryption_state.is_some()),
            Protect::Remove => false,
            Protect::New(_) => true,
        })
    }

    pub fn open_protect(&mut self, cx: &mut Cx) {
        let Some(t) = self.tab().filter(|t| t.editable()) else { return };
        let free = t.doc.as_ref().is_none_or(|d| edit::may_unprotect(d, t.password.as_deref()));
        self.protect_step(if free { Step::New } else { Step::Owner }, false, String::new(), cx);
    }

    fn protect_step(&mut self, step: Step, wrong: bool, first: String, cx: &mut Cx) {
        self.modal = Some(Modal::Protect { step, wrong, first });
        self.modal_text.clear();
        self.edit_for = Some(EditFor::Modal);
        self.edit_shown = None;
        cx.repaint();
    }

    fn protect_next(&mut self, step: Step, first: String, cx: &mut Cx) {
        let typed = self.modal_text.clone();
        if typed.is_empty() {
            return;
        }
        match step {
            Step::Owner => {
                let right = self.tab().and_then(|t| t.doc.as_ref()).is_some_and(|d| edit::may_unprotect(d, Some(&typed)));
                self.protect_step(if right { Step::New } else { Step::Owner }, !right, String::new(), cx);
            }
            Step::New => {
                // a password this protection cannot hold is said now, not when saving
                if let Err(e) = edit::to_bytes(&Document::with_version("1.7"), Some(&typed)) {
                    self.note(format!("password refused: {e}"));
                    self.say(tr("This password can't be used. Try letters, digits and signs of your keyboard."), cx);
                    return;
                }
                self.protect_step(Step::Again, false, typed, cx);
            }
            Step::Again if typed != first => self.protect_step(Step::New, true, String::new(), cx),
            Step::Again => {
                self.set_protect(Protect::New(typed), cx);
                self.close_modal(cx);
                self.say(tr("The password will be set when you save."), cx);
            }
        }
    }

    pub fn undo(&mut self, cx: &mut Cx) {
        self.take_back(false, cx);
    }

    pub fn redo(&mut self, cx: &mut Cx) {
        self.take_back(true, cx);
    }

    fn take_back(&mut self, again: bool, cx: &mut Cx) {
        let Some(drawn) = self.tab_mut().and_then(|t| t.take_back(again)) else { return };
        self.selected = None;
        if self.edit_for.is_some_and(|e| matches!(e, EditFor::Field(_))) {
            self.edit_for = None;
        }
        if drawn {
            self.reload_tab(cx);
        }
        self.sync_dirty();
        cx.repaint();
    }

    // ───────────────────────── text selected ─────────────────────────

    /// Where the view point `at` of `page` falls in its text.
    fn caret(&self, page: usize, at: (f32, f32)) -> Option<usize> {
        let t = self.tab()?;
        let g = t.geom(page);
        text::caret(t.texts.get(page)?.boxes.iter().map(|b| if b[2] > b[0] { g.view_rect(*b) } else { [0.0; 4] }), at)
    }

    /// The boxes of the text selected on page `i`, in view points.
    pub fn sel_boxes(&self, i: usize) -> Vec<[f32; 4]> {
        let (Some(sel), Some(t)) = (self.text_sel.filter(|s| s.page == i), self.tab()) else { return Vec::new() };
        let g = t.geom(i);
        let (start, len) = sel.range();
        t.texts.get(i).map(|x| text::line_boxes(x, start, len).into_iter().map(|b| g.view_rect(b)).collect()).unwrap_or_default()
    }

    pub fn selected_text(&self) -> String {
        let (Some(sel), Some(t)) = (self.text_sel, self.tab()) else { return String::new() };
        let (start, len) = sel.range();
        t.texts.get(sel.page).map(|x| x.chars.iter().skip(start).take(len).collect()).unwrap_or_default()
    }

    pub fn copy_selected(&mut self, cx: &mut Cx) {
        let words = self.selected_text();
        if !words.trim().is_empty() && self.win.copy_text(&words.replace('\n', "\r\n")) {
            self.say(tr("Text copied"), cx);
        }
    }

    /// Ctrl+A: all the text of the page being read.
    fn select_page(&mut self, cx: &mut Cx) {
        let page = self.current_page();
        let n = self.tab().and_then(|t| t.texts.get(page)).map_or(0, |x| x.chars.len());
        if n == 0 {
            self.say(tr("No text"), cx);
            return;
        }
        self.tool = Tool::Select;
        self.text_sel = Some(TextSel { page, a: 0, b: n });
        cx.repaint();
    }

    /// The document as the person takes a tool up: the signature is asked for if there is none.
    pub fn take_tool(&mut self, t: Tool, cx: &mut Cx) {
        if t.edits() && !self.tab().is_some_and(Tab::editable) {
            return;
        }
        self.tool = t;
        self.selected = None;
        self.selected_old = None;
        if t != Tool::Select {
            self.text_sel = None;
        }
        if t == Tool::Sign && self.sig.is_none() {
            self.open_signature_pad(cx);
        }
        cx.repaint();
    }

    /// The kind and the colour of the marker (lines are drawn in the pen's colours, which show on white).
    pub fn marker(&self) -> (Kind, [f32; 3]) {
        let kind = Kind::MARKS[self.set.mark.min(2)];
        (kind, if kind == Kind::Highlight { HL_COLORS[self.set.hl_color] } else { INK_COLORS[self.set.ink_color] })
    }

    /// A highlight (or a line) over the text under the dragged area (or the area itself where there is no text).
    pub fn make_highlight(&mut self, page: usize, a: (f32, f32), b: (f32, f32), cx: &mut Cx) -> bool {
        let area = [a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs()];
        if area[2] < 3.0 && area[3] < 3.0 {
            return false;
        }
        let Some(t) = self.tab() else { return false };
        let g = t.geom(page);
        let mut boxes = Vec::new();
        let mut words = String::new();
        if let Some(pt_) = t.texts.get(page)
            && let Some((s, n)) = text::chars_in(pt_, g.pdf_rect(area))
        {
            words = pt_.chars[s..s + n].iter().collect::<String>().replace('\n', " ");
            boxes = text::line_boxes(pt_, s, n).into_iter().map(|b| g.view_rect(b)).collect();
        }
        if boxes.is_empty() {
            boxes.push(area);
        }
        let x0 = boxes.iter().map(|b| b[0]).fold(f32::MAX, f32::min);
        let y0 = boxes.iter().map(|b| b[1]).fold(f32::MAX, f32::min);
        let x1 = boxes.iter().map(|b| b[0] + b[2]).fold(f32::MIN, f32::max);
        let y1 = boxes.iter().map(|b| b[1] + b[3]).fold(f32::MIN, f32::max);
        let (kind, color) = self.marker();
        let a = Annot { kind, page, rect: [x0, y0, x1 - x0, y1 - y0], boxes, strokes: vec![], text: words, color, width: 1.0 };
        self.add_annot(a, cx);
        true
    }

    pub fn make_ink(&mut self, page: usize, pts: &[(f32, f32)], cx: &mut Cx) -> bool {
        if pts.len() < 2 {
            return false;
        }
        let w = self.set.ink_width;
        let (x0, x1) = pts.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.0), b.max(p.0)));
        let (y0, y1) = pts.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
        let (bw, bh) = ((x1 - x0).max(0.5), (y1 - y0).max(0.5));
        let stroke = pts.iter().map(|p| [(p.0 - x0) / bw, (p.1 - y0) / bh]).collect();
        let a = Annot {
            kind: Kind::Ink,
            page,
            rect: [x0, y0, bw, bh],
            boxes: vec![],
            strokes: vec![stroke],
            text: String::new(),
            color: INK_COLORS[self.set.ink_color],
            width: w,
        };
        self.add_annot(a, cx);
        true
    }

    pub fn place_note(&mut self, page: usize, at: (f32, f32), cx: &mut Cx) {
        let a = Annot {
            kind: Kind::Note,
            page,
            rect: [at.0 - 11.0, at.1 - 10.0, 22.0, 20.0],
            boxes: vec![],
            strokes: vec![],
            text: String::new(),
            color: NOTE_COLOR,
            width: 1.0,
        };
        let i = self.add_annot(a, cx);
        self.selected = Some(i);
        self.open_text_modal(Modal::NoteText { i, new: true }, cx);
    }

    pub fn place_text(&mut self, page: usize, a: (f32, f32), b: (f32, f32), cx: &mut Cx) {
        let mut r = [a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs()];
        if r[2] < 24.0 || r[3] < 12.0 {
            r = [a.0, a.1, 180.0f32.max(self.set.text_size * 14.0), 40.0];
        }
        let an = Annot {
            kind: Kind::Text,
            page,
            rect: r,
            boxes: vec![],
            strokes: vec![],
            text: String::new(),
            color: INK_COLORS[self.set.ink_color],
            width: self.set.text_size,
        };
        let i = self.add_annot(an, cx);
        self.selected = Some(i);
        self.open_text_modal(Modal::TextBox { i, new: true }, cx);
    }

    pub fn place_signature(&mut self, page: usize, at: (f32, f32), cx: &mut Cx) -> bool {
        let Some(sig) = self.sig.clone() else {
            self.open_signature_pad(cx);
            return false;
        };
        let w = 150.0f32;
        let h = (w / sig.aspect.max(0.2)).clamp(20.0, 150.0);
        let a = Annot {
            kind: Kind::Signature,
            page,
            rect: [at.0 - w / 2.0, at.1 - h / 2.0, w, h],
            boxes: vec![],
            strokes: sig.strokes.clone(),
            text: String::new(),
            color: [0.06, 0.12, 0.42],
            width: 1.6,
        };
        let i = self.add_annot(a, cx);
        self.selected = Some(i);
        self.tool = Tool::Hand;
        true
    }

    pub fn open_signature_pad(&mut self, cx: &mut Cx) {
        self.modal = Some(Modal::Signature { strokes: Vec::new(), pad: Rect::default() });
        cx.repaint();
    }

    fn open_text_modal(&mut self, m: Modal, cx: &mut Cx) {
        let i = match m {
            Modal::NoteText { i, .. } | Modal::TextBox { i, .. } => i,
            _ => return,
        };
        self.modal_text = self.tab().and_then(|t| t.annots.get(i)).map(|a| a.text.clone()).unwrap_or_default();
        self.modal = Some(m);
        self.edit_for = Some(EditFor::Modal);
        self.edit_shown = None;
        cx.repaint();
    }

    pub fn close_modal(&mut self, cx: &mut Cx) {
        // a new note or text box left empty is dropped
        if let Some(Modal::NoteText { i, new: true } | Modal::TextBox { i, new: true }) = self.modal
            && self.tab().and_then(|t| t.annots.get(i)).is_some_and(|a| a.text.trim().is_empty())
        {
            if let Some(t) = self.tab_mut() {
                t.annots.remove(i);
                t.undo.pop();
            }
            self.selected = None;
        }
        self.modal = None;
        self.close_after = false;
        if self.edit_for == Some(EditFor::Modal) {
            self.edit_for = None;
        }
        cx.repaint();
    }

    /// The window is asked to close with changes not saved. Words being typed in a dialog are kept first: the person may
    /// answer no.
    fn ask_quit(&mut self, cx: &mut Cx) {
        if matches!(self.modal, Some(Modal::NoteText { .. } | Modal::TextBox { .. } | Modal::OldText { .. })) {
            self.modal_ok(cx);
        }
        // (a menu under the question would take its keys)
        self.menu = None;
        self.modal = Some(Modal::ConfirmQuit);
        // (a window closed from the taskbar may be minimized: the question must be seen)
        if std::env::var_os("PLUME_PDF_NOACTIVATE").is_none() {
            self.win.bring_to_front();
        }
        cx.repaint();
    }

    pub fn modal_ok(&mut self, cx: &mut Cx) {
        let Some(m) = self.modal.clone() else { return };
        match m {
            Modal::Password { .. } => {
                let pw = self.modal_text.clone();
                if !pw.is_empty() {
                    self.give_password(pw, cx);
                }
            }
            // changed by another program while the question was open: asked again, saying so
            Modal::ConfirmSave { changed: false, signed } if self.tab().is_some_and(Tab::changed_outside) => {
                self.modal = Some(Modal::ConfirmSave { changed: true, signed });
            }
            Modal::ConfirmSave { .. } => {
                self.modal = None;
                if let Some(p) = self.tab().and_then(|t| t.path.clone()) {
                    self.save_to(p, cx);
                }
            }
            Modal::ConfirmClose(i) => {
                self.modal = None;
                self.close_tab(i, true, cx);
            }
            Modal::ConfirmQuit => {
                self.modal = None;
                self.force_close.set(true);
                self.win.close();
            }
            Modal::Split => {
                let ranges = self.modal_text.clone();
                let n = self.tab().map(|t| t.pages()).unwrap_or(0);
                if let Err(e) = edit::parse_ranges(&ranges, n) {
                    self.say(fill(tr("Pages not understood: {part}"), &[&e]), cx);
                    return;
                }
                self.close_modal(cx);
                let Some(id) = self.tab().map(|t| t.id) else { return };
                let title = tr("Folder for the new files").to_string();
                cx.after(move |w| {
                    if let Some(folder) = plume_ui::dialogs::pick_folder(w.hwnd, &title) {
                        w.with(|h, cx| {
                            if let Some(app) = with_app(h) {
                                app.with_tab(id, cx, |app, cx| {
                                    app.split_to(&ranges, &folder, cx);
                                });
                            }
                        });
                    }
                });
            }
            Modal::NoteText { i, .. } | Modal::TextBox { i, .. } => {
                let text = self.modal_text.trim_end().to_string();
                if let Some(t) = self.tab_mut()
                    && let Some(a) = t.annots.get_mut(i)
                {
                    a.text = text;
                    annots::grow(a);
                    t.dirty = true;
                }
                self.close_modal(cx);
            }
            Modal::OldText { i } => {
                let text = self.modal_text.trim_end().to_string();
                self.close_modal(cx);
                if let Some((page, at, kind, was)) = self.tab().and_then(|t| t.old.get(i)).map(|o| (o.page, o.at, o.kind.clone(), o.text.clone()))
                    && was.trim_end() != text
                {
                    // (a text box without words is nothing)
                    let empty = kind == "FreeText" && text.trim().is_empty();
                    self.change(move |d| if empty { annots::delete(d, page, at) } else { annots::set_text(d, page, at, &text) }, cx);
                }
            }
            Modal::Protect { step, first, .. } => self.protect_next(step, first, cx),
            Modal::Unprotected { then, .. } => {
                self.modal = None;
                match then {
                    Pending::Save(p) => {
                        self.save_to_with(p, true, cx);
                    }
                    Pending::Extract(pages, p) => {
                        self.extract_to_with(&pages, p, true, cx);
                    }
                    Pending::Split(ranges, folder) => {
                        self.split_to_with(&ranges, &folder, true, cx);
                    }
                }
            }
            Modal::Signature { strokes, pad } => {
                let pts: Vec<Vec<(f32, f32)>> = strokes.iter().map(|s| s.iter().map(|p| (p.0 - pad.x, p.1 - pad.y)).collect()).collect();
                match Signature::from_pad(&pts) {
                    Some(s) => {
                        s.save();
                        self.sig = Some(s);
                        self.tool = Tool::Sign;
                        self.modal = None;
                        self.say(tr("Signature saved. Click where it goes."), cx);
                    }
                    None => self.say(tr("Draw your signature in the box first."), cx),
                }
            }
        }
        cx.repaint();
    }

    pub fn modal_alt(&mut self, cx: &mut Cx) {
        match self.modal.clone() {
            Some(Modal::ConfirmSave { .. }) => {
                self.modal = None;
                self.ask_save_as(cx);
            }
            // closing: saved in its file (the question named it), or in a new one when it has none
            Some(Modal::ConfirmClose(i)) => {
                self.modal = None;
                if i != self.cur {
                    self.switch_to(i, cx);
                }
                self.close_after = true;
                let (changed, signed) = self.tab().map(|t| (t.changed_outside(), t.signed)).unwrap_or_default();
                match self.tab().and_then(|t| t.path.clone()) {
                    // (that question did not say what is lost)
                    Some(_) if changed || signed => self.modal = Some(Modal::ConfirmSave { changed, signed }),
                    Some(p) => {
                        self.save_to(p, cx);
                    }
                    None => self.ask_save_as(cx),
                }
            }
            Some(Modal::Protect { .. }) => {
                self.set_protect(Protect::Remove, cx);
                self.close_modal(cx);
                self.say(tr("The password will be removed when you save."), cx);
            }
            Some(Modal::Signature { pad, .. }) => self.modal = Some(Modal::Signature { strokes: Vec::new(), pad }),
            _ => {}
        }
        cx.repaint();
    }

    pub fn set_field(&mut self, i: usize, v: FieldValue, cx: &mut Cx) {
        let Some(t) = self.tabs.get_mut(self.cur) else { return };
        // a read-only field keeps the value its author gave it
        let Some(f) = t.fields.get(i).filter(|f| !f.locked()) else { return };
        let id = f.id;
        let snap = Undo::Fields(t.values.clone());
        t.step(snap);
        t.values.insert(id, v);
        t.dirty = true;
        self.sync_dirty();
        cx.repaint();
    }

    pub fn field_value(&self, i: usize) -> Option<FieldValue> {
        let t = self.tab()?;
        let f = t.fields.get(i)?;
        t.values.get(&f.id).cloned().or_else(|| edit::current(&t.fields, i))
    }

    /// A click on form field `i`: a checkbox turns, a radio button is chosen, a text field opens for typing, a
    /// drop-down list or a list box shows its options.
    pub fn click_field(&mut self, i: usize, cx: &mut Cx) {
        let Some(f) = self.tab().and_then(|t| t.fields.get(i)).filter(|f| !f.locked()).cloned() else { return };
        let Some(cur) = self.field_value(i) else { return };
        match (f.kind, cur) {
            (FieldKind::Check | FieldKind::Radio, cur) => {
                if let Some(v) = edit::click_box(&f, &cur) {
                    self.set_field(i, v, cx);
                }
            }
            (FieldKind::Combo | FieldKind::List, _) => self.open_choice_menu(i, cx),
            _ => self.open_field(i, cx),
        }
    }

    /// Opens text field `i` for typing, brought into view when it is not.
    fn open_field(&mut self, i: usize, cx: &mut Cx) {
        let Some((page, r)) = self.tab().and_then(|t| t.fields.get(i).map(|f| (f.page, t.geom(f.page).view_rect(f.rect)))) else { return };
        let s = self.view_rect_screen(page, r);
        let (top, bottom) = (self.view.y + 24.0, self.view.bottom() - 80.0);
        if s.y < top || s.bottom() > bottom {
            self.scroll_by(0.0, s.y - self.view.y - self.view.h * 0.35, cx);
        }
        self.type_in(i);
        cx.repaint();
    }

    /// The window's text field goes in form field `i`; what is typed there is a step back of its own.
    fn type_in(&mut self, i: usize) {
        self.edit_for = Some(EditFor::Field(i));
        self.edit_shown = None;
        if let Some(t) = self.tab_mut() {
            t.typing = None;
        }
    }

    /// The options of a drop-down list or a list box, under it.
    fn open_choice_menu(&mut self, i: usize, cx: &mut Cx) {
        let Some(f) = self.tab().and_then(|t| t.fields.get(i)).cloned() else { return };
        let r = self.view_rect_screen(f.page, self.tab().map(|t| t.geom(f.page)).unwrap_or_default().view_rect(f.rect));
        let mut items: Vec<(String, &'static str)> = f.options.iter().map(|o| (if o.1.is_empty() { o.0.clone() } else { o.1.clone() }, "")).collect();
        if f.typed() {
            items.push((tr("Other value…").to_string(), ""));
        }
        if items.is_empty() {
            return;
        }
        // the first option chosen is in view
        let top = match self.field_value(i) {
            Some(FieldValue::Choice(v)) => v.first().copied().unwrap_or(0),
            _ => 0,
        };
        self.menu = Some(Menu { field: Some(i), top, ..Menu::new(r.x, r.bottom() + 2.0, items) });
        cx.repaint();
    }

    /// Item `k` of the options shown for field `i`.
    fn pick_choice(&mut self, i: usize, k: usize, menu: Menu, cx: &mut Cx) {
        let Some(f) = self.tab().and_then(|t| t.fields.get(i)).cloned() else { return };
        if k >= f.options.len() {
            // "Other value…": typed in the field itself
            if f.typed() {
                self.type_in(i);
            }
            return;
        }
        let cur = self.field_value(i).unwrap_or(FieldValue::Choice(Vec::new()));
        let v = edit::choice_pick(&f, &cur, k);
        if v != cur {
            self.set_field(i, v, cx);
        }
        // several may be chosen: the list stays open for the next one
        if f.multi() {
            self.menu = Some(menu);
        }
    }

    // ───────────────────────── search ─────────────────────────

    pub fn open_search(&mut self, cx: &mut Cx) {
        self.search_open = true;
        self.edit_for = Some(EditFor::Search);
        self.edit_shown = None;
        cx.repaint();
    }

    pub fn run_search(&mut self, jump: bool, cx: &mut Cx) {
        let q = self.query.clone();
        let page = self.current_page();
        let Some(t) = self.tab_mut() else { return };
        t.found = text::find(&t.texts, &q);
        t.found_i = t.found.iter().position(|f| f.page >= page).unwrap_or(0);
        if jump && !t.found.is_empty() {
            self.show_found(cx);
        }
        cx.repaint();
    }

    pub fn next_found(&mut self, back: bool, cx: &mut Cx) {
        let Some(t) = self.tab_mut() else { return };
        let n = t.found.len();
        if n == 0 {
            return;
        }
        t.found_i = if back { (t.found_i + n - 1) % n } else { (t.found_i + 1) % n };
        self.show_found(cx);
    }

    /// Scrolls the current match into view.
    pub fn show_found(&mut self, cx: &mut Cx) {
        self.relayout();
        let view = self.view;
        let Some(t) = self.tab_mut() else { return };
        let Some(f) = t.found.get(t.found_i).copied() else { return };
        let Some(pt_) = t.texts.get(f.page) else { return };
        let g = t.geom(f.page);
        let Some(b) = text::line_boxes(pt_, f.start, f.len).first().map(|b| g.view_rect(*b)) else { return };
        let Some(r) = t.rects.get(f.page).copied() else { return };
        let k = t.k();
        let (y, x) = (r.y + b[1] * k, r.x + b[0] * k);
        if y < t.sy + 40.0 || y > t.sy + view.h - 80.0 {
            t.sy = y - view.h * 0.35;
        }
        if x < t.sx || x > t.sx + view.w - 40.0 {
            t.sx = x - view.w * 0.3;
        }
        clamp_scroll(t, view.w, view.h);
        cx.repaint();
    }

    // ───────────────────────── events ─────────────────────────

    fn act(&mut self, h: Hit, p: Pt, cx: &mut Cx) {
        match h {
            Hit::Min => self.win.minimize(),
            Hit::Max => self.win.toggle_maximize(),
            Hit::Close => {
                if self.tabs.iter().any(|t| t.dirty) {
                    self.modal = Some(Modal::ConfirmQuit);
                } else {
                    self.win.close();
                }
            }
            Hit::Tab(i) => {
                self.settings_open = false;
                self.switch_to(i, cx);
            }
            Hit::TabClose(i) => self.close_tab(i, false, cx),
            Hit::NewTab => self.ask_open(cx),
            Hit::Tool(t) => self.take_tool(if self.tool == t { Tool::Hand } else { t }, cx),
            Hit::Swatch(i) => {
                match self.tool {
                    Tool::Highlight if self.set.mark == 0 => self.set.hl_color = i.min(3),
                    _ => self.set.ink_color = i.min(3),
                }
                self.set.save();
            }
            Hit::Mark(i) => {
                self.set.mark = i.min(2);
                self.set.save();
            }
            Hit::Width(i) => {
                self.set.ink_width = INK_WIDTHS[i.min(INK_WIDTHS.len() - 1)];
                self.set.save();
            }
            Hit::TextSize(i) => {
                self.set.text_size = TEXT_SIZES[i.min(TEXT_SIZES.len() - 1)];
                self.set.save();
            }
            Hit::Btn(b) => self.button(b, p, cx),
            Hit::PageBox => {
                self.page_box_text = (self.current_page() + 1).to_string();
                self.edit_for = Some(EditFor::PageBox);
                self.edit_shown = None;
            }
            Hit::SideTab(i) => {
                self.side_tab = i;
                self.side_scroll = 0.0;
                self.side_page = usize::MAX;
            }
            Hit::Outline(i) => {
                if let Some(page) = self.tab().and_then(|t| t.outline.get(i)).map(|o| o.page) {
                    self.go_page(page, cx);
                }
            }
            Hit::SearchBox => {
                self.edit_for = Some(EditFor::Search);
                self.edit_shown = None;
            }
            Hit::Field(i) => self.click_field(i, cx),
            Hit::Menu(i) => {
                if let Some(m) = self.menu.take()
                    && let Some(&(_, id)) = m.items.get(i)
                {
                    if let Some(field) = m.field {
                        self.pick_choice(field, i, m, cx);
                    } else if m.langs {
                        self.set.lang = id.into();
                        self.settings_changed(cx);
                    } else {
                        self.menu_page = m.page;
                        self.button(id, p, cx);
                        self.menu_page = None;
                    }
                }
            }
            Hit::ModalOk => self.modal_ok(cx),
            Hit::ModalAlt => self.modal_alt(cx),
            Hit::ModalCancel => self.close_modal(cx),
            Hit::ModalField => {
                self.edit_for = Some(EditFor::Modal);
            }
            Hit::Recent(i) => {
                if let Some(p) = self.mem.recent.get(i).cloned() {
                    self.open_path(p, cx);
                }
            }
            Hit::RecentForget(i) => {
                if i < self.mem.recent.len() {
                    self.mem.recent.remove(i);
                    self.mem.save();
                }
            }
            Hit::Choice(name, i) => {
                match name {
                    "theme" => self.set.theme = ["system", "dark", "light"][i.min(2)].into(),
                    "zoom" => self.set.zoom = ["width", "page", "100"][i.min(2)].into(),
                    _ => {}
                }
                self.settings_changed(cx);
            }
            Hit::Toggle(name) => {
                match name {
                    "dark_pages" => self.set.dark_pages = !self.set.dark_pages,
                    "turn_pages" => self.set.turn_pages = !self.set.turn_pages,
                    "remember_page" => self.set.remember_page = !self.set.remember_page,
                    _ => {}
                }
                self.settings_changed(cx);
            }
            _ => {}
        }
        cx.repaint();
    }

    pub fn button(&mut self, b: &str, p: Pt, cx: &mut Cx) {
        match b {
            "lang_menu" => self.open_lang_menu(),
            "open" => self.ask_open(cx),
            "save" => self.save(cx),
            "save_as" => self.ask_save_as(cx),
            "print" => self.print(cx),
            "undo" => self.undo(cx),
            "redo" => self.redo(cx),
            "copy_text" => self.copy_selected(cx),
            "sidebar" => {
                self.set.sidebar = !self.set.sidebar;
                self.set.save();
            }
            "search" => {
                if self.search_open {
                    self.search_open = false;
                    if self.edit_for == Some(EditFor::Search) {
                        self.edit_for = None;
                    }
                } else {
                    self.open_search(cx);
                }
            }
            "search_next" => self.next_found(false, cx),
            "search_prev" => self.next_found(true, cx),
            "search_close" => {
                self.search_open = false;
                self.edit_for = None;
            }
            "zoom_in" => self.zoom_step(true, None, cx),
            "zoom_out" => self.zoom_step(false, None, cx),
            "fit_width" => self.set_fit(Fit::Width, cx),
            "fit_page" => self.set_fit(Fit::Page, cx),
            "zoom_100" => self.zoom_to(1.0, None, cx),
            "prev_page" => {
                let c = self.current_page();
                self.go_page(c.saturating_sub(1), cx);
            }
            "next_page" => {
                let c = self.current_page();
                self.go_page(c + 1, cx);
            }
            "dark_pages" => {
                self.set.dark_pages = !self.set.dark_pages;
                self.set.save();
            }
            "settings" => {
                self.settings_open = !self.settings_open;
                self.settings_scroll = 0.0;
                self.menu = None;
            }
            "more" => {
                let line = || (String::new(), "");
                let mut items: Vec<(String, &'static str)> = vec![
                    (tr("Merge PDFs…").into(), "merge"),
                    (tr("Split into files…").into(), "split"),
                    (tr("Save pages as a new file…").into(), "extract"),
                    line(),
                    (tr("Rotate left").into(), "rotate_l"),
                    (tr("Rotate right").into(), "rotate_r"),
                    (tr("Delete pages").into(), "delete_pages"),
                    line(),
                    (tr("Save a copy…").into(), "save_as"),
                    (tr("Print…").into(), "print"),
                    (tr("Password…").into(), "protect"),
                    line(),
                    (tr("New signature…").into(), "new_signature"),
                ];
                if self.tab().is_none() {
                    items = vec![(tr("Merge PDFs…").into(), "merge"), (tr("New signature…").into(), "new_signature")];
                }
                let r = self.hits.rect_of(|h| *h == Hit::Btn("more")).unwrap_or(rect(p.x, p.y, 0.0, 0.0));
                self.menu = Some(Menu { more: true, ..Menu::new(r.x, r.bottom() + 6.0, items) });
            }
            "merge" => self.ask_merge(cx),
            "split" => {
                if self.tab().is_some_and(Tab::editable) {
                    let n = self.tab().map(|t| t.pages()).unwrap_or(1);
                    self.modal_text = if n > 1 { format!("1-{}, {}-{n}", n / 2, n / 2 + 1) } else { "1".into() };
                    self.modal = Some(Modal::Split);
                    self.edit_for = Some(EditFor::Modal);
                    self.edit_shown = None;
                }
            }
            "protect" => self.open_protect(cx),
            "extract" => self.ask_extract(cx),
            "rotate_l" => self.rotate(-90, cx),
            "rotate_r" => self.rotate(90, cx),
            "delete_pages" => self.delete_pages(cx),
            "new_signature" => self.open_signature_pad(cx),
            "forget_signature" => {
                Signature::forget();
                self.sig = None;
            }
            "default_app" => {
                self.win.open("ms-settings:defaultapps");
            }
            "close_settings" => self.settings_open = false,
            "delete_annot" => {
                if let Some(i) = self.selected {
                    self.remove_annot(i, cx);
                } else if let Some(i) = self.selected_old {
                    self.delete_old(i, cx);
                }
            }
            "edit_annot" => {
                if let Some(i) = self.selected_old {
                    self.edit_old(i, cx);
                } else if let Some(i) = self.selected {
                    match self.tab().and_then(|t| t.annots.get(i)).map(|a| a.kind) {
                        Some(Kind::Note) => self.open_text_modal(Modal::NoteText { i, new: false }, cx),
                        Some(Kind::Text) => self.open_text_modal(Modal::TextBox { i, new: false }, cx),
                        _ => {}
                    }
                }
            }
            "close_tab" => self.close_tab(self.cur, false, cx),
            "password" => self.ask_password(false, cx),
            _ => {}
        }
        cx.repaint();
    }

    fn mouse_down(&mut self, p: Pt, clicks: u8, cx: &mut Cx) {
        let h = self.hits.at(p).cloned();
        if self.menu.is_some() && !matches!(h, Some(Hit::Menu(_))) {
            self.menu = None;
            cx.repaint();
            return;
        }
        // a field being typed in closes on a click elsewhere
        if matches!(self.edit_for, Some(EditFor::Field(_)) | Some(EditFor::PageBox)) && !matches!(h, Some(Hit::Field(_)) | Some(Hit::PageBox)) {
            self.edit_for = None;
        }
        self.pressed = h.clone();
        cx.capture(true);
        if self.modal.is_some() {
            if let (Some(Hit::Pad), Some(Modal::Signature { strokes, .. })) = (&h, self.modal.as_mut()) {
                strokes.push(vec![(p.x, p.y)]);
                self.drag = Some(Drag::Pad);
            }
            cx.repaint();
            return;
        }
        match h {
            Some(Hit::VScroll) => {
                let sy = self.tab().map(|t| t.sy).unwrap_or(0.0);
                self.drag = Some(Drag::VScroll { start: p.y, sy });
            }
            Some(Hit::SideScroll) => self.drag = Some(Drag::SideScroll { start: p.y, from: self.side_scroll }),
            Some(Hit::Thumb(i)) => self.drag = Some(Drag::Thumb { from: i, start: p, active: false, to: i }),
            Some(Hit::Handle(i)) => {
                if let Some(orig) = self.tab().and_then(|t| t.annots.get(i)).map(|a| a.rect) {
                    self.push_undo_drag();
                    self.drag = Some(Drag::Resize { i, start: p, orig });
                }
            }
            Some(Hit::Old(i)) if self.tool == Tool::Hand => {
                self.selected = None;
                if clicks == 2 {
                    self.selected_old = Some(i);
                    self.edit_old(i, cx);
                    self.pressed = None;
                } else if self.selected_old == Some(i) && self.tab().and_then(|t| t.old.get(i)).is_some_and(|o| o.can_move) {
                    self.drag = Some(Drag::MoveOld { i, start: p, by: (0.0, 0.0) });
                } else {
                    let (sx, sy) = self.tab().map(|t| (t.sx, t.sy)).unwrap_or_default();
                    self.drag = Some(Drag::Pan { start: p, sx, sy, on: Some(i) });
                }
            }
            Some(Hit::Annot(i)) if matches!(self.tool, Tool::Hand | Tool::Select | Tool::Sign) => {
                self.selected_old = None;
                self.selected = Some(i);
                if clicks == 2 {
                    self.button("edit_annot", p, cx);
                    self.pressed = None;
                } else if let Some(r) = self.tab().and_then(|t| t.annots.get(i)).map(|a| a.rect) {
                    self.push_undo_drag();
                    self.drag = Some(Drag::Move { i, start: p, orig: r });
                }
            }
            Some(Hit::Page(_) | Hit::Annot(_) | Hit::Old(_) | Hit::Field(_)) | None if self.view.contains(p) && self.tab().is_some() => {
                if matches!(h, Some(Hit::Field(_))) && !self.tool.edits() {
                    cx.repaint();
                    return;
                }
                self.selected = None;
                self.selected_old = None;
                let on = self.page_at(p);
                let editable = self.tab().is_some_and(Tab::editable);
                match (self.tool, on) {
                    (Tool::Hand, _) | (_, None) => {
                        let (sx, sy) = self.tab().map(|t| (t.sx, t.sy)).unwrap_or_default();
                        self.drag = Some(Drag::Pan { start: p, sx, sy, on: None });
                    }
                    (Tool::Select, Some((page, at))) => {
                        self.text_sel = None;
                        match self.caret(page, at) {
                            // two clicks: the word
                            Some(i) if clicks == 2 => {
                                let word = self.tab().and_then(|t| t.texts.get(page)).map(|x| text::word_at(&x.chars, i));
                                self.text_sel = word.map(|(a, n)| TextSel { page, a, b: a + n });
                            }
                            Some(from) => self.drag = Some(Drag::Select { page, from }),
                            None if self.tab().is_some_and(|t| t.texts_ready) => self.say(tr("No text"), cx),
                            None => {}
                        }
                    }
                    (_, Some(_)) if !editable => {
                        let msg = match self.tab().and_then(|t| t.readonly.clone()) {
                            Some(why) => fill(tr("This file can be read but not changed ({why})."), &[&why]),
                            None => tr("The file is still opening.").to_string(),
                        };
                        self.say(msg, cx);
                    }
                    (Tool::Highlight, Some((page, at))) => self.drag = Some(Drag::Highlight { page, a: at, b: at }),
                    (Tool::Ink, Some((page, at))) => self.drag = Some(Drag::Ink { page, pts: vec![at] }),
                    (Tool::Text, Some((page, at))) => self.drag = Some(Drag::TextBox { page, a: at, b: at }),
                    (Tool::Note | Tool::Sign, Some((page, at))) => self.drag = Some(Drag::Click { page, at }),
                }
            }
            _ => {}
        }
        cx.repaint();
    }

    fn mouse_move(&mut self, p: Pt, cx: &mut Cx) {
        let Some(d) = self.drag.clone() else {
            let h = self.hits.at(p).cloned();
            if h != self.hover {
                self.hover = h;
                cx.repaint();
            }
            return;
        };
        let k = self.tab().map(|t| t.k()).unwrap_or(1.0);
        let local = |app: &App, page: usize| {
            let r = app.page_screen(page).unwrap_or_default();
            let (w, h) = (r.w / k, r.h / k);
            (((p.x - r.x) / k).clamp(0.0, w), ((p.y - r.y) / k).clamp(0.0, h))
        };
        match d {
            Drag::MoveOld { i, start, .. } => {
                let by = self.old_shift(i, ((p.x - start.x) / k, (p.y - start.y) / k));
                self.drag = Some(Drag::MoveOld { i, start, by });
            }
            Drag::Pan { start, sx, sy, on } => {
                if on.is_some() && (p.x - start.x).abs() + (p.y - start.y).abs() < 4.0 {
                    return;
                }
                self.drag = Some(Drag::Pan { start, sx, sy, on: None });
                let view = self.view;
                if let Some(t) = self.tab_mut() {
                    t.sx = sx - (p.x - start.x);
                    t.sy = sy - (p.y - start.y);
                    clamp_scroll(t, view.w, view.h);
                }
            }
            Drag::VScroll { start, sy } => {
                let view = self.view;
                if let Some(t) = self.tab_mut() {
                    let ratio = t.content.1 / view.h.max(1.0);
                    t.sy = sy + (p.y - start) * ratio;
                    clamp_scroll(t, view.w, view.h);
                }
            }
            Drag::SideScroll { start, from } => {
                let k = self.side_h / self.side_view.max(1.0);
                self.side_scroll = (from + (p.y - start) * k).clamp(0.0, (self.side_h - self.side_view).max(0.0));
            }
            Drag::Select { page, from } => {
                if let Some(to) = self.caret(page, local(self, page)) {
                    self.text_sel = (to != from).then_some(TextSel { page, a: from, b: to });
                }
                // held near the edge: the page goes on
                let (up, down) = (p.y < self.view.y + 12.0, p.y > self.view.bottom() - 12.0);
                if up || down {
                    self.scroll_by(0.0, if up { -24.0 } else { 24.0 }, cx);
                }
            }
            Drag::Thumb { from, start, active, .. } => {
                let active = active || (p.y - start.y).abs() > 6.0 || (p.x - start.x).abs() > 6.0;
                let to = self.thumb_target(p.y);
                self.drag = Some(Drag::Thumb { from, start, active, to });
            }
            Drag::Highlight { page, a, .. } => self.drag = Some(Drag::Highlight { page, a, b: local(self, page) }),
            Drag::TextBox { page, a, .. } => self.drag = Some(Drag::TextBox { page, a, b: local(self, page) }),
            Drag::Ink { page, mut pts } => {
                let q = local(self, page);
                if pts.last().is_none_or(|l| (l.0 - q.0).abs() + (l.1 - q.1).abs() > 0.6) {
                    pts.push(q);
                }
                self.drag = Some(Drag::Ink { page, pts });
            }
            Drag::Move { i, start, orig } => {
                if let Some(t) = self.tab_mut()
                    && let Some(a) = t.annots.get_mut(i)
                {
                    let (dx, dy) = ((p.x - start.x) / k, (p.y - start.y) / k);
                    a.rect = [orig[0] + dx, orig[1] + dy, orig[2], orig[3]];
                    if a.kind.is_mark() {
                        // a mark stays on its text
                        a.rect = orig;
                    }
                    t.dirty = true;
                }
            }
            Drag::Resize { i, start, orig } => {
                if let Some(t) = self.tab_mut()
                    && let Some(a) = t.annots.get_mut(i)
                {
                    let dx = (p.x - start.x) / k;
                    let w = (orig[2] + dx).max(16.0);
                    // a signature or drawing keeps its proportions
                    let h =
                        if matches!(a.kind, Kind::Signature | Kind::Ink) { w * orig[3] / orig[2].max(0.1) } else { (orig[3] + (p.y - start.y) / k).max(12.0) };
                    a.rect = [orig[0], orig[1], w, h];
                    annots::grow(a);
                    t.dirty = true;
                }
            }
            Drag::Click { .. } => {}
            Drag::Pad => {
                if let Some(Modal::Signature { strokes, pad }) = self.modal.as_mut()
                    && let Some(s) = strokes.last_mut()
                {
                    let q = (p.x.clamp(pad.x, pad.right()), p.y.clamp(pad.y, pad.bottom()));
                    if s.last().is_none_or(|l| (l.0 - q.0).abs() + (l.1 - q.1).abs() > 0.8) {
                        s.push(q);
                    }
                }
            }
        }
        cx.repaint();
    }

    fn mouse_up(&mut self, p: Pt, mods: Mods, cx: &mut Cx) {
        cx.capture(false);
        if let Some(d) = self.drag.take() {
            match d {
                Drag::Thumb { from, active: false, .. } => {
                    // (the page pressed is the one in view: the column does not move under the pointer)
                    self.thumb_click(from, mods, cx);
                    self.side_page = self.current_page();
                }
                Drag::Thumb { from, active: true, to, .. } => {
                    let sel = self.tab().map(|t| t.sel.clone()).unwrap_or_default();
                    let moving = if sel.contains(&from) { sel } else { vec![from] };
                    self.move_pages(moving, to, cx);
                }
                Drag::Pan { on: Some(i), .. } => self.selected_old = Some(i),
                Drag::MoveOld { i, by, .. } if by.0.abs() + by.1.abs() > 0.01 => {
                    if let Some((page, at)) = self.tab().and_then(|t| t.old.get(i)).map(|o| (o.page, o.at))
                        && self.change(|d| annots::shift(d, page, at, by), cx)
                    {
                        // still selected, where it went
                        self.selected_old = self.tab().and_then(|t| t.old.iter().position(|o| (o.page, o.at) == (page, at)));
                    }
                }
                Drag::Highlight { page, a, b } => {
                    self.make_highlight(page, a, b, cx);
                }
                Drag::Ink { page, pts } => {
                    self.make_ink(page, &pts, cx);
                }
                Drag::TextBox { page, a, b } => self.place_text(page, a, b, cx),
                Drag::Click { page, at } => match self.tool {
                    Tool::Note => self.place_note(page, at, cx),
                    Tool::Sign => {
                        self.place_signature(page, at, cx);
                    }
                    _ => {}
                },
                Drag::Move { i, orig, .. } | Drag::Resize { i, orig, .. } => {
                    // nothing moved: no undo step
                    let redo = std::mem::take(&mut self.redo_aside);
                    if self.tab().and_then(|t| t.annots.get(i)).is_some_and(|a| a.rect == orig)
                        && let Some(t) = self.tab_mut()
                    {
                        t.undo.pop();
                        t.redo = redo;
                    }
                    self.sync_dirty();
                }
                _ => {}
            }
            self.pressed = None;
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

    fn thumb_click(&mut self, i: usize, mods: Mods, cx: &mut Cx) {
        let Some(t) = self.tab_mut() else { return };
        if mods.ctrl {
            if let Some(k) = t.sel.iter().position(|&s| s == i) {
                t.sel.remove(k);
            } else {
                t.sel.push(i);
            }
        } else if mods.shift && !t.sel.is_empty() {
            let a = *t.sel.last().unwrap_or(&i);
            t.sel = if a <= i { (a..=i).collect() } else { (i..=a).rev().collect() };
        } else {
            t.sel = vec![i];
        }
        self.go_page(i, cx);
    }

    /// Where dropped thumbnails go: before the thumbnail under `y` (or after the last).
    fn thumb_target(&self, y: f32) -> usize {
        for (i, r) in &self.thumb_rects {
            if y < r.y + r.h / 2.0 {
                return *i;
            }
        }
        self.thumb_rects.last().map(|(i, _)| i + 1).unwrap_or(0)
    }

    fn right_click(&mut self, p: Pt, cx: &mut Cx) {
        let h = self.hits.at(p).cloned();
        // the page under the pointer, unless it is one of those selected: then all of them
        let page = match h {
            Some(Hit::Page(i)) if self.tab().is_some_and(|t| !t.sel.contains(&i)) => Some(i),
            _ => None,
        };
        let items: Vec<(String, &'static str)> = match h {
            Some(Hit::Old(i)) => {
                (self.selected, self.selected_old) = (None, Some(i));
                let Some(o) = self.tab().and_then(|t| t.old.get(i)) else { return };
                let mut v = Vec::new();
                if o.can_edit {
                    v.push((tr("Edit text").to_string(), "edit_annot"));
                }
                if o.can_delete {
                    v.push((tr("Delete").to_string(), "delete_annot"));
                }
                if v.is_empty() {
                    self.say(tr("This annotation can't be changed."), cx);
                    return;
                }
                v
            }
            Some(Hit::Annot(i)) => {
                (self.selected, self.selected_old) = (Some(i), None);
                let mut v = vec![(tr("Delete").to_string(), "delete_annot")];
                if self.tab().and_then(|t| t.annots.get(i)).is_some_and(|a| matches!(a.kind, Kind::Note | Kind::Text)) {
                    v.insert(0, (tr("Edit text").to_string(), "edit_annot"));
                }
                v
            }
            Some(Hit::Thumb(i)) => {
                if let Some(t) = self.tab_mut()
                    && !t.sel.contains(&i)
                {
                    t.sel = vec![i];
                }
                vec![
                    (tr("Rotate left").into(), "rotate_l"),
                    (tr("Rotate right").into(), "rotate_r"),
                    (tr("Save pages as a new file…").into(), "extract"),
                    (tr("Delete pages").into(), "delete_pages"),
                ]
            }
            Some(Hit::Page(_)) if self.text_sel.is_some() => vec![(tr("Copy").into(), "copy_text")],
            Some(Hit::Page(_)) => vec![
                (tr("Rotate left").into(), "rotate_l"),
                (tr("Rotate right").into(), "rotate_r"),
                (tr("Save pages as a new file…").into(), "extract"),
                (tr("Delete pages").into(), "delete_pages"),
                (tr("Print…").into(), "print"),
            ],
            _ => return,
        };
        self.menu = Some(Menu { page, ..Menu::new(p.x, p.y, items) });
        cx.repaint();
    }

    fn key(&mut self, vk: u16, mods: Mods, cx: &mut Cx) {
        if self.menu_key(vk, mods, cx) {
            return;
        }
        // a question is open: nothing changes behind it (Esc closes it, below)
        if self.asking() && vk != 0x1B {
            return;
        }
        let page_h = self.view.h * 0.9;
        match (vk, mods.ctrl, mods.shift) {
            (0x4F, true, _) => self.ask_open(cx),                                                                           // Ctrl+O
            (0x53, true, false) => self.save(cx),                                                                           // Ctrl+S
            (0x53, true, true) => self.ask_save_as(cx),                                                                     // Ctrl+Shift+S
            (0x50, true, _) => self.print(cx),                                                                              // Ctrl+P
            (0x46, true, _) => self.open_search(cx),                                                                        // Ctrl+F
            (0x5A, true, false) => self.undo(cx),                                                                           // Ctrl+Z
            (0x5A, true, true) | (0x59, true, _) => self.redo(cx),                                                          // Ctrl+Shift+Z, Ctrl+Y
            (0x43, true, _) => self.copy_selected(cx),                                                                      // Ctrl+C
            (0x41, true, _) if self.modal.is_none() && !self.settings_open && self.tab().is_some() => self.select_page(cx), // Ctrl+A
            (0x57, true, _) | (0x73, true, _) => self.close_tab(self.cur, false, cx),                                       // Ctrl+W, Ctrl+F4
            (0x09, true, back) if !self.tabs.is_empty() => {
                let n = self.tabs.len();
                let i = if back { (self.cur + n - 1) % n } else { (self.cur + 1) % n };
                self.switch_to(i, cx);
            }
            (0xBB | 0x6B, true, _) => self.zoom_step(true, None, cx), // Ctrl+=
            (0xBD | 0x6D, true, _) => self.zoom_step(false, None, cx),
            (0x30 | 0x60, true, _) => self.zoom_to(1.0, None, cx),
            (0x31, true, _) => self.set_fit(Fit::Page, cx),
            (0x32, true, _) => self.set_fit(Fit::Width, cx),
            (0x72, _, back) => self.next_found(back, cx), // F3
            (0x22, _, _) | (0x20, false, false) => self.scroll_by(0.0, page_h, cx),
            (0x21, _, _) | (0x20, false, true) => self.scroll_by(0.0, -page_h, cx),
            (0x28, false, _) => self.scroll_by(0.0, 60.0, cx),
            (0x26, false, _) => self.scroll_by(0.0, -60.0, cx),
            (0x27, false, _) => self.scroll_by(60.0, 0.0, cx),
            (0x25, false, _) => self.scroll_by(-60.0, 0.0, cx),
            (0x24, _, _) => self.go_page(0, cx),
            (0x23, _, _) => {
                let n = self.tab().map(|t| t.pages()).unwrap_or(1);
                self.go_page(n.saturating_sub(1), cx);
            }
            (0x2E, _, _) => {
                if let Some(i) = self.selected {
                    self.remove_annot(i, cx);
                } else if let Some(i) = self.selected_old {
                    self.delete_old(i, cx);
                } else if self.tab().is_some_and(|t| !t.sel.is_empty()) {
                    self.delete_pages(cx);
                }
            }
            (0x1B, _, _) => {
                if self.menu.is_some() {
                    self.menu = None;
                } else if self.modal.is_some() {
                    self.close_modal(cx);
                } else if self.selected.is_some() || self.selected_old.is_some() {
                    (self.selected, self.selected_old) = (None, None);
                } else if self.text_sel.is_some() {
                    self.text_sel = None;
                } else if self.tool != Tool::Hand {
                    self.tool = Tool::Hand;
                } else if self.search_open {
                    self.search_open = false;
                } else if self.settings_open {
                    self.settings_open = false;
                }
            }
            // a letter takes a tool
            (k, false, false) if !mods.alt && self.modal.is_none() && !self.settings_open && self.tab().is_some() => {
                if let Some(t) = Tool::ALL.into_iter().find(|t| t.key() as u16 == k) {
                    self.take_tool(t, cx);
                }
            }
            _ => {}
        }
        cx.repaint();
    }

    /// A key while a menu is open: arrows, Home, End, Enter (Esc closes it, below). False: no menu, or not its key.
    fn menu_key(&mut self, vk: u16, mods: Mods, cx: &mut Cx) -> bool {
        let Some(m) = self.menu.as_mut().filter(|_| !mods.ctrl && !mods.alt) else { return false };
        let real = |i: &usize| !m.items[*i].0.is_empty();
        let n = m.items.len();
        let from = m.hot.or(m.field.map(|_| m.top));
        let to = match vk {
            0x28 => (from.map_or(0, |i| i + 1)..n).find(real).or(from),
            0x26 => (0..from.unwrap_or(n)).rev().find(real).or(from),
            0x24 => (0..n).find(real),
            0x23 => (0..n).rev().find(real),
            0x0D | 0x20 => {
                if let Some(i) = m.hot {
                    let p = pt(m.x, m.y);
                    self.act(Hit::Menu(i), p, cx);
                }
                return true;
            }
            _ => return false,
        };
        m.hot = to;
        cx.repaint();
        true
    }

    fn wheel(&mut self, p: Pt, dx: f32, dy: f32, mods: Mods, cx: &mut Cx) {
        if self.modal.is_some() {
            return;
        }
        // a long list of options scrolls (`paint_menu` keeps it within its items)
        if let Some(m) = self.menu.as_mut() {
            let step = (dy.abs() * 3.0).round().max(1.0) as usize;
            m.top = if dy > 0.0 { m.top.saturating_sub(step) } else { m.top + step };
            m.hot = None;
            cx.repaint();
            return;
        }
        if self.settings_open {
            self.settings_scroll = (self.settings_scroll - dy * 80.0).clamp(0.0, (self.settings_h - self.view.h).max(0.0));
            cx.repaint();
            return;
        }
        let side = self.set.sidebar && p.x < SIDE_W && p.y > TITLE_H + BAR_H;
        if side {
            let max = (self.side_h - self.side_view).max(0.0);
            self.side_scroll = (self.side_scroll - dy * 80.0).clamp(0.0, max);
            cx.repaint();
            return;
        }
        if mods.ctrl {
            let z = self.tab().map(|t| t.zoom).unwrap_or(1.0);
            self.zoom_to(z * 1.1f32.powf(dy), Some(p), cx);
            return;
        }
        if mods.shift {
            self.scroll_by(-dy * 90.0, 0.0, cx);
        } else {
            self.scroll_by(-dx * 90.0, -dy * 90.0, cx);
        }
    }
}

/// The field Tab goes to from field `i`: the next one on show (the one before with `back`), when one types in it. None: it is
/// a box or a list, which the keyboard's ring goes to like any control, or there is none.
fn next_text_field(fields: &[Field], i: usize, back: bool) -> Option<usize> {
    let n = fields.len();
    let ok = |j: &usize| !fields[*j].locked();
    let j = if back { (0..i.min(n)).rev().find(ok) } else { (i + 1..n).find(ok) }?;
    (fields[j].kind == FieldKind::Text).then_some(j)
}

/// lopdf asks for a password the window does not have (Windows' engine may still show the pages): the file can be
/// read but not changed, and says why; its search does not wait for a text that will not come. A document already
/// read (with the password given since) stays as it is.
fn password_refused(t: &mut Tab) {
    if t.doc.is_none() {
        t.readonly = Some(tr("it is protected by a password").to_string());
        t.texts_ready = true;
    }
}

/// The texts of the pages `from`, given to the same pages in the order `to`: an empty one for a page not among them.
fn texts_of(texts: Vec<PageText>, from: &[ObjectId], to: &[ObjectId]) -> Vec<PageText> {
    let mut known: HashMap<ObjectId, PageText> = from.iter().copied().zip(texts).collect();
    to.iter().map(|p| known.remove(p).unwrap_or_default()).collect()
}

/// Zoom for the fitting modes, from the page area's size.
fn fit_zoom(t: &mut Tab, w: f32, h: f32) {
    let sizes = t.sizes();
    if sizes.is_empty() || t.fit == Fit::Free {
        return;
    }
    let mw = sizes.iter().map(|s| s.0).fold(1.0, f32::max) * PT;
    let mh = sizes.iter().map(|s| s.1).fold(1.0, f32::max) * PT;
    let zw = (w - 2.0 * MARGIN - 12.0) / mw;
    let z = match t.fit {
        Fit::Page => zw.min((h - 2.0 * MARGIN) / mh),
        _ => zw,
    };
    t.zoom = z.clamp(0.1, 8.0);
}

/// Where in the page area the page being read is looked for (a part of its height).
const READ_AT: f32 = 0.35;

/// The page being read: the one a little under the top of the page area, `h` high.
fn page_read(t: &Tab, h: f32) -> usize {
    let y = t.sy + h * READ_AT;
    t.rects.iter().position(|r| r.bottom() + GAP / 2.0 >= y).unwrap_or(t.rects.len().saturating_sub(1))
}

/// Lays the pages out for a page area of `w` × `h`. A zoom that follows the window keeps what is at the top of the area
/// there; a file opened goes to the page it was left on, once its pages are known.
fn lay_out(t: &mut Tab, w: f32, h: f32) {
    let was = t.zoom;
    // the page at the top of the area: how far in it (a part of its height), or how far above it (a fixed distance)
    let top = t.rects.iter().position(|r| r.bottom() > t.sy).or(t.rects.len().checked_sub(1)).map(|i| (i, t.sy - t.rects[i].y, t.rects[i].h));
    fit_zoom(t, w, h);
    t.rects = layout_rects(t, w, h);
    t.content = (t.rects.iter().map(|r| r.right()).fold(0.0, f32::max) + MARGIN, t.rects.last().map(|r| r.bottom() + MARGIN).unwrap_or(0.0));
    if t.zoom != was
        && let Some((i, by, high)) = top
        && let Some(r) = t.rects.get(i)
    {
        t.sy = r.y + if by > 0.0 { by / high.max(1.0) * r.h } else { by };
    }
    if t.status == Status::Ready
        && let Some(r) = t.restore.take().and_then(|p| t.rects.get(p))
    {
        // (a page shorter than the area: placed so that it is still the one being read, see `page_read`)
        t.sy = (r.y - 8.0).min(r.bottom() - h * READ_AT);
    }
    clamp_scroll(t, w, h);
}

pub fn layout_rects(t: &Tab, w: f32, _h: f32) -> Vec<Rect> {
    let k = t.k();
    let sizes = t.sizes();
    let maxw = sizes.iter().map(|s| s.0 * k).fold(0.0, f32::max);
    let cw = (maxw + 2.0 * MARGIN).max(w);
    let mut y = MARGIN;
    sizes
        .iter()
        .map(|s| {
            let (pw, ph) = (s.0 * k, s.1 * k);
            let r = rect(((cw - pw) / 2.0).floor(), y, pw, ph);
            y += ph + GAP;
            r
        })
        .collect()
}

fn clamp_scroll(t: &mut Tab, w: f32, h: f32) {
    let cw = t.rects.iter().map(|r| r.right()).fold(0.0, f32::max) + MARGIN;
    let ch = t.rects.last().map(|r| r.bottom() + MARGIN).unwrap_or(0.0);
    t.sx = t.sx.clamp(0.0, (cw - w).max(0.0));
    t.sy = t.sy.clamp(0.0, (ch - h).max(0.0));
}

impl Handler for App {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        self.frame += 1;
        self.paint_all(c, cx);
        #[cfg(feature = "test-hook")]
        crate::test_hook::shoot(c);
        self.tidy(c);
    }

    fn event(&mut self, ev: Event, cx: &mut Cx) {
        self.handle(ev, cx);
        // a question was just answered: the file opened meanwhile is shown
        if !self.asking()
            && let Some(i) = self.waiting.take().and_then(|id| self.tabs.iter().position(|t| t.id == id))
        {
            self.show_opened(i, cx);
        }
        self.sync_dirty();
    }

    fn area(&self, p: Pt) -> Area {
        match self.hits.at(p) {
            Some(Hit::Max) => Area::MaxButton,
            Some(Hit::Min | Hit::Close) => Area::Control,
            Some(_) => Area::Client,
            None if p.y < TITLE_H && self.modal.is_none() => Area::Caption,
            None => Area::Client,
        }
    }

    fn cursor(&self, p: Pt) -> Cursor {
        match self.hits.at(p) {
            Some(Hit::Page(_) | Hit::Old(_)) if self.tool == Tool::Select => Cursor::Text,
            Some(Hit::Old(_)) if self.tool != Tool::Hand => Cursor::Arrow,
            Some(Hit::Page(_)) | None => Cursor::Arrow,
            Some(Hit::Handle(_)) => Cursor::SizeWE,
            Some(Hit::SearchBox | Hit::ModalField | Hit::Pad | Hit::Shade | Hit::VScroll | Hit::SideScroll) => Cursor::Arrow,
            Some(_) => Cursor::Hand,
        }
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

impl App {
    fn handle(&mut self, ev: Event, cx: &mut Cx) {
        match ev {
            Event::MouseMove { p, .. } => self.mouse_move(p, cx),
            Event::MouseLeave => {
                self.hover = None;
                cx.repaint();
            }
            Event::MouseDown { p, button: Button::Left, clicks, .. } => self.mouse_down(p, clicks, cx),
            Event::MouseUp { p, button: Button::Left, mods } => self.mouse_up(p, mods, cx),
            Event::MouseDown { p, button: Button::Right, .. } => self.right_click(p, cx),
            Event::Wheel { p, dx, dy, mods } => self.wheel(p, dx, dy, mods, cx),
            Event::Key { vk, mods, .. } => self.key(vk, mods, cx),
            Event::EditChanged(text) => match self.edit_for {
                Some(EditFor::Search) => {
                    self.query = text;
                    cx.timer(TYPED, Some(250));
                }
                Some(EditFor::Modal) => self.modal_text = text,
                Some(EditFor::PageBox) => self.page_box_text = text,
                Some(EditFor::Field(i)) if self.field_value(i) != Some(FieldValue::Text(text.clone())) => {
                    let id = self.tab().and_then(|t| t.fields.get(i)).map(|f| f.id);
                    if let (Some(id), Some(t)) = (id, self.tab_mut()) {
                        t.typed(id, text);
                    }
                }
                _ => {}
            },
            Event::EditKey { vk: 0x0D, mods } => match self.edit_for {
                Some(EditFor::Search) => {
                    cx.timer(TYPED, None);
                    let same = self.tab().is_some_and(|t| !t.found.is_empty());
                    if same {
                        self.next_found(mods.shift, cx);
                    } else {
                        self.run_search(true, cx);
                    }
                }
                Some(EditFor::Modal) => {
                    if !matches!(self.modal, Some(Modal::NoteText { .. } | Modal::TextBox { .. } | Modal::OldText { .. })) || mods.ctrl {
                        self.modal_ok(cx);
                    }
                }
                Some(EditFor::PageBox) => {
                    let n = self.page_box_text.trim().parse::<usize>().unwrap_or(0);
                    self.edit_for = None;
                    if n > 0 {
                        self.go_page(n - 1, cx);
                    }
                }
                Some(EditFor::Field(_)) => self.edit_for = None,
                None => {}
            },
            Event::EditKey { vk: 0x1B, .. } => match self.edit_for {
                Some(EditFor::Modal) => self.close_modal(cx),
                Some(EditFor::Search) => {
                    self.search_open = false;
                    self.edit_for = None;
                }
                _ => self.edit_for = None,
            },
            Event::EditKey { vk: 0x72, mods } => self.next_found(mods.shift, cx),
            // Tab in a form: the next field one types in (or the one before) opens at once
            Event::EditKey { vk: 0x09, mods } if !mods.ctrl => {
                if let Some(EditFor::Field(i)) = self.edit_for
                    && let Some(next) = self.tab().and_then(|t| next_text_field(&t.fields, i, mods.shift))
                {
                    self.open_field(next, cx);
                    cx.handled();
                }
            }
            Event::EditBlur => {
                if matches!(self.edit_for, Some(EditFor::Field(_)) | Some(EditFor::PageBox)) {
                    self.edit_for = None;
                }
                cx.repaint();
            }
            Event::Timer(TYPED) => {
                cx.timer(TYPED, None);
                self.run_search(true, cx);
            }
            Event::Timer(SETTLE) => {
                cx.timer(SETTLE, None);
                cx.repaint();
            }
            Event::Timer(TICK) => {
                if self.toast.as_ref().is_some_and(|(_, at)| at.elapsed() > Duration::from_millis(4500)) {
                    self.toast = None;
                    cx.repaint();
                }
                // pages still coming: keep drawing as they arrive
                if self.renderer.pending() > 0 {
                    cx.repaint();
                }
            }
            Event::Opened(text) => {
                self.win.bring_to_front();
                let paths: Vec<PathBuf> = crate::split_args(&text).into_iter().map(PathBuf::from).filter(|p| p.is_file()).collect();
                self.open_paths(paths, cx);
            }
            Event::Close => {
                for i in 0..self.tabs.len() {
                    self.remember_page_of(i);
                }
                self.mem.save();
                self.set.save();
            }
            Event::SystemTheme => {
                if self.set.theme == "system" {
                    self.set_theme();
                }
                cx.repaint();
            }
            Event::Resized | Event::Scale | Event::Active(_) => cx.repaint(),
            _ => {}
        }
    }
}

/// Files dropped on the window, and closing with unsaved changes (asked first). Signing out or shutting down with
/// unsaved changes is held back too: Windows shows why, and the window asks the same question as when it is closed.
fn install_hook(win: &Window, dirty: Rc<Cell<bool>>, force: Rc<Cell<bool>>, blocking: Rc<Cell<bool>>) {
    use windows::Win32::{
        Foundation::LRESULT,
        UI::Shell::{DragAcceptFiles, DragFinish, DragQueryFileW, HDROP},
    };
    const WM_CLOSE: u32 = 0x0010;
    const WM_DROPFILES: u32 = 0x0233;
    const WM_QUERYENDSESSION: u32 = 0x0011;
    let hwnd = win.hwnd;
    unsafe { DragAcceptFiles(win.hwnd, true) };
    let sender = win.sender();
    win.set_hook(Some(Rc::new(move |msg, wp, _lp| match msg {
        WM_DROPFILES => {
            let drop = HDROP(wp.0 as _);
            let paths: Vec<PathBuf> = unsafe {
                (0..DragQueryFileW(drop, u32::MAX, None))
                    .map(|i| {
                        let mut name = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
                        let n = DragQueryFileW(drop, i, Some(&mut name)) as usize;
                        PathBuf::from(String::from_utf16_lossy(&name[..n]))
                    })
                    .collect()
            };
            unsafe { DragFinish(drop) };
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    let pdfs: Vec<PathBuf> = paths.into_iter().filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf"))).collect();
                    app.open_paths(pdfs, cx);
                }
            });
            Some(LRESULT(0))
        }
        WM_QUERYENDSESSION if dirty.get() && !force.get() => {
            unsafe {
                let _ = windows::Win32::System::Shutdown::ShutdownBlockReasonCreate(
                    hwnd,
                    &windows::core::HSTRING::from(tr("Some files have changes that are not saved.")),
                );
            }
            blocking.set(true);
            sender.send(|h, cx| {
                if let Some(app) = with_app(h) {
                    app.ask_quit(cx);
                }
            });
            Some(LRESULT(0))
        }
        WM_CLOSE if dirty.get() && !force.get() => {
            sender.send(|h, cx| {
                if let Some(app) = with_app(h) {
                    app.ask_quit(cx);
                }
            });
            Some(LRESULT(0))
        }
        _ => None,
    })));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A large file keeps fewer whole-document undo steps (memory stays bounded); a normal one keeps 30.
    #[test]
    fn undo_copies_of_a_big_file_are_bounded() {
        let doc = Box::new(edit::sample(&["x"]));
        let mut small = Vec::new();
        for _ in 0..40 {
            push_undo(&mut small, Undo::Doc(doc.clone(), vec![], HashMap::new(), 2 << 20));
        }
        assert_eq!(small.len(), UNDO_STEPS);
        let mut big = Vec::new();
        for k in 0..40 {
            push_undo(&mut big, Undo::Annots(vec![]));
            push_undo(&mut big, Undo::Doc(doc.clone(), vec![], HashMap::new(), 150 << 20));
            let docs = big.iter().filter(|u| matches!(u, Undo::Doc(..))).count();
            assert!(docs * (150 << 20) <= UNDO_DOC_BYTES, "step {k}: {docs} copies");
            assert!(docs >= 1);
        }
        // larger than the whole allowance: the newest copy still stays (one step back is possible)
        let mut huge = Vec::new();
        for _ in 0..3 {
            push_undo(&mut huge, Undo::Doc(doc.clone(), vec![], HashMap::new(), 1 << 30));
        }
        assert_eq!(huge.len(), 1);
    }

    /// Undo and redo, and a save in between: what was saved is never made twice in the document.
    #[test]
    fn undo_and_redo_go_through_a_save() {
        let note = |text: &str| Annot {
            kind: Kind::Note,
            page: 0,
            rect: [10.0, 10.0, 22.0, 20.0],
            boxes: vec![],
            strokes: vec![],
            text: text.into(),
            color: NOTE_COLOR,
            width: 1.0,
        };
        let mut t = Tab::new(None, "a.pdf".into(), Vec::new(), 1, Fit::Width);
        t.doc = Some(edit::sample(&["x"]));
        assert_eq!(t.take_back(false), None);
        for text in ["one", "two"] {
            t.step(Undo::Annots(t.annots.clone()));
            t.annots.push(note(text));
        }
        assert_eq!((t.take_back(false), t.annots.len()), (Some(false), 1));
        assert_eq!((t.take_back(true), t.annots.len(), t.redo.len()), (Some(false), 2, 0));
        // saved: both are in the document
        let mut d = t.doc.clone().unwrap();
        edit::add_annots(&mut d, &t.annots).unwrap();
        t.saved(d);
        assert!(!t.dirty && t.annots.is_empty());
        let written = |t: &Tab| edit::read_annots(t.doc.as_ref().unwrap()).len();
        assert_eq!(written(&t), 2);
        // one step back: "two" is gone, "one" is there once (being made again, not in the document too)
        assert_eq!(t.take_back(false), Some(true));
        assert_eq!((t.annots.len(), written(&t), t.dirty), (1, 0, true));
        assert_eq!((t.take_back(true), t.annots.len(), written(&t)), (Some(false), 2, 0));
        // a new change forgets what was undone
        t.take_back(false);
        t.step(Undo::Annots(t.annots.clone()));
        assert!(t.redo.is_empty() && t.take_back(true).is_none());
    }

    /// A new password is written by the next save, kept by the ones after it, and an undo does not bring the old one
    /// back.
    #[test]
    fn a_password_set_stays_after_an_undo() {
        let mut t = Tab::new(None, "a.pdf".into(), Vec::new(), 1, Fit::Width);
        let first = edit::load(&edit::to_bytes(&edit::sample(&["x"]), Some("old")).unwrap(), Some("old")).unwrap();
        assert!(first.encryption_state.is_some());
        t.doc = Some(first);
        t.password = Some("old".into());
        t.step(Undo::Annots(vec![]));
        t.step(Undo::Protect(Protect::Keep));
        t.protect = Protect::New("new".into());
        assert_eq!(t.save_password().as_deref(), Some("new"));
        let mut d = t.doc.clone().unwrap();
        d.encryption_state = None;
        t.saved(d);
        assert_eq!((t.save_password().as_deref(), &t.protect, t.undo.len()), (Some("new"), &Protect::Keep, 1));
        t.take_back(false);
        let bytes = edit::to_bytes(t.doc.as_ref().unwrap(), t.save_password().as_deref()).unwrap();
        assert!(edit::load(&bytes, Some("new")).is_ok() && edit::load(&bytes, Some("old")).is_err());
        // removed, then taken back before the save
        t.step(Undo::Protect(t.protect.clone()));
        t.protect = Protect::Remove;
        assert_eq!(t.save_password(), None);
        t.take_back(false);
        assert_eq!(t.save_password().as_deref(), Some("new"));
    }

    /// What is typed in a field is one step back, by itself; opening a field without typing adds none.
    #[test]
    fn typed_text_is_taken_back_field_by_field() {
        let mut t = Tab::new(None, "a.pdf".into(), Vec::new(), 1, Fit::Width);
        let words = |t: &Tab| {
            let mut v: Vec<(u32, FieldValue)> = t.values.iter().map(|(k, v)| (k.0, v.clone())).collect();
            v.sort_by_key(|x| x.0);
            v
        };
        let text = |s: &str| FieldValue::Text(s.into());
        // a box ticked, then three fields typed letter after letter
        t.step(Undo::Fields(t.values.clone()));
        t.values.insert((9, 0), FieldValue::Check(true));
        for (id, s) in [(1, "Ada"), (2, "Lovelace"), (3, "London")] {
            t.typing = None;
            for n in 1..=s.len() {
                t.typed((id, 0), s[..n].into());
            }
        }
        assert_eq!((t.undo.len(), t.dirty), (4, true));
        t.typing = None;
        assert_eq!(t.take_back(false), Some(false));
        assert_eq!(words(&t), [(1, text("Ada")), (2, text("Lovelace")), (9, FieldValue::Check(true))]);
        t.take_back(false);
        t.take_back(false);
        assert_eq!(words(&t), [(9, FieldValue::Check(true))]);
        t.take_back(true);
        assert_eq!(words(&t), [(1, text("Ada")), (9, FieldValue::Check(true))]);
        // typed after an undo: what was undone is forgotten, and this too is one step
        t.typed((1, 0), "Eve".into());
        t.typed((1, 0), "Even".into());
        assert!(t.redo.is_empty());
        t.take_back(false);
        assert_eq!(words(&t), [(1, text("Ada")), (9, FieldValue::Check(true))]);
        // a save in between: the field still open goes on with a step of its own
        t.doc = Some(edit::sample(&["x"]));
        t.typed((1, 0), "Zoe".into());
        t.saved(edit::sample(&["x"]));
        let before = t.undo.len();
        t.typed((1, 0), "Zoey".into());
        assert_eq!((t.undo.len(), t.dirty), (before + 1, true));
    }

    fn book(pages: usize, restore: Option<usize>) -> Tab {
        let mut t = Tab::new(None, "book.pdf".into(), Vec::new(), 1, Fit::Width);
        t.win_sizes = vec![(595.0, 842.0); pages];
        t.status = Status::Ready;
        t.restore = restore;
        t
    }

    /// A file opens on the page it was left on, whatever the window's size, and time after time.
    #[test]
    fn a_file_opens_on_the_page_it_was_left_on() {
        for (w, h) in [(964.0, 690.0), (1700.0, 980.0), (560.0, 400.0)] {
            for fit in [Fit::Width, Fit::Page, Fit::Free] {
                let mut page = 99;
                for _ in 0..5 {
                    let mut t = book(200, Some(page));
                    t.fit = fit;
                    // its pages are not known yet: it waits
                    t.status = Status::Loading;
                    lay_out(&mut t, w, h);
                    assert_eq!((t.restore, t.sy), (Some(page), 0.0));
                    t.status = Status::Ready;
                    lay_out(&mut t, w, h);
                    lay_out(&mut t, w, h);
                    assert_eq!(t.restore, None);
                    page = page_read(&t, h);
                }
                assert_eq!(page, 99, "{w} {fit:?}");
            }
        }
        // slides, several of them in the area
        let mut page = 99;
        for _ in 0..5 {
            let mut t = book(200, Some(page));
            t.win_sizes = vec![(960.0, 540.0); 200];
            lay_out(&mut t, 500.0, 980.0);
            page = page_read(&t, 980.0);
        }
        assert_eq!(page, 99);
    }

    /// The window or the column made wider or narrower: the same place of the same page stays at the top.
    #[test]
    fn the_page_stays_when_the_window_changes_size() {
        for fit in [Fit::Width, Fit::Page] {
            let mut t = book(200, Some(99));
            t.fit = fit;
            lay_out(&mut t, 964.0, 690.0);
            t.sy += t.rects[99].h * 0.5;
            let part = |t: &Tab| (t.sy - t.rects[99].y) / t.rects[99].h;
            let was = part(&t);
            for (w, h) in [(1700.0, 980.0), (1476.0, 980.0), (500.0, 400.0), (964.0, 690.0)] {
                lay_out(&mut t, w, h);
                assert!((part(&t) - was).abs() < 0.001, "{fit:?} {w}: {} {was}", part(&t));
            }
            // the top of the file stays the top
            t.sy = 0.0;
            lay_out(&mut t, 1700.0, 980.0);
            assert_eq!(t.sy, 0.0);
        }
        // a zoom chosen does not follow the window: nothing moves
        let mut t = book(200, None);
        t.fit = Fit::Free;
        lay_out(&mut t, 964.0, 690.0);
        t.sy = 12345.0;
        lay_out(&mut t, 1700.0, 980.0);
        assert_eq!(t.sy, 12345.0);
    }

    /// Pages moved or gone: each keeps its text until it is read again, and none has another's.
    #[test]
    fn texts_follow_their_pages() {
        let doc = edit::sample(&["one", "two", "three"]);
        let ids = edit::page_ids(&doc);
        let read = |t: &[PageText]| t.iter().map(|x| x.string().trim().to_string()).collect::<Vec<_>>();
        let gone = texts_of(text::all(&doc), &ids, &[ids[2], ids[1]]);
        assert_eq!(read(&gone), ["three", "two"]);
        assert_eq!(read(&texts_of(gone, &[ids[2], ids[1]], &ids)), ["", "two", "three"]);
        assert_eq!(read(&texts_of(text::all(&doc), &ids, &[ids[0], ids[1], ids[2], (99, 0)])), ["one", "two", "three", ""]);
        assert_eq!(read(&texts_of(Vec::new(), &[], &ids)), ["", "", ""]);
    }

    /// P2 and P3: a file changed by another program is noticed, and two spellings of its place are one file.
    #[test]
    fn a_file_changed_outside_is_noticed_and_known_by_any_spelling() {
        let dir = std::env::temp_dir().join(format!("plume-pdf-stamp-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let p = dir.join("Report.pdf");
        std::fs::write(&p, b"one").unwrap();
        let mut t = Tab::new(Some(p.clone()), "Report.pdf".into(), Vec::new(), 1, Fit::Width);
        t.stamp = stamp(&p);
        assert!(!t.changed_outside());
        std::fs::write(&p, b"another version").unwrap();
        assert!(t.changed_outside());
        t.stamp = stamp(&p);
        assert!(!t.changed_outside());
        assert!(same_file(&p, &dir.join("sub").join("..").join("REPORT.PDF")));
        std::fs::write(dir.join("Other.pdf"), b"one").unwrap();
        assert!(!same_file(&p, &dir.join("Other.pdf")) && !same_file(&p, &dir.join("missing.pdf")));
        // deleted meanwhile: nothing would be lost by writing it
        std::fs::remove_file(&p).unwrap();
        assert!(!t.changed_outside());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn tab_goes_from_field_to_field() {
        let fields = edit::fields(&edit::sample_form());
        let texts: Vec<usize> = (0..fields.len()).filter(|&i| fields[i].kind == FieldKind::Text && !fields[i].locked()).collect();
        assert!(!texts.is_empty());
        for (i, f) in fields.iter().enumerate() {
            for back in [false, true] {
                let near = if back { (0..i).rev().find(|&j| !fields[j].locked()) } else { (i + 1..fields.len()).find(|&j| !fields[j].locked()) };
                let want = near.filter(|j| texts.contains(j));
                assert_eq!(next_text_field(&fields, i, back), want, "{} {back}", f.name);
            }
        }
        assert_eq!(next_text_field(&[], 0, false), None);
    }

    /// A file lopdf will not open without a password the window was not given: read-only with the reason, not
    /// "still opening" for ever; a document read since (with the password) stays editable.
    #[test]
    fn a_password_lopdf_asks_for_makes_the_tab_read_only() {
        let mut t = Tab::new(None, "a.pdf".into(), Vec::new(), 1, Fit::Width);
        t.status = Status::Ready;
        password_refused(&mut t);
        assert!(t.readonly.is_some() && t.texts_ready);
        let mut t = Tab::new(None, "a.pdf".into(), Vec::new(), 1, Fit::Width);
        t.doc = Some(edit::sample(&["x"]));
        password_refused(&mut t);
        assert!(t.readonly.is_none());
    }
}
