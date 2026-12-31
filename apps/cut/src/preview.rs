//! The preview's pictures and sound.
//!
//! Paused or scrubbing, the window draws the frame itself from one picture per clip (FFmpeg decodes exactly the
//! frame asked, at the preview's size; the newest request wins, so scrubbing never queues up). Playing, FFmpeg
//! renders the edit from the playhead with the export's own plan, small, as raw frames, while a second run renders
//! its sound to the speakers (waveOut); the sound's clock paces the pictures.
//!
//! Why FFmpeg and not Media Foundation (which Plume Media plays with): the preview then decodes every file the
//! export can read (MKV, VP9, AV1, HEVC without Windows' paid extension…), with the same filters, so what plays is
//! what will be exported; it all runs outside the window's process, so a broken file cannot bring the editor down;
//! and it needs no COM callbacks, just pipes, which keeps it simple on this toolchain.

use crate::{
    export,
    ffmpeg::{self, Frame, fit_box},
    model::{Id, MediaKind, Project, TrackKind},
    render::{self, Target},
    source, tools,
};
use std::{
    collections::{HashMap, VecDeque},
    io::Read,
    path::PathBuf,
    process::{Child, ChildStdout, Stdio},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{Receiver, SyncSender, TryRecvError, sync_channel},
    },
    time::Instant,
};

// ───────────────────────── single frames ─────────────────────────

/// A frame of a media file at the preview's size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub media: Id,
    /// Milliseconds into the media.
    pub ms: i64,
    pub w: u32,
    pub h: u32,
}

pub struct Request {
    pub key: Key,
    pub path: PathBuf,
}

/// Decodes requested frames on two worker threads; the newest requests replace the waiting ones.
pub struct Grabber {
    queue: Arc<(Mutex<VecDeque<Request>>, Condvar)>,
    stop: Arc<AtomicBool>,
}

impl Grabber {
    /// `done` gets each decoded frame (on a worker thread).
    pub fn new(done: impl Fn(Key, Option<Frame>) + Send + Sync + 'static) -> Grabber {
        let queue: Arc<(Mutex<VecDeque<Request>>, Condvar)> = Arc::default();
        let stop = Arc::new(AtomicBool::new(false));
        let done = Arc::new(done);
        for _ in 0..2 {
            let (q, s, d) = (queue.clone(), stop.clone(), done.clone());
            std::thread::spawn(move || {
                loop {
                    let req = {
                        let (lock, cv) = &*q;
                        let mut g = lock.lock().unwrap();
                        loop {
                            if s.load(Ordering::Relaxed) {
                                return;
                            }
                            if let Some(r) = g.pop_front() {
                                break r;
                            }
                            g = cv.wait(g).unwrap();
                        }
                    };
                    let f = ffmpeg::grab(&req.path, req.key.ms as f64 / 1000.0, req.key.w, req.key.h);
                    d(req.key, f);
                }
            });
        }
        Grabber { queue, stop }
    }

    /// The frames needed now (what was still waiting is dropped).
    pub fn want(&self, list: Vec<Request>) {
        let (lock, cv) = &*self.queue;
        let mut g = lock.lock().unwrap();
        g.clear();
        g.extend(list);
        cv.notify_all();
    }
}

impl Drop for Grabber {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.queue.1.notify_all();
    }
}

/// Frames kept for the preview (about 50 MB at most).
#[derive(Default)]
pub struct Cache {
    map: HashMap<Key, Arc<Frame>>,
    order: VecDeque<Key>,
    /// Asked, not back yet.
    pub pending: std::collections::HashSet<Key>,
    /// The last frame each media showed, drawn while the exact one is on its way.
    pub last: HashMap<Id, Arc<Frame>>,
    /// Frames FFmpeg could not give: not asked again until the cache is cleared.
    failed: std::collections::HashSet<Key>,
}

impl Cache {
    pub fn get(&self, k: &Key) -> Option<Arc<Frame>> {
        self.map.get(k).cloned()
    }
    pub fn put(&mut self, k: Key, f: Frame) {
        self.pending.remove(&k);
        let f = Arc::new(f);
        self.last.insert(k.media, f.clone());
        if self.map.insert(k, f).is_none() {
            self.order.push_back(k);
        }
        let mut bytes: usize = self.map.values().map(|f| f.data.len()).sum();
        while bytes > 50_000_000 {
            let Some(old) = self.order.pop_front() else { break };
            if let Some(f) = self.map.remove(&old) {
                bytes -= f.data.len();
            }
        }
        // (the last frame of a media goes with the others: a project may have hundreds of photos)
        self.last.retain(|id, f| *id == k.media || Arc::strong_count(f) > 1);
    }
    pub fn clear(&mut self) {
        self.map.clear();
        self.order.clear();
        self.pending.clear();
        self.last.clear();
        self.failed.clear();
    }
    /// Of the frames the preview wants now, those to ask FFmpeg for; they are pending from now on (the grabber
    /// drops what was still waiting, so the older pending ones are forgotten). Empty: nothing new to ask.
    pub fn ask_for(&mut self, wanted: Vec<(Key, PathBuf)>) -> Vec<Request> {
        let missing: Vec<Request> = wanted
            .into_iter()
            .filter(|(k, _)| self.get(k).is_none() && !self.pending.contains(k) && !self.failed.contains(k))
            .map(|(key, path)| Request { key, path })
            .collect();
        if !missing.is_empty() {
            self.pending.clear();
            for r in &missing {
                self.pending.insert(r.key);
            }
        }
        missing
    }
    /// FFmpeg gave no picture for this frame.
    pub fn failed(&mut self, k: Key) {
        self.pending.remove(&k);
        if self.failed.len() >= 10_000 {
            self.failed.clear();
        }
        self.failed.insert(k);
    }
}

/// A picture that stands for a project, ready to be drawn: a frame of the first video or photo of its main track (else of
/// another one).
pub fn cover(p: &Project) -> Option<Frame> {
    let tracks = p.tracks.iter().filter(|t| t.kind == TrackKind::Video).chain(p.tracks.iter().filter(|t| t.kind == TrackKind::Overlay));
    let (clip, m) = tracks.flat_map(|t| &t.clips).find_map(|c| p.media_of(c).filter(|m| m.visual() && !m.missing).map(|m| (c, m)))?;
    let secs = if m.kind == MediaKind::Image { 0.0 } else { (clip.src_in + clip.src_len(p.fps()) / 3.0).min(m.duration * 0.95) };
    let _ = source::look(&m.path);
    let (mw, mh) = m.size();
    let (w, h) = fit_box(mw, mh, 480);
    let mut f = ffmpeg::grab(&m.path, secs, w, h)?;
    f.multiply();
    Some(f)
}

/// Brightness, contrast and saturation on a BGRA picture (the preview's version of FFmpeg's `eq`).
pub fn adjust(f: &Frame, brightness: f64, contrast: f64, saturation: f64) -> Frame {
    let (b, c, s) = (brightness as f32, contrast as f32, saturation as f32);
    let mut out = f.data.clone();
    for px in out.as_chunks_mut::<4>().0 {
        let ch = |v: u8| (v as f32 / 255.0 - 0.5) * c + 0.5 + b;
        let (bl, gr, rd) = (ch(px[0]), ch(px[1]), ch(px[2]));
        let y = 0.299 * rd + 0.587 * gr + 0.114 * bl;
        let put = |v: f32| ((y + (v - y) * s).clamp(0.0, 1.0) * 255.0).round() as u8;
        px[0] = put(bl);
        px[1] = put(gr);
        px[2] = put(rd);
    }
    Frame { w: f.w, h: f.h, data: out }
}

// ───────────────────────── playing ─────────────────────────

fn spawn(args: &[String], dir: &std::path::Path) -> Option<Child> {
    ffmpeg::command(&tools::ffmpeg()).args(args).current_dir(dir).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()
}

/// Plays the edit from a frame: pictures (and sound unless muted).
pub struct Player {
    pub from: i64,
    fps: f64,
    started: Instant,
    /// Seconds played before `started` (the speakers stopped on the way: the pictures go on from there).
    before: f64,
    frames: Receiver<Frame>,
    video: Arc<Mutex<Option<Child>>>,
    sound: Option<Sound>,
    /// Frames shown so far (index of the next one in `frames`).
    next: i64,
    pub current: Option<Frame>,
    dirs: Vec<PathBuf>,
    /// The end of what plays (frames from `from`).
    pub len: i64,
    /// The edit goes on after that (`render::play_to`).
    pub more: bool,
}

impl Player {
    /// `w` × `h`: the preview's size. None when FFmpeg cannot start.
    pub fn start(p: &Project, from: i64, w: u32, h: u32, muted: bool) -> Option<Player> {
        if from >= p.duration() {
            return None;
        }
        let end = render::play_to(p, from);
        let plan = render::plan_play(p, from, w, h, &Target::Frames);
        let dir = export::prepare(&plan, "play").ok()?;
        let mut child = spawn(&plan.args, &dir)?;
        let mut out = child.stdout.take()?;
        let video = Arc::new(Mutex::new(Some(child)));
        let (tx, rx): (SyncSender<Frame>, Receiver<Frame>) = sync_channel(6);
        let size = (w * h * 4) as usize;
        std::thread::spawn(move || {
            loop {
                let mut buf = vec![0u8; size];
                if out.read_exact(&mut buf).is_err() || tx.send(Frame { w, h, data: buf }).is_err() {
                    return;
                }
            }
        });
        let mut dirs = vec![dir];
        let sound = if muted {
            None
        } else {
            let plan = render::plan_play(p, from, 16, 16, &Target::Sound);
            export::prepare(&plan, "sound").ok().and_then(|d| {
                dirs.push(d.clone());
                Sound::start(&plan.args, &d)
            })
        };
        Some(Player {
            from,
            fps: p.fps(),
            started: Instant::now(),
            frames: rx,
            video,
            sound,
            next: 0,
            current: None,
            dirs,
            len: end - from,
            before: 0.0,
            more: end < p.duration(),
        })
    }

    /// Frames played since the start (the sound's clock when there is sound).
    pub fn elapsed(&self) -> i64 {
        let secs = match &self.sound {
            Some(s) if s.started() => s.seconds(),
            Some(_) => 0.0,
            None => self.before + self.started.elapsed().as_secs_f64(),
        };
        // (a hair more: the sound may end a sample before its last frame does, and playing would never end)
        (secs * self.fps + 0.01) as i64
    }

    /// Takes the pictures due by now. Returns the timeline frame shown, and whether the end is reached.
    pub fn tick(&mut self) -> (i64, bool) {
        // no speakers (none plugged in, unplugged on the way, taken by another program): the PC's clock goes on alone
        if let Some(s) = self.sound.take_if(|s| s.failed()) {
            self.before = s.seconds();
            self.started = Instant::now();
            s.stop();
        }
        let mut due = self.elapsed();
        while self.next <= due {
            match self.frames.try_recv() {
                Ok(f) => {
                    self.current = Some(f);
                    self.next += 1;
                }
                // without sound, the film begins with its first picture: a busy PC may be long to start FFmpeg
                Err(TryRecvError::Empty) if self.next == 0 && self.sound.is_none() && self.before == 0.0 => {
                    self.started = Instant::now();
                    due = self.elapsed();
                    break;
                }
                Err(_) => break,
            }
        }
        let shown = (self.next - 1).max(0);
        let ended = due >= self.len;
        (self.from + shown.min(self.len - 1), ended)
    }

    pub fn stop(&mut self) {
        end(&self.video);
        if let Some(s) = self.sound.take() {
            s.stop();
        }
        for d in self.dirs.drain(..) {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Ends a program that plays, if it is still there: what reads its output finds the end at once.
fn end(child: &Mutex<Option<Child>>) {
    // (taken first: nobody waits for the lock while the program ends)
    let c = child.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some(mut c) = c {
        let _ = c.kill();
        let _ = c.wait();
    }
}

/// The edit's sound through waveOut, fed from FFmpeg on a thread of its own.
struct Sound {
    stop: Arc<AtomicBool>,
    /// The program that gives the sound: ended by `stop`, else by the thread.
    child: Arc<Mutex<Option<Child>>>,
    /// Bytes the speakers have played.
    played: Arc<AtomicU64>,
    running: Arc<AtomicBool>,
    /// The speakers cannot be used (any more).
    failed: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Sound {
    fn start(args: &[String], dir: &std::path::Path) -> Option<Sound> {
        Sound::of(spawn(args, dir)?, wave::play)
    }
    /// `play` gives what a program writes to the speakers (`wave::play`).
    fn of(mut child: Child, play: impl FnOnce(ChildStdout, &AtomicBool, &AtomicU64, &AtomicBool) -> Option<()> + Send + 'static) -> Option<Sound> {
        let out = child.stdout.take()?;
        let child = Arc::new(Mutex::new(Some(child)));
        let stop = Arc::new(AtomicBool::new(false));
        let played = Arc::new(AtomicU64::new(0));
        let running = Arc::new(AtomicBool::new(false));
        let failed = Arc::new(AtomicBool::new(false));
        let (s, c, p, r, f) = (stop.clone(), child.clone(), played.clone(), running.clone(), failed.clone());
        let thread = std::thread::spawn(move || {
            if play(out, &s, &p, &r).is_none() {
                f.store(true, Ordering::Relaxed);
            }
            end(&c);
        });
        Some(Sound { stop, child, played, running, failed, thread: Some(thread) })
    }
    fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }
    fn started(&self) -> bool {
        self.running.load(Ordering::Relaxed)
    }
    fn seconds(&self) -> f64 {
        self.played.load(Ordering::Relaxed) as f64 / (48_000.0 * 4.0)
    }
    /// (the program first: the thread may be waiting for what it writes, as long as a disk takes to answer)
    fn stop(mut self) {
        self.stop.store(true, Ordering::Relaxed);
        end(&self.child);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

mod wave {
    use std::{
        io::Read,
        sync::atomic::{AtomicBool, AtomicU64, Ordering},
        time::{Duration, Instant},
    };
    use windows::Win32::Media::{
        Audio::{
            CALLBACK_NULL, HWAVEOUT, WAVE_FORMAT_PCM, WAVE_MAPPER, WAVEFORMATEX, WAVEHDR, WHDR_DONE, waveOutClose, waveOutGetPosition, waveOutOpen,
            waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader, waveOutWrite,
        },
        MMTIME, TIME_BYTES,
    };

    const BUFS: usize = 6;
    /// 50 ms of 48 kHz stereo 16-bit.
    const CHUNK: usize = 48_000 * 4 / 20;

    /// A buffer of 50 ms not given back after this long: the device is gone.
    const STUCK: Duration = Duration::from_secs(2);

    /// Plays until `stop`. None: the speakers could not be opened, or stopped answering.
    pub fn play(mut src: impl Read, stop: &AtomicBool, played: &AtomicU64, running: &AtomicBool) -> Option<()> {
        let fmt = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 2,
            nSamplesPerSec: 48_000,
            nAvgBytesPerSec: 48_000 * 4,
            nBlockAlign: 4,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let mut h = HWAVEOUT::default();
        if unsafe { waveOutOpen(Some(&mut h), WAVE_MAPPER, &fmt, None, None, CALLBACK_NULL) } != 0 {
            return None;
        }
        let mut bufs: Vec<Vec<u8>> = (0..BUFS).map(|_| vec![0u8; CHUNK]).collect();
        let mut hdrs: Vec<WAVEHDR> = (0..BUFS).map(|_| WAVEHDR::default()).collect();
        let mut busy = [false; BUFS];
        let size = std::mem::size_of::<WAVEHDR>() as u32;
        let mut ended = false;
        let mut alive = Some(());
        let mut moved = (0u64, Instant::now());
        while !stop.load(Ordering::Relaxed) {
            let mut t = MMTIME { wType: TIME_BYTES, ..Default::default() };
            if unsafe { waveOutGetPosition(h, &mut t, std::mem::size_of::<MMTIME>() as u32) } == 0 {
                let cb = unsafe { t.u.cb } as u64;
                if cb != moved.0 {
                    moved = (cb, Instant::now());
                }
                if cb > 0 {
                    running.store(true, Ordering::Relaxed);
                }
                played.store(cb, Ordering::Relaxed);
            }
            let all_done = busy.iter().enumerate().all(|(i, b)| !b || hdrs[i].dwFlags & WHDR_DONE != 0);
            if !all_done && moved.1.elapsed() > STUCK {
                alive = None;
                break;
            }
            let free = (0..BUFS).find(|&i| !busy[i] || hdrs[i].dwFlags & WHDR_DONE != 0);
            match free {
                Some(i) if !ended => {
                    if busy[i] {
                        unsafe { waveOutUnprepareHeader(h, &mut hdrs[i], size) };
                        busy[i] = false;
                    }
                    let mut n = 0;
                    while n < CHUNK {
                        match src.read(&mut bufs[i][n..]) {
                            Ok(0) | Err(_) => break,
                            Ok(k) => n += k,
                        }
                    }
                    n -= n % 4;
                    if n == 0 {
                        ended = true;
                        continue;
                    }
                    hdrs[i] = WAVEHDR { lpData: windows::core::PSTR(bufs[i].as_mut_ptr()), dwBufferLength: n as u32, ..Default::default() };
                    let r = unsafe {
                        waveOutPrepareHeader(h, &mut hdrs[i], size);
                        waveOutWrite(h, &mut hdrs[i], size)
                    };
                    if r != 0 {
                        // (prepared, not queued)
                        unsafe { waveOutUnprepareHeader(h, &mut hdrs[i], size) };
                        alive = None;
                        break;
                    }
                    busy[i] = true;
                    moved.1 = Instant::now();
                }
                _ => std::thread::sleep(std::time::Duration::from_millis(5)),
            }
            if ended && all_done {
                // keep the clock running past the end of the sound (the pictures may go on)
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        unsafe {
            waveOutReset(h);
            for i in 0..BUFS {
                if busy[i] {
                    waveOutUnprepareHeader(h, &mut hdrs[i], size);
                }
            }
            waveOutClose(h);
        }
        alive
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_adjust() {
        let f = Frame { w: 1, h: 1, data: vec![255, 128, 0, 255] };
        assert_eq!(adjust(&f, 0.0, 1.0, 1.0).data, f.data);
        // no saturation: grey
        let g = adjust(&f, 0.0, 1.0, 0.0).data;
        assert!(g[0] == g[1] && g[1] == g[2]);
        // brighter
        assert!(adjust(&f, 0.2, 1.0, 1.0).data[1] > 128);
        assert_eq!(adjust(&f, 0.0, 1.0, 1.0).data[3], 255);
    }

    /// I: a frame FFmpeg could not give (after the last picture of a video whose sound lasts longer) is not asked
    /// again at every repaint; the others still are, once.
    #[test]
    fn a_frame_that_cannot_be_read_is_not_asked_again() {
        let mut c = Cache::default();
        let path = PathBuf::from(r"C:\m\clip.mp4");
        let (k, other) = (Key { media: 1, ms: 4000, w: 640, h: 360 }, Key { media: 1, ms: 1000, w: 640, h: 360 });
        assert_eq!(c.ask_for(vec![(k, path.clone())]).len(), 1);
        // asked again while on its way: no
        assert!(c.ask_for(vec![(k, path.clone())]).is_empty());
        c.failed(k);
        assert!(c.ask_for(vec![(k, path.clone())]).is_empty(), "the missing frame is asked again");
        // another frame is asked, and kept once it is back
        assert_eq!(c.ask_for(vec![(k, path.clone()), (other, path.clone())]).len(), 1);
        c.put(other, Frame { w: 640, h: 360, data: vec![0; 640 * 360 * 4] });
        assert!(c.ask_for(vec![(other, path.clone())]).is_empty());
        // a new project (or frame) forgets the failures
        c.clear();
        assert_eq!(c.ask_for(vec![(k, path)]).len(), 1);
    }

    /// K1: without speakers (or when they are lost on the way), the pictures go on with the PC's clock, from where the
    /// sound stopped.
    #[test]
    fn the_pictures_go_on_when_the_speakers_cannot_be_used() {
        let sound = |failed| Sound {
            stop: Arc::default(),
            child: Arc::default(),
            played: Arc::new(AtomicU64::new(48_000 * 4 * 2)),
            running: Arc::new(AtomicBool::new(true)),
            failed: Arc::new(AtomicBool::new(failed)),
            thread: None,
        };
        let (_tx, frames) = sync_channel(1);
        let mut p = Player {
            from: 10,
            fps: 30.0,
            started: Instant::now() - std::time::Duration::from_secs(5),
            before: 0.0,
            frames,
            video: Arc::default(),
            sound: Some(sound(false)),
            next: 0,
            current: None,
            dirs: Vec::new(),
            len: 63,
            more: false,
        };
        assert_eq!((p.elapsed(), p.tick().1), (60, false), "the sound's clock");
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert_eq!(p.elapsed(), 60, "it stands still with the sound");
        p.sound = Some(sound(true));
        assert!(!p.tick().1);
        assert!((60..63).contains(&p.elapsed()), "two seconds were played: {}", p.elapsed());
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(p.tick().1, "it went on to the end");
    }

    /// Without sound, playing begins with the first picture: a busy PC may take seconds to start FFmpeg, and the film
    /// would jump over its beginning. A program that ends without a picture does not hold it.
    #[test]
    fn a_film_without_sound_waits_for_its_first_picture() {
        let (tx, frames) = sync_channel(4);
        let mut p = Player {
            from: 10,
            fps: 30.0,
            started: Instant::now() - std::time::Duration::from_secs(5),
            before: 0.0,
            frames,
            video: Arc::default(),
            sound: None,
            next: 0,
            current: None,
            dirs: Vec::new(),
            len: 60,
            more: false,
        };
        assert_eq!(p.tick(), (10, false), "nothing came yet");
        tx.send(Frame { w: 1, h: 1, data: vec![0; 4] }).unwrap();
        assert_eq!((p.tick(), p.current.is_some()), ((10, false), true), "the first one is shown");
        std::thread::sleep(std::time::Duration::from_millis(200));
        assert!(p.elapsed() >= 6, "from there the clock goes on");
        p.current = None;
        p.next = 0;
        drop(tx);
        p.started = Instant::now() - std::time::Duration::from_secs(5);
        assert!(p.tick().1, "no picture will come: it ends");
    }

    /// Stopping does not wait for a program that writes nothing (a disk that no longer answers), and ends it.
    #[test]
    fn the_sound_stops_while_its_program_says_nothing() {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::{Foundation::HANDLE, System::Threading::WaitForSingleObject};
        let child = ffmpeg::command(std::path::Path::new("powershell"))
            .args(["-NoProfile", "-Command", "Start-Sleep 30"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut own = HANDLE::default();
        unsafe {
            use windows::Win32::{
                Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle},
                System::Threading::GetCurrentProcess,
            };
            DuplicateHandle(GetCurrentProcess(), HANDLE(child.as_raw_handle()), GetCurrentProcess(), &mut own, 0, false, DUPLICATE_SAME_ACCESS).unwrap();
        }
        let (tx, reading) = std::sync::mpsc::channel();
        let s = Sound::of(child, move |mut out, stop, _, _| {
            tx.send(()).unwrap();
            let _ = out.read(&mut [0; 16]);
            assert!(stop.load(Ordering::Relaxed), "it is still waiting for the first sound");
            Some(())
        })
        .unwrap();
        let failed = s.failed.clone();
        reading.recv().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(100));
        let t = Instant::now();
        s.stop();
        // (far below the 30 seconds of the program; a busy PC takes a second or two to end one)
        assert!(t.elapsed().as_secs_f64() < 10.0, "it took {:?}", t.elapsed());
        assert!(!failed.load(Ordering::Relaxed), "stopped is not without speakers");
        assert_eq!(unsafe { WaitForSingleObject(own, 0) }.0, 0, "the program is gone");
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(own) };
    }

    /// Hundreds of photos looked at one after the other: only what the cache counts stays.
    #[test]
    fn the_last_frames_are_in_the_same_limit() {
        let mut c = Cache::default();
        let (w, h) = (960, 540);
        for id in 1..=100 {
            let k = Key { media: id, ms: 0, w, h };
            c.put(k, Frame { w, h, data: vec![0; (w * h * 4) as usize] });
            assert!(c.last.contains_key(&id), "the one just shown");
            let kept: HashMap<*const Frame, usize> = c.map.values().chain(c.last.values()).map(|f| (Arc::as_ptr(f), f.data.len())).collect();
            assert!(kept.values().sum::<usize>() <= 50_000_000, "{} pictures are kept", kept.len());
        }
        // a picture larger than the limit is shown all the same
        c.put(Key { media: 7, ms: 1, w: 4000, h: 4000 }, Frame { w: 4000, h: 4000, data: vec![0; 64_000_000] });
        assert!(c.last.contains_key(&7) && c.last.len() == 1);
    }

    #[test]
    fn cache_forgets_the_oldest() {
        let mut c = Cache::default();
        for i in 0..80 {
            c.put(Key { media: 1, ms: i, w: 640, h: 360 }, Frame { w: 640, h: 360, data: vec![0; 640 * 360 * 4] });
        }
        assert!(c.get(&Key { media: 1, ms: 0, w: 640, h: 360 }).is_none());
        assert!(c.get(&Key { media: 1, ms: 79, w: 640, h: 360 }).is_some());
        assert!(c.last.contains_key(&1));
    }
}
