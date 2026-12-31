//! Plume Create's window: a start page (open a photo, start a design from a size or a template) and the editor
//! (tools on the left, the canvas, layer properties and the layers on the right).

pub mod bars;
pub mod canvas;
pub mod draw;
pub mod events;
pub mod home;
pub mod icons;
pub mod panel;
pub mod popups;
pub mod widgets;

use crate::{
    engine::{
        doc::{Adjust, Doc, Id, ImageL, Kind, Layer, Look, Paint, Rgba, ShapeKind, ShapeL, TextAlign, TextL, Xf},
        history::History,
        img::{IRect, Img},
        ops::{self, AlignTo},
        project,
        render::Renderer,
        select::Selection,
        templates,
    },
    i18n::{fill, tr},
    recovery::{self, Keeper},
    settings::Settings,
    text::DwText,
    wic::{self, Format},
};
use plume_ui::{Area, Button, Canvas, Color, Cursor, Cx, Event, Handler, Hits, PaintCx, Pt, Rect, Theme, Window, parts::TITLE_H, pt, rect};
use std::{
    any::Any,
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;

pub const ACCENT_DARK: u32 = 0xee5fb5;
pub const ACCENT_LIGHT: u32 = 0xc0267f;

pub const RAIL_W: f32 = 60.0;
pub const PANEL_W: f32 = 312.0;
pub const OPTS_H: f32 = 48.0;
pub const STATUS_H: f32 = 34.0;
pub const RULER: f32 = 20.0;

/// The timer of the copy kept of a document with changes not saved (`recovery`), every minute.
pub const KEEP_TIMER: usize = 1;
const KEEP_EVERY: u32 = 60_000;

/// Colours of the window, from plume-ui's theme with the app's accent.
#[derive(Clone)]
pub struct Pal {
    /// What the shared controls draw with.
    pub skin: Theme,
    pub dark: bool,
    pub bg: Color,
    pub side: Color,
    pub line: Color,
    pub t1: Color,
    pub t2: Color,
    pub t3: Color,
    pub t4: Color,
    pub fill: Color,
    pub hover: Color,
    pub solid: Color,
    pub accent: Color,
    pub ink: Color,
    /// Around the canvas.
    pub stage: Color,
}

impl Pal {
    pub fn new(dark: bool) -> Pal {
        let own = Color::hex(if dark { ACCENT_DARK } else { ACCENT_LIGHT });
        let accent = plume_ui::look::accent(Some(own)).unwrap_or(own);
        let t = Theme::new(dark, Some(accent));
        Pal {
            dark,
            bg: t.bg,
            side: t.bg2,
            line: t.sep,
            t1: t.t1,
            t2: t.t2,
            t3: t.t3,
            t4: t.t4,
            fill: t.fill,
            hover: t.hover,
            solid: t.solid,
            accent,
            // (the accent as an icon or a word)
            ink: plume_ui::parts::readable(accent, if dark { Color::hex(0x26262a) } else { Color::hex(0xf2f2f7) }),
            stage: if dark { t.bg2.mix(Color::hex(0x000000), 0.25) } else { t.bg2 },
            skin: t,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Move,
    Select,
    Crop,
    Brush,
    Eraser,
    Fill,
    Picker,
    Text,
    Shape,
    Clone,
    Cutout,
    Hand,
}

impl Tool {
    pub const ALL: [Tool; 12] = [
        Tool::Move,
        Tool::Select,
        Tool::Crop,
        Tool::Brush,
        Tool::Eraser,
        Tool::Fill,
        Tool::Picker,
        Tool::Text,
        Tool::Shape,
        Tool::Clone,
        Tool::Cutout,
        Tool::Hand,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Tool::Move => "Move and transform",
            Tool::Select => "Select",
            Tool::Crop => "Crop and straighten",
            Tool::Brush => "Brush",
            Tool::Eraser => "Eraser",
            Tool::Fill => "Fill",
            Tool::Picker => "Eyedropper",
            Tool::Text => "Text",
            Tool::Shape => "Shapes",
            Tool::Clone => "Clone and heal",
            Tool::Cutout => "Remove background",
            Tool::Hand => "Hand",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Tool::Move => "V",
            Tool::Select => "M",
            Tool::Crop => "C",
            Tool::Brush => "B",
            Tool::Eraser => "E",
            Tool::Fill => "G",
            Tool::Picker => "I",
            Tool::Text => "T",
            Tool::Shape => "U",
            Tool::Clone => "S",
            Tool::Cutout => "K",
            Tool::Hand => "H",
        }
    }
    pub fn icon(self) -> &'static plume_ui::icons::Icon {
        match self {
            Tool::Move => &icons::POINTER,
            Tool::Select => &icons::MARQUEE,
            Tool::Crop => &icons::CROP,
            Tool::Brush => &icons::BRUSH,
            Tool::Eraser => &icons::ERASER,
            Tool::Fill => &icons::BUCKET,
            Tool::Picker => &icons::PICKER,
            Tool::Text => &icons::TEXT,
            Tool::Shape => &icons::SHAPES,
            Tool::Clone => &icons::STAMP,
            Tool::Cutout => &icons::CUTOUT,
            Tool::Hand => &icons::HAND,
        }
    }
    /// Tools that paint pixels with a round brush.
    pub fn brushy(self) -> bool {
        matches!(self, Tool::Brush | Tool::Eraser | Tool::Clone | Tool::Cutout)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelMode {
    Rect,
    Ellipse,
    Lasso,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Layer,
    Adjust,
    Looks,
}

/// Values a slider changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sl {
    BrushSize,
    BrushHard,
    BrushOpacity,
    FillTol,
    CutoutTol,
    Opacity,
    Rotation,
    Adj(u8),
    LookAmount,
    TextSize,
    TextSpacing,
    TextLine,
    OutlineW,
    ShadowBlur,
    ShadowY,
    StrokeW,
    Radius,
    GradAngle,
    Straighten,
    ExportQuality,
}

/// Colours a swatch opens the picker for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ct {
    Brush,
    Text,
    Fill,
    Fill2,
    Stroke,
    Outline,
    Shadow,
}

/// On/off switches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tg {
    Italic,
    Outline,
    Shadow,
    FillOn,
    StrokeOn,
    Gradient,
    MaskOn,
    SeeMask,
    Grid,
    Rulers,
    Snap,
}

/// Segmented choices: which and the index chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Sg {
    SelMode,
    NewShape,
    ShapeKind,
    Weight,
    Align,
    Tab,
    Format,
    Theme,
    CropRatio,
    ExportSize,
    CloneMode,
    CutMode,
    /// What the brush and the eraser paint: the layer or its mask.
    PaintOn,
}

/// Text fields edited with the window's edit box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Field {
    LayerText(Id),
    LayerName(Id),
    Hex,
    Value(Sl),
    FontSearch,
    CustomW,
    CustomH,
    ExportW,
    ExportH,
    CanvasW,
    CanvasH,
    /// The place and size of what is selected: 0 left, 1 top, 2 width, 3 height.
    Geo(u8),
}

impl Field {
    /// A number, taken when the field is left.
    pub fn number(&self) -> bool {
        !matches!(self, Field::LayerText(_) | Field::LayerName(_) | Field::Hex | Field::FontSearch)
    }
}

/// Commands from buttons, menus and keys.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    Home,
    Open,
    Place,
    Save,
    SaveAs,
    Export,
    ExportNow,
    Undo,
    Redo,
    AddText,
    AddShape,
    Duplicate,
    Delete,
    Group,
    Ungroup,
    MaskAdd,
    MaskDelete,
    MaskInvert,
    MaskPaint,
    RemoveBg,
    Align(AlignTo),
    Distribute(bool),
    FlipH,
    FlipV,
    CropApply,
    CropCancel,
    /// The whole picture turned by a quarter turn (true: to the right).
    Turn(bool),
    Deselect,
    SelectAll,
    InvertSel,
    FillSel,
    ClearSel,
    SelToLayer,
    SelToMask,
    CropToSel,
    ResetAdjust,
    Shortcuts,
    Settings,
    Theme(&'static str),
    Lang(&'static str),
    Fit,
    Actual,
    ZoomIn,
    ZoomOut,
    CanvasSize,
    StartCustom,
    CloseDialog,
    SwapColours,
    ToTop,
    ToBottom,
    Copy,
    Paste,
    /// Unsaved changes: save them, then go on.
    SaveAndGo,
    /// Unsaved changes: leave them, go on.
    Discard,
    /// The copy found at the start: opened, or deleted.
    CopyOpen,
    CopyDelete,
    /// The colour picker takes its next colour from the canvas.
    Pipette,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    Min,
    Max,
    Close,
    AppMenu,
    Act(Act),
    Preset(usize),
    Template(usize),
    Recent(usize),
    /// A copy of a design that was not saved.
    Kept(usize),
    Tool(Tool),
    Slider(Sl),
    Swatch(Ct),
    Toggle(Tg),
    Seg(Sg, usize),
    Field(Field),
    Look(Look),
    BlendMenu,
    FontMenu,
    /// The Language setting: opens the menu of languages.
    LangMenu,
    LayerRow(Id),
    LayerEye(Id),
    LayerLock(Id),
    LayerOpen(Id),
    LayersArea,
    PanelArea,
    Canvas,
    Handle(u8),
    CropHandle(u8),
    MenuItem(usize),
    FontItem(usize),
    PickSv,
    PickHue,
    PickAlpha,
    PaletteColour(Rgba),
    Popup,
    Dialog,
    Scrim,
    Rail,
    Bar,
}

/// The choices of the Language setting: System, then every language of Plume under its own name (code, label).
pub fn lang_choices() -> Vec<(&'static str, &'static str)> {
    std::iter::once(("system", tr("System"))).chain(plume_ui::lang::ALL.iter().map(|&(_, code, name)| (code, name))).collect()
}

/// Where a stored Language setting is in `lang_choices`; anything that is not a language of Plume is System (0).
pub fn lang_index(code: &str) -> usize {
    let l = plume_ui::lang::Lang::parse(code);
    plume_ui::lang::ALL.iter().position(|a| Some(a.0) == l).map_or(0, |i| i + 1)
}

/// A small list that drops from a button.
#[derive(Clone, Debug)]
pub struct Menu {
    pub items: Vec<(String, bool, Act)>,
    pub anchor: Rect,
}

#[derive(Clone, Debug)]
pub enum Popup {
    Menu(Menu),
    /// Blend modes of the selected layer.
    Blend(Rect),
    Fonts {
        anchor: Rect,
        filter: String,
        scroll: f32,
    },
    Colour {
        target: Ct,
        anchor: Rect,
        h: f32,
        s: f32,
        v: f32,
        a: f32,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    Export {
        format: Format,
        w: u32,
        h: u32,
        quality: u32,
    },
    Custom {
        w: u32,
        h: u32,
    },
    Canvas {
        w: u32,
        h: u32,
    },
    Shortcuts,
    Settings,
    Unsaved(Then),
    /// A design was not saved when Plume Create last stopped: its copy is offered (which of `App::kept`).
    Recover(usize),
}

/// A project being written, away from the window: a large photo takes seconds.
pub struct Saving {
    path: PathBuf,
    /// The document (`App::doc_no`) and its version when it was given to be written.
    doc: u64,
    ver: u64,
    /// What was asked for before it had to be saved.
    then: Option<Then>,
    done: std::sync::mpsc::Receiver<Result<(), String>>,
}

/// What was asked for when the document had changes not saved: done once the question is answered
/// (`Dialog::Unsaved`: save them, leave them, or stay).
#[derive(Clone, Debug, PartialEq)]
pub enum Then {
    Close,
    Home,
    Open,
    /// Files dropped or opened from File Explorer (a project among them).
    Files(Vec<PathBuf>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CropState {
    pub cx: f32,
    pub cy: f32,
    pub w: f32,
    pub h: f32,
    pub angle: f32,
    /// 0 free, 1 original, 2 1:1, 3 4:5, 4 9:16, 5 16:9.
    pub ratio: usize,
    /// The frame before a ratio or a turn made it smaller (cx, cy, w, h): the whole picture, or the one last made by
    /// hand. Another ratio, or less of a turn, starts from it again.
    pub base: (f32, f32, f32, f32),
}

impl CropState {
    /// A frame around a whole `w` × `h` picture.
    pub fn whole(w: f32, h: f32) -> CropState {
        let base = (w / 2.0, h / 2.0, w, h);
        CropState { cx: base.0, cy: base.1, w, h, angle: 0.0, ratio: 0, base }
    }

    /// Width over height of a ratio, on a `w` × `h` picture (None: free).
    pub fn shape(ratio: usize, w: f32, h: f32) -> Option<f32> {
        match ratio {
            1 => Some(w / h),
            2 => Some(1.0),
            3 => Some(4.0 / 5.0),
            4 => Some(9.0 / 16.0),
            5 => Some(16.0 / 9.0),
            _ => None,
        }
    }

    /// The largest frame in the one kept in `base` that has the ratio chosen and, once turned, brings no empty corner
    /// in (`w` × `h`: the picture). A frame made to go past the picture stays so.
    pub fn settle(&mut self, w: f32, h: f32) {
        let (cx, cy, bw, bh) = self.base;
        (self.cx, self.cy) = (cx, cy);
        (self.w, self.h) = match Self::shape(self.ratio, w, h) {
            Some(r) if bw / bh > r => (bh * r, bh),
            Some(r) => (bw, bw / r),
            None => (bw, bh),
        };
        let past = cx - bw / 2.0 < -0.5 || cy - bh / 2.0 < -0.5 || cx + bw / 2.0 > w + 0.5 || cy + bh / 2.0 > h + 0.5;
        if self.angle != 0.0 && !past {
            // how far a corner of the turned frame is from its middle, and how far it may be
            let (s, c) = self.angle.to_radians().sin_cos();
            let (rx, ry) = ((self.w * c.abs() + self.h * s.abs()) / 2.0, (self.w * s.abs() + self.h * c.abs()) / 2.0);
            let k = (cx.min(w - cx) / rx).min(cy.min(h - cy) / ry).min(1.0);
            self.w = (self.w * k).max(1.0);
            self.h = (self.h * k).max(1.0);
        }
    }

    /// The frame on the picture turned by a quarter turn (`w` × `h`: before it).
    pub fn quarter_turn(&mut self, w: f32, h: f32, right: bool) {
        let c = ops::turned((self.base.0, self.base.1), w, h, right);
        self.base = (c.0, c.1, self.base.3, self.base.2);
        self.ratio = match self.ratio {
            4 => 5,
            5 => 4,
            r => r,
        };
        self.settle(h, w);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// Window DIP per document pixel.
    pub zoom: f32,
    /// Where the document's top left corner is, in the window.
    pub ox: f32,
    pub oy: f32,
}

/// The canvas as last drawn: what it shows and the bitmap holding it.
pub struct Frame {
    pub bmp: ID2D1Bitmap,
    pub key: (u64, u32, IRect, bool, Option<Id>),
    pub rt: usize,
}

pub enum Drag {
    Pan { start: Pt, ox: f32, oy: f32 },
    Move { start: (f32, f32), before: Doc, orig: Vec<(Id, Layer)>, moved: bool },
    Scale { handle: u8, before: Doc, orig: Vec<(Id, Layer)>, frame: Xf },
    Rotate { start: (f32, f32), before: Doc, orig: Vec<(Id, Layer)>, centre: (f32, f32) },
    Marquee { start: (f32, f32), now: (f32, f32) },
    Lasso { pts: Vec<(f32, f32)> },
    NewShape { start: (f32, f32), id: Id, before: Doc },
    Stroke { id: Id, before: Doc, stroke: Box<crate::engine::paint::Stroke>, mask: bool },
    Crop { handle: u8, orig: CropState },
    Slider { sl: Sl, r: Rect },
    Layer { id: Id, start: Pt, over: Option<(Option<Id>, usize, f32)>, moved: bool },
    PickSv(Rect),
    PickHue(Rect),
    PickAlpha(Rect),
}

/// Small previews of the looks: for the document version and the layer they were made for.
pub type LookPreviews = (u64, Id, Vec<(Look, ID2D1Bitmap)>);

/// What Plume Create itself last put on the clipboard, kept so that pasting it back in gives layers that can still be
/// changed (text stays text), as long as the clipboard has not changed since.
pub struct OwnClip {
    /// The clipboard's change counter right after the copy.
    pub seq: u32,
    /// The layers copied (none when the whole picture or a selected part of it was copied).
    pub layers: Vec<Layer>,
    /// Where the copied picture's top left corner was in the document.
    pub origin: (f32, f32),
}

pub fn with_app(h: &mut dyn Handler) -> Option<&mut App> {
    h.as_any().downcast_mut::<App>()
}

pub fn theme_dark(set: &Settings) -> bool {
    match set.theme.as_str() {
        "dark" => true,
        "light" => false,
        _ => crate::system_dark(),
    }
}

pub struct App {
    pub win: Window,
    pub pal: Pal,
    pub set: Settings,
    pub hits: Hits<Hit>,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
    pub mouse: Pt,
    pub size: (f32, f32),
    pub scale: f32,
    pub active: bool,
    /// The editor (false: the start page).
    pub editing: bool,
    pub doc: Doc,
    /// Bumped at every change of the document (redrawing, thumbnails).
    pub ver: u64,
    pub hist: History,
    /// The project file, once saved or opened.
    pub path: Option<PathBuf>,
    /// The name shown and proposed when saving or exporting.
    pub name: String,
    pub dirty: bool,
    pub sel: Vec<Id>,
    pub selection: Option<Selection>,
    pub tool: Tool,
    pub sel_mode: SelMode,
    pub new_shape: ShapeKind,
    pub heal: bool,
    pub cut_restore: bool,
    /// The brush and the eraser paint the mask of a layer that has one (show, hide), not the layer.
    pub mask_paint: bool,
    /// The parts a mask hides are drawn under a red veil.
    pub see_mask: bool,
    pub fill_tol: f32,
    pub cut_tol: f32,
    pub colour: Rgba,
    pub colour2: Rgba,
    pub clone_src: Option<(f32, f32)>,
    pub view: View,
    pub fit_on_next: bool,
    pub renderer: Renderer,
    pub frame: Option<Frame>,
    pub drag: Option<Drag>,
    pub crop: Option<CropState>,
    pub guides: ops::Snap,
    pub popup: Option<Popup>,
    pub dialog: Option<Dialog>,
    pub field: Option<Field>,
    /// Before the first change made while typing in a field (one undo step per field).
    pub field_before: Option<Doc>,
    pub tab: Tab,
    pub panel_scroll: f32,
    pub panel_h: f32,
    pub layers_scroll: f32,
    pub toast: Option<(String, Instant)>,
    pub fonts: Vec<String>,
    pub thumbs: HashMap<Id, (u64, ID2D1Bitmap)>,
    pub looks: Option<LookPreviews>,
    pub tpl_bitmaps: Vec<Option<ID2D1Bitmap>>,
    /// Photos lately opened, small (None: being read, or unreadable), and their bitmaps.
    pub recent_pics: HashMap<PathBuf, Option<Img>>,
    pub recent_bmps: HashMap<PathBuf, ID2D1Bitmap>,
    pub home_scroll: f32,
    pub home_max: f32,
    /// The colour picker waits for a click on the canvas.
    pub pipette: bool,
    pub rt_id: usize,
    pub ants: f32,
    pub log: Vec<String>,
    pub frames: u64,
    pub last_render_ms: f32,
    /// Where the mouse went down (drags measure from it).
    pub drag_origin: Pt,
    /// The button that went down there: only it ends the drag.
    pub drag_button: Button,
    /// Clone: from the brush to its source, in the document.
    pub clone_offset: Option<(f32, f32)>,
    pub font_formats: HashMap<String, windows::Win32::Graphics::DirectWrite::IDWriteTextFormat>,
    pub own_clip: Option<OwnClip>,
    /// The window may close: what it held is saved, or the user chose to leave it.
    pub closing: bool,
    /// `dirty` when the drag in progress began (Esc puts it back with the document).
    pub drag_dirty: bool,
    /// The copy of the document while its changes are not saved.
    pub keeper: Keeper,
    /// The arrows moved these layers, the document was then at this version, at that moment: the same key pressed again
    /// at once goes on with that undo step (held down, it would use them all up).
    pub nudged: Option<(Vec<Id>, u64, Instant)>,
    /// The copies found at the start, not yet opened nor deleted.
    pub kept: Vec<recovery::Copy>,
    /// The project being written, and how many documents were opened in this window (which one it was).
    pub saving: Option<Saving>,
    doc_no: u64,
    /// The exports going on, away from the window.
    pub exports: Vec<std::thread::JoinHandle<()>>,
}

impl App {
    pub fn new(win: Window, set: Settings) -> App {
        let pal = Pal::new(theme_dark(&set));
        let fonts = DwText::new().map(|t| t.families()).unwrap_or_default();
        win.timer(KEEP_TIMER, Some(KEEP_EVERY));
        let kept = recovery::list(&recovery::dir());
        App {
            win,
            pal,
            hits: Hits::default(),
            hover: None,
            pressed: None,
            mouse: pt(0.0, 0.0),
            size: (1280.0, 820.0),
            scale: 1.0,
            active: true,
            editing: false,
            doc: Doc::new(1080, 1080),
            ver: 1,
            hist: History::default(),
            path: None,
            name: tr("Untitled").into(),
            dirty: false,
            sel: vec![],
            selection: None,
            tool: Tool::Move,
            sel_mode: SelMode::Rect,
            new_shape: ShapeKind::Rect,
            heal: false,
            cut_restore: false,
            mask_paint: false,
            see_mask: false,
            fill_tol: 0.15,
            cut_tol: 0.5,
            colour: Rgba::hex(0xdb2b9a),
            colour2: Rgba::WHITE,
            clone_src: None,
            view: View { zoom: 0.5, ox: 0.0, oy: 0.0 },
            fit_on_next: true,
            renderer: Renderer::new(text_raster()),
            frame: None,
            drag: None,
            crop: None,
            guides: ops::Snap::default(),
            popup: None,
            dialog: (!kept.is_empty()).then_some(Dialog::Recover(0)),
            field: None,
            field_before: None,
            tab: Tab::Layer,
            panel_scroll: 0.0,
            panel_h: 0.0,
            layers_scroll: 0.0,
            toast: None,
            fonts,
            thumbs: HashMap::new(),
            looks: None,
            tpl_bitmaps: vec![],
            recent_pics: HashMap::new(),
            recent_bmps: HashMap::new(),
            home_scroll: 0.0,
            home_max: 0.0,
            pipette: false,
            rt_id: 0,
            ants: 0.0,
            log: vec![],
            frames: 0,
            last_render_ms: 0.0,
            drag_origin: pt(0.0, 0.0),
            drag_button: Button::Left,
            clone_offset: None,
            font_formats: HashMap::new(),
            own_clip: None,
            closing: false,
            drag_dirty: false,
            keeper: Keeper::default(),
            nudged: None,
            kept,
            saving: None,
            doc_no: 0,
            exports: vec![],
            set,
        }
    }

    pub fn note(&mut self, s: impl Into<String>) {
        self.log.push(s.into());
        if self.log.len() > 60 {
            self.log.remove(0);
        }
    }

    pub fn say(&mut self, text: impl Into<String>, cx: &mut Cx) {
        let t: String = text.into();
        self.note(format!("toast: {t}"));
        self.toast = Some((t, Instant::now()));
        cx.repaint();
    }

    pub fn hovered(&self, h: &Hit) -> bool {
        self.hover.as_ref() == Some(h) && self.popup.is_none() || (self.popup.is_some() && self.hover.as_ref() == Some(h))
    }

    // ----- the document -----

    /// The document changed (no new undo step).
    pub fn touch(&mut self) {
        self.ver += 1;
        self.dirty = true;
    }

    /// Changes the document as one undo step (none when nothing changed: a layer already in place, a locked one…).
    pub fn change(&mut self, label: &str, f: impl FnOnce(&mut Doc)) {
        let before = self.doc.clone();
        f(&mut self.doc);
        self.commit(before, label);
        self.clean_sel();
    }

    /// Keeps the document as it was before a change made in several moves (a drag, typing), as one undo step; none
    /// when it is the same as before.
    pub fn commit(&mut self, before: Doc, label: &str) {
        let size = (before.w, before.h);
        if (self.doc.w, self.doc.h) == size && self.doc.layers == before.layers {
            return;
        }
        self.hist.push(before, label);
        self.touch();
        self.resized(size);
    }

    /// The canvas was `was` large: with another size now, a selection or a crop frame made on it no longer fits.
    fn resized(&mut self, was: (u32, u32)) {
        if (self.doc.w, self.doc.h) != was {
            self.selection = None;
            if self.crop.is_some() {
                self.start_crop();
            }
        }
    }

    fn clean_sel(&mut self) {
        let doc = &self.doc;
        self.sel.retain(|id| doc.find(*id).is_some());
    }

    pub fn primary(&self) -> Option<&Layer> {
        self.sel.first().and_then(|id| self.doc.find(*id))
    }

    /// The brush and the eraser paint the chosen layer's mask now.
    pub fn on_mask(&self) -> bool {
        self.mask_paint && self.primary().is_some_and(|l| l.mask.is_some())
    }

    pub fn undo(&mut self, cx: &mut Cx) {
        // (the start page: the document left is no longer there to change)
        if !self.editing {
            return;
        }
        self.end_field();
        let size = (self.doc.w, self.doc.h);
        if let Some(l) = self.hist.undo(&mut self.doc) {
            self.ver += 1;
            self.dirty = true;
            self.clean_sel();
            self.resized(size);
            self.note(format!("undo {l}"));
            cx.repaint();
        }
    }

    pub fn redo(&mut self, cx: &mut Cx) {
        if !self.editing {
            return;
        }
        self.end_field();
        let size = (self.doc.w, self.doc.h);
        if let Some(l) = self.hist.redo(&mut self.doc) {
            self.ver += 1;
            self.dirty = true;
            self.clean_sel();
            self.resized(size);
            self.note(format!("redo {l}"));
            cx.repaint();
        }
    }

    /// Opens a document in the editor.
    pub fn start(&mut self, doc: Doc, name: String, path: Option<PathBuf>) {
        self.keeper.forget();
        self.renderer.forget();
        self.doc = doc;
        self.doc_no += 1;
        self.name = name;
        self.path = path;
        self.dirty = false;
        self.hist.clear();
        self.sel.clear();
        self.selection = None;
        self.crop = None;
        if self.tool == Tool::Crop {
            // (its frame was on the document left)
            self.tool = Tool::Move;
        }
        self.clone_src = None;
        self.editing = true;
        self.fit_on_next = true;
        self.frame = None;
        self.thumbs.clear();
        self.looks = None;
        self.ver += 1;
        self.tab = Tab::Layer;
        self.panel_scroll = 0.0;
        self.layers_scroll = 0.0;
        // the top layer that can be edited is selected
        if let Some(l) = self.doc.layers.iter().rev().find(|l| !l.locked) {
            self.sel = vec![l.id];
        }
        let title = format!("{} — Plume Create", self.name);
        self.win.set_title(&title);
    }

    pub fn new_design(&mut self, w: u32, h: u32, name: &str) {
        let doc = templates::blank(w, h, tr("Background"));
        self.start(doc, name.to_string(), None);
        self.tool = Tool::Move;
    }

    pub fn start_template(&mut self, key: &str) -> bool {
        let r = &self.renderer;
        let measure = |t: &TextL, w: f32| r.measure(t, w);
        let Some(doc) = templates::template(key, crate::i18n::french(), &measure) else { return false };
        let name = templates::TEMPLATES.iter().find(|t| t.key == key).map(|t| tr(t.name)).unwrap_or("Design");
        self.start(doc, name.to_string(), None);
        self.tool = Tool::Move;
        true
    }

    /// Opens a photo (a new document its size) or a project.
    pub fn open_path(&mut self, p: &Path, cx: &mut Cx) -> bool {
        let ext = wic::ext(p);
        if ext == project::EXT {
            match project::load(p) {
                Ok((doc, mended)) => {
                    let name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    self.start(doc, name, Some(p.to_path_buf()));
                    if mended.smaller {
                        self.say_smaller(cx);
                    }
                    if mended.numbers > 0 {
                        // an older project with empty numbers: they took their default, the rest is as saved
                        self.dirty = true;
                        self.say(
                            fill(
                                tr("Opened. Values that could not be read were set back to their default: {a}. Nothing else was lost."),
                                &[&mended.numbers.to_string()],
                            ),
                            cx,
                        );
                    }
                    self.set.add_recent(p.to_path_buf());
                    self.set.save();
                    cx.repaint();
                    true
                }
                Err(e) => {
                    self.say(fill(tr("Could not open this project: {a}"), &[&e]), cx);
                    false
                }
            }
        } else {
            match wic::open(p) {
                Ok(img) => {
                    let name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    self.start_picture(img, name);
                    self.set.add_recent(p.to_path_buf());
                    self.set.save();
                    cx.repaint();
                    true
                }
                Err(e) => {
                    let msg = if e == "no codec" { tr("Windows has no codec for this format").to_string() } else { e };
                    self.say(fill(tr("Could not open this picture: {a}"), &[&msg]), cx);
                    false
                }
            }
        }
    }

    /// A project opened with a canvas brought down to the largest one: still to be saved so.
    fn say_smaller(&mut self, cx: &mut Cx) {
        self.dirty = true;
        self.say_cropped(cx);
    }

    fn say_cropped(&mut self, cx: &mut Cx) {
        self.say(fill(tr("Cropped to {a} × {b}"), &[&self.doc.w.to_string(), &self.doc.h.to_string()]), cx);
    }

    /// A new document the size of a picture, the picture as its one layer.
    pub fn start_picture(&mut self, img: Img, name: String) {
        let (w, h) = (img.w, img.h);
        let mut doc = Doc::new(w, h);
        let id = doc.id();
        doc.layers.push(Layer::new(
            id,
            name.clone(),
            Xf::new(w as f32 / 2.0, h as f32 / 2.0, w as f32, h as f32),
            Kind::Image(ImageL { px: Arc::new(img), key: 0 }),
        ));
        self.start(doc, name, None);
    }

    /// Puts a photo as a new layer, fitted in the canvas.
    pub fn place_path(&mut self, p: &Path, cx: &mut Cx) -> bool {
        self.place_paths(&[p], None, cx) > 0
    }

    /// Puts the files picked in as new layers.
    fn place_files(&mut self, files: &[PathBuf], cx: &mut Cx) {
        let paths: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
        self.place_paths(&paths, None, cx);
    }

    /// Puts photos in as new layers (one undo step), each fitted in the canvas and centred on `at` (a point of the
    /// document) or on the canvas. Returns how many went in; a picture that cannot be opened is said.
    pub fn place_paths(&mut self, paths: &[&Path], at: Option<(f32, f32)>, cx: &mut Cx) -> usize {
        let mut pictures = vec![];
        for p in paths {
            match wic::open(p) {
                Ok(img) => pictures.push((p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), img)),
                Err(e) => {
                    let msg = if e == "no codec" { tr("Windows has no codec for this format").to_string() } else { e };
                    self.say(fill(tr("Could not open this picture: {a}"), &[&msg]), cx);
                }
            }
        }
        self.place_images(pictures, at, true, cx)
    }

    /// Puts pictures in as new layers (one undo step), centred on `at` (a point of the document) or on the canvas;
    /// `fit`: brought down to fit in the canvas (else at their own size). Returns how many went in.
    pub fn place_images(&mut self, pictures: Vec<(String, Img)>, at: Option<(f32, f32)>, fit: bool, cx: &mut Cx) -> usize {
        if pictures.is_empty() {
            return 0;
        }
        let (dw, dh) = (self.doc.w as f32, self.doc.h as f32);
        let (cx0, cy0) = at.unwrap_or((dw / 2.0, dh / 2.0));
        // several at once: each a little lower and to the right of the one before
        let step = (dw.min(dh) / 40.0).round();
        let mut ids = vec![];
        let n = pictures.len();
        self.change("place", |d| {
            for (i, (name, img)) in pictures.into_iter().enumerate() {
                let k = if fit { (dw * 0.8 / img.w as f32).min(dh * 0.8 / img.h as f32).min(1.0) } else { 1.0 };
                let (w, h) = (img.w as f32 * k, img.h as f32 * k);
                let id = d.id();
                let off = i as f32 * step;
                let mut l = Layer::new(id, name, Xf::new(cx0 + off, cy0 + off, w, h), Kind::Image(ImageL { px: Arc::new(img), key: 0 }));
                let (dx, dy) = ops::sharp([&l], 0.0, 0.0);
                l.translate(dx, dy);
                d.layers.push(l);
                ids.push(id);
            }
        });
        self.sel = ids;
        cx.repaint();
        n
    }

    // ----- the clipboard -----

    /// The selected layers (a selected group takes its children), in their order, shown even if hidden.
    fn picked_layers(&self) -> Vec<Layer> {
        let inside_picked = |id: Id| {
            let mut g = self.doc.group_of(id);
            while let Some(gid) = g {
                if self.sel.contains(&gid) {
                    return true;
                }
                g = self.doc.group_of(gid);
            }
            false
        };
        self.doc
            .all()
            .into_iter()
            .filter(|l| self.sel.contains(&l.id) && !inside_picked(l.id))
            .map(|l| {
                let mut c = l.clone();
                c.visible = true;
                c
            })
            .collect()
    }

    /// Copy (Ctrl+C): a picture of the selected layers as they look on their own, else of the whole document;
    /// within the selection when there is one, else within the layers' bounds; never beyond the canvas.
    pub fn copy(&mut self, cx: &mut Cx) -> bool {
        self.end_field();
        let picked = self.picked_layers();
        let (w, h) = (self.doc.w as f32, self.doc.h as f32);
        let bounds = match &self.selection {
            Some(s) => Some(s.bounds()),
            None if picked.is_empty() => Some((0.0, 0.0, w, h)),
            None => picked.iter().filter_map(|l| l.bounds()).reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))),
        };
        let r = bounds.map_or(IRect::default(), |(x0, y0, x1, y1)| IRect::covering(x0.max(0.0), y0.max(0.0), x1.min(w), y1.min(h)));
        if r.is_empty() {
            self.say(tr("Nothing to copy"), cx);
            return false;
        }
        let d =
            Doc { w: self.doc.w, h: self.doc.h, layers: if picked.is_empty() { self.doc.layers.clone() } else { picked.clone() }, next_id: self.doc.next_id };
        let mut buf = self.renderer.render(&d, 1.0, r);
        if let Some(s) = &self.selection {
            let rw = r.w as usize;
            for (i, p) in buf.px.iter_mut().enumerate() {
                let k = s.at((r.x + (i % rw) as i32) as f32 + 0.5, (r.y + (i / rw) as i32) as f32 + 0.5);
                *p = [p[0] * k, p[1] * k, p[2] * k, p[3] * k];
            }
        }
        let mut img = buf.to_img();
        let mut origin = (r.x as f32, r.y as f32);
        if self.selection.is_none() && !picked.is_empty() {
            // layers: their own pixels, without an empty border
            let Some((x0, y0, x1, y1)) = img.opaque_bounds() else {
                self.say(tr("Nothing to copy"), cx);
                return false;
            };
            img = img.crop(x0, y0, x1 - x0, y1 - y0);
            origin = (origin.0 + x0 as f32, origin.1 + y0 as f32);
        }
        match crate::clip::copy(self.win.hwnd, &img) {
            Some(seq) => {
                let layers = if self.selection.is_none() { picked } else { vec![] };
                self.own_clip = Some(OwnClip { seq, layers, origin });
                self.note(format!("copied {}x{}", img.w, img.h));
                true
            }
            None => {
                self.say(tr("Could not use the clipboard"), cx);
                false
            }
        }
    }

    /// Cut (Ctrl+X): copy, then what Delete does. With a selection, the part copied is what goes: only pixels can go
    /// so, a text, a shape or a group stays whole (nothing is copied either).
    pub fn cut(&mut self, cx: &mut Cx) {
        if self.selection.is_none() {
            if self.copy(cx) {
                self.act(Act::Delete, cx);
            }
            return;
        }
        let photo = |id: &Id| self.doc.find(*id).is_some_and(|l| matches!(l.kind, Kind::Image(_)) && !l.locked);
        if self.sel.is_empty() || !self.sel.iter().all(photo) {
            self.say(tr("Select a photo layer first"), cx);
            return;
        }
        if self.copy(cx) {
            self.clear_selected(&self.sel.clone());
        }
    }

    /// Paste (Ctrl+V): layers copied in Plume Create come back as they were (a little aside when the originals are
    /// still in place); a picture goes in as a new layer (on the start page: a new document); files copied in File
    /// Explorer go in as if dropped.
    pub fn paste(&mut self, cx: &mut Cx) {
        self.end_field();
        cx.repaint();
        let own = self.own_clip.as_ref().filter(|o| o.seq == crate::clip::sequence());
        if self.editing
            && let Some(o) = own
            && !o.layers.is_empty()
        {
            let copied = o.layers.clone();
            self.paste_layers(copied);
            return;
        }
        let origin = own.map(|o| o.origin);
        let Some(got) = crate::clip::paste(self.win.hwnd, wic::MAX_SIDE) else {
            self.say(tr("Could not use the clipboard"), cx);
            return;
        };
        match got {
            crate::clip::Pasted::Picture(img) => {
                if !self.editing {
                    self.start_picture(img, tr("Pasted picture").to_string());
                    // (it is in no file: leaving it asks first)
                    self.dirty = true;
                    return;
                }
                let name = tr("Pasted picture").to_string();
                // a part copied here goes back where it was (if that is on this canvas), anything else in the middle
                let back = origin
                    .map(|(x, y)| (x + img.w as f32 / 2.0, y + img.h as f32 / 2.0))
                    .filter(|(x, y)| (0.0..=self.doc.w as f32).contains(x) && (0.0..=self.doc.h as f32).contains(y));
                let fit = back.is_none();
                self.place_images(vec![(name, img)], back, fit, cx);
            }
            crate::clip::Pasted::Files(list) => self.dropped(list, None, cx),
            crate::clip::Pasted::Nothing => self.say(tr("The clipboard holds no picture"), cx),
        }
    }

    /// Copies of layers on top (one undo step), selected; a little aside when the originals are still there at the
    /// same place, in the middle when their place is not on this canvas.
    fn paste_layers(&mut self, mut copied: Vec<Layer>) {
        let doc = &self.doc;
        let still = copied.iter().all(|l| doc.find(l.id).is_some_and(|o| o.bounds() == l.bounds()));
        let off = if still { (self.doc.w.min(self.doc.h) as f32 / 40.0).round() } else { 0.0 };
        for l in &mut copied {
            l.translate(off, off);
        }
        ops::onto_canvas(&mut copied, self.doc.w, self.doc.h);
        let mut ids = vec![];
        self.change("paste", |d| {
            for mut l in copied {
                ops::renumber(&mut l, d);
                ids.push(l.id);
                d.layers.push(l);
            }
        });
        self.sel = ids;
    }

    /// Files dropped from File Explorer (`at`: where they fell in the window). A project opens; pictures open as a
    /// new document on the start page, and go in as layers in the editor, centred where they fell on the canvas.
    pub fn dropped(&mut self, files: Vec<PathBuf>, at: Option<Pt>, cx: &mut Cx) {
        self.note(format!("dropped {} file(s)", files.len()));
        cx.repaint();
        // a dialog waits for an answer: it keeps the window to itself
        if self.dialog.is_some() {
            return;
        }
        if self.popup.is_some() {
            self.close_popup();
        }
        let project = files.iter().find(|p| wic::ext(p) == project::EXT);
        let pictures: Vec<&Path> = files.iter().filter(|p| wic::is_picture(p)).map(PathBuf::as_path).collect();
        if project.is_none() && pictures.is_empty() {
            self.say(tr("Drop pictures or a Plume Create project here"), cx);
            return;
        }
        let mut rest = &pictures[..];
        let mut place_at = None;
        if let Some(p) = project {
            // the project takes the place of the document: changes not saved are asked about first
            if self.ask_unsaved(Then::Files(files.clone()), cx) {
                return;
            }
            if !self.open_path(p, cx) {
                return;
            }
        } else if !self.editing {
            // the first picture that opens is the document, the others go in it
            let Some(k) = pictures.iter().position(|p| self.open_path(p, cx)) else { return };
            rest = &pictures[k + 1..];
        } else if let Some(p) = at
            && self.stage().contains(p)
        {
            let (x, y) = self.to_doc(p);
            if (0.0..=self.doc.w as f32).contains(&x) && (0.0..=self.doc.h as f32).contains(&y) {
                place_at = Some((x, y));
            }
        }
        if !rest.is_empty() {
            self.end_field();
            self.place_paths(rest, place_at, cx);
        }
    }

    pub fn save(&mut self, as_new: bool, cx: &mut Cx) {
        // (on the start page there is no document: the one left, its changes perhaps dropped, must not go over its file)
        if !self.editing {
            return;
        }
        self.end_field();
        if !as_new && self.saving.as_ref().is_some_and(|s| (s.doc, s.ver) == (self.doc_no, self.ver)) {
            // (Ctrl+S again: it is being written)
            return;
        }
        let path = match (&self.path, as_new) {
            (Some(p), false) => Some(p.clone()),
            _ => plume_ui::dialogs::save_as(
                self.win.hwnd,
                tr("Save the project"),
                &format!("{}.{}", self.name, project::EXT),
                project::EXT,
                &[(tr("Plume Create project"), "*.plumecreate")],
            ),
        };
        let Some(path) = path else { return };
        let path = if wic::ext(&path) == project::EXT { path } else { path.with_extension(project::EXT) };
        // one at a time
        self.saved(cx);
        let (tx, done) = std::sync::mpsc::channel();
        let (doc, to, s) = (self.doc.clone(), path.clone(), self.win.sender());
        std::thread::spawn(move || {
            let _ = tx.send(project::save(&doc, &to));
            s.send(|h, cx| {
                // (unless another one is being written by now: it says so itself)
                if let Some(app) = with_app(h)
                    && let Some(r) = app.saving.as_ref().and_then(|s| s.done.try_recv().ok())
                {
                    app.written(r, cx);
                }
            });
        });
        let quick = done.recv_timeout(std::time::Duration::from_millis(150));
        self.saving = Some(Saving { path, doc: self.doc_no, ver: self.ver, then: None, done });
        match quick {
            Ok(r) => self.written(r, cx),
            // a large one: one can go on meanwhile
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => self.say(tr("Saving…"), cx),
            Err(_) => self.saved(cx),
        }
    }

    /// Waits for the project being written, if there is one.
    pub fn saved(&mut self, cx: &mut Cx) {
        if let Some(s) = &self.saving {
            let r = s.done.recv().unwrap_or_else(|e| Err(e.to_string()));
            self.written(r, cx);
        }
    }

    /// The project is written, or could not be.
    fn written(&mut self, r: Result<(), String>, cx: &mut Cx) {
        let Some(s) = self.saving.take() else { return };
        // (another document may be there since)
        let here = s.doc == self.doc_no;
        match r {
            Ok(()) => {
                if here {
                    self.name = s.path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
                    self.path = Some(s.path.clone());
                    // (changed meanwhile: that is still to be saved)
                    if s.ver == self.ver {
                        self.dirty = false;
                        self.keeper.forget();
                    }
                    if self.editing {
                        self.win.set_title(&format!("{} — Plume Create", self.name));
                    }
                }
                self.set.add_recent(s.path);
                self.set.save();
                self.say(tr("Project saved"), cx);
            }
            Err(e) => self.say(fill(tr("Could not save: {a}"), &[&e]), cx),
        }
        // on with what was asked, or the question again when something is still not saved
        if let Some(then) = s.then
            && here
            && !self.ask_unsaved(then.clone(), cx)
        {
            self.go_on(then, cx);
        }
    }

    /// Before what would leave the document (closing, the start page, opening another): when it has changes not
    /// saved, the question is asked and true returned; `then` is done once it is answered.
    pub fn ask_unsaved(&mut self, then: Then, cx: &mut Cx) -> bool {
        if !self.editing || self.closing {
            return false;
        }
        // (what the mouse is still doing, a name or a value still being typed, are changes too)
        if self.drag.is_some() {
            self.canvas_up(plume_ui::Mods::default(), cx);
        }
        self.take_field(cx);
        // (what is being written may be all there is to save; what is asked now comes before what was then)
        if let Some(s) = &mut self.saving {
            s.then = None;
        }
        self.saved(cx);
        if !self.dirty {
            return false;
        }
        self.popup = None;
        self.dialog = Some(Dialog::Unsaved(then));
        true
    }

    /// The window is about to close (WM_CLOSE): with changes not saved, it stays and asks first (true).
    pub fn ask_close(&mut self, cx: &mut Cx) -> bool {
        let asked = self.ask_unsaved(Then::Close, cx);
        if asked {
            // (a window closed from the taskbar may be minimized: the question must be seen)
            if std::env::var_os("PLUME_CREATE_NOACTIVATE").is_none() {
                self.win.bring_to_front();
            }
            cx.repaint();
        }
        asked
    }

    /// Windows is about to stop the app (WM_QUERYENDSESSION: signing out, restarting, an update): with changes not
    /// saved, a copy is written at once and the question asked; true: Windows waits for the answer.
    pub fn ask_end_session(&mut self, cx: &mut Cx) -> bool {
        if !self.ask_close(cx) {
            return false;
        }
        self.keeper.keep(&self.doc, self.ver, &self.name, self.path.as_deref());
        let why = fill(tr("{a} has changes that are not saved yet."), &[&self.name]);
        unsafe {
            let _ = windows::Win32::System::Shutdown::ShutdownBlockReasonCreate(self.win.hwnd, &windows::core::HSTRING::from(why));
        }
        true
    }

    /// The question is answered: nothing holds Windows back any more.
    fn unblock(&self) {
        unsafe {
            let _ = windows::Win32::System::Shutdown::ShutdownBlockReasonDestroy(self.win.hwnd);
        }
    }

    /// The minute has passed: a copy of the document if it has changes not saved. In the middle of a gesture, or with
    /// the copy before or the project itself still being written, tried again soon.
    pub fn keep_copy(&mut self) {
        let free = self.drag.is_none() && self.saving.is_none();
        let done = !(self.editing && self.dirty) || free && self.keeper.keep(&self.doc, self.ver, &self.name, self.path.as_deref());
        self.win.timer(KEEP_TIMER, Some(if done { KEEP_EVERY } else { 3000 }));
    }

    /// Opens the copy `i` of a design that was not saved: it comes back as it was, still to be saved.
    fn open_copy(&mut self, i: usize, cx: &mut Cx) {
        let Some(copy) = self.kept.get(i).cloned() else { return };
        match project::load(&copy.file) {
            Ok((doc, mended)) => {
                self.kept.remove(i);
                self.dialog = None;
                let name = if copy.note.name.is_empty() { tr("Untitled").to_string() } else { copy.note.name.clone() };
                self.start(doc, name, copy.home());
                self.dirty = true;
                self.keeper.adopt(copy.file, self.ver);
                if mended.smaller {
                    self.say_smaller(cx);
                }
            }
            Err(e) => self.say(fill(tr("Could not open this project: {a}"), &[&e]), cx),
        }
    }

    /// What was asked for before the question about unsaved changes.
    fn go_on(&mut self, then: Then, cx: &mut Cx) {
        self.unblock();
        match then {
            Then::Close => {
                self.closing = true;
                self.win.close();
            }
            Then::Home => self.act(Act::Home, cx),
            Then::Open => self.act(Act::Open, cx),
            Then::Files(files) => self.dropped(files, None, cx),
        }
    }

    pub fn export_dialog(&mut self) {
        self.end_field();
        self.dialog = Some(Dialog::Export { format: self.set.export_format, w: self.doc.w, h: self.doc.h, quality: self.set.export_quality });
    }

    /// Draws the document and writes it now, on this thread (tests).
    #[cfg(feature = "test-hook")]
    pub fn export_to(&mut self, path: &Path, format: Format, w: u32, quality: u32) -> Result<PathBuf, String> {
        write_picture(&self.renderer, &self.doc, path, format, w, quality)
    }

    pub fn export_now(&mut self, cx: &mut Cx) {
        let Some(Dialog::Export { format, w, quality, .. }) = self.dialog.clone() else { return };
        self.set.export_format = format;
        self.set.export_quality = quality;
        self.set.save();
        let kinds = [(
            format.label(),
            match format {
                Format::Png => "*.png",
                Format::Jpeg => "*.jpg",
                Format::Webp => "*.webp",
            },
        )];
        let Some(path) = plume_ui::dialogs::save_as(self.win.hwnd, tr("Export"), &format!("{}.{}", self.name, format.ext()), format.ext(), &kinds) else {
            return;
        };
        self.dialog = None;
        // away from the window: a large picture takes seconds, and one can go on working on the design
        self.say(tr("Exporting…"), cx);
        let doc = self.doc.clone();
        let s = self.win.sender();
        self.exports.retain(|j| !j.is_finished());
        self.exports.push(std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            // the PC does not fall asleep meanwhile
            let _awake = plume_ui::awake::pc("Plume Create");
            let t = Instant::now();
            let r = write_picture(&Renderer::new(text_raster()), &doc, &path, format, w, quality);
            s.send(move |h, cx| {
                let Some(app) = with_app(h) else { return };
                app.note(format!("export in {} ms", t.elapsed().as_millis()));
                match r {
                    Ok(p) => {
                        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        app.say(fill(tr("Exported: {a}"), &[&name]), cx);
                    }
                    Err(e) => app.say(fill(tr("Could not export: {a}"), &[&e]), cx),
                }
            });
        }));
    }

    // ----- layers -----

    /// The image layer painting goes to: the selected one, else a new transparent layer the size of the canvas
    /// (`step`: as an undo step of its own; else part of the change that follows, a stroke).
    pub fn paint_layer(&mut self, step: bool) -> Id {
        if let Some(l) = self.primary()
            && matches!(l.kind, Kind::Image(_))
            && !l.locked
        {
            return l.id;
        }
        let (w, h) = (self.doc.w, self.doc.h);
        let mut nid = 0;
        let above = self.sel.first().copied();
        let add = |d: &mut Doc| {
            let nid = d.id();
            let l = Layer::new(
                nid,
                tr("Painting"),
                Xf::new(w as f32 / 2.0, h as f32 / 2.0, w as f32, h as f32),
                Kind::Image(ImageL { px: Arc::new(Img::new(w, h)), key: 0 }),
            );
            insert_above(d, above, l);
            nid
        };
        if step {
            self.change("new paint layer", |d| nid = add(d));
        } else {
            nid = add(&mut self.doc);
            self.ver += 1;
        }
        self.sel = vec![nid];
        nid
    }

    pub fn add_text_at(&mut self, x: f32, y: f32, text: &str) -> Id {
        let size = (self.doc.h.min(self.doc.w) as f32 / 12.0).round().max(12.0);
        let t = TextL { text: text.into(), size, color: self.colour, weight: 700, align: TextAlign::Left, ..TextL::default() };
        let w = (self.doc.w as f32 * 0.7).max(size * 4.0);
        let h = self.renderer.measure(&t, w);
        let mut nid = 0;
        let above = self.sel.first().copied();
        let name = text.lines().next().unwrap_or("").chars().take(24).collect::<String>();
        self.change("add text", |d| {
            nid = d.id();
            insert_above(d, above, Layer::new(nid, name, Xf::new(x + w / 2.0, y + h / 2.0, w, h), Kind::Text(t)));
        });
        self.sel = vec![nid];
        nid
    }

    pub fn add_shape(&mut self, kind: ShapeKind, x: f32, y: f32, w: f32, h: f32) -> Id {
        let sh = match kind {
            ShapeKind::Line | ShapeKind::Arrow => {
                ShapeL { kind, fill: None, stroke: Some(self.colour), stroke_w: (self.doc.w.min(self.doc.h) as f32 / 120.0).max(2.0).round(), radius: 0.0 }
            }
            _ => ShapeL {
                kind,
                fill: Some(Paint::Solid(self.colour)),
                stroke: None,
                stroke_w: (self.doc.w.min(self.doc.h) as f32 / 160.0).max(2.0).round(),
                radius: 0.0,
            },
        };
        let name = match kind {
            ShapeKind::Rect => tr("Rectangle"),
            ShapeKind::Ellipse => tr("Ellipse"),
            ShapeKind::Line => tr("Line"),
            ShapeKind::Arrow => tr("Arrow"),
        };
        let mut nid = 0;
        let above = self.sel.first().copied();
        self.change("add shape", |d| {
            nid = d.id();
            insert_above(d, above, Layer::new(nid, name, Xf::new(x + w / 2.0, y + h / 2.0, w, h), Kind::Shape(sh)));
        });
        self.sel = vec![nid];
        nid
    }

    /// The height of a text layer follows its words (the top edge stays).
    pub fn refit_text(&mut self, id: Id) {
        let Some(l) = self.doc.find(id) else { return };
        let Kind::Text(t) = &l.kind else { return };
        let h = self.renderer.measure(t, l.xf.w).max(1.0);
        let m = l.xf.to_doc();
        let (cx, cy) = m.apply(l.xf.w / 2.0, h / 2.0);
        if let Some(l) = self.doc.find_mut(id) {
            l.xf.h = h;
            l.xf.cx = cx;
            l.xf.cy = cy;
        }
    }

    pub fn act(&mut self, a: Act, cx: &mut Cx) {
        self.note(format!("act {a:?}"));
        cx.repaint();
        match a {
            Act::Pipette => self.pipette = !self.pipette,
            Act::Home => {
                if self.ask_unsaved(Then::Home, cx) {
                    return;
                }
                self.end_field();
                self.keeper.forget();
                self.renderer.forget();
                self.editing = false;
                self.popup = None;
                self.dialog = None;
                self.win.set_title("Plume Create");
            }
            Act::Open => {
                if self.ask_unsaved(Then::Open, cx) {
                    return;
                }
                let files = plume_ui::dialogs::pick_files(self.win.hwnd, tr("Open a photo or a project"));
                // several: the first is the document, the others go in it (as when they are dropped)
                if let Some((first, rest)) = files.split_first()
                    && self.open_path(first, cx)
                {
                    self.place_files(rest, cx);
                }
            }
            Act::Place => {
                let files = plume_ui::dialogs::pick_files(self.win.hwnd, tr("Place a photo"));
                self.place_files(&files, cx);
            }
            Act::Save => self.save(false, cx),
            Act::SaveAs => self.save(true, cx),
            Act::Export => self.export_dialog(),
            Act::ExportNow => self.export_now(cx),
            Act::Undo => self.undo(cx),
            Act::Redo => self.redo(cx),
            Act::AddText => {
                let (x, y) = (self.doc.w as f32 * 0.15, self.doc.h as f32 * 0.4);
                let id = self.add_text_at(x, y, tr("Your text"));
                self.tab = Tab::Layer;
                self.open_field(Field::LayerText(id), cx);
            }
            Act::AddShape => {
                let s = self.doc.w.min(self.doc.h) as f32 * 0.4;
                let (x, y) = ((self.doc.w as f32 - s) / 2.0, (self.doc.h as f32 - s) / 2.0);
                let k = if matches!(self.new_shape, ShapeKind::Line | ShapeKind::Arrow) { ShapeKind::Rect } else { self.new_shape };
                self.add_shape(k, x, y, s, s);
            }
            Act::Duplicate => {
                let ids = self.sel.clone();
                let off = (self.doc.w.min(self.doc.h) as f32 / 40.0).round();
                let mut news = vec![];
                self.change("duplicate", |d| {
                    for id in ids {
                        if let Some(n) = ops::duplicate(d, id, off) {
                            news.push(n);
                        }
                    }
                });
                if !news.is_empty() {
                    self.sel = news;
                }
            }
            Act::Delete => {
                if self.selection.is_some() && self.primary().is_some_and(|l| matches!(l.kind, Kind::Image(_))) {
                    self.act(Act::ClearSel, cx);
                    return;
                }
                let ids: Vec<Id> = self.sel.iter().copied().filter(|id| self.doc.find(*id).is_some_and(|l| !l.locked)).collect();
                if ids.is_empty() {
                    return;
                }
                self.change("delete", |d| {
                    for id in &ids {
                        d.remove(*id);
                    }
                });
                self.sel.clear();
            }
            Act::Group => {
                let ids = self.sel.clone();
                if ids.is_empty() {
                    return;
                }
                // tried on a copy: refused, nothing changes (no undo step, not marked changed)
                let mut d = self.doc.clone();
                match ops::group(&mut d, &ids, tr("Group")) {
                    Some(g) => {
                        self.change("group", |doc| *doc = d);
                        self.sel = vec![g];
                    }
                    None => self.say(tr("Layers in different groups cannot be grouped"), cx),
                }
            }
            Act::Ungroup => {
                let Some(id) = self.sel.first().copied() else { return };
                if !self.doc.find(id).is_some_and(|l| l.is_group()) {
                    return;
                }
                let mut out = vec![];
                self.change("ungroup", |d| out = ops::ungroup(d, id));
                self.sel = out;
            }
            Act::MaskAdd | Act::SelToMask => {
                let Some(l) = self.primary() else { return };
                // (from the selection: it takes the place of the mask there is, as one step)
                let replace = a == Act::SelToMask && self.selection.is_some();
                if l.is_group() || l.mask.is_some() && !replace {
                    return;
                }
                let (mw, mh) = mask_size(l);
                let id = l.id;
                let from_sel = self.selection.as_ref().map(|s| (s.clone(), l.xf));
                self.change("add mask", |d| {
                    if let Some(l) = d.find_mut(id) {
                        let g = match from_sel {
                            Some((s, xf)) => mask_from_selection(&s, &xf, mw, mh),
                            None => crate::engine::img::Gray::new(mw, mh, 255),
                        };
                        l.mask = Some(crate::engine::doc::Mask { px: Arc::new(g), key: 0, on: true });
                    }
                });
            }
            Act::MaskDelete => {
                let Some(id) = self.sel.first().copied() else { return };
                self.change("delete mask", |d| {
                    if let Some(l) = d.find_mut(id) {
                        l.mask = None;
                    }
                });
            }
            Act::MaskInvert => {
                let Some(id) = self.sel.first().copied() else { return };
                self.change("invert mask", |d| {
                    if let Some(l) = d.find_mut(id)
                        && let Some(m) = &mut l.mask
                    {
                        let g = Arc::make_mut(&mut m.px);
                        for v in &mut g.data {
                            *v = 255 - *v;
                        }
                    }
                });
            }
            Act::MaskPaint => {
                self.mask_paint = true;
                // (a new mask shows everything: there is only something to hide)
                if !matches!(self.tool, Tool::Brush | Tool::Eraser) {
                    self.set_tool(Tool::Eraser);
                }
            }
            Act::RemoveBg => self.remove_background(cx),
            Act::Align(to) => {
                let ids = self.sel.clone();
                self.change("align", |d| ops::align(d, &ids, to));
            }
            Act::Distribute(h) => {
                let ids = self.sel.clone();
                self.change("distribute", |d| ops::distribute(d, &ids, h));
            }
            Act::FlipH | Act::FlipV => {
                let ids = self.sel.clone();
                let hz = a == Act::FlipH;
                self.change("flip", |d| {
                    for id in ids {
                        if let Some(l) = d.find_mut(id).filter(|l| !l.locked) {
                            flip(l, hz);
                        }
                    }
                });
            }
            Act::CropApply => self.apply_crop(cx),
            Act::CropCancel => {
                self.crop = None;
                self.tool = Tool::Move;
            }
            Act::Turn(right) => {
                let size = (self.doc.w as f32, self.doc.h as f32);
                let mut crop = self.crop;
                self.change("turn", |d| ops::quarter_turn(d, right));
                self.selection = None;
                self.clone_src = None;
                // a crop frame turns with the picture
                if let Some(c) = &mut crop {
                    c.quarter_turn(size.0, size.1, right);
                }
                self.crop = crop;
                self.fit_on_next = true;
            }
            Act::Deselect => self.selection = None,
            Act::SelectAll => {
                self.selection =
                    Some(Selection::new(crate::engine::select::SelShape::Rect(0.0, 0.0, self.doc.w as f32, self.doc.h as f32), self.doc.w, self.doc.h));
            }
            Act::InvertSel => {
                if let Some(s) = &mut self.selection {
                    s.invert = !s.invert;
                }
            }
            Act::FillSel | Act::ClearSel => self.fill_selection(a == Act::FillSel, cx),
            Act::SelToLayer => self.selection_to_layer(cx),
            Act::CropToSel => {
                let Some(s) = &self.selection else { return };
                let (x0, y0, x1, y1) = s.bounds();
                if x1 - x0 < 1.0 || y1 - y0 < 1.0 {
                    return;
                }
                self.change("crop", |d| ops::crop(d, (x0 + x1) / 2.0, (y0 + y1) / 2.0, x1 - x0, y1 - y0, 0.0));
                self.selection = None;
                self.fit_on_next = true;
            }
            Act::ResetAdjust => {
                let ids = self.sel.clone();
                self.change("reset adjustments", |d| {
                    for id in ids {
                        if let Some(l) = d.find_mut(id) {
                            let (look, amount) = (l.adj.look, l.adj.look_amount);
                            l.adj = Adjust { look, look_amount: amount, ..Adjust::default() };
                        }
                    }
                });
            }
            Act::Shortcuts => self.dialog = Some(Dialog::Shortcuts),
            Act::Settings => self.dialog = Some(Dialog::Settings),
            Act::Theme(t) => {
                self.set.theme = t.into();
                self.set.save();
                self.apply_theme();
            }
            Act::Lang(l) => {
                self.set.lang = l.into();
                self.set.save();
                crate::i18n::set(l);
                self.tpl_bitmaps.clear();
            }
            Act::Fit => self.fit(),
            Act::Actual => self.zoom_to(1.0, None),
            Act::ZoomIn => self.zoom_to(self.view.zoom * 1.25, None),
            Act::ZoomOut => self.zoom_to(self.view.zoom / 1.25, None),
            Act::CanvasSize => self.dialog = Some(Dialog::Canvas { w: self.doc.w, h: self.doc.h }),
            Act::StartCustom => match self.dialog.clone() {
                Some(Dialog::Custom { w, h }) => {
                    self.set.custom_w = w;
                    self.set.custom_h = h;
                    self.set.save();
                    self.dialog = None;
                    self.new_design(w, h, tr("Design"));
                }
                Some(Dialog::Canvas { w, h }) => {
                    self.dialog = None;
                    self.change("canvas size", |d| ops::resize_canvas(d, w, h));
                    self.fit_on_next = true;
                }
                _ => {}
            },
            Act::CloseDialog => {
                self.end_field();
                if matches!(self.dialog.take(), Some(Dialog::Unsaved(_))) {
                    self.unblock();
                }
            }
            Act::SwapColours => std::mem::swap(&mut self.colour, &mut self.colour2),
            Act::Copy => {
                if self.copy(cx) {
                    self.say(tr("Copied"), cx);
                }
            }
            Act::Paste => self.paste(cx),
            Act::SaveAndGo => {
                let Some(Dialog::Unsaved(then)) = self.dialog.clone() else { return };
                self.save(false, cx);
                // still being written: on with it afterwards
                if let Some(s) = &mut self.saving {
                    s.then = Some(then);
                    self.dialog = None;
                    return;
                }
                // saved (not cancelled, no error): on with what was asked
                if !self.dirty {
                    self.dialog = None;
                    self.go_on(then, cx);
                }
            }
            Act::Discard => {
                let Some(Dialog::Unsaved(then)) = self.dialog.take() else { return };
                let (dirty, ver) = (std::mem::take(&mut self.dirty), self.ver);
                // opening another: this one is only left, and its copy deleted, once the other is there (`start`)
                let opens = matches!(then, Then::Open | Then::Files(_));
                if !opens {
                    self.keeper.forget();
                }
                self.go_on(then, cx);
                if opens && self.ver == ver {
                    self.dirty = dirty;
                }
            }
            Act::CopyOpen => {
                if let Some(Dialog::Recover(i)) = self.dialog {
                    self.open_copy(i, cx);
                }
            }
            Act::CopyDelete => {
                if let Some(Dialog::Recover(i)) = self.dialog.take_if(|d| matches!(d, Dialog::Recover(_)))
                    && i < self.kept.len()
                {
                    self.kept.remove(i).delete();
                }
            }
            Act::ToTop | Act::ToBottom => {
                let Some(id) = self.sel.first().copied() else { return };
                let top = a == Act::ToTop;
                self.change("order", |d| {
                    if let Some((parent, _)) = d.parent_of(id) {
                        let n = d.list_mut(parent).map_or(0, |l| l.len());
                        ops::move_to(d, id, parent, if top { n } else { 0 });
                    }
                });
            }
        }
    }

    pub fn set_look(&mut self, look: Look) {
        let ids = self.sel.clone();
        if ids.is_empty() {
            return;
        }
        self.change("look", |d| {
            for id in ids {
                if let Some(l) = d.find_mut(id) {
                    l.adj.look = look;
                    if l.adj.look_amount <= 0.0 {
                        l.adj.look_amount = 1.0;
                    }
                }
            }
        });
    }

    pub fn remove_background(&mut self, cx: &mut Cx) {
        let Some(l) = self.primary() else {
            self.say(tr("Select a photo layer first"), cx);
            return;
        };
        let Some(img) = l.image().cloned() else {
            self.say(tr("Select a photo layer first"), cx);
            return;
        };
        let id = l.id;
        let t = Instant::now();
        let mask = crate::engine::cutout::remove_background(&img, self.cut_tol);
        self.note(format!("cutout {}x{} in {} ms", img.w, img.h, t.elapsed().as_millis()));
        // everything looks like the background: hiding the whole photo would not be an answer
        if mask.data.iter().all(|v| *v < 8) {
            self.say(tr("Nothing stands out from the background: the photo is unchanged. Try a lower tolerance."), cx);
            return;
        }
        self.change("remove background", |d| {
            if let Some(l) = d.find_mut(id) {
                l.mask = Some(crate::engine::doc::Mask { px: Arc::new(mask), key: 0, on: true });
            }
        });
        self.tool = Tool::Cutout;
        self.say(tr("Background removed: touch up with the brush (Erase / Restore)"), cx);
    }

    fn fill_selection(&mut self, fill_it: bool, cx: &mut Cx) {
        let Some(sel) = self.selection.clone() else { return };
        // (a locked photo keeps its pixels)
        if !fill_it {
            match self.primary().filter(|l| matches!(l.kind, Kind::Image(_)) && !l.locked).map(|l| l.id) {
                Some(id) => self.clear_selected(&[id]),
                None => self.say(tr("Select a photo layer first"), cx),
            }
            return;
        }
        let id = self.paint_layer(true);
        let colour = self.colour;
        self.change("fill selection", |d| fill_pixels(d, id, &sel, Some(colour)));
    }

    /// The selected part of these photos made see-through, as one undo step.
    fn clear_selected(&mut self, ids: &[Id]) {
        let Some(sel) = self.selection.clone() else { return };
        self.change("clear selection", |d| {
            for id in ids {
                fill_pixels(d, *id, &sel, None);
            }
        });
    }

    fn selection_to_layer(&mut self, cx: &mut Cx) {
        let Some(sel) = self.selection.clone() else { return };
        let Some(l) = self.primary().filter(|l| matches!(l.kind, Kind::Image(_))).cloned() else {
            self.say(tr("Select a photo layer first"), cx);
            return;
        };
        let Some(mut n) = selected_part(&l, &sel) else { return };
        let mut nid = 0;
        self.change("layer from selection", |d| {
            nid = d.id();
            n.id = nid;
            n.name = format!("{} ({})", l.name, tr("copy"));
            insert_above(d, Some(l.id), n);
        });
        self.sel = vec![nid];
        self.selection = None;
    }

    pub fn apply_crop(&mut self, cx: &mut Cx) {
        let Some(c) = self.crop.take() else { return };
        self.change("crop", |d| ops::crop(d, c.cx, c.cy, c.w, c.h, c.angle));
        self.selection = None;
        self.fit_on_next = true;
        self.tool = Tool::Move;
        self.say_cropped(cx);
    }

    pub fn apply_theme(&mut self) {
        let dark = theme_dark(&self.set);
        self.pal = Pal::new(dark);
        self.win.set_dark(dark);
        self.thumbs.clear();
        self.looks = None;
    }

    // ----- view -----

    /// The canvas area of the window (between the bars and panels).
    pub fn stage(&self) -> Rect {
        let (w, h) = self.size;
        let top = TITLE_H + OPTS_H;
        let mut r = rect(RAIL_W, top, (w - RAIL_W - PANEL_W).max(10.0), (h - top - STATUS_H).max(10.0));
        if self.set.rulers {
            r.x += RULER;
            r.y += RULER;
            r.w -= RULER;
            r.h -= RULER;
        }
        r
    }

    pub fn fit(&mut self) {
        let s = self.stage();
        let z = ((s.w - 64.0) / self.doc.w as f32).min((s.h - 64.0) / self.doc.h as f32).max(0.01);
        self.view.zoom = z;
        self.view.ox = s.x + (s.w - self.doc.w as f32 * z) / 2.0;
        self.view.oy = s.y + (s.h - self.doc.h as f32 * z) / 2.0;
    }

    /// Zooms keeping a window point (default: the stage's centre) on the same spot of the document.
    pub fn zoom_to(&mut self, z: f32, at: Option<Pt>) {
        let z = z.clamp(0.02, 32.0);
        let s = self.stage();
        let p = at.unwrap_or(pt(s.x + s.w / 2.0, s.y + s.h / 2.0));
        let (dx, dy) = self.to_doc(p);
        self.view.zoom = z;
        self.view.ox = p.x - dx * z;
        self.view.oy = p.y - dy * z;
    }

    /// Window point → document point (through the crop's turn when straightening).
    pub fn to_doc(&self, p: Pt) -> (f32, f32) {
        let x = (p.x - self.view.ox) / self.view.zoom;
        let y = (p.y - self.view.oy) / self.view.zoom;
        match &self.crop {
            Some(c) if c.angle != 0.0 => {
                let (s, co) = c.angle.to_radians().sin_cos();
                let (dx, dy) = (x - c.cx, y - c.cy);
                (c.cx + dx * co - dy * s, c.cy + dx * s + dy * co)
            }
            _ => (x, y),
        }
    }

    /// Document point → window point (no turn).
    pub fn to_win(&self, x: f32, y: f32) -> Pt {
        pt(self.view.ox + x * self.view.zoom, self.view.oy + y * self.view.zoom)
    }

    // ----- fields -----

    pub fn open_field(&mut self, f: Field, cx: &mut Cx) {
        self.end_field();
        // the words of a text are typed at the top of the Layer tab: shown first, whatever was scrolled there
        if matches!(f, Field::LayerText(_)) && self.hits.rect_of(|h| *h == Hit::Field(f.clone())).is_none() {
            self.tab = Tab::Layer;
            self.panel_scroll = 0.0;
        }
        self.field = Some(f);
        self.field_before = None;
        cx.repaint();
    }

    /// Closes the edit box (its last value already applied).
    pub fn end_field(&mut self) {
        if self.field.take().is_some() {
            self.win.edit_hide();
        }
        if let Some(before) = self.field_before.take() {
            self.commit(before, "typing");
        }
    }
}

impl Handler for App {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        self.frames += 1;
        self.size = (cx.w, cx.h);
        self.scale = c.scale();
        self.active = cx.active;
        self.hits.clear();
        let rt = c.target();
        let id = draw::target_id(&rt);
        if id != self.rt_id {
            self.rt_id = id;
            self.frame = None;
            self.thumbs.clear();
            self.looks = None;
            self.tpl_bitmaps.clear();
            self.recent_bmps.clear();
        }
        c.skin(&self.pal.skin.clone());
        c.clear(self.pal.bg);
        self.paint_caption(c, cx);
        if self.editing {
            if self.fit_on_next {
                self.fit_on_next = false;
                self.fit();
            }
            self.paint_editor(c, cx);
        } else {
            self.paint_home(c, cx);
        }
        self.paint_dialog(c, cx);
        self.paint_popup(c, cx);
        self.paint_toast(c, cx);
        if self.selection.is_some() || self.drag.as_ref().is_some_and(|d| matches!(d, Drag::Marquee { .. } | Drag::Lasso { .. })) {
            cx.animate = true;
            self.ants = (self.ants + 0.4) % 8.0;
        }
        self.place_field(c);
        #[cfg(feature = "test-hook")]
        crate::test_hook::shoot(c);
    }

    fn event(&mut self, ev: Event, cx: &mut Cx) {
        self.handle(ev, cx);
    }

    fn area(&self, p: Pt) -> Area {
        if p.y >= TITLE_H || self.dialog.is_some() {
            return Area::Client;
        }
        match self.hits.at(p) {
            Some(Hit::Max) => Area::MaxButton,
            Some(Hit::Bar) | None => Area::Caption,
            Some(_) => Area::Control,
        }
    }

    fn cursor(&self, p: Pt) -> Cursor {
        match self.hits.at(p) {
            Some(Hit::Slider(_)) => Cursor::SizeWE,
            Some(Hit::Handle(h)) if *h < 8 => Cursor::Hand,
            Some(Hit::Canvas) => Cursor::Arrow,
            Some(Hit::Bar) | None => Cursor::Arrow,
            Some(_) => Cursor::Hand,
        }
    }

    /// (the button was let go where this window hears nothing: as Esc)
    fn drag_lost(&mut self, cx: &mut Cx) {
        self.pressed = None;
        self.cancel_drag();
        cx.repaint();
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

/// What draws the texts of a document.
fn text_raster() -> Box<dyn crate::engine::render::TextRaster> {
    match DwText::new() {
        Some(t) => Box::new(t),
        None => Box::new(crate::engine::render::NoText),
    }
}

/// Draws a document `w` pixels wide and writes it (never over a file). Returns where it went.
fn write_picture(renderer: &Renderer, doc: &Doc, path: &Path, format: Format, w: u32, quality: u32) -> Result<PathBuf, String> {
    let (w, _) = project::export_size(doc.w, doc.h, w, false);
    let k = w as f32 / doc.w as f32;
    let path = if wic::ext(path) == format.ext() || (format == Format::Jpeg && wic::ext(path) == "jpeg") {
        path.to_path_buf()
    } else {
        path.with_extension(format.ext())
    };
    // drawn in bands that go to the encoder one after the other: the whole picture is never held
    let (ow, oh) = Renderer::size(doc, k);
    wic::export_bands(ow, oh, renderer.bands(doc, k), &path, format, quality)
}

/// Puts a new layer just above another (in the same list), or on top.
pub fn insert_above(d: &mut Doc, above: Option<Id>, l: Layer) {
    if let Some(a) = above
        && let Some((parent, i)) = d.parent_of(a)
        && let Some(list) = d.list_mut(parent)
    {
        list.insert(i + 1, l);
        return;
    }
    d.layers.push(l);
}

/// Picture pixels → document.
pub fn px_to_doc(l: &Layer, img: &Img) -> crate::engine::doc::Affine {
    let k = crate::engine::doc::Affine { a: l.xf.w / img.w as f32, b: 0.0, c: 0.0, d: l.xf.h / img.h as f32, e: 0.0, f: 0.0 };
    k.then(&l.xf.to_doc())
}

/// Fills (None: clears) the selected part of a photo layer.
fn fill_pixels(d: &mut Doc, id: Id, sel: &Selection, colour: Option<Rgba>) {
    if let Some(l) = d.find_mut(id)
        && let Some(img) = l.image().cloned()
    {
        let out = crate::engine::paint::fill_selection(&img, sel, px_to_doc(l, &img), colour);
        l.kind = Kind::Image(ImageL { px: Arc::new(out), key: 0 });
    }
}

/// A photo layer with only the selected part of its picture. Its mask stays: what it hides is still hidden, and can
/// still be shown.
fn selected_part(l: &Layer, sel: &Selection) -> Option<Layer> {
    let img = l.image()?;
    let to_doc = px_to_doc(l, img);
    let mut copy = (**img).clone();
    for y in 0..copy.h {
        for x in 0..copy.w {
            let (dx, dy) = to_doc.apply(x as f32 + 0.5, y as f32 + 0.5);
            let k = sel.at(dx, dy);
            if k < 1.0 {
                let mut p = copy.get(x, y);
                p[3] = (p[3] as f32 * k).round() as u8;
                copy.set(x, y, p);
            }
        }
    }
    let mut n = l.clone();
    n.kind = Kind::Image(ImageL { px: Arc::new(copy), key: 0 });
    Some(n)
}

/// The size a new mask gets: the picture's pixels, or the box's.
pub fn mask_size(l: &Layer) -> (u32, u32) {
    match l.image() {
        Some(i) => (i.w, i.h),
        None => ((l.xf.w.round() as u32).clamp(1, 4096), (l.xf.h.round() as u32).clamp(1, 4096)),
    }
}

/// A mask for a layer's box from a selection of the document.
pub fn mask_from_selection(s: &Selection, xf: &Xf, mw: u32, mh: u32) -> crate::engine::img::Gray {
    let m = crate::engine::doc::Affine { a: xf.w / mw as f32, b: 0.0, c: 0.0, d: xf.h / mh as f32, e: 0.0, f: 0.0 }.then(&xf.to_doc());
    let mut g = crate::engine::img::Gray::new(mw, mh, 0);
    for y in 0..mh {
        for x in 0..mw {
            let (dx, dy) = m.apply(x as f32 + 0.5, y as f32 + 0.5);
            g.set(x, y, (s.at(dx, dy) * 255.0 + 0.5) as u8);
        }
    }
    g
}

pub fn flip(l: &mut Layer, horizontal: bool) {
    let f = l.frame();
    match &mut l.kind {
        Kind::Group(ch) => {
            for c in ch {
                // mirror the child's place across the group's middle, then the child itself
                if horizontal {
                    c.translate(2.0 * (f.cx - c.frame().cx), 0.0);
                } else {
                    c.translate(0.0, 2.0 * (f.cy - c.frame().cy));
                }
                flip(c, horizontal);
            }
        }
        _ => {
            if horizontal {
                l.xf.flip_x = !l.xf.flip_x;
            } else {
                l.xf.flip_y = !l.xf.flip_y;
            }
            l.xf.rot = -l.xf.rot;
        }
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
        // an older file ("en", "fr", "system") still works; an unknown code is System
        assert_eq!((lang_index("en"), lang_index("fr")), (1, 2));
        for unknown in ["", "auto", "xx", "klingon"] {
            assert_eq!(lang_index(unknown), 0, "{unknown}");
        }
    }
}

#[cfg(test)]
mod layer_tests {
    use super::*;
    use crate::engine::{doc::Mask, img::Gray, render::NoText, select::SelShape};

    /// "To layer" after "Remove background": what the mask hides stays hidden, and can still be shown.
    #[test]
    fn a_layer_from_a_selection_keeps_the_mask() {
        let mut mask = Gray::new(40, 20, 255);
        for y in 0..20 {
            for x in 0..20 {
                mask.set(x, y, 0);
            }
        }
        let img = Img::filled(40, 20, [10, 200, 30, 255]);
        let mut l = Layer::new(1, "photo", Xf::new(20.0, 10.0, 40.0, 20.0), Kind::Image(ImageL { px: Arc::new(img), key: 0 }));
        l.mask = Some(Mask { px: Arc::new(mask), key: 0, on: true });
        let sel = Selection::new(SelShape::Rect(10.0, 0.0, 20.0, 20.0), 40, 20);
        let n = selected_part(&l, &sel).unwrap();
        assert_eq!(n.mask, l.mask);
        let r = Renderer::new(Box::new(NoText));
        let all = IRect::new(0, 0, 40, 20);
        let (was, now) = (r.layer_alone(&l, 1.0, all).to_img(), r.layer_alone(&n, 1.0, all).to_img());
        for (x, shown) in [(5, false), (15, false), (25, true), (35, false)] {
            assert_eq!(now.get(x, 10), if shown { was.get(x, 10) } else { [0; 4] }, "{x}");
        }
        assert_eq!(was.get(35, 10)[3], 255);
        // under the mask, the picture is there
        assert_eq!(n.image().unwrap().get(15, 10), [10, 200, 30, 255]);
        // switched off, it stays switched off
        l.mask.as_mut().unwrap().on = false;
        assert!(!selected_part(&l, &sel).unwrap().mask.unwrap().on);
    }
}
