//! The reminder popup: a small Plume window in the corner of the screen, above the others, that does not take the
//! keyboard. Shown when a reminder rings while the main window is closed or in the background.

use crate::{
    i18n::{self, fill, tr},
    reminders::Due,
    sys,
    tz::{self, Zone},
    ui,
};
use plume_ui::{
    Align, Area, Btn, Button, Canvas, Cursor, Cx, Event, Font, Gfx, Handler, Hits, PaintCx, Pt, St, Theme, Window, icons,
    parts::{BTN_H, BTN_SMALL_H, TITLE_H, Tone, Word, word},
    rect, window,
};
use std::{any::Any, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Id {
    Snooze(usize, u32),
    Dismiss(usize),
    Open(usize),
    Close,
}

pub struct Popup {
    win: Window,
    gfx: Rc<Gfx>,
    main: Window,
    t: Theme,
    items: Vec<Due>,
    h24: bool,
    hits: Hits<Id>,
    hover: Option<Id>,
    pressed: Option<Id>,
}

/// How long a reminder can be put off: minutes, and how it is written.
pub const SNOOZES: [(u32, &str); 3] = [(5, "5 min"), (30, "30 min"), (60, "1 h")];

const W: f32 = 360.0;
const ROW: f32 = 112.0;
/// The reminders shown at once; the others wait, their number is told under them.
const SHOWN: usize = 4;
const MORE_H: f32 = 26.0;
/// Its timer: "In 10 min" is written again as time goes by.
const TICK: usize = 1;

/// "In 10 min · 12:30", "Starting now", "Tomorrow · All day".
pub fn when(d: &Due, now: i64, h24: bool) -> String {
    let z = Zone::local();
    let start = z.to_wall(d.start);
    let time = if d.all_day { tr("All day").to_string() } else { i18n::time(start.secs, h24) };
    let mins = (d.start - now) / 60;
    let rel = if d.all_day {
        let days = start.date.days() - tz::date_at(&z, now).days();
        if days == 0 { tr("Today").to_string() } else { i18n::cap(&i18n::long_date(start.date)) }
    } else if mins > 0 {
        if mins >= 120 { i18n::cap(&i18n::long_date(start.date)) } else { fill(tr("In {} min"), &[&mins.to_string()]) }
    } else if mins == 0 {
        tr("Starting now").to_string()
    } else {
        fill(tr("Started {} min ago"), &[&(-mins).to_string()])
    };
    format!("{rel} · {time}")
}

/// The reminders of one check as a single Windows notification (title, text): the first one, the names of the others,
/// how many more. An event with two reminders is named once. Each line is kept short: Windows takes 255 characters in all.
pub fn notice(due: &[Due], now: i64, h24: bool) -> (String, String) {
    let Some(d) = due.first() else { return Default::default() };
    let when = when(d, now, h24);
    let mut text = if d.location.is_empty() { when } else { format!("{when} · {}", d.location) };
    let mut others: Vec<&Due> = Vec::new();
    for o in &due[1..] {
        if !others.iter().chain([&d]).any(|x| (&x.uid, x.start, &x.title) == (&o.uid, o.start, &o.title)) {
            others.push(o);
        }
    }
    if !others.is_empty() {
        let clip = |s: &str, n: usize| if s.chars().count() > n { s.chars().take(n - 1).chain(['…']).collect() } else { s.to_string() };
        text = clip(&text, 60);
        for o in others.iter().take(2) {
            text = format!("{text}\n{}", clip(&o.title, 40));
        }
        if others.len() > 2 {
            text = format!("{text}\n{}", fill(tr("{} more"), &[&(others.len() - 2).to_string()]));
        }
    }
    (d.title.clone(), text)
}

/// Opens the popup with a first reminder.
pub fn open(main: Window, gfx: Rc<Gfx>, t: Theme, d: Due, h24: bool) -> Option<Window> {
    let o = window::Options {
        title: format!("Plume Calendar · {}", d.title),
        size: (W, TITLE_H + 8.0 + ROW),
        min: (W, 100.0),
        dark: t.dark,
        background: t.bg,
        activate: false,
        placement: None,
    };
    let g = gfx.clone();
    let w = window::create(&gfx, o, move |win| {
        Box::new(Popup { win, gfx: g, main, t, items: vec![d], h24, hits: Hits::default(), hover: None, pressed: None }) as Box<dyn Handler>
    })
    .ok()?;
    place(w, 1);
    w.timer(TICK, Some(30_000));
    Some(w)
}

fn place(w: Window, n: usize) {
    let s = w.scale();
    let h = TITLE_H + 8.0 + ROW * n.min(SHOWN) as f32 + if n > SHOWN { MORE_H } else { 0.0 };
    sys::place_corner(w.hwnd, (W * s) as i32, (h * s) as i32);
}

impl Popup {
    /// One more reminder. Gives it back when the popup has nothing left to show: it is closing.
    pub fn add(&mut self, d: Due, h24: bool, cx: &mut Cx) -> Option<Due> {
        if self.items.is_empty() {
            return Some(d);
        }
        self.h24 = h24;
        if !self.items.iter().any(|x| x.key() == d.key()) {
            self.items.push(d);
        }
        place(self.win, self.items.len());
        cx.repaint();
        None
    }

    fn to_main(&self, f: impl FnOnce(&mut ui::App, &mut Cx) + Send + 'static) {
        self.main.sender().send(move |h, cx| {
            if let Some(app) = ui::with_app(h) {
                f(app, cx);
                cx.repaint();
            }
        });
    }

    fn remove(&mut self, i: usize, cx: &mut Cx) {
        if i < self.items.len() {
            self.items.remove(i);
        }
        self.shown_again(cx);
    }

    /// After reminders went: the size for those left, or nothing left to show.
    fn shown_again(&mut self, cx: &mut Cx) {
        if self.items.is_empty() {
            cx.after(|w| w.close());
        } else {
            place(self.win, self.items.len());
        }
        cx.repaint();
    }

    fn act(&mut self, id: Id, cx: &mut Cx) {
        match id {
            Id::Close => {
                // (those that were not on screen yet come up)
                self.items.drain(..self.items.len().min(SHOWN));
                self.shown_again(cx);
            }
            Id::Dismiss(i) => self.remove(i, cx),
            Id::Snooze(i, mins) => {
                if let Some(d) = self.items.get(i).cloned() {
                    self.to_main(move |app, _| app.snooze(d, mins));
                }
                self.remove(i, cx);
            }
            Id::Open(i) => {
                if let Some(d) = self.items.get(i).cloned() {
                    self.to_main(move |app, _| app.open_due(&d));
                }
                self.remove(i, cx);
            }
        }
    }
}

#[cfg(feature = "test-hook")]
impl Popup {
    /// Tests: clicks one of its elements (named as in `hits`), then says what it holds.
    pub fn test(&mut self, click: Option<&str>, cx: &mut Cx) -> serde_json::Value {
        if let Some(name) = click
            && let Some(id) = self.hits.iter().map(|(_, id)| *id).find(|id| format!("{id:?}") == name)
        {
            self.act(id, cx);
        }
        serde_json::json!({
            "items": self.items.iter().map(|d| d.title.clone()).collect::<Vec<_>>(),
            "hits": self.hits.iter().map(|(_, id)| format!("{id:?}")).collect::<Vec<_>>(),
        })
    }
}

impl Handler for Popup {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let t = self.t.clone();
        c.skin(&t);
        self.hits.clear();
        c.clear(t.bg);
        let wic = self.gfx.wic.clone();
        c.app_name(14.0, cx.w - 70.0, "Plume Calendar", true, 1, || crate::ui::png(&wic, crate::ui::LOGO));
        let st = |s: &Popup, id: Id| St::of(&id, s.hover.as_ref(), s.pressed.as_ref());
        let close = rect(cx.w - 40.0, 8.0, BTN_SMALL_H, BTN_SMALL_H);
        c.btn(close, &Btn::round(&icons::CLOSE, word(Word::Close)), st(self, Id::Close), &Id::Close);
        self.hits.add(close, Id::Close);
        let now = tz::now();
        let mut y = TITLE_H + 4.0;
        for (i, d) in self.items.clone().iter().enumerate().take(SHOWN) {
            let row = rect(12.0, y, cx.w - 24.0, ROW - 12.0);
            c.card_pick(row, &d.title, st(self, Id::Open(i)), &Id::Open(i));
            self.hits.add(row, Id::Open(i));
            c.fill_round(rect(row.x + 14.0, row.y + 13.0, 4.0, 38.0), 2.0, ui::color(&d.color));
            c.text(&d.title, rect(row.x + 28.0, row.y + 9.0, row.w - 42.0, 22.0), Font::Title, t.t1, Align::Left);
            let mut sub = when(d, now, self.h24);
            if !d.location.is_empty() {
                sub = format!("{sub} · {}", d.location);
            }
            c.text(&sub, rect(row.x + 28.0, row.y + 32.0, row.w - 42.0, 20.0), Font::Body, t.t2, Align::Left);
            let by = row.bottom() - 10.0 - BTN_H;
            let dismiss = Btn::new(tr("Dismiss")).primary();
            let dw = c.btn_w(&dismiss);
            c.icon(&ui::CLOCK, rect(row.x + 28.0, by + 7.0, 16.0, 16.0), t.t3);
            let mut x = row.x + 50.0;
            let names = SNOOZES.map(|(_, words)| fill(tr("Snooze {}"), &[words]));
            let mut buttons = vec![(dismiss, Id::Dismiss(i), rect(row.right() - 14.0 - dw, by, dw, BTN_H))];
            for ((mins, words), name) in SNOOZES.into_iter().zip(&names) {
                let b = Btn::new(words).tone(Tone::Ghost).named(name);
                let w = c.btn_w(&b);
                buttons.push((b, Id::Snooze(i, mins), rect(x, by, w, BTN_H)));
                x += w;
            }
            for (b, id, r) in buttons {
                c.btn(r, &b, st(self, id), &id);
                self.hits.add(r, id);
            }
            y += ROW;
        }
        if self.items.len() > SHOWN {
            let words = fill(tr("{} more"), &[&(self.items.len() - SHOWN).to_string()]);
            c.text(&words, rect(12.0, y - 4.0, cx.w - 24.0, 20.0), Font::Body, t.t2, Align::Center);
        }
    }

    fn event(&mut self, ev: Event, cx: &mut Cx) {
        match ev {
            Event::MouseMove { p, .. } => {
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
                cx.capture(true);
            }
            Event::MouseUp { p, button: Button::Left, .. } => {
                cx.capture(false);
                if let (Some(a), Some(b)) = (self.pressed.take(), self.hits.at(p).copied())
                    && a == b
                {
                    self.act(a, cx);
                }
            }
            Event::Close => {
                // (another popup may have opened since: that one stays known)
                let me = self.win.hwnd.0 as isize;
                self.to_main(move |app, _| {
                    if app.popup.is_some_and(|p| p.hwnd.0 as isize == me) {
                        app.popup = None;
                    }
                });
            }
            Event::Timer(TICK) => cx.repaint(),
            Event::Resized | Event::Scale => cx.repaint(),
            _ => {}
        }
    }

    fn area(&self, p: Pt) -> Area {
        match self.hits.at(p) {
            Some(_) => Area::Client,
            None if p.y < TITLE_H => Area::Caption,
            None => Area::Client,
        }
    }

    fn cursor(&self, p: Pt) -> Cursor {
        if self.hits.at(p).is_some() { Cursor::Hand } else { Cursor::Arrow }
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One reminder: its hour and its place. Several: the names of the others too, and how many more; short enough.
    #[test]
    fn several_reminders_make_one_notification() {
        let now = 1_794_000_000;
        let one = |t: &str| Due { title: t.into(), start: now + 600, end: now + 4200, before: 600, at: now, ..Default::default() };
        let (title, text) = notice(&[Due { location: "Room 4".into(), ..one("Dentist") }], now, true);
        assert_eq!((title.as_str(), text.lines().count()), ("Dentist", 1));
        assert!(text.ends_with(" · Room 4") && text.contains("10"), "{text}");
        let all: Vec<Due> = ["Dentist", "Call", "Gym", "Choir", "Bins"].iter().map(|t| one(t)).collect();
        let (title, text) = notice(&all, now, true);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!((title.as_str(), lines.len(), lines[1], lines[2]), ("Dentist", 4, "Call", "Gym"));
        assert!(lines[3].contains('2'), "{text}");
        // ten and five minutes before, both missed while the PC slept: the event once
        let twice = [one("Dentist"), Due { before: 300, ..one("Dentist") }];
        assert_eq!(notice(&twice, now, true), notice(&twice[..1], now, true));
        let long = |k: i64| Due { location: "é".repeat(400), start: now + k, ..one(&"x".repeat(400)) };
        assert!(notice(&[long(1), long(2), long(3), long(4)], now, true).1.encode_utf16().count() < 200);
        assert_eq!(notice(&[], now, true), Default::default());
    }
}
