//! The sound of a recording: what the PC plays, and the microphone, each only when the person chose it. Windows'
//! shared sound (WASAPI): the other programs keep theirs.

use super::{
    clock::Clock,
    mix::{Frame, Mixer, RATE},
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc,
    },
    thread::JoinHandle,
    time::Duration,
};
use windows::Win32::{
    Media::Audio::*,
    System::Com::{CLSCTX_ALL, CoCreateInstance},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Pc,
    Mic,
}

/// Listens until it is dropped.
pub struct Listen {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Listen {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Starts listening to a source, number `n` of the mixer. None: there is no such device, or Windows refuses it (the
/// microphone switched off in its privacy settings).
pub fn listen(what: Source, n: usize, clock: Arc<Mutex<Clock>>, mixer: Arc<Mutex<Mixer>>) -> Option<Listen> {
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel();
    let over = stop.clone();
    let lay = move |t: i64, piece: &[Frame]| {
        let at = clock.lock().unwrap_or_else(|e| e.into_inner()).place(t);
        if let Some(at) = at {
            mixer.lock().unwrap_or_else(|e| e.into_inner()).push(n, at, piece);
        }
    };
    let thread = std::thread::Builder::new()
        .name("sound".into())
        .spawn(move || {
            crate::pic::init_thread();
            #[cfg(feature = "test-hook")]
            if std::env::var_os("PLUME_SNAP_FAKE_AUDIO").is_some() {
                let _ = tx.send(true);
                return made_up(what, &over, &lay);
            }
            let mut told = false;
            while !over.load(Relaxed) {
                let r = follow(what, &over, &lay, || {
                    if !told {
                        told = true;
                        let _ = tx.send(true);
                    }
                });
                if !told {
                    let _ = tx.send(false);
                    return;
                }
                // the device went away (headphones unplugged): the next default one
                if r.is_err() {
                    std::thread::sleep(Duration::from_millis(400));
                }
            }
        })
        .ok()?;
    let ok = rx.recv_timeout(Duration::from_secs(4)).unwrap_or(false);
    let l = Listen { stop, thread: Some(thread) };
    ok.then_some(l)
}

/// Follows the default device until it stops working or the recording ends.
fn follow(what: Source, over: &AtomicBool, lay: &impl Fn(i64, &[Frame]), mut ready: impl FnMut()) -> windows::core::Result<()> {
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = all.GetDefaultAudioEndpoint(if what == Source::Pc { eRender } else { eCapture }, eConsole)?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let format = WAVEFORMATEX {
            wFormatTag: 1, // PCM
            nChannels: 2,
            nSamplesPerSec: RATE as u32,
            nAvgBytesPerSec: RATE as u32 * 4,
            nBlockAlign: 4,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        // (Windows converts from what the device does)
        let mut flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        if what == Source::Pc {
            flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
        }
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 5_000_000, 0, &format, None)?;
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        ready();
        let r = (|| -> windows::core::Result<()> {
            while !over.load(Relaxed) {
                std::thread::sleep(Duration::from_millis(10));
                while capture.GetNextPacketSize()? > 0 {
                    let (mut p, mut n, mut flags, mut t) = (std::ptr::null_mut(), 0u32, 0u32, 0u64);
                    capture.GetBuffer(&mut p, &mut n, &mut flags, None, Some(&mut t))?;
                    let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                    let wrong = flags & AUDCLNT_BUFFERFLAGS_TIMESTAMP_ERROR.0 as u32 != 0;
                    if !silent && !p.is_null() && n > 0 {
                        // SAFETY: `n` frames of the format asked for (two 16-bit values), ours until ReleaseBuffer
                        let piece = std::slice::from_raw_parts(p as *const Frame, n as usize);
                        let t = if wrong || t == 0 { super::clock::now() - n as i64 * super::clock::SECOND / RATE as i64 } else { t as i64 };
                        lay(t, piece);
                    }
                    capture.ReleaseBuffer(n)?;
                }
            }
            Ok(())
        })();
        let _ = client.Stop();
        r
    }
}

/// The sound of the tests: a tone per source (440 Hz, 660 Hz). Nothing is played nor listened to.
#[cfg(feature = "test-hook")]
fn made_up(what: Source, over: &AtomicBool, lay: &impl Fn(i64, &[Frame])) {
    let hz = if what == Source::Pc { 440.0 } else { 660.0 };
    let start = super::clock::now();
    let mut n = 0i64;
    while !over.load(Relaxed) {
        std::thread::sleep(Duration::from_millis(10));
        let until = super::mix::frames(super::clock::now() - start);
        while n + 480 <= until {
            let piece: Vec<Frame> = (n..n + 480)
                .map(|i| {
                    let v = ((i as f64 * hz * std::f64::consts::TAU / RATE as f64).sin() * 6000.0) as i16;
                    [v, v]
                })
                .collect();
            lay(start + n * super::clock::SECOND / RATE as i64, &piece);
            n += 480;
        }
    }
}
