//! What is drawn over a capture: the marks, their order, undo and redo. Positions are pixels: of the desktop while the
//! screen is frozen, of the picture when it is marked up again from the history. No Windows call here.

use crate::{
    area::{self, Grip, Px},
    redact::Hide,
};

pub type P = (f32, f32);

/// A rectangle, in fractions of a pixel (as it is drawn).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bx {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Bx {
    pub fn between(a: P, b: P) -> Bx {
        Bx { x: a.0.min(b.0), y: a.1.min(b.1), w: (a.0 - b.0).abs(), h: (a.1 - b.1).abs() }
    }
    pub fn grow(&self, d: f32) -> Bx {
        Bx { x: self.x - d, y: self.y - d, w: self.w + 2.0 * d, h: self.h + 2.0 * d }
    }
    pub fn contains(&self, p: P) -> bool {
        p.0 >= self.x && p.0 <= self.x + self.w && p.1 >= self.y && p.1 <= self.y + self.h
    }
    /// Whole pixels: every pixel touched.
    pub fn px(&self) -> Px {
        let (x, y) = (self.x.floor() as i32, self.y.floor() as i32);
        Px { x, y, w: (self.x + self.w).ceil() as i32 - x, h: (self.y + self.h).ceil() as i32 - y }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Pen,
    Line,
    Arrow,
    Box,
    Filled,
    Ellipse,
    Marker,
    Text,
    Step,
    Blur,
    Pixels,
}

impl Tool {
    /// In the order of the toolbar.
    pub const ALL: [Tool; 11] =
        [Tool::Pen, Tool::Line, Tool::Arrow, Tool::Box, Tool::Filled, Tool::Ellipse, Tool::Marker, Tool::Text, Tool::Step, Tool::Blur, Tool::Pixels];

    /// The key that chooses it.
    pub fn key(self) -> char {
        match self {
            Tool::Pen => 'P',
            Tool::Line => 'L',
            Tool::Arrow => 'A',
            Tool::Box => 'R',
            Tool::Filled => 'F',
            Tool::Ellipse => 'E',
            Tool::Marker => 'H',
            Tool::Text => 'T',
            Tool::Step => 'N',
            Tool::Blur => 'B',
            Tool::Pixels => 'X',
        }
    }
    pub fn of_key(vk: u16) -> Option<Tool> {
        Tool::ALL.into_iter().find(|t| t.key() as u16 == vk)
    }
    /// A simple click with it draws something.
    pub fn clicks(self) -> bool {
        matches!(self, Tool::Pen | Tool::Marker | Tool::Text | Tool::Step)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    Arrow(P, P),
    Line(P, P),
    /// The last value: filled.
    Box(Bx, bool),
    Ellipse(Bx),
    Pen(Vec<P>),
    Marker(Vec<P>),
    /// `size`: the room the text takes, measured by whoever draws it.
    Text {
        at: P,
        text: String,
        size: P,
    },
    /// The number is not kept: it is its rank among the steps.
    Step(P),
    Hide(Bx, Hide),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: u32,
    pub shape: Shape,
    /// 0xRRGGBB
    pub color: u32,
    pub thick: f32,
}

/// The height of the letters for a thickness.
pub fn letters(thick: f32) -> f32 {
    12.0 + thick * 4.0
}
/// The radius of a numbered step.
pub fn step_radius(thick: f32) -> f32 {
    10.0 + thick * 2.0
}

fn far(p: P, a: P, b: P) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len = dx * dx + dy * dy;
    let t = if len == 0.0 { 0.0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len).clamp(0.0, 1.0) };
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

impl Note {
    /// The room it takes.
    pub fn bounds(&self) -> Bx {
        let half = self.thick / 2.0;
        let around = |v: &[P], d: f32| {
            let (mut lo, mut hi) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
            for p in v {
                lo = (lo.0.min(p.0), lo.1.min(p.1));
                hi = (hi.0.max(p.0), hi.1.max(p.1));
            }
            if v.is_empty() { Bx::default() } else { Bx::between(lo, hi).grow(d) }
        };
        match &self.shape {
            Shape::Arrow(a, b) => Bx::between(*a, *b).grow(self.thick * 1.5),
            Shape::Line(a, b) => Bx::between(*a, *b).grow(half),
            Shape::Box(r, _) | Shape::Ellipse(r) => r.grow(half),
            Shape::Hide(r, _) => *r,
            Shape::Pen(v) => around(v, half),
            Shape::Marker(v) => around(v, self.thick * 2.0),
            Shape::Text { at, size, .. } => Bx { x: at.0, y: at.1, w: size.0, h: size.1 },
            Shape::Step(c) => Bx { x: c.0, y: c.1, w: 0.0, h: 0.0 }.grow(step_radius(self.thick)),
        }
    }

    /// The point is on it, give or take `near`.
    pub fn hit(&self, p: P, near: f32) -> bool {
        let d = self.thick / 2.0 + near;
        let along = |v: &[P], d: f32| if v.len() == 1 { far(p, v[0], v[0]) <= d } else { v.windows(2).any(|w| far(p, w[0], w[1]) <= d) };
        match &self.shape {
            Shape::Arrow(a, b) => far(p, *a, *b) <= self.thick + near,
            Shape::Line(a, b) => far(p, *a, *b) <= d,
            Shape::Pen(v) => along(v, d),
            Shape::Marker(v) => along(v, self.thick * 2.0 + near),
            Shape::Box(r, true) => r.grow(near).contains(p),
            // the inside of an empty shape lets through
            Shape::Box(r, false) => r.grow(d).contains(p) && !r.grow(-d).contains(p),
            Shape::Ellipse(r) => {
                let (rx, ry) = ((r.w / 2.0).max(0.1), (r.h / 2.0).max(0.1));
                let k = ((p.0 - r.x - rx) / rx).hypot((p.1 - r.y - ry) / ry);
                let e = d / rx.min(ry);
                (1.0 - e..=1.0 + e).contains(&k)
            }
            Shape::Text { .. } | Shape::Hide(..) => self.bounds().grow(near / 2.0).contains(p),
            Shape::Step(c) => (p.0 - c.0).hypot(p.1 - c.1) <= step_radius(self.thick) + near / 2.0,
        }
    }

    pub fn shift(&mut self, dx: f32, dy: f32) {
        let m = |p: &mut P| *p = (p.0 + dx, p.1 + dy);
        match &mut self.shape {
            Shape::Arrow(a, b) | Shape::Line(a, b) => {
                m(a);
                m(b);
            }
            Shape::Box(r, _) | Shape::Ellipse(r) | Shape::Hide(r, _) => (r.x, r.y) = (r.x + dx, r.y + dy),
            Shape::Pen(v) | Shape::Marker(v) => v.iter_mut().for_each(m),
            Shape::Text { at, .. } => m(at),
            Shape::Step(c) => m(c),
        }
    }

    /// Where its handles are. Pulling one is [`Note::pull`].
    pub fn handles(&self) -> Vec<P> {
        match &self.shape {
            Shape::Arrow(a, b) | Shape::Line(a, b) => vec![*a, *b],
            Shape::Box(r, _) | Shape::Ellipse(r) | Shape::Hide(r, _) => {
                area::GRIPS.iter().map(|(_, x, y)| (r.x + r.w * *x as f32 / 2.0, r.y + r.h * *y as f32 / 2.0)).collect()
            }
            _ => vec![],
        }
    }

    /// The handle `i` of `from` (this mark when it was pressed) goes to `p`.
    pub fn pull(&mut self, from: &Note, i: usize, p: P, straight: bool) {
        match (&mut self.shape, &from.shape) {
            (Shape::Arrow(a, b), Shape::Arrow(a0, b0)) | (Shape::Line(a, b), Shape::Line(a0, b0)) => {
                if i == 0 {
                    *a = if straight { level(*b0, p) } else { p };
                } else {
                    *b = if straight { level(*a0, p) } else { p };
                }
            }
            (Shape::Box(r, _) | Shape::Ellipse(r) | Shape::Hide(r, _), Shape::Box(f, _) | Shape::Ellipse(f) | Shape::Hide(f, _)) => {
                let (mut l, mut t, mut rr, mut bb) = (f.x, f.y, f.x + f.w, f.y + f.h);
                let Some((g, ..)) = area::GRIPS.get(i) else { return };
                if matches!(g, Grip::W | Grip::NW | Grip::SW) {
                    l = p.0;
                }
                if matches!(g, Grip::E | Grip::NE | Grip::SE) {
                    rr = p.0;
                }
                if matches!(g, Grip::N | Grip::NW | Grip::NE) {
                    t = p.1;
                }
                if matches!(g, Grip::S | Grip::SW | Grip::SE) {
                    bb = p.1;
                }
                *r = Bx::between((l, t), (rr, bb));
            }
            _ => {}
        }
    }
}

/// The end of a line drawn from `a` to `b` with Shift: by steps of 45 degrees.
pub fn level(a: P, b: P) -> P {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (len, step) = (dx.hypot(dy), std::f32::consts::FRAC_PI_4);
    let t = (dy.atan2(dx) / step).round() * step;
    (a.0 + len * t.cos(), a.1 + len * t.sin())
}

/// The corner opposite `a` with Shift: a square, a circle.
pub fn even(a: P, b: P) -> P {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let n = dx.abs().max(dy.abs());
    (a.0 + n.copysign(dx), a.1 + n.copysign(dy))
}

/// Adds a point to a line drawn by hand, unless it is nearer than `near` to the one before.
pub fn add_point(v: &mut Vec<P>, p: P, near: f32) -> bool {
    if v.last().is_some_and(|l| (l.0 - p.0).hypot(l.1 - p.1) < near) {
        return false;
    }
    v.push(p);
    true
}

/// The marks at one moment.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Doc {
    pub notes: Vec<Note>,
}

impl Doc {
    pub fn get(&self, id: u32) -> Option<&Note> {
        self.notes.iter().find(|n| n.id == id)
    }
    pub fn get_mut(&mut self, id: u32) -> Option<&mut Note> {
        self.notes.iter_mut().find(|n| n.id == id)
    }
    pub fn add(&mut self, shape: Shape, color: u32, thick: f32) -> u32 {
        let id = self.notes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
        self.notes.push(Note { id, shape, color, thick });
        id
    }
    pub fn remove(&mut self, id: u32) {
        self.notes.retain(|n| n.id != id);
    }
    /// The number shown in a step: its rank.
    pub fn number(&self, id: u32) -> usize {
        self.notes.iter().filter(|n| matches!(n.shape, Shape::Step(_))).position(|n| n.id == id).map_or(0, |i| i + 1)
    }
    /// The mark on top at a point. What hides is under the others.
    pub fn at(&self, p: P, near: f32) -> Option<u32> {
        let find = |hide: bool| self.notes.iter().rev().find(|n| matches!(n.shape, Shape::Hide(..)) == hide && n.hit(p, near)).map(|n| n.id);
        find(false).or_else(|| find(true))
    }
}

/// The marks with their past.
#[derive(Debug, Default)]
pub struct Work {
    pub doc: Doc,
    undo: Vec<Doc>,
    redo: Vec<Doc>,
    /// Before the gesture going on.
    before: Option<Doc>,
    /// What was last saved.
    kept: Doc,
}

/// Steps back at most.
const DEEP: usize = 200;

impl Work {
    /// One change, one step back.
    pub fn change<R>(&mut self, f: impl FnOnce(&mut Doc) -> R) -> R {
        self.begin();
        let r = f(&mut self.doc);
        self.end();
        r
    }
    /// A gesture starts: whatever `doc` becomes until [`Work::end`] is one step.
    pub fn begin(&mut self) {
        if self.before.is_none() {
            self.before = Some(self.doc.clone());
        }
    }
    pub fn end(&mut self) {
        if let Some(b) = self.before.take().filter(|b| *b != self.doc) {
            self.undo.push(b);
            if self.undo.len() > DEEP {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
    }
    /// The gesture is given up.
    pub fn cancel(&mut self) {
        if let Some(b) = self.before.take() {
            self.doc = b;
        }
    }
    /// There is something to undo, to redo.
    pub fn can(&self) -> (bool, bool) {
        (!self.undo.is_empty(), !self.redo.is_empty())
    }
    pub fn back(&mut self) -> bool {
        self.cancel();
        let Some(d) = self.undo.pop() else { return false };
        self.redo.push(std::mem::replace(&mut self.doc, d));
        true
    }
    pub fn forth(&mut self) -> bool {
        self.cancel();
        let Some(d) = self.redo.pop() else { return false };
        self.undo.push(std::mem::replace(&mut self.doc, d));
        true
    }
    pub fn mark_saved(&mut self) {
        self.kept = self.doc.clone();
    }
    /// These marks are on the disk: those made since are not.
    pub fn saved_as(&mut self, d: Doc) {
        self.kept = d;
    }
    pub fn unsaved(&self) -> bool {
        self.doc != self.kept
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_and_redo() {
        let mut w = Work::default();
        assert!(!w.unsaved() && w.can() == (false, false));
        let a = w.change(|d| d.add(Shape::Step((10.0, 10.0)), 0xff0000, 4.0));
        let b = w.change(|d| d.add(Shape::Step((50.0, 10.0)), 0xff0000, 4.0));
        assert_eq!((w.doc.number(a), w.doc.number(b)), (1, 2));
        // a gesture in many moves is one step
        w.begin();
        for _ in 0..10 {
            if let Some(n) = w.doc.get_mut(b) {
                n.shift(1.0, 0.0);
            }
        }
        w.end();
        assert_eq!(w.doc.get(b).unwrap().bounds().x, 50.0 + 10.0 - step_radius(4.0));
        w.change(|d| d.remove(a));
        assert_eq!(w.doc.number(b), 1, "the steps are numbered again");
        assert!(w.back());
        assert_eq!(w.doc.number(b), 2);
        assert!(w.back());
        assert_eq!(w.doc.get(b).unwrap().shape, Shape::Step((50.0, 10.0)));
        assert!(w.forth() && w.forth() && !w.forth());
        w.back();
        w.change(|_| ()); // nothing changed: what can be redone stays
        assert_eq!(w.can(), (true, true));
        w.change(|d| d.add(Shape::Line((0.0, 0.0), (5.0, 5.0)), 0, 1.0));
        assert_eq!(w.can(), (true, false));
        assert!(w.unsaved());
        w.mark_saved();
        assert!(!w.unsaved());
        w.begin();
        w.doc.notes.clear();
        w.cancel();
        assert!(!w.unsaved());
    }

    #[test]
    fn what_is_under_the_pointer() {
        let mut d = Doc::default();
        let b = d.add(Shape::Box(Bx { x: 0.0, y: 0.0, w: 200.0, h: 100.0 }, false), 0, 4.0);
        let l = d.add(Shape::Arrow((20.0, 50.0), (180.0, 50.0)), 0, 4.0);
        let h = d.add(Shape::Hide(Bx { x: 10.0, y: 40.0, w: 60.0, h: 30.0 }, Hide::Blur), 0, 4.0);
        assert_eq!(d.at((2.0, 50.0), 4.0), Some(b));
        assert_eq!(d.at((100.0, 52.0), 4.0), Some(l));
        assert_eq!(d.at((40.0, 50.0), 4.0), Some(l), "what hides is under");
        assert_eq!(d.at((40.0, 65.0), 4.0), Some(h));
        assert_eq!(d.at((100.0, 80.0), 4.0), None, "the inside of an empty box");
        let e = d.add(Shape::Ellipse(Bx { x: 300.0, y: 0.0, w: 100.0, h: 100.0 }), 0, 4.0);
        assert_eq!((d.at((300.0, 50.0), 4.0), d.at((350.0, 50.0), 4.0)), (Some(e), None));
        let f = d.add(Shape::Box(Bx { x: 0.0, y: 60.0, w: 200.0, h: 30.0 }, true), 0, 4.0);
        assert_eq!(d.at((100.0, 80.0), 4.0), Some(f), "a filled one is held anywhere");
    }

    #[test]
    fn handles() {
        let mut d = Doc::default();
        let id = d.add(Shape::Box(Bx { x: 10.0, y: 10.0, w: 100.0, h: 50.0 }, false), 0, 4.0);
        let from = d.get(id).unwrap().clone();
        assert_eq!(from.handles().len(), 8);
        d.get_mut(id).unwrap().pull(&from, 3, (150.0, 100.0), false);
        assert_eq!(d.get(id).unwrap().shape, Shape::Box(Bx { x: 10.0, y: 10.0, w: 140.0, h: 90.0 }, false));
        d.get_mut(id).unwrap().pull(&from, 0, (150.0, 100.0), false);
        assert_eq!(d.get(id).unwrap().shape, Shape::Box(Bx { x: 110.0, y: 60.0, w: 40.0, h: 40.0 }, false), "turned over");
        let (x, y) = level((0.0, 0.0), (100.0, 8.0));
        assert!(y.abs() < 0.01 && x > 100.0);
        assert_eq!(even((0.0, 0.0), (-3.0, 10.0)), (-10.0, 10.0));
        assert_eq!(Bx { x: -0.5, y: 0.0, w: 1.0, h: 1.0 }.px(), Px { x: -1, y: 0, w: 2, h: 1 });
    }

    #[test]
    fn hand_drawn_points_and_keys() {
        let mut v = vec![];
        for i in 0..100 {
            add_point(&mut v, (i as f32 * 0.5, 0.0), 2.0);
        }
        assert_eq!(v.len(), 25);
        let n = Note { id: 1, shape: Shape::Pen(v), color: 0, thick: 2.0 };
        assert!(n.hit((20.0, 1.0), 2.0) && !n.hit((20.0, 9.0), 2.0));
        for t in Tool::ALL {
            assert_eq!(Tool::of_key(t.key() as u16), Some(t));
        }
    }
}
