//! Plume Convert's window, drawn by hand (Direct2D): the files on the left; on the right what one wants of them, where
//! the results go, and Convert; the settings page. Conversions run one at a time on a worker thread and report here.

mod choices;
pub mod draw;
mod paint;
mod preview;
mod settings_view;

use crate::{
    ffmpeg,
    i18n::{fill, tr},
    naming::{self, size_text},
    opts::{Media, Preset, media, typed_time},
    queue::{self, Ctl, Msg, Spec},
    settings::Settings,
    tools,
};
use plume_ui::{Area, Button, Canvas, Color, Cursor, Cx, Event, Gfx, Handler, Hits, PaintCx, Pt, Rect, Window, parts, pt};
use std::{
    any::Any,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};
use windows::Win32::Graphics::Imaging::IWICImagingFactory;

pub const TICK: usize = 1;
/// Said of a time typed for "Trim" that is not one.
pub const BAD_TIME: &str = "This time cannot be read. Write it like 1:15.";
/// The panel on the right: what one wants, where, Convert.
pub const PANEL_W: f32 = 372.0;
pub const ROW_H: f32 = 64.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Main,
    Settings,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    Min,
    Max,
    Close,
    Gear,
    Back,
    Preset(Preset),
    /// A choice in a row of chips: the option's name and its index.
    Chip(&'static str, usize),
    Toggle(&'static str),
    Field(&'static str),
    AddFiles,
    DropZone,
    Convert,
    CancelAll,
    ClearDone,
    OutFolder,
    OutReset,
    ItemCancel(u64),
    ItemRetry(u64),
    /// Shows the result in its folder; opens the result itself.
    ItemOpen(u64),
    ItemPlay(u64),
    ItemRemove(u64),
    Action(&'static str),
    /// The question asked when the window closes while files are converted: behind it, itself, its answer.
    AskBack,
    AskCard,
    Ask(bool),
    Toast,
    /// The Language setting: opens the list of languages (its lines are `Chip("lang", i)`).
    LangOpen,
    /// A choice shown as a drop-down (its list is made of `Chip(name, i)`).
    Drop(&'static str),
    /// A click outside an open list: closes it.
    LangShut,
    /// "Trim": the line of pictures of the film, and the way of each handle (the end's, else the start's).
    Cut,
    Slide(bool),
    /// The scroll bars: of the files (or of the settings), of the panel.
    Scroll(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    /// Added, not started.
    Ready,
    Waiting,
    Running,
    Done,
    Failed(String),
    Cancelled,
}

#[derive(Clone, Debug)]
pub struct Item {
    pub id: u64,
    pub src: PathBuf,
    /// The folders it came with, when a folder was dropped ("Holiday\\Day 1").
    pub sub: PathBuf,
    pub size: u64,
    pub state: State,
    pub frac: f64,
    pub started: Option<Instant>,
    pub note: String,
    pub out: Option<PathBuf>,
    pub out_size: u64,
    /// What it was asked to become (set when it is started).
    pub spec: Option<Spec>,
    /// A photo Windows cannot read, tried once: it waits for FFmpeg.
    pub needs_ffmpeg: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Tools {
    Ready,
    Missing,
    /// Download progress, 0..1.
    Installing(f32),
    Failed(String),
}

/// Plume Convert's colours: the suite's theme (`skin`, for the shared controls), with the vermilion of its icon.
#[derive(Clone)]
pub struct Pal {
    pub skin: plume_ui::Theme,
}

impl Pal {
    pub fn new(dark: bool) -> Pal {
        Pal { skin: plume_ui::Theme::new(dark, plume_ui::look::accent(Some(Color::hex(0xf4622a)))) }
    }
}

/// An open list: the choices of `key`, under its drop-down.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Menu {
    pub key: &'static str,
    pub at: Pt,
    /// The line under the mouse or the arrow keys.
    pub hot: Option<usize>,
}

pub struct App {
    pub win: Window,
    /// Kept alive with the window (Direct2D and DirectWrite factories).
    #[allow(dead_code)]
    pub gfx: Rc<Gfx>,
    pub wic: IWICImagingFactory,
    pub pal: Pal,
    pub set: Settings,
    pub view: View,
    pub items: Vec<Item>,
    pub next_id: u64,
    pub running: Option<(u64, Arc<Ctl>)>,
    pub tools: Tools,
    pub hits: Hits<Hit>,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
    pub left_scroll: f32,
    pub left_h: f32,
    pub queue_scroll: f32,
    pub queue_h: f32,
    pub edit_for: Option<&'static str>,
    pub edit_shown: Option<&'static str>,
    pub trim_text: (String, String),
    pub toast: Option<(String, Instant)>,
    pub hw_label: Option<String>,
    pub hw_checking: bool,
    pub menu_on: bool,
    pub log: Vec<String>,
    pub menu: Option<Menu>,
    /// The scroll bar held: which one, where it was taken, the scroll then, and how much one pixel moves it.
    drag: Option<(bool, f32, f32, f32)>,
    /// Where the panel starts, when it is shown.
    pub panel_x: Option<f32>,
    /// The heights shown of the files and of the panel, as last drawn.
    pub queue_view: f32,
    pub left_view: f32,
    /// The window was asked to close while files are converted: the question is shown.
    pub ask: bool,
    /// Its answer was to stop and close.
    leave: bool,
    /// What "Trim" shows of the film, and the handle being moved.
    preview: Option<preview::Preview>,
    grip: Option<preview::Grip>,
    /// The names of the pictures drawn: the last one given, those to forget.
    next_pic: u64,
    stale: Vec<u64>,
}

pub fn with_app(h: &mut dyn Handler) -> Option<&mut App> {
    h.as_any().downcast_mut::<App>()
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
        let wic = crate::image::factory().expect("WIC");
        let trim_text =
            (crate::opts::clock(set.opts.trim_start, true), if set.opts.trim_end > 0.0 { crate::opts::clock(set.opts.trim_end, true) } else { String::new() });
        let app = App {
            win,
            gfx,
            wic,
            pal: Pal::new(dark),
            view: View::Main,
            items: Vec::new(),
            next_id: 1,
            running: None,
            tools: if tools::ready() { Tools::Ready } else { Tools::Missing },
            hits: Hits::default(),
            hover: None,
            pressed: None,
            left_scroll: 0.0,
            left_h: 0.0,
            queue_scroll: 0.0,
            queue_h: 0.0,
            edit_for: None,
            edit_shown: None,
            trim_text,
            toast: None,
            hw_label: None,
            hw_checking: false,
            menu_on: crate::shell::installed(),
            log: Vec::new(),
            menu: None,
            drag: None,
            panel_x: None,
            queue_view: 0.0,
            left_view: 0.0,
            ask: false,
            leave: false,
            preview: None,
            grip: None,
            // (below: the logo)
            next_pic: 100,
            stale: Vec::new(),
            set,
        };
        app.win.timer(TICK, Some(500));
        app
    }

    pub fn note(&mut self, s: String) {
        if self.log.len() > 300 {
            self.log.remove(0);
        }
        self.log.push(s);
    }

    pub fn say(&mut self, text: impl Into<String>, cx: &mut Cx) {
        self.toast = Some((text.into(), Instant::now()));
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

    // ───────────────────────── files ─────────────────────────

    /// Files join the queue, ready; and what the folders hold, sub-folders too, read on a thread.
    pub fn add_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Cx) {
        let (dirs, files): (Vec<PathBuf>, Vec<PathBuf>) = paths.into_iter().partition(|p| p.is_dir());
        self.add_files(files.into_iter().filter(|p| p.is_file()).map(|p| (p, PathBuf::new())).collect(), cx);
        if dirs.is_empty() {
            return;
        }
        let sender = cx.sender();
        std::thread::spawn(move || {
            let mut found = Vec::new();
            for d in &dirs {
                found.extend(naming::walk(d, naming::MOST - found.len()));
                if found.len() == naming::MOST {
                    break;
                }
            }
            sender.send(move |h, cx| {
                let Some(app) = with_app(h) else { return };
                match found.len() {
                    0 => app.say(tr("No video, sound or picture in this folder"), cx),
                    naming::MOST => app.say(fill(tr("Too many files: the first {n} were added"), &[&naming::MOST.to_string()]), cx),
                    _ => {}
                }
                app.add_files(found, cx);
            });
        });
    }

    /// Files join the queue, each with the folders it came with.
    fn add_files(&mut self, files: Vec<(PathBuf, PathBuf)>, cx: &mut Cx) {
        let busy: std::collections::HashSet<PathBuf> =
            self.items.iter().filter(|i| matches!(i.state, State::Ready | State::Waiting | State::Running)).map(|i| i.src.clone()).collect();
        let mut added = 0;
        for (f, sub) in files {
            if busy.contains(&f) {
                continue;
            }
            let size = std::fs::metadata(&f).map(|m| m.len()).unwrap_or(0);
            self.items.push(Item {
                id: self.next_id,
                src: f,
                sub,
                size,
                state: State::Ready,
                frac: 0.0,
                started: None,
                note: String::new(),
                out: None,
                out_size: 0,
                spec: None,
                needs_ffmpeg: false,
            });
            self.next_id += 1;
            added += 1;
        }
        if added > 0 {
            self.note(format!("added {added}"));
            self.suggest();
        }
        cx.repaint();
    }

    /// The preset chosen makes nothing of the files that wait: the one that fits the first of them is chosen instead
    /// (photos dropped while "For phone" is chosen: "Images").
    fn suggest(&mut self) {
        let waiting: Vec<Media> = self.items.iter().filter(|i| i.state == State::Ready).map(|i| media(&i.src)).collect();
        if let Some(first) = waiting.first()
            && !waiting.iter().any(|m| self.set.preset.fits(*m))
        {
            self.set.preset = Preset::for_media(*first);
            self.edit_for = None;
            self.left_scroll = 0.0;
        }
    }

    /// The presets worth showing: those that fit one file at least (all of them when there is no file).
    pub fn presets(&self) -> Vec<Preset> {
        let ready = self.items.iter().any(|i| i.state == State::Ready);
        let kinds: Vec<Media> = self.items.iter().filter(|i| !ready || i.state == State::Ready).map(|i| media(&i.src)).collect();
        Preset::ALL.into_iter().filter(|p| kinds.is_empty() || *p == self.set.preset || kinds.iter().any(|m| p.fits(*m))).collect()
    }

    /// Why the preset chosen makes nothing of this file, when that is known from its name.
    pub fn misfit(&self, it: &Item) -> Option<&'static str> {
        let m = media(&it.src);
        if it.state != State::Ready || self.set.preset.fits(m) {
            return None;
        }
        Some(match m {
            Media::Picture => tr("This is a picture: use the Images or GIF preset"),
            Media::Sound => tr("This needs a video"),
            _ => tr("This needs a picture"),
        })
    }

    /// The files "Convert" would start now.
    pub fn to_start(&self) -> usize {
        self.items.iter().filter(|i| i.state == State::Ready && self.misfit(i).is_none()).count()
    }

    pub fn pick_files(&mut self, cx: &mut Cx) {
        let owner = self.win.hwnd;
        // (once the event is over: behind the dialog, the conversions go on and are shown)
        cx.after(move |w| {
            let files = plume_ui::dialogs::pick_files(owner, tr("Add files"));
            if !files.is_empty() {
                w.with(|h, cx| {
                    if let Some(app) = with_app(h) {
                        app.add_paths(files, cx);
                    }
                });
            }
        });
    }

    pub fn open_args(&mut self, text: &str, cx: &mut Cx) {
        let paths: Vec<PathBuf> = split_args(text).into_iter().map(PathBuf::from).collect();
        if !paths.is_empty() {
            self.add_paths(paths, cx);
        }
    }

    /// What the chosen preset and options ask for.
    pub fn spec_for(&self, src: &std::path::Path, sub: &std::path::Path) -> Spec {
        let mut opts = self.set.opts.clone();
        opts.trim_start = typed_time(&self.trim_text.0).unwrap_or(0.0);
        opts.trim_end = typed_time(&self.trim_text.1).unwrap_or(0.0);
        Spec {
            src: src.to_path_buf(),
            preset: self.set.preset,
            opts,
            out_dir: self.set.out_dir.clone(),
            sub: sub.to_path_buf(),
            keep_meta: self.set.keep_meta,
            keep_date: self.set.keep_date,
            hw: self.set.hw,
            extra: Vec::new(),
        }
    }

    /// "Convert": every ready file gets the current preset and waits its turn.
    pub fn start(&mut self, cx: &mut Cx) {
        if !self.items.iter().any(|i| i.state == State::Ready) {
            if self.items.is_empty() {
                self.pick_files(cx);
            }
            return;
        }
        // files the preset makes nothing of stay in the list, ready for another one
        if self.to_start() == 0 {
            let why = self.items.iter().find_map(|i| self.misfit(i));
            self.say(why.unwrap_or_default(), cx);
            return;
        }
        if let Some(why) = trim_wrong(&self.trim_text).filter(|_| self.set.preset == Preset::Trim) {
            self.say(tr(why), cx);
            return;
        }
        self.group_photos();
        let ready: Vec<usize> = (0..self.items.len()).filter(|&i| self.items[i].state == State::Ready && self.misfit(&self.items[i]).is_none()).collect();
        for i in ready {
            let spec = self.spec_for(&self.items[i].src, &self.items[i].sub);
            let it = &mut self.items[i];
            it.spec = Some(spec);
            it.state = State::Waiting;
            it.frac = 0.0;
            it.note.clear();
        }
        self.set.save();
        self.pump(cx);
        cx.repaint();
    }

    /// GIF preset, "One animated GIF": the photos waiting in the queue become one slideshow. The first one carries
    /// them all; the others leave the list.
    fn group_photos(&mut self) {
        if self.set.preset != Preset::Gif || !self.set.opts.gif_together {
            return;
        }
        let pics: Vec<(u64, PathBuf, u64)> =
            self.items.iter().filter(|i| i.state == State::Ready && ffmpeg::is_picture(&i.src)).map(|i| (i.id, i.src.clone(), i.size)).collect();
        if pics.len() < 2 {
            return;
        }
        // photos of several folders: the slideshow is of none of them
        let mut subs = self.items.iter().filter(|i| pics.iter().any(|p| p.0 == i.id)).map(|i| &i.sub);
        let sub = subs.next().filter(|s| subs.all(|o| o == *s)).cloned().unwrap_or_default();
        let mut spec = self.spec_for(&pics[0].1, &sub);
        spec.extra = pics[1..].iter().map(|p| p.1.clone()).collect();
        let others: Vec<u64> = pics[1..].iter().map(|p| p.0).collect();
        self.items.retain(|i| !others.contains(&i.id));
        if let Some(it) = self.items.iter_mut().find(|i| i.id == pics[0].0) {
            it.size = pics.iter().map(|p| p.2).sum();
            it.spec = Some(spec);
            it.state = State::Waiting;
            it.frac = 0.0;
            it.note.clear();
        }
        self.note(format!("slideshow of {}", pics.len()));
    }

    pub fn retry(&mut self, id: u64, cx: &mut Cx) {
        if let Some(it) = self.items.iter_mut().find(|i| i.id == id) {
            if it.spec.is_none() {
                return;
            }
            it.state = State::Waiting;
            it.frac = 0.0;
            it.note.clear();
            it.out = None;
        }
        self.pump(cx);
        cx.repaint();
    }

    pub fn cancel(&mut self, id: u64, cx: &mut Cx) {
        if let Some((rid, ctl)) = &self.running
            && *rid == id
        {
            ctl.cancel();
        }
        if let Some(it) = self.items.iter_mut().find(|i| i.id == id)
            && matches!(it.state, State::Waiting | State::Ready)
        {
            it.state = State::Cancelled;
        }
        cx.repaint();
    }

    pub fn cancel_all(&mut self, cx: &mut Cx) {
        for it in self.items.iter_mut() {
            if it.state == State::Waiting {
                it.state = State::Cancelled;
            }
        }
        if let Some((_, ctl)) = &self.running {
            ctl.cancel();
        }
        cx.repaint();
    }

    pub fn remove(&mut self, id: u64, cx: &mut Cx) {
        if self.running.as_ref().is_some_and(|(r, _)| *r == id) {
            return;
        }
        self.items.retain(|i| i.id != id);
        cx.repaint();
    }

    pub fn clear_done(&mut self, cx: &mut Cx) {
        self.items.retain(|i| !matches!(i.state, State::Done | State::Cancelled | State::Failed(_)));
        self.queue_scroll = 0.0;
        cx.repaint();
    }

    /// Starts the next waiting file when nothing runs. FFmpeg is installed when one of them needs it; the pictures that do
    /// not are made meanwhile.
    pub fn pump(&mut self, cx: &mut Cx) {
        let ready = tools::ready();
        if !ready && self.items.iter().any(waits_for_ffmpeg) {
            self.install_tools(cx);
        }
        if self.running.is_some() {
            return;
        }
        let Some(i) = next_file(&self.items, ready) else { return };
        let Some(spec) = self.items[i].spec.clone() else { return };
        let id = self.items[i].id;
        let it = &mut self.items[i];
        it.state = State::Running;
        it.started = Some(Instant::now());
        it.frac = 0.0;
        let ctl = Arc::new(Ctl::default());
        self.running = Some((id, ctl.clone()));
        crate::today::publish(&self.items, Some(id));
        self.note(format!("start {id} {:?}", spec.preset));
        let sender = self.win.sender();
        std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            // the PC does not fall asleep meanwhile
            let _awake = plume_ui::awake::pc("Plume Convert");
            let s2 = sender;
            let mut report = move |m: Msg| {
                s2.send(move |h, cx| {
                    if let Some(app) = with_app(h) {
                        app.on_msg(id, m, cx);
                    }
                });
            };
            let r = queue::run(&spec, &ctl, &mut report);
            ctl.set_done();
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.finished(id, r, cx);
                }
            });
        });
        cx.repaint();
    }

    fn on_msg(&mut self, id: u64, m: Msg, cx: &mut Cx) {
        if let Some(it) = self.items.iter_mut().find(|i| i.id == id) {
            match m {
                Msg::Progress(f) => it.frac = f,
                Msg::Note(n) => it.note = n,
            }
            crate::today::publish(&self.items, Some(id));
            cx.repaint();
        }
    }

    fn finished(&mut self, id: u64, r: Result<(PathBuf, u64), String>, cx: &mut Cx) {
        if self.running.as_ref().is_some_and(|(r, _)| *r == id) {
            self.running = None;
        }
        if let Some(it) = self.items.iter_mut().find(|i| i.id == id) {
            match r {
                Ok((out, size)) => {
                    it.state = State::Done;
                    it.frac = 1.0;
                    it.out = Some(out);
                    it.out_size = size;
                    it.note.clear();
                }
                Err(e) if e == queue::CANCELLED => it.state = State::Cancelled,
                // (`pump` fetches it, and this photo is made then)
                Err(e) if e == queue::NEEDS_FFMPEG => {
                    it.needs_ffmpeg = true;
                    it.state = State::Waiting;
                    it.frac = 0.0;
                }
                Err(e) => it.state = State::Failed(e),
            }
            crate::today::finished(it);
            let line = format!("end {id} {:?}", it.state);
            self.note(line);
        }
        self.pump(cx);
        // everything ended while the question was there
        self.ask &= self.busy();
        crate::today::publish(&self.items, self.running.as_ref().map(|r| r.0));
        if !self.busy() && self.items.iter().any(|i| i.state == State::Done) {
            self.call();
        }
        cx.repaint();
    }

    /// Everything is converted: a screen reader hears it, and the taskbar button says so when the person is looking at
    /// another window (none comes forward).
    fn call(&self) {
        use windows::Win32::UI::WindowsAndMessaging::{FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO, FlashWindowEx};
        plume_ui::access::say(self.win.hwnd, &self.summary());
        if self.win.is_active() || std::env::var_os("PLUME_CONVERT_NOACTIVATE").is_some() {
            return;
        }
        let info = FLASHWINFO { cbSize: size_of::<FLASHWINFO>() as u32, hwnd: self.win.hwnd, dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG, uCount: 3, dwTimeout: 0 };
        unsafe {
            let _ = FlashWindowEx(&info);
        }
    }

    /// The files in one line: how many and how heavy, how far, or what was gained at the end.
    pub fn summary(&self) -> String {
        summary(&self.items, self.busy())
    }

    pub fn install_tools(&mut self, cx: &mut Cx) {
        if matches!(self.tools, Tools::Installing(_)) {
            return;
        }
        self.tools = Tools::Installing(0.0);
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let s2 = sender;
            let mut last = 0.0f32;
            let r = tools::install(&mut |f| {
                if f - last > 0.01 {
                    last = f;
                    s2.send(move |h, cx| {
                        if let Some(app) = with_app(h)
                            && matches!(app.tools, Tools::Installing(_))
                        {
                            app.tools = Tools::Installing(f);
                            cx.repaint();
                        }
                    });
                }
            });
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    match r {
                        Ok(()) => {
                            app.tools = Tools::Ready;
                            app.say(tr("FFmpeg is ready"), cx);
                            app.pump(cx);
                        }
                        Err(e) => {
                            // (a known reason, e.g. tools::BAD_DOWNLOAD, in the window's language)
                            let e = paint::tr_dyn(&e).to_string();
                            app.tools = Tools::Failed(e.clone());
                            for it in app.items.iter_mut().filter(|i| waits_for_ffmpeg(i)) {
                                it.state = State::Failed(crate::i18n::colon(tr("FFmpeg could not be downloaded"), &e));
                            }
                            app.pump(cx);
                            cx.repaint();
                        }
                    }
                }
            });
        });
        cx.repaint();
    }

    /// Asks the graphics card once (on a thread) which encoder it has, for the settings page.
    pub fn check_hw(&mut self) {
        if self.hw_checking || self.hw_label.is_some() || !tools::ready() {
            return;
        }
        if let Some(known) = ffmpeg::hw_known() {
            self.hw_label = Some(known.map(|h| h.label().to_string()).unwrap_or_default());
            return;
        }
        self.hw_checking = true;
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let hw = ffmpeg::hw_cached(&tools::ffmpeg());
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.hw_checking = false;
                    app.hw_label = Some(hw.map(|h| h.label().to_string()).unwrap_or_default());
                    cx.repaint();
                }
            });
        });
    }

    pub fn toggle_menu(&mut self, cx: &mut Cx) {
        let exe = std::env::current_exe().unwrap_or_default();
        let r = if self.menu_on { crate::shell::uninstall() } else { crate::shell::install(&exe, tr("Convert with Plume")) };
        match r {
            Ok(()) => {
                self.menu_on = crate::shell::installed();
                self.set.context_menu = self.menu_on;
                self.set.save();
            }
            Err(e) => self.say(e, cx),
        }
        cx.repaint();
    }

    pub fn open_result(&mut self, id: u64) {
        let Some(out) = self.items.iter().find(|i| i.id == id).and_then(|i| i.out.clone()) else { return };
        // the folder opens with the file selected (in Plume FEx when it opens folders)
        plume_ui::folder::show(&out);
    }

    /// Opens the result itself (a folder of pictures opens as a folder).
    pub fn play_result(&mut self, id: u64) {
        if let Some(out) = self.items.iter().find(|i| i.id == id).and_then(|i| i.out.clone()) {
            self.win.open(&out.to_string_lossy());
        }
    }

    pub fn busy(&self) -> bool {
        self.running.is_some() || self.items.iter().any(|i| i.state == State::Waiting)
    }

    /// The window is asked to close. True: it stays, and asks what to do with the files being converted.
    pub fn ask_close(&mut self, cx: &mut Cx) -> bool {
        self.ask = self.busy() && !self.leave;
        if self.ask {
            self.menu = None;
            self.edit_for = None;
            cx.repaint();
        }
        self.ask
    }

    fn tick(&mut self, cx: &mut Cx) {
        if self.toast.as_ref().is_some_and(|(_, at)| at.elapsed() > Duration::from_secs(4)) {
            self.toast = None;
            cx.repaint();
        }
        if self.running.is_some() {
            cx.repaint();
        }
    }
}

use crate::image::Fmt;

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
            None if p.y < parts::TITLE_H => Area::Caption,
            None => Area::Client,
        }
    }

    fn cursor(&self, p: Pt) -> Cursor {
        match self.hits.at(p) {
            Some(Hit::Cut | Hit::Slide(_)) => Cursor::SizeWE,
            Some(Hit::Min | Hit::Max | Hit::Close | Hit::Field(_) | Hit::LangShut | Hit::Scroll(_) | Hit::AskBack | Hit::AskCard) | None => Cursor::Arrow,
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
            Event::MouseMove { p, .. } => {
                let h = self.hits.at(p).cloned();
                if let Some((panel, y0, from, k)) = self.drag {
                    let v = from + (p.y - y0) * k;
                    if panel {
                        self.left_scroll = v.clamp(0.0, self.left_h.max(0.0));
                    } else {
                        self.queue_scroll = v.clamp(0.0, self.queue_h.max(0.0));
                    }
                    cx.repaint();
                    return;
                }
                if self.grip.is_some() {
                    self.move_handle(p.x);
                    cx.repaint();
                    return;
                }
                if let (Some(Hit::Chip(key, k)), Some(m)) = (&h, &mut self.menu)
                    && m.key == *key
                {
                    m.hot = Some(*k);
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
                self.pressed = self.hits.at(p).cloned();
                if let Some(Hit::Scroll(panel)) = self.pressed {
                    let (from, over, view) =
                        if panel { (self.left_scroll, self.left_h, self.left_view) } else { (self.queue_scroll, self.queue_h, self.queue_view) };
                    self.drag = Some((panel, p.y, from, (view + over) / view.max(1.0)));
                }
                if let Some(hit @ (Hit::Cut | Hit::Slide(_))) = self.pressed.clone() {
                    self.take_handle(p, &hit);
                }
                cx.capture(true);
                cx.repaint();
            }
            Event::MouseUp { p, button: Button::Left, .. } => {
                cx.capture(false);
                self.drag = None;
                self.grip = None;
                let up = self.hits.at(p).cloned();
                if let (Some(a), Some(b)) = (self.pressed.take(), up)
                    && a == b
                {
                    self.act(a, cx);
                }
                cx.repaint();
            }
            Event::Wheel { p, dy, .. } => {
                self.menu = None;
                let step = dy * 60.0;
                if self.panel_at(p) {
                    self.left_scroll = (self.left_scroll - step).clamp(0.0, self.left_h.max(0.0));
                } else {
                    self.queue_scroll = (self.queue_scroll - step).clamp(0.0, self.queue_h.max(0.0));
                }
                cx.repaint();
            }
            Event::Key { vk, .. } if self.ask => {
                if matches!(vk, 0x0D | 0x1B) {
                    self.act(Hit::Ask(false), cx);
                }
                cx.handled();
            }
            Event::Key { vk, .. } if self.menu.is_some() => {
                self.menu_key(vk, cx);
                cx.handled();
            }
            Event::Key { vk, mods, .. } => match vk {
                // Ctrl+O: add files
                0x4F if mods.ctrl => self.pick_files(cx),
                // Ctrl+V: files copied in Explorer
                0x56 if mods.ctrl && self.view == View::Main => {
                    let files = clipboard_files(self.win.hwnd);
                    if !files.is_empty() {
                        self.add_paths(files, cx);
                    }
                }
                0x0D if self.view == View::Main => self.start(cx),
                0x1B if self.view == View::Settings => {
                    self.act(Hit::Back, cx);
                }
                _ => {}
            },
            Event::EditChanged(text) => {
                match self.edit_for {
                    Some("trim_start") => self.trim_text.0 = text,
                    Some("trim_end") => self.trim_text.1 = text,
                    _ => {}
                }
                self.sync_trim();
                cx.repaint();
            }
            Event::EditKey { vk: 0x0D | 0x1B, .. } | Event::EditBlur => {
                self.edit_for = None;
                cx.repaint();
            }
            Event::Timer(TICK) => self.tick(cx),
            Event::Opened(text) => {
                self.win.bring_to_front();
                self.open_args(&text, cx);
            }
            Event::Close | Event::EndSession => {
                self.set.save();
                self.end_preview();
                if let Some((_, ctl)) = &self.running {
                    ctl.cancel();
                    // the job removes its half-written file before the process ends (else it looks like a result)
                    ctl.wait_done(Duration::from_secs(10));
                }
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

    /// The panel is under `p` (it scrolls by itself).
    fn panel_at(&self, p: Pt) -> bool {
        self.view == View::Main && self.panel_x.is_some_and(|x| p.x >= x)
    }

    /// The keys of an open list: arrows, Home, End, Enter, Esc.
    fn menu_key(&mut self, vk: u16, cx: &mut Cx) {
        let Some(m) = self.menu else { return };
        let last = self.chips_of(m.key).0.len().saturating_sub(1);
        let hot = match (vk, m.hot) {
            (0x26, Some(k)) => k.saturating_sub(1),
            (0x26, None) | (0x23, _) => last,
            (0x28, Some(k)) => (k + 1).min(last),
            (0x28, None) | (0x24, _) => 0,
            (0x0D | 0x20, Some(k)) => return self.act(Hit::Chip(m.key, k), cx),
            (0x1B, _) => return self.act(Hit::LangShut, cx),
            _ => return,
        };
        self.menu = Some(Menu { hot: Some(hot), ..m });
        cx.repaint();
    }

    /// Opens the list of `key` under its drop-down.
    fn open_menu(&mut self, key: &'static str, hit: &Hit) {
        let r: Rect = self.hits.rect_of(|h| h == hit).unwrap_or_default();
        self.menu = Some(Menu { key, at: pt(r.x, r.bottom() + 4.0), hot: Some(self.chips_of(key).1) });
    }

    /// The trim fields, read back into the options (a text that is not a time is not kept).
    pub fn sync_trim(&mut self) {
        self.set.opts.trim_start = typed_time(&self.trim_text.0).unwrap_or(0.0);
        self.set.opts.trim_end = typed_time(&self.trim_text.1).unwrap_or(0.0);
    }

    pub fn act(&mut self, hit: Hit, cx: &mut Cx) {
        match hit {
            Hit::Min => cx.after(|w| w.minimize()),
            Hit::Max => cx.after(|w| w.toggle_maximize()),
            Hit::Close => cx.after(|w| w.close()),
            Hit::Gear => {
                self.menu = None;
                self.view = if self.view == View::Settings { View::Main } else { View::Settings };
                (self.left_scroll, self.queue_scroll) = (0.0, 0.0);
                self.edit_for = None;
                if self.view == View::Settings {
                    self.check_hw();
                }
            }
            Hit::Back => {
                self.menu = None;
                self.view = View::Main;
                (self.left_scroll, self.queue_scroll) = (0.0, 0.0);
            }
            Hit::Preset(p) => {
                self.set.preset = p;
                self.edit_for = None;
                self.set.save();
            }
            Hit::LangOpen => self.open_menu("lang", &hit),
            Hit::Drop(key) => self.open_menu(key, &hit),
            Hit::LangShut => self.menu = None,
            Hit::Chip(name, i) => {
                self.menu = None;
                self.chip(name, i);
                self.set.save();
                if matches!(name, "theme" | "lang") {
                    self.settings_changed(cx);
                }
            }
            Hit::Toggle(name) => match name {
                "keep_meta" => {
                    self.set.keep_meta = !self.set.keep_meta;
                    self.set.save();
                }
                "keep_date" => {
                    self.set.keep_date = !self.set.keep_date;
                    self.set.save();
                }
                "hw" => {
                    self.set.hw = !self.set.hw;
                    self.set.save();
                    if self.set.hw {
                        self.check_hw();
                    }
                }
                "trim_exact" => {
                    self.set.opts.trim_exact = !self.set.opts.trim_exact;
                    self.set.save();
                }
                "context_menu" => self.toggle_menu(cx),
                _ => {}
            },
            Hit::Field(name) => {
                self.edit_for = Some(name);
                self.edit_shown = None;
            }
            Hit::AddFiles | Hit::DropZone => self.pick_files(cx),
            Hit::Convert => self.start(cx),
            Hit::CancelAll => self.cancel_all(cx),
            Hit::ClearDone => self.clear_done(cx),
            Hit::OutFolder => {
                let owner = self.win.hwnd;
                cx.after(move |w| {
                    if let Some(d) = plume_ui::dialogs::pick_folder(owner, tr("Save results in")) {
                        w.with(|h, cx| {
                            if let Some(app) = with_app(h) {
                                app.set.out_dir = Some(d);
                                app.set.save();
                                cx.repaint();
                            }
                        });
                    }
                });
            }
            Hit::OutReset => {
                self.set.out_dir = None;
                self.set.save();
            }
            Hit::ItemCancel(id) => self.cancel(id, cx),
            Hit::ItemRetry(id) => self.retry(id, cx),
            Hit::ItemOpen(id) => self.open_result(id),
            Hit::ItemPlay(id) => self.play_result(id),
            Hit::ItemRemove(id) => self.remove(id, cx),
            Hit::Ask(stop) => {
                self.ask = false;
                if stop {
                    self.leave = true;
                    cx.after(|w| w.close());
                }
            }
            Hit::AskBack => self.ask = false,
            Hit::Action("install") => self.install_tools(cx),
            Hit::Toast => self.toast = None,
            _ => {}
        }
        cx.repaint();
    }
}

/// Why nothing can be cut with the two times typed (each may be empty), if so.
pub fn trim_wrong((start, end): &(String, String)) -> Option<&'static str> {
    match (typed_time(start), typed_time(end)) {
        // (an end at 0:00 has always meant the end of the film)
        (Some(a), Some(b)) if b == 0.0 || b > a => None,
        (Some(_), Some(_)) => Some("The end must come after the start"),
        _ => Some(BAD_TIME),
    }
}

/// This file waits its turn and cannot be made without FFmpeg.
fn waits_for_ffmpeg(it: &Item) -> bool {
    it.state == State::Waiting && it.spec.as_ref().is_some_and(|s| it.needs_ffmpeg || !s.preset.is_image() || Fmt::from_name(&s.opts.img_fmt) == Fmt::Webp)
}

/// The next file to convert: the first one waiting; while FFmpeg is not there, the first that does without it.
fn next_file(items: &[Item], ffmpeg: bool) -> Option<usize> {
    items.iter().position(|i| i.state == State::Waiting && (ffmpeg || !waits_for_ffmpeg(i)))
}

/// The files in one line (see `App::summary`).
fn summary(items: &[Item], busy: bool) -> String {
    let count = |f: &dyn Fn(&Item) -> bool| items.iter().filter(|i| f(i)).count();
    let sizes = |a: u64, b: u64| format!("{} → {}", size_text(a), size_text(b));
    let done: Vec<&Item> = items.iter().filter(|i| i.state == State::Done).collect();
    if busy {
        let all = count(&|i| i.state != State::Ready && i.state != State::Cancelled);
        return fill(tr("{n} of {all} done"), &[&count(&|i| matches!(i.state, State::Done | State::Failed(_))).to_string(), &all.to_string()]);
    }
    let ready = count(&|i| i.state == State::Ready);
    if ready == 0 && !done.is_empty() {
        let n = done.len();
        let said = if n == 1 { tr("1 file converted").to_string() } else { fill(tr("{n} files converted"), &[&n.to_string()]) };
        return format!("{said} · {}", sizes(done.iter().map(|i| i.size).sum(), done.iter().map(|i| i.out_size).sum()));
    }
    let n = if ready > 0 { ready } else { items.len() };
    let size: u64 = items.iter().filter(|i| ready == 0 || i.state == State::Ready).map(|i| i.size).sum();
    let said = if n == 1 { tr("1 file").to_string() } else { fill(tr("{n} files"), &[&n.to_string()]) };
    format!("{said} · {}", size_text(size))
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
        // (the handle stays the clipboard's: it is read, not freed)
        let out = GetClipboardData(CF_HDROP).map(|h| crate::names_in(HDROP(h.0))).unwrap_or_default();
        let _ = CloseClipboard();
        out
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

#[cfg(test)]
mod tests {
    use super::*;

    fn item(id: u64, state: State, size: u64, out_size: u64) -> Item {
        Item {
            id,
            src: "C:\\x\\a.mp4".into(),
            sub: PathBuf::new(),
            size,
            state,
            frac: 0.0,
            started: None,
            note: String::new(),
            out: None,
            out_size,
            spec: None,
            needs_ffmpeg: false,
        }
    }

    #[test]
    fn the_files_in_one_line() {
        let _lang = crate::i18n::test_lang();
        crate::i18n::set("en");
        let (a, b) = (item(1, State::Ready, 2_000_000, 0), item(2, State::Ready, 1_000_000, 0));
        assert_eq!(summary(std::slice::from_ref(&a), false), "1 file · 2.0 MB");
        assert_eq!(summary(&[a.clone(), b.clone()], false), "2 files · 3.0 MB");
        // one done, one running, one waiting; a cancelled one is not counted
        let (d, w) = (item(3, State::Done, 100_000_000, 20_000_000), item(4, State::Waiting, 1, 0));
        assert_eq!(summary(&[d.clone(), item(5, State::Running, 1, 0), w, item(6, State::Cancelled, 1, 0)], true), "1 of 3 done");
        // over: what was gained
        assert_eq!(summary(std::slice::from_ref(&d), false), "1 file converted · 100.0 MB → 20.0 MB");
        assert_eq!(summary(&[d.clone(), d.clone(), item(7, State::Failed("x".into()), 5, 0)], false), "2 files converted · 200.0 MB → 40.0 MB");
        // new files beside the finished ones: they count
        assert_eq!(summary(&[d, a], false), "1 file · 2.0 MB");
    }

    /// Pictures that Windows makes alone do not wait for FFmpeg; once it is there, the order of the list is kept.
    #[test]
    fn what_can_be_made_without_ffmpeg_goes_first() {
        let waiting = |id, preset, fmt: &str| {
            let mut it = item(id, State::Waiting, 1, 0);
            it.spec = Some(Spec {
                src: it.src.clone(),
                preset,
                opts: crate::opts::Opts { img_fmt: fmt.into(), ..Default::default() },
                out_dir: None,
                sub: PathBuf::new(),
                keep_meta: true,
                keep_date: false,
                hw: false,
                extra: Vec::new(),
            });
            it
        };
        let list = [
            item(1, State::Ready, 1, 0),
            waiting(2, Preset::Phone, "jpeg"),
            waiting(3, Preset::Images, "webp"),
            waiting(4, Preset::Gif, "png"),
            waiting(5, Preset::Images, "jpeg"),
        ];
        assert_eq!((next_file(&list, false), next_file(&list, true)), (Some(4), Some(1)));
        assert_eq!(list.iter().filter(|i| waits_for_ffmpeg(i)).map(|i| i.id).collect::<Vec<_>>(), [2, 3, 4]);
        assert_eq!((next_file(&list[..4], false), next_file(&list[..1], true)), (None, None));
        // a photo that only FFmpeg reads waits for it too
        let mut heic = waiting(6, Preset::Images, "jpeg");
        assert_eq!(next_file(std::slice::from_ref(&heic), false), Some(0));
        heic.needs_ffmpeg = true;
        assert_eq!((next_file(std::slice::from_ref(&heic), false), next_file(&[heic], true)), (None, Some(0)));
    }

    #[test]
    fn the_times_of_a_cut() {
        let wrong = |a: &str, b: &str| trim_wrong(&(a.into(), b.into()));
        for (a, b) in [("", ""), ("0:05", ""), ("", "0:05"), ("0:05", "0:06"), ("1:00", " "), ("0:05", "0:00")] {
            assert_eq!(wrong(a, b), None, "{a} {b}");
        }
        for (a, b) in [("0:10", "0:05"), ("0:05", "5")] {
            assert_eq!(wrong(a, b), Some("The end must come after the start"), "{a} {b}");
        }
        assert_eq!((wrong("1h30", ""), wrong("0:10", "2m")), (Some(BAD_TIME), Some(BAD_TIME)));
    }

    #[test]
    fn args() {
        assert_eq!(super::split_args(r#""C:\a b\c.mp4" "d.png"  e"#), vec![r"C:\a b\c.mp4", "d.png", "e"]);
        assert!(super::split_args("  ").is_empty());
    }
}
