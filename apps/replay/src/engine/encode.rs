//! The encoder of the graphics card, driven by hand through Media Foundation: the same code for Intel, NVIDIA and AMD.
//! It has a part of the chip of its own; what is asked of it is chosen so that it does not also use the part that draws
//! the game (no analysis pass, no look-ahead, no picture that waits for the next one).

use super::{
    card::{AMD, Card, INTEL, NVIDIA},
    clock::{self, SECOND},
    mf::{self, Video},
};
use std::{
    collections::VecDeque,
    mem::ManuallyDrop,
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    },
    thread::JoinHandle,
    time::Duration,
};
use windows::{
    Win32::{Media::MediaFoundation::*, System::Variant::VARIANT},
    core::{GUID, Interface, Result},
};

/// Encoded pictures as they come out: when, whether it stands on its own, its bytes ("Annex B").
pub type Out = Box<dyn FnMut(i64, bool, &[u8]) + Send>;

/// The encoder's interfaces are made to be used from several threads (it is an asynchronous transform).
struct Shared<T>(T);
unsafe impl<T> Send for Shared<T> {}
unsafe impl<T> Sync for Shared<T> {}

/// What matters most in an encoding.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Care {
    /// 0: the time a picture takes; 100: what it looks like.
    pub fine: u32,
    /// Pictures between two whole ones.
    pub whole: u32,
    /// Nobody waits for each picture (a file made from a clip); beside a game, they have to be on time.
    pub last: bool,
}

pub struct Encoder {
    mft: Arc<Shared<IMFTransform>>,
    line: Arc<Mutex<Line>>,
    /// Held while a picture is taken out of the encoder, and while it is closed; true: it is closed, nothing more is asked of it.
    closed: Arc<Mutex<bool>>,
    broken: Arc<AtomicBool>,
    /// How many things happened, and whether it gave everything. Rung each time, for who waits (see [`Encoder::wait`]).
    bell: Arc<(Mutex<(u64, bool)>, Condvar)>,
    heard: AtomicU64,
    thread: Option<JoinHandle<()>>,
    pub name: String,
    /// What tells it from the others of this PC ([`Known::id`]).
    id: String,
}

/// Encoders are opened and closed one at a time: some drivers do not bear two at once.
static ONE: Mutex<()> = Mutex::new(());

/// The pictures that wait for the encoder. It takes one at a time, and not at a regular pace (Intel's looks at its work
/// 64 times a second), nor does a game give them at one: without a line, one picture in twelve was left out on a screen
/// of 144 Hz.
struct Line {
    codec: Option<ICodecAPI>,
    /// How many pictures the encoder asks for.
    wants: u32,
    /// The picture, and whether it must stand on its own.
    waiting: VecDeque<(IMFSample, bool)>,
    /// No more will come: once the last one is given, the encoder is to give back all it holds.
    ending: bool,
    /// Pictures it took since it last gave one back, and when it took the first of them.
    owed: (u32, i64),
    /// It gave one, once at least.
    gave: bool,
}

// SAFETY: these interfaces are free-threaded, and only used by the thread that holds the lock
unsafe impl Send for Line {}

/// Past that many, the card really cannot follow: pictures are left out.
const LINE: usize = 4;

impl Line {
    /// Gives the encoder what it asks for, as long as there is something.
    fn feed(&mut self, mft: &IMFTransform) -> Result<()> {
        while self.wants > 0
            && let Some((s, key)) = self.waiting.pop_front()
        {
            self.wants -= 1;
            #[cfg(feature = "test-hook")]
            trace("push");
            unsafe {
                if key && let Some(c) = &self.codec {
                    let _ = c.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &number(1));
                }
                match mft.ProcessInput(0, &s, 0) {
                    // (some drivers ask for a picture, then say they are not ready for it: it is given again a little later)
                    Err(e) if e.code() == MF_E_NOTACCEPTING => {
                        self.wants += 1;
                        self.waiting.push_front((s, key));
                        return Ok(());
                    }
                    r => r?,
                }
            }
            if self.owed.0 == 0 {
                self.owed.1 = clock::now();
            }
            self.owed.0 += 1;
        }
        if self.ending && self.waiting.is_empty() {
            self.ending = false;
            unsafe {
                mft.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0)?;
                mft.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)?;
            }
        }
        Ok(())
    }
}

fn lock(l: &Mutex<Line>) -> MutexGuard<'_, Line> {
    l.lock().unwrap_or_else(|e| e.into_inner())
}

fn vendor_of(a: &IMFActivate) -> Option<u32> {
    // "VEN_8086"
    let t = mf::text(&a.cast().ok()?, &MFT_ENUM_HARDWARE_VENDOR_ID_Attribute)?;
    u32::from_str_radix(t.trim().trim_start_matches("VEN_").trim_start_matches("0x"), 16).ok()
}

/// An encoder Windows knows.
struct Known {
    at: IMFActivate,
    name: String,
    /// The device whose driver brought it: "PCI\VEN_1002&DEV_744C&…". Empty: it does not say.
    by: String,
}

impl Known {
    /// Two drivers of one maker give the same name to theirs.
    fn id(&self) -> String {
        format!("{} {}", self.name, self.by)
    }
}

/// Where Windows writes it: it has no public name, but Windows itself opens an encoder with it.
pub const BY: GUID = GUID::from_u128(0x556155e0_8b27_44ac_8dbf_2547b9bd7112);

/// The H.264 encoders of a card, best first.
fn found(card: &Card) -> Vec<Known> {
    let kind = |g| (MFMediaType_Video, g);
    let mut all: Vec<Known> =
        mf::find(MFT_CATEGORY_VIDEO_ENCODER, MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER, kind(MFVideoFormat_NV12), kind(MFVideoFormat_H264))
            .into_iter()
            .filter_map(|at| {
                let said = |k| at.cast().ok().and_then(|t| mf::text(&t, k)).unwrap_or_default();
                let (name, by) = (said(&MFT_FRIENDLY_NAME_Attribute), said(&BY));
                let maker = vendor_of(&at).or_else(|| {
                    let n = name.to_ascii_lowercase();
                    [("nvidia", NVIDIA), ("amd", AMD), ("intel", INTEL)].iter().find(|(k, _)| n.contains(k)).map(|k| k.1)
                });
                maker.is_none_or(|v| v == card.vendor).then_some(Known { at, name, by })
            })
            .collect();
    let mute = MUTE.lock().unwrap_or_else(|e| e.into_inner());
    arrange(&mut all, &format!("VEN_{:04X}&DEV_{:04X}", card.vendor, card.device), |k| {
        let id = k.id();
        (k.by.clone(), mute.iter().filter(|m| **m == id).count())
    });
    all
}

/// Those that took pictures and never gave one back, once for each time.
static MUTE: Mutex<Vec<String>> = Mutex::new(vec![]);

/// Puts first the encoder that the driver of this very card brought (`own`: "VEN_1002&DEV_744C"), when another card of the
/// same maker has one too: a processor of AMD beside a card of AMD has two drivers, and an encoder of each under the same
/// name. The processor's comes first in Windows' list; it takes the card's pictures, and never gives one back. `say`: the
/// device each one comes from, and how many times it stayed silent: those go last.
fn arrange<T>(all: &mut [T], own: &str, say: impl Fn(&T) -> (String, usize)) {
    let place = |by: &str| if by.is_empty() { 1 } else { 2 * !by.to_ascii_uppercase().contains(own) as u8 };
    let two = all.iter().any(|t| place(&say(t).0) == 2);
    all.sort_by_cached_key(|t| {
        let (by, silent) = say(t);
        (silent, if two { place(&by) } else { 0 })
    });
}

fn number(n: u32) -> VARIANT {
    VARIANT::from(n)
}

impl Encoder {
    /// The first encoder of this card that takes such a video, beside a game.
    pub fn open(card: &Card, v: &Video, manager: &IMFDXGIDeviceManager, out: Out) -> Result<Encoder> {
        Encoder::open_with(card, v, Care { fine: 0, whole: v.fps, last: false }, manager, out)
    }

    pub fn open_with(card: &Card, v: &Video, care: Care, manager: &IMFDXGIDeviceManager, out: Out) -> Result<Encoder> {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut why = windows::core::Error::from_hresult(MF_E_TOPO_CODEC_NOT_FOUND);
        for k in found(card) {
            #[cfg(feature = "test-hook")]
            trace(&format!("opens {}", k.id()));
            match unsafe { prepare(&k.at, v, care, manager) } {
                // (one that refuses to start is closed too)
                Ok((mft, codec)) => {
                    return Encoder::run(mft, codec, &k, care, out).inspect_err(|_| {
                        let _ = unsafe { k.at.ShutdownObject() };
                    });
                }
                Err(e) => {
                    why = e;
                    let _ = unsafe { k.at.ShutdownObject() };
                }
            }
        }
        Err(why)
    }

    fn run(mft: IMFTransform, codec: Option<ICodecAPI>, known: &Known, care: Care, mut out: Out) -> Result<Encoder> {
        let events: IMFMediaEventGenerator = mft.cast()?;
        unsafe {
            mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
            mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
        }
        let mft = Arc::new(Shared(mft));
        let line = Arc::new(Mutex::new(Line { codec, wants: 0, waiting: VecDeque::new(), ending: false, owed: (0, 0), gave: false }));
        let closed = Arc::new(Mutex::new(false));
        let broken = Arc::new(AtomicBool::new(false));
        let bell = Arc::new((Mutex::new((0, false)), Condvar::new()));
        let rung = bell.clone();
        let (m, l, c, b, e) = (mft.clone(), line.clone(), closed.clone(), broken.clone(), Shared(events));
        let thread = std::thread::Builder::new()
            .name("encoded".into())
            .spawn(move || {
                let e = e;
                if care.last {
                    crate::sys::gently()
                } else {
                    super::quietly()
                }
                #[cfg(feature = "test-hook")]
                let (mute, mut gives) = (made_up("PLUME_REPLAY_MUTE"), if care.last && made_up("PLUME_REPLAY_GIVES_UP") { 360 } else { u32::MAX });
                let ring = |over: bool| {
                    let mut r = rung.0.lock().unwrap_or_else(|e| e.into_inner());
                    *r = (r.0 + 1, over);
                    rung.1.notify_all();
                };
                // (it sleeps in GetEvent: woken once per picture, and at the end)
                while let Ok(ev) = unsafe { e.0.GetEvent(MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS(0)) } {
                    let kind = MF_EVENT_TYPE(unsafe { ev.GetType() }.unwrap_or(0) as i32);
                    #[cfg(feature = "test-hook")]
                    trace(if kind == METransformNeedInput { "need" } else { "have" });
                    if kind == METransformNeedInput {
                        let mut l = lock(&l);
                        l.wants += 1;
                        if let Err(e) = l.feed(&m.0) {
                            gave_up("given a picture", &e);
                            b.store(true, Relaxed);
                        }
                    } else if kind == METransformHaveOutput {
                        #[cfg(feature = "test-hook")]
                        if mute {
                            continue;
                        }
                        #[cfg(feature = "test-hook")]
                        {
                            gives = gives.saturating_sub((gives != u32::MAX) as u32);
                            if gives == 0 {
                                gave_up("made up", &windows::core::Error::from_hresult(MF_E_UNEXPECTED));
                                break;
                            }
                        }
                        let closed = c.lock().unwrap_or_else(|e| e.into_inner());
                        if *closed {
                            break;
                        }
                        let one = unsafe { take(&m.0, &mut out) }.unwrap_or_else(|e| {
                            gave_up("asked for one", &e);
                            b.store(true, Relaxed);
                            false
                        });
                        drop(closed);
                        let mut l = lock(&l);
                        if one {
                            (l.owed.0, l.gave) = (0, true);
                        }
                        // (it may have refused a picture until this one was taken)
                        if let Err(e) = l.feed(&m.0) {
                            gave_up("given a picture", &e);
                            b.store(true, Relaxed);
                        }
                    } else if kind == METransformDrainComplete {
                        return ring(true);
                    } else if kind == MEError {
                        gave_up("by itself", &windows::core::Error::from_hresult(unsafe { ev.GetStatus() }.unwrap_or(MF_E_UNEXPECTED)));
                        break;
                    }
                    ring(false);
                }
                b.store(true, Relaxed);
                ring(true);
            })
            .map_err(|_| windows::core::Error::from_hresult(MF_E_UNEXPECTED))?;
        Ok(Encoder { mft, line, closed, broken, bell, heard: AtomicU64::new(0), thread: Some(thread), name: known.name.clone(), id: known.id() })
    }

    /// It can take a picture, now or very soon.
    pub fn ready(&self) -> bool {
        lock(&self.line).waiting.len() < LINE
    }

    /// Sleeps until something new happens (it wants a picture, it gave one), or for `ms`.
    pub fn wait(&self, ms: u64) {
        let b = self.bell.0.lock().unwrap_or_else(|e| e.into_inner());
        let heard = self.heard.load(Relaxed);
        let (b, _) = self.bell.1.wait_timeout_while(b, Duration::from_millis(ms), |b| b.0 == heard && !b.1).unwrap_or_else(|e| e.into_inner());
        self.heard.store(b.0, Relaxed);
    }

    /// No more pictures: it is to give all those it still holds. [`Encoder::over`] tells when it has.
    pub fn end(&self) -> Result<()> {
        let mut l = lock(&self.line);
        l.ending = true;
        l.feed(&self.mft.0)
    }

    pub fn over(&self) -> bool {
        self.bell.0.lock().unwrap_or_else(|e| e.into_inner()).1
    }

    /// Another number of bits a second, from now on.
    pub fn bits(&self, bits: u32) {
        if let Some(c) = &lock(&self.line).codec {
            unsafe {
                let _ = c.SetValue(&CODECAPI_AVEncCommonMaxBitRate, &number(bits / 2 * 3));
                let _ = c.SetValue(&CODECAPI_AVEncCommonMeanBitRate, &number(bits));
            }
        }
    }

    /// The driver gave up: it has to be opened again.
    pub fn broken(&self) -> bool {
        self.broken.load(Relaxed)
    }

    /// It gave an encoded picture, once at least: before that nothing says that it works.
    pub fn works(&self) -> bool {
        lock(&self.line).gave
    }

    /// It takes pictures, and has given none back for so many seconds.
    pub fn silent(&self, secs: i64) -> bool {
        let l = lock(&self.line);
        l.owed.0 > 2 && clock::now() - l.owed.1 > secs * SECOND
    }

    /// Gives it a picture. `key`: one that stands on its own, where a clip can start.
    pub fn push(&self, s: &IMFSample, at: i64, long: i64, key: bool) -> Result<()> {
        unsafe {
            s.SetSampleTime(at)?;
            s.SetSampleDuration(long)?;
        }
        let mut l = lock(&self.line);
        l.waiting.push_back((s.clone(), key));
        l.feed(&self.mft.0)
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        {
            let mut l = lock(&self.line);
            l.waiting.clear();
            // (what it still asks for is not answered)
            (l.wants, l.ending) = (0, false);
            // (where there is another one, it is tried first the next time)
            if !l.gave && l.owed.0 > 0 && clock::now() - l.owed.1 > 2 * SECOND {
                MUTE.lock().unwrap_or_else(|e| e.into_inner()).push(std::mem::take(&mut self.id));
            }
        }
        // (Windows forbids any use of an encoder after `Shutdown`: the picture being taken out is waited for)
        let mut closed = self.closed.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            let _ = self.mft.0.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0);
            let _ = self.mft.0.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            let _ = self.mft.0.ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
            // (this also ends the thread's wait)
            if let Ok(s) = self.mft.0.cast::<IMFShutdown>() {
                let _ = s.Shutdown();
            }
        }
        *closed = true;
        drop(closed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Opens an encoder and tells it what is wanted. It says no here when it cannot.
unsafe fn prepare(a: &IMFActivate, v: &Video, care: Care, manager: &IMFDXGIDeviceManager) -> Result<(IMFTransform, Option<ICodecAPI>)> {
    unsafe {
        let mft: IMFTransform = a.ActivateObject()?;
        let at = mft.GetAttributes()?;
        at.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
        mft.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, manager.as_raw() as usize)?;
        #[cfg(feature = "test-hook")]
        let low = std::env::var_os("PLUME_REPLAY_LOW").is_some();
        #[cfg(not(feature = "test-hook"))]
        let low = false;
        if low {
            let _ = at.SetUINT32(&MF_LOW_LATENCY, 1);
        }
        let codec = mft.cast::<ICodecAPI>().ok();
        let tune = |c: &ICodecAPI| {
            let set = |k: &GUID, n: VARIANT| {
                let _ = c.SetValue(k, &n);
            };
            set(&CODECAPI_AVEncCommonRateControlMode, number(eAVEncCommonRateControlMode_PeakConstrainedVBR.0 as u32));
            set(&CODECAPI_AVEncCommonMeanBitRate, number(v.bits));
            set(&CODECAPI_AVEncCommonMaxBitRate, number(v.bits / 2 * 3));
            set(&CODECAPI_AVEncCommonBufferSize, number(v.bits / 8 * 2));
            set(&CODECAPI_AVEncCommonQualityVsSpeed, number(care.fine));
            set(&CODECAPI_AVEncMPVDefaultBPictureCount, number(0));
            set(&CODECAPI_AVEncMPVGOPSize, number(care.whole));
            set(&CODECAPI_AVLowLatencyMode, VARIANT::from(low));
        };
        // (some take these before the kind of video, some after: both)
        if let Some(c) = &codec {
            tune(c);
        }
        let out = mf::video_type(v, &MFVideoFormat_H264)?;
        out.SetUINT32(&MF_MT_AVG_BITRATE, v.bits)?;
        out.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
        out.SetUINT32(&MF_MT_MAX_KEYFRAME_SPACING, care.whole)?;
        mft.SetOutputType(0, &out, 0)?;
        mft.SetInputType(0, &mf::nv12(v)?, 0)?;
        if let Some(c) = &codec {
            tune(c);
        }
        Ok((mft, codec))
    }
}

/// Takes an encoded picture out. False: it had none yet.
unsafe fn take(mft: &IMFTransform, out: &mut Out) -> Result<bool> {
    unsafe {
        let info = mft.GetOutputStreamInfo(0)?;
        let own = info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0) as u32 != 0;
        let sample = if own { None } else { Some(mf::sample_of(info.cbSize.max(1 << 20) as usize, |_| {})?) };
        let mut b = [MFT_OUTPUT_DATA_BUFFER { dwStreamID: 0, pSample: ManuallyDrop::new(sample), dwStatus: 0, pEvents: ManuallyDrop::new(None) }];
        let mut status = 0;
        let r = mft.ProcessOutput(0, &mut b, &mut status);
        let sample = ManuallyDrop::take(&mut b[0].pSample);
        drop(ManuallyDrop::take(&mut b[0].pEvents));
        match r {
            Ok(()) => {}
            Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                // it settled the details of what it writes: taken as they are
                let t = mft.GetOutputAvailableType(0, 0)?;
                return mft.SetOutputType(0, &t, 0).map(|_| false);
            }
            Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(false),
            Err(e) => return Err(e),
        }
        let Some(s) = sample else { return Ok(false) };
        let at = s.GetSampleTime()?;
        let key = s.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0;
        mf::bytes_of(&s, |d| out(at, key, d)).map(|_| true)
    }
}

/// Tests: this encoder is one of the first `n` that do wrong (`PLUME_REPLAY_MUTE=n`: it takes pictures and gives none back;
/// `PLUME_REPLAY_GIVES_UP=n`: one of an export stops after 359 pictures, once a part of the new file is on the disk).
#[cfg(feature = "test-hook")]
fn made_up(what: &str) -> bool {
    static DONE: Mutex<Vec<String>> = Mutex::new(vec![]);
    let n: usize = std::env::var(what).ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut d = DONE.lock().unwrap_or_else(|e| e.into_inner());
    let again = d.iter().filter(|w| *w == what).count() < n;
    if again {
        d.push(what.into());
    }
    again
}

/// At which step the graphics card gave up, and why: told to the measures only.
pub fn gave_up(_step: &str, _why: &windows::core::Error) {
    #[cfg(feature = "test-hook")]
    trace(&format!("gave up, {_step}: {:08x} {}", _why.code().0, _why.message()));
}

/// What happens and when, for the measures (`PLUME_REPLAY_TRACE`).
#[cfg(feature = "test-hook")]
pub fn trace(what: &str) {
    use std::sync::{OnceLock, mpsc};
    static TO: OnceLock<Option<Mutex<mpsc::Sender<String>>>> = OnceLock::new();
    let to = TO.get_or_init(|| {
        std::env::var_os("PLUME_REPLAY_TRACE")?;
        let (tx, rx) = mpsc::channel::<String>();
        // (written by a thread of its own: a disk that does not answer would hold the capture, and only because of the trace)
        std::thread::spawn(move || rx.iter().for_each(|l| eprintln!("{l}")));
        Some(Mutex::new(tx))
    });
    if let Some(to) = to {
        let line = format!("{:.1} {what}", super::clock::now() as f64 / 1e4 % 1e6);
        let _ = to.lock().unwrap_or_else(|e| e.into_inner()).send(line);
    }
}

/// Bits a second for a video: `sharp` is "light", "normal" or "best".
pub fn bits(w: u32, h: u32, fps: u32, sharp: &str) -> u32 {
    // (20 Mbit/s for 1080p at 60 pictures a second; twice the pictures or the pixels do not need twice the bits)
    let base = match sharp {
        "light" => 12.0,
        "best" => 35.0,
        _ => 20.0,
    };
    let pixels = (w as f64 * h as f64 / (1920.0 * 1080.0)).powf(0.75);
    let rate = (fps as f64 / 60.0).powf(0.6);
    ((base * pixels * rate * 1e6) as u32).clamp(2_000_000, 100_000_000)
}

/// How long one picture lasts.
pub fn step(fps: u32) -> i64 {
    SECOND / fps.max(1) as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_encoder_of_the_cards_own_driver_comes_first() {
        let (chip, card, any) = (r"PCI\VEN_1002&DEV_164E&SUBSYS_1", r"pci\ven_1002&dev_744c&subsys_2", "");
        let sorted = |mut all: Vec<(&'static str, usize)>, own: &str| {
            arrange(&mut all, own, |t| (t.0.to_string(), t.1));
            all.into_iter().map(|t| t.0).collect::<Vec<_>>()
        };
        // a processor and a card of AMD, in Windows' order
        assert_eq!(sorted(vec![(chip, 0), (card, 0), (any, 0)], "VEN_1002&DEV_744C"), [card, any, chip]);
        assert_eq!(sorted(vec![(chip, 0), (card, 0), (any, 0)], "VEN_1002&DEV_164E"), [chip, any, card]);
        // one that stayed silent goes last, whatever it says of itself; when all did, it starts again
        assert_eq!(sorted(vec![(chip, 0), (card, 1), (any, 0)], "VEN_1002&DEV_744C"), [any, chip, card]);
        assert_eq!(sorted(vec![(chip, 1), (card, 1), (any, 1)], "VEN_1002&DEV_744C"), [card, any, chip]);
        assert_eq!(sorted(vec![(any, 1), (any, 0)], "VEN_1002&DEV_744C"), [any, any]);
        // one card of that maker: Windows' order is kept
        assert_eq!(sorted(vec![(any, 0), (card, 0)], "VEN_1002&DEV_744C"), [any, card]);
    }

    #[test]
    fn bitrates() {
        assert_eq!(bits(1920, 1080, 60, "normal"), 20_000_000);
        assert_eq!((bits(1920, 1080, 60, "light"), bits(1920, 1080, 60, "best")), (12_000_000, 35_000_000));
        let qhd = bits(2560, 1440, 60, "normal");
        assert!((29_000_000..32_000_000).contains(&qhd), "{qhd}");
        let uhd = bits(3840, 2160, 60, "normal");
        assert!((54_000_000..58_000_000).contains(&uhd), "{uhd}");
        let fast = bits(1920, 1080, 120, "normal");
        assert!((29_000_000..32_000_000).contains(&fast), "{fast}");
        assert_eq!(bits(160, 160, 15, "light"), 2_000_000);
    }
}
