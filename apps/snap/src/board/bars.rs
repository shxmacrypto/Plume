//! The two toolbars that stick to the area: what draws (upright, beside it), what is done with the picture (lying,
//! under it), and their two small panels, colours and thickness.

use super::{Board, model::Tool};
use crate::{
    draw::{self, ic},
    i18n::{fill, tr},
};
use plume_ui::{
    Align, Btn, Canvas, Color, Hits, Pt, Rect, Role, St, Theme,
    icons::{self, Icon},
    pt, rect,
};

/// What can be pressed on a board.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Tool(Tool),
    Color,
    Thick,
    Undo,
    Swatch(usize),
    Slider,
    Copy,
    Save,
    Pin,
    Read,
    Record,
    Share,
    Drop,
    Create,
    Print,
    Drag,
    Close,
    /// The options of a recording, and its start.
    Sound,
    Mic,
    Pointer,
    Start,
    /// The bar itself: a press between two buttons does nothing.
    Bar,
}

/// The small panel that is open.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pop {
    Color,
    Thick,
}

pub const COLORS: [(u32, &str); 10] = [
    (0xff3b30, "Red"),
    (0xff9500, "Orange"),
    (0xffcc00, "Yellow"),
    (0x34c759, "Green"),
    (0x32ade6, "Light blue"),
    (0x0a6cff, "Blue"),
    (0xaf52de, "Purple"),
    (0xff2d92, "Pink"),
    (0x111111, "Black"),
    (0xffffff, "White"),
];
/// Thickness, in DIP.
pub const THICK: (f32, f32) = (1.0, 24.0);

const CELL: f32 = 34.0;
const PAD: f32 = 5.0;
const GAP: f32 = 9.0;

pub fn tool_icon(t: Tool) -> &'static Icon {
    match t {
        Tool::Pen => &ic::PEN,
        Tool::Line => &ic::LINE,
        Tool::Arrow => &ic::ARROW,
        Tool::Box => &ic::BOX,
        Tool::Filled => &ic::FILLED,
        Tool::Ellipse => &ic::ELLIPSE,
        Tool::Marker => &ic::MARKER,
        Tool::Text => &ic::TEXT,
        Tool::Step => &ic::STEP,
        Tool::Blur => &ic::BLUR,
        Tool::Pixels => &ic::PIXELS,
    }
}

pub fn tool_name(t: Tool) -> &'static str {
    match t {
        Tool::Pen => tr("Pen"),
        Tool::Line => tr("Line"),
        Tool::Arrow => tr("Arrow"),
        Tool::Box => tr("Box"),
        Tool::Filled => tr("Filled box"),
        Tool::Ellipse => tr("Ellipse"),
        Tool::Marker => tr("Highlighter"),
        Tool::Text => tr("Text"),
        Tool::Step => tr("Numbered step"),
        Tool::Blur => tr("Blur"),
        Tool::Pixels => tr("Pixelate"),
    }
}

/// The buttons of the upright bar, in order.
fn upright() -> Vec<Hit> {
    Tool::ALL.into_iter().map(Hit::Tool).chain([Hit::Color, Hit::Thick, Hit::Undo]).collect()
}

fn action(h: Hit) -> (&'static Icon, &'static str, &'static str) {
    match h {
        Hit::Copy => (&icons::COPY, tr("Copy"), "Ctrl+C"),
        Hit::Save => (&ic::SAVE, tr("Save"), "Ctrl+S"),
        Hit::Share => (&ic::SHARE, tr("Share with a link"), "Ctrl+D"),
        Hit::Pin => (&icons::PIN, tr("Pin on the screen"), "Ctrl+T"),
        Hit::Read => (&ic::READ, tr("Read the text"), "Ctrl+R"),
        Hit::Record => (&ic::RECORD, tr("Record this area"), ""),
        Hit::Create => (&ic::OPEN, tr("Open in Plume Create"), ""),
        Hit::Drop => (&ic::DROP, tr("Send with Plume Drop"), ""),
        Hit::Print => (&ic::PRINT, tr("Print"), "Ctrl+P"),
        Hit::Drag => (&ic::DRAG, tr("Drag the picture into another app"), ""),
        Hit::Undo => (&ic::UNDO, tr("Undo"), "Ctrl+Z"),
        Hit::Sound => (&ic::SOUND, tr("Sound of the PC"), ""),
        Hit::Mic => (&ic::MIC, tr("Microphone"), ""),
        Hit::Pointer => (&ic::POINTER, tr("Show the pointer"), ""),
        _ => (&icons::CLOSE, tr("Close"), "Esc"),
    }
}

fn with_keys(name: &str, keys: &str) -> String {
    if keys.is_empty() { name.to_string() } else { format!("{name} ({keys})") }
}

/// The sizes of the two bars. The upright one takes two columns on a low screen.
pub fn sizes(view: (f32, f32), actions: usize) -> ((f32, f32), (f32, f32), usize) {
    let n = upright().len();
    let cols = if n as f32 * CELL + 2.0 * PAD + 2.0 * GAP > view.1 { 2 } else { 1 };
    let v = (cols as f32 * CELL + 2.0 * PAD, n.div_ceil(cols) as f32 * CELL + 2.0 * PAD);
    // (as many rows as it takes on a narrow screen)
    let per = (((view.0 - 2.0 * (GAP + PAD)) / CELL) as usize).max(1);
    (v, (actions.min(per) as f32 * CELL + 2.0 * PAD, actions.div_ceil(per) as f32 * CELL + 2.0 * PAD), cols)
}

/// Where the bars go around the area `a` of a screen of size `view`: the upright one on the right, the lying one
/// under; on the other side, then inside, when there is no room. They stay in the screen and never cover each other.
pub fn place(a: Rect, view: (f32, f32), v: (f32, f32), h: (f32, f32)) -> (Rect, Rect) {
    let x_in = |x: f32, w: f32| x.clamp(GAP, (view.0 - w - GAP).max(GAP));
    let y_in = |y: f32, h: f32| y.clamp(GAP, (view.1 - h - GAP).max(GAP));
    let fits = |r: &Rect| r.x >= 0.0 && r.y >= 0.0 && r.right() <= view.0 && r.bottom() <= view.1;
    let up = |x: f32, bottom: f32| rect(x, y_in(bottom - v.1, v.1), v.0, v.1);
    let flat = |right: f32, y: f32| rect(x_in(right - h.0, h.0), y, h.0, h.1);
    let ups = [up(a.right() + GAP, a.bottom()), up(a.x - GAP - v.0, a.bottom()), up(x_in(a.right() - GAP - v.0, v.0), a.bottom() - GAP)];
    let flats = [flat(a.right(), a.bottom() + GAP), flat(a.right(), a.y - GAP - h.1), flat(a.right() - GAP, y_in(a.bottom() - GAP - h.1, h.1))];
    for u in ups {
        for f in flats {
            if fits(&u) && fits(&f) && u.inset(-3.0).intersect(&f).is_empty() {
                return (u, f);
            }
        }
    }
    // the area fills the screen, or lies in a corner: the lying bar at its place, the upright one just over it or, for
    // want of height, beside it
    let f = flats.into_iter().find(|f| fits(f)).unwrap_or(flats[2]);
    let x = x_in(a.right() - GAP - v.0, v.0);
    let over = rect(x, f.y - GAP - v.1, v.0, v.1);
    if fits(&over) {
        return (over, f);
    }
    let under = rect(x, f.bottom() + GAP, v.0, v.1);
    if fits(&under) {
        return (under, f);
    }
    let y = y_in(a.bottom() - v.1, v.1);
    let left = rect(f.x - GAP - v.0, y, v.0, v.1);
    if fits(&left) {
        return (left, f);
    }
    let right = rect(f.right() + GAP, y, v.0, v.1);
    if fits(&right) {
        return (right, f);
    }
    // (a very small screen: the lying bar gives way sideways)
    let u = rect(view.0 - GAP - v.0, y, v.0, v.1);
    (u, rect((u.x - GAP - h.0).max(0.0), f.y, h.0, h.1))
}

/// A floating surface under controls.
pub fn panel(c: &mut Canvas, t: &Theme, r: Rect, radius: f32) {
    c.soft_shadow(r, radius, 14.0, 0.34);
    c.fill_round(r, radius, t.solid);
    c.stroke_round(r, radius, t.ring, 1.0);
}

pub struct Bars<'a> {
    pub theme: &'a Theme,
    pub hits: &'a mut Hits<Hit>,
    pub hover: Option<Hit>,
    pub pressed: Option<Hit>,
    pub pop: Option<Pop>,
    /// DIP to pixels of the pictures.
    pub unit: f32,
}

impl Bars<'_> {
    fn st(&self, h: Hit) -> St {
        St::of(&h, self.hover.as_ref(), self.pressed.as_ref())
    }

    fn cell(&mut self, c: &mut Canvas, r: Rect, h: Hit, on: bool, off: bool) {
        let (icon, name) = match h {
            Hit::Tool(t) => (tool_icon(t), with_keys(tool_name(t), &t.key().to_string())),
            h => {
                let (i, n, k) = action(h);
                (i, with_keys(n, k))
            }
        };
        c.btn(r, &Btn::round(icon, &name), self.st(h).on(on).off(off), &h);
        if !off {
            self.hits.add(r, h);
        }
    }

    /// The upright bar. The colour in use is its own button.
    pub fn draw_tools(&mut self, c: &mut Canvas, r: Rect, cols: usize, b: &Board) {
        panel(c, self.theme, r, 12.0);
        self.hits.add(r, Hit::Bar);
        for (i, h) in upright().into_iter().enumerate() {
            let q = rect(r.x + PAD + (i % cols) as f32 * CELL, r.y + PAD + (i / cols) as f32 * CELL, CELL, CELL).inset(1.0);
            match h {
                Hit::Tool(t) => self.cell(c, q, h, b.tool == Some(t), false),
                Hit::Undo => self.cell(c, q, h, false, !b.work.can().0 && b.typing.is_none()),
                Hit::Color => {
                    let st = self.st(h).on(self.pop == Some(Pop::Color));
                    if st.hot || st.on {
                        c.fill_round(q, 8.0, self.theme.fill2);
                    }
                    self.dot(c, q.centered(20.0, 20.0), b.color);
                    c.note_tip(q, Role::Button, tr("Colour"), st, &h);
                    self.hits.add(q, h);
                }
                _ => {
                    let st = self.st(h).on(self.pop == Some(Pop::Thick));
                    if st.hot || st.on {
                        c.fill_round(q, 8.0, self.theme.fill2);
                    }
                    let d = (b.thick / self.unit).clamp(3.0, 20.0);
                    c.fill_round(q.centered(d, d), d / 2.0, self.theme.t1);
                    c.note_tip(q, Role::Button, tr("Thickness"), st, &h);
                    self.hits.add(q, h);
                }
            }
        }
    }

    fn dot(&self, c: &mut Canvas, r: Rect, color: u32) {
        c.fill_round(r, r.w / 2.0, Color::hex(color));
        c.stroke_round(r, r.w / 2.0, if self.theme.dark { Color::hexa(0xffffff, 0.55) } else { Color::hexa(0x000000, 0.28) }, 1.0);
    }

    /// The lying bar.
    pub fn draw_actions(&mut self, c: &mut Canvas, r: Rect, list: &[Hit]) {
        panel(c, self.theme, r, 12.0);
        self.hits.add(r, Hit::Bar);
        let per = (((r.w - 2.0 * PAD) / CELL).round() as usize).max(1);
        for (i, h) in list.iter().enumerate() {
            let q = rect(r.x + PAD + (i % per) as f32 * CELL, r.y + PAD + (i / per) as f32 * CELL, CELL, CELL).inset(1.0);
            self.cell(c, q, *h, false, false);
        }
    }

    /// The open panel, beside the upright bar `r`.
    pub fn draw_pop(&mut self, c: &mut Canvas, r: Rect, room: Rect, b: &Board) {
        let Some(pop) = self.pop else { return };
        let (w, h) = match pop {
            Pop::Color => (5.0 * 32.0 + 16.0, 2.0 * 32.0 + 16.0),
            Pop::Thick => (216.0, 48.0),
        };
        let from = self.hits.rect_of(|x| *x == if pop == Pop::Color { Hit::Color } else { Hit::Thick }).unwrap_or(r);
        let x = if r.x - GAP - w >= room.x { r.x - GAP - w } else { (r.right() + GAP).min(room.right() - w - GAP) };
        let q = rect(x, (from.y + from.h / 2.0 - h / 2.0).clamp(room.y + GAP, (room.bottom() - h - GAP).max(room.y + GAP)), w, h);
        panel(c, self.theme, q, 12.0);
        self.hits.add(q, Hit::Bar);
        match pop {
            Pop::Color => {
                for (i, (col, name)) in COLORS.iter().enumerate() {
                    let s = rect(q.x + 8.0 + (i % 5) as f32 * 32.0, q.y + 8.0 + (i / 5) as f32 * 32.0, 32.0, 32.0);
                    let (hit, on) = (Hit::Swatch(i), b.color == *col);
                    let st = self.st(hit).on(on);
                    if on {
                        c.stroke_round(s.centered(28.0, 28.0), 14.0, self.theme.accent, 2.0);
                    }
                    self.dot(c, s.centered(if st.hot { 23.0 } else { 20.0 }, if st.hot { 23.0 } else { 20.0 }), *col);
                    c.note_tip(s, Role::Choice, tr(name), st, &hit);
                    self.hits.add(s, hit);
                }
            }
            Pop::Thick => {
                let v = b.thick / self.unit;
                let s = rect(q.x + 14.0, q.y, q.w - 66.0, q.h);
                let words = fill("{} px", &[&format!("{:.0}", v)]);
                c.slider(s, tr("Thickness"), &words, (v - THICK.0) / (THICK.1 - THICK.0), self.st(Hit::Slider), &Hit::Slider);
                self.hits.add(s, Hit::Slider);
                draw::text(c, &words, rect(s.right() + 4.0, q.y, 44.0, q.h), 12.0, 500, self.theme.t2, Align::Right);
            }
        }
    }

    /// The bar of a recording about to start: its options, then the start.
    pub fn draw_record(&mut self, c: &mut Canvas, r: Rect, on: [bool; 3]) {
        panel(c, self.theme, r, 12.0);
        self.hits.add(r, Hit::Bar);
        for (i, h) in [Hit::Sound, Hit::Mic, Hit::Pointer].into_iter().enumerate() {
            self.cell(c, rect(r.x + PAD + i as f32 * CELL, r.y + PAD, CELL, CELL).inset(1.0), h, on[i], false);
        }
        let close = rect(r.right() - PAD - CELL, r.y + PAD, CELL, CELL).inset(1.0);
        self.cell(c, close, Hit::Close, false, false);
        let x = r.x + PAD + 3.0 * CELL + 6.0;
        let go = rect(x, r.y + PAD + 1.0, close.x - 6.0 - x, CELL - 2.0);
        c.btn(go, &Btn::new(tr("Record")).icon(&ic::RECORD).primary(), self.st(Hit::Start), &Hit::Start);
        self.hits.add(go, Hit::Start);
    }
}

pub fn record_size(c: &mut Canvas) -> (f32, f32) {
    let w = c.btn_w(&Btn::new(tr("Record")).icon(&ic::RECORD).primary());
    (2.0 * PAD + 4.0 * CELL + 12.0 + w, CELL + 2.0 * PAD)
}

/// The thickness at a point of the slider `s`, in DIP.
pub fn thick_at(s: Rect, p: Pt) -> f32 {
    let k = ((p.x - s.x - 8.0) / (s.w - 16.0).max(1.0)).clamp(0.0, 1.0);
    (THICK.0 + k * (THICK.1 - THICK.0)).round()
}

/// The point where a bar's button is, for a gesture that starts there.
#[allow(dead_code)]
pub fn middle(r: Rect) -> Pt {
    pt(r.x + r.w / 2.0, r.y + r.h / 2.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Wherever the area is, on small and large screens: the bars are whole on the screen, one never under the other.
    #[test]
    fn the_bars_are_always_reachable() {
        for view in [(1920.0f32, 1080.0f32), (1536.0, 864.0), (1280.0, 720.0), (1024.0, 600.0), (3840.0, 2160.0), (720.0, 1280.0)] {
            let (v, h, _) = sizes(view, 11);
            for i in 0..=8 {
                for j in 0..=8 {
                    for (w, hh) in [(4.0, 4.0), (60.0, 40.0), (400.0, 300.0), (view.0 * 0.9, 60.0), (60.0, view.1 * 0.9), (view.0, view.1)] {
                        let a = rect((view.0 - w) * i as f32 / 8.0, (view.1 - hh) * j as f32 / 8.0, w, hh);
                        let (u, f) = place(a, view, v, h);
                        let all = rect(0.0, 0.0, view.0, view.1);
                        for r in [u, f] {
                            assert!(all.contains(pt(r.x, r.y)) && r.right() <= view.0 + 0.1 && r.bottom() <= view.1 + 0.1, "{view:?} {a:?} {r:?}");
                        }
                        assert!(u.intersect(&f).is_empty(), "{view:?} {a:?}: {u:?} {f:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn beside_and_under_when_there_is_room() {
        let view = (1920.0, 1080.0);
        let (v, h, cols) = sizes(view, 11);
        let a = rect(600.0, 400.0, 500.0, 300.0);
        let (u, f) = place(a, view, v, h);
        assert_eq!((cols, u.x, f.y, f.right()), (1, a.right() + GAP, a.bottom() + GAP, a.right()));
        assert_eq!(sizes((900.0, 400.0), 11).2, 2);
    }

    #[test]
    fn thickness() {
        let s = rect(100.0, 0.0, 150.0, 48.0);
        assert_eq!((thick_at(s, pt(0.0, 0.0)), thick_at(s, pt(900.0, 0.0))), (THICK.0, THICK.1));
    }
}
