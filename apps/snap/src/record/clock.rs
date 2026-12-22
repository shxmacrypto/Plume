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

#[derive(Debug, Default)]
pub struct Clock {
    /// The periods recorded: from, until (None: still going).
    spans: Vec<(i64, Option<i64>)>,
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
    fn the_clock_goes_forward() {
        let a = now();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let d = now() - a;
        assert!(d > SECOND / 100 && d < SECOND * 2, "{d}");
    }
}
