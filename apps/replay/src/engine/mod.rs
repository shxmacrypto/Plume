//! The capture of a game: its picture and its sound go round in memory, encoded by the graphics card, and a key makes a
//! clip of the last moments.
//!
//! What keeps it light, in order: nothing runs when no game does; a picture that would not be kept is not even copied;
//! two small paintings of the graphics card per picture, on the card that shows it; the encoder is a part of the chip that games
//! do not use; nothing is written to the disk before a clip is asked; the threads sleep until something happens.

pub mod card;
pub mod clock;
pub mod convert;
pub mod encode;
pub mod grab;
pub mod mf;
pub mod mp4;
pub mod planes;
pub mod ring;
pub mod sound;
pub mod tone;

use card::Card;
use clock::SECOND;
use encode::Encoder;
use grab::{Grab, How, Lost, Target};
use mf::Video;
use mp4::Shape;
use ring::{Cut, Ring};
use std::{
    path::Path,
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicI64, AtomicU32, Ordering::Relaxed},
    },
    thread::JoinHandle,
    time::Duration,
};
use windows::Win32::{
    Foundation::{E_ACCESSDENIED, HMODULE, HWND, POINT},
    Graphics::{
        Dxgi::DXGI_ERROR_SESSION_DISCONNECTED,
        Gdi::{HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint, MonitorFromWindow},
    },
};

/// What is captured, and how.
#[derive(Clone, Debug, PartialEq)]
pub struct Want {
    pub target: Target,
    pub fps: u32,
    /// The height of the clip at most (0: as the game).
    pub tall: u32,
    /// The clip has the shape the screen gives to the game, when it stretches it.
    pub stretch: bool,
    /// "light", "normal", "best".
    pub sharp: String,
    /// Seconds kept.
    pub keep: u32,
    pub pointer: bool,
    pub sound: sound::Want,
    /// The names of the sound tracks, as an editor shows them.
    pub names: [String; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// This Windows has no Media Foundation (editions "N").
    NoWindowsPart,
    /// No encoder in the graphics card, or it refused.
    NoEncoder,
    /// The game or the screen gives no picture.
    NoPicture,
    /// The pictures are all black.
    Black,
    NoSound,
    NoMic,
}

/// What the capture tells, from its own threads.
#[derive(Clone, Debug, PartialEq)]
pub enum Tell {
    /// Pictures arrive: a clip can be made. Told again each time the capture had to be opened again.
    Ready { size: (u32, u32), encoder: String },
    /// Something is wrong; with `true` the capture has ended.
    Wrong(Trouble, bool),
    /// What was wrong with the picture is over.
    Right,
    /// The game is gone: the capture has ended. What was kept still makes clips, as long as the engine is there.
    Gone,
}

/// What it has done so far.
#[derive(Default)]
pub struct Count {
    /// Pictures encoded, and those left out because the card was late.
    pub kept: AtomicU32,
    pub late: AtomicU32,
    /// Highest sound lately, in thousandths: the PC, the microphone.
    pub loud: [AtomicU32; 2],
    /// Time spent on each step, for the measures (100 ns): converting, giving to the encoder.
    #[cfg(feature = "test-hook")]
    pub spent: [std::sync::atomic::AtomicU64; 2],
}

#[derive(Default)]
struct Inside {
    stop: AtomicBool,
    pause: AtomicBool,
    /// Rung when one of the two above changes: nothing wakes up during a pause, which can last for hours.
    bell: (Mutex<()>, Condvar),
    count: Count,
    /// Whole pictures in a row that weigh nearly nothing.
    tiny: AtomicU32,
    /// When the capture last went round (`clock::now()`): one that no longer does is held by Windows or by a driver.
    turn: AtomicI64,
}

impl Inside {
    fn ring(&self) {
        // (taken first: a thread that has just looked, and is about to sleep, would not hear it)
        drop(lock(&self.bell.0));
        self.bell.1.notify_all();
    }

    /// Sleeps until the end of a pause, or of everything.
    fn wait(&self) {
        let mut g = lock(&self.bell.0);
        while self.pause.load(Relaxed) && !self.stop.load(Relaxed) {
            g = self.bell.1.wait(g).unwrap_or_else(|e| e.into_inner());
        }
    }
}

struct Kept {
    ring: Ring,
    shape: Shape,
    sounds: Vec<mp4::Sound>,
}

/// The capture of one game. Dropping it ends it and forgets what was kept.
pub struct Engine {
    inside: Arc<Inside>,
    kept: Arc<Mutex<Kept>>,
    thread: Option<JoinHandle<()>>,
    pub want: Want,
}

/// The sound of a moment is kept a little after its picture: a clip asked at an instant is taken that much later.
pub const SETTLE: Duration = Duration::from_millis(450);

/// Takes clips out of a capture, from any thread, also once the game is gone.
#[derive(Clone)]
pub struct Saver(Arc<Mutex<Kept>>);

impl Saver {
    /// The `secs` seconds before `until` (`clock::now()` when the key was pressed), taken in an instant; nothing is
    /// copied. None: nothing was captured then.
    pub fn clip(&self, secs: u32, until: i64) -> Option<Clip> {
        let mut k = lock(&self.0);
        let cut = k.ring.before(until, secs as i64 * SECOND)?;
        (!k.shape.sps.is_empty()).then(|| Clip { cut, shape: k.shape.clone(), sounds: k.sounds.clone() })
    }
}

/// What a clip is made of. [`Clip::write`] takes the time of a copy to the disk: for a worker thread.
pub struct Clip {
    cut: Cut,
    pub shape: Shape,
    sounds: Vec<mp4::Sound>,
}

impl Clip {
    pub fn seconds(&self) -> f64 {
        (self.cut.until - self.cut.from) as f64 / SECOND as f64
    }

    /// The pictures' times and weights, for the tests.
    #[cfg(feature = "test-hook")]
    pub fn tell_times(&self) {
        println!("from {} (+{} ms after a second)", self.cut.from, self.cut.from % SECOND / 10_000);
        let all: Vec<_> = self.cut.pieces.iter().flat_map(|p| &p.packets).filter(|p| p.track == ring::Track::Picture && p.at >= self.cut.from).collect();
        for w in all.windows(2) {
            if !w[1].key && w[1].len > 4 * w[0].len.max(400) {
                println!("   heavy at +{} ms, {} ms after a second, {} bytes", (w[1].at - self.cut.from) / 10_000, w[1].at % SECOND / 10_000, w[1].len);
            }
        }
        for p in self.cut.pieces.iter().flat_map(|p| &p.packets).filter(|p| p.track == ring::Track::Sound(0)).take(3) {
            let frames = (p.at - self.cut.from) as f64 * 48_000.0 / SECOND as f64;
            println!(
                "   sound at {:.2} ms from the first picture, laid {:.2} ms later",
                frames / 48.0,
                (((frames + 512.0) / 1024.0).floor() * 1024.0 - frames) / 48.0
            );
        }
    }

    /// About how many bytes it takes on the disk.
    pub fn bytes(&self) -> u64 {
        self.cut.pieces.iter().map(|p| p.bytes.len() as u64).sum::<u64>() + 200_000
    }

    /// What it may lack, from the number and the weight of its pictures. Nothing moved in it, for ten seconds or more: the same
    /// picture was then given again a few times a second (see `watch`), and a game that draws gives more, even a menu that
    /// stands still. Or each whole picture weighs nearly nothing, as black ones do (a plain menu too).
    pub fn doubt(&self) -> Option<Trouble> {
        let own = self.cut.pieces.iter().flat_map(|p| &p.packets).filter(|p| p.track == ring::Track::Picture && p.at >= self.cut.from && p.at < self.cut.until);
        let (all, heavy) = own.fold((0, false), |(n, h), p| (n + 1, h || p.key && p.len >= nothing(self.shape.w, self.shape.h)));
        doubt(self.seconds(), all, heavy)
    }

    /// Writes it as an MP4; the number of bytes. The file has its name only once it is whole and on the disk. `when` it
    /// happened: [`mp4::now`].
    pub fn write(&self, to: &Path, title: &str, when: u32) -> std::io::Result<u64> {
        let tmp = crate::files::undone(to);
        let r = (|| {
            let mut f = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(&tmp)?);
            let n = mp4::write(&mut f, &self.cut, &mp4::About { shape: &self.shape, sounds: &self.sounds, title, when }, sound::DELAY)?;
            let f = f.into_inner().map_err(|e| e.into_error())?;
            f.sync_all()?;
            drop(f);
            // (an antivirus, or a program that copies the folder elsewhere, may be reading the new file)
            let mut tries = 0;
            while let Err(e) = std::fs::rename(&tmp, to) {
                tries += 1;
                if tries > 20 {
                    return Err(e);
                }
                std::thread::sleep(Duration::from_millis(150));
            }
            // (its name too is on the disk before the clip is said saved: a PC that stops right then would find it nameless)
            let _ = std::fs::OpenOptions::new().write(true).open(to).and_then(|f| f.sync_all());
            Ok(n)
        })();
        if r.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        r
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A whole picture of anything but one colour weighs more, in bytes: a black one of 1080p is under a thousand.
fn nothing(w: u32, h: u32) -> u32 {
    w * h / 700
}

/// See [`Clip::doubt`]: `all` pictures in `secs`; `heavy`: one of the whole ones shows something.
fn doubt(secs: f64, all: u32, heavy: bool) -> Option<Trouble> {
    // (given again: four times a second, a little more with the grid of the pictures)
    if secs >= 10.0 && (all as f64) < 4.8 * secs { Some(Trouble::NoPicture) } else { (!heavy).then_some(Trouble::Black) }
}

/// The number of this Windows (26100: Windows 11 24H2).
pub fn build() -> u32 {
    use std::sync::OnceLock;
    static B: OnceLock<u32> = OnceLock::new();
    *B.get_or_init(|| {
        // (GetVersionEx answers what the program's manifest claims: this one tells the truth)
        use windows::Win32::System::{LibraryLoader::GetModuleHandleW, LibraryLoader::GetProcAddress, SystemInformation::OSVERSIONINFOW};
        type F = unsafe extern "system" fn(*mut OSVERSIONINFOW) -> i32;
        let mut v = OSVERSIONINFOW { dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32, ..Default::default() };
        unsafe {
            let ntdll: HMODULE = GetModuleHandleW(windows::core::w!("ntdll.dll")).unwrap_or_default();
            if let Some(f) = GetProcAddress(ntdll, windows::core::s!("RtlGetVersion")) {
                // SAFETY: the signature Windows documents for this name
                let f: F = std::mem::transmute(f);
                f(&mut v);
            }
        }
        v.dwBuildNumber
    })
}

/// The capture's threads do little, but on time: served at once when they wake, and on the economical cores where the
/// processor has some, so that the fast ones stay with the game.
pub(crate) fn quietly() {
    use windows::Win32::System::Threading::*;
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        #[cfg(feature = "test-hook")]
        if std::env::var_os("PLUME_REPLAY_FAST_CORES").is_some() {
            return;
        }
    }
    crate::sys::gently();
}

fn init_thread() {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
}

/// How many captures there are in this program, paused ones too.
static ALL: AtomicU32 = AtomicU32::new(0);

/// Nothing is captured, nor kept.
pub fn idle() -> bool {
    ALL.load(Relaxed) == 0
}

impl Engine {
    /// Starts, once the capture that went on `before` has ended: Windows gives a screen only once to a program, and some
    /// drivers do not bear two encoders. `tell` is called from the capture's threads.
    pub fn start(want: Want, before: Option<Engine>, tell: impl Fn(Tell) + Send + Sync + 'static) -> Engine {
        let inside = Arc::new(Inside::default());
        inside.turn.store(clock::now(), Relaxed);
        let bits = encode::bits(1920, 1080, want.fps, &want.sharp);
        let keep = want.keep.max(5) as i64 * SECOND;
        let kept = Arc::new(Mutex::new(Kept { ring: Ring::new(keep, ring::most(keep, bits)), shape: Shape::default(), sounds: vec![] }));
        let (i, k, w) = (inside.clone(), kept.clone(), want.clone());
        let tell: Arc<dyn Fn(Tell) + Send + Sync> = Arc::new(tell);
        ALL.fetch_add(1, Relaxed);
        let thread = std::thread::Builder::new()
            .name("capture".into())
            .spawn(move || {
                drop(before);
                // (only what comes now says whether this one is held up)
                i.turn.store(clock::now(), Relaxed);
                init_thread();
                quietly();
                run(&w, &i, &k, &tell);
            })
            .ok();
        Engine { inside, kept, thread, want }
    }

    pub fn count(&self) -> &Count {
        &self.inside.count
    }

    /// While it is on nothing is captured, nor listened to, and it costs nothing; what was kept still makes clips. It
    /// starts from nothing afterwards.
    pub fn pause(&self, on: bool) {
        self.inside.pause.store(on, Relaxed);
        self.inside.ring();
    }

    /// How long a clip can be now (100 ns), and the memory it takes.
    pub fn state(&self) -> (i64, usize) {
        lock(&self.kept).ring.state()
    }

    /// Changes how many seconds are kept, without losing what is there.
    pub fn keep(&mut self, secs: u32) {
        self.want.keep = secs;
        let keep = secs.max(5) as i64 * SECOND;
        let mut k = lock(&self.kept);
        let (w, h) = if k.shape.w > 0 { (k.shape.w, k.shape.h) } else { (1920, 1080) };
        k.ring.resize(keep, ring::most(keep, encode::bits(w, h, self.want.fps, &self.want.sharp)));
    }

    /// The capture goes on (false: it ended by itself, the game is gone or something is wrong for good).
    pub fn alive(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }

    /// Windows' capture, or a driver, has not answered for a while: nothing is kept any more, and this capture may take
    /// minutes to end.
    pub fn held_up(&self) -> bool {
        self.alive() && clock::now() - self.inside.turn.load(Relaxed) > 12 * SECOND
    }

    /// The program ends: the capture stops, and nobody waits for it.
    pub fn leave(mut self) {
        self.inside.stop.store(true, Relaxed);
        self.inside.ring();
        self.thread = None;
    }

    pub fn saver(&self) -> Saver {
        Saver(self.kept.clone())
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.inside.stop.store(true, Relaxed);
        self.inside.ring();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        ALL.fetch_sub(1, Relaxed);
    }
}

type Teller = Arc<dyn Fn(Tell) + Send + Sync>;

/// A game can be taken from its window or from its screen: the second is tried when the first sees nothing.
struct Way {
    front: bool,
    /// How many times it changed: twice at most, the first way is the good one.
    turns: u8,
    /// What was told to be wrong with the picture.
    told: bool,
    /// This way has given pictures, and some that were not black: it is not left for a black scene, nor because Windows
    /// refuses it for a moment.
    good: bool,
    bright: bool,
    /// Since when all is open (0: something is being opened): a failure long after that is not one more of the same.
    ready: i64,
}

fn run(w: &Want, i: &Arc<Inside>, k: &Arc<Mutex<Kept>>, tell: &Teller) {
    if !mf::present() {
        return tell(Tell::Wrong(Trouble::NoWindowsPart, true));
    }
    let Ok(_mf) = mf::Session::start() else { return tell(Tell::Wrong(Trouble::NoWindowsPart, true)) };
    // the sound has a thread of its own: it must not wait for a picture
    let sound = {
        let (w, i, k, tell) = (w.clone(), i.clone(), k.clone(), tell.clone());
        std::thread::Builder::new().name("sound".into()).spawn(move || {
            init_thread();
            quietly();
            // (of its own: it may end after the capture, see the end of `run`)
            let Ok(_mf) = mf::Session::start() else { return };
            listen(&w, &i, &k, &tell);
        })
    };
    let front = matches!(w.target, Target::Window(_)) && (grab::silent() || !grab::windows_without_border());
    let mut way = Way { front, turns: 0, told: false, good: false, bright: false, ready: 0 };
    #[cfg(feature = "test-hook")]
    if std::env::var_os("PLUME_REPLAY_FRONT").is_some() {
        way.front = true;
    }
    let mut failed = 0;
    while !i.stop.load(Relaxed) {
        i.turn.store(clock::now(), Relaxed);
        if i.pause.load(Relaxed) {
            paused(i, k);
            continue;
        }
        // (it is not asked a third time)
        if Card::falls() >= 2 {
            tell(Tell::Wrong(Trouble::NoEncoder, true));
            break;
        }
        way.ready = 0;
        match watch(w, i, k, tell, &mut way) {
            Ok(()) => break,
            Err(End::Gone) => {
                tell(Tell::Gone);
                break;
            }
            Err(End::Paused) => {
                paused(i, k);
                continue;
            }
            Err(End::Again) => failed = 0,
            Err(End::Wait) => {
                nap(i, 500);
                continue;
            }
            Err(End::Blind(t)) => {
                way.turns += 1;
                way.front = !way.front;
                (way.good, way.bright) = (false, false);
                if way.turns >= 2 && !way.told {
                    way.told = true;
                    tell(Tell::Wrong(t, false));
                }
            }
            Err(End::Failed(t)) => {
                if way.ready != 0 && clock::now() - way.ready > 10 * SECOND {
                    failed = 0;
                }
                failed += 1;
                if failed >= 6 {
                    tell(Tell::Wrong(t, true));
                    break;
                }
            }
        }
        nap(i, 150 * (failed + 1) as u64);
    }
    i.stop.store(true, Relaxed);
    i.ring();
    if let Ok(t) = sound {
        // (a device, or Windows' sound service, that does not answer: the next game does not wait for it)
        let until = clock::now() + 3 * SECOND;
        while !t.is_finished() && clock::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        if t.is_finished() {
            let _ = t.join();
        }
    }
}

/// Waits for the end of a pause. A clip never joins what was before and what comes after.
fn paused(i: &Inside, k: &Mutex<Kept>) {
    // (asleep, not held up)
    i.turn.store(i64::MAX, Relaxed);
    i.wait();
    i.turn.store(clock::now(), Relaxed);
    if !i.stop.load(Relaxed) {
        lock(k).ring.clear();
    }
}

/// Sleeps, but not past the end.
fn nap(i: &Inside, ms: u64) {
    let mut left = ms;
    while left > 0 && !i.stop.load(Relaxed) {
        let n = left.min(50);
        std::thread::sleep(Duration::from_millis(n));
        left -= n;
    }
}

enum End {
    /// The size changed, the screens did, or Windows took the picture back: open again.
    Again,
    /// Nobody may look at the screen for now: the PC is locked, or Windows asks for a permission.
    Wait,
    Paused,
    Gone,
    /// This way of taking the game sees nothing.
    Blind(Trouble),
    Failed(Trouble),
}

fn monitor_of(t: Target) -> HMONITOR {
    unsafe {
        match t {
            Target::Window(h) => MonitorFromWindow(HWND(h as _), MONITOR_DEFAULTTONEAREST),
            Target::Screen(m) => HMONITOR(m as _),
            #[cfg(any(test, feature = "test-hook"))]
            Target::Fake { .. } => MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY),
        }
    }
}

/// How much wider than drawn the screen shows this. (Made-up pictures are on no screen: a test says.)
fn wider(t: Target, monitor: HMONITOR) -> f64 {
    match t {
        Target::Window(_) | Target::Screen(_) => card::wider(monitor),
        #[cfg(any(test, feature = "test-hook"))]
        Target::Fake { .. } => std::env::var("PLUME_REPLAY_WIDER").ok().and_then(|v| v.parse().ok()).unwrap_or(1.0),
    }
}

/// The screen where a new capture of everything would start: the main one.
pub fn main_screen() -> isize {
    unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) }.0 as isize
}

/// Seconds without a picture, or with black ones only, before the other way is tried.
const PATIENCE: i64 = 5;
const BLACK: u32 = 10;
/// Seconds without a new picture of a game that fills the screen, in front, before it is said. (A game that is loading may
/// stand still for some.)
const STILL: i64 = 20;

/// The game's place on its screen is as black as its window: the scene is, or the game forbids being captured, and the
/// screen would give nothing better. (Also said when the screen cannot be looked at.) Nothing of it is kept.
fn as_black(card: &Card, game: HWND, how: &How, convert: &mut convert::Convert) -> bool {
    let Ok(mut screen) = Grab::open(card, Target::Window(game.0 as isize), &How { front: true, ..*how }) else { return true };
    let end = clock::now() + SECOND / 2;
    while clock::now() < end {
        match screen.next(100) {
            Ok(Some(shot)) => return convert.dark(card, &shot).unwrap_or(true),
            Ok(None) => {}
            Err(_) => return true,
        }
    }
    true
}

/// Captures until something has to be opened again.
fn watch(w: &Want, i: &Arc<Inside>, k: &Arc<Mutex<Kept>>, tell: &Teller, way: &mut Way) -> Result<(), End> {
    let monitor = monitor_of(w.target);
    let game = if let Target::Window(h) = w.target { Some(HWND(h as _)) } else { None };
    #[cfg(feature = "test-hook")]
    let game = game.or_else(|| std::env::var_os("PLUME_REPLAY_FILLS").map(|_| HWND(grab::MADE_UP as _)));
    // (refused by a card without a video part, or without its real driver: the game has nothing to do with it)
    let card = Card::of(monitor).map_err(|_| End::Failed(Trouble::NoEncoder))?;
    card.go_first();
    let manager = card.unknown().and_then(|u| mf::manager(&u)).map_err(|_| End::Failed(Trouble::NoEncoder))?;
    let white = card.output.as_ref().and_then(card::light);
    #[cfg(feature = "test-hook")]
    let white = if std::env::var_os("PLUME_REPLAY_HDR").is_some() { Some(2.5) } else { white };
    let how = How { fps: w.fps, refresh: grab::refresh(monitor), pointer: w.pointer, hdr: white.is_some(), front: way.front };
    let mut grab = match Grab::open(&card, w.target, &how) {
        Ok(g) => g,
        Err(_) if game.is_some_and(|g| !grab::there(g)) => return Err(End::Gone),
        Err(e) if (way.front || game.is_none()) && [E_ACCESSDENIED, DXGI_ERROR_SESSION_DISCONNECTED].contains(&e.code()) => return Err(End::Wait),
        Err(_) if game.is_some() && way.turns < 2 && !way.good => return Err(End::Blind(Trouble::NoPicture)),
        Err(_) => return Err(End::Failed(Trouble::NoPicture)),
    };
    way.ready = clock::now();
    let step = encode::step(w.fps);

    // the first picture tells the size
    let mut since = clock::now();
    let first = loop {
        i.turn.store(clock::now(), Relaxed);
        if i.stop.load(Relaxed) {
            return Ok(());
        }
        if i.pause.load(Relaxed) {
            return Err(End::Paused);
        }
        match grab.next(200) {
            Ok(Some(s)) => break s,
            Ok(None) => {}
            Err(Lost::Gone) => return Err(End::Gone),
            Err(Lost::Again) => return Err(End::Failed(Trouble::NoPicture)),
        }
        // (a game that is not in front may have nothing to show)
        if game.is_some_and(|g| !grab::is_front(g)) {
            since = clock::now();
        } else if clock::now() - since > PATIENCE * SECOND {
            if game.is_some() && way.turns < 2 {
                return Err(End::Blind(Trouble::NoPicture));
            }
            if !way.told {
                way.told = true;
                tell(Tell::Wrong(Trouble::NoPicture, false));
            }
        }
    };
    way.good = true;
    way.ready = 0;
    let from = first.size();
    // (a change of the screens opens all again: what is asked here stays true)
    let wide = if w.stretch { wider(w.target, monitor) } else { 1.0 };
    let (vw, vh) = convert::size_for(from.0, from.1, wide, w.tall);
    let v = Video { w: vw, h: vh, fps: w.fps, bits: encode::bits(vw, vh, w.fps, &w.sharp), wide };
    let mut convert = convert::Convert::new(&card, &v, &manager, white).map_err(|_| End::Failed(Trouble::NoEncoder))?;
    {
        let mut k = lock(k);
        if (k.shape.w, k.shape.h, k.shape.fps) != (vw, vh, w.fps) {
            k.ring.clear();
            k.shape = Shape { w: vw, h: vh, fps: w.fps, ..Default::default() };
        }
        // (what is kept may have been changed since the start: the ring knows)
        let keep = k.ring.keep();
        k.ring.resize(keep, ring::most(keep, v.bits));
    }
    i.tiny.store(0, Relaxed);
    let out = {
        let (k, i) = (k.clone(), i.clone());
        let nothing = nothing(vw, vh) as usize;
        let mut new = true;
        Box::new(move |at: i64, key: bool, d: &[u8]| {
            if key {
                if d.len() < nothing {
                    i.tiny.fetch_add(1, Relaxed);
                } else {
                    i.tiny.store(0, Relaxed);
                }
            }
            let mut k = lock(&k);
            let Kept { ring, shape, .. } = &mut *k;
            // what the decoder must know first is the same for a whole clip: when it is not after an opening, what was
            // kept before goes
            if new && key {
                new = false;
                let mut s = shape.clone();
                if mp4::lay(d, &mut vec![], &mut s) {
                    ring.clear();
                }
            }
            ring.picture(at, key, |b| {
                mp4::lay(d, b, shape);
            });
        })
    };
    let encoder = Encoder::open(&card, &v, &manager, out).map_err(|_| End::Failed(Trouble::NoEncoder))?;
    let mut ready = false;

    // pictures are laid on a regular grid: editors like it better than times that tremble. It starts now: an encoder takes a
    // few tenths of a second to open, and a clip would begin with a picture that stands still as long.
    let mut first = first;
    first.at = first.at.max(clock::now());
    let zero = first.at;
    let mut last = -1i64;
    let mut whole = i64::MIN / 2;
    let mut shown = Some(first);
    let mut again = None;
    let mut changed: Option<((u32, u32), i64)> = None;
    let mut late: Option<i64> = None;
    let mut dark = false;
    // when the screen was last looked at, for a window that gives only black
    let mut looked = i64::MIN / 2;
    // when a new picture was last shown, and whether the last one of the clip is the same as the one before
    let (mut moved, mut still) = (clock::now(), false);
    // the pictures of the clip that had none in the last second, and for how many seconds in a row
    let (mut without, mut thin) = (0, 0);
    while !i.stop.load(Relaxed) {
        i.turn.store(clock::now(), Relaxed);
        if encoder.broken() {
            return Err(End::Failed(Trouble::NoEncoder));
        }
        if i.pause.load(Relaxed) {
            return Err(End::Paused);
        }
        // (some encoders open, take pictures, and give none back: said only once a clip can really be made)
        if !ready && encoder.works() {
            ready = true;
            way.ready = clock::now();
            tell(Tell::Ready { size: (vw, vh), encoder: encoder.name.clone() });
        }
        if let Some(shot) = shown.take() {
            #[cfg(feature = "test-hook")]
            encode::trace(&format!("shot {:.1}", (shot.at - zero) as f64 / 1e4));
            moved = clock::now();
            let n = ((shot.at - zero) + step / 2) / step;
            if n > last {
                // (another size for good: the encoder has to be opened again; for an instant, the picture is fitted)
                let size = shot.size();
                if size != from && convert::size_for(size.0, size.1, wide, w.tall) != (vw, vh) {
                    match changed {
                        Some((s, t)) if s == size && clock::now() - t > SECOND => return Err(End::Again),
                        Some((s, _)) if s == size => {}
                        _ => changed = Some((size, clock::now())),
                    }
                } else {
                    changed = None;
                }
                let at = zero + n * step;
                let key = at - whole >= SECOND - step / 2;
                #[cfg(feature = "test-hook")]
                let t0 = clock::now();
                let sample = if encoder.ready() { convert.sample(&shot).map_err(|_| End::Failed(Trouble::NoEncoder))? } else { None };
                if key && i.tiny.load(Relaxed) >= 3 {
                    dark = convert.dark(&card, &shot).unwrap_or(false);
                }
                drop(shot);
                #[cfg(feature = "test-hook")]
                i.count.spent[0].fetch_add((clock::now() - t0) as u64, Relaxed);
                match sample {
                    Some(s) => {
                        #[cfg(feature = "test-hook")]
                        let t0 = clock::now();
                        encoder.push(&s, at, step, key).map_err(|_| End::Failed(Trouble::NoEncoder))?;
                        #[cfg(feature = "test-hook")]
                        i.count.spent[1].fetch_add((clock::now() - t0) as u64, Relaxed);
                        if !still {
                            without += n - last - 1;
                        }
                        still = false;
                        last = n;
                        late = None;
                        i.count.kept.fetch_add(1, Relaxed);
                        again = Some(s);
                        if key {
                            whole = at;
                            thin = if without >= 2 { thin + 1 } else { 0 };
                            without = 0;
                            if thin == 2 {
                                #[cfg(feature = "test-hook")]
                                encode::trace("more");
                                grab.all();
                            }
                            // once a second: is all still as it was?
                            if card.old() || game.is_some() && monitor_of(w.target) != monitor {
                                return Err(End::Again);
                            }
                            if encoder.silent(3) {
                                return Err(End::Failed(Trouble::NoEncoder));
                            }
                            let tiny = i.tiny.load(Relaxed);
                            // (before two seconds, no whole picture of this opening may have been weighed yet)
                            if tiny == 0 && ready && at - zero >= 2 * SECOND {
                                way.bright = true;
                                if way.told {
                                    way.told = false;
                                    tell(Tell::Right);
                                }
                            }
                            // (a black scene ends; a game that took the screen for itself after its first pictures stays black)
                            let long = || grab::exclusive() || tiny >= 3 * BLACK && game.is_some_and(grab::fills);
                            if tiny >= BLACK && dark && game.is_none_or(grab::is_front) && (!way.bright || long()) {
                                // (many games begin in the dark: their window is left only for a screen that shows more)
                                if let Some(g) = game
                                    && !way.front
                                    && way.turns < 2
                                    && at - looked >= BLACK as i64 * SECOND
                                {
                                    looked = at;
                                    if !as_black(&card, g, &how, &mut convert) {
                                        return Err(End::Blind(Trouble::Black));
                                    }
                                }
                                if !way.told && (game.is_none() || tiny >= 2 * BLACK) {
                                    way.told = true;
                                    tell(Tell::Wrong(Trouble::Black, false));
                                }
                            }
                        }
                    }
                    None => {
                        i.count.late.fetch_add(1, Relaxed);
                        if stuck(&mut late) {
                            return Err(End::Failed(Trouble::NoEncoder));
                        }
                    }
                }
            } else if shot.at < zero
                && let Some(s) = convert.sample(&shot).map_err(|_| End::Failed(Trouble::NoEncoder))?
            {
                // (it came while the encoder was being opened: when nothing moves after it, it is the one given again)
                again = Some(s);
            }
        }
        match grab.next(250) {
            Ok(s) => shown = s,
            Err(Lost::Gone) => return Err(End::Gone),
            Err(Lost::Again) => return Err(End::Again),
        }
        // nothing moves: the same picture a few times a second, so that a clip can start anywhere and ends with the key
        // (an encoder may keep a picture until it is given the next one)
        if shown.is_none() {
            let now = clock::now();
            let n = (now - zero) / step;
            if (n - last) * step < SECOND / 5 {
                continue;
            }
            let Some(s) = &again else { continue };
            if !encoder.ready() {
                if stuck(&mut late) {
                    return Err(End::Failed(Trouble::NoEncoder));
                }
                continue;
            }
            let at = zero + n * step;
            let key = at - whole >= SECOND;
            if key {
                whole = at;
                if card.gone() || card.old() || game.is_some() && monitor_of(w.target) != monitor {
                    return Err(End::Again);
                }
                if encoder.silent(3) {
                    return Err(End::Failed(Trouble::NoEncoder));
                }
                // (the game took the screen for itself after its first pictures: its window says nothing any more. A game that is
                // not in front may have nothing to show, nor one that is loading and does not answer Windows; and nothing could
                // move while the PC slept)
                if !game.is_some_and(|g| grab::is_front(g) && !grab::busy(g)) || now - i.turn.load(Relaxed) > 5 * SECOND {
                    moved = now;
                }
                if now - moved > PATIENCE * SECOND && !way.front && way.turns < 2 && grab::exclusive() {
                    return Err(End::Blind(Trouble::NoPicture));
                }
                // (OpenGL, which Windows 11 shows to nobody since its version 24H2 when a game holds the screen with it: the
                // clips would be one picture that stands still)
                if now - moved > STILL * SECOND && !way.told && game.is_some_and(grab::fills) {
                    way.told = true;
                    tell(Tell::Wrong(Trouble::NoPicture, false));
                }
            }
            (last, late, still) = (n, None, true);
            encoder.push(s, at, step, key).map_err(|_| End::Failed(Trouble::NoEncoder))?;
        }
    }
    Ok(())
}

/// The encoder refuses pictures, and has for three seconds: it will not come back. (Judged only when one is refused:
/// when nothing moves, nothing is asked of it.)
fn stuck(late: &mut Option<i64>) -> bool {
    let now = clock::now();
    now - *late.get_or_insert(now) > 3 * SECOND
}

fn listen(w: &Want, i: &Inside, k: &Mutex<Kept>, tell: &Teller) {
    // (how loud it was says nothing any more of a sound that is missing)
    let deaf = |d: sound::Deaf| {
        let mic = d == sound::Deaf::Mic;
        i.count.loud[(mic && w.sound.pc != sound::Pc::Nothing) as usize].store(0, Relaxed);
        tell(Tell::Wrong(if mic { Trouble::NoMic } else { Trouble::NoSound }, false));
    };
    while !i.stop.load(Relaxed) {
        if i.pause.load(Relaxed) {
            i.wait();
            continue;
        }
        let mut last = clock::now();
        let (sounds, missing) = sound::Sounds::open(&w.sound, last, [&w.names[0], &w.names[1]]);
        missing.into_iter().for_each(deaf);
        let Some(mut s) = sounds else { return };
        lock(k).sounds = s.about.clone();
        // (while it is paused no device is listened to: Windows shows that the microphone is free)
        while !i.stop.load(Relaxed) && !i.pause.load(Relaxed) {
            let nap = clock::now();
            std::thread::sleep(Duration::from_millis(200));
            let now = clock::now();
            // the PC slept, and its clock went on: all is opened again, or the whole night would be made up in silence. (It may
            // have slept outside of this nap, where a device can also take seconds to answer)
            if now - nap > 5 * SECOND || now - last > 60 * SECOND {
                break;
            }
            last = now;
            let mut packets: Vec<(u8, i64, Vec<u8>)> = vec![];
            if s.visit(|n, at, d| packets.push((n, at, d.to_vec()))).is_err() {
                return deaf(sound::Deaf::Pc);
            }
            for (n, p) in s.peaks().into_iter().enumerate().take(2) {
                i.count.loud[n].store((p * 1000.0) as u32, Relaxed);
            }
            s.lost().into_iter().for_each(deaf);
            if !packets.is_empty() {
                let mut k = lock(k);
                for (n, at, d) in packets {
                    k.ring.sound(n, at, |b| b.extend_from_slice(&d));
                }
            }
        }
    }
}
