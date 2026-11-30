//! The server's clock, seen from this PC: several round trips, and the median of the quickest ones.

use std::collections::VecDeque;

/// Round trips when the link opens, then a few from time to time while something plays (crystals drift apart).
const FIRST: u32 = 9;
const AGAIN: u32 = 4;
const EVERY: f64 = 120_000.0;
const GAP: f64 = 130.0;
const KEEP: usize = 12;
/// Round trips needed before we trust the clock.
const ENOUGH: usize = 3;
/// Older ones count no more when there are enough newer.
const OLD: f64 = 400_000.0;

struct Trip {
    rtt: f64,
    offset: f64,
    at: f64,
}

#[derive(Default)]
pub struct Clock {
    trips: VecDeque<Trip>,
    offset: Option<f64>,
    rtt: f64,
    left: u32,
    next: f64,
}

impl Clock {
    /// The link is open (again): the old round trips no longer count, the last result is kept meanwhile.
    pub fn restart(&mut self, now: f64) {
        self.trips.clear();
        self.left = FIRST;
        self.next = now;
    }

    /// Time to send a ping? (`busy`: something plays, or is about to.)
    pub fn due(&mut self, now: f64, busy: bool) -> bool {
        if now < self.next {
            return false;
        }
        if self.left == 0 {
            if !busy {
                return false;
            }
            self.left = AGAIN;
        }
        self.left -= 1;
        self.next = now + if self.left == 0 { EVERY } else { GAP };
        true
    }

    /// A round trip: sent at `sent`, back at `back` (this PC's clock), answered at `server`.
    pub fn trip(&mut self, sent: f64, back: f64, server: f64) {
        let rtt = back - sent;
        if !(0.0..20_000.0).contains(&rtt) {
            return;
        }
        self.trips.push_back(Trip { rtt, offset: server - (sent + back) / 2.0, at: back });
        while self.trips.len() > KEEP || (self.trips.len() > ENOUGH + 2 && back - self.trips[0].at > OLD) {
            self.trips.pop_front();
        }
        if self.trips.len() < ENOUGH {
            return;
        }
        // the quickest half: the slow ones waited somewhere on the way, and do not say on which way
        let mut v: Vec<&Trip> = self.trips.iter().collect();
        v.sort_by(|a, b| a.rtt.total_cmp(&b.rtt));
        self.rtt = v[v.len() / 2].rtt;
        v.truncate(v.len().div_ceil(2).max(ENOUGH));
        let mut o: Vec<f64> = v.iter().map(|t| t.offset).collect();
        o.sort_by(f64::total_cmp);
        let m = o.len() / 2;
        self.offset = Some(if o.len() % 2 == 1 { o[m] } else { (o[m - 1] + o[m]) / 2.0 });
    }

    pub fn known(&self) -> bool {
        self.offset.is_some()
    }
    /// This PC's clock -> the server's.
    pub fn server(&self, local: f64) -> Option<f64> {
        self.offset.map(|o| local + o)
    }
    /// The server's clock -> this PC's.
    pub fn local(&self, server: f64) -> Option<f64> {
        self.offset.map(|o| server - o)
    }
    /// The usual round trip, in ms (for the test socket).
    #[allow(dead_code)]
    pub fn rtt(&self) -> f64 {
        self.rtt
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small deterministic generator for the tests.
    struct Rng(u64);
    impl Rng {
        fn f(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % 100_000) as f64 / 100_000.0
        }
    }

    #[test]
    fn finds_the_offset_through_jitter() {
        let mut r = Rng(88172645463325252);
        for base in [5.0, 60.0, 300.0] {
            let mut c = Clock::default();
            c.restart(0.0);
            let (truth, mut now) = (1_700_000_000_000.0, 0.0);
            let mut sent = 0;
            while sent < 9 {
                if c.due(now, false) {
                    sent += 1;
                    // one way in five waits up to half a second somewhere
                    let mut way = || base + r.f() * 10.0 + if r.f() < 0.2 { r.f() * 500.0 } else { 0.0 };
                    let (up, down) = (way(), way());
                    c.trip(now, now + up + down, now + up + truth);
                }
                now += 20.0;
            }
            let e = (c.server(now).unwrap() - (now + truth)).abs();
            assert!(e < 12.0, "{base}: {e}");
            assert!(!c.due(now + 1000.0, false) && (c.local(c.server(5.0).unwrap()).unwrap() - 5.0).abs() < 0.01);
        }
    }

    #[test]
    fn pings_again_only_while_busy() {
        let mut c = Clock::default();
        c.restart(0.0);
        let mut n = 0;
        for t in 0..1000 {
            n += c.due(t as f64 * 10.0, true) as u32;
        }
        assert_eq!(n, FIRST);
        assert!(!c.due(60_000.0, true) && !c.due(200_000.0, false) && c.due(200_000.0, true));
        c.trip(10.0, 5.0, 0.0); // impossible
        c.trip(0.0, 60_000.0, 0.0); // absurd
        assert!(!c.known());
    }
}
