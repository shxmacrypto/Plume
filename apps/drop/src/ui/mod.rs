//! The window of Plume Drop: the QR code for the phones, what to send them, the connected devices and the history.
//! The server runs on its own threads and reports here through the window's sender.

mod paint;

use crate::{
    hub::{self, DevState, DeviceView, Hub, HubEvent},
    i18n::{self, fill, tr},
    net,
    settings::{self, Dir, Entry, Kind, Settings, State},
    thumb, util, zip,
};
use plume_ui::{Area, Button, Canvas, Cursor, Cx, Event, Gfx, Handler, Hits, PaintCx, Pt, Theme, Window, dialogs, parts, pt};
use std::{
    any::Any,
    collections::HashSet,
    net::{IpAddr, Ipv4Addr},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

const TICK: usize = 1;
/// The column on the left (the code, the devices), when the window is wide enough for it.
pub const PANE_W: f32 = 304.0;
pub const WIDE: f32 = 760.0;
/// Files that come one after the other from the same phone are one arrival.
const SAME_ARRIVAL: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Id {
    /// The title bar (grabs the window).
    Title,
    Min,
    Max,
    Close,
    Settings,
    Back,
    CopyLink,
    NewCode,
    SendFiles,
    SendText,
    ComposeSend,
    ComposeCancel,
    Disconnect(usize),
    ClearHistory,
    Open(u64),
    Folder(u64),
    Copy(u64),
    Stop(u64),
    Allow,
    Refuse,
    ChangeFolder,
    OpenFolder,
    CopyTextSwitch,
    OpenLinksSwitch,
    /// The Language setting: opens the list of languages.
    LangOpen,
    /// A click outside an open menu: closes it.
    MenuShut,
    /// A line of the list of languages (its place in `lang_choices`).
    Lang(u8),
    /// A row of the history that a click does not open.
    Row(u64),
    DevRow(usize),
    /// The other actions of a row of the history: opens their menu; a line of it.
    More(u64),
    MenuItem(u8),
    /// What has just arrived: open it, show it in its folder, copy it, put the card away.
    GotOpen,
    GotFolder,
    GotCopy,
    GotClose,
    Scrollbar,
}

/// An open menu: the languages, or the actions of a row of the history.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MenuOf {
    Lang,
    Row(u64),
}

#[derive(Clone, Copy, Debug)]
pub struct Menu {
    pub of: MenuOf,
    pub at: Pt,
    /// The line the arrow keys are on.
    pub hot: Option<usize>,
}

/// What can be done with a line of the history.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowAct {
    Open,
    Folder,
    Copy,
    Again,
    Stop,
    Remove,
}

/// What a phone is sending or has just sent, shown on top until it is put away.
pub struct Arrival {
    pub device: String,
    /// Oldest first.
    pub ids: Vec<u64>,
    pub last: Instant,
    /// A text: it is in the clipboard.
    pub copied: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Home,
    Settings,
}

/// A device that asks to connect.
pub struct Ask {
    pub device: String,
    pub name: String,
}

pub struct App {
    pub win: Window,
    gfx: Rc<Gfx>,
    pub theme: Theme,
    pub hits: Hits<Id>,
    pub hover: Option<Id>,
    pressed: Option<Id>,
    pub settings: Settings,
    pub hub: Arc<Hub>,
    /// The port the server listens on (None: it could not start).
    pub port: Option<u16>,
    pub ip: Option<Ipv4Addr>,
    ip_checked: Instant,
    /// Newest first.
    pub history: Vec<Entry>,
    history_dirty: bool,
    /// The history's file could not be read: nothing is written over it.
    history_hold: bool,
    pub devices: Vec<DeviceView>,
    pub asks: Vec<Ask>,
    pub view: View,
    pub composing: bool,
    compose_pending: bool,
    /// The text being written, while a question hides its field.
    compose_kept: Option<String>,
    pub toast: Option<(String, Instant)>,
    copied: Option<Instant>,
    pub scroll: f32,
    content_h: f32,
    /// What happened, for the tests.
    pub log: Vec<String>,
    pub menu: Option<Menu>,
    pub got: Option<Arrival>,
    /// Files that stopped on their way: their phone left, and may come back to send the rest (lines of the history).
    pub waiting: HashSet<u64>,
    /// The pictures of received files.
    pub thumbs: thumb::Shelf,
    thumb_ask: mpsc::Sender<(u64, PathBuf, u32)>,
    /// The column on the left, when it is taller than the window.
    pub pane_scroll: f32,
    pub pane_h: f32,
    /// The scroll bar is held: where it was taken, and the scroll then.
    drag: Option<(f32, f32)>,
    view_h: f32,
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

pub fn with_app(h: &mut dyn Handler) -> Option<&mut App> {
    h.as_any().downcast_mut::<App>()
}

/// Opens the file's folder, the file selected (in Plume FEx when it opens folders).
fn show_in_folder(p: &Path) {
    plume_ui::folder::show(p);
}

/// What "Show in folder" shows, and whether the file is gone (moved, renamed or removed since).
fn in_folder(p: &Path) -> (Option<&Path>, bool) {
    if p.exists() { (Some(p), false) } else { (p.parent().filter(|d| d.is_dir()), true) }
}

/// A path as the person knows it: its last part ("Holiday", "photo.jpg"), or the whole path for a drive.
fn shown_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.to_string_lossy().to_string())
}

/// The address the server listens on: every network (phones), or only this PC in tests.
fn bind_ip() -> IpAddr {
    #[cfg(feature = "test-hook")]
    if let Some(ip) = std::env::var("PLUME_DROP_BIND").ok().and_then(|s| s.parse().ok()) {
        return ip;
    }
    IpAddr::V4(Ipv4Addr::UNSPECIFIED)
}

impl App {
    pub fn new(win: Window, gfx: Rc<Gfx>, theme: Theme) -> App {
        let mut settings = Settings::load();
        #[cfg(feature = "test-hook")]
        if let Ok(t) = std::env::var("PLUME_DROP_TOKEN") {
            settings.token = t;
        }
        #[cfg(feature = "test-hook")]
        if let Some(p) = std::env::var("PLUME_DROP_PORT").ok().and_then(|p| p.parse().ok()) {
            settings.port = p;
        }
        if settings.port == 0 {
            settings.port = settings::PORT;
        }
        i18n::set(&settings.lang);
        let sender = win.sender();
        let hub = Hub::new(settings.token.clone(), settings.folder.clone(), settings::data_dir().join("devices.json"), move |ev| {
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.on_hub(ev, cx);
                }
            });
        });
        let port = hub.start(bind_ip(), settings.port).ok();
        let devices = hub.devices();
        let sender = win.sender();
        let thumb_ask = thumb::worker(move |id, pix| {
            if let Some(pix) = pix {
                sender.send(move |h, cx| {
                    if let Some(app) = with_app(h) {
                        app.thumbs.arrives(id, pix);
                        cx.repaint();
                    }
                });
            }
        });
        win.timer(TICK, Some(1000));
        let (history, history_hold) = settings::load_history();
        App {
            win,
            gfx,
            theme,
            hits: Hits::default(),
            hover: None,
            pressed: None,
            settings,
            hub,
            port,
            ip: net::lan_ip(),
            ip_checked: Instant::now(),
            history,
            history_dirty: false,
            history_hold,
            devices,
            asks: Vec::new(),
            view: View::Home,
            composing: false,
            compose_pending: false,
            compose_kept: None,
            toast: None,
            copied: None,
            scroll: 0.0,
            content_h: 0.0,
            log: Vec::new(),
            menu: None,
            got: None,
            waiting: HashSet::new(),
            thumbs: thumb::Shelf::default(),
            thumb_ask,
            pane_scroll: 0.0,
            pane_h: 0.0,
            drag: None,
            view_h: 0.0,
        }
    }

    /// The page for the phones, with the code after # (browsers keep that part to themselves).
    pub fn link(&self) -> Option<String> {
        let (ip, port) = (self.ip?, self.port?);
        Some(format!("http://{ip}:{port}/#{}", self.settings.token))
    }

    fn note(&mut self, what: String) {
        if self.log.len() > 300 {
            self.log.remove(0);
        }
        self.log.push(what);
    }

    pub fn say(&mut self, text: String, cx: &mut Cx) {
        self.toast = Some((text, Instant::now()));
        cx.repaint();
    }

    /// Said in a message when the page with the card of what arrives is not shown.
    fn say_away(&mut self, text: &str, cx: &mut Cx) {
        if self.view != View::Home {
            self.say(text.to_string(), cx);
        }
    }

    fn entry(&mut self, id: u64) -> Option<&mut Entry> {
        self.history.iter_mut().find(|e| e.id == id)
    }

    fn save_history(&mut self) {
        if !self.history_hold {
            settings::save_history(&self.history);
        }
        crate::today::publish(&self.history);
        self.history_dirty = false;
    }

    fn refresh_devices(&mut self) {
        self.devices = self.hub.devices();
        // a question whose device is no longer waiting is gone
        let waiting: Vec<String> = self.devices.iter().filter(|d| d.state == DevState::Pending).map(|d| d.id.clone()).collect();
        self.asks.retain(|a| waiting.contains(&a.device));
    }

    // ───────────────────────── the server ─────────────────────────

    pub fn on_hub(&mut self, ev: HubEvent, cx: &mut Cx) {
        match ev {
            HubEvent::Ask { device, name } => {
                self.note(format!("ask {name}"));
                if !self.asks.iter().any(|a| a.device == device) {
                    self.asks.push(Ask { device, name });
                }
                if std::env::var_os("PLUME_DROP_NOACTIVATE").is_none() {
                    self.win.bring_to_front();
                }
                self.refresh_devices();
            }
            HubEvent::Devices => self.refresh_devices(),
            HubEvent::Incoming { id, name, size, device } => {
                self.note(format!("incoming {name} {size}"));
                self.arrives(id, &device);
                self.history.insert(
                    0,
                    Entry { id, dir: Dir::In, kind: Kind::File, name, path: None, size, done: 0, state: State::Running, device, at: util::now(), saves: 0 },
                );
            }
            HubEvent::Progress { id, done } => {
                self.waiting.remove(&id);
                if let Some(e) = self.entry(id) {
                    e.done = done;
                }
            }
            HubEvent::Received { id, path } => {
                let name = self.is_whole(id, path);
                self.note(format!("received {name}"));
                self.still_arriving();
                self.say_away(&fill(tr("Received {}"), &[&name]), cx);
                self.call(&fill(tr("Received {}"), &[&name]));
                self.save_history();
            }
            HubEvent::Failed { id } => {
                self.note(format!("failed {id}"));
                self.waiting.remove(&id);
                if let Some(e) = self.entry(id) {
                    e.state = State::Failed;
                }
                self.still_arriving();
                self.save_history();
            }
            HubEvent::NoSpace { name, size } => {
                self.note(format!("no space {name} {size}"));
                self.say(fill(tr("Not enough free space on this PC for {} ({})"), &[&name, &util::size_words(size)]), cx);
            }
            HubEvent::NoFolder { name } => {
                self.note(format!("no folder {name}"));
                self.say(fill(tr("Can't save {}: the folder for received files can't be opened"), &[&name]), cx);
            }
            HubEvent::Waiting { id } => {
                self.note(format!("waiting {id}"));
                self.waiting.insert(id);
                self.still_arriving();
            }
            HubEvent::Text { id, text, device } => {
                let link = util::is_link(&text);
                self.note(format!("text {}", if link { "link" } else { "text" }));
                let text = if link { text.trim().to_string() } else { text };
                let size = text.len() as u64;
                let kind = if link { Kind::Link } else { Kind::Text };
                let copied = !link && self.settings.copy_text && self.win.copy_text(&text);
                self.got = Some(Arrival { device: device.clone(), ids: vec![id], last: Instant::now(), copied });
                self.call(tr(if link { "Link received" } else { "Received text" }));
                self.history.insert(
                    0,
                    Entry { id, dir: Dir::In, kind, name: text.clone(), path: None, size, done: size, state: State::Done, device, at: util::now(), saves: 0 },
                );
                if link {
                    if self.settings.open_links {
                        self.win.open(&text);
                    }
                    self.say_away(tr("Link received"), cx);
                } else if copied {
                    self.say_away(tr("Text copied to the clipboard"), cx);
                } else {
                    self.say_away(tr("Received text"), cx);
                }
                self.save_history();
            }
            HubEvent::Saved { offer, device, done } => {
                self.note(format!("saved {offer} {done}"));
                if let Some(e) = self.entry(offer) {
                    e.device = device;
                    if done {
                        e.saves += 1;
                    }
                }
                self.history_dirty = true;
            }
        }
        cx.repaint();
    }

    /// Something begins to arrive: with what came just before from the same phone, or as a new arrival.
    fn arrives(&mut self, id: u64, device: &str) {
        let files = |app: &App, ids: &[u64]| ids.iter().all(|i| app.history.iter().any(|e| e.id == *i && e.kind == Kind::File));
        match self.got.take() {
            Some(mut g) if g.device == device && files(self, &g.ids) && (g.last.elapsed() < SAME_ARRIVAL || self.arriving(&g)) => {
                g.ids.push(id);
                g.last = Instant::now();
                self.got = Some(g);
            }
            _ => self.got = Some(Arrival { device: device.to_string(), ids: vec![id], last: Instant::now(), copied: false }),
        }
    }

    /// A file has come whole, under the name it has here (returned).
    fn is_whole(&mut self, id: u64, path: PathBuf) -> String {
        let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        self.waiting.remove(&id);
        if let Some(e) = self.entry(id) {
            e.state = State::Done;
            e.done = e.size;
            e.name = name.clone();
            e.path = Some(path);
        }
        name
    }

    fn arriving(&self, g: &Arrival) -> bool {
        self.history.iter().any(|e| e.state == State::Running && g.ids.contains(&e.id))
    }

    fn still_arriving(&mut self) {
        if let Some(g) = &mut self.got {
            g.last = Instant::now();
        }
    }

    /// Something arrived while the person looks at another window: the taskbar button says so (no window comes forward,
    /// nothing takes the keyboard), and a screen reader hears it.
    fn call(&self, words: &str) {
        use windows::Win32::UI::WindowsAndMessaging::{FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO, FlashWindowEx};
        plume_ui::access::say(self.win.hwnd, words);
        if self.win.is_active() || std::env::var_os("PLUME_DROP_NOACTIVATE").is_some() {
            return;
        }
        let info = FLASHWINFO { cbSize: size_of::<FLASHWINFO>() as u32, hwnd: self.win.hwnd, dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG, uCount: 3, dwTimeout: 0 };
        unsafe {
            let _ = FlashWindowEx(&info);
        }
    }

    /// The picture of a received file, when Windows has one (asked the first time, drawn when it is there).
    pub fn picture(&mut self, e: &Entry) -> Option<Rc<thumb::Pix>> {
        if e.kind != Kind::File || matches!(e.state, State::Running | State::Failed) {
            return None;
        }
        let path = e.path.as_ref().filter(|p| thumb::pictured(p))?;
        if let Some(t) = self.thumbs.look(e.id) {
            return t;
        }
        self.thumbs.asked(e.id);
        let _ = self.thumb_ask.send((e.id, path.clone(), thumb::needed(self.win.scale())));
        None
    }

    /// What can be done with a line of the history, the most useful first.
    pub fn row_acts(&self, id: u64) -> Vec<RowAct> {
        self.history.iter().find(|e| e.id == id).map(row_acts).unwrap_or_default()
    }

    /// The label of an action (the same words for a file received and sent, but for sending it).
    pub fn act_label(&self, id: u64, a: RowAct) -> &'static str {
        let sent = self.history.iter().any(|e| e.id == id && e.dir == Dir::Out);
        match a {
            RowAct::Open => tr("Open"),
            RowAct::Folder => tr("Show in folder"),
            RowAct::Copy => tr("Copy"),
            RowAct::Again if sent => tr("Send again"),
            RowAct::Again => tr("Send to your phone"),
            RowAct::Stop => tr("Stop"),
            RowAct::Remove => tr("Remove from history"),
        }
    }

    fn row_act(&mut self, id: u64, a: RowAct, cx: &mut Cx) {
        let Some(e) = self.history.iter().find(|e| e.id == id).cloned() else { return };
        match a {
            RowAct::Open => match (&e.path, e.kind) {
                (Some(p), Kind::File) if !p.exists() => self.say(fill(tr("Can't read {}"), &[&shown_name(p)]), cx),
                (Some(p), Kind::File) => {
                    self.win.open(&p.to_string_lossy());
                }
                (_, Kind::Link) => {
                    self.win.open(&e.name);
                }
                _ => {}
            },
            RowAct::Folder => {
                if let Some(p) = &e.path {
                    // (a file moved or removed since: the folder it was in, and it is said)
                    let (show, gone) = in_folder(p);
                    if let Some(show) = show {
                        show_in_folder(show);
                    }
                    if gone {
                        self.say(fill(tr("Can't read {}"), &[&shown_name(p)]), cx);
                    }
                }
            }
            RowAct::Copy => {
                if self.win.copy_text(&e.name) {
                    self.say(tr("Copied").into(), cx);
                }
            }
            RowAct::Again => match (e.path, e.kind) {
                (Some(p), Kind::File) => self.share(vec![p], cx),
                (_, Kind::Text | Kind::Link) => self.share_text(&e.name, cx),
                _ => {}
            },
            RowAct::Stop => {
                self.hub.withdraw(id);
                if let Some(e) = self.entry(id) {
                    e.state = State::Done;
                }
                self.save_history();
            }
            RowAct::Remove => {
                self.history.retain(|e| e.id != id);
                self.forget_pictures();
                self.save_history();
            }
        }
    }

    /// The pictures of the lines that are no longer in the history leave the memory.
    fn forget_pictures(&mut self) {
        let there: HashSet<u64> = self.history.iter().map(|e| e.id).collect();
        self.thumbs.keep(|id| there.contains(&id));
    }

    /// Offers files and folders to the phones (picked, dropped on the window, copied in Explorer, or given on the
    /// command line). A folder is read on a thread of its own (it may be large), then offered as one ZIP.
    pub fn share(&mut self, paths: Vec<PathBuf>, cx: &mut Cx) {
        let (mut files, mut folders, mut missing) = (Vec::new(), Vec::new(), None);
        for p in paths {
            match std::fs::metadata(&p) {
                Ok(m) if m.is_dir() => folders.push(p),
                Ok(_) => files.push(p),
                Err(_) => missing = missing.or(Some(p)),
            }
        }
        if !folders.is_empty() {
            let sender = self.win.sender();
            std::thread::spawn(move || {
                let walked: Vec<(PathBuf, Result<zip::Tree, zip::Refusal>)> = folders
                    .into_iter()
                    .map(|p| {
                        let tree = zip::walk(&p);
                        (p, tree)
                    })
                    .collect();
                sender.send(move |h, cx| {
                    if let Some(app) = with_app(h) {
                        app.share_folders(walked, cx);
                    }
                });
            });
        }
        self.share_files(&files, cx);
        if let Some(p) = missing {
            self.note("missing".into());
            self.say(fill(tr("Can't read {}"), &[&shown_name(&p)]), cx);
        }
    }

    /// Folders read: each one offered as one ZIP, or the person is told why not.
    pub fn share_folders(&mut self, walked: Vec<(PathBuf, Result<zip::Tree, zip::Refusal>)>, cx: &mut Cx) {
        // a problem is said rather than "offered"
        let (mut problem, mut offered) = (None, None);
        for (path, result) in walked {
            let shown = shown_name(&path);
            match result {
                Ok(tree) => {
                    let o = self.hub.offer_folder(&path, &tree);
                    self.note(format!("shared folder {} {} {}", o.name, tree.files, tree.left_out));
                    self.history.insert(
                        0,
                        Entry {
                            id: o.id,
                            dir: Dir::Out,
                            kind: Kind::File,
                            name: o.name,
                            path: o.path,
                            size: o.size,
                            done: 0,
                            state: State::Shared,
                            device: String::new(),
                            at: util::now(),
                            saves: 0,
                        },
                    );
                    if tree.left_out > 0 {
                        problem = problem.or(Some(fill(tr("Some items in {} are left out: links, or files that can't be read."), &[&shown])));
                    }
                    offered = Some(shown);
                }
                Err(why) => {
                    self.note(format!("folder refused {why:?}"));
                    let text = match why {
                        zip::Refusal::Empty => tr("{} is empty: nothing to send."),
                        zip::Refusal::TooBig => tr("{} is too big to send as one folder. Send the folders inside it instead."),
                        zip::Refusal::Unreadable => tr("Can't read {}"),
                    };
                    problem = problem.or(Some(fill(text, &[&shown])));
                }
            }
        }
        if offered.is_some() {
            self.view = View::Home;
            self.scroll = 0.0;
            self.pushed_out();
            self.save_history();
        }
        match (problem, offered) {
            (Some(text), _) => self.say(text, cx),
            (None, Some(name)) => self.say(fill(tr("{} offered to your phones, as one ZIP file"), &[&name]), cx),
            (None, None) => {}
        }
    }

    fn share_files(&mut self, paths: &[PathBuf], cx: &mut Cx) {
        let offers = self.hub.offer_files(paths);
        if offers.is_empty() {
            return;
        }
        let n = offers.len();
        for o in offers {
            self.history.insert(
                0,
                Entry {
                    id: o.id,
                    dir: Dir::Out,
                    kind: Kind::File,
                    name: o.name,
                    path: o.path,
                    size: o.size,
                    done: 0,
                    state: State::Shared,
                    device: String::new(),
                    at: util::now(),
                    saves: 0,
                },
            );
        }
        self.note(format!("shared {n}"));
        self.view = View::Home;
        self.scroll = 0.0;
        let left = paths.len().saturating_sub(n);
        if n == hub::OFFERS_MAX && left > 0 {
            let text = tr("Only {} files can be offered at once. Left out: {}. Send their folder instead.");
            self.say(fill(text, &[&n.to_string(), &left.to_string()]), cx);
        } else {
            let words = if n == 1 { tr("1 file offered to your phones").to_string() } else { fill(tr("{} files offered to your phones"), &[&n.to_string()]) };
            self.say(words, cx);
        }
        self.pushed_out();
        self.save_history();
    }

    /// Offers that gave way to newer ones (the phones see the newest `hub::OFFERS_MAX`) are no longer said offered.
    fn pushed_out(&mut self) {
        let live = self.hub.offer_ids();
        for e in &mut self.history {
            if e.dir == Dir::Out && e.state == State::Shared && !live.contains(&e.id) {
                e.state = State::Done;
            }
        }
    }

    pub fn share_text(&mut self, text: &str, cx: &mut Cx) {
        if text.trim().is_empty() {
            return;
        }
        let o = self.hub.offer_text(text);
        self.history.insert(
            0,
            Entry {
                id: o.id,
                dir: Dir::Out,
                kind: o.kind,
                name: o.name,
                path: None,
                size: o.size,
                done: 0,
                state: State::Shared,
                device: String::new(),
                at: o.at,
                saves: 0,
            },
        );
        self.note("shared text".into());
        self.say(tr("Offered to your phones").into(), cx);
        self.pushed_out();
        self.save_history();
    }

    fn answer(&mut self, allow: bool, cx: &mut Cx) {
        if self.asks.is_empty() {
            return;
        }
        let a = self.asks.remove(0);
        self.note(format!("{} {}", if allow { "allow" } else { "refuse" }, a.name));
        self.hub.answer(&a.device, allow);
        self.refresh_devices();
        cx.repaint();
    }

    fn close_compose(&mut self, cx: &mut Cx) {
        self.composing = false;
        self.compose_kept = None;
        cx.after(|w| {
            w.edit_set_text("");
            w.edit_hide();
        });
    }

    pub fn set_lang(&mut self, lang: &str) {
        self.menu = None;
        self.settings.lang = lang.to_string();
        i18n::set(lang);
        self.settings.save();
    }

    /// How many lines the open menu has.
    fn menu_len(&self, m: &Menu) -> usize {
        match m.of {
            MenuOf::Lang => lang_choices().len(),
            MenuOf::Row(id) => self.row_acts(id).len(),
        }
    }

    /// The keys of an open menu: arrows, Home, End, Enter, Esc.
    fn menu_key(&mut self, vk: u16, cx: &mut Cx) {
        let Some(m) = self.menu else { return };
        let last = self.menu_len(&m).saturating_sub(1);
        let hot = match (vk, m.hot) {
            (0x26, Some(k)) => k.saturating_sub(1),
            (0x26, None) | (0x23, _) => last,
            (0x28, Some(k)) => (k + 1).min(last),
            (0x28, None) | (0x24, _) => 0,
            (0x0D | 0x20, Some(k)) => {
                let id = if m.of == MenuOf::Lang { Id::Lang(k as u8) } else { Id::MenuItem(k as u8) };
                return self.act(id, cx);
            }
            (0x1B, _) => return self.act(Id::MenuShut, cx),
            _ => return,
        };
        self.menu = Some(Menu { hot: Some(hot), ..m });
        cx.repaint();
    }

    /// Opens the actions of a line of the history at `at`.
    fn open_row_menu(&mut self, id: u64, at: Pt, cx: &mut Cx) {
        if !self.row_acts(id).is_empty() {
            self.menu = Some(Menu { of: MenuOf::Row(id), at, hot: None });
            cx.repaint();
        }
    }

    /// The last thing that arrived, for the card's buttons.
    fn got_last(&self) -> Option<Entry> {
        let g = self.got.as_ref()?;
        self.history.iter().find(|e| g.ids.contains(&e.id) && e.state != State::Failed).cloned()
    }

    // ───────────────────────── actions ─────────────────────────

    pub fn act(&mut self, id: Id, cx: &mut Cx) {
        match id {
            Id::Title | Id::Row(_) | Id::DevRow(_) | Id::Scrollbar => {}
            Id::Min => cx.after(|w| w.minimize()),
            Id::Max => cx.after(|w| w.toggle_maximize()),
            Id::Close => cx.after(|w| w.close()),
            Id::Settings if self.view == View::Settings => self.act(Id::Back, cx),
            Id::Settings => {
                if self.composing {
                    self.close_compose(cx);
                }
                self.view = View::Settings;
                self.scroll = 0.0;
            }
            Id::Back => {
                self.menu = None;
                self.view = View::Home;
                self.scroll = 0.0;
            }
            Id::CopyLink => {
                if let Some(l) = self.link()
                    && self.win.copy_text(&l)
                {
                    self.copied = Some(Instant::now());
                }
            }
            Id::NewCode => {
                self.settings.token = util::new_token();
                self.settings.save();
                self.hub.set_token(&self.settings.token);
                self.note("new code".into());
                self.say(tr("New code: phones must scan again").into(), cx);
            }
            Id::SendFiles => {
                let title = tr("Choose files to send");
                cx.after(move |w| {
                    let paths = dialogs::pick_files(w.hwnd, title);
                    w.with(|h, cx| {
                        if let Some(app) = with_app(h) {
                            app.share(paths, cx);
                        }
                    });
                });
            }
            Id::SendText => {
                self.composing = true;
                self.compose_pending = true;
            }
            Id::ComposeSend => {
                let text = self.win.edit_text().unwrap_or_default();
                if !text.trim().is_empty() {
                    self.share_text(&text, cx);
                    self.close_compose(cx);
                }
            }
            Id::ComposeCancel => self.close_compose(cx),
            Id::Disconnect(i) => {
                if let Some(d) = self.devices.get(i).cloned() {
                    self.hub.revoke(&d.id);
                    self.note(format!("disconnect {}", d.name));
                    self.refresh_devices();
                    self.say(fill(tr("{} disconnected"), &[&d.name]), cx);
                }
            }
            Id::ClearHistory => {
                self.history.retain(|e| matches!(e.state, State::Running | State::Shared));
                self.forget_pictures();
                self.save_history();
            }
            Id::Open(id) => self.row_act(id, RowAct::Open, cx),
            Id::Folder(id) => self.row_act(id, RowAct::Folder, cx),
            Id::Copy(id) => self.row_act(id, RowAct::Copy, cx),
            Id::Stop(id) => self.row_act(id, RowAct::Stop, cx),
            Id::More(id) => {
                let r = self.hits.rect_of(|h| *h == Id::More(id)).unwrap_or_default();
                self.open_row_menu(id, pt(r.x, r.bottom() + 4.0), cx);
            }
            Id::MenuItem(k) => {
                if let Some(Menu { of: MenuOf::Row(id), .. }) = self.menu.take()
                    && let Some(a) = self.row_acts(id).get(k as usize)
                {
                    self.row_act(id, *a, cx);
                }
            }
            Id::GotOpen | Id::GotFolder | Id::GotCopy => {
                if let Some(e) = self.got_last() {
                    let a = match id {
                        Id::GotOpen => RowAct::Open,
                        Id::GotFolder => RowAct::Folder,
                        _ => RowAct::Copy,
                    };
                    self.row_act(e.id, a, cx);
                }
            }
            Id::GotClose => self.got = None,
            Id::Allow => self.answer(true, cx),
            Id::Refuse => self.answer(false, cx),
            Id::ChangeFolder => {
                let title = tr("Choose where received files go");
                cx.after(move |w| {
                    if let Some(p) = dialogs::pick_folder(w.hwnd, title) {
                        w.with(|h, cx| {
                            if let Some(app) = with_app(h) {
                                app.hub.set_folder(&p);
                                app.settings.folder = p;
                                app.settings.save();
                                cx.repaint();
                            }
                        });
                    }
                });
            }
            Id::OpenFolder => {
                let _ = std::fs::create_dir_all(&self.settings.folder);
                self.win.open(&self.settings.folder.to_string_lossy());
            }
            Id::CopyTextSwitch => {
                self.settings.copy_text = !self.settings.copy_text;
                self.settings.save();
            }
            Id::OpenLinksSwitch => {
                self.settings.open_links = !self.settings.open_links;
                self.settings.save();
            }
            Id::LangOpen => {
                let r = self.hits.rect_of(|h| *h == Id::LangOpen).unwrap_or_default();
                self.menu = Some(Menu { of: MenuOf::Lang, at: pt(r.x, r.bottom() + 6.0), hot: Some(lang_index(&self.settings.lang)) });
            }
            Id::MenuShut => self.menu = None,
            Id::Lang(k) => {
                let choices = lang_choices();
                self.set_lang(choices[(k as usize).min(choices.len() - 1)].0);
            }
        }
        cx.repaint();
    }

    fn tick(&mut self, cx: &mut Cx) {
        if self.hub.prune() {
            self.note("pruned".into());
        }
        self.refresh_devices();
        if self.ip_checked.elapsed() > Duration::from_secs(10) {
            self.ip_checked = Instant::now();
            self.ip = net::lan_ip();
        }
        if self.toast.as_ref().is_some_and(|(_, at)| at.elapsed() > Duration::from_secs(4)) {
            self.toast = None;
        }
        if self.history_dirty {
            self.save_history();
        }
        cx.repaint();
    }

    pub fn copied_recently(&self) -> bool {
        self.copied.is_some_and(|at| at.elapsed() < Duration::from_secs(2))
    }

    pub fn gfx(&self) -> &Rc<Gfx> {
        &self.gfx
    }

    pub fn max_scroll(&self, view_h: f32) -> f32 {
        (self.content_h - view_h).max(0.0)
    }
}

impl Handler for App {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        paint::paint(self, c, cx);
    }

    fn event(&mut self, ev: Event, cx: &mut Cx) {
        match ev {
            Event::MouseMove { p, .. } => {
                let h = self.hits.at(p).copied();
                if let Some((y0, from)) = self.drag {
                    let k = self.content_h / self.view_h.max(1.0);
                    self.scroll = (from + (p.y - y0) * k).clamp(0.0, self.max_scroll(self.view_h));
                    cx.repaint();
                    return;
                }
                if let (Some(Id::Lang(k) | Id::MenuItem(k)), Some(m)) = (h, &mut self.menu) {
                    m.hot = Some(k as usize);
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
            Event::MouseDown { p, button: Button::Left, .. } => {
                self.pressed = self.hits.at(p).copied();
                if self.pressed == Some(Id::Scrollbar) {
                    self.drag = Some((p.y, self.scroll));
                }
                cx.capture(true);
                cx.repaint();
            }
            Event::MouseUp { p, button: Button::Left, .. } => {
                cx.capture(false);
                self.drag = None;
                let up = self.hits.at(p).copied();
                if let (Some(a), Some(b)) = (self.pressed.take(), up)
                    && a == b
                {
                    // while a device asks, only the answer (and the window buttons) count
                    if self.asks.is_empty() || matches!(a, Id::Allow | Id::Refuse | Id::Min | Id::Max | Id::Close) {
                        self.act(a, cx);
                    }
                }
                cx.repaint();
            }
            Event::MouseDown { p, button: Button::Right, .. } => {
                // the actions of the line under the pointer (or under the keyboard's ring)
                self.menu = None;
                let row = match self.hits.at(p) {
                    Some(Id::Row(i) | Id::Open(i) | Id::Copy(i) | Id::Folder(i) | Id::Stop(i) | Id::More(i)) if self.asks.is_empty() => Some(*i),
                    _ => None,
                };
                if let Some(i) = row {
                    self.open_row_menu(i, p, cx);
                }
                cx.repaint();
            }
            Event::Wheel { p, dy, .. } => {
                self.menu = None;
                if self.pane_h > 0.0 && p.x < PANE_W {
                    self.pane_scroll = (self.pane_scroll - dy * 64.0).max(0.0);
                } else {
                    self.scroll = (self.scroll - dy * 64.0).max(0.0);
                }
                cx.repaint();
            }
            Event::Key { vk, .. } if self.menu.is_some() => self.menu_key(vk, cx),
            Event::EditKey { vk: 0x0D, .. } => self.act(Id::ComposeSend, cx),
            Event::EditKey { vk: 0x1B, .. } => self.act(Id::ComposeCancel, cx),
            Event::Key { vk: 0x1B, .. } if !self.asks.is_empty() => self.answer(false, cx),
            Event::Key { vk: 0x1B, .. } if self.view == View::Settings => self.act(Id::Back, cx),
            Event::Key { vk: 0x56, mods, .. } if mods.ctrl && self.view == View::Home => {
                // Ctrl+V: files copied in Explorer are offered
                let paths = clipboard_files(self.win.hwnd);
                if !paths.is_empty() {
                    self.share(paths, cx);
                }
            }
            Event::Timer(TICK) => self.tick(cx),
            Event::Opened(text) => {
                let paths: Vec<PathBuf> = parse_args(&text).into_iter().map(PathBuf::from).collect();
                if !paths.is_empty() {
                    self.share(paths, cx);
                }
                self.win.bring_to_front();
            }
            Event::Close | Event::EndSession => {
                // (the server's threads reach the window no more: what became whole at the last moment is said here)
                for (id, path) in self.hub.close() {
                    self.is_whole(id, path);
                }
                // a file still on its way stopped with the window
                for e in self.history.iter_mut().filter(|e| e.state == State::Running) {
                    e.state = State::Failed;
                }
                self.save_history();
            }
            Event::Resized | Event::Scale | Event::Active(_) | Event::SystemTheme => cx.repaint(),
            _ => {}
        }
    }

    fn area(&self, p: Pt) -> Area {
        match self.hits.at(p) {
            Some(Id::Max) => Area::MaxButton,
            Some(Id::Min | Id::Close | Id::Settings | Id::Back) => Area::Control,
            Some(Id::Title) => Area::Caption,
            None if p.y < parts::TITLE_H => Area::Caption,
            _ => Area::Client,
        }
    }

    fn cursor(&self, p: Pt) -> Cursor {
        match self.hits.at(p) {
            Some(Id::Min | Id::Max | Id::Close | Id::Title | Id::Row(_) | Id::DevRow(_) | Id::MenuShut | Id::Scrollbar) | None => Cursor::Arrow,
            Some(_) => Cursor::Hand,
        }
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

/// What can be done with a line of the history, the most useful first (the first is what a click on it does).
pub fn row_acts(e: &Entry) -> Vec<RowAct> {
    use RowAct::*;
    if e.state == State::Running {
        return Vec::new();
    }
    let mut v = match (e.kind, &e.path) {
        // (a program a phone sent never starts from a simple click: its folder opens; "Open" stays in the menu)
        (Kind::File, Some(p)) if e.dir == Dir::In && crate::util::can_run(p) => vec![Folder, Open],
        (Kind::File, Some(_)) => vec![Open, Folder],
        (Kind::File, None) => vec![],
        (Kind::Link, _) => vec![Open, Copy],
        (Kind::Text, _) => vec![Copy],
    };
    if e.state == State::Shared {
        v.push(Stop);
    } else {
        if e.kind != Kind::File || e.path.is_some() {
            v.push(Again);
        }
        v.push(Remove);
    }
    v
}

/// `"a b.txt" "c.txt"` → the paths (as `main` joins them for a running Plume Drop).
pub fn parse_args(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for ch in line.chars() {
        match ch {
            '"' => quoted = !quoted,
            ' ' if !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Files copied in Explorer (Ctrl+C), if the clipboard holds some.
fn clipboard_files(hwnd: windows::Win32::Foundation::HWND) -> Vec<PathBuf> {
    use windows::Win32::{
        System::DataExchange::{CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard},
        UI::Shell::HDROP,
    };
    const CF_HDROP: u32 = 15;
    unsafe {
        if IsClipboardFormatAvailable(CF_HDROP).is_err() || OpenClipboard(Some(hwnd)).is_err() {
            return Vec::new();
        }
        let out = match GetClipboardData(CF_HDROP) {
            Ok(h) => dropped_files(HDROP(h.0)),
            Err(_) => Vec::new(),
        };
        let _ = CloseClipboard();
        out
    }
}

/// The paths in a drop handle (dropped on the window, or copied in Explorer).
pub fn dropped_files(drop: windows::Win32::UI::Shell::HDROP) -> Vec<PathBuf> {
    use windows::Win32::UI::Shell::DragQueryFileW;
    let mut out = Vec::new();
    unsafe {
        let n = DragQueryFileW(drop, u32::MAX, None);
        for i in 0..n {
            let len = DragQueryFileW(drop, i, None) as usize;
            let mut buf = vec![0u16; len + 1];
            let got = DragQueryFileW(drop, i, Some(&mut buf)) as usize;
            out.push(PathBuf::from(String::from_utf16_lossy(&buf[..got])));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Explorer asked to select a file that is not there opens the Documents folder instead.
    #[test]
    fn a_file_that_is_gone_is_not_asked_of_explorer() {
        let dir = std::env::temp_dir().join(format!("plume-drop-gone-{}", util::random_text(8)));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("photo.jpg");
        std::fs::write(&file, b"x").unwrap();
        assert_eq!(in_folder(&file), (Some(file.as_path()), false));
        std::fs::remove_file(&file).unwrap();
        assert_eq!(in_folder(&file), (Some(dir.as_path()), true));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(in_folder(&file), (None, true));
    }

    #[test]
    fn every_language_is_offered() {
        let choices = lang_choices();
        assert_eq!(choices.len(), plume_ui::lang::ALL.len() + 1);
        assert_eq!((choices[0].0, lang_index("system")), ("system", 0));
        for (i, (_, code, name)) in plume_ui::lang::ALL.iter().enumerate() {
            assert_eq!(choices[i + 1], (*code, *name));
            // a settings file with that code keeps it, and the list finds it
            let set: Settings = serde_json::from_str(&format!(r#"{{"lang":"{code}"}}"#)).unwrap();
            assert_eq!((set.lang.as_str(), lang_index(&set.lang)), (*code, i + 1));
        }
        // an older file ("en", "fr", "system") still works; an unknown code is System
        assert_eq!((lang_index("en"), lang_index("fr")), (1, 2));
        for unknown in ["", "auto", "xx", "klingon"] {
            assert_eq!(lang_index(unknown), 0, "{unknown}");
        }
    }

    #[test]
    fn a_row_offers_what_fits_it() {
        use RowAct::*;
        let mut e = Entry {
            id: 1,
            dir: Dir::In,
            kind: Kind::File,
            name: "a.jpg".into(),
            path: Some("C:\\x\\a.jpg".into()),
            size: 1,
            done: 1,
            state: State::Done,
            device: "Pixel".into(),
            at: 1,
            saves: 0,
        };
        assert_eq!(row_acts(&e), [Open, Folder, Again, Remove]);
        // a program received: its folder first
        let run = Entry { dir: Dir::In, path: Some(PathBuf::from(r"C:\x\Setup.EXE")), ..e.clone() };
        assert_eq!(row_acts(&run), [Folder, Open, Again, Remove]);
        assert_eq!(row_acts(&Entry { dir: Dir::Out, ..run }), [Open, Folder, Again, Remove]);
        // on its way: nothing yet; it failed: only taken off the list
        e.state = State::Running;
        assert_eq!(row_acts(&e), []);
        (e.state, e.path) = (State::Failed, None);
        assert_eq!(row_acts(&e), [Remove]);
        (e.kind, e.state) = (Kind::Text, State::Done);
        assert_eq!(row_acts(&e), [Copy, Again, Remove]);
        // offered to the phones: it is stopped before it can be sent again or taken off the list
        (e.kind, e.dir, e.state) = (Kind::Link, Dir::Out, State::Shared);
        assert_eq!(row_acts(&e), [Open, Copy, Stop]);
    }

    #[test]
    fn args() {
        assert_eq!(parse_args(r#""C:\a b\c.txt" "D:\x.jpg""#), vec![r"C:\a b\c.txt", r"D:\x.jpg"]);
        assert_eq!(parse_args(""), Vec::<String>::new());
    }
}
