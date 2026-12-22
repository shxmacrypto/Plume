//! The text that was read in a capture, in a window where it can be corrected before it is copied.

use crate::{
    clip,
    i18n::{fill, tr},
    sys,
};
use plume_ui::{
    Align, Area, Btn, Button, Canvas, Cursor, Cx, EditStyle, Event, Font, Gfx, Handler, Hits, PaintCx, Pt, St, Theme, icons,
    parts::{BTN_H, TITLE_H},
    rect,
    window::{self, Options, Window},
};
use std::{any::Any, rc::Rc};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Min,
    Max,
    Close,
    Copy,
}

pub struct ReadWin {
    theme: Theme,
    text: String,
    shown: bool,
    copied: bool,
    hits: Hits<Hit>,
    hover: Option<Hit>,
    pressed: Option<Hit>,
}

pub fn open(gfx: &Rc<Gfx>, theme: &Theme, text: String) -> Option<Window> {
    let o = Options {
        title: tr("Text of the capture").into(),
        size: (620.0, 460.0),
        min: (380.0, 260.0),
        dark: theme.dark,
        background: theme.bg,
        activate: !sys::no_activate(),
        placement: None,
    };
    let t = theme.clone();
    window::create(gfx, o, move |_| Box::new(ReadWin { theme: t, text, shown: false, copied: false, hits: Hits::default(), hover: None, pressed: None })).ok()
}

impl Handler for ReadWin {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let t = self.theme.clone();
        c.skin(&t);
        c.clear(t.bg);
        self.hits.clear();
        c.text(tr("Text of the capture"), rect(20.0, 0.0, cx.w - 180.0, TITLE_H), Font::BodyBold, t.t1, Align::Left);
        let ids = [Hit::Min, Hit::Max, Hit::Close];
        let hot = ids.iter().position(|h| self.hover == Some(*h) || self.pressed == Some(*h));
        for (r, id) in c.window_buttons(cx.w, cx.maximized, cx.active, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
        let foot = 60.0;
        let r = rect(20.0, TITLE_H + 4.0, cx.w - 40.0, cx.h - TITLE_H - foot - 4.0);
        c.field(r, tr("Text of the capture"), true, St::default(), &"text");
        let n = self.text.chars().count();
        let y = cx.h - foot + (foot - BTN_H) / 2.0;
        c.text(&fill(tr("{} characters"), &[&n.to_string()]), rect(20.0, y, 220.0, BTN_H), Font::Small, t.t3, Align::Left);
        let b = Btn::new(if self.copied { tr("Copied") } else { tr("Copy all") }).icon(if self.copied { &icons::CHECK } else { &icons::COPY }).primary();
        let w = c.btn_w(&b);
        let q = rect(cx.w - 20.0 - w, y, w, BTN_H);
        c.btn(q, &b, St::of(&Hit::Copy, self.hover.as_ref(), self.pressed.as_ref()), &Hit::Copy);
        self.hits.add(q, Hit::Copy);
    }

    fn event(&mut self, ev: Event, cx: &mut Cx) {
        match ev {
            Event::Resized | Event::Scale | Event::Active(_) => {
                self.show(cx);
                cx.repaint();
            }
            Event::EditChanged(s) => {
                self.text = s;
                self.copied = false;
                cx.repaint();
            }
            Event::EditKey { vk: 0x1B, .. } | Event::Key { vk: 0x1B, .. } => cx.after(|w| w.close()),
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
                cx.repaint();
            }
            Event::MouseUp { p, button: Button::Left, .. } => {
                match self.pressed.take().filter(|h| self.hits.at(p) == Some(h)) {
                    Some(Hit::Copy) => self.copied = clip::text(cx.window.hwnd, &self.text),
                    Some(Hit::Close) => cx.after(|w| w.close()),
                    Some(Hit::Min) => cx.window.minimize(),
                    Some(Hit::Max) => cx.window.toggle_maximize(),
                    None => {}
                }
                cx.repaint();
            }
            _ => {}
        }
    }

    fn area(&self, p: Pt) -> Area {
        match self.hits.at(p) {
            Some(Hit::Max) => Area::MaxButton,
            Some(Hit::Min | Hit::Close) => Area::Control,
            Some(_) => Area::Client,
            None if p.y < TITLE_H => Area::Caption,
            None => Area::Client,
        }
    }
    fn cursor(&self, p: Pt) -> Cursor {
        if self.hits.at(p) == Some(&Hit::Copy) { Cursor::Hand } else { Cursor::Arrow }
    }
    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

impl ReadWin {
    /// The field of Windows, over its frame.
    fn show(&mut self, cx: &mut Cx) {
        let Some(px) = sys::window_client(cx.window.hwnd) else { return };
        let (w, h) = (px.0 as f32 / cx.scale, px.1 as f32 / cx.scale);
        let r = rect(28.0, TITLE_H + 12.0, w - 56.0, h - TITLE_H - 80.0);
        if self.shown {
            cx.window.edit_place(r);
            return;
        }
        self.shown = true;
        let t = &self.theme;
        let st = EditStyle { fg: t.t1, bg: t.fill.over(t.bg), size: 14.0, select: None, placeholder: String::new(), password: false, multiline: true };
        cx.window.edit_show(r, &self.text.replace("\r\n", "\n").replace('\n', "\r\n"), &st);
    }
}
