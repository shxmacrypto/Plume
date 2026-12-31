//! The drawing board: marks made with the pointer and the keyboard over pictures. The frozen screen and the window that
//! marks up a capture again both use it: only where the pictures lie differs. Everything here is in pixels of the
//! pictures; whoever shows the board does the conversion.

pub mod bars;
pub mod model;
pub mod render;

use crate::{
    area::Px,
    pic::{Bgra, Gpu, Tile},
    redact::Hide,
};
use model::{Bx, Doc, P, Shape, Tool, Work, add_point, even, level};
use plume_ui::Gfx;
use render::Patch;
use std::rc::Rc;
use windows::Win32::Graphics::Direct2D::ID2D1RenderTarget;

/// What a press started.
enum Gesture {
    Draw { id: u32, from: P },
    Shift { id: u32, at: P },
    Pull { was: model::Note, handle: usize },
}

/// A text being typed.
pub struct Typing {
    pub id: u32,
    /// The caret, in characters.
    pub at: usize,
    /// It was made by this gesture (left empty, it goes).
    new: bool,
}

/// What hides a part, in the memory of the graphics card: where, a stamp of its pixels (made again when they change), the pixels.
type OnCard = (Px, f32, Gpu);

pub struct Board {
    pub tiles: Vec<Tile>,
    pub work: Work,
    pub tool: Option<Tool>,
    pub color: u32,
    /// In pixels of the pictures.
    pub thick: f32,
    pub chosen: Option<u32>,
    pub typing: Option<Typing>,
    gesture: Option<Gesture>,
    patches: Vec<Patch>,
    /// Those of a surface: one per window that shows the board.
    shown: Vec<(usize, Vec<OnCard>)>,
    gfx: Rc<Gfx>,
}

impl Board {
    pub fn new(gfx: Rc<Gfx>, tiles: Vec<Tile>, color: u32, thick: f32) -> Board {
        Board { tiles, work: Work::default(), tool: None, color, thick, chosen: None, typing: None, gesture: None, patches: vec![], shown: vec![], gfx }
    }

    pub fn doc(&self) -> &Doc {
        &self.work.doc
    }

    fn refresh(&mut self) {
        render::patches(&self.tiles, &self.work.doc, &mut self.patches);
    }

    /// Nothing is drawn any more (the area is chosen again).
    pub fn wipe(&mut self) {
        self.typing = None;
        self.gesture = None;
        self.chosen = None;
        self.work = Work::default();
        self.refresh();
    }

    pub fn choose_tool(&mut self, t: Option<Tool>) {
        self.end_typing();
        self.tool = t;
        self.chosen = None;
    }

    /// The colour for what comes next, and for the mark chosen.
    pub fn set_color(&mut self, c: u32) {
        self.color = c;
        self.restyle(|n| n.color = c);
    }

    pub fn set_thick(&mut self, t: f32) {
        self.thick = t;
        self.restyle(|n| n.thick = t);
    }

    fn restyle(&mut self, f: impl Fn(&mut model::Note)) {
        let Some(id) = self.typing.as_ref().map(|t| t.id).or(self.chosen) else { return };
        let gfx = self.gfx.clone();
        let change = |d: &mut Doc| {
            if let Some(n) = d.get_mut(id) {
                f(n);
                fit(&gfx, n);
            }
        };
        if self.typing.is_some() {
            change(&mut self.work.doc);
        } else {
            self.work.change(change);
        }
        self.refresh();
    }

    /// The handle of the chosen mark under a point.
    pub fn handle_at(&self, p: P, near: f32) -> Option<usize> {
        let n = self.doc().get(self.chosen?)?;
        n.handles().iter().position(|h| (h.0 - p.0).abs() <= near && (h.1 - p.1).abs() <= near)
    }

    /// A mark that a press at this point would take, with the tool in hand.
    pub fn mark_at(&self, p: P, near: f32) -> Option<u32> {
        let id = self.doc().at(p, near)?;
        // with a tool, only the mark already chosen (it was just drawn): anything else starts a new one
        (self.tool.is_none() || self.chosen == Some(id) || matches!(self.tool, Some(Tool::Text)) && self.is_text(id)).then_some(id)
    }

    fn is_text(&self, id: u32) -> bool {
        self.doc().get(id).is_some_and(|n| matches!(n.shape, Shape::Text { .. }))
    }

    /// The button goes down at `p`. True: the board takes it. `near`: how far from a line still counts as on it.
    pub fn press(&mut self, p: P, near: f32, clicks: u8) -> bool {
        self.end_typing();
        if let Some(i) = self.handle_at(p, near * 1.6)
            && let Some(n) = self.chosen.and_then(|id| self.doc().get(id).cloned())
        {
            self.work.begin();
            self.gesture = Some(Gesture::Pull { was: n, handle: i });
            return true;
        }
        if let Some(id) = self.mark_at(p, near) {
            self.chosen = Some(id);
            if self.is_text(id) && (clicks == 2 || self.tool == Some(Tool::Text)) {
                self.type_in(id, false);
                return true;
            }
            self.work.begin();
            self.gesture = Some(Gesture::Shift { id, at: p });
            return true;
        }
        self.chosen = None;
        let Some(tool) = self.tool else { return false };
        self.work.begin();
        let r = Bx { x: p.0, y: p.1, w: 0.0, h: 0.0 };
        let shape = match tool {
            Tool::Pen => Shape::Pen(vec![p]),
            Tool::Marker => Shape::Marker(vec![p]),
            Tool::Line => Shape::Line(p, p),
            Tool::Arrow => Shape::Arrow(p, p),
            Tool::Box => Shape::Box(r, false),
            Tool::Filled => Shape::Box(r, true),
            Tool::Ellipse => Shape::Ellipse(r),
            Tool::Blur => Shape::Hide(r, Hide::Blur),
            Tool::Pixels => Shape::Hide(r, Hide::Pixels),
            Tool::Step => Shape::Step(p),
            Tool::Text => {
                let high = model::letters(self.thick);
                Shape::Text { at: (p.0, p.1 - high * 0.6), text: String::new(), size: (high * 0.4, high * 1.2) }
            }
        };
        let (color, thick) = (self.color, self.thick);
        let id = self.work.doc.add(shape, color, thick);
        if tool == Tool::Text {
            self.type_in(id, true);
        } else {
            self.gesture = Some(Gesture::Draw { id, from: p });
        }
        true
    }

    /// The pointer moves with the button down. `straight`: Shift.
    pub fn drag(&mut self, p: P, straight: bool) {
        match &mut self.gesture {
            None => return,
            Some(Gesture::Draw { id, from }) => {
                let (id, from) = (*id, *from);
                let Some(n) = self.work.doc.get_mut(id) else { return };
                let corner = if straight { even(from, p) } else { p };
                match &mut n.shape {
                    Shape::Pen(v) | Shape::Marker(v) => {
                        if straight {
                            v.truncate(1);
                            v.push(level(from, p));
                        } else if !add_point(v, p, 1.5) {
                            return;
                        }
                    }
                    Shape::Line(_, b) | Shape::Arrow(_, b) => *b = if straight { level(from, p) } else { p },
                    Shape::Box(r, _) | Shape::Ellipse(r) | Shape::Hide(r, _) => *r = Bx::between(from, corner),
                    Shape::Step(c) => *c = p,
                    Shape::Text { .. } => {}
                }
            }
            Some(Gesture::Shift { id, at }) => {
                let (dx, dy) = (p.0 - at.0, p.1 - at.1);
                *at = p;
                if let Some(n) = self.work.doc.get_mut(*id) {
                    n.shift(dx, dy);
                }
            }
            Some(Gesture::Pull { was, handle }) => {
                if let Some(n) = self.work.doc.get_mut(was.id) {
                    n.pull(was, *handle, p, straight);
                }
            }
        }
        self.refresh();
    }

    /// The button is released. True: something was done.
    pub fn release(&mut self) -> bool {
        let Some(g) = self.gesture.take() else { return false };
        if let Gesture::Draw { id, .. } = g {
            // a click with a tool that needs a gesture draws nothing
            let tiny = self.doc().get(id).is_none_or(|n| match &n.shape {
                Shape::Line(a, b) | Shape::Arrow(a, b) => (a.0 - b.0).hypot(a.1 - b.1) < 3.0,
                Shape::Box(r, _) | Shape::Ellipse(r) | Shape::Hide(r, _) => r.w < 3.0 || r.h < 3.0,
                _ => false,
            });
            if tiny {
                self.work.cancel();
                self.refresh();
                return false;
            }
            // (what is drawn by hand is not chosen: the next stroke may cross it)
            self.chosen = self.doc().get(id).is_some_and(|n| !matches!(n.shape, Shape::Pen(_) | Shape::Marker(_))).then_some(id);
        }
        self.work.end();
        self.refresh();
        true
    }

    /// The gesture is given up (the button is still down).
    pub fn drop_gesture(&mut self) -> bool {
        let had = self.gesture.take().is_some();
        if had {
            self.work.cancel();
            self.refresh();
        }
        had
    }

    pub fn undo(&mut self) -> bool {
        self.end_typing();
        self.chosen = None;
        let r = self.work.back();
        self.refresh();
        r
    }

    pub fn redo(&mut self) -> bool {
        self.end_typing();
        self.chosen = None;
        let r = self.work.forth();
        self.refresh();
        r
    }

    pub fn delete_chosen(&mut self) -> bool {
        let Some(id) = self.chosen.take() else { return false };
        self.work.change(|d| d.remove(id));
        self.refresh();
        true
    }

    /// The arrows on the chosen mark.
    pub fn nudge(&mut self, dx: f32, dy: f32) -> bool {
        let Some(id) = self.chosen else { return false };
        self.work.change(|d| {
            if let Some(n) = d.get_mut(id) {
                n.shift(dx, dy);
            }
        });
        self.refresh();
        true
    }

    // ---- the text being typed ----

    fn type_in(&mut self, id: u32, new: bool) {
        self.work.begin();
        self.chosen = None;
        let at = self.text_of(id).map_or(0, |t| t.chars().count());
        self.typing = Some(Typing { id, at, new });
    }

    fn text_of(&self, id: u32) -> Option<&str> {
        match self.doc().get(id).map(|n| &n.shape) {
            Some(Shape::Text { text, .. }) => Some(text),
            _ => None,
        }
    }

    /// Ends the text: an empty one goes.
    pub fn end_typing(&mut self) -> bool {
        let Some(t) = self.typing.take() else { return false };
        if self.text_of(t.id).is_none_or(|s| s.trim().is_empty()) {
            if t.new {
                self.work.cancel();
            } else {
                self.work.doc.remove(t.id);
            }
        }
        self.work.end();
        self.refresh();
        true
    }

    pub fn type_text(&mut self, s: &str) {
        self.edit_text(|text, at| {
            let i = byte_at(text, *at);
            text.insert_str(i, s);
            *at += s.chars().count();
        });
    }

    /// A key while typing. False: not one for the text. `ctrl`: the arrows go by words, the letters are not for it.
    pub fn type_key(&mut self, vk: u16, shift: bool, ctrl: bool) -> bool {
        const BACK: u16 = 0x08;
        const RETURN: u16 = 0x0D;
        const ESCAPE: u16 = 0x1B;
        const END: u16 = 0x23;
        const HOME: u16 = 0x24;
        const LEFT: u16 = 0x25;
        const UP: u16 = 0x26;
        const RIGHT: u16 = 0x27;
        const DOWN: u16 = 0x28;
        const DELETE: u16 = 0x2E;
        if self.typing.is_none() || ctrl && !(END..=DOWN).contains(&vk) {
            return false;
        }
        match vk {
            RETURN if shift => self.type_text("\n"),
            RETURN | ESCAPE => {
                self.end_typing();
            }
            BACK => self.edit_text(|t, at| {
                if *at > 0 {
                    *at -= 1;
                    t.remove(byte_at(t, *at));
                }
            }),
            DELETE => self.edit_text(|t, at| {
                if *at < t.chars().count() {
                    t.remove(byte_at(t, *at));
                }
            }),
            LEFT | RIGHT if ctrl => self.edit_text(|t, at| *at = other_word(t, *at, vk == RIGHT)),
            LEFT => self.edit_text(|_, at| *at = at.saturating_sub(1)),
            RIGHT => self.edit_text(|t, at| *at = (*at + 1).min(t.chars().count())),
            UP | DOWN => self.edit_text(|t, at| *at = other_line(t, *at, vk == DOWN)),
            HOME => self.edit_text(|_, at| *at = 0),
            END => self.edit_text(|t, at| *at = t.chars().count()),
            _ => return false,
        }
        true
    }

    fn edit_text(&mut self, f: impl FnOnce(&mut String, &mut usize)) {
        let Some(t) = &mut self.typing else { return };
        let Some(n) = self.work.doc.get_mut(t.id) else { return };
        if let Shape::Text { text, .. } = &mut n.shape {
            f(text, &mut t.at);
        }
        fit(&self.gfx, n);
    }

    /// The caret to draw: x, y, height.
    pub fn caret(&self) -> Option<(f32, f32, f32)> {
        let t = self.typing.as_ref()?;
        let n = self.doc().get(t.id)?;
        let Shape::Text { at, text, .. } = &n.shape else { return None };
        let units: usize = text.chars().take(t.at).map(char::len_utf16).sum();
        let (x, y, h) = render::caret(&self.gfx, text, n.thick, units);
        Some((at.0 + x, at.1 + y, h))
    }

    // ---- showing and giving ----

    /// Draws the hidden parts and the marks, on a surface already aimed at the pictures. `window`: which one asks (each
    /// has its own graphics memory).
    pub fn paint(&mut self, rt: &ID2D1RenderTarget, window: usize) {
        let i = self.shown.iter().position(|s| s.0 == window).unwrap_or_else(|| {
            self.shown.push((window, vec![]));
            self.shown.len() - 1
        });
        let list = &mut self.shown[i].1;
        list.truncate(self.patches.len());
        for (k, p) in self.patches.iter().enumerate() {
            let stamp = p.px.px.iter().step_by(97).fold(0f32, |a, v| (a * 1.7 + *v as f32) % 65_521.0);
            if list.get(k).is_none_or(|l| l.0 != p.at || l.1 != stamp) {
                list.truncate(k);
                list.push((p.at, stamp, Gpu::default()));
            }
            crate::pic::draw_bitmap(rt, list[k].2.get(rt, &p.px), p.at);
        }
        render::marks(rt, &self.gfx, &self.work.doc);
    }

    /// The part `area` as it leaves Plume Snap.
    pub fn export(&self, area: Px) -> Option<Bgra> {
        render::export(&self.tiles, &self.work.doc, area, &self.gfx)
    }
}

/// The room of a text after a change.
fn fit(gfx: &Gfx, n: &mut model::Note) {
    let thick = n.thick;
    if let Shape::Text { text, size, .. } = &mut n.shape {
        *size = render::measure(gfx, text, thick);
    }
}

/// The caret at `at`, one line lower or higher: as many letters from the start of the line, or its end. On the last line
/// and on the first one: the end and the start of the text.
fn other_line(s: &str, at: usize, down: bool) -> usize {
    let mut starts = vec![0];
    starts.extend(s.chars().enumerate().filter(|(_, c)| *c == '\n').map(|(i, _)| i + 1));
    let all = s.chars().count();
    let line = starts.iter().rposition(|b| *b <= at).unwrap_or(0);
    let to = if down { line + 1 } else { line.wrapping_sub(1) };
    let Some(start) = starts.get(to) else { return if down { all } else { 0 } };
    let end = starts.get(to + 1).map_or(all, |n| n - 1);
    (start + at - starts[line]).min(end)
}

/// The caret one word to the left or to the right.
fn other_word(s: &str, at: usize, right: bool) -> usize {
    let c: Vec<char> = s.chars().collect();
    let mut at = at.min(c.len());
    if right {
        while at < c.len() && !c[at].is_whitespace() {
            at += 1;
        }
        while at < c.len() && c[at].is_whitespace() {
            at += 1;
        }
    } else {
        while at > 0 && c[at - 1].is_whitespace() {
            at -= 1;
        }
        while at > 0 && !c[at - 1].is_whitespace() {
            at -= 1;
        }
    }
    at
}

fn byte_at(s: &str, chars: usize) -> usize {
    s.char_indices().nth(chars).map_or(s.len(), |(i, _)| i)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::area::px;
    use std::sync::Arc;

    fn board() -> Board {
        crate::pic::init_thread();
        let tile = Tile { at: px(0, 0, 400, 300), pic: Arc::new(Bgra::filled(400, 300, [200, 200, 200])) };
        Board::new(Rc::new(Gfx::new().unwrap()), vec![tile], 0xff3b30, 4.0)
    }

    #[test]
    fn drawing_with_the_pointer() {
        let mut b = board();
        assert!(!b.press((50.0, 50.0), 4.0, 1), "no tool: the press is for the area");
        b.choose_tool(Some(Tool::Box));
        assert!(b.press((50.0, 50.0), 4.0, 1));
        b.drag((150.0, 90.0), false);
        assert!(b.release());
        assert_eq!(b.doc().notes[0].shape, Shape::Box(Bx { x: 50.0, y: 50.0, w: 100.0, h: 40.0 }, false));
        // the mark just drawn can be corrected at once, by its handles
        assert!(b.press((150.0, 90.0), 4.0, 1));
        b.drag((200.0, 100.0), false);
        b.release();
        assert_eq!((b.doc().notes.len(), b.doc().notes[0].bounds().w), (1, 154.0));
        // a click with that tool draws nothing, and nothing is to undo
        b.press((300.0, 200.0), 4.0, 1);
        assert!(!b.release());
        assert_eq!(b.doc().notes.len(), 1);
        assert!(b.undo() && b.undo() && !b.undo());
        assert!(b.redo());
        // without a tool the mark is taken and moved
        b.choose_tool(None);
        assert!(b.press((50.0, 70.0), 4.0, 1));
        b.drag((60.0, 75.0), false);
        b.release();
        assert_eq!(b.doc().notes[0].bounds().px().x, 58);
        assert!(b.nudge(1.0, 0.0) && b.delete_chosen() && !b.delete_chosen());
        assert!(b.undo());
        assert_eq!(b.doc().notes.len(), 1);
    }

    #[test]
    fn typing_a_text() {
        let mut b = board();
        b.choose_tool(Some(Tool::Text));
        b.press((50.0, 50.0), 4.0, 1);
        for c in ["B", "o", "é", "n"] {
            b.type_text(c);
        }
        assert!(b.type_key(0x25, false, false) && b.type_key(0x08, false, false), "left, backspace");
        assert!(b.type_key(0x0D, true, false) && !b.type_key(0x70, false, false) && !b.type_key(0x08, false, true));
        let text = |b: &Board| match &b.doc().notes[0].shape {
            Shape::Text { text, .. } => text.clone(),
            _ => String::new(),
        };
        assert_eq!(text(&b), "Bo\nn");
        assert!(b.caret().is_some());
        assert!(b.type_key(0x0D, false, false) && b.typing.is_none());
        // the whole text is one step back
        assert!(b.undo());
        assert!(b.doc().notes.is_empty());
        // an empty text leaves nothing
        b.press((50.0, 50.0), 4.0, 1);
        b.end_typing();
        assert!(b.doc().notes.is_empty());
        assert_eq!(b.work.can(), (false, true));
    }

    #[test]
    fn the_caret_by_lines_and_words() {
        let s = "one two\n\nthrée";
        let line = |at, down| other_line(s, at, down);
        assert_eq!([line(6, false), line(6, true), line(8, true), line(8, false)], [0, 8, 9, 0]);
        assert_eq!([line(12, false), line(12, true), line(14, true)], [8, 14, 14]);
        let word = |at, right| other_word(s, at, right);
        assert_eq!([word(0, true), word(4, true), word(14, true)], [4, 9, 14]);
        assert_eq!([word(14, false), word(9, false), word(4, false), word(0, false)], [9, 4, 0, 0]);
    }

    #[test]
    fn a_line_given_up_is_not_there() {
        let mut b = board();
        b.choose_tool(Some(Tool::Pen));
        b.press((10.0, 10.0), 4.0, 1);
        b.drag((40.0, 40.0), false);
        assert!(b.drop_gesture());
        assert!(b.doc().notes.is_empty() && !b.work.unsaved());
        b.press((10.0, 10.0), 4.0, 1);
        assert!(b.release(), "a dot");
        assert!(b.chosen.is_none());
    }
}
