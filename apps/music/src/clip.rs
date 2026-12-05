//! The music video behind "Now playing", played without sound by Windows' Media Foundation (its Media Engine in
//! frame-server mode, as Plume Media plays videos): each new frame is copied into a bitmap that the window draws under
//! its veil. The song stays the clock: the window seeks, plays and pauses the video to follow it.

use plume_ui::{Canvas, Rect};
use std::{
    path::Path,
    sync::{
        Arc, Once,
        atomic::{AtomicU32, Ordering},
    },
};
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{
            Direct2D::{
                Common::{D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT},
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES, ID2D1Bitmap,
            },
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Imaging::*,
        },
        Media::MediaFoundation::*,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
    },
    core::{BSTR, Interface, implement},
};

/// What the Media Engine says: only its errors matter to the window (the rest goes to the log when there is one).
#[implement(IMFMediaEngineNotify)]
struct News {
    error: Arc<AtomicU32>,
}

impl IMFMediaEngineNotify_Impl for News_Impl {
    fn EventNotify(&self, event: u32, param1: usize, param2: u32) -> windows_core::Result<()> {
        let e = MF_MEDIA_ENGINE_EVENT(event as i32);
        if e == MF_MEDIA_ENGINE_EVENT_ERROR {
            // param1: MF_MEDIA_ENGINE_ERR, param2: the HRESULT
            self.error.store(if param2 != 0 { param2 } else { param1.max(1) as u32 }, Ordering::Release);
            log(format!("media engine error {param1}, hr {param2:#010x}"));
        } else if logging() {
            let name = [
                (MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA, "metadata"),
                (MF_MEDIA_ENGINE_EVENT_CANPLAY, "can play"),
                (MF_MEDIA_ENGINE_EVENT_PLAYING, "playing"),
                (MF_MEDIA_ENGINE_EVENT_PAUSE, "paused"),
                (MF_MEDIA_ENGINE_EVENT_SEEKING, "seeking"),
                (MF_MEDIA_ENGINE_EVENT_SEEKED, "seeked"),
                (MF_MEDIA_ENGINE_EVENT_WAITING, "waiting"),
                (MF_MEDIA_ENGINE_EVENT_STALLED, "stalled"),
                (MF_MEDIA_ENGINE_EVENT_ENDED, "ended"),
                (MF_MEDIA_ENGINE_EVENT_FIRSTFRAMEREADY, "first frame"),
                (MF_MEDIA_ENGINE_EVENT_FORMATCHANGE, "format change"),
            ]
            .iter()
            .find(|(k, _)| *k == e)
            .map(|(_, n)| *n);
            if let Some(n) = name {
                log(format!("media engine: {n}"));
            }
        }
        Ok(())
    }
}

/// Is there a log of the music videos (PLUME_MUSIC_CLIP_LOG: a file)?
pub fn logging() -> bool {
    std::env::var_os("PLUME_MUSIC_CLIP_LOG").is_some()
}

/// One line in the log of the music videos, if there is one (to find out why a clip is not shown).
pub fn log(line: impl AsRef<str>) {
    let Some(p) = std::env::var_os("PLUME_MUSIC_CLIP_LOG") else { return };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        use std::io::Write;
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs_f64() % 86400.0).unwrap_or(0.0);
        let _ = writeln!(f, "{t:9.3} {}", line.as_ref());
    }
}

static STARTUP: Once = Once::new();

/// One music video, loaded.
pub struct Clip {
    engine: IMFMediaEngine,
    error: Arc<AtomicU32>,
    wic: IWICImagingFactory,
    target: Option<IWICBitmap>,
    w: u32,
    h: u32,
    last_pts: i64,
    fresh: bool,
    bmp: Option<ID2D1Bitmap>,
    bmp_rt: usize,
    bmp_size: (u32, u32),
    /// Frames shown (for the tests).
    pub frames: u64,
    /// Where the song is in it: from each song time on, how far ahead of the song it plays (seconds).
    pub map: Vec<(f64, f64)>,
    /// The speed asked of it now (1: its own; a little more or less to catch up with the song without a jump).
    rate: f64,
    /// A seek asked and not done yet (when), and how long seeks take here (the song moves on meanwhile).
    seek_at: Option<std::time::Instant>,
    seek_lag: f64,
    /// The black bars inside the picture (left, top, right, bottom, in pixels): the thinnest seen so far, how many
    /// pictures said so, and the crop shown now (it moves smoothly when they get thinner).
    bars: [u32; 4],
    bars_seen: u32,
    crop: [f32; 4],
    crop_at: std::time::Instant,
}

impl Clip {
    pub fn open(path: &Path) -> windows::core::Result<Clip> {
        STARTUP.call_once(|| unsafe {
            let _ = MFStartup(MF_VERSION, MFSTARTUP_FULL);
        });
        unsafe {
            let factory: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
            let mut attr = None;
            MFCreateAttributes(&mut attr, 2)?;
            let attr = attr.ok_or_else(windows::core::Error::empty)?;
            let error = Arc::new(AtomicU32::new(0));
            let notify: IMFMediaEngineNotify = News { error: error.clone() }.into();
            attr.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
            attr.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;
            let engine = factory.CreateInstance(0, &attr)?;
            // never a sound: the song is what is heard
            engine.SetMuted(true)?;
            engine.SetVolume(0.0)?;
            engine.SetAutoPlay(false)?;
            engine.SetLoop(false)?;
            engine.SetSource(&BSTR::from(path.to_string_lossy().as_ref()))?;
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            Ok(Clip {
                engine,
                error,
                wic,
                target: None,
                w: 0,
                h: 0,
                last_pts: -1,
                fresh: false,
                bmp: None,
                bmp_rt: 0,
                bmp_size: (0, 0),
                frames: 0,
                map: vec![(0.0, 0.0)],
                rate: 1.0,
                seek_at: None,
                seek_lag: 0.12,
                bars: [u32::MAX; 4],
                bars_seen: 0,
                crop: [0.0; 4],
                crop_at: std::time::Instant::now(),
            })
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
    pub fn position(&self) -> f64 {
        unsafe { self.engine.GetCurrentTime() }
    }
    /// Seconds (0 while unknown).
    pub fn duration(&self) -> f64 {
        let d = unsafe { self.engine.GetDuration() };
        if d.is_finite() && d > 0.0 { d } else { 0.0 }
    }
    pub fn seek(&self, t: f64) {
        unsafe {
            let _ = self.engine.SetCurrentTime(t.max(0.0));
        }
    }
    /// How far ahead of the song it plays at song time `t`.
    pub fn offset_at(&self, t: f64) -> f64 {
        crate::align::offset_at(&self.map, t)
    }

    /// Where the picture should be for the song at `song` seconds: its place in the clip, a little ahead because a
    /// picture is on screen a frame or so after its time comes (taken at the next paint, then presented).
    pub fn wanted(&self, song: f64) -> f64 {
        song + self.offset_at(song) + SHOW_LAG
    }

    /// A seek that also counts the time seeks take here (the song goes on while the video gets there).
    pub fn seek_ahead(&mut self, t: f64) {
        self.set_rate(1.0);
        self.seek(t + self.seek_lag);
        self.seek_at = Some(std::time::Instant::now());
    }

    fn set_rate(&mut self, r: f64) {
        if (r - self.rate).abs() > 0.002 {
            self.rate = r;
            unsafe {
                let _ = self.engine.SetPlaybackRate(r);
            }
        }
    }

    /// Keeps the playing video on `want` (where the song is in it now): a jump when it is far, else a slightly faster
    /// or slower picture until it is back (no visible jump for small gaps). Returns the gap (seconds, + ahead).
    /// `resumed`: it starts again after a pause, its gap is closed by a jump unless it is tiny.
    pub fn follow(&mut self, want: f64, resumed: bool) -> Option<f64> {
        if self.busy() {
            return None;
        }
        if let Some(at) = self.seek_at.take() {
            // (how long that seek took: the next one aims that much further)
            self.seek_lag = (self.seek_lag * 0.6 + at.elapsed().as_secs_f64().min(1.0) * 0.4).clamp(0.02, 0.6);
        }
        let dur = self.duration();
        let pos = self.position();
        if dur > 0.0 && want >= dur - 0.2 {
            // past its end: its last picture stays
            self.set_rate(1.0);
            return None;
        }
        let gap = pos - want;
        let way = if resumed && gap.abs() > RESUME_CLOSE { Steer::Seek } else { steer(gap) };
        match way {
            Steer::Seek => {
                log(format!("clip seek {pos:.2} -> {want:.2} (gap {gap:+.3}, lag {:.2}, frames {})", self.seek_lag, self.frames));
                self.seek_ahead(want);
            }
            Steer::Rate(r) => self.set_rate(r),
        }
        Some(gap)
    }

    /// Still opening, or seeking: asking it to seek again now would only start over.
    pub fn busy(&self) -> bool {
        unsafe { self.engine.IsSeeking().as_bool() || self.engine.GetReadyState() < MF_MEDIA_ENGINE_READY_HAVE_METADATA.0 as u16 }
    }
    /// The file could not be read.
    pub fn failed(&self) -> bool {
        self.error.load(Ordering::Acquire) != 0 || unsafe { self.engine.GetError().is_ok_and(|e| e.GetErrorCode() != 0) }
    }

    /// Takes the newest frame, if there is one.
    fn tick(&mut self) {
        unsafe {
            let Ok(pts) = self.engine.OnVideoStreamTick() else { return };
            if pts == self.last_pts || pts < 0 {
                return;
            }
            let (mut w, mut h) = (0u32, 0u32);
            if self.engine.GetNativeVideoSize(Some(&mut w), Some(&mut h)).is_err() || w == 0 || h == 0 {
                return;
            }
            if self.target.is_none() || w != self.w || h != self.h {
                self.target = self.wic.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad).ok();
                self.w = w;
                self.h = h;
            }
            let Some(target) = &self.target else { return };
            let r = RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 };
            let black = MFARGB { rgbBlue: 0, rgbGreen: 0, rgbRed: 0, rgbAlpha: 255 };
            if self.engine.TransferVideoFrame(target, None, &r, Some(&black)).is_err() {
                return;
            }
            self.last_pts = pts;
            self.fresh = true;
        }
    }

    /// Draws the newest frame covering `q` (cropped, in the middle). False: nothing to show yet.
    pub fn draw(&mut self, c: &mut Canvas, q: Rect, opacity: f32) -> bool {
        self.tick();
        let rt = c.target();
        let id = rt.as_raw() as usize;
        if id != self.bmp_rt {
            self.bmp = None;
            self.bmp_rt = id;
        }
        if self.w == 0 {
            return false;
        }
        unsafe {
            if self.bmp.is_none() || self.bmp_size != (self.w, self.h) {
                let props = D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                    dpiX: 96.0,
                    dpiY: 96.0,
                };
                self.bmp = rt.CreateBitmap(D2D_SIZE_U { width: self.w, height: self.h }, None, 0, &props).ok();
                self.bmp_size = (self.w, self.h);
                self.fresh = true;
            }
            let Some(bmp) = &self.bmp else { return false };
            if self.fresh
                && let Some(t) = &self.target
            {
                let r = WICRect { X: 0, Y: 0, Width: self.w as i32, Height: self.h as i32 };
                if let Ok(lock) = t.Lock(&r, WICBitmapLockRead.0 as u32) {
                    let (mut size, mut ptr) = (0u32, std::ptr::null_mut());
                    if let (Ok(stride), Ok(())) = (lock.GetStride(), lock.GetDataPointer(&mut size, &mut ptr))
                        && !ptr.is_null()
                    {
                        let _ = bmp.CopyFromMemory(None, ptr as *const _, stride);
                        self.frames += 1;
                        // (every few pictures: a dark scene can hide where the bars end, a brighter one shows it)
                        if self.frames % 8 == 1 {
                            let px = std::slice::from_raw_parts(ptr as *const u8, size as usize);
                            if let Some(b) = black_bars(px, stride as usize, self.w as usize, self.h as usize) {
                                for (have, now) in self.bars.iter_mut().zip(b) {
                                    *have = (*have).min(now);
                                }
                                self.bars_seen += 1;
                            }
                        }
                        if self.frames == 1 {
                            log(format!("first frame drawn ({}x{})", self.w, self.h));
                        }
                    }
                }
                self.fresh = false;
            }
            // the black bars of the picture itself are cut off (once a few pictures agree on them)
            let want = if self.bars_seen >= 3 { self.bars.map(|b| b as f32) } else { [0.0; 4] };
            let step = (self.crop_at.elapsed().as_secs_f32() * 5.0).min(1.0);
            self.crop_at = std::time::Instant::now();
            for (now, aim) in self.crop.iter_mut().zip(want) {
                *now += (aim - *now) * step;
            }
            let [l, t, r, b] = self.crop;
            let src = D2D_RECT_F { left: l, top: t, right: self.w as f32 - r, bottom: self.h as f32 - b };
            let (w, h) = ((src.right - src.left).max(1.0), (src.bottom - src.top).max(1.0));
            let k = (q.w / w).max(q.h / h);
            let (dw, dh) = (w * k, h * k);
            let dst = D2D_RECT_F { left: q.x + (q.w - dw) / 2.0, top: q.y + (q.h - dh) / 2.0, right: q.x + (q.w + dw) / 2.0, bottom: q.y + (q.h + dh) / 2.0 };
            c.clip(q);
            rt.DrawBitmap(bmp, Some(&dst), opacity, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, Some(&src));
            c.unclip();
        }
        true
    }
}

impl Drop for Clip {
    fn drop(&mut self) {
        unsafe {
            let _ = self.engine.Shutdown();
        }
    }
}

/// The black bars around the picture of a frame (BGRA, `stride` bytes a line): left, top, right, bottom in pixels.
/// None: a frame too dark to say (all black, or "bars" over almost half of it).
pub fn black_bars(px: &[u8], stride: usize, w: usize, h: usize) -> Option<[u32; 4]> {
    if w < 16 || h < 16 || stride < w * 4 || px.len() < stride * (h - 1) + w * 4 {
        return None;
    }
    let dark = |x: usize, y: usize| {
        let i = y * stride + x * 4;
        px[i] < 28 && px[i + 1] < 28 && px[i + 2] < 28
    };
    // a line is black when hardly any of its points (one in four looked at) is not
    let row = |y: usize| (0..w).step_by(4).filter(|&x| !dark(x, y)).count() * 4 * 50 <= w;
    let col = |x: usize| (0..h).step_by(4).filter(|&y| !dark(x, y)).count() * 4 * 50 <= h;
    let top = (0..h).take_while(|&y| row(y)).count();
    if top == h {
        return None;
    }
    let bottom = (0..h).rev().take_while(|&y| row(y)).count();
    let left = (0..w).take_while(|&x| col(x)).count();
    let right = (0..w).rev().take_while(|&x| col(x)).count();
    if (top + bottom) * 100 > h * 45 || (left + right) * 100 > w * 45 {
        return None;
    }
    // (a pixel or two more: no dark line left at the edge after scaling)
    Some([left, top, right, bottom].map(|b| if b > 2 { b as u32 + 2 } else { 0 }))
}

/// How long after its time a picture is on screen (taken at the next paint, about 30 a second, then presented).
pub const SHOW_LAG: f64 = 0.025;
/// A gap this large is closed by a jump (a seek); smaller ones by playing a little faster or slower.
pub const SEEK_OVER: f64 = 0.3;
/// When the picture starts again after a pause (or a hidden window), a gap larger than this is closed by a jump.
pub const RESUME_CLOSE: f64 = 0.06;
/// A gap this small is left alone.
pub const CLOSE: f64 = 0.004;
/// The most the picture's speed changes to catch up (8 %: not seen on a music video), and in how long it aims to close a gap.
const NUDGE: f64 = 0.08;
const CATCH: f64 = 1.0;

#[derive(Debug, PartialEq)]
pub enum Steer {
    Seek,
    Rate(f64),
}

/// What to do with the video `gap` seconds ahead of where it should be (behind: negative).
pub fn steer(gap: f64) -> Steer {
    if gap.abs() > SEEK_OVER {
        Steer::Seek
    } else if gap.abs() <= CLOSE {
        Steer::Rate(1.0)
    } else {
        Steer::Rate((1.0 - gap / CATCH).clamp(1.0 - NUDGE, 1.0 + NUDGE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A frame of `w`×`h` with a grey picture inside bars of black.
    fn framed(w: usize, h: usize, l: usize, t: usize, r: usize, b: usize) -> Vec<u8> {
        let mut px = vec![0u8; w * h * 4];
        for y in t..h - b {
            for x in l..w - r {
                px[(y * w + x) * 4..][..3].copy_from_slice(&[120, 130, 140]);
            }
        }
        px
    }

    #[test]
    fn finds_black_bars() {
        // a wide film in a 16:9 picture, a 4:3 one, none
        assert_eq!(black_bars(&framed(320, 180, 0, 22, 0, 22), 1280, 320, 180), Some([0, 24, 0, 24]));
        assert_eq!(black_bars(&framed(320, 180, 40, 0, 40, 0), 1280, 320, 180), Some([42, 0, 42, 0]));
        assert_eq!(black_bars(&framed(320, 180, 0, 0, 0, 0), 1280, 320, 180), Some([0; 4]));
        // all black, or a small picture in the middle: nothing said
        assert_eq!(black_bars(&vec![0u8; 320 * 180 * 4], 1280, 320, 180), None);
        assert_eq!(black_bars(&framed(320, 180, 100, 60, 100, 60), 1280, 320, 180), None);
    }

    #[test]
    fn follows_the_song() {
        // on time: its own speed; far: a jump
        assert_eq!(steer(0.003), Steer::Rate(1.0));
        assert_eq!(steer(32.0), Steer::Seek);
        assert_eq!(steer(-0.8), Steer::Seek);
        // a little ahead: a little slower; behind: faster, never more than 8 %
        let Steer::Rate(r) = steer(0.03) else { panic!() };
        assert!(r < 1.0 && r > 0.95, "{r}");
        assert_eq!(steer(-0.3), Steer::Rate(1.0 + NUDGE));
        assert_eq!(steer(0.3), Steer::Rate(1.0 - NUDGE));
    }
}
