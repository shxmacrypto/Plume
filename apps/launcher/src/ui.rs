//! The floating box: a search field and the results under it. It lives hidden and comes up in an instant when
//! the shortcut is pressed; Esc, opening a result or clicking elsewhere puts it away.

use crate::{
    actions::{self, Act},
    apps::{self, Whereabouts},
    calc,
    commands::{self, Command},
    files,
    i18n::{fill, french, tr},
    icons::{self as shell_icons, Pixels},
    open_windows::{self, Open},
    pages,
    rank::{self, History, Item, Kind, fold, kind_bonus, marks, score},
    settings::{Saved, Settings, data_dir, read_now, read_saved},
    settings_ui, sys,
};
use plume_ui::{
    Align, Area, Btn, Button, Canvas, Color, Cursor, Cx, EditStyle, Event, Font, Gfx, Handler, Hits, Mods, PaintCx, Pt, Rect, St, Theme, Window,
    icons::{self, Icon, Part},
    parts::{self, MenuItem},
    pt, rect,
};
use std::{
    any::Any,
    borrow::Cow,
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    hash::{Hash, Hasher},
    path::Path,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant, SystemTime},
};
use windows::{Win32::Graphics::Imaging::GUID_WICPixelFormat32bppPBGRA, core::Interface};

/// Width of the box, heights of its parts (DIP).
pub const W: f32 = 660.0;
const BAR_H: f32 = 60.0;
/// A row with a line under its title, a row of one line, the large answer of a calculation.
const ROW_H: f32 = 48.0;
const ROW_1_H: f32 = 40.0;
const CALC_H: f32 = 92.0;
/// The title of a group of results.
const HEAD_H: f32 = 30.0;
/// The list is no higher than this (less on a small screen: `fit`): beyond, it scrolls.
const LIST_MAX: f32 = 424.0;
/// What is around the list.
const AROUND: f32 = BAR_H + 2.0 * PAD + FOOT_H;
/// How many recent picks the empty box shows; how many rows Page Up and Page Down jump over.
const RECENT: usize = 8;
const PAGE: i32 = 7;
const FOOT_H: f32 = 40.0;
const PAD: f32 = 8.0;
/// Size of a result's icon.
const ICON: f32 = 32.0;
/// The list of apps is read again when the box opens, if it is older than this.
const APPS_FRESH: Duration = Duration::from_secs(180);

pub const CALC: Icon = Icon {
    name: "LAUNCHER_CALC",
    vb: 16.0,
    parts: &[Part::R(3.0, 1.5, 10.0, 13.0, 2.0), Part::P("M5.5 4.5h5"), Part::P("M5.8 8h.01M8 8h.01M10.2 8h.01M5.8 11h.01M8 11h.01M10.2 11h.01")],
};
pub const GLOBE: Icon = Icon {
    name: "LAUNCHER_GLOBE",
    vb: 16.0,
    parts: &[Part::C(8.0, 8.0, 6.0), Part::P("M2 8h12"), Part::P("M8 2c-2.4 2.2-2.4 9.8 0 12M8 2c2.4 2.2 2.4 9.8 0 12")],
};
const WINDOW: Icon =
    Icon { name: "LAUNCHER_WINDOW", vb: 16.0, parts: &[Part::R(2.0, 3.0, 12.0, 10.0, 1.8), Part::P("M2 6h12"), Part::P("M4.2 4.5h.01M6 4.5h.01")] };
pub const APPS: Icon = Icon {
    name: "LAUNCHER_APPS",
    vb: 16.0,
    parts: &[Part::R(2.5, 2.5, 4.5, 4.5, 1.2), Part::R(9.0, 2.5, 4.5, 4.5, 1.2), Part::R(2.5, 9.0, 4.5, 4.5, 1.2), Part::R(9.0, 9.0, 4.5, 4.5, 1.2)],
};

/// What the box and the settings window share.
pub struct Shared {
    pub set: RefCell<Settings>,
    pub history: RefCell<History>,
    /// The history on disk could be neither read nor moved aside: it is not written over.
    pub history_hold: Cell<bool>,
    pub files: Arc<files::Files>,
    /// The shortcut could be taken (false: another app has it).
    pub hotkey_ok: Cell<bool>,
    pub popup: Cell<Option<Window>>,
    pub settings_win: Cell<Option<Window>>,
    /// Plume Suite's settings file as it was when its look and its language were read (`suite_file`).
    pub suite: Cell<SuiteFile>,
}

/// When Plume Suite's settings file was written, and its length (None: there is none).
pub type SuiteFile = Option<(SystemTime, u64)>;

/// What `suite_file` says of a file that another program holds: never the same as once it can be read.
const HELD: SuiteFile = Some((SystemTime::UNIX_EPOCH, 0));

pub fn suite_file() -> SuiteFile {
    stamp(&plume_ui::look::hub_file())
}

fn stamp(path: &Path) -> SuiteFile {
    let m = std::fs::metadata(path).ok()?;
    if std::fs::File::open(path).is_err() { HELD } else { Some((m.modified().ok()?, m.len())) }
}

impl Shared {
    /// Reads again the look, the size and the language chosen in Plume Suite, if they were changed there: the launcher
    /// runs for weeks, "the next time it opens" is the next time its box comes up. The settings window, if it is open, is
    /// told; the box takes them when it is shown.
    pub fn follow_suite(&self) {
        let now = suite_file();
        // (held by another program for a moment: the next time)
        if now == self.suite.get() || now == HELD {
            return;
        }
        self.suite.set(now);
        plume_ui::look::reload();
        crate::i18n::set(&self.set.borrow().lang);
        plume_ui::window::set_zoom(plume_ui::look::scale());
        if let Some(w) = self.settings_win.get() {
            w.sender().send(|h, cx| {
                if let Some(s) = h.as_any().downcast_mut::<settings_ui::SettingsApp>() {
                    s.new_look(cx);
                }
            });
        }
    }

    /// What another program held when the launcher started is read as soon as it can be; what was picked since joins it.
    pub fn found_again(&self) {
        if self.history_hold.get()
            && let Some(mut whole) = read_now::<History>(&data_dir().join("history.json"))
        {
            whole.join(self.history.take());
            self.history.replace(whole);
            self.history_hold.set(false);
            self.save_history();
        }
        let back = self.set.borrow().found_again();
        if let Some(set) = back {
            crate::i18n::set(&set.lang);
            self.files.set_on(set.files);
            self.set.replace(set);
            if let Some(w) = self.popup.get() {
                self.hotkey_ok.set(sys::take_hotkey(w.hwnd, &self.set.borrow().hotkey));
            }
        }
    }

    pub fn save_history(&self) {
        if self.history_hold.get() {
            return;
        }
        let file = data_dir().join("history.json");
        let _ = std::fs::create_dir_all(data_dir());
        if let Ok(b) = serde_json::to_vec(&*self.history.borrow()) {
            crate::settings::write_atomic(&file, &b);
        }
    }
}

/// What was picked and pinned, and whether the file must be left alone (`Shared::history_hold`).
pub fn load_history() -> (History, bool) {
    match read_saved(&data_dir().join("history.json")) {
        Saved::Nothing => (History::default(), false),
        Saved::Whole(h) => (h, false),
        Saved::Lost { hold } => (History::default(), hold),
    }
}

/// The theme chosen in the settings, else in Plume Suite (Appearance), Plume Web or Windows; the accent chosen in
/// Plume Suite, else Plume Launcher's indigo (the icon's).
pub fn theme_for(set: &Settings) -> Theme {
    plume_ui::look::theme(&set.theme, Some(Color::hex(0x6366f1)))
}

/// The box's background.
pub fn surface(t: &Theme) -> Color {
    // Glass chosen in Plume Suite: the window's background colour, drawn by the kit as the soft background (like the
    // other apps); otherwise a card of Plume, made opaque: the window has no transparency
    if plume_ui::look::glass() { t.bg } else { t.card.over(t.bg) }
}

fn enabled(set: &Settings, k: Kind) -> bool {
    match k {
        Kind::App => set.apps,
        Kind::File | Kind::Folder => set.files,
        Kind::Setting => set.settings,
        Kind::Calc => set.calc,
        Kind::Web => set.web,
        Kind::Window => set.windows,
        Kind::Command => set.commands,
    }
}

/// On a screen whose work area is `room` high: how far down the box goes (a fifth of the way, higher when the longest
/// list needs it), and how high that list can be, so that its foot is always seen.
fn fit(room: f32) -> (f32, f32) {
    let edge = 12.0;
    let top = (room / 5.0).min((room - AROUND - LIST_MAX - edge).max(room * 0.04));
    (top, (room - top - AROUND - edge).clamp(2.0 * ROW_H, LIST_MAX))
}

/// A file's folder as people read it: from their user folder on ("Documents\Work"), else the full path.
pub fn short_folder(p: &Path) -> String {
    let parent = p.parent().map(|p| p.display().to_string()).unwrap_or_default();
    let home = std::env::var_os("USERPROFILE").map(|h| h.to_string_lossy().to_string()).unwrap_or_default();
    match under(&parent, home.trim_end_matches('\\')) {
        Some(rest) => rest.to_string(),
        None => parent,
    }
}

/// `path` from `folder` on, if it is inside. (By bytes, a cut could fall in the middle of an accented letter.)
fn under<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    let head = path.get(..folder.len()).filter(|h| !h.is_empty() && h.to_lowercase() == folder.to_lowercase())?;
    path[head.len()..].strip_prefix('\\').filter(|r| !r.is_empty())
}

/// What is searched besides the settings pages: the installed apps, the files found, the open windows.
#[derive(Clone, Copy, Default)]
pub struct Sources<'a> {
    pub apps: &'a [apps::App],
    pub found: &'a [files::Hit],
    pub open: &'a [Open],
}

/// A result of the history as it is called now: a page of Windows' settings by its name in the interface's language, not
/// in the one of the day it was opened.
fn named_now(mut item: Item, fr: bool) -> Item {
    if item.kind == Kind::Setting
        && let Some(p) = pages::of(&item.target)
    {
        item.title = p.title(fr).into();
        item.sub = tr("Windows settings").into();
    }
    item
}

fn app_item(a: &apps::App) -> Item {
    Item { kind: Kind::App, title: a.name.clone(), sub: tr("App").into(), target: a.target.clone(), icon: a.target.clone() }
}

/// Every result for `q`, best first: the calculation, then apps, settings pages and files by how well they match
/// (and how often and lately they were picked), the web search last. An empty query gives the recent picks.
pub fn results(q: &str, set: &Settings, from: Sources, hist: &History, fr: bool, now: u64) -> Vec<Item> {
    let q = q.trim();
    if q.is_empty() {
        return hist.recent(RECENT, now, |k| enabled(set, k)).into_iter().map(|i| named_now(i, fr)).collect();
    }
    let fq = fold(q);
    let mut out: Vec<(i32, Item)> = vec![];
    let mut seen = HashSet::new();
    let mut add = |out: &mut Vec<(i32, Item)>, s: i32, item: Item| {
        if seen.insert(item.key()) {
            let total = s + kind_bonus(item.kind) + hist.boost(&fq, &item.key(), now);
            out.push((total, item));
        }
    };
    if set.calc
        && let Some(a) = calc::eval(q, calc::decimal_comma())
    {
        add(&mut out, 1_000_000, Item { kind: Kind::Calc, title: calc::short(&a.value), sub: a.detail, target: a.value, icon: String::new() });
    }
    // the short names the person gave: typed whole, that result is the first; begun, it is among the first
    for (name, n) in &hist.names {
        if enabled(set, n.item.kind) && name.starts_with(&fq) {
            let item = named_now(n.item.clone(), fr);
            let s = if *name == fq { 2_000_000 } else { score(&fq, &fold(&item.title)).unwrap_or(0).max(880) };
            add(&mut out, s, item);
        }
    }
    // words after the short name of a site (an app whose name begins so stays before it)
    if let Some(p) = crate::typed::site(q, set) {
        add(&mut out, 860, p);
    }
    // a folder, a file or a web address typed whole: it opens as it is
    if let Some(p) = crate::typed::place(q, set) {
        add(&mut out, 900_000, p);
    }
    if set.apps {
        for a in from.apps {
            // (its other name counts a little less than the one shown)
            let also = score(&fq, &a.also).filter(|_| !a.also.is_empty()).map(|s| s - 30);
            if let Some(s) = score(&fq, &a.folded).max(also) {
                add(&mut out, s, app_item(a));
            }
        }
    }
    if set.windows {
        for w in from.open {
            if let Some(s) = open_windows::score(w, &fq) {
                let mut item = w.item();
                if let Some(icon) = open_windows::icon_of(&w.app, from.apps) {
                    item.icon = icon.to_string();
                }
                add(&mut out, s, item);
            }
        }
    }
    if set.commands {
        for (c, s) in commands::search(&fq) {
            add(&mut out, s, c.item());
        }
    }
    if set.settings {
        for (p, s) in pages::search(&fq, fr) {
            let title = p.title(fr);
            add(
                &mut out,
                s,
                Item {
                    kind: Kind::Setting,
                    title: title.into(),
                    sub: tr("Windows settings").into(),
                    target: p.uri.into(),
                    icon: shell_icons::SETTINGS_APP.into(),
                },
            );
        }
    }
    if set.files {
        let recent = now.saturating_sub(7 * 86_400);
        // (of names that match as well, the last one changed first)
        let mut found: Vec<&files::Hit> = from.found.iter().collect();
        found.sort_by_key(|h| std::cmp::Reverse(h.mtime));
        for h in found {
            if let Some(s) = score(&fq, &fold(&h.name)) {
                let target = h.path.display().to_string();
                let kind = if h.dir { Kind::Folder } else { Kind::File };
                let fresh = if h.mtime > recent { 25 } else { 0 };
                add(&mut out, s + fresh, Item { kind, title: h.name.clone(), sub: short_folder(&h.path), target: target.clone(), icon: target });
            }
        }
    }
    // results picked before for such a query come at once, even before the file search answers
    for p in hist.picks.values() {
        if !enabled(set, p.item.kind) {
            continue;
        }
        let item = named_now(p.item.clone(), fr);
        if let Some(s) = score(&fq, &fold(&item.title)) {
            add(&mut out, s, item);
        }
    }
    out.sort_by_key(|a| std::cmp::Reverse(a.0));
    let mut per: HashMap<&str, usize> = HashMap::new();
    let mut items: Vec<Item> = vec![];
    for (_, it) in out {
        let group = group_of(it.kind);
        let cap = match it.kind {
            Kind::App => 8,
            Kind::Setting | Kind::Window => 5,
            Kind::Command => 3,
            Kind::File | Kind::Folder => 10,
            Kind::Calc | Kind::Web => 2,
        };
        let n = per.entry(group).or_default();
        if *n < cap && items.len() < 24 {
            *n += 1;
            items.push(it);
        }
    }
    // the best result stays first; under it, the others by group, the group of the best of them first
    if items.len() > 2 {
        let mut order: Vec<&str> = vec![];
        for it in &items[1..] {
            if !order.contains(&group_of(it.kind)) {
                order.push(group_of(it.kind));
            }
        }
        items[1..].sort_by_key(|it| order.iter().position(|g| *g == group_of(it.kind)));
    }
    if set.web {
        items.push(Item {
            kind: Kind::Web,
            title: fill(tr("Search the web for \u{201c}{q}\u{201d}"), &[q]),
            sub: set.engine_name().into(),
            target: set.search_url(q),
            icon: String::new(),
        });
    }
    items
}

/// Does Ctrl+Enter have a folder to show for this result? Files, folders and Start menu shortcuts do; an app of
/// Windows' Apps folder (`shell:AppsFolder\…`), a settings page, a calculation or a web search do not.
pub fn can_reveal(item: &Item) -> bool {
    matches!(item.kind, Kind::File | Kind::Folder) || (item.kind == Kind::App && !item.target.starts_with("shell:"))
}

/// The group a kind of result is shown in: its title, in English (`tr` gives it in the language in use).
fn group_of(k: Kind) -> &'static str {
    match k {
        Kind::App => "Apps",
        Kind::Setting => "Windows settings",
        Kind::File | Kind::Folder => "Files and folders",
        Kind::Calc => "Calculator",
        Kind::Web => "Web",
        Kind::Window => "Open windows",
        Kind::Command => "Commands",
    }
}

/// Where a result is in the list: from the top of the list, its title of group above it if it is the first of one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub head: Option<&'static str>,
    pub y: f32,
    pub h: f32,
}

/// An app or a settings page is only its name; the others say where they are.
fn has_sub(it: &Item) -> bool {
    !matches!(it.kind, Kind::App | Kind::Setting) && !it.sub.is_empty()
}

/// The lines of the list (one per result) and its height. `recent`: nothing is typed, the rows are the recent picks, the
/// first ones pinned (how many).
pub fn lines(rows: &[Item], recent: Option<usize>) -> (Vec<Line>, f32) {
    let mut y = 0.0;
    let mut out = Vec::with_capacity(rows.len());
    for (i, it) in rows.iter().enumerate() {
        let head = if let Some(pinned) = recent {
            match i {
                0 if pinned > 0 => Some("Pinned"),
                _ => (i == pinned).then_some("Recent"),
            }
        } else if i == 0 {
            // a calculation is large enough to need no title
            match it.kind {
                Kind::Calc => None,
                Kind::Web if rows.len() == 1 => Some("Web"),
                _ => Some("Best match"),
            }
        } else {
            (i == 1 || group_of(it.kind) != group_of(rows[i - 1].kind)).then(|| group_of(it.kind))
        };
        if head.is_some() {
            y += HEAD_H;
        }
        let h = match it.kind {
            Kind::Calc => CALC_H,
            _ if has_sub(it) => ROW_H,
            _ => ROW_1_H,
        };
        out.push(Line { head, y, h });
        y += h;
    }
    (out, y)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    Row(usize),
    Gear,
    Field,
    Scrollbar,
    /// The button that opens the actions of the selected result, an action of the open list, a click beside it.
    Actions,
    Act(usize),
    ActClose,
}

/// A short name being typed, in place of the search.
pub struct Naming {
    item: Item,
    pub text: String,
}

pub struct App {
    pub win: Window,
    pub sh: Rc<Shared>,
    pub gfx: Rc<Gfx>,
    pub theme: Theme,
    pub query: String,
    pub rows: Vec<Item>,
    pub sel: usize,
    /// How far the list is scrolled, and where each result is in it.
    pub scroll: f32,
    lines: Vec<Line>,
    list_h: f32,
    pub hits: Hits<Hit>,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    /// The actions of the selected result, when their list is open, and the one the arrows are on.
    pub acts: Option<Vec<actions::Entry>>,
    pub act_sel: usize,
    pub naming: Option<Naming>,
    /// Where the list of actions opens (a right click), else beside the result.
    act_at: Option<Pt>,
    /// Where the mouse was when that list opened, until it moves: a mouse at rest under it chooses nothing.
    act_rest: Option<(i32, i32)>,
    /// The scroll bar is dragged: where in its thumb.
    drag: Option<f32>,
    pub apps: Vec<apps::App>,
    pub apps_ready: bool,
    apps_loading: bool,
    apps_at: Option<Instant>,
    pub file_hits: Vec<files::Hit>,
    file_gen: u64,
    /// The windows open when the box came up.
    pub open: Vec<Open>,
    /// Something arrived while the list of actions was open: the results are computed again when it closes.
    late: bool,
    /// What went wrong, said in the foot until the next key.
    pub notice: Option<Cow<'static, str>>,
    /// Which opening is waited for (`open_with`): only the last one asked, and none once the box is gone.
    opening: u32,
    /// How far down the box is on its screen, how high its list can be there (`fit`).
    top: f32,
    pub list_max: f32,
    icons: HashMap<(String, u32), Option<Rc<Pixels>>>,
    asked: HashSet<(String, u32)>,
    worker: shell_icons::Worker,
    /// The size of the interface the box is drawn at.
    zoom: f32,
    pub visible: bool,
    active_seen: bool,
    /// Shown without the keyboard (tests): focus changes elsewhere do not close it.
    quiet_show: bool,
    shown_at: Option<Instant>,
    /// Time from the call to the first image of the box, the last time it was shown.
    pub show_ms: Option<f64>,
    pub shows: u32,
    pub height: f32,
    pub quitting: bool,
}

pub fn with_app(h: &mut dyn Handler) -> Option<&mut App> {
    h.as_any().downcast_mut::<App>()
}

impl App {
    pub fn new(win: Window, gfx: Rc<Gfx>, sh: Rc<Shared>) -> App {
        let theme = theme_for(&sh.set.borrow());
        let sender = win.sender();
        let worker = shell_icons::start(Box::new(move |name, px, pixels| {
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.icons.insert((name, px), pixels.map(Rc::new));
                    if app.visible {
                        cx.repaint();
                    }
                }
            });
        }));
        let mut app = App {
            win,
            sh,
            gfx,
            theme,
            query: String::new(),
            rows: vec![],
            sel: 0,
            scroll: 0.0,
            lines: vec![],
            list_h: 0.0,
            hits: Hits::default(),
            hover: None,
            pressed: None,
            acts: None,
            act_sel: 0,
            naming: None,
            act_at: None,
            act_rest: None,
            drag: None,
            apps: vec![],
            apps_ready: false,
            apps_loading: false,
            apps_at: None,
            file_hits: vec![],
            file_gen: 0,
            open: vec![],
            late: false,
            notice: None,
            opening: 0,
            top: 0.0,
            list_max: LIST_MAX,
            icons: HashMap::new(),
            asked: HashSet::new(),
            worker,
            zoom: plume_ui::window::zoom(),
            visible: false,
            active_seen: false,
            quiet_show: false,
            shown_at: None,
            show_ms: None,
            shows: 0,
            height: BAR_H + FOOT_H,
            quitting: false,
        };
        app.load_apps();
        app
    }

    /// Reads the installed apps again, on a worker thread.
    fn load_apps(&mut self) {
        if self.apps_loading {
            return;
        }
        self.apps_loading = true;
        let sender = self.win.sender();
        let picks = self.sh.history.borrow().items();
        std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
            }
            let list = apps::load();
            let gone = apps::gone(picks, &list);
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.on_apps(list, gone, cx);
                }
            });
        });
    }

    /// Reads the open windows, on a thread of its own: the box does not wait for them.
    fn load_windows(&mut self) {
        if !self.sh.set.borrow().windows {
            self.open.clear();
            return;
        }
        let sender = self.win.sender();
        std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
            }
            let list = open_windows::list();
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.open = list;
                    app.arrived(cx);
                }
            });
        });
    }

    /// New results may be there; the list of actions is not taken away from under the keys.
    fn arrived(&mut self, cx: &mut Cx) {
        if self.acts.is_some() || self.naming.is_some() {
            self.late = true;
        } else if self.visible {
            self.refresh(true, cx);
        }
    }

    /// The apps as they are now; `gone`: the picks remembered which exist no more.
    fn on_apps(&mut self, list: Vec<apps::App>, gone: Vec<Item>, cx: &mut Cx) {
        self.apps_loading = false;
        self.apps_ready = true;
        self.apps_at = Some(Instant::now());
        // their icons are fetched now, so the box shows them at once
        let px = self.icon_px();
        for a in &list {
            self.ask_icon(&a.target, px, false);
        }
        {
            let mut hist = self.sh.history.borrow_mut();
            let before = (hist.picks.len(), hist.names.len());
            gone.iter().for_each(|i| hist.gone(&i.key()));
            let mut changed = (hist.picks.len(), hist.names.len()) != before;
            // picked under its other address by an earlier version
            for a in &list {
                let Some(twin) = &a.twin else { continue };
                let old = Item { target: twin.clone(), ..app_item(a) }.key();
                if hist.picks.contains_key(&old) || hist.name_of(&old).is_some() {
                    hist.rename(&old, &app_item(a));
                    changed = true;
                }
            }
            drop(hist);
            if changed {
                self.sh.save_history();
            }
        }
        self.apps = list;
        self.arrived(cx);
    }

    pub fn on_files(&mut self, generation: u64, hits: Vec<files::Hit>, cx: &mut Cx) {
        if generation == 0 {
            // the folders have been read: what is typed is searched again, and the foot no longer says that they are read
            self.search_files();
            return cx.repaint();
        }
        if generation != self.file_gen || self.recent_mode() {
            return;
        }
        self.file_hits = hits;
        self.arrived(cx);
    }

    fn icon_px(&self) -> u32 {
        (ICON * self.win.scale()).round() as u32
    }

    fn ask_icon(&mut self, name: &str, px: u32, urgent: bool) {
        let key = (name.to_string(), px);
        if !name.is_empty() && !self.icons.contains_key(&key) && self.asked.insert(key) {
            self.worker.ask(name, px, urgent);
        }
    }

    // ───────────────────────── results ─────────────────────────

    fn recent_mode(&self) -> bool {
        self.query.trim().is_empty()
    }

    /// Where the list is in the box.
    fn list_area(&self) -> Rect {
        rect(0.0, BAR_H + PAD, W, self.list_h.min(self.list_max))
    }

    fn max_scroll(&self) -> f32 {
        (self.list_h - self.list_max).max(0.0)
    }

    fn wanted_height(&self) -> f32 {
        let h = if self.rows.is_empty() { BAR_H + FOOT_H } else { self.list_area().bottom() + PAD + FOOT_H };
        // the list of actions needs its room, even over one result
        match &self.acts {
            Some(a) => h.max(BAR_H + a.len() as f32 * parts::MENU_ROW + 12.0 + 2.0 * PAD + FOOT_H),
            None => h,
        }
    }

    /// How many icons are kept (the test socket).
    #[cfg(feature = "test-hook")]
    pub fn icons_kept(&self) -> usize {
        self.icons.len()
    }

    /// The first result seen (the test socket).
    #[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
    pub fn top(&self) -> usize {
        self.lines.iter().position(|l| l.y + l.h > self.scroll + 1.0).unwrap_or(0)
    }

    /// Computes the results again. `keep`: the selected result stays selected if it is still there.
    pub fn refresh(&mut self, keep: bool, cx: &mut Cx) {
        self.acts = None;
        self.late = false;
        let old = self.rows.get(self.sel).map(|i| i.key());
        let set = self.sh.set.borrow().clone();
        let from = Sources { apps: &self.apps, found: &self.file_hits, open: &self.open };
        self.rows = results(&self.query, &set, from, &self.sh.history.borrow(), french(), rank::now());
        // the selection follows its result only if it was moved there: results that arrive late (files, apps)
        // must not leave the top one unselected
        let moved = self.sel > 0;
        self.sel = 0;
        if keep
            && moved
            && let Some(k) = old
            && let Some(i) = self.rows.iter().position(|r| r.key() == k)
        {
            self.sel = i;
        }
        let pinned = self.recent_mode().then(|| {
            let hist = self.sh.history.borrow();
            self.rows.iter().filter(|r| hist.is_pinned(&r.key())).count()
        });
        (self.lines, self.list_h) = lines(&self.rows, pinned);
        self.scroll = 0.0;
        self.keep_in_view();
        let px = self.icon_px();
        let wanted: Vec<String> = self.rows.iter().map(|r| r.icon.clone()).collect();
        for name in wanted {
            self.ask_icon(&name, px, true);
        }
        self.resize(cx);
        cx.repaint();
    }

    fn resize(&mut self, cx: &mut Cx) {
        let h = self.wanted_height();
        if (h - self.height).abs() > 0.5 {
            self.height = h;
            if self.visible {
                let hwnd = self.win.hwnd;
                cx.after(move |_| sys::set_height(hwnd, W, h));
            }
        }
    }

    fn keep_in_view(&mut self) {
        let Some(l) = self.lines.get(self.sel) else { return };
        // the title of its group with it; the very first row brings the top of the list back
        let top = if l.head.is_some() { l.y - HEAD_H } else { l.y };
        if top < self.scroll {
            self.scroll = top.max(0.0);
        } else if l.y + l.h > self.scroll + self.list_max {
            self.scroll = l.y + l.h - self.list_max;
        }
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
    }

    fn move_sel(&mut self, d: i32, cx: &mut Cx) {
        if self.rows.is_empty() {
            return;
        }
        let n = self.rows.len() as i32;
        let to = self.sel as i32 + d;
        // one row past the end comes back to the other side; a page stops there
        self.sel = if d.abs() == 1 { to.rem_euclid(n) } else { to.clamp(0, n - 1) } as usize;
        self.keep_in_view();
        // the keyboard stays in the field: a screen reader hears which result is chosen
        plume_ui::access::say(self.win.hwnd, &self.rows[self.sel].title);
        cx.repaint();
    }

    // ───────────────────────── the actions of a result ─────────────────────────

    /// What can be done with the selected result.
    fn actions_of_sel(&self) -> Vec<actions::Entry> {
        let Some(item) = self.rows.get(self.sel) else { return vec![] };
        let hist = self.sh.history.borrow();
        let key = item.key();
        actions::of(item, hist.picks.contains_key(&key), hist.is_pinned(&key), hist.name_of(&key).is_some(), &self.sh.set.borrow().engine)
    }

    pub fn open_actions(&mut self, at: Option<Pt>, cx: &mut Cx) {
        let list = self.actions_of_sel();
        if list.is_empty() {
            return;
        }
        self.acts = Some(list);
        self.act_sel = 0;
        self.act_rest = sys::mouse();
        self.act_at = at;
        self.hover = None;
        self.resize(cx);
        cx.repaint();
    }

    fn close_actions(&mut self, cx: &mut Cx) {
        if self.acts.take().is_some() {
            if self.late {
                return self.refresh(true, cx);
            }
            self.resize(cx);
            cx.repaint();
        }
    }

    /// Says what went wrong, in the foot; the box comes back if it had gone.
    fn fail(&mut self, words: &'static str, cx: &mut Cx) {
        if !self.visible {
            self.show(!sys::test_mode(), cx);
        }
        self.notice = Some(words.into());
        plume_ui::access::say(self.win.hwnd, words);
        cx.repaint();
    }

    /// Runs one action of the selected result.
    pub fn run(&mut self, act: Act, cx: &mut Cx) {
        let Some(item) = self.rows.get(self.sel).cloned() else { return };
        self.acts = None;
        match act {
            Act::Cancel => return cx.repaint(),
            Act::Confirm => return self.command(&item, cx),
            Act::Open => return self.open_selected(false, cx),
            Act::Folder => return self.open_selected(true, cx),
            Act::Admin | Act::With => return self.start(item, act, cx),
            Act::Pin | Act::Unpin => {
                self.sh.history.borrow_mut().pin(&item, act == Act::Pin, rank::now());
                self.sh.save_history();
                return self.refresh(true, cx);
            }
            Act::Name => return self.begin_name(item, cx),
            Act::Unname => {
                self.sh.history.borrow_mut().name(&item, "");
                self.sh.save_history();
                return self.refresh(true, cx);
            }
            Act::Forget => {
                self.sh.history.borrow_mut().forget(&item.key());
                self.sh.save_history();
                let sel = self.sel;
                self.refresh(true, cx);
                self.sel = sel.min(self.rows.len().saturating_sub(1));
                self.keep_in_view();
                return;
            }
            _ => {}
        }
        let copied = match act {
            Act::CopyPath => Some(sys::link_target(&item.target).unwrap_or_else(|| item.target.clone())),
            Act::CopyLine => Some(format!("{} {}", item.sub, item.target)),
            _ => None,
        };
        if let Some(text) = copied {
            return copy(text, cx);
        }
        let q = self.query.trim().to_string();
        if let Act::Engine(i) = act {
            return self.start(Item { target: crate::settings::search_url(i, &q), ..item }, Act::Open, cx);
        }
        self.hide(cx);
        cx.after(move |_| {
            if act == Act::CloseWindow {
                open_windows::close(&item.target);
            }
        });
    }

    /// The field takes the short name of a result, Enter keeps it; the search comes back after it.
    fn begin_name(&mut self, item: Item, cx: &mut Cx) {
        let words = fill(tr("Short name of {name}"), &[&item.title]);
        plume_ui::access::say(self.win.hwnd, &words);
        self.naming = Some(Naming { item, text: String::new() });
        let (field, style) = (self.field_rect(), EditStyle { placeholder: words, ..self.edit_style() });
        cx.after(move |w| w.edit_show(field, "", &style));
        self.resize(cx);
        cx.repaint();
    }

    fn end_name(&mut self, keep: bool, cx: &mut Cx) {
        let Some(n) = self.naming.take() else { return };
        if keep && !n.text.trim().is_empty() {
            self.sh.history.borrow_mut().name(&n.item, &n.text);
            self.sh.save_history();
        }
        let (field, style, query) = (self.field_rect(), self.edit_style(), self.query.clone());
        cx.after(move |w| w.edit_show(field, &query, &style));
        self.refresh(true, cx);
    }

    /// Runs a command of Windows, once the box is away.
    fn command(&mut self, item: &Item, cx: &mut Cx) {
        let Some(c) = Command::of(&item.target) else { return };
        self.hide(cx);
        cx.after(move |w| {
            if !commands::run(c, w.hwnd) {
                said(w, tr("Windows refused"));
            }
        });
    }

    fn search_files(&mut self) {
        let q = self.query.trim().to_string();
        if !self.sh.set.borrow().files || q.chars().count() < 2 {
            return;
        }
        self.file_gen += 1;
        self.sh.files.search(self.file_gen, &q);
    }

    /// Opens the selected result (`reveal`: its folder, with it selected).
    pub fn open_selected(&mut self, reveal: bool, cx: &mut Cx) {
        let Some(item) = self.rows.get(self.sel).cloned() else { return };
        // "open its folder" is not offered where there is no folder to show (an app of Windows' Apps folder)
        if reveal && !can_reveal(&item) {
            return;
        }
        match item.kind {
            Kind::Calc => return copy(item.target, cx),
            Kind::Command => {
                if let Some(list) = Command::of(&item.target).and_then(actions::confirm) {
                    // the question; the keyboard is on "Cancel"
                    self.act_sel = list.len() - 1;
                    self.acts = Some(list);
                    self.act_at = None;
                    self.act_rest = sys::mouse();
                    self.hover = None;
                    plume_ui::access::say(self.win.hwnd, tr("Cancel"));
                    self.resize(cx);
                    return cx.repaint();
                }
                return self.command(&item, cx);
            }
            // (while the box is in front: only then does Windows let it hand the keyboard over)
            Kind::Window => {
                return cx.after(move |w| {
                    if open_windows::switch_to(&item.target) {
                        w.with(|h, cx| with_app(h).map(|a| a.hide(cx)));
                    } else {
                        said(w, tr("This window is closed"));
                    }
                });
            }
            _ => {}
        }
        self.start(item, if reveal { Act::Folder } else { Act::Open }, cx);
    }

    /// Opens `item` as `act` says (Open, Folder, Admin, With), if it is still there; the box goes first. All that asks the
    /// disk or Windows is done apart: the box waits for nothing, and Esc still closes it, for nothing to open.
    fn start(&mut self, item: Item, act: Act, cx: &mut Cx) {
        self.opening += 1;
        let (mine, sender) = (self.opening, cx.sender());
        sys::apart(move || {
            // a file, or the shortcut of an app: is it still there?
            let at = apps::whereabouts(&item.target);
            let (tx, rx) = std::sync::mpsc::channel();
            let it = item.clone();
            sender.send(move |h, cx| {
                let Some(app) = with_app(h).filter(|a| a.opening == mine) else { return };
                app.leave_for(&it, at, cx);
                // (once the box is away: what opens must come in front, not the window that was under the box)
                cx.after(move |_| tx.send(()).unwrap_or(()));
            });
            if rx.recv().is_err() || at != Whereabouts::Here {
                return;
            }
            let done = match act {
                Act::Folder => sys::reveal(Path::new(&item.target)),
                Act::Admin => sys::run_as_admin(&item.target),
                Act::With => sys::open_with(&item.target),
                _ => sys::open(&item.target),
            };
            if !done {
                sender.send(move |h, cx| {
                    if let Some(app) = with_app(h).filter(|a| !a.visible) {
                        app.fail(tr("Windows refused"), cx);
                    }
                });
            }
        });
    }

    /// `item` is about to be opened: it is remembered and the box goes; or it exists no more: it is forgotten, and the
    /// box says so. When it is its disk that is not there, the box says the same and nothing is forgotten.
    fn leave_for(&mut self, item: &Item, at: Whereabouts, cx: &mut Cx) {
        if at == Whereabouts::Away {
            return self.fail(tr("It is no longer there"), cx);
        }
        if at == Whereabouts::Gone {
            self.sh.history.borrow_mut().gone(&item.key());
            self.sh.save_history();
            self.file_hits.retain(|h| h.path.as_os_str() != item.target.as_str());
            self.apps.retain(|a| a.target != item.target);
            self.refresh(false, cx);
            return self.fail(tr("It is no longer there"), cx);
        }
        if item.remembered() {
            self.sh.history.borrow_mut().record(&self.query, item, rank::now());
            self.sh.save_history();
        }
        self.hide(cx);
    }

    // ───────────────────────── showing ─────────────────────────

    fn edit_style(&self) -> EditStyle {
        EditStyle {
            fg: self.theme.t1,
            bg: surface(&self.theme),
            size: 19.0,
            select: None,
            placeholder: tr("Search apps, files, settings…").into(),
            password: false,
            multiline: false,
        }
    }

    fn field_rect(&self) -> Rect {
        rect(52.0, (BAR_H - 30.0) / 2.0, W - 52.0 - 20.0, 30.0)
    }

    /// Brings the box up (`activate`: it takes the keyboard; tests show it without).
    pub fn show(&mut self, activate: bool, cx: &mut Cx) {
        self.shown_at = Some(Instant::now());
        self.shows += 1;
        self.sh.found_again();
        self.sh.follow_suite();
        self.sh.files.shown();
        let zoom = plume_ui::window::zoom();
        let resized = std::mem::replace(&mut self.zoom, zoom) != zoom;
        self.theme = theme_for(&self.sh.set.borrow());
        self.query.clear();
        self.naming = None;
        self.file_hits.clear();
        self.notice = self.no_shortcut();
        self.open.clear();
        self.load_windows();
        (self.top, self.list_max) = fit(sys::room());
        self.visible = true;
        self.active_seen = false;
        self.quiet_show = !activate;
        self.hover = None;
        if self.apps_at.is_none_or(|t| t.elapsed() > APPS_FRESH) {
            self.load_apps();
        }
        self.refresh(false, cx);
        self.height = self.wanted_height();
        let (hwnd, h, top, field, style) = (self.win.hwnd, self.height, self.top, self.field_rect(), self.edit_style());
        let dark = self.theme.dark;
        cx.after(move |win| {
            win.set_dark(dark);
            if resized {
                win.rezoom();
            }
            sys::place(hwnd, W, h, top, activate);
            win.edit_show(field, "", &style);
            sys::watch_field(hwnd);
            unsafe {
                let _ = windows::Win32::Graphics::Gdi::UpdateWindow(hwnd);
            }
        });
    }

    /// The shortcut belongs to another app: it is tried again, that app may have left it, and else the box says it (it was
    /// opened another way, the person wonders why).
    fn no_shortcut(&self) -> Option<Cow<'static, str>> {
        if self.sh.hotkey_ok.get() || self.sh.settings_win.get().is_some() {
            return None;
        }
        let set = self.sh.set.borrow();
        self.sh.hotkey_ok.set(sys::take_hotkey(self.win.hwnd, &set.hotkey));
        let name = sys::Hotkey::parse(&set.hotkey).map_or(set.hotkey.clone(), |h| h.shown());
        (!self.sh.hotkey_ok.get()).then(|| format!("{name} \u{b7} {}", tr("Another app already uses this shortcut: choose another one")).into())
    }

    pub fn hide(&mut self, cx: &mut Cx) {
        if !self.visible {
            return;
        }
        self.visible = false;
        self.opening += 1;
        self.query.clear();
        self.rows.clear();
        self.lines.clear();
        self.file_hits.clear();
        self.open.clear();
        self.notice = None;
        self.hover = None;
        self.pressed = None;
        self.acts = None;
        self.naming = None;
        self.drag = None;
        let apps: HashSet<&str> = self.apps.iter().map(|a| a.target.as_str()).chain([shell_icons::SETTINGS_APP]).collect();
        // (one that Windows could not give is asked again the next time: the session may have been too young)
        let asked = &mut self.asked;
        self.icons.retain(|k, v| v.is_some() || !asked.remove(k));
        let fewer = keep_icons(&mut self.icons, &mut self.asked, |name| apps.contains(name));
        let hwnd = self.win.hwnd;
        cx.after(move |win| {
            win.edit_set_text("");
            win.edit_hide();
            sys::hide(hwnd);
            // (the graphics card's copies of these icons too; the next image makes those it shows again)
            if fewer {
                win.rest();
            }
        });
    }

    pub fn toggle(&mut self, cx: &mut Cx) {
        if self.visible && sys::visible(self.win.hwnd) {
            self.hide(cx);
        } else {
            self.show(true, cx);
        }
    }

    pub fn open_settings(&mut self, cx: &mut Cx) {
        self.hide(cx);
        let (gfx, sh) = (self.gfx.clone(), self.sh.clone());
        cx.after(move |_| settings_ui::open(&gfx, &sh, true));
    }

    pub fn quit(&mut self, cx: &mut Cx) {
        self.quitting = true;
        self.hide(cx);
        let sh = self.sh.clone();
        cx.after(move |win| {
            sh.files.stop();
            sys::unregister_hotkey(win.hwnd);
            sys::tray_remove(win.hwnd);
            if let Some(s) = sh.settings_win.take() {
                s.close();
            }
            win.close();
        });
    }

    // ───────────────────────── drawing ─────────────────────────

    fn draw_icon(&mut self, c: &mut Canvas, item: &Item, r: Rect) {
        let t = self.theme.clone();
        let px = (r.w * c.scale()).round() as u32;
        let key = (item.icon.clone(), px);
        if let Some(Some(p)) = self.icons.get(&key).or_else(|| self.icons.get(&(item.icon.clone(), self.icon_px()))) {
            let p = p.clone();
            let mut hs = std::collections::hash_map::DefaultHasher::new();
            (&p.data.len(), &item.icon, p.w).hash(&mut hs);
            let gfx = self.gfx.clone();
            c.image(hs.finish(), r, 1.0, || unsafe {
                gfx.wic.CreateBitmapFromMemory(p.w, p.h, &GUID_WICPixelFormat32bppPBGRA, p.w * 4, &p.data).ok().and_then(|b| b.cast().ok())
            });
            return;
        }
        // the kind's own icon until the shell's arrives
        let (ic, tinted) = match item.kind {
            Kind::App => (&APPS, false),
            Kind::File => (&icons::FILE, false),
            Kind::Folder => (&icons::FOLDER, false),
            Kind::Setting => (&icons::GEAR, false),
            Kind::Calc => (&CALC, true),
            Kind::Web => (&GLOBE, true),
            Kind::Window => (&WINDOW, false),
            Kind::Command => (Command::of(&item.target).map_or(&icons::GEAR, Command::icon), true),
        };
        c.fill_round(r, 9.0, if tinted { t.accent.fade(0.16) } else { t.fill });
        c.icon(ic, r.centered(18.0, 18.0), if tinted { t.accent } else { t.t2 });
    }

    fn kind_label(k: Kind) -> &'static str {
        match k {
            Kind::App => tr("App"),
            Kind::File => tr("File"),
            Kind::Folder => tr("Folder"),
            Kind::Setting => tr("Setting"),
            Kind::Calc => tr("Calculator"),
            Kind::Web => tr("Web"),
            Kind::Window => tr("Window"),
            Kind::Command => tr("Command"),
        }
    }

    /// A title with the letters that match what is typed in the accent colour; a title too long ends in "…".
    fn paint_title(c: &mut Canvas, title: &str, on: &[bool], r: Rect, font: Font, ink: Color, lit: Color) {
        if !on.contains(&true) {
            return c.text(title, r, font, ink, Align::Left);
        }
        let mut before = String::new();
        let mut run = String::new();
        let mut run_on = on[0];
        let put = |c: &mut Canvas, before: &str, run: &str, on: bool| {
            let x = if before.is_empty() { 0.0 } else { c.text_width(before, font) };
            if x < r.w - 8.0 {
                c.text(run, rect(r.x + x, r.y, r.w - x, r.h), font, if on { lit } else { ink }, Align::Left);
            }
        };
        for (i, ch) in title.chars().enumerate() {
            let m = on.get(i).copied().unwrap_or(false);
            if m != run_on {
                put(c, &before, &run, run_on);
                before.push_str(&run);
                run.clear();
                run_on = m;
            }
            run.push(ch);
        }
        put(c, &before, &run, run_on);
    }

    fn paint_row(&mut self, c: &mut Canvas, i: usize, r: Rect) {
        let t = self.theme.clone();
        let item = self.rows[i].clone();
        let selected = i == self.sel;
        let hit = Hit::Row(i);
        self.hits.add(r, hit.clone());
        let st = St::of(&hit, self.hover.as_ref(), self.pressed.as_ref()).on(selected);
        let name = if item.kind == Kind::Calc { format!("{} {}", item.sub, item.title) } else { item.title.clone() };
        c.list_row(r, &name, st, selected, &hit);
        // (the row's own colour under the letters)
        let under = if selected { t.accent.fade(if t.dark { 0.24 } else { 0.16 }).over(surface(&t)) } else { surface(&t) };
        let lit = parts::readable(t.accent, under);
        if item.kind == Kind::Calc {
            // the answer, large
            let tile = rect(r.x + 16.0, r.y + (r.h - 44.0) / 2.0, 44.0, 44.0);
            c.fill_round(tile, 12.0, t.accent.fade(0.18));
            c.icon(&CALC, tile.centered(22.0, 22.0), lit);
            let x = tile.right() + 16.0;
            let keep = Self::cap_w(c, "\u{21b5}", tr("Copy")) + 24.0;
            let w = r.right() - x - keep;
            c.text(&item.sub, rect(x, r.y + 18.0, w, 20.0), Font::Body, t.t2, Align::Left);
            c.text(&item.title, rect(x, r.y + 40.0, w, 34.0), Font::Hero, t.t1, Align::Left);
            if selected {
                Self::cap(c, &t, r.right() - keep + 8.0, r.y + r.h / 2.0, "\u{21b5}", tr("Copy"));
            }
            return;
        }
        let ir = rect(r.x + 12.0, r.y + (r.h - 28.0) / 2.0, 28.0, 28.0);
        self.draw_icon(c, &item, ir);
        let tx = ir.right() + 12.0;
        // which kind it is, where no title of group says it
        let mut right = r.right() - 14.0;
        if self.recent_mode() || i == 0 && item.kind != Kind::Web {
            let label = Self::kind_label(item.kind);
            let w = c.text_width(label, Font::Small).ceil() + 2.0;
            c.text(label, rect(right - w, r.y, w, r.h), Font::Small, t.t3, Align::Right);
            right -= w + 12.0;
        }
        // the short name it answers to
        let name = self.sh.history.borrow().name_of(&item.key()).map(str::to_string);
        if let Some(name) = name {
            let w = (c.text_width(&name, Font::SmallBold).ceil() + 14.0).clamp(22.0, 160.0);
            let k = rect(right - w, r.y + r.h / 2.0 - 10.0, w, 20.0);
            c.fill_round(k, 6.0, t.fill);
            c.stroke_round(k, 6.0, t.ring, 1.0);
            c.text(&name, k.inset_xy(6.0, 0.0), Font::SmallBold, t.t2, Align::Center);
            right -= w + 12.0;
        }
        let tw = (right - tx).max(40.0);
        let sub = has_sub(&item);
        let ty = if sub { r.y + 5.0 } else { r.y + (r.h - 20.0) / 2.0 };
        let on = if item.kind == Kind::Web { vec![] } else { marks(&fold(self.query.trim()), &item.title) };
        // (a screen reader hears the row's name, not the pieces of its title)
        c.secret(|c| Self::paint_title(c, &item.title, &on, rect(tx, ty, tw, 20.0), Font::Title, t.t1, lit));
        if sub {
            c.text(&item.sub, rect(tx, r.y + 26.0, tw, 16.0), Font::Small, t.t3, Align::Left);
        }
    }

    /// The width of a key and what it does.
    fn cap_w(c: &mut Canvas, keys: &str, label: &str) -> f32 {
        c.text_width(keys, Font::SmallBold).ceil() + 14.0 + 7.0 + c.text_width(label, Font::Small).ceil()
    }

    /// A key drawn as a key, and what it does. Returns where the next one goes.
    fn cap(c: &mut Canvas, t: &Theme, x: f32, cy: f32, keys: &str, label: &str) -> f32 {
        let kw = (c.text_width(keys, Font::SmallBold).ceil() + 14.0).max(22.0);
        let k = rect(x, cy - 10.0, kw, 20.0);
        c.fill_round(k, 6.0, t.fill);
        c.stroke_round(k, 6.0, t.ring, 1.0);
        c.text(keys, k, Font::SmallBold, t.t2, Align::Center);
        let lw = c.text_width(label, Font::Small).ceil() + 2.0;
        c.text(label, rect(k.right() + 7.0, cy - 10.0, lw, 20.0), Font::Small, t.t2, Align::Left);
        k.right() + 7.0 + lw + 16.0
    }

    fn paint_box(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let t = self.theme.clone();
        c.skin(&t);
        c.clear(surface(&t));
        if plume_ui::look::glass() {
            // (on glass the search line is a field of frosted glass: the letters of Windows' text field sit on its
            // calm surface rather than on the colours of the background)
            c.fill_round(rect(10.0, 9.0, w - 20.0, BAR_H - 18.0), 12.0, t.solid);
        }
        self.hits.clear();
        self.hits.add(rect(0.0, 0.0, w, BAR_H), Hit::Field);
        let (sign, lit) = match &self.naming {
            Some(_) => (&icons::PENCIL, true),
            None => (&icons::SEARCH, !self.query.is_empty()),
        };
        c.icon(sign, rect(20.0, (BAR_H - 18.0) / 2.0, 18.0, 18.0), if lit { t.accent } else { t.t3 });
        if !self.rows.is_empty() {
            c.hline(0.0, BAR_H, w, t.sep);
        }
        let area = self.list_area();
        self.scroll = self.scroll.clamp(0.0, self.max_scroll());
        c.clip(area);
        for (i, l) in self.lines.clone().into_iter().enumerate() {
            let y = area.y + l.y - self.scroll;
            if y + l.h < area.y || y - HEAD_H > area.bottom() || i >= self.rows.len() {
                continue;
            }
            if let Some(head) = l.head {
                c.text(tr(head), rect(PAD + 12.0, y - HEAD_H + 4.0, w - 2.0 * PAD - 24.0, HEAD_H - 6.0), Font::SmallBold, t.t3, Align::Left);
            }
            self.paint_row(c, i, rect(PAD, y, w - 2.0 * PAD, l.h));
        }
        c.unclip();
        let mut st = St::of(&Hit::Scrollbar, self.hover.as_ref(), None);
        st.down = self.drag.is_some();
        if let Some(r) = c.scroll_bar(area, self.list_h, self.scroll, st, &Hit::Scrollbar) {
            self.hits.add(r, Hit::Scrollbar);
        }
        self.paint_foot(c, w, h);
        self.paint_actions(c, w, h);
    }

    /// The foot: what the keys do for the selected result, and the settings.
    fn paint_foot(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let t = self.theme.clone();
        let fy = h - FOOT_H;
        c.fill(rect(0.0, fy, w, FOOT_H), surface(&t));
        c.hline(0.0, fy, w, t.sep);
        let cy = fy + FOOT_H / 2.0;
        let gear = rect(w - 40.0, cy - 14.0, 28.0, 28.0);
        let gst = St::of(&Hit::Gear, self.hover.as_ref(), self.pressed.as_ref());
        c.btn(gear, &Btn::round(&icons::GEAR, tr("Settings")), gst, &Hit::Gear);
        self.hits.add(gear, Hit::Gear);
        let mut right = gear.x - 8.0;
        if self.sh.files.building.load(std::sync::atomic::Ordering::Relaxed) && self.sh.set.borrow().files {
            let words = tr("Indexing files…");
            let iw = c.text_width(words, Font::Small).ceil() + 4.0;
            c.text(words, rect(right - iw, fy, iw, FOOT_H), Font::Small, t.t3, Align::Right);
            right -= iw + 12.0;
        }
        if let Some(words) = self.notice.clone() {
            let ink = parts::readable(t.orange, surface(&t));
            let r = rect(20.0, fy, right - 20.0, FOOT_H);
            c.text(&words, r, Font::SmallBold, ink, Align::Left);
            // (the shortcut is chosen in the settings)
            if !self.sh.hotkey_ok.get() {
                self.hits.add(r, Hit::Gear);
            }
            return;
        }
        if self.naming.is_some() {
            let x = Self::cap(c, &t, 16.0, cy, "\u{21b5}", tr("Save"));
            Self::cap(c, &t, x, cy, "Esc", tr("Cancel"));
            return;
        }
        if self.rows.is_empty() {
            let words = if self.recent_mode() { tr("Type to search apps, files and settings, or to calculate") } else { tr("Nothing found") };
            c.text(words, rect(20.0, fy, right - 20.0, FOOT_H), Font::Small, t.t2, Align::Left);
            return;
        }
        let list = self.actions_of_sel();
        let mut x = 16.0;
        // the first two that have keys; the whole list is one key further
        for e in list.iter().filter(|e| !e.keys.is_empty()).take(2) {
            if x + Self::cap_w(c, e.keys, &e.label) > right - 90.0 {
                break;
            }
            x = Self::cap(c, &t, x, cy, e.keys, &e.label);
        }
        if list.len() > 1 {
            let (keys, label) = ("Tab", tr("Actions"));
            let r = rect(x - 5.0, cy - 14.0, Self::cap_w(c, keys, label) + 12.0, 28.0);
            if r.right() < right {
                if self.hover == Some(Hit::Actions) || self.acts.is_some() {
                    c.fill_round(r, 8.0, t.hover);
                }
                Self::cap(c, &t, x, cy, keys, label);
                c.note(r, parts::Role::Button, label, St::default(), &Hit::Actions);
                self.hits.add(r, Hit::Actions);
            }
        }
    }

    /// The open list of actions, beside its result.
    fn paint_actions(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(list) = &self.acts else { return };
        let items: Vec<MenuItem> = list
            .iter()
            .map(|e| MenuItem { icon: Some(e.icon), keys: e.keys, danger: matches!(e.act, Act::Forget | Act::Confirm), ..MenuItem::new(&e.label) })
            .collect();
        let ids: Vec<Hit> = (0..items.len()).map(Hit::Act).collect();
        let area = self.list_area();
        let row = self.lines.get(self.sel).map_or(area.y, |l| area.y + l.y - self.scroll);
        let (mw, mh) = c.menu_size(&items);
        // against the right edge, at the height of the row, always above the foot
        let at = self.act_at.map_or(pt(w - mw - 16.0, row + 6.0), |p| pt(p.x.min(w - mw - 12.0), p.y));
        let at = pt(at.x.max(12.0), at.y.min(h - FOOT_H - mh - 4.0).max(BAR_H + 4.0));
        self.hits.add(rect(0.0, 0.0, w, h), Hit::ActClose);
        for (r, id) in c.menu(at, (w, h), &items, Some(self.act_sel), &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
    }

    /// The keys, from the field or the window. `end`: the text cursor is after the last letter.
    pub fn on_key(&mut self, vk: u16, mods: Mods, end: bool, cx: &mut Cx) -> bool {
        // (AltGr is Ctrl and Alt together: it writes a letter, it is no shortcut)
        let mods = Mods { ctrl: mods.ctrl && !mods.alt, ..mods };
        if !matches!(vk, 0x10..=0x12) && self.notice.take().is_some() {
            cx.repaint();
        }
        if self.naming.is_some() {
            match vk {
                0x0D => self.end_name(true, cx),
                0x1B => self.end_name(false, cx),
                // (the keys that go about the list, the menu key, Ctrl+Shift+C)
                0x09 | 0x21 | 0x22 | 0x26 | 0x28 | 0x5D => {}
                0x43 if mods.ctrl && mods.shift => {}
                _ => return false,
            }
            return true;
        }
        if let Some(n) = self.acts.as_ref().map(|a| a.len()) {
            match vk {
                0x26 => self.act_sel = (self.act_sel + n - 1) % n,
                0x28 => self.act_sel = (self.act_sel + 1) % n,
                0x0D if !mods.ctrl => {
                    let act = self.acts.as_ref().map(|a| a[self.act_sel.min(n - 1)].act);
                    if let Some(act) = act {
                        self.run(act, cx);
                    }
                }
                0x1B | 0x09 | 0x25 => self.close_actions(cx),
                0x27 => {}
                _ => {
                    // its keys work with the list open too; a letter goes on typing
                    if !(mods.ctrl && self.shortcut(vk, mods, cx)) {
                        return false;
                    }
                }
            }
            if let Some(e) = self.acts.as_ref().and_then(|a| a.get(self.act_sel)) {
                plume_ui::access::say(self.win.hwnd, &e.label);
            }
            cx.repaint();
            return true;
        }
        match vk {
            0x0D if mods.ctrl && mods.shift => return self.shortcut(vk, mods, cx),
            0x0D => self.open_selected(mods.ctrl, cx),
            0x1B => self.hide(cx),
            0x26 => self.move_sel(-1, cx),
            0x28 => self.move_sel(1, cx),
            // the actions of the result: Tab, the menu key, or the right arrow at the end of the text
            0x09 if mods.shift => self.move_sel(-1, cx),
            0x09 | 0x5D => self.open_actions(None, cx),
            0x27 if end && !mods.ctrl && !mods.shift && !self.rows.is_empty() => self.open_actions(None, cx),
            // Page up / down
            0x21 => self.move_sel(-PAGE, cx),
            0x22 => self.move_sel(PAGE, cx),
            // Ctrl+,
            0xBC if mods.ctrl => self.open_settings(cx),
            _ => return self.shortcut(vk, mods, cx),
        }
        true
    }

    /// The actions that have keys of their own: run on the selected result where they exist.
    fn shortcut(&mut self, vk: u16, mods: Mods, cx: &mut Cx) -> bool {
        let act = match vk {
            0x0D if mods.ctrl && mods.shift => Act::Admin,
            0x0D if mods.ctrl => Act::Folder,
            0x43 if mods.ctrl && mods.shift => Act::CopyPath,
            _ => return false,
        };
        if self.actions_of_sel().iter().any(|e| e.act == act) {
            self.run(act, cx);
        }
        true
    }

    fn drag_to(&mut self, y: f32) {
        let area = self.list_area();
        let thumb = (area.h * area.h / self.list_h.max(1.0)).max(36.0);
        let grab = self.drag.unwrap_or(0.0);
        self.scroll = ((y - area.y - grab) / (area.h - thumb).max(1.0) * self.max_scroll()).clamp(0.0, self.max_scroll());
    }
}

/// The launcher runs for weeks and each file shown adds its icon: past this many of them, they leave.
const MOST_ICONS: usize = 500;

/// Lets go of the icons that `keep` does not name when there are too many of those (true), and of the note that they were
/// asked: they are asked again when they show again. (Those of the apps do not count: a PC with hundreds of apps, or two
/// screens of different scales, would lose the others each time the box goes.)
fn keep_icons<V>(icons: &mut HashMap<(String, u32), V>, asked: &mut HashSet<(String, u32)>, keep: impl Fn(&str) -> bool) -> bool {
    if icons.keys().filter(|k| !keep(&k.0)).count() <= MOST_ICONS {
        return false;
    }
    icons.retain(|k, _| keep(&k.0));
    asked.retain(|k| keep(&k.0));
    true
}

/// Puts `text` in the clipboard, then the box goes; it stays and says so when another program holds the clipboard.
fn copy(text: String, cx: &mut Cx) {
    cx.after(move |w| {
        if sys::copy(w, &text) {
            w.with(|h, cx| with_app(h).map(|a| a.hide(cx)));
        } else {
            said(w, tr("Not copied: another program is using the clipboard"));
        }
    });
}

/// The box says what went wrong.
fn said(w: &Window, words: &'static str) {
    w.with(|h, cx| with_app(h).map(|a| a.fail(words, cx)));
}

impl Handler for App {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        self.paint_box(c, cx.w, cx.h);
        if let Some(t) = self.shown_at.take() {
            self.show_ms = Some(t.elapsed().as_secs_f64() * 1000.0);
        }
        #[cfg(feature = "test-hook")]
        crate::test_hook::shoot(c, false);
    }

    fn event(&mut self, ev: Event, cx: &mut Cx) {
        match ev {
            Event::EditChanged(text) => {
                if let Some(n) = &mut self.naming {
                    n.text = text;
                } else if text != self.query {
                    self.query = text;
                    self.refresh(false, cx);
                    self.search_files();
                }
            }
            Event::EditKey { vk, mods } => {
                self.on_key(vk, mods, false, cx);
                // (Tab is the list of actions: the keyboard stays in the field)
                cx.handled();
            }
            Event::Key { vk, mods, .. } => {
                if self.on_key(vk, mods, true, cx) {
                    cx.handled();
                }
            }
            Event::MouseMove { p, .. } => {
                if self.drag.is_some() {
                    self.drag_to(p.y);
                    return cx.repaint();
                }
                let h = self.hits.at(p).cloned().filter(|h| !matches!(h, Hit::Field | Hit::ActClose));
                if h != self.hover {
                    // (Windows also says "moved" when something appears under a mouse at rest)
                    if self.act_rest.is_some() && self.act_rest != sys::mouse() {
                        self.act_rest = None;
                    }
                    if let Some(Hit::Act(i)) = h
                        && self.act_rest.is_none()
                    {
                        self.act_sel = i;
                    }
                    self.hover = h;
                    cx.repaint();
                }
            }
            Event::MouseLeave => {
                if self.hover.take().is_some() {
                    cx.repaint();
                }
            }
            // (a click beside the field: the name is not given)
            Event::MouseDown { p, .. } if self.naming.is_some() => match self.hits.at(p) {
                Some(Hit::Field) => cx.after(|w| w.edit_focus()),
                _ => self.end_name(false, cx),
            },
            Event::MouseDown { p, button: Button::Left, mods, .. } => match self.hits.at(p).cloned() {
                Some(Hit::Row(i)) => {
                    self.sel = i;
                    self.open_selected(mods.ctrl, cx);
                }
                Some(Hit::Gear) => self.open_settings(cx),
                Some(Hit::Actions) => self.open_actions(None, cx),
                Some(Hit::Act(i)) => {
                    if let Some(act) = self.acts.as_ref().and_then(|a| a.get(i)).map(|e| e.act) {
                        self.run(act, cx);
                    }
                }
                Some(Hit::ActClose) => self.close_actions(cx),
                Some(Hit::Scrollbar) => {
                    let area = self.list_area();
                    let thumb = (area.h * area.h / self.list_h.max(1.0)).max(36.0);
                    let y = area.y + (area.h - thumb) * self.scroll / self.max_scroll().max(1.0);
                    self.drag = Some(if (y..y + thumb).contains(&p.y) { p.y - y } else { thumb / 2.0 });
                    self.drag_to(p.y);
                    cx.capture(true);
                    cx.repaint();
                }
                Some(Hit::Field) | None => cx.after(|w| w.edit_focus()),
            },
            // a right click on a result: its actions
            Event::MouseDown { p, button: Button::Right, .. } => match self.hits.at(p).cloned() {
                Some(Hit::Row(i)) => {
                    self.sel = i;
                    self.open_actions(Some(p), cx);
                }
                Some(Hit::ActClose) => self.close_actions(cx),
                _ => {}
            },
            Event::MouseUp { .. } if self.drag.take().is_some() => {
                cx.capture(false);
                cx.repaint();
            }
            Event::Wheel { dy, .. } => {
                if self.max_scroll() > 0.0 && self.acts.is_none() {
                    self.scroll = (self.scroll - dy * 2.0 * ROW_H).clamp(0.0, self.max_scroll());
                    cx.repaint();
                }
            }
            Event::Active(true) => {
                self.active_seen = true;
                if self.visible {
                    cx.after(|w| w.edit_focus());
                }
            }
            Event::Active(false) => {
                if self.visible && self.active_seen && !self.quiet_show {
                    sys::test_note("hide: lost focus");
                    self.hide(cx);
                }
            }
            Event::SystemTheme => {
                self.theme = theme_for(&self.sh.set.borrow());
                cx.repaint();
            }
            // Explorer started again: the icon near the clock went with the old one
            Event::TaskbarCreated => sys::tray_add(self.win.hwnd, "Plume Launcher"),
            // (another screen: the icons at its size)
            Event::Scale if self.visible => self.arrived(cx),
            Event::Opened(text) => match text.trim() {
                "settings" => self.open_settings(cx),
                "quit" => self.quit(cx),
                "background" => {}
                _ => {
                    if !self.visible {
                        self.show(true, cx);
                    } else {
                        cx.after(|w| w.bring_to_front());
                    }
                }
            },
            _ => {}
        }
    }

    fn area(&self, _p: Pt) -> Area {
        Area::Client
    }

    fn cursor(&self, p: Pt) -> Cursor {
        match self.hits.at(p) {
            Some(Hit::Row(_) | Hit::Gear | Hit::Actions | Hit::Act(_)) => Cursor::Hand,
            _ => Cursor::Arrow,
        }
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn app(name: &str) -> apps::App {
        apps::App { name: name.into(), folded: fold(name), also: String::new(), target: format!("C:\\menu\\{name}.lnk"), path: None, twin: None }
    }

    /// Apps and files only.
    fn results(q: &str, set: &Settings, apps: &[apps::App], found: &[files::Hit], hist: &History, fr: bool, now: u64) -> Vec<Item> {
        super::results(q, set, Sources { apps, found, open: &[] }, hist, fr, now)
    }

    /// A path with an accent where the name of the person's folder would end; a folder whose name only begins the same.
    #[test]
    fn folders_with_accents() {
        assert_eq!(under(r"D:\Documents\Été", r"C:\Users\marta"), None);
        assert_eq!(under(r"C:\Users\martaé\x", r"C:\Users\marta"), None);
        assert_eq!(under(r"C:\Users\martal2\x", r"C:\Users\marta"), None);
        assert_eq!(under(r"C:\Users\山田\書類", r"C:\Users\山本"), None);
        assert_eq!(under(r"c:\users\山田\書類", r"C:\Users\山田"), Some("書類"));
        assert_eq!(under(r"C:\Users\marta", r"C:\Users\marta"), None);
        // whatever the length of the person's folder
        for (i, _) in r"D:\Été\書類\été".char_indices() {
            let _ = under(r"D:\Été\書類\été", &"x".repeat(i + 1));
        }
        assert_eq!(under("", ""), None);
    }

    /// A short name typed whole comes before all, begun it comes among the first; words after the name of a site are
    /// searched there, after an app called so.
    #[test]
    fn short_names_and_sites() {
        let (set, mut hist) = (Settings::default(), History::default());
        let apps = [app("Visual Studio Code"), app("VSCO"), app("YT Music"), app("Paint")];
        hist.name(&app_item(&apps[0]), "vs");
        hist.name(&app_item(&apps[3]), "2+2");
        let first = |q: &str, set: &Settings| results(q, set, &apps, &[], &hist, false, 0).remove(0);
        assert_eq!((first("vs", &set).title.as_str(), first("VS ", &set).title.as_str()), ("Visual Studio Code", "Visual Studio Code"));
        assert_eq!(first("2+2", &set).title, "Paint");
        assert!(results("v", &set, &apps, &[], &hist, false, 0).iter().any(|i| i.title == "Visual Studio Code"));
        assert_eq!(first("yt cats", &set).title, "YouTube \u{b7} cats");
        assert_eq!((first("yt cats", &set).kind, first("yt mus", &set).title.as_str()), (Kind::Web, "YT Music"));
        // sources turned off
        let off = Settings { apps: false, web: false, ..Settings::default() };
        assert!(results("vs", &off, &apps, &[], &hist, false, 0).iter().all(|i| i.kind != Kind::App));
        assert!(results("yt cats", &off, &apps, &[], &hist, false, 0).is_empty());
    }

    /// The foot of the box is always on the screen: 1366x768 at 100, 125 and 150 %, 720 lines at 200 %, a large screen.
    #[test]
    fn the_box_fits_the_screen() {
        for room in [728.0, 576.0, 480.0, 340.0, 1040.0, 2100.0] {
            let (top, list) = fit(room);
            assert!(top >= 0.0 && top + AROUND + list <= room, "{room}: {top} {list}");
            assert!(list >= 3.0 * ROW_H, "{room}: {list}");
        }
        assert_eq!(fit(1040.0), (208.0, LIST_MAX));
        assert!(fit(728.0).1 == LIST_MAX && fit(728.0).0 < 728.0 / 5.0 + 0.01);
    }

    /// An open window is found by its title and its app, in a group of its own; the switch turns it off.
    #[test]
    fn windows_and_commands() {
        let open = vec![Open::test("Budget 2026.xlsx - Excel", "Microsoft Excel")];
        let set = Settings::default();
        let go = |q: &str, set: &Settings| super::results(q, set, Sources { apps: &[app("Excel")], found: &[], open: &open }, &History::default(), false, 1000);
        let r = go("budget", &set);
        assert_eq!((r[0].kind, r[0].title.as_str()), (Kind::Window, "Budget 2026.xlsx - Excel"));
        // the app first when only its name is typed
        let r = go("excel", &set);
        assert_eq!((r[0].kind, r[1].kind), (Kind::App, Kind::Window));
        let r = go("restart", &set);
        assert_eq!((r[0].kind, r[0].target.as_str()), (Kind::Command, "restart"));
        let off = Settings { windows: false, commands: false, ..Settings::default() };
        assert!(go("budget", &off).iter().chain(&go("restart", &off)).all(|i| !matches!(i.kind, Kind::Window | Kind::Command)));
        // neither is remembered: nothing to restart the PC waits in the empty box
        assert!(!go("restart", &set)[0].remembered() && !go("budget", &set)[0].remembered());
    }

    /// Of files that match as well, the last one changed comes first.
    #[test]
    fn the_newest_file_first() {
        let hit = |n: &str, mtime| files::Hit { path: PathBuf::from(format!(r"C:\d\{n}")), name: n.into(), dir: false, mtime };
        let found: Vec<files::Hit> = (100..160).map(|i| hit(&format!("invoice {i}.pdf"), i)).collect();
        let r = results("invoice", &Settings::default(), &[], &found, &History::default(), false, 10_000_000);
        assert_eq!(r[0].title, "invoice 159.pdf");
    }

    /// A source turned off takes no place in the empty box, and what was pinned of it comes back with it.
    #[test]
    fn the_empty_box_is_full_of_what_is_searched() {
        let mut hist = History::default();
        let file = |i: u64| Item { kind: Kind::File, title: format!("f{i}"), sub: String::new(), target: format!(r"C:\d\f{i}"), icon: String::new() };
        for i in 0..10 {
            hist.record("", &file(i), 2000 + i);
            hist.record("", &file(i), 2000 + i);
        }
        for n in ["A", "B", "C", "D", "E"] {
            hist.record("", &app_item(&app(n)), 1000);
        }
        hist.pin(&file(0), true, 3000);
        let set = Settings { files: false, ..Settings::default() };
        let mut r = titles(&results("", &set, &[], &[], &hist, false, 4000)).join("");
        r = r.chars().rev().collect::<std::collections::BTreeSet<_>>().into_iter().collect();
        assert_eq!(r, "ABCDE");
        let r = results("", &Settings::default(), &[], &[], &hist, false, 4000);
        assert_eq!((r.len(), r[0].title.as_str()), (RECENT, "f0"));
    }

    /// A page of Windows' settings opened when the interface was in French has its English name in English, the same pick.
    #[test]
    fn pages_are_named_in_the_language_in_use() {
        let set = Settings { web: false, ..Settings::default() };
        let mut hist = History::default();
        let page =
            |title: &str, target: &str| Item { kind: Kind::Setting, title: title.into(), sub: String::new(), target: target.into(), icon: String::new() };
        hist.pin(&page("Écran", "ms-settings:display"), true, 1000);
        hist.pin(&page("Une page", "ms-settings:of-another-windows"), true, 1000);
        let r = results("", &set, &[], &[], &hist, false, 1000);
        assert_eq!(titles(&r), ["Display", "Une page"]);
        assert!(hist.is_pinned(&r[0].key()));
        assert_eq!(titles(&results("", &set, &[], &[], &hist, true, 1000)), ["Écran", "Une page"]);
        let r = results("displ", &set, &[], &[], &hist, false, 1000);
        assert_eq!(r.iter().filter(|i| i.target == "ms-settings:display").count(), 1);
        assert_eq!(r[0].title, "Display");
    }

    /// Hundreds of files seen: their icons leave, those of the apps stay; one that left can be asked again.
    #[test]
    fn icons_of_files_do_not_stay_for_ever() {
        let (mut icons, mut asked) = (HashMap::new(), HashSet::new());
        let key = |s: String| (s, 32u32);
        for i in 0..600 {
            icons.insert(key(format!("file {i}")), ());
            asked.insert(key(format!("file {i}")));
        }
        for i in 0..40 {
            icons.insert(key(format!("app {i}")), ());
            asked.insert(key(format!("app {i}")));
        }
        assert!(keep_icons(&mut icons, &mut asked, |n| n.starts_with("app")));
        assert_eq!((icons.len(), asked.len()), (40, 40));
        assert!(!asked.contains(&key("file 3".into())));
        icons.insert(key("file 3".into()), ());
        assert!(!keep_icons(&mut icons, &mut asked, |n| n.starts_with("app")) && icons.len() == 41, "few: they stay");
        // the apps alone are more than that: the few files stay all the same
        for i in 0..700 {
            icons.insert(key(format!("app {i}")), ());
        }
        assert!(!keep_icons(&mut icons, &mut asked, |n| n.starts_with("app")) && icons.len() == 701);
    }

    /// Plume Suite's settings held by another program when they are looked at: they are read again once they are free.
    #[test]
    fn a_held_suite_file_is_read_again() {
        use std::os::windows::fs::OpenOptionsExt;
        let path = std::env::temp_dir().join(format!("plume-launcher-suite-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&path);
        assert_eq!(stamp(&path), None);
        std::fs::write(&path, b"{}").unwrap();
        let free = stamp(&path);
        assert!(free.is_some_and(|(_, len)| len == 2));
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
        assert_eq!(stamp(&path), HELD);
        drop(held);
        assert!(stamp(&path) == free && free != HELD);
        let _ = std::fs::remove_file(&path);
    }

    /// The longest text the field takes is compared with every name without a wait.
    #[test]
    fn the_longest_text_is_quick() {
        let apps: Vec<apps::App> = (0..300).map(|i| app(&format!("Some Application {i} of this PC"))).collect();
        for text in ["a".repeat(sys::LONGEST), "word ".repeat(sys::LONGEST / 5), "{\"a\":1},".repeat(sys::LONGEST / 8), "1+(".repeat(sys::LONGEST / 3)] {
            let t = Instant::now();
            results(&text, &Settings::default(), &apps, &[], &History::default(), false, 1000);
            println!("{:?} for {}…", t.elapsed(), &text[..5]);
            // (measured in a build without optimisation)
            assert!(t.elapsed() < Duration::from_millis(1500), "{:?}", t.elapsed());
        }
    }

    fn titles(v: &[Item]) -> Vec<&str> {
        v.iter().map(|i| i.title.as_str()).collect()
    }

    #[test]
    fn sources_together() {
        let set = Settings::default();
        let apps = vec![app("Notepad"), app("Paint"), app("Notepad++")];
        let found = vec![files::Hit { path: PathBuf::from(r"C:\Users\x\Documents\notes.txt"), name: "notes.txt".into(), dir: false, mtime: 0 }];
        let hist = History::default();
        let r = results("note", &set, &apps, &found, &hist, false, 1000);
        assert_eq!(titles(&r)[..3], ["Notepad", "Notepad++", "notes.txt"]);
        // the web search always comes last
        assert_eq!(r.last().unwrap().kind, Kind::Web);
        assert!(r.last().unwrap().target.ends_with("q=note"));
    }

    #[test]
    fn calculation_first() {
        let set = Settings::default();
        let r = results("12*3", &set, &[app("Calculator")], &[], &History::default(), false, 1000);
        assert_eq!(r[0].kind, Kind::Calc);
        assert_eq!(r[0].title, "36");
    }

    #[test]
    fn picks_come_first() {
        let set = Settings::default();
        let apps = vec![app("Notepad"), app("Notion Calendar")];
        let mut hist = History::default();
        let before = results("no", &set, &apps, &[], &hist, false, 1000);
        assert_eq!(before[0].title, "Notepad");
        let notion = before.iter().find(|i| i.title == "Notion Calendar").unwrap().clone();
        hist.record("no", &notion, 1000);
        let after = results("no", &set, &apps, &[], &hist, false, 1000);
        assert_eq!(after[0].title, "Notion Calendar");
        // the empty box shows it as a recent pick
        let empty = results("", &set, &apps, &[], &hist, false, 1000);
        assert_eq!(titles(&empty), ["Notion Calendar"]);
        // a file picked before shows up even before the file search answers
        let file = Item { kind: Kind::File, title: "budget.xlsx".into(), sub: String::new(), target: r"C:\b\budget.xlsx".into(), icon: String::new() };
        hist.record("bud", &file, 1000);
        let r = results("budg", &set, &apps, &[], &hist, false, 1000);
        assert_eq!(r[0].title, "budget.xlsx");
    }

    #[test]
    fn sources_can_be_turned_off() {
        let set = Settings { apps: false, web: false, settings: false, ..Settings::default() };
        let r = results("display", &set, &[app("Display Tool")], &[], &History::default(), false, 1000);
        assert!(r.is_empty(), "{:?}", titles(&r));
        let on = Settings::default();
        let r = results("display", &on, &[app("Display Tool")], &[], &History::default(), false, 1000);
        assert!(r.iter().any(|i| i.kind == Kind::Setting && i.target == "ms-settings:display"));
    }

    /// Ctrl+Enter is offered only where there is a folder to show: never for an app of Windows' Apps folder.
    #[test]
    fn open_its_folder_only_where_there_is_one() {
        let it = |kind, target: &str| Item { kind, title: "x".into(), sub: String::new(), target: target.into(), icon: String::new() };
        let store = it(Kind::App, "shell:AppsFolder\\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App");
        assert!(!can_reveal(&store));
        assert!(can_reveal(&it(Kind::App, r"C:\menu\Paint.lnk")) && can_reveal(&it(Kind::File, r"C:\a.txt")) && can_reveal(&it(Kind::Folder, r"C:\a")));
        assert!(!can_reveal(&it(Kind::Setting, "ms-settings:display")) && !can_reveal(&it(Kind::Calc, "4")));
    }

    /// The best result first, then the others together by kind, each group titled once.
    #[test]
    fn results_in_groups() {
        let set = Settings::default();
        let apps = vec![app("Notepad"), app("Notion Calendar"), app("Notes")];
        let found: Vec<files::Hit> = ["note.txt", "a note.txt", "notebook"]
            .iter()
            .map(|n| files::Hit { path: PathBuf::from(format!(r"C:\Users\x\Documents\{n}")), name: (*n).into(), dir: *n == "notebook", mtime: 0 })
            .collect();
        let r = results("note", &set, &apps, &found, &History::default(), false, 1000);
        assert_eq!(r[0].title, "Notes");
        let (l, h) = lines(&r, None);
        let heads: Vec<&str> = l.iter().filter_map(|l| l.head).collect();
        assert_eq!(heads[0], "Best match");
        assert_eq!(heads.last(), Some(&"Web"));
        for g in ["Apps", "Files and folders", "Web"] {
            assert_eq!(heads.iter().filter(|h| **h == g).count(), 1, "{g} in {heads:?}");
        }
        // one under the other, without holes
        let mut y = 0.0;
        for l in &l {
            y += if l.head.is_some() { HEAD_H } else { 0.0 };
            assert_eq!(l.y, y);
            y += l.h;
        }
        assert_eq!(y, h);
        // a calculation has no title, the empty box has one
        let r = results("12*3", &set, &[], &[], &History::default(), false, 1000);
        let (l, _) = lines(&r, None);
        assert_eq!((l[0].head, l[0].h, l[1].head), (None, CALC_H, Some("Web")));
        assert_eq!(lines(&r, Some(0)).0[0].head, Some("Recent"));
        let heads = |n| lines(&r, Some(n)).0.iter().map(|l| l.head).collect::<Vec<_>>();
        assert_eq!((heads(1)[0], heads(1)[1]), (Some("Pinned"), Some("Recent")));
        assert!(heads(r.len()).iter().skip(1).all(Option::is_none), "all pinned: one title");
    }

    #[test]
    fn folder_shown_from_the_user_folder() {
        if let Some(home) = std::env::var_os("USERPROFILE") {
            let p = PathBuf::from(home).join("Documents").join("a.txt");
            assert_eq!(short_folder(&p), "Documents");
        }
        assert_eq!(short_folder(Path::new(r"D:\Data\x.txt")), r"D:\Data");
    }
}
