//! The audio engine. Each song decodes on its own thread (Symphonia, pure Rust: MP3, AAC/M4A, FLAC, ALAC, Ogg Vorbis,
//! WAV, AIFF; Windows' decoder for Opus), is resampled once to the rate Windows mixes at (Rubato), and waits in a two-second buffer. The output thread
//! mixes the current song and the next one (crossfade, or gapless), applies the equalizer and the volume, and feeds
//! WASAPI. A song still downloading is read as it arrives (`Growth`).

use crate::{
    eq::{Eq, Limiter},
    viz::Tap,
    wasapi::Output,
};
use rubato::{FftFixedIn, Resampler};
use std::{
    collections::VecDeque,
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};
use symphonia::core::{
    audio::SampleBuffer,
    codecs::DecoderOptions,
    errors::{Error as SymError, SeekErrorKind},
    formats::{FormatOptions, SeekMode, SeekTo},
    io::{MediaSource, MediaSourceStream},
    meta::MetadataOptions,
    probe::Hint,
    units::Time,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};

/// Nothing heard and nothing asked for this long: the output rests until something plays (silence given to the sound
/// card for ever would keep it, and on some PCs Windows itself, awake).
const REST: Duration = Duration::from_secs(5);

/// Seconds decoded ahead of what is heard.
const AHEAD: f64 = 2.0;

// ───────────────────────── a file still downloading ─────────────────────────

/// How far a download is: the reader waits for bytes that are not there yet, until `done` (or `failed`).
#[derive(Default)]
pub struct Growth {
    pub done: AtomicBool,
    pub failed: AtomicBool,
}

struct GrowingFile {
    f: File,
    g: Arc<Growth>,
    stop: Arc<AtomicBool>,
}

impl Read for GrowingFile {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let start = Instant::now();
        loop {
            let n = self.f.read(buf)?;
            if n > 0 || self.g.done.load(Ordering::Acquire) {
                // read once more after `done`: the last bytes may have landed in between
                return if n > 0 { Ok(n) } else { self.f.read(buf) };
            }
            if self.g.failed.load(Ordering::Acquire) || self.stop.load(Ordering::Acquire) {
                return Err(std::io::Error::other("download stopped"));
            }
            if start.elapsed() > Duration::from_secs(60) {
                return Err(std::io::Error::other("download stalled"));
            }
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

impl Seek for GrowingFile {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        if let SeekFrom::End(_) = pos {
            // the end is only known once the download is over
            while !self.g.done.load(Ordering::Acquire) {
                if self.g.failed.load(Ordering::Acquire) || self.stop.load(Ordering::Acquire) {
                    return Err(std::io::Error::other("download stopped"));
                }
                std::thread::sleep(Duration::from_millis(25));
            }
        }
        self.f.seek(pos)
    }
}

impl MediaSource for GrowingFile {
    /// Not while it grows: the MP4 reader then reads it as a stream, up to the first media data, without asking
    /// for its total size (unknown yet).
    fn is_seekable(&self) -> bool {
        self.g.done.load(Ordering::Acquire)
    }
    fn byte_len(&self) -> Option<u64> {
        if self.g.done.load(Ordering::Acquire) { self.f.metadata().ok().map(|m| m.len()) } else { None }
    }
}

// ───────────────────────── one song ─────────────────────────

/// A loudness correction found later than this in a song (seconds heard) waits for the next time it plays.
const LEVEL_LATE: u64 = 8;

#[derive(Clone)]
pub struct Spec {
    /// Who asked for it (the player's queue entry), given back in the notes.
    pub id: u64,
    pub path: PathBuf,
    /// Some: the file is still being written.
    pub growth: Option<Arc<Growth>>,
    /// Loudness correction, in dB.
    pub gain_db: f32,
    pub start_at: f64,
}

struct Inner {
    buf: VecDeque<f32>,
    /// A seek waiting for the decoder (seconds), and the generation of the data in `buf`.
    seek: Option<f64>,
    epoch: u64,
    /// Everything decoded (the end of the song is in `buf`).
    finished: bool,
    error: Option<String>,
    duration: Option<f64>,
}

struct Shared {
    inner: Mutex<Inner>,
    cv: Condvar,
    stop: Arc<AtomicBool>,
}

struct Source {
    id: u64,
    spec: Spec,
    sh: Arc<Shared>,
    /// Stereo frames heard so far, at the output rate (moves on seek).
    pos: u64,
    /// The loudness correction heard now, and the one it glides to.
    gain: f32,
    gain_to: f32,
    /// Frames heard of it, wherever it was started from.
    heard: u64,
    rate: u32,
    /// Played this much faster (a Jam closing a small gap; 1: as it is), and how far between two frames we are.
    speed: f64,
    frac: f64,
}

impl Drop for Source {
    fn drop(&mut self) {
        self.sh.stop.store(true, Ordering::Release);
        self.sh.cv.notify_all();
    }
}

impl Source {
    fn start(spec: Spec, rate: u32) -> Source {
        let sh = Arc::new(Shared {
            inner: Mutex::new(Inner {
                buf: VecDeque::new(),
                seek: (spec.start_at > 0.0).then_some(spec.start_at),
                epoch: 0,
                finished: false,
                error: None,
                duration: None,
            }),
            cv: Condvar::new(),
            stop: Arc::new(AtomicBool::new(false)),
        });
        let s2 = sh.clone();
        let sp = spec.clone();
        std::thread::Builder::new()
            .name("decode".into())
            .spawn(move || {
                if let Err(e) = decode(&sp, rate, &s2) {
                    let mut g = s2.inner.lock().unwrap();
                    g.error = Some(e);
                    g.finished = true;
                }
            })
            .expect("decode thread");
        Source {
            id: spec.id,
            spec: spec.clone(),
            sh,
            pos: (spec.start_at.max(0.0) * rate as f64) as u64,
            gain: 10f32.powf(spec.gain_db / 20.0),
            gain_to: 10f32.powf(spec.gain_db / 20.0),
            heard: 0,
            rate,
            speed: 1.0,
            frac: 0.0,
        }
    }

    /// Another loudness correction (it was not known when the song started): at once before anything is heard, else in
    /// a glide of about a second.
    fn correct(&mut self, db: f32, always: bool) {
        // (in the middle of a song, a change of level would be heard as one)
        if !always && self.heard > LEVEL_LATE * self.rate as u64 {
            return;
        }
        self.spec.gain_db = db;
        self.gain_to = 10f32.powf(db / 20.0);
        if self.heard == 0 {
            self.gain = self.gain_to;
        }
    }

    /// The correction over the next `n` frames: where it is, and how much it moves at each frame.
    fn glide(&mut self, n: usize) -> (f32, f32) {
        let from = self.gain;
        if from != self.gain_to {
            // (as fast for a small step as for a large one: 1 s from full to silence)
            let most = n as f32 / self.rate as f32;
            self.gain += (self.gain_to - self.gain).clamp(-most, most);
        }
        (from, (self.gain - from) / n.max(1) as f32)
    }

    fn seek(&mut self, t: f64) {
        let mut g = self.sh.inner.lock().unwrap();
        g.buf.clear();
        g.seek = Some(t.max(0.0));
        g.epoch += 1;
        g.finished = false;
        self.pos = (t.max(0.0) * self.rate as f64) as u64;
        self.sh.cv.notify_all();
    }

    fn duration(&self) -> Option<f64> {
        self.sh.inner.lock().unwrap().duration
    }

    /// Frames left, if the length is known.
    fn remaining(&self) -> Option<u64> {
        self.duration().map(|d| ((d * self.rate as f64) as u64).saturating_sub(self.pos))
    }

    /// Takes up to `n` stereo frames into `out` (added, multiplied by `k`). Returns the frames taken.
    fn take(&mut self, out: &mut [f32], n: usize, k: f32) -> usize {
        let (level, slope) = self.glide(n);
        let mut g = self.sh.inner.lock().unwrap();
        if g.seek.is_some() {
            return 0;
        }
        if self.speed != 1.0 {
            // a little faster or slower: between the frames (a fraction of a percent, nothing to hear)
            let have = g.buf.len() / 2;
            let mut i = 0;
            while i < n {
                let x = self.frac + i as f64 * self.speed;
                let j = x as usize;
                if j + 1 >= have {
                    break;
                }
                let f = (x - j as f64) as f32;
                let k = k * (level + slope * i as f32);
                for ch in 0..2 {
                    out[i * 2 + ch] += (g.buf[j * 2 + ch] * (1.0 - f) + g.buf[j * 2 + 2 + ch] * f) * k;
                }
                i += 1;
            }
            let x = self.frac + i as f64 * self.speed;
            let used = (x as usize).min(have);
            self.frac = x - used as f64;
            g.buf.drain(..used * 2);
            // the last frame of the song
            if i < n && g.finished {
                g.buf.clear();
            }
            self.pos += used as u64;
            self.heard += used as u64;
            drop(g);
            self.sh.cv.notify_all();
            return i;
        }
        let have = (g.buf.len() / 2).min(n);
        for (i, s) in g.buf.drain(..have * 2).enumerate() {
            out[i] += s * k * (level + slope * (i / 2) as f32);
        }
        self.pos += have as u64;
        self.heard += have as u64;
        drop(g);
        self.sh.cv.notify_all();
        have
    }

    /// Passes over up to `n` frames already decoded, without playing them. Returns the frames passed.
    fn skip(&mut self, n: usize) -> usize {
        let mut g = self.sh.inner.lock().unwrap();
        if g.seek.is_some() {
            return 0;
        }
        let have = (g.buf.len() / 2).min(n);
        g.buf.drain(..have * 2);
        self.pos += have as u64;
        drop(g);
        self.sh.cv.notify_all();
        have
    }

    /// Everything is decoded and heard.
    fn over(&self) -> bool {
        let g = self.sh.inner.lock().unwrap();
        g.finished && g.buf.is_empty() && g.seek.is_none()
    }

    /// Enough is decoded to start without a gap.
    fn ready(&self) -> bool {
        let g = self.sh.inner.lock().unwrap();
        g.seek.is_none() && (g.buf.len() >= self.rate as usize / 5 || g.finished)
    }

    fn error(&self) -> Option<String> {
        self.sh.inner.lock().unwrap().error.clone()
    }
}

type Opened = (Box<dyn symphonia::core::formats::FormatReader>, Box<dyn symphonia::core::codecs::Decoder>, symphonia::core::formats::Track);

/// Opens a file that another program may hold for an instant (an antivirus or a sync tool looking at a file that was
/// just written): Windows' "used by another process" is tried again for two seconds before it counts as a failure,
/// so the song is not skipped for it.
fn open_patiently(path: &std::path::Path, stop: &std::sync::atomic::AtomicBool) -> std::io::Result<File> {
    let mut tries = 0;
    loop {
        match File::open(path) {
            // ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION
            Err(e) if matches!(e.raw_os_error(), Some(32 | 33)) && tries < 40 && !stop.load(Ordering::Acquire) => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            other => return other,
        }
    }
}

/// Opens the song's file (as a stream while it is still downloading).
fn open(spec: &Spec, sh: &Shared) -> Result<Opened, String> {
    let file = open_patiently(&spec.path, &sh.stop).map_err(|e| e.to_string())?;
    let growing = spec.growth.as_ref().is_some_and(|g| !g.done.load(Ordering::Acquire));
    let src: Box<dyn MediaSource> = match (&spec.growth, growing) {
        (Some(g), true) => {
            let mut f = GrowingFile { f: file, g: g.clone(), stop: sh.stop.clone() };
            crate::header::check_start(&mut f)?;
            Box::new(f)
        }
        _ => crate::header::source(file)?,
    };
    let mss = MediaSourceStream::new(src, Default::default());
    let mut hint = Hint::new();
    if let Some(e) = spec.path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(e);
    }
    let probed = symphonia::default::get_probe()
        .format(&hint, mss, &FormatOptions { enable_gapless: true, ..Default::default() }, &MetadataOptions::default())
        .map_err(|e| format!("format: {e}"))?;
    let format = probed.format;
    let track = format.default_track().ok_or("no audio track")?.clone();
    if track.codec_params.sample_rate.is_some_and(|r| !crate::header::good_rate(r)) {
        return Err("damaged file (sample rate)".into());
    }
    let dec = crate::opus::codecs().make(&track.codec_params, &DecoderOptions::default()).map_err(|e| match e {
        SymError::Unsupported(crate::opus::MISSING) => crate::i18n::tr("This PC cannot read Opus songs: Windows' own decoder is missing.").to_string(),
        e => format!("codec: {e}"),
    })?;
    Ok((format, dec, track))
}

/// Frames of each channel given to the resampler at a time.
const CHUNK: usize = 1024;

/// The resampler from a file's rate to the output's (None: same rate, or a rate it refuses).
fn resampler(from: u32, to: u32) -> Option<FftFixedIn<f32>> {
    if from == to {
        return None;
    }
    FftFixedIn::<f32>::new(from as usize, to as usize, CHUNK, 2, 2).ok()
}

/// A sample as it is given on: what is no number is silence, and no float file is louder than this (full scale is 1;
/// some hold 16-bit numbers as they are, 32 768: the limiter deals with them). The others are not touched.
fn sound(x: f32) -> f32 {
    if x.is_finite() { x.clamp(-1e6, 1e6) } else { 0.0 }
}

/// A seek past the last sound of the file: its end, not an error.
fn past_the_end(e: &SymError) -> bool {
    match e {
        SymError::IoError(e) => e.kind() == std::io::ErrorKind::UnexpectedEof,
        SymError::SeekError(k) => matches!(k, SeekErrorKind::OutOfRange),
        _ => false,
    }
}

/// The decoding thread of a song: until the end, or until the song is dropped.
fn decode(spec: &Spec, rate: u32, sh: &Shared) -> Result<(), String> {
    let (mut format, mut dec, track) = open(spec, sh)?;
    let mut streaming = spec.growth.as_ref().is_some_and(|g| !g.done.load(Ordering::Acquire));
    let in_rate = track.codec_params.sample_rate.unwrap_or(44_100);
    // (Opus: frames before the sound, and what its decoder needs to hear before a place to be right there)
    let lead = crate::opus::lead(&track.codec_params);
    let settle = if lead > 0 { 0.08 } else { 0.0 };
    if let Some(n) = track.codec_params.n_frames {
        sh.inner.lock().unwrap().duration = Some(n.saturating_sub(lead) as f64 / in_rate as f64);
    }
    // a stream that does not say its length at its start (an MP3 without its Xing tag): read off the whole file once
    // it is all there
    let mut unknown = streaming && track.codec_params.n_frames.is_none();
    let mut rs = resampler(in_rate, rate);
    let mut pending: [Vec<f32>; 2] = [Vec::new(), Vec::new()];
    let mut sbuf: Option<SampleBuffer<f32>> = None;
    let mut epoch = 0u64;
    // frames decoded before the place asked by a seek (a packet starts where it starts)
    let mut early = lead;
    // the resampler: frames given to it, frames had from it, and its first ones, which come before the sound
    let (mut fed, mut had) = (0u64, 0u64);
    let mut before = rs.as_ref().map_or(0, |r| r.output_delay());
    let max = (AHEAD * rate as f64) as usize * 2;
    loop {
        // wait while the buffer is full (or the song is over), unless a seek comes
        {
            let mut g = sh.inner.lock().unwrap();
            loop {
                if sh.stop.load(Ordering::Acquire) {
                    return Ok(());
                }
                if g.seek.is_some() || (!g.finished && g.buf.len() < max) {
                    break;
                }
                g = sh.cv.wait_timeout(g, Duration::from_millis(200)).unwrap().0;
            }
            if let Some(t) = g.seek.take() {
                epoch = g.epoch;
                drop(g);
                // a song still downloading cannot jump ahead: wait for the end of the download, then open it again
                if streaming {
                    if let Some(g) = &spec.growth {
                        while !g.done.load(Ordering::Acquire) {
                            if g.failed.load(Ordering::Acquire) {
                                return Err("download failed".into());
                            }
                            if sh.stop.load(Ordering::Acquire) {
                                return Ok(());
                            }
                            std::thread::sleep(Duration::from_millis(50));
                        }
                    }
                    let (f2, d2, _) = open(spec, sh)?;
                    format = f2;
                    dec = d2;
                    streaming = false;
                }
                let t = t + lead as f64 / in_rate as f64;
                let from = (t - settle).max(0.0);
                let to = SeekTo::Time { time: Time::from(from), track_id: Some(track.id) };
                let sought = format.seek(SeekMode::Accurate, to);
                let ended = sought.as_ref().is_err_and(past_the_end);
                early = match sought {
                    Ok(s) => {
                        let ts = s.required_ts.saturating_sub(s.actual_ts);
                        let secs = track.codec_params.time_base.map(|b| b.calc_time(ts)).map(|t| t.seconds as f64 + t.frac).unwrap_or(0.0);
                        ((secs + t - from) * in_rate as f64).round() as u64
                    }
                    Err(_) => 0,
                };
                dec.reset();
                pending[0].clear();
                pending[1].clear();
                if let Some(r) = rs.as_mut() {
                    r.reset();
                    before = r.output_delay();
                }
                (fed, had) = (0, 0);
                // (the bar dragged to the very end: the reader is still where it was, nothing more is read from there)
                if ended {
                    let mut g = sh.inner.lock().unwrap();
                    if g.epoch == epoch {
                        g.finished = true;
                    }
                    continue;
                }
            }
        }
        if unknown && spec.growth.as_ref().is_some_and(|g| g.done.load(Ordering::Acquire)) {
            unknown = false;
            if let Ok((_, _, whole)) = open(spec, sh)
                && let Some(n) = whole.codec_params.n_frames
            {
                sh.inner.lock().unwrap().duration = Some(n.saturating_sub(lead) as f64 / whole.codec_params.sample_rate.unwrap_or(in_rate) as f64);
            }
        }
        let packet = match format.next_packet() {
            Ok(p) => p,
            Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                // the end: what is left in the resampler, to the last frame, then the song is finished
                if let Some(r) = rs.as_mut() {
                    let all = (fed as f64 * rate as f64 / in_rate as f64).round() as u64;
                    for _ in 0..8 {
                        if had >= all {
                            break;
                        }
                        let Ok(out) = r.process_partial((!pending[0].is_empty()).then_some(&pending[..]), None) else { break };
                        pending[0].clear();
                        pending[1].clear();
                        let from = before.min(out[0].len());
                        before -= from;
                        let to = out[0].len().min(from + (all - had) as usize);
                        had += (to - from) as u64;
                        push(sh, epoch, &out, from..to);
                    }
                }
                let mut g = sh.inner.lock().unwrap();
                if g.epoch == epoch {
                    g.finished = true;
                }
                continue;
            }
            Err(SymError::ResetRequired) => {
                dec.reset();
                continue;
            }
            Err(e) => {
                if sh.stop.load(Ordering::Acquire) {
                    return Ok(());
                }
                return Err(format!("read: {e}"));
            }
        };
        if packet.track_id() != track.id {
            continue;
        }
        let decoded = match dec.decode(&packet) {
            Ok(d) => d,
            Err(SymError::DecodeError(_)) => continue, // a damaged frame: skip it
            Err(e) => return Err(format!("decode: {e}")),
        };
        let spec_ = *decoded.spec();
        // (a decoder may give the last of its sound with nothing in it)
        let frames = if spec_.channels.count() > 0 { decoded.frames() } else { 0 };
        if frames == 0 {
            continue;
        }
        if sbuf.as_ref().is_none_or(|b| b.capacity() < frames * spec_.channels.count()) {
            sbuf = Some(SampleBuffer::new(decoded.capacity() as u64, spec_));
        }
        let sb = sbuf.as_mut().unwrap();
        sb.copy_interleaved_ref(decoded);
        let ch = spec_.channels.count().max(1);
        let s = sb.samples();
        // to stereo (mono doubled, more channels: the first two)
        let first = early.min(frames as u64) as usize;
        early -= first as u64;
        for f in first..frames {
            let l = sound(s[f * ch]);
            let r = if ch > 1 { sound(s[f * ch + 1]) } else { l };
            pending[0].push(l);
            pending[1].push(r);
        }
        fed += (frames - first) as u64;
        match rs.as_mut() {
            None => {
                let out = [std::mem::take(&mut pending[0]), std::mem::take(&mut pending[1])];
                push(sh, epoch, &out, 0..out[0].len());
            }
            Some(r) => {
                while pending[0].len() >= CHUNK {
                    let chunk = [pending[0][..CHUNK].to_vec(), pending[1][..CHUNK].to_vec()];
                    pending[0].drain(..CHUNK);
                    pending[1].drain(..CHUNK);
                    if let Ok(out) = r.process(&chunk, None) {
                        let from = before.min(out[0].len());
                        before -= from;
                        had += (out[0].len() - from) as u64;
                        push(sh, epoch, &out, from..out[0].len());
                    }
                }
            }
        }
    }
}

/// Adds these frames of planar stereo to the buffer, unless a seek made them stale.
fn push(sh: &Shared, epoch: u64, planar: &[Vec<f32>], frames: std::ops::Range<usize>) {
    let mut g = sh.inner.lock().unwrap();
    if g.epoch != epoch || g.seek.is_some() {
        return;
    }
    g.buf.reserve(frames.len() * 2);
    for (l, r) in planar[0][frames.clone()].iter().zip(&planar[1][frames]) {
        g.buf.push_back(*l);
        g.buf.push_back(*r);
    }
}

// ───────────────────────── the engine ─────────────────────────

pub enum Cmd {
    /// Play this song now (the current one stops).
    Load(Spec, bool),
    /// The song after the current one, prepared ahead (gapless, crossfade). None: nothing after.
    Next(Option<Spec>),
    /// Nothing plays any more (the song ended just before its next one came): the next one now.
    TakeNext,
    Play,
    Pause,
    Seek(f64),
    /// What is heard at that moment is this place of the song (silent until then; when the moment is past, as if it
    /// had started then). For a Jam: everybody at the same moment.
    PlayAt(f64, Instant),
    /// A little faster or slower (0.98 to 1.02; 1: as it is).
    Speed(f64),
    Volume(f32),
    /// The loudness correction of this song (the current or the next one), in dB. Not `always`: only while it has
    /// hardly been heard (`LEVEL_LATE`), else it waits for the next time.
    Gain {
        id: u64,
        db: f32,
        always: bool,
    },
    /// The equalizer's sliders (it glides to them).
    Eq(crate::eq::Params),
    Crossfade(f32),
    /// Silence between two songs that follow each other (seconds; 0: gapless, the next song starts on the very next
    /// sample). A crossfade wins over it: songs that cross-fade overlap, nothing is added between them.
    Gap(f32),
    /// Where the sound goes: an output's endpoint id ("Play on"), None: Windows' default output (and its changes).
    Output(Option<String>),
}

#[derive(Clone, Debug, Default)]
pub struct Status {
    pub id: Option<u64>,
    pub pos: f64,
    /// When `pos` was heard.
    pub at: Option<Instant>,
    pub dur: f64,
    pub playing: bool,
    pub buffering: bool,
    pub rate: u32,
    /// Peak of the last output block (for a small level meter), 0..1.
    pub level: f32,
    /// The output is open (false: none can be, tried again every second).
    pub device_ok: bool,
    /// Times the sound card ran out of sound while a song played (0: no glitch).
    pub underruns: u64,
    /// The output rests: nothing was heard for a while.
    pub resting: bool,
    /// The loudness correction the current song goes to, in dB.
    pub gain_db: f32,
    /// A crossfade being heard (None: none).
    pub fade: Option<Fade>,
    /// The output the sound goes to (its endpoint id; a pretended one in tests), and whether it is Windows' default
    /// followed ("Like Windows").
    pub output: Option<String>,
    pub following: bool,
}

/// A crossfade as it is heard: the song going, the one coming, how far the mix is (0: only the first, 1: only the
/// second, as the sound mixes them), its length (seconds), and where the coming song is heard (seconds).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Fade {
    pub from: u64,
    pub to: u64,
    pub t: f32,
    pub secs: f32,
    pub to_pos: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Note {
    /// This song is now heard (after a Load, or the next one taking over).
    Started(u64),
    /// The next song starts under the end of this one (a crossfade): it takes over (`Started`) when this one ends.
    Crossing(u64),
    /// This song played to its end.
    Ended(u64),
    /// Enough of it is decoded to start at once (after a Load).
    Ready(u64),
    Failed(u64, String),
    /// The output chosen in "Play on" is not there any more (its id): the sound went back to Windows' default output.
    OutputLost(String),
}

pub struct Engine {
    tx: Sender<Cmd>,
    pub status: Arc<Mutex<Status>>,
    /// What the visualizer hears.
    pub tap: Arc<Tap>,
}

impl Engine {
    pub fn start(notes: impl Fn(Note) + Send + 'static) -> Engine {
        let (tx, rx) = mpsc::channel();
        let status = Arc::new(Mutex::new(Status::default()));
        let st = status.clone();
        let tap = Arc::new(Tap::new());
        let t2 = tap.clone();
        std::thread::Builder::new().name("audio".into()).spawn(move || run(rx, st, &t2, notes)).expect("audio thread");
        Engine { tx, status, tap }
    }

    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }
}

/// The song that takes the place of one that ended by itself: the one prepared, else the one asked that did not start to
/// decode yet (a song that ends before the length its file announces).
fn follower(next: &mut Option<Source>, asked: &mut Option<Spec>, rate: u32) -> Option<Source> {
    let spec = asked.take();
    next.take().or_else(|| spec.map(|s| Source::start(s, rate)))
}

/// Tests never make a sound, whatever the volume.
fn muted() -> bool {
    cfg!(feature = "test-hook") && std::env::var_os("PLUME_MUSIC_TEST_PORT").is_some()
}

fn run(rx: Receiver<Cmd>, status: Arc<Mutex<Status>>, tap: &Tap, notes: impl Fn(Note)) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut out: Option<Output> = None;
    let mut retry = Instant::now();
    let mut cur: Option<Source> = None;
    let mut next: Option<Source> = None;
    let mut next_spec: Option<Spec> = None;
    let mut playing = false;
    let mut volume = 0.8f32;
    let mut gain = 0.0f32; // smoothed (no clicks on pause, play, seek)
    let mut eq = Eq::new(48_000);
    let mut lim = Limiter::new(48_000);
    let mut xfade = 0.0f32;
    // gapless off: the silence put between two songs (seconds), and the frames of it still to be heard before the
    // current song (it just took over)
    let mut gap = 0.0f32;
    let mut hold = 0u64;
    let mut mix: Vec<f32> = Vec::new();
    let mut rate = 48_000u32;
    let mut last_status = Instant::now();
    let mut failed_reported: Option<u64> = None;
    let muted = muted();
    let mut underruns = 0u64;
    let mut start: Option<Instant> = None; // PlayAt: the moment to wait for (or to catch up with)
    let mut speed = 1.0f64;
    let mut ready_reported: Option<u64> = None;
    // the crossfade mixed last (going, coming), and the coming song told; after the hand-over, the rest of the
    // crossfade still to be heard: (going, coming, where the coming song was when the going one ended, its length)
    let mut mixing: Option<(u64, u64)> = None;
    let mut told: Option<u64> = None;
    let mut tail: Option<(u64, u64, u64, u64)> = None;
    // "Play on": the output chosen (None: Windows' default), the one playing, when they were last compared
    let mut want: Option<String> = None;
    let mut opened: Option<String> = None;
    let mut looked = Instant::now();
    // since when nothing is heard, and whether the output rests; a command that came while one was waited for
    let mut quiet: Option<Instant> = None;
    let mut resting = false;
    let mut came: Option<Cmd> = None;
    loop {
        // commands
        loop {
            let c = match came.take().map_or_else(|| rx.try_recv(), Ok) {
                Ok(c) => c,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => return,
            };
            match c {
                Cmd::Load(spec, play) => {
                    let id = spec.id;
                    // the song prepared as "next" is this one: keep its decoding
                    cur = match next.take() {
                        Some(n) if n.id == id && spec.start_at == 0.0 => Some(n),
                        _ => Some(Source::start(spec, rate)),
                    };
                    next_spec = None;
                    playing = play;
                    start = None;
                    hold = 0;
                    gain = 0.0;
                    failed_reported = None;
                    ready_reported = None;
                    (mixing, tail) = (None, None);
                    // (it is about to be played: the output is made ready)
                    quiet = None;
                    notes(Note::Started(id));
                }
                Cmd::Next(spec) => {
                    if next_spec.as_ref().map(|s| s.id) != spec.as_ref().map(|s| s.id) {
                        next = None;
                        next_spec = spec;
                    }
                }
                Cmd::TakeNext => {
                    if cur.is_none()
                        && let Some(nx) = follower(&mut next, &mut next_spec, rate)
                    {
                        notes(Note::Started(nx.id));
                        cur = Some(nx);
                        (playing, start, hold, gain) = (true, None, 0, 0.0);
                    }
                }
                Cmd::Play => {
                    playing = cur.is_some();
                    start = None;
                }
                Cmd::Pause => {
                    playing = false;
                    start = None;
                }
                Cmd::PlayAt(pos, at) => {
                    if let Some(c) = cur.as_mut() {
                        let want = (pos.max(0.0) * rate as f64) as u64;
                        if c.pos.abs_diff(want) > rate as u64 / 1000 {
                            c.seek(pos);
                        }
                        c.frac = 0.0;
                        start = Some(at);
                        playing = true;
                        hold = 0;
                        gain = 0.0;
                    }
                }
                Cmd::Speed(s) => speed = s.clamp(0.98, 1.02),
                Cmd::Seek(t) => {
                    if let Some(c) = cur.as_mut() {
                        c.seek(t);
                        gain = 0.0;
                        // a seek during a crossfade: no crossfade any more; the next song starts again from its
                        // beginning when the end comes back (and the window is told again then)
                        if mixing.is_some_and(|(a, _)| a == c.id) {
                            (mixing, told, next) = (None, None, None);
                        }
                    }
                    // (a seek during the pause before a song: into the song at once)
                    hold = 0;
                    tail = None;
                }
                Cmd::Volume(v) => volume = v.clamp(0.0, 1.0),
                Cmd::Gain { id, db, always } => {
                    [&mut cur, &mut next].into_iter().flatten().filter(|s| s.id == id).for_each(|s| s.correct(db, always));
                    next_spec.iter_mut().filter(|s| s.id == id).for_each(|s| s.gain_db = db);
                }
                Cmd::Eq(p) => eq.set(p),
                Cmd::Crossfade(s) => xfade = s.clamp(0.0, 12.0),
                Cmd::Gap(s) => {
                    gap = s.clamp(0.0, 10.0);
                    // (gapless again during a pause: the song now)
                    if gap == 0.0 {
                        hold = 0;
                    }
                }
                Cmd::Output(id) => {
                    if id != want || out.is_none() {
                        want = id;
                        // opened again below, on the same way as after a lost device
                        out = None;
                        retry = Instant::now();
                    }
                }
            }
        }
        if let Some(c) = cur.as_mut() {
            c.speed = speed;
            if ready_reported != Some(c.id) && c.ready() && c.error().is_none() {
                ready_reported = Some(c.id);
                notes(Note::Ready(c.id));
            }
        }
        // the output (again after a device change)
        if out.is_none() && retry <= Instant::now() {
            // the chosen output when it is there; otherwise Windows' default one (and the loss is told once)
            let target = match crate::devices::choose(want.as_deref(), &crate::devices::is_active) {
                crate::devices::Choice::Device(id) => Some(id),
                crate::devices::Choice::Default { lost } => {
                    if let Some(id) = lost {
                        want = None;
                        notes(Note::OutputLost(id));
                    }
                    None
                }
            };
            let there = if crate::devices::none_left() { Err(windows::core::Error::empty()) } else { Ok(()) };
            match there.and_then(|_| Output::open(crate::devices::real_id(target.as_deref()).as_deref())).and_then(|(o, id)| o.start().map(|_| (o, id))) {
                Ok((o, real)) => {
                    // (pretended outputs: the one asked, or the pretended default)
                    opened = if crate::devices::pretended() { target.or_else(crate::devices::default_id) } else { Some(real) };
                    looked = Instant::now();
                    if o.rate != rate {
                        // songs already decoding were resampled for the old rate: start them again where they are
                        hold = hold * o.rate as u64 / rate.max(1) as u64;
                        rate = o.rate;
                        cur = cur.take().map(|c| {
                            let mut s = c.spec.clone();
                            s.start_at = c.pos as f64 / c.rate as f64;
                            Source::start(s, rate)
                        });
                        next = None;
                    }
                    eq.set_rate(rate);
                    lim = Limiter::new(rate);
                    out = Some(o);
                    (quiet, resting) = (None, false);
                    status.lock().unwrap().device_ok = true;
                }
                Err(_) => {
                    status.lock().unwrap().device_ok = false;
                    retry = Instant::now() + Duration::from_secs(1);
                }
            }
        }
        // the next song starts decoding once the current one is well under way
        if next.is_none()
            && let Some(spec) = next_spec.clone()
            && cur.as_ref().is_none_or(|c| c.remaining().is_none_or(|r| r < (rate as u64) * (xfade as u64 + 25)))
        {
            next = Some(Source::start(spec, rate));
        }
        // once a second: the chosen output still there, Windows' default still the one playing ("Like Windows")
        if out.is_some() && looked.elapsed() > Duration::from_secs(1) {
            looked = Instant::now();
            let want_active = want.as_deref().is_some_and(crate::devices::is_active);
            let default_now = if want.is_none() { crate::devices::default_id() } else { None };
            if crate::devices::must_reopen(want.as_deref(), opened.as_deref(), default_now.as_deref(), want_active) {
                out = None;
                continue;
            }
        }
        // nothing to play for a while: the output rests; it runs again as soon as something is to be heard
        let sounds = playing || cur.is_some() && gain > 0.0;
        quiet = if sounds { None } else { quiet.or_else(|| Some(Instant::now())) };
        let rest = quiet.is_some_and(|t| t.elapsed() > REST);
        if let Some(o) = out.as_ref().filter(|_| rest != resting) {
            let done = if rest { o.stop() } else { o.start() };
            if done.is_err() {
                out = None;
                retry = Instant::now();
                continue;
            }
            resting = rest;
        }
        let mut ended: Vec<Note> = Vec::new();
        let mut level = 0.0f32;
        let mut buffering = false;
        let full = out.as_ref().map_or(0, |o| o.frames()) as usize;
        let was_on = gain > 0.0 || playing && cur.as_ref().is_some_and(|c| c.pos > rate as u64 / 2);
        let mut fill = |buf: &mut [f32]| {
            let n = buf.len() / 2;
            if n >= full && was_on {
                underruns += 1;
            }
            mix.clear();
            mix.resize(buf.len(), 0.0);
            let target = if playing { volume * volume } else { 0.0 };
            let mut heard = tap.writer(rate);
            // the frame of this block where a start asked for a moment begins (0: already playing)
            let mut from = 0;
            if let (Some(at), Some(c)) = (start, cur.as_mut()) {
                // the block is heard after what Windows still holds
                let when = Instant::now() + Duration::from_secs_f64((full - n.min(full)) as f64 / rate as f64);
                let wait = (at.saturating_duration_since(when).as_secs_f64() * rate as f64) as usize;
                if wait >= n {
                    from = n;
                } else if !c.ready() {
                    from = n;
                    buffering = true;
                } else {
                    // late: what should have been heard meanwhile is passed over
                    let late = (when.saturating_duration_since(at).as_secs_f64() * rate as f64) as usize;
                    c.skip(late);
                    from = wait;
                    start = None;
                }
            }
            // gapless off: the pause before the song that just took over (it does not run out while paused)
            if from == 0 && hold > 0 && cur.is_some() {
                if playing {
                    from = (hold as usize).min(n);
                    hold -= from as u64;
                } else {
                    from = n;
                }
            }
            // (no pause between songs that cross-fade: they overlap)
            let pausing = gap > 0.0 && (xfade * rate as f32) as u64 == 0;
            if let Some(c) = cur.as_mut() {
                if from > 0 {
                    if from < n && c.take(&mut mix[from * 2..], n - from, 1.0) < n - from {
                        buffering = true;
                    }
                } else if playing || gain > 0.0005 {
                    // crossfade: the end of this song under the start of the next
                    let xf = (xfade * rate as f32) as u64;
                    let fading = xf > 0 && next.as_ref().is_some_and(|nx| nx.ready()) && c.remaining().is_some_and(|r| r <= xf);
                    if fading {
                        let r = c.remaining().unwrap_or(0) as f32;
                        let t = (1.0 - r / xf as f32).clamp(0.0, 1.0);
                        let k_out = (t * std::f32::consts::FRAC_PI_2).cos();
                        let k_in = (t * std::f32::consts::FRAC_PI_2).sin();
                        c.take(&mut mix, n, k_out);
                        if let Some(nx) = next.as_mut() {
                            nx.take(&mut mix, n, k_in);
                            // (the window is told at once: the picture and the words follow the sound)
                            mixing = Some((c.id, nx.id));
                            if told != Some(nx.id) {
                                told = Some(nx.id);
                                ended.push(Note::Crossing(nx.id));
                            }
                        }
                    } else {
                        let got = c.take(&mut mix, n, 1.0);
                        if got < n {
                            if c.over() {
                                // gapless: the next song goes on in the same block (else after its pause, below)
                                if !pausing && let Some(nx) = next.as_mut().filter(|nx| nx.ready()) {
                                    let rest = &mut mix[got * 2..];
                                    nx.take(rest, n - got, 1.0);
                                }
                            } else if playing {
                                buffering = true;
                            }
                        }
                    }
                }
                // smoothed gain, equalizer, limiter
                let step = 1.0 / (0.012 * rate as f32);
                let eq_on = eq.active();
                if eq_on {
                    eq.block(n);
                }
                for i in 0..n {
                    let target = if i < from { 0.0 } else { target };
                    gain += (target - gain).clamp(-step, step);
                    let (mut l, mut r) = (mix[i * 2], mix[i * 2 + 1]);
                    if eq_on {
                        (l, r) = eq.frame(l, r);
                    }
                    let mono = l + r;
                    let (l, r) = lim.frame(l * gain, r * gain);
                    level = level.max(l.abs()).max(r.abs());
                    buf[i * 2] = if muted { 0.0 } else { l };
                    buf[i * 2 + 1] = if muted { 0.0 } else { r };
                    // the visualizer: after the equalizer, before the volume (a low volume moves it as much)
                    if let Some(w) = heard.as_mut() {
                        w.push(mono * 0.5);
                    }
                }
            } else {
                buf.fill(0.0);
                if let Some(w) = heard.as_mut() {
                    for _ in 0..n {
                        w.push(0.0);
                    }
                }
            }
            // the current song is over: the next one takes its place (it already played if crossfading)
            let over = cur.as_ref().is_some_and(|c| c.over());
            if over {
                let done = cur.take().map(|c| (c.id, c.error()));
                let old = done.as_ref().map(|d| d.0);
                // a song that breaks off is told once, and nothing follows it by itself: whoever asked for it decides
                // (the network may be cut: the same song again when it is back)
                let broke = done.as_ref().is_some_and(|d| d.1.is_some());
                match done {
                    Some((id, Some(e))) => {
                        if failed_reported != Some(id) {
                            failed_reported = Some(id);
                            ended.push(Note::Failed(id, e));
                        }
                    }
                    Some((id, None)) => ended.push(Note::Ended(id)),
                    None => {}
                }
                if let Some(nx) = if broke { None } else { follower(&mut next, &mut next_spec, rate) } {
                    // after a crossfade, its last part is still on its way to the ears
                    tail = match mixing.take() {
                        Some((a, b)) if old == Some(a) && b == nx.id => Some((a, b, nx.pos, (xfade * rate as f32) as u64)),
                        _ => None,
                    };
                    // gapless off: silence first (the song is told now, it is heard after it)
                    if pausing && tail.is_none() && nx.pos == 0 {
                        hold = (gap as f64 * rate as f64) as u64;
                    }
                    ended.push(Note::Started(nx.id));
                    cur = Some(nx);
                } else {
                    playing = false;
                    start = None;
                }
            }
        };
        let fed = match &out {
            Some(_) if crate::devices::none_left() => Err(windows::core::Error::empty()),
            Some(o) if !resting => o.feed(100, &mut fill),
            _ => {
                // no output, or nothing to play: the next command is waited for (a moment only while a song gets ready)
                let soon = out.is_none() || cur.as_ref().is_some_and(|c| ready_reported != Some(c.id) && c.error().is_none());
                came = rx.recv_timeout(Duration::from_millis(if soon { 50 } else { 1000 })).ok();
                // (what the visualizer shows meanwhile: nothing is heard)
                if out.is_none()
                    && let Some(mut w) = tap.writer(rate)
                {
                    (0..rate / 20).for_each(|_| w.push(0.0));
                }
                Ok(())
            }
        };
        // (without an output, the song waits at its place)
        buffering |= out.is_none() && playing;
        if fed.is_err() {
            out = None;
            retry = Instant::now() + Duration::from_millis(300);
            continue;
        }
        for n in ended {
            notes(n);
        }
        if let Some(c) = &cur
            && let Some(e) = c.error()
            && failed_reported != Some(c.id)
        {
            failed_reported = Some(c.id);
            notes(Note::Failed(c.id, e));
        }
        if last_status.elapsed() > Duration::from_millis(30) {
            last_status = Instant::now();
            let queued = out.as_ref().map(|o| o.queued()).unwrap_or(0) as u64;
            let mut s = status.lock().unwrap();
            s.id = cur.as_ref().map(|c| c.id);
            s.pos = cur.as_ref().map(|c| c.pos.saturating_sub(queued) as f64 / rate as f64).unwrap_or(0.0);
            s.at = Some(Instant::now());
            s.dur = cur.as_ref().and_then(|c| c.duration()).unwrap_or(0.0);
            s.playing = playing && cur.is_some();
            s.buffering = buffering;
            s.rate = rate;
            s.level = s.level * 0.7 + level * 0.3;
            s.underruns = underruns;
            s.resting = resting;
            s.gain_db = cur.as_ref().map_or(0.0, |c| c.spec.gain_db);
            s.output = opened.clone();
            s.following = want.is_none();
            // the crossfade as heard: what Windows still holds was mixed earlier
            let xf = (xfade * rate as f32) as u64;
            let heard = |frames: u64| frames as f64 / rate as f64;
            s.fade = match (&cur, &next) {
                (Some(c), Some(nx)) if xf > 0 && mixing == Some((c.id, nx.id)) => c.remaining().map(|r| Fade {
                    from: c.id,
                    to: nx.id,
                    t: (1.0 - (r + queued) as f32 / xf as f32).clamp(-1.0, 1.0),
                    secs: xfade,
                    to_pos: heard(nx.pos.saturating_sub(queued)),
                }),
                _ => None,
            };
            if let (Some((from, to, end, len)), Some(c)) = (tail, &cur) {
                let at = c.pos.saturating_sub(queued);
                if c.id == to && at < end && len > 0 {
                    s.fade =
                        Some(Fade { from, to, t: (1.0 - (end - at) as f32 / len as f32).clamp(0.0, 1.0), secs: len as f32 / rate as f32, to_pos: heard(at) });
                } else {
                    tail = None;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_a_generated_wav() {
        // one second of a 440 Hz tone at 44.1 kHz, resampled to 48 kHz
        let dir = std::env::temp_dir().join("plume-music-test");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("tone.wav");
        let (rate, n) = (44_100u32, 44_100usize);
        let mut w = Vec::new();
        let data_len = (n * 4) as u32;
        w.extend_from_slice(b"RIFF");
        w.extend_from_slice(&(36 + data_len).to_le_bytes());
        w.extend_from_slice(b"WAVEfmt ");
        w.extend_from_slice(&16u32.to_le_bytes());
        w.extend_from_slice(&1u16.to_le_bytes());
        w.extend_from_slice(&2u16.to_le_bytes());
        w.extend_from_slice(&rate.to_le_bytes());
        w.extend_from_slice(&(rate * 4).to_le_bytes());
        w.extend_from_slice(&4u16.to_le_bytes());
        w.extend_from_slice(&16u16.to_le_bytes());
        w.extend_from_slice(b"data");
        w.extend_from_slice(&data_len.to_le_bytes());
        for i in 0..n {
            let s = ((i as f32 * 440.0 * 2.0 * std::f32::consts::PI / rate as f32).sin() * 12000.0) as i16;
            w.extend_from_slice(&s.to_le_bytes());
            w.extend_from_slice(&s.to_le_bytes());
        }
        std::fs::write(&path, w).unwrap();
        let mut src = Source::start(Spec { id: 1, path, growth: None, gain_db: 0.0, start_at: 0.0 }, 48_000);
        let mut out = vec![0f32; 96_000];
        let mut got = 0;
        let t = Instant::now();
        while got < 47_000 && t.elapsed() < Duration::from_secs(5) {
            got += src.take(&mut out[got * 2..], 48_000 - got, 1.0);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(got >= 47_000, "{got} {:?}", src.error());
        assert!((src.duration().unwrap() - 1.0).abs() < 0.01);
        let peak = out.iter().fold(0f32, |m, x| m.max(x.abs()));
        assert!(peak > 0.3 && peak < 0.4, "{peak}");
    }

    /// Plays a source to its end without any sound card: the frames got, and its error.
    fn drain(src: &mut Source) -> (usize, Option<String>) {
        let (mut out, mut got, t) = (vec![0f32; 9600], 0, Instant::now());
        while !src.over() && t.elapsed() < Duration::from_secs(20) {
            let n = src.take(&mut out, 4800, 1.0);
            got += n;
            if n == 0 {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        (got, src.error())
    }

    fn file(name: &str, bytes: &[u8]) -> PathBuf {
        let dir = std::env::temp_dir().join("plume-next").join("music").join("audio");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }

    fn spec(id: u64, path: PathBuf) -> Spec {
        Spec { id, path, growth: None, gain_db: 0.0, start_at: 0.0 }
    }

    /// A song whose header announces a minute more than the file holds ends while the next one was only asked (it
    /// starts to decode 25 seconds before the announced end): the next one plays all the same.
    #[test]
    fn a_song_shorter_than_it_says_is_followed() {
        let mut w = crate::header::tests::wav(48_000, 2, 4, 24_000);
        let claims = 24_000u32 * 4 + 60 * 48_000 * 4;
        w[40..44].copy_from_slice(&claims.to_le_bytes());
        w[4..8].copy_from_slice(&(claims + 36).to_le_bytes());
        let mut a = Source::start(spec(1, file("short.wav", &w)), 48_000);
        let (got, error) = drain(&mut a);
        assert!(got > 20_000 && error.is_none(), "{got} {error:?}");
        assert!(a.remaining().unwrap() > 48_000 * 25, "the announced length is far away");
        let b = file("next.wav", &crate::header::tests::wav(48_000, 2, 4, 4800));
        let (mut next, mut asked) = (None, Some(spec(2, b)));
        let nx = follower(&mut next, &mut asked, 48_000).expect("the next song");
        assert!(nx.id == 2 && asked.is_none());
        assert!(follower(&mut next, &mut asked, 48_000).is_none(), "once");
    }

    #[test]
    fn a_damaged_header_is_an_error_not_a_crash() {
        for (name, b) in [
            ("rate0.wav", crate::header::tests::wav(0, 2, 4, 100)),
            ("rate0.aiff", crate::header::tests::aiff([0; 10], 2, &[0; 200])),
            ("huge.wav", crate::header::tests::wav(u32::MAX, 2, 4, 100)),
            ("empty.aiff", Vec::new()),
        ] {
            let p = file(name, &b);
            let (_, error) = drain(&mut Source::start(spec(1, p.clone()), 48_000));
            assert!(error.is_some(), "{name}");
            // and the reader of tags takes it too
            let _ = crate::library::read_file(&p);
        }
    }

    /// How much of a 440 Hz tone (`sin` from the first frame of the song) is in these frames of the left channel, which
    /// start at frame `at` of the song: (what follows it, what is a quarter late).
    fn tone(x: &[f32], at: usize) -> (f32, f32) {
        let (mut a, mut b) = (0f64, 0f64);
        for (i, v) in x.iter().enumerate() {
            let w = std::f64::consts::TAU * 440.0 * (at + i) as f64 / 48_000.0;
            a += *v as f64 * w.sin();
            b += *v as f64 * w.cos();
        }
        let n = x.len() as f64 / 2.0;
        ((a / n) as f32, (b / n) as f32)
    }

    /// The left channel of a song from this place, to its end; and its length.
    fn heard(path: &std::path::Path, start_at: f64) -> (Vec<f32>, f64) {
        let mut src = Source::start(Spec { start_at, ..spec(1, path.to_path_buf()) }, 48_000);
        let (mut all, mut out, t) = (Vec::new(), vec![0f32; 960], Instant::now());
        while !src.over() && t.elapsed() < Duration::from_secs(20) {
            // (a song is added to what is there)
            out.fill(0.0);
            let n = src.take(&mut out, 480, 1.0);
            all.extend(out[..n * 2].iter().step_by(2));
            if n == 0 {
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        assert_eq!(src.error(), None);
        (all, src.duration().unwrap())
    }

    /// A song of a 440 Hz tone, from its start and after a jump: every frame of it, none more, at its exact place.
    fn plays_in_time(path: &std::path::Path, seconds: f64, loud: f32) {
        let (x, dur) = heard(path, 0.0);
        let frames = (seconds * 48_000.0) as usize;
        let (a, b) = tone(&x[2400..x.len() - 2400], 2400);
        println!("{path:?}: {} frames, {dur} s, tone {a} {b}, starts {:?}", x.len(), &x[..4]);
        assert!(x.len().abs_diff(frames) <= 2 && (dur - seconds).abs() < 0.001, "{} {dur}", x.len());
        assert!((a - loud).abs() < 0.02 && b.abs() < 0.03, "in its place: {a} {b}");
        let (x, _) = heard(path, seconds / 2.0);
        let (a, b) = tone(&x[2400..x.len() - 2400], frames / 2 + 2400);
        println!("  after a jump: {} frames, tone {a} {b}", x.len());
        assert!(x.len().abs_diff(frames / 2) <= 2, "{}", x.len());
        assert!((a - loud).abs() < 0.02 && b.abs() < 0.03, "after a jump: {a} {b}");
    }

    /// A header that says what cannot be: the song is refused with a message, like any other unreadable one.
    #[test]
    fn a_broken_header_is_only_a_message() {
        for (i, (what, ext, bytes)) in crate::header::tests::broken().into_iter().enumerate() {
            let mut s = Source::start(spec(1, file(&format!("broken{i}.{ext}"), &bytes)), 48_000);
            let (got, error) = drain(&mut s);
            assert!(got == 0 && error.as_ref().is_some_and(|e| e.starts_with("damaged file")), "{what}: {got} {error:?}");
        }
    }

    /// Paused for a while, the output rests; it runs again at once, and on time for a moment asked (a Jam). On the real
    /// output, silent: PLUME_MUSIC_TEST_PORT=1 cargo test -p plume-music --features test-hook the_output_rests -- --ignored
    #[cfg(feature = "test-hook")]
    #[test]
    #[ignore] // needs a sound card
    fn the_output_rests() {
        assert!(muted(), "set PLUME_MUSIC_TEST_PORT: a test makes no sound");
        let path = file("rest.wav", &crate::header::tests::wav(48_000, 2, 4, 48_000 * 60));
        let e = Engine::start(|_| {});
        let nap = |ms| std::thread::sleep(Duration::from_millis(ms));
        let rested = |e: &Engine| {
            let t = Instant::now();
            while !e.status().resting && t.elapsed() < Duration::from_secs(12) {
                nap(20);
            }
            t.elapsed().as_secs_f64()
        };
        let t = rested(&e);
        assert!((4.0..8.0).contains(&t), "nothing played: {t}");
        // how far from where it should be, once it plays
        let off = |e: &Engine, pos: f64, at: Instant| {
            nap(700);
            let s = e.status();
            assert!(s.playing && !s.buffering && !s.resting, "{s:?}");
            s.pos - (pos + s.at.unwrap().duration_since(at).as_secs_f64())
        };
        e.send(Cmd::Load(spec(1, path), false));
        nap(300);
        for wait in [0, 1] {
            if wait == 1 {
                e.send(Cmd::Pause);
                let t = rested(&e);
                assert!((4.0..8.0).contains(&t), "paused: {t}");
                nap(1500);
            }
            let at = Instant::now() + Duration::from_millis(300);
            e.send(Cmd::PlayAt(20.0, at));
            let late = off(&e, 20.0, at);
            println!("rested {wait}: {:.1} ms from its moment", late * 1000.0);
            assert!(late.abs() < 0.04, "{late}");
        }
        e.send(Cmd::Pause);
        rested(&e);
        let (before, at) = (e.status(), Instant::now());
        e.send(Cmd::Play);
        let late = off(&e, before.pos, at);
        println!("Play after a rest: {:.1} ms", late * 1000.0);
        assert!(late.abs() < 0.15 && e.status().underruns == 0, "{late} {:?}", e.status());
    }

    /// A WAV of 32-bit floats (mono).
    fn floats(name: &str, rate: u32, s: &[f32]) -> PathBuf {
        let mut w = crate::header::tests::wav(rate, 1, 4, s.len());
        w[20] = 3;
        w[34] = 32;
        w.truncate(44);
        w.extend(s.iter().flat_map(|x| x.to_le_bytes()));
        file(name, &w)
    }

    /// Samples that are no number are heard as silence; all the others as they are, above full scale too.
    #[test]
    fn samples_that_are_no_number_are_silence() {
        let mut s: Vec<f32> = (0..9600).map(|i| (i as f32 * 0.0576).sin() * 1.5).collect();
        let (x, _) = heard(&floats("plain.wav", 48_000, &s), 0.0);
        assert_eq!(x, s, "nothing of a good file changes");
        for (i, v) in [(5, f32::NAN), (4000, f32::INFINITY), (4001, f32::NEG_INFINITY), (9599, f32::NAN)] {
            s[i] = v;
        }
        let (x, _) = heard(&floats("holes.wav", 48_000, &s), 0.0);
        assert!(x.len() == s.len() && x.iter().zip(&s).all(|(a, b)| *a == if b.is_finite() { *b } else { 0.0 }));
        // at another rate they would spread over the samples around them; and the largest number there is
        s[7000] = f32::MAX;
        let (x, _) = heard(&floats("holes44.wav", 44_100, &s), 0.0);
        assert!(x.len() > 9600 && x.iter().all(|a| a.is_finite() && a * a < 1e14), "{:?}", x.iter().find(|a| !a.is_finite()));
    }

    /// The bar dragged to the very end of an M4A: the song is over, whichever way its length rounds; and it plays again
    /// from anywhere after that.
    #[test]
    fn a_seek_to_the_end_ends_the_song() {
        let good = include_bytes!("testdata/tone.m4a");
        for less in 0..12u32 {
            // (its last packet that much shorter: 22 050 a second, 12 049 samples)
            let mut b = good.to_vec();
            b[2740..2744].copy_from_slice(&(12_049 - less).to_be_bytes());
            b[2995..2999].copy_from_slice(&(785 - less).to_be_bytes());
            let p = file(&format!("end{less}.m4a"), &b);
            for rate in [22_050u32, 48_000] {
                let mut s = Source::start(spec(1, p.clone()), rate);
                let mut out = vec![0f32; 9600];
                let t = Instant::now();
                while s.take(&mut out, 480, 1.0) == 0 && t.elapsed() < Duration::from_secs(10) {
                    std::thread::sleep(Duration::from_millis(2));
                }
                let dur = s.duration().unwrap();
                s.seek(dur);
                let t = Instant::now();
                let (got, error) = drain(&mut s);
                assert!(got as f64 <= 0.05 * rate as f64 && error.is_none(), "{less} {rate}: {got} {error:?}");
                assert!(s.over() && t.elapsed() < Duration::from_secs(5));
                s.seek(dur / 2.0);
                let (got, error) = drain(&mut s);
                // (the last packet of an AAC sound is heard whole: at most 1 024 samples more)
                let more = got as f64 / rate as f64 - dur / 2.0;
                assert!((-0.001..0.047).contains(&more) && error.is_none(), "{less} {rate}: {more} s {error:?}");
            }
        }
    }

    /// With and without a tag after its sound, and at a rate that is not the output's.
    #[test]
    fn aiff_plays_to_its_last_frame() {
        use crate::header::tests::{R44100, aiff};
        let s: Vec<i16> = (0..88_200).flat_map(|i| [((i as f64 / 44_100.0 * 440.0 * std::f64::consts::TAU).sin() * 12_000.0) as i16; 2]).collect();
        let mut b = aiff(R44100, 2, &s);
        plays_in_time(&file("tone.aiff", &b), 2.0, 0.366);
        b.extend(b"ID3 \0\0\0\x10\x7f\xff\x7f\xff\x7f\xff\x7f\xff\x7f\xff\x7f\xff\x7f\xff\x7f\xff");
        let len = b.len() as u32 - 8;
        b[4..8].copy_from_slice(&len.to_be_bytes());
        plays_in_time(&file("tagged.aiff", &b), 2.0, 0.366);
    }

    /// src/testdata/three.opus: three seconds of a 440 Hz tone, 0.244 loud (FFmpeg).
    #[test]
    fn opus_plays_in_time() {
        plays_in_time(&file("three.opus", include_bytes!("testdata/three.opus")), 3.0, 0.244);
    }

    /// CPU cost of resampling a 44.1 kHz song for a 48 kHz output, as the decoding thread does it (chunks of
    /// `CHUNK` frames). `cargo test --release -p plume-music speed_of_resampling -- --ignored --nocapture`.
    /// PLUME_MUSIC_RESAMPLE_OUT=<file>: writes the output (raw f32, planar) to compare two builds.
    #[test]
    #[ignore] // a measure, not a check: run it in release
    fn speed_of_resampling() {
        const SECONDS: usize = 60;
        let n = 44_100 * SECONDS;
        // two different chords that move, so that every frequency band has work
        let input: [Vec<f32>; 2] = std::array::from_fn(|c| {
            (0..n)
                .map(|i| {
                    let t = i as f32 / 44_100.0;
                    let f = 110.0 * (1.0 + c as f32 * 0.5) * (1.0 + (t * 0.3).sin() * 0.1);
                    ((t * f * std::f32::consts::TAU).sin()
                        + (t * f * 3.01 * std::f32::consts::TAU).sin() * 0.3
                        + (t * 9_000.0 * std::f32::consts::TAU).sin() * 0.05)
                        * 0.4
                })
                .collect()
        });
        let mut rs = resampler(44_100, 48_000).expect("resampler");
        let mut out: [Vec<f32>; 2] = [Vec::new(), Vec::new()];
        let t = Instant::now();
        for start in (0..n - CHUNK).step_by(CHUNK) {
            let chunk = [input[0][start..start + CHUNK].to_vec(), input[1][start..start + CHUNK].to_vec()];
            let o = rs.process(&chunk, None).unwrap();
            out[0].extend_from_slice(&o[0]);
            out[1].extend_from_slice(&o[1]);
        }
        let took = t.elapsed().as_secs_f64();
        println!("resampling {SECONDS} s of stereo 44.1 kHz to 48 kHz: {:.1} ms ({:.2}% of real time)", took * 1000.0, took / SECONDS as f64 * 100.0);
        assert!(out[0].len() > 48_000 * (SECONDS - 1));
        if let Ok(path) = std::env::var("PLUME_MUSIC_RESAMPLE_OUT") {
            let bytes: Vec<u8> = out.iter().flatten().flat_map(|x| x.to_le_bytes()).collect();
            std::fs::write(path, bytes).unwrap();
        }
        assert!(took < SECONDS as f64 * 0.1, "{took} s");
    }
}

#[cfg(test)]
mod growing_tests {
    use super::*;

    /// A correction that comes late glides, without a jump, to exactly what is asked; before the first sound it is
    /// there at once.
    #[test]
    fn a_late_correction_glides() {
        let sh = || {
            Arc::new(Shared {
                inner: Mutex::new(Inner { buf: vec![0.5f32; 48_000 * 2 * 3].into(), seek: None, epoch: 0, finished: true, error: None, duration: None }),
                cv: Condvar::new(),
                stop: Default::default(),
            })
        };
        let spec = Spec { id: 1, path: PathBuf::new(), growth: None, gain_db: 0.0, start_at: 0.0 };
        let source = || Source { id: 1, spec: spec.clone(), sh: sh(), pos: 0, gain: 1.0, gain_to: 1.0, heard: 0, rate: 48_000, speed: 1.0, frac: 0.0 };
        let want = 10f32.powf(-6.0 / 20.0);
        let mut s = source();
        s.correct(-6.0, false);
        let mut out = vec![0f32; 960];
        assert_eq!(s.take(&mut out, 480, 1.0), 480);
        assert!(out.iter().all(|x| (x - 0.5 * want).abs() < 1e-6));
        for speed in [1.0, 1.01] {
            let mut s = source();
            s.speed = speed;
            let mut all = vec![0f32; 960];
            s.take(&mut all, 480, 1.0);
            s.correct(-6.0, false);
            for _ in 0..200 {
                let mut out = vec![0f32; 960];
                s.take(&mut out, 480, 1.0);
                all.extend(out);
            }
            let left: Vec<f32> = all.iter().step_by(2).copied().collect();
            let jump = left.windows(2).map(|w| (w[0] - w[1]).abs()).fold(0.0, f32::max);
            assert!(jump < 0.0002, "{speed}: {jump}");
            assert!((left.last().unwrap() - 0.5 * want).abs() < 1e-5, "{speed}");
            // heard for long already: only when asked for
            s.heard = (LEVEL_LATE + 1) * 48_000;
            s.correct(-3.0, false);
            assert_eq!((s.gain_to, s.spec.gain_db), (want, -6.0));
            s.correct(-3.0, true);
            assert_eq!(s.spec.gain_db, -3.0);
        }
    }

    /// A YouTube file read while it is still being written (as yt-dlp does).
    #[test]
    #[ignore] // needs target/musictest/yt140.m4a
    fn decodes_while_downloading() {
        let src = std::fs::read("../../target/musictest/yt140.m4a").or_else(|_| std::fs::read("target/musictest/yt140.m4a")).expect("sample");
        let dir = std::env::temp_dir().join("plume-music-test");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("growing.m4a");
        let _ = std::fs::remove_file(&path);
        let g = Arc::new(Growth::default());
        let (p2, g2) = (path.clone(), g.clone());
        let first = 70 * 1024;
        std::fs::write(&path, &src[..first]).unwrap();
        let writer = std::thread::spawn(move || {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new().append(true).open(&p2).unwrap();
            for chunk in src[first..].chunks(32 * 1024) {
                f.write_all(chunk).unwrap();
                f.flush().unwrap();
                std::thread::sleep(Duration::from_millis(2));
            }
            g2.done.store(true, Ordering::Release);
        });
        let mut s = Source::start(Spec { id: 1, path, growth: Some(g), gain_db: 0.0, start_at: 0.0 }, 48_000);
        let mut out = vec![0f32; 96_000 * 2];
        let mut got = 0;
        let t = Instant::now();
        while got < 96_000 && t.elapsed() < Duration::from_secs(10) {
            got += s.take(&mut out[got * 2..], 96_000 - got, 1.0);
            if let Some(e) = s.error() {
                panic!("error: {e} after {got} frames");
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        writer.join().unwrap();
        assert!(got >= 96_000, "{got}");
        assert!(s.duration().unwrap() > 300.0);
    }
}
