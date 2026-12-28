//! The window that marks up a capture again, from the history or the disk: the same stage, tools and keys as the frozen
//! screen, over one picture. The area is the part that is kept: pulling it crops.

use crate::{
    area::{Px, px},
    board::{Board, bars::Hit as Tools, model::Doc},
    cli::Goal,
    draw,
    i18n::tr,
    msg::{self, Msg, Shot},
    pic::{Bgra, Tile},
    stage::{Do, Shown, Stage, View},
    sys,
};
use plume_ui::{
    Align, Area, Btn, Button, Canvas, Cursor, Cx, Event, Gfx, Handler, Hits, PaintCx, Pt, St, Theme,
    parts::{BTN_H, TITLE_H},
    pt, rect,
    window::{self, Options, Window},
};
use std::{any::Any, path::PathBuf, rc::Rc, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Min,
    Max,
    Close,
    Keep,
}

pub struct Editor {
    pub stage: Stage,
    shown: Shown,
    theme: Theme,
    name: String,
    size: (u32, u32),
    /// The capture of the history it comes from, and its file: saving writes it again.
    item: Option<(u64, PathBuf)>,
    view: Option<View>,
    hits: Hits<Hit>,
    hover: Option<Hit>,
    pressed: Option<Hit>,
    /// Closing with changes was refused once.
    sure: bool,
    leaving: bool,
    /// The part that is on the disk.
    first: Px,
    /// Asked to be saved, not yet known to be written.
    asked: Vec<Asked>,
    /// The number of the last request.
    last: u32,
    /// Closed while it was being saved: it goes once that is done.
    then_close: bool,
}

/// The picture as it was when it was asked to be saved: more may be drawn meanwhile.
struct Asked {
    n: u32,
    doc: Doc,
    area: Px,
    /// In the folder of the settings: nothing more is asked to the person.
    at_once: bool,
}

/// The request `n` has its answer. Once a picture is on the disk, those asked before it no longer count: two that are
/// written together may end in any order.
fn answered(asked: &mut Vec<Asked>, n: u32, ok: bool) -> Option<Asked> {
    let i = asked.iter().position(|a| a.n == n)?;
    let a = asked.remove(i);
    if ok {
        asked.retain(|o| o.n > n);
    }
    Some(a)
}

const CARET: usize = 1;

pub struct Open {
    pub pic: Bgra,
    pub name: String,
    pub item: Option<(u64, PathBuf)>,
    pub color: u32,
    pub thick: f32,
    pub actions: Vec<Tools>,
}

pub fn open(gfx: &Rc<Gfx>, theme: &Theme, o: Open) -> Option<Window> {
    let (w, h) = (o.pic.w, o.pic.h);
    let all = px(0, 0, w as i32, h as i32);
    let opts = Options {
        title: format!("{} — Plume Snap", o.name),
        size: ((w as f32 + 190.0).clamp(860.0, 1240.0), (h as f32 + 210.0).clamp(660.0, 840.0)),
        min: (760.0, 600.0),
        dark: theme.dark,
        background: theme.bg,
        activate: !sys::no_activate(),
        placement: None,
    };
    let (g, t) = (gfx.clone(), theme.clone());
    window::create(gfx, opts, move |win| {
        let board = Board::new(g, vec![Tile { at: all, pic: Arc::new(o.pic) }], o.color, o.thick * win.scale());
        let mut stage = Stage::new(board, Goal::Picture, all, vec![all], vec![]);
        stage.actions = o.actions;
        stage.choose(all);
        Box::new(Editor {
            stage,
            shown: Shown::default(),
            theme: t,
            name: o.name,
            size: (w, h),
            item: o.item,
            view: None,
            hits: Hits::default(),
            hover: None,
            pressed: None,
            sure: false,
            leaving: false,
            first: all,
            asked: vec![],
            last: 0,
            then_close: false,
        })
    })
    .ok()
    .inspect(|w| {
        // (Alt+F4 and the taskbar ask as the cross does)
        let w = *w;
        w.set_hook(Some(Rc::new(move |msg, _, _| {
            let stay = msg == windows::Win32::UI::WindowsAndMessaging::WM_CLOSE
                && w.with(|h, cx| {
                    let Some(e) = h.as_any().downcast_mut::<Editor>().filter(|e| !e.leaving) else { return false };
                    e.close(cx);
                    true
                })
                .unwrap_or(false);
            stay.then_some(windows::Win32::Foundation::LRESULT(0))
        })));
    })
}

impl Editor {
    /// Room is kept around the picture for the two bars.
    fn place(&self, w: f32, h: f32) -> View {
        let room = rect(0.0, TITLE_H, w, h - TITLE_H);
        let (left, right, top, bottom) = (68.0, 68.0, 44.0, 68.0);
        let (pw, ph) = (self.size.0 as f32, self.size.1 as f32);
        let (sw, sh) = crate::area::fit(pw, ph, (w - left - right).max(80.0), (room.h - top - bottom).max(80.0));
        let k = sw / pw;
        let at = pt(left + (w - left - right - sw) / 2.0, room.y + top + (room.h - top - bottom - sh) / 2.0);
        View { i: 0, from: (0.0, 0.0), at, k, room, exact: false }
    }

    fn changed(&self) -> bool {
        self.stage.board.work.unsaved() || self.stage.area != Some(self.first)
    }

    fn perform(&mut self, d: Do, cx: &mut Cx) {
        if d == Do::Close {
            self.close(cx);
            return;
        }
        self.stage.board.end_typing();
        let Some(area) = self.stage.area else { return };
        let Some(pic) = self.stage.board.export(area) else {
            msg::post(Msg::Failed(msg::Fail::Picture));
            return;
        };
        let mut editor = None;
        match d {
            Do::Copy => {
                self.stage.board.work.mark_saved();
                self.first = area;
                // (what was asked before is older than this)
                self.asked.clear();
            }
            // (saved once it is written: `written`)
            Do::Save | Do::SaveAs => {
                self.last += 1;
                self.sure = false;
                self.asked.push(Asked { n: self.last, doc: self.stage.board.doc().clone(), area, at_once: d == Do::Save });
                editor = Some((cx.window.hwnd.0 as isize, self.last));
            }
            _ => {}
        }
        // (the window stays: the picture may be marked up further)
        self.stage.words = (d == Do::Copy).then(|| tr("Copied").into());
        cx.repaint();
        msg::post(Msg::Did(d, Shot { pic: Arc::new(pic), area: Px::default(), title: self.name.clone(), editor, ..Default::default() }));
    }

    /// The answer to the request `n`: the picture of that moment is on the disk, or not.
    pub fn written(&mut self, n: u32, ok: bool, cx: &mut Cx) {
        let Some(a) = answered(&mut self.asked, n, ok) else { return };
        if ok {
            self.sure = false;
            self.stage.board.work.saved_as(a.doc);
            self.first = a.area;
            if a.at_once {
                self.stage.words = Some(tr("Done").into());
            }
        }
        if std::mem::take(&mut self.then_close) {
            self.close(cx);
        }
        cx.repaint();
    }

    fn close(&mut self, cx: &mut Cx) {
        if self.changed() && !self.sure {
            let same = |a: &Asked| a.at_once && a.doc == *self.stage.board.doc() && Some(a.area) == self.stage.area;
            if !self.then_close && self.asked.iter().any(same) {
                self.then_close = true;
                return;
            }
            self.then_close = false;
            self.sure = true;
            self.stage.words = Some(tr("Your changes are not saved. Close again to leave without them.").into());
            cx.repaint();
            return;
        }
        self.leaving = true;
        let s = &self.stage;
        msg::post(Msg::Ended { ink: s.board.color, thick: s.board.thick / cx.scale, options: s.options });
        cx.after(|w| w.close());
    }

    /// Writes the capture of the history again, as it is now.
    fn keep(&mut self, cx: &mut Cx) {
        self.stage.board.end_typing();
        if let (Some((id, file)), Some(area)) = (self.item.clone(), self.stage.area)
            && let Some(pic) = self.stage.board.export(area)
        {
            self.stage.board.work.mark_saved();
            self.first = area;
            self.leaving = true;
            msg::post(Msg::Rewrite(id, file, Shot { pic: Arc::new(pic), title: self.name.clone(), ..Default::default() }));
            cx.after(|w| w.close());
        }
    }
}

impl Handler for Editor {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let t = self.theme.clone();
        c.skin(&t);
        c.clear(t.bg);
        self.hits.clear();
        let v = self.place(cx.w, cx.h);
        let v = View { exact: (v.k * c.scale() - 1.0).abs() < 0.001, ..v };
        self.view = Some(v);
        c.fill(rect(0.0, TITLE_H, cx.w, cx.h - TITLE_H), t.bg2);
        self.stage.paint(c, &v, &mut self.shown, &t);
        // the title row, over the bars
        c.fill(rect(0.0, 0.0, cx.w, TITLE_H), t.bg);
        c.hline(0.0, TITLE_H, cx.w, t.sep);
        let mut right = cx.w - 150.0;
        if self.item.is_some() {
            let b = Btn::new(tr("Update the capture")).primary();
            let w = c.btn_w(&b);
            let r = rect(right - w, (TITLE_H - BTN_H) / 2.0, w, BTN_H);
            c.btn(r, &b, St::of(&Hit::Keep, self.hover.as_ref(), self.pressed.as_ref()).off(!self.changed()), &Hit::Keep);
            if self.changed() {
                self.hits.add(r, Hit::Keep);
            }
            right = r.x - 12.0;
        }
        draw::text(c, &self.name, rect(18.0, 0.0, right - 18.0, TITLE_H), 13.0, 600, t.t1, Align::Left);
        let ids = [Hit::Min, Hit::Max, Hit::Close];
        let hot = ids.iter().position(|h| self.hover == Some(*h) || self.pressed == Some(*h));
        for (r, id) in c.window_buttons(cx.w, cx.maximized, cx.active, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
    }

    fn event(&mut self, ev: Event, cx: &mut Cx) {
        let Some(v) = self.view else {
            cx.repaint();
            return;
        };
        let typing = self.stage.board.typing.is_some();
        let mut ask = None;
        match ev {
            Event::MouseMove { p, mods } => {
                let h = self.hits.at(p).copied();
                if h != self.hover {
                    self.hover = h;
                    cx.repaint();
                }
                if self.stage.moved(&v, &self.shown, p, mods) {
                    cx.repaint();
                }
            }
            Event::MouseLeave => {
                self.hover = None;
                self.stage.left();
                cx.repaint();
            }
            Event::MouseDown { p, button, .. } if self.hits.at(p).is_some() || p.y < TITLE_H => {
                self.pressed = self.hits.at(p).copied().filter(|_| button == Button::Left);
                cx.repaint();
            }
            // (a right click lets go of the tool: here there is always an area)
            Event::MouseDown { button: Button::Right, .. } => {
                self.stage.board.choose_tool(None);
                cx.repaint();
            }
            Event::MouseDown { p, button: Button::Left, clicks, .. } => {
                self.sure = false;
                // outside the picture: nothing to choose there
                let q = v.px(p);
                let over = self.shown.hits.at(p).is_some();
                let near = 10.0 / v.k;
                let out = q.0 < -near || q.1 < -near || q.0 > self.size.0 as f32 + near || q.1 > self.size.1 as f32 + near;
                if over || !out {
                    ask = self.stage.down(&v, &self.shown, p, Button::Left, clicks);
                    cx.capture(true);
                }
                cx.repaint();
            }
            Event::MouseUp { p, button: Button::Left, .. } => {
                cx.capture(false);
                match self.pressed.take().filter(|h| self.hits.at(p) == Some(h)) {
                    Some(Hit::Close) => self.close(cx),
                    Some(Hit::Min) => cx.window.minimize(),
                    Some(Hit::Max) => cx.window.toggle_maximize(),
                    Some(Hit::Keep) => self.keep(cx),
                    None => ask = self.stage.up(&v, &self.shown, p),
                }
                cx.repaint();
            }
            Event::Wheel { dy, .. } if self.stage.wheel(&v, dy) => cx.repaint(),
            Event::Key { vk, mods, .. } => {
                if vk == 0x1B && self.stage.board.typing.is_none() && self.stage.pop.is_none() && self.stage.board.tool.is_some() {
                    self.stage.board.choose_tool(None);
                    cx.handled();
                } else {
                    let (mine, a) = self.stage.key(&v, vk, mods);
                    ask = a;
                    if mine {
                        cx.handled();
                    }
                }
                cx.repaint();
            }
            Event::Char(ch) if self.stage.typed(ch) => cx.repaint(),
            Event::Timer(CARET) => {
                self.stage.caret = !self.stage.caret;
                cx.repaint();
            }
            Event::Resized | Event::Scale | Event::Active(_) => cx.repaint(),
            _ => {}
        }
        if self.stage.area.is_none() {
            self.stage.choose(self.first);
        }
        if self.stage.board.typing.is_some() != typing {
            self.stage.caret = true;
            cx.timer(CARET, (!typing).then_some(530));
        }
        if let Some(d) = ask.or(self.stage.wants.take()) {
            self.perform(d, cx);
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
        if p.y < TITLE_H {
            return if self.hits.at(p) == Some(&Hit::Keep) { Cursor::Hand } else { Cursor::Arrow };
        }
        match self.view {
            Some(v) => self.stage.cursor(&v, &self.shown, p),
            None => Cursor::Arrow,
        }
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_in_any_order() {
        let all = || (1..=3).map(|n| Asked { n, doc: Doc::default(), area: Px::default(), at_once: true }).collect::<Vec<_>>();
        let left = |v: &[Asked]| v.iter().map(|a| a.n).collect::<Vec<_>>();
        let mut v = all();
        assert_eq!(answered(&mut v, 2, true).map(|a| a.n), Some(2));
        assert_eq!(left(&v), [3], "what is older does not come back over it");
        assert!(answered(&mut v, 1, true).is_none());
        let mut v = all();
        assert_eq!(answered(&mut v, 2, false).map(|a| a.n), Some(2));
        assert_eq!(left(&v), [1, 3], "a refusal says nothing of the others");
    }
}
