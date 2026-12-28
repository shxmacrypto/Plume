//! Recording the screen to an MP4 file.
//!
//! A thread of its own takes a picture as many times a second as asked, gives it to Windows' encoder with the sound,
//! and watches the free space. The file is first written in pieces next to the captures ("rec-….part.mp4", readable
//! even if the PC stops); at the end it becomes an ordinary MP4 in the person's folder. One left behind by a PC that
//! stopped is saved at the next start ([`rescue`]).

pub mod audio;
pub mod clock;
pub mod mf;
pub mod mix;
pub mod video;

use crate::files;
use clock::{Clock, SECOND};
use mix::Mixer;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicI64, Ordering::Relaxed},
    },
    time::Duration,
};
use video::{Card, Convert, Source, Target, Way};

#[derive(Clone, Debug)]
pub struct Want {
    pub target: Target,
    /// Its size in pixels, now.
    pub size: (u32, u32),
    pub fps: u32,
    /// "small", "normal", "high".
    pub quality: String,
    pub pointer: bool,
    pub sound: bool,
    pub mic: bool,
    /// Where the file being written goes, and the finished one.
    pub work: PathBuf,
    pub folder: PathBuf,
    pub name: String,
}

/// Why a recording did not start, or stopped by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// This Windows has no encoder (editions "N").
    NoEncoder,
    /// The window or the screen gave no picture.
    NoPicture,
    NoSound,
    NoMic,
    /// Less than the minimum is free on the disk.
    DiskFull,
    /// The window was closed.
    Gone,
    /// The file could not be written.
    Write,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Done {
    /// The finished file (None: nothing could be saved, or it was thrown away).
    pub file: Option<PathBuf>,
    pub size: (u32, u32),
    pub secs: u32,
    pub trouble: Option<Trouble>,
}

/// What the window asks and reads while it goes.
#[derive(Default)]
pub struct Ctl {
    stop: AtomicBool,
    pause: AtomicBool,
    discard: AtomicBool,
    /// Length so far (100 ns); -1 until the first picture.
    pub length: AtomicI64,
    /// The file is being finished.
    pub closing: AtomicBool,
}

impl Ctl {
    pub fn stop(&self) {
        self.stop.store(true, Relaxed);
    }
    pub fn discard(&self) {
        self.discard.store(true, Relaxed);
        self.stop.store(true, Relaxed);
    }
    pub fn pause(&self, on: bool) {
        self.pause.store(on, Relaxed);
    }
    pub fn paused(&self) -> bool {
        self.pause.load(Relaxed)
    }
    pub fn seconds(&self) -> u32 {
        (self.length.load(Relaxed).max(0) / SECOND) as u32
    }
}

/// To start, and to go on.
const NEED: u64 = 500 << 20;
const FLOOR: u64 = 300 << 20;

/// Bits a second: enough for a screen's sharp edges, which are harder than a film.
pub fn bits(w: u32, h: u32, fps: u32, quality: &str) -> u32 {
    let per = match quality {
        "small" => 0.055,
        "high" => 0.20,
        _ => 0.10,
    };
    // (60 images a second look more like one another than 30)
    let rate = if fps > 30 { 30.0 + (fps as f64 - 30.0) * 0.5 } else { fps as f64 };
    ((w as f64 * h as f64 * rate * per) as u32).clamp(800_000, 60_000_000)
}

/// Without the graphics card, the pictures that wait for the encoder are whole, up to 38 MB each: when too many do, the
/// `n`th is left out. Until the encoder has given its first one (`begun`), more are allowed, and one goes to it every
/// second in any case: it waits for some before it starts.
fn late((waiting, begun): (u64, bool), v: &mf::Video, n: i64) -> bool {
    let most = (400 << 20).max(v.w as u64 * v.h as u64 * 4 * if begun { 12 } else { 32 });
    waiting >= most && (begun || n % v.fps as i64 != 0)
}

/// Starts. `end` is called once from the recording's thread when all is over, whatever happened.
pub fn start(w: Want, end: impl FnOnce(Done) + Send + 'static) -> Arc<Ctl> {
    let ctl = Arc::new(Ctl { length: AtomicI64::new(-1), ..Default::default() });
    let c = ctl.clone();
    std::thread::Builder::new()
        .name("record".into())
        .spawn(move || {
            crate::pic::init_thread();
            end(run(&w, &c));
        })
        .map(|_| ())
        .unwrap_or_else(|_| ctl.stop());
    ctl
}

fn nothing(t: Trouble) -> Done {
    Done { file: None, size: (0, 0), secs: 0, trouble: Some(t) }
}

fn run(w: &Want, ctl: &Ctl) -> Done {
    if !mf::present() {
        return nothing(Trouble::NoEncoder);
    }
    let Ok(_mf) = mf::Session::start() else { return nothing(Trouble::NoEncoder) };
    let _ = std::fs::create_dir_all(&w.work);
    let _ = std::fs::create_dir_all(&w.folder);
    if [&w.work, &w.folder].iter().any(|d| files::free_space(d).is_some_and(|f| f < NEED)) {
        return nothing(Trouble::DiskFull);
    }
    let part = files::free_path(&w.work, &format!("rec-{}", w.name), "part.mp4");
    let mut ways = vec![Way::Card, Way::Memory];
    if std::env::var("PLUME_SNAP_RECORD_PATH").as_deref() == Ok("memory") {
        ways.remove(0);
    }
    let mut last = Trouble::Write;
    for way in ways {
        match take(w, ctl, way, &part) {
            Ok((size, trouble)) => {
                ctl.closing.store(true, Relaxed);
                if ctl.discard.load(Relaxed) {
                    let _ = std::fs::remove_file(&part);
                    return Done { file: None, size, secs: 0, trouble: None };
                }
                let secs = ctl.length.load(Relaxed).max(0) as f64 / SECOND as f64;
                let file = finish(&part, &w.folder, &w.name);
                let trouble = if file.is_none() { Some(Trouble::Write) } else { trouble };
                return Done { file, size, secs: secs.round() as u32, trouble };
            }
            Err(t) => {
                // nothing was recorded that way: the other one, from the start
                last = t;
                let _ = std::fs::remove_file(&part);
                if ctl.stop.load(Relaxed) || !matches!(t, Trouble::Write) {
                    break;
                }
            }
        }
    }
    if ctl.discard.load(Relaxed) {
        return Done { file: None, size: (0, 0), secs: 0, trouble: None };
    }
    nothing(last)
}

/// Records until asked to stop. An error means that there is nothing in the file; once some of it is written, what
/// goes wrong only ends it.
fn take(w: &Want, ctl: &Ctl, way: Way, part: &Path) -> Result<((u32, u32), Option<Trouble>), Trouble> {
    let write = |_| Trouble::Write;
    let card = Card::new(way).map_err(write)?;
    let manager = match way {
        Way::Card => Some(card.unknown().and_then(|u| mf::manager(&u)).map_err(write)?),
        Way::Memory => None,
    };
    let ((ow, oh), _) = video::layout(w.size.0, w.size.1);
    let v = mf::Video { w: ow, h: oh, fps: w.fps.clamp(5, 60), bits: bits(ow, oh, w.fps, &w.quality) };
    let mut source = Source::open(&card, w.target, w.pointer).map_err(|_| Trouble::NoPicture)?;
    let mut convert = Convert::new(&card, &v, manager.as_ref()).map_err(write)?;

    let clock = Arc::new(Mutex::new(Clock::default()));
    let wanted: Vec<audio::Source> = [(w.sound, audio::Source::Pc), (w.mic, audio::Source::Mic)].iter().filter(|s| s.0).map(|s| s.1).collect();
    let mixer = Arc::new(Mutex::new(Mixer::new(wanted.len())));
    let mut ears = vec![];
    for (n, s) in wanted.iter().enumerate() {
        let missing = if *s == audio::Source::Pc { Trouble::NoSound } else { Trouble::NoMic };
        ears.push(audio::listen(*s, n, clock.clone(), mixer.clone()).ok_or(missing)?);
    }
    let sink = mf::Sink::new(part, &v, !ears.is_empty(), manager.as_ref()).map_err(write)?;

    // the first picture: at once for a screen, when it draws something for a window
    let begin = std::time::Instant::now();
    while source.shown.is_none() {
        source.follow(&card).map_err(|_| Trouble::NoPicture)?;
        if ctl.stop.load(Relaxed) || begin.elapsed() > Duration::from_secs(5) {
            return Err(Trouble::NoPicture);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    // (a screen that goes dark may be gone for Windows, and there would be nothing more to record)
    let _awake = match w.target {
        Target::Screen { .. } => plume_ui::awake::screen("Plume Snap"),
        Target::Window { .. } => plume_ui::awake::pc("Plume Snap"),
    };
    let lock = || clock.lock().unwrap_or_else(|e| e.into_inner());
    let sound = |until: i64| -> windows::core::Result<()> {
        if ears.is_empty() {
            return Ok(());
        }
        let (first, piece) = {
            let mut m = mixer.lock().unwrap_or_else(|e| e.into_inner());
            (m.given(), m.take(until))
        };
        sink.sound(first, &piece)
    };
    lock().go(clock::now());
    let step = SECOND / v.fps as i64;
    let mut next = 0i64;
    let mut trouble = None;
    let mut looked = begin;
    let mut written = 0u32;
    while !ctl.stop.load(Relaxed) {
        let now = clock::now();
        lock().look(now, clock::awake());
        if ctl.paused() {
            lock().pause(now);
            // (what is on the screen meanwhile is let go, so that the next picture is a fresh one)
            let _ = source.follow(&card);
            std::thread::sleep(Duration::from_millis(30));
            continue;
        }
        lock().go(now);
        let at = lock().length(now);
        ctl.length.store(at, Relaxed);
        if at >= next * step {
            // the number of the picture is that of its moment: one that comes too late is left out, not shifted
            let n = (at / step).max(next);
            let r = source.follow(&card).and_then(|()| match &source.shown {
                Some(_) if way == Way::Memory && late(sink.waiting(), &v, n) => Ok(None),
                Some(s) => convert.sample(&card, s, &v),
                None => Ok(None),
            });
            let r = r.and_then(|s| match s {
                Some(s) => sink.picture(&s, n * step, step).map(|()| written += 1),
                None => Ok(()),
            });
            // (the sound a little behind the pictures: a piece of it may still be on its way)
            if let Err(_e) = r.and_then(|()| sound(at - SECOND / 5)) {
                if written < v.fps {
                    return Err(Trouble::Write);
                }
                trouble = Some(Trouble::Write);
                break;
            }
            next = n + 1;
        }
        if looked.elapsed() > Duration::from_secs(1) {
            looked = std::time::Instant::now();
            if files::free_space(&w.work).is_some_and(|f| f < FLOOR) {
                trouble = Some(Trouble::DiskFull);
                break;
            }
            if !source.alive() {
                trouble = Some(if matches!(w.target, Target::Screen { .. }) { Trouble::NoPicture } else { Trouble::Gone });
                break;
            }
        }
        let wait = next * step - lock().length(clock::now());
        if wait > 0 {
            std::thread::sleep(Duration::from_micros((wait / 10).min(20_000) as u64));
        }
    }
    let end = clock::now();
    lock().look(end, clock::awake());
    let long = lock().length(end);
    lock().pause(end);
    ctl.length.store(long, Relaxed);
    ctl.closing.store(true, Relaxed);
    if written == 0 {
        return Err(Trouble::Write);
    }
    // the last pieces of sound
    std::thread::sleep(Duration::from_millis(if ears.is_empty() { 0 } else { 60 }));
    let ok = sound(long).is_ok();
    drop(source);
    // (a file that cannot be finished keeps its pieces: it is used as it is)
    if sink.finish().is_err() || !ok {
        trouble = trouble.or(Some(Trouble::Write));
    }
    Ok(((v.w, v.h), trouble))
}

/// The recorded pieces become an ordinary MP4 in `folder`. When that does not work (no room for a second copy), the
/// file goes there as it was recorded: most players read it as well.
fn finish(part: &Path, folder: &Path, name: &str) -> Option<PathBuf> {
    let size = std::fs::metadata(part).ok()?.len();
    let to = files::free_path(folder, name, "mp4");
    let mut tmp = to.clone().into_os_string();
    tmp.push(".tmp.mp4");
    let tmp = PathBuf::from(tmp);
    let room = files::free_space(folder).is_none_or(|f| f > size + (64 << 20));
    if room && mf::tidy(part, &tmp).is_ok() && std::fs::rename(&tmp, &to).is_ok() {
        let _ = std::fs::remove_file(part);
        return Some(to);
    }
    let _ = std::fs::remove_file(&tmp);
    if std::fs::rename(part, &to).is_ok() {
        return Some(to);
    }
    // (another disk: a copy)
    if std::fs::copy(part, &to).is_ok() {
        let _ = std::fs::remove_file(part);
        return Some(to);
    }
    let _ = std::fs::remove_file(&to);
    None
}

/// A recording holds at least one whole piece ("moof" and its "mdat"): there are pictures in it, even if Windows'
/// reader stops at what is damaged further on.
fn holds_a_piece(part: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(part) else { return false };
    let Ok(all) = f.metadata().map(|m| m.len()) else { return false };
    let (mut at, mut before) = (0u64, [0u8; 4]);
    loop {
        let mut b = [0u8; 16];
        if f.seek(SeekFrom::Start(at)).is_err() || f.read_exact(&mut b[..8]).is_err() {
            return false;
        }
        let kind = [b[4], b[5], b[6], b[7]];
        let long = match u32::from_be_bytes([b[0], b[1], b[2], b[3]]) {
            1 if f.read_exact(&mut b[8..]).is_ok() => u64::from_be_bytes([b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]]),
            n => n as u64,
        };
        let Some(next) = at.checked_add(long).filter(|n| long >= 8 && *n <= all) else { return false };
        if &before == b"moof" && &kind == b"mdat" && long > 8 {
            return true;
        }
        (at, before) = (next, kind);
    }
}

/// The recordings a PC that stopped left unfinished: saved in `folder`, with what was recorded until then. One that
/// Windows cannot read but that holds something is saved as it is; those too short to hold a picture go. For a worker
/// thread.
pub fn rescue(work: &Path, folder: &Path) -> Vec<Done> {
    let left: Vec<PathBuf> = std::fs::read_dir(work)
        .map(|d| d.flatten().map(|e| e.path()).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().ends_with(".part.mp4"))).collect())
        .unwrap_or_default();
    if left.is_empty() || !mf::present() {
        return vec![];
    }
    let Ok(_mf) = mf::Session::start() else { return vec![] };
    let _ = std::fs::create_dir_all(folder);
    let mut out = vec![];
    for part in left {
        // one that is being written now (another Plume Snap) is not touched
        use std::os::windows::fs::OpenOptionsExt;
        if std::fs::OpenOptions::new().read(true).write(true).share_mode(0).open(&part).is_err() {
            continue;
        }
        let name = part.file_name().map(|n| n.to_string_lossy().trim_end_matches(".part.mp4").trim_start_matches("rec-").to_string()).unwrap_or_default();
        // (not read: its size and its length are not known)
        let Some((size, long)) = look(&part).or_else(|| holds_a_piece(&part).then_some(((0, 0), 0))) else {
            let _ = std::fs::remove_file(&part);
            continue;
        };
        if let Some(f) = finish(&part, folder, &name) {
            out.push(Done { file: Some(f), size, secs: (long / SECOND) as u32, trouble: None });
        }
    }
    out
}

/// The size and the length of a video. None: there is no picture in it.
pub fn look(file: &Path) -> Option<((u32, u32), i64)> {
    use windows::Win32::Media::MediaFoundation::*;
    let r = mf::reader(file).ok()?;
    unsafe {
        let v = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let t = r.GetNativeMediaType(v, 0).ok()?;
        let s = t.GetUINT64(&MF_MT_FRAME_SIZE).ok()?;
        let _ = r.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false);
        r.SetStreamSelection(v, true).ok()?;
        let mut long = -1;
        loop {
            let (mut flags, mut time, mut sample) = (0u32, 0i64, None);
            if r.ReadSample(v, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample)).is_err() {
                break;
            }
            if let Some(s) = sample {
                long = long.max(time + s.GetSampleDuration().unwrap_or(0));
            }
            if flags & (MF_SOURCE_READERF_ENDOFSTREAM.0 | MF_SOURCE_READERF_ERROR.0) as u32 != 0 {
                break;
            }
        }
        (long >= 0).then_some((((s >> 32) as u32, s as u32), long))
    }
}

/// A picture of a video, for its thumbnail (the first one).
pub fn picture_of(file: &Path, side: u32) -> Option<crate::pic::Bgra> {
    use windows::{
        Win32::{Foundation::SIZE, Graphics::Gdi::*, UI::Shell::*},
        core::{HSTRING, Interface},
    };
    // Windows' own thumbnail: it is made by the same code as Explorer's
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(file), None).ok()?;
        let f: IShellItemImageFactory = item.cast().ok()?;
        let side = side as i32;
        let bmp = f.GetImage(SIZE { cx: side, cy: side }, SIIGBF_THUMBNAILONLY | SIIGBF_BIGGERSIZEOK).ok()?;
        let mut b = BITMAP::default();
        let got = GetObjectW(bmp.into(), size_of::<BITMAP>() as i32, Some(&mut b as *mut BITMAP as _)) != 0;
        let (w, h) = (b.bmWidth, b.bmHeight.abs());
        let mut out = crate::pic::Bgra::new(w.max(0) as u32, h.max(0) as u32);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let dc = GetDC(None);
        let ok = got && crate::pic::fits(out.w, out.h) && GetDIBits(dc, bmp, 0, h as u32, Some(out.px.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS) != 0;
        ReleaseDC(None, dc);
        let _ = DeleteObject(bmp.into());
        out.opaque();
        ok.then_some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitrates() {
        let n = bits(1920, 1080, 30, "normal");
        assert!((4_000_000..9_000_000).contains(&n), "{n}");
        assert!(bits(1920, 1080, 30, "small") < n && bits(1920, 1080, 30, "high") > n);
        assert!(bits(1920, 1080, 60, "normal") < n * 2);
        assert_eq!(bits(160, 160, 15, "small"), 800_000);
        assert_eq!(bits(4096, 2304, 60, "high"), 60_000_000);
    }

    /// Windows' encoder for real, without any screen: pictures and sound made here, the file in pieces, the ordinary
    /// file, and a file cut short as when the PC stops.
    #[test]
    fn a_file_is_written_tidied_and_rescued() {
        crate::pic::init_thread();
        let Ok(_mf) = mf::Session::start() else {
            eprintln!("no Media Foundation here: not tested");
            return;
        };
        let d = std::env::temp_dir().join(format!("plume-snap-test-rec-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("work")).unwrap();
        let v = mf::Video { w: 320, h: 240, fps: 30, bits: 1_000_000 };
        let part = d.join("work").join("rec-A.part.mp4");
        let sink = mf::Sink::new(&part, &v, true, None).unwrap();
        let step = SECOND / 30;
        for n in 0..180i64 {
            let s = mf::sample_of(320 * 240 * 4, |b| {
                for (i, p) in b.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    *p = if (i as i64 % 320) < n { [0, 0, 255, 0] } else { [(i / 320) as u8, 80, 0, 0] };
                }
            })
            .unwrap();
            sink.picture(&s, n * step, step).unwrap();
            sink.sound(n * 1600, &[[500, -500]; 1600]).unwrap();
        }
        sink.finish().unwrap();
        let whole = std::fs::read(&part).unwrap();
        assert!(whole.windows(4).filter(|w| w == b"moof").count() >= 2, "in pieces");

        // the PC stops in the middle of the last piece
        let cut = whole.windows(4).rposition(|w| w == b"moof").unwrap() + 600;
        std::fs::write(d.join("work").join("rec-B.part.mp4"), &whole[..cut.min(whole.len())]).unwrap();
        std::fs::write(d.join("work").join("rec-C.part.mp4"), b"nothing").unwrap();
        // a bad place on the disk over the second piece: Windows' reader gives no picture at all
        let at = |kind: &[u8], n: usize| whole.windows(4).enumerate().filter(|(_, w)| *w == kind).nth(n).unwrap().0 - 4;
        let mut hurt = whole.clone();
        let from = at(b"moof", 1);
        let to = (from + 4096).min(hurt.len());
        hurt[from..to].fill(0);
        std::fs::write(d.join("work").join("rec-D.part.mp4"), &hurt).unwrap();
        eprintln!("read by Windows in spite of the hole: {:?}", look(&d.join("work").join("rec-D.part.mp4")));
        assert!(holds_a_piece(&d.join("work").join("rec-D.part.mp4")));
        // stopped in the middle of the first piece
        std::fs::write(d.join("work").join("rec-E.part.mp4"), &whole[..at(b"mdat", 0) + 300]).unwrap();
        assert!(!holds_a_piece(&d.join("work").join("rec-E.part.mp4")));

        let mut done = rescue(&d.join("work"), &d.join("out"));
        done.sort_by(|a, b| a.file.cmp(&b.file));
        eprintln!("{done:?}");
        assert!(std::fs::read(d.join("out").join("D.mp4")).unwrap() == hurt, "what cannot be read is kept as it is");
        assert!(!d.join("out").join("E.mp4").exists());
        assert_eq!(done.len(), 3, "{done:?}");
        assert_eq!((done[0].size, done[0].secs), ((320, 240), 6));
        assert!(done[1].secs >= 1 && done[1].secs < 6, "{:?}", done[1]);
        let tidy = std::fs::read(d.join("out").join("A.mp4")).unwrap();
        assert!(!tidy.windows(4).any(|w| w == b"moof"), "an ordinary file");
        assert_eq!(std::fs::read_dir(d.join("work")).unwrap().count(), 0, "nothing is left behind");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// More bytes than Windows' buffers can hold: an error, before anything is written.
    #[test]
    #[cfg(target_pointer_width = "64")]
    fn a_sample_too_large_is_refused() {
        if mf::present() {
            assert!(mf::sample_of(u32::MAX as usize + 1, |_| panic!("nothing to fill")).is_err());
        }
    }

    #[test]
    fn a_picture_is_left_out_when_too_many_wait() {
        let v = |w, h| mf::Video { w, h, fps: 60, bits: 0 };
        let of = |w: u64, h: u64, n: u64| w * h * 4 * n;
        let is = |w: u32, h: u32, n: u64, begun: bool| late((of(w as u64, h as u64, n), begun), &v(w, h), 7);
        assert!(!is(4096, 2304, 0, true) && !is(4096, 2304, 11, true) && is(4096, 2304, 12, true));
        assert!(!is(1920, 1080, 45, true) && is(1920, 1080, 60, true));
        assert!(!is(4096, 2304, 31, false) && is(4096, 2304, 32, false), "the encoder keeps some before it starts");
        assert!(!is(640, 360, 120, false));
        assert!(!late((of(4096, 2304, 100), false), &v(4096, 2304), 120), "it is never left without any");
    }

    /// Pictures given to Windows' own encoder, faster than it takes them: what waits is known, falls again, and a file
    /// where some are left out can be read.
    #[test]
    fn what_waits_for_the_encoder_is_known() {
        crate::pic::init_thread();
        let Ok(_mf) = mf::Session::start() else {
            eprintln!("no Media Foundation here: not tested");
            return;
        };
        let d = std::env::temp_dir().join(format!("plume-snap-test-late-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let v = mf::Video { w: 1280, h: 720, fps: 30, bits: 8_000_000 };
        let size = v.w as u64 * v.h as u64 * 4;
        let mut seed = 1u32;
        let noise: Vec<u8> = (0..size as usize / 4 + 64)
            .flat_map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                seed.to_le_bytes()
            })
            .collect();
        let sink = mf::Sink::new(&d.join("a"), &v, false, None).unwrap();
        let step = SECOND / 30;
        let give = |n: i64| {
            let s = mf::sample_of(size as usize, |b| b.copy_from_slice(&noise[n as usize % 64 * 4..][..size as usize])).unwrap();
            sink.picture(&s, n * step, step).unwrap();
        };
        // up to its first picture, one at a time
        let mut first = 0;
        while !sink.waiting().1 && first < 32 {
            give(first);
            first += 1;
            let begin = std::time::Instant::now();
            while !sink.waiting().1 && begin.elapsed() < Duration::from_millis(150) {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        assert!(sink.waiting().1 && first < 32, "fewer than 32 pictures start it: {first}");
        // then in a hurry
        let (mut given, mut most) = (0, 0);
        for n in first..first + 90 {
            // (4 at most here, and not `late`'s own limit: less memory for a test)
            if sink.waiting().0 < size * 4 {
                give(n);
                given += 1;
                most = most.max(sink.waiting().0);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let begin = std::time::Instant::now();
        while sink.waiting().0 > 0 && begin.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(10));
        }
        let last = sink.waiting().0;
        sink.finish().unwrap();
        eprintln!("started after {first}, {given} given of 90, {} waiting at most, {last} bytes at the end", most / size);
        assert!(given >= 4 && most <= size * 4 && last == 0);
        let (seen, long) = look(&d.join("a")).unwrap();
        assert!(seen == (v.w, v.h) && long > first * step, "{long}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A window of this test, plain blue, on a thread of its own until `f` ends. Never anything of the person's screen.
    fn with_window<T>(hidden: bool, f: impl FnOnce(isize) -> T) -> T {
        use windows::{
            Win32::{
                Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM},
                Graphics::Gdi::{CreateSolidBrush, InvalidateRect, RDW_ERASE, RDW_INVALIDATE, RDW_UPDATENOW, RedrawWindow},
                UI::WindowsAndMessaging::*,
            },
            core::w,
        };
        unsafe extern "system" fn proc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
            unsafe { DefWindowProcW(h, m, wp, lp) }
        }
        let (tell, told) = std::sync::mpsc::channel();
        let over = Arc::new(AtomicBool::new(false));
        let end = over.clone();
        let t = std::thread::spawn(move || unsafe {
            let class = w!("PlumeSnapRecordTest");
            let wc = WNDCLASSW { lpfnWndProc: Some(proc), lpszClassName: class, hbrBackground: CreateSolidBrush(COLORREF(0xC8_64_14)), ..Default::default() };
            RegisterClassW(&wc);
            let h =
                CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_APPWINDOW, class, w!("Plume Snap test"), WS_POPUP, 40, 40, 322, 242, None, None, None, None).unwrap();
            if hidden {
                SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE).unwrap();
            }
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            tell.send(h.0 as isize).unwrap();
            let mut m = MSG::default();
            while !end.load(Relaxed) {
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&m);
                }
                // (it draws again: pictures keep coming)
                let _ = InvalidateRect(Some(h), None, true);
                let _ = RedrawWindow(Some(h), None, None, RDW_INVALIDATE | RDW_ERASE | RDW_UPDATENOW);
                std::thread::sleep(Duration::from_millis(16));
            }
            let _ = DestroyWindow(h);
        });
        let r = f(told.recv().unwrap());
        over.store(true, Relaxed);
        t.join().unwrap();
        r
    }

    fn record_window(hwnd: isize, name: &str, d: &Path) -> Done {
        let w = Want {
            target: Target::Window { hwnd },
            size: (322, 242),
            fps: 30,
            quality: "normal".into(),
            pointer: false,
            sound: false,
            mic: false,
            work: d.join("work"),
            folder: d.join("out"),
            name: name.into(),
        };
        let ctl = Arc::new(Ctl::default());
        let c = ctl.clone();
        let t = std::thread::spawn(move || {
            crate::pic::init_thread();
            run(&w, &c)
        });
        let begin = std::time::Instant::now();
        while !t.is_finished() && ctl.length.load(Relaxed) < SECOND * 3 / 2 && begin.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(20));
        }
        ctl.stop();
        t.join().unwrap()
    }

    /// Windows' own parts stay in memory when the thread of a recording ends. Without `keep_parts` the second thread falls
    /// (when no other thread keeps them: this test alone), and the whole program with it.
    #[test]
    fn the_parts_of_windows_stay_after_a_recording() {
        crate::sys::keep_parts();
        for _ in 0..50 {
            let there = std::thread::spawn(|| {
                crate::pic::init_thread();
                windows::Graphics::Capture::GraphicsCaptureSession::IsSupported().unwrap_or(false)
            })
            .join()
            .unwrap();
            if !there {
                eprintln!("no capture here: not tested");
                return;
            }
            let part = unsafe { windows::Win32::System::LibraryLoader::GetModuleHandleW(windows::core::w!("GraphicsCapture.dll")) };
            assert!(part.is_ok(), "still there after the thread that used it");
        }
    }

    /// Windows.Graphics.Capture for real, on a window made here. One that forbids captures gives nothing of itself.
    #[test]
    fn a_real_window_is_recorded_and_a_protected_one_is_not() {
        crate::pic::init_thread();
        if !mf::present() || !windows::Graphics::Capture::GraphicsCaptureSession::IsSupported().unwrap_or(false) {
            eprintln!("no encoder or no capture here: not tested");
            return;
        }
        let d = std::env::temp_dir().join(format!("plume-snap-test-win-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let blue = |f: &Path| {
            let p = picture_of(f, 256).expect("a picture of the video");
            let (r, g, b) = p.at(p.w as i32 / 2, p.h as i32 / 2).unwrap();
            eprintln!("{}: {r} {g} {b}", f.display());
            b > 150 && r < 70 && (60..140).contains(&g)
        };
        let seen = with_window(false, |h| record_window(h, "seen", &d));
        assert_eq!((seen.size, seen.trouble), ((322, 242), None));
        assert!(seen.secs >= 1 && blue(seen.file.as_deref().unwrap()), "{seen:?}");
        let kept = with_window(true, |h| record_window(h, "kept", &d));
        assert!(kept.file.as_deref().is_none_or(|f| !blue(f)), "what forbids captures is not in the video");
        let _ = std::fs::remove_dir_all(&d);
    }
}
