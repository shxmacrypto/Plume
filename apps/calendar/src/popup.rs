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
    Some(w)
}

fn place(w: Window, n: usize) {
    let s = w.scale();
    let h = TITLE_H + 8.0 + ROW * n.min(4) as f32;
    sys::place_corner(w.hwnd, (W * s) as i32, (h * s) as i32);
}

impl Popup {
    pub fn add(&mut self, d: Due, h24: bool, cx: &mut Cx) {
        self.h24 = h24;
        if !self.items.iter().any(|x| x.key() == d.key()) {
            self.items.push(d);
        }
        place(self.win, self.items.len());
        cx.repaint();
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
                self.items.clear();
                cx.after(|w| w.close());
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
        for (i, d) in self.items.clone().iter().enumerate().take(4) {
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
                self.to_main(|app, _| app.popup = None);
            }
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
