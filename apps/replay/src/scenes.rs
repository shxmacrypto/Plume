//! Test builds only: made-up scenes that look like those of a game, for the clips of the made-up library (nothing here
//! comes from a real game). A few simple shapes, lit by a sun and by lamps, followed ray by ray by the processor.

use crate::pix::Pix;
use std::{
    f32::consts::{PI, TAU},
    ops::{Add, Mul, Sub},
    path::Path,
};

#[derive(Clone, Copy, Debug, Default)]
struct V(f32, f32, f32);

impl Add for V {
    type Output = V;
    fn add(self, o: V) -> V {
        V(self.0 + o.0, self.1 + o.1, self.2 + o.2)
    }
}

impl Sub for V {
    type Output = V;
    fn sub(self, o: V) -> V {
        V(self.0 - o.0, self.1 - o.1, self.2 - o.2)
    }
}

impl Mul for V {
    type Output = V;
    fn mul(self, o: V) -> V {
        V(self.0 * o.0, self.1 * o.1, self.2 * o.2)
    }
}

impl Mul<f32> for V {
    type Output = V;
    fn mul(self, k: f32) -> V {
        V(self.0 * k, self.1 * k, self.2 * k)
    }
}

impl V {
    fn dot(self, o: V) -> f32 {
        self.0 * o.0 + self.1 * o.1 + self.2 * o.2
    }
    fn len(self) -> f32 {
        self.dot(self).sqrt()
    }
    fn unit(self) -> V {
        self * (1.0 / self.len().max(1e-9))
    }
    fn mix(self, o: V, k: f32) -> V {
        self * (1.0 - k) + o * k
    }
    /// Turned around the vertical (`t`: sine, cosine).
    fn turn(self, t: (f32, f32)) -> V {
        V(self.0 * t.1 + self.2 * t.0, self.1, self.2 * t.1 - self.0 * t.0)
    }
}

/// A colour as it is written, as light.
fn rgb(h: u32) -> V {
    let f = |s: u32| ((h >> s & 255) as f32 / 255.0).powf(2.2);
    V(f(16), f(8), f(0))
}

fn step(a: f32, b: f32, x: f32) -> f32 {
    let k = ((x - a) / (b - a)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

fn hash(x: i32, y: i32, z: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77) ^ (z as u32).wrapping_mul(0xc2b2_ae3d);
    h = (h ^ h >> 15).wrapping_mul(0x2c1b_3c6d);
    h = (h ^ h >> 12).wrapping_mul(0x297a_2d39);
    (h ^ h >> 15) as f32 / u32::MAX as f32
}

fn noise(x: f32, y: f32, seed: i32) -> f32 {
    let (i, j) = (x.floor(), y.floor());
    let (u, v) = (step(0.0, 1.0, x - i), step(0.0, 1.0, y - j));
    let h = |a: i32, b: i32| hash(i as i32 + a, j as i32 + b, seed);
    (h(0, 0) * (1.0 - u) + h(1, 0) * u) * (1.0 - v) + (h(0, 1) * (1.0 - u) + h(1, 1) * u) * v
}

/// Several sizes of noise together.
fn rough(x: f32, y: f32, n: i32) -> f32 {
    let (mut s, mut k, mut a) = (0.0, 1.0, 0.5);
    for i in 0..n {
        s += noise(x * k, y * k + i as f32 * 7.3, i) * a;
        (k, a) = (k * 2.03, a * 0.5);
    }
    s
}

#[derive(Clone, Copy, PartialEq)]
enum Form {
    Block,
    Ball,
    /// Upright, its top so many times as wide as its foot.
    Cone(f32),
}

/// What covers a thing.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    Plain,
    Wall,
    Planks,
    Metal,
    Tower,
    Crowd,
    Leaves,
    Panels,
    Rock,
    Planet,
    Shop,
    Sign,
}

struct Thing {
    form: Form,
    at: V,
    half: V,
    turn: (f32, f32),
    colour: V,
    look: Look,
    /// Its own light.
    glow: f32,
    far: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum Floor {
    None,
    Sand,
    Pitch,
    Road,
    /// Hills or mountains, with water under the height 0.
    Land {
        high: f32,
        wide: f32,
        snow: bool,
    },
}

struct Node {
    lo: V,
    hi: V,
    /// Its two halves, or its one thing.
    kids: Result<(usize, usize), usize>,
}

struct Scene {
    things: Vec<Thing>,
    lamps: Vec<(V, V)>,
    floor: Floor,
    eye: V,
    /// Where the eye looks (sine, cosine), how much higher than straight ahead, and how wide it sees.
    turn: (f32, f32),
    tilt: f32,
    wide: f32,
    sun: V,
    sunlight: V,
    /// The sky: above, near the ground, and the light it gives.
    high: V,
    low: V,
    ambient: f32,
    haze: f32,
    clouds: f32,
    stars: bool,
    /// How many rays look for corners.
    rays: i32,
    /// The heights of the land every half metre, from `x0` and `-20`: asked for a million times.
    map: Vec<f32>,
    x0: f32,
    /// The things in boxes, and these in larger ones: a ray looks at few of them.
    tree: Vec<Node>,
}

/// Numbers that look drawn by chance, always the same for a clip.
struct Dice(u32);

impl Dice {
    fn roll(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(1);
        hash(self.0 as i32, 17, 5)
    }
    fn of(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.roll()
    }
    fn one<T: Copy>(&mut self, all: &[T]) -> T {
        all[(self.roll() * all.len() as f32) as usize % all.len()]
    }
}

impl Scene {
    fn put(&mut self, form: Form, at: V, half: V, yaw: f32, colour: V, look: Look) -> &mut Thing {
        let far = if form == Form::Ball { half.0.max(half.1).max(half.2) } else { half.len() };
        self.things.push(Thing { form, at, half, turn: yaw.sin_cos(), colour, look, glow: 0.0, far });
        self.things.last_mut().unwrap()
    }

    fn block(&mut self, at: V, half: V, colour: u32, look: Look) {
        self.put(Form::Block, at, half, 0.0, rgb(colour), look);
    }

    fn light(&mut self, form: Form, at: V, half: V, yaw: f32, colour: V, glow: f32) {
        self.put(form, at, half, yaw, colour, Look::Plain).glow = glow;
    }

    /// Something that moves with the eye, in its own directions (right, up, ahead).
    fn held(&mut self, at: V, half: V, colour: u32, look: Look) -> &mut Thing {
        let yaw = self.turn.0.atan2(self.turn.1);
        let p = self.eye + at.turn(self.turn);
        self.put(Form::Block, p, half, yaw, rgb(colour), look)
    }

    fn car(&mut self, at: V, yaw: f32, colour: u32, boost: f32) {
        let t = yaw.sin_cos();
        let c = rgb(colour);
        let p = |s: &mut Scene, f, a: V, h, c, l| s.put(f, at + a.turn(t), h, yaw, c, l).glow = 0.0;
        let dark = rgb(0x15171c);
        p(self, Form::Block, V(0.0, 0.62, 0.0), V(0.92, 0.2, 2.05), c, Look::Metal);
        p(self, Form::Block, V(0.0, 0.42, 0.0), V(0.98, 0.14, 1.7), dark, Look::Plain);
        p(self, Form::Ball, V(0.0, 0.85, 0.95), V(0.8, 0.16, 1.1), c, Look::Metal);
        p(self, Form::Ball, V(0.0, 0.92, -0.35), V(0.74, 0.5, 1.25), rgb(0x20262e), Look::Metal);
        p(self, Form::Block, V(0.0, 1.32, -0.45), V(0.5, 0.04, 0.55), c, Look::Metal);
        p(self, Form::Block, V(0.0, 1.12, -1.95), V(0.95, 0.035, 0.22), c, Look::Metal);
        for x in [-0.7, 0.7] {
            p(self, Form::Block, V(x, 0.95, -1.95), V(0.04, 0.16, 0.12), dark, Look::Plain);
            for z in [-1.3, 1.3] {
                p(self, Form::Ball, V(x * 1.33, 0.42, z), V(0.17, 0.42, 0.42), dark, Look::Plain);
                p(self, Form::Ball, V(x * 1.52, 0.42, z), V(0.05, 0.24, 0.24), rgb(0xb9c0cc), Look::Metal);
            }
            self.light(Form::Block, at + V(x * 0.85, 0.66, -2.05).turn(t), V(0.24, 0.05, 0.03), yaw, rgb(0xff2a1f), 5.0);
            self.light(Form::Block, at + V(x * 0.9, 0.64, 2.05).turn(t), V(0.2, 0.06, 0.03), yaw, rgb(0xfff1d6), 7.0);
        }
        if boost > 0.0 {
            for i in 0..9 {
                let k = i as f32 / 9.0;
                let tint = rgb(0xffd27a).mix(rgb(colour), k);
                let side = 0.34 * (1.0 - k * 0.8) * boost;
                self.light(Form::Ball, at + V(0.0, 0.62, -2.3 - i as f32 * 0.62).turn(t), V(side, side, 0.5), yaw, tint, 7.0 * (1.0 - k) + 0.6);
            }
            self.lamps.push((at + V(0.0, 0.8, -3.2).turn(t), rgb(colour) * (6.0 * boost)));
        }
    }

    /// Someone, standing; `cape`: from behind, in a long coat.
    fn figure(&mut self, at: V, yaw: f32, colour: u32, cape: bool) {
        let t = yaw.sin_cos();
        let c = rgb(colour);
        let dark = rgb(0x23252c);
        if cape {
            self.put(Form::Cone(0.42), at + V(0.0, 0.72, 0.0), V(0.46, 0.72, 0.4), yaw, c, Look::Leaves);
        } else {
            for (x, z) in [(-0.14, 0.12), (0.14, -0.12)] {
                self.put(Form::Block, at + V(x, 0.42, z).turn(t), V(0.1, 0.42, 0.12), yaw, dark, Look::Plain);
            }
            self.put(Form::Block, at + V(0.0, 1.12, 0.0), V(0.26, 0.32, 0.15), yaw, c, Look::Plain);
            self.put(Form::Block, at + V(0.0, 1.16, -0.23).turn(t), V(0.19, 0.24, 0.1), yaw, c * 0.45, Look::Plain);
            for x in [-0.34, 0.34] {
                self.put(Form::Block, at + V(x, 1.12, 0.1).turn(t), V(0.075, 0.28, 0.1), yaw, c * 0.8, Look::Plain);
            }
            self.put(Form::Block, at + V(0.12, 1.12, 0.45).turn(t), V(0.04, 0.06, 0.4), yaw, dark, Look::Metal);
        }
        self.put(Form::Ball, at + V(0.0, 1.62, 0.0), V(0.17, 0.2, 0.18), yaw, if cape { c * 0.8 } else { rgb(0xc99a78) }, Look::Plain);
        if !cape {
            self.put(Form::Ball, at + V(0.0, 1.7, -0.02).turn(t), V(0.19, 0.16, 0.2), yaw, dark, Look::Plain);
        }
    }

    fn tree(&mut self, at: V, tall: f32, colour: u32, round: bool) {
        self.put(Form::Cone(0.7), at + V(0.0, tall * 0.16, 0.0), V(tall * 0.035, tall * 0.18, tall * 0.035), 0.0, rgb(0x5a4030), Look::Planks);
        if round {
            for (x, y, z, r) in [(0.0, 0.62, 0.0, 0.3), (0.2, 0.5, 0.08, 0.2), (-0.19, 0.52, -0.05, 0.21), (0.03, 0.82, 0.04, 0.19)] {
                self.put(Form::Ball, at + V(x, y, z) * tall, V(r, r * 0.86, r) * tall, 0.0, rgb(colour), Look::Leaves);
            }
        } else {
            for (y, r) in [(0.36, 0.23), (0.56, 0.18), (0.76, 0.125)] {
                self.put(Form::Cone(0.12), at + V(0.0, y * tall, 0.0), V(r * tall, 0.17 * tall, r * tall), 0.0, rgb(colour), Look::Leaves);
            }
        }
    }
}

// ───────────────────────── the scenes ─────────────────────────

fn plain_scene() -> Scene {
    Scene {
        things: vec![],
        lamps: vec![],
        floor: Floor::None,
        eye: V(0.0, 1.7, 0.0),
        turn: (0.0, 1.0),
        tilt: 0.0,
        wide: 0.9,
        sun: V(0.5, 0.5, 0.5).unit(),
        sunlight: V(1.0, 1.0, 1.0),
        high: rgb(0x3f7fd0),
        low: rgb(0xbfd8ee),
        ambient: 0.8,
        haze: 0.004,
        clouds: 0.0,
        stars: false,
        rays: 2,
        map: vec![],
        x0: 0.0,
        tree: vec![],
    }
}

/// A street of a warm town, seen by the one who plays.
fn town(d: &mut Dice, t: f32) -> Scene {
    let side: f32 = d.one(&[-1.0, 1.0]);
    let late = d.roll();
    let yaw = side * (0.10 + 0.05 * (t * 5.0).sin());
    let mut s = Scene {
        floor: Floor::Sand,
        eye: V(-side * 1.2, 1.7, t * 9.0),
        turn: yaw.sin_cos(),
        tilt: 0.06,
        sun: V(-side * 0.75, 0.32 + 0.3 * late, 0.35).unit(),
        sunlight: rgb(0xffc98a).mix(rgb(0xfff0dc), late) * 3.4,
        high: rgb(0x3b78c4),
        low: rgb(0xf3cfa0).mix(rgb(0xcfe3f2), late),
        ambient: 0.62,
        haze: 0.009,
        clouds: 0.6,
        ..plain_scene()
    };
    let walls = [0xd9b98c, 0xe3c9a0, 0xc99f73, 0xcf8f66, 0xe8d8bd, 0xb98d6a];
    for x in [-1.0, 1.0] {
        let mut z = -6.0;
        while z < 80.0 {
            let (long, tall) = (d.of(3.0, 5.5), d.of(2.6, 5.2));
            let back = d.of(0.0, 1.4);
            let deep = 4.0;
            let c = d.one(&walls);
            let at = V(x * (5.2 + back + deep), tall, z + long);
            s.block(at, V(deep, tall, long), c, Look::Wall);
            s.block(at + V(0.0, tall + 0.12, 0.0), V(deep + 0.16, 0.14, long + 0.05), 0xb79468, Look::Plain);
            if d.roll() < 0.55 {
                // (a cloth over a shop)
                let cloth = d.one(&[0xb5382e, 0x2f6f8f, 0xd08a2a, 0x3d7a55]);
                s.block(V(x * (4.6 + back), 2.75, z + long), V(0.75, 0.05, long * 0.55), cloth, Look::Panels);
            }
            if d.roll() < 0.4 {
                s.put(Form::Ball, at + V(0.0, tall, 0.0), V(1.9, 1.7, 1.9), 0.0, rgb(0xe9d9bd), Look::Plain);
            }
            z += 2.0 * long + if d.roll() < 0.25 { 2.4 } else { 0.05 };
        }
    }
    // the gate at the end, and its tower
    let far = d.of(44.0, 56.0);
    for x in [-3.6, 3.6] {
        s.block(V(x, 3.4, far), V(1.3, 3.4, 1.4), 0xd8b484, Look::Wall);
    }
    s.block(V(0.0, 7.4, far), V(5.4, 1.1, 1.5), 0xcaa273, Look::Wall);
    s.put(Form::Cone(0.8), V(side * 9.5, 10.0, far + 9.0), V(2.4, 11.0, 2.4), 0.0, rgb(0xe2c79c), Look::Tower);
    s.put(Form::Ball, V(side * 9.5, 21.0, far + 9.0), V(2.3, 2.9, 2.3), 0.0, rgb(0x3f8f94), Look::Plain);
    for _ in 0..7 {
        let (x, z) = (d.one(&[-1.0, 1.0]) * d.of(2.2, 4.4), d.of(9.0, 42.0));
        if d.roll() < 0.65 {
            let (h, yaw) = (d.of(0.5, 0.75), d.of(0.0, 1.5));
            let c = d.one(&[0xa97a45, 0x8d6a3d, 0x5f7a55]);
            s.put(Form::Block, V(x, h, z), V(h, h, h), yaw, rgb(c), Look::Planks);
            if d.roll() < 0.6 {
                s.put(Form::Block, V(x + 0.2, 2.0 * h + h * 0.7, z), V(h * 0.7, h * 0.7, h * 0.7), yaw + 0.4, rgb(c), Look::Planks);
            }
        } else {
            for i in 0..2 {
                s.put(Form::Cone(1.0), V(x + i as f32 * 0.75, 0.55, z), V(0.34, 0.55, 0.34), 0.0, rgb(d.one(&[0xb8452e, 0x3f6f8a])), Look::Metal);
            }
        }
    }
    for i in 0..3 {
        let z = s.eye.2 + d.of(10.0, 16.0) + i as f32 * 8.0;
        s.figure(V(d.of(-2.8, 2.8) + side * 0.8, 0.0, z), PI + d.of(-0.7, 0.7), d.one(&[0x9c3a35, 0x4a5a78, 0x6b5a3c]), false);
    }
    // what the player holds: a made-up tool, all of plain blocks
    let accent = d.one(&[0x35d6c6, 0xff9a3c, 0xb06bff]);
    s.held(V(0.36, -0.29, 0.95), V(0.052, 0.062, 0.36), 0x3c4048, Look::Metal);
    s.held(V(0.36, -0.212, 0.88), V(0.03, 0.02, 0.27), 0x23262c, Look::Plain);
    s.held(V(0.36, -0.268, 1.46), V(0.02, 0.02, 0.2), 0x1b1d22, Look::Metal);
    s.held(V(0.36, -0.17, 0.72), V(0.026, 0.028, 0.04), 0x17191d, Look::Plain);
    s.held(V(0.36, -0.43, 0.76), V(0.032, 0.1, 0.05), 0x2a2d34, Look::Plain);
    s.held(V(0.36, -0.41, 1.02), V(0.03, 0.09, 0.06), 0x2a2d34, Look::Plain);
    s.held(V(0.306, -0.28, 1.0), V(0.004, 0.012, 0.2), accent, Look::Plain).glow = 3.0;
    s.held(V(0.37, -0.46, 0.68), V(0.06, 0.06, 0.09), 0x4b3a2c, Look::Plain);
    s.held(V(0.42, -0.53, 0.48), V(0.075, 0.075, 0.2), 0x5b6b58, Look::Plain);
    s.held(V(0.3, -0.4, 1.12), V(0.055, 0.05, 0.075), 0x4b3a2c, Look::Plain);
    s
}

/// Cars that play ball in a stadium.
fn stadium(d: &mut Dice, t: f32) -> Scene {
    let day = d.roll() < 0.4;
    let a = d.of(0.0, TAU) + t * 5.0;
    let ball = V(a.sin() * 9.0, 4.2 + 2.6 * (t * 9.0 + a).sin().abs(), 27.0 + 5.0 * a.cos());
    let me = V(a.sin() * -6.0, 0.0, 9.0);
    let aim = (ball.0 - me.0).atan2(ball.2 - me.2);
    let eye = V(me.0 - aim.sin() * 7.5, 3.1, me.2 - aim.cos() * 7.5);
    let mut s = Scene {
        floor: Floor::Pitch,
        eye,
        turn: (aim * 0.9).sin_cos(),
        tilt: 0.10,
        wide: 1.0,
        sun: V(-0.45, 0.7, -0.35).unit(),
        sunlight: if day { rgb(0xfff2dc) * 3.0 } else { rgb(0xcfdcff) * 1.7 },
        high: rgb(if day { 0x3a83dd } else { 0x141a3c }),
        low: rgb(if day { 0xb9dbf5 } else { 0x7a4a86 }),
        ambient: if day { 0.8 } else { 0.7 },
        haze: 0.0035,
        clouds: if day { 0.8 } else { 0.35 },
        stars: !day,
        ..plain_scene()
    };
    let (blue, orange) = (0x2f7bff, 0xff7a1f);
    // the stands, all around
    for i in 0..5 {
        let k = i as f32;
        for x in [-1.0, 1.0] {
            s.block(V(x * (38.0 + 4.0 * k), 3.0 + 2.6 * k, 30.0), V(2.0, 1.3, 62.0), 0x59617a, Look::Crowd);
        }
        s.block(V(0.0, 5.0 + 2.6 * k, 76.0 + 4.0 * k), V(42.0, 1.3, 2.0), 0x59617a, Look::Crowd);
    }
    for x in [-1.0, 1.0] {
        s.block(V(x * 35.6, 1.1, 30.0), V(0.4, 1.1, 60.0), 0x2a3150, Look::Panels);
        s.light(Form::Block, V(x * 35.1, 2.25, 30.0), V(0.12, 0.1, 60.0), 0.0, rgb(if x < 0.0 { blue } else { orange }), 3.0);
        for z in [6.0, 36.0, 66.0] {
            s.block(V(x * 62.0, 13.0, z), V(0.6, 13.0, 0.6), 0x3a4157, Look::Plain);
            s.light(Form::Block, V(x * 60.6, 26.5, z), V(0.7, 2.0, 4.6), 0.0, rgb(0xf4f7ff), 9.0);
        }
    }
    // the goal
    let g = rgb(orange);
    s.block(V(-23.0, 3.2, 73.0), V(12.8, 3.2, 0.6), 0x2a3150, Look::Panels);
    s.block(V(23.0, 3.2, 73.0), V(12.8, 3.2, 0.6), 0x2a3150, Look::Panels);
    for x in [-9.8, 9.8] {
        s.light(Form::Block, V(x, 3.6, 72.2), V(0.28, 3.6, 0.28), 0.0, g, 5.0);
    }
    s.light(Form::Block, V(0.0, 7.2, 72.2), V(10.1, 0.28, 0.28), 0.0, g, 5.0);
    s.block(V(0.0, 3.6, 78.0), V(9.8, 3.6, 0.3), 0x7a3a14, Look::Panels);
    s.lamps.push((V(0.0, 4.0, 70.0), g * 60.0));
    s.put(Form::Ball, ball, V(2.3, 2.3, 2.3), a, rgb(0xd9dee8), Look::Panels);
    s.car(me, aim, blue, 1.0);
    let b = a * 1.7;
    s.car(ball + V(6.0 + 2.0 * b.sin(), -ball.1, 7.0), -2.2 + b.sin() * 0.4, orange, 0.0);
    s.car(ball + V(-8.0, -ball.1, 3.0 + 3.0 * b.cos()), 1.4 + b.cos() * 0.5, d.one(&[blue, orange]), 0.7);
    s
}

/// A city by night, after the rain.
fn city(d: &mut Dice, t: f32) -> Scene {
    let z0 = t * 60.0;
    let mut s = Scene {
        floor: Floor::Road,
        eye: V(1.6, 2.1, z0),
        turn: (d.of(-0.06, 0.06) + 0.03 * (t * 7.0).sin()).sin_cos(),
        tilt: 0.12,
        wide: 0.95,
        sun: V(-0.3, 0.6, -0.5).unit(),
        sunlight: rgb(0x8fa6ff) * 0.16,
        high: rgb(0x090b1e),
        low: d.one(&[rgb(0x4a2560), rgb(0x1d3a66), rgb(0x5a2a44)]),
        ambient: 0.5,
        haze: 0.0085,
        clouds: 0.3,
        ..plain_scene()
    };
    let neon = [0xff2e88, 0x21d4fd, 0xffb02e, 0x9b5cff, 0x2effb0];
    for x in [-1.0, 1.0] {
        s.block(V(x * 10.5, 0.09, z0 + 60.0), V(2.2, 0.09, 100.0), 0x4a4d58, Look::Plain);
        let mut z = z0 - 8.0;
        while z < z0 + 130.0 {
            let (long, tall) = (d.of(4.5, 8.0), d.of(7.0, 24.0));
            let c = d.one(&[0x343a4c, 0x3e3a4a, 0x2b3542, 0x453c40]);
            s.block(V(x * 20.0, tall, z + long), V(7.6, tall, long), c, Look::Tower);
            // a lit shop, and a sign over the street
            let (a, b) = (rgb(d.one(&neon)), rgb(d.one(&neon)));
            s.light(Form::Block, V(x * 12.38, 1.6, z + long), V(0.05, 1.1, long * 0.75), 0.0, a.mix(V(1.0, 0.85, 0.6), 0.65), 1.3);
            s.things.last_mut().unwrap().look = Look::Shop;
            s.lamps.push((V(x * 10.0, 2.4, z + long), a.mix(V(1.0, 0.85, 0.6), 0.4) * 5.0));
            if d.roll() < 0.8 {
                let (y, h) = (d.of(4.5, 9.0), d.of(0.9, 2.6));
                let at = V(x * 11.5, y, z + d.of(0.5, long));
                s.block(at, V(0.82, h + 0.1, 0.1), 0x16181f, Look::Plain);
                s.light(Form::Block, at, V(0.7, h, 0.14), 0.0, b, 3.6);
                s.things.last_mut().unwrap().look = Look::Sign;
                s.lamps.push((at + V(-x * 1.4, 0.0, -0.8), b * 9.0));
            }
            z += 2.0 * long + 0.6;
        }
        for i in 0..7 {
            let z = (z0 / 17.0).floor() * 17.0 + 9.0 + i as f32 * 17.0;
            s.put(Form::Cone(0.7), V(x * 8.9, 3.4, z), V(0.09, 3.4, 0.09), 0.0, rgb(0x2a2d36), Look::Plain);
            s.block(V(x * 8.1, 6.8, z), V(0.9, 0.05, 0.07), 0x2a2d36, Look::Plain);
            s.light(Form::Block, V(x * 7.5, 6.7, z), V(0.35, 0.05, 0.12), 0.0, rgb(0xffd9a0), 9.0);
            s.lamps.push((V(x * 7.5, 6.2, z), rgb(0xffcf92) * 11.0));
        }
    }
    s.car(V(1.7, 0.0, z0 + 6.8), 0.04 * (t * 9.0).sin(), d.one(&[0xd8263a, 0x1f6feb, 0xf2b01e, 0x8a3ffc]), 0.0);
    for i in 0..4 {
        let (lane, z) = (d.one(&[-5.0, -1.8, 5.0]), z0 + 17.0 + i as f32 * d.of(11.0, 15.0));
        s.car(V(lane, 0.0, z), if lane < 0.0 { PI } else { 0.0 }, d.one(&[0x8f98a8, 0x2e3440, 0xb03a2e, 0xd9d9d9]), 0.0);
        if lane < 0.0 {
            s.lamps.push((V(lane, 0.8, z - 4.0), rgb(0xfff1d6) * 9.0));
        }
    }
    s
}

/// A castle in the mountains, and those who go there.
fn castle(d: &mut Dice, t: f32) -> Scene {
    let night = d.roll() < 0.5;
    let floor = Floor::Land { high: 19.0, wide: 46.0, snow: true };
    let x0 = d.of(-400.0, 400.0).round();
    let side: f32 = d.one(&[-1.0, 1.0]);
    let mut s = Scene {
        floor,
        eye: V(x0, 0.0, t * 7.0),
        turn: (side * 0.05).sin_cos(),
        tilt: 0.15,
        wide: 0.92,
        sun: V(-side * 0.8, if night { 0.5 } else { 0.32 }, if night { 0.3 } else { -0.12 }).unit(),
        sunlight: if night { rgb(0xa9c1ff) * 1.1 } else { rgb(0xffb878) * 3.3 },
        high: rgb(if night { 0x101b3f } else { 0x3a5fa8 }),
        low: rgb(if night { 0x4a5f96 } else { 0xd9b4a6 }),
        ambient: if night { 0.55 } else { 0.7 },
        haze: if night { 0.0052 } else { 0.0034 },
        clouds: 0.7,
        stars: night,
        ..plain_scene()
    };
    s.eye.1 = land(floor, s.eye.0, s.eye.2).max(0.0) + 2.6;
    let ground = |x: f32, z: f32| land(floor, x, z).max(0.0);
    // the castle, on its rock
    let (cx, cz) = (x0 + side * 13.0, 74.0);
    let foot = ground(cx, cz).clamp(5.0, 8.0) + 3.0;
    let stone = rgb(0x9a94a0);
    s.put(Form::Cone(0.62), V(cx, foot - 9.0, cz), V(19.0, 9.6, 15.0), 0.0, rgb(0x6c675f), Look::Rock);
    let roof = d.one(&[0x35507a, 0x7a3434, 0x3d6650]);
    for (x, z, r, h) in
        [(-8.0, -4.0, 2.0, 6.0), (8.0, -4.0, 2.0, 5.2), (-4.4, 3.0, 2.3, 10.0), (3.6, 1.0, 2.9, 13.5), (7.0, 5.0, 1.8, 8.6), (0.0, -5.0, 1.5, 4.4)]
    {
        let at = V(cx + x, foot + h, cz + z);
        s.put(Form::Cone(0.9), at, V(r, h, r), 0.0, stone, Look::Tower);
        s.put(Form::Cone(1.0), at + V(0.0, h, 0.0), V(r * 1.12, 0.35, r * 1.12), 0.0, stone * 0.85, Look::Rock);
        s.put(Form::Cone(0.02), at + V(0.0, h + r * 1.35, 0.0), V(r * 1.16, r * 1.3, r * 1.16), 0.0, rgb(roof), Look::Leaves);
    }
    s.put(Form::Block, V(cx, foot + 2.6, cz - 4.0), V(8.0, 2.6, 0.9), 0.0, stone, Look::Wall);
    s.put(Form::Block, V(cx, foot + 4.2, cz + 2.0), V(5.4, 4.2, 3.2), 0.0, stone, Look::Tower);
    for i in 0..46 {
        let a = d.one(&[-1.0, 1.0]);
        let z = s.eye.2 + 9.0 + i as f32 * 1.35;
        let x = x0 + a * d.of(5.0 + (z - s.eye.2) * 0.1, 10.0 + (z - s.eye.2) * 0.55);
        let y = ground(x, z);
        if y > 0.4 && (x - cx).abs() + (z - cz).abs() > 24.0 {
            let tall = d.of(3.4, 6.5);
            s.tree(V(x, y - 0.2, z), tall, d.one(&[0x2f5a40, 0x3b6a44, 0x27503f]), false);
        }
    }
    // the ones who travel, and their lantern
    for (i, c) in [0x7a2f3a, 0x2f4f7a, 0x6a5a2c].into_iter().enumerate() {
        let (x, z) = (x0 - side * 0.9 + (i as f32 - 1.0) * 1.35, s.eye.2 + 6.6 + (i % 2) as f32 * 1.1);
        s.figure(V(x, ground(x, z), z), 0.0, c, true);
        if i == 1 {
            let at = V(x + 0.55, ground(x, z) + 1.2, z + 0.1);
            s.light(Form::Ball, at, V(0.09, 0.12, 0.09), 0.0, rgb(0xffc15a), 12.0);
            s.lamps.push((at + V(0.0, 0.2, 0.0), rgb(0xffa94a) * 7.0));
        }
    }
    s
}

/// A ship among rocks, before a planet.
fn space(d: &mut Dice, t: f32) -> Scene {
    let side: f32 = d.one(&[-1.0, 1.0]);
    let world = d.one(&[0xc9824f, 0x4f8fc9, 0x8f6fc0, 0x5fa88a]);
    let mut s = Scene {
        eye: V(0.0, 1.9, 0.0),
        turn: (side * 0.06 * (t * 6.0).cos()).sin_cos(),
        tilt: 0.02,
        sun: V(-side * 0.8, 0.45, -0.25).unit(),
        sunlight: rgb(0xfff1de) * 3.4,
        high: rgb(0x05060f),
        low: rgb(0x05060f).mix(rgb(world), 0.08),
        ambient: 0.35,
        haze: 0.0,
        stars: true,
        ..plain_scene()
    };
    s.put(Form::Ball, V(side * (150.0 - 30.0 * t), 40.0, 420.0), V(150.0, 150.0, 150.0), d.of(0.0, 3.0), rgb(world), Look::Planet);
    s.put(Form::Ball, V(-side * 170.0, 118.0, 430.0), V(17.0, 17.0, 17.0), 1.0, rgb(0xb9b4aa), Look::Rock);
    for i in 0..44 {
        let z = 14.0 + i as f32 * 3.6 - t * 12.0;
        let r = d.of(0.35, 1.0) * (0.7 + z * 0.022);
        let at = V(d.of(-1.0, 1.0) * (7.0 + z * 0.75), d.of(-0.62, 0.5) * (4.0 + z * 0.55), z);
        if at.0.abs() > 3.4 && z > 8.0 {
            s.put(Form::Ball, at, V(r, r * d.of(0.6, 0.95), r * d.of(0.7, 1.1)), d.of(0.0, 3.0), rgb(0x8a7d72), Look::Rock);
        }
    }
    let (x, y, z) = (0.5 * (t * 8.0).sin(), 0.35 + 0.25 * (t * 11.0).cos(), 8.2);
    let me = V(x, y, z);
    let paint = d.one(&[0xd84a3a, 0x2f86d8, 0xe0a020]);
    let grey = 0xc6ccd6;
    s.put(Form::Ball, me, V(0.52, 0.36, 2.3), 0.0, rgb(grey), Look::Metal);
    s.put(Form::Ball, me + V(0.0, 0.26, 0.7), V(0.26, 0.22, 0.75), 0.0, rgb(0x1c2f48), Look::Metal);
    s.block(me + V(0.0, 0.42, -1.35), V(0.045, 0.42, 0.55), paint, Look::Metal);
    for a in [-1.0, 1.0] {
        s.block(me + V(a * 1.25, -0.05, -0.55), V(1.0, 0.05, 0.62), grey, Look::Panels);
        s.block(me + V(a * 2.2, 0.0, -0.4), V(0.07, 0.2, 1.05), paint, Look::Metal);
        s.put(Form::Ball, me + V(a * 0.72, -0.04, -1.2), V(0.27, 0.27, 0.95), 0.0, rgb(0x4a505c), Look::Metal);
        for i in 0..6 {
            let k = i as f32 / 6.0;
            let r = 0.2 * (1.0 - k * 0.7);
            s.light(
                Form::Ball,
                me + V(a * 0.72, -0.04, -2.05 - i as f32 * 0.2),
                V(r, r, 0.22),
                0.0,
                rgb(0x9fdcff).mix(rgb(0x2f6bff), k),
                9.0 * (1.0 - k) + 1.0,
            );
        }
    }
    s.lamps.push((me + V(0.0, 0.2, -2.6), rgb(0x4f9bff) * 3.0));
    // the other ship, its shots and ours
    let foe = V(-side * (5.5 + 2.0 * (t * 5.0).sin()), 4.0, 36.0);
    s.put(Form::Ball, foe, V(1.0, 0.7, 2.6), 0.6 * side, rgb(0x5a5662), Look::Metal);
    s.put(Form::Block, foe, V(3.2, 0.08, 0.9), 0.6 * side, rgb(0x7a2f2f), Look::Panels);
    for i in 0..5 {
        let k = 0.12 + i as f32 * 0.19;
        for a in [-0.32, 0.32] {
            let at = (me + V(a * 6.0 * (1.0 - k), 0.0, 1.0)).mix(foe, k);
            let yaw = (foe.0 - me.0).atan2(foe.2 - me.2);
            s.light(Form::Ball, at, V(0.05, 0.05, 1.1), yaw, rgb(0x5dffb4), 9.0);
        }
    }
    for (x, y, z, r) in [(0.0, 0.0, -1.2, 1.1), (0.7, 0.5, -1.7, 0.7), (-0.6, -0.4, -1.0, 0.6)] {
        s.light(Form::Ball, foe + V(x, y, z), V(r, r * 0.9, r), 0.0, rgb(0xff8a2a).mix(rgb(0xfff0b0), r - 0.5), 5.0);
    }
    s
}

/// Green hills by the sea, a sunny day.
fn hills(d: &mut Dice, t: f32) -> Scene {
    let floor = Floor::Land { high: 9.0, wide: 30.0, snow: false };
    let x0 = d.of(-300.0, 300.0).round();
    let side: f32 = d.one(&[-1.0, 1.0]);
    let mut s = Scene {
        floor,
        eye: V(x0, 0.0, t * 14.0),
        turn: (side * 0.08 + 0.05 * (t * 6.0).sin()).sin_cos(),
        tilt: 0.05,
        sun: V(-side * 0.6, 0.62, 0.1).unit(),
        sunlight: rgb(0xffeac6) * 2.7,
        high: rgb(0x2f86e6),
        low: rgb(0xc4e4fa),
        ambient: 0.85,
        haze: 0.0042,
        clouds: 1.0,
        ..plain_scene()
    };
    let ground = |x: f32, z: f32| land(floor, x, z).max(0.0);
    let me = V(x0 - side * 0.35, ground(x0 - side * 0.35, s.eye.2 + 4.6), s.eye.2 + 4.6);
    s.eye.1 = (ground(s.eye.0, s.eye.2) + 1.6).max(me.1 + 2.45);
    let greens = [0x4f9a3d, 0x3f8a46, 0x74a83a, 0xd9822b];
    for i in 0..40 {
        let z = s.eye.2 + 9.0 + i as f32 * 1.9;
        let x = x0 + d.one(&[-1.0, 1.0]) * d.of(4.5, 9.0 + (z - s.eye.2) * 0.62);
        let y = ground(x, z);
        if y > 0.5 {
            let (tall, round) = (d.of(3.2, 5.6), d.roll() < 0.6);
            s.tree(V(x, y - 0.15, z), tall, if round { d.one(&greens) } else { 0x2f6f45 }, round);
        }
    }
    for i in 0..4 {
        let (x, z) = (x0 + side * d.of(4.0, 13.0), s.eye.2 + 20.0 + i as f32 * 9.0);
        let y = ground(x, z);
        s.put(Form::Block, V(x, y + 1.2, z), V(2.1, 1.5, 1.8), d.of(-0.5, 0.5), rgb(d.one(&[0xb98a55, 0xe6dcc8, 0xa8604a])), Look::Wall);
        s.put(Form::Cone(0.05), V(x, y + 3.7, z), V(3.1, 1.1, 3.0), 0.0, rgb(d.one(&[0xb0432f, 0x3f6fa0, 0x8a5a3a])), Look::Leaves);
    }
    // a chest that comes down under its balloon
    let at = V(x0 - side * 6.0, s.eye.1 + 10.0 - t * 5.0, s.eye.2 + 26.0);
    s.put(Form::Ball, at, V(1.9, 2.1, 1.9), 0.4, rgb(0x2f7fe0), Look::Crowd).look = Look::Plain;
    s.block(at - V(0.0, 3.6, 0.0), V(0.55, 0.45, 0.55), 0xe0a93a, Look::Planks);
    s.block(at - V(0.0, 2.6, 0.0), V(0.03, 0.7, 0.03), 0xe8e8e8, Look::Plain);
    s.figure(me, 0.15 * side, d.one(&[0xd8452e, 0x2f7fd0, 0x7a4fc0]), false);
    let (x, z) = (x0 + side * 2.6, s.eye.2 + 15.0);
    s.figure(V(x, ground(x, z), z), PI - 0.4 * side, 0xe0a020, false);
    s
}

fn land(f: Floor, x: f32, z: f32) -> f32 {
    let Floor::Land { high, wide, snow } = f else { return 0.0 };
    let far = step(18.0, 110.0, z);
    let n = rough(x / wide, z / wide + 3.0, if snow { 5 } else { 4 });
    if snow {
        // (sharp tops, and a valley where one walks)
        let r = 1.0 - (2.0 * n - 0.95).abs();
        r * r * high * (0.16 + 2.4 * far) - 1.2 + 1.4 * n * (1.0 - far)
    } else {
        (n - 0.36) * high * (1.0 + 1.6 * far)
    }
}

// ───────────────────────── the light ─────────────────────────

struct Hit {
    t: f32,
    n: V,
    /// Which thing (None: the ground), and where on it.
    thing: Option<usize>,
    at: V,
}

impl Thing {
    /// How far the ray meets it, the direction of its face there, and the place on it.
    fn meet(&self, o: V, d: V, most: f32) -> Option<(f32, V, V)> {
        let to = self.at - o;
        let b = to.dot(d);
        let off = to.dot(to) - b * b;
        if off > self.far * self.far || b < -self.far || b - self.far > most {
            return None;
        }
        let back = (-self.turn.0, self.turn.1);
        let (o, d) = ((o - self.at).turn(back), d.turn(back));
        let h = self.half;
        let ok = |t: f32| t > 0.003 && t < most;
        let (t, n) = match self.form {
            Form::Block => {
                let inv = V(1.0 / d.0, 1.0 / d.1, 1.0 / d.2);
                let (a, b) = ((V(-h.0, -h.1, -h.2) - o) * inv, (h - o) * inv);
                let near = V(a.0.min(b.0), a.1.min(b.1), a.2.min(b.2));
                let t = near.0.max(near.1).max(near.2);
                if !ok(t) || t > a.0.max(b.0).min(a.1.max(b.1)).min(a.2.max(b.2)) {
                    return None;
                }
                let n = if t == near.0 {
                    V(-d.0.signum(), 0.0, 0.0)
                } else if t == near.1 {
                    V(0.0, -d.1.signum(), 0.0)
                } else {
                    V(0.0, 0.0, -d.2.signum())
                };
                (t, n)
            }
            Form::Ball => {
                let k = V(1.0 / h.0, 1.0 / h.1, 1.0 / h.2);
                let (p, q) = (o * k, d * k);
                let (a, b, c) = (q.dot(q), p.dot(q), p.dot(p) - 1.0);
                let r = b * b - a * c;
                let t = (-b - r.max(0.0).sqrt()) / a;
                if r < 0.0 || !ok(t) {
                    return None;
                }
                (t, ((p + q * t) * k).unit())
            }
            Form::Cone(top) => {
                // (its radius goes from 1 at its foot to `top`)
                let k = V(1.0 / h.0, 1.0, 1.0 / h.2);
                let (p, q) = (o * k, d * k);
                let m = (top - 1.0) / (2.0 * h.1);
                let r0 = 1.0 + m * (p.1 + h.1);
                let a = q.0 * q.0 + q.2 * q.2 - m * m * q.1 * q.1;
                let b = p.0 * q.0 + p.2 * q.2 - m * q.1 * r0;
                let c = p.0 * p.0 + p.2 * p.2 - r0 * r0;
                let r = b * b - a * c;
                let mut best = None;
                if r >= 0.0 && a.abs() > 1e-9 {
                    let t = (-b - r.sqrt() * a.signum()) / a;
                    let y = p.1 + q.1 * t;
                    if ok(t) && y.abs() <= h.1 {
                        let g = p + q * t;
                        best = Some((t, (V(g.0, -m * (1.0 + m * (y + h.1)), g.2) * k).unit()));
                    }
                }
                for (y, r) in [(h.1, top), (-h.1, 1.0)] {
                    let t = (y - p.1) / q.1;
                    let g = p + q * t;
                    if ok(t) && g.0 * g.0 + g.2 * g.2 <= r * r && best.is_none_or(|b: (f32, V)| t < b.0) {
                        best = Some((t, V(0.0, y.signum(), 0.0)));
                    }
                }
                best?
            }
        };
        Some((t, n, o + d * t))
    }
}

const MAP: usize = 720;

impl Scene {
    fn sort(&mut self, mut some: Vec<usize>) -> usize {
        let (mut lo, mut hi) = (V(1e9, 1e9, 1e9), V(-1e9, -1e9, -1e9));
        for i in &some {
            let t = &self.things[*i];
            let (s, c, h) = (t.turn.0.abs(), t.turn.1.abs(), t.half);
            let h = V(h.0 * c + h.2 * s, h.1, h.2 * c + h.0 * s);
            let (a, b) = (t.at - h, t.at + h);
            lo = V(lo.0.min(a.0), lo.1.min(a.1), lo.2.min(a.2));
            hi = V(hi.0.max(b.0), hi.1.max(b.1), hi.2.max(b.2));
        }
        let kids = if some.len() == 1 {
            Err(some[0])
        } else {
            let d = hi - lo;
            let axis = |v: V| {
                if d.0 >= d.1.max(d.2) {
                    v.0
                } else if d.2 >= d.1 {
                    v.2
                } else {
                    v.1
                }
            };
            some.sort_by(|a, b| axis(self.things[*a].at).total_cmp(&axis(self.things[*b].at)));
            let rest = some.split_off(some.len() / 2);
            Ok((self.sort(some), self.sort(rest)))
        };
        self.tree.push(Node { lo, hi, kids });
        self.tree.len() - 1
    }

    /// Shows `f` each thing the ray may meet before `most`; it says how far it is still worth looking.
    fn along(&self, o: V, d: V, mut most: f32, mut f: impl FnMut(usize, f32) -> f32) {
        let inv = V(1.0 / d.0, 1.0 / d.1, 1.0 / d.2);
        let (mut stack, mut n) = ([0usize; 32], 1);
        stack[0] = self.tree.len() - 1;
        while n > 0 {
            n -= 1;
            let k = &self.tree[stack[n]];
            let (a, b) = ((k.lo - o) * inv, (k.hi - o) * inv);
            let near = a.0.min(b.0).max(a.1.min(b.1)).max(a.2.min(b.2));
            let far = a.0.max(b.0).min(a.1.max(b.1)).min(a.2.max(b.2));
            if near > far || far < 0.0 || near > most {
                continue;
            }
            match k.kids {
                Ok((a, b)) => {
                    (stack[n], stack[n + 1]) = (a, b);
                    n += 2;
                }
                Err(i) => most = f(i, most),
            }
        }
    }

    fn survey(&mut self) {
        self.sort((0..self.things.len()).collect());
        if matches!(self.floor, Floor::Land { .. }) {
            self.x0 = self.eye.0 - MAP as f32 / 4.0;
            self.map = vec![0.0; MAP * MAP];
            let (f, x0) = (self.floor, self.x0);
            std::thread::scope(|s| {
                for (n, rows) in self.map.chunks_mut(MAP * 60).enumerate() {
                    s.spawn(move || {
                        for (i, h) in rows.iter_mut().enumerate() {
                            *h = land(f, x0 + (i % MAP) as f32 * 0.5, (n * 60 + i / MAP) as f32 * 0.5 - 20.0);
                        }
                    });
                }
            });
        }
    }

    fn height(&self, x: f32, z: f32) -> f32 {
        let (a, b) = (((x - self.x0) * 2.0).clamp(0.0, MAP as f32 - 2.0), ((z + 20.0) * 2.0).clamp(0.0, MAP as f32 - 2.0));
        let (i, u, v) = (b as usize * MAP + a as usize, a.fract(), b.fract());
        let m = &self.map;
        (m[i] * (1.0 - u) + m[i + 1] * u) * (1.0 - v) + (m[i + MAP] * (1.0 - u) + m[i + MAP + 1] * u) * v
    }

    fn ground(&self, o: V, d: V, most: f32) -> Option<(f32, V)> {
        match self.floor {
            Floor::None => None,
            Floor::Land { .. } => {
                let water = if d.1 < 0.0 { -o.1 / d.1 } else { f32::MAX };
                let (mut t, mut was) = (0.05, 0.0);
                while t < most.min(320.0) {
                    let p = o + d * t;
                    if t > water {
                        return (water > 0.003).then_some((water, V(0.0, 1.0, 0.0)));
                    }
                    let gap = p.1 - self.height(p.0, p.2);
                    if gap < 0.0 {
                        let (mut a, mut b) = (was, t);
                        for _ in 0..7 {
                            let m = (a + b) / 2.0;
                            let p = o + d * m;
                            if p.1 < self.height(p.0, p.2) { b = m } else { a = m }
                        }
                        let p = o + d * a;
                        let e = 0.3 + a * 0.004;
                        let f = |x: f32, z: f32| self.height(p.0 + x, p.2 + z);
                        return Some((a, V(f(-e, 0.0) - f(e, 0.0), 2.0 * e, f(0.0, -e) - f(0.0, e)).unit()));
                    }
                    was = t;
                    t += (gap * 0.45).clamp(0.06 + t * 0.006, 6.0);
                    if d.1 > 0.0 && p.1 > 70.0 {
                        break;
                    }
                }
                None
            }
            _ => {
                let t = -o.1 / d.1;
                (t > 0.003 && t < most).then_some((t, V(0.0, 1.0, 0.0)))
            }
        }
    }

    fn cast(&self, o: V, d: V, most: f32) -> Option<Hit> {
        let mut best = self.ground(o, d, most).map(|(t, n)| Hit { t, n, thing: None, at: o + d * t });
        self.along(o, d, best.as_ref().map_or(most, |b| b.t), |i, most| {
            let th = &self.things[i];
            let Some((t, n, at)) = th.meet(o, d, most) else { return most };
            best = Some(Hit { t, n: n.turn(th.turn), thing: Some(i), at });
            t
        });
        best
    }

    /// Something that gives no light stands in the way.
    fn dark(&self, o: V, d: V, most: f32) -> bool {
        let mut met = false;
        self.along(o, d, most, |i, most| {
            met |= self.things[i].glow == 0.0 && self.things[i].meet(o, d, most).is_some();
            if met { -1.0 } else { most }
        });
        met || matches!(self.floor, Floor::Land { .. }) && self.ground(o, d, most.min(40.0)).is_some()
    }

    fn sky(&self, d: V) -> V {
        let up = d.1.max(0.0);
        let mut c = self.low.mix(self.high, 1.0 - (1.0 - up).powi(4));
        let s = d.dot(self.sun).max(0.0);
        if self.stars {
            let (a, b) = (d.0.atan2(d.2) * 160.0, d.1.asin() * 160.0);
            let h = hash(a.floor() as i32, b.floor() as i32, 3);
            if h > 0.986 {
                let r = ((a.fract().abs() - 0.5).powi(2) + (b.fract().abs() - 0.5).powi(2)).sqrt();
                c = c + V(0.8, 0.88, 1.0) * ((h - 0.986) * 90.0 * step(0.5, 0.05, r));
            }
            if self.floor == Floor::None {
                // (a cloud of light across the sky)
                let n = rough(d.0 * 3.0 + 5.0, d.1 * 4.0 + d.2, 5);
                let m = rough(d.0 * 5.0 - 3.0, d.1 * 6.0 + 9.0, 4);
                c = c + rgb(0x6a3fa8).mix(rgb(0x2a78a8), m) * (step(0.42, 0.85, n) * 0.7);
            }
        }
        if self.clouds > 0.0 && d.1 > 0.015 {
            let k = 1.0 / (d.1 + 0.09);
            let n = rough(d.0 * k * 1.1 + 7.0, d.2 * k * 1.1, 5);
            let m = step(0.47, 0.72, n) * self.clouds * step(0.015, 0.2, d.1);
            let lit = self.low.mix(self.sunlight * 0.34, 0.6) * (1.25 - 0.5 * step(0.5, 0.85, n));
            c = c.mix(lit, m * 0.85);
        }
        if self.floor != Floor::None {
            c = c + self.sunlight * (0.10 * s.powi(8) + 0.35 * s.powi(90));
        }
        if s > 0.9994 {
            c = c + self.sunlight * 5.0;
        }
        c
    }

    /// The colour of a thing at a place, how much it shines, and its own light.
    fn paint(&self, h: &Hit, p: V, d: V) -> (V, f32, V, V) {
        let none = V(0.0, 0.0, 0.0);
        let Some(i) = h.thing else { return self.soil(h, p, d) };
        let th = &self.things[i];
        if th.glow > 0.0 {
            let light = th.colour.mix(V(1.0, 1.0, 1.0), 0.12) * th.glow;
            let (q, k) = (h.at, |a: i32, b: i32| hash(a, b, i as i32));
            let part = match th.look {
                // (what is sold, on its shelves, between two posts)
                Look::Shop => {
                    let (a, b) = ((q.2 + 40.0) / 1.9, (q.1 + 1.1) / 0.55);
                    let goods = b < 3.0 && b.fract() < 0.25 + 0.6 * k((q.2 * 6.0).floor() as i32, b as i32);
                    if !(0.04..0.96).contains(&a.fract()) {
                        0.03
                    } else if goods {
                        0.12 + 0.3 * k((q.2 * 6.0).floor() as i32, 9)
                    } else {
                        0.75 + 0.25 * b / 4.0
                    }
                }
                // (made-up letters, one under the other)
                Look::Sign => {
                    let (a, b) = ((q.0 + 0.7) / 0.28, (q.1 + 40.0) / 0.28);
                    let edge = q.0.abs() > 0.6 || q.1.abs() > th.half.1 - 0.1;
                    let ink = q.0.abs() < 0.42 && (b / 4.0).fract() < 0.75 && (k(a as i32, b as i32) < 0.55 || k(9, (b / 4.0) as i32) * 3.0 > a - 0.5);
                    if edge {
                        1.0
                    } else if ink {
                        1.1
                    } else {
                        0.10
                    }
                }
                _ => 1.0,
            };
            return (none, 0.0, light * part, h.n);
        }
        let (q, half) = (h.at, th.half);
        // the two directions along the face
        let flat = h.n.turn((-th.turn.0, th.turn.1));
        let (u, v) = if flat.1.abs() > 0.7 {
            (q.0, q.2)
        } else if th.form != Form::Block {
            (q.0.atan2(q.2) * half.0, q.1)
        } else if flat.0.abs() > 0.7 {
            (q.2, q.1)
        } else {
            (q.0, q.1)
        };
        let grain = |k: f32| rough(u * k + i as f32 * 3.1, v * k, 3);
        let (mut c, mut shine, mut glow, mut n) = (th.colour, 0.0, none, h.n);
        match th.look {
            Look::Plain => c = c * (0.86 + 0.28 * grain(3.0)),
            Look::Metal => shine = 0.32,
            Look::Wall if flat.1.abs() < 0.7 => {
                c = c * (0.72 + 0.5 * grain(0.9)) * (0.82 + 0.18 * step(0.0, 1.4, v + half.1));
                // (doors and windows, now and then)
                let (a, b) = ((u + 50.0) / 2.3, (v + half.1) / 2.7);
                let (x, y) = (a.fract() - 0.5, b.fract());
                let k = hash(a as i32, b as i32, i as i32);
                let door = b < 1.0;
                if k < 0.62 && v < half.1 - 0.5 && x.abs() < 0.24 && if door { y < 0.74 } else { y > 0.25 && y < 0.78 } {
                    let edge = x.abs() > 0.2 || !(0.29..0.74).contains(&y) && !door || door && y > 0.7;
                    c = if edge { c * 0.6 } else { d_window(k) };
                    shine = if edge { 0.0 } else { 0.12 };
                }
            }
            Look::Wall => c = c * (0.8 + 0.4 * grain(1.0)),
            Look::Planks => {
                let (a, b) = (u / half.0.max(0.01), v / half.1.max(0.01));
                let gap = ((v * 5.0 / half.1.max(0.01)).fract().abs() - 0.5).abs() > 0.45;
                c = c * (0.65 + 0.6 * noise(u * 2.0, v * 22.0, i as i32)) * if gap { 0.55 } else { 1.0 };
                if a.abs() > 0.84 || b.abs() > 0.84 {
                    c = th.colour * 0.62;
                }
            }
            Look::Tower if flat.1.abs() < 0.7 => {
                c = c * (0.75 + 0.45 * grain(0.7));
                let night = self.sunlight.0 < 1.3;
                let (wide, tall) = if half.1 > 6.5 && night && th.form == Form::Block { (1.25, 1.7) } else { (1.7, 2.6) };
                let (a, b) = ((u + 80.0) / wide, (v + 60.0) / tall);
                let (x, y) = ((a.fract() - 0.5).abs(), (b.fract() - 0.5).abs());
                let k = hash(a as i32, b as i32, i as i32);
                let many = th.form == Form::Block && night;
                if v > 3.4 - half.1 && if many { x < 0.33 && y < 0.3 } else { x < 0.13 && y < 0.2 && k < 0.5 } {
                    let lit = if many { k > 0.66 } else { night || self.sunlight.1 < 1.6 };
                    c = rgb(0x10141c);
                    shine = 0.2;
                    if lit {
                        let warm = rgb(0xffb45e).mix(rgb(0xcfe0ff), if many { step(0.8, 1.0, k) } else { 0.0 });
                        glow = warm * (0.45 + 1.6 * hash(a as i32, b as i32, 77));
                    }
                }
            }
            Look::Tower | Look::Rock => {
                c = c * (0.55 + 0.9 * grain(if th.far > 5.0 { 0.45 } else { 1.6 / th.far.max(0.4) }));
                let e = |k: f32| rough(q.0 * 1.7 / th.far.min(3.0) + k, q.1 * 1.7 / th.far.min(3.0) + q.2, 3) - 0.45;
                n = (n + V(e(0.0), e(9.0), e(19.0)) * 1.3).unit();
            }
            Look::Crowd => {
                let (a, b) = ((u * 2.1).floor(), (v * 2.1).floor());
                let k = hash(a as i32, b as i32, i as i32);
                let all = [0xd8dce6, 0x3a7bff, 0xff8a3a, 0x2a2f3f, 0xc2473a, 0xe8d27a, 0x39425c, 0x8a93a8];
                let (x, y) = ((u * 2.1).fract().abs() - 0.5, (v * 2.1).fract().abs() - 0.5);
                c = if x * x + y * y < 0.17 { rgb(all[(k * 7.99) as usize]) * 0.8 } else { rgb(0x232a40) };
            }
            Look::Leaves => c = c * (0.55 + 0.9 * rough(q.0 * 3.0 + q.2 * 2.0 + i as f32, q.1 * 4.0, 3)),
            Look::Panels => {
                let k = if th.form == Form::Ball { 1.2 } else { 0.8 };
                let (a, b) = ((u * k).fract().abs(), (v * k).fract().abs());
                let line = a.min(1.0 - a).min(b.min(1.0 - b)) < 0.05;
                let tone = 0.82 + 0.3 * hash((u * k).floor() as i32, (v * k).floor() as i32, 2);
                c = if line { c * 0.35 } else { c * tone };
                shine = 0.12;
            }
            Look::Shop | Look::Sign => {}
            Look::Planet => {
                let k = 1.0 / half.0;
                let w = rough(q.0 * k * 3.0, q.1 * k * 5.0, 4);
                let bands = rough(q.1 * k * 9.0 + w * 2.2, q.0 * k * 0.8, 4);
                c = c.mix(V(1.0, 0.94, 0.84), step(0.4, 0.75, bands) * 0.55).mix(c * 0.35, step(0.45, 0.2, bands));
                // (its air, on its edge)
                let edge = 1.0 - (-n.dot(d)).max(0.0);
                glow = th.colour.mix(V(0.7, 0.85, 1.0), 0.5) * (edge.powi(4) * 1.1 * (n.dot(self.sun) + 0.25).clamp(0.0, 1.0));
            }
        }
        (c, shine, glow, n)
    }

    fn soil(&self, h: &Hit, p: V, d: V) -> (V, f32, V, V) {
        let none = V(0.0, 0.0, 0.0);
        let far = (1.0 / (1.0 + h.t * 0.03)).max(0.2);
        let mut n = h.n;
        let (c, shine) = match self.floor {
            Floor::Sand => {
                let worn = rough(p.0 * 0.5, p.2 * 0.5, 4);
                let (a, b) = (p.0 * 0.9 + (p.2 * 0.9).floor() * 0.5, p.2 * 0.9);
                let edge = (a.fract().abs().min(1.0 - a.fract().abs())).min(b.fract().abs().min(1.0 - b.fract().abs()));
                let slab = 0.86 + 0.24 * hash(a.floor() as i32, b.floor() as i32, 9);
                let c = rgb(0xc4a274) * slab * (1.0 - 0.45 * step(0.06, 0.02, edge) * far);
                (c.mix(rgb(0xd9b888), step(0.42, 0.62, worn)) * (0.8 + 0.4 * rough(p.0 * 3.0, p.2 * 3.0, 3)), 0.0)
            }
            Floor::Pitch => {
                let band = ((p.2 / 5.0).floor() as i32).rem_euclid(2) as f32;
                let mut c = rgb(0x3f8f3a).mix(rgb(0x58a845), band) * (0.75 + 0.5 * rough(p.0 * 2.2, p.2 * 2.2, 3));
                let ring = (V(p.0, 0.0, p.2 - 30.0).len() - 10.0).abs();
                let line = ring.min((p.2 - 30.0).abs()).min((p.0.abs() - 33.0).abs()).min(((p.2 - 72.0).abs()).max(0.0));
                c = c.mix(V(0.85, 0.9, 0.95), step(0.24, 0.14, line));
                (c, 0.0)
            }
            Floor::Road => {
                let x = p.0.abs();
                let wet = step(0.42, 0.6, rough(p.0 * 0.35, p.2 * 0.13, 4));
                let mut c = rgb(0x2c2e36) * (0.65 + 0.7 * rough(p.0 * 5.0, p.2 * 5.0, 2));
                let dash = (p.2 / 6.0).fract() < 0.5;
                if (x - 3.4).abs() < 0.07 && dash || (x - 0.16).abs() < 0.06 || (x - 7.4).abs() < 0.07 {
                    c = rgb(if x < 1.0 { 0xd9a93a } else { 0xc9ccd4 }) * 0.75;
                }
                let e = 0.02 * (1.0 - wet * 0.7);
                n = (n + V(noise(p.0 * 9.0, p.2 * 3.0, 1) - 0.5, 0.0, noise(p.0 * 9.0, p.2 * 3.0, 2) - 0.5) * (e * 4.0)).unit();
                (c * (1.0 - 0.5 * wet), 0.18 + 0.4 * wet)
            }
            Floor::Land { snow, .. } => {
                if p.1 < 0.02 {
                    let w = |s: i32| noise(p.0 * 1.7, p.2 * 3.4, s) - 0.5;
                    n = (n + V(w(1), 0.0, w(2)) * 0.12).unit();
                    return (rgb(if snow { 0x1a3348 } else { 0x1c6f8f }), 0.6, none, n);
                }
                let tone = 0.7 + 0.6 * rough(p.0 * 1.4, p.2 * 1.4, 4);
                let grass = if snow { rgb(0x55713f) } else { rgb(0x5a8f3c).mix(rgb(0x8d9f48), rough(p.0 * 0.12, p.2 * 0.12, 3)) };
                let rock = rgb(if snow { 0x77726f } else { 0xa08c70 });
                let mut c = grass.mix(rock, step(0.86, 0.68, n.1));
                if snow {
                    c = c.mix(rock, step(8.0, 15.0, p.1)).mix(rgb(0xf2f6ff), step(13.0, 21.0, p.1 + 6.0 * (tone - 1.0)) * step(0.42, 0.62, n.1));
                }
                c = c.mix(rgb(0xd9c594), step(0.75, 0.25, p.1));
                (c * tone, 0.0)
            }
            Floor::None => (none, 0.0),
        };
        let _ = d;
        (c, shine, none, n)
    }

    /// The light that comes from there.
    fn see(&self, o: V, d: V, seed: (i32, i32), again: bool) -> V {
        let Some(h) = self.cast(o, d, 900.0) else { return self.sky(d) };
        let p = o + d * h.t;
        let (c, shine, glow, n) = self.paint(&h, p, d);
        let up = p + h.n * (0.006 + h.t * 0.0006);
        let mut light = V(0.0, 0.0, 0.0);
        let face = n.dot(self.sun);
        if face > 0.0 && !self.dark(up, self.sun, 200.0) {
            light = light + self.sunlight * face;
        }
        // what the sky and the ground give, less in corners
        let rays = if again { self.rays } else { 1 };
        let mut open = 0.0;
        for i in 0..rays {
            // (dealt out evenly over the rays of a pixel: less grain)
            let nth = ((seed.0 & 7) * rays + i) as f32;
            let (a, b) = (hash(seed.0 >> 3, seed.1, 1) + nth / 8.0, hash(seed.0 >> 3, seed.1, 2) + nth * 0.618);
            let (a, b) = (a * TAU, b.fract() * 2.0 - 1.0);
            let r = (1.0 - b * b).max(0.0).sqrt();
            let way = (h.n + V(r * a.cos(), b, r * a.sin()) * 0.98).unit();
            open += self.cast(up, way, 3.5).map_or(1.0, |k| (k.t / 3.5).sqrt() * 0.75) / rays as f32;
        }
        let from_sky = self.high.mix(self.low, 0.45) * 1.5 + V(0.02, 0.02, 0.025);
        let k = 0.5 + 0.5 * n.1;
        light = light + (from_sky * k + (self.sunlight * 0.09 + from_sky * 0.3) * V(1.0, 0.9, 0.75) * (1.0 - k)) * (self.ambient * open);
        for (at, power) in &self.lamps {
            let to = *at - p;
            let r = to.dot(to);
            if r < 1500.0 {
                light = light + *power * (n.dot(to.unit()).max(0.0) * 0.8 + 0.06) * (1.0 / (r + 0.6)) * (0.3 + 0.7 * open);
            }
        }
        let mut out = c * light + glow;
        if shine > 0.0 && again {
            let k = (shine + (1.0 - shine) * (1.0 - (-n.dot(d)).max(0.0)).powi(5)).min(1.0);
            let way = d - n * (2.0 * n.dot(d));
            out = out.mix(self.see(up, V(way.0, if h.thing.is_none() { way.1.abs() } else { way.1 }, way.2).unit(), seed, false), k);
        }
        let fog = 1.0 - (-h.t * self.haze).exp();
        let mut air = self.low;
        if self.haze > 0.0 {
            air = air + self.sunlight * (0.12 * d.dot(self.sun).max(0.0).powi(6));
        }
        out.mix(air, if again || self.haze > 0.0 { fog } else { 0.0 })
    }
}

fn d_window(k: f32) -> V {
    rgb([0x2a3440, 0x3a2f28, 0x234a52][(k * 30.0) as usize % 3])
}

// ───────────────────────── the picture ─────────────────────────

/// A picture of the clip `path`, at `t` (0 to 1) along it.
pub fn draw(path: &Path, t: f32, w: u32, h: u32) -> Pix {
    let name = |p: Option<&std::ffi::OsStr>| p.map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let game = name(path.parent().and_then(|p| p.file_name()));
    let sum = |s: &str| s.bytes().fold(0x811c_9dc5u32, |h, b| (h ^ b as u32).wrapping_mul(0x0100_0193));
    let mut d = Dice(sum(&name(path.file_name())) >> 3);
    let kinds = ["Old Town", "Comet Cup", "Neon Drive", "Castle Watch", "Deep Signal II", "Island Days"];
    // (the games of the made-up library have each a scene of their own; any other name has one too)
    let kind = match kinds.iter().position(|k| *k == game) {
        Some(k) => k,
        None => sum(&game) as usize % 6,
    };
    let mut s = [town, stadium, city, castle, space, hills][kind](&mut d, t);
    s.survey();
    s.rays = if w > 900 { 4 } else { 2 };
    let mut px = vec![V::default(); (w * h) as usize];
    let many = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 12);
    let fine: &[(f32, f32)] = if w > 900 { &[(0.27, 0.27), (0.73, 0.73)] } else { &[(0.13, 0.38), (0.38, 0.87), (0.62, 0.13), (0.87, 0.62)] };
    // (rows dealt out in turn: the sky is quick, the ground is not)
    let mut hands: Vec<Vec<(u32, &mut [V])>> = (0..many).map(|_| vec![]).collect();
    for (y, row) in px.chunks_mut(w as usize).enumerate() {
        hands[y % many].push((y as u32, row));
    }
    std::thread::scope(|all| {
        for hand in hands {
            let s = &s;
            all.spawn(move || {
                for (y, row) in hand {
                    for (x, out) in row.iter_mut().enumerate() {
                        let mut sum = V::default();
                        for (i, (dx, dy)) in fine.iter().enumerate() {
                            let a = ((x as f32 + dx) / w as f32 * 2.0 - 1.0) * s.wide;
                            let b = (1.0 - (y as f32 + dy) / h as f32 * 2.0) * s.wide * h as f32 / w as f32 + s.tilt;
                            let c = s.see(s.eye, V(a, b, 1.0).turn(s.turn).unit(), (x as i32 * 8 + i as i32, y as i32), true);
                            // (one very bright ray must not make a white dot)
                            sum = sum + V(c.0.min(6.0), c.1.min(6.0), c.2.min(6.0));
                        }
                        *out = sum * (1.0 / fine.len() as f32);
                    }
                }
            });
        }
    });
    let mut out = finish(px, w, h, kind);
    let mut hud = Hud { p: &mut out, k: h as f32 / 270.0 };
    hud.draw(kind, &mut d, t);
    out
}

/// Bright lights spread a little, then the colours of a screen.
fn finish(px: Vec<V>, w: u32, h: u32, kind: usize) -> Pix {
    let q = (h / 90).max(1);
    let (sw, sh) = (w.div_ceil(q) as usize, h.div_ceil(q) as usize);
    let mut small = vec![V::default(); sw * sh];
    for (i, c) in px.iter().enumerate() {
        let (x, y) = (i as u32 % w, i as u32 / w);
        let over = |v: f32| (v - 0.95).max(0.0);
        let s = &mut small[(y / q) as usize * sw + (x / q) as usize];
        *s = *s + V(over(c.0), over(c.1), over(c.2)) * (1.0 / (q * q) as f32);
    }
    for (dx, dy) in [(1i32, 0i32), (0, 1), (1, 0), (0, 1)] {
        let from = small.clone();
        for (i, o) in small.iter_mut().enumerate() {
            let (x, y) = ((i % sw) as i32, (i / sw) as i32);
            *o = (-4..=4).fold(V::default(), |s, k: i32| {
                let (a, b) = ((x + dx * k).clamp(0, sw as i32 - 1), (y + dy * k).clamp(0, sh as i32 - 1));
                s + from[b as usize * sw + a as usize] * ((5 - k.abs()) as f32 / 25.0)
            });
        }
    }
    let mut out = Pix::new(w, h);
    for (i, (o, c)) in out.px.as_chunks_mut::<4>().0.iter_mut().zip(px).enumerate() {
        let (x, y) = ((i as u32 % w) as f32, (i as u32 / w) as f32);
        // (the small one is stretched smoothly)
        let (a, b) = (((x + 0.5) / q as f32 - 0.5).max(0.0), ((y + 0.5) / q as f32 - 0.5).max(0.0));
        let at = |a: usize, b: usize| small[b.min(sh - 1) * sw + a.min(sw - 1)];
        let (i, j) = (a as usize, b as usize);
        let soft = at(i, j).mix(at(i + 1, j), a.fract()).mix(at(i, j + 1).mix(at(i + 1, j + 1), a.fract()), b.fract());
        let (u, v) = (x / w as f32 - 0.5, y / h as f32 - 0.5);
        let c = (c + soft * 0.9) * (1.0 - 0.75 * (u * u + v * v)) * [0.82, 0.92, 1.35, 1.05, 1.0, 0.8][kind];
        let grey = c.dot(V(0.25, 0.65, 0.1));
        let c = V(grey, grey, grey).mix(c, 1.12);
        let tone = |v: f32| {
            let v = v.max(0.0);
            let v = (v * (2.51 * v + 0.03)) / (v * (2.43 * v + 0.59) + 0.14);
            (v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0 + 0.5) as u8
        };
        *o = [tone(c.2), tone(c.1), tone(c.0), 255];
    }
    out
}

/// What a game writes over its picture: bars, a map, never words. Lengths as on a picture 270 high.
struct Hud<'a> {
    p: &'a mut Pix,
    k: f32,
}

impl Hud<'_> {
    /// A shape with round corners (x, y, w, h), full or only its edge (`line`).
    fn bar(&mut self, r: (f32, f32, f32, f32), round: f32, colour: u32, opacity: f32, line: f32) {
        let k = self.k;
        let (x, y, w, h) = (r.0 * k, r.1 * k, r.2 * k, r.3 * k);
        let c = [(colour & 255) as f32, (colour >> 8 & 255) as f32, (colour >> 16) as f32];
        for py in (y - 1.0).max(0.0) as u32..((y + h + 2.0).max(0.0) as u32).min(self.p.h) {
            for px in (x - 1.0).max(0.0) as u32..((x + w + 2.0).max(0.0) as u32).min(self.p.w) {
                let (a, b) = ((px as f32 + 0.5 - x - w / 2.0).abs() - w / 2.0 + round * k, (py as f32 + 0.5 - y - h / 2.0).abs() - h / 2.0 + round * k);
                let mut far = a.max(b).min(0.0) + (a.max(0.0).powi(2) + b.max(0.0).powi(2)).sqrt() - round * k;
                if line > 0.0 {
                    far = (far + line * k / 2.0).abs() - line * k / 2.0;
                }
                let o = (0.5 - far).clamp(0.0, 1.0) * opacity;
                if o > 0.0 {
                    let at = ((py * self.p.w + px) * 4) as usize;
                    for (i, c) in c.iter().enumerate() {
                        let q = &mut self.p.px[at + i];
                        *q = (*q as f32 * (1.0 - o) + c * o + 0.5) as u8;
                    }
                }
            }
        }
    }

    fn map(&mut self, x: f32, y: f32, r: f32, d: &mut Dice) {
        self.bar((x - r, y - r, 2.0 * r, 2.0 * r), r, 0x0c1118, 0.5, 0.0);
        self.bar((x - r * 0.12, y - r * 0.9, r * 0.24, r * 1.8), 1.0, 0xffffff, 0.16, 0.0);
        self.bar((x - r * 0.88, y - r * 0.4, r * 1.76, r * 0.2), 1.0, 0xffffff, 0.16, 0.0);
        self.bar((x - r, y - r, 2.0 * r, 2.0 * r), r, 0xffffff, 0.7, 1.0);
        for i in 0..4 {
            let (a, b) = (d.of(0.0, TAU), d.of(0.2, 0.7) * r);
            self.bar((x + a.cos() * b - 1.6, y + a.sin() * b - 1.6, 3.2, 3.2), 1.6, if i < 2 { 0x5ad1ff } else { 0xff5a4a }, 0.95, 0.0);
        }
        self.bar((x - 2.2, y - 2.2, 4.4, 4.4), 2.2, 0xffffff, 1.0, 0.0);
    }

    fn draw(&mut self, kind: usize, d: &mut Dice, t: f32) {
        let w = self.p.w as f32 / self.k;
        let (mid, white) = (w / 2.0, 0xffffff);
        let life = 0.95 - 0.55 * ((t * 3.0 + d.roll()).fract());
        match kind {
            0 | 5 => {
                let aim = if kind == 0 { 0x7dffd8 } else { white };
                for (x, y, a, b) in [(-7.0, -0.6, 4.4, 1.2), (2.6, -0.6, 4.4, 1.2), (-0.6, -7.0, 1.2, 4.4), (-0.6, 2.6, 1.2, 4.4)] {
                    self.bar((mid + x, 135.0 + y, a, b), 0.3, aim, 0.95, 0.0);
                }
                self.map(34.0, 34.0, 22.0, d);
                self.bar((14.0, 246.0, 92.0, 7.0), 2.0, 0x0c1118, 0.55, 0.0);
                self.bar((15.0, 247.0, 90.0 * life, 5.0), 1.5, if kind == 0 { white } else { 0x66e06a }, 0.95, 0.0);
                self.bar((14.0, 239.0, 60.0, 3.6), 1.5, 0x4fb4ff, 0.95, 0.0);
                for i in 0..5 {
                    let on = i == 1;
                    let x = w - 112.0 + i as f32 * 20.0;
                    self.bar((x, 236.0, 17.0, 17.0), 3.0, 0x0c1118, if on { 0.7 } else { 0.45 }, 0.0);
                    self.bar((x + 4.0, 241.0, 9.0, 7.0), 1.5, [0xffb648, 0x7fd0ff, 0xc792ff, 0x7be08a, 0xe8e8e8][i], 0.9, 0.0);
                    if on {
                        self.bar((x, 236.0, 17.0, 17.0), 3.0, white, 0.95, 1.2);
                    }
                }
                // the last events, up on the right
                for i in 0..3 {
                    let long = d.of(20.0, 34.0);
                    let y = 13.0 + i as f32 * 12.0;
                    self.bar((w - 26.0 - long - 34.0, y, long + 46.0, 9.5), 2.0, 0x0c1118, 0.5, 0.0);
                    self.bar((w - 56.0 - long, y + 3.0, long, 3.5), 1.6, 0x7fc4ff, 0.95, 0.0);
                    self.bar((w - 49.0, y + 2.4, 8.0, 4.6), 1.0, white, 0.9, 0.0);
                    self.bar((w - 37.0, y + 3.0, 18.0, 3.5), 1.6, 0xff7a6a, 0.95, 0.0);
                }
            }
            1 => {
                self.bar((mid - 22.0, 8.0, 44.0, 17.0), 3.0, 0x10141f, 0.75, 0.0);
                self.bar((mid - 52.0, 9.5, 28.0, 14.0), 3.0, 0x2f7bff, 0.92, 0.0);
                self.bar((mid + 24.0, 9.5, 28.0, 14.0), 3.0, 0xff7a1f, 0.92, 0.0);
                let (a, b) = ((d.roll() * 4.0) as u32, (d.roll() * 4.0) as u32);
                let clock = 59 - (t * 50.0) as u32;
                self.digit(mid - 40.5, 12.5, 8.0, a);
                self.digit(mid + 35.5, 12.5, 8.0, b);
                self.digit(mid - 13.0, 12.5, 8.0, 1);
                self.bar((mid - 4.2, 14.2, 1.4, 1.4), 0.7, white, 0.95, 0.0);
                self.bar((mid - 4.2, 18.0, 1.4, 1.4), 0.7, white, 0.95, 0.0);
                self.digit(mid, 12.5, 8.0, clock / 10);
                self.digit(mid + 8.0, 12.5, 8.0, clock % 10);
                self.gauge(w - 40.0, 228.0, 26.0, life, 0xffa63c);
            }
            2 => {
                self.map(40.0, 226.0, 26.0, d);
                self.gauge(w - 42.0, 226.0, 28.0, 0.45 + 0.4 * life, 0x3fd8ff);
                let v = 90 + (life * 100.0) as u32;
                self.digit(w - 53.0, 221.0, 10.0, v / 100);
                self.digit(w - 45.0, 221.0, 10.0, v / 10 % 10);
                self.digit(w - 37.0, 221.0, 10.0, v % 10);
                for i in 0..14 {
                    let (x, y) = (d.roll() * w, d.roll() * 200.0);
                    self.bar((x, y, 0.5, 12.0 + i as f32), 0.2, 0xcfe0ff, 0.22, 0.0);
                }
            }
            3 => {
                for (i, c) in [0x7a2f3a, 0x2f4f7a, 0x6a5a2c].into_iter().enumerate() {
                    let y = 14.0 + i as f32 * 34.0;
                    self.bar((14.0, y, 27.0, 27.0), 13.5, c, 0.95, 0.0);
                    self.bar((23.0, y + 6.0, 9.0, 9.5), 4.5, 0xe6c3a0, 1.0, 0.0);
                    self.bar((19.0, y + 16.5, 17.0, 8.0), 4.0, 0x1a1c26, 0.85, 0.0);
                    self.bar((14.0, y, 27.0, 27.0), 13.5, 0xe0c27a, 1.0, 1.4);
                    self.bar((46.0, y + 9.0, 44.0, 4.2), 1.5, 0x0c0e14, 0.6, 0.0);
                    self.bar((46.0, y + 9.0, 44.0 * (0.5 + 0.5 * d.roll()), 4.2), 1.5, 0xd8443a, 0.95, 0.0);
                    self.bar((46.0, y + 15.5, 30.0, 2.6), 1.0, 0x4f8fe0, 0.95, 0.0);
                }
                self.bar((mid - 106.0, 238.0, 212.0, 23.0), 4.0, 0x12141c, 0.7, 0.0);
                self.bar((mid - 106.0, 238.0, 212.0, 23.0), 4.0, 0xb89a5a, 0.8, 0.8);
                for i in 0..10 {
                    let c = d.one(&[0xb0443a, 0x3f78b8, 0x5a9a4f, 0x8a5ab8, 0xc79a3a, 0x4a5060]);
                    self.bar((mid - 102.0 + i as f32 * 20.6, 241.0, 17.0, 17.0), 2.5, c, 0.9, 0.0);
                    self.bar((mid - 97.0 + i as f32 * 20.6, 246.0, 7.0, 7.0), [3.5, 1.0][i % 2], 0xf4ecd8, 0.85, 0.0);
                }
            }
            _ => {
                self.bar((mid - 17.0, 100.0, 34.0, 34.0), 17.0, 0x7dffc8, 0.75, 1.1);
                self.bar((mid - 1.2, 115.8, 2.4, 2.4), 1.2, 0x7dffc8, 0.95, 0.0);
                for (x, c, k) in [(14.0, 0x4fc3ff, 0.9), (w - 110.0, 0xffa63c, life)] {
                    self.bar((x, 246.0, 96.0, 6.0), 2.0, 0x0a0e18, 0.65, 0.0);
                    self.bar((x, 246.0, 96.0 * k, 6.0), 2.0, c, 0.95, 0.0);
                    self.bar((x, 239.0, 44.0, 3.0), 1.2, white, 0.7, 0.0);
                }
                self.map(mid, 240.0, 20.0, d);
            }
        }
    }

    /// A round gauge, open below.
    fn gauge(&mut self, x: f32, y: f32, r: f32, full: f32, colour: u32) {
        self.bar((x - r, y - r, 2.0 * r, 2.0 * r), r, 0x0c1118, 0.5, 0.0);
        for i in 0..=36 {
            let k = i as f32 / 36.0;
            let a = PI * 0.75 + k * PI * 1.5;
            let on = k <= full;
            self.bar(
                (x + a.cos() * r * 0.84 - 1.5, y + a.sin() * r * 0.84 - 1.5, 3.0, 3.0),
                1.5,
                if on { colour } else { 0xffffff },
                if on { 1.0 } else { 0.2 },
                0.0,
            );
        }
    }

    /// A digit made of bars, `h` high.
    fn digit(&mut self, x: f32, y: f32, h: f32, n: u32) {
        let on = [0x3f, 0x06, 0x5b, 0x4f, 0x66, 0x6d, 0x7d, 0x07, 0x7f, 0x6f][(n % 10) as usize];
        let (w, b) = (h * 0.56, h * 0.17);
        let half = (h - b) / 2.0;
        let bars = [
            (0.0, 0.0, w, b),
            (w - b, 0.0, b, half + b),
            (w - b, half, b, half + b),
            (0.0, h - b, w, b),
            (0.0, half, b, half + b),
            (0.0, 0.0, b, half + b),
            (0.0, half, w, b),
        ];
        for (i, r) in bars.into_iter().enumerate().filter(|(i, _)| on >> i & 1 == 1) {
            let _ = i;
            self.bar((x + r.0, y + r.1, r.2, r.3), b * 0.4, 0xffffff, 0.96, 0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With PLUME_REPLAY_SCENES (a folder): each scene drawn there, to be looked at.
    #[test]
    fn scenes_to_look_at() {
        crate::pix::init_thread();
        let a = draw(Path::new("Some game/a.mp4"), 0.0, 32, 18);
        assert_eq!((a.w, a.h, a.px.len()), (32, 18, 32 * 18 * 4));
        assert_eq!(a, draw(Path::new("Some game/a.mp4"), 0.0, 32, 18));
        assert_ne!(a, draw(Path::new("Some game/b.mp4"), 0.0, 32, 18));
        let Some(to) = std::env::var_os("PLUME_REPLAY_SCENES").map(std::path::PathBuf::from) else { return };
        let games = std::env::var("PLUME_REPLAY_GAMES").unwrap_or("Island Days,Comet Cup,Neon Drive,Castle Watch,Old Town,Deep Signal II".into());
        let wide: u32 = std::env::var("PLUME_REPLAY_WIDE").ok().and_then(|w| w.parse().ok()).unwrap_or(480);
        for (g, name) in games.split(',').enumerate() {
            for i in 0..4 {
                let t = std::time::Instant::now();
                let p = draw(&Path::new(name).join(format!("{name} 2026-12-{:02} 21.14.05.mp4", 24 - i)), 0.0, wide, wide * 9 / 16);
                eprintln!("{name} {i}: {:?}", t.elapsed());
                std::fs::write(to.join(format!("{g}-{i}.jpg")), crate::pix::encode(&p, Some(92)).unwrap()).unwrap();
            }
        }
    }
}
