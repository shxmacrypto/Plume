//! What Plume Replay costs the PC, measured while its settings are shown: the processor, the graphics card, the memory.
//! Windows is asked about this process only, every two seconds, by a thread that sleeps the rest of the time.

use std::{
    sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::HANDLE,
        System::{
            Performance::{
                PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
                PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
            },
            ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX, PROCESS_MEMORY_COUNTERS_EX2},
            Threading::GetCurrentProcess,
        },
    },
    core::{BOOL, HSTRING, PCWSTR},
};

/// Of Plume Replay alone.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cost {
    /// In hundredths of the whole processor (100: all its cores).
    pub cpu: f32,
    /// In hundredths of the part of the graphics card games use (3D), and of the part that only encodes video.
    pub gpu: f32,
    pub encode: f32,
    /// Bytes really in memory, what is kept of the game included.
    pub memory: u64,
}

/// Between two measures.
const EVERY: Duration = Duration::from_secs(2);

/// Measures every two seconds until it is dropped.
pub struct Meter {
    /// Nothing is ever sent: the thread wakes and ends when this end of it is gone.
    _alive: Sender<()>,
}

impl Meter {
    /// `tell` is called from the meter's own thread.
    pub fn start(tell: impl Fn(Cost) + Send + 'static) -> Meter {
        let (alive, gone) = channel();
        std::thread::spawn(move || follow(&gone, EVERY, tell));
        Meter { _alive: alive }
    }
}

fn follow(gone: &Receiver<()>, every: Duration, tell: impl Fn(Cost)) {
    crate::sys::gently();
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as u32;
    let card = Card::new(std::process::id());
    let mut before = Spent::now();
    while gone.recv_timeout(every) == Err(RecvTimeoutError::Timeout) {
        let now = Spent::now();
        let (gpu, encode) = card.as_ref().map(Card::read).unwrap_or_default();
        tell(Cost { cpu: now.since(&before, cores), gpu, encode, memory: memory() });
        before = now;
    }
}

// ---- the processor ----

#[link(name = "kernel32")]
unsafe extern "system" {
    fn QueryProcessCycleTime(process: HANDLE, cycles: *mut u64) -> BOOL;
}

/// What this process had used of the processor at a moment. Counted in cycles, as the Task Manager does: the times
/// Windows gives (`GetProcessTimes`) go by steps of 15 ms, and an app that works a tenth of a millisecond at a time falls between
/// them.
#[derive(Clone, Copy, Debug, Default)]
struct Spent {
    /// Used by all its threads, and gone by on the clock of the processor meanwhile.
    used: u64,
    clock: u64,
}

impl Spent {
    fn now() -> Spent {
        let mut used = 0;
        let ok = unsafe { QueryProcessCycleTime(GetCurrentProcess(), &mut used) }.as_bool();
        // SAFETY: every processor of 64 bits has this counter; it goes at the same speed whatever the processor does
        let clock = unsafe { core::arch::x86_64::_rdtsc() };
        if ok { Spent { used, clock } } else { Spent::default() }
    }

    /// In hundredths of the whole processor, since `before`.
    fn since(&self, before: &Spent, cores: u32) -> f32 {
        let (used, gone) = (self.used.saturating_sub(before.used), self.clock.saturating_sub(before.clock));
        if before.clock == 0 || gone == 0 {
            return 0.0;
        }
        (100.0 * used as f64 / (gone as f64 * cores.max(1) as f64)).min(100.0) as f32
    }
}

// ---- the graphics card ----

/// Values above 100 are kept as they are.
const NOCAP: PDH_FMT = PDH_FMT(PDH_FMT_DOUBLE.0 | 0x8000);

/// Windows' counters of the engines of the graphics cards, for one process.
struct Card {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}

impl Card {
    /// None: this Windows, or this driver, does not count.
    fn new(pid: u32) -> Option<Card> {
        let mut c = Card { query: PDH_HQUERY::default(), counter: PDH_HCOUNTER::default() };
        unsafe {
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut c.query) != 0 {
                return None;
            }
            // (the engines this process starts to use later are found too)
            let path = HSTRING::from(format!(r"\GPU Engine(pid_{pid}_*)\Utilization Percentage"));
            if PdhAddEnglishCounterW(c.query, &path, 0, &mut c.counter) != 0 {
                return None;
            }
            PdhCollectQueryData(c.query);
        }
        Some(c)
    }

    /// The part games use and the part made for video, since the last time.
    fn read(&self) -> (f32, f32) {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return (0.0, 0.0);
            }
            let (mut size, mut count) = (0u32, 0u32);
            if PdhGetFormattedCounterArrayW(self.counter, NOCAP, &mut size, &mut count, None) != PDH_MORE_DATA {
                return (0.0, 0.0);
            }
            // (counted in items, not in bytes: Windows writes structures there, then their names)
            let mut buf: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> = Vec::with_capacity(size as usize / size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>() + 1);
            if PdhGetFormattedCounterArrayW(self.counter, NOCAP, &mut size, &mut count, Some(buf.as_mut_ptr())) != 0 {
                return (0.0, 0.0);
            }
            // SAFETY: Windows wrote `count` of them
            buf.set_len(count as usize);
            let known = buf.iter().filter(|i| matches!(i.FmtValue.CStatus, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA));
            split(known.map(|i| (i.szName.to_string().unwrap_or_default(), i.FmtValue.Anonymous.doubleValue)))
        }
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}

/// "pid_12_luid_0x0_0x1_phys_0_eng_3_engtype_VideoEncode" and its use: what is spent of the part games draw with (3D,
/// computing), and of the part made for video. Of each, the busiest engine: engines work side by side.
fn split(engines: impl Iterator<Item = (String, f64)>) -> (f32, f32) {
    let (mut games, mut video) = (0.0f64, 0.0f64);
    for (name, v) in engines {
        let Some((_, kind)) = name.split_once("engtype_") else { continue };
        let kind = kind.to_lowercase();
        if kind.starts_with("video") {
            video = video.max(v);
        } else if ["3d", "compute", "graphics"].iter().any(|k| kind.starts_with(k)) {
            games = games.max(v);
        }
    }
    (games.clamp(0.0, 100.0) as f32, video.clamp(0.0, 100.0) as f32)
}

// ---- the memory ----

/// The memory of this process that no other one shares, as the Task Manager shows it. A Windows too old to say it (before
/// 2023) gives what the process has reserved, which is never less.
fn memory() -> u64 {
    let mut m = PROCESS_MEMORY_COUNTERS_EX2::default();
    let ask =
        |m: &mut PROCESS_MEMORY_COUNTERS_EX2, size: usize| unsafe { GetProcessMemoryInfo(GetCurrentProcess(), m as *mut _ as *mut _, size as u32) }.is_ok();
    if ask(&mut m, size_of::<PROCESS_MEMORY_COUNTERS_EX2>()) {
        return m.PrivateWorkingSetSize as u64;
    }
    if ask(&mut m, size_of::<PROCESS_MEMORY_COUNTERS_EX>()) { m.PrivateUsage as u64 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn a_share_from_two_readings() {
        let a = Spent { used: 1_000, clock: 10_000 };
        // half of one core out of four
        assert_eq!(Spent { used: 6_000, clock: 20_000 }.since(&a, 4), 12.5);
        assert_eq!(Spent { used: 1_000, clock: 20_000 }.since(&a, 4), 0.0, "nothing done is nothing");
        assert_eq!(Spent { used: 999_999, clock: 10_001 }.since(&a, 4), 100.0);
        // a reading that failed says nothing false
        assert_eq!(Spent::default().since(&a, 4), 0.0);
        assert_eq!(a.since(&Spent::default(), 4), 0.0);
        assert_eq!(a.since(&a, 0), 0.0);
    }

    #[test]
    fn the_two_parts_of_the_graphics_card() {
        let at = |list: &[(&str, f64)]| split(list.iter().map(|(n, v)| (format!("pid_1_luid_0x0_0x1_phys_0_eng_0_engtype_{n}"), *v)));
        assert_eq!(at(&[("3D", 2.0), ("Compute_0", 3.0), ("VideoEncode", 7.0), ("VideoProcessing", 1.0), ("Copy", 50.0)]), (3.0, 7.0));
        // (the name the drivers of AMD give)
        assert_eq!(at(&[("Video Codec 0", 4.0), ("Graphics_1", 1.0)]), (1.0, 4.0));
        assert_eq!(at(&[]), (0.0, 0.0));
        assert_eq!(split([("total".to_string(), 9.0)].into_iter()), (0.0, 0.0));
    }

    /// One thread that never stops costs one core, whatever way it is counted.
    #[test]
    fn a_busy_core_is_seen() {
        let (a, t) = (Spent::now(), Instant::now());
        let mut n = 0u64;
        while t.elapsed() < Duration::from_millis(300) {
            n = std::hint::black_box(n + 1);
        }
        let one = Spent::now().since(&a, 1);
        // (the other tests work at the same time: more is possible, less is not, unless the PC is full)
        assert!(one > 40.0, "{one}");
        assert!(memory() > 1 << 20);
    }

    /// Nothing is said before two readings, and nothing once it is dropped.
    #[test]
    fn it_ends_at_once() {
        let (tx, rx) = channel();
        let (alive, gone) = channel();
        let t = std::thread::spawn(move || {
            follow(&gone, Duration::from_millis(80), move |c| {
                let _ = tx.send(c);
            })
        });
        assert!(rx.recv_timeout(Duration::from_secs(20)).unwrap().memory > 0);
        let end = Instant::now();
        drop::<Sender<()>>(alive);
        t.join().unwrap();
        assert!(end.elapsed() < Duration::from_millis(70), "{:?}", end.elapsed());
    }

    /// What measuring costs (`--ignored --nocapture`).
    #[test]
    #[ignore]
    fn price() {
        let t = Instant::now();
        let card = Card::new(std::process::id());
        println!("opened in {:?}, counters: {}", t.elapsed(), card.is_some());
        let of = |name: &str, n: u32, f: &mut dyn FnMut()| {
            let (a, t) = (Spent::now(), Instant::now());
            (0..n).for_each(|_| f());
            let b = Spent::now();
            println!("{name}: {:?} each, {:.0} % of a core meanwhile", t.elapsed() / n, b.since(&a, 1));
        };
        if let Some(c) = &card {
            of("the card", 30, &mut || {
                std::thread::sleep(Duration::from_millis(30));
                let _ = c.read();
            });
            of("the card, in a row", 30, &mut || {
                let _ = c.read();
            });
        }
        of("the processor and the memory", 1000, &mut || {
            let _ = (Spent::now(), memory());
        });
    }
}
