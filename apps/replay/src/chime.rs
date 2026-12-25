//! The two short sounds of Plume Replay, made here from a few notes: a clip is saved, a clip could not be. They are
//! played only once the file is on the disk (or is not), and are left out of the clips where Windows allows it.

use std::{
    f32::consts::{PI, TAU},
    sync::Mutex,
    thread,
    time::Duration,
};
use windows::{
    Win32::{
        Media::Audio::*,
        System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize},
    },
    core::Result,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tune {
    Saved,
    Failed,
}

/// A note: how high (Hz), when it starts and how long it is (seconds).
type Note = (f32, f32, f32);

const RATE: u32 = 48_000;
/// The loudest sample at volume 100: -12 dBFS.
const PEAK: f32 = 0.251;
/// The sound card still plays what it was given after Windows has taken it.
const TAIL: Duration = Duration::from_millis(80);

/// A clip is on the disk. `volume`: 0 to 100.
pub fn saved(volume: u32) {
    play(Tune::Saved, volume);
}

/// It could not be saved.
pub fn failed(volume: u32) {
    play(Tune::Failed, volume);
}

// ---- the notes ----

impl Tune {
    /// Two notes that rise (G5, D6), or two lower ones that fall (A4, E4).
    fn notes(self) -> [Note; 2] {
        match self {
            Tune::Saved => [(783.99, 0.0, 0.15), (1174.66, 0.085, 0.175)],
            Tune::Failed => [(440.0, 0.0, 0.17), (329.63, 0.115, 0.205)],
        }
    }

    /// What is added to the pure note, 2 and 3 times higher. Low notes need more of it to be heard on small speakers.
    fn colour(self) -> [f32; 2] {
        match self {
            Tune::Saved => [0.2, 0.05],
            Tune::Failed => [0.4, 0.16],
        }
    }
}

/// Up in 7 ms, fading like a struck note, down to nothing at its end: no edge that would click.
fn shape(t: f32, long: f32) -> f32 {
    let soft = |v: f32| 0.5 - 0.5 * (PI * v.clamp(0.0, 1.0)).cos();
    soft(t / 0.007) * (-t / 0.09).exp() * soft((long - t) / 0.06)
}

/// The volume chosen, as a factor: 50 sounds half as loud as 100 (the ear needs about 10 dB for that).
fn gain(volume: u32) -> f32 {
    (volume.min(100) as f32 / 100.0).powf(1.66)
}

/// The samples of a sound, one channel, from zero to zero.
fn render(tune: Tune, volume: u32) -> Vec<f32> {
    let (notes, colour) = (tune.notes(), tune.colour());
    let long = notes.iter().map(|n| n.1 + n.2).fold(0.0, f32::max);
    let count = (long * RATE as f32).round() as usize;
    let at = |i: usize| -> f32 {
        let now = i as f32 / RATE as f32;
        let one = |&(hz, from, long): &Note| {
            let t = now - from;
            if t <= 0.0 || t >= long {
                return 0.0;
            }
            let wave = |k: f32| (TAU * hz * k * t).sin();
            // (what is added fades faster than the note: that is what makes it warm)
            shape(t, long) * (wave(1.0) + (-t / 0.045).exp() * (colour[0] * wave(2.0) + colour[1] * wave(3.0)))
        };
        notes.iter().map(one).sum()
    };
    let mut all: Vec<f32> = (0..=count).map(at).collect();
    let top = all.iter().fold(0.0f32, |m, v| m.max(v.abs())).max(1e-6);
    let k = PEAK * gain(volume) / top;
    all.iter_mut().for_each(|v| *v *= k);
    all
}

// ---- playing them ----

/// One thread plays at a time; what is asked meanwhile comes right after (the last one asked, once).
struct Turn {
    playing: bool,
    next: Option<(Tune, u32)>,
}
static TURN: Mutex<Turn> = Mutex::new(Turn { playing: false, next: None });

fn play(tune: Tune, volume: u32) {
    if volume == 0 {
        return;
    }
    #[cfg(any(test, feature = "test-hook"))]
    HEARD[tune as usize].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if silent() {
        return;
    }
    let mut turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    turn.next = Some((tune, volume));
    if !turn.playing {
        turn.playing = thread::Builder::new().name("chime".into()).spawn(run).is_ok();
    }
}

/// The next sound asked for. `last`: none, and the thread ends (known in the same moment, so that none is forgotten).
fn next(last: bool) -> Option<(Tune, u32)> {
    let mut turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let n = turn.next.take();
    if n.is_none() && last {
        turn.playing = false;
    }
    n
}

fn run() {
    unsafe {
        let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        let voice = Voice::open();
        let mut last = false;
        loop {
            match next(last) {
                Some((tune, volume)) => {
                    last = false;
                    if let Ok(v) = &voice {
                        v.say(&render(tune, volume));
                    }
                }
                None if last => break,
                None => {
                    last = true;
                    if voice.is_ok() {
                        thread::sleep(TAIL);
                    }
                }
            }
        }
        drop(voice);
        if com {
            CoUninitialize();
        }
    }
}

/// The usual device, shared with the other programs, for the time of a sound.
struct Voice {
    client: IAudioClient2,
    out: IAudioRenderClient,
}

impl Voice {
    unsafe fn open() -> Result<Voice> {
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let client: IAudioClient2 = all.GetDefaultAudioEndpoint(eRender, eConsole)?.Activate(CLSCTX_ALL, None)?;
            // (an effect: Windows lowers the other programs for a call, not for this)
            let kind = AudioClientProperties {
                cbSize: size_of::<AudioClientProperties>() as u32,
                bIsOffload: false.into(),
                eCategory: AudioCategory_SoundEffects,
                Options: AUDCLNT_STREAMOPTIONS_NONE,
            };
            let _ = client.SetClientProperties(&kind);
            let format = WAVEFORMATEX {
                // (3: numbers with a decimal part)
                wFormatTag: 3,
                nChannels: 2,
                nSamplesPerSec: RATE,
                nAvgBytesPerSec: RATE * 8,
                nBlockAlign: 8,
                wBitsPerSample: 32,
                cbSize: 0,
            };
            // room for a second: a whole sound is given at once, and nothing wakes up until it ends
            let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 10_000_000, 0, &format, None)?;
            let out: IAudioRenderClient = client.GetService()?;
            Ok(Voice { client, out })
        }
    }

    /// Gives the samples to Windows and waits for the time they last.
    unsafe fn say(&self, samples: &[f32]) {
        unsafe {
            let free = self.client.GetBufferSize().unwrap_or(0).saturating_sub(self.client.GetCurrentPadding().unwrap_or(0));
            let n = samples.len();
            // (cut short, it would click: whole or not at all)
            if n > free as usize {
                return;
            }
            let Ok(to) = self.out.GetBuffer(n as u32) else { return };
            // SAFETY: Windows gave room for n frames of two numbers
            let to = std::slice::from_raw_parts_mut(to as *mut f32, n * 2);
            for (both, v) in to.as_chunks_mut::<2>().0.iter_mut().zip(samples) {
                *both = [*v, *v];
            }
            // (Start again on a stream that runs already is refused, and does nothing)
            if self.out.ReleaseBuffer(n as u32, 0).is_ok() {
                let _ = self.client.Start();
                thread::sleep(Duration::from_secs_f64(n as f64 / RATE as f64));
            }
        }
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        unsafe {
            let _ = self.client.Stop();
        }
    }
}

// ---- tests ----

#[cfg(any(test, feature = "test-hook"))]
static HEARD: [std::sync::atomic::AtomicU32; 2] = [const { std::sync::atomic::AtomicU32::new(0) }; 2];

/// Tests: how many times each sound was asked for at a volume that is heard (saved, failed), played or not.
#[cfg(any(test, feature = "test-hook"))]
pub fn heard() -> (u32, u32) {
    let n = |i: usize| HEARD[i].load(std::sync::atomic::Ordering::Relaxed);
    (n(0), n(1))
}

/// Tests play nothing (PLUME_REPLAY_SILENT, test builds; never in a unit test).
fn silent() -> bool {
    cfg!(test) || cfg!(feature = "test-hook") && std::env::var_os("PLUME_REPLAY_SILENT").is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How much of this note there is in the samples (Goertzel), from 0 to about its amplitude.
    fn part(s: &[f32], hz: f32) -> f32 {
        let k = 2.0 * (TAU as f64 * hz as f64 / RATE as f64).cos();
        let (mut a, mut b) = (0.0f64, 0.0f64);
        for v in s {
            (a, b) = (*v as f64 + k * a - b, a);
        }
        ((a * a + b * b - k * a * b).max(0.0).sqrt() * 2.0 / s.len() as f64) as f32
    }

    fn piece(s: &[f32], from: f32, to: f32) -> &[f32] {
        &s[(from * RATE as f32) as usize..((to * RATE as f32) as usize).min(s.len())]
    }

    #[test]
    fn soft_and_without_a_click() {
        for (tune, least, most) in [(Tune::Saved, 0.23, 0.28), (Tune::Failed, 0.28, 0.35)] {
            let s = render(tune, 100);
            let long = s.len() as f32 / RATE as f32;
            assert!((least..most).contains(&long), "{long} s");
            assert!(s[0] == 0.0 && s.last().unwrap().abs() < 1e-6);
            let peak = s.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!((20.0 * peak.log10() + 12.0).abs() < 0.1, "{} dBFS", 20.0 * peak.log10());
            // a wave of 1,200 Hz at this level moves by 0.04 between two samples; an edge would move much more
            let jump = s.windows(2).fold(0.0f32, |m, w| m.max((w[1] - w[0]).abs()));
            assert!(jump < 0.06, "{jump}");
            // the first and the last millisecond are nearly nothing
            for edge in [piece(&s, 0.0, 0.001), &s[s.len() - 48..]] {
                assert!(edge.iter().all(|v| v.abs() < 0.02));
            }
            let middle = s.iter().sum::<f32>() / s.len() as f32;
            assert!(middle.abs() < 0.002, "around zero: {middle}");
        }
    }

    #[test]
    fn the_notes_are_there_and_in_order() {
        for (tune, up) in [(Tune::Saved, true), (Tune::Failed, false)] {
            let (s, [a, b]) = (render(tune, 100), tune.notes());
            assert_eq!(b.0 > a.0, up);
            let (start, end) = (piece(&s, 0.0, b.1), piece(&s, a.1 + a.2, 1.0));
            assert!(part(start, a.0) > 4.0 * part(start, b.0), "the first alone");
            assert!(part(end, b.0) > 4.0 * part(end, a.0), "then the second");
            assert!(part(end, b.0) > 0.02);
        }
        let highest = |t: Tune| t.notes().iter().map(|n| n.0).fold(0.0, f32::max);
        assert!(highest(Tune::Failed) < highest(Tune::Saved) / 2.0, "a failure is never taken for a clip");
    }

    #[test]
    fn the_volume_sounds_even() {
        assert_eq!((gain(0), gain(100), gain(500)), (0.0, 1.0, 1.0));
        let db = |v: u32| 20.0 * gain(v).log10();
        assert!((db(50) + 10.0).abs() < 0.1 && (db(25) + 20.0).abs() < 0.1);
        assert!(render(Tune::Saved, 0).iter().all(|v| *v == 0.0));
    }

    #[test]
    fn a_volume_of_zero_is_not_asked() {
        let before = heard();
        saved(0);
        failed(0);
        saved(40);
        failed(40);
        let after = heard();
        assert_eq!((after.0 - before.0, after.1 - before.1), (1, 1));
        assert!(!TURN.lock().unwrap().playing, "nothing is played in a test");
    }

    /// The way to the speakers, with nothing but zeros in it: no sound. Run by hand, `--ignored`.
    #[test]
    #[ignore = "opens the sound device"]
    fn the_device_takes_it() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let v = Voice::open().expect("a device");
            let zeros = vec![0.0; render(Tune::Saved, 0).len()];
            for _ in 0..2 {
                let t = std::time::Instant::now();
                v.say(&zeros);
                let left = v.client.GetCurrentPadding().unwrap();
                println!("{} ms, {left} frames left of {} (room for {})", t.elapsed().as_millis(), zeros.len(), v.client.GetBufferSize().unwrap());
                assert!(left < RATE / 20, "Windows took them");
            }
        }
        // the whole way (at volume 0: zeros): a second one asked meanwhile follows, then the thread ends
        *TURN.lock().unwrap() = Turn { playing: true, next: Some((Tune::Saved, 0)) };
        let t = std::time::Instant::now();
        let all = thread::spawn(run);
        thread::sleep(Duration::from_millis(120));
        TURN.lock().unwrap().next = Some((Tune::Failed, 0));
        all.join().unwrap();
        println!("both: {} ms", t.elapsed().as_millis());
        assert!((580..1500).contains(&t.elapsed().as_millis()));
        let turn = TURN.lock().unwrap();
        assert!(!turn.playing && turn.next.is_none());
    }
}
