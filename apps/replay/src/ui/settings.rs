//! The settings, on one page that scrolls. Every change counts at once. [`Form`] is what this page shares with the first
//! start: the rows, their controls, the key being typed.

use super::{
    Core, Do, Page, Part, State, Where,
    flow::{length_text, memory_for},
    kit::{Board, Did, Menu, Menued, Scroll, item},
};
use crate::{
    chime,
    cost::Cost,
    draw::{self, ic},
    engine::{
        grab,
        sound::{self, Mic},
    },
    files,
    games::Game,
    i18n::{self, decimal_comma, fill, tr},
    keys::{self, Held, Hotkey},
    msg::{self, Msg},
    settings::{FPS, LENGTHS, SHARPS, SMALLS, SOUNDS, Settings, TALLS},
    sys,
};
use plume_ui::{
    Align, Btn, Button, Canvas, Color, Cursor, Cx, Event, Font, Mods, PaintCx, Pt, Rect, icons,
    parts::{BTN_H, BTN_SMALL_H, PAGE_PAD, Role, St, TITLE_H, TOGGLE_W, readable},
    pt, rect,
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

/// Every control of the settings, and of the first start.
#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    On,
    Length(usize),
    Key,
    Sharp(usize),
    Tall(usize),
    Stretch,
    Fps(usize),
    Pointer,
    Sound(usize),
    Mic,
    Which,
    Gain,
    Apart,
    Add,
    /// A program of the list: 0 kept, 1 never.
    Take(String, usize),
    Forget(String),
    Screen,
    Chime,
    Volume,
    Hear,
    Toast,
    Folder,
    Open,
    Usual,
    Small(usize),
    Autostart,
    Theme(usize),
    Lang,
    Try,
    Start,
}

/// What a line of a menu chooses.
#[derive(Clone, Debug)]
enum Choice {
    /// The microphone of this place in the list, or the usual one.
    Mic(Option<usize>),
    Lang(&'static str),
    Add(Game),
    /// The rest of a list too long for the window.
    More(usize),
}

pub const THEMES: [&str; 3] = ["system", "dark", "light"];
/// The microphone at most this many times as loud, in hundredths: as it is, in the middle.
const GAIN: f32 = 200.0;
/// How wide the settings are at most.
const WIDE: f32 = 820.0;
const GAP: f32 = 24.0;
/// Under this, a disk is said to be nearly full.
const LITTLE: u64 = 3 << 30;

/// Timers of the page: the keys that Windows keeps from the window, the level of the microphone.
const KEYS: usize = 41;
const LEVEL: usize = 42;

/// The control of a row, on its right.
pub enum Ctl {
    /// Only words.
    Words(String),
    Toggle(Hit, bool),
    /// The labels, which one is chosen, the control of each.
    Choices(Vec<String>, usize, fn(usize) -> Hit),
    /// The key that saves: what the button says.
    Key(String),
    Buttons(Vec<(&'static str, Hit)>),
    Drop(Hit, String),
    /// Its value in words, where it is (0 to 1), where it is filled from, the level under it, a button beside it.
    Slider {
        hit: Hit,
        value: String,
        v: f32,
        from: f32,
        level: Option<f32>,
        also: Option<(&'static str, Hit)>,
    },
    /// A program of the list: its file, and whether it is kept.
    Rule(String, bool),
}

pub struct Row {
    label: String,
    sub: String,
    /// The line under the label says that something is wrong.
    warn: bool,
    /// That line is a path: cut in the middle, on one line.
    path: bool,
    ctl: Ctl,
}

pub fn row(label: impl Into<String>, sub: impl Into<String>, ctl: Ctl) -> Row {
    Row { label: label.into(), sub: sub.into(), warn: false, path: false, ctl }
}

impl Row {
    pub fn warn(self, warn: bool) -> Row {
        Row { warn, ..self }
    }
}

/// The room left where the clips go. Asked by a thread: a disk of the network may take long to answer.
#[derive(Default)]
struct Room {
    of: Option<PathBuf>,
    /// None: not known yet. Some(None): the folder cannot be reached.
    free: Arc<Mutex<Option<Option<u64>>>>,
}

impl Room {
    fn read(&mut self, dir: PathBuf) {
        if self.of.as_ref() != Some(&dir) {
            self.free = Arc::default();
            self.of = Some(dir.clone());
        }
        let to = self.free.clone();
        std::thread::spawn(move || {
            let n = files::free_space(&dir);
            if let Ok(mut t) = to.lock() {
                *t = Some(n);
            }
            msg::post(Msg::Wake);
        });
    }

    fn known(&self) -> Option<Option<u64>> {
        self.free.lock().ok().and_then(|f| *f)
    }
}

/// The controls of a page of settings and what is going on with them.
#[derive(Default)]
pub struct Form {
    pub board: Board<Hit>,
    pub scroll: Scroll,
    menu: Option<Menu<Choice>>,
    /// The new key is being typed.
    typing: bool,
    /// Why the last one typed was not taken.
    refused: Option<&'static str>,
    /// The keys that were down the last time they were looked at.
    down: Vec<u16>,
    /// The slider that is dragged, and where it is.
    drag: Option<(Hit, f32)>,
    /// Where the sliders were drawn.
    tracks: Vec<(Hit, Rect)>,
    /// The microphones and the programs that are open were asked for: the menu of this control opens when they are known.
    wait: Option<Hit>,
    room: Room,
    /// The timer of the level goes.
    level: bool,
    view: (f32, f32),
}

/// What a press means for the field of the key.
#[derive(Debug, PartialEq)]
enum Typed {
    /// Ctrl, Shift… alone: the rest is coming.
    Wait,
    Key(Hotkey),
    /// No key at all from now on.
    Clear,
    No(&'static str),
}

fn typed(vk: u16, m: Mods, win: bool) -> Typed {
    let held = m.ctrl || m.alt || win;
    match vk {
        0x10..=0x12 | 0x14 | 0x5B | 0x5C | 0x90 | 0xA0..=0xA5 => Typed::Wait,
        0x08 | 0x2E if !held && !m.shift => Typed::Clear,
        _ => match keys::typed(vk, m.ctrl, m.shift, m.alt, win) {
            Some(k) => Typed::Key(k),
            None if vk == 0x7B && !held => Typed::No(tr("Windows keeps F12 for itself: add Ctrl, Alt or Win.")),
            None if !held && keys::key_name(vk).is_some() => Typed::No(tr("Add Ctrl, Alt or Win: a letter alone is pressed all the time in a game.")),
            None => Typed::No(tr("This key cannot be used: try another one.")),
        },
    }
}

/// The choices of the language: Plume's, then each one under its own name (code, name).
pub fn languages() -> Vec<(&'static str, &'static str)> {
    std::iter::once(("system", tr("System"))).chain(plume_ui::lang::ALL.iter().map(|&(_, code, name)| (code, name))).collect()
}

/// Where a language of the settings file is in that list (what is not one of Plume's: the first).
pub fn language_at(code: &str) -> usize {
    let l = plume_ui::lang::Lang::parse(code);
    plume_ui::lang::ALL.iter().position(|a| Some(a.0) == l).map_or(0, |i| i + 1)
}

fn at<T: PartialEq>(list: &[T], v: &T) -> usize {
    list.iter().position(|x| x == v).unwrap_or(0)
}

/// "0.4 %". What is not nothing never says 0.
fn percent(v: f32) -> String {
    let s = match v {
        v if v < 0.005 => "0".into(),
        v if v < 0.1 => "< 0.1".into(),
        v if v < 9.95 => format!("{v:.1}"),
        v => format!("{v:.0}"),
    };
    i18n::percent(if decimal_comma() { s.replace('.', ",") } else { s })
}

/// A long line cut in its middle so that it is `w` wide at most: of a path, the start and the end say the most.
pub fn middle(s: &str, w: f32, mut wide: impl FnMut(&str) -> f32) -> String {
    if s.is_empty() || wide(s) <= w {
        return s.into();
    }
    let all: Vec<char> = s.chars().collect();
    let cut = |keep: usize| {
        let end = keep - keep / 3;
        let (a, b): (String, String) = (all[..keep / 3].iter().collect(), all[all.len() - end..].iter().collect());
        format!("{a}…{b}")
    };
    // (the longest one that fits)
    let (mut lo, mut hi) = (0, all.len() - 1);
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if wide(&cut(mid)) <= w { lo = mid } else { hi = mid - 1 }
    }
    cut(lo)
}

/// How loud a slider at `v` says, by steps of 5: what is nearly "as it is" is "as it is".
fn gain_at(v: f32) -> u32 {
    (v * GAIN / 5.0).round() as u32 * 5
}

/// The programs of the list, by name: one whose rule changes stays where it is.
fn sorted(s: &Settings) -> Vec<(String, String, bool)> {
    let mut v: Vec<_> = s.games.iter().map(|r| (if r.name.is_empty() { r.exe.clone() } else { r.name.clone() }, r.exe.clone(), r.take)).collect();
    v.sort_by_key(|(name, exe, _)| (name.to_lowercase(), exe.clone()));
    v
}

/// The programs that are open and not in the list yet, each once.
fn others(running: &[Game], s: &Settings) -> Vec<Game> {
    let mut v: Vec<Game> = vec![];
    for g in running {
        if !s.games.iter().any(|r| r.exe == g.exe) && !v.iter().any(|o| o.exe == g.exe) {
            v.push(g.clone());
        }
    }
    v.sort_by_key(|g| g.name.to_lowercase());
    v
}

impl Form {
    // ---- the rows both pages have ----

    pub fn row_key(&self, core: &Core) -> Row {
        let key = Hotkey::parse(&core.set.key_save);
        let label = match (&key, self.typing) {
            (_, true) => tr("Press a key…").to_string(),
            (Some(k), _) => k.label(),
            (None, _) => tr("No key").to_string(),
        };
        let shared = !self.typing && key.is_some() && core.live.key == Held::Shared;
        let sub = match self.refused.filter(|_| self.typing) {
            Some(why) => why,
            None if self.typing => tr("Escape keeps it as it was, Delete leaves none."),
            None if shared => tr("Another program uses this key too: both will answer."),
            None if key.is_none() => tr("Without a key, clips are saved from this window or from the icon near the clock."),
            None => "",
        };
        row(tr("Key that saves a clip"), sub, Ctl::Key(label)).warn(shared || self.typing && self.refused.is_some())
    }

    pub fn row_length(&self, core: &Core) -> Row {
        let s = &core.set;
        // (what a game larger than that takes is not known before it is there)
        let words = if s.tall == 0 { tr("About {} of memory in 1080p.") } else { tr("About {} of memory.") };
        let sub = fill(words, &[&files::size_text(memory_for(s, s.length))]);
        row(tr("How long a clip is"), sub, Ctl::Choices(LENGTHS.map(length_text).to_vec(), at(&LENGTHS, &s.length), Hit::Length))
    }

    /// `alone`: nothing under it says which microphone it is.
    pub fn row_mic(&self, core: &Core, alone: bool) -> Row {
        let warn = if alone && core.set.mic { mic_wrong(core.mics.as_deref(), &core.set.mic_id) } else { None };
        // (the first page has no row for the sound: this one says what is in the clips already)
        let sub = warn.unwrap_or(if alone {
            tr("Your voice, in the clips. What the PC plays is already in them, calls included.")
        } else {
            tr("Your voice, in the clips.")
        });
        row(tr("Microphone"), sub, Ctl::Toggle(Hit::Mic, core.set.mic)).warn(warn.is_some())
    }

    pub fn row_autostart(&self, core: &Core) -> Row {
        row(tr("Start with Windows"), tr("Without its window: only the icon near the clock."), Ctl::Toggle(Hit::Autostart, core.autostart))
    }

    /// The path of the clips' folder, and what is wrong with it.
    pub fn folder(&self, core: &Core) -> (String, Option<[&'static str; 2]>) {
        let lost = self.room.known() == Some(None);
        let why = lost.then(|| [tr("This folder cannot be reached"), tr("Meanwhile, clips go to Videos › Plume Replay.")]);
        // (nobody's own folder in the pictures of the website)
        #[cfg(feature = "test-hook")]
        if std::env::var_os("PLUME_REPLAY_SAMPLE").is_some() {
            return (r"C:\Users\Alex\Videos\Plume Replay".into(), why);
        }
        (core.set.save_dir().display().to_string(), why)
    }

    // ---- drawing ----

    /// First thing of each image.
    pub fn begin(&mut self, w: f32, h: f32, core: &Core) {
        self.view = (w, h);
        // (before the controls are forgotten: the menu goes under its button)
        if let Some(running) = &core.running {
            match self.wait.take() {
                Some(Hit::Which) => self.mic_menu(core),
                Some(_) => self.add_menu(&others(running, &core.set), 0, core.win.ring().is_some()),
                None => {}
            }
        }
        self.board.clear();
        self.tracks.clear();
        let dir = core.set.save_dir();
        if self.room.of.as_ref() != Some(&dir) {
            self.room.read(dir);
        }
    }

    /// A button of a page, outside of the rows.
    pub fn button(&mut self, c: &mut Canvas, r: Rect, b: &Btn, hit: Hit, off: bool) {
        let area = self.scroll.area;
        c.btn(r, b, self.board.st(&hit).off(off), &hit);
        if !off {
            self.board.put_in(r, hit, area);
        }
    }

    fn ctl_w(&self, c: &mut Canvas, ctl: &Ctl) -> f32 {
        match ctl {
            Ctl::Words(s) => c.text_width(s, Font::BodyBold).ceil() + 2.0,
            Ctl::Toggle(..) => TOGGLE_W,
            Ctl::Choices(labels, ..) => c.choices_w(&refs(labels)),
            Ctl::Key(s) => c.btn_w(&Btn::new(s)).max(96.0),
            Ctl::Buttons(l) => l.iter().map(|(s, _)| c.btn_w(&Btn::new(s)) + 8.0).sum::<f32>() - 8.0,
            Ctl::Drop(_, s) => c.drop_w(s).min(280.0),
            Ctl::Slider { also, .. } => 52.0 + 8.0 + 176.0 + also.as_ref().map_or(0.0, |(s, _)| c.btn_w(&Btn::new(s)) + 14.0),
            Ctl::Rule(..) => c.choices_w(&[tr("Captured"), tr("Never captured")]) + 8.0 + BTN_SMALL_H,
        }
    }

    /// A card of rows, each as high as its words need in this language; a control that does not fit beside them goes under them.
    /// Returns the y under the card.
    pub fn card(&mut self, c: &mut Canvas, core: &Core, (x, y, w): (f32, f32, f32), rows: Vec<Row>) -> f32 {
        const PAD: f32 = 18.0;
        let t = &core.theme;
        let inner = w - 2.0 * PAD;
        struct Laid {
            h: f32,
            under: bool,
            /// The width of the words, the height of the line under the label.
            ww: f32,
            sh: f32,
        }
        let mut rows = rows;
        let laid: Vec<Laid> = rows
            .iter_mut()
            .map(|r| {
                let cw = self.ctl_w(c, &r.ctl);
                let beside = inner - cw - 20.0;
                // (a line under the label needs some width, or it takes many)
                let under = (!r.sub.is_empty() && beside < 180.0) || c.text_width(&r.label, Font::Body) > beside;
                let ww = if under { inner } else { beside };
                if r.path {
                    r.sub = middle(&r.sub, ww, |s| c.text_width(s, Font::Small));
                }
                let sw = ww - if r.warn { 20.0 } else { 0.0 };
                let sh = if r.sub.is_empty() { 0.0 } else { c.text_height(&r.sub, sw, Font::Small).ceil() };
                let words = if sh > 0.0 { sh + 22.0 } else { 20.0 };
                Laid { h: if under { words + 28.0 + 10.0 + BTN_H } else { (words + 24.0).max(56.0) }.ceil(), under, ww, sh }
            })
            .collect();
        let card = rect(x, y, w, laid.iter().map(|l| l.h).sum());
        c.card(card);
        let mut y = y;
        for (i, (r, l)) in rows.into_iter().zip(laid).enumerate() {
            if i > 0 {
                c.hline(x + PAD, y, inner, t.sep);
            }
            let q = rect(x + PAD, y, inner, l.h);
            let words = if l.sh > 0.0 { l.sh + 22.0 } else { 20.0 };
            let ty = if l.under { y + 14.0 } else { y + (l.h - words) / 2.0 };
            // (a control that has these words for its name says them: they are not read twice)
            let named = matches!(r.ctl, Ctl::Toggle(..) | Ctl::Key(_) | Ctl::Drop(..) | Ctl::Slider { .. });
            let label = |c: &mut Canvas| c.text(&r.label, rect(q.x, ty, l.ww, 20.0), Font::Body, t.t1, Align::Left);
            if named {
                c.secret(label)
            } else {
                label(c)
            }
            if l.sh > 0.0 {
                let mut b = rect(q.x, ty + 21.0, l.ww, l.sh);
                let ink = if r.warn { warn_ink(t) } else { t.t3 };
                if r.warn {
                    let s = b.cut_left(20.0);
                    c.icon(&ic::WARN, rect(s.x, s.y + 1.0, 14.0, 14.0), ink);
                }
                c.text_block(&r.sub, b, Font::Small, ink);
            }
            let to = if l.under { rect(q.x, ty + words + 10.0, inner, BTN_H) } else { q };
            self.control(c, core, (x, y, w, l.h), to, l.under, r);
            y += l.h;
        }
        y
    }

    /// The control of a row at the right of `to`, at its left when it is under the words. `line`: the whole row.
    fn control(&mut self, c: &mut Canvas, core: &Core, line: (f32, f32, f32, f32), to: Rect, under: bool, row: Row) {
        let area = self.scroll.area;
        let t = &core.theme;
        let w = self.ctl_w(c, &row.ctl).min(to.w);
        let mut q = rect(if under { to.x } else { to.right() - w }, (to.y + (to.h - BTN_H) / 2.0).round(), w, BTN_H);
        match row.ctl {
            Ctl::Words(s) => c.text(&s, q, Font::BodyBold, t.t2, Align::Right),
            Ctl::Toggle(hit, on) => {
                c.toggle(q, &row.label, self.board.st(&hit).on(on), &hit);
                // (the whole row answers)
                self.board.put_in(rect(line.0, line.1, line.2, line.3), hit, area);
            }
            Ctl::Choices(labels, cur, hit) => self.choices(c, q, &row.label, &refs(&labels), cur, &(0..labels.len()).map(hit).collect::<Vec<_>>()),
            Ctl::Key(s) => {
                let st = self.board.st(&Hit::Key).on(self.typing);
                c.btn(q, &Btn::new(&s).named(&i18n::of(&row.label, &s)), st, &Hit::Key);
                self.board.put_in(q, Hit::Key, area);
            }
            Ctl::Buttons(list) => {
                for (s, hit) in list {
                    let b = q.cut_left(c.btn_w(&Btn::new(s)));
                    q.cut_left(8.0);
                    self.button(c, b, &Btn::new(s), hit, false);
                }
            }
            Ctl::Drop(hit, s) => {
                c.drop(q, &row.label, &s, self.board.st(&hit).on(self.wait.as_ref() == Some(&hit)), &hit);
                self.board.put_in(q, hit, area);
            }
            Ctl::Slider { hit, value, v, from, level, also } => {
                if let Some((s, act)) = also {
                    let b = q.cut_left(c.btn_w(&Btn::new(s)));
                    q.cut_left(14.0);
                    self.button(c, b, &Btn::new(s), act, false);
                }
                let left = q.cut_left(52.0);
                c.secret(|c| c.text(&value, left, Font::BodyBold, t.t2, Align::Right));
                q.cut_left(8.0);
                let st = self.board.st(&hit);
                let st = St { down: st.down || self.drag.as_ref().is_some_and(|d| d.0 == hit), ..st };
                c.slider_from(q, &row.label, &value, v, from, st, &hit);
                if let Some(l) = level {
                    let b = rect(q.x + 8.0, q.bottom() - 2.0, q.w - 16.0, 3.0);
                    let l = c.ease(&"level", 0, l.clamp(0.0, 1.0), 0.12);
                    c.fill_round(b, 1.5, t.fill);
                    c.fill_round(rect(b.x, b.y, b.w * l, b.h), 1.5, t.green);
                }
                self.tracks.push((hit.clone(), rect(q.x + 8.0, q.y, q.w - 16.0, q.h)));
                self.board.put_in(q, hit, area);
            }
            Ctl::Rule(exe, take) => {
                let names = [tr("Captured"), tr("Never captured")];
                let cw = c.choices_w(&names);
                self.choices(c, q.cut_left(cw), &row.label, &names, !take as usize, &[Hit::Take(exe.clone(), 0), Hit::Take(exe.clone(), 1)]);
                q.cut_left(8.0);
                let b = rect(q.x, q.y + 2.0, BTN_SMALL_H, BTN_SMALL_H);
                let words = fill(tr("Forget {}"), &[&row.label]);
                self.button(c, b, &Btn { tone: plume_ui::Tone::Ghost, ..Btn::round(&icons::CLOSE, &words) }, Hit::Forget(exe), false);
            }
        }
    }

    /// `what`: what is chosen, for screen readers.
    fn choices(&mut self, c: &mut Canvas, r: Rect, what: &str, labels: &[&str], cur: usize, ids: &[Hit]) {
        let area = self.scroll.area;
        let hot = ids.iter().position(|h| self.board.hover.as_ref() == Some(h));
        for (q, id) in c.choices(r, labels, cur, hot, ids).into_iter().zip(ids) {
            self.board.put_in(q, id.clone(), area);
        }
        c.about(ids.len(), what);
    }

    pub fn above(&mut self, c: &mut Canvas, w: f32, h: f32) {
        if let Some(m) = &mut self.menu {
            m.paint(c, w, h);
        }
    }

    // ---- menus ----

    /// A menu under a control, above it when there is no room.
    fn open(&mut self, under: &Hit, lines: Vec<Option<super::kit::MenuLine<Choice>>>, keyed: bool) {
        let r = self.board.rect_of(under).unwrap_or_default();
        let high = 12.0 + lines.iter().map(|l| if l.is_some() { 32.0 } else { 9.0 }).sum::<f32>();
        let below = r.bottom() + 4.0;
        let y = if below + high > self.view.1 - 8.0 && r.y - 4.0 - high >= 8.0 { r.y - 4.0 } else { below };
        self.menu = Some(Menu::new(pt(r.x, y), lines).keyed(keyed));
    }

    /// The programs that are open, from the one of this place on: as many as the window can show.
    fn add_menu(&mut self, list: &[Game], from: usize, keyed: bool) {
        if list.is_empty() {
            let none = item(None, tr("No other program is open."), Choice::More(0)).off(true);
            return self.open(&Hit::Add, vec![Some(none)], keyed);
        }
        let room = (((self.view.1 - 40.0) / 32.0) as usize).clamp(4, 16);
        let rest = &list[from.min(list.len())..];
        let n = if rest.len() > room { room - 1 } else { rest.len() };
        let mut lines: Vec<_> = rest[..n].iter().map(|g| Some(item(None, if g.name.is_empty() { &g.exe } else { &g.name }, Choice::Add(g.clone())))).collect();
        if n < rest.len() {
            lines.push(None);
            lines.push(Some(item(None, tr("Other programs…"), Choice::More(from + n))));
        }
        self.open(&Hit::Add, lines, keyed);
    }

    fn mic_menu(&mut self, core: &Core) {
        let list = core.mics.as_deref().unwrap_or_default();
        let id = &core.set.mic_id;
        let mut lines = vec![Some(item(None, tr("Windows' default microphone"), Choice::Mic(None)).ticked(id.is_empty()))];
        if !list.is_empty() {
            lines.push(None);
        }
        lines.extend(list.iter().enumerate().map(|(i, m)| Some(item(None, &m.name, Choice::Mic(Some(i))).ticked(m.id == *id))));
        self.open(&Hit::Which, lines, core.win.ring().is_some());
    }

    fn choose(&mut self, what: Choice, keyed: bool, core: &mut Core) {
        match what {
            Choice::Lang(code) => change(core, Part::Look, |s| s.lang = code.into()),
            Choice::Mic(n) => {
                let m = n.and_then(|n| core.mics.as_ref()?.get(n).cloned());
                let (id, name) = m.map(|m| (m.id, m.name)).unwrap_or_default();
                if core.set.mic_id != id {
                    change(core, Part::Capture, |s| (s.mic_id, s.mic_name) = (id, name));
                }
            }
            Choice::Add(g) => core.ask(Do::Rule { exe: g.exe, name: g.name, take: Some(true) }),
            Choice::More(from) => {
                let list = others(core.running.as_deref().unwrap_or_default(), &core.set);
                self.add_menu(&list, from, keyed);
            }
        }
    }

    // ---- the key ----

    fn type_key(&mut self, on: bool, core: &mut Core, cx: &mut Cx) {
        if on == self.typing {
            return;
        }
        self.typing = on;
        self.refused = None;
        core.ask(Do::Typing(on));
        // (Print Screen, and a key that another program holds, never come to the window: they are looked at)
        let look = on && !keys::off_for_test();
        if look {
            self.look_keys();
        }
        cx.timer(KEYS, look.then_some(40));
        cx.repaint();
    }

    /// The keys pressed since the last look that could be the one chosen.
    fn look_keys(&mut self) -> Vec<u16> {
        let can = |vk: &u16| keys::typed(*vk, true, false, false, false).is_some();
        // (the mouse comes to the window by itself)
        let now: Vec<(u16, i16)> = (0x08u16..0xFE).filter(can).map(|vk| (vk, unsafe { GetAsyncKeyState(vk as i32) })).collect();
        let new = now.iter().filter(|(vk, s)| *s != 0 && !self.down.contains(vk)).map(|k| k.0).collect();
        self.down = now.iter().filter(|k| k.1 < 0).map(|k| k.0).collect();
        new
    }

    /// A key, or a button of the mouse, while the field is open.
    fn take(&mut self, vk: u16, m: Mods, core: &mut Core, cx: &mut Cx) {
        match typed(vk, m, sys::win_down()) {
            Typed::Wait => {}
            Typed::No(why) => {
                self.refused = Some(why);
                plume_ui::access::say(cx.window.hwnd, why);
            }
            t => {
                self.type_key(false, core, cx);
                let code = if let Typed::Key(k) = t { k.code() } else { String::new() };
                core.set.key_save = code;
                core.ask(Do::Changed(Part::Key));
            }
        }
        cx.repaint();
    }

    /// True: the event was for the field.
    fn typing(&mut self, ev: &Event, core: &mut Core, cx: &mut Cx) -> bool {
        match ev {
            // (Alt+F4 still closes the window, and Tab still goes on)
            Event::Key { vk: 0x73, mods, .. } if mods.alt && !mods.ctrl && !mods.shift => self.type_key(false, core, cx),
            Event::Key { vk: 0x09, mods, .. } if !mods.ctrl && !mods.alt => self.type_key(false, core, cx),
            Event::Key { vk, mods, .. } => {
                cx.handled();
                if *vk == 0x1B {
                    self.type_key(false, core, cx)
                } else {
                    self.take(*vk, *mods, core, cx)
                }
                return true;
            }
            Event::MouseDown { button, mods, .. } if !matches!(button, Button::Left | Button::Right) => {
                let vk = match button {
                    Button::Middle => 0x04,
                    Button::Back => 0x05,
                    _ => 0x06,
                };
                self.take(vk, *mods, core, cx);
                return true;
            }
            // (a press elsewhere leaves the field, and does what it does; on the field, its own release closes it)
            Event::MouseDown { p, .. } if self.board.at(*p) != Some(&Hit::Key) => self.type_key(false, core, cx),
            Event::Active(false) => self.type_key(false, core, cx),
            Event::Timer(KEYS) => {
                // (never the keys typed in another program)
                if cx.window.is_active()
                    && let Some(vk) = self.look_keys().first()
                {
                    self.take(*vk, plume_ui::window::mods_for(*vk), core, cx);
                }
                return true;
            }
            _ => {}
        }
        false
    }

    // ---- events ----

    pub fn enter(&mut self, core: &mut Core) {
        self.room.read(core.set.save_dir());
        if core.set.mic {
            core.ask(Do::Lists);
        }
    }

    pub fn leave(&mut self, core: &mut Core, cx: &mut Cx) {
        self.type_key(false, core, cx);
        self.listen(false, core);
        self.menu = None;
        self.drag = None;
        self.wait = None;
        self.board.hover = None;
        self.board.pressed = None;
    }

    pub fn modal(&self) -> bool {
        self.menu.is_some()
    }

    pub fn over(&self, p: Pt) -> Option<Cursor> {
        if self.menu.is_some() || self.scroll.over(p) {
            return Some(Cursor::Arrow);
        }
        self.board.at(p).map(|_| Cursor::Hand)
    }

    /// The level of the microphone is read often, or no longer.
    fn listen(&mut self, on: bool, core: &Core) {
        if on != self.level {
            self.level = on;
            core.win.timer(LEVEL, on.then_some(150));
        }
    }

    fn drag_to(&mut self, p: Pt) {
        if let Some((hit, v)) = &mut self.drag
            && let Some((_, r)) = self.tracks.iter().find(|t| t.0 == *hit)
        {
            *v = ((p.x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0);
        }
    }

    /// The slider is let go: what it says counts from now on (not before: each change starts the capture again).
    fn drop_drag(&mut self, core: &mut Core) {
        match self.drag.take() {
            Some((Hit::Gain, v)) => change(core, Part::Capture, |s| s.mic_gain = gain_at(v)),
            Some((Hit::Volume, v)) => change(core, Part::Other, |s| s.volume = (v * 100.0).round() as u32),
            _ => {}
        }
    }

    /// True: the event is used.
    pub fn event(&mut self, ev: &Event, core: &mut Core, cx: &mut Cx) -> bool {
        // (a window put in the taskbar is not drawn any more: the drawing would not stop it)
        if matches!(ev, Event::Active(false)) {
            self.listen(false, core);
        }
        if let Some(m) = &mut self.menu {
            match m.event(ev, cx) {
                Menued::Open => {}
                Menued::Shut => self.menu = None,
                Menued::Chosen(a) => {
                    self.menu = None;
                    self.choose(a, matches!(ev, Event::Key { .. }), core);
                }
            }
            return true;
        }
        if self.typing && self.typing(ev, core, cx) {
            return true;
        }
        match ev {
            Event::MouseMove { p, .. } if self.drag.is_some() => {
                self.drag_to(*p);
                cx.repaint();
                return true;
            }
            Event::MouseDown { p, button: Button::Left, .. } => {
                if let Some(h @ (Hit::Gain | Hit::Volume)) = self.board.at(*p) {
                    self.drag = Some((h.clone(), 0.0));
                    self.drag_to(*p);
                }
            }
            Event::MouseUp { button: Button::Left, .. } if self.drag.is_some() => self.drop_drag(core),
            Event::Active(on) => {
                self.drop_drag(core);
                // (what was plugged in or freed meanwhile)
                if *on {
                    self.enter(core);
                }
            }
            Event::Timer(LEVEL) => core.ask(Do::Loud),
            _ => {}
        }
        if self.scroll.event(ev, cx) {
            return true;
        }
        // (the arrows move the page when no control has them)
        if let Event::Key { vk: vk @ (0x26 | 0x28), .. } = ev {
            let max = (self.scroll.content - self.scroll.area.h).max(0.0);
            self.scroll.top = (self.scroll.top + if *vk == 0x28 { 60.0 } else { -60.0 }).clamp(0.0, max);
            cx.repaint();
            return true;
        }
        match self.board.mouse(ev, cx) {
            // (of a double click each press counts once: 2 comes in addition)
            Did::Click(h, 1) => self.act(h, core, cx),
            _ => return false,
        }
        true
    }

    fn act(&mut self, h: Hit, core: &mut Core, cx: &mut Cx) {
        self.wait = None;
        match h {
            Hit::On => core.ask(Do::On(!core.set.on)),
            Hit::Length(i) => change(core, Part::Length, |s| s.length = LENGTHS[i]),
            Hit::Key => self.type_key(!self.typing, core, cx),
            Hit::Sharp(i) => change(core, Part::Capture, |s| s.sharp = SHARPS[i].into()),
            Hit::Tall(i) => change(core, Part::Capture, |s| s.tall = TALLS[i]),
            Hit::Stretch => change(core, Part::Capture, |s| s.stretch = !s.stretch),
            Hit::Fps(i) => change(core, Part::Capture, |s| s.fps = FPS[i]),
            Hit::Pointer => change(core, Part::Capture, |s| s.pointer = !s.pointer),
            Hit::Sound(i) => change(core, Part::Capture, |s| s.sound = SOUNDS[i].into()),
            Hit::Mic => {
                change(core, Part::Capture, |s| s.mic = !s.mic);
                if core.set.mic {
                    core.ask(Do::Lists);
                }
            }
            Hit::Apart => change(core, Part::Capture, |s| s.apart = !s.apart),
            Hit::Which | Hit::Add => {
                // (read again each time: the program may have just been opened, the microphone just plugged in)
                core.running = None;
                self.wait = Some(h);
                core.ask(Do::Lists);
            }
            Hit::Take(exe, i) => {
                if let Some(r) = core.set.games.iter().find(|r| r.exe == exe && r.take != (i == 0)) {
                    let name = r.name.clone();
                    core.ask(Do::Rule { exe, name, take: Some(i == 0) });
                }
            }
            Hit::Forget(exe) => core.ask(Do::Rule { exe, name: String::new(), take: None }),
            // (a game being kept is not concerned: its capture is not started again)
            Hit::Screen => change(core, Part::Other, |s| s.screen = !s.screen),
            Hit::Chime => change(core, Part::Other, |s| s.chime = !s.chime),
            Hit::Hear => chime::saved(core.set.volume),
            Hit::Toast => change(core, Part::Other, |s| s.toast = !s.toast),
            Hit::Folder => core.ask(Do::PickFolder),
            Hit::Open => core.ask(Do::OpenFolder),
            Hit::Usual => change(core, Part::Folder, |s| s.folder = String::new()),
            Hit::Small(i) => change(core, Part::Other, |s| s.small_mb = SMALLS[i]),
            Hit::Autostart => core.ask(Do::Autostart(!core.autostart)),
            Hit::Theme(i) => change(core, Part::Look, |s| s.theme = THEMES[i].into()),
            Hit::Lang => {
                let cur = language_at(&core.set.lang);
                let lines = languages().into_iter().enumerate().map(|(i, (code, name))| Some(item(None, name, Choice::Lang(code)).ticked(i == cur)));
                self.open(&Hit::Lang, lines.collect(), cx.window.ring().is_some());
            }
            Hit::Try => core.ask(Do::Try),
            Hit::Start => core.ask(Do::Started),
            Hit::Gain | Hit::Volume => {}
        }
        cx.repaint();
    }

    #[cfg(feature = "test-hook")]
    pub fn targets(&self) -> Vec<(String, Rect)> {
        let mut v = self.board.targets();
        v.extend(self.menu.iter().flat_map(|m| m.targets()));
        v
    }

    #[cfg(feature = "test-hook")]
    pub fn describe(&self) -> serde_json::Value {
        serde_json::json!({
            "typing": self.typing, "refused": self.refused, "menu": self.menu.is_some(), "scroll": [self.scroll.top, self.scroll.content, self.scroll.area.h],
            "drag": self.drag.as_ref().map(|d| d.1), "level": self.level, "room": self.room.known().map(|n| n.is_some()),
        })
    }
}

/// Changes a setting. Nothing happens when it already was so: a capture is not started again for nothing.
fn change(core: &mut Core, part: Part, f: impl FnOnce(&mut Settings)) {
    let mut new = core.set.clone();
    f(&mut new);
    if new == core.set {
        return;
    }
    core.set = new;
    core.ask(Do::Changed(part));
    let going = matches!(core.live.state, State::Starting | State::Ready | State::Away);
    if part == Part::Capture && going && core.live.held >= 1.0 {
        core.say(tr("The last moments of the game start again from zero."));
    }
}

fn refs(v: &[String]) -> Vec<&str> {
    v.iter().map(String::as_str).collect()
}

/// The colour of what needs attention, dark or light enough to be read.
pub fn warn_ink(t: &plume_ui::Theme) -> Color {
    readable(t.orange, t.bg)
}

/// What is to be known of the microphone in use: it is not there, or what a headset of Bluetooth does to the sound.
/// None too while the list is not known.
fn mic_wrong(list: Option<&[Mic]>, id: &str) -> Option<&'static str> {
    let list = list?;
    let chosen = list.iter().find(|m| m.id == id);
    match () {
        _ if list.is_empty() => Some(tr("No microphone is plugged in.")),
        _ if chosen.is_none() && !id.is_empty() => Some(tr("This microphone is not plugged in: the default one takes its place.")),
        _ if chosen.or(list.iter().find(|m| m.usual)).is_some_and(|m| m.bluetooth) => {
            Some(tr("While this microphone is in use, Windows lowers the sound of the headset to that of a phone call."))
        }
        _ => None,
    }
}

// ---- the page ----

#[derive(Default)]
pub struct SettingsPage {
    form: Form,
}

/// The groups of the page, each one a card.
impl SettingsPage {
    fn clips(&self, core: &Core) -> Vec<Row> {
        vec![
            row(tr("Keep the last moments of games"), tr("In memory only, until you press the key."), Ctl::Toggle(Hit::On, core.set.on)),
            self.form.row_length(core),
            self.form.row_key(core),
        ]
    }

    fn picture(&self, core: &Core) -> Vec<Row> {
        let s = &core.set;
        let sharps = [tr("Lighter"), tr("Normal"), tr("Best")].map(String::from).to_vec();
        let talls = TALLS.iter().map(|n| if *n == 0 { tr("Same as the game").to_string() } else { format!("{n}p") }).collect();
        let words = if s.tall == 0 { tr("About {} a minute in 1080p.") } else { tr("About {} a minute.") };
        let weight = fill(words, &[&files::size_text(memory_for(s, 60))]);
        let mut v = vec![
            row(tr("Quality"), weight, Ctl::Choices(sharps, at(&SHARPS, &s.sharp.as_str()), Hit::Sharp)),
            row(tr("Height at most"), "", Ctl::Choices(talls, at(&TALLS, &s.tall), Hit::Tall)),
            row(
                tr("Same shape as on the screen"),
                tr("A game in 4:3 that your screen stretches is stretched in the clip too."),
                Ctl::Toggle(Hit::Stretch, s.stretch),
            ),
            row(tr("Frames per second"), "", Ctl::Choices(FPS.iter().map(|n| format!("{n} fps")).collect(), at(&FPS, &s.fps), Hit::Fps)),
        ];
        // (Windows 10 gives the pictures without it)
        if grab::without_border_here() {
            v.push(row(tr("Show the pointer"), "", Ctl::Toggle(Hit::Pointer, s.pointer)));
        }
        v
    }

    /// The rows, and whether the level of the microphone moves in one of them.
    fn sound(&self, core: &Core) -> (Vec<Row>, bool) {
        let s = &core.set;
        let labels = [tr("Everything"), tr("The game only"), tr("Nothing")].map(String::from).to_vec();
        let sub = match s.sound.as_str() {
            "game" if !sound::programs_apart() => tr("On this Windows, it may crackle after a while."),
            "game" if s.screen => tr("Without a game, the main screen is captured with everything you hear."),
            "all" => tr("Calls and music too, not only the game."),
            _ => "",
        };
        let mut v = vec![row(tr("What is heard"), sub, Ctl::Choices(labels, at(&SOUNDS, &s.sound.as_str()), Hit::Sound)), self.form.row_mic(core, false)];
        if !s.mic {
            return (v, false);
        }
        let name = if s.mic_id.is_empty() { tr("Windows' default microphone") } else { &s.mic_name };
        let wrong = mic_wrong(core.mics.as_deref(), &s.mic_id);
        // (of the usual one, its name)
        let usual = || core.mics.iter().flatten().find(|m| m.usual && s.mic_id.is_empty()).map_or("", |m| m.name.as_str());
        v.push(row(tr("Which microphone"), wrong.unwrap_or_else(usual), Ctl::Drop(Hit::Which, name.into())).warn(wrong.is_some()));
        // (alone in the clip, the voice is as it is, on the only track there is)
        if s.sound == "none" {
            return (v, false);
        }
        let g = self.form.drag.as_ref().filter(|d| d.0 == Hit::Gain).map_or(s.mic_gain, |d| gain_at(d.1));
        let ready = core.live.state == State::Ready;
        let level = ready.then(|| core.live.loud[1] * g as f32 / 100.0);
        v.push(row(
            tr("Loudness of the voice"),
            "",
            Ctl::Slider { hit: Hit::Gain, value: i18n::percent(g), v: g as f32 / GAIN, from: 100.0 / GAIN, level, also: None },
        ));
        v.push(row(
            tr("The voice on a track of its own"),
            tr("For editing: your voice alone, beside the track that has everything."),
            Ctl::Toggle(Hit::Apart, s.apart),
        ));
        (v, ready)
    }

    fn games(&self, core: &Core) -> Vec<Row> {
        let list = sorted(&core.set);
        let twice = |name: &str| list.iter().filter(|g| g.0 == name).count() > 1;
        let mut v = vec![row(
            tr("Games are recognized by themselves"),
            tr("Add a game that was missed, or a program to ignore."),
            Ctl::Drop(Hit::Add, tr("Add a program that is open").into()),
        )];
        v.extend(list.iter().map(|(name, exe, take)| row(name, if twice(name) { exe } else { "" }, Ctl::Rule(exe.clone(), *take))));
        let sub = tr("Everything on the screen can then be in a clip: messages, passwords, private pages.");
        v.push(row(tr("Capture the main screen when no game runs"), sub, Ctl::Toggle(Hit::Screen, core.set.screen)));
        v
    }

    fn saved(&self, core: &Core) -> Vec<Row> {
        let s = &core.set;
        let mut v = vec![row(tr("Play a sound"), "", Ctl::Toggle(Hit::Chime, s.chime))];
        if s.chime {
            let n = self.form.drag.as_ref().filter(|d| d.0 == Hit::Volume).map_or(s.volume, |d| (d.1 * 100.0).round() as u32);
            let also = Some((tr("Hear it"), Hit::Hear));
            v.push(row(tr("Its volume"), "", Ctl::Slider { hit: Hit::Volume, value: i18n::percent(n), v: n as f32 / 100.0, from: 0.0, level: None, also }));
        }
        v.push(row(tr("Show a message over the game"), tr("In a corner, for two seconds. It is never in the clips."), Ctl::Toggle(Hit::Toast, s.toast)));
        v
    }

    fn files(&self, core: &Core) -> Vec<Row> {
        let s = &core.set;
        let (path, lost) = self.form.folder(core);
        let mut list = vec![(tr("Change…"), Hit::Folder), (tr("Open"), Hit::Open)];
        if !s.folder.is_empty() {
            list.insert(1, (tr("Usual folder"), Hit::Usual));
        }
        let free = self.form.room.known().flatten();
        let left = free.map_or("…".into(), files::size_text);
        let little = free.is_some_and(|n| n < LITTLE);
        let sizes = SMALLS.iter().map(|n| files::size_text((*n as u64) << 20)).collect();
        let mut v = vec![Row { path: true, ..row(tr("The clips go to"), path, Ctl::Buttons(list)) }];
        match lost {
            Some([what, meanwhile]) => v.push(row(what, meanwhile, Ctl::Words(String::new())).warn(true)),
            None => v.push(row(tr("Room left on this disk"), if little { tr("The disk is nearly full.") } else { "" }, Ctl::Words(left)).warn(little)),
        }
        v.push(row(tr("Small copies weigh at most"), tr("Discord without Nitro takes 20 MB."), Ctl::Choices(sizes, at(&SMALLS, &s.small_mb), Hit::Small)));
        v
    }

    fn app(&self, core: &Core) -> Vec<Row> {
        let themes = [tr("System"), tr("Dark"), tr("Light")].map(String::from).to_vec();
        let lang = languages()[language_at(&core.set.lang)].1;
        vec![
            self.form.row_autostart(core),
            row(tr("Theme"), "", Ctl::Choices(themes, at(&THEMES, &core.set.theme.as_str()), Hit::Theme)),
            row(tr("Language"), "", Ctl::Drop(Hit::Lang, lang.into())),
        ]
    }
}

/// Three figures side by side: what the app costs now. Returns the y under the card.
fn costs(c: &mut Canvas, core: &Core, (x, y, w): (f32, f32, f32)) -> f32 {
    let t = &core.theme;
    let card = rect(x, y, w, 106.0);
    c.card(card);
    let k: Option<Cost> = core.live.cost;
    // (the website's pictures: with the weight of a real game, as in the card on the left)
    #[cfg(feature = "test-hook")]
    let k = k.map(|k| if std::env::var_os("PLUME_REPLAY_SAMPLE").is_some() { Cost { memory: k.memory + core.live.bytes, ..k } } else { k });
    let say = |f: &dyn Fn(Cost) -> String| k.map_or("…".to_string(), f);
    let columns = [
        (tr("Processor"), say(&|k| percent(k.cpu)), tr("of all its cores").to_string()),
        (tr("Graphics card"), say(&|k| percent(k.gpu)), fill(tr("video part: {}"), &[&say(&|k| percent(k.encode))])),
        (tr("Memory"), say(&|k| files::size_text(k.memory)), tr("with what is kept").to_string()),
    ];
    let each = w / 3.0;
    for (i, (name, figure, more)) in columns.into_iter().enumerate() {
        let q = rect(x + i as f32 * each + 18.0, y, each - 28.0, card.h);
        if i > 0 {
            c.vline(x + i as f32 * each, y + 18.0, card.h - 36.0, t.sep);
        }
        c.text(name, rect(q.x, y + 14.0, q.w, 18.0), Font::Small, t.t3, Align::Left);
        let r = rect(q.x, y + 33.0, q.w, 32.0);
        draw::text(c, &figure, r, 23.0, 600, t.t1, Align::Left);
        c.note(r, Role::Text, &figure, St::default(), &("cost", i));
        c.text(&more, rect(q.x, y + 69.0, q.w, 18.0), Font::Small, t.t3, Align::Left);
    }
    card.bottom()
}

/// A few small words under a card. Returns the y under them.
fn note(c: &mut Canvas, core: &Core, (x, y, w): (f32, f32, f32), words: &str) -> f32 {
    let h = c.text_height(words, w - 36.0, Font::Small);
    c.text_block(words, rect(x + 18.0, y + 8.0, w - 36.0, h), Font::Small, core.theme.t3);
    y + 8.0 + h
}

impl Page for SettingsPage {
    fn paint(&mut self, c: &mut Canvas, r: Rect, core: &mut Core, cx: &mut PaintCx) {
        self.form.begin(cx.w, cx.h, core);
        let w = (r.w - 2.0 * PAGE_PAD).min(WIDE);
        let x = r.x + PAGE_PAD;
        let top = c.page_title(x, TITLE_H, w, tr("Settings"), "");
        let area = rect(r.x, top, r.w, r.h - top);
        let begin = self.form.scroll.begin(area);
        let mut y = begin;
        c.clip(area);

        y = c.group_title(x, y, w, tr("Clips"));
        let rows = self.clips(core);
        y = self.form.card(c, core, (x, y, w), rows) + GAP;

        y = c.group_title(x, y, w, tr("Picture"));
        let rows = self.picture(core);
        y = self.form.card(c, core, (x, y, w), rows) + GAP;

        y = c.group_title(x, y, w, tr("Sound"));
        let (rows, mut level) = self.sound(core);
        let end = self.form.card(c, core, (x, y, w), rows);
        // (the level is worth being followed only while it is looked at)
        level &= cx.active && y < area.bottom() && end > area.y;
        y = end + GAP;

        y = c.group_title(x, y, w, tr("Games"));
        let rows = self.games(core);
        y = self.form.card(c, core, (x, y, w), rows) + GAP;

        y = c.group_title(x, y, w, tr("When a clip is saved"));
        let rows = self.saved(core);
        y = self.form.card(c, core, (x, y, w), rows) + GAP;

        y = c.group_title(x, y, w, tr("Files"));
        let rows = self.files(core);
        y = self.form.card(c, core, (x, y, w), rows);
        y = note(c, core, (x, y, w), tr("Plume Replay never deletes a clip by itself.")) + GAP;

        y = c.group_title(x, y, w, tr("What it costs"));
        y = costs(c, core, (x, y, w));
        // (not from the figures: the words would change each time the page moves)
        let idle = matches!(core.live.state, State::Off | State::Waiting | State::Ask(_)) && core.making.is_none();
        let words = if idle {
            tr("Measured now, for Plume Replay alone. No game is being captured: what you see is only this window.")
        } else {
            tr("Measured now, every two seconds, for Plume Replay alone, this window included.")
        };
        y = note(c, core, (x, y, w), words) + GAP;

        y = c.group_title(x, y, w, "Plume Replay");
        let rows = self.app(core);
        y = self.form.card(c, core, (x, y, w), rows);
        y = note(c, core, (x, y, w), tr("Nothing is sent anywhere: Plume Replay never uses the network."));
        y = note(c, core, (x, y - 4.0, w), &fill(tr("Version {}. Its updates come with Plume Suite."), &[plume_update::VERSION.as_str()])) + GAP;

        c.unclip();
        self.form.scroll.end(c, y - begin, "settings");
        // (what passes under the title goes behind a line)
        let under = c.ease(&"settings line", 0, (self.form.scroll.top > 1.0) as u8 as f32, 0.12);
        c.hline(area.x, area.y, area.w, core.theme.sep.fade(under));
        self.form.listen(level, core);
    }

    fn above(&mut self, c: &mut Canvas, w: f32, h: f32, _core: &mut Core) {
        self.form.above(c, w, h);
    }

    fn modal(&self) -> bool {
        self.form.modal()
    }

    fn event(&mut self, ev: &Event, core: &mut Core, cx: &mut Cx) {
        if !self.form.event(ev, core, cx) && matches!(ev, Event::Key { vk: 0x1B, repeat: false, .. }) {
            core.ask(Do::Go(Where::Clips));
        }
    }

    fn over(&self, p: Pt) -> Option<Cursor> {
        self.form.over(p)
    }

    fn enter(&mut self, _at: Where, core: &mut Core, _cx: &mut Cx) {
        self.form.scroll.top = 0.0;
        self.form.enter(core);
    }

    fn leave(&mut self, core: &mut Core, cx: &mut Cx) {
        self.form.leave(core, cx);
    }

    #[cfg(feature = "test-hook")]
    fn targets(&self) -> Vec<(String, Rect)> {
        self.form.targets()
    }

    #[cfg(feature = "test-hook")]
    fn describe(&self) -> serde_json::Value {
        self.form.describe()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Rule;

    const NONE: Mods = Mods { ctrl: false, shift: false, alt: false };

    #[test]
    fn what_is_typed() {
        let alt = Mods { alt: true, ..NONE };
        assert_eq!(typed(0x12, alt, false), Typed::Wait, "Alt, then the rest");
        assert_eq!(typed(0x5B, NONE, true), Typed::Wait);
        let Typed::Key(k) = typed(0x77, alt, false) else { panic!() };
        assert_eq!(k.code(), "Alt+F8");
        assert!(matches!(typed(0x53, NONE, true), Typed::Key(_)), "Win+S");
        assert_eq!((typed(0x08, NONE, false), typed(0x2E, NONE, false)), (Typed::Clear, Typed::Clear));
        // what may not be: said, and the field stays open
        for vk in [0x41, 0x31, 0x20] {
            assert!(matches!(typed(vk, Mods { shift: true, ..NONE }, false), Typed::No(w) if w.starts_with("Add Ctrl")), "{vk:x}");
        }
        assert!(matches!(typed(0x7B, NONE, false), Typed::No(w) if w.contains("F12")));
        assert!(matches!(typed(0x0D, alt, false), Typed::No(w) if w.starts_with("This key")));
    }

    /// Every choice of the settings file can be reached, and each default is one of them.
    #[test]
    fn every_choice_is_offered() {
        let s = Settings::default();
        assert_eq!(LENGTHS[at(&LENGTHS, &s.length)], s.length);
        assert_eq!(SHARPS[at(&SHARPS, &s.sharp.as_str())], s.sharp);
        assert_eq!(TALLS[at(&TALLS, &s.tall)], s.tall);
        assert_eq!(FPS[at(&FPS, &s.fps)], s.fps);
        assert_eq!(SOUNDS[at(&SOUNDS, &s.sound.as_str())], s.sound);
        assert_eq!(SMALLS[at(&SMALLS, &s.small_mb)], s.small_mb);
        assert_eq!(THEMES[at(&THEMES, &s.theme.as_str())], s.theme);
        assert_eq!((SHARPS.len(), SOUNDS.len()), (3, 3), "as many as their words in the page");
        let langs = languages();
        assert_eq!(langs[language_at(&s.lang)].0, "system");
        for (i, (_, code, name)) in plume_ui::lang::ALL.iter().enumerate() {
            assert_eq!((langs[i + 1], language_at(code)), ((*code, *name), i + 1));
        }
        assert_eq!(language_at("klingon"), 0);
        // the loudness: both ends, and the middle is easy to find again
        assert_eq!([0.0, 0.49, 0.5, 0.51, 1.0].map(gain_at), [0, 100, 100, 100, 200]);
        assert_eq!((gain_at(0.52), gain_at(0.48)), (105, 95), "a step of the arrows is a change");
    }

    #[test]
    fn figures_that_do_not_lie() {
        crate::i18n::set("en");
        assert_eq!([0.0, 0.004, 0.02, 0.1, 1.25, 9.96, 42.4].map(percent), ["0", "0", "< 0.1", "0.1", "1.2", "10", "42"].map(|s| format!("{s}\u{a0}%")));
    }

    #[test]
    fn a_long_path_keeps_its_ends() {
        let wide = |s: &str| s.chars().count() as f32;
        assert_eq!(middle("D:\\Clips", 20.0, wide), "D:\\Clips");
        let p = "C:\\Users\\someone\\OneDrive\\Vidéos\\Plume Replay";
        let m = middle(p, 24.0, wide);
        assert_eq!(m.chars().count(), 24, "{m}");
        assert!(m.starts_with("C:\\") && m.ends_with("Plume Replay") && m.contains('…'), "{m}");
        assert_eq!(middle(p, 0.5, wide), "…");
        assert_eq!(middle("", -1.0, wide), "", "no room at all, nothing to show");
    }

    #[test]
    fn what_is_wrong_with_the_microphone() {
        let mic = |id: &str, usual, bluetooth| Mic { id: id.into(), name: id.into(), usual, bluetooth };
        let (desk, headset) = (mic("desk", true, false), mic("headset", false, true));
        let says = |list: Option<&[Mic]>, id, start: &str| mic_wrong(list, id).is_some_and(|w| w.starts_with(start));
        let both = [desk.clone(), headset.clone()];
        assert_eq!(mic_wrong(None, "headset"), None, "nothing is said before the list is known");
        assert!(says(Some(&[]), "", "No microphone") && says(Some(&[]), "desk", "No microphone"));
        assert_eq!((mic_wrong(Some(&both), ""), mic_wrong(Some(&both), "desk")), (None, None));
        assert!(says(Some(&both), "headset", "While this"));
        assert!(says(Some(&[desk]), "headset", "This microphone is not"));
        assert!(says(Some(&[Mic { usual: true, ..headset }]), "", "While this"), "the usual one is a headset");
    }

    #[test]
    fn the_programs() {
        let rule = |exe: &str, name: &str, take| Rule { exe: exe.into(), name: name.into(), take };
        let s = Settings { games: vec![rule("z.exe", "alpha", true), rule("b.exe", "", false), rule("c.exe", "Beta", true)], ..Default::default() };
        assert_eq!(sorted(&s).iter().map(|g| g.1.as_str()).collect::<Vec<_>>(), ["z.exe", "b.exe", "c.exe"]);
        let mut later = s.clone();
        later.rule("z.exe", "alpha", false);
        assert_eq!(sorted(&later)[0], ("alpha".into(), "z.exe".into(), false), "it stays where it is");
        let g = |exe: &str, name: &str| Game { exe: exe.into(), name: name.into(), ..Default::default() };
        let open = others(&[g("d.exe", "Delta"), g("c.exe", "Beta"), g("a.exe", "april"), g("d.exe", "Delta 2")], &s);
        assert_eq!(open.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["april", "Delta"]);
    }
}
