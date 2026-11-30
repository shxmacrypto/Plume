//! Movement by real time: a spring that can turn around at any moment without a jump, and ramps for what follows it.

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
}
