//! The time of a video, with its pauses: what the PC's clock says against where the video is. Both in units of 100 ns,
//! as Windows' sound and pictures give them.

/// Units in a second.
pub const SECOND: i64 = 10_000_000;

/// The PC's clock (QueryPerformanceCounter), the one Windows stamps sound and pictures with.
pub fn now() -> i64 {
    use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    let (mut t, mut f) = (0i64, 0i64);
    unsafe {
        let _ = QueryPerformanceCounter(&mut t);
        let _ = QueryPerformanceFrequency(&mut f);
    }
    (t as i128 * SECOND as i128 / f.max(1) as i128) as i64
}

/// The time the PC was awake, which stands still while it sleeps: [`now`] goes on.
pub fn awake() -> i64 {
    let mut t = 0u64;
    let _ = unsafe { windows::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTime(&mut t) };
    t as i64
}

/// Between two looks at the clock, `passed` went by, of which the PC was awake for `up`: did it sleep? On some laptops
/// the programs stand still without Windows counting it as sleep: nobody looking for ten seconds says as much.
fn slept(passed: i64, up: i64) -> bool {
    passed - up > SECOND || passed > SECOND * 10
}

#[derive(Debug, Default)]
pub struct Clock {
    /// The periods recorded: from, until (None: still going).
    spans: Vec<(i64, Option<i64>)>,
    /// The last look: [`now`], [`awake`].
    seen: Option<(i64, i64)>,
}

impl Clock {
    /// Starts, or goes on after a pause.
    pub fn go(&mut self, t: i64) {
        if !self.running() {
            self.spans.push((t, None));
        }
    }

    pub fn pause(&mut self, t: i64) {
        if let Some((from, end @ None)) = self.spans.last_mut() {
            *end = Some(t.max(*from));
        }
    }

    /// To be called at each turn, by every thread that uses this clock, with [`now`] and [`awake`]: when the PC slept
    /// since the last time, that time is left out as a pause is.
    pub fn look(&mut self, t: i64, up: i64) {
        if let Some((last, was)) = self.seen {
            // (two threads look: one may come with a moment a little older)
            if t <= last {
                return;
            }
            if self.running() && slept(t - last, up - was) {
                self.pause(last);
                self.go(t);
            }
        }
        self.seen = Some((t, up));
    }

    pub fn running(&self) -> bool {
        self.spans.last().is_some_and(|s| s.1.is_none())
    }

    /// How long the video is at `t`.
    pub fn length(&self, t: i64) -> i64 {
        self.spans.iter().map(|(a, b)| (b.unwrap_or(t).min(t) - a).max(0)).sum()
    }

    /// Where something that happened at `t` goes in the video. None: before it, or during a pause.
    pub fn place(&self, t: i64) -> Option<i64> {
        let mut before = 0;
        for (a, b) in &self.spans {
            let end = b.unwrap_or(i64::MAX);
            if t >= *a && t < end {
                return Some(before + t - a);
            }
            before += end.saturating_sub(*a);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pauses_are_not_in_the_video() {
        let mut c = Clock::default();
        assert_eq!((c.length(50), c.place(50)), (0, None));
        c.go(100);
        assert!(c.running());
        assert_eq!((c.length(150), c.place(150), c.place(99)), (50, Some(50), None));
        c.pause(200);
        c.pause(300); // twice changes nothing
        assert!(!c.running());
        assert_eq!((c.length(900), c.place(250)), (100, None));
        c.go(1000);
        c.go(1100);
        assert_eq!((c.length(1010), c.place(1010), c.place(180)), (110, Some(110), Some(80)));
        assert_eq!(c.place(200), None, "the moment of the pause is out");
    }

    #[test]
    fn a_sleep_of_the_pc_is_not_in_the_video() {
        let hour = 3600 * SECOND;
        assert!(slept(8 * hour, SECOND / 50) && slept(3 * SECOND, SECOND));
        assert!(!slept(4 * SECOND, 4 * SECOND), "a slow disk is no sleep");
        assert!(slept(8 * hour, 8 * hour), "nobody was there for hours");

        let mut c = Clock::default();
        c.look(0, 0);
        assert!(!c.running(), "looking starts nothing");
        c.go(SECOND);
        c.look(2 * SECOND, 2 * SECOND);
        c.look(5 * SECOND, 5 * SECOND);
        assert_eq!(c.length(5 * SECOND), 4 * SECOND);
        // eight hours asleep, seen first by one thread, then by the other with a moment a little older
        let woke = 8 * hour + 5 * SECOND;
        c.look(woke, 5 * SECOND + 1);
        c.look(woke - 10, 5 * SECOND);
        assert_eq!((c.length(woke), c.place(woke)), (4 * SECOND, Some(4 * SECOND)), "what comes next follows at once");
        assert_eq!(c.place(woke - hour), None);
        // paused by the person: a sleep starts nothing again
        c.pause(woke + 10);
        c.look(woke + 9 * hour, 6 * SECOND);
        assert!(!c.running() && c.length(woke + 9 * hour) == 4 * SECOND + 10);
        c.go(woke + 9 * hour + 5);
        assert_eq!(c.length(woke + 9 * hour + 15), 4 * SECOND + 20);
    }

    #[test]
    fn the_clock_goes_forward() {
        let a = now();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let d = now() - a;
        assert!(d > SECOND / 100 && d < SECOND * 2, "{d}");
        let up = awake();
        std::thread::sleep(std::time::Duration::from_millis(60));
        let d = awake() - up;
        assert!(d > SECOND / 100 && d < SECOND * 2, "in the same unit: {d}");
    }
}
