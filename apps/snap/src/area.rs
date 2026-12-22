//! Rectangles of the screen in real pixels, and what is done with them: drawing one between two points, its handles,
//! the arrow keys, snapping to the edges of windows, whether a window is covered. Coordinates can be negative: a
//! screen on the left of the main one. No Windows call here.

use serde::{Deserialize, Serialize};

/// A rectangle of the Windows desktop, in pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Px {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

pub const fn px(x: i32, y: i32, w: i32, h: i32) -> Px {
    Px { x, y, w, h }
}

impl Px {
    /// The rectangle between two corners, in any order.
    pub fn between(a: (i32, i32), b: (i32, i32)) -> Px {
        px(a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs())
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    pub fn is_empty(&self) -> bool {
        self.w <= 0 || self.h <= 0
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    #[cfg(test)]
    pub fn holds(&self, o: &Px) -> bool {
        o.x >= self.x && o.y >= self.y && o.right() <= self.right() && o.bottom() <= self.bottom()
    }
    pub fn area(&self) -> i64 {
        self.w.max(0) as i64 * self.h.max(0) as i64
    }
    pub fn intersect(&self, o: &Px) -> Px {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        px(x, y, (self.right().min(o.right()) - x).max(0), (self.bottom().min(o.bottom()) - y).max(0))
    }
    /// The smallest rectangle around both (an empty one counts for nothing).
    pub fn union(&self, o: &Px) -> Px {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        px(x, y, self.right().max(o.right()) - x, self.bottom().max(o.bottom()) - y)
    }
    pub fn offset(&self, dx: i32, dy: i32) -> Px {
        px(self.x + dx, self.y + dy, self.w, self.h)
    }
    /// Moved, without changing its size, to stay in `b` (cut when it is larger than `b`).
    pub fn inside(&self, b: &Px) -> Px {
        let (w, h) = (self.w.min(b.w), self.h.min(b.h));
        px(self.x.clamp(b.x, b.right() - w), self.y.clamp(b.y, b.bottom() - h), w, h)
    }
}

/// What a press took hold of: an edge, a corner, or the whole rectangle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    N,
    S,
    W,
    E,
    NW,
    NE,
    SW,
    SE,
    Move,
}

/// The eight handles, with where each one is along the width and the height (0, 1 or 2 halves).
pub const GRIPS: [(Grip, i32, i32); 8] =
    [(Grip::NW, 0, 0), (Grip::NE, 2, 0), (Grip::SW, 0, 2), (Grip::SE, 2, 2), (Grip::N, 1, 0), (Grip::S, 1, 2), (Grip::W, 0, 1), (Grip::E, 2, 1)];

/// The handle at (x, y), within `near` pixels; the inside moves the rectangle.
pub fn grip_at(r: &Px, x: i32, y: i32, near: i32) -> Option<Grip> {
    for (g, hx, hy) in GRIPS {
        let (cx, cy) = (r.x + r.w * hx / 2, r.y + r.h * hy / 2);
        if (x - cx).abs() <= near && (y - cy).abs() <= near {
            return Some(g);
        }
    }
    // the edges between the handles
    let along_x = x >= r.x && x < r.right();
    let along_y = y >= r.y && y < r.bottom();
    let thin = near / 2;
    match () {
        _ if along_x && (y - r.y).abs() <= thin => Some(Grip::N),
        _ if along_x && (y - r.bottom()).abs() <= thin => Some(Grip::S),
        _ if along_y && (x - r.x).abs() <= thin => Some(Grip::W),
        _ if along_y && (x - r.right()).abs() <= thin => Some(Grip::E),
        _ if along_x && along_y => Some(Grip::Move),
        _ => None,
    }
}

/// `from` pulled by one of its handles, (dx, dy) away from where the press was, inside `b`. An edge that crosses the
/// opposite one turns the rectangle over.
pub fn pull(from: &Px, g: Grip, dx: i32, dy: i32, b: &Px) -> Px {
    if g == Grip::Move {
        return from.offset(dx, dy).inside(b);
    }
    let (mut l, mut t, mut r, mut d) = (from.x, from.y, from.right(), from.bottom());
    if matches!(g, Grip::W | Grip::NW | Grip::SW) {
        l = (l + dx).clamp(b.x, b.right());
    }
    if matches!(g, Grip::E | Grip::NE | Grip::SE) {
        r = (r + dx).clamp(b.x, b.right());
    }
    if matches!(g, Grip::N | Grip::NW | Grip::NE) {
        t = (t + dy).clamp(b.y, b.bottom());
    }
    if matches!(g, Grip::S | Grip::SW | Grip::SE) {
        d = (d + dy).clamp(b.y, b.bottom());
    }
    Px::between((l, t), (r, d))
}

/// An arrow key on a chosen rectangle: it moves; with `size`, its right or bottom edge moves instead.
pub fn nudge(r: &Px, dx: i32, dy: i32, size: bool, b: &Px) -> Px {
    if size { px(r.x, r.y, (r.w + dx).clamp(1, b.right() - r.x), (r.h + dy).clamp(1, b.bottom() - r.y)) } else { r.offset(dx, dy).inside(b) }
}

/// The square whose corner is `a` toward `b` (Shift).
pub fn square(a: (i32, i32), b: (i32, i32)) -> (i32, i32) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let n = dx.abs().max(dy.abs());
    (a.0 + if dx < 0 { -n } else { n }, a.1 + if dy < 0 { -n } else { n })
}

/// A point brought to the nearest edge of a window when it is within `near` pixels of it (each axis by itself). Only
/// the edges that pass near the point count, not their extension across the screen.
pub fn snap(p: (i32, i32), windows: &[Px], near: i32) -> (i32, i32) {
    let mut best = (near + 1, near + 1);
    let mut out = p;
    for w in windows {
        if p.1 >= w.y - near && p.1 <= w.bottom() + near {
            for e in [w.x, w.right()] {
                if (p.0 - e).abs() < best.0 {
                    best.0 = (p.0 - e).abs();
                    out.0 = e;
                }
            }
        }
        if p.0 >= w.x - near && p.0 <= w.right() + near {
            for e in [w.y, w.bottom()] {
                if (p.1 - e).abs() < best.1 {
                    best.1 = (p.1 - e).abs();
                    out.1 = e;
                }
            }
        }
    }
    out
}

/// Where a small panel of (w, h) goes under `r` (else over it, else inside its bottom), kept in `b`.
pub fn beside(r: &Px, w: i32, h: i32, gap: i32, b: &Px) -> (i32, i32) {
    let x = (r.x + (r.w - w) / 2).clamp(b.x + gap, (b.right() - w - gap).max(b.x + gap));
    let y = if r.bottom() + gap + h <= b.bottom() {
        r.bottom() + gap
    } else if r.y - gap - h >= b.y {
        r.y - gap - h
    } else {
        (r.bottom() - gap - h).max(b.y + gap)
    };
    (x, y)
}

/// The size of a picture of (w, h) shown in at most (mw, mh), never larger than it is.
pub fn fit(w: f32, h: f32, mw: f32, mh: f32) -> (f32, f32) {
    let k = (mw / w.max(1.0)).min(mh / h.max(1.0)).min(1.0);
    ((w * k).max(1.0), (h * k).max(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    const B: Px = px(-1920, -200, 4480, 1640);

    #[test]
    fn between_two_corners_whatever_their_order() {
        assert_eq!(Px::between((10, 20), (-30, 5)), px(-30, 5, 40, 15));
        assert_eq!(Px::between((-30, 5), (10, 20)), px(-30, 5, 40, 15));
        assert!(Px::between((3, 3), (3, 9)).is_empty());
    }

    #[test]
    fn negative_coordinates_are_as_good_as_others() {
        let r = px(-1920, -200, 100, 100);
        assert!(r.contains(-1920, -200) && !r.contains(-1820, -200) && !r.contains(-1921, -200));
        assert_eq!(r.intersect(&px(-1850, -150, 500, 20)), px(-1850, -150, 30, 20));
        assert_eq!(r.union(&px(0, 0, 10, 10)), px(-1920, -200, 1930, 210));
        assert_eq!(r.union(&Px::default()), r);
        assert_eq!(px(-2000, 0, 100, 100).inside(&B), px(-1920, 0, 100, 100));
    }

    #[test]
    fn handles_and_pulling() {
        let r = px(-100, 50, 200, 100);
        assert_eq!(grip_at(&r, -98, 52, 6), Some(Grip::NW));
        assert_eq!(grip_at(&r, 101, 149, 6), Some(Grip::SE));
        assert_eq!(grip_at(&r, 0, 51, 6), Some(Grip::N));
        assert_eq!(grip_at(&r, -40, 51, 6), Some(Grip::N), "between two handles, the edge");
        assert_eq!(grip_at(&r, 30, 100, 6), Some(Grip::Move));
        assert_eq!(grip_at(&r, 300, 100, 6), None);
        assert_eq!(pull(&r, Grip::SE, 10, -20, &B), px(-100, 50, 210, 80));
        assert_eq!(pull(&r, Grip::W, 250, 0, &B), px(100, 50, 50, 100), "turned over");
        assert_eq!(pull(&r, Grip::Move, -9000, 0, &B), px(-1920, 50, 200, 100));
    }

    #[test]
    fn arrows_move_or_resize() {
        let r = px(0, 0, 10, 10);
        assert_eq!(nudge(&r, -1, 0, false, &B), px(-1, 0, 10, 10));
        assert_eq!(nudge(&r, 10, 0, true, &B), px(0, 0, 20, 10));
        assert_eq!(nudge(&r, -50, 0, true, &B), px(0, 0, 1, 10), "never empty");
    }

    #[test]
    fn edges_of_windows_attract() {
        let w = [px(100, 100, 400, 300)];
        assert_eq!(snap((104, 250), &w, 6), (100, 250));
        assert_eq!(snap((495, 405), &w, 6), (500, 400));
        assert_eq!(snap((104, 900), &w, 6), (104, 900), "far from that window: its edge does not go on across the screen");
        assert_eq!(snap((120, 250), &w, 6), (120, 250));
        assert_eq!(square((0, 0), (-10, 4)), (-10, 10));
    }

    #[test]
    fn beside_an_area() {
        let b = px(0, 0, 1000, 800);
        assert_eq!(beside(&px(400, 100, 200, 100), 100, 40, 8, &b), (450, 208));
        assert_eq!(beside(&px(400, 600, 200, 190), 100, 40, 8, &b), (450, 552), "no room under: over it");
        assert_eq!(beside(&b, 100, 40, 8, &b), (450, 752), "the whole screen: inside");
    }
}
