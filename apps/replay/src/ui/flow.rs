//! What happens between a game, the key and a clip: a game comes to the front and its last moments are kept; the key is
//! pressed and they are written; the game goes and the memory is given back.

use super::{App, Do, Making, Part, State, Then, Where, trouble};
use crate::{
    chime,
    cost::Meter,
    draw,
    engine::{self, Clip, Engine, Tell, Trouble, Want, clock, grab::Target, mp4, sound},
    export::{Fail, Job, Make, Work},
    files::{self, When},
    games::{Game, Seen, Watch},
    i18n::{self, fill, then, tr},
    keys::{Hotkey, Keys},
    library,
    msg::{self, Msg},
    ops,
    sys::{self, Line},
    toast::{self, Kind},
    tray::{Look, Tray},
};
use plume_ui::{Cx, Window};
use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    time::{Duration, Instant},
};
use windows::Win32::Foundation::HWND;

/// A clip that is on the disk.
pub struct Saved {
    pub path: PathBuf,
    /// The game it is of: another one may be there by now.
    pub game: String,
    pub secs: f64,
    /// Why it is in the usual folder and not in the chosen one.
    pub elsewhere: Option<NotSaved>,
    /// What it may lack ([`Clip::doubt`]).
    pub doubt: Option<Trouble>,
}

/// A clip the disk had no room for, or refused: it stays in memory, and the next press of the key tries again.
pub struct Unsaved {
    clip: Clip,
    game: String,
    when: When,
    stamp: u32,
}

/// As many of them at most: they take memory.
const WAIT: usize = 3;

/// Why there is no clip.
#[derive(Clone, Debug, PartialEq)]
pub enum NotSaved {
    /// Nothing was kept at that moment.
    Nothing,
    /// The disk of this folder is full.
    Full(PathBuf),
    /// The disk refused.
    Disk(String),
    /// The capture that shows that all works found something wrong.
    Trial(Trouble),
}

/// How long the last moments of a closed game can still be saved.
const AFTER: Duration = Duration::from_secs(180);
/// A game put away in the taskbar this long is no longer captured.
const AWAY: Duration = Duration::from_secs(5);
/// Before a capture that ended by itself is tried again.
const RETRY: Duration = Duration::from_secs(20);
/// Two presses closer than this are one.
const TWICE: Duration = Duration::from_millis(1000);
/// The shortest clip, in seconds: pressed as soon as a game comes, the key keeps what comes next too.
const LEAST: f64 = 2.0;
/// What stays free on a disk, whatever is saved.
const ROOM: u64 = 300 << 20;
/// How long after a press a key alone stays taken for a clip the disk refused, when nothing else needs it. (The icon near the
/// clock saves that clip too, and it is tried once more when the app ends.)
const HOLDS: Duration = Duration::from_secs(600);

pub struct Flow {
    win: Window,
    watch: Option<Watch>,
    engine: Option<Engine>,
    /// The number of the capture going on: what an older one still says is not listened to.
    run: u64,
    game: Option<Game>,
    /// The main screen is what is captured: there is no game.
    desktop: bool,
    /// A program that fills the screen, that may be a game.
    unknown: Option<Game>,
    over: Option<Instant>,
    away: Option<Instant>,
    paused: bool,
    wrong: Option<Trouble>,
    /// `wrong` is what the capture before this one said: over as soon as this one has pictures.
    old: bool,
    /// All that was said to be wrong with this game, what is over since too: once is enough for as long as it runs.
    said: Vec<Trouble>,
    /// Since when a sound is missing.
    dumb: Option<Instant>,
    retry: Option<Instant>,
    /// Since when the capture is held up by Windows or by a driver, and whether it was said.
    held: Option<(Instant, bool)>,
    pressed: Option<Instant>,
    writing: u32,
    unsaved: Vec<Unsaved>,
    jobs: u64,
    /// The list of clips the leftovers were last looked for with, and when.
    swept: Option<(u64, Instant)>,
    keys: Keys,
    pub tray: Tray,
    meter: Option<Meter>,
    /// The tests' game: pictures made up here, nothing of the person's screen.
    #[cfg(feature = "test-hook")]
    pub fake: Option<(u32, u32, u32)>,
}

impl Flow {
    pub fn new(win: Window) -> Flow {
        Flow {
            win,
            watch: None,
            engine: None,
            run: 0,
            game: None,
            desktop: false,
            unknown: None,
            over: None,
            away: None,
            paused: false,
            wrong: None,
            old: false,
            said: vec![],
            dumb: None,
            retry: None,
            held: None,
            pressed: None,
            writing: 0,
            unsaved: vec![],
            jobs: 0,
            swept: None,
            keys: Keys::new(win.hwnd),
            tray: Tray::new(win.hwnd),
            meter: None,
            #[cfg(feature = "test-hook")]
            fake: None,
        }
    }

    /// The capture ends and its memory is given back. It takes a moment: not on the thread of the windows.
    fn drop_engine(&mut self) {
        if let Some(e) = self.let_go() {
            let win = self.win.hwnd.0 as isize;
            std::thread::spawn(move || {
                drop(e);
                sys::give_back(win);
            });
        }
    }

    /// Nothing is known of a capture any more; the one that went on, to be ended.
    fn let_go(&mut self) -> Option<Engine> {
        self.run += 1;
        self.paused = false;
        (self.wrong, self.old) = (None, false);
        (self.retry, self.held) = (None, None);
        self.engine.take()
    }

    /// The game that is captured from now on. What was said of another one is forgotten; another window of the same program is
    /// the same game.
    fn follow(&mut self, g: Game) {
        if self.game.as_ref().is_none_or(|o| o.pid != g.pid) {
            self.said.clear();
        }
        self.game = Some(g);
    }

    /// The highest sound lately, of the PC and of the microphone.
    fn loud(&self) -> [f32; 2] {
        self.engine.as_ref().map(|e| [0, 1].map(|i| e.count().loud[i].load(Relaxed) as f32 / 1000.0)).unwrap_or_default()
    }

    /// The app closes.
    pub fn end(&mut self) {
        self.watch = None;
        self.meter = None;
        if let Some(e) = self.engine.take() {
            e.leave();
        }
        self.keys.set(None);
        self.tray.remove();
    }
}

fn mb(bytes: u64) -> String {
    files::size_text(bytes)
}

/// "30 s", "2 min".
pub fn length_text(secs: u32) -> String {
    if secs < 60 || !secs.is_multiple_of(60) { fill(tr("{} s"), &[&secs.to_string()]) } else { fill(tr("{} min"), &[&(secs / 60).to_string()]) }
}

/// The memory `secs` seconds take with these settings, for a picture of 1920 × 1080 (or the height asked).
pub fn memory_for(s: &crate::settings::Settings, secs: u32) -> u64 {
    let (w, h) = match s.tall {
        720 => (1280, 720),
        1440 => (2560, 1440),
        _ => (1920, 1080),
    };
    let sounds = 160_000 * (1 + (s.mic && s.apart && s.sound != "none") as u64) * (s.mic || s.sound != "none") as u64;
    (engine::encode::bits(w, h, s.fps, &s.sharp) as u64 + sounds) / 8 * secs as u64
}

impl App {
    /// Once the window is there: the key, the icon near the clock, the watch.
    pub fn begin(&mut self, cx: &mut Cx) {
        self.take_key();
        self.watch();
        self.tick(cx);
        let d = self.small_dir();
        std::thread::spawn(move || tidy(&d));
    }

    fn take_key(&mut self) {
        self.core.live.key = self.flow.keys.set(Hotkey::parse(&self.core.set.key_save));
    }

    /// While new keys are typed in a page, those of today do nothing.
    pub fn rest_keys(&mut self, on: bool) {
        self.flow.keys.rest(on);
    }

    /// The games are watched only while their last moments are to be kept.
    fn watch(&mut self) {
        let on = self.core.set.on && self.core.set.asked;
        #[cfg(feature = "test-hook")]
        let on = on && std::env::var("PLUME_REPLAY_WATCH").as_deref() != Ok("off");
        if on == self.flow.watch.is_some() {
            return;
        }
        self.flow.watch = on.then(|| Watch::start(self.core.set.games.clone(), |s| msg::post(Msg::Seen(s))));
    }

    /// What the person said of a program changed.
    pub fn rules(&mut self) {
        if let Some(w) = &self.flow.watch {
            w.rules(self.core.set.games.clone());
        }
        // (a game that is no longer one is let go at once)
        let never = |g: &Game| self.core.set.games.iter().any(|r| !r.take && r.exe == g.exe);
        if self.flow.game.as_ref().is_some_and(never) {
            self.flow.game = None;
            (self.flow.over, self.flow.away) = (None, None);
            self.flow.drop_engine();
        }
        // (and nothing is asked any more of a program the person has spoken of)
        if self.flow.unknown.as_ref().is_some_and(|g| self.core.set.games.iter().any(|r| r.exe == g.exe)) {
            self.flow.unknown = None;
        }
        self.look();
    }

    pub fn changed(&mut self, p: Part, cx: &mut Cx) {
        match p {
            Part::Capture => {
                self.watch();
                if self.flow.engine.is_some() && self.flow.over.is_none() {
                    self.start();
                }
            }
            Part::Length => {
                if let Some(e) = &mut self.flow.engine {
                    e.keep(self.core.set.length);
                }
            }
            Part::Key => {
                self.take_key();
                // (the press that chooses it saves nothing)
                self.flow.pressed = Some(Instant::now());
            }
            _ => {}
        }
        self.tick(cx);
    }

    // ---- the capture ----

    fn want(&self, target: Target, pid: Option<u32>, keep: u32) -> Want {
        let s = &self.core.set;
        let pc = match (s.sound.as_str(), pid) {
            ("none", _) => sound::Pc::Nothing,
            ("game", Some(p)) => sound::Pc::Program(p),
            _ => sound::Pc::All,
        };
        Want {
            target,
            fps: s.fps,
            tall: s.tall,
            stretch: s.stretch,
            sharp: s.sharp.clone(),
            keep,
            pointer: s.pointer,
            sound: sound::Want { pc, mic: s.mic.then(|| s.mic_id.clone()), mic_gain: s.mic_gain as f32 / 100.0, apart: s.apart },
            names: [tr("Everything").into(), tr("Microphone").into()],
        }
    }

    /// A whole screen. (Tests never look at the person's: they get made-up pictures.)
    fn screen(&self, monitor: isize) -> Target {
        #[cfg(feature = "test-hook")]
        if std::env::var_os("PLUME_REPLAY_SCREEN").is_none() {
            let (w, h, fps) = self.flow.fake.unwrap_or((1280, 720, 60));
            return Target::Fake { w, h, fps };
        }
        Target::Screen(monitor)
    }

    /// Captures the game of `flow.game`, or the main screen, in place of what was captured. (A game that is minimized
    /// stays so: `tick` pauses the new capture too.)
    fn start(&mut self) {
        self.flow.over = None;
        self.core.live.deaf = None;
        (self.core.live.size, self.core.live.encoder) = ((0, 0), String::new());
        if !self.core.set.on || !self.core.set.asked {
            self.flow.drop_engine();
            return self.look();
        }
        let (target, pid) = match &self.flow.game {
            #[cfg(feature = "test-hook")]
            Some(g) if g.hwnd == 0 || std::env::var_os("PLUME_REPLAY_MADE_UP").is_some() => (self.screen(engine::main_screen()), None),
            Some(g) => (Target::Window(g.hwnd), Some(g.pid)),
            None if self.flow.desktop => (self.screen(engine::main_screen()), None),
            None => {
                self.flow.drop_engine();
                return self.look();
            }
        };
        // (one that Windows or a driver holds may take minutes to end: it is not waited for)
        let before = self.flow.let_go().and_then(|e| {
            if e.held_up() {
                e.leave();
                return None;
            }
            Some(e)
        });
        let run = self.flow.run;
        self.flow.engine = Some(Engine::start(self.want(target, pid, self.core.set.length), before, move |t| msg::post(Msg::Tell(run, t))));
        self.flow.keys.game(true);
        self.look();
    }

    fn seen(&mut self, s: Seen) {
        // (what the watch said just before the person turned everything off)
        if !self.core.set.on || !self.core.set.asked {
            return;
        }
        match s {
            Seen::Game(g) => {
                self.flow.unknown = None;
                self.flow.away = None;
                let same = self.flow.game.as_ref().is_some_and(|o| o.hwnd == g.hwnd && o.pid == g.pid);
                self.flow.follow(g);
                self.flow.desktop = false;
                match &self.flow.engine {
                    Some(e) if same && e.alive() && self.flow.over.is_none() => {
                        if self.flow.paused {
                            self.flow.paused = false;
                            e.pause(false);
                        }
                    }
                    _ => self.start(),
                }
            }
            Seen::Unknown(g) => {
                if self.flow.game.is_some() && self.flow.over.is_none() {
                    return;
                }
                self.flow.unknown = Some(g);
                self.wonder();
            }
            Seen::Away(hidden) => {
                self.flow.away = hidden.then(Instant::now);
                self.flow.unknown = None;
            }
            Seen::Gone => {
                self.flow.unknown = None;
                self.gone();
            }
        }
        self.look();
    }

    /// Asks, once in its life, whether the program that fills the screen is a game. Not while something is kept (without a game
    /// the main screen may be), nor while a clip is being written or waits for the disk: the key could not also say yes.
    fn wonder(&mut self) {
        let free = self.flow.engine.is_none() && !self.core.set.screen && self.flow.unsaved.is_empty() && self.flow.writing == 0;
        let Some(g) = self.flow.unknown.as_ref().filter(|_| free) else { return };
        // (over a game that holds the whole screen nothing would be seen: it is asked another time)
        if self.core.set.met.contains(&g.exe) || toast::exclusive() {
            return;
        }
        // (without a key there is nothing to press: only the window asks, and this does not count)
        let Some(k) = Hotkey::parse(&self.core.set.key_save) else { return };
        let name = g.name.clone();
        self.core.set.met.push(g.exe.clone());
        self.core.save();
        self.whisper(
            Kind::Info,
            &fill(tr("Is {} a game?"), &[&name]),
            &fill(tr("If so, press {}: Plume Replay will keep its last moments."), &[&k.label()]),
            6.0,
        );
    }

    /// The game is closed: what was kept can be saved for a while. What was wrong with it no longer matters.
    fn gone(&mut self) {
        self.flow.away = None;
        if self.flow.game.is_none() || self.flow.over.is_some() {
            return;
        }
        (self.flow.wrong, self.flow.old, self.flow.retry) = (None, false, None);
        if let Some(e) = self.flow.engine.as_ref().filter(|e| e.state().0 > 0) {
            // (its window can still be there: hidden, or of a program that was just said not to be a game)
            e.pause(true);
            self.flow.over = Some(Instant::now());
        } else {
            self.flow.game = None;
            self.flow.drop_engine();
        }
    }

    fn tell(&mut self, run: u64, t: Tell) {
        if run != self.flow.run {
            return;
        }
        match t {
            Tell::Ready { size, encoder } => {
                (self.core.live.size, self.core.live.encoder) = (size, encoder);
                if self.flow.old {
                    (self.flow.wrong, self.flow.old) = (None, false);
                }
            }
            // (it is not said again when it comes back: a game may stand still, or be black, at each loading)
            Tell::Right => self.flow.wrong = None,
            Tell::Wrong(..) if self.flow.over.is_some() => {}
            // (its few seconds begin now, whatever was missing before)
            Tell::Wrong(t @ (Trouble::NoSound | Trouble::NoMic), false) => (self.core.live.deaf, self.flow.dumb) = (Some(t), None),
            Tell::Wrong(t, ended) => {
                self.say_once(t);
                (self.flow.wrong, self.flow.old) = (Some(t), false);
                if ended {
                    self.flow.retry = Some(Instant::now() + RETRY);
                }
            }
            Tell::Gone => self.gone(),
        }
        self.look();
    }

    /// Over the game and to screen readers, once for each game. (Without a game the window says it.)
    fn say_once(&mut self, t: Trouble) {
        if self.flow.said.contains(&t) {
            return;
        }
        self.flow.said.push(t);
        if self.flow.game.is_some() {
            let (title, words) = trouble(t);
            self.whisper(Kind::Failed, title, words, 6.0);
            plume_ui::access::say(self.core.win.hwnd, &then(title, words));
        }
    }

    /// Once a second while the window is open, less often otherwise, never when nothing is captured and no clip waits.
    pub fn tick(&mut self, cx: &mut Cx) {
        let seen = sys::seen(self.core.win.hwnd);
        if self.flow.over.is_some_and(|t| t.elapsed() > AFTER) {
            self.flow.over = None;
            self.flow.game = None;
            self.flow.drop_engine();
            self.wonder();
        }
        if let Some(e) = &self.flow.engine
            && !self.flow.paused
            && self.flow.away.is_some_and(|t| t.elapsed() > AWAY)
        {
            self.flow.paused = true;
            e.pause(true);
        }
        if self.flow.retry.is_some_and(|t| Instant::now() > t) && self.flow.over.is_none() {
            // (until pictures come, what was wrong still is)
            let wrong = self.flow.wrong;
            self.start();
            (self.flow.wrong, self.flow.old) = (wrong, true);
        }
        self.unstick();
        // without a game: the main screen, if it was chosen
        let desktop = self.core.set.screen && self.core.set.on && self.core.set.asked && self.flow.game.is_none();
        if desktop != self.flow.desktop && self.flow.game.is_none() {
            self.flow.desktop = desktop;
            // (what was said of the last game says nothing of the screen, where nothing may move for long)
            self.flow.said.clear();
            if desktop { self.start() } else { self.flow.drop_engine() }
        }
        // (another screen became the main one)
        if self.flow.desktop && self.flow.engine.as_ref().is_some_and(|e| matches!(e.want.target, Target::Screen(m) if m != engine::main_screen())) {
            self.start();
        }
        // (Windows' counters cost more than all the rest of a window that is still: they are read where they are shown)
        let measured = seen && self.at == Where::Settings;
        if measured != self.flow.meter.is_some() {
            self.flow.meter = measured.then(|| Meter::start(|c| msg::post(Msg::Cost(c))));
            self.core.live.cost = None;
        }
        self.look();
        // (after it: it knows by now what was missing and is heard again)
        self.miss();
        let busy = self.flow.engine.is_some() || !self.flow.unsaved.is_empty();
        // (a capture that starts is ready an instant later: the icon near the clock must not say it five seconds late)
        let soon = seen || self.core.live.state == State::Starting;
        cx.timer(super::TICK, if soon { Some(1000) } else { busy.then_some(5000) });
        if seen {
            cx.repaint();
        }
    }

    /// A sound that is still missing after a few seconds is said once over each game: the window, which says it too, is closed
    /// while the person plays. (Not at once: after a sleep of the PC the devices take a moment to come back.)
    fn miss(&mut self) {
        // (nothing is listened to while the game is put away: the few seconds begin again when it comes back)
        let Some(t) = self.core.live.deaf.filter(|_| !self.flow.paused) else {
            self.flow.dumb = None;
            return;
        };
        let since = *self.flow.dumb.get_or_insert_with(Instant::now);
        if since.elapsed() > Duration::from_secs(4) && self.flow.game.is_some() && self.flow.over.is_none() {
            self.say_once(t);
        }
    }

    /// Windows' capture service, or a driver, can stop answering: the capture waits in it for minutes. The game is then taken
    /// from its screen, which needs no service; when that does not answer either, it is said.
    fn unstick(&mut self) {
        let held = self.flow.over.is_none() && !self.flow.paused && self.flow.engine.as_ref().is_some_and(Engine::held_up);
        if !held {
            // (it answers again: what was said of it is over)
            if self.flow.held.take().is_some_and(|h| h.1) && self.flow.old {
                (self.flow.wrong, self.flow.old) = (None, false);
            }
            return;
        }
        let (since, told) = *self.flow.held.get_or_insert((Instant::now(), false));
        // (looked at twice: the PC may just have slept. What was kept before can still be saved for a minute.)
        let kept = self.flow.engine.as_ref().is_some_and(|e| e.state().0 > 0);
        if since.elapsed() > Duration::from_secs(if kept { 60 } else { 3 }) && !engine::grab::silent() {
            engine::grab::ask_nothing();
            if let Some(e) = self.flow.let_go() {
                e.leave();
            }
            self.start();
        } else if !told && since.elapsed() > Duration::from_secs(3) {
            self.flow.held = Some((since, true));
            self.tell(self.flow.run, Tell::Wrong(Trouble::NoPicture, false));
            self.flow.old = true;
        }
    }

    /// The window may have been put in the taskbar, or brought back.
    pub fn sight(&mut self, cx: &mut Cx) {
        self.tick(cx);
    }

    /// What the pages and the icon near the clock say.
    fn look(&mut self) {
        let f = &self.flow;
        let (long, bytes) = f.engine.as_ref().map_or((0, 0), |e| e.state());
        let state = if !self.core.set.on || !self.core.set.asked {
            State::Off
        } else if let Some(t) = f.wrong {
            State::Wrong(t)
        } else if f.over.is_some() {
            State::Over
        } else if f.engine.is_some() {
            match () {
                _ if f.paused => State::Away,
                _ if long == 0 => State::Starting,
                _ => State::Ready,
            }
        } else if let Some(g) = &f.unknown {
            State::Ask(g.name.clone())
        } else {
            State::Waiting
        };
        let l = &mut self.core.live;
        if f.engine.is_none() {
            l.deaf = None;
        }
        l.game = if f.desktop { tr("Screen").into() } else { f.game.as_ref().map(|g| g.name.clone()).unwrap_or_default() };
        l.held = long as f32 / clock::SECOND as f32;
        l.bytes = bytes as u64;
        // (the website's pictures: the weight of a real game, not the one of the plain picture the tests capture)
        #[cfg(feature = "test-hook")]
        if std::env::var_os("PLUME_REPLAY_SAMPLE").is_some() {
            l.bytes = (memory_for(&self.core.set, 1) as f32 * l.held) as u64;
        }
        l.saving = f.writing > 0;
        let loud = f.loud();
        l.loud = loud;
        // (what was missing is heard: it was plugged in since. The other sound may still be missing, which is told only once: its
        // level of 0 says it)
        let pc = self.core.set.sound != "none";
        let heard = |t: Trouble| loud[(t == Trouble::NoMic && pc) as usize] > 0.0;
        if let Some(t) = l.deaf.filter(|t| heard(*t)) {
            let other = if t == Trouble::NoMic { pc.then_some(Trouble::NoSound) } else { self.core.set.mic.then_some(Trouble::NoMic) };
            l.deaf = other.filter(|t| !heard(*t));
            self.flow.dumb = None;
        }
        l.state = state;
        let mark = match &l.state {
            State::Off => Look::Off,
            State::Waiting | State::Ask(_) | State::Starting => Look::Waiting,
            State::Wrong(_) => Look::Problem,
            _ => Look::Ready,
        };
        let tip = format!("Plume Replay — {}", self.state_words());
        // (a key alone is let go while the person is elsewhere, where it writes something; not at once when a game closes:
        // its end is often what is worth keeping)
        let f = &self.flow;
        let kept = f.engine.is_some() && !f.paused && f.over.is_none_or(|t| t.elapsed() < Duration::from_secs(30));
        // (and a clip the disk refused waits for the key, wherever the person went to make room)
        let waits = !f.unsaved.is_empty() && f.pressed.is_some_and(|t| t.elapsed() < HOLDS);
        let asked = matches!(self.core.live.state, State::Ask(_));
        self.flow.keys.game(kept || waits || asked);
        self.core.live.key = self.flow.keys.held();
        self.flow.tray.set(mark, &tip);
    }

    /// The state in a few words: "Ready: Valorant".
    pub fn state_words(&self) -> String {
        let l = &self.core.live;
        let of = |s: &str| if l.game.is_empty() { s.to_string() } else { i18n::of(s, &l.game) };
        match &l.state {
            State::Off => tr("Turned off").into(),
            State::Waiting => tr("Waiting for a game").into(),
            State::Ask(n) => fill(tr("Is {} a game?"), &[n]),
            State::Starting => of(tr("Starting")),
            State::Ready => of(tr("Ready")),
            State::Away => of(tr("Paused, the game is minimized")),
            State::Over => of(tr("Game closed")),
            State::Wrong(t) => trouble(*t).0.into(),
        }
    }

    // ---- the key ----

    /// The key was pressed at that moment (`clock::now()`).
    pub fn key(&mut self, at: i64) {
        if self.flow.pressed.is_some_and(|t| t.elapsed() < TWICE) {
            return;
        }
        self.flow.pressed = Some(Instant::now());
        // the app asks whether the program in front is a game: the key says that it is one. (Not while a clip the disk refused
        // waits, as the key was promised to it, nor while one is being written: this press is an impatient one.)
        if matches!(self.core.live.state, State::Ask(_))
            && self.flow.unsaved.is_empty()
            && self.flow.writing == 0
            && let Some(g) = self.flow.unknown.take()
        {
            return self.yes(g);
        }
        let game = self.core.live.game.clone();
        let saver = self.flow.engine.as_ref().map(|e| e.saver());
        let waiting = std::mem::take(&mut self.flow.unsaved);
        if saver.is_none() && waiting.is_empty() {
            // (what comes of the one being written is about to be said)
            if self.flow.writing == 0 {
                self.not_saved(NotSaved::Nothing);
            }
            return;
        }
        self.flow.writing += waiting.len() as u32 + saver.is_some() as u32;
        self.core.live.saving = true;
        let (secs, folder, when, stamp) = (self.core.set.length, self.core.set.save_dir(), When::now(), mp4::now());
        // (while it is paused no sound is on its way, and what is kept is forgotten as soon as the game comes back)
        let settle = if self.flow.paused { Duration::ZERO } else { engine::SETTLE };
        let grows = !self.flow.paused && self.flow.over.is_none();
        let (data, busy) = (self.core.dir.clone(), Busy::new());
        std::thread::spawn(move || {
            let _busy = busy;
            // (taken out of the memory first: writing the others may be long)
            let new = saver.map(|s| {
                // (the last sounds are still on their way)
                let since = Duration::from_nanos((clock::now() - at).max(0) as u64 * 100);
                std::thread::sleep(settle.saturating_sub(since));
                let mut clip = s.clip(secs, at);
                // (the game has just come: an instant shows nothing, so what comes next is in the clip too)
                let short = LEAST - clip.as_ref().map_or(0.0, |c| c.seconds());
                if grows && short > 0.0 {
                    std::thread::sleep(Duration::from_secs_f64(short));
                    let more = s.clip(secs, at + (short * clock::SECOND as f64) as i64);
                    clip = more.filter(|m| clip.as_ref().is_none_or(|c| m.seconds() > c.seconds())).or(clip);
                }
                clip.map(|clip| Box::new(Unsaved { clip, game, when, stamp }))
            });
            for u in waiting.into_iter().map(|u| Some(Box::new(u))).chain(new) {
                let r = u.as_ref().map_or(Err(NotSaved::Nothing), |u| store(&u.clip, &folder, &u.game, u.when, u.stamp));
                let back = u.filter(|_| matches!(r, Err(NotSaved::Full(_) | NotSaved::Disk(_))));
                if ENDS.load(Relaxed)
                    && let Ok(s) = &r
                    && s.elsewhere.is_some()
                {
                    library::one_more(&data, s.path.clone());
                }
                msg::post(Msg::Saved(r, back));
            }
        });
    }

    /// The app ends: the clips that are still in memory are tried once more ([`finish`] waits for them).
    pub fn last_try(&mut self) {
        ENDS.store(true, Relaxed);
        let waiting = std::mem::take(&mut self.flow.unsaved);
        if waiting.is_empty() {
            return;
        }
        let (folder, data, busy) = (self.core.set.save_dir(), self.core.dir.clone(), Busy::new());
        std::thread::spawn(move || {
            let _busy = busy;
            for u in &waiting {
                if let Ok(s) = store(&u.clip, &folder, &u.game, u.when, u.stamp)
                    && s.elsewhere.is_some()
                {
                    library::one_more(&data, s.path);
                }
            }
        });
    }

    /// This program is a game: it is kept from now on.
    fn yes(&mut self, g: Game) {
        self.core.set.rule(&g.exe, &g.name, true);
        self.core.save();
        // (not the sound of a saved clip: this press saved nothing. Where the words below are not seen, the other one says so)
        if self.core.set.chime && toast::exclusive() {
            chime::failed(self.core.set.volume);
        }
        let name = g.name.clone();
        self.flow.follow(g);
        self.start();
        self.rules();
        self.whisper(Kind::Info, &fill(tr("{} is a game"), &[&name]), tr("Its last moments are kept from now on."), 4.0);
    }

    /// The capture that shows that all works is over.
    fn tried(&mut self, r: Result<Saved, NotSaved>, cx: &mut Cx) {
        match r.map(|s| self.core.library.add(&s.path)) {
            // (the window may have been closed meanwhile)
            Ok(Some(id)) if sys::seen(self.core.win.hwnd) => {
                self.go(Where::Clip(id), cx);
                self.core.say(tr("All works: this is what a clip looks and sounds like."));
            }
            Ok(Some(_)) => {}
            Ok(None) => self.core.complain(tr("The new clip cannot be read.")),
            // (this one is not kept in memory: another trial makes another)
            Err(NotSaved::Full(d)) => self.core.complain(then(tr("The disk is full"), &fill(tr("Make room on {}, then try again."), &[&disk_of(&d)]))),
            Err(NotSaved::Disk(why)) => self.core.complain(then(tr("The clip could not be saved"), &why)),
            Err(e) => self.not_saved(e),
        }
    }

    /// A clip was written, or not. Whether nothing was said of it that another word must not hide.
    fn saved(&mut self, r: Result<Saved, NotSaved>) -> bool {
        let s = match r {
            Ok(s) => s,
            Err(e) => {
                self.not_saved(e);
                return false;
            }
        };
        self.core.live.last = self.core.library.add(&s.path);
        // (the game was told to give no picture, and nothing is seen in this clip: it is not said saved, or the person would go
        // on like that for a whole evening)
        let doubt = s.doubt.filter(|t| self.flow.said.contains(t));
        if self.core.set.chime {
            if doubt.is_some() { chime::failed(self.core.set.volume) } else { chime::saved(self.core.set.volume) }
        }
        if let Some(t) = doubt {
            let (title, words) = trouble(t);
            self.core.complain(then(title, words));
            self.whisper(Kind::Failed, title, words, 6.0);
            return false;
        }
        let title = format!("{} · {}", tr("Clip saved"), draw::clock(s.secs));
        if let Some(why) = &s.elsewhere {
            let words = match why {
                NotSaved::Full(_) => tr("The disk of the chosen folder is full: the clip is in Videos › Plume Replay."),
                _ => tr("The chosen folder cannot be reached: the clip is in Videos › Plume Replay."),
            };
            self.whisper(Kind::Info, &title, words, 5.0);
            self.core.complain(words);
            return false;
        }
        // (the window shows its card: a screen reader is told)
        plume_ui::access::say(self.core.win.hwnd, &title);
        if self.core.set.toast {
            self.whisper(Kind::Saved, &title, &s.game, 2.0);
        }
        true
    }

    fn not_saved(&mut self, e: NotSaved) {
        let (title, words) = match e {
            NotSaved::Nothing => (tr("Nothing to save"), tr("No game is being captured right now.").to_string()),
            NotSaved::Full(d) => (tr("The disk is full"), fill(tr("Make room on {} and press the key again: the clip is still in memory."), &[&disk_of(&d)])),
            NotSaved::Disk(why) => {
                let words = tr("Check the folder and press the key again: the clip is still in memory.");
                (tr("The clip could not be saved"), format!("{why} {words}"))
            }
            NotSaved::Trial(t) => {
                // (it is the screen that is tried: there is no game to change something in)
                let (a, b) = match t {
                    Trouble::NoPicture | Trouble::Black => {
                        (tr("Windows gives no picture of the screen"), tr("Update the driver of the graphics card, then try again."))
                    }
                    _ => trouble(t),
                };
                return self.core.complain(then(a, b));
            }
        };
        if self.core.set.chime {
            chime::failed(self.core.set.volume);
        }
        self.core.complain(then(title, &words));
        // (with a game, the window may well be open behind it)
        if self.core.set.toast || self.flow.game.is_some() || !sys::seen(self.core.win.hwnd) {
            self.whisper(Kind::Failed, title, &words, 4.0);
        }
    }

    /// A word over the game (over the main screen when there is none).
    pub fn whisper(&self, kind: Kind, title: &str, words: &str, secs: f32) {
        let on = match &self.flow.game {
            Some(g) if g.hwnd != 0 => sys::monitor_of(HWND(g.hwnd as _)),
            _ => windows::Win32::Graphics::Gdi::HMONITOR(engine::main_screen() as _),
        };
        toast::show(&self.core.gfx, &self.core.theme, on, kind, title, words, secs);
    }

    /// What just went wrong is said over the screen when the window, which says it, is not seen.
    pub fn aloud(&self) {
        if let Some(words) = self.core.trouble().filter(|_| !sys::seen(self.core.win.hwnd)) {
            self.whisper(Kind::Failed, "Plume Replay", words, 5.0);
        }
    }

    // ---- what is asked ----

    /// The command line of another launch (or of this one).
    pub fn asked(&mut self, args: &[String], cx: &mut Cx) {
        let has = |n: &str| args.iter().any(|a| a.trim().eq_ignore_ascii_case(n));
        match () {
            _ if has("--quit") => self.quit(cx),
            _ if has("--save") => self.key(clock::now()),
            _ if has("--pause") => self.core.ask(Do::On(false)),
            _ if has("--resume") => self.core.ask(Do::On(true)),
            _ if has("--settings") => self.show(Some(Where::Settings), cx),
            _ if has("--background") => {}
            _ => self.show(None, cx),
        }
    }

    /// What concerns the capture and the clips being made.
    pub fn go_on(&mut self, d: Do, cx: &mut Cx) {
        match d {
            Do::Save => self.key(clock::now()),
            Do::On(on) => {
                self.core.set.on = on;
                self.keep_settings();
                self.watch();
                if !on {
                    self.flow.game = None;
                    self.flow.unknown = None;
                    (self.flow.over, self.flow.away) = (None, None);
                    self.flow.desktop = false;
                    // (the clips a disk refused stay: the person asked for them, and was told that they wait)
                    self.flow.drop_engine();
                }
                self.tick(cx);
            }
            Do::Answer(yes) => {
                if let Some(g) = self.flow.unknown.take() {
                    if yes {
                        self.yes(g);
                    } else {
                        self.core.ask(Do::Rule { exe: g.exe, name: g.name, take: Some(false) });
                    }
                }
            }
            Do::Try => self.try_it(),
            Do::Part { id, part } => self.make(id, part, Make::Part, Then::Clip),
            Do::Trim { id, part } => self.make(id, part, Make::Part, Then::Place),
            Do::Copy { id, part: None } => ops::copy(&mut self.core, &[id]),
            Do::Copy { id, part } => self.make(id, part, Make::Part, Then::Copy),
            Do::Tall { id, part, at } => self.make(id, part, Make::Tall { at }, Then::Clip),
            Do::Small { id, part } => {
                let limit = self.core.set.small_mb as u64 * 1_000_000;
                match self.core.library.get(id) {
                    Some(c) if part.is_none() && c.size <= limit => ops::copy(&mut self.core, &[id]),
                    _ => self.make(id, part, Make::Under(limit), Then::Copy),
                }
            }
            Do::StopMaking => self.core.making = None,
            Do::Loud => self.core.live.loud = self.flow.loud(),
            _ => {}
        }
    }

    pub fn told(&mut self, m: Msg, cx: &mut Cx) {
        match m {
            Msg::Seen(s) => self.seen(s),
            Msg::Tell(run, t) => self.tell(run, t),
            Msg::Saved(r, back) => {
                self.flow.writing = self.flow.writing.saturating_sub(1);
                if let Some(u) = back {
                    self.flow.unsaved.push(*u);
                    let extra = self.flow.unsaved.len().saturating_sub(WAIT);
                    self.flow.unsaved.drain(..extra);
                }
                let plain = self.saved(r);
                self.look();
                // (a program that came meanwhile was not asked about)
                if plain {
                    self.wonder();
                }
            }
            Msg::Tried(r) => {
                self.core.live.trying = None;
                self.tried(r, cx);
            }
            Msg::Made(n, r) => self.made(n, r, cx),
            _ => {}
        }
        self.tick(cx);
    }

    // ---- files made from a clip ----

    /// Copies made to be pasted somewhere: kept two days, so that a paste that comes late still finds them.
    fn small_dir(&self) -> PathBuf {
        self.core.dir.join("copies")
    }

    /// Nothing is left of a clip that is no longer there, nor of a copy that had its two days: looked for each time the
    /// clips change, and once a day.
    pub fn sweep(&mut self) {
        let now = self.core.library.version();
        if self.flow.swept.is_some_and(|(v, at)| v == now && at.elapsed() < Duration::from_secs(24 * 3600)) {
            return;
        }
        let Some(clips) = self.core.library.marks() else { return };
        self.flow.swept = Some((now, Instant::now()));
        let (pictures, copies) = (self.core.dir.join("thumbs"), self.small_dir());
        std::thread::spawn(move || {
            crate::thumbs::only(&pictures, &clips);
            tidy(&copies);
        });
    }

    fn make(&mut self, id: u64, part: Option<(f64, f64)>, make: Make, then: Then) {
        let copy = then == Then::Copy;
        if self.core.making.is_some() {
            return self.core.complain(tr("Another clip is still being made."));
        }
        let Some(c) = self.core.library.get(id).cloned() else { return };
        // (and nothing is asked of a disk that no longer answers)
        if ops::file(&mut self.core, id).is_none() {
            return;
        }
        // The library can list a clip before it knows its duration.
        let (from, until) = part.unwrap_or((0.0, f64::INFINITY));
        let stem = c.path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let dir = if copy { self.small_dir() } else { c.path.parent().map(Path::to_path_buf).unwrap_or_default() };
        if copy {
            tidy(&dir);
        }
        let _ = std::fs::create_dir_all(&dir);
        let job = Job { file: c.path.clone(), from, until, make, to: files::free_path(&dir, &stem, "mp4"), title: c.title.clone() };
        self.flow.jobs += 1;
        let n = self.flow.jobs;
        self.core.making = Some(Making { id, work: Work::start(job, move |r| msg::post(Msg::Made(n, r))), then });
    }

    fn made(&mut self, n: u64, r: Result<PathBuf, Fail>, cx: &mut Cx) {
        if n != self.flow.jobs {
            return;
        }
        let Some(m) = self.core.making.take() else { return };
        match r {
            Ok(p) if m.then == Then::Place => self.trimmed(m.id, &p, cx),
            Ok(p) if m.then == Then::Copy => {
                let size = std::fs::metadata(&p).map_or(0, |m| m.len());
                if ops::copy_files(&self.core, &[p]) {
                    self.core.say(fill(tr("Copied, {}: paste it where you want."), &[&mb(size)]));
                } else {
                    self.core.complain(tr("Another program holds the clipboard: try again."));
                }
            }
            Ok(p) => match self.core.library.add(&p) {
                Some(id) => self.core.say_act(tr("Saved as a new clip."), tr("See it"), Do::Go(Where::Clip(id))),
                None => self.core.complain(tr("The new clip cannot be read.")),
            },
            Err(Fail::Stopped) => {}
            Err(f) => self.core.complain(match f {
                Fail::Read => tr("This clip cannot be read."),
                Fail::Encoder => tr("The graphics card refused to encode this clip."),
                Fail::TooLong => tr("Too long for that size: keep a shorter part."),
                _ => tr("The disk refused the new file. Is it full?"),
            }),
        }
    }

    /// The part takes the place of its clip. The page that shows the clip lets go of the file, then shows what is there now.
    fn trimmed(&mut self, id: u64, new: &Path, cx: &mut Cx) {
        let was = (self.at == Where::Clip(id)).then(|| self.clip.put_down(&mut self.core, cx));
        let now = ops::trim(&mut self.core, id, new);
        if let Some(was) = was {
            self.at = Where::Clip(now.unwrap_or(id));
            self.clip.come_back(now, was, &mut self.core, cx);
        }
    }

    // ---- does all work here? ----

    /// Five seconds of the screen the window is on, with its sound, saved as a clip and shown.
    fn try_it(&mut self) {
        if self.core.live.trying.is_some() {
            return;
        }
        self.core.live.trying = Some(Instant::now());
        plume_ui::access::say(self.core.win.hwnd, tr("Capturing five seconds of the screen"));
        let want = self.want(self.screen(sys::monitor_of(self.core.win.hwnd).0 as isize), None, 10);
        let (folder, name) = (self.core.set.save_dir(), tr("Trial"));
        // (the screen is being kept already, and some Windows give it only once: that capture is the one shown)
        let twice = self.flow.desktop || engine::grab::silent() || !engine::grab::without_border_here();
        // (and what it lacks, this clip lacks too)
        let lacks = self.flow.wrong.or(self.core.live.deaf);
        if let Some(saver) = self.flow.engine.as_ref().filter(|e| twice && e.alive()).map(|e| e.saver()) {
            std::thread::spawn(move || {
                let r = match (five(&saver), lacks) {
                    (Some(c), None) => store(&c, &folder, name, When::now(), mp4::now()),
                    (_, t) => Err(NotSaved::Trial(t.unwrap_or(Trouble::NoPicture))),
                };
                msg::post(Msg::Tried(r));
            });
            return;
        }
        std::thread::spawn(move || {
            let (tx, rx) = std::sync::mpsc::channel();
            let e = Engine::start(want, None, move |t| {
                let _ = tx.send(t);
            });
            let end = Instant::now() + Duration::from_secs(10);
            let mut wrong = None;
            let ready = loop {
                match rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
                    Ok(Tell::Ready { .. }) => break true,
                    Ok(Tell::Wrong(t, _)) => wrong = Some(t),
                    Ok(_) => {}
                    Err(_) => break false,
                }
                if wrong.is_some_and(|t| !matches!(t, Trouble::NoSound | Trouble::NoMic)) {
                    break false;
                }
            };
            let clip = if ready { five(&e.saver()) } else { None };
            // (a device may take longer to refuse than the picture to come)
            wrong = rx.try_iter().fold(wrong, |w, t| if let Tell::Wrong(t, _) = t { Some(t) } else { w });
            // (a sound that answers by now is not missing: its level is never 0. And that no picture comes matters more)
            if matches!(wrong, Some(Trouble::NoSound | Trouble::NoMic)) {
                let (s, dumb) = (&e.want.sound, |n: usize| ready && e.count().loud[n].load(Relaxed) == 0);
                let pc = s.pc != sound::Pc::Nothing;
                let mic = (s.mic.is_some() && dumb(pc as usize)).then_some(Trouble::NoMic);
                wrong = if pc && dumb(0) { Some(Trouble::NoSound) } else { mic };
            }
            // (pictures came, and the encoder gave none back: Windows' capture has nothing to do with it)
            if !ready && wrong.is_none() && e.count().kept.load(Relaxed) > 0 {
                wrong = Some(Trouble::NoEncoder);
            }
            let r = match (clip, wrong) {
                (Some(c), None) => store(&c, &folder, name, When::now(), mp4::now()),
                // (a sound that is missing is worth being said even when there is a clip)
                (_, w) => Err(NotSaved::Trial(w.unwrap_or(Trouble::NoPicture))),
            };
            if ready {
                drop(e);
                msg::post(Msg::Tried(r));
            } else {
                // (nothing came and nothing was said: Windows' capture does not answer. The next trial does without it)
                if wrong.is_none() {
                    engine::grab::ask_nothing();
                }
                // (said first: a capture that Windows or a driver holds may take minutes to end)
                msg::post(Msg::Tried(r));
                drop(e);
            }
        });
    }

    // ---- the icon near the clock ----

    pub fn tray_menu(&mut self) -> Vec<Line> {
        // (as things are now, not as they were a few seconds ago)
        self.look();
        let s = &self.core.set;
        let key = Hotkey::parse(&s.key_save).map(|k| format!("\t{}", k.label())).unwrap_or_default();
        let kept = matches!(self.core.live.state, State::Ready | State::Over | State::Away | State::Wrong(_)) && self.core.live.held > 0.0;
        // (or a clip the disk refused, still in memory)
        let can = kept || !self.flow.unsaved.is_empty();
        let save = fill(tr("Save a clip ({})"), &[&length_text(s.length)]);
        vec![
            Line { off: true, ..sys::line(100, self.state_words()) },
            sys::line(0, ""),
            Line { off: !can, ..sys::line(1, format!("{save}{key}")) },
            // (it may be gone since, or in the folder chosen before)
            Line { off: self.core.live.last.and_then(|id| self.core.library.get(id)).is_none(), ..sys::line(2, tr("Copy the last clip")) },
            Line { ticked: s.on, ..sys::line(3, tr("Keep the last moments of games")) },
            sys::line(0, ""),
            sys::line(4, tr("Open Plume Replay")),
            sys::line(5, tr("Folder of the clips")),
            sys::line(6, tr("Settings")),
            sys::line(0, ""),
            sys::line(7, tr("Quit")),
        ]
    }

    pub fn tray_chosen(&mut self, n: u32, cx: &mut Cx) {
        match n {
            1 => self.core.ask(Do::Save),
            2 => {
                if let Some(id) = self.core.live.last {
                    ops::copy(&mut self.core, &[id]);
                    self.aloud();
                }
            }
            3 => self.core.ask(Do::On(!self.core.set.on)),
            4 => self.show(None, cx),
            5 => self.core.ask(Do::OpenFolder),
            6 => self.show(Some(Where::Settings), cx),
            7 => self.quit(cx),
            _ => {}
        }
    }
}

/// The five seconds that come.
fn five(s: &engine::Saver) -> Option<Clip> {
    std::thread::sleep(Duration::from_millis(5200));
    let at = clock::now();
    std::thread::sleep(engine::SETTLE);
    s.clip(5, at)
}

/// Clips being written, by threads that must not be cut short.
static WRITING: AtomicU32 = AtomicU32::new(0);
/// The app ends: its window hears no more of them, and a clip written elsewhere than in the chosen folder is noted at once.
static ENDS: AtomicBool = AtomicBool::new(false);

struct Busy;

impl Busy {
    fn new() -> Busy {
        WRITING.fetch_add(1, Relaxed);
        Busy
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        WRITING.fetch_sub(1, Relaxed);
    }
}

/// Before the program ends: the clips being written are finished, for at most that long.
pub fn finish(most: Duration) {
    let since = Instant::now();
    while WRITING.load(Relaxed) > 0 && since.elapsed() < most {
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The disk of a folder, as it is shown: "D:".
fn disk_of(dir: &Path) -> String {
    dir.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default()
}

/// What Windows says of a refusal, without its number: "Access is denied."
fn reason(e: &std::io::Error) -> String {
    let s = e.to_string();
    s.split(" (os error").next().unwrap_or_default().into()
}

/// Writes a clip in the folder of its game; in the usual folder when that one cannot be reached (a disk unplugged):
/// what just happened is worth more than where it goes.
fn store(clip: &Clip, folder: &Path, game: &str, when: When, stamp: u32) -> Result<Saved, NotSaved> {
    // (tests: a disk that takes its time)
    #[cfg(feature = "test-hook")]
    if let Some(s) = std::env::var("PLUME_REPLAY_SLOW").ok().and_then(|s| s.parse().ok()) {
        std::thread::sleep(Duration::from_secs(s));
    }
    let game = if game.is_empty() { tr("Game") } else { game };
    let write = |folder: &Path| -> Result<PathBuf, NotSaved> {
        let dir = folder.join(files::safe(game));
        std::fs::create_dir_all(&dir).map_err(|e| NotSaved::Disk(reason(&e)))?;
        if files::free_space(&dir).is_some_and(|n| n < clip.bytes() + ROOM) {
            return Err(NotSaved::Full(dir));
        }
        let path = files::free_path(&dir, &files::name_for(game, when), "mp4");
        match clip.write(&path, game, stamp) {
            Ok(_) => Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::StorageFull => Err(NotSaved::Full(dir)),
            Err(e) => Err(NotSaved::Disk(reason(&e))),
        }
    };
    let saved = |path, elsewhere| Saved { path, game: game.into(), secs: clip.seconds(), elsewhere, doubt: clip.doubt() };
    match write(folder) {
        Ok(p) => Ok(saved(p, None)),
        Err(e) => {
            let usual = files::default_folder();
            if usual == folder {
                return Err(e);
            }
            match write(&usual) {
                Ok(p) => Ok(saved(p, Some(e))),
                Err(_) => Err(e),
            }
        }
    }
}

/// Copies older than two days go (only what `Do::Small` made there, and what is left of one that was interrupted).
fn tidy(dir: &Path) {
    let old = |m: std::fs::Metadata| m.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|d| d > Duration::from_secs(2 * 24 * 3600));
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if f.path().extension().is_some_and(|e| e == "mp4" || e == &files::UNDONE[1..]) && f.metadata().is_ok_and(old) {
            let _ = std::fs::remove_file(f.path());
        }
    }
}

/// What the tests look at.
#[cfg(feature = "test-hook")]
impl App {
    pub fn play(&mut self, s: Seen) {
        self.seen(s);
    }

    pub fn capture_says(&mut self, t: Tell) {
        self.tell(self.flow.run, t);
    }

    pub fn flow_state(&self) -> serde_json::Value {
        let l = &self.core.live;
        serde_json::json!({
            "state": format!("{:?}", l.state), "words": self.state_words(), "game": l.game, "held": l.held, "bytes": l.bytes, "size": [l.size.0, l.size.1],
            "encoder": l.encoder, "deaf": l.deaf.map(|t| format!("{t:?}")), "key": format!("{:?}", l.key), "last": l.last, "saving": l.saving,
            "takes": self.flow.keys.on(),
            "trying": l.trying.is_some(), "engine": self.flow.engine.is_some(), "paused": self.flow.paused,
            "tray": self.flow.tray.now().map(|(l, t)| format!("{l:?} {t}")),
            "cost": l.cost.map(|c| serde_json::json!({ "cpu": c.cpu, "gpu": c.gpu, "encode": c.encode, "memory": c.memory })),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_and_their_memory() {
        crate::i18n::set("en");
        assert_eq!([15, 60, 90, 300].map(length_text), ["15 s", "1 min", "90 s", "5 min"]);
        let s = crate::settings::Settings::default();
        let m = memory_for(&s, 60);
        assert!((100_000_000..200_000_000).contains(&m), "{m}");
        assert!(memory_for(&s, 120) == 2 * m);
        assert!(memory_for(&crate::settings::Settings { sharp: "light".into(), ..s.clone() }, 60) < m);
    }

    #[test]
    fn old_copies_go_and_nothing_else() {
        let d = std::env::temp_dir().join(format!("plume-replay-test-tidy-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for n in ["new.mp4", "old.mp4", "old.txt", "old 2.mp4.plume-tmp"] {
            let f = std::fs::File::create(d.join(n)).unwrap();
            if n.starts_with("old") {
                f.set_modified(std::time::SystemTime::now() - Duration::from_secs(3 * 24 * 3600)).unwrap();
            }
        }
        tidy(&d);
        assert_eq!(["new.mp4", "old.mp4", "old.txt", "old 2.mp4.plume-tmp"].map(|n| d.join(n).exists()), [true, false, true, false]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
