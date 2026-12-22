//! The small windows that speak: the word after a capture is saved, the preview, how a sending goes, a question. One
//! at a time, at the bottom right of the screen (a question: in the middle), without taking the keyboard from the app
//! in front. What a button does is told to the main window.

use crate::{
    draw,
    msg::{self, Act, Msg},
    pic::{self, Bgra},
    screen::Monitor,
    sys,
};
use plume_ui::{
    Align, Area, Btn, Button, Canvas, Cursor, Cx, Event, Gfx, Handler, Hits, PaintCx, Pt, Role, St, Theme, Tone,
    icons::{self, Icon},
    parts::BTN_H,
    rect,
    window::{self, Popup, Window},
};
use std::{any::Any, path::PathBuf, rc::Rc, sync::Arc, time::Instant};

pub struct Choice {
    /// Empty: only its icon is shown, and `name` says what it does.
    pub label: String,
    pub name: String,
    pub icon: Option<&'static Icon>,
    pub act: Act,
    pub main: bool,
}

pub fn choice(label: &str, act: Act) -> Choice {
    Choice { label: label.into(), name: label.into(), icon: None, act, main: false }
}
pub fn main_choice(label: &str, act: Act) -> Choice {
    Choice { main: true, ..choice(label, act) }
}
pub fn icon_choice(icon: &'static Icon, name: &str, act: Act) -> Choice {
    Choice { label: String::new(), icon: Some(icon), ..choice(name, act) }
}

#[derive(Default)]
pub struct Card {
    pub title: String,
    pub words: String,
    pub picture: Option<Arc<Bgra>>,
    /// The picture can be dragged out as this file.
    pub file: Option<PathBuf>,
    /// From 0 to 1; below 0: no idea yet.
    pub progress: Option<f32>,
    pub choices: Vec<Choice>,
    /// It goes by itself after that long (0: it stays). The pointer on it stops the clock.
    pub secs: u32,
    /// A question: larger, in the middle of the screen, with the keyboard.
    pub question: bool,
    /// Something went wrong.
    pub bad: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Choice(usize),
    Close,
    Picture,
}

const PAD: f32 = 16.0;
const TICK: usize = 1;

impl Card {
    fn wide(&self) -> f32 {
        if self.question { 520.0 } else { 380.0 }
    }
    fn sizes(&self) -> (f32, f32) {
        if self.question { (19.0, 14.0) } else { (14.0, 13.0) }
    }
    fn pad(&self) -> f32 {
        if self.question { 26.0 } else { PAD }
    }
    fn picture_h(&self) -> f32 {
        self.picture.as_ref().map_or(0.0, |p| {
            let w = self.wide() - 2.0 * self.pad();
            (w * p.h as f32 / p.w.max(1) as f32).clamp(40.0, 190.0)
        })
    }
    /// The words start after the picture; the first line leaves room for the cross.
    fn text_w(&self) -> f32 {
        self.wide() - 2.0 * self.pad()
    }

    /// The buttons, on as many rows as they take, from the right edge.
    fn rows(&self, widths: &[f32]) -> Vec<Vec<usize>> {
        let mut rows: Vec<Vec<usize>> = vec![];
        let mut x = f32::MAX;
        for (i, w) in widths.iter().enumerate() {
            if x + w > self.text_w() + 0.5 {
                rows.push(vec![]);
                x = 0.0;
            }
            if let Some(r) = rows.last_mut() {
                r.push(i);
            }
            x += w + 8.0;
        }
        rows
    }

    fn widths(&self, gfx: &Gfx) -> Vec<f32> {
        self.choices.iter().map(|c| if c.label.is_empty() { BTN_H } else { draw::room(gfx, &c.label, 13.0, 600, 0.0).0 + 30.0 }).collect()
    }

    fn high(&self, gfx: &Gfx) -> f32 {
        let (big, small) = self.sizes();
        let mut h = 2.0 * self.pad();
        if self.picture.is_some() {
            h += self.picture_h() + 12.0;
        }
        h += draw::room(gfx, &self.title, big, 650, self.text_w() - 30.0).1;
        if !self.words.is_empty() {
            h += 5.0 + draw::room(gfx, &self.words, small, 450, self.text_w()).1;
        }
        if self.progress.is_some() {
            h += 18.0;
        }
        let rows = self.rows(&self.widths(gfx)).len();
        if rows > 0 {
            h += 14.0 + rows as f32 * (BTN_H + 8.0) - 8.0;
        }
        h
    }
}

pub struct CardWin {
    card: Card,
    gfx: Rc<Gfx>,
    theme: Theme,
    hits: Hits<Hit>,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    born: Instant,
    inside: bool,
}

/// Shows a card on a monitor.
pub fn open(gfx: &Rc<Gfx>, theme: &Theme, m: &Monitor, card: Card) -> Option<Window> {
    let k = m.scale * window::zoom();
    let (w, h) = (((card.wide()) * k).round() as i32, (card.high(gfx) * k).round() as i32);
    let gap = (18.0 * k) as i32;
    let at = if card.question {
        (m.work.x + (m.work.w - w) / 2, m.work.y + (m.work.h - h) / 2, w, h)
    } else {
        (m.work.right() - w - gap, m.work.bottom() - h - gap, w, h)
    };
    let front = card.question && !sys::no_activate();
    let title = format!("Plume Snap — {}", card.title);
    let p = Popup { title, at, topmost: true, activate: front, dark: theme.dark, background: theme.solid, round: true };
    let (g, t) = (gfx.clone(), theme.clone());
    let secs = card.secs;
    let win = window::create_popup(gfx, p, move |_| {
        Box::new(CardWin { card, gfx: g, theme: t, hits: Hits::default(), hover: None, pressed: None, born: Instant::now(), inside: false })
    })
    .ok()?;
    sys::keep_out_of_captures(win.hwnd);
    if secs > 0 {
        win.timer(TICK, Some(250));
    }
    sys::appear(win.hwnd, front);
    if front {
        win.bring_to_front();
    }
    Some(win)
}

/// Changes the progress shown.
pub fn progress(w: &Window, v: f32) {
    w.with(|h, cx| {
        if let Some(c) = h.as_any().downcast_mut::<CardWin>() {
            c.card.progress = Some(v);
            cx.repaint();
        }
    });
}

impl CardWin {
    fn leave(&self, cx: &mut Cx, a: Act) {
        cx.after(|w| w.close());
        msg::post(Msg::Do(a));
    }
}

impl Handler for CardWin {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let t = self.theme.clone();
        c.skin(&t);
        c.clear(t.solid);
        self.hits.clear();
        let k = &self.card;
        let (pad, (big, small), w) = (k.pad(), k.sizes(), k.text_w());
        let mut y = pad;
        if let Some(p) = &k.picture {
            let r = rect(pad, y, w, k.picture_h());
            c.fill_round(r, 9.0, t.fill);
            let (pw, ph) = crate::area::fit(p.w as f32, p.h as f32, r.w, r.h);
            let key = plume_ui::parts::key_of(&(Arc::as_ptr(p) as usize, "card"));
            let pic = p.clone();
            c.image(key, r.centered(pw, ph), 1.0, move || pic::source(&pic));
            c.stroke_round(r, 9.0, t.ring, 1.0);
            if k.file.is_some() {
                c.note_tip(r, Role::Item, crate::i18n::tr("Drag it into another app"), St::default(), &Hit::Picture);
                self.hits.add(r, Hit::Picture);
            }
            y = r.bottom() + 12.0;
        }
        let th = draw::room(&self.gfx, &k.title, big, 650, w - 30.0).1;
        let ink = if k.bad { plume_ui::parts::readable(t.red, t.solid) } else { t.t1 };
        draw::block(c, &k.title, rect(pad, y, w - 30.0, th + 2.0), big, 650, ink, Align::Left);
        c.note(rect(pad, y, w - 30.0, th), Role::Heading, &k.title, St::default(), &"title");
        y += th;
        if !k.words.is_empty() {
            y += 5.0;
            let h = draw::room(&self.gfx, &k.words, small, 450, w).1;
            draw::block(c, &k.words, rect(pad, y, w + 1.0, h + 2.0), small, 450, t.t2, Align::Left);
            c.note(rect(pad, y, w, h), Role::Text, &k.words, St::default(), &"words");
            y += h;
        }
        if let Some(v) = k.progress {
            let r = rect(pad, y + 12.0, w, 6.0);
            if v < 0.0 {
                // no idea how long: a piece that goes and comes
                let s = (self.born.elapsed().as_secs_f32() * 1.6).sin() * 0.5 + 0.5;
                c.fill_round(r, 3.0, t.fill2);
                c.fill_round(rect(r.x + (r.w - 80.0) * s, r.y, 80.0, r.h), 3.0, t.accent);
                cx.animate = true;
            } else {
                c.progress(r, v, &"progress");
            }
            y += 18.0;
        }
        let widths = k.widths(&self.gfx);
        let rows = k.rows(&widths);
        y += 14.0;
        for row in rows {
            let total: f32 = row.iter().map(|i| widths[*i] + 8.0).sum::<f32>() - 8.0;
            // icons from the left (the preview), words from the right (the main one last)
            let mut x = if row.iter().all(|i| k.choices[*i].label.is_empty()) { pad } else { pad + w - total };
            for i in row {
                let ch = &k.choices[i];
                let r = rect(x, y, widths[i], BTN_H);
                let hit = Hit::Choice(i);
                let b = Btn {
                    label: &ch.label,
                    icon: ch.icon,
                    tone: if ch.main {
                        Tone::Accent
                    } else if ch.label.is_empty() {
                        Tone::Ghost
                    } else {
                        Tone::Plain
                    },
                    name: &ch.name,
                };
                c.btn(r, &b, St::of(&hit, self.hover.as_ref(), self.pressed.as_ref()), &hit);
                self.hits.add(r, hit);
                x += widths[i] + 8.0;
            }
            y += BTN_H + 8.0;
        }
        if !k.question {
            let r = rect(cx.w - pad - 20.0, pad - 5.0 + if k.picture.is_some() { k.picture_h() + 12.0 } else { 0.0 }, 28.0, 28.0);
            c.btn(r, &Btn::round(&icons::CLOSE, crate::i18n::tr("Close")), St::of(&Hit::Close, self.hover.as_ref(), self.pressed.as_ref()), &Hit::Close);
            self.hits.add(r, Hit::Close);
        }
        c.stroke_round(rect(0.5, 0.5, cx.w - 1.0, cx.h - 1.0), 8.0, t.ring, 1.0);
    }

    fn event(&mut self, ev: Event, cx: &mut Cx) {
        match ev {
            Event::MouseMove { p, .. } => {
                self.inside = true;
                if self.pressed == Some(Hit::Picture) && self.hits.at(p) != Some(&Hit::Picture) {
                    self.pressed = None;
                    if let Some(f) = self.card.file.clone() {
                        cx.capture(false);
                        cx.after(move |w| {
                            if crate::drag::out(w.hwnd, &f) {
                                w.close();
                            }
                        });
                    }
                }
                let h = self.hits.at(p).copied();
                if h != self.hover {
                    self.hover = h;
                    cx.repaint();
                }
            }
            Event::MouseLeave => {
                self.inside = false;
                self.born = Instant::now();
                self.hover = None;
                cx.repaint();
            }
            Event::MouseDown { p, button: Button::Left, .. } => {
                self.pressed = self.hits.at(p).copied();
                cx.capture(self.pressed == Some(Hit::Picture));
                cx.repaint();
            }
            Event::MouseUp { p, button: Button::Left, .. } => {
                cx.capture(false);
                let a = self.pressed.take();
                cx.repaint();
                match a.filter(|a| self.hits.at(p) == Some(a)) {
                    Some(Hit::Choice(i)) => {
                        if let Some(a) = self.card.choices.get(i).map(|c| c.act.clone()) {
                            self.leave(cx, a);
                        }
                    }
                    Some(Hit::Close) => self.leave(cx, Act::Dismiss),
                    Some(Hit::Picture) => {
                        if let Some(f) = self.card.file.clone() {
                            self.leave(cx, Act::OpenFile(f));
                        }
                    }
                    None => {}
                }
            }
            Event::Key { vk: 0x1B, .. } if !self.card.question => {
                cx.handled();
                self.leave(cx, Act::Dismiss);
            }
            Event::Key { vk: 0x0D, .. } => {
                if let Some(a) = self.card.choices.iter().find(|c| c.main).map(|c| c.act.clone()) {
                    cx.handled();
                    self.leave(cx, a);
                }
            }
            Event::Timer(TICK) if !self.inside && self.born.elapsed().as_secs() >= self.card.secs as u64 => cx.after(|w| w.close()),
            Event::Scale => cx.repaint(),
            _ => {}
        }
    }

    fn area(&self, _: Pt) -> Area {
        Area::Control
    }

    fn cursor(&self, p: Pt) -> Cursor {
        if self.hits.at(p).is_some() { Cursor::Hand } else { Cursor::Arrow }
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

#[cfg(feature = "test-hook")]
impl CardWin {
    pub fn describe(&self) -> serde_json::Value {
        serde_json::json!({
            "title": self.card.title, "words": self.card.words, "progress": self.card.progress, "bad": self.card.bad,
            "buttons": self.card.choices.iter().map(|c| c.name.clone()).collect::<Vec<_>>(),
        })
    }
    pub fn press(&mut self, i: usize, cx: &mut Cx) -> bool {
        let Some(a) = self.card.choices.get(i).map(|c| c.act.clone()) else { return false };
        self.leave(cx, a);
        true
    }
}
