//! Plume Clean's window, drawn by hand (Direct2D): a sidebar with the three pages (Drives, Map, Cleanup), the drives'
//! space and the settings, menus and dialogs above. Scans, measures, duplicate checks and cleanups run on other threads and report
//! here through the window's sender.

mod cleanup;
mod map;
mod paint;
mod settings_view;

use crate::{
    clean::{self, Alone, Blocked, Goes, Kind, Outcome, Places, Rules, Suggestion},
    drives::{self, Drive},
    dupes,
    i18n::{fill, tr},
    scan::{self, Order, Tree},
    settings::Settings,
};
use plume_ui::{
    Area, Button, Canvas, Color, Cursor, Cx, Event, Gfx, Handler, Hits, Mods, PaintCx, Pt, Rect, Window,
    parts::{TITLE_H, key_of},
};
use std::{
    any::Any,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};
use windows::Win32::Graphics::Imaging::IWICImagingFactory;

pub const TICK: usize = 1;
/// Said by a window that has another account's rights ([`Places::other`]).
pub const OTHER_ACCOUNT: &str =
    "This window has the rights of another account: it only cleans Windows' own files. To clean yours, close it and open Plume Clean again.";
/// A row of the map's list.
pub const ROW_H: f32 = 40.0;

/// The scroll bars: of a page (Cleanup, Settings), of the review list, of the map's list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bar {
    Page,
    Review,
    Map,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Drives,
    Map,
    Cleanup,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListMode {
    Contents,
    Files,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    Min,
    Max,
    Close,
    Tab(View),
    // drives
    ScanDrive(usize),
    ScanFolder,
    OpenMap,
    // map
    Up,
    Crumb(u32),
    Block(u32),
    Row(usize),
    Mode(ListMode),
    Sort(Order),
    Explorer,
    Fex,
    Rescan,
    CancelScan,
    // cleanup
    Tick(usize),
    Review(usize),
    FindDupes,
    CancelDupes,
    Elevate,
    Refresh,
    Clean,
    GoScan,
    DismissResult,
    /// Every safe suggestion ticked, or none.
    TickSafe,
    /// After a cleanup: empties the Recycle Bin (asks first).
    EmptyBin,
    // review
    ReviewRow(usize),
    ReviewAll(bool),
    KeepOldest,
    ReviewDone,
    // settings
    Choice(&'static str, usize),
    Toggle(&'static str),
    /// One of those never suggested may be again.
    Again(usize),
    // shared
    MenuItem(usize),
    /// The Language setting: opens the menu of languages.
    LangMenu,
    ModalOk,
    ModalCancel,
    Toast,
    Bar(Bar),
}

#[derive(Clone, Debug)]
pub enum MenuAct {
    Enter(u32),
    Open(PathBuf),
    Explorer(PathBuf),
    Fex(PathBuf),
    Copy(PathBuf),
    /// A file or folder of the map, to the Recycle Bin (asks first).
    Bin(u32),
    /// Never suggested any more; suggested again.
    Never(PathBuf),
    Again(PathBuf),
    /// A language of the Language setting ("system" or a code of `plume_ui::lang::ALL`).
    Lang(&'static str),
}

pub struct Menu {
    pub x: f32,
    pub y: f32,
    pub items: Vec<(String, MenuAct)>,
    /// The item ticked (the current choice of a setting).
    pub checked: Option<usize>,
    /// The item under the mouse or the arrow keys.
    pub hi: Option<usize>,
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

#[derive(Clone, Debug, PartialEq)]
pub enum Modal {
    /// The cleanup, before it starts.
    Confirm,
    /// Restart with administrator rights.
    Elevate,
    /// A file or folder of the map goes to the Recycle Bin.
    Bin(Chosen),
}

/// A file or folder of the map the user wants to remove: what it is now, not at the time of the scan.
#[derive(Clone, Debug, PartialEq)]
pub struct Chosen {
    /// Its node in the scan.
    pub node: u32,
    pub path: PathBuf,
    pub size: u64,
    pub files: u64,
    pub id: Option<clean::FileId>,
}

/// The icon's lime: Plume Clean's accent.
pub const LIME: u32 = 0x84cc16;

/// The colors of the window: Plume's theme (plume_ui::Theme), with the icon's lime as the accent.
#[derive(Clone)]
pub struct Pal {
    /// The theme they come from: what the kit's controls are drawn with.
    pub skin: plume_ui::Theme,
    pub dark: bool,
    pub bg: Color,
    pub card: Color,
    pub fill: Color,
    pub fill2: Color,
    pub hover: Color,
    pub t1: Color,
    pub t2: Color,
    pub t3: Color,
    /// Hairlines between things and around cards.
    pub line: Color,
    pub red: Color,
    pub warn: Color,
    /// Buttons, ticks, switches, selection.
    pub accent: Color,
    /// The accent as an icon on a card (darker in light mode, to stay readable).
    pub ink: Color,
}

impl Pal {
    pub fn new(dark: bool) -> Pal {
        // the lime of the icon, unless another colour is chosen in Plume Suite (Appearance)
        let accent = plume_ui::look::accent(Some(Color::hex(LIME))).unwrap_or(Color::hex(LIME));
        let t = plume_ui::Theme::new(dark, Some(accent));
        Pal {
            dark,
            bg: t.bg,
            card: t.card,
            fill: t.fill,
            fill2: t.fill2,
            hover: t.hover,
            t1: t.t1,
            t2: t.t2,
            t3: t.t3,
            line: t.sep,
            red: t.red,
            warn: t.orange,
            accent: t.accent,
            ink: plume_ui::parts::readable(t.accent, Color::hex(if dark { 0x26262a } else { 0xf2f2f7 })),
            skin: t,
        }
    }
}

/// What the last cleanup gave to a drive.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gain {
    pub drive: PathBuf,
    pub total: u64,
    pub before: u64,
    pub after: u64,
}

/// Where the duplicate check stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dups {
    NotYet,
    Running,
    Done,
}

pub struct App {
    pub win: Window,
    pub wic: IWICImagingFactory,
    pub set: Settings,
    pub pal: Pal,
    pub hits: Hits<Hit>,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
    pub view: View,
    pub drives: Vec<Drive>,
    // the scan and its map
    pub tree: Option<Arc<Tree>>,
    pub scanning: Option<Arc<scan::Progress>>,
    pub target: Option<PathBuf>,
    pub cur: u32,
    pub mode: ListMode,
    pub order: Order,
    pub desc: bool,
    pub rows: Vec<u32>,
    pub sel: Option<u32>,
    pub list_scroll: f32,
    pub list_rect: Rect,
    // cleanup
    pub places: Places,
    pub sugg: Vec<Suggestion>,
    pub measuring: bool,
    /// Something changed while it was measuring (a setting, the scan): once more after.
    measure_again: bool,
    /// Something of the map is being looked at before the question, or on its way to the Recycle Bin.
    pub binning: bool,
    pub dups: Dups,
    pub dup_progress: Option<Arc<dupes::Progress>>,
    pub cleaning: bool,
    /// The suggestions being cleaned, and how many are done.
    pub clean_jobs: usize,
    pub clean_done: Arc<AtomicUsize>,
    pub result: Option<Outcome>,
    /// What the last cleanup removed is in the Recycle Bin (its space is not free yet).
    pub result_in_bin: bool,
    /// The drive of the cleaned files (the most of them): its size, its free space before and after the last cleanup.
    pub gain: Option<Gain>,
    /// The drive of the profile now: its size and its free space.
    pub space: (u64, u64),
    pub clean_scroll: f32,
    pub clean_rect: Rect,
    pub review: Option<usize>,
    pub review_scroll: f32,
    pub review_rect: Rect,
    /// The row of the review list the arrow keys are on.
    pub review_cur: usize,
    pub set_scroll: f32,
    /// A scroll bar being dragged: which, the pointer's y and the scroll at the start.
    pub drag_bar: Option<(Bar, f32, f32)>,
    /// Content height over visible height, of the bar last drawn.
    pub bar_k: f32,
    /// The list being drawn: clicks are cut to it.
    pub sight: Option<Rect>,
    pub elevated: bool,
    // shared
    pub modal: Option<Modal>,
    pub menu: Option<Menu>,
    pub toast: Option<(String, Instant)>,
    pub log: Vec<String>,
}

pub fn with_app(h: &mut dyn Handler) -> Option<&mut App> {
    h.as_any().downcast_mut::<App>()
}

pub fn dark_for(theme: &str) -> bool {
    match theme {
        "dark" => true,
        "light" => false,
        _ => crate::system_dark(),
    }
}

impl App {
    pub fn new(win: Window, gfx: Rc<Gfx>) -> App {
        let set = Settings::load();
        crate::i18n::set(&set.lang);
        let pal = Pal::new(dark_for(&set.theme));
        win.set_dark(pal.dark);
        let wic = gfx.wic.clone();
        let places = Places::current();
        let mut app = App {
            win,
            wic,
            set,
            pal,
            hits: Hits::default(),
            hover: None,
            pressed: None,
            view: View::Drives,
            drives: drives::list(),
            tree: None,
            scanning: None,
            target: None,
            cur: 0,
            mode: ListMode::Contents,
            order: Order::Size,
            desc: true,
            rows: vec![],
            sel: None,
            list_scroll: 0.0,
            list_rect: Rect::default(),
            places,
            sugg: vec![],
            measuring: false,
            measure_again: false,
            binning: false,
            dups: Dups::NotYet,
            dup_progress: None,
            cleaning: false,
            clean_jobs: 0,
            clean_done: Arc::default(),
            result: None,
            result_in_bin: false,
            gain: None,
            space: (0, 0),
            clean_scroll: 0.0,
            clean_rect: Rect::default(),
            review: None,
            review_scroll: 0.0,
            review_rect: Rect::default(),
            review_cur: 0,
            set_scroll: 0.0,
            drag_bar: None,
            bar_k: 1.0,
            sight: None,
            elevated: clean::elevated(),
            modal: None,
            menu: None,
            toast: None,
            log: vec![],
        };
        if app.places.sandbox.is_some() {
            app.note("sandbox mode".into());
        }
        app
    }

    pub fn note(&mut self, s: String) {
        self.log.push(s);
        if self.log.len() > 200 {
            self.log.remove(0);
        }
    }

    pub fn say(&mut self, text: impl Into<String>, cx: &mut Cx) {
        self.toast = Some((text.into(), Instant::now()));
        cx.timer(TICK, Some(100));
        cx.repaint();
    }

    pub fn go(&mut self, v: View, cx: &mut Cx) {
        self.view = v;
        self.menu = None;
        self.close_review();
        if v == View::Drives {
            self.drives = drives::list();
        }
        if v == View::Cleanup {
            self.space = drives::space(&self.places.local);
        }
        if v == View::Cleanup && self.sugg.is_empty() && !self.measuring {
            self.measure(cx);
        }
        cx.repaint();
    }

    // ───────────────────────── scan ─────────────────────────

    pub fn start_scan(&mut self, path: PathBuf, cx: &mut Cx) {
        if let Some(p) = &self.scanning {
            p.cancel.store(true, Ordering::Relaxed);
        }
        let prog = Arc::new(scan::Progress::default());
        self.scanning = Some(prog.clone());
        self.target = Some(scan::normalize(&path));
        self.tree = None;
        // what was about to be done with a file of the previous scan is over: its number means nothing in the next one
        self.menu = None;
        if matches!(self.modal, Some(Modal::Bin(_))) {
            self.modal = None;
        }
        self.hits.clear();
        self.view = View::Map;
        self.note(format!("scan {}", path.display()));
        let sender = cx.sender();
        std::thread::spawn(move || {
            let _awake = plume_ui::awake::pc("Plume Clean");
            let tree = scan::scan(&path, scan::threads(), &prog);
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.scan_done(tree, &prog, cx);
                }
            });
        });
        cx.timer(TICK, Some(100));
        cx.repaint();
    }

    fn scan_done(&mut self, tree: Tree, prog: &Arc<scan::Progress>, cx: &mut Cx) {
        if !self.scanning.as_ref().is_some_and(|p| Arc::ptr_eq(p, prog)) {
            return;
        }
        self.scanning = None;
        if tree.cancelled {
            self.note("scan cancelled".into());
            self.say(tr("Scan stopped."), cx);
            return;
        }
        self.note(format!("scanned {} entries in {} ms", tree.len(), tree.millis));
        self.tree = Some(Arc::new(tree));
        self.cur = 0;
        self.sel = None;
        self.refresh_rows();
        // what came from the previous scan is out of date
        self.drop_dupes();
        self.follow(cx);
        cx.repaint();
    }

    pub fn cancel_scan(&mut self, cx: &mut Cx) {
        if let Some(p) = &self.scanning {
            p.cancel.store(true, Ordering::Relaxed);
        }
        cx.repaint();
    }

    pub fn refresh_rows(&mut self) {
        let Some(t) = self.tree.clone() else {
            self.rows.clear();
            return;
        };
        self.rows = match self.mode {
            ListMode::Contents => t.sorted_children(self.cur, self.order, self.desc),
            ListMode::Files => {
                let mut v = t.biggest_files(self.cur, 500);
                if self.order != Order::Size || !self.desc {
                    t.sort(&mut v, self.order, self.desc);
                }
                v
            }
        };
        self.list_scroll = 0.0;
    }

    pub fn enter(&mut self, id: u32, cx: &mut Cx) {
        let Some(t) = &self.tree else { return };
        if (id as usize) < t.len() && t.node(id).is_dir() {
            self.cur = id;
            self.sel = None;
            self.refresh_rows();
            cx.repaint();
        }
    }

    pub fn up(&mut self, cx: &mut Cx) {
        if let Some(t) = &self.tree
            && self.cur != 0
        {
            let parent = t.node(self.cur).parent;
            let from = self.cur;
            self.enter(parent, cx);
            self.sel = Some(from);
        }
    }

    // ───────────────────────── cleanup ─────────────────────────

    fn rules(&self) -> Rules {
        Rules {
            alone: self.alone(),
            old_days: self.set.old_days,
            large_bytes: self.set.large_mb * 1_000_000,
            running: clean::running(),
            elevated: self.elevated,
            now: clean::now_filetime(),
        }
    }

    fn alone(&self) -> Alone {
        Alone::new(&self.set.never)
    }

    /// `path` (and what is in it) is never suggested any more.
    fn never(&mut self, path: &Path, cx: &mut Cx) {
        self.note(format!("never {}", path.display()));
        // (those that were in it are now with it)
        let whole = Alone::new(&[path.to_string_lossy().into()]);
        self.set.never.retain(|p| !whole.holds(Path::new(p)));
        self.set.never.push(path.to_string_lossy().into());
        self.set.save();
        for s in self.sugg.iter_mut() {
            whole.leave(s);
        }
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
        self.say(fill(tr("“{name}” will not be suggested. The list is in Settings."), &[&name]), cx);
        self.follow(cx);
    }

    /// Suggested again, like the rest.
    fn again(&mut self, path: &Path, cx: &mut Cx) {
        self.note(format!("again {}", path.display()));
        self.set.never.retain(|p| !Alone::new(std::slice::from_ref(p)).is(path));
        self.set.save();
        // the duplicates found were found without it
        self.drop_dupes();
        self.follow(cx);
        cx.repaint();
    }

    /// Something the suggestions depend on changed: they are measured again, if they were asked for. A first
    /// measure still running counts too: it began with what was true before.
    fn follow(&mut self, cx: &mut Cx) {
        if self.measuring || !self.sugg.is_empty() {
            self.measure(cx);
        }
    }

    /// Measures every suggestion again (on another thread). Duplicates found before are kept if the scan did not
    /// change.
    pub fn measure(&mut self, cx: &mut Cx) {
        if self.measuring {
            self.measure_again = true;
            return;
        }
        self.measuring = true;
        let places = self.places.clone();
        let tree = self.tree.clone();
        let rules = self.rules();
        let sender = cx.sender();
        std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            let list: Vec<Suggestion> = clean::kinds(&places).into_iter().map(|k| clean::suggest(k, &places, tree.as_deref(), &rules)).collect();
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.measured(list, cx);
                }
            });
        });
        cx.repaint();
    }

    fn measured(&mut self, mut list: Vec<Suggestion>, cx: &mut Cx) {
        self.measuring = false;
        self.space = drives::space(&self.places.local);
        for s in list.iter_mut() {
            // keep the user's ticks, and the duplicates already found for this scan
            if let Some(old) = self.sugg.iter().find(|o| o.kind == s.kind) {
                if s.kind == Kind::Duplicates && self.dups == Dups::Done {
                    *s = old.clone();
                    continue;
                }
                s.selected = old.selected && s.blocked.is_none() && s.count > 0;
                if s.kind.review() {
                    for it in s.items.iter_mut() {
                        // the tick stays only on the very file ticked (a path that now leads elsewhere is not it)
                        it.selected = old.items.iter().any(|o| o.path == it.path && o.id == it.id && o.selected);
                    }
                }
            }
        }
        // what holds nothing goes to the end
        list.sort_by_key(|s| s.count == 0 && s.kind != Kind::Duplicates);
        // the list being looked at stays the same one, wherever it is now
        self.review = self.review.and_then(|i| clean::place_after(&self.sugg, i, &list));
        if let Some(i) = self.review {
            self.review_cur = self.review_cur.min(list[i].items.len().saturating_sub(1));
        }
        self.sugg = list;
        self.note(format!("measured {} suggestions", self.sugg.len()));
        if std::mem::take(&mut self.measure_again) {
            self.measure(cx);
        }
        cx.repaint();
    }

    /// The duplicates found, or being looked for, are those of another scan or another size: forgotten.
    fn drop_dupes(&mut self) {
        if let Some(p) = self.dup_progress.take() {
            p.cancel.store(true, Ordering::Relaxed);
        }
        self.dups = Dups::NotYet;
    }

    pub fn find_dupes(&mut self, cx: &mut Cx) {
        let Some(tree) = self.tree.clone() else { return };
        if self.dups == Dups::Running {
            return;
        }
        self.dups = Dups::Running;
        let prog = Arc::new(dupes::Progress::default());
        self.dup_progress = Some(prog.clone());
        let min = self.set.dup_mb * 1_000_000;
        let alone = self.alone();
        let sender = cx.sender();
        let places = self.places.clone();
        std::thread::spawn(move || {
            let _awake = plume_ui::awake::pc("Plume Clean");
            let files = clean::duplicate_candidates(&tree, min, &places, &alone);
            let groups = dupes::find(files, 4, &prog);
            let cancelled = prog.cancel.load(Ordering::Relaxed);
            // each copy's file id read here, off the window's thread
            let mut s = clean::with_duplicates(&groups);
            sender.send(move |h, cx| {
                // (another scan may have come since, and another search with it)
                if let Some(app) = with_app(h).filter(|a| a.dup_progress.as_ref().is_some_and(|p| Arc::ptr_eq(p, &prog))) {
                    app.dup_progress = None;
                    if cancelled {
                        app.dups = Dups::NotYet;
                    } else {
                        app.dups = Dups::Done;
                        app.alone().leave(&mut s);
                        app.note(format!("duplicates: {} groups", groups.len()));
                        match app.sugg.iter_mut().find(|x| x.kind == Kind::Duplicates) {
                            Some(x) => *x = s,
                            None => app.sugg.push(s),
                        }
                    }
                    cx.repaint();
                }
            });
        });
        cx.timer(TICK, Some(100));
        cx.repaint();
    }

    pub fn selected_total(&self) -> u64 {
        self.sugg.iter().map(|s| s.selected_size()).sum()
    }

    /// Where what is cleaned goes.
    pub fn goes(&self) -> Goes {
        clean::goes(self.set.recycle, &self.places)
    }

    /// What is ticked goes to the Recycle Bin: its space is free only once the bin is emptied.
    pub fn to_bin(&self) -> bool {
        self.goes() == Goes::ToTheBin && clean::to_clean(&self.sugg).iter().any(|s| !matches!(s.kind, Kind::RecycleBin | Kind::EmptyFolders))
    }

    pub fn start_clean(&mut self, cx: &mut Cx) {
        if self.cleaning {
            return;
        }
        let jobs = clean::to_clean(&self.sugg);
        if jobs.is_empty() {
            return;
        }
        self.result_in_bin = self.to_bin();
        self.cleaning = true;
        self.clean_jobs = jobs.len();
        self.clean_done = Arc::default();
        let done = self.clean_done.clone();
        self.result = None;
        let places = self.places.clone();
        let recycle = self.goes() == Goes::ToTheBin;
        let tree = self.tree.clone();
        let sender = cx.sender();
        self.note(format!("clean {}", jobs.iter().map(|j| j.kind.key()).collect::<Vec<_>>().join(",")));
        std::thread::spawn(move || {
            let _awake = plume_ui::awake::pc("Plume Clean");
            let drive = clean::main_drive(&jobs, &places).0;
            let (size, before) = drives::space(&drive);
            let mut total = Outcome::default();
            for s in &jobs {
                total.add(&clean::clean(s, recycle, &places));
                done.fetch_add(1, Ordering::Relaxed);
            }
            let gain = Gain { total: size, before, after: drives::space(&drive).1, drive };
            // what has left the disk leaves the scan too
            let gone = tree.as_deref().map(|t| clean::gone(&jobs, t)).unwrap_or_default();
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.cleaning = false;
                    app.note(format!("cleaned: freed {} removed {} failed {} refused {}", total.freed, total.removed, total.failed, total.refused));
                    app.result_in_bin &= total.freed > 0;
                    app.gain = Some(gain);
                    app.result = Some(total);
                    app.clean_scroll = 0.0;
                    app.drives = drives::list();
                    for s in app.sugg.iter_mut() {
                        s.selected = false;
                    }
                    if let Some(t) = tree {
                        app.forget(&gone, t);
                    }
                    if app.dups == Dups::Done {
                        app.dups = Dups::NotYet;
                    }
                    app.measure(cx);
                }
            });
        });
        cx.repaint();
    }

    /// Something of the map to the Recycle Bin: first what it is and weighs now (on another thread), then the question.
    pub fn ask_bin(&mut self, node: u32, cx: &mut Cx) {
        let Some(t) = self.tree.clone().filter(|t| !self.binning && !self.cleaning && node != 0 && (node as usize) < t.len()) else { return };
        let path = t.path(node);
        if self.places.other {
            self.say(tr(OTHER_ACCOUNT), cx);
            return;
        }
        if t.node(node).flags & (scan::SYSTEM | scan::CLOUD) != 0 || !clean::removable(&path, &self.places) {
            self.say(tr("Windows, a program or your account needs it. Plume Clean leaves it alone."), cx);
            return;
        }
        self.binning = true;
        let sender = cx.sender();
        std::thread::spawn(move || {
            let id = clean::file_id(&path);
            let (size, files) = scan::size_of(&path);
            sender.send(move |h, cx| {
                let Some(app) = with_app(h) else { return };
                app.binning = false;
                // (the page left or another scan: the question has no sense any more)
                if app.view != View::Map || app.modal.is_some() || !app.tree.as_ref().is_some_and(|now| Arc::ptr_eq(now, &t)) {
                    return;
                }
                if id.is_none() {
                    app.say(tr("It changed since the scan. Scan again."), cx);
                    return;
                }
                app.menu = None;
                app.modal = Some(Modal::Bin(Chosen { node, path, size, files, id }));
                cx.repaint();
            });
        });
        cx.repaint();
    }

    fn start_bin(&mut self, what: Chosen, cx: &mut Cx) {
        let Some(t) = self.tree.clone() else { return };
        self.binning = true;
        self.note(format!("bin {}", what.path.display()));
        let sender = cx.sender();
        let places = self.places.clone();
        std::thread::spawn(move || {
            let _awake = plume_ui::awake::pc("Plume Clean");
            let done = clean::to_bin(&what.path, what.id, &places);
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.binned(&what, done, t, cx);
                }
            });
        });
        cx.repaint();
    }

    fn binned(&mut self, what: &Chosen, done: clean::Binned, of: Arc<Tree>, cx: &mut Cx) {
        use clean::Binned;
        self.binning = false;
        self.note(format!("binned {done:?}"));
        let name = what.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let said = match done {
            Binned::Done => fill(tr("“{name}” is in the Recycle Bin."), &[&name]),
            Binned::NoBin => tr("The Recycle Bin cannot take it. Nothing was removed.").to_string(),
            Binned::Stays => fill(tr("“{name}” is in use or protected. It stayed."), &[&name]),
            Binned::Changed => tr("It changed since the scan. Scan again.").to_string(),
            Binned::Never => tr("Windows, a program or your account needs it. Plume Clean leaves it alone.").to_string(),
        };
        self.say(said, cx);
        if done != Binned::Done {
            return;
        }
        self.forget(&[what.node], of);
        self.drives = drives::list();
        // the lists of the Cleanup page come from the scan: what has gone leaves them too
        self.drop_dupes();
        self.follow(cx);
    }

    /// Files and folders of the scan `of` that have left the disk leave the map, when it is still the one shown.
    fn forget(&mut self, nodes: &[u32], of: Arc<Tree>) {
        let same = self.tree.as_ref().is_some_and(|now| Arc::ptr_eq(now, &of));
        drop(of);
        let Some(t) = self.tree.as_mut().filter(|_| same && !nodes.is_empty()) else { return };
        let t = Arc::make_mut(t);
        for &n in nodes {
            t.forget(n);
            if t.within(self.cur, n) {
                self.cur = t.node(n).parent;
            }
            if self.sel.is_some_and(|s| t.within(s, n)) {
                self.sel = None;
            }
        }
        let scroll = self.list_scroll;
        self.refresh_rows();
        self.list_scroll = scroll;
    }

    /// Restarts the app with administrator rights, after the user said yes. Never in a test build.
    pub fn elevate(&mut self, cx: &mut Cx) {
        self.note("elevate requested".into());
        if cfg!(feature = "test-hook") || self.places.sandbox.is_some() {
            self.say(tr("A test build does not restart as administrator."), cx);
            return;
        }
        use windows::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
        let exe = std::env::current_exe().unwrap_or_default();
        let ew: Vec<u16> = exe.to_string_lossy().encode_utf16().chain(Some(0)).collect();
        // (Windows may give the rights of another account: the new copy is told whose window this was)
        let who = clean::own_home().map(|h| format!(" --for \"{}\"", h.display())).unwrap_or_default();
        let args: Vec<u16> = format!("--cleanup{who}").encode_utf16().chain(Some(0)).collect();
        // (the new copy waits for this one to end, instead of handing it what it was asked)
        self.win.unmark(crate::MARK);
        let ok = unsafe {
            ShellExecuteW(
                Some(self.win.hwnd),
                windows::core::w!("runas"),
                windows::core::PCWSTR(ew.as_ptr()),
                windows::core::PCWSTR(args.as_ptr()),
                None,
                SW_SHOWNORMAL,
            )
            .0 as usize
                > 32
        };
        if ok {
            self.win.close();
        } else {
            self.win.mark(crate::MARK);
            self.say(tr("Windows did not give administrator rights."), cx);
        }
    }

    // ───────────────────────── outside ─────────────────────────

    /// Opens a path with Windows (a file with its app, a folder in Explorer).
    pub fn open_path(&mut self, p: &Path, cx: &mut Cx) {
        self.note(format!("open {}", p.display()));
        if cfg!(feature = "test-hook") {
            return;
        }
        if !self.win.open(&p.to_string_lossy()) {
            self.say(tr("Windows could not open it."), cx);
        }
    }

    /// Shows a file or folder in Explorer (selected in its folder).
    pub fn show_in_explorer(&mut self, p: &Path, _cx: &mut Cx) {
        self.note(format!("explorer {}", p.display()));
        if cfg!(feature = "test-hook") {
            return;
        }
        plume_ui::folder::show(p);
    }

    /// Opens a folder in Plume FEx (installed with the suite, or next to this program).
    pub fn open_in_fex(&mut self, p: &Path, cx: &mut Cx) {
        self.note(format!("fex {}", p.display()));
        let exe = [plume_update::install_dir().join("plume-fex.exe"), std::env::current_exe().unwrap_or_default().with_file_name("plume-fex.exe")]
            .into_iter()
            .find(|e| e.is_file());
        let Some(exe) = exe else {
            self.say(tr("Plume FEx is not installed. Install it from Plume Suite."), cx);
            return;
        };
        if cfg!(feature = "test-hook") {
            return;
        }
        let dir = if p.is_dir() { p.to_path_buf() } else { p.parent().map(Path::to_path_buf).unwrap_or_default() };
        let _ = std::process::Command::new(exe).arg(dir).spawn();
    }

    pub fn copy_path(&mut self, p: &Path, cx: &mut Cx) {
        self.win.copy_text(&p.to_string_lossy());
        self.say(tr("Path copied."), cx);
    }

    pub fn settings_changed(&mut self, cx: &mut Cx) {
        crate::i18n::set(&self.set.lang);
        self.pal = Pal::new(dark_for(&self.set.theme));
        self.win.set_dark(self.pal.dark);
        self.set.save();
        cx.repaint();
    }

    // ───────────────────────── events ─────────────────────────

    pub fn act(&mut self, h: Hit, p: Pt, cx: &mut Cx) {
        match h {
            Hit::Min => self.win.minimize(),
            Hit::Max => self.win.toggle_maximize(),
            Hit::Close => self.win.close(),
            Hit::Tab(v) => self.go(v, cx),
            Hit::ScanDrive(i) => {
                if let Some(d) = self.drives.get(i) {
                    let r = d.root.clone();
                    self.start_scan(r, cx);
                }
            }
            Hit::ScanFolder => {
                let owner = self.win.hwnd;
                cx.after(move |w| {
                    if let Some(dir) = plume_ui::dialogs::pick_folder(owner, tr("Choose a folder to scan")) {
                        w.with(|h, cx| {
                            if let Some(app) = with_app(h) {
                                app.start_scan(dir, cx);
                            }
                        });
                    }
                });
            }
            Hit::OpenMap => self.go(View::Map, cx),
            Hit::GoScan => self.go(View::Drives, cx),
            Hit::Up => self.up(cx),
            Hit::Crumb(id) => self.enter(id, cx),
            Hit::Block(id) => {
                let is_dir = self.tree.as_ref().is_some_and(|t| t.node(id).is_dir());
                if is_dir {
                    self.enter(id, cx);
                } else {
                    self.sel = Some(id);
                }
            }
            Hit::Row(i) => {
                if let Some(&id) = self.rows.get(i) {
                    self.sel = Some(id);
                }
            }
            Hit::Mode(m) => {
                self.mode = m;
                self.refresh_rows();
            }
            Hit::Sort(o) => {
                if self.order == o {
                    self.desc = !self.desc;
                } else {
                    self.order = o;
                    self.desc = o != Order::Name;
                }
                self.refresh_rows();
            }
            Hit::Explorer | Hit::Fex => {
                if let Some(t) = self.tree.clone() {
                    let path = t.path(self.sel.unwrap_or(self.cur));
                    if h == Hit::Explorer { self.show_in_explorer(&path, cx) } else { self.open_in_fex(&path, cx) }
                }
            }
            Hit::Rescan => {
                if let Some(t) = self.target.clone() {
                    self.start_scan(t, cx);
                }
            }
            Hit::CancelScan => self.cancel_scan(cx),
            Hit::Tick(i) => {
                if let Some(s) = self.sugg.get_mut(i)
                    && s.blocked.is_none()
                    && s.count > 0
                {
                    s.selected = !s.selected;
                    // ticking a list with nothing picked yet opens it
                    let open = s.selected && s.kind.review() && !s.items.iter().any(|x| x.selected);
                    self.result = None;
                    if open {
                        self.open_review(i);
                    }
                }
            }
            Hit::Review(i) => self.open_review(i),
            Hit::TickSafe => {
                self.result = None;
                let rows = cleanup::safe_rows(&self.sugg);
                let on = !rows.iter().all(|&i| self.sugg[i].selected);
                for i in rows {
                    self.sugg[i].selected = on;
                }
            }
            Hit::EmptyBin => {
                if !self.measuring && !self.cleaning {
                    for s in self.sugg.iter_mut() {
                        s.selected = s.kind == Kind::RecycleBin;
                    }
                    self.modal = Some(Modal::Confirm);
                }
            }
            Hit::ReviewRow(k) => {
                self.review_cur = k;
                if let Some(s) = self.review.and_then(|i| self.sugg.get_mut(i))
                    && let Some(it) = s.items.get_mut(k)
                {
                    it.selected = !it.selected;
                    s.selected = s.items.iter().any(|x| x.selected);
                }
            }
            Hit::ReviewAll(on) => {
                if let Some(s) = self.review.and_then(|i| self.sugg.get_mut(i)) {
                    for it in s.items.iter_mut() {
                        it.selected = on;
                    }
                    s.selected = on && !s.items.is_empty();
                }
            }
            Hit::KeepOldest => {
                if let Some(s) = self.review.and_then(|i| self.sugg.get_mut(i)) {
                    clean::keep_oldest(&mut s.items);
                    s.selected = s.items.iter().any(|x| x.selected);
                }
            }
            Hit::ReviewDone => self.close_review(),
            Hit::FindDupes => self.find_dupes(cx),
            Hit::CancelDupes => {
                if let Some(p) = &self.dup_progress {
                    p.cancel.store(true, Ordering::Relaxed);
                }
            }
            Hit::Elevate => self.modal = Some(Modal::Elevate),
            Hit::Refresh => self.measure(cx),
            Hit::Clean => {
                if clean::ready(&self.sugg) {
                    self.modal = Some(Modal::Confirm);
                }
            }
            Hit::DismissResult => self.result = None,
            Hit::Choice(key, i) => self.choose(key, i, cx),
            Hit::LangMenu => self.lang_menu(),
            Hit::Again(i) => {
                if let Some(p) = self.set.never.get(i).map(PathBuf::from) {
                    self.again(&p, cx);
                }
            }
            Hit::Toggle(key) => {
                if key == "recycle" {
                    self.set.recycle = !self.set.recycle;
                }
                self.settings_changed(cx);
            }
            Hit::MenuItem(i) => {
                if let Some(menu) = self.menu.take()
                    && let Some((_, a)) = menu.items.get(i).cloned()
                {
                    match a {
                        MenuAct::Enter(id) => self.enter(id, cx),
                        MenuAct::Open(p) => self.open_path(&p, cx),
                        MenuAct::Explorer(p) => self.show_in_explorer(&p, cx),
                        MenuAct::Fex(p) => self.open_in_fex(&p, cx),
                        MenuAct::Copy(p) => self.copy_path(&p, cx),
                        MenuAct::Bin(id) => self.ask_bin(id, cx),
                        MenuAct::Never(p) => self.never(&p, cx),
                        MenuAct::Again(p) => self.again(&p, cx),
                        MenuAct::Lang(code) => {
                            self.set.lang = code.into();
                            self.settings_changed(cx);
                        }
                    }
                }
            }
            Hit::ModalOk => match self.modal.take() {
                Some(Modal::Confirm) => self.start_clean(cx),
                Some(Modal::Elevate) => self.elevate(cx),
                Some(Modal::Bin(what)) => self.start_bin(what, cx),
                None => {}
            },
            Hit::ModalCancel => {
                // (the bin ticked by "Empty the Recycle Bin" does not stay ticked behind the result)
                if self.modal.take() == Some(Modal::Confirm) && self.result.is_some() {
                    for s in self.sugg.iter_mut() {
                        s.selected = false;
                    }
                }
            }
            Hit::Toast => self.toast = None,
            Hit::Bar(_) => {}
        }
        let _ = p;
        cx.repaint();
    }

    fn open_review(&mut self, i: usize) {
        self.review = Some(i);
        self.review_scroll = 0.0;
        self.review_cur = 0;
    }

    /// A list left with nothing picked is not ticked.
    fn close_review(&mut self) {
        if let Some(s) = self.review.take().and_then(|i| self.sugg.get_mut(i)) {
            s.selected &= s.items.iter().any(|x| x.selected);
        }
    }

    fn scroll_of(&mut self, b: Bar) -> &mut f32 {
        match (b, self.view) {
            (Bar::Review, _) => &mut self.review_scroll,
            (Bar::Map, _) => &mut self.list_scroll,
            (Bar::Page, View::Settings) => &mut self.set_scroll,
            (Bar::Page, _) => &mut self.clean_scroll,
        }
    }

    /// The arrow keys, Page Up and Down, Home and End in a list of `n` rows `row` high shown in `area`: the row they
    /// lead to from `cur`, and the scroll that shows it.
    fn list_step(vk: u16, cur: Option<usize>, n: usize, row: f32, area: Rect, scroll: f32) -> Option<(usize, f32)> {
        let last = n.checked_sub(1)?;
        let page = ((area.h / row) as usize).saturating_sub(1).max(1);
        let to = match (vk, cur) {
            (0x26, Some(k)) => k.saturating_sub(1),
            (0x28, Some(k)) => k + 1,
            (0x21, Some(k)) => k.saturating_sub(page),
            (0x22, Some(k)) => k + page,
            (0x23, _) => last,
            (0x24, _) | (0x26 | 0x28 | 0x21 | 0x22, None) => 0,
            _ => return None,
        }
        .min(last);
        let top = to as f32 * row;
        Some((to, scroll.min(top).max(top + row - area.h).max(0.0)))
    }

    fn choose(&mut self, key: &str, i: usize, cx: &mut Cx) {
        use crate::settings::{DUP_MB, LARGE_MB, OLD_DAYS};
        match key {
            "theme" => self.set.theme = ["system", "dark", "light"][i.min(2)].into(),
            "lang" => self.set.lang = lang_choices().get(i).map_or("system", |l| l.0).into(),
            "old_days" => self.set.old_days = OLD_DAYS[i.min(3)],
            "large_mb" => self.set.large_mb = LARGE_MB[i.min(3)],
            "dup_mb" => {
                self.set.dup_mb = DUP_MB[i.min(3)];
                self.drop_dupes();
            }
            _ => {}
        }
        self.settings_changed(cx);
        if matches!(key, "old_days" | "large_mb" | "dup_mb") {
            self.follow(cx);
        }
    }

    /// The menu of a file or folder of the map.
    pub fn node_menu(&mut self, id: u32, p: Pt) {
        let Some(t) = self.tree.clone() else { return };
        let path = t.path(id);
        let mut items = Vec::new();
        if t.node(id).is_dir() {
            items.push((tr("Open here").to_string(), MenuAct::Enter(id)));
        } else {
            items.push((tr("Open").to_string(), MenuAct::Open(path.clone())));
        }
        items.push((tr("Show in Explorer").to_string(), MenuAct::Explorer(path.clone())));
        items.push((tr("Open in Plume FEx").to_string(), MenuAct::Fex(path.clone())));
        items.push((tr("Copy path").to_string(), MenuAct::Copy(path.clone())));
        // (what is in a folder left alone follows it)
        let alone = self.alone();
        if alone.is(&path) {
            items.push((tr("Suggest again").to_string(), MenuAct::Again(path)));
        } else if id != 0 && !alone.holds(&path) {
            items.push((tr("Never suggest it").to_string(), MenuAct::Never(path)));
        }
        items.push((tr("Send to the Recycle Bin").to_string() + "…", MenuAct::Bin(id)));
        self.sel = Some(id);
        self.menu = Some(Menu { x: p.x, y: p.y, items, checked: None, hi: None });
    }

    pub fn item_menu(&mut self, k: usize, p: Pt) {
        let Some(s) = self.review.and_then(|i| self.sugg.get(i)) else { return };
        let Some(path) = s.items.get(k).map(|it| it.path.clone()) else { return };
        let mut items = vec![
            (tr("Open").to_string(), MenuAct::Open(path.clone())),
            (tr("Show in Explorer").to_string(), MenuAct::Explorer(path.clone())),
            (tr("Copy path").to_string(), MenuAct::Copy(path.clone())),
            (tr("Never suggest it").to_string(), MenuAct::Never(path.clone())),
        ];
        // (its folder: not a whole drive, nor Downloads for what is directly in it)
        if let Some(dir) = path.parent().filter(|d| d.parent().is_some() && s.kind != Kind::OldDownloads) {
            items.push((tr("Never suggest its folder").to_string(), MenuAct::Never(dir.into())));
        }
        self.review_cur = k;
        self.menu = Some(Menu { x: p.x, y: p.y, items, checked: None, hi: None });
    }

    fn busy(&self) -> bool {
        self.scanning.is_some() || self.dups == Dups::Running || self.cleaning || self.measuring || self.binning || self.toast.is_some()
    }

    fn tick(&mut self, cx: &mut Cx) {
        if let Some((_, t)) = &self.toast
            && t.elapsed() > Duration::from_secs(4)
        {
            self.toast = None;
        }
        if !self.busy() {
            cx.timer(TICK, None);
        }
        cx.repaint();
    }

    fn wheel(&mut self, p: Pt, dy: f32, cx: &mut Cx) {
        let step = dy * ROW_H * 3.0;
        if self.review.is_some() && self.review_rect.contains(p) {
            self.review_scroll = (self.review_scroll - step).max(0.0);
        } else if self.view == View::Map && self.list_rect.contains(p) {
            self.list_scroll = (self.list_scroll - step).max(0.0);
        } else if self.review.is_none() && self.clean_rect.contains(p) {
            match self.view {
                View::Cleanup => self.clean_scroll = (self.clean_scroll - step).max(0.0),
                View::Settings => self.set_scroll = (self.set_scroll - step).max(0.0),
                _ => {}
            }
        }
        cx.repaint();
    }

    /// The menu of languages, under the Language setting's button, the current one ticked.
    pub fn lang_menu(&mut self) {
        let b = self.hits.rect_of(|h| *h == Hit::LangMenu).unwrap_or_default();
        let cur = lang_index(&self.set.lang);
        let items = lang_choices().into_iter().map(|(code, name)| (name.to_string(), MenuAct::Lang(code))).collect();
        self.menu = Some(Menu { x: b.x, y: b.bottom() + 4.0, items, checked: Some(cur), hi: Some(cur) });
    }

    /// The keyboard's ring is on a row of a list, or nowhere: Space and Enter are for the list.
    fn on_row(&self, row: impl Fn(&Hit) -> bool) -> bool {
        let ring = self.win.ring();
        ring.is_none() || self.hits.iter().any(|(_, h)| row(h) && Some(key_of(h)) == ring)
    }

    /// A folder is entered, a file is shown in Explorer.
    fn open_node(&mut self, id: u32, cx: &mut Cx) {
        let Some(t) = self.tree.clone() else { return };
        if t.node(id).is_dir() { self.enter(id, cx) } else { self.show_in_explorer(&t.path(id), cx) }
    }

    fn key(&mut self, vk: u16, mods: Mods, cx: &mut Cx) {
        // a question is answered before anything else is done: Enter, or Esc
        if self.modal.is_some() {
            match vk {
                0x0D => self.act(Hit::ModalOk, Pt::default(), cx),
                0x1B => self.act(Hit::ModalCancel, Pt::default(), cx),
                _ => return,
            }
            cx.handled();
            return;
        }
        // an open menu: the arrows move in it, Enter chooses (Esc closes it, below)
        if let Some(m) = self.menu.as_mut()
            && matches!(vk, 0x26 | 0x28 | 0x24 | 0x23 | 0x0D)
        {
            let last = m.items.len().saturating_sub(1);
            match (vk, m.hi) {
                (0x0D, Some(k)) => self.act(Hit::MenuItem(k), Pt::default(), cx),
                (0x0D, None) => {}
                (0x26, Some(k)) => m.hi = Some(k.saturating_sub(1)),
                (0x28, Some(k)) => m.hi = Some((k + 1).min(last)),
                (0x26 | 0x23, _) => m.hi = Some(last),
                _ => m.hi = Some(0),
            }
            cx.handled();
            cx.repaint();
            return;
        }
        // the lists: the arrows move, Space ticks (the review), Enter opens (the map)
        if self.menu.is_none() && !mods.ctrl && !mods.alt {
            if let Some(i) = self.review.filter(|_| self.view == View::Cleanup) {
                let n = self.sugg.get(i).map_or(0, |s| s.items.len());
                if let Some((k, scroll)) = Self::list_step(vk, Some(self.review_cur), n, cleanup::REVIEW_ROW, self.review_rect, self.review_scroll) {
                    (self.review_cur, self.review_scroll) = (k, scroll);
                    cx.handled();
                    cx.repaint();
                    return;
                }
                if vk == 0x5D && n > 0 {
                    let r = self.hits.rect_of(|h| *h == Hit::ReviewRow(self.review_cur)).unwrap_or(self.review_rect);
                    self.item_menu(self.review_cur, plume_ui::pt(r.x + 60.0, r.bottom()));
                    if let Some(m) = &mut self.menu {
                        m.hi = Some(0);
                    }
                    cx.handled();
                    cx.repaint();
                    return;
                }
                if matches!(vk, 0x20 | 0x0D) && self.on_row(|h| matches!(h, Hit::ReviewRow(_))) {
                    self.act(Hit::ReviewRow(self.review_cur), Pt::default(), cx);
                    cx.handled();
                    return;
                }
            } else if self.view == View::Map && self.tree.is_some() && self.scanning.is_none() {
                let at = self.sel.and_then(|id| self.rows.iter().position(|r| *r == id));
                if let Some((k, scroll)) = Self::list_step(vk, at, self.rows.len(), ROW_H, self.list_rect, self.list_scroll) {
                    (self.sel, self.list_scroll) = (Some(self.rows[k]), scroll);
                    cx.handled();
                    cx.repaint();
                    return;
                }
                if vk == 0x0D
                    && let Some(id) = self.sel
                {
                    self.open_node(id, cx);
                    cx.handled();
                    return;
                }
                if vk == 0x2E
                    && let Some(id) = self.sel
                {
                    self.ask_bin(id, cx);
                    cx.handled();
                    return;
                }
                if vk == 0x5D
                    && let Some(k) = at
                {
                    let r = self.hits.rect_of(|h| *h == Hit::Row(k)).unwrap_or(self.list_rect);
                    self.node_menu(self.rows[k], plume_ui::pt(r.x + 60.0, r.bottom()));
                    if let Some(m) = &mut self.menu {
                        m.hi = Some(0);
                    }
                    cx.handled();
                    cx.repaint();
                    return;
                }
            }
        }
        match vk {
            0x1B => {
                if self.menu.take().is_none() {
                    self.close_review();
                }
            }
            0x08 if self.view == View::Map => self.up(cx),
            0x25 if mods.alt && self.view == View::Map => self.up(cx),
            0x74 => match self.view {
                View::Map => self.act(Hit::Rescan, Pt::default(), cx),
                View::Cleanup => self.measure(cx),
                View::Drives => self.drives = drives::list(),
                View::Settings => {}
            },
            0x31..=0x33 if mods.ctrl => self.go([View::Drives, View::Map, View::Cleanup][(vk - 0x31) as usize], cx),
            0xBC if mods.ctrl => self.go(View::Settings, cx),
            _ => return,
        }
        cx.handled();
        cx.repaint();
    }

    fn handle(&mut self, ev: Event, cx: &mut Cx) {
        match ev {
            Event::MouseMove { p, .. } => {
                if let Some((b, y0, s0)) = self.drag_bar {
                    let k = self.bar_k;
                    *self.scroll_of(b) = (s0 + (p.y - y0) * k).max(0.0);
                    cx.repaint();
                    return;
                }
                let h = self.hits.at(p).cloned();
                if let (Some(Hit::MenuItem(k)), Some(m)) = (&h, self.menu.as_mut()) {
                    m.hi = Some(*k);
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
            Event::MouseDown { p, button: Button::Left, clicks, .. } => {
                let h = self.hits.at(p).cloned();
                if self.menu.is_some() && !matches!(h, Some(Hit::MenuItem(_))) {
                    self.menu = None;
                    cx.repaint();
                    return;
                }
                if let Some(Hit::Bar(b)) = h {
                    let s = *self.scroll_of(b);
                    self.drag_bar = Some((b, p.y, s));
                    cx.capture(true);
                    return;
                }
                if clicks == 2 {
                    match h {
                        Some(Hit::Row(i)) => {
                            if let Some(&id) = self.rows.get(i) {
                                self.open_node(id, cx);
                            }
                            self.pressed = None;
                            return;
                        }
                        Some(Hit::Block(id)) => {
                            if let Some(t) = self.tree.clone()
                                && !t.node(id).is_dir()
                            {
                                self.show_in_explorer(&t.path(id), cx);
                            }
                            self.pressed = None;
                            return;
                        }
                        _ => {}
                    }
                }
                self.pressed = h;
                cx.capture(true);
                cx.repaint();
            }
            Event::MouseUp { p, button: Button::Left, .. } => {
                cx.capture(false);
                if self.drag_bar.take().is_some() {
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
                match self.hits.at(p).cloned() {
                    Some(Hit::Row(i)) => {
                        if let Some(&id) = self.rows.get(i) {
                            self.node_menu(id, p);
                        }
                    }
                    Some(Hit::Block(id)) => self.node_menu(id, p),
                    Some(Hit::ReviewRow(k)) => self.item_menu(k, p),
                    _ => self.menu = None,
                }
                cx.repaint();
            }
            Event::MouseDown { button: Button::Back, .. } => self.up(cx),
            Event::Wheel { p, dy, .. } => self.wheel(p, dy, cx),
            Event::Key { vk, mods, .. } => self.key(vk, mods, cx),
            Event::Timer(TICK) => self.tick(cx),
            Event::Opened(text) => {
                self.win.bring_to_front();
                if text.contains("--cleanup") {
                    self.go(View::Cleanup, cx);
                }
            }
            Event::Close => {
                if let Some(p) = &self.scanning {
                    p.cancel.store(true, Ordering::Relaxed);
                }
                if let Some(p) = &self.dup_progress {
                    p.cancel.store(true, Ordering::Relaxed);
                }
                self.set.save();
            }
            Event::SystemTheme => {
                if self.set.theme == "system" {
                    self.pal = Pal::new(dark_for("system"));
                    self.win.set_dark(self.pal.dark);
                }
                cx.repaint();
            }
            Event::Devices => {
                self.drives = drives::list();
                cx.repaint();
            }
            Event::Resized | Event::Scale | Event::Active(_) => cx.repaint(),
            _ => {}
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
        if self.busy() {
            cx.timer(TICK, Some(100));
        }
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
            Some(Hit::Min | Hit::Max | Hit::Close | Hit::Bar(_) | Hit::Toast) | None => Cursor::Arrow,
            Some(_) => Cursor::Hand,
        }
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

/// A note on what blocks a suggestion, for the card.
pub fn blocked_text(b: &Blocked) -> String {
    match b {
        Blocked::NeedScan => tr("Scan a drive first").to_string(),
        Blocked::Close(name) => fill(tr("Close {name} first"), &[name]),
        Blocked::Admin => tr("Needs administrator").to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plume_ui::rect;

    #[test]
    fn the_arrow_keys_keep_the_row_in_sight() {
        let area = rect(0.0, 0.0, 100.0, 200.0);
        let step = |vk, cur, scroll| App::list_step(vk, cur, 20, 40.0, area, scroll);
        assert_eq!(step(0x28, None, 0.0), Some((0, 0.0)));
        assert_eq!(step(0x28, Some(4), 0.0), Some((5, 40.0)));
        assert_eq!(step(0x26, Some(0), 0.0), Some((0, 0.0)));
        assert_eq!(step(0x22, Some(0), 0.0), Some((4, 0.0)));
        assert_eq!(step(0x23, Some(0), 0.0), Some((19, 600.0)));
        assert_eq!(step(0x24, Some(19), 600.0), Some((0, 0.0)));
        assert_eq!(step(0x41, Some(3), 0.0), None);
        assert_eq!(App::list_step(0x28, None, 0, 40.0, area, 0.0), None);
    }
}
