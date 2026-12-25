//! The sidebar: what Plume Replay is doing now, which clips are shown (all, the favourites, one game), the room they
//! take, the settings.

use super::{
    Core, Do, LOGO, LOGO_KEY, Pick, State, Where,
    flow::length_text,
    kit::{Board, Did, Scroll},
    trouble,
};
use crate::{
    draw::{self, ic},
    engine::Trouble,
    files,
    i18n::{fill, tr},
    keys::{Held, Hotkey},
    msg::{self, Msg},
    pix,
};
use plume_ui::{
    Align, Btn, Canvas, Color, Cursor, Cx, Event, Font, PaintCx, Pt, Rect, Role, Theme,
    icons::{self, Icon, Part},
    parts::{self, BTN_SMALL_H, NAV_H, SIDEBAR_W, TITLE_H},
    rect,
};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    /// What is wrong, or missing: a click opens the settings.
    Fix,
    Sound,
    // (not named as those of the pages: the kit tells one control from another by this name)
    NoKey,
    Save,
    TurnOn,
    Yes,
    No,
    Clips,
    Stars,
    Game(usize),
    Settings,
}

/// The left edge of everything in the sidebar, and its width.
const X: f32 = 10.0;
const W: f32 = SIDEBAR_W - 2.0 * X;
/// Between the card of the state and its words.
const PAD: f32 = 14.0;
/// From one entry to the next.
const STEP: f32 = NAV_H + 2.0;
/// Below this, the room left on the disk is worth being noticed.
const TIGHT: u64 = 3 << 30;

/// A ring crossed out: turned off.
const CROSSED: Icon = Icon { name: "replay_crossed", vb: 16.0, parts: &[Part::C(8.0, 8.0, 5.6), Part::P("M4.1 11.9 11.9 4.1")] };

/// The room left on the disk of the clips. A disk that sleeps or a network may take seconds to answer: it is asked by a
/// thread, never by the one of the window.
#[derive(Default)]
struct Room {
    asked: Option<(Instant, PathBuf, u64)>,
    free: Arc<AtomicU64>,
    busy: Arc<AtomicBool>,
}

impl Room {
    /// The free bytes, as far as known. Asked again once a minute, and when the clips take more or less room.
    fn free(&mut self, core: &Core, total: u64) -> Option<u64> {
        let folder = core.library.folder();
        let known = self.asked.as_ref().is_some_and(|(t, f, n)| t.elapsed() < Duration::from_secs(60) && f == folder && *n == total);
        if !known && !self.busy.swap(true, Relaxed) {
            if self.asked.as_ref().is_some_and(|a| a.1 != folder) {
                self.free.store(0, Relaxed);
            }
            self.asked = Some((Instant::now(), folder.into(), total));
            let (folder, free, busy) = (folder.to_path_buf(), self.free.clone(), self.busy.clone());
            std::thread::spawn(move || {
                // (0: not known)
                let new = files::free_space(&folder).map_or(0, |n| n.max(1));
                let old = free.swap(new, Relaxed);
                busy.store(false, Relaxed);
                if old != new {
                    msg::post(Msg::Wake);
                }
            });
        }
        Some(self.free.load(Relaxed)).filter(|n| *n > 0)
    }
}

/// What is made from the clips, and from which state of the library.
#[derive(Default)]
struct Counts {
    of: Option<(u64, PathBuf)>,
    all: usize,
    stars: usize,
    bytes: u64,
    games: Vec<(String, usize)>,
}

#[derive(Default)]
pub struct Side {
    board: Board<Hit>,
    scroll: Scroll,
    counts: Counts,
    room: Room,
    /// The game the keyboard is on, in their list.
    cur: Option<usize>,
    /// The one drawn as the stop of Tab.
    stop: Option<usize>,
}

/// The seconds kept and the memory they take: "0:34 of 1 min · 78 MB" while it fills, then "1 min · 148 MB".
fn kept(held: f32, length: u32, bytes: u64, going: bool) -> String {
    let size = files::size_text(bytes);
    // (what is kept is cut at whole pictures: it is full a little before its length)
    if held >= length as f32 - 1.0 {
        format!("{} · {size}", length_text(length))
    } else if going {
        fill(tr("{} of {} · {}"), &[&draw::clock(held as f64), &length_text(length), &size])
    } else {
        format!("{} · {size}", draw::clock(held as f64))
    }
}

/// The state as a shape: it is never said by a colour alone.
fn shape(c: &mut Canvas, s: &State, q: Rect, t: &Theme) {
    let ring = |c: &mut Canvas, col: Color| c.stroke_round(q.inset(0.5), q.h / 2.0, col, 2.0);
    match s {
        State::Off => c.icon(&CROSSED, q.inset(-2.0), t.t3),
        State::Waiting | State::Ask(_) | State::Starting => ring(c, t.t3),
        State::Ready => c.fill_round(q.inset(1.0), q.h / 2.0, t.green),
        State::Over => c.fill_round(q.inset(1.0), q.h / 2.0, t.t3),
        State::Away => {
            for x in [2.0, 7.0] {
                c.fill_round(rect(q.x + x, q.y + 1.0, 3.0, q.h - 2.0), 1.5, t.t2);
            }
        }
        State::Wrong(_) => c.icon(&ic::WARN, q.inset(-2.0), t.orange),
    }
}

impl Side {
    /// `at`: the page shown.
    pub fn paint(&mut self, c: &mut Canvas, h: f32, at: Where, core: &mut Core, cx: &mut PaintCx) {
        self.board.clear();
        c.sidebar(h);
        c.app_name(18.0, SIDEBAR_W - 30.0, "Plume Replay", cx.active, LOGO_KEY, || pix::png_source(LOGO));
        self.count(core);
        let mut y = self.status(c, core, TITLE_H + 6.0) + 14.0;

        let here = at == Where::Clips;
        let number = |n: usize| if n > 0 { n.to_string() } else { String::new() };
        let list =
            [(&ic::CLIPS, tr("All clips"), self.counts.all, Pick::All, Hit::Clips), (&ic::STAR, tr("Favourites"), self.counts.stars, Pick::Stars, Hit::Stars)];
        for (icon, label, n, pick, hit) in list {
            let r = rect(X, y, W, NAV_H);
            c.nav(r, icon, label, &number(n), self.board.st(&hit).on(here && core.pick == pick), &hit);
            self.board.put(r, hit);
            y += STEP;
        }
        let foot = self.foot(c, h, at, core);
        self.games(c, y, foot, here, core);
    }

    fn count(&mut self, core: &Core) {
        let l = &core.library;
        if self.counts.of.as_ref().is_some_and(|(v, f)| *v == l.version() && f == l.folder()) {
            return;
        }
        self.counts = Counts {
            of: Some((l.version(), l.folder().into())),
            all: l.clips().len(),
            stars: l.clips().iter().filter(|k| k.star).count(),
            bytes: l.total(),
            // (clips that are in no folder of their own have no game to show)
            games: l.games().into_iter().filter(|g| !g.0.is_empty()).collect(),
        };
        self.cur = self.cur.filter(|i| *i < self.counts.games.len());
    }

    /// What Plume Replay is doing, in a card. Returns its bottom.
    fn status(&mut self, c: &mut Canvas, core: &Core, y: f32) -> f32 {
        let t = core.theme.clone();
        let l = &core.live;
        let (x, w) = (X + PAD, W - 2.0 * PAD);
        let going = matches!(l.state, State::Starting | State::Ready);
        let word = match &l.state {
            // (said where the eye already is; the button keeps its place and its word)
            _ if l.saving => tr("Saving the clip").to_string(),
            State::Off => tr("Turned off").into(),
            State::Waiting => tr("Waiting for a game").into(),
            State::Ask(n) => fill(tr("Is {} a game?"), &[n]),
            State::Starting => tr("Starting").into(),
            State::Ready => tr("Ready").into(),
            State::Away => tr("Paused, the game is minimized").into(),
            State::Over => tr("Game closed").into(),
            State::Wrong(p) => trouble(*p).0.into(),
        };
        let wrong = if let State::Wrong(p) = &l.state { Some(trouble(*p).1) } else { None };
        // the button is there as long as there is something to save, and already while the game starts, so that nothing
        // moves once it is ready
        let save = going || matches!(l.state, State::Over | State::Away | State::Wrong(_)) && l.held > 0.0;
        let button = save || matches!(l.state, State::Off | State::Ask(_));
        let game = !l.game.is_empty() && !matches!(l.state, State::Off | State::Waiting | State::Ask(_));
        let key = Hotkey::parse(&core.set.key_save).map(|k| k.label()).filter(|_| l.key != Held::None);
        let hint = key.as_ref().filter(|_| l.state == State::Waiting).map(|k| fill(tr("{} saves a clip"), &[k]));
        let warnings: Vec<(&str, Hit)> = [
            // (what a game that is no longer kept lacked does not matter any more; a real trouble is said alone)
            l.deaf
                .filter(|_| going || l.state == State::Away)
                .map(|d| (if d == Trouble::NoMic { tr("No microphone") } else { tr("No sound from the PC") }, Hit::Sound)),
            // (nothing is kept: the key would have nothing to do)
            match (&l.state, l.key) {
                (State::Off | State::Ask(_) | State::Wrong(_), _) | (_, Held::Yes) => None,
                (_, Held::None) => Some((tr("No key is chosen"), Hit::NoKey)),
                (_, Held::Shared) => Some((tr("Another program uses this key too"), Hit::NoKey)),
            },
        ]
        .into_iter()
        .flatten()
        .collect();

        // how high it all is: the ground is drawn first
        let tw = w - 22.0;
        // (one line while a clip is saved, in every language: nothing moves under it during a game)
        let word_h = c.text_height(if l.saving { "" } else { &word }, tw, Font::BodyBold);
        let game_h = if game { 20.0 } else { 0.0 };
        let kept_h = if save { 17.0 } else { 0.0 };
        // (two lines for a button of the mouse, in most languages)
        let hint_h = hint.as_ref().map_or(0.0, |s| c.text_height(s, w, Font::Small) + 2.0);
        let wrong_h = wrong.map_or(0.0, |s| c.text_height(s, w, Font::Small) + 6.0);
        let warn_h: Vec<f32> = warnings.iter().map(|(s, _)| c.text_height(s, w - 20.0, Font::Small) + 6.0).collect();
        // (a key too long to stand beside the button goes under it)
        let bw = c.btn_w(&Btn::new(tr("Save"))).max(76.0);
        let under = save && key.as_ref().is_some_and(|k| c.text_width(k, Font::Small).ceil() > w - bw - 10.0);
        let button_h = if button { 10.0 + BTN_SMALL_H } else { 0.0 } + if under { 20.0 } else { 0.0 };
        let all = word_h + game_h + kept_h + hint_h + wrong_h + warn_h.iter().sum::<f32>() + button_h;
        let card = rect(X, y, W, all + 2.0 * PAD - 2.0);
        c.card(card);
        let mut y = y + PAD - 1.0;

        if wrong.is_some() {
            // (what is wrong and what to do about it: a click goes where it is settled)
            let r = rect(card.x + 5.0, card.y + 5.0, card.w - 10.0, word_h + game_h + kept_h + wrong_h + 14.0);
            let hot = c.ease(&Hit::Fix, 0, (self.board.hover == Some(Hit::Fix)) as u8 as f32, 0.13);
            c.fill_round(r, 10.0, t.hover.fade(hot));
            c.note(r, Role::Button, &word, self.board.st(&Hit::Fix), &Hit::Fix);
            self.board.put(r, Hit::Fix);
        }
        shape(c, &l.state, rect(x, y + 3.0, 12.0, 12.0), &t);
        let cut = l.saving && c.text_width(&word, Font::BodyBold) > tw;
        let say = |c: &mut Canvas| match cut {
            true => c.text(&word, rect(x + 22.0, y, tw, word_h), Font::BodyBold, t.t1, Align::Left),
            false => c.text_block(&word, rect(x + 22.0, y, tw, word_h), Font::BodyBold, t.t1),
        };
        // (what is a button has them for its name: a screen reader does not say them twice)
        if wrong.is_some() {
            c.secret(say)
        } else {
            say(c)
        }
        y += word_h;
        if game {
            let r = rect(x, y + 2.0, w, 18.0);
            c.text(&l.game, r, Font::Body, t.t2, Align::Left);
            if c.text_width(&l.game, Font::Body) > w {
                c.tip(r, &l.game, &"playing");
            }
            y += game_h;
        }
        if save {
            c.text(&kept(l.held, core.set.length, l.bytes, going), rect(x, y, w, kept_h), Font::Small, t.t3, Align::Left);
            y += kept_h;
        }
        if let Some(s) = &hint {
            c.text_block(s, rect(x, y + 2.0, w, hint_h), Font::Small, t.t3);
            y += hint_h;
        }
        if let Some(s) = wrong {
            c.text_block(s, rect(x, y + 6.0, w, wrong_h), Font::Small, t.t2);
            y += wrong_h;
        }
        for ((s, hit), h) in warnings.iter().zip(&warn_h) {
            let r = rect(x, y + 6.0, w, h - 6.0);
            c.icon(&ic::WARN, rect(r.x - 1.0, r.y + 1.5, 14.0, 14.0), t.orange);
            c.secret(|c| c.text_block(s, rect(r.x + 20.0, r.y, w - 20.0, r.h), Font::Small, if self.board.hover == Some(*hit) { t.t1 } else { t.t2 }));
            c.note(r, Role::Button, s, self.board.st(hit), hit);
            self.board.put(r, *hit);
            y += h;
        }
        y += 10.0;
        match &l.state {
            State::Off => self.board.btn(c, rect(x, y, w, BTN_SMALL_H), &Btn::new(tr("Turn on")), Hit::TurnOn),
            State::Ask(_) => {
                let half = (w - 8.0) / 2.0;
                self.board.btn(c, rect(x, y, half, BTN_SMALL_H), &Btn::new(tr("Yes")), Hit::Yes);
                self.board.btn(c, rect(x + half + 8.0, y, half, BTN_SMALL_H), &Btn::new(tr("No")), Hit::No);
            }
            _ if save => {
                let can = l.held > 0.0 && !l.saving;
                let r = rect(x, y, if under { w } else { bw }, BTN_SMALL_H);
                let name = format!("{} {}", tr("Save"), key.as_deref().unwrap_or_default());
                c.btn(r, &Btn::new(tr("Save")).named(name.trim_end()), self.board.st(&Hit::Save).off(!can), &Hit::Save);
                if can {
                    self.board.put(r, Hit::Save);
                }
                c.secret(|c| match &key {
                    Some(k) if under => c.text(k, rect(x, r.bottom() + 4.0, w, 16.0), Font::Small, t.t3, Align::Center),
                    Some(k) => c.text(k, rect(r.right() + 10.0, y, w - bw - 10.0, BTN_SMALL_H), Font::Small, t.t3, Align::Left),
                    None => {}
                });
            }
            _ => {}
        }
        card.bottom()
    }

    /// The room taken and the settings, at the bottom. Returns where they begin.
    fn foot(&mut self, c: &mut Canvas, h: f32, at: Where, core: &Core) -> f32 {
        let t = core.theme.clone();
        let r = rect(X, h - NAV_H - 12.0, W, NAV_H);
        c.nav(r, &icons::GEAR, tr("Settings"), "", self.board.st(&Hit::Settings).on(at == Where::Settings), &Hit::Settings);
        self.board.put(r, Hit::Settings);

        let total = self.counts.bytes;
        // (what is left on a disk that is not there is not known)
        let free = if core.library.lost() { None } else { self.room.free(core, total) };
        let tight = free.is_some_and(|n| n < TIGHT);
        let taken = (total > 0).then(|| fill(tr("{} of clips"), &[&files::size_text(total)]));
        let left = free.map(|n| fill(tr("{} free"), &[&files::size_text(n)]));
        let ink = if tight { 20.0 } else { 0.0 };
        let (x, w) = (X + PAD + ink, W - PAD - 2.0 - ink);
        let words: Vec<String> = [taken, left].into_iter().flatten().collect();
        // (on two lines in a language that needs them)
        let one = words.join(" · ");
        let lines = if c.text_width(&one, Font::Small) <= w { vec![one] } else { words };
        let mut y = r.y - 8.0 - lines.len() as f32 * 17.0;
        let top = y - 10.0;
        if tight {
            c.icon(&ic::WARN, rect(X + PAD - 1.0, y + 1.5, 14.0, 14.0), t.orange);
        }
        for s in &lines {
            c.text(s, rect(x, y, w, 17.0), Font::Small, if tight { t.t2 } else { t.t3 }, Align::Left);
            y += 17.0;
        }
        top
    }

    /// The games that have clips, between `y` and `end`.
    fn games(&mut self, c: &mut Canvas, y: f32, end: f32, here: bool, core: &Core) {
        self.stop = None;
        let n = self.counts.games.len();
        // (whole lines only: nothing is ever cut in two)
        let rows = ((end - y - 36.0) / STEP).floor().max(0.0);
        let area = rect(0.0, y + 36.0, SIDEBAR_W, rows * STEP);
        if n == 0 || rows < 1.0 {
            return;
        }
        let t = core.theme.clone();
        c.text(tr("Games"), rect(X + PAD, y + 14.0, W - PAD, 18.0), Font::SmallBold, t.t3, Align::Left);
        let chosen = self.counts.games.iter().position(|g| matches!(&core.pick, Pick::Game(p) if *p == g.0));
        self.scroll.top = (self.scroll.top / STEP).round() * STEP;
        let top = self.scroll.begin(area);
        let shown = |i: usize| {
            let r = rect(X, top + i as f32 * STEP, W, NAV_H);
            (r.bottom() > area.y && r.y < area.bottom()).then_some(r)
        };
        // one stop for Tab: where the keyboard was, the chosen one, else the first in sight
        let stop = self.cur.or(chosen).filter(|i| shown(*i).is_some()).or_else(|| (0..n).find(|i| shown(*i).is_some()));
        self.stop = stop;
        c.clip(area);
        for i in 0..n {
            let Some(r) = shown(i) else { continue };
            let (name, count) = &self.counts.games[i];
            let (hit, on) = (Hit::Game(i), here && chosen == Some(i));
            let count = count.to_string();
            c.list_row(r, &format!("{name}, {count}"), self.board.st(&hit).on(on), stop == Some(i), &hit);
            let ink = draw::accent_ink(&t);
            let bw = c.text_width(&count, Font::SmallBold).ceil() + 4.0;
            let nr = rect(r.x + PAD, r.y, r.w - PAD - bw - 20.0, r.h);
            let font = if on { Font::BodyBold } else { Font::Body };
            let lit = on || self.board.hover == Some(hit);
            c.secret(|c| {
                if on {
                    c.fill_round(rect(r.x + 3.0, r.y + 8.0, 3.0, r.h - 16.0), 1.5, t.accent);
                }
                c.text(name, nr, font, if lit { t.t1 } else { t.t2 }, Align::Left);
                c.text(&count, rect(r.right() - bw - 12.0, r.y, bw, r.h), Font::SmallBold, if on { ink } else { t.t3 }, Align::Right);
            });
            if c.text_width(name, font) > nr.w {
                c.tip(r, name, &("name", i));
            }
            self.board.put_in(r, hit, area);
        }
        c.unclip();
        self.scroll.end(c, n as f32 * STEP, "games");
    }

    pub fn event(&mut self, ev: &Event, core: &mut Core, cx: &mut Cx) {
        if self.scroll.event(ev, cx) && !matches!(ev, Event::MouseMove { .. }) {
            return;
        }
        if let Did::Click(h, 1) = self.board.mouse(ev, cx) {
            self.press(h, core);
        }
    }

    fn press(&mut self, h: Hit, core: &mut Core) {
        let mut show = |p: Pick| {
            core.pick = p;
            core.ask(Do::Go(Where::Clips));
        };
        match h {
            Hit::Clips => show(Pick::All),
            Hit::Stars => show(Pick::Stars),
            Hit::Game(i) => {
                if let Some(g) = self.counts.games.get(i) {
                    self.cur = Some(i);
                    show(Pick::Game(g.0.clone()));
                }
            }
            Hit::Save => core.ask(Do::Save),
            Hit::TurnOn => core.ask(Do::On(true)),
            Hit::Yes => core.ask(Do::Answer(true)),
            Hit::No => core.ask(Do::Answer(false)),
            Hit::Fix | Hit::Sound | Hit::NoKey | Hit::Settings => core.ask(Do::Go(Where::Settings)),
        }
    }

    /// The wheel over the sidebar, and the keys of the list of games when the keyboard is in it. True: it was for it.
    pub fn takes(&mut self, ev: &Event, core: &mut Core, cx: &mut Cx) -> bool {
        match ev {
            Event::Wheel { p, .. } if p.x < SIDEBAR_W => {
                self.scroll.event(ev, cx);
                true
            }
            Event::Key { vk, mods, .. } if !mods.ctrl && !mods.alt => {
                let Some(i) = self.stop.filter(|i| cx.window.ring() == Some(parts::key_of(&Hit::Game(*i)))) else { return false };
                let last = self.counts.games.len().saturating_sub(1);
                let to = match vk {
                    0x26 => i.saturating_sub(1),
                    0x28 => (i + 1).min(last),
                    0x24 => 0,
                    0x23 => last,
                    0x0D | 0x20 => {
                        self.press(Hit::Game(i), core);
                        i
                    }
                    _ => return false,
                };
                self.cur = Some(to);
                self.scroll.reveal(to as f32 * STEP, STEP);
                cx.handled();
                cx.repaint();
                true
            }
            _ => false,
        }
    }

    pub fn over(&self, p: Pt) -> Option<Cursor> {
        if self.scroll.over(p) {
            return Some(Cursor::Arrow);
        }
        self.board.at(p).map(|_| Cursor::Hand)
    }

    #[cfg(feature = "test-hook")]
    pub fn targets(&self) -> Vec<(String, Rect)> {
        self.board.targets()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_kept_is_said_as_it_is() {
        crate::i18n::set("en");
        let mb = 1 << 20;
        assert_eq!(kept(34.6, 60, 78 * mb, true), "0:34 of 1 min · 78 MB");
        assert_eq!(kept(59.4, 60, 148 * mb, true), "1 min · 148 MB", "full, cut at a whole picture");
        // a longer length was just chosen: it is not kept yet
        assert_eq!(kept(61.0, 120, 148 * mb, true), "1:01 of 2 min · 148 MB");
        // the game is closed: it will not grow
        assert_eq!(kept(34.6, 60, 78 * mb, false), "0:34 · 78 MB");
    }
}
