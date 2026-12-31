//! The pictures of a recording: Windows.Graphics.Capture gives them in the graphics card, its video processor cuts and
//! converts them there, and the encoder takes them without the processor touching a pixel. When a card cannot do it,
//! the same goes through the memory ([`Way::Memory`]).

use super::mf::{self, Video};
use crate::{
    area::Px,
    light::{self, Pass},
};
use std::{
    mem::ManuallyDrop,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
};
use windows::{
    Foundation::TypedEventHandler,
    Graphics::{
        Capture::{Direct3D11CaptureFramePool, GraphicsCaptureAccess, GraphicsCaptureAccessKind, GraphicsCaptureItem, GraphicsCaptureSession},
        DirectX::{Direct3D11::IDirect3DDevice, DirectXPixelFormat},
        SizeInt32,
    },
    Win32::{
        Foundation::{HMODULE, HWND, RECT},
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_DRIVER_TYPE_WARP},
            Direct3D11::*,
            Dxgi::{Common::*, IDXGIAdapter1, IDXGIDevice},
            Gdi::{HMONITOR, MONITOR_DEFAULTTONEAREST, MonitorFromWindow},
        },
        Media::MediaFoundation::*,
        System::WinRT::{
            Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess},
            Graphics::Capture::IGraphicsCaptureItemInterop,
        },
        UI::WindowsAndMessaging::IsWindow,
    },
    core::{IUnknown, Interface, Result, factory},
};

/// What is recorded.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// A part of a screen, from that screen's corner.
    Screen {
        handle: isize,
        part: Px,
    },
    Window {
        hwnd: isize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Card,
    Memory,
}

/// The largest video, and the smallest most encoders accept.
const MAX: (u32, u32) = (4096, 2304);
const MIN: u32 = 160;

/// The size of the video of something of (w, h): even, scaled down when it is too large, with black around when it is
/// too small. And where the picture goes in it.
pub fn layout(w: u32, h: u32) -> ((u32, u32), Px) {
    let (w, h) = (w.max(1), h.max(1));
    let k = (MAX.0 as f64 / w as f64).min(MAX.1 as f64 / h as f64).min(1.0);
    // (an odd line is left out rather than the picture stretched by half a pixel)
    let even = |v: u32| (((v as f64 * k).round() as u32) & !1).max(2);
    let (pw, ph) = (even(w), even(h));
    let out = (pw.max(MIN), ph.max(MIN));
    (out, Px { x: (((out.0 - pw) / 2) & !1) as i32, y: (((out.1 - ph) / 2) & !1) as i32, w: pw as i32, h: ph as i32 })
}

/// Where a picture of (w, h) goes in a video already started of (ow, oh): whole, in the middle.
pub fn inside(w: u32, h: u32, ow: u32, oh: u32) -> Px {
    let k = (ow as f64 / w.max(1) as f64).min(oh as f64 / h.max(1) as f64).min(1.0);
    let (pw, ph) = (((w as f64 * k) as u32 & !1).max(2).min(ow), ((h as f64 * k) as u32 & !1).max(2).min(oh));
    Px { x: (((ow - pw) / 2) & !1) as i32, y: (((oh - ph) / 2) & !1) as i32, w: pw as i32, h: ph as i32 }
}

pub fn rect(r: Px) -> RECT {
    RECT { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() }
}

/// The graphics card.
pub struct Card {
    pub dev: ID3D11Device,
    pub ctx: ID3D11DeviceContext,
}

impl Card {
    /// This card and no other: the one a screen hangs from.
    pub fn of(adapter: &IDXGIAdapter1) -> Result<Card> {
        let (mut dev, mut ctx) = (None, None);
        unsafe {
            D3D11CreateDevice(
                adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut dev),
                None,
                Some(&mut ctx),
            )?;
        }
        match (dev, ctx) {
            (Some(dev), Some(ctx)) => Ok(Card { dev, ctx }),
            _ => Err(MF_E_UNEXPECTED.into()),
        }
    }

    pub fn new(way: Way) -> Result<Card> {
        let make = |kind, flags| unsafe {
            let (mut dev, mut ctx) = (None, None);
            D3D11CreateDevice(None, kind, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut dev), None, Some(&mut ctx))?;
            match (dev, ctx) {
                (Some(dev), Some(ctx)) => Ok(Card { dev, ctx }),
                _ => Err(MF_E_UNEXPECTED.into()),
            }
        };
        let c = match way {
            Way::Card => make(D3D_DRIVER_TYPE_HARDWARE, D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT)?,
            Way::Memory => make(D3D_DRIVER_TYPE_HARDWARE, D3D11_CREATE_DEVICE_BGRA_SUPPORT)
                .or_else(|_: windows::core::Error| make(D3D_DRIVER_TYPE_WARP, D3D11_CREATE_DEVICE_BGRA_SUPPORT))?,
        };
        // the encoder uses it from its own threads
        if let Ok(m) = c.ctx.cast::<ID3D11Multithread>() {
            unsafe {
                let _ = m.SetMultithreadProtected(true);
            }
        }
        Ok(c)
    }

    pub fn unknown(&self) -> Result<IUnknown> {
        self.dev.cast()
    }

    pub fn texture(&self, w: u32, h: u32, reading: bool) -> Result<ID3D11Texture2D> {
        let d = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: if reading { D3D11_USAGE_STAGING } else { D3D11_USAGE_DEFAULT },
            BindFlags: if reading { 0 } else { (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32 },
            CPUAccessFlags: if reading { D3D11_CPU_ACCESS_READ.0 as u32 } else { 0 },
            MiscFlags: 0,
        };
        let mut t = None;
        unsafe { self.dev.CreateTexture2D(&d, None, Some(&mut t))? };
        t.ok_or_else(|| MF_E_UNEXPECTED.into())
    }
}

/// The last picture of what is recorded.
pub struct Shown {
    pub tex: ID3D11Texture2D,
    pub w: u32,
    pub h: u32,
}

struct Wgc {
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    item: GraphicsCaptureItem,
    device: IDirect3DDevice,
    size: SizeInt32,
    /// Windows says that what is recorded is gone (a window closed, a screen unplugged), and how to stop hearing it.
    gone: Arc<AtomicBool>,
    heard: Option<i64>,
    /// The screen recorded, and how many looks in a row did not find it.
    screen: Option<String>,
    missed: u32,
    /// The white of the screen it is on, when that one is in HDR ([`light::white`]).
    white: Option<f32>,
}

/// How the pictures are asked for: with all their light from a screen in HDR.
fn kind(white: Option<f32>) -> DirectXPixelFormat {
    if white.is_some() { DirectXPixelFormat::R16G16B16A16Float } else { DirectXPixelFormat::B8G8R8A8UIntNormalized }
}

fn white(target: Target) -> Option<f32> {
    light::white(match target {
        Target::Screen { handle, .. } => handle,
        Target::Window { hwnd } => unsafe { MonitorFromWindow(HWND(hwnd as _), MONITOR_DEFAULTTONEAREST) }.0 as isize,
    })
}

/// Windows wants to be asked before it leaves its yellow border out (nobody is shown a question). Once; a refusal
/// changes nothing else.
fn ask_for_no_border() {
    static ASKED: std::sync::Once = std::sync::Once::new();
    ASKED.call_once(|| {
        let Ok(asked) = GraphicsCaptureAccess::RequestAccessAsync(GraphicsCaptureAccessKind::Borderless) else { return };
        let begin = std::time::Instant::now();
        // (0: not answered yet)
        while asked.Status().is_ok_and(|s| s.0 == 0) && begin.elapsed() < std::time::Duration::from_secs(2) {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    });
}

impl Drop for Wgc {
    fn drop(&mut self) {
        if let Some(t) = self.heard {
            let _ = self.item.RemoveClosed(t);
        }
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

/// Where the pictures come from.
pub struct Source {
    target: Target,
    wgc: Option<Wgc>,
    pub shown: Option<Shown>,
    /// Made with the first picture of a screen in HDR.
    pass: Option<Pass>,
    #[cfg(feature = "test-hook")]
    count: u32,
    /// (PLUME_SNAP_FAKE_DESK) The made-up desktop, behind the bar that moves.
    #[cfg(feature = "test-hook")]
    desk: Option<Vec<u8>>,
}

impl Source {
    pub fn open(card: &Card, target: Target, pointer: bool) -> Result<Source> {
        #[cfg(feature = "test-hook")]
        if matches!(target, Target::Screen { handle: 0, .. }) {
            return Ok(Source { target, wgc: None, shown: None, pass: None, count: 0, desk: None });
        }
        ask_for_no_border();
        let white = white(target);
        unsafe {
            let dxgi: IDXGIDevice = card.dev.cast()?;
            let device: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;
            let make: IGraphicsCaptureItemInterop = factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?;
            let item: GraphicsCaptureItem = match target {
                Target::Screen { handle, .. } => make.CreateForMonitor(HMONITOR(handle as _))?,
                Target::Window { hwnd } => make.CreateForWindow(HWND(hwnd as _))?,
            };
            let size = item.Size()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&device, kind(white), 2, size)?;
            let session = pool.CreateCaptureSession(&item)?;
            let _ = session.SetIsCursorCaptureEnabled(pointer);
            // (the yellow border of Windows 10: Plume Snap shows its own red one)
            let _ = session.SetIsBorderRequired(false);
            let gone = Arc::new(AtomicBool::new(false));
            let tell = gone.clone();
            let heard = item
                .Closed(&TypedEventHandler::new(move |_, _| {
                    tell.store(true, Relaxed);
                    Ok(())
                }))
                .ok();
            session.StartCapture()?;
            let screen = match target {
                Target::Screen { handle, .. } => crate::screen::name_of(handle),
                Target::Window { .. } => None,
            };
            Ok(Source {
                target,
                wgc: Some(Wgc { pool, session, item, device, size, gone, heard, screen, missed: 0, white }),
                shown: None,
                pass: None,
                #[cfg(feature = "test-hook")]
                count: 0,
                #[cfg(feature = "test-hook")]
                desk: None,
            })
        }
    }

    /// What is recorded is still there. To be asked once in a while: a screen that changes its resolution may be away for
    /// a moment.
    pub fn alive(&mut self) -> bool {
        #[cfg(feature = "test-hook")]
        if std::env::var("PLUME_SNAP_FAKE_GONE").ok().and_then(|n| n.parse().ok()).is_some_and(|n: u32| self.count > n) {
            return false;
        }
        if let Some(g) = &mut self.wgc {
            if g.gone.load(Relaxed) {
                return false;
            }
            // (HDR was turned on or off, or the window went to another screen)
            let now = white(self.target);
            if now.is_some() == g.white.is_some() || g.pool.Recreate(&g.device, kind(now), 2, g.size).is_ok() {
                g.white = now;
            }
            if let Some(name) = &g.screen {
                let there: Vec<String> = crate::screen::monitors().iter().filter_map(|m| crate::screen::name_of(m.handle)).collect();
                g.missed = if crate::screen::unplugged(name, &there) { g.missed + 1 } else { 0 };
                return g.missed < 2;
            }
        }
        match self.target {
            Target::Window { hwnd } => unsafe { IsWindow(Some(HWND(hwnd as _))).as_bool() },
            Target::Screen { .. } => true,
        }
    }

    /// Brings `shown` up to date.
    pub fn follow(&mut self, card: &Card) -> Result<()> {
        #[cfg(feature = "test-hook")]
        if self.wgc.is_none() {
            return self.made_up(card);
        }
        let Some(g) = &mut self.wgc else { return Ok(()) };
        // only the newest picture counts
        let mut last = None;
        while let Ok(f) = g.pool.TryGetNextFrame() {
            last = Some(f);
        }
        let Some(f) = last else { return Ok(()) };
        let size = f.ContentSize()?;
        let from: ID3D11Texture2D = unsafe { f.Surface()?.cast::<IDirect3DDxgiInterfaceAccess>()?.GetInterface()? };
        // (the surface keeps the size of the pool; the window may be smaller or larger than it since)
        let (sw, sh) = (size.Width.min(g.size.Width).max(1), size.Height.min(g.size.Height).max(1));
        let part = match self.target {
            Target::Screen { part, .. } => part.intersect(&Px { x: 0, y: 0, w: sw, h: sh }),
            Target::Window { .. } => Px { x: 0, y: 0, w: sw, h: sh },
        };
        if !part.is_empty() {
            let (w, h) = (part.w as u32, part.h as u32);
            if self.shown.as_ref().is_none_or(|s| (s.w, s.h) != (w, h)) {
                self.shown = Some(Shown { tex: card.texture(w, h, false)?, w, h });
            }
            if let Some(s) = &self.shown {
                let mut d = D3D11_TEXTURE2D_DESC::default();
                unsafe { from.GetDesc(&mut d) };
                if d.Format == light::LINEAR {
                    if self.pass.is_none() {
                        self.pass = Some(Pass::new(card)?);
                    }
                    if let Some(p) = &self.pass {
                        p.draw(card, &from, (part.x, part.y), &s.tex, (w, h), g.white.unwrap_or(1.0))?;
                    }
                } else {
                    let b = D3D11_BOX { left: part.x as u32, top: part.y as u32, front: 0, right: part.right() as u32, bottom: part.bottom() as u32, back: 1 };
                    unsafe { card.ctx.CopySubresourceRegion(&s.tex, 0, 0, 0, 0, &from, 0, Some(&b)) };
                }
            }
        }
        let _ = f.Close();
        if (size.Width, size.Height) != (g.size.Width, g.size.Height) && size.Width > 0 && size.Height > 0 {
            g.size = size;
            g.pool.Recreate(&g.device, kind(g.white), 2, size)?;
        }
        Ok(())
    }

    /// The tests' screen: colours, with a white bar that moves by 8 pixels per picture.
    #[cfg(feature = "test-hook")]
    fn made_up(&mut self, card: &Card) -> Result<()> {
        let Target::Screen { part, .. } = self.target else { return Ok(()) };
        let (w, h) = (part.w as u32, part.h as u32);
        if self.shown.is_none() {
            self.shown = Some(Shown { tex: card.texture(w, h, false)?, w, h });
        }
        self.count += 1;
        let bar = (self.count * 8) % w;
        if self.desk.is_none() && std::env::var_os("PLUME_SNAP_FAKE_DESK").is_some() {
            let m = crate::screen::monitors()[0].rect;
            self.desk = crate::screen::fake::picture(part.offset(m.x, m.y)).map(|b| b.px);
        }
        let mut px = vec![255u8; (w * h * 4) as usize];
        for (i, p) in px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (i as u32 % w, i as u32 / w);
            if !(bar..bar + 24).contains(&x) {
                if let Some(d) = &self.desk {
                    p.copy_from_slice(&d[i * 4..i * 4 + 4]);
                    continue;
                }
                *p = match (x * 3 / w, y * 2 / h) {
                    (0, _) => [40, 40, 220, 255],
                    (1, _) => [60, 180, 60, 255],
                    (_, 0) => [220, 80, 40, 255],
                    _ => [30, 30, 30, 255],
                };
            }
        }
        let Some(s) = &self.shown else { return Ok(()) };
        // (PLUME_SNAP_HDR: as a screen in HDR gives them, the bar far brighter than the white of windows)
        if let Some(white) = light::white(0) {
            let mut lit = light::made::lit(&px, white);
            lit.iter_mut().filter(|p| **p == [white; 3]).for_each(|p| *p = [white * 4.0; 3]);
            let from = light::made::texture(card, &lit, (w, h))?;
            if self.pass.is_none() {
                self.pass = Some(Pass::new(card)?);
            }
            return self.pass.as_ref().map_or(Ok(()), |p| p.draw(card, &from, (0, 0), &s.tex, (w, h), white));
        }
        unsafe { card.ctx.UpdateSubresource(&s.tex, 0, None, px.as_ptr() as _, w * 4, 0) };
        Ok(())
    }
}

/// From the last picture to a sample for the encoder.
pub enum Convert {
    Card(CardConvert),
    /// (where a picture is read back, and the pixels of the video's one)
    Memory {
        read: Option<(ID3D11Texture2D, u32, u32)>,
        whole: Vec<u8>,
    },
}

pub struct CardConvert {
    dev: ID3D11VideoDevice,
    ctx: ID3D11VideoContext,
    samples: IMFVideoSampleAllocatorEx,
    /// Made for one size of picture.
    tools: Option<(u32, u32, ID3D11VideoProcessorEnumerator, ID3D11VideoProcessor)>,
}

impl Drop for CardConvert {
    fn drop(&mut self) {
        unsafe {
            let _ = self.samples.UninitializeSampleAllocator();
        }
    }
}

impl Convert {
    pub fn new(card: &Card, v: &Video, manager: Option<&IMFDXGIDeviceManager>) -> Result<Convert> {
        let Some(m) = manager else { return Ok(Convert::Memory { read: None, whole: vec![] }) };
        unsafe {
            let samples = mf::allocator()?;
            samples.SetDirectXManager(m)?;
            let at = mf::attributes()?;
            // (drawn by the card, then read by its encoder: some encoders refuse a picture that was not made for them)
            at.SetUINT32(&MF_SA_D3D11_BINDFLAGS, (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_VIDEO_ENCODER.0) as u32)?;
            // (as many pictures wait for the encoder at most; past that, some are left out)
            let ty = mf::nv12(v)?;
            if samples.InitializeSampleAllocatorEx(4, 12, &at, &ty).is_err() {
                at.SetUINT32(&MF_SA_D3D11_BINDFLAGS, D3D11_BIND_RENDER_TARGET.0 as u32)?;
                samples.InitializeSampleAllocatorEx(4, 12, &at, &ty)?;
            }
            Ok(Convert::Card(CardConvert { dev: card.dev.cast()?, ctx: card.ctx.cast()?, samples, tools: None }))
        }
    }

    /// None: the encoder is late, this picture is left out.
    pub fn sample(&mut self, card: &Card, s: &Shown, v: &Video) -> Result<Option<IMFSample>> {
        match self {
            Convert::Card(c) => c.sample(s, v),
            Convert::Memory { read, whole } => memory(read, whole, card, s, v).map(Some),
        }
    }
}

impl CardConvert {
    fn prepare(&mut self, s: &Shown, v: &Video) -> Result<()> {
        if self.tools.as_ref().is_some_and(|t| (t.0, t.1) == (s.w, s.h)) {
            return Ok(());
        }
        let rate = DXGI_RATIONAL { Numerator: v.fps, Denominator: 1 };
        let d = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: s.w,
            InputHeight: s.h,
            OutputFrameRate: rate,
            OutputWidth: v.w,
            OutputHeight: v.h,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };
        unsafe {
            let all = self.dev.CreateVideoProcessorEnumerator(&d)?;
            let p = self.dev.CreateVideoProcessor(&all, 0)?;
            // from the full range of a screen to the usual range of a video, BT.709 (bits: usage, range, matrix, xvYCC,
            // nominal range)
            self.ctx.VideoProcessorSetStreamColorSpace(&p, 0, &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 0 });
            self.ctx.VideoProcessorSetOutputColorSpace(&p, &D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 1 << 2 | 1 << 4 });
            // no "improvement" of the card's driver
            self.ctx.VideoProcessorSetStreamAutoProcessingMode(&p, 0, false);
            self.ctx.VideoProcessorSetStreamFrameFormat(&p, 0, D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
            let black = D3D11_VIDEO_COLOR { Anonymous: D3D11_VIDEO_COLOR_0 { YCbCr: D3D11_VIDEO_COLOR_YCbCrA { Y: 16.0 / 255.0, Cb: 0.5, Cr: 0.5, A: 1.0 } } };
            self.ctx.VideoProcessorSetOutputBackgroundColor(&p, true, &black);
            self.ctx.VideoProcessorSetStreamDestRect(&p, 0, true, Some(&rect(inside(s.w, s.h, v.w, v.h))));
            self.tools = Some((s.w, s.h, all, p));
        }
        Ok(())
    }

    fn sample(&mut self, s: &Shown, v: &Video) -> Result<Option<IMFSample>> {
        self.prepare(s, v)?;
        let Some((_, _, all, p)) = &self.tools else { return Ok(None) };
        unsafe {
            let sample = match self.samples.AllocateSample() {
                Ok(s) => s,
                Err(e) if e.code() == MF_E_SAMPLEALLOCATOR_EMPTY => return Ok(None),
                Err(e) => return Err(e),
            };
            let buf: IMFDXGIBuffer = sample.GetBufferByIndex(0)?.cast()?;
            let mut raw = std::ptr::null_mut();
            buf.GetResource(&ID3D11Texture2D::IID, &mut raw)?;
            // SAFETY: GetResource succeeded and gave this reference away
            let tex = ID3D11Texture2D::from_raw(raw);
            let slice = buf.GetSubresourceIndex()?;
            let mut out = None;
            let od = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: if slice == 0 { D3D11_VPOV_DIMENSION_TEXTURE2D } else { D3D11_VPOV_DIMENSION_TEXTURE2DARRAY },
                Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                    Texture2DArray: D3D11_TEX2D_ARRAY_VPOV { MipSlice: 0, FirstArraySlice: slice, ArraySize: 1 },
                },
            };
            self.dev.CreateVideoProcessorOutputView(&tex, all, &od, Some(&mut out))?;
            let mut input = None;
            let id = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                FourCC: 0,
                ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: 0 } },
            };
            self.dev.CreateVideoProcessorInputView(&s.tex, all, &id, Some(&mut input))?;
            let mut stream = [D3D11_VIDEO_PROCESSOR_STREAM { Enable: true.into(), pInputSurface: ManuallyDrop::new(input), ..Default::default() }];
            let r = match &out {
                Some(o) => self.ctx.VideoProcessorBlt(p, o, 0, &stream),
                None => Err(MF_E_UNEXPECTED.into()),
            };
            ManuallyDrop::drop(&mut stream[0].pInputSurface);
            r?;
            // (sent to the card now: the encoder may read this picture as soon as it has it)
            if let Ok(c) = self.ctx.cast::<ID3D11DeviceContext>() {
                c.Flush();
            }
            // (the card wrote it, so its buffer still counts as empty, and Windows refuses an empty one)
            let b = sample.GetBufferByIndex(0)?;
            b.SetCurrentLength(b.cast::<IMF2DBuffer>()?.GetContiguousLength()?)?;
            Ok(Some(sample))
        }
    }
}

/// Reads the picture back and lays it in a sample.
fn memory(read: &mut Option<(ID3D11Texture2D, u32, u32)>, whole: &mut Vec<u8>, card: &Card, s: &Shown, v: &Video) -> Result<IMFSample> {
    if read.as_ref().is_none_or(|r| (r.1, r.2) != (s.w, s.h)) {
        *read = Some((card.texture(s.w, s.h, true)?, s.w, s.h));
    }
    let Some((tex, ..)) = read else { return Err(MF_E_UNEXPECTED.into()) };
    let mut m = D3D11_MAPPED_SUBRESOURCE::default();
    unsafe {
        card.ctx.CopyResource(&*tex, &s.tex);
        card.ctx.Map(&*tex, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
        // SAFETY: mapped until Unmap: `h` rows of RowPitch bytes
        let from = std::slice::from_raw_parts(m.pData as *const u8, m.RowPitch as usize * s.h as usize);
        // (all black at first, and again each time the place of the picture in it changes)
        let size = v.w as usize * v.h as usize * 4;
        if whole.len() != size || (s.w, s.h) != (v.w, v.h) {
            whole.clear();
            whole.resize(size, 0);
        }
        lay(from, m.RowPitch as usize, (s.w, s.h), whole, (v.w, v.h));
        card.ctx.Unmap(&*tex, 0);
    }
    mf::sample_of(nv12_len(v.w, v.h), |to| nv12(whole, v.w as usize, to))
}

/// The bytes of a picture as the encoders take it, its size being even.
pub fn nv12_len(w: u32, h: u32) -> usize {
    w as usize * h as usize * 3 / 2
}

/// Plain pixels as the encoders take them (NV12): the light of each, then the two colours of each square of four. By the
/// numbers of BT.709 in every size, as the file says: Windows' own converter takes those of BT.601 for a video smaller
/// than HD, and its colours come out wrong.
pub fn nv12(px: &[u8], w: usize, to: &mut [u8]) {
    let h = px.len() / 4 / w;
    let (light, colour) = to.split_at_mut(w * h);
    for (line, row) in light.chunks_exact_mut(w).zip(px.chunks_exact(w * 4)) {
        for (y, p) in line.iter_mut().zip(row.as_chunks::<4>().0) {
            let [b, g, r] = [p[0] as i32, p[1] as i32, p[2] as i32];
            // (in 65536ths; the light goes from 16 to 235, the colours from 16 to 240)
            *y = ((11966 * r + 40254 * g + 4064 * b + (16 << 16) + (1 << 15)) >> 16) as u8;
        }
    }
    for (line, rows) in colour.chunks_exact_mut(w).zip(px.chunks_exact(w * 8)) {
        let (up, down) = rows.split_at(w * 4);
        for ((c, a), b) in line.as_chunks_mut::<2>().0.iter_mut().zip(up.as_chunks::<8>().0).zip(down.as_chunks::<8>().0) {
            let sum = |i: usize| a[i] as i32 + a[i + 4] as i32 + b[i] as i32 + b[i + 4] as i32;
            let [b, g, r] = [sum(0), sum(1), sum(2)];
            let end = (128 << 18) + (1 << 17);
            *c = [((28785 * b - 22189 * g - 6596 * r + end) >> 18) as u8, ((28785 * r - 26145 * g - 2640 * b + end) >> 18) as u8];
        }
    }
}

/// Lays a picture in the middle of a video's one, made smaller when it is larger (the nearest pixels: this is the way
/// of the cards that can do nothing better).
fn lay(from: &[u8], pitch: usize, (w, h): (u32, u32), to: &mut [u8], (ow, oh): (u32, u32)) {
    let r = inside(w, h, ow, oh);
    let whole = r.w as u32 >= w & !1 && r.h as u32 >= h & !1;
    for y in 0..r.h as usize {
        let sy = if whole { y } else { y * h as usize / r.h as usize };
        let row = &from[sy * pitch..sy * pitch + w as usize * 4];
        let at = ((r.y as usize + y) * ow as usize + r.x as usize) * 4;
        let line = &mut to[at..at + r.w as usize * 4];
        if whole {
            line.copy_from_slice(&row[..r.w as usize * 4]);
        } else {
            for (x, p) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let sx = x * w as usize / r.w as usize * 4;
                p.copy_from_slice(&row[sx..sx + 4]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::area::px;

    #[test]
    fn sizes_encoders_accept() {
        assert_eq!(layout(1921, 1081), ((1920, 1080), px(0, 0, 1920, 1080)));
        assert_eq!(layout(7680, 4320), ((4096, 2304), px(0, 0, 4096, 2304)));
        let (o, r) = layout(5120, 1440);
        assert_eq!((o, r), ((4096, 1152), px(0, 0, 4096, 1152)));
        let (o, r) = layout(41, 300);
        assert_eq!((o, r), ((160, 300), px(60, 0, 40, 300)), "black on both sides");
        for (w, h) in [(1, 1), (3000, 3), (9999, 9999), (161, 159)] {
            let (o, r) = layout(w, h);
            assert!(o.0 % 2 == 0 && o.1 % 2 == 0 && o.0 >= MIN && o.1 >= MIN && o.0 <= MAX.0 && o.1 <= MAX.1, "{w} {h}");
            assert!(px(0, 0, o.0 as i32, o.1 as i32).holds(&r));
        }
    }

    #[test]
    fn a_window_that_changes_size_stays_whole() {
        assert_eq!(inside(800, 600, 800, 600), px(0, 0, 800, 600));
        assert_eq!(inside(1600, 600, 800, 600), px(0, 150, 800, 300));
        assert_eq!(inside(400, 300, 800, 600), px(200, 150, 400, 300));
    }

    #[test]
    fn laid_in_the_middle() {
        // 2 × 2 picture with a longer pitch, in 6 × 4
        let from = [1, 1, 1, 1, 2, 2, 2, 2, 0, 0, 0, 0, 3, 3, 3, 3, 4, 4, 4, 4, 0, 0, 0, 0];
        let mut to = vec![0; 6 * 4 * 4];
        lay(&from, 12, (2, 2), &mut to, (6, 4));
        let at = |x: usize, y: usize| to[(y * 6 + x) * 4];
        assert_eq!((at(2, 0), at(3, 0), at(2, 1), at(1, 0), at(4, 0)), (1, 2, 3, 0, 0));
    }
}
