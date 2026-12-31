//! The app: what its pages share ([`Core`]), what they may ask ([`Do`]), which one is shown, and the window around
//! them. What happens between a game, the key and a clip is in [`flow`].

pub mod clip;
pub mod first;
pub mod flow;
pub mod home;
pub mod kit;
pub mod settings;
pub mod side;

use crate::{
    cost::Cost,
    draw::ic,
    engine::{Trouble, sound::Mic},
    export::Work,
    games::Game,
    i18n::tr,
    keys::Held,
    library::Library,
    msg::Msg,
    settings::{Rule, Settings},
    sys,
    thumbs::Thumbs,
};
use kit::{Board, Did};
use plume_ui::{
    Area, Canvas, Cursor, Cx, Event, Gfx, Handler, PaintCx, Pt, Rect, Theme, Window, icons, look,
    parts::{SIDEBAR_W, TITLE_H},
    rect,
};
use std::{any::Any, cell::Cell, path::PathBuf, rc::Rc, time::Instant};

pub const LOGO: &[u8] = include_bytes!("../../../../assets/brand/plume-replay-256.png");
pub const LOGO_KEY: u64 = 1 << 61;
/// The app's own colour, when Plume Suite sets none.
pub const ACCENT: u32 = 0x7c4dff;

/// What the window shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Where {
    First,
    Clips,
    /// One clip: the player and the cut. It fills the window.
    Clip(u64),
    Settings,
}

/// Which clips the library shows: chosen in the sidebar.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Pick {
    #[default]
    All,
    Stars,
    Game(String),
}

/// What a page asks of the app (`Core::ask`): done once its event is over.
#[derive(Clone, Debug, PartialEq)]
pub enum Do {
    Go(Where),
    /// Saves the last moments, as the key does.
    Save,
    /// The last moments of games are kept, or nothing is.
    On(bool),
    /// A setting changed: it is saved, and what depends on it follows.
    Changed(Part),
    /// What a program is (added to the settings' list), or no longer anything (`None`).
    Rule {
        exe: String,
        name: String,
        take: Option<bool>,
    },
    /// The program in front is a game, or is not (`State::Ask`).
    Answer(bool),
    /// This part of a clip as a new one, nothing encoded again (`None`: all of it).
    Part {
        id: u64,
        part: Option<(f64, f64)>,
    },
    /// This part of a clip in its place: the whole one goes to the Recycle Bin.
    Trim {
        id: u64,
        part: Option<(f64, f64)>,
    },
    /// Copied to be pasted elsewhere: the file itself, or this part of it, nothing encoded again.
    Copy {
        id: u64,
        part: Option<(f64, f64)>,
    },
    /// Copied so that it weighs less than the limit of the settings: as it is when it already does.
    Small {
        id: u64,
        part: Option<(f64, f64)>,
    },
    /// A tall one for phones, cut in the picture (`at`: 0 left, 1 right).
    Tall {
        id: u64,
        part: Option<(f64, f64)>,
        at: f32,
    },
    /// Stops what is being made.
    StopMaking,
    /// Five seconds of the screen, saved and played: does all work here?
    Try,
    /// A field that takes a key has the keyboard (`true`), or no longer: today's key does nothing meanwhile.
    Typing(bool),
    /// `Core::mics` and `Core::running` are read again, by a worker.
    Lists,
    /// `Live::loud` is read again at once: a page shows it move.
    Loud,
    /// Starts with Windows, or not.
    Autostart(bool),
    /// The first start is over.
    Started,
    /// The dialog that chooses where the clips go.
    PickFolder,
    /// The folder of the clips, in Explorer.
    OpenFolder,
}

/// Which settings changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// What is captured and how (size, pictures a second, sharpness, sounds, pointer, screen).
    Capture,
    Length,
    Key,
    Folder,
    /// The theme, the language.
    Look,
    /// Nothing else depends on it.
    Other,
}

/// What Plume Replay is doing.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum State {
    /// Turned off by the person.
    #[default]
    Off,
    /// No game yet.
    Waiting,
    /// A program fills the screen: is it a game? (Its name.)
    Ask(String),
    /// A game is there, its first pictures are on their way.
    Starting,
    /// A clip can be made at any time.
    Ready,
    /// The game is put away in the taskbar: nothing is captured until it comes back.
    Away,
    /// The game is closed: its last moments can still be saved for a while.
    Over,
    Wrong(Trouble),
}

/// What is going on, for the pages.
#[derive(Clone, Debug, Default)]
pub struct Live {
    pub state: State,
    /// The game being kept, or the one just closed ("" : none).
    pub game: String,
    /// The seconds a clip could hold now, and the memory they take.
    pub held: f32,
    pub bytes: u64,
    /// The size of the pictures, and what encodes them.
    pub size: (u32, u32),
    pub encoder: String,
    /// A sound that was asked for and does not come; the clips are made without it.
    pub deaf: Option<Trouble>,
    /// The highest sound lately (0 to 1): the PC, the microphone.
    pub loud: [f32; 2],
    pub key: Held,
    /// While the settings are shown.
    pub cost: Option<Cost>,
    /// The clip saved last since the app started.
    pub last: Option<u64>,
    /// A clip is being written now.
    pub saving: bool,
    /// The capture asked by `Do::Try` is going on, since then.
    pub trying: Option<Instant>,
}

/// A file being made from a clip.
pub struct Making {
    pub id: u64,
    pub work: Work,
    pub then: Then,
}

/// What becomes of the file once it is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    /// It is one more clip.
    Clip,
    /// It is copied, to be pasted somewhere.
    Copy,
    /// It takes the place of the clip it was made from.
    Place,
}

struct Said {
    words: String,
    act: Option<(String, Do)>,
    bad: bool,
    at: Instant,
}

/// What every page can read and change.
pub struct Core {
    pub win: Window,
    pub gfx: Rc<Gfx>,
    /// The app's own folder.
    pub dir: PathBuf,
    pub set: Settings,
    pub theme: Theme,
    pub library: Library,
    pub thumbs: Thumbs,
    pub live: Live,
    pub pick: Pick,
    pub making: Option<Making>,
    /// It starts with Windows.
    pub autostart: bool,
    /// The microphones, and the programs that have a window: read when a page asks (`Do::Lists`). None: not yet.
    pub mics: Option<Vec<Mic>>,
    pub running: Option<Vec<Game>>,
    todo: Vec<Do>,
    said: Option<Said>,
}

impl Core {
    pub fn ask(&mut self, d: Do) {
        self.todo.push(d);
    }

    /// A word at the bottom of the window, for a few seconds. Read aloud by screen readers.
    pub fn say(&mut self, words: impl Into<String>) {
        self.said(words.into(), None, false);
    }

    /// The same with a button.
    pub fn say_act(&mut self, words: impl Into<String>, action: &str, d: Do) {
        self.said(words.into(), Some((action.into(), d)), false);
    }

    /// What went wrong: it stays longer.
    pub fn complain(&mut self, words: impl Into<String>) {
        self.said(words.into(), None, true);
    }

    fn said(&mut self, words: String, act: Option<(String, Do)>, bad: bool) {
        plume_ui::access::say(self.win.hwnd, &words);
        self.said = Some(Said { words, act, bad, at: Instant::now() });
        self.win.repaint();
    }

    /// The last words said, when they tell what went wrong.
    pub fn trouble(&self) -> Option<&str> {
        self.said.as_ref().filter(|s| s.bad).map(|s| s.words.as_str())
    }

    /// Writes the settings. False: they could not be.
    pub fn save(&self) -> bool {
        self.set.save(&self.dir)
    }

    /// The window is about to go: where it is, for next time.
    fn save_place(&mut self) {
        if sys::seen(self.win.hwnd) {
            self.set.win = self.win.placement().map(|p| (p.x, p.y, p.w, p.h, p.maximized));
        }
        self.save();
    }

    /// The last words said in the window, for the tests.
    #[cfg(feature = "test-hook")]
    pub fn last_words(&self) -> Option<&str> {
        self.said.as_ref().map(|s| s.words.as_str())
    }
}

/// A page of the window.
pub trait Page {
    /// Draws itself in `r`: the whole height of the window, beside the sidebar if there is one. The window's three
    /// buttons are drawn over its top right corner (`parts::CAPTION_W` × 3, `parts::CAPTION_H`).
    fn paint(&mut self, c: &mut Canvas, r: Rect, core: &mut Core, cx: &mut PaintCx);

    /// Its menu or its dialog, over everything else of the window (`w` × `h`).
    fn above(&mut self, _c: &mut Canvas, _w: f32, _h: f32, _core: &mut Core) {}

    /// While it is true, every event comes here alone: a menu or a dialog is open.
    fn modal(&self) -> bool {
        false
    }

    /// It fills the whole screen: the window has neither its buttons nor its edges.
    fn full(&self) -> bool {
        false
    }

    fn event(&mut self, ev: &Event, core: &mut Core, cx: &mut Cx);

    /// The pointer over one of its controls (None: nothing to press there).
    fn over(&self, p: Pt) -> Option<Cursor>;

    /// It is shown from now on, or the window comes back with it.
    fn enter(&mut self, _at: Where, _core: &mut Core, _cx: &mut Cx) {}

    /// Another page is shown, or the window is put away: nothing goes on, large things are freed.
    fn leave(&mut self, _core: &mut Core, _cx: &mut Cx) {}

    /// How high the words said at the bottom of the window are to stand, over what the page shows there.
    fn foot(&self) -> f32 {
        0.0
    }

    /// Its controls and where they are, for the tests.
    #[cfg(feature = "test-hook")]
    fn targets(&self) -> Vec<(String, Rect)>;

    /// What the tests may want to know of it.
    #[cfg(feature = "test-hook")]
    fn describe(&self) -> serde_json::Value {
        serde_json::Value::Null
    }
}

/// The window's own controls.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Frame {
    Min,
    Max,
    Close,
    Toast,
    Act,
}

pub struct App {
    pub core: Core,
    pub at: Where,
    side: side::Side,
    first: first::First,
    home: home::Home,
    clip: clip::ClipPage,
    settings: settings::SettingsPage,
    frame: Board<Frame>,
    pub flow: flow::Flow,
    /// The settings could be written the last time.
    kept: bool,
    /// The window was shown since the start.
    seen: bool,
    quitting: Rc<Cell<bool>>,
}

/// Timers: the words at the bottom, the state.
const SAID: usize = 1;
const TICK: usize = 2;

pub fn with_app(h: &mut dyn Handler) -> Option<&mut App> {
    h.as_any().downcast_mut::<App>()
}

pub fn theme_for(s: &Settings) -> Theme {
    let own = Some(plume_ui::Color::hex(ACCENT));
    if let Some(dark) = look::contrast_theme() {
        return Theme::contrasted(dark, look::accent(own));
    }
    let mut t = look::theme(&s.theme, own);
    if !t.dark {
        // (the small grey words of the light theme are at 3.5 on its ground: at 4.5, they are read without an effort)
        t.t3.a = t.t3.a.max(0.78);
    }
    t
}

/// What is wrong, and what to do about it.
pub fn trouble(t: Trouble) -> (&'static str, &'static str) {
    match t {
        Trouble::NoWindowsPart => (
            tr("This Windows has no video part"),
            tr("It is an N edition: add the Media Feature Pack in the optional features of Windows, then restart the PC."),
        ),
        Trouble::NoEncoder => (
            tr("The graphics card refuses to encode"),
            tr("Update its driver, or close the other programs that record the screen. A few cards cannot record at all."),
        ),
        Trouble::NoPicture => (tr("The game gives no picture"), tr("Choose the borderless window mode in the video settings of the game.")),
        Trouble::Black => (
            tr("The picture of the game is black"),
            tr("Choose the borderless window mode in the video settings of the game. A few games forbid being recorded."),
        ),
        Trouble::NoSound => (tr("The sound of the PC is missing"), tr("Clips are saved without it. Check the sound output in Windows.")),
        Trouble::NoMic => {
            (tr("The microphone does not answer"), tr("Clips are saved without it. Check that it is plugged in and that Windows lets apps use it."))
        }
    }
}

impl App {
    pub fn new(win: Window, gfx: Rc<Gfx>, dir: PathBuf, set: Settings, quitting: Rc<Cell<bool>>) -> App {
        let library = Library::open(&set.save_dir(), &dir);
        App {
            at: if set.asked { Where::Clips } else { Where::First },
            core: Core {
                win,
                gfx,
                theme: theme_for(&set),
                library,
                thumbs: Thumbs::new(&dir),
                dir,
                set,
                live: Live::default(),
                pick: Pick::All,
                making: None,
                autostart: sys::autostart(),
                mics: None,
                running: None,
                todo: vec![],
                said: None,
            },
            side: side::Side::default(),
            first: first::First::default(),
            home: home::Home::default(),
            clip: clip::ClipPage::default(),
            settings: settings::SettingsPage::default(),
            frame: Board::default(),
            flow: flow::Flow::new(win),
            kept: true,
            seen: false,
            quitting,
        }
    }

    /// The page shown, and what it shares with the others.
    fn page(&mut self) -> (&mut dyn Page, &mut Core) {
        let App { at, first, home, clip, settings, core, .. } = self;
        let p: &mut dyn Page = match at {
            Where::First => first,
            Where::Clips => home,
            Where::Clip(_) => clip,
            Where::Settings => settings,
        };
        (p, core)
    }

    fn page_ref(&self) -> &dyn Page {
        match self.at {
            Where::First => &self.first,
            Where::Clips => &self.home,
            Where::Clip(_) => &self.clip,
            Where::Settings => &self.settings,
        }
    }

    /// The sidebar is there, except on the pages that fill the window.
    fn sided(&self) -> bool {
        matches!(self.at, Where::Clips | Where::Settings)
    }

    // ---- the window ----

    /// Shows the window, on this page.
    pub fn show(&mut self, at: Option<Where>, cx: &mut Cx) {
        let was = sys::seen(self.core.win.hwnd);
        let to = if self.core.set.asked { at.unwrap_or(self.at) } else { Where::First };
        if !was || to != self.at {
            self.go(to, cx);
        }
        // (a window made near the clock has its place already, but not that it filled the screen)
        let full = !was && !self.seen && self.core.set.win.is_some_and(|w| w.4);
        self.seen = true;
        cx.after(move |w| {
            if full && !sys::no_activate() && !w.is_maximized() {
                w.toggle_maximize();
            }
            sys::show(w.hwnd, true);
            w.with(|h, cx| {
                if let Some(a) = with_app(h) {
                    a.tick(cx);
                }
            });
        });
        cx.repaint();
    }

    /// The page lets go of everything: a window that fills the screen takes its place back, which is then saved.
    fn rest_page(&mut self, cx: &mut Cx) {
        let (p, core) = self.page();
        p.leave(core, cx);
    }

    pub fn go(&mut self, to: Where, cx: &mut Cx) {
        // (until the first start is over, "back" from its trial leads to it)
        let to = if self.core.set.asked || matches!(to, Where::Clip(_)) { to } else { Where::First };
        self.rest_page(cx);
        cx.window.edit_hide();
        self.at = to;
        self.core.library.look();
        self.core.autostart = sys::autostart();
        let (p, core) = self.page();
        p.enter(to, core, cx);
        self.tick(cx);
        cx.repaint();
    }

    /// The window is closed by the person: the app goes on near the clock, with as little as it can.
    pub fn put_away(&mut self, cx: &mut Cx) {
        // (already near the clock: it is an update that asks it to close, and nobody has to be told where it went)
        if !unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(self.core.win.hwnd) }.as_bool() {
            return;
        }
        self.rest_page(cx);
        cx.window.edit_hide();
        self.at = if self.core.set.asked { Where::Clips } else { Where::First };
        self.core.thumbs.rest();
        self.core.said = None;
        let first = !std::mem::replace(&mut self.core.set.told, true);
        self.seen = true;
        self.core.save_place();
        if first {
            self.whisper(crate::toast::Kind::Info, tr("Plume Replay is still there"), tr("Near the clock. To quit it, use the menu of its icon."), 5.0);
        }
        // (what the page asked as it was left)
        self.run(cx);
        cx.after(|w| {
            sys::show(w.hwnd, false);
            w.rest();
            w.with(|h, cx| {
                if let Some(a) = with_app(h) {
                    a.tick(cx);
                }
            });
            sys::give_back(w.hwnd.0 as isize);
        });
    }

    pub fn quit(&mut self, cx: &mut Cx) {
        self.quitting.set(true);
        crate::toast::hide();
        // (while it is still seen: once hidden, neither its place nor a name being typed can be read any more)
        self.rest_page(cx);
        self.core.save_place();
        cx.after(|w| {
            // (gone at once, whatever the end of the rest waits for)
            sys::show(w.hwnd, false);
            w.close();
        });
    }

    pub fn new_look(&mut self, cx: &mut Cx) {
        look::reload();
        self.core.theme = theme_for(&self.core.set);
        self.core.win.set_dark(self.core.theme.dark);
        cx.repaint();
    }

    // ---- events ----

    fn handle(&mut self, ev: Event, cx: &mut Cx) {
        match &ev {
            Event::Timer(TICK) => self.tick(cx),
            Event::Timer(SAID) => {
                // (the keyboard is on its button: it waits)
                let held = cx.window.ring() == Some(plume_ui::parts::key_of(&Frame::Act));
                let over = |s: &Said| !(held && s.act.is_some()) && s.at.elapsed().as_secs_f32() > if s.bad || s.act.is_some() { 8.0 } else { 4.0 };
                if self.core.said.as_ref().is_none_or(over) {
                    self.core.said = None;
                    cx.timer(SAID, None);
                    cx.repaint();
                }
            }
            Event::Opened(text) => {
                let args: Vec<String> = text.lines().map(String::from).collect();
                self.asked(&args, cx);
            }
            Event::Close => {
                self.rest_page(cx);
                self.core.save_place();
                self.last_try();
                self.flow.end();
            }
            Event::EndSession => {
                self.rest_page(cx);
                self.core.save_place();
                self.last_try();
                // (Windows, or an update, waits a few seconds)
                flow::finish(std::time::Duration::from_secs(4));
                // (ended by an update, it would leave its icon beside the one of the new version)
                self.flow.tray.remove();
            }
            Event::SystemTheme => self.new_look(cx),
            Event::Active(on) => {
                if *on {
                    self.core.library.look();
                    // (it may have been changed meanwhile in Plume Suite, or in Windows)
                    self.core.autostart = sys::autostart();
                    self.tick(cx);
                }
                self.side.event(&ev, &mut self.core, cx);
                let (p, core) = self.page();
                p.event(&ev, core, cx);
                cx.repaint();
            }
            Event::MouseDown { p, .. } => {
                if self.frame.at(*p).is_some() && !self.page_ref().modal() {
                    self.frame.mouse(&ev, cx);
                } else if self.sided() && p.x < SIDEBAR_W && !self.page_ref().modal() {
                    self.side.event(&ev, &mut self.core, cx);
                } else {
                    let (p, core) = self.page();
                    p.event(&ev, core, cx);
                }
            }
            Event::MouseMove { .. } | Event::MouseUp { .. } | Event::MouseLeave => {
                match self.frame.mouse(&ev, cx) {
                    Did::Click(Frame::Min, _) => self.core.win.minimize(),
                    Did::Click(Frame::Max, _) => self.core.win.toggle_maximize(),
                    Did::Click(Frame::Close, _) => self.core.win.close(),
                    Did::Click(Frame::Toast, _) => self.core.said = None,
                    Did::Click(Frame::Act, _) => {
                        if let Some((_, d)) = self.core.said.take().and_then(|s| s.act) {
                            self.core.ask(d);
                        }
                    }
                    _ => {}
                }
                if self.sided() && !self.page_ref().modal() {
                    self.side.event(&ev, &mut self.core, cx);
                }
                let (p, core) = self.page();
                p.event(&ev, core, cx);
            }
            Event::Key { vk: 0xBC, mods, .. } if mods.ctrl && self.sided() => self.core.ask(Do::Go(Where::Settings)),
            // (the wheel over the sidebar, the arrows in its list of games)
            Event::Key { .. } | Event::Wheel { .. } if self.sided() && !self.page_ref().modal() && self.side.takes(&ev, &mut self.core, cx) => {}
            _ => {
                let (p, core) = self.page();
                p.event(&ev, core, cx);
                if matches!(ev, Event::Resized | Event::Scale) {
                    // (put in the taskbar or brought back: what is shown is looked at again, or no longer)
                    self.sight(cx);
                    cx.repaint();
                }
            }
        }
        self.run(cx);
    }

    /// Does what was asked during an event.
    fn run(&mut self, cx: &mut Cx) {
        // (what is asked may ask in turn; never without end)
        for _ in 0..20 {
            let list = std::mem::take(&mut self.core.todo);
            if list.is_empty() {
                break;
            }
            for d in list {
                self.carry(d, cx);
            }
            cx.repaint();
        }
        if self.core.said.is_some() {
            cx.timer(SAID, Some(250));
        }
        self.sweep();
    }

    fn carry(&mut self, d: Do, cx: &mut Cx) {
        match d {
            Do::Go(w) => self.go(w, cx),
            Do::Changed(p) => {
                self.keep_settings();
                match p {
                    Part::Look => {
                        crate::i18n::set(&self.core.set.lang);
                        self.new_look(cx);
                    }
                    Part::Folder => self.core.library = Library::open(&self.core.set.save_dir(), &self.core.dir),
                    _ => {}
                }
                self.changed(p, cx);
            }
            Do::Autostart(on) => {
                if !sys::set_autostart(on) {
                    self.core.complain(tr("Windows refused the change."));
                }
                self.core.autostart = sys::autostart();
            }
            Do::Typing(on) => self.rest_keys(on),
            Do::Lists => {
                // (tests never show the names of the real devices and programs)
                #[cfg(feature = "test-hook")]
                if let Some((mics, running)) = crate::test_hook::lists() {
                    return crate::msg::post(Msg::Lists(mics, running));
                }
                std::thread::spawn(|| crate::msg::post(Msg::Lists(crate::engine::sound::mics(), crate::games::running())));
            }
            Do::Started => {
                self.core.set.asked = true;
                self.core.ask(Do::Changed(Part::Capture));
                self.core.ask(Do::Go(Where::Clips));
            }
            Do::Rule { exe, name, take } => {
                match take {
                    Some(take) => self.core.set.rule(&exe, &name, take),
                    None => self.core.set.games.retain(|r: &Rule| r.exe != exe.to_lowercase()),
                }
                self.keep_settings();
                self.rules();
            }
            Do::PickFolder => cx.after(|w| {
                if let Some(d) = plume_ui::dialogs::pick_folder(w.hwnd, tr("Where to save the clips")) {
                    w.with(|h, cx| {
                        if let Some(a) = with_app(h) {
                            a.core.set.folder = if d == crate::files::default_folder() { String::new() } else { d.display().to_string() };
                            a.core.ask(Do::Changed(Part::Folder));
                            a.run(cx);
                        }
                    });
                }
            }),
            Do::OpenFolder => crate::ops::open_folder(&self.core),
            d => self.go_on(d, cx),
        }
    }

    /// Writes what was changed, and says so (once) when the disk refuses.
    fn keep_settings(&mut self) {
        let kept = self.core.save();
        if !kept && self.kept {
            self.core.complain(tr("Your settings could not be saved. Is the disk full?"));
        }
        self.kept = kept;
    }

    /// What the threads tell.
    pub fn hear(&mut self, m: Msg, cx: &mut Cx) {
        match m {
            Msg::Ask(args) => self.asked(&args, cx),
            Msg::Key(at) => self.key(at),
            Msg::Library(f) => self.core.library.heard(f),
            Msg::Thumb(t) => self.core.thumbs.heard(t),
            Msg::Cost(c) => self.core.live.cost = Some(c),
            Msg::Lists(mics, running) => (self.core.mics, self.core.running) = (Some(mics), Some(running)),
            Msg::Tray(n) => self.tray_chosen(n, cx),
            Msg::Wake => {}
            m => self.told(m, cx),
        }
        self.run(cx);
        cx.repaint();
    }

    #[cfg(feature = "test-hook")]
    pub fn targets(&self) -> Vec<(String, Rect)> {
        let mut v = self.frame.targets();
        if self.sided() {
            v.extend(self.side.targets());
        }
        v.extend(self.page_ref().targets());
        v
    }

    #[cfg(feature = "test-hook")]
    pub fn describe(&self) -> serde_json::Value {
        self.page_ref().describe()
    }

    fn paint_all(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let t = self.core.theme.clone();
        let (w, h) = (cx.w, cx.h);
        c.skin(&t);
        c.clear(t.bg);
        self.frame.clear();
        let r = if self.sided() { rect(SIDEBAR_W, 0.0, w - SIDEBAR_W, h) } else { rect(0.0, 0.0, w, h) };
        let from = c.noted();
        {
            let (p, core) = self.page();
            p.paint(c, r, core, cx);
        }
        if self.sided() {
            let page = c.noted() - from;
            self.side.paint(c, h, self.at, &mut self.core, cx);
            // (the sidebar is read before the page)
            c.arrange(from, |n| n.rotate_left(page));
        }
        let ids = [Frame::Min, Frame::Max, Frame::Close];
        let hot = ids.iter().position(|i| self.frame.hover == Some(*i) || self.frame.pressed == Some(*i));
        if !self.page_ref().full() {
            for (r, id) in c.window_buttons(w, cx.maximized, cx.active, hot, &ids).into_iter().zip(ids) {
                self.frame.put(r, id);
            }
        }
        {
            let (p, core) = self.page();
            p.above(c, w, h, core);
        }
        let h = h - self.page_ref().foot();
        if let Some(s) = &self.core.said {
            let icon = if s.bad { &ic::WARN } else { &icons::CHECK };
            match &s.act {
                Some((label, _)) => {
                    let (r, a) = c.toast_act(w, h, Some(icon), &s.words, label, self.frame.st(&Frame::Act), &"said", &Frame::Act);
                    self.frame.put(r, Frame::Toast);
                    self.frame.put(a, Frame::Act);
                }
                None => {
                    let r = c.toast(w, h, Some(icon), &s.words, &"said");
                    self.frame.put(r, Frame::Toast);
                }
            }
        }
        self.core.thumbs.drawn(c);
        #[cfg(feature = "test-hook")]
        crate::test_hook::shoot(c);
    }
}

impl Handler for App {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        self.paint_all(c, cx);
    }
    fn event(&mut self, ev: Event, cx: &mut Cx) {
        self.handle(ev, cx);
    }
    fn area(&self, p: Pt) -> Area {
        if self.page_ref().modal() {
            return Area::Client;
        }
        if self.page_ref().full() {
            // (no edge to resize there)
            return if p.y < 6.0 { Area::Control } else { Area::Client };
        }
        match self.frame.at(p) {
            Some(Frame::Max) => Area::MaxButton,
            Some(Frame::Min | Frame::Close) => Area::Control,
            Some(_) => Area::Client,
            None if self.sided() && self.side.over(p).is_some() || self.page_ref().over(p).is_some() => Area::Client,
            None if p.y < TITLE_H => Area::Caption,
            None => Area::Client,
        }
    }
    fn cursor(&self, p: Pt) -> Cursor {
        match self.frame.at(p) {
            Some(Frame::Toast | Frame::Act) => return Cursor::Hand,
            Some(_) => return Cursor::Arrow,
            None => {}
        }
        if self.sided()
            && let Some(c) = self.side.over(p)
        {
            return c;
        }
        self.page_ref().over(p).unwrap_or(Cursor::Arrow)
    }
    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_words_can_be_read() {
        use plume_ui::parts::contrast;
        for theme in ["dark", "light"] {
            let t = theme_for(&Settings { theme: theme.into(), ..Default::default() });
            for bg in [t.bg, t.bg2, t.card.over(t.bg)] {
                assert!(contrast(t.t3.over(bg), bg) >= 4.5, "{theme}");
            }
        }
        for dark in [true, false] {
            let t = Theme::contrasted(dark, None);
            assert!(contrast(t.t3.over(t.bg), t.bg) >= 7.0 && contrast(t.ring.over(t.bg), t.bg) >= 3.0);
        }
    }
}
