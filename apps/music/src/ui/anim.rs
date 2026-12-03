//! Movement by real time: a spring that can turn around at any moment without a jump, and ramps for what follows it.
//! For the liquid glass, a bouncier one: it goes past its target and comes back, like jelly.

use std::time::Instant;

/// A critically damped spring (it arrives without overshooting), solved exactly: the same at any frame rate.
#[derive(Clone, Copy, Debug)]
pub struct Spring {
    pub x: f32,
    v: f32,
    pub target: f32,
    /// Seconds to be 99 % there.
    time: f32,
    at: Instant,
    /// Held at `x` (screenshots of tests).
    pub held: bool,
}

impl Spring {
    pub fn new(x: f32, time: f32) -> Spring {
        Spring { x, v: 0.0, target: x, time, at: Instant::now(), held: false }
    }

    /// Goes to `target` from where it is, at the speed it has. `time`: seconds to be 99 % there.
    pub fn go(&mut self, target: f32, time: f32) {
        // at rest since a while: it starts now
        if !self.moving() {
            self.at = Instant::now();
        }
        self.target = target;
        self.time = time;
        self.held = false;
    }

    pub fn jump(&mut self, x: f32) {
        *self = Spring::new(x, self.time);
    }

    pub fn moving(&self) -> bool {
        self.held || self.x != self.target || self.v != 0.0
    }

    pub fn step(&mut self) {
        let now = Instant::now();
        let dt = (now - self.at).as_secs_f32();
        self.at = now;
        if !self.held {
            self.advance(dt);
        }
    }

    fn advance(&mut self, dt: f32) {
        if self.x == self.target && self.v == 0.0 {
            return;
        }
        let w = 6.64 / self.time.max(0.01);
        let d = self.x - self.target;
        let k = self.v + w * d;
        let e = (-w * dt).exp();
        self.x = self.target + (d + k * dt) * e;
        self.v = (k - w * (d + k * dt)) * e;
        if (self.x - self.target).abs() < 0.0008 && self.v.abs() < 0.03 {
            self.x = self.target;
            self.v = 0.0;
        }
    }
}

/// A bouncy spring (it overshoots and settles, like jelly), solved exactly: the same at any frame rate.
#[derive(Clone, Copy, Debug)]
pub struct Wobble {
    pub x: f32,
    v: f32,
    pub target: f32,
    /// Its own frequency (radians per second) and damping (below 1: it bounces).
    w: f32,
    zeta: f32,
    at: Instant,
}

impl Wobble {
    /// `hz`: bounces per second; `zeta`: 0.3 very bouncy … 0.9 nearly none.
    pub fn new(x: f32, hz: f32, zeta: f32) -> Wobble {
        Wobble { x, v: 0.0, target: x, w: hz * std::f32::consts::TAU, zeta: zeta.clamp(0.05, 0.95), at: Instant::now() }
    }

    pub fn go(&mut self, target: f32) {
        if !self.moving() {
            self.at = Instant::now();
        }
        self.target = target;
    }

    pub fn moving(&self) -> bool {
        self.x != self.target || self.v != 0.0
    }

    pub fn step(&mut self) {
        let now = Instant::now();
        let dt = (now - self.at).as_secs_f32().min(0.25);
        self.at = now;
        self.advance(dt);
    }

    fn advance(&mut self, dt: f32) {
        if !self.moving() {
            return;
        }
        let (w, z) = (self.w, self.zeta);
        let wd = w * (1.0 - z * z).sqrt();
        let (a, b) = (self.x - self.target, (self.v + z * w * (self.x - self.target)) / wd);
        let e = (-z * w * dt).exp();
        let (c, s) = ((wd * dt).cos(), (wd * dt).sin());
        self.x = self.target + e * (a * c + b * s);
        self.v = e * ((b * wd - z * w * a) * c - (a * wd + z * w * b) * s);
        if (self.x - self.target).abs() < 0.0008 && self.v.abs() < 0.01 {
            self.x = self.target;
            self.v = 0.0;
        }
    }
}

/// The way from 0 to 1 of a bouncy spring let go at time 0 (`t` seconds later): past 1 a little, then back.
pub fn bounce(t: f32, hz: f32, zeta: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    let w = hz * std::f32::consts::TAU;
    let z = zeta.clamp(0.05, 0.95);
    let wd = w * (1.0 - z * z).sqrt();
    1.0 - (-z * w * t).exp() * ((wd * t).cos() + z * w / wd * (wd * t).sin())
}

/// 0 before `a`, 1 after `b`, smooth in between.
pub fn ramp(x: f32, a: f32, b: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrives_in_time_without_overshooting() {
        let mut s = Spring::new(0.0, 0.42);
        s.go(1.0, 0.42);
        let (mut t, mut last) = (0.0, 0.0);
        while t < 0.42 {
            s.advance(1.0 / 60.0);
            t += 1.0 / 60.0;
            assert!(s.x >= last && s.x <= 1.0);
            last = s.x;
        }
        assert!(s.x > 0.985, "{}", s.x);
        for _ in 0..60 {
            s.advance(1.0 / 60.0);
        }
        assert!(s.x == 1.0 && !s.moving());
    }

    #[test]
    fn the_same_at_any_frame_rate() {
        let run = |fps: usize| {
            let mut s = Spring::new(0.0, 0.42);
            s.go(1.0, 0.42);
            for _ in 0..fps / 5 {
                s.advance(1.0 / fps as f32);
            }
            s.x
        };
        assert!((run(30) - run(240)).abs() < 0.002);
    }

    #[test]
    fn turns_around_without_a_jump() {
        let mut s = Spring::new(0.0, 0.42);
        s.go(1.0, 0.42);
        for _ in 0..8 {
            s.advance(1.0 / 60.0);
        }
        let (x, v) = (s.x, s.v);
        assert!(x > 0.2 && x < 0.9 && v > 0.0);
        s.go(0.0, 0.36);
        assert_eq!((s.x, s.v), (x, v));
        s.advance(0.004);
        assert!((s.x - x).abs() < 0.03, "no jump");
        for _ in 0..60 {
            s.advance(1.0 / 60.0);
            assert!(s.x > -0.001);
        }
        assert!(s.x == 0.0);
    }

    #[test]
    fn wobble_goes_past_and_settles() {
        let mut w = Wobble::new(0.0, 2.0, 0.4);
        w.go(1.0);
        let mut most: f32 = 0.0;
        for _ in 0..120 {
            w.advance(1.0 / 60.0);
            most = most.max(w.x);
        }
        assert!(most > 1.05, "it overshoots: {most}");
        for _ in 0..240 {
            w.advance(1.0 / 60.0);
        }
        assert!(w.x == 1.0 && !w.moving());
    }

    #[test]
    fn wobble_the_same_at_any_frame_rate() {
        let run = |fps: usize| {
            let mut w = Wobble::new(0.0, 2.5, 0.45);
            w.go(1.0);
            for _ in 0..fps / 4 {
                w.advance(1.0 / fps as f32);
            }
            w.x
        };
        // (a quarter of a second at both rates)
        assert!((run(40) - run(240)).abs() < 0.002, "{} {}", run(40), run(240));
    }

    #[test]
    fn wobble_turns_around_without_a_jump() {
        let mut w = Wobble::new(1.0, 3.4, 0.3);
        w.go(0.8);
        for _ in 0..4 {
            w.advance(1.0 / 60.0);
        }
        let x = w.x;
        w.go(1.0);
        w.advance(0.004);
        assert!((w.x - x).abs() < 0.02, "no jump");
        for _ in 0..300 {
            w.advance(1.0 / 60.0);
        }
        assert_eq!(w.x, 1.0);
    }

    #[test]
    fn bounce_starts_at_zero_overshoots_and_ends_at_one() {
        assert_eq!(bounce(0.0, 2.0, 0.4), 0.0);
        assert!(bounce(0.02, 2.0, 0.4) < 0.1);
        let most = (1..200).map(|i| bounce(i as f32 / 100.0, 2.0, 0.4)).fold(0.0f32, f32::max);
        assert!(most > 1.05 && most < 1.4, "{most}");
        assert!((bounce(4.0, 2.0, 0.4) - 1.0).abs() < 0.001);
    }
}
