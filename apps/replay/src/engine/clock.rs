//! The PC's clock, in units of 100 ns: the one Windows stamps pictures and sound with.

/// Units in a second.
pub const SECOND: i64 = 10_000_000;

fn frequency() -> i64 {
    use std::sync::OnceLock;
    static F: OnceLock<i64> = OnceLock::new();
    *F.get_or_init(|| {
        let mut f = 0i64;
        unsafe {
            let _ = windows::Win32::System::Performance::QueryPerformanceFrequency(&mut f);
        }
        f.max(1)
    })
}

/// From the counter's ticks (what Desktop Duplication gives) to units of 100 ns.
pub fn of_ticks(t: i64) -> i64 {
    (t as i128 * SECOND as i128 / frequency() as i128) as i64
}

pub fn now() -> i64 {
    let mut t = 0i64;
    unsafe {
        let _ = windows::Win32::System::Performance::QueryPerformanceCounter(&mut t);
    }
    of_ticks(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_goes_forward() {
        let a = now();
        std::thread::sleep(std::time::Duration::from_millis(20));
        let d = now() - a;
        assert!(d > SECOND / 100 && d < SECOND * 2, "{d}");
    }
}
