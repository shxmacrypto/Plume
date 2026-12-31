//! The video of the what's new screen, played by Windows' own Media Foundation: the Media Engine in frame-server mode
//! (as Plume Media does it), each new frame copied into a WIC bitmap that the hub draws itself. No child window, no
//! web view, nothing but the `windows` crate.
//!
//! mfplat.dll is loaded the first time a video is played, not when Plume Suite starts: a static import would keep the
//! suite from starting at all on the editions of Windows without media (N, KN) whose Media Feature Pack is not
//! installed. There, the video simply cannot be played and the screen says so.
//!
//! The file reaches the engine only after its MP4 frame was checked (news.rs); the engine decodes it on its own
//! threads, the window only copies finished frames.

use std::{
    cell::Cell,
    ffi::c_void,
    path::Path,
    sync::OnceLock,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{E_NOINTERFACE, E_POINTER, RECT, S_OK},
        Graphics::{
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Imaging::{
                CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmap, IWICImagingFactory, WICBitmapCacheOnLoad, WICBitmapLockRead, WICRect,
            },
        },
        Media::MediaFoundation::{
            CLSID_MFMediaEngineClassFactory, IMFAttributes, IMFMediaEngine, IMFMediaEngineClassFactory, IMFMediaEngineEx, IMFMediaEngineNotify,
            IMFMediaEngineNotify_Vtbl, MF_MEDIA_ENGINE_CALLBACK, MF_MEDIA_ENGINE_SEEK_MODE_NORMAL, MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, MF_VERSION, MFARGB,
            MFSTARTUP_FULL,
        },
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IAgileObject},
            LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
        },
    },
    core::{BSTR, GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface, s, w},
};

type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;
type CreateAttributes = unsafe extern "system" fn(*mut *mut c_void, u32) -> HRESULT;
type Proc = unsafe extern "system" fn() -> isize;

/// Media Foundation, started once for the life of the program: its maker of attribute stores. None: this Windows has
/// no media (or refuses to start it).
fn media() -> Option<CreateAttributes> {
    static MF: OnceLock<Option<CreateAttributes>> = OnceLock::new();
    *MF.get_or_init(|| unsafe {
        let lib = LoadLibraryExW(w!("mfplat.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let start = std::mem::transmute::<Proc, Startup>(GetProcAddress(lib, s!("MFStartup"))?);
        let attributes = std::mem::transmute::<Proc, CreateAttributes>(GetProcAddress(lib, s!("MFCreateAttributes"))?);
        start(MF_VERSION, MFSTARTUP_FULL).ok().ok()?;
        Some(attributes)
    })
}

// ───────────────────────── the engine's listener ─────────────────────────

/// The Media Engine needs someone to tell its events to. The hub asks the engine itself instead (its state, its
/// time, its error), so this listener does nothing: a COM object without a count, which lives as long as the program
/// (written by hand: no extra crate for one empty object).
#[repr(C)]
struct Notify {
    vtbl: &'static IMFMediaEngineNotify_Vtbl,
}

unsafe extern "system" fn query(this: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
    if out.is_null() || iid.is_null() {
        return E_POINTER;
    }
    // (it does nothing, from any thread: it is agile)
    unsafe {
        if [IUnknown::IID, IMFMediaEngineNotify::IID, IAgileObject::IID].contains(&*iid) {
            *out = this;
            S_OK
        } else {
            *out = std::ptr::null_mut();
            E_NOINTERFACE
        }
    }
}

unsafe extern "system" fn add_ref(_: *mut c_void) -> u32 {
    2
}

unsafe extern "system" fn release(_: *mut c_void) -> u32 {
    1
}

unsafe extern "system" fn event(_: *mut c_void, _event: u32, _param1: usize, _param2: u32) -> HRESULT {
    S_OK
}

static VTBL: IMFMediaEngineNotify_Vtbl =
    IMFMediaEngineNotify_Vtbl { base__: IUnknown_Vtbl { QueryInterface: query, AddRef: add_ref, Release: release }, EventNotify: event };
static NOTIFY: Notify = Notify { vtbl: &VTBL };

// ───────────────────────── the player ─────────────────────────

/// One video, opened from a file on this PC.
pub struct Player {
    engine: IMFMediaEngine,
    ex: Option<IMFMediaEngineEx>,
    wic: IWICImagingFactory,
    target: Option<IWICBitmap>,
    /// Size of the frames copied into `target`.
    pub w: u32,
    pub h: u32,
    last_pts: i64,
    /// A frame arrived since the window last took it.
    pub fresh: bool,
    owed: Cell<Option<Owed>>,
}

/// Another time was asked for, and its picture has not come.
#[derive(Clone, Copy)]
struct Owed {
    /// The time asked for, in seconds.
    at: f64,
    /// Not waited for after this.
    until: Instant,
    /// When it may be claimed (again), and how many times.
    next: Instant,
    left: u8,
}

/// A picture this near the time asked for is the one of it (a claim may be a few pictures further).
const NEAR: f64 = 0.15;

impl Owed {
    /// The picture of `pts` (ticks of 100 ns) is the one asked for, not a late one of a time asked for before it.
    fn paid_by(&self, pts: i64) -> bool {
        (pts as f64 / 1e7 - self.at).abs() < NEAR
    }
}

impl Player {
    /// Opens `path`, silent or at `volume` (0 to 1), without playing it. None: Media Foundation is missing or refuses
    /// to begin.
    pub fn open(path: &Path, volume: f64, muted: bool) -> Option<Player> {
        let create = media()?;
        unsafe {
            let factory: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let mut raw = std::ptr::null_mut();
            create(&mut raw, 3).ok().ok()?;
            if raw.is_null() {
                return None;
            }
            let attr = IMFAttributes::from_raw(raw);
            // (its count does nothing: taking it and giving it back is free)
            let notify = IMFMediaEngineNotify::from_raw(&NOTIFY as *const Notify as *mut c_void);
            attr.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify).ok()?;
            attr.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32).ok()?;
            let engine = factory.CreateInstance(0, &attr).ok()?;
            // the sound is set before anything can be heard
            engine.SetMuted(muted).ok()?;
            engine.SetVolume(volume.clamp(0.0, 1.0)).ok()?;
            engine.SetAutoPlay(false).ok()?;
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let ex = engine.cast::<IMFMediaEngineEx>().ok();
            let player = Player { engine, ex, wic, target: None, w: 0, h: 0, last_pts: -1, fresh: false, owed: Cell::new(None) };
            player.engine.SetSource(&BSTR::from(path.to_string_lossy().as_ref())).ok()?;
            Some(player)
        }
    }

    pub fn play(&self) {
        unsafe {
            let _ = self.engine.Play();
        }
    }

    pub fn pause(&self) {
        unsafe {
            let _ = self.engine.Pause();
        }
    }

    pub fn paused(&self) -> bool {
        unsafe { self.engine.IsPaused().as_bool() }
    }

    pub fn ended(&self) -> bool {
        unsafe { self.engine.IsEnded().as_bool() }
    }

    /// Playing now: neither paused nor at the end.
    pub fn playing(&self) -> bool {
        !self.paused() && !self.ended()
    }

    /// Its size and length are known.
    pub fn ready(&self) -> bool {
        unsafe { self.engine.GetReadyState() >= 1 }
    }

    /// The engine gave up on the file (not a video it can decode, damaged on the way).
    pub fn failed(&self) -> bool {
        unsafe { self.engine.GetError().is_ok_and(|e| e.GetErrorCode() != 0) }
    }

    pub fn has_video(&self) -> bool {
        unsafe { self.engine.HasVideo().as_bool() }
    }

    /// The size of its pictures, in pixels (0 while unknown).
    pub fn size(&self) -> (u32, u32) {
        let (mut w, mut h) = (0u32, 0u32);
        unsafe {
            let _ = self.engine.GetNativeVideoSize(Some(&mut w), Some(&mut h));
        }
        (w, h)
    }

    /// Seconds from the start.
    pub fn position(&self) -> f64 {
        let t = unsafe { self.engine.GetCurrentTime() };
        if t.is_finite() { t.max(0.0) } else { 0.0 }
    }

    /// Seconds (0 while unknown).
    pub fn duration(&self) -> f64 {
        let d = unsafe { self.engine.GetDuration() };
        if d.is_finite() && d > 0.0 { d } else { 0.0 }
    }

    pub fn seek(&self, t: f64) {
        let t = t.clamp(0.0, self.duration().max(0.0));
        let now = Instant::now();
        self.owed.set(Some(Owed { at: t, until: now + Duration::from_secs(20), next: now, left: 4 }));
        unsafe {
            match &self.ex {
                Some(ex) => {
                    let _ = ex.SetCurrentTimeEx(t, MF_MEDIA_ENGINE_SEEK_MODE_NORMAL);
                }
                None => {
                    let _ = self.engine.SetCurrentTime(t);
                }
            }
        }
    }

    /// Paused, and the picture of the time asked for has not come: the window goes on asking for it.
    pub fn owing(&self) -> bool {
        self.owed.get().is_some_and(|o| Instant::now() < o.until) && self.paused()
    }

    /// In pause, the engine sometimes says it is at the time asked for before the picture is decoded (a slow processor),
    /// and then never gives it, even asked for the same time again. A step gives that very picture (as Plume Media does it),
    /// once decoded: seconds later on such a processor. Asked again only much later: each step more is one picture further.
    fn claim(&self) {
        let Some(o) = self.owed.get().filter(|o| o.left > 0 && o.next <= Instant::now()) else { return };
        unsafe {
            if let Some(ex) = &self.ex
                && self.paused()
                && !self.engine.IsSeeking().as_bool()
                && self.has_video()
            {
                let _ = ex.FrameStep(true);
                self.owed.set(Some(Owed { next: Instant::now() + Duration::from_secs(3), left: o.left - 1, ..o }));
            }
        }
    }

    pub fn set_volume(&self, volume: f64, muted: bool) {
        unsafe {
            let _ = self.engine.SetMuted(muted);
            let _ = self.engine.SetVolume(volume.clamp(0.0, 1.0));
        }
    }

    /// What the engine really plays at (the tests check that they stay silent).
    #[cfg(feature = "test-hook")]
    pub fn sound(&self) -> (f64, bool) {
        unsafe { (self.engine.GetVolume(), self.engine.GetMuted().as_bool()) }
    }

    /// Takes the newest frame if there is one; true when the pixels changed.
    pub fn tick(&mut self) -> bool {
        unsafe {
            let Ok(pts) = self.engine.OnVideoStreamTick() else { return false };
            if pts < 0 {
                self.claim();
                return false;
            }
            // (still on its way to another time, or the late picture of a time a drag passed by: a picture of before)
            let there = !self.engine.IsSeeking().as_bool() && (!self.paused() || self.owed.get().is_none_or(|o| o.paid_by(pts)));
            if pts == self.last_pts {
                if there {
                    self.owed.set(None);
                }
                return false;
            }
            let (w, h) = self.size();
            if w == 0 || h == 0 {
                return false;
            }
            if self.target.is_none() || (w, h) != (self.w, self.h) {
                self.target = self.wic.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad).ok();
                (self.w, self.h) = (w, h);
            }
            let Some(target) = &self.target else { return false };
            let r = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
            let black = MFARGB { rgbBlue: 0, rgbGreen: 0, rgbRed: 0, rgbAlpha: 255 };
            if self.engine.TransferVideoFrame(target, None, &r, Some(&black)).is_err() {
                return false;
            }
            self.last_pts = pts;
            self.fresh = true;
            if there {
                self.owed.set(None);
            }
            true
        }
    }

    /// The last frame's pixels (BGRA, opaque), row after row: width, height, stride, bytes.
    pub fn with_pixels<R>(&self, f: impl FnOnce(u32, u32, u32, &[u8]) -> R) -> Option<R> {
        let t = self.target.as_ref()?;
        unsafe {
            let r = WICRect { X: 0, Y: 0, Width: self.w as i32, Height: self.h as i32 };
            let lock = t.Lock(&r, WICBitmapLockRead.0 as u32).ok()?;
            let stride = lock.GetStride().ok()?;
            let (mut size, mut ptr) = (0u32, std::ptr::null_mut());
            lock.GetDataPointer(&mut size, &mut ptr).ok()?;
            if ptr.is_null() || (size as u64) < stride as u64 * self.h as u64 {
                return None;
            }
            Some(f(self.w, self.h, stride, std::slice::from_raw_parts(ptr, size as usize)))
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        unsafe {
            let _ = self.engine.Shutdown();
        }
    }
}
