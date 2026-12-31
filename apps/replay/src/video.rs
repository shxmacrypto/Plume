//! Plays a clip in the window. Nothing of Windows' own players is used: a person cuts by what is shown here, so each
//! place asked for must be that very picture, and a part must go round without a hole, which they do not give.
//!
//! Two threads for a clip, asleep when it is paused. One makes the pictures: the graphics card decodes them and makes
//! them as large as they are drawn. They pass through the memory, for Direct2D does not lend the device it draws a window
//! with: at their size on the screen it is 2 MB each in an ordinary window, not the 8 of the clip. The other thread gives
//! the sound to Windows and keeps the time: the pictures follow the place Windows says it is playing. Both count in the
//! time spent since the start of a [`State::run`], which goes on when a part starts again; [`place`] says where that is
//! in the clip.
//!
//! The file is read through a handle of our own that lets it be renamed or deleted, and closes when the player goes,
//! whatever the threads are doing.

use crate::{
    engine::{
        clock::{self, SECOND},
        mf,
    },
    pix::{self, Pix},
};
use plume_ui::{Canvas, Color, Rect};
use std::{
    collections::{BTreeMap, VecDeque},
    ffi::c_void,
    fs::File,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc, Condvar, Mutex, MutexGuard, Once, OnceLock, RwLock,
        atomic::{
            AtomicBool, AtomicI64, AtomicU64,
            Ordering::{Relaxed, SeqCst},
        },
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{E_FAIL, E_NOTIMPL, HMODULE, RECT, S_FALSE, S_OK, STG_E_INVALIDFUNCTION},
        Graphics::{
            Direct2D::{Common::*, *},
            Direct3D::D3D_DRIVER_TYPE_HARDWARE,
            Direct3D11::*,
            Dxgi::Common::*,
        },
        Media::{Audio::*, MediaFoundation::*},
        System::{
            Com::{StructuredStorage::PROPVARIANT, *},
            LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
            Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY, THREAD_PRIORITY_ABOVE_NORMAL, THREAD_PRIORITY_HIGHEST},
        },
    },
    core::{GUID, HRESULT, IUnknown, Interface, Result, implement, s, w},
};
use windows_numerics::Matrix3x2;

/// Two times closer than this are the same picture (files count in other units than we do).
const NEAR: i64 = SECOND / 2000;
/// A wish that is overtaken by another one is still shown when it is found within this time: something moves under the
/// pointer, and nothing queues.
const PATIENCE: Duration = Duration::from_millis(120);

// ───────────────────────── the player, for the pages ─────────────────────────

pub struct Player {
    desk: Arc<Desk>,
    file: Arc<Hold>,
    /// The picture drawn last, on the window's surface.
    copy: Option<(ID2D1Bitmap, u64)>,
}

impl Player {
    /// Opens a clip, paused on its first picture. `wake` is called from another thread when there is something to draw.
    pub fn open(path: &Path, wake: impl Fn() + Send + Sync + 'static) -> Player {
        // (the first run, whose picture is still to be found)
        let state = Mutex::new(State { run: 1, ..Default::default() });
        let desk = Arc::new(Desk { state, bell: Condvar::new(), wake: Box::new(wake) });
        let file = Hold::new(path);
        #[cfg(feature = "test-hook")]
        if crate::thumbs::is_made_up(path) {
            // (a clip of the made-up library: one picture of it, a small one at first, and a clock that runs)
            {
                let mut st = desk.lock();
                st.film = Some(Facts { secs: 60 * SECOND, w: 1920, h: 1080, step: SECOND / 60 });
                (st.out, st.sure) = (vec![Arc::default()], u64::MAX);
            }
            let (d, p) = (desk.clone(), path.to_path_buf());
            let draw = move || {
                for (stamp, w, h) in [(1, 480, 270), (2, 1920, 1080)] {
                    let Some(pix) = crate::thumbs::made_up(&p, 0.0, w, h).filter(|_| !d.lock().quit) else { return };
                    {
                        let mut st = d.lock();
                        st.out[0] = Arc::new(Mutex::new(pix));
                        st.pics = [Pic { slot: 0, u: i64::MIN, at: 0, stamp, size: (w, h) }].into();
                    }
                    (d.wake)();
                }
            };
            let _ = std::thread::Builder::new().name("clip pictures".into()).spawn(draw);
            let d = desk.clone();
            let _ = std::thread::Builder::new().name("clip sound".into()).spawn(move || conduct(&d, None));
            return Player { desk, file, copy: None };
        }
        let (d, f) = (desk.clone(), file.clone());
        let first = std::thread::Builder::new().name("clip pictures".into()).spawn(move || pictures(&d, &f));
        let (d, f) = (desk.clone(), file.clone());
        let second = std::thread::Builder::new().name("clip sound".into()).spawn(move || conduct(&d, Some(&f)));
        if first.is_err() || second.is_err() {
            desk.lock().dead = true;
        }
        Player { desk, file, copy: None }
    }

    /// It can play (false: not yet).
    pub fn ready(&self) -> bool {
        let st = self.desk.lock();
        st.film.is_some() && !st.dead
    }

    /// It never will: the file is damaged, or Windows cannot play it.
    pub fn failed(&self) -> bool {
        self.desk.lock().dead
    }

    /// Goes on from where it is; from the start when it was at the end, or out of the part that is played.
    pub fn play(&mut self) {
        let mut st = self.desk.lock();
        if st.play && !st.drag {
            return;
        }
        let t = st.at();
        let from = match (st.part, st.film) {
            (Some((a, b)), _) if t < a - NEAR || t >= b - NEAR => a,
            (None, Some(f)) if t >= f.secs - f.step / 2 => 0,
            _ => t,
        };
        if from != t || st.run_part != st.part {
            st.begin(from);
        }
        (st.play, st.drag) = (true, false);
        self.desk.bell.notify_all();
    }

    pub fn pause(&mut self) {
        let mut st = self.desk.lock();
        if st.play {
            st.play = false;
            st.hold();
            self.desk.bell.notify_all();
        }
    }

    pub fn playing(&self) -> bool {
        let st = self.desk.lock();
        st.play && !st.dead
    }

    /// Where it is, in seconds.
    pub fn at(&self) -> f64 {
        secs(self.desk.lock().at())
    }

    /// The time of the picture that is drawn, as the file counts it: for [`still`]. None: nothing is seen yet.
    pub fn shown(&self) -> Option<i64> {
        self.desk.lock().shown.map(|p| p.at)
    }

    /// How long it is (0: not known yet).
    pub fn secs(&self) -> f64 {
        self.desk.lock().film.map_or(0.0, |f| secs(f.secs))
    }

    /// The size of its pictures (that of most screens until it is known).
    pub fn size(&self) -> (u32, u32) {
        self.desk.lock().film.map_or((1920, 1080), |f| (f.w, f.h))
    }

    /// Goes to this very picture, and goes on from there if it was playing.
    pub fn seek(&mut self, t: f64) {
        self.go(t, false);
    }

    /// The same while something is dragged: the last place asked for is the only one that counts, and nothing is heard
    /// until [`Player::seek`] (or [`Player::play`]) says that it is over.
    pub fn glance(&mut self, t: f64) {
        self.go(t, true);
    }

    fn go(&mut self, t: f64, drag: bool) {
        let mut st = self.desk.lock();
        let mut t = units(t);
        // (while a part plays, the player never leaves it)
        if let Some((a, b)) = st.part.filter(|_| st.play && !drag)
            && !(a..b).contains(&t)
        {
            t = a;
        }
        let was = std::mem::replace(&mut st.drag, drag);
        // (already there: the drag ends where it was)
        if st.goal != Goal::At(t) || !matches!(st.clock, Clock::Held(0)) || (st.play && !drag && st.run_part != st.part) {
            st.begin(t);
        } else if was == drag {
            return;
        }
        self.desk.bell.notify_all();
    }

    /// Pauses, and goes `by` pictures further (or back).
    pub fn step(&mut self, by: i32) {
        self.pause();
        let mut st = self.desk.lock();
        if by == 0 || st.film.is_none() {
            return;
        }
        st.drag = false;
        if st.sure == u64::MAX {
            let t = st.at() + by as i64 * SECOND / 60;
            st.begin(t.max(0));
            return;
        }
        if let Goal::Step { from, by: n } = st.goal
            && !st.found()
        {
            // (keys come faster than the pictures: they add up)
            st.goal = Goal::Step { from, by: n.saturating_add(by) };
            st.run += 1;
        } else if let Some(i) = st.now().filter(|_| st.found()) {
            let was = st.pics[i].at;
            let next = usize::try_from(i as i64 + by as i64).ok().and_then(|i| st.pics.get(i)).copied();
            // (the next one of a part that goes round is its first: that is not further)
            match next.filter(|p| (p.at > was) == (by > 0)) {
                Some(p) => st.clock = Clock::Held(p.u),
                None => {
                    st.begin(was);
                    st.goal = Goal::Step { from: was, by };
                }
            }
        } else {
            let from = st.from;
            st.begin(from);
            st.goal = Goal::Step { from, by };
        }
        self.desk.bell.notify_all();
    }

    /// Plays only this part, over and over (None: all of it, once).
    pub fn between(&mut self, part: Option<(f64, f64)>) {
        let part = part.map(|(a, b)| (units(a), units(b))).filter(|(a, b)| b - a > SECOND / 50);
        let mut st = self.desk.lock();
        if st.part == part {
            return;
        }
        st.part = part;
        if st.play {
            let t = st.at();
            st.begin(part.filter(|(a, b)| !(*a..*b).contains(&t)).map_or(t, |p| p.0));
            self.desk.bell.notify_all();
        }
    }

    /// 0 to 100.
    pub fn volume(&mut self, v: u32) {
        let g = gain(v);
        let mut st = self.desk.lock();
        if st.gain != Some(g) {
            st.gain = Some(g);
            self.desk.bell.notify_all();
        }
    }

    /// What it is doing, for the tests.
    #[cfg(feature = "test-hook")]
    pub fn describe(&self) -> serde_json::Value {
        let st = self.desk.lock();
        serde_json::json!({
            "at": secs(st.at()), "shown": st.shown.map(|p| secs(p.at)), "found": st.found(), "play": st.play, "failed": st.dead,
            "going": matches!(st.clock, Clock::Going { .. }), "secs": st.film.map(|f| secs(f.secs)), "size": st.film.map(|f| (f.w, f.h)),
            "ready": st.pics.len(), "places": st.out.len(), "drawn": st.shown.map(|p| p.size),
        })
    }

    /// Draws the picture in `r`, whole, with round corners. True while it moves: another image is wanted.
    pub fn paint(&mut self, c: &mut Canvas, r: Rect, radius: f32) -> bool {
        if new_surface(c, SURFACE) {
            self.copy = None;
        }
        let (what, at, moving) = {
            let mut st = self.desk.lock();
            let at = inside(r, st.film.map_or((16, 9), |f| (f.w, f.h)), c.scale());
            let want = ((at.w * c.scale()).round().max(1.0) as u32, (at.h * c.scale()).round().max(1.0) as u32);
            let mut news = false;
            if st.want.is_none_or(|w| w.0 != want) && !r.is_empty() {
                st.want = Some((want, Instant::now()));
                news = true;
            }
            // (its own picture once it is found; the one before it, or the nearest found so far, until then)
            let p = if st.found() { st.now().map(|i| st.pics[i]) } else { st.stand };
            if p.is_some() && st.shown != p {
                st.shown = p;
                news = true;
            }
            if news && matches!(st.clock, Clock::Held(_)) {
                // (the place of the one before is free: a picture may wait for it)
                self.desk.bell.notify_all();
            }
            let what = st.shown.and_then(|p| Some((p, st.out.get(p.slot)?.clone())));
            (what, at, matches!(st.clock, Clock::Going { .. }) && st.play)
        };
        if r.is_empty() {
            return moving;
        }
        if at != r || what.is_none() {
            c.fill_round(r, radius, Color::hex(0));
        }
        let Some((p, pix)) = what else { return moving };
        let rt = c.target();
        if self.copy.as_ref().is_none_or(|k| k.1 != p.stamp)
            && let Ok(pix) = pix.lock()
        {
            let same = self.copy.take().filter(|k| unsafe { k.0.GetPixelSize() } == D2D_SIZE_U { width: pix.w, height: pix.h });
            let b = match same {
                Some((b, _)) if unsafe { b.CopyFromMemory(None, pix.px.as_ptr() as _, pix.w * 4) }.is_ok() => Some(b),
                _ => pix::upload(&rt, &pix),
            };
            self.copy = b.map(|b| (b, p.stamp));
        }
        if let Some((b, _)) = &self.copy {
            lay(&rt, b, r, at, radius);
        }
        moving
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.desk.lock().quit = true;
        self.desk.bell.notify_all();
        // (at once: the threads find it closed, and end)
        self.file.close();
    }
}

const SURFACE: u64 = 1 << 61 | 0x5650;

/// True for the first image drawn on a surface: the bitmaps of the one before are worth nothing (the graphics card was
/// reset, its driver was updated).
pub fn new_surface(c: &mut Canvas, key: u64) -> bool {
    let mut new = false;
    // (the canvas forgets its pictures with its surface, and asks for them again)
    c.image(key, Rect::default(), 0.0, || {
        new = true;
        None
    });
    new
}

/// The whole picture in `r`, in the middle, on real pixels. One that nearly fills it fills it: a thin black line is worse
/// than a hundredth of its shape.
fn inside(r: Rect, (w, h): (u32, u32), scale: f32) -> Rect {
    let k = (r.w / w.max(1) as f32).min(r.h / h.max(1) as f32);
    let (pw, ph) = (w as f32 * k, h as f32 * k);
    if r.w - pw < (r.w * 0.01).max(1.5) && r.h - ph < (r.h * 0.01).max(1.5) {
        return r;
    }
    let snap = |v: f32| (v * scale).round() / scale;
    let (x, y) = (snap(r.x + (r.w - pw) / 2.0), snap(r.y + (r.h - ph) / 2.0));
    Rect { x, y, w: snap(pw), h: snap(ph) }
}

/// Draws a picture over `at`, seen through `r` and its round corners.
fn lay(rt: &ID2D1RenderTarget, b: &ID2D1Bitmap, r: Rect, at: Rect, radius: f32) {
    unsafe {
        let s = b.GetSize();
        let (kx, ky) = (at.w / s.width.max(1.0), at.h / s.height.max(1.0));
        let look = D2D1_BRUSH_PROPERTIES { opacity: 1.0, transform: Matrix3x2 { M11: kx, M12: 0.0, M21: 0.0, M22: ky, M31: at.x, M32: at.y } };
        let (mut dpi, mut other) = (96.0, 96.0);
        rt.GetDpi(&mut dpi, &mut other);
        // (much smaller than it is: several points of it for each one drawn, or thin lines flicker)
        let small = kx * dpi / 96.0 < 0.7;
        let brush = rt.cast::<ID2D1DeviceContext>().and_then(|dc| {
            let how = D2D1_BITMAP_BRUSH_PROPERTIES1 {
                extendModeX: D2D1_EXTEND_MODE_CLAMP,
                extendModeY: D2D1_EXTEND_MODE_CLAMP,
                interpolationMode: if small { D2D1_INTERPOLATION_MODE_MULTI_SAMPLE_LINEAR } else { D2D1_INTERPOLATION_MODE_LINEAR },
            };
            dc.CreateBitmapBrush(b, Some(&how), Some(&look))
        });
        let Ok(brush) = brush else {
            return crate::draw::place(rt, b, r, at, radius, 1.0);
        };
        if at != r {
            rt.PushAxisAlignedClip(&crate::draw::rf(at), D2D1_ANTIALIAS_MODE_ALIASED);
        }
        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: crate::draw::rf(r), radiusX: radius, radiusY: radius }, &brush);
        if at != r {
            rt.PopAxisAlignedClip();
        }
    }
}

fn secs(t: i64) -> f64 {
    t as f64 / SECOND as f64
}

fn units(t: f64) -> i64 {
    if t.is_finite() { (t.clamp(0.0, 1e6) * SECOND as f64).round() as i64 } else { 0 }
}

/// How strong the sound is for a volume of 0 to 100. Ten decibels sound half as loud: half the way gives that.
fn gain(v: u32) -> f32 {
    (v.min(100) as f32 / 100.0).powf(1.661)
}

/// Where the player is in the clip when `u` was played since the start of a run at `from`: a part starts again.
fn place(from: i64, part: Option<(i64, i64)>, u: i64) -> i64 {
    match part {
        Some((a, b)) if from + u >= b && b > a => a + (from + u - b) % (b - a),
        _ => from + u,
    }
}

// ───────────────────────── what the threads share ─────────────────────────

struct Desk {
    state: Mutex<State>,
    bell: Condvar,
    wake: Box<dyn Fn() + Send + Sync>,
}

impl Desk {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn wait<'a>(&self, st: MutexGuard<'a, State>, most: Option<Duration>) -> MutexGuard<'a, State> {
        match most {
            Some(d) => self.bell.wait_timeout(st, d).unwrap_or_else(|e| e.into_inner()).0,
            None => self.bell.wait(st).unwrap_or_else(|e| e.into_inner()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Facts {
    secs: i64,
    w: u32,
    h: u32,
    /// The usual time between two pictures.
    step: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Goal {
    At(i64),
    Step { from: i64, by: i32 },
}

impl Default for Goal {
    fn default() -> Self {
        Goal::At(0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Clock {
    /// Stopped after so much of the run.
    Held(i64),
    /// `u` of the run was played at the time `q` of the PC's clock, and it goes on so fast (in thousandths).
    Going { u: i64, q: i64, pace: i64 },
}

impl Default for Clock {
    fn default() -> Self {
        Clock::Held(0)
    }
}

impl Clock {
    fn at(&self, now: i64) -> i64 {
        match *self {
            Clock::Held(u) => u,
            Clock::Going { u, q, pace } => u + (now - q).max(0) * pace / 1000,
        }
    }
}

/// A picture ready to be drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pic {
    slot: usize,
    /// When it comes, in the time of the run, and in that of the clip.
    u: i64,
    at: i64,
    stamp: u64,
    size: (u32, u32),
}

#[derive(Default)]
struct State {
    quit: bool,
    dead: bool,
    film: Option<Facts>,
    // what is wanted
    /// Goes up each time the player goes somewhere: what was made for another one is late.
    run: u64,
    goal: Goal,
    /// Where the run starts in the clip, and the part it goes round.
    from: i64,
    run_part: Option<(i64, i64)>,
    part: Option<(i64, i64)>,
    play: bool,
    drag: bool,
    gain: Option<f32>,
    // the time
    clock: Clock,
    /// Goes up each time the clock is stopped or moved by the person.
    beat: u64,
    // the pictures
    /// In the order of their times, some of them already past: one goes back to them at once.
    pics: VecDeque<Pic>,
    /// The run whose picture at its start is found.
    sure: u64,
    /// Drawn until then.
    stand: Option<Pic>,
    shown: Option<Pic>,
    /// The places pictures are left in.
    out: Vec<Arc<Mutex<Pix>>>,
    /// How large they are drawn, in pixels, and since when.
    want: Option<((u32, u32), Instant)>,
}

impl State {
    /// Goes to `t`.
    fn begin(&mut self, t: i64) {
        let t = self.film.map_or(t, |f| t.min(f.secs));
        self.run += 1;
        self.beat += 1;
        (self.goal, self.from) = (Goal::At(t), t);
        self.run_part = self.part.filter(|(a, b)| (*a..*b).contains(&t));
        self.clock = Clock::Held(0);
        // (the last one drawn stays until there is a better one)
        self.stand = self.shown;
        self.pics.clear();
    }

    fn u(&self) -> i64 {
        let u = self.clock.at(clock::now());
        match self.last() {
            Some(end) => u.min(end),
            None => u,
        }
    }

    /// The length of the run (None: it goes round).
    fn last(&self) -> Option<i64> {
        self.film.filter(|_| self.run_part.is_none()).map(|f| f.secs - self.from)
    }

    fn at(&self) -> i64 {
        let t = match self.goal {
            Goal::Step { from, by } if !self.found() => from + by as i64 * self.film.map_or(0, |f| f.step),
            _ => place(self.from, self.run_part, self.u()),
        };
        t.clamp(0, self.film.map_or(i64::MAX, |f| f.secs))
    }

    /// The picture at the start of the run is there. (A made-up clip has only one.)
    fn found(&self) -> bool {
        self.sure == self.run || self.sure == u64::MAX
    }

    /// Stops the clock where it is.
    fn hold(&mut self) {
        self.clock = Clock::Held(self.u());
        self.beat += 1;
    }

    /// Which picture it is time for.
    fn now(&self) -> Option<usize> {
        let u = self.u();
        self.pics.iter().rposition(|p| p.u <= u + NEAR).or(if self.pics.is_empty() { None } else { Some(0) })
    }

    /// A place for a new picture among `most`: one that is not used, or a new one (its number is then past the last).
    fn free(&self, most: usize) -> Option<usize> {
        let used = |i: usize| self.pics.iter().chain(&self.stand).chain(&self.shown).any(|p| p.slot == i);
        (0..self.out.len()).find(|i| !used(*i)).or_else(|| (self.out.len() < most).then_some(self.out.len()))
    }

    /// Lets the pictures go that are past, but the last few.
    fn trim(&mut self, behind: usize) {
        while let Some(i) = self.now()
            && i > behind
        {
            self.pics.pop_front();
        }
    }
}

// ───────────────────────── the file ─────────────────────────

/// The clip's file. It never stands in the way of who renames or deletes it. It is opened by the first thread that
/// reads it: a disk may be slow to wake up.
pub struct Hold {
    path: PathBuf,
    once: Once,
    file: RwLock<Option<File>>,
    len: AtomicI64,
    shut: AtomicBool,
    /// The disk refused: it is not a clip that ends early.
    broken: AtomicBool,
    /// The bytes Windows read since it was last asked for something.
    read: AtomicU64,
}

impl Hold {
    pub fn new(path: &Path) -> Arc<Hold> {
        let no = || AtomicBool::new(false);
        let (file, len, read) = (RwLock::new(None), AtomicI64::new(0), AtomicU64::new(0));
        Arc::new(Hold { path: path.into(), once: Once::new(), file, len, shut: no(), broken: no(), read })
    }

    fn open(&self) -> bool {
        use std::os::windows::fs::OpenOptionsExt;
        self.once.call_once(|| {
            // (FILE_SHARE_READ, WRITE and DELETE)
            let f = std::fs::OpenOptions::new().read(true).share_mode(7).open(&self.path).ok();
            self.len.store(f.as_ref().and_then(|f| f.metadata().ok()).map_or(0, |m| m.len() as i64), Relaxed);
            let mut mine = self.file.write().unwrap_or_else(|e| e.into_inner());
            if !self.shut.load(SeqCst) {
                *mine = f;
            }
        });
        self.file.read().is_ok_and(|f| f.is_some())
    }

    /// Lets the file go. (A read that is going on ends first; on a disk that does not answer, nothing waits for it.)
    fn close(self: &Arc<Hold>) {
        self.shut.store(true, SeqCst);
        for _ in 0..100 {
            if let Ok(mut f) = self.file.try_write() {
                *f = None;
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let me = self.clone();
        let _ = std::thread::Builder::new().spawn(move || *me.file.write().unwrap_or_else(|e| e.into_inner()) = None);
    }

    fn bytes(&self, at: u64, to: &mut [u8]) -> std::io::Result<usize> {
        use std::os::windows::fs::FileExt;
        let f = self.file.read().unwrap_or_else(|e| e.into_inner());
        let Some(f) = f.as_ref() else { return Err(std::io::ErrorKind::NotConnected.into()) };
        let mut n = 0;
        while n < to.len() {
            match f.seek_read(&mut to[n..], at + n as u64) {
                Ok(0) => break,
                Ok(k) => n += k,
                Err(e) => {
                    self.broken.store(true, Relaxed);
                    return Err(e);
                }
            }
        }
        Ok(n)
    }
}

/// The same file as Media Foundation wants it.
#[implement(IStream)]
struct Reading {
    file: Arc<Hold>,
    at: AtomicI64,
    /// Where names of boxes are that are read as "free": a place left empty.
    hidden: Arc<[u64]>,
}

impl ISequentialStream_Impl for Reading_Impl {
    fn Read(&self, to: *mut c_void, n: u32, read: *mut u32) -> HRESULT {
        if to.is_null() {
            return E_FAIL;
        }
        let at = self.at.load(Relaxed);
        // SAFETY: the caller's room for `n` bytes; cleared first, for it may never have been written
        let room = unsafe {
            std::ptr::write_bytes(to as *mut u8, 0, n as usize);
            std::slice::from_raw_parts_mut(to as *mut u8, n as usize)
        };
        let Ok(k) = self.file.bytes(at.max(0) as u64, room) else { return E_FAIL };
        // (in some damaged files Windows reads the same place again and again, for ever: it is told that it cannot)
        if self.file.read.fetch_add(k as u64, Relaxed) > (self.file.len.load(Relaxed) as u64).saturating_mul(8).saturating_add(64 << 20) {
            return E_FAIL;
        }
        for p in self.hidden.iter() {
            for (i, v) in (*p..).zip(b"free") {
                if let Some(b) = i.checked_sub(at.max(0) as u64).and_then(|i| room[..k].get_mut(i as usize)) {
                    *b = *v;
                }
            }
        }
        self.at.store(at + k as i64, Relaxed);
        if !read.is_null() {
            unsafe { *read = k as u32 };
        }
        if k == n as usize { S_OK } else { S_FALSE }
    }
    fn Write(&self, _: *const c_void, _: u32, _: *mut u32) -> HRESULT {
        STG_E_INVALIDFUNCTION
    }
}

impl IStream_Impl for Reading_Impl {
    fn Seek(&self, by: i64, from: STREAM_SEEK, now: *mut u64) -> Result<()> {
        let from = match from {
            STREAM_SEEK_CUR => self.at.load(Relaxed),
            STREAM_SEEK_END => self.file.len.load(Relaxed),
            _ => 0,
        };
        let at = from.checked_add(by).filter(|v| *v >= 0).ok_or(STG_E_INVALIDFUNCTION)?;
        self.at.store(at, Relaxed);
        if !now.is_null() {
            unsafe { *now = at as u64 };
        }
        Ok(())
    }
    fn SetSize(&self, _: u64) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn CopyTo(&self, _: windows::core::Ref<'_, IStream>, _: u64, _: *mut u64, _: *mut u64) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Commit(&self, _: &STGC) -> Result<()> {
        Ok(())
    }
    fn Revert(&self) -> Result<()> {
        Ok(())
    }
    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn Stat(&self, s: *mut STATSTG, _: &STATFLAG) -> Result<()> {
        if s.is_null() {
            return Err(E_FAIL.into());
        }
        unsafe { s.write(STATSTG { r#type: STGTY_STREAM.0 as u32, cbSize: self.file.len.load(Relaxed) as u64, grfMode: STGM_READ, ..Default::default() }) };
        Ok(())
    }
    fn Clone(&self) -> Result<IStream> {
        Ok(Reading { file: self.file.clone(), at: AtomicI64::new(self.at.load(Relaxed)), hidden: self.hidden.clone() }.into())
    }
}

/// Windows' own reader over it (`sound`: with the first sound only).
pub fn reader(file: &Arc<Hold>, how: &IMFAttributes, sound: bool) -> Result<IMFSourceReader> {
    // (found when they are needed: some editions of Windows do not have these libraries)
    type Out = *mut *mut c_void;
    type Two = (unsafe extern "system" fn(*mut c_void, Out) -> HRESULT, unsafe extern "system" fn(*mut c_void, *mut c_void, Out) -> HRESULT);
    static API: OnceLock<Option<Two>> = OnceLock::new();
    let api = API.get_or_init(|| unsafe {
        let plat = LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let rw = LoadLibraryExW(w!("mfreadwrite.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        // SAFETY: the signatures Windows documents for these names; the libraries are never unloaded
        #[allow(clippy::missing_transmute_annotations)]
        Some((
            std::mem::transmute(GetProcAddress(plat, s!("MFCreateMFByteStreamOnStreamEx"))?),
            std::mem::transmute(GetProcAddress(rw, s!("MFCreateSourceReaderFromByteStream"))?),
        ))
    });
    let Some((stream, reader)) = api else { return Err(MF_E_PLATFORM_NOT_INITIALIZED.into()) };
    if !file.open() {
        return Err(MF_E_NOT_FOUND.into());
    }
    file.read.store(0, Relaxed);
    let hidden = if sound { others(file) } else { vec![] };
    let from: IStream = Reading { file: file.clone(), at: AtomicI64::new(0), hidden: hidden.into() }.into();
    unsafe {
        let mut p = std::ptr::null_mut();
        stream(from.as_raw(), &mut p).ok()?;
        // SAFETY: both functions gave their reference away when they succeeded
        let bytes = IMFByteStream::from_raw(p);
        if let Ok(a) = bytes.cast::<IMFAttributes>() {
            let _ = a.SetString(&MF_BYTESTREAM_CONTENT_TYPE, w!("video/mp4"));
        }
        let mut p = std::ptr::null_mut();
        reader(bytes.as_raw(), how.as_raw(), &mut p).ok()?;
        Ok(IMFSourceReader::from_raw(p))
    }
}

fn length(r: &IMFSourceReader) -> i64 {
    let v = unsafe { r.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION) };
    v.ok().and_then(|v: PROPVARIANT| u64::try_from(&v).ok()).map_or(0, |d| d.min(i64::MAX as u64 / 4) as i64)
}

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

/// The sound of a file whose [`others`] are hidden. (Several in one written little by little: Windows gives them from the
/// last one to the first.)
fn sound_of(r: &IMFSourceReader) -> Result<u32> {
    let sound = |t: IMFMediaType| unsafe { t.GetGUID(&MF_MT_MAJOR_TYPE) }.is_ok_and(|k| k == MFMediaType_Audio);
    let all = (0..64).map(|i| (i, unsafe { r.GetNativeMediaType(i, 0) }));
    let all = all.take_while(|(_, t)| !matches!(t, Err(e) if e.code() == MF_E_INVALIDSTREAMNUMBER));
    all.filter_map(|(i, t)| t.ok().filter(|t| sound(t.clone())).map(|_| i)).last().ok_or(MF_E_INVALIDSTREAMNUMBER.into())
}

/// The boxes of an MP4 file between two places: their name, where they start, where what is in them starts and ends.
fn boxes(file: &Hold, from: u64, to: u64) -> Vec<([u8; 4], u64, u64, u64)> {
    let (mut at, mut out) = (from, vec![]);
    while at + 8 <= to && out.len() < 1000 {
        let mut h = [0u8; 16];
        if file.bytes(at, &mut h).is_err() {
            break;
        }
        let [a, b, c, d, n0, n1, n2, n3, long @ ..] = h;
        let (size, head) = match u32::from_be_bytes([a, b, c, d]) as u64 {
            0 => (to - at, 8),
            1 => (u64::from_be_bytes(long), 16),
            n => (n, 8),
        };
        let Some(end) = at.checked_add(size).filter(|e| size >= head && *e <= to) else { break };
        out.push(([n0, n1, n2, n3], at, at + head, end));
        at = end;
    }
    out
}

/// Where the names of the tracks of the other sounds are. Windows does not say which sound is the first of the file, and
/// gives its last one (the microphone alone) when it is asked for "the first": it is shown a file that has only one.
fn others(file: &Hold) -> Vec<u64> {
    let len = file.len.load(Relaxed) as u64;
    let inside = |name: &[u8; 4], from, to| boxes(file, from, to).into_iter().find(|b| b.0 == *name);
    let Some(index) = inside(b"moov", 0, len) else { return vec![] };
    let all = boxes(file, index.2, index.3);
    // (written little by little: its pieces speak of each track)
    if all.iter().any(|b| &b.0 == b"mvex") {
        return vec![];
    }
    let sound = |b: &([u8; 4], u64, u64, u64)| {
        let mut kind = [0; 4];
        let of = (&b.0 == b"trak").then(|| inside(b"mdia", b.2, b.3)).flatten().and_then(|m| inside(b"hdlr", m.2, m.3));
        of.is_some_and(|h| file.bytes(h.2 + 8, &mut kind).is_ok()) && &kind == b"soun"
    };
    all.iter().filter(|b| sound(b)).skip(1).map(|b| b.1 + 4).collect()
}

fn only(r: &IMFSourceReader, stream: u32) -> Result<()> {
    unsafe {
        r.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
        r.SetStreamSelection(stream, true)
    }
}

/// The next piece of a stream. None: it is over.
fn piece(file: &Hold, r: &IMFSourceReader, stream: u32) -> Result<Option<(IMFSample, i64)>> {
    // (a reader may answer with nothing a few times; a damaged file must not make it do so for ever)
    for _ in 0..500 {
        file.read.store(0, Relaxed);
        let (mut flags, mut at, mut s) = (0u32, 0i64, None);
        unsafe { r.ReadSample(stream, 0, None, Some(&mut flags), Some(&mut at), Some(&mut s))? };
        if let Some(s) = s {
            return Ok(Some((s, at)));
        }
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            return Ok(None);
        }
        if flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
            break;
        }
    }
    Err(MF_E_INVALID_STREAM_DATA.into())
}

// ───────────────────────── its pictures ─────────────────────────

/// The graphics card, for the pictures of a clip.
pub struct Gpu {
    dev: ID3D11Device,
    ctx: ID3D11DeviceContext,
    vdev: ID3D11VideoDevice,
    vctx: ID3D11VideoContext,
    manager: IMFDXGIDeviceManager,
    /// What turns decoded pictures into ordinary ones, made for one size of them.
    tools: Mutex<Option<Tools>>,
}

struct Tools {
    size: (u32, u32, u32, u32),
    all: ID3D11VideoProcessorEnumerator,
    p: ID3D11VideoProcessor,
    /// Where the picture goes, and where the processor reads it.
    to: ID3D11Texture2D,
    view: ID3D11VideoProcessorOutputView,
    near: ID3D11Texture2D,
}

impl Gpu {
    /// (Not with a low priority: beside a heavy game nothing would be decoded, see `export::encoded`.)
    pub fn new() -> Result<Gpu> {
        unsafe {
            let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
            let (mut dev, mut ctx) = (None, None);
            // (the first card is the one of the main screen: on a laptop with two, the game's is left alone)
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))?;
            let (dev, ctx) = (dev.ok_or(E_FAIL)?, ctx.ok_or(E_FAIL)?);
            // (the decoder uses it from threads of its own)
            let _ = ctx.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
            let manager = mf::manager(&dev.cast::<IUnknown>()?)?;
            Ok(Gpu { vdev: dev.cast()?, vctx: ctx.cast()?, dev, ctx, manager, tools: Mutex::new(None) })
        }
    }

    /// The card is no longer there (its driver was updated, it was reset).
    fn lost(&self) -> bool {
        unsafe { self.dev.GetDeviceRemovedReason() }.is_err()
    }

    fn texture(&self, w: u32, h: u32, usage: D3D11_USAGE) -> Result<ID3D11Texture2D> {
        let read = usage == D3D11_USAGE_STAGING;
        let d = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: usage,
            BindFlags: if read { 0 } else { (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32 },
            CPUAccessFlags: if read { D3D11_CPU_ACCESS_READ.0 as u32 } else { 0 },
            ..Default::default()
        };
        let mut t = None;
        unsafe { self.dev.CreateTexture2D(&d, None, Some(&mut t))? };
        t.ok_or_else(|| E_FAIL.into())
    }

    /// A decoded picture in the PC's memory, `w` × `h`.
    fn read(&self, shot: &Shot, w: u32, h: u32, out: &mut Pix) -> Result<()> {
        unsafe {
            let buf: IMFDXGIBuffer = shot.sample.GetBufferByIndex(0)?.cast()?;
            let mut raw = std::ptr::null_mut();
            buf.GetResource(&ID3D11Texture2D::IID, &mut raw)?;
            // SAFETY: GetResource succeeded and gave this reference away
            let from = ID3D11Texture2D::from_raw(raw);
            let slice = buf.GetSubresourceIndex()?;
            let mut d = D3D11_TEXTURE2D_DESC::default();
            from.GetDesc(&mut d);
            let size = (d.Width, d.Height, w, h);
            let mut tools = self.tools.lock().unwrap_or_else(|e| e.into_inner());
            if tools.as_ref().is_none_or(|t| t.size != size) {
                *tools = Some(self.tools(size)?);
            }
            let Some(t) = tools.as_ref() else { return Err(E_FAIL.into()) };
            let s = &shot.shape;
            let part = RECT { left: s.x as i32, top: s.y as i32, right: (s.x + s.w).min(d.Width) as i32, bottom: (s.y + s.h).min(d.Height) as i32 };
            self.vctx.VideoProcessorSetStreamSourceRect(&t.p, 0, true, Some(&part));
            // (bits: usage, range, matrix, xvYCC, nominal range: 1 the usual one of videos, 2 all of it)
            let bits = (s.bt709 as u32) << 2 | if s.full { 2 } else { 1 } << 4;
            self.vctx.VideoProcessorSetStreamColorSpace(&t.p, 0, &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: bits });
            let mut input = None;
            let d = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                FourCC: 0,
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: slice } },
            };
            self.vdev.CreateVideoProcessorInputView(&from, &t.all, &d, Some(&mut input))?;
            let mut stream = [D3D11_VIDEO_PROCESSOR_STREAM { Enable: true.into(), pInputSurface: std::mem::ManuallyDrop::new(input), ..Default::default() }];
            let r = self.vctx.VideoProcessorBlt(&t.p, &t.view, 0, &stream);
            std::mem::ManuallyDrop::drop(&mut stream[0].pInputSurface);
            r?;
            self.ctx.CopyResource(&t.near, &t.to);
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            self.ctx.Map(&t.near, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            (out.w, out.h) = (w, h);
            out.px.resize(w as usize * h as usize * 4, 0);
            for (y, row) in out.px.chunks_exact_mut(w as usize * 4).enumerate() {
                // SAFETY: a row of the texture, mapped until Unmap
                row.copy_from_slice(std::slice::from_raw_parts((m.pData as *const u8).add(y * m.RowPitch as usize), row.len()));
            }
            self.ctx.Unmap(&t.near, 0);
            out.px.as_chunks_mut::<4>().0.iter_mut().for_each(|q| q[3] = 255);
            Ok(())
        }
    }

    fn tools(&self, size: (u32, u32, u32, u32)) -> Result<Tools> {
        let rate = DXGI_RATIONAL { Numerator: 60, Denominator: 1 };
        let d = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: size.0,
            InputHeight: size.1,
            OutputFrameRate: rate,
            OutputWidth: size.2,
            OutputHeight: size.3,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };
        unsafe {
            let all = self.vdev.CreateVideoProcessorEnumerator(&d)?;
            let p = self.vdev.CreateVideoProcessor(&all, 0)?;
            self.vctx.VideoProcessorSetOutputColorSpace(&p, &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0 });
            // no "improvement" of the card's driver
            self.vctx.VideoProcessorSetStreamAutoProcessingMode(&p, 0, false);
            self.vctx.VideoProcessorSetStreamFrameFormat(&p, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
            let to = self.texture(size.2, size.3, D3D11_USAGE_DEFAULT)?;
            let mut view = None;
            let d = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC { ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D, ..Default::default() };
            self.vdev.CreateVideoProcessorOutputView(&to, &all, &d, Some(&mut view))?;
            Ok(Tools { size, near: self.texture(size.2, size.3, D3D11_USAGE_STAGING)?, view: view.ok_or(E_FAIL)?, to, all, p })
        }
    }
}

/// Where the picture is in the frames a decoder gives (`fw` × `fh`, often filled up to a multiple of 16).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shape {
    fw: u32,
    fh: u32,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    bt709: bool,
    full: bool,
}

/// A frame of 8192 × 8192: a larger size is not believed.
const MOST: u64 = 1 << 26;

fn shape(fw: u32, fh: u32, part: Option<(i32, i32, i32, i32)>) -> Option<Shape> {
    if fw == 0 || fh == 0 || fw as u64 * fh as u64 > MOST {
        return None;
    }
    let inside = part.and_then(|(x, y, w, h)| {
        let n = |v: i32| u32::try_from(v).ok();
        let (x, y, w, h) = (n(x)?, n(y)?, n(w)?, n(h)?);
        (w > 0 && h > 0 && x.checked_add(w)? <= fw && y.checked_add(h)? <= fh).then_some((x, y, w, h))
    });
    let (x, y, w, h) = inside.unwrap_or((0, 0, fw, fh));
    // (what a file does not say: the matrix of large pictures is that of HD, that of small ones is the old one)
    Some(Shape { fw, fh, x, y, w, h, bt709: h >= 720, full: false })
}

fn shape_of(t: &IMFMediaType) -> Option<Shape> {
    unsafe {
        let size = t.GetUINT64(&MF_MT_FRAME_SIZE).ok()?;
        let part = [MF_MT_MINIMUM_DISPLAY_APERTURE, MF_MT_GEOMETRIC_APERTURE].iter().find_map(|key| {
            let mut a = [0u8; size_of::<MFVideoArea>()];
            let mut n = 0u32;
            t.GetBlob(key, &mut a, Some(&mut n)).ok()?;
            // SAFETY: as many bytes as that structure has, of plain numbers
            let a: MFVideoArea = (n as usize == a.len()).then(|| std::ptr::read_unaligned(a.as_ptr().cast()))?;
            Some((a.OffsetX.value as i32, a.OffsetY.value as i32, a.Area.cx, a.Area.cy))
        });
        let mut s = shape((size >> 32) as u32, size as u32, part)?;
        if let Ok(m) = t.GetUINT32(&MF_MT_YUV_MATRIX) {
            s.bt709 = m != MFVideoTransferMatrix_BT601.0 as u32;
        }
        s.full = t.GetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE).is_ok_and(|r| r == MFNominalRange_0_255.0 as u32);
        Some(s)
    }
}

/// A decoded picture, and when it is shown.
pub struct Shot {
    sample: IMFSample,
    pub at: i64,
    shape: Shape,
}

/// The pictures of a clip, one after the other.
pub struct Film {
    file: Arc<Hold>,
    reader: IMFSourceReader,
    /// Reading failed: this reader gives nothing any more, wherever it is sent.
    sick: bool,
    gpu: Option<Rc<Gpu>>,
    /// The decoder's own kind of pictures (else ordinary ones).
    nv12: bool,
    shape: Shape,
    pub secs: i64,
    pub w: u32,
    pub h: u32,
    pub step: i64,
    /// The last one given since [`Film::go`], and where that was sent.
    last: Option<i64>,
    sent: i64,
    /// How far before the place asked for a whole picture was, at most.
    gap: i64,
    /// For each picture met, the one before it: files do not have them at regular times.
    before: BTreeMap<i64, i64>,
}

impl Film {
    /// `gpu`: the card decodes. Without it, or when it does not know how, the processor does.
    pub fn open(file: &Arc<Hold>, gpu: Option<&Rc<Gpu>>) -> Result<Film> {
        unsafe {
            let how = mf::attributes()?;
            match gpu {
                // (Windows' own decoder, on this card: see `export::open_pictures`)
                Some(g) => how.SetUnknown(&MF_SOURCE_READER_D3D_MANAGER, &g.manager)?,
                None => how.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?,
            }
            let r = reader(file, &how, false)?;
            only(&r, VIDEO)?;
            let rate = r.GetNativeMediaType(VIDEO, 0).and_then(|t| t.GetUINT64(&MF_MT_FRAME_RATE)).unwrap_or(0);
            let (n, d) = ((rate >> 32) as i64, (rate & 0xffff_ffff) as i64);
            let step = if n > 0 && d > 0 { (SECOND as i128 * d as i128 / n as i128) as i64 } else { SECOND / 60 };
            // (ten bits a colour: the clips of a few other programs)
            let kinds = [MFVideoFormat_NV12, if gpu.is_some() { MFVideoFormat_P010 } else { MFVideoFormat_RGB32 }];
            let set = |kind: &GUID| {
                let t = mf::media_type()?;
                t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
                t.SetGUID(&MF_MT_SUBTYPE, kind)?;
                r.SetCurrentMediaType(VIDEO, None, &t)
            };
            let kind = *kinds.iter().find(|k| set(k).is_ok()).ok_or(MF_E_TOPO_CODEC_NOT_FOUND)?;
            let shape = shape_of(&r.GetCurrentMediaType(VIDEO)?).ok_or(MF_E_INVALIDMEDIATYPE)?;
            let mut secs = length(&r);
            // (of a file written little by little, Windows may know the first piece only)
            if secs < SECOND {
                secs = secs.max(crate::mp4read::facts(&file.path).map_or(0, |f| units(f.secs)));
            }
            let gpu = gpu.cloned();
            Ok(Film {
                file: file.clone(),
                reader: r,
                sick: false,
                gpu,
                nv12: kind == MFVideoFormat_NV12,
                shape,
                secs,
                w: shape.w,
                h: shape.h,
                step: step.clamp(SECOND / 480, SECOND),
                last: None,
                sent: 0,
                gap: 0,
                before: BTreeMap::new(),
            })
        }
    }

    /// The same, and its first picture: only then is it sure that it can be read, and how large it is.
    pub fn begun(file: &Arc<Hold>, gpu: Option<&Rc<Gpu>>) -> Result<(Film, Shot)> {
        let mut f = Film::open(file, gpu)?;
        let first = f.next()?.ok_or(MF_E_INVALID_STREAM_DATA)?;
        f.read(&first, 64, 36, &mut Pix::default())?;
        (f.w, f.h) = (f.shape.w, f.shape.h);
        Ok((f, first))
    }

    /// The next pictures are those from the whole one before `t`.
    pub fn go(&mut self, t: i64) -> Result<()> {
        (self.last, self.sent) = (None, t);
        if self.sick {
            // (damaged there: what is elsewhere can still be read)
            self.again()?;
        }
        if unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(t.max(0))) }.is_err() {
            // (some files, written little by little, can only be read from their start)
            self.again()?;
        }
        Ok(())
    }

    fn again(&mut self) -> Result<()> {
        let new = Film::open(&self.file, self.gpu.as_ref())?;
        (self.reader, self.nv12, self.shape, self.sick) = (new.reader, new.nv12, new.shape, false);
        Ok(())
    }

    /// The next one. None: there are no more.
    pub fn next(&mut self) -> Result<Option<Shot>> {
        let Some((sample, at)) = piece(&self.file, &self.reader, VIDEO).inspect_err(|_| self.sick = true)? else { return Ok(None) };
        if self.last.is_none() {
            self.gap = self.gap.max(self.sent - at);
            // (the size of the decoded pictures is only sure once there is one)
            self.shape = unsafe { self.reader.GetCurrentMediaType(VIDEO) }.ok().and_then(|t| shape_of(&t)).unwrap_or(self.shape);
        }
        match self.last.replace(at) {
            Some(was) if was < at => {
                self.before.insert(at, was);
            }
            // (the very first has none before it)
            None if at <= NEAR => {
                self.before.insert(at, at);
            }
            _ => {}
        }
        if self.gpu.is_some() && unsafe { sample.GetBufferByIndex(0)?.cast::<IMFDXGIBuffer>() }.is_err() {
            // the card does not decode this kind
            return Err(MF_E_UNSUPPORTED_D3D_TYPE.into());
        }
        Ok(Some(Shot { sample, at, shape: self.shape }))
    }

    /// The time of the picture that is `by` further than the one seen at `from`.
    fn walk(&mut self, from: i64, by: i32) -> i64 {
        // (`from` may be anywhere between two pictures)
        let seen = |f: &Film| f.before.range(from + NEAR..).next().map(|n| *n.1).filter(|b| *b < from + NEAR);
        let mut t = seen(self).or_else(|| self.meet(from, from + NEAR).and_then(|_| seen(self))).unwrap_or(from);
        for _ in 0..by.unsigned_abs().min(10_000) {
            let next = if by > 0 { self.later(t).or_else(|| self.meet(t, t + NEAR).and_then(|_| self.later(t))) } else { self.earlier(t) };
            match next {
                Some(n) => t = n,
                None => break,
            }
        }
        t
    }

    fn later(&self, t: i64) -> Option<i64> {
        self.before.range(t + NEAR..).next().filter(|n| (*n.1 - t).abs() < NEAR).map(|n| *n.0)
    }

    fn earlier(&mut self, t: i64) -> Option<i64> {
        let known = |f: &Film| f.before.range(t - NEAR..t + NEAR).next().map(|n| *n.1);
        // (read from before it: it may be a whole picture itself)
        known(self).or_else(|| self.meet((t - 2 * NEAR).max(0), t - NEAR).and_then(|_| known(self))).filter(|b| *b < t - NEAR)
    }

    /// Reads from the whole picture before `from` to the first one after `until`, to know their times.
    fn meet(&mut self, from: i64, until: i64) -> Option<()> {
        self.go(from).ok()?;
        while self.next().ok()?.is_some_and(|s| s.at <= until) {}
        Some(())
    }

    /// A picture in the PC's memory, `w` × `h`.
    pub fn read(&self, shot: &Shot, w: u32, h: u32, out: &mut Pix) -> Result<()> {
        match &self.gpu {
            Some(g) => g.read(shot, w, h, out),
            None => {
                let done = copy(shot, |b, first, pitch| {
                    if self.nv12 {
                        return turned(b, first, pitch, &shot.shape, w, h, out);
                    }
                    let first = (first as isize + shot.shape.y as isize * pitch + shot.shape.x as isize * 4) as usize;
                    let px = rows(b, first, pitch, shot.shape.w as usize, shot.shape.h as usize)?;
                    *out = Pix { w: shot.shape.w, h: shot.shape.h, px };
                    out.px.as_chunks_mut::<4>().0.iter_mut().for_each(|q| q[3] = 255);
                    if (out.w, out.h) != (w, h) {
                        *out = pix::scaled(out, w, h)?;
                    }
                    Some(())
                });
                done.ok_or_else(|| MF_E_INVALID_STREAM_DATA.into())
            }
        }
    }
}

/// The very picture that is seen at `at` ([`Player::shown`]), as large as it is in the clip. It opens the file again, and may
/// read a few seconds of it: for a worker thread.
pub fn still(path: &Path, at: i64) -> Option<Pix> {
    pix::init_thread();
    let _session = mf::Session::start().ok()?;
    let file = Hold::new(path);
    let with = |gpu: Option<&Rc<Gpu>>| -> Result<Pix> {
        let mut f = Film::begun(&file, gpu)?.0;
        f.go(at)?;
        let mut shot = f.next()?.ok_or(E_FAIL)?;
        while shot.at < at - NEAR
            && let Some(s) = f.next()?
        {
            shot = s;
        }
        let mut p = Pix::default();
        f.read(&shot, shot.shape.w, shot.shape.h, &mut p)?;
        Ok(p)
    };
    // (without the card when it cannot, as the player does)
    let gpu = if without_card() { None } else { Gpu::new().ok().map(Rc::new) };
    gpu.and_then(|g| with(Some(&g)).ok()).or_else(|| with(None).ok())
}

/// The bytes of a picture the processor decoded, where its first row starts, and how far the next one is.
fn copy<R>(shot: &Shot, f: impl FnOnce(&[u8], usize, isize) -> Option<R>) -> Option<R> {
    unsafe {
        let buf = shot.sample.ConvertToContiguousBuffer().ok()?;
        let Ok(b) = buf.cast::<IMF2DBuffer2>() else {
            let wide = shot.shape.fw as isize;
            return mf::bytes_of(&shot.sample, |b| f(b, 0, if b.len() as isize >= wide * 4 * shot.shape.fh as isize { wide * 4 } else { wide })).ok()?;
        };
        let (mut top, mut pitch, mut start, mut len) = (std::ptr::null_mut(), 0i32, std::ptr::null_mut(), 0u32);
        b.Lock2DSize(MF2DBuffer_LockFlags_Read, &mut top, &mut pitch, &mut start, &mut len).ok()?;
        // SAFETY: `len` bytes, locked until Unlock2D
        let out = (!start.is_null() && top as usize >= start as usize)
            .then(|| f(std::slice::from_raw_parts(start, len as usize), top as usize - start as usize, pitch as isize));
        let _ = b.Unlock2D();
        out.flatten()
    }
}

/// A picture of the decoder (its light, then its colours at half the size) as an ordinary one of `w` × `h`.
fn turned(b: &[u8], first: usize, pitch: isize, s: &Shape, w: u32, h: u32, out: &mut Pix) -> Option<()> {
    let pitch = usize::try_from(pitch).ok().filter(|p| *p >= s.fw as usize)?;
    // (the colours come after all the rows of light, those that are not shown included)
    let colours = first + b.len().checked_sub(first)? / pitch * 2 / 3 * pitch;
    let last = colours + ((s.y + s.h - 1) / 2) as usize * pitch + ((s.x + s.w - 1) | 1) as usize;
    if last >= b.len() || first + (s.y + s.h - 1) as usize * pitch + (s.x + s.w) as usize > colours {
        return None;
    }
    // (in 65 536ths: the light, then what each colour adds)
    let (light, rv, gu, gv, bu) = match (s.bt709, s.full) {
        (true, false) => (76_309, 117_489, 13_975, 34_925, 138_438),
        (false, false) => (76_309, 104_597, 25_675, 53_279, 132_201),
        (true, true) => (65_536, 103_206, 12_276, 30_679, 121_609),
        (false, true) => (65_536, 91_881, 22_554, 46_802, 116_130),
    };
    let dark = if s.full { 0 } else { 16 };
    // where each column (and each row) is read: two neighbours, and how much of the second in 256
    let places = |n: u32, of: u32| -> Vec<(usize, usize, i32)> {
        (0..n as u64)
            .map(|i| {
                let v = (((2 * i + 1) * of as u64 * 128) / n as u64).saturating_sub(128);
                let a = ((v / 256) as usize).min(of as usize - 1);
                (a, (a + 1).min(of as usize - 1), (v % 256) as i32)
            })
            .collect()
    };
    let (xs, ys) = (places(w, s.w), places(h, s.h));
    (out.w, out.h) = (w, h);
    out.px.resize(w as usize * h as usize * 4, 0);
    let (x0, y0) = (s.x as usize, s.y as usize);
    for (row, (ya, yb, yk)) in out.px.chunks_exact_mut(w as usize * 4).zip(ys) {
        let line = |y: usize| &b[first + (y0 + y) * pitch + x0..][..s.w as usize];
        let (above, below) = (line(ya), line(yb));
        let uv = &b[colours + (y0 + if yk < 128 { ya } else { yb }) / 2 * pitch..];
        for (q, (xa, xb, xk)) in row.as_chunks_mut::<4>().0.iter_mut().zip(&xs) {
            let mix = |l: &[u8]| l[*xa] as i32 * (256 - xk) + l[*xb] as i32 * xk;
            let y = (mix(above) * (256 - yk) + mix(below) * yk + 32_768) >> 16;
            let c = (x0 + if *xk < 128 { *xa } else { *xb }) & !1;
            let (u, v) = (uv[c] as i32 - 128, uv[c + 1] as i32 - 128);
            let y = (y - dark) * light + 32_768;
            let of = |v: i32| (v >> 16).clamp(0, 255) as u8;
            *q = [of(y + bu * u), of(y - gu * u - gv * v), of(y + rv * v), 255];
        }
    }
    Some(())
}

/// `h` rows of `w` pixels, the first one at `first`, each next one `pitch` bytes further (or before: a picture stored
/// from the bottom). None when one of them is not all in `buf`.
fn rows(buf: &[u8], first: usize, pitch: isize, w: usize, h: usize) -> Option<Vec<u8>> {
    let row = w.checked_mul(4)?;
    let mut out = Vec::with_capacity(row.checked_mul(h)?);
    for y in 0..h {
        let at = usize::try_from(isize::try_from(first).ok()?.checked_add(pitch.checked_mul(y as isize)?)?).ok()?;
        out.extend_from_slice(buf.get(at..at.checked_add(row)?)?);
    }
    Some(out)
}

// ───────────────────────── the thread that makes them ─────────────────────────

/// How many pictures are kept: before the one shown, after it, and in all.
const BEHIND: usize = 2;
const AHEAD: usize = 6;
const PLACES: usize = 10;

/// However late the pictures are, one is shown as often as this.
const STILL: Duration = Duration::from_millis(150);

struct Maker<'a> {
    desk: &'a Desk,
    film: Film,
    // the run being made
    run: u64,
    part: Option<(i64, i64)>,
    /// This time round: where it starts in the clip and in the run, and whether it is the first of the run.
    s: i64,
    u: i64,
    first: bool,
    /// The last picture met that is not after its start.
    held: Option<Shot>,
    /// The picture at its start is known.
    found: bool,
    /// It had pictures. (A part without any must not go round for ever.)
    any: bool,
    /// It was read on from where the reader was: what it looks for may be behind.
    on: bool,
    /// How far before its start it was looked for, where there was nothing.
    back: i64,
    over: bool,
    /// When the run was asked for, and when a picture was last made ready.
    since: Instant,
    told: Instant,
}

fn die(desk: &Desk) {
    let mut st = desk.lock();
    (st.dead, st.play) = (true, false);
    desk.bell.notify_all();
    drop(st);
    (desk.wake)();
}

fn pictures(desk: &Desk, file: &Arc<Hold>) {
    pix::init_thread();
    hurry(THREAD_PRIORITY_ABOVE_NORMAL);
    let Ok(_session) = mf::Session::start() else { return die(desk) };
    for _ in 0..3 {
        let gpu = if !file.open() || without_card() { None } else { Gpu::new().ok().map(Rc::new) };
        let Some((film, first)) = gpu.and_then(|g| Film::begun(file, Some(&g)).ok()).or_else(|| Film::begun(file, None).ok()) else { break };
        let mut m = Maker {
            desk,
            film,
            run: 0,
            part: None,
            s: 0,
            u: 0,
            first: true,
            held: None,
            found: false,
            any: false,
            on: true,
            back: 0,
            over: false,
            since: Instant::now(),
            told: Instant::now(),
        };
        let goal = {
            let mut st = desk.lock();
            let f = &m.film;
            let was = st.film.replace(Facts { secs: f.secs.max(f.step), w: f.w, h: f.h, step: f.step });
            // (asked before the length was known; or the card was lost, and all is made again)
            let t = st.from.min(f.secs);
            if was.is_some() || t < st.from {
                let t = if was.is_some() { st.at() } else { t };
                st.begin(t);
            }
            (m.run, m.part) = (st.run, st.run_part);
            desk.bell.notify_all();
            st.goal
        };
        (desk.wake)();
        m.begin(goal);
        if m.s < SECOND / 4 {
            m.take(first);
        } else {
            drop(first);
            m.start();
        }
        match m.work(file) {
            Ok(()) => return,
            // (its driver was updated, or it was reset: it comes back)
            Err(_) if m.film.gpu.as_ref().is_some_and(|g| g.lost()) => std::thread::sleep(Duration::from_millis(300)),
            Err(_) => break,
        }
    }
    die(desk);
}

/// These threads do little, but on time: a game or a long work beside them must not make the clip stumble.
fn hurry(p: THREAD_PRIORITY) {
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), p);
    }
}

/// Tests: as on a computer whose card does not decode.
fn without_card() -> bool {
    cfg!(any(test, feature = "test-hook")) && std::env::var_os("PLUME_REPLAY_NOCARD").is_some()
}

impl Maker<'_> {
    fn work(&mut self, file: &Hold) -> Result<()> {
        loop {
            let mut goal = None;
            {
                let mut st = self.desk.lock();
                loop {
                    if st.quit {
                        return Ok(());
                    }
                    if st.run != self.run && (self.found || self.over || self.since.elapsed() > PATIENCE) {
                        (self.run, self.part) = (st.run, st.run_part);
                        goal = Some(st.goal);
                        break;
                    }
                    if !self.over {
                        if !self.found {
                            break;
                        }
                        st.trim(BEHIND);
                        let u = st.u();
                        if st.pics.iter().filter(|p| p.u > u).count() < AHEAD && st.free(PLACES).is_some() {
                            break;
                        }
                    }
                    // the window has another size: once it no longer moves, the picture is made again for it
                    let old = st.now().filter(|_| self.found && st.run == self.run).is_some_and(|i| st.pics[i].size != self.size(st.want));
                    let still = st.want.map_or(PATIENCE, |w| w.1.elapsed());
                    if old && matches!(st.clock, Clock::Held(_)) && still >= PATIENCE {
                        let t = st.at();
                        st.begin(t);
                        continue;
                    }
                    // (two at a time: it wakes less often)
                    let next = match st.clock {
                        Clock::Held(_) if old => Some(PATIENCE.saturating_sub(still) + Duration::from_millis(1)),
                        Clock::Going { .. } if !self.over => {
                            let u = st.u();
                            let t = st.pics.iter().filter(|p| p.u > u).nth(1).map_or(self.film.step, |p| p.u - u);
                            Some(Duration::from_micros((t / 10).clamp(1_000, 100_000) as u64))
                        }
                        _ => None,
                    };
                    st = self.desk.wait(st, next);
                }
            }
            if let Some(goal) = goal {
                // (what the one before was looking for is not found yet: the nearest so far is better than nothing)
                if !self.found
                    && let Some(h) = self.held.take()
                {
                    self.stand_in(&h);
                }
                self.begin(goal);
                self.start();
                continue;
            }
            match self.film.next() {
                Ok(Some(shot)) => self.take(shot),
                Err(_) if !file.open() || file.broken.load(Relaxed) || self.film.gpu.as_ref().is_some_and(|g| g.lost()) => return Err(E_FAIL.into()),
                // (a damaged end: what comes before it is shown all the same)
                _ => self.ended()?,
            }
        }
    }

    /// Makes ready for a new run.
    fn begin(&mut self, goal: Goal) {
        self.since = Instant::now();
        (self.first, self.found, self.over, self.held, self.u) = (true, false, false, None, 0);
        self.s = match goal {
            Goal::At(t) => t,
            Goal::Step { from, by } => {
                let t = self.film.walk(from, by);
                let mut st = self.desk.lock();
                if st.run == self.run {
                    (st.goal, st.from) = (Goal::At(t), t);
                    st.run_part = st.part.filter(|(a, b)| (*a..*b).contains(&t));
                    self.part = st.run_part;
                }
                t
            }
        };
    }

    /// Goes where this time round starts, reading on when that is near.
    fn start(&mut self) {
        (self.any, self.back) = (false, 0);
        self.on = self.film.last.is_some_and(|l| l < self.s && self.s - l < SECOND / 4);
        if !self.on {
            // (when it fails, the next picture asked for says so)
            let _ = self.film.go(self.s);
        }
    }

    fn take(&mut self, shot: Shot) {
        if !self.found {
            if shot.at <= self.s + NEAR {
                if self.on && !self.first && self.told.elapsed() >= STILL {
                    // (a PC too slow for this clip: a few pictures, late, rather than none)
                    self.push(&shot, self.u + shot.at - self.s);
                }
                // (the few before it are kept too: one goes back to them at once)
                if let Some(b) = self.held.replace(shot)
                    && self.first
                    && b.at > self.s - self.film.step * BEHIND as i64 - self.film.step / 2
                {
                    self.push(&b, b.at - self.s);
                }
                return;
            }
            match self.held.take() {
                Some(h) => self.find(&h),
                None if self.on && self.s > 0 => {
                    self.on = false;
                    let _ = self.film.go(self.s);
                    return;
                }
                // (the clip has nothing before it)
                None => return self.find(&shot),
            }
        }
        match self.part {
            Some((_, b)) if shot.at >= b - NEAR => self.again(),
            _ => self.push(&shot, self.u + shot.at - self.s),
        }
    }

    /// The picture at the start of this time round.
    fn find(&mut self, shot: &Shot) {
        self.found = true;
        if !self.first {
            return self.push(shot, self.u);
        }
        if self.desk.lock().run != self.run {
            return self.stand_in(shot);
        }
        self.push(shot, (shot.at - self.s).min(0));
        {
            let mut st = self.desk.lock();
            if st.run == self.run {
                st.sure = self.run;
                self.desk.bell.notify_all();
            }
        }
        (self.desk.wake)();
    }

    /// The part starts again.
    fn again(&mut self) {
        let Some((a, b)) = self.part else { return };
        if !self.any {
            self.over = true;
            return;
        }
        self.u += b - self.s;
        (self.s, self.first, self.found, self.held) = (a, false, false, None);
        self.start();
    }

    /// The clip has no more pictures.
    fn ended(&mut self) -> Result<()> {
        if !self.found {
            match self.held.take() {
                Some(h) => self.find(&h),
                // (its sound is longer than its pictures, or its end is missing: the last one is somewhere before)
                None if self.back < self.s => {
                    self.back = (self.back * 2).max(SECOND);
                    let _ = self.film.go(self.s - self.back);
                    return Ok(());
                }
                None => return Err(MF_E_INVALID_STREAM_DATA.into()),
            }
        }
        if self.part.is_some() && self.found {
            self.again()
        } else {
            self.over = true
        }
        Ok(())
    }

    /// Makes a picture ready, for the time `u` of the run. Waits for a place when there is none.
    fn push(&mut self, shot: &Shot, u: i64) {
        self.any = true;
        let slot = {
            let mut st = self.desk.lock();
            loop {
                if st.quit || st.run != self.run {
                    return;
                }
                let going = matches!(st.clock, Clock::Going { .. });
                if going && self.found {
                    let late = st.u() - u;
                    if late > SECOND && self.told.elapsed() < STILL {
                        // much too late (the PC slept, a game takes everything): it goes on from where the sound is
                        (self.u, self.s) = (st.u(), st.at());
                        (self.first, self.found, self.held) = (false, false, None);
                        drop(st);
                        // (reading on is quicker than going back to a whole picture that is far behind)
                        if self.film.gap > late && self.s >= shot.at {
                            (self.any, self.back, self.on) = (false, 0, true);
                            return;
                        }
                        return self.start();
                    }
                    // (the PC does not follow: a few are left out, never all of them)
                    if late > self.film.step && self.told.elapsed() < Duration::from_millis(80) {
                        return;
                    }
                }
                st.trim(BEHIND);
                match st.free(PLACES) {
                    Some(i) => break i,
                    None => st = self.desk.wait(st, going.then_some(Duration::from_millis(4))),
                }
            }
        };
        let Some((stamp, size)) = self.leave(shot, slot) else { return };
        self.told = Instant::now();
        let mut st = self.desk.lock();
        if st.run == self.run {
            st.pics.push_back(Pic { slot, u, at: shot.at, stamp, size });
        }
    }

    /// A picture shown while the right one is looked for.
    fn stand_in(&mut self, shot: &Shot) {
        let Some(slot) = self.desk.lock().free(PLACES) else { return };
        let Some((stamp, size)) = self.leave(shot, slot) else { return };
        self.desk.lock().stand = Some(Pic { slot, u: 0, at: shot.at, stamp, size });
        (self.desk.wake)();
    }

    /// How large the pictures are made for a window that draws them so large.
    fn size(&self, want: Option<((u32, u32), Instant)>) -> (u32, u32) {
        let full = (self.film.w, self.film.h);
        drawn(full, want.map_or((1280, 720), |w| w.0))
    }

    /// Leaves a picture for the window in a place that is free; its number and its size.
    fn leave(&mut self, shot: &Shot, slot: usize) -> Option<(u64, (u32, u32))> {
        let (want, to) = {
            let mut st = self.desk.lock();
            if slot >= st.out.len() {
                st.out.push(Arc::default());
            }
            (st.want, st.out.get(slot)?.clone())
        };
        let size = self.size(want);
        self.film.read(shot, size.0, size.1, &mut to.lock().unwrap_or_else(|e| e.into_inner())).ok()?;
        static STAMP: AtomicU64 = AtomicU64::new(2);
        Some((STAMP.fetch_add(1, Relaxed), size))
    }
}

/// Pictures are never made larger than this (2560 × 1440): on a larger screen the graphics card stretches them.
const MOST_DRAWN: u64 = 2560 * 1440;

/// The size a picture of `full` is made in, to be drawn over `want`.
fn drawn(full: (u32, u32), want: (u32, u32)) -> (u32, u32) {
    let area = |s: (u32, u32)| s.0 as f64 * s.1 as f64;
    let k = (want.0 as f64 / full.0.max(1) as f64).min((MOST_DRAWN as f64 / area(full).max(1.0)).sqrt());
    if k >= 0.98 {
        return full;
    }
    // (even: some cards refuse others)
    let even = |v: u32| (((v as f64 * k / 2.0).round() as u32) * 2).max(2);
    (even(full.0), even(full.1))
}

// ───────────────────────── its sound, and the time ─────────────────────────

/// The first sound of a clip (its other ones are for editors), as numbers.
struct Track {
    file: Arc<Hold>,
    reader: IMFSourceReader,
    stream: u32,
    rate: i64,
    channels: usize,
    /// What is decoded: its first moment, then all channels of each.
    from: i64,
    buf: Vec<f32>,
    over: bool,
}

impl Track {
    fn open(file: &Arc<Hold>) -> Result<Track> {
        unsafe {
            let r = reader(file, &mf::attributes()?, true)?;
            let stream = sound_of(&r)?;
            only(&r, stream)?;
            let t = mf::media_type()?;
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
            t.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_Float)?;
            r.SetCurrentMediaType(stream, None, &t)?;
            let t = r.GetCurrentMediaType(stream)?;
            let (rate, channels) = (t.GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)? as i64, t.GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)? as usize);
            if !(8_000..=192_000).contains(&rate) || !(1..=8).contains(&channels) {
                return Err(MF_E_INVALIDMEDIATYPE.into());
            }
            Ok(Track { file: file.clone(), reader: r, stream, rate, channels, from: 0, buf: vec![], over: false })
        }
    }

    fn end(&self) -> i64 {
        self.from + (self.buf.len() / self.channels) as i64
    }

    /// `out`: the sound from the moment `at`; silence where there is none.
    fn read(&mut self, at: i64, out: &mut [f32]) {
        let n = (out.len() / self.channels) as i64;
        if at < self.from || !self.over && at > self.end() + self.rate / 2 {
            self.buf.clear();
            // (a packet needs the one before to sound right)
            self.from = (at - 4096).max(0);
            self.over = false;
            if unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &PROPVARIANT::from(self.from * SECOND / self.rate)) }.is_err() {
                // (as in [`Film::go`]: from the start of the file)
                match Track::open(&self.file) {
                    Ok(t) => (self.reader, self.stream) = (t.reader, t.stream),
                    Err(_) => self.over = true,
                }
            }
        }
        while !self.over && self.end() < at + n {
            let Ok(Some((s, t))) = piece(&self.file, &self.reader, self.stream) else {
                self.over = true;
                break;
            };
            let t = (t as i128 * self.rate as i128 + SECOND as i128 / 2).div_euclid(SECOND as i128) as i64;
            if self.buf.is_empty() && t < self.from + 16 {
                self.from = t;
            }
            // (each piece at its place: a hole in the file is a silence, not a shift; a few trembling units are nothing)
            let hole = t - self.end();
            if hole >= self.rate * 10 {
                self.buf.clear();
                self.from = t;
            } else if hole >= 16 {
                self.buf.resize(self.buf.len() + hole as usize * self.channels, 0.0);
            }
            let _ = mf::bytes_of(&s, |b| self.buf.extend(b.as_chunks::<4>().0.iter().map(|v| f32::from_le_bytes(*v))));
            // (what was heard already leaves the memory)
            let old = (at - self.from - self.rate / 10).clamp(0, (self.buf.len() / self.channels) as i64);
            if old > self.rate / 4 {
                self.buf.drain(..old as usize * self.channels);
                self.from += old;
            }
        }
        out.fill(0.0);
        let skip = (self.from - at).clamp(0, n) as usize * self.channels;
        let first = (at - self.from).max(0) as usize * self.channels;
        let have = self.buf.get(first..).unwrap_or(&[]);
        out[skip..].iter_mut().zip(have).for_each(|(o, v)| *o = *v);
    }
}

/// The pieces of the clip that follow one another from the time `u` of a run, `n` moments long: where each starts, how
/// long it is, and whether something else comes before and after it (a part that starts again).
fn pieces(from: i64, part: Option<(i64, i64)>, u: i64, n: i64) -> Vec<(i64, i64)> {
    let (mut u, mut left, mut out) = (u, n, vec![]);
    while left > 0 {
        let at = place(from, part, u);
        let k = match part {
            Some((_, b)) if b > at => left.min(b - at),
            _ => left,
        };
        out.push((at, k));
        (u, left) = (u + k, left - k);
    }
    out
}

/// Where the sound goes.
struct Out {
    client: IAudioClient,
    render: IAudioRenderClient,
    clock: IAudioClock,
    volume: Option<IAudioStreamVolume>,
    size: u32,
    /// Ticks of its clock in a second.
    ticks: u64,
    id: String,
    loud: Option<f32>,
}

/// Tests never make a sound: `PLUME_REPLAY_SILENT` plays into nothing, or gives silence to the real device ("device").
fn mute() -> Option<bool> {
    #[cfg(any(test, feature = "test-hook"))]
    if let Some(v) = std::env::var_os("PLUME_REPLAY_SILENT") {
        return Some(v == "device");
    }
    if cfg!(test) { Some(false) } else { None }
}

fn usual() -> Result<(IMMDevice, String)> {
    unsafe {
        let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let d = all.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let p = d.GetId()?;
        let id = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        Ok((d, id))
    }
}

impl Out {
    fn open(t: &Track) -> Result<Out> {
        let (d, id) = usual()?;
        unsafe {
            let client: IAudioClient = d.Activate(CLSCTX_ALL, None)?;
            let row = (t.channels * 4) as u16;
            // (Windows takes more than two channels only when it is told where each one is)
            let many = t.channels > 2;
            let how = WAVEFORMATEX {
                // WAVE_FORMAT_IEEE_FLOAT, or WAVE_FORMAT_EXTENSIBLE
                wFormatTag: if many { 0xfffe } else { 3 },
                nChannels: t.channels as u16,
                nSamplesPerSec: t.rate as u32,
                nAvgBytesPerSec: t.rate as u32 * row as u32,
                nBlockAlign: row,
                wBitsPerSample: 32,
                cbSize: if many { 22 } else { 0 },
            };
            // (the usual places: in front, the voice, the low sounds, behind, beside)
            let places = [0x4, 0x3, 0x7, 0x33, 0x37, 0x3f, 0x13f, 0x63f][t.channels.clamp(1, 8) - 1];
            let how = WAVEFORMATEXTENSIBLE {
                Format: how,
                Samples: WAVEFORMATEXTENSIBLE_0 { wValidBitsPerSample: 32 },
                dwChannelMask: places,
                // KSDATAFORMAT_SUBTYPE_IEEE_FLOAT
                SubFormat: GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71),
            };
            let flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            // (a third of a second ahead: a busy PC does not make it stutter, and pausing empties it at once)
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, SECOND / 3, 0, &how.Format, None)?;
            let clock: IAudioClock = client.GetService()?;
            Ok(Out {
                render: client.GetService()?,
                volume: client.GetService().ok(),
                size: client.GetBufferSize()?,
                ticks: clock.GetFrequency()?.max(1),
                clock,
                client,
                id,
                loud: None,
            })
        }
    }

    fn loud(&mut self, g: f32) {
        if self.loud != Some(g)
            && let Some(v) = &self.volume
        {
            self.loud = Some(g);
            unsafe {
                let n = v.GetChannelCount().unwrap_or(0).min(8) as usize;
                let _ = v.SetAllVolumes(&[g; 8][..n]);
            }
        }
    }

    /// Fills what is empty, from the moment `u` of the run on; how many were given.
    fn fill(&self, t: &mut Track, run: &Run, u: i64, gone: i64) -> Result<i64> {
        unsafe {
            let n = self.size.saturating_sub(self.client.GetCurrentPadding()?);
            if n == 0 {
                return Ok(0);
            }
            let to = self.render.GetBuffer(n)?;
            // SAFETY: room for `n` moments of all channels, ours until ReleaseBuffer
            let room = std::slice::from_raw_parts_mut(to as *mut f32, n as usize * t.channels);
            sound(t, run, u, gone, room);
            let quiet = if mute().is_some() { AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 } else { 0 };
            self.render.ReleaseBuffer(n, quiet)?;
            Ok(n as i64)
        }
    }
}

/// What the sound thread knows of a run, in moments of the track.
struct Run {
    from: i64,
    part: Option<(i64, i64)>,
}

/// The sound of a run from its moment `u`. Its very start (`gone`: how much was given before) and the places where a
/// part starts again come and go in three thousandths of a second: cut sharply they would click.
fn sound(t: &mut Track, run: &Run, u: i64, gone: i64, out: &mut [f32]) {
    let ch = t.channels;
    let soft = t.rate * 3 / 1000;
    let (mut at, mut u) = (0, u);
    for (place, n) in pieces(run.from, run.part, u, (out.len() / ch) as i64) {
        let some = &mut out[at * ch..(at + n as usize) * ch];
        t.read(place, some);
        for (i, m) in some.chunks_exact_mut(ch).enumerate() {
            let i = i as i64;
            let mut k = gone + at as i64 + i;
            if let Some((a, b)) = run.part {
                k = k.min(b - 1 - (place + i));
                if run.from + u + i >= b {
                    k = k.min(place + i - a);
                }
            }
            if k < soft {
                m.iter_mut().for_each(|v| *v *= k.max(0) as f32 / soft as f32);
            }
        }
        at += n as usize;
        u += n;
    }
}

/// The thread of the sound: it starts the clock when both are there, and stops it at the end.
fn conduct(desk: &Desk, file: Option<&Arc<Hold>>) {
    pix::init_thread();
    hurry(THREAD_PRIORITY_HIGHEST);
    let session = mf::Session::start().ok();
    let real = mute().unwrap_or(true);
    let mut track = file.filter(|_| real && session.is_some()).and_then(|f| Track::open(f).ok());
    let mut out: Option<Out> = None;
    loop {
        // until there is something to play
        let (beat, u0, from, part, last) = {
            let mut st = desk.lock();
            loop {
                if st.quit {
                    return;
                }
                if let Clock::Held(u) = st.clock
                    && st.play
                    && !st.drag
                    && !st.dead
                    && st.film.is_some()
                    && st.found()
                {
                    break (st.beat, u, st.from, st.run_part, st.last());
                }
                st = desk.wait(st, None);
            }
        };
        if let Some(t) = &track {
            if out.as_ref().is_some_and(|o| usual().is_ok_and(|u| u.1 != o.id)) {
                out = None;
            }
            if out.is_none() {
                out = Out::open(t).ok();
            }
        }
        let rate = track.as_ref().map_or(1, |t| t.rate);
        let of = |t: i64| (t as i128 * rate as i128 / SECOND as i128) as i64;
        let run = Run { from: of(from), part: part.map(|(a, b)| (of(a), of(b).max(of(a) + 1))) };
        // (moments of the run given to Windows)
        let mut given = 0;
        let mut started = false;
        if let (Some(o), Some(t)) = (&mut out, &mut track) {
            o.loud(desk.lock().gain.unwrap_or(1.0));
            // (it was at its end, or at a damaged place: there may be more from here)
            t.over = false;
            let r = o.fill(t, &run, of(u0), 0).and_then(|n| {
                given = n;
                unsafe { o.client.Start() }
            });
            started = r.is_ok();
            if !started {
                out = None;
            }
        }
        let began = clock::now();
        let mut looked = began;
        loop {
            // where Windows says it is
            let now = clock::now();
            let heard = out.as_ref().filter(|_| started).and_then(|o| {
                let (mut p, mut q) = (0u64, 0u64);
                unsafe { o.clock.GetPosition(&mut p, Some(&mut q)) }.ok()?;
                (p > 0).then(|| u0 + (p as i128 * SECOND as i128 / o.ticks as i128) as i64 + (now - q as i64).clamp(0, SECOND / 10))
            });
            let mut st = desk.lock();
            if st.quit {
                stop(&out);
                return;
            }
            if st.beat != beat || !st.play {
                break;
            }
            let was = st.clock;
            st.clock = follow(was, heard, now, started && now - began < SECOND * 3 / 10, u0);
            if matches!(was, Clock::Held(_)) && st.clock != was {
                desk.bell.notify_all();
                drop(st);
                (desk.wake)();
                st = desk.lock();
                if st.beat != beat {
                    break;
                }
            }
            let u = st.clock.at(now);
            if last.is_some_and(|l| u >= l) {
                st.play = false;
                st.hold();
                drop(st);
                (desk.wake)();
                break;
            }
            let g = st.gain.unwrap_or(1.0);
            drop(st);
            if let (Some(o), Some(t)) = (&mut out, &mut track)
                && started
            {
                o.loud(g);
                let more = o.fill(t, &run, of(u0) + given, given);
                let mut lost = more.is_err();
                given += more.unwrap_or(0);
                if now - looked > SECOND {
                    looked = now;
                    lost |= usual().is_ok_and(|u| u.1 != o.id);
                }
                if lost {
                    // unplugged, or another one is the usual one now: it goes on there from the same moment
                    let mut st = desk.lock();
                    if st.beat == beat {
                        st.clock = Clock::Held(st.u());
                    }
                    stop(&out);
                    out = None;
                    break;
                }
            }
            let st = desk.lock();
            if st.beat != beat || st.quit {
                continue;
            }
            let going = matches!(st.clock, Clock::Going { .. });
            let mut nap = if going { 40 } else { 4 };
            if let Some(l) = last {
                nap = nap.min(((l - u) / 10_000).max(1) as u64);
            }
            drop(desk.wait(st, Some(Duration::from_millis(nap))));
        }
        stop(&out);
    }
}

fn stop(out: &Option<Out>) {
    if let Some(o) = out {
        unsafe {
            let _ = o.client.Stop();
            let _ = o.client.Reset();
        }
    }
}

/// The clock, with where the device says it is (`heard`). It starts with the first sound (`wait`: it is about to come),
/// goes on by itself between two looks, and is brought back by going a little faster or slower: what moves on the screen
/// must not tremble, nor go back when the sound was late.
fn follow(was: Clock, heard: Option<i64>, now: i64, wait: bool, u0: i64) -> Clock {
    match (was, heard) {
        (Clock::Held(_), Some(u)) => Clock::Going { u, q: now, pace: 1000 },
        (Clock::Held(_), None) if !wait => Clock::Going { u: u0, q: now, pace: 1000 },
        (Clock::Going { .. }, Some(h)) => {
            let u = was.at(now);
            let off = h - u;
            if (-SECOND / 2..=SECOND / 20).contains(&off) {
                Clock::Going { u, q: now, pace: 1000 + (off * 2500 / SECOND).clamp(-500, 500) }
            } else {
                Clock::Going { u: h, q: now, pace: 1000 }
            }
        }
        _ => was,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: i64 = SECOND;

    #[test]
    fn a_part_goes_round() {
        assert_eq!(place(S, None, 5 * S), 6 * S);
        let part = Some((2 * S, 5 * S));
        // (from the middle of it: to its end, then all of it again and again; its end is never reached)
        assert_eq!([0, S, 2 * S - 1, 2 * S, 5 * S - 1, 5 * S].map(|u| place(3 * S, part, u)), [3 * S, 4 * S, 5 * S - 1, 2 * S, 5 * S - 1, 2 * S]);
        assert_eq!(pieces(3, Some((2, 5)), 0, 9), [(3, 2), (2, 3), (2, 3), (2, 1)]);
        assert_eq!(pieces(3, Some((2, 5)), 4, 2), [(4, 1), (2, 1)]);
        assert_eq!(pieces(3, None, 4, 2), [(7, 2)]);
    }

    #[test]
    fn half_the_volume_sounds_half_as_loud() {
        assert_eq!((gain(0), gain(100), gain(900)), (0.0, 1.0, 1.0));
        assert!((20.0 * gain(50).log10() + 10.0).abs() < 0.1);
    }

    #[test]
    fn a_picture_keeps_its_shape() {
        let r = |x, y, w, h| Rect { x, y, w, h };
        assert_eq!(inside(r(0.0, 0.0, 1000.0, 1000.0), (1920, 1080), 1.0), r(0.0, 219.0, 1000.0, 563.0));
        assert_eq!(inside(r(10.0, 0.0, 1000.0, 500.0), (1080, 1920), 1.0), r(369.0, 0.0, 281.0, 500.0));
        // (nearly the same shape: no thin black line)
        assert_eq!(inside(r(0.0, 0.0, 1008.0, 570.0), (1920, 1080), 1.0), r(0.0, 0.0, 1008.0, 570.0));
        assert_eq!(drawn((1920, 1080), (960, 540)), (960, 540));
        assert_eq!(drawn((1280, 720), (3000, 1700)), (1280, 720), "never larger than it is");
        let (w, h) = drawn((3840, 2160), (3840, 2160));
        assert!(w as u64 * h as u64 <= MOST_DRAWN + 4000 && w > 2500);
        assert_eq!(drawn((0, 0), (0, 0)), (2, 2));
    }

    #[test]
    fn colours_are_those_of_the_clip() {
        // white, black, and pure red of BT.709, in a frame with a row and two columns that are not shown
        let s = Shape { fw: 6, fh: 4, x: 0, y: 0, w: 4, h: 2, bt709: true, full: false };
        let frame = |y: u8, u: u8, v: u8| [vec![y; 8 * 4], [u, v].repeat(4 * 2)].concat();
        let mut p = Pix::default();
        for ((y, u, v), want) in [((235, 128, 128), [255, 255, 255, 255]), ((16, 128, 128), [0, 0, 0, 255]), ((63, 102, 240), [0, 0, 255, 255])] {
            turned(&frame(y, u, v), 0, 8, &s, 2, 2, &mut p).unwrap();
            for (a, b) in p.px.iter().zip(want.iter().cycle()) {
                assert!(a.abs_diff(*b) <= 2, "{y} {u} {v}: {:?}", p.px);
            }
        }
        // a buffer that is too short, or stored from the bottom, is not read past its end
        let f = frame(100, 128, 128);
        assert!(turned(&f[..20], 0, 8, &s, 2, 2, &mut p).is_none() && turned(&f, 0, -8, &s, 2, 2, &mut p).is_none());
        assert!(turned(&f, 60, 8, &s, 2, 2, &mut p).is_none());
    }

    #[test]
    fn frames_are_not_believed_blindly() {
        let of = |a| shape(1920, 1088, a).map(|s| (s.x, s.y, s.w, s.h));
        assert_eq!(of(Some((0, 0, 1920, 1080))), Some((0, 0, 1920, 1080)));
        assert_eq!(of(None), Some((0, 0, 1920, 1088)));
        assert_eq!(of(Some((8, 0, 1920, 1080))), Some((0, 0, 1920, 1088)));
        assert_eq!(of(Some((-1, 0, 10, 10))), Some((0, 0, 1920, 1088)));
        assert!(shape(0, 1080, None).is_none() && shape(60_000, 60_000, None).is_none());
        // 2 × 2 pixels in rows of 12 bytes, from the top, from the bottom, and out of the buffer
        let b: Vec<u8> = (0..24).collect();
        assert_eq!(rows(&b, 0, 12, 2, 2).unwrap(), [&b[0..8], &b[12..20]].concat());
        assert_eq!(rows(&b, 12, -12, 2, 2).unwrap(), [&b[12..20], &b[0..8]].concat());
        assert!(rows(&b, 0, 12, 2, 3).is_none() && rows(&b, 0, -12, 2, 2).is_none() && rows(&b, 20, 12, 2, 1).is_none());
    }

    #[test]
    fn the_clock_follows_the_sound_without_trembling() {
        let held = Clock::Held(S);
        assert_eq!(follow(held, None, 9 * S, true, S), held, "it waits for the first sound");
        assert_eq!(follow(held, None, 9 * S, false, S), Clock::Going { u: S, q: 9 * S, pace: 1000 }, "or goes without");
        let mut c = follow(held, Some(S + 100), 9 * S, true, S);
        assert_eq!(c.at(9 * S), S + 100);
        // the device says 10 ms more or less each time: it never goes back, and stays near
        let mut last = 0;
        for i in 1..200 {
            let now = 9 * S + i * S / 25;
            c = follow(c, Some(S + i * S / 25 + if i % 2 == 0 { S / 100 } else { -S / 100 }), now, true, S);
            assert!(c.at(now) > last && (c.at(now) - S - i * S / 25).abs() < S / 90);
            last = c.at(now);
        }
        // far from it (the device was changed): there at once
        assert_eq!(follow(c, Some(50 * S), 20 * S, true, S).at(20 * S), 50 * S);
        // the sound was late by a tenth of a second: the clock waits for it, and does not go back
        let mut c = Clock::Going { u: S, q: 0, pace: 1000 };
        let mut last = S;
        for i in 1..40 {
            let now = i * S / 25;
            c = follow(c, Some(S + now - S / 10), now, true, 0);
            assert!(c.at(now - 1) >= last && c.at(now) >= last);
            last = c.at(now);
        }
        assert!((last - S - 39 * S / 25 + S / 10).abs() < S / 40);
    }

    #[test]
    fn the_pictures_kept_are_the_near_ones() {
        let mut st = State { film: Some(Facts { secs: 10 * S, w: 4, h: 4, step: S / 10 }), ..Default::default() };
        st.begin(5 * S);
        st.sure = st.run;
        for (i, u) in (-2..=4).enumerate() {
            assert_eq!(st.free(7), Some(i));
            st.out.push(Arc::default());
            st.pics.push_back(Pic { slot: i, u: u * S / 10, at: 5 * S + u * S / 10, stamp: 0, size: (4, 4) });
        }
        assert_eq!((st.now(), st.free(7)), (Some(2), None));
        st.shown = Some(st.pics[0]);
        st.clock = Clock::Held(S / 10);
        st.trim(2);
        assert_eq!((st.pics.len(), st.now()), (6, Some(2)));
        assert_eq!(st.free(7), None, "the one being drawn is not written over");
        st.shown = None;
        assert_eq!(st.free(7), Some(0));
        assert_eq!(st.at(), 5 * S + S / 10);
        // past the end it stays at the end; elsewhere, what was drawn stays until there is better
        st.clock = Clock::Held(60 * S);
        assert_eq!(st.at(), 10 * S);
        st.shown = Some(st.pics[3]);
        st.begin(99 * S);
        assert_eq!((st.at(), st.stand, st.found(), st.pics.len()), (10 * S, st.shown, false, 0));
    }

    #[test]
    fn only_the_first_sound_is_shown_to_windows() {
        let mp4 = |name: &[u8; 4], body: Vec<u8>| [&(body.len() as u32 + 8).to_be_bytes()[..], name, &body].concat();
        let track = |kind: &[u8; 4]| mp4(b"trak", [mp4(b"tkhd", vec![0; 84]), mp4(b"mdia", mp4(b"hdlr", [&[0; 8][..], kind, &[0; 13]].concat()))].concat());
        let index = |more: Vec<u8>| mp4(b"moov", [track(b"soun"), track(b"vide"), track(b"soun"), track(b"text"), track(b"soun"), more].concat());
        let whole = [mp4(b"ftyp", vec![0; 8]), mp4(b"mdat", b"trak".to_vec()), index(vec![])].concat();
        let d = std::env::temp_dir().join(format!("plume-replay-test-sounds-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let of = |name: &str, bytes: &[u8]| {
            std::fs::write(d.join(name), bytes).unwrap();
            let h = Hold::new(&d.join(name));
            h.open();
            h
        };
        let h = of("a.mp4", &whole);
        let hidden = others(&h);
        let one = track(b"soun").len() as u64;
        let first = 16 + 12 + 8 + 4;
        assert_eq!(hidden, [first + 2 * one, first + 4 * one]);
        // however it is read
        for n in [1u32, 3, 7, 4096] {
            let s: IStream = Reading { file: h.clone(), at: AtomicI64::new(0), hidden: hidden.clone().into() }.into();
            let (mut all, mut b) = (Vec::<u8>::new(), vec![0u8; n as usize]);
            loop {
                let mut k = 0u32;
                let _ = unsafe { s.Read(b.as_mut_ptr() as _, n, Some(&mut k)) };
                if k == 0 {
                    break;
                }
                all.extend(&b[..k as usize]);
            }
            let mut want = whole.clone();
            hidden.iter().for_each(|p| want[*p as usize..][..4].copy_from_slice(b"free"));
            assert!(all == want, "by {n}");
        }
        // written little by little, cut short, or no clip at all: nothing is hidden, and it ends
        let cut = &whole[..whole.len() - 1];
        let nothing = [0, 0, 0, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0, 0];
        for (i, b) in [&index(mp4(b"mvex", vec![]))[..], cut, &[0; 40], &[255; 40], b"", &nothing].into_iter().enumerate() {
            assert!(others(&of(&format!("{i}.mp4"), b)).is_empty(), "{i}");
        }
        drop(h);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Everything asked in any order, faster than it can be done: each time it rests, it is on the right picture.
    #[test]
    fn it_always_ends_on_the_right_picture() {
        let Some(clip) = std::env::var_os("PLUME_REPLAY_TEST_CLIP").map(PathBuf::from) else { return };
        pix::init_thread();
        let _s = mf::Session::start().unwrap();
        let mut f = Film::open(&Hold::new(&clip), None).unwrap();
        let end = secs(f.secs);
        let mut times = vec![];
        while let Some(s) = f.next().unwrap() {
            times.push(s.at);
        }
        let mut x = 12345u64;
        let mut dice = |n: u64| {
            x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (x >> 33) % n
        };
        // (what the page does when it draws; true: what is drawn is the picture asked for)
        let draw = |p: &Player| {
            let mut st = p.desk.lock();
            let new = if st.found() { st.now().map(|i| st.pics[i]) } else { st.stand };
            st.shown = new.or(st.shown);
            p.desk.bell.notify_all();
            st.found() && new.is_some()
        };
        let rests = |p: &Player| {
            let since = Instant::now();
            while !draw(p) {
                assert!(since.elapsed().as_secs() < 20 && !p.failed(), "it never comes");
                std::thread::sleep(Duration::from_millis(1));
            }
            p.desk.lock().shown.unwrap().at
        };
        for round in 0..2 {
            let mut p = Player::open(&clip, || {});
            for i in 0..200 {
                let t = dice(1000) as f64 / 990.0 * end;
                match dice(11) {
                    0 | 1 => p.play(),
                    2 => p.pause(),
                    3 => p.seek(t),
                    4 | 5 => p.glance(t),
                    6 => p.step(dice(9) as i32 - 4),
                    7 => p.between((dice(3) > 0).then_some((t, t + dice(3000) as f64 / 1000.0))),
                    8 => p.volume(dice(120) as u32),
                    9 => p.desk.lock().want = Some(((200 + dice(1500) as u32, 100 + dice(900) as u32), Instant::now())),
                    _ => {}
                }
                for _ in 0..dice(4) {
                    draw(&p);
                    std::thread::sleep(Duration::from_millis(dice(12)));
                }
                if i % 20 == 19 {
                    p.pause();
                    p.seek(t);
                    let k = times.iter().rposition(|a| *a <= units(t).min(units(end)) + NEAR).unwrap();
                    assert_eq!(rests(&p), times[k], "{round} {i}: at {t}");
                    let by = dice(7) as i32 - 3;
                    p.step(by);
                    let k = (k as i32 + by).clamp(0, times.len() as i32 - 1) as usize;
                    assert_eq!(rests(&p), times[k], "{round} {i}: {by} from {t}");
                }
            }
        }
    }

    fn wait(p: &Player, secs: f64, ok: impl Fn(&State) -> bool) -> bool {
        let t = Instant::now();
        while t.elapsed().as_secs_f64() < secs {
            if ok(&p.desk.lock()) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        false
    }

    #[test]
    fn what_is_no_clip_fails_and_says_so() {
        let d = std::env::temp_dir().join(format!("plume-replay-test-video-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a.mp4"), b"this is not a clip at all, but a text").unwrap();
        std::fs::write(d.join("b.mp4"), b"").unwrap();
        for f in ["a.mp4", "b.mp4", "never there.mp4"] {
            let mut p = Player::open(&d.join(f), || {});
            // (nothing asked meanwhile may stop it, nor be stopped by it)
            p.play();
            p.seek(3.0);
            p.step(2);
            p.between(Some((1.0, 2.0)));
            assert!(wait(&p, 20.0, |s| s.dead), "{f}");
            assert!(p.failed() && !p.ready() && !p.playing() && p.secs() == 0.0);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_reader_that_goes_round_and_round_is_stopped() {
        let d = std::env::temp_dir().join(format!("plume-replay-test-round-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("a.mp4"), vec![7; 1 << 20]).unwrap();
        let hold = Hold::new(&d.join("a.mp4"));
        assert!(hold.open());
        let from: IStream = Reading { file: hold.clone(), at: AtomicI64::new(0), hidden: vec![].into() }.into();
        let mut b = vec![0u8; 1 << 18];
        let mut round = || unsafe { from.Seek(0, STREAM_SEEK_SET, None).and_then(|_| from.Read(b.as_mut_ptr() as *mut c_void, 1 << 18, None).ok()) };
        // the whole file a few times is nothing
        assert!((0..32).all(|_| round().is_ok()));
        assert!((0..1000).any(|_| round().is_err()) && round().is_err());
        // (what is asked next starts afresh)
        hold.read.store(0, Relaxed);
        assert!(round().is_ok());
        hold.close();
        let _ = std::fs::remove_dir_all(&d);
    }

    /// With PLUME_REPLAY_TEST_CLIP: a clip of this app of 20 seconds or more, made with PLUME_REPLAY_FLASH.
    #[test]
    fn a_real_clip() {
        let Some(clip) = std::env::var_os("PLUME_REPLAY_TEST_CLIP").map(PathBuf::from) else { return };
        pix::init_thread();
        let _s = mf::Session::start().unwrap();
        let hold = Hold::new(&clip);
        let gpu = Rc::new(Gpu::new().unwrap());
        let mut flashes = vec![];
        for g in [Some(&gpu), None] {
            let t = Instant::now();
            let mut f = Film::open(&hold, g).unwrap();
            let opened = t.elapsed();
            let (mut n, mut p, mut flash, t) = (0, Pix::default(), vec![], Instant::now());
            while let Some(s) = f.next().unwrap() {
                n += 1;
                f.read(&s, 64, 36, &mut p).unwrap();
                if p.px.iter().step_by(37).all(|v| *v > 235) && flash.last().is_none_or(|l| s.at - l > S / 2) {
                    flash.push(s.at);
                }
            }
            eprintln!(
                "card {}: opened in {opened:?}, {n} pictures decoded and read small at {:.0} a second",
                g.is_some(),
                n as f64 / t.elapsed().as_secs_f64()
            );
            let (mut large, t) = (Pix::default(), Instant::now());
            f.go(5 * S).unwrap();
            for _ in 0..100 {
                let s = f.next().unwrap().unwrap();
                f.read(&s, 1008, 568, &mut large).unwrap();
            }
            eprintln!("   read at 1008 x 568: {:.0} a second", 100.0 / t.elapsed().as_secs_f64());
            flashes.push(flash);
        }
        assert_eq!(flashes[0], flashes[1], "the card and the processor see the same");
        // each picture alone, wherever it is from the whole one before it, is the very one, as large as the clip
        for g in [Some(&gpu), None] {
            let mut f = Film::open(&hold, g).unwrap();
            f.go(3 * S).unwrap();
            for n in 0..70 {
                let s = f.next().unwrap().unwrap();
                if n % 23 == 0 {
                    let (mut p, t) = (Pix::default(), Instant::now());
                    f.read(&s, f.w, f.h, &mut p).unwrap();
                    let alone = still(&clip, s.at).unwrap();
                    eprintln!("card {}: the picture at {:.3} s alone, {} x {}, in {:?}", g.is_some(), secs(s.at), alone.w, alone.h, t.elapsed());
                    let far = p.px.iter().zip(&alone.px).map(|(a, b)| a.abs_diff(*b) as u64).sum::<u64>() as f64 / p.px.len() as f64;
                    assert!((alone.w, alone.h) == (p.w, p.h) && far < if g.is_some() { 0.001 } else { 2.0 }, "{far}");
                }
            }
        }
        // one picture further or back, from a place between two pictures that nothing was read around yet
        let mut f = Film::open(&hold, None).unwrap();
        f.go(5 * S).unwrap();
        let t: Vec<i64> = (0..60).map(|_| f.next().unwrap().unwrap().at).skip_while(|t| *t < 5 * S).take(4).collect();
        for (by, want) in [(1, t[2]), (-1, t[0]), (2, t[3])] {
            assert_eq!(Film::open(&hold, None).unwrap().walk((t[1] + t[2]) / 2, by), want, "{by}");
            assert_eq!(Film::open(&hold, None).unwrap().walk(t[1], by), want, "{by} from the picture itself");
        }
        // the beep of each flash
        let mut t = Track::open(&hold).unwrap();
        let mut b = vec![0.0; (t.rate * 20) as usize * t.channels];
        t.read(0, &mut b);
        let loud: Vec<i64> = b.chunks(t.channels).enumerate().filter(|m| m.1[0].abs() > 0.02).map(|m| m.0 as i64 * S / t.rate).collect();
        let beeps: Vec<i64> = loud.iter().copied().filter(|a| !loud.iter().any(|b| b < a && a - b < S / 2)).collect();
        let off: Vec<f64> = beeps.iter().filter_map(|b| flashes[0].iter().map(|f| (f - b) as f64 / 1e4).min_by(|a, b| a.abs().total_cmp(&b.abs()))).collect();
        eprintln!("flash after the beep, ms: {off:.1?}");
        assert!(beeps.len() > 15 && off.iter().all(|o| o.abs() < 25.0));
        // read again from anywhere, the sound is the same
        for at in [t.rate * 7 + 311, t.rate * 2 + 5, t.rate * 15] {
            let mut c = vec![0.0; 9600];
            t.read(at, &mut c);
            let same = b[at as usize * t.channels..].iter().zip(&c).all(|(a, b)| (a - b).abs() < 0.002);
            assert!(same, "at {at}");
        }
    }

    /// The same clip opened and closed again and again: its file is free at once, and the memory comes back.
    #[test]
    fn a_clip_is_let_go_at_once() {
        use windows::Win32::System::{ProcessStatus::*, Threading::GetCurrentProcess};
        let Some(clip) = std::env::var_os("PLUME_REPLAY_TEST_CLIP").map(PathBuf::from) else { return };
        // (in a program of its own: the memory of the tests that run beside it would be counted too)
        if std::env::var_os("PLUME_REPLAY_ALONE").is_none() {
            let mut again = std::process::Command::new(std::env::current_exe().unwrap());
            again.args(["--exact", "video::tests::a_clip_is_let_go_at_once", "--nocapture"]).env("PLUME_REPLAY_ALONE", "1");
            assert!(again.status().unwrap().success());
            return;
        }
        let d = std::env::temp_dir().join(format!("plume-replay-test-free-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (a, b) = (d.join("a.mp4"), d.join("b.mp4"));
        std::fs::copy(&clip, &a).unwrap();
        let memory = || unsafe {
            let mut m = PROCESS_MEMORY_COUNTERS_EX { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
            let _ = GetProcessMemoryInfo(GetCurrentProcess(), &mut m as *mut _ as _, m.cb);
            m.PrivateUsage as f64 / 1e6
        };
        let (mut told, mut slow) = (vec![], Duration::ZERO);
        for i in 0..24 {
            let mut p = Player::open(&a, || {});
            // (closed while it opens, while it plays, while it looks for a picture)
            if i % 4 != 0 {
                assert!(wait(&p, 20.0, |s| s.found()));
                p.play();
                assert!(wait(&p, 5.0, |s| s.u() > S / 20));
                p.glance(i as f64 / 2.0);
            }
            if i == 11 {
                eprintln!("open: {:.0} MB", memory());
            }
            let t = Instant::now();
            drop(p);
            slow = slow.max(t.elapsed());
            std::fs::rename(&a, &b).unwrap();
            std::fs::remove_file(&b).unwrap();
            std::fs::copy(&clip, &a).unwrap();
            std::thread::sleep(Duration::from_millis(150));
            told.push(memory());
        }
        eprintln!("closed in {slow:?} at most; memory after each, MB: {told:.0?}");
        assert!(told[23] - told[7] < 12.0);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A clip cut short or damaged anywhere: something is shown or it is said, never a wait without end.
    #[test]
    fn damaged_clips() {
        let Some(clip) = std::env::var_os("PLUME_REPLAY_TEST_CLIP").map(PathBuf::from) else { return };
        let d = std::env::temp_dir().join(format!("plume-replay-test-damaged-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let whole = std::fs::read(&clip).unwrap();
        let (mut shown, mut dead) = (0, 0);
        for i in 0..24usize {
            let mut b = whole.clone();
            if i < 8 {
                b.truncate(b.len() * (i + 1) / 9);
            } else {
                let mut x = i as u64 * 7919;
                // (the index first, then anywhere)
                let room = if i < 16 { 40_000.min(b.len()) } else { b.len() };
                for _ in 0..if i < 16 { 6 } else { 400 } {
                    x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                    b[(x >> 20) as usize % room] = (x >> 50) as u8;
                }
            }
            let f = d.join(format!("{i}.mp4"));
            std::fs::write(&f, b).unwrap();
            let mut p = Player::open(&f, || {});
            assert!(wait(&p, 20.0, |s| s.dead || s.found()), "{i}");
            for t in [20.0, 3.0, 11.5] {
                p.seek(t);
                assert!(wait(&p, 20.0, |s| s.dead || s.found() || !s.pics.is_empty()), "{i} at {t}");
            }
            if p.failed() { dead += 1 } else { shown += 1 }
        }
        eprintln!("24 damaged clips: {shown} shown, {dead} refused");
        let _ = std::fs::remove_dir_all(&d);
    }
}
