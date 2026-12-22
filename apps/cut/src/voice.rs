//! Recording a voice over the film: the microphone (waveIn, 48 kHz, one channel, 16 bits) goes to a WAV file as it is
//! spoken, on a thread of its own. The file is whole at every moment: its header is brought up to date each second, so
//! what was said is kept even when the program stops.
//!
//! A test build (`test-hook`) never opens the microphone: it writes a made-up voice.

use std::{
    fs,
    io::{self, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        mpsc,
    },
};

pub const RATE: u32 = 48_000;
/// The longest take: a WAV file cannot pass 4 GB, and nobody speaks for six hours.
const MAX_BYTES: u64 = 6 * 3600 * RATE as u64 * 2;

pub struct Recorder {
    pub file: PathBuf,
    stop: Arc<AtomicBool>,
    /// Samples written, and how loud the last ones are (thousandths).
    samples: Arc<AtomicU64>,
    level: Arc<AtomicU32>,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// A recording under way, for the frame `at` of the timeline.
pub struct Take {
    pub rec: Recorder,
    pub at: i64,
    /// Seconds already recorded when the film began to play: they come before `at`.
    pub lead: f64,
}

impl Take {
    /// Seconds recorded since `at`.
    pub fn seconds(&self) -> f64 {
        (self.rec.seconds() - self.lead).max(0.0)
    }
}

impl Recorder {
    /// Records into `file` (new) from now on. An error: no microphone, or it may not be used, or the file cannot be made.
    pub fn start(file: &Path) -> io::Result<Recorder> {
        let mut wav = Wav::new(file)?;
        let (stop, samples, level) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)), Arc::new(AtomicU32::new(0)));
        let (s, n, l) = (stop.clone(), samples.clone(), level.clone());
        let (ready, opened) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            let mut take = |pcm: &[u8]| -> bool {
                let peak = pcm.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b).unsigned_abs()).max().unwrap_or(0);
                l.store(peak as u32 * 1000 / 32_768, Ordering::Relaxed);
                let ok = wav.add(pcm).is_ok();
                n.store(wav.bytes / 2, Ordering::Relaxed);
                ok && wav.bytes < MAX_BYTES && !s.load(Ordering::Relaxed)
            };
            source::run(&ready, &mut take);
            let _ = wav.header();
        });
        let r = Recorder { file: file.to_path_buf(), stop, samples, level, thread: Some(thread) };
        match opened.recv() {
            Ok(true) => Ok(r),
            _ => {
                r.finish();
                let _ = fs::remove_file(file);
                Err(io::Error::other("no microphone"))
            }
        }
    }

    pub fn seconds(&self) -> f64 {
        self.samples.load(Ordering::Relaxed) as f64 / RATE as f64
    }

    /// 0..1.
    pub fn level(&self) -> f32 {
        self.level.load(Ordering::Relaxed) as f32 / 1000.0
    }

    /// It stopped by itself: the microphone was unplugged, the disk is full, the take is too long.
    pub fn ended(&self) -> bool {
        self.thread.as_ref().is_none_or(|t| t.is_finished())
    }

    /// Stops, and gives the seconds recorded.
    pub fn finish(mut self) -> f64 {
        self.close();
        self.seconds()
    }

    fn close(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.close();
    }
}

/// A WAV file being written.
struct Wav {
    f: fs::File,
    bytes: u64,
    /// `bytes` when the header was last written.
    said: u64,
}

impl Wav {
    fn new(file: &Path) -> io::Result<Wav> {
        let f = fs::OpenOptions::new().write(true).create_new(true).open(file)?;
        let mut w = Wav { f, bytes: 0, said: 0 };
        w.header()?;
        Ok(w)
    }

    fn header(&mut self) -> io::Result<()> {
        let n = self.bytes as u32;
        let mut h = Vec::with_capacity(44);
        h.extend(b"RIFF");
        h.extend((36 + n).to_le_bytes());
        h.extend(b"WAVEfmt ");
        h.extend(16u32.to_le_bytes());
        for v in [1u16, 1] {
            h.extend(v.to_le_bytes());
        }
        h.extend(RATE.to_le_bytes());
        h.extend((RATE * 2).to_le_bytes());
        for v in [2u16, 16] {
            h.extend(v.to_le_bytes());
        }
        h.extend(b"data");
        h.extend(n.to_le_bytes());
        self.f.seek(SeekFrom::Start(0))?;
        self.f.write_all(&h)?;
        self.f.seek(SeekFrom::End(0))?;
        self.said = self.bytes;
        Ok(())
    }

    fn add(&mut self, pcm: &[u8]) -> io::Result<()> {
        self.f.write_all(pcm)?;
        self.bytes += pcm.len() as u64;
        if self.bytes - self.said >= RATE as u64 * 2 { self.header() } else { Ok(()) }
    }
}

/// The microphone.
#[cfg(not(any(test, feature = "test-hook")))]
mod source {
    use super::RATE;
    use std::{
        sync::mpsc::Sender,
        time::{Duration, Instant},
    };
    use windows::Win32::Media::Audio::{
        CALLBACK_NULL, HWAVEIN, WAVE_FORMAT_PCM, WAVE_MAPPER, WAVEFORMATEX, WAVEHDR, WHDR_DONE, waveInAddBuffer, waveInClose, waveInOpen, waveInPrepareHeader,
        waveInReset, waveInStart, waveInUnprepareHeader,
    };

    const BUFS: usize = 8;
    /// 50 ms.
    const CHUNK: usize = RATE as usize * 2 / 20;
    /// Nothing comes any more: the microphone is gone.
    const LOST: Duration = Duration::from_secs(3);

    /// Says whether the microphone opened, then gives `take` what it hears until it answers false.
    pub fn run(ready: &Sender<bool>, take: &mut dyn FnMut(&[u8]) -> bool) {
        let fmt = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let size = std::mem::size_of::<WAVEHDR>() as u32;
        let mut h = HWAVEIN::default();
        // SAFETY: the buffers and their headers live, and do not move, until the device is reset and closed below.
        unsafe {
            if waveInOpen(Some(&mut h), WAVE_MAPPER, &fmt, None, None, CALLBACK_NULL) != 0 {
                let _ = ready.send(false);
                return;
            }
            let mut bufs: Vec<Vec<u8>> = (0..BUFS).map(|_| vec![0u8; CHUNK]).collect();
            let mut hdrs: Vec<WAVEHDR> =
                bufs.iter_mut().map(|b| WAVEHDR { lpData: windows::core::PSTR(b.as_mut_ptr()), dwBufferLength: CHUNK as u32, ..Default::default() }).collect();
            let mut ok = true;
            for x in &mut hdrs {
                ok &= waveInPrepareHeader(h, x, size) == 0 && waveInAddBuffer(h, x, size) == 0;
            }
            ok &= waveInStart(h) == 0;
            let _ = ready.send(ok);
            let mut heard = Instant::now();
            let mut i = 0;
            while ok {
                // (written by the driver)
                let flags = std::ptr::read_volatile(&raw const hdrs[i].dwFlags);
                if flags & WHDR_DONE == 0 {
                    ok = heard.elapsed() < LOST;
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                }
                heard = Instant::now();
                let n = (hdrs[i].dwBytesRecorded as usize).min(CHUNK) & !1;
                ok = take(&bufs[i][..n]) && waveInAddBuffer(h, &mut hdrs[i], size) == 0;
                i = (i + 1) % BUFS;
            }
            waveInReset(h);
            for x in &mut hdrs {
                waveInUnprepareHeader(h, x, size);
            }
            waveInClose(h);
        }
    }
}

/// A made-up voice: a note of 440 Hz, as fast as time goes.
#[cfg(any(test, feature = "test-hook"))]
mod source {
    use super::RATE;
    use std::{
        sync::mpsc::Sender,
        time::{Duration, Instant},
    };

    pub fn run(ready: &Sender<bool>, take: &mut dyn FnMut(&[u8]) -> bool) {
        let there = std::env::var_os("PLUME_CUT_TEST_NO_MIC").is_none();
        let _ = ready.send(there);
        if !there {
            return;
        }
        let (began, mut n) = (Instant::now(), 0u64);
        loop {
            std::thread::sleep(Duration::from_millis(20));
            let due = (began.elapsed().as_secs_f64() * RATE as f64) as u64;
            let wave = |i: u64| ((i as f64 * 440.0 * std::f64::consts::TAU / RATE as f64).sin() * 12_000.0) as i16;
            let pcm: Vec<u8> = (n..due).flat_map(|i| wave(i).to_le_bytes()).collect();
            n = due;
            if !take(&pcm) {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The file is a WAV of the length recorded, playable at every moment, and never written over another.
    #[test]
    fn a_take_is_a_whole_wav_file() {
        let dir = std::env::temp_dir().join(format!("plume-cut-voice-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("voice 1.wav");
        let r = Recorder::start(&file).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1300));
        let size = |b: &[u8]| u32::from_le_bytes([b[40], b[41], b[42], b[43]]) as usize;
        let now = fs::read(&file).unwrap();
        assert!(size(&now) >= RATE as usize * 2 && now.len() >= 44 + size(&now), "the header follows what is written");
        assert!(r.level() > 0.3 && !r.ended());
        let secs = r.finish();
        let b = fs::read(&file).unwrap();
        assert!((1.2..5.0).contains(&secs), "{secs}");
        assert_eq!((&b[..4], &b[8..16], b.len(), size(&b)), (&b"RIFF"[..], &b"WAVEfmt "[..], 44 + (secs * RATE as f64).round() as usize * 2, b.len() - 44));
        assert!(Recorder::start(&file).is_err(), "a file already there is not touched");
        assert_eq!(fs::read(&file).unwrap(), b);
        let _ = fs::remove_dir_all(&dir);
    }
}
