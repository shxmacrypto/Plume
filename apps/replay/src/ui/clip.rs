//! One clip, the whole window for it: it is watched, its good seconds are kept, and it is taken away. The file is only
//! read: a part takes its place when that is asked (`Act::Trim`), and the whole clip is then in the Recycle Bin. What does not draw (the ends of the part, the keys, the words) is in [`cut`].

mod cut;

use super::{
    Core, Do, Making, Page, Pick, Then, Where,
    kit::{Board, Did, Menu, Menued, item},
};
use crate::{
    draw::ic,
    export::{self, Make},
    files::{self, When},
    i18n::{self, fill, tr},
    library::{Clip, Refused},
    mp4read::{self, Facts},
    msg::{self, Msg},
    ops, sys,
    video::Player,
};
use cut::{Act, Cut, tenths, x_of};
use plume_ui::{
    Align, Btn, Button, Canvas, Color, Cursor, Cx, Event, Font, PaintCx, Pt, Rect, Role, Theme, Tone, Window, awake,
    edit::EditStyle,
    icons::{self, Icon, Part as Line},
    parts::{BTN_H, CAPTION_W, CARD_R, ink_on, key_of},
    pt, rect,
};
use std::{
    path::Path,
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{POINT, RECT},
    UI::Input::KeyboardAndMouse::GetDoubleClickTime,
    UI::WindowsAndMessaging::{
        GA_ROOT, GWL_STYLE, GetAncestor, GetWindowLongPtrW, GetWindowPlacement, GetWindowRect, HWND_TOP, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPlacement, SetWindowPos, ShowCursor, WINDOWPLACEMENT, WS_MAXIMIZE,
        WS_OVERLAPPEDWINDOW, WS_POPUP, WS_VISIBLE, WindowFromPoint,
    },
};

/// What is under the pointer.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Btn(Act),
    Title,
    /// The picture.
    Stage,
    /// The line of the clip, and the two ends of the part.
    Line,
    Start,
    End,
    Volume,
    /// The tall frame for phones.
    Tall,
}

/// What the pointer holds. The number: from its point to the edge it moves.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Drag {
    Line,
    Start(f32),
    End(f32),
    Volume,
    Tall(f32),
}

/// The window before it filled the screen.
struct Before {
    style: isize,
    place: WINDOWPLACEMENT,
}

/// How a clip was left: the window put away in the taskbar comes back to it.
pub struct Left {
    id: u64,
    at: f64,
    part: Option<(f64, f64)>,
}

type Slot = Arc<OnceLock<Option<Facts>>>;

pub struct ClipPage {
    board: Board<Hit>,
    menu: Option<Menu<Act>>,
    id: u64,
    player: Option<Player>,
    /// Once the player is ready: where it goes, and whether it plays.
    wish: Option<(f64, bool)>,
    /// What the file says, read by a thread.
    facts: Slot,
    learnt: bool,
    cut: Cut,
    drag: Option<Drag>,
    /// It played before something was taken.
    was: bool,
    /// Where it was sent, and since when: the line goes there at once, the player a little later.
    aim: Option<(f64, Instant)>,
    /// The player only glanced at it: the very picture is still to come.
    rough: bool,
    /// Over and over. None: as it is best (the part when there is one).
    again: Option<bool>,
    /// It played at the last image.
    moved: bool,
    /// The large sign on the picture: it stopped, and nobody is looking for a precise picture.
    sign: bool,
    mute: bool,
    /// The volume was changed and is not saved yet.
    loud: bool,
    /// The second press of a double click is over: its release is not one more click.
    twice: bool,
    /// When this clip came, or filled the screen: what is under the pointer is new.
    came: Instant,
    naming: bool,
    /// The frame for phones, where it is (0 left, 1 right).
    phones: Option<f32>,
    /// What was last asked, and for which clip: the words of the progress.
    asked: Option<(u64, Act)>,
    full: Option<Before>,
    /// Another clip comes next: the screen stays filled.
    stay: bool,
    /// Full screen: the controls and the pointer are shown, since when.
    awake: bool,
    woke: Instant,
    /// While it goes round: when the window was last known to be seen.
    looked: Instant,
    pointer: Pt,
    hidden: bool,
    /// The clip is no longer there, and it was said.
    gone: bool,
    left: Option<Left>,
    screen: Option<awake::Awake>,
    /// Where they were drawn: the clip's time from one end to the other, the picture, the name.
    line: Rect,
    video: Rect,
    title: Rect,
    /// Where the text field over the name was put.
    typed: Rect,
    /// What the controls take at the bottom of the window.
    foot: f32,
}

impl Default for ClipPage {
    fn default() -> Self {
        ClipPage {
            board: Board::default(),
            menu: None,
            id: 0,
            player: None,
            wish: None,
            facts: Slot::default(),
            learnt: false,
            cut: Cut::default(),
            drag: None,
            was: false,
            aim: None,
            rough: false,
            again: None,
            moved: false,
            sign: false,
            mute: false,
            loud: false,
            twice: false,
            came: Instant::now(),
            naming: false,
            phones: None,
            asked: None,
            full: None,
            stay: false,
            awake: true,
            woke: Instant::now(),
            looked: Instant::now(),
            pointer: pt(-1.0, -1.0),
            hidden: false,
            gone: false,
            left: None,
            screen: None,
            line: Rect::default(),
            video: Rect::default(),
            title: Rect::default(),
            typed: Rect::default(),
            foot: 0.0,
        }
    }
}

/// Timers: the very picture once the pointer rests; the controls of the full screen go; a file is being made.
const SETTLE: usize = 701;
const QUIET: usize = 702;
const MAKING: usize = 703;
const SETTLED: Duration = Duration::from_millis(120);
const QUIETED: Duration = Duration::from_millis(2000);

const BLACK: Color = Color::hex(0x000000);
const WHITE: Color = Color::hex(0xffffff);

/// The margins of the page, and how wide the controls may become over a film that fills the screen.
const PAD: f32 = 20.0;
const WIDE: f32 = 1480.0;
const HEAD: f32 = 46.0;
/// The two handles, and what can be pressed of them.
const GRIP: f32 = 14.0;
const GRAB: f32 = 24.0;

const CHEVRON_UP: Icon = Icon { name: "replay_CHEVRON_UP", vb: 16.0, parts: &[Line::P("m4 10 4-4 4 4")] };
/// The triangle alone, filled.
const SIGN: Icon = Icon { name: "replay_SIGN", vb: 16.0, parts: &[Line::P("M5.2 3.6v8.8a.6.6 0 0 0 .9.5l7-4.4a.6.6 0 0 0 0-1l-7-4.4a.6.6 0 0 0-.9.5z")] };
/// One picture further, one back.
const STEP: Icon = Icon { name: "replay_STEP", vb: 16.0, parts: &[Line::P("M4.8 3.5v9M8.6 4.6 12 8l-3.4 3.4")] };
const STEP_BACK: Icon = Icon { name: "replay_STEP_BACK", vb: 16.0, parts: &[Line::P("M11.2 3.5v9M7.4 4.6 4 8l3.4 3.4")] };
const FULL_OFF: Icon = Icon { name: "replay_FULL_OFF", vb: 16.0, parts: &[Line::P("M13.2 6.4H9.6V2.8M2.8 9.6h3.6v3.6M9.8 6.2 13 3M6.2 9.8 3 13")] };

/// A whole picture every so many seconds, until the file is read (tests: PLUME_REPLAY_WHOLE).
fn every() -> f64 {
    #[cfg(feature = "test-hook")]
    if let Some(v) = std::env::var("PLUME_REPLAY_WHOLE").ok().and_then(|v| v.parse().ok()) {
        return v;
    }
    1.0
}

impl ClipPage {
    // ---- the clip ----

    fn open(&mut self, clip: &Clip, core: &Core, at: f64, play: bool) {
        let mut p = Player::open(&clip.path, || msg::post(Msg::Wake));
        p.volume(self.volume(core));
        self.player = Some(p);
        self.wish = Some((at, play));
        self.aim = Some((at, Instant::now()));
        self.sign = !play;
        self.moved = false;
    }

    /// Reads what the file says, without anything waiting for it.
    fn read(&mut self, path: &Path) {
        self.facts = Slot::default();
        self.learnt = false;
        let (slot, path) = (self.facts.clone(), path.to_path_buf());
        let _ = std::thread::Builder::new().name("clip facts".into()).spawn(move || {
            let _ = slot.set(mp4read::facts(&path));
            msg::post(Msg::Wake);
        });
    }

    /// What the thread read, once. (A clip the list knows nothing of has the length its player says.)
    fn learn(&mut self) {
        if !self.learnt
            && let Some(f) = self.facts.get()
        {
            self.learnt = true;
            if let Some(f) = f {
                self.cut.learn(f);
                self.between();
            }
        }
        if self.cut.secs <= 0.0
            && let Some(s) = self.player.as_ref().map(|p| p.secs()).filter(|s| *s > 0.0)
        {
            self.cut = Cut::new(s, every());
        }
    }

    fn playing(&self) -> bool {
        self.wish.map_or_else(|| self.player.as_ref().is_some_and(|p| p.playing()), |w| w.1)
    }

    fn broken(&self) -> bool {
        self.player.as_ref().is_some_and(|p| p.failed())
    }

    /// Where the player is: where it was sent, until it is there.
    fn at(&self) -> f64 {
        let at = self.player.as_ref().map_or(0.0, |p| p.at());
        let at = match self.aim {
            Some((t, _)) if self.drag.is_some() || !self.playing() => t,
            Some((t, since)) => {
                let past = since.elapsed().as_secs_f64();
                if past < 0.6 && (at - t - past).abs() > 0.2 { t } else { at }
            }
            None => at,
        };
        at.clamp(0.0, self.cut.secs.max(0.0))
    }

    /// Goes to a moment. `quick`: something is held (a handle, a key), the very picture comes when it rests.
    fn to(&mut self, t: f64, quick: bool, cx: &mut Cx) {
        let t = t.clamp(0.0, (self.cut.secs - self.cut.picture()).max(0.0));
        self.aim = Some((t, Instant::now()));
        self.sign = false;
        self.rough = false;
        match (&mut self.wish, &mut self.player) {
            (Some(w), _) => w.0 = t,
            (None, Some(p)) if quick => {
                p.glance(t);
                self.rough = true;
            }
            (None, Some(p)) => p.seek(t),
            _ => {}
        }
        cx.timer(SETTLE, self.rough.then_some(SETTLED.as_millis() as u32));
        cx.repaint();
    }

    /// What was only glanced at has rested long enough: the very picture. True: it was asked.
    fn settle(&mut self) -> bool {
        match (self.aim, &mut self.player) {
            (Some((t, since)), Some(p)) if self.rough && self.wish.is_none() && since.elapsed() >= SETTLED => {
                self.rough = false;
                p.seek(t);
                true
            }
            _ => false,
        }
    }

    fn play(&mut self, on: bool, cx: &mut Cx) {
        if on {
            let (at, end) = (self.at(), self.cut.secs - 1.5 * self.cut.picture());
            match self.cut.kept().filter(|_| self.looped()) {
                Some((from, until)) if at < from - 0.01 || at >= until - 1.5 * self.cut.picture() => self.to(from, false, cx),
                None if at >= end => self.to(0.0, false, cx),
                _ => {}
            }
        }
        match (&mut self.wish, &mut self.player) {
            (Some(w), _) => w.1 = on,
            (None, Some(p)) if on => p.play(),
            (None, Some(p)) => {
                p.pause();
                self.aim = None;
            }
            _ => {}
        }
        if !on {
            // (a window put away is not drawn again: the screen may go dark from now on)
            self.screen = None;
        }
        self.sign = !on;
        // (stopped by hand: not the end of the clip)
        self.moved = false;
        cx.repaint();
    }

    /// Something is taken: the picture follows it, and stands still.
    fn hold(&mut self, d: Drag, cx: &mut Cx) {
        self.was = self.playing();
        if self.was && !matches!(d, Drag::Volume | Drag::Tall(_)) {
            self.play(false, cx);
            self.sign = false;
        }
        self.drag = Some(d);
    }

    fn looped(&self) -> bool {
        self.again.unwrap_or(self.cut.kept().is_some())
    }

    /// The player is told what it goes over.
    fn between(&mut self) {
        let part = self.looped().then_some((self.cut.from, self.cut.until)).filter(|p| p.1 > p.0);
        if let Some(p) = &mut self.player {
            p.between(part);
        }
    }

    fn volume(&self, core: &Core) -> u32 {
        if self.mute { 0 } else { core.set.player }
    }

    fn set_volume(&mut self, v: i32, core: &mut Core, cx: &mut Cx) {
        core.set.player = v.clamp(0, 100) as u32;
        self.mute = false;
        self.loud = true;
        if let Some(p) = &mut self.player {
            p.volume(core.set.player);
        }
        cx.repaint();
    }

    fn save_volume(&mut self, core: &Core) {
        if std::mem::take(&mut self.loud) {
            core.save();
        }
    }

    // ---- what is asked ----

    /// The part as it is weighs less than the limit of the settings.
    fn fits(&self, clip: &Clip, core: &Core) -> bool {
        let limit = core.set.small_mb as u64 * 1_000_000;
        clip.size > 0
            && match self.cut.kept() {
                None => clip.size <= limit,
                // (it is a guess: close to the limit, it is made to fit)
                Some(_) => self.weight(clip) as f64 <= limit as f64 * 0.96,
            }
    }

    /// The bytes of the part, about.
    fn weight(&self, clip: &Clip) -> u64 {
        match self.cut.kept() {
            None => clip.size,
            Some((a, b)) => match self.facts.get() {
                Some(Some(f)) => export::guess(f, clip.size, a, b, Make::Part),
                _ => export::guess(&Facts { secs: self.cut.secs, fps: self.cut.fps, ..Default::default() }, clip.size, a, b, Make::Part),
            },
        }
    }

    /// A file is asked of the app: its progress is shown from now on.
    fn make(&mut self, act: Act, d: Do, core: &mut Core, cx: &mut Cx) {
        self.asked = Some((self.id, act));
        // (what was said of the one before would hide how far this one is)
        core.said = None;
        core.ask(d);
        cx.timer(MAKING, Some(200));
    }

    fn act(&mut self, act: Act, held: bool, core: &mut Core, cx: &mut Cx) {
        let Some(clip) = core.library.get(self.id).cloned() else { return };
        let (id, part) = (self.id, self.cut.kept());
        let busy = core.making.is_some();
        if self.broken() && !matches!(act, Act::Back | Act::Bin | Act::Folder | Act::Outside | Act::Other(_) | Act::Star | Act::Name) {
            return;
        }
        match act {
            Act::Play => self.play(!self.playing(), cx),
            Act::Step(by) => {
                if self.playing() {
                    self.play(false, cx);
                }
                self.sign = false;
                if self.wish.is_none()
                    && let Some(p) = &mut self.player
                {
                    // (a picture asked while the player is on its way to another one: from where it goes)
                    match self.aim.take() {
                        Some((t, since)) if since.elapsed() < Duration::from_millis(400) => {
                            let t = t + by as f64 * self.cut.picture();
                            self.to(t, false, cx);
                        }
                        _ => p.step(by),
                    }
                }
            }
            Act::Skip(by) => {
                let mut t = self.at() + by as f64;
                if self.playing()
                    && self.looped()
                    && let Some((a, b)) = part
                {
                    t = t.clamp(a, (b - 0.1).max(a));
                }
                self.to(t, held, cx);
            }
            Act::First | Act::Last => {
                let (at, (a, _)) = (self.at(), part.unwrap_or((0.0, self.cut.secs)));
                if act == Act::First {
                    // (the part first, then the clip)
                    self.to(if at > a + 0.02 { a } else { 0.0 }, false, cx);
                } else {
                    if self.playing() {
                        self.play(false, cx);
                    }
                    self.to(if at < self.cut.last() - 0.02 { self.cut.last() } else { self.cut.secs }, false, cx);
                }
            }
            // (muted: louder brings back the volume there was)
            Act::Louder(by) if self.mute && by < 0 => {}
            Act::Louder(by) => self.set_volume(core.set.player as i32 + if self.mute { 0 } else { by }, core, cx),
            Act::Mute => {
                self.mute = !self.mute && core.set.player > 0;
                if core.set.player == 0 {
                    self.set_volume(50, core, cx);
                }
                let v = self.volume(core);
                if let Some(p) = &mut self.player {
                    p.volume(v);
                }
            }
            Act::Loop => {
                self.again = Some(!self.looped());
                self.between();
            }
            Act::Full if self.phones.is_none() => {
                self.fill(self.full.is_none(), cx);
                self.came = Instant::now();
            }
            Act::StartHere | Act::EndHere if self.phones.is_none() => {
                let at = self.at();
                if act == Act::StartHere {
                    self.cut.start_here(at)
                } else {
                    self.cut.end_here(at)
                }
                self.between();
            }
            Act::Copy if part.is_none() => core.ask(Do::Copy { id, part }),
            Act::Picture => {
                if let Some(at) = self.player.as_ref().and_then(|p| p.shown()) {
                    ops::picture(core, id, at);
                }
            }
            Act::Copy if !busy => self.make(act, Do::Copy { id, part }, core, cx),
            Act::Small if !busy && !self.fits(&clip, core) => self.make(act, Do::Small { id, part }, core, cx),
            Act::Keep if !busy && part.is_some() && self.full.is_none() => self.make(act, Do::Part { id, part }, core, cx),
            Act::Trim if !busy && part.is_some() && self.full.is_none() => self.make(act, Do::Trim { id, part }, core, cx),
            Act::Phones if !busy && self.player.as_ref().is_some_and(|p| cut::wide(p.size())) => {
                self.phones = Some(0.5);
                core.said = None;
            }
            Act::Slide(by) => {
                if let Some(at) = &mut self.phones {
                    *at = (*at + by as f32 / 100.0).clamp(0.0, 1.0);
                }
            }
            Act::PhonesSave if !busy => {
                if let Some(at) = self.phones.take() {
                    self.make(act, Do::Tall { id, part, at }, core, cx);
                }
            }
            Act::Cancel => self.phones = None,
            Act::Stop => core.ask(Do::StopMaking),
            Act::More => {
                let r = self.board.rect_of(&Hit::Btn(Act::More)).unwrap_or_default();
                self.open_menu(pt(r.x, r.y - 6.0), cx.window.ring().is_some());
            }
            Act::Folder => ops::reveal(core, id),
            Act::Outside | Act::PlumeCut => {
                // (the same sound twice would be heard)
                self.play(false, cx);
                if act == Act::Outside { ops::open_outside(core, id) } else { ops::open_in_cut(core, id) }
            }
            Act::Star => core.library.star(id, !clip.star),
            Act::Name => self.name(&clip, core, cx),
            Act::Bin => self.bin(&clip, core),
            Act::Other(by) => {
                if let Some(id) = beside(core, id, by) {
                    self.stay = true;
                    core.ask(Do::Go(Where::Clip(id)));
                }
            }
            Act::Back if self.phones.is_some() => self.phones = None,
            Act::Back if self.full.is_some() => self.fill(false, cx),
            Act::Back => core.ask(Do::Go(Where::Clips)),
            _ => {}
        }
        cx.repaint();
    }

    fn open_menu(&mut self, at: Pt, keyed: bool) {
        let shown = self.player.as_ref().is_some_and(|p| p.shown().is_some());
        let mut l = vec![
            Some(item(Some(&ic::PICTURE), tr("Copy this frame"), Act::Picture).keys("Ctrl+Shift+C").off(!shown)),
            None,
            Some(item(Some(&icons::FOLDER), tr("Show in folder"), Act::Folder)),
            Some(item(Some(&ic::OPEN), tr("Open with another program"), Act::Outside)),
        ];
        if ops::cut_is_there() {
            l.push(Some(item(Some(&ic::SCISSORS), tr("Open in Plume Cut"), Act::PlumeCut)));
        }
        self.menu = Some(Menu::new(at, l).keyed(keyed));
    }

    /// To the Recycle Bin; then the next clip is shown, else the one before, else the library.
    fn bin(&mut self, clip: &Clip, core: &mut Core) {
        let next = beside(core, clip.id, 1).or_else(|| beside(core, clip.id, -1));
        let at = self.at();
        // (the file is let go first)
        self.player = None;
        ops::bin(core, &[clip.id]);
        match core.library.get(clip.id).cloned() {
            // (it stayed: why was said)
            Some(c) => self.open(&c, core, at, false),
            None => {
                self.gone = true;
                self.stay = next.is_some();
                core.ask(Do::Go(next.map_or(Where::Clips, Where::Clip)));
            }
        }
    }

    /// Its file is about to be replaced: nothing here holds it any more. How it was, and whether it played.
    pub fn put_down(&mut self, core: &mut Core, cx: &mut Cx) -> (Left, bool) {
        let was = Left { id: self.id, at: self.at(), part: self.cut.kept() };
        let on = self.playing() && sys::seen(core.win.hwnd);
        // (the screen stays filled)
        self.stay = true;
        self.leave(core, cx);
        (was, on)
    }

    /// `now`: the clip that took its place, from its beginning. None: it is still there, and it is shown as it was.
    pub fn come_back(&mut self, now: Option<u64>, (was, on): (Left, bool), core: &mut Core, cx: &mut Cx) {
        let id = now.unwrap_or(was.id);
        self.left = if now.is_none() { Some(was) } else { (!on).then_some(Left { id, at: 0.0, part: None }) };
        self.enter(Where::Clip(id), core, cx);
    }

    // ---- its name ----

    fn name(&mut self, clip: &Clip, core: &Core, cx: &mut Cx) {
        if self.full.is_some() || self.naming {
            return;
        }
        self.naming = true;
        let t = &core.theme;
        let all = clip.title.encode_utf16().count();
        let style =
            EditStyle { fg: t.t1, bg: t.fill.over(t.bg), size: 15.0, select: Some((0, all)), placeholder: String::new(), password: false, multiline: false };
        self.typed = field(self.title).inset_xy(10.0, 0.0);
        cx.window.edit_show(self.typed, &clip.title, &style);
    }

    /// The name typed is the clip's from now on. A name that is refused: why is said, and the field stays (`leave`: it
    /// goes in any case).
    fn named(&mut self, core: &mut Core, leave: bool) {
        if !self.naming {
            return;
        }
        let new = core.win.edit_text().unwrap_or_default().trim().to_string();
        if new.is_empty() && !leave {
            return core.complain(tr("Give the clip a name."));
        }
        let done = match core.library.get(self.id).map(|c| c.title.clone()) {
            Some(old) if old != new && !new.is_empty() => {
                // (a file that is being read cannot change its name)
                let (at, play) = (self.at(), self.playing());
                let had = self.player.take().is_some();
                let r = core.library.rename(self.id, &new);
                if had && let Some(c) = core.library.get(self.id).cloned() {
                    self.open(&c, core, at, play);
                    self.between();
                }
                if let Err(e) = r {
                    core.complain(match e {
                        Refused::Empty => tr("Give the clip a name."),
                        Refused::Taken => tr("Another clip already has this name."),
                        Refused::Busy => tr("This clip cannot be renamed now: another program is using it."),
                        Refused::Gone => tr("This clip is no longer there."),
                    });
                }
                r.is_ok()
            }
            _ => true,
        };
        if done {
            settled(core);
        }
        if done || leave {
            self.naming = false;
            core.win.edit_hide();
        }
        core.win.repaint();
    }

    // ---- the whole screen ----

    fn fill(&mut self, on: bool, cx: &mut Cx) {
        fill_screen(cx.window, &mut self.full, on);
        self.wake(cx);
        if !on {
            cx.timer(QUIET, None);
        }
        cx.repaint();
    }

    /// Full screen: the controls and the pointer show, for two seconds.
    fn wake(&mut self, cx: &mut Cx) {
        self.woke = Instant::now();
        self.show_pointer(true);
        if !std::mem::replace(&mut self.awake, true) {
            cx.repaint();
        }
        if self.full.is_some() {
            cx.timer(QUIET, Some(QUIETED.as_millis() as u32 / 4));
        }
    }

    /// Nothing moved for long enough, and the pointer is not on a control: they go. True: they just went.
    fn rest(&mut self) -> bool {
        // (what is there now: the page changed under a pointer that did not move)
        let on_control = self.board.hover.is_some() && self.board.at(self.pointer).is_some_and(|h| *h != Hit::Stage);
        if self.full.is_none() || !self.awake || on_control || self.drag.is_some() || self.menu.is_some() || self.woke.elapsed() < QUIETED {
            return false;
        }
        self.awake = false;
        self.show_pointer(false);
        true
    }

    fn show_pointer(&mut self, on: bool) {
        if self.hidden == on {
            self.hidden = !on;
            // (Windows counts: once each way)
            unsafe { ShowCursor(on) };
        }
    }

    // ---- the pointer ----

    fn mouse(&mut self, ev: &Event, core: &mut Core, cx: &mut Cx) {
        // (the end of a double click on a card, on "Delete" or on "Full screen" is not for what came in its place)
        if let Event::MouseDown { p, clicks, button: Button::Left, .. } = ev
            && self.came.elapsed().as_millis() < unsafe { GetDoubleClickTime() }.into()
            && match self.board.at(*p) {
                Some(Hit::Btn(Act::Bin)) => true,
                Some(Hit::Btn(Act::Other(_))) => false,
                _ => *clicks == 2,
            }
        {
            return;
        }
        // (a second press that comes fast is only a double click where that means something: elsewhere it holds too)
        let again = match ev {
            Event::MouseDown { p, button, clicks: 2, mods } if self.holds(*p) => Some(Event::MouseDown { p: *p, button: *button, clicks: 1, mods: *mods }),
            _ => None,
        };
        let ev = again.as_ref().unwrap_or(ev);
        if let Event::MouseMove { p, .. } = ev {
            // (Windows also says that the pointer moved when it did not)
            if *p != self.pointer {
                self.pointer = *p;
                if self.full.is_some() {
                    self.wake(cx);
                }
            }
            if self.drag.is_some() {
                return self.pull(*p, core, cx);
            }
        }
        if let Event::MouseDown { p, button, .. } = ev {
            self.twice = false;
            if *button == Button::Back {
                return core.ask(Do::Go(Where::Clips));
            }
            // a click elsewhere keeps the name, and does nothing else
            if self.naming {
                return self.named(core, true);
            }
            if *button == Button::Left && self.nudged(*p, cx) {
                return;
            }
        }
        if let (Event::MouseUp { button: Button::Left, .. }, Some(d)) = (ev, self.drag) {
            self.board.mouse(ev, cx);
            return self.let_go(d, core, cx);
        }
        match self.board.mouse(ev, cx) {
            Did::Press(h, p) => match h {
                Hit::Line if self.cut.secs > 0.0 => {
                    self.hold(Drag::Line, cx);
                    self.pull(p, core, cx);
                }
                Hit::Start => self.hold(Drag::Start(p.x - x_of(self.line, self.cut.secs, self.cut.from)), cx),
                Hit::End => self.hold(Drag::End(p.x - x_of(self.line, self.cut.secs, self.cut.until)), cx),
                Hit::Tall => self.hold(Drag::Tall(p.x - cut::frame(self.video, self.phones.unwrap_or(0.5)).x), cx),
                Hit::Volume => {
                    self.hold(Drag::Volume, cx);
                    self.pull(p, core, cx);
                }
                _ => {}
            },
            Did::Click(h, n) => {
                if n == 2 {
                    self.twice = true;
                } else if std::mem::take(&mut self.twice) {
                    return;
                }
                match (h, n) {
                    (Hit::Btn(a), _) => self.act(a, false, core, cx),
                    (Hit::Title, 1) => self.act(Act::Name, false, core, cx),
                    (Hit::Stage, 1) if self.phones.is_none() => self.act(Act::Play, false, core, cx),
                    (Hit::Stage, 2) if self.phones.is_none() => {
                        // (its first click had stopped the clip, or started it)
                        self.play(!self.playing(), cx);
                        self.act(Act::Full, false, core, cx);
                    }
                    (Hit::Line | Hit::Start | Hit::End, 2) => {
                        self.cut.all();
                        self.between();
                        cx.repaint();
                    }
                    _ => {}
                }
            }
            Did::Right(Hit::Stage, p) if self.phones.is_none() && self.drag.is_none() && !self.broken() => {
                self.open_menu(p, false);
                cx.repaint();
            }
            _ => {}
        }
    }

    /// What is at `p` is held by every press, even the second of two.
    fn holds(&self, p: Pt) -> bool {
        match self.board.at(p) {
            Some(Hit::Volume | Hit::Tall) => true,
            Some(Hit::Line | Hit::Start | Hit::End) => self.cut.kept().is_none(),
            _ => false,
        }
    }

    /// What is held follows the pointer.
    fn pull(&mut self, p: Pt, core: &mut Core, cx: &mut Cx) {
        let (line, secs) = (self.line, self.cut.secs);
        let was = (self.cut.from, self.cut.until);
        match self.drag {
            Some(Drag::Line) => {
                let t = cut::t_of(line, secs, p.x);
                if self.aim.is_none_or(|a| a.0 != t) {
                    self.to(t, true, cx);
                }
            }
            Some(Drag::Start(grab)) => {
                self.cut.start(cut::t_of(line, secs, p.x - grab));
                if self.cut.from != was.0 {
                    self.to(self.cut.from, true, cx);
                }
            }
            Some(Drag::End(grab)) => {
                self.cut.end(cut::t_of(line, secs, p.x - grab));
                if self.cut.until != was.1 {
                    self.to(self.cut.last(), true, cx);
                }
            }
            Some(Drag::Volume) => {
                if let Some(r) = self.board.rect_of(&Hit::Volume) {
                    let v = ((p.x - r.x - 8.0) / (r.w - 16.0) * 100.0).round() as i32;
                    self.set_volume(v, core, cx);
                }
            }
            Some(Drag::Tall(grab)) => {
                self.phones = Some(cut::frame_at(self.video, p.x - grab));
                cx.repaint();
            }
            None => {}
        }
    }

    fn let_go(&mut self, d: Drag, core: &mut Core, cx: &mut Cx) {
        self.drag = None;
        cx.repaint();
        match d {
            Drag::Volume => return self.save_volume(core),
            Drag::Tall(_) => return,
            Drag::Start(_) | Drag::End(_) => self.between(),
            Drag::Line => {}
        }
        let Some((t, _)) = self.aim else {
            // (pressed, and not moved)
            return if self.was {
                self.play(true, cx)
            };
        };
        // (an end that was moved is heard: the last second and a half, then the part again)
        let t = if self.was && matches!(d, Drag::End(_)) { (self.cut.until - 1.5).max(self.cut.from) } else { t };
        self.to(t, false, cx);
        if self.was {
            self.play(true, cx);
        }
    }

    /// The keyboard on a handle: the kit presses a little above or below its middle ([`knob`]). True: it was that.
    fn nudged(&mut self, p: Pt, cx: &mut Cx) -> bool {
        let Some(h @ (Hit::Start | Hit::End | Hit::Tall)) = self.board.at(p).copied() else { return false };
        if cx.window.ring() != Some(key_of(&h)) {
            return false;
        }
        let r = self.board.rect_of(&h).unwrap_or_default();
        let by = (r.bottom() - p.y) / r.h.max(1.0) - knob(self.part_of(h));
        let (more, large) = (by > 0.0, by.abs() > 0.05);
        if by.abs() < 0.005 {
            // Enter, Space
            self.play(!self.playing(), cx);
            return true;
        }
        match h {
            Hit::Tall => self.phones = self.phones.map(|a| (a + if more { 1.0 } else { -1.0 } * if large { 0.1 } else { 0.02 }).clamp(0.0, 1.0)),
            _ => {
                if h == Hit::Start {
                    self.cut.nudge_start(more, large)
                } else {
                    self.cut.nudge_end(more, large)
                }
                if self.playing() {
                    self.play(false, cx);
                }
                self.between();
                self.to(if h == Hit::Start { self.cut.from } else { self.cut.last() }, false, cx);
            }
        }
        cx.repaint();
        true
    }

    /// Where a handle is, from 0 to 1.
    fn part_of(&self, h: Hit) -> f32 {
        let of = |t: f64| (t / self.cut.secs.max(0.01)) as f32;
        match h {
            Hit::Start => of(self.cut.from),
            Hit::End => of(self.cut.until),
            _ => self.phones.unwrap_or(0.5),
        }
    }

    // ---- drawing ----

    fn paint_head(&mut self, c: &mut Canvas, w: f32, clip: &Clip, core: &Core) {
        let t = &core.theme;
        let y = 6.0;
        self.board.btn(c, rect(PAD - 6.0, y, BTN_H, BTN_H), &Btn::round(&icons::BACK, tr("Back")), Hit::Btn(Act::Back));
        let from_here = c.noted();
        // on the right, away from the window's own buttons
        let mut x = w - 3.0 * CAPTION_W - 18.0 - 4.0 * BTN_H - 18.0;
        let left = x;
        for (by, icon, name) in [(-1, &CHEVRON_UP, tr("Previous clip")), (1, &icons::CHEVRON_DOWN, tr("Next clip"))] {
            let (r, h) = (rect(x, y, BTN_H, BTN_H), Hit::Btn(Act::Other(by)));
            if beside(core, clip.id, by).is_some() {
                self.board.btn(c, r, &Btn::round(icon, name), h);
            } else {
                c.btn(r, &Btn::round(icon, name), self.board.st(&h).off(true), &h);
            }
            x += BTN_H + 2.0;
        }
        x += 14.0;
        let (r, h) = (rect(x, y, BTN_H, BTN_H), Hit::Btn(Act::Star));
        let star = Btn::round(&ic::STAR, if clip.star { tr("Remove from favourites") } else { tr("Add to favourites") });
        self.board.btn(c, r, &star, h);
        if clip.star {
            let q = r.centered(16.0, 16.0);
            c.icon_fill(&ic::STAR, q, t.orange);
            c.icon(&ic::STAR, q, t.orange);
        }
        x += BTN_H + 2.0;
        // (a clip that cannot be read has it in the middle of the page, with its name)
        if !self.broken() {
            self.board.btn(c, rect(x, y, BTN_H, BTN_H), &Btn::round(&icons::TRASH, tr("Delete")), Hit::Btn(Act::Bin));
        }

        // the name, then the game and when
        let buttons = c.noted() - from_here;
        let from = PAD + BTN_H + 4.0;
        let room = left - 20.0 - from;
        let when = cut::moment(&clip.when, &When::now());
        let sub = if clip.named && !clip.game.is_empty() { format!("{} · {when}", clip.game) } else { when };
        let sw = (c.text_width(&sub, Font::Small).ceil() + 2.0).min(room * 0.5);
        let full = c.text_width(&clip.title, Font::Title).ceil() + 2.0;
        let tw = full.min(room - sw - 14.0);
        self.title = rect(from, y, if self.naming { tw.max(280.0).min(room - 10.0) } else { tw }, BTN_H);
        let end = if self.naming {
            let f = field(self.title);
            c.field(f, tr("Name of the clip"), true, self.board.st(&Hit::Title), &Hit::Title);
            self.board.put(f, Hit::Title);
            f.right()
        } else {
            let (r, st) = (self.title, self.board.st(&Hit::Title));
            c.fill_round(rect(r.x - 8.0, r.y + 2.0, r.w + 16.0, r.h - 4.0), 8.0, t.hover.fade(st.hot as u8 as f32));
            c.secret(|c| c.text(&clip.title, r, Font::Title, t.t1, Align::Left));
            c.note(r, Role::Button, &clip.title, st, &Hit::Title);
            let more = if full > tw { &clip.title } else { tr("Rename") };
            c.tip(r, more, &"name");
            self.board.put(rect(r.x - 8.0, r.y, r.w + 16.0, r.h), Hit::Title);
            r.right()
        };
        let r = rect(end + 14.0, y + 0.5, sw.min(left - 20.0 - end - 14.0), BTN_H);
        // (a short date may be all there is: only what would be a crumb is left out)
        if r.w >= sw.min(60.0) {
            c.text(&sub, r, Font::Small, t.t3, Align::Left);
        }
        // (they are before the buttons on the right)
        c.arrange(from_here, |n| n.rotate_left(buttons));
    }

    /// The picture on its black ground, and what is over it.
    fn paint_stage(&mut self, c: &mut Canvas, r: Rect, radius: f32) -> bool {
        self.board.put(r, Hit::Stage);
        c.fill_round(r, radius, BLACK);
        let Some(p) = &mut self.player else { return false };
        let more = p.paint(c, r, radius);
        self.video = cut::fit(r, p.size());
        if let Some(at) = self.phones {
            let (v, f) = (self.video, cut::frame(self.video, at));
            c.fill(rect(v.x, v.y, f.x - v.x, v.h), BLACK.fade(0.62));
            c.fill(rect(f.right(), v.y, v.right() - f.right(), v.h), BLACK.fade(0.62));
            c.stroke_round(f, 0.0, WHITE, 2.0);
            let st = self.board.st(&Hit::Tall);
            c.note_slider(f, tr("Frame for phones"), &i18n::percent((at * 100.0).round()), knob(at), st, &Hit::Tall);
            self.board.put(f, Hit::Tall);
        } else if self.sign && !self.playing() && self.drag.is_none() && self.wish.is_none() {
            let v = self.video;
            let d = (v.w.min(v.h) * 0.2).clamp(56.0, 96.0);
            let q = v.centered(d, d);
            c.fill_round(q, d / 2.0, BLACK.fade(0.46));
            c.stroke_round(q, d / 2.0, WHITE.fade(0.2), 1.0);
            c.icon_fill(&SIGN, q.centered(d * 0.44, d * 0.44).offset(d * 0.02, 0.0), WHITE.fade(0.94));
        }
        more
    }

    /// Play, the time, the loop, the volume, the whole screen: in one row.
    fn paint_bar(&mut self, c: &mut Canvas, r: Rect, t: &Theme, core: &Core) {
        let cy = r.y + r.h / 2.0;
        let q = |x: f32, d: f32| rect(x, cy - d / 2.0, d, d);
        let playing = self.playing();
        let play = if playing { Btn::round(&ic::PAUSE, tr("Pause")) } else { Btn::round(&ic::PLAY, tr("Play")) };
        self.board.btn(c, q(r.x - 6.0, 36.0), &play, Hit::Btn(Act::Play));
        self.board.btn(c, q(r.x + 34.0, BTN_H), &Btn::round(&STEP_BACK, tr("Previous frame")), Hit::Btn(Act::Step(-1)));
        self.board.btn(c, q(r.x + 68.0, BTN_H), &Btn::round(&STEP, tr("Next frame")), Hit::Btn(Act::Step(1)));
        // (as wide whatever the digits are: nothing moves beside them)
        let (at, all) = (tenths(self.at()), tenths(self.cut.secs));
        let zeros = |s: &str| s.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect::<String>();
        let (w1, w2) = (c.text_width(&zeros(&all), Font::BodyBold).ceil() + 2.0, c.text_width(&format!("/ {}", zeros(&all)), Font::Body).ceil() + 4.0);
        c.text(&at, rect(r.x + 110.0, r.y, w1, r.h), Font::BodyBold, t.t1, Align::Right);
        c.text(&format!("/ {all}"), rect(r.x + 110.0 + w1 + 5.0, r.y, w2, r.h), Font::Body, t.t3, Align::Left);

        let from = c.noted();
        let mut x = r.right() + 6.0 - BTN_H;
        let full = if self.full.is_some() { Btn::round(&FULL_OFF, tr("Exit full screen")) } else { Btn::round(&ic::FULL, tr("Full screen")) };
        if self.phones.is_none() {
            self.board.btn(c, q(x, BTN_H), &full, Hit::Btn(Act::Full));
        } else {
            c.btn(q(x, BTN_H), &full, self.board.st(&Hit::Btn(Act::Full)).off(true), &Hit::Btn(Act::Full));
        }
        x -= 112.0;
        let v = self.volume(core);
        let s = rect(x, cy - 12.0, 104.0, 24.0);
        c.slider(s, tr("Volume"), &i18n::percent(v), v as f32 / 100.0, self.board.st(&Hit::Volume), &Hit::Volume);
        self.board.put(s, Hit::Volume);
        x -= BTN_H + 2.0;
        let sound = if v == 0 { Btn::round(&ic::MUTE, tr("Turn the sound on")) } else { Btn::round(&ic::SOUND, tr("Mute")) };
        self.board.btn(c, q(x, BTN_H), &sound, Hit::Btn(Act::Mute));
        x -= BTN_H + 8.0;
        let h = Hit::Btn(Act::Loop);
        let name = if self.cut.kept().is_some() { tr("Repeat the kept part") } else { tr("Repeat the clip") };
        c.btn(q(x, BTN_H), &Btn::round(&ic::LOOP, name), self.board.st(&h).on(self.looped()), &h);
        self.board.put(q(x, BTN_H), h);
        // (placed from the right, read from the left)
        c.arrange(from, |n| n.reverse());
    }

    /// Full screen: the line of the clip, thin, with the part on it.
    fn paint_thin(&mut self, c: &mut Canvas, r: Rect, t: &Theme) {
        self.line = r;
        let cy = r.y + r.h / 2.0;
        let secs = self.cut.secs;
        let bar = |a: f32, b: f32| rect(a, cy - 2.0, (b - a).max(0.0), 4.0);
        c.fill_round(bar(r.x, r.right()), 2.0, WHITE.fade(0.24));
        let (a, b, x) = (x_of(r, secs, self.cut.from), x_of(r, secs, self.cut.until), x_of(r, secs, self.at()));
        if self.cut.kept().is_some() {
            c.fill_round(bar(a, b), 2.0, WHITE.fade(0.4));
        }
        c.fill_round(bar(a.min(x), x), 2.0, t.accent);
        c.fill_round(rect(x - 7.0, cy - 7.0, 14.0, 14.0), 7.0, WHITE);
        self.board.put(rect(r.x - 8.0, r.y, r.w + 16.0, r.h), Hit::Line);
    }

    /// The line of the clip: its pictures, what is left out darkened, the two handles, and where the player is.
    fn paint_line(&mut self, c: &mut Canvas, r: Rect, clip: &Clip, core: &mut Core) {
        let t = core.theme.clone();
        let secs = self.cut.secs;
        // (the handles are outside of what they keep: they need their room at both ends)
        let l = r.inset_xy(GRIP, 0.0);
        self.line = l;
        let (a, b) = (x_of(l, secs, self.cut.from), x_of(l, secs, self.cut.until));
        let kept = self.cut.kept().is_some();
        let (hs, he) = (self.board.st(&Hit::Start), self.board.st(&Hit::End));
        let holds = |d: fn(&Drag) -> bool| self.drag.as_ref().is_some_and(d);
        let (ds, de) = (holds(|d| matches!(d, Drag::Start(_))), holds(|d| matches!(d, Drag::End(_))));
        let ink = if kept || ds || de { t.accent } else { t.t4.over(t.bg) };
        let edge = 2.5;
        let on = self.cut.can();
        if on {
            c.fill_round(rect(a - GRIP, l.y - edge, b - a + 2.0 * GRIP, l.h + 2.0 * edge), 8.0, ink);
        }
        core.thumbs.strip(c, l, &clip.path, secs, 5.0);
        // what is left out
        let out = if t.dark { BLACK.fade(0.66) } else { t.bg.fade(0.78) };
        for q in [rect(l.x, l.y, a - l.x, l.h), rect(b, l.y, l.right() - b, l.h)] {
            c.fill_round(q, 5.0, out);
        }
        self.board.put(rect(l.x, l.y - 6.0, l.w, l.h + 12.0), Hit::Line);
        if kept {
            c.tip(rect(a, l.y, b - a, l.h), tr("Double-click to keep everything again"), &"all");
        }
        if on {
            for y in [l.y - edge, l.bottom()] {
                c.fill(rect(a - 2.0, y, b - a + 4.0, edge), ink);
            }
            // (what can be pressed: more than what is seen, but never over the other one)
            let inner = ((b - a) / 3.0).min(GRAB - GRIP - 5.0);
            let ends = [
                (Hit::Start, a - GRIP, hs.hot || ds, tr("Start"), self.cut.from, rect(a - GRIP - 5.0, l.y - edge, GRIP + 5.0 + inner, l.h + 2.0 * edge)),
                (Hit::End, b, he.hot || de, tr("End"), self.cut.until, rect(b - inner, l.y - edge, GRIP + 5.0 + inner, l.h + 2.0 * edge)),
            ];
            for (h, x, hot, name, time, grab) in ends {
                let fill = if hot { ink.mix(if t.dark { WHITE } else { BLACK }, 0.14) } else { ink };
                let q = rect(x, l.y - edge, GRIP, l.h + 2.0 * edge);
                c.fill_round(q, 8.0, fill);
                // (square on the side of the pictures)
                c.fill(rect(if h == Hit::Start { x + GRIP / 2.0 } else { x }, q.y, GRIP / 2.0, q.h), fill);
                let line = q.centered(3.0, (q.h * 0.36).clamp(14.0, 22.0));
                c.fill_round(line, 1.5, ink_on(Color { a: 1.0, ..fill }).fade(0.9));
                c.note_slider(grab, name, &tenths(time), knob(self.part_of(h)), self.board.st(&h), &h);
                if h == Hit::Start {
                    c.tip(grab, tr("The start moves in small steps: the quality stays that of the original"), &"steps");
                }
                self.board.put(grab, h);
            }
        }
        // where the player is
        let x = x_of(l, secs, self.at());
        let y = rect(x - 1.5, l.y - 6.0, 3.0, l.h + 12.0);
        c.fill_round(y.inset(-1.0), 2.5, BLACK.fade(0.45));
        c.fill_round(y, 1.5, WHITE);
        // the time of the end that is held, beside it
        if ds || de {
            let words = tenths(if ds { self.cut.from } else { self.cut.until });
            let w = c.text_width(&words, Font::SmallBold).ceil() + 16.0;
            let inside = b - a > w + 16.0;
            let x = match (ds, inside) {
                (true, true) => a + 8.0,
                (true, false) => a - GRIP - 8.0 - w,
                (false, true) => b - 8.0 - w,
                (false, false) => b + GRIP + 8.0,
            };
            // (no room on that side either: over the other one)
            let x = x.clamp(l.x, (l.right() - w).max(l.x));
            let q = rect(x, l.y + (l.h - 24.0) / 2.0, w, 24.0);
            c.fill_round(q, 12.0, BLACK.fade(0.78));
            c.text(&words, q, Font::SmallBold, WHITE, Align::Center);
        }
    }

    /// Under the line: where the part starts and ends, how long it is, what it weighs.
    fn paint_words(&mut self, c: &mut Canvas, r: Rect, clip: &Clip, t: &Theme) {
        let size = files::size_text(self.weight(clip));
        let mut x = r.x;
        let kept = self.cut.kept().is_some();
        let list = [
            (tr("Start"), tenths(self.cut.from)),
            (tr("End"), tenths(self.cut.until)),
            (tr("Length"), cut::length(self.cut.long())),
            ("", if kept { fill(tr("about {}"), &[&size]) } else { size }),
        ];
        for (name, value) in &list {
            if !name.is_empty() {
                let w = c.text_width(name, Font::Small).ceil();
                c.text(name, rect(x, r.y, w + 2.0, r.h), Font::Small, t.t3, Align::Left);
                x += w + 6.0;
            }
            let w = c.text_width(value, Font::SmallBold).ceil();
            c.text(value, rect(x, r.y, w + 2.0, r.h), Font::SmallBold, if kept { t.t1 } else { t.t2 }, Align::Left);
            x += w + 20.0;
        }
        let hint = match (self.cut.can(), kept) {
            (false, _) => return,
            (true, true) => tr("Trimming sends the whole clip to the Recycle Bin"),
            (true, false) => tr("Pull the two ends to keep the best part"),
        };
        let w = c.text_width(hint, Font::Small).ceil() + 2.0;
        if x + w < r.right() {
            c.text(hint, rect(r.right() - w, r.y, w, r.h), Font::Small, t.t3, Align::Right);
        }
    }

    /// A button; `why`: it does nothing now, for this reason.
    fn tool(&mut self, c: &mut Canvas, r: Rect, b: &Btn, act: Act, why: Option<&str>) {
        let h = Hit::Btn(act);
        match why {
            None => self.board.btn(c, r, b, h),
            Some(why) => {
                c.btn(r, b, self.board.st(&h).off(true), &h);
                c.tip(r, why, &("why", act));
            }
        }
    }

    /// What to do with it. While a file is being made from this clip: how far it is.
    fn paint_row(&mut self, c: &mut Canvas, r: Rect, clip: &Clip, core: &Core) {
        let t = &core.theme;
        if let Some(m) = core.making.as_ref().filter(|m| m.id == clip.id) {
            return self.paint_making(c, r, m, t);
        }
        if self.phones.is_some() {
            let list = [(Btn::new(tr("Save")).icon(&icons::CHECK).primary(), Hit::Btn(Act::PhonesSave)), (Btn::new(tr("Cancel")), Hit::Btn(Act::Cancel))];
            let x = self.board.btns(c, r, 8.0, &list);
            c.text(tr("Slide the frame over what matters"), rect(x + 8.0, r.y, r.right() - x - 8.0, r.h), Font::Body, t.t3, Align::Left);
            return;
        }
        let (kept, busy) = (self.cut.kept().is_some(), core.making.is_some());
        let wait = tr("Another clip is still being made.");
        let mb = core.set.small_mb.to_string();
        let (small, fits) = (fill(tr("Copy under {} MB"), &[&mb]), fill(tr("Already under {} MB"), &[&mb]));
        let there = self.fits(clip, core);
        let tall = self.player.as_ref().is_none_or(|p| cut::wide(p.size()));
        let gap = 8.0;

        let copy = Btn::new(tr("Copy")).icon(&icons::COPY).primary();
        let less = Btn::new(&small).icon(&ic::SMALLER);
        let trim = Btn::new(tr("Trim this clip")).icon(&ic::SCISSORS);
        let mut keep = Btn::new(tr("Save as a new clip")).icon(&icons::PLUS);
        // (as wide whether it already fits or not: what follows does not move while an end is pulled)
        let (cw, sw) = (c.btn_w(&copy), c.btn_w(&less).max(c.text_width(&fits, Font::Body).ceil() + 30.0));
        let (tw, more) = (c.btn_w(&trim), BTN_H);
        // (what the others leave to these two, whether they are there or not)
        let two = tw + c.btn_w(&keep) + gap;
        let mut phones = Btn::new(tr("For phones")).icon(&ic::PHONE);
        // (long words in a small window: this one keeps only its sign)
        if cw + sw + c.btn_w(&phones) + more + two + 4.0 * gap + 12.0 > r.w {
            phones = Btn { tone: Tone::Plain, ..Btn::round(&ic::PHONE, tr("For phones")) };
        }
        if cw + sw + c.btn_w(&phones) + more + two + 4.0 * gap + 12.0 > r.w {
            keep = Btn { tone: Tone::Plain, ..Btn::round(&icons::PLUS, tr("Save as a new clip")) };
        }
        let kw = c.btn_w(&keep);
        let pw = c.btn_w(&phones);
        let mut x = r.x;
        self.tool(c, rect(x, r.y, cw, r.h), &copy, Act::Copy, (kept && busy).then_some(wait));
        x += cw + gap;
        if there {
            c.icon(&icons::CHECK, rect(x + 6.0, r.y + 9.0, 14.0, 14.0), t.t3);
            c.text(&fits, rect(x + 26.0, r.y, sw - 26.0, r.h), Font::Body, t.t3, Align::Left);
        } else {
            self.tool(c, rect(x, r.y, sw, r.h), &less, Act::Small, busy.then_some(wait));
        }
        x += sw + gap;
        let why = if busy { Some(wait) } else { (!tall).then_some(tr("This clip is already vertical")) };
        self.tool(c, rect(x, r.y, pw, r.h), &phones, Act::Phones, why);
        x += pw + gap;
        let h = Hit::Btn(Act::More);
        let q = rect(x, r.y, more, r.h);
        c.btn(q, &Btn::round(&icons::MORE, tr("More")).tone(Tone::Plain), self.board.st(&h).on(self.menu.is_some()), &h);
        self.board.put(q, h);
        // at the other end, so that nothing moves when it comes
        if kept {
            self.tool(c, rect(r.right() - tw - gap - kw, r.y, kw, r.h), &keep, Act::Keep, busy.then_some(wait));
            let q = rect(r.right() - tw, r.y, tw, r.h);
            self.tool(c, q, &trim, Act::Trim, busy.then_some(wait));
            if !busy {
                c.tip(q, tr("Trimming sends the whole clip to the Recycle Bin"), &"trim");
            }
        }
    }

    fn paint_making(&mut self, c: &mut Canvas, r: Rect, m: &Making, t: &Theme) {
        let words = match self.asked.filter(|a| a.0 == m.id).map(|a| a.1) {
            Some(Act::Small) => tr("Making the small copy…"),
            Some(Act::PhonesSave) => tr("Making the clip for phones…"),
            Some(Act::Copy) => tr("Copying the part…"),
            _ if m.then == Then::Place => tr("Trimming the clip…"),
            // (asked from another page)
            _ if m.then == Then::Copy => tr("Making the copy…"),
            _ => tr("Making the new clip…"),
        };
        let v = m.work.progress().clamp(0.0, 1.0);
        let stop = Btn::new(tr("Stop"));
        let sw = c.btn_w(&stop);
        self.board.btn(c, rect(r.right() - sw, r.y, sw, r.h), &stop, Hit::Btn(Act::Stop));
        let said = |n: u32| format!("{words} {}", i18n::percent(n));
        let w = c.text_width(&said(100), Font::Body).ceil() + 4.0;
        c.text(&said((v * 100.0) as u32), rect(r.x, r.y, w, r.h), Font::Body, t.t1, Align::Left);
        c.progress(rect(r.x + w + 14.0, r.y + r.h / 2.0 - 2.0, r.w - w - sw - 34.0, 4.0), v, &"making");
    }

    /// The clip cannot be read: what can still be done with it.
    fn paint_broken(&mut self, c: &mut Canvas, r: Rect) {
        let y = c.empty(r, &ic::WARN, tr("This clip cannot be read"), tr("The file is damaged, or Windows has no way to play it."));
        let list =
            [(Btn::new(tr("Show in folder")).icon(&icons::FOLDER), Hit::Btn(Act::Folder)), (Btn::new(tr("Delete")).icon(&icons::TRASH), Hit::Btn(Act::Bin))];
        let w: f32 = list.iter().map(|(b, _)| c.btn_w(b)).sum::<f32>() + 8.0;
        self.board.btns(c, rect(r.x + (r.w - w) / 2.0, y, w, BTN_H), 8.0, &list);
    }

    fn paint_full(&mut self, c: &mut Canvas, r: Rect, core: &Core) -> bool {
        c.fill(r, BLACK);
        let more = self.paint_stage(c, r, 0.0);
        if self.awake || self.drag.is_some() {
            // (over a film everything is light on dark, whatever the theme)
            let t = Theme { accent: core.theme.accent, ..Theme::dark() };
            let h = 150.0;
            c.gradient_v(rect(r.x, r.bottom() - h, r.w, h), BLACK.fade(0.0), BLACK.fade(0.8));
            c.skin(&t);
            let w = (r.w - 64.0).min(WIDE);
            let q = rect(r.x + (r.w - w) / 2.0, r.bottom() - 56.0, w, 36.0);
            self.paint_thin(c, rect(q.x, q.y - 28.0, q.w, 24.0), &t);
            self.paint_bar(c, q, &t, core);
            c.skin(&core.theme);
        }
        more
    }
}

/// Where the kit's keyboard finds a handle at `v` (0 to 1): never at an edge, so that there is always a further and a
/// back to press ([`ClipPage::nudged`]).
fn knob(v: f32) -> f32 {
    0.3 + 0.4 * v.clamp(0.0, 1.0)
}

/// What was wrong no longer is: its words go.
fn settled(core: &mut Core) {
    core.said.take_if(|s| s.bad);
}

/// The text field over the name.
fn field(title: Rect) -> Rect {
    rect(title.x - 10.0, title.y - 1.0, title.w + 20.0, title.h + 2.0)
}

/// The clip after this one in the library, or before, among those chosen in the sidebar.
fn beside(core: &Core, id: u64, by: i32) -> Option<u64> {
    let list = core.library.clips();
    let here = list.iter().position(|c| c.id == id)?;
    let shown = |c: &Clip| match &core.pick {
        Pick::All => true,
        Pick::Stars => c.star,
        Pick::Game(g) => c.game == *g,
    };
    cut::beside(list, here, by, shown).map(|c| c.id)
}

/// The window without its frame, over all of its screen; or as it was before.
fn fill_screen(win: Window, before: &mut Option<Before>, on: bool) {
    let hwnd = win.hwnd;
    let keep = SWP_FRAMECHANGED | SWP_NOOWNERZORDER | SWP_NOACTIVATE;
    unsafe {
        if on && before.is_none() {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let mut place = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            let _ = GetWindowPlacement(hwnd, &mut place);
            *before = Some(Before { style, place });
            // (one that stays maximised keeps a line free at its top, for a frame it no longer has)
            let bare = style & !((WS_OVERLAPPEDWINDOW | WS_MAXIMIZE).0 as isize);
            SetWindowLongPtrW(hwnd, GWL_STYLE, bare | (WS_POPUP | WS_VISIBLE).0 as isize);
            let r = sys::monitor_rect(sys::monitor_of(hwnd));
            let _ = SetWindowPos(hwnd, Some(HWND_TOP), r.left, r.top, r.right - r.left, r.bottom - r.top, keep);
        } else if !on && let Some(b) = before.take() {
            // (its place says that it was maximised)
            SetWindowLongPtrW(hwnd, GWL_STYLE, b.style & !(WS_MAXIMIZE.0 as isize));
            let _ = SetWindowPlacement(hwnd, &b.place);
            let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | keep);
        }
    }
}

/// Other windows hide this one: nobody sees what it shows.
fn covered(win: Window) -> bool {
    let mut r = RECT::default();
    unsafe {
        if GetWindowRect(win.hwnd, &mut r).is_err() {
            return false;
        }
        let at = |x: i32, y: i32| POINT { x: r.left + (r.right - r.left) * x / 8, y: r.top + (r.bottom - r.top) * y / 8 };
        // (what the pointer goes through, as the pictures some programs lay over the screen, does not count)
        [(4, 4), (1, 1), (7, 1), (1, 7), (7, 7), (4, 1), (4, 7), (1, 4), (7, 4)]
            .into_iter()
            .map(|(x, y)| GetAncestor(WindowFromPoint(at(x, y)), GA_ROOT))
            .all(|h| !h.is_invalid() && h != win.hwnd)
    }
}

impl Page for ClipPage {
    fn paint(&mut self, c: &mut Canvas, r: Rect, core: &mut Core, cx: &mut PaintCx) {
        self.board.clear();
        let Some(clip) = core.library.get(self.id).cloned() else {
            // (renamed, moved or deleted elsewhere)
            if !std::mem::replace(&mut self.gone, true) {
                self.player = None;
                core.complain(tr("This clip is no longer there."));
                core.ask(Do::Go(Where::Clips));
                // (what is asked while drawing waits for the next event: here it is)
                msg::post(Msg::Wake);
            }
            return;
        };
        self.learn();
        if let (Some(p), Some((at, play))) = (&mut self.player, self.wish)
            && p.ready()
            && !p.failed()
        {
            self.wish = None;
            if at > 0.0 {
                p.seek(at);
            }
            if play {
                p.play();
            }
            self.between();
        }
        if self.broken() {
            self.foot = 0.0;
            self.paint_head(c, r.w, &clip, core);
            return self.paint_broken(c, rect(r.x, HEAD, r.w, r.h - HEAD));
        }
        // it goes round for as long as it is let: not for nobody, behind a game that needs the graphics card
        if self.playing() && self.looped() && self.looked.elapsed() > Duration::from_secs(2) {
            self.looked = Instant::now();
            if covered(core.win) {
                self.player.iter_mut().for_each(|p| p.pause());
                self.wish.iter_mut().for_each(|w| w.1 = false);
                (self.sign, self.aim, self.moved) = (true, None, false);
            }
        }
        // it came to its end by itself
        if self.playing() {
            self.moved = true;
        } else if std::mem::take(&mut self.moved) {
            (self.sign, self.aim) = (true, None);
        }
        let more = if self.full.is_some() {
            self.foot = 90.0;
            self.paint_full(c, r, core)
        } else {
            let strip = (r.h * 0.08).clamp(44.0, 72.0);
            let under = 10.0 + 36.0 + 8.0 + strip + 8.0 + 20.0 + 12.0 + BTN_H + 18.0;
            let stage = rect(r.x + PAD, HEAD, r.w - 2.0 * PAD, r.h - HEAD - under);
            self.foot = under;
            let more = self.paint_stage(c, stage, CARD_R);
            self.paint_head(c, r.w, &clip, core);
            let f = field(self.title).inset_xy(10.0, 0.0);
            if self.naming && f != self.typed {
                self.typed = f;
                core.win.edit_place(f);
            }
            let w = r.w - 2.0 * PAD;
            let mut q = rect(r.x + PAD, stage.bottom() + 10.0, w, under - 28.0);
            let t = core.theme.clone();
            self.paint_bar(c, q.cut_top(36.0), &t, core);
            q.cut_top(8.0);
            self.paint_line(c, q.cut_top(strip), &clip, core);
            q.cut_top(8.0);
            self.paint_words(c, q.cut_top(20.0), &clip, &t);
            q.cut_top(12.0);
            self.paint_row(c, q.cut_top(BTN_H), &clip, core);
            more
        };
        cx.animate |= more;
        // a film being watched keeps the screen on; one that repeats does not, for ever
        let on = self.playing() && !self.looped();
        if on != self.screen.is_some() {
            self.screen = on.then(|| awake::screen("Plume Replay"));
        }
    }

    fn above(&mut self, c: &mut Canvas, w: f32, h: f32, _core: &mut Core) {
        if let Some(m) = &mut self.menu {
            m.paint(c, w, h);
        }
    }

    fn modal(&self) -> bool {
        self.menu.is_some()
    }

    fn full(&self) -> bool {
        self.full.is_some()
    }

    fn foot(&self) -> f32 {
        self.foot
    }

    fn event(&mut self, ev: &Event, core: &mut Core, cx: &mut Cx) {
        match ev {
            Event::Timer(SETTLE) => {
                if self.settle() {
                    cx.repaint();
                }
                if !self.rough {
                    cx.timer(SETTLE, None);
                }
                return;
            }
            Event::Timer(QUIET) => {
                if self.rest() {
                    cx.repaint();
                }
                if !self.awake || self.full.is_none() {
                    cx.timer(QUIET, None);
                }
                return;
            }
            Event::Timer(MAKING) => {
                match &core.making {
                    Some(m) if m.id == self.id => cx.repaint(),
                    _ => cx.timer(MAKING, None),
                }
                return;
            }
            _ => {}
        }
        if let Some(m) = &mut self.menu {
            match m.event(ev, cx) {
                Menued::Open => {}
                Menued::Shut => self.menu = None,
                Menued::Chosen(a) => {
                    self.menu = None;
                    self.act(a, false, core, cx);
                }
            }
            return;
        }
        match ev {
            Event::Resized if cx.window.is_minimized() => {
                if self.playing() {
                    self.play(false, cx);
                }
            }
            // (another size of screen: the next image puts the text field back in its place)
            Event::Scale => self.typed = Rect::default(),
            Event::Active(false) => {
                self.show_pointer(true);
                // (Alt+Tab while something is held: its release never comes here, and it would go on following the pointer)
                self.board.pressed = None;
                if let Some(d) = self.drag {
                    self.let_go(d, core, cx);
                }
            }
            Event::EditKey { vk: 0x0D, .. } => self.named(core, false),
            Event::EditKey { vk: 0x1B, .. } => {
                settled(core);
                self.naming = false;
                cx.window.edit_hide();
                cx.repaint();
            }
            Event::EditBlur => self.named(core, true),
            Event::Key { vk, mods, repeat } if !self.naming => {
                if self.full.is_some() {
                    self.wake(cx);
                }
                let Some(a) = cut::key(*vk, *mods, *repeat, self.phones.is_some()) else { return };
                cx.handled();
                self.act(a, *repeat, core, cx);
            }
            Event::MouseMove { .. } | Event::MouseDown { .. } | Event::MouseUp { .. } | Event::MouseLeave => self.mouse(ev, core, cx),
            _ => {}
        }
    }

    fn over(&self, p: Pt) -> Option<Cursor> {
        match self.drag {
            Some(Drag::Start(_) | Drag::End(_) | Drag::Tall(_)) => return Some(Cursor::SizeWE),
            Some(_) => return Some(Cursor::Hand),
            None => {}
        }
        match self.board.at(p) {
            Some(Hit::Start | Hit::End | Hit::Tall) => Some(Cursor::SizeWE),
            Some(Hit::Title) => Some(Cursor::Text),
            Some(Hit::Stage) => Some(Cursor::Arrow),
            Some(_) => Some(Cursor::Hand),
            None => self.full.is_some().then_some(Cursor::Arrow),
        }
    }

    fn enter(&mut self, at: Where, core: &mut Core, cx: &mut Cx) {
        let Where::Clip(id) = at else { return };
        let left = self.left.take().filter(|l| l.id == id);
        self.id = id;
        self.came = Instant::now();
        self.gone = false;
        self.stay = false;
        self.phones = None;
        self.again = None;
        self.drag = None;
        self.naming = false;
        let Some(clip) = core.library.get(id).cloned() else { return };
        self.cut = Cut::new(clip.secs, every());
        self.read(&clip.path);
        // the window comes back with it: as it was left, and it does not start by itself
        if let Some((a, b)) = left.as_ref().and_then(|l| l.part) {
            self.cut.end(b);
            self.cut.start(a);
        }
        self.open(&clip, core, left.as_ref().map_or(0.0, |l| l.at), left.is_none());
        if core.making.as_ref().is_some_and(|m| m.id == id) {
            cx.timer(MAKING, Some(200));
        }
        if self.full.is_some() {
            self.wake(cx);
        }
    }

    fn leave(&mut self, core: &mut Core, cx: &mut Cx) {
        // (put away in the taskbar with this clip in it: the window comes back to it. Else a clip opens as new.)
        self.left = (!sys::seen(core.win.hwnd)).then(|| Left { id: self.id, at: self.at(), part: self.cut.kept() });
        self.player = None;
        self.wish = None;
        self.named(core, true);
        self.facts = Slot::default();
        self.menu = None;
        self.drag = None;
        self.aim = None;
        self.screen = None;
        self.save_volume(core);
        if !self.stay {
            fill_screen(cx.window, &mut self.full, false);
        }
        self.show_pointer(true);
        for t in [SETTLE, QUIET, MAKING] {
            cx.timer(t, None);
        }
    }

    #[cfg(feature = "test-hook")]
    fn targets(&self) -> Vec<(String, Rect)> {
        self.board.targets().into_iter().chain(self.menu.iter().flat_map(|m| m.targets())).collect()
    }

    #[cfg(feature = "test-hook")]
    fn describe(&self) -> serde_json::Value {
        serde_json::json!({
            "id": self.id,
            "at": self.at(),
            "shown": self.player.as_ref().and_then(|p| p.shown()).map(|t| t as f64 / 1e7),
            "secs": self.cut.secs,
            "part": self.cut.kept().map(|(a, b)| [a, b]),
            "playing": self.playing(),
            "ready": self.player.as_ref().is_some_and(|p| p.ready()),
            "broken": self.broken(),
            "loop": self.looped(),
            "full": self.full.is_some(),
            "controls": self.full.is_none() || self.awake,
            "pointer": !self.hidden,
            "phones": self.phones,
            "sign": self.sign,
            "mute": self.mute,
            "naming": self.naming,
            "menu": self.menu.is_some(),
            "learnt": self.learnt,
            "open": self.player.is_some(),
            "awake": self.screen.is_some(),
        })
    }
}
