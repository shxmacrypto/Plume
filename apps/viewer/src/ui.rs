//! The window of Plume Viewer: this PC's ID, its one-time code and their QR code, the permanent password, and what
//! happens (someone asks to connect, someone is connected). The work runs elsewhere: the link to the relay on its
//! thread, each session on its own; they report here through the window's sender.

use crate::{
    clip::{self, Copied},
    crypto,
    files::{self, FileEvent, Named, Over},
    gate::{self, Action, Gate, Mode, Ready, Secrets},
    i18n::{self, Strings, fill},
    relay::{self, FromRelay, Relay},
    rtc::{self, SessionEvent},
    store::{Past, Store},
    sys,
};
use plume_ui::{
    Align, Area, Btn, Button, Canvas, Color, Cursor, Cx, EditStyle, Event, Font, Gfx, Handler, Hits, PaintCx, Pt, Rect, St, Theme, Tone, Window, icons,
    parts::{self, BTN_H, CARD_R, FIELD_H, PAGE_PAD, TITLE_H},
    rect,
};
use serde_json::json;
use std::{
    any::Any,
    cell::Cell,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};
use windows::{
    Win32::Graphics::Imaging::{
        GUID_WICPixelFormat32bppPBGRA, IWICBitmapSource, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapPaletteTypeMedianCut,
        WICDecodeMetadataCacheOnLoad,
    },
    core::Interface,
};

const TICK: usize = 1;
const RETRY: usize = 2;
const PASTE: usize = 3;
/// A new ID is taken at most this often: the relay itself says an ID is held, once is enough.
const NEW_ID_EVERY: Duration = Duration::from_secs(60);
/// The person at the PC has this long to answer.
pub const ASK_FOR: Duration = Duration::from_secs(60);
const LOGO: &[u8] = include_bytes!("../../../assets/brand/plume-viewer-256.png");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Id {
    Min,
    Max,
    Close,
    CopyNumber,
    CopyCode,
    NewCode,
    SetPassword,
    RemovePassword,
    SavePassword,
    CancelPassword,
    Autostart,
    OpenViewer,
    Allow,
    Refuse,
    Disconnect,
    Firewall,
    /// The ID and the code in one link.
    CopyLink,
    PasswordField,
    /// Shows or hides the three steps.
    How,
    ClearHistory,
    /// A connected device may use this PC's clipboard without being asked about.
    Clipboard,
    ClipAllow,
    ClipRefuse,
    /// Files for the connected device, chosen here.
    SendFiles,
    /// Ends the transfer that is going on.
    StopFiles,
    /// The files the device wants to send: these, every one until the session ends, or none.
    FilesAllow,
    FilesAlways,
    FilesRefuse,
    /// The folder of the files that came.
    ShowFiles,
    /// The device that was cut may not come back.
    EndAway,
    /// The scroll bar of the page.
    Bar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Net {
    Connecting,
    Online,
    Offline,
}

pub struct Ask {
    pub from: String,
    pub name: String,
    pub since: Instant,
}

pub struct Live {
    pub name: String,
    pub mode: Mode,
    pub since: Instant,
    pub linked: bool,
    session: rtc::Session,
    /// The viewer of this session, on the relay, and whether it left before the link (a phone that went to sleep
    /// while the person at the PC accepted): the next viewer then takes its place instead of being told "busy".
    from: String,
    viewer_gone: bool,
    /// Which session this is: the events of a session that was replaced are ignored.
    run: u64,
    /// The person said whether this device may use the clipboard (None: not asked yet).
    clip: Option<bool>,
    /// Its page can exchange files, and the person said yes to all of them.
    pub can_files: bool,
    all_files: bool,
    /// The files being asked about, or on their way.
    pub files: Option<Moving>,
    /// The PC and its screen stay on while someone looks at it.
    _awake: Option<plume_ui::awake::Awake>,
}

/// The device wants the clipboard: to read it, or to put this text there (and paste it).
pub struct ClipAsk {
    give: Option<(String, bool)>,
    since: Instant,
    /// The window that was in front before the question took its place: the text is for that one.
    front: isize,
}

/// What a transfer is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// The person here is asked since then; the window that was in front before the question.
    Asked(Instant, isize),
    In,
    /// The device is asked.
    Offered,
    Out,
}

/// Files on their way, one way or the other.
pub struct Moving {
    pub way: Way,
    list: Vec<Named>,
    pub done: u64,
}

impl Moving {
    fn total(&self) -> u64 {
        self.list.iter().map(|f| f.1).sum()
    }
}

/// A text is on the clipboard and waits to be pasted.
struct Paste {
    /// The window it is for, which is coming back in front (None: whichever is in front).
    to: Option<isize>,
    since: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PasteNow {
    Press,
    Wait,
    /// Its window is gone, or did not come back: Ctrl+V would go to the wrong one.
    No,
}

/// Whether Ctrl+V can be pressed: `to` the window the text is for, `front` the one in front, `own` this program's.
fn paste_now(to: Option<isize>, front: isize, own: isize, waited: Duration) -> PasteNow {
    match to {
        _ if front == own && to.is_none_or(|w| w == own) => PasteNow::No,
        None => PasteNow::Press,
        Some(w) if w == front && w != 0 => PasteNow::Press,
        Some(w) if w != 0 && w != own && waited < Duration::from_secs(1) => PasteNow::Wait,
        Some(_) => PasteNow::No,
    }
}

/// How many days ago `at` was, on the calendar of this PC (yesterday evening is yesterday in the morning too).
fn days_ago(at: u64, now: u64, day: impl Fn(u64) -> u64) -> u64 {
    if at >= now { 0 } else { day(now).saturating_sub(day(at)) }
}

pub struct App {
    pub win: Window,
    gfx: Rc<Gfx>,
    pub theme: Theme,
    pub s: &'static Strings,
    pub hits: Hits<Id>,
    pub hover: Option<Id>,
    pressed: Option<Id>,
    pub store: Store,
    pub code: String,
    relay: Relay,
    pub net: Net,
    pub gate: Gate,
    pw_key: Option<Vec<u8>>,
    pub asks: Vec<Ask>,
    pub live: Option<Live>,
    pub clip_ask: Option<ClipAsk>,
    paste: Option<Paste>,
    /// How the last transfer ended, and a file that came (its folder can be shown).
    pub files_said: Option<(String, Option<PathBuf>)>,
    /// When the ID was last changed because the relay said another PC holds it.
    new_id: Option<Instant>,
    /// The person was told that the settings could not be written.
    told_unsaved: bool,
    /// Sessions started so far (each one's number, see `Live::run`).
    runs: u64,
    pub editing: bool,
    edit_pending: bool,
    pub autostart: bool,
    pub toast: Option<(String, Instant)>,
    /// What Windows Firewall does with phones on this network (None: not read yet, or can't be read).
    pub fw: Option<crate::firewall::State>,
    fw_busy: bool,
    /// The three steps, asked for with "How to connect".
    how: bool,
    scroll: f32,
    content_h: f32,
    view_h: f32,
    /// The scroll bar being dragged: the pointer's y and the scroll at the start.
    drag: Option<(f32, f32)>,
    /// The part of the window the page shows in (clicks are cut to it).
    sight: Option<Rect>,
    copied: Option<(Id, Instant)>,
    /// Read by the window hook: closing the window hides it instead (password set, or a session).
    pub keep: Rc<Cell<bool>>,
    /// What happened, for the tests and the logs.
    pub log: Vec<String>,
    /// Asked to quit for good (uninstall): the window really closes.
    pub quitting: bool,
}

fn png(wic: &IWICImagingFactory, bytes: &'static [u8]) -> Option<IWICBitmapSource> {
    unsafe {
        let stream = wic.CreateStream().ok()?;
        stream.InitializeFromMemory(bytes).ok()?;
        let decoder = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad).ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
        conv.cast::<IWICBitmapSource>().ok()
    }
}

/// 123456789 → "123 456 789"; abcdefgh → "abcd efgh".
pub fn spaced(s: &str, every: usize) -> String {
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && i % every == 0 {
            out.push(' ');
        }
        out.push(ch);
    }
    out
}

/// Whether a session accepted but not linked yet gives its place to a message of another viewer: only once its own
/// viewer left the relay.
pub fn replaceable(linked: bool, same_viewer: bool, viewer_gone: bool) -> bool {
    !linked && !same_viewer && viewer_gone
}

fn with_app(h: &mut dyn Handler) -> Option<&mut App> {
    h.as_any().downcast_mut::<App>()
}

fn start_relay(win: &Window, store: &Store, after: Duration) -> Relay {
    let sender = win.sender();
    relay::start(&store.relay_url(), &store.id, &store.token, after, move |ev| {
        sender.send(move |h, cx| {
            if let Some(app) = with_app(h) {
                app.on_relay(ev, cx);
            }
        });
    })
}

impl App {
    pub fn new(win: Window, gfx: Rc<Gfx>, theme: Theme, s: &'static Strings, keep: Rc<Cell<bool>>) -> App {
        let store = Store::load();
        let relay = start_relay(&win, &store, Duration::ZERO);
        let pw_key = store.password_key();
        let mut app = App {
            win,
            gfx,
            theme,
            s,
            hits: Hits::default(),
            hover: None,
            pressed: None,
            code: std::env::var("PLUME_VIEWER_CODE").ok().filter(|_| cfg!(feature = "test-hook")).unwrap_or_else(crypto::new_code),
            store,
            relay,
            net: Net::Connecting,
            gate: Gate::default(),
            pw_key,
            asks: Vec::new(),
            live: None,
            clip_ask: None,
            paste: None,
            files_said: None,
            new_id: None,
            told_unsaved: false,
            runs: 0,
            editing: false,
            edit_pending: false,
            autostart: sys::autostart(),
            toast: None,
            fw: None,
            fw_busy: false,
            how: false,
            scroll: 0.0,
            content_h: 0.0,
            view_h: 0.0,
            drag: None,
            sight: None,
            copied: None,
            keep,
            log: Vec::new(),
            quitting: false,
        };
        app.gate.restore_guard(app.store.guard_until);
        app.win.timer(RETRY, Some(5000));
        app.update_keep();
        app.check_firewall(None);
        app
    }

    /// Reads the firewall away from the window (it can take a moment); after an Allow, `said` tells how it went.
    fn check_firewall(&mut self, said: Option<bool>) {
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let state = crate::firewall::state();
            sender.send(move |h, cx| {
                if let Some(app) = h.as_any().downcast_mut::<App>() {
                    app.fw = state;
                    app.fw_busy = false;
                    app.note(format!("firewall {state:?}"));
                    if let Some(ok) = said {
                        let open = state == Some(crate::firewall::State::Open);
                        let text = if ok && open { app.s.fw_done } else { app.s.fw_failed };
                        app.say(text.to_string(), cx);
                    }
                    cx.repaint();
                }
            });
        });
    }

    pub fn site(&self) -> String {
        self.store.relay_url()
    }

    /// What the QR code holds: the viewer page, with the ID and code after # (never sent to any server).
    pub fn qr_text(&self) -> String {
        format!("{}/#{}.{}", self.site(), self.store.id, self.code)
    }

    fn say(&mut self, text: String, cx: &mut Cx) {
        self.toast = Some((text, Instant::now()));
        cx.timer(TICK, Some(500));
        cx.repaint();
    }

    fn note(&mut self, what: String) {
        if self.log.len() > 200 {
            self.log.remove(0);
        }
        self.log.push(what);
    }

    pub fn update_keep(&mut self) {
        self.keep.set(!self.quitting && (self.pw_key.is_some() || self.live.is_some() || !self.asks.is_empty() || self.gate.away().is_some()));
        crate::today::publish(self.live.as_ref().filter(|l| l.linked).map(|l| (l.run, l.name.as_str(), l.since)));
    }

    pub fn tray_tip(&self) -> String {
        fill(self.s.tray_tip, &[("id", &spaced(&self.store.id, 3))])
    }

    // ───────────────────────── relay and sessions ─────────────────────────

    pub fn on_relay(&mut self, ev: FromRelay, cx: &mut Cx) {
        match ev {
            FromRelay::Online => {
                self.net = Net::Online;
                self.note("online".into());
            }
            FromRelay::Offline(e) => {
                self.net = Net::Offline;
                self.note(format!("offline: {e}"));
            }
            FromRelay::Taken => {
                // the relay knows this ID with another key (the settings were lost): a new ID
                self.note("id taken".into());
                self.store.id = crypto::new_id();
                self.store.token = crypto::hex(&crypto::random(24));
                self.store.save();
                let wait = self.new_id.map_or(Duration::ZERO, |t| NEW_ID_EVERY.saturating_sub(t.elapsed()));
                self.new_id = Some(Instant::now());
                self.net = Net::Connecting;
                self.relay = start_relay(&self.win, &self.store, wait);
                sys::tray_add(self.win.hwnd, &self.tray_tip());
            }
            FromRelay::Join(from) => self.note(format!("join {from}")),
            FromRelay::Gone(from) => {
                self.note(format!("gone {from}"));
                if let Some(l) = &mut self.live
                    && !l.linked
                    && l.from == from
                {
                    l.viewer_gone = true;
                }
                if self.gate.gone(&from) {
                    self.asks.retain(|a| a.from != from);
                }
                // a viewer that leaves the relay once linked is normal (it does not need it any more)
            }
            FromRelay::Msg(from, source, msg) => {
                self.note(format!("msg {from} {}", msg["t"].as_str().unwrap_or("?")));
                // the accepted viewer left the relay before the link (a phone that went to sleep), this one takes its
                // place (one that is only slow keeps it: the session gives up by itself after 25 s)
                if self.live.as_ref().is_some_and(|l| replaceable(l.linked, l.from == from, l.viewer_gone))
                    && let Some(old) = self.live.take()
                {
                    self.note(format!("replaced {}", old.from));
                    old.session.end();
                    self.gate.busy = false;
                }
                let key = self.pw_key.clone();
                let salt = self.store.pw_salt.clone();
                let sec = Secrets { id: &self.store.id, code: &self.code, password: key.as_deref().map(|k| (salt.as_str(), k)) };
                let actions = self.gate.on_message(&from, &source, &msg, &sec);
                self.apply(actions, cx);
            }
        }
        self.update_keep();
        cx.repaint();
    }

    fn apply(&mut self, actions: Vec<Action>, cx: &mut Cx) {
        for a in actions {
            match a {
                Action::Send { to, m, close } => {
                    if m["t"] == "refused" {
                        self.note(format!("refused {to} {}", m["why"].as_str().unwrap_or("")));
                    }
                    self.relay.send(&to, m, close);
                }
                Action::Ask { from, name } => {
                    self.note(format!("ask {name}"));
                    self.asks.push(Ask { from, name, since: Instant::now() });
                    sys::show(self.win.hwnd, true);
                    self.win.bring_to_front();
                    cx.timer(TICK, Some(500));
                }
                Action::Start(ready) => {
                    if let Some(old) = self.live.take() {
                        // the device that was cut is back before this PC noticed the cut
                        self.note(format!("back {}", old.from));
                        old.session.end();
                        self.closed(old);
                    }
                    self.start_session(ready);
                }
                Action::Go { to } => self.relay.send_ice(&to, json!({ "t": "go" })),
            }
        }
        // the password's guard (many wrong tries) survives a restart
        // (a second more or less is the rounding, not a change)
        let until = self.gate.guard_until();
        if until.abs_diff(self.store.guard_until) > 2 && (until > 0 || self.store.guard_until > gate::now_secs()) {
            self.store.guard_until = until;
            self.store.save();
        }
        self.update_keep();
        cx.repaint();
    }

    fn start_session(&mut self, ready: Ready) {
        self.note(format!("start {} {:?}", ready.name, ready.mode));
        let relay = self.relay.clone();
        let r = ready.clone();
        let sender = self.win.sender();
        self.files_said = None;
        self.runs += 1;
        let run = self.runs;
        let session = rtc::start(
            ready.sdp.clone(),
            move |res| match res {
                Ok(sdp) => relay.send(&r.from, gate::answer(&r, &sdp), false),
                // the offer could not be read: say so (it is not a busy PC)
                Err(_) => relay.send(&r.from, json!({ "t": "refused", "why": "offer" }), true),
            },
            move |ev| {
                sender.send(move |h, cx| {
                    if let Some(app) = with_app(h) {
                        app.on_session(run, ev, cx);
                    }
                });
            },
        );
        self.live = Some(Live {
            name: ready.name,
            mode: ready.mode,
            since: Instant::now(),
            linked: false,
            session,
            from: ready.from,
            viewer_gone: false,
            run,
            clip: None,
            can_files: false,
            all_files: false,
            files: None,
            _awake: None,
        });
    }

    /// A session is over: a new code if it used one, and a line in the list of the last connections.
    fn closed(&mut self, l: Live) {
        self.clip_ask = None;
        self.paste = None;
        // (where the files that came are is still worth knowing)
        self.files_said.take_if(|f| f.1.is_none());
        if l.mode == Mode::Code {
            // a one-time code
            self.code = crypto::new_code();
        }
        // (only what was really a session: one that never linked showed nothing)
        if l.linked {
            let secs = l.since.elapsed().as_secs();
            self.store.remember(Past { name: l.name, at: (plume_ui::today::now() as u64).saturating_sub(secs), secs, password: l.mode == Mode::Password });
        }
    }

    // ───────────────────────── the clipboard ─────────────────────────

    /// The device asks for the text copied here (`give`: None), or gives one. The person at the PC is asked once per
    /// session, unless they allowed it for good.
    fn clip_wanted(&mut self, give: Option<(String, bool)>, cx: &mut Cx) {
        let Some(l) = self.live.as_ref().filter(|l| l.linked) else { return };
        match l.clip.or(self.store.clipboard.then_some(true)) {
            Some(true) => self.clip_do(give, None, cx),
            Some(false) => l.session.say(json!({ "t": "clip", "no": "denied" })),
            None => {
                l.session.say(json!({ "t": "clip", "no": "wait" }));
                self.note("clipboard asked".into());
                // (asked again before an answer: this window is the one in front now)
                let front = self.clip_ask.as_ref().map_or_else(sys::front, |a| a.front);
                self.clip_ask = Some(ClipAsk { give, since: Instant::now(), front });
                sys::show_quiet(self.win.hwnd);
                self.win.bring_to_front();
                cx.timer(TICK, Some(500));
            }
        }
        cx.repaint();
    }

    /// `to`: the window that had the front before the question, when there was one (0: none).
    fn clip_do(&mut self, give: Option<(String, bool)>, to: Option<isize>, cx: &mut Cx) {
        let Some(l) = &self.live else { return };
        let said = match give {
            Some((text, paste)) => {
                let ok = clip::write(&self.win, &text);
                if ok && paste {
                    // (one that still waits for its window pastes this text, the latest)
                    self.paste.get_or_insert(Paste { to, since: Instant::now() });
                } else if ok {
                    l.session.say(json!({ "t": "clip", "ok": true }));
                } else {
                    l.session.say(json!({ "t": "clip", "no": "busy" }));
                }
                format!("clipboard set {ok}")
            }
            None => {
                let why = match clip::read(&self.win) {
                    Copied::Text(t) if t.chars().count() > rtc::CLIP_MAX => "long",
                    Copied::Text(t) if !t.is_empty() => {
                        l.session.give_clip(&t);
                        ""
                    }
                    Copied::Text(_) | Copied::NoText => "empty",
                    Copied::Private => "private",
                    Copied::Busy => "busy",
                };
                if !why.is_empty() {
                    l.session.say(json!({ "t": "clip", "no": why }));
                }
                format!("clipboard read {why}")
            }
        };
        self.note(said);
        // the question took the front: the window the device was working in gets it back
        if let Some(w) = to.filter(|w| *w != 0) {
            sys::give_front(w);
        }
        self.paste_soon(cx);
    }

    /// Presses Ctrl+V for the text that waits, once the window it is for is in front; only then is it said to be pasted.
    fn paste_soon(&mut self, cx: &mut Cx) {
        let Some(p) = &self.paste else { return cx.timer(PASTE, None) };
        // (the password's field is a place to paste like another)
        let own = if self.editing { -1 } else { self.win.hwnd.0 as isize };
        let now = paste_now(p.to, sys::front(), own, p.since.elapsed());
        if now == PasteNow::Wait {
            return cx.timer(PASTE, Some(20));
        }
        self.paste = None;
        cx.timer(PASTE, None);
        if let Some(l) = &self.live {
            if now == PasteNow::Press {
                l.session.paste();
                l.session.say(json!({ "t": "clip", "ok": true }));
            } else {
                l.session.say(json!({ "t": "clip", "no": "busy" }));
            }
        }
        self.note(format!("paste {now:?}"));
    }

    fn answer_clip(&mut self, allow: bool, cx: &mut Cx) {
        let Some(a) = self.clip_ask.take() else { return };
        self.note(format!("clipboard {}", if allow { "allowed" } else { "refused" }));
        if let Some(l) = &mut self.live {
            l.clip = Some(allow);
            if !allow {
                l.session.say(json!({ "t": "clip", "no": "denied" }));
            }
        }
        if allow {
            let own = self.win.hwnd.0 as isize;
            self.clip_do(a.give, Some(if a.front != own && sys::open(a.front) { a.front } else { 0 }), cx);
        }
        cx.repaint();
    }

    // ───────────────────────── files ─────────────────────────

    fn on_files(&mut self, ev: FileEvent, cx: &mut Cx) {
        let own = self.win.hwnd;
        let Some(l) = self.live.as_mut().filter(|l| l.linked) else { return };
        match ev {
            FileEvent::Ready => l.can_files = true,
            FileEvent::Asked(list) if l.all_files => {
                l.session.take_files(true);
                l.files = Some(Moving { way: Way::In, list, done: 0 });
                self.files_said = None;
            }
            FileEvent::Asked(list) => {
                l.files = Some(Moving { way: Way::Asked(Instant::now(), sys::front()), list, done: 0 });
                self.files_said = None;
                self.note("files asked".into());
                sys::show_quiet(own);
                self.win.bring_to_front();
                cx.timer(TICK, Some(500));
            }
            FileEvent::At(n) => {
                if let Some(m) = &mut l.files {
                    m.done = n;
                    if m.way == Way::Offered {
                        m.way = Way::Out;
                    }
                }
            }
            FileEvent::Over(o) => {
                let name = l.name.clone();
                let list = l.files.take().map(|m| m.list).unwrap_or_default();
                let saved = |paths: &[PathBuf]| {
                    let named: Vec<Named> =
                        paths.iter().zip(&list).map(|(p, f)| (p.file_name().unwrap_or_default().to_string_lossy().to_string(), f.1)).collect();
                    fill(i18n::files_saved(), &[("files", &files::in_words(&named))])
                };
                self.note(format!("files {}", format!("{o:?}").split('(').next().unwrap_or_default()));
                self.files_said = Some(match o {
                    Over::Saved(p) => (saved(&p), p.into_iter().next()),
                    Over::Sent => (fill(i18n::files_sent(), &[("files", &files::in_words(&list))]), None),
                    Over::Refused => (fill(i18n::files_refused(), &[("name", &name)]), None),
                    Over::Stopped(p) | Over::Disk(p) if !p.is_empty() => (format!("{} {}", i18n::files_stopped(), saved(&p)), p.into_iter().next()),
                    Over::Stopped(_) => (i18n::files_stopped().into(), None),
                    Over::Disk(_) => (i18n::files_disk().into(), None),
                });
            }
        }
    }

    /// The person's answer about the files the device wants to send (`always`: and the next ones of this session).
    fn answer_files(&mut self, yes: bool, always: bool) {
        let own = self.win.hwnd.0 as isize;
        let Some(l) = &mut self.live else { return };
        let Some(Moving { way: way @ Way::Asked(..), .. }) = &mut l.files else { return };
        let Way::Asked(_, front) = std::mem::replace(way, Way::In) else { return };
        l.all_files |= always;
        l.session.take_files(yes);
        if !yes {
            l.files = None;
        }
        self.note(format!("files {}", if yes { "allowed" } else { "refused" }));
        // the question took the front: the window the device was working in gets it back
        if front != own && sys::open(front) {
            sys::give_front(front);
        }
    }

    /// Since when the person here is asked about files.
    pub fn files_asked(&self) -> Option<Instant> {
        self.live.as_ref()?.files.as_ref().and_then(|m| if let Way::Asked(t, _) = m.way { Some(t) } else { None })
    }

    /// Offers files of this PC to the device.
    pub fn offer_files(&mut self, paths: Vec<PathBuf>, cx: &mut Cx) {
        let Some(l) = self.live.as_mut().filter(|l| l.linked && l.can_files && l.files.is_none()) else { return };
        match files::to_offer(paths) {
            Some(list) => {
                let named = list.iter().map(|(p, n)| (p.file_name().unwrap_or_default().to_string_lossy().to_string(), *n)).collect();
                l.session.offer_files(list);
                l.files = Some(Moving { way: Way::Offered, list: named, done: 0 });
                self.files_said = None;
            }
            None => self.say(i18n::files_limit().into(), cx),
        }
        cx.repaint();
    }

    /// The connected device's files: sending some, the ones on their way, and how the last ones ended.
    fn paint_files(&mut self, c: &mut Canvas, x: f32, y: f32, cw: f32) -> f32 {
        let s = self.s;
        const ROW: f32 = 60.0;
        let live = self.live.as_ref().filter(|l| l.linked && l.can_files);
        let said = self.files_said.clone();
        let rows = usize::from(live.is_some()) + usize::from(said.is_some());
        if rows == 0 {
            return 0.0;
        }
        let now = live.map(|l| match &l.files {
            None => (i18n::files().to_string(), fill(i18n::files_sub(), &[("name", &l.name)]), None),
            Some(m) => {
                let text = match m.way {
                    Way::In => i18n::files_in(),
                    Way::Out => i18n::files_out(),
                    Way::Asked(..) => i18n::files(),
                    Way::Offered => i18n::files_wait(),
                };
                let part = if m.done == 0 { 0.0 } else { m.done as f32 / m.total().max(1) as f32 };
                (fill(text, &[("name", &l.name)]), files::in_words(&m.list), Some(part))
            }
        });
        let card = c.rows_card(x, y, cw, rows, ROW);
        if let Some((title, sub, part)) = now {
            let (b, id) = match part {
                None => (Btn::new(i18n::files_send()).icon(&icons::SEND), Id::SendFiles),
                Some(_) => (Btn::new(s.cancel), Id::StopFiles),
            };
            let bw = c.btn_w(&b);
            let r = c.setting(card, 0, ROW, &title, &sub, bw);
            self.button_left_of(c, r.right(), r.y, r.h, &b, false, id);
            if let Some(p) = part {
                c.progress(rect(card.x + 18.0, card.y + ROW - 7.0, card.w - 36.0, 3.0), p, &"files");
            }
        }
        if let Some((text, path)) = said {
            let b = Btn::new(i18n::files_show()).icon(&icons::FOLDER);
            let bw = if path.is_some() { c.btn_w(&b) } else { 0.0 };
            let r = c.setting(card, rows - 1, ROW, &text, "", bw);
            if path.is_some() {
                self.button_left_of(c, r.right(), r.y, r.h, &b, false, Id::ShowFiles);
            }
        }
        card.h + 16.0
    }

    pub fn on_session(&mut self, run: u64, ev: SessionEvent, cx: &mut Cx) {
        // a session that was replaced by another one: nothing to do
        if self.live.as_ref().map(|l| l.run) != Some(run) {
            return;
        }
        match ev {
            SessionEvent::Linked => {
                self.note("linked".into());
                if let Some(l) = &mut self.live {
                    l.linked = true;
                    l.since = Instant::now();
                    l._awake = Some(plume_ui::awake::screen("Plume Viewer"));
                    // what this PC can do, and what lets this very device come back if the link is cut
                    let back = self.gate.new_ticket(&l.name, l.mode);
                    l.session.say(json!({ "t": "can", "clip": true, "files": true, "back": back, "secs": gate::BACK_FOR.as_secs() }));
                }
                if !self.store.used {
                    self.store.used = true;
                    self.store.save();
                }
                self.how = false;
                self.scroll = 0.0;
                self.signal(true);
                cx.timer(TICK, Some(500));
            }
            SessionEvent::Ended(why) => {
                self.note(format!("ended {why}"));
                if let Some(l) = self.live.take() {
                    self.closed(l);
                }
                self.gate.busy = false;
                match why.as_str() {
                    // nobody ended it: the device has a few minutes to come back by itself
                    rtc::LOST => self.gate.cut(),
                    "no link" => {}
                    _ => self.gate.forget_ticket(),
                }
                self.signal(false);
                if self.gate.away().is_none() {
                    let s = self.s;
                    self.say(s.ended.to_string(), cx);
                }
                cx.timer(TICK, Some(500));
            }
            SessionEvent::Files(ev) => self.on_files(ev, cx),
            SessionEvent::ClipAsked => self.clip_wanted(None, cx),
            SessionEvent::ClipGiven { text, paste } => self.clip_wanted(Some((text, paste)), cx),
        }
        self.update_keep();
        cx.repaint();
    }

    /// Someone is in control: the person at the PC must see it, even when Plume Viewer runs in the background (a
    /// session with the permanent password starts without anyone at the PC saying yes). The window comes forward
    /// with its red banner and Disconnect, its title and the icon's tip say who; with the password, Windows also
    /// shows a notification. While the session lasts the window can be minimized, not hidden (see the timer).
    fn signal(&mut self, on: bool) {
        let hwnd = self.win.hwnd;
        match self.live.as_ref().filter(|l| on && l.linked) {
            Some(l) => {
                let text = fill(self.s.controlled, &[("name", &l.name)]);
                let tip = format!("Plume Viewer: {text}");
                self.win.set_title(&format!("{text} \u{2013} Plume Viewer"));
                sys::show(hwnd, true);
                self.win.bring_to_front();
                if l.mode == Mode::Password {
                    sys::tray_balloon(hwnd, &tip, self.s.title, &text);
                } else {
                    sys::tray_add(hwnd, &tip);
                }
                self.note("signal on".into());
            }
            None => {
                self.win.set_title("Plume Viewer");
                sys::tray_add(hwnd, &self.tray_tip());
            }
        }
    }

    fn answer_ask(&mut self, allow: bool, cx: &mut Cx) {
        if self.asks.is_empty() {
            return;
        }
        let a = self.asks.remove(0);
        self.note(format!("{} {}", if allow { "allow" } else { "deny" }, a.name));
        let actions = if allow { self.gate.accept(&a.from) } else { self.gate.deny(&a.from) };
        self.apply(actions, cx);
    }

    /// The window is about to go away for good: sessions end, the relay link closes.
    pub fn shutdown(&mut self) {
        if let Some(l) = &self.live {
            l.session.end_and_wait(Duration::from_secs(1));
        }
        if self.store.unsaved {
            self.store.save();
        }
        crate::today::publish(None);
        self.relay.stop();
        sys::tray_remove(self.win.hwnd);
    }

    // ───────────────────────── actions ─────────────────────────

    fn act(&mut self, id: Id, cx: &mut Cx) {
        let s = self.s;
        match id {
            Id::Min => cx.after(|w| w.minimize()),
            Id::Max => cx.after(|w| w.toggle_maximize()),
            Id::Close => cx.after(|w| w.close()),
            Id::CopyNumber | Id::CopyCode | Id::CopyLink => {
                let text = match id {
                    Id::CopyNumber => self.store.id.clone(),
                    Id::CopyCode => self.code.clone(),
                    _ => self.qr_text(),
                };
                if self.win.copy_text(&text) {
                    self.copied = Some((id, Instant::now()));
                    cx.timer(TICK, Some(500));
                }
            }
            Id::Firewall if !self.fw_busy => {
                self.fw_busy = true;
                let sender = self.win.sender();
                std::thread::spawn(move || {
                    let ok = crate::firewall::elevate("allow");
                    sender.send(move |h, _| {
                        if let Some(app) = h.as_any().downcast_mut::<App>() {
                            app.check_firewall(Some(ok));
                        }
                    });
                });
            }
            Id::Firewall => {}
            Id::NewCode => {
                self.code = crypto::new_code();
                self.note("new code".into());
            }
            Id::How => self.how = !self.how,
            Id::ClearHistory => {
                self.store.history.clear();
                self.store.save();
            }
            Id::Clipboard => {
                self.store.clipboard = !self.store.clipboard;
                self.store.save();
            }
            Id::ClipAllow => self.answer_clip(true, cx),
            Id::ClipRefuse => self.answer_clip(false, cx),
            Id::SendFiles => {
                let owner = self.win.hwnd;
                // (once the event is over: behind the dialog, the session goes on and is shown)
                cx.after(move |w| {
                    let files = plume_ui::dialogs::pick_files(owner, i18n::files_send());
                    if !files.is_empty() {
                        w.with(|h, cx| {
                            if let Some(app) = with_app(h) {
                                app.offer_files(files, cx);
                            }
                        });
                    }
                });
            }
            Id::StopFiles => {
                if let Some(l) = &self.live {
                    l.session.stop_files();
                }
            }
            Id::FilesAllow => self.answer_files(true, false),
            Id::FilesAlways => self.answer_files(true, true),
            Id::FilesRefuse => self.answer_files(false, false),
            Id::ShowFiles => {
                if let Some((_, Some(p))) = &self.files_said {
                    if cfg!(feature = "test-hook") {
                        self.note(format!("show {}", p.display()));
                    } else {
                        plume_ui::folder::show(p);
                    }
                }
            }
            Id::EndAway => {
                self.gate.forget_ticket();
                self.note("not waited for".into());
            }
            Id::PasswordField => self.win.edit_focus(),
            Id::Bar => {}
            Id::SetPassword => {
                // the field opens at the next drawing, where its place is known
                self.editing = true;
                self.edit_pending = true;
            }
            Id::SavePassword => self.save_password(cx),
            Id::CancelPassword => {
                self.editing = false;
                cx.after(|w| w.edit_hide());
            }
            Id::RemovePassword => {
                self.store.set_password(None);
                self.store.save();
                self.pw_key = None;
                self.gate.password_changed();
                self.note("password removed".into());
                self.say(s.password_removed.into(), cx);
            }
            Id::Autostart => {
                let on = !self.autostart;
                if sys::set_autostart(on) {
                    self.autostart = on;
                }
            }
            Id::OpenViewer => {
                self.win.open(&format!("{}/", self.site()));
            }
            Id::Allow => self.answer_ask(true, cx),
            Id::Refuse => self.answer_ask(false, cx),
            Id::Disconnect => {
                // (it may not come back by itself either)
                self.gate.forget_ticket();
                if let Some(l) = &self.live {
                    l.session.end();
                    self.note("disconnect".into());
                }
            }
        }
        self.update_keep();
        cx.repaint();
    }

    fn save_password(&mut self, cx: &mut Cx) {
        // spaces before and after are dropped, as the viewer page drops them
        let text = self.win.edit_text().unwrap_or_default().trim().to_string();
        let s = self.s;
        if text.chars().count() < 8 {
            self.say(s.too_short.into(), cx);
            return;
        }
        if self.store.set_password(Some(&text)) {
            self.pw_key = self.store.password_key();
            self.gate.password_changed();
            self.note("password set".into());
            // (a failed write is said by the timer, once, and tried again)
            if self.store.save() {
                self.say(s.password_saved.into(), cx);
            } else {
                self.say(i18n::not_saved().into(), cx);
                self.told_unsaved = true;
            }
        }
        self.editing = false;
        cx.after(|w| {
            w.edit_set_text("");
            w.edit_hide();
        });
    }

    // ───────────────────────── drawing ─────────────────────────

    fn st(&self, id: Id) -> St {
        St::of(&id, self.hover.as_ref(), self.pressed.as_ref())
    }

    /// Registers a click, cut to the part of the page in sight.
    fn hit(&mut self, r: Rect, id: Id) {
        let q = self.sight.map_or(r, |s| r.intersect(&s));
        if !q.is_empty() {
            self.hits.add(q, id);
        } else if cfg!(feature = "test-hook") {
            // (a test script clicks by name, wherever the page is scrolled)
            self.hits.add(r, id);
        }
    }

    fn button(&mut self, c: &mut Canvas, r: Rect, b: &Btn, off: bool, id: Id) {
        c.btn(r, b, self.st(id).off(off), &id);
        if !off {
            self.hit(r, id);
        }
    }

    /// A button that ends at `right`, in the middle of the band `y`, `h`. Returns its left edge.
    #[allow(clippy::too_many_arguments)]
    fn button_left_of(&mut self, c: &mut Canvas, right: f32, y: f32, h: f32, b: &Btn, off: bool, id: Id) -> f32 {
        let w = c.btn_w(b);
        self.button(c, rect(right - w, y + (h - BTN_H) / 2.0, w, BTN_H), b, off, id);
        right - w
    }

    /// The accent as a text on a card.
    fn ink(&self) -> Color {
        parts::readable(self.theme.accent, self.theme.card.over(self.theme.bg))
    }

    /// The QR code, black on white with its quiet zone (cameras need it).
    fn paint_qr(&mut self, c: &mut Canvas, r: Rect) {
        c.fill_round(r, 16.0, Color::hex(0xffffff));
        let Ok(code) = qrcode::QrCode::with_error_correction_level(self.qr_text().as_bytes(), qrcode::EcLevel::M) else { return };
        let n = code.width();
        // whole device pixels per module: no seams between them at 125 % or 150 %
        let k = c.scale();
        let cell = (((r.w - 24.0) * k / n as f32).floor().max(1.0)) / k;
        let size = cell * n as f32;
        let (ox, oy) = (c.snap(r.x + (r.w - size) / 2.0), c.snap(r.y + (r.h - size) / 2.0));
        let ink = Color::hex(0x0b1416);
        for y in 0..n {
            let mut x = 0;
            while x < n {
                if code[(x, y)] == qrcode::Color::Dark {
                    let start = x;
                    while x < n && code[(x, y)] == qrcode::Color::Dark {
                        x += 1;
                    }
                    c.fill(rect(ox + start as f32 * cell, oy + y as f32 * cell, (x - start) as f32 * cell, cell), ink);
                } else {
                    x += 1;
                }
            }
        }
    }

    /// The three steps, side by side: shown until a device has connected once, then from the "How to connect" button.
    fn paint_steps(&mut self, c: &mut Canvas, x: f32, y: f32, cw: f32) -> f32 {
        let t = self.theme.clone();
        let host = self.host();
        let gap = 12.0;
        let w = (cw - 2.0 * gap) / 3.0;
        let steps = i18n::steps().map(|(title, sub)| (title, fill(sub, &[("site", &host)])));
        let tw = w - 36.0;
        let hs: Vec<(f32, f32)> =
            steps.iter().map(|(a, b)| (c.text_height(a, tw - 34.0, Font::BodyBold).max(24.0), c.text_height(b, tw, Font::Small))).collect();
        let (ha, hb) = hs.iter().fold((0.0f32, 0.0f32), |m, h| (m.0.max(h.0), m.1.max(h.1)));
        let h = 16.0 + ha + 8.0 + hb + 16.0;
        for (i, (title, sub)) in steps.iter().enumerate() {
            let card = rect(x + i as f32 * (w + gap), y, w, h);
            c.card(card);
            let d = rect(card.x + 18.0, card.y + 16.0, 24.0, 24.0);
            c.fill_round(d, 12.0, t.accent.fade(0.18));
            c.text(&(i + 1).to_string(), d, Font::BodyBold, self.ink(), Align::Center);
            c.text_block(title, rect(d.right() + 10.0, d.y + if hs[i].0 > 26.0 { 0.0 } else { 3.0 }, tw - 34.0, ha), Font::BodyBold, t.t1);
            c.text_block(sub, rect(d.x, d.y + ha + 8.0, tw, hb), Font::Small, t.t3);
        }
        h + 16.0
    }

    /// This PC's ID and its one-time code, as big as what they are for: read from here and typed there. The QR code
    /// says both.
    fn paint_main(&mut self, c: &mut Canvas, x: f32, y: f32, cw: f32) -> f32 {
        let t = self.theme.clone();
        let s = self.s;
        let h = 268.0;
        let card = rect(x, y, cw, h);
        c.card(card);
        let qr_size = 212.0;
        let qr = rect(card.right() - 18.0 - qr_size, y + 18.0, qr_size, qr_size);
        let left = x + 18.0;
        let text_w = qr.x - left - 18.0;
        // state of the link
        let (state, ink) = if self.gate.locked() {
            (s.locked, t.orange)
        } else {
            match self.net {
                Net::Online => (s.ready, t.green),
                Net::Connecting => (s.connecting, t.orange),
                Net::Offline => (s.offline, t.red),
            }
        };
        c.badge(left, y + 30.0, state, ink);
        let copied = |id: Id, me: &Self| me.copied.is_some_and(|(k, at)| k == id && at.elapsed() < Duration::from_secs(2));
        // ID
        c.text(s.your_id, rect(left, y + 54.0, text_w, 18.0), Font::Small, t.t2, Align::Left);
        let id_text = spaced(&self.store.id, 3);
        big_text(c, &id_text, rect(left, y + 70.0, text_w, 42.0), t.t1);
        let b =
            Btn::round(if copied(Id::CopyNumber, self) { &icons::CHECK } else { &icons::COPY }, if copied(Id::CopyNumber, self) { s.copied } else { s.copy });
        let bx = left + big_width(c, &id_text).min(text_w - 84.0) + 14.0;
        self.button(c, rect(bx, y + 75.0, BTN_H, BTN_H), &b, false, Id::CopyNumber);
        // code
        c.text(s.code, rect(left, y + 122.0, text_w, 18.0), Font::Small, t.t2, Align::Left);
        let code_text = spaced(&self.code, 4);
        let ink = self.ink();
        c.secret(|c| big_text(c, &code_text, rect(left, y + 138.0, text_w, 42.0), ink));
        let b = Btn::round(if copied(Id::CopyCode, self) { &icons::CHECK } else { &icons::COPY }, if copied(Id::CopyCode, self) { s.copied } else { s.copy });
        let bx = left + big_width(c, &code_text).min(text_w - 84.0) + 14.0;
        self.button(c, rect(bx, y + 143.0, BTN_H, BTN_H), &b, false, Id::CopyCode);
        self.button(c, rect(bx + BTN_H + 4.0, y + 143.0, BTN_H, BTN_H), &Btn::round(&icons::RELOAD, s.new_code), false, Id::NewCode);
        // both in one link, to send to one's own phone
        let done = copied(Id::CopyLink, self);
        let b = Btn::new(if done { s.copied } else { i18n::copy_link() }).icon(if done { &icons::CHECK } else { &icons::COPY });
        let bw = c.btn_w(&b);
        self.button(c, rect(left, y + 200.0, bw, BTN_H), &b, false, Id::CopyLink);
        c.text(i18n::copy_link_sub(), rect(left, y + 236.0, text_w, 18.0), Font::Small, t.t3, Align::Left);
        self.paint_qr(c, qr);
        c.text(s.scan, rect(qr.x - 16.0, qr.bottom() + 6.0, qr.w + 32.0, 18.0), Font::Small, t.t2, Align::Center);
        h + 16.0
    }

    fn paint_password(&mut self, c: &mut Canvas, x: f32, y: f32, cw: f32) -> f32 {
        let t = self.theme.clone();
        let s = self.s;
        let on = self.pw_key.is_some();
        let left = x + 18.0;
        // the button on the right, or the field under the words while it is typed
        let mut bs: Vec<(Btn, Id)> = Vec::new();
        if !self.editing {
            if on {
                bs.push((Btn::new(s.change), Id::SetPassword));
                bs.push((Btn::new(s.remove).tone(Tone::Ghost), Id::RemovePassword));
            } else {
                bs.push((Btn::new(s.set_password), Id::SetPassword));
            }
        }
        let bw: f32 = bs.iter().map(|b| c.btn_w(&b.0) + 8.0).sum();
        let tw = cw - 36.0 - bw - 12.0;
        let sub = if on { s.password_on } else { s.password_sub };
        let sh = c.text_height(sub, tw, Font::Small);
        let h = 42.0 + sh + if self.editing { FIELD_H + 12.0 } else { 0.0 };
        let card = rect(x, y, cw, h);
        c.card(card);
        c.text(s.password, rect(left, y + 11.0, tw, 20.0), Font::Body, t.t1, Align::Left);
        let ink = if on { parts::readable(t.green, t.card.over(t.bg)) } else { t.t3 };
        c.text_block(sub, rect(left, y + 31.0, tw, sh), Font::Small, ink);
        let mut right = card.right() - 18.0;
        for (b, id) in bs {
            right = self.button_left_of(c, right, y, h, &b, false, id) - 8.0;
        }
        if self.editing {
            let row = card.bottom() - FIELD_H - 14.0;
            let fw = (cw - 36.0).min(320.0);
            let field = rect(left, row, fw, FIELD_H);
            c.field(field, s.password, true, self.st(Id::PasswordField), &Id::PasswordField);
            self.hit(field, Id::PasswordField);
            let mut bx = field.right() + 10.0;
            for (b, id) in [(Btn::new(s.save).primary(), Id::SavePassword), (Btn::new(s.cancel), Id::CancelPassword)] {
                let w = c.btn_w(&b);
                self.button(c, rect(bx, row + 1.0, w, BTN_H), &b, false, id);
                bx += w + 8.0;
            }
            let mut inner = field.inset_xy(12.0, 7.0);
            if inner.y < TITLE_H {
                // (scrolled away: Windows' field would show over the title bar)
                inner.y = -200.0;
            }
            if self.edit_pending {
                self.edit_pending = false;
                let st = EditStyle {
                    fg: t.t1,
                    bg: t.fill.over(t.card.over(t.bg)),
                    size: 13.0,
                    select: None,
                    placeholder: s.password_hint.to_string(),
                    password: true,
                    multiline: false,
                };
                self.win.edit_show(inner, "", &st);
                self.win.edit_focus();
            } else {
                self.win.edit_place(inner);
            }
        }
        h + 12.0
    }

    fn paint_more(&mut self, c: &mut Canvas, x: f32, y: f32, cw: f32) -> f32 {
        let s = self.s;
        const ROW: f32 = 60.0;
        let card = c.rows_card(x, y, cw, 3, ROW);
        let r = c.setting(card, 0, ROW, s.autostart, s.autostart_sub, parts::TOGGLE_W);
        c.toggle(r, s.autostart, self.st(Id::Autostart).on(self.autostart), &Id::Autostart);
        self.hit(rect(card.x, card.y, card.w, ROW), Id::Autostart);
        let r = c.setting(card, 1, ROW, i18n::clip(), i18n::clip_sub(), parts::TOGGLE_W);
        c.toggle(r, i18n::clip(), self.st(Id::Clipboard).on(self.store.clipboard), &Id::Clipboard);
        self.hit(rect(card.x, card.y + ROW, card.w, ROW), Id::Clipboard);
        let b = Btn::new(s.open_viewer);
        let bw = c.btn_w(&b);
        let r = c.setting(card, 2, ROW, s.other, s.other_sub, bw);
        self.button_left_of(c, r.right(), r.y, r.h, &b, false, Id::OpenViewer);
        card.h + 24.0
    }

    /// Who connected lately: the way to notice a connection one does not know.
    fn paint_history(&mut self, c: &mut Canvas, x: f32, y: f32, cw: f32) -> f32 {
        if self.store.history.is_empty() {
            return 0.0;
        }
        let t = self.theme.clone();
        c.group_title(x, y, cw, i18n::last_connections());
        let b = Btn::new(parts::word(parts::Word::Clear)).tone(Tone::Ghost);
        self.button_left_of(c, x + cw, y - 5.0, BTN_H, &b, false, Id::ClearHistory);
        const ROW: f32 = 44.0;
        let list = self.store.history.clone();
        let shown = list.iter().rev().take(5);
        let card = c.rows_card(x, y + 30.0, cw, shown.len(), ROW);
        let now = plume_ui::today::now() as u64;
        let lang = plume_ui::dates::lang(i18n::french());
        for (i, h) in shown.enumerate() {
            let r = rect(card.x + 18.0, card.y + i as f32 * ROW, card.w - 36.0, ROW);
            c.icon(&icons::USER, rect(r.x, r.y + 14.0, 16.0, 16.0), t.t3);
            c.text(&h.name, rect(r.x + 28.0, r.y, r.w * 0.4, r.h), Font::Body, t.t1, Align::Left);
            let how = if h.password { self.s.password } else { self.s.code };
            let line = format!("{} · {} · {how}", plume_ui::dates::ago(lang, days_ago(h.at, now, |t| sys::local_day(t, None))), clock(h.secs));
            c.text(&line, rect(r.x + r.w * 0.4 + 28.0, r.y, r.w * 0.6 - 28.0, r.h), Font::Small, t.t3, Align::Right);
        }
        card.h + 30.0 + 24.0
    }

    /// Windows Firewall blocks phones on this network: say it, with the one button that fixes it.
    fn paint_firewall(&mut self, c: &mut Canvas, x: f32, y: f32, cw: f32) -> f32 {
        if self.fw != Some(crate::firewall::State::Blocked) {
            return 0.0;
        }
        let t = self.theme.clone();
        let s = self.s;
        let b = Btn::new(s.fw_allow).primary();
        let bw = c.btn_w(&b);
        let tw = cw - bw - 36.0 - 46.0;
        let sh = c.text_height(s.fw_sub, tw, Font::Small);
        let card = rect(x, y, cw, 46.0 + sh);
        c.fill_round(card, CARD_R, t.orange.fade(if t.dark { 0.14 } else { 0.1 }));
        c.stroke_round(card, CARD_R, t.orange.fade(0.45), 1.0);
        c.icon(&WARN, rect(x + 18.0, y + 14.0, 18.0, 18.0), t.orange);
        c.text(s.fw_title, rect(x + 46.0, y + 13.0, tw, 20.0), Font::BodyBold, t.t1, Align::Left);
        c.text_block(s.fw_sub, rect(x + 46.0, y + 33.0, tw, sh), Font::Small, t.t2);
        self.button_left_of(c, card.right() - 18.0, y, card.h, &b, self.fw_busy, Id::Firewall);
        card.h + 16.0
    }

    /// Someone is here: who, since when, how they came in, and the way to end it. It takes the place of the ID and the
    /// code (nobody else can connect meanwhile).
    fn paint_live(&mut self, c: &mut Canvas, x: f32, y: f32, cw: f32) -> f32 {
        let Some(l) = &self.live else { return 0.0 };
        let t = self.theme.clone();
        let s = self.s;
        let (text, linked) = (fill(if l.linked { s.controlled } else { s.linking }, &[("name", &l.name)]), l.linked);
        let how = if l.mode == Mode::Password { s.password } else { s.code };
        let sub = if linked { format!("{} · {how}", clock(l.since.elapsed().as_secs())) } else { how.to_string() };
        let ink = if linked { t.red } else { t.orange };
        let card = rect(x, y, cw, 132.0);
        c.fill_round(card, CARD_R, ink.fade(if t.dark { 0.2 } else { 0.1 }));
        c.stroke_round(card, CARD_R, ink, 1.5);
        let d = rect(x + 22.0, y + 38.0, 56.0, 56.0);
        c.fill_round(d, 28.0, ink);
        c.icon(&icons::PC, d.centered(26.0, 26.0), parts::ink_on(ink));
        let b = Btn::new(s.disconnect).tone(Tone::Danger);
        let bw = c.btn_w(&b) + 16.0;
        let br = rect(card.right() - 22.0 - bw, y + 46.0, bw, 40.0);
        self.button(c, br, &b, false, Id::Disconnect);
        let tw = br.x - d.right() - 36.0;
        let font = if c.text_width(&text, Font::Hero) <= tw { Font::Hero } else { Font::Large };
        let th = c.text_height(&text, tw, font);
        let ty = y + (132.0 - th - 26.0) / 2.0;
        c.text_block(&text, rect(d.right() + 18.0, ty, tw, th), font, t.t1);
        c.text(&sub, rect(d.right() + 18.0, ty + th + 4.0, tw, 22.0), Font::Title, t.t2, Align::Left);
        card.h + 16.0
    }

    /// The device was cut (a phone that changed network): it may come back by itself for a while, unless refused here.
    fn paint_away(&mut self, c: &mut Canvas, x: f32, y: f32, cw: f32) -> f32 {
        let Some((name, left)) = self.gate.away() else { return 0.0 };
        let left = left.as_secs();
        let text = fill(i18n::away(), &[("name", name), ("time", &clock(left))]);
        let t = self.theme.clone();
        let b = Btn::new(self.s.refuse);
        let tw = cw - c.btn_w(&b) - 36.0 - 46.0;
        let th = c.text_height(&text, tw, Font::Body);
        let card = rect(x, y, cw, (28.0 + th).max(52.0));
        c.fill_round(card, CARD_R, t.orange.fade(if t.dark { 0.14 } else { 0.1 }));
        c.stroke_round(card, CARD_R, t.orange.fade(0.45), 1.0);
        c.icon(&WARN, rect(x + 18.0, y + (card.h - 18.0) / 2.0, 18.0, 18.0), t.orange);
        c.text_block(&text, rect(x + 46.0, y + (card.h - th) / 2.0, tw, th), Font::Body, t.t1);
        self.button_left_of(c, card.right() - 18.0, y, card.h, &b, false, Id::EndAway);
        card.h + 16.0
    }

    /// A question over the page, with the time left to answer: someone wants to connect, or the connected device wants
    /// the clipboard.
    fn paint_ask(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let t = self.theme.clone();
        let s = self.s;
        let (title, sub, since, no, yes) = if let Some(a) = self.asks.first() {
            (fill(s.asks, &[("name", &a.name)]), s.asks_sub.to_string(), a.since, Id::Refuse, Id::Allow)
        } else if let (Some(a), Some(l)) = (&self.clip_ask, &self.live) {
            (fill(i18n::clip_ask(), &[("name", &l.name)]), i18n::clip_ask_sub().to_string(), a.since, Id::ClipRefuse, Id::ClipAllow)
        } else if let (Some(since), Some(l)) = (self.files_asked(), &self.live) {
            let what = l.files.as_ref().map(|m| files::in_words(&m.list)).unwrap_or_default();
            (fill(i18n::files_ask(), &[("name", &l.name)]), format!("{what}\n{}", i18n::files_ask_sub()), since, Id::FilesRefuse, Id::FilesAllow)
        } else {
            return;
        };
        let left = ASK_FOR.saturating_sub(since.elapsed()).as_secs();
        let w = (cx.w - 80.0).min(480.0);
        let inner = w - 56.0;
        let th = c.text_height(&title, inner, Font::Large);
        let sub_h = c.text_height(&sub, inner, Font::Body);
        let always = yes == Id::FilesAllow;
        let h = if always { 44.0 } else { 0.0 } + 24.0 + 52.0 + 14.0 + th + 8.0 + sub_h + 20.0 + 6.0 + 20.0 + 36.0 + 24.0;
        let r = c.sheet(cx.w, cx.h, w, h, &"ask");
        let wic = self.gfx.wic.clone();
        c.image(1, rect(r.x + (w - 52.0) / 2.0, r.y + 24.0, 52.0, 52.0), 1.0, || png(&wic, LOGO));
        let mut y = r.y + 90.0;
        if c.text_width(&title, Font::Large) <= inner {
            c.text(&title, rect(r.x + 28.0, y, inner, th), Font::Large, t.t1, Align::Center);
        } else {
            c.text_block(&title, rect(r.x + 28.0, y, inner, th), Font::Large, t.t1);
        }
        y += th + 8.0;
        c.text_block(&sub, rect(r.x + 28.0, y, inner, sub_h), Font::Body, t.t2);
        y += sub_h + 20.0;
        // the time left to answer: then it is refused
        c.progress(rect(r.x + 28.0, y, inner, 4.0), left as f32 / ASK_FOR.as_secs() as f32, &"ask-left");
        y += 26.0;
        let bw = (inner - 12.0) / 2.0;
        self.button(c, rect(r.x + 28.0, y, bw, 36.0), &Btn::new(&format!("{} ({left})", s.refuse)).named(s.refuse), false, no);
        self.button(c, rect(r.x + 40.0 + bw, y, bw, 36.0), &Btn::new(s.allow).primary(), false, yes);
        if always {
            self.button(c, rect(r.x + 28.0, y + 44.0, inner, 36.0), &Btn::new(i18n::files_always()), false, Id::FilesAlways);
        }
    }

    fn host(&self) -> String {
        self.site().trim_start_matches("https://").trim_start_matches("http://").to_string()
    }

    fn set_scroll(&mut self, v: f32, cx: &mut Cx) {
        self.scroll = v.clamp(0.0, (self.content_h - self.view_h).max(0.0));
        cx.repaint();
    }
}

/// The time a session lasts: "02:05", "1:02:05".
pub fn clock(secs: u64) -> String {
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") }
}

/// The ID and the code are read from here and typed on another device: bigger than any other text of the window.
const BIG: f32 = 34.0;

/// The format of the ID and the code.
fn big_format(c: &Canvas) -> Option<windows::Win32::Graphics::DirectWrite::IDWriteTextFormat> {
    use windows::{
        Win32::Graphics::DirectWrite::{
            DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_WORD_WRAPPING_NO_WRAP,
        },
        core::{HSTRING, w},
    };
    unsafe {
        let f = c
            .gfx
            .dw
            .CreateTextFormat(
                &HSTRING::from(c.gfx.ui_font),
                c.gfx.ui_fonts.as_ref(),
                DWRITE_FONT_WEIGHT_SEMI_BOLD,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                BIG,
                w!("en-us"),
            )
            .ok()?;
        let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
        Some(f)
    }
}

fn big_width(c: &Canvas, s: &str) -> f32 {
    use windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_METRICS;
    let text: Vec<u16> = s.encode_utf16().collect();
    let mut m = DWRITE_TEXT_METRICS::default();
    big_format(c)
        .and_then(|f| unsafe { c.gfx.dw.CreateTextLayout(&text, &f, 2000.0, 60.0) }.ok())
        .and_then(|l| unsafe { l.GetMetrics(&mut m) }.ok())
        .map_or(0.0, |_| m.widthIncludingTrailingWhitespace)
}

fn big_text(c: &mut Canvas, s: &str, r: Rect, ink: Color) {
    use windows::Win32::Graphics::{
        Direct2D::{
            Common::{D2D_RECT_F, D2D1_COLOR_F},
            D2D1_DRAW_TEXT_OPTIONS_CLIP,
        },
        DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
    };
    let Some(f) = big_format(c) else { return };
    // (drawn once without colour by the kit, which says it to screen readers as any text of the page)
    c.text(s, r, Font::Hero, ink.fade(0.0), Align::Left);
    let text: Vec<u16> = s.encode_utf16().collect();
    let q = D2D_RECT_F { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() };
    let rt = c.target();
    unsafe {
        if let Ok(b) = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: ink.r, g: ink.g, b: ink.b, a: ink.a }, None) {
            rt.DrawText(&text, &f, &q, &b, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        }
    }
}

const WARN: plume_ui::icons::Icon =
    plume_ui::icons::Icon { name: "viewer_warn", vb: 16.0, parts: &[icons::Part::P("M8 2.2 14.3 13H1.7z"), icons::Part::P("M8 6.3v3M8 11.2h.01")] };

impl Handler for App {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let t = self.theme.clone();
        c.skin(&t);
        self.hits.clear();
        c.clear(t.bg);
        let cw = (cx.w - 2.0 * PAGE_PAD).clamp(300.0, 860.0);
        let x = (cx.w - cw) / 2.0;
        // the page scrolls under the title bar
        let area = rect(0.0, TITLE_H, cx.w, cx.h - TITLE_H);
        self.view_h = area.h;
        self.sight = Some(area);
        c.clip(area);
        let top = area.y + 4.0 - self.scroll;
        let mut y = top;
        let steps = self.live.is_none() && (self.how || !self.store.used);
        if self.live.is_some() {
            y += self.paint_live(c, x, y + 4.0, cw) + 4.0;
            y += self.paint_files(c, x, y, cw);
        } else {
            let mut w = cw;
            if self.store.used {
                let b = Btn::new(i18n::how_to()).tone(Tone::Ghost);
                w = self.button_left_of(c, x + cw, y, 32.0, &b, false, Id::How) - x - 12.0;
            }
            let sub = if steps { String::new() } else { fill(self.s.sub, &[("site", &self.host())]) };
            y = c.page_title(x, y, w, self.s.hero, &sub);
            y += self.paint_away(c, x, y, cw);
            y += self.paint_files(c, x, y, cw);
            y += self.paint_firewall(c, x, y, cw);
            if steps {
                y += self.paint_steps(c, x, y, cw);
            }
            y += self.paint_main(c, x, y, cw);
        }
        y += self.paint_password(c, x, y, cw);
        y += self.paint_more(c, x, y, cw);
        y += self.paint_history(c, x, y, cw);
        c.unclip();
        self.sight = None;
        self.content_h = y - top + 4.0;
        self.scroll = self.scroll.min((self.content_h - self.view_h).max(0.0));
        let mut st = self.st(Id::Bar);
        st.down |= self.drag.is_some();
        if let Some(r) = c.scroll_bar(area, self.content_h, self.scroll, st, &Id::Bar) {
            self.hits.add(r, Id::Bar);
        }
        // the title bar; a red line across it while someone is in control
        let wic = self.gfx.wic.clone();
        c.app_name(18.0, 240.0, self.s.title, cx.active, 1, || png(&wic, LOGO));
        if self.live.as_ref().is_some_and(|l| l.linked) {
            c.fill(rect(0.0, 0.0, cx.w, 3.0), t.red);
        }
        let ids = [Id::Min, Id::Max, Id::Close];
        let hot = ids.iter().position(|h| self.hover == Some(*h) || self.pressed == Some(*h));
        for (r, id) in c.window_buttons(cx.w, cx.maximized, cx.active, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
        if let Some((text, _)) = &self.toast {
            c.toast(cx.w, cx.h, None, text, &"toast");
        }
        self.paint_ask(c, cx);
        #[cfg(feature = "test-hook")]
        crate::test_hook::shoot(c);
    }

    fn event(&mut self, ev: Event, cx: &mut Cx) {
        match ev {
            Event::MouseMove { p, .. } => {
                if let Some((y0, s0)) = self.drag {
                    self.set_scroll(s0 + (p.y - y0) * self.content_h / self.view_h.max(1.0), cx);
                    return;
                }
                let h = self.hits.at(p).copied();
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
                if self.pressed == Some(Id::Bar) {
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
                    // while someone asks, only the answer counts
                    // (Disconnect too, while the connected device waits for the clipboard)
                    let answer = matches!(a, Id::Allow | Id::Refuse | Id::Min | Id::Max | Id::Close);
                    let clip = matches!(a, Id::ClipAllow | Id::ClipRefuse | Id::FilesAllow | Id::FilesAlways | Id::FilesRefuse | Id::Disconnect);
                    if answer || self.asks.is_empty() && (clip || self.clip_ask.is_none() && self.files_asked().is_none()) {
                        self.act(a, cx);
                    }
                }
                cx.repaint();
            }
            Event::Wheel { dy, .. } if self.asks.is_empty() && self.clip_ask.is_none() && self.files_asked().is_none() => {
                self.set_scroll(self.scroll - dy * 60.0, cx)
            }
            Event::EditKey { vk: 0x0D, .. } => self.save_password(cx),
            Event::EditKey { vk: 0x1B, .. } => self.act(Id::CancelPassword, cx),
            Event::Key { vk: 0x1B, .. } if !self.asks.is_empty() => self.answer_ask(false, cx),
            Event::Key { vk: 0x1B, .. } if self.clip_ask.is_some() => self.answer_clip(false, cx),
            Event::Key { vk: 0x1B, .. } if self.files_asked().is_some() => {
                self.answer_files(false, false);
                cx.repaint();
            }
            Event::Key { vk: 0x1B, .. } if self.editing => self.act(Id::CancelPassword, cx),
            Event::Timer(TICK) => {
                // expired questions are refused
                let expired: Vec<String> = self.asks.iter().filter(|a| a.since.elapsed() >= ASK_FOR).map(|a| a.from.clone()).collect();
                for from in expired {
                    self.asks.retain(|a| a.from != from);
                    let actions = self.gate.deny(&from);
                    self.apply(actions, cx);
                }
                if self.clip_ask.as_ref().is_some_and(|a| a.since.elapsed() >= ASK_FOR) {
                    self.answer_clip(false, cx);
                }
                if self.files_asked().is_some_and(|t| t.elapsed() >= ASK_FOR) {
                    self.answer_files(false, false);
                }
                if self.toast.as_ref().is_some_and(|(_, at)| at.elapsed() > Duration::from_secs(4)) {
                    self.toast = None;
                }
                // someone in control: the window does not stay hidden
                if self.live.as_ref().is_some_and(|l| l.linked) && !sys::visible(self.win.hwnd) {
                    sys::show_quiet(self.win.hwnd);
                    self.note("shown again".into());
                }
                let busy = self.toast.is_some()
                    || !self.asks.is_empty()
                    || self.live.is_some()
                    || self.gate.away().is_some()
                    || self.copied.is_some_and(|(_, at)| at.elapsed() < Duration::from_secs(3));
                if !busy {
                    cx.timer(TICK, None);
                }
                self.update_keep();
                cx.repaint();
            }
            Event::Timer(PASTE) => self.paste_soon(cx),
            Event::Timer(RETRY) => {
                // the settings: written again when the disk refused them, read again when they could not be at the start
                if self.store.unsaved && !self.store.save() && !self.told_unsaved {
                    self.told_unsaved = true;
                    self.say(i18n::not_saved().into(), cx);
                }
                self.told_unsaved &= self.store.unsaved;
                if self.store.held() && self.live.is_none() && self.asks.is_empty() {
                    let again = Store::load();
                    if !again.held() {
                        self.note("settings read at last".into());
                        self.store = again;
                        self.pw_key = self.store.password_key();
                        self.gate.restore_guard(self.store.guard_until);
                        self.relay.stop();
                        self.net = Net::Connecting;
                        self.relay = start_relay(&self.win, &self.store, Duration::ZERO);
                        sys::tray_add(self.win.hwnd, &self.tray_tip());
                        self.update_keep();
                        cx.repaint();
                    }
                }
            }
            Event::TaskbarCreated => {
                let tip = self.live.as_ref().filter(|l| l.linked).map(|l| format!("Plume Viewer: {}", fill(self.s.controlled, &[("name", &l.name)])));
                sys::tray_add(self.win.hwnd, &tip.unwrap_or_else(|| self.tray_tip()));
            }
            Event::EndSession => self.shutdown(),
            Event::Opened(text) if text == "quit" => {
                self.quitting = true;
                self.update_keep();
                cx.after(|w| w.close());
            }
            Event::Opened(_) => {
                sys::show(self.win.hwnd, true);
                self.win.bring_to_front();
                cx.repaint();
            }
            Event::Close => self.shutdown(),
            Event::Active(on) => {
                if on {
                    self.autostart = sys::autostart(); // Windows' own list may have changed it
                }
                cx.repaint();
            }
            Event::Resized | Event::Scale => cx.repaint(),
            _ => {}
        }
    }

    fn area(&self, p: Pt) -> Area {
        match self.hits.at(p) {
            Some(Id::Max) => Area::MaxButton,
            Some(Id::Min | Id::Close) => Area::Control,
            _ if p.y < TITLE_H => Area::Caption,
            _ => Area::Client,
        }
    }

    fn cursor(&self, p: Pt) -> Cursor {
        match self.hits.at(p) {
            Some(Id::Min | Id::Max | Id::Close | Id::PasswordField | Id::Bar) | None => Cursor::Arrow,
            Some(_) => Cursor::Hand,
        }
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

#[cfg(feature = "test-hook")]
impl App {
    /// Test builds, for the pictures: someone who asks ("ask"), who connects ("linking"), who is in control ("live"), who
    /// wants the clipboard ("clip") or to send files ("fileask", "files" on their way, "saved"), whose link is cut ("cut"), and
    /// the end of it ("end"), without any device.
    pub fn pretend(&mut self, what: &str, name: &str, secs: u64, cx: &mut Cx) {
        let since = Instant::now().checked_sub(Duration::from_secs(secs)).unwrap_or_else(Instant::now);
        match what {
            "ask" => self.asks.push(Ask { from: "test".into(), name: name.into(), since }),
            "linking" | "live" => {
                self.runs += 1;
                let mode = if name.ends_with('*') { Mode::Password } else { Mode::Code };
                let name = name.trim_end_matches('*').to_string();
                self.live = Some(Live {
                    name,
                    mode,
                    since,
                    linked: false,
                    session: rtc::Session::idle(),
                    from: "test".into(),
                    viewer_gone: false,
                    run: self.runs,
                    clip: None,
                    can_files: false,
                    all_files: false,
                    files: None,
                    _awake: None,
                });
                if what == "live" {
                    self.on_session(self.runs, SessionEvent::Linked, cx);
                    if let Some(l) = &mut self.live {
                        l.since = since;
                    }
                }
            }
            "clip" => self.on_session(self.runs, SessionEvent::ClipAsked, cx),
            "fileask" | "files" | "saved" => {
                let list = vec![("holiday-photo.jpg".to_string(), 3_400_000), ("notes.txt".to_string(), 1_200)];
                let paths = list.iter().map(|f| PathBuf::from(&f.0)).collect();
                self.on_session(self.runs, SessionEvent::Files(FileEvent::Ready), cx);
                self.on_session(self.runs, SessionEvent::Files(FileEvent::Asked(list)), cx);
                if what != "fileask" {
                    self.answer_files(true, false);
                    let ev = if what == "files" { FileEvent::At(1_500_000) } else { FileEvent::Over(Over::Saved(paths)) };
                    self.on_session(self.runs, SessionEvent::Files(ev), cx);
                }
            }
            "cut" => self.on_session(self.runs, SessionEvent::Ended(rtc::LOST.into()), cx),
            _ => self.on_session(self.runs, SessionEvent::Ended("test".into()), cx),
        }
        cx.timer(TICK, Some(500));
        cx.repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::{Duration, PasteNow, days_ago, paste_now};

    /// After the question, Ctrl+V goes to the window that was in front before it, or nowhere.
    #[test]
    fn a_text_is_pasted_in_the_window_it_is_for() {
        const OWN: isize = 7;
        let (soon, late) = (Duration::from_millis(40), Duration::from_millis(1200));
        // allowed before: at once, in whichever window is in front, but never in this program's
        assert_eq!(paste_now(None, 42, OWN, Duration::ZERO), PasteNow::Press);
        assert_eq!(paste_now(None, 0, OWN, Duration::ZERO), PasteNow::Press);
        assert_eq!(paste_now(None, OWN, OWN, Duration::ZERO), PasteNow::No);
        // the window comes back in front, then the key
        assert_eq!(paste_now(Some(42), OWN, OWN, Duration::ZERO), PasteNow::Wait);
        assert_eq!(paste_now(Some(42), 0, OWN, soon), PasteNow::Wait);
        assert_eq!(paste_now(Some(42), 42, OWN, soon), PasteNow::Press);
        assert_eq!(paste_now(Some(42), OWN, OWN, late), PasteNow::No);
        assert_eq!(paste_now(Some(42), 43, OWN, late), PasteNow::No);
        // it closed meanwhile, or there was none
        assert_eq!(paste_now(Some(0), OWN, OWN, Duration::ZERO), PasteNow::No);
        assert_eq!(paste_now(Some(0), 0, OWN, Duration::ZERO), PasteNow::No);
    }

    #[test]
    fn yesterday_evening_is_yesterday() {
        // an hour ahead of London all year: midnight there is 23:00 here
        let zone = windows::Win32::System::Time::TIME_ZONE_INFORMATION { Bias: -60, ..Default::default() };
        let day = |t| crate::sys::local_day(t, Some(&zone));
        let midnight = 1_797_000_000 / 86_400 * 86_400 - 3600;
        let ago = |at, now| days_ago(at, now, day);
        assert_eq!(ago(midnight - 4 * 3600, midnight + 8 * 3600), 1, "20:00, seen at 08:00");
        assert_eq!(ago(midnight + 600, midnight + 23 * 3600), 0, "00:10, seen at 23:00");
        assert_eq!(ago(midnight - 86_400 - 60, midnight + 600), 2, "23:59 two days before");
        assert_eq!(ago(midnight + 90_000, midnight + 600), 0, "the clock was set back");
        assert_eq!(ago(0, midnight), midnight.div_ceil(86_400), "a time that was never written");
    }

    #[test]
    fn a_session_says_how_long_it_lasts() {
        assert_eq!((super::clock(0).as_str(), super::clock(125).as_str(), super::clock(3725).as_str()), ("00:00", "02:05", "1:02:05"));
    }

    /// A stranger's message never ends a session the person at the PC accepted and that is still linking; a viewer
    /// that left the relay before the link gives its place.
    #[test]
    fn only_a_gone_viewer_gives_its_place() {
        assert!(!super::replaceable(false, false, false));
        assert!(super::replaceable(false, false, true));
        assert!(!super::replaceable(true, false, true));
        assert!(!super::replaceable(false, true, true));
    }
}
