//! From a picture of the screen to one the encoder reads (NV12, BT.709), in one go on the graphics card: it is cut, made
//! smaller and converted at once, straight into the encoder's own picture. The processor touches no pixel. Our own small
//! programs do it ([`Planes`]), or the card's video processor where they cannot.

use super::{
    card::Card,
    grab::Shot,
    mf::{self, Video},
    planes::{Planes, Two},
    tone::Tone,
};
use std::mem::ManuallyDrop;
use windows::{
    Win32::{
        Foundation::RECT,
        Graphics::{
            Direct3D11::*,
            Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_RATIONAL, DXGI_SAMPLE_DESC},
        },
        Media::MediaFoundation::*,
    },
    core::{Interface, Result},
};

/// The largest video a card's H.264 encoder takes, and the smallest.
const MAX: (u32, u32) = (4096, 2304);
const MIN: u32 = 160;
/// Pictures that may wait for the encoder at once.
const POOL: u32 = 10;

/// A picture of (w, h) as a screen that shows it `wide` times wider does: none of its lines is lost.
fn seen(w: u32, h: u32, wide: f64) -> (f64, f64) {
    let (w, h) = (w.max(1) as f64, h.max(1) as f64);
    if wide >= 1.0 { (w * wide, h) } else { (w, h / wide) }
}

/// The size of the video of a game of (w, h), at most `tall` rows high (0: as the game): even, never larger than seen.
pub fn size_for(w: u32, h: u32, wide: f64, tall: u32) -> (u32, u32) {
    let (w, h) = seen(w, h, wide);
    let tall = if tall == 0 { MAX.1 } else { tall.min(MAX.1) };
    // ("1080p" of a tall window means its shorter side)
    let short = w.min(h);
    let k = (MAX.0 as f64 / w).min(MAX.1 as f64 / h).min(tall as f64 / short).min(1.0);
    let even = |v: f64| (((v * k).round() as u32) & !1).max(MIN);
    (even(w), even(h))
}

/// Where a picture of (w, h) goes in a video of (ow, oh): whole, in the middle, black around. A line or two missing is
/// not worth a black line: the picture fills the video.
pub fn inside(w: u32, h: u32, wide: f64, ow: u32, oh: u32) -> RECT {
    let (w, h) = seen(w, h, wide);
    let k = (ow as f64 / w).min(oh as f64 / h);
    let fit = |v: f64, most: u32| {
        let n = (v * k).round() as u32;
        if most.saturating_sub(n) <= 3 { most } else { (n & !1).clamp(2, most) }
    };
    let (pw, ph) = (fit(w, ow), fit(h, oh));
    let (x, y) = (((ow - pw) / 2) & !1, ((oh - ph) / 2) & !1);
    RECT { left: x as i32, top: y as i32, right: (x + pw) as i32, bottom: (y + ph) as i32 }
}

/// Views of the few pictures that come back again and again: made once each.
struct Views<T>(Vec<(usize, u32, T)>);

impl<T: Clone> Views<T> {
    fn get(&mut self, tex: &ID3D11Texture2D, slice: u32, make: impl FnOnce() -> Result<T>) -> Result<T> {
        let key = tex.as_raw() as usize;
        if let Some(v) = self.0.iter().find(|v| (v.0, v.1) == (key, slice)) {
            return Ok(v.2.clone());
        }
        let v = make()?;
        // (Windows sometimes gives new pictures: the old ones are let go)
        if self.0.len() >= 16 {
            self.0.clear();
        }
        self.0.push((key, slice, v.clone()));
        Ok(v)
    }
}

/// While it lives, no other thread draws with the card: the encoder's own threads share what is set on it.
struct Alone(ID3D11Multithread);

impl Alone {
    fn on(card: &Option<ID3D11Multithread>) -> Option<Alone> {
        card.clone().map(|c| {
            unsafe { c.Enter() };
            Alone(c)
        })
    }
}

impl Drop for Alone {
    fn drop(&mut self) {
        unsafe { self.0.Leave() }
    }
}

pub struct Convert {
    dev: ID3D11VideoDevice,
    ctx: ID3D11VideoContext,
    shared: Option<ID3D11Multithread>,
    samples: IMFVideoSampleAllocatorEx,
    video: Video,
    /// On a screen that shows more light than an ordinary one.
    tone: Option<Tone>,
    /// None: this card cannot, its video processor does it.
    paint: Option<Paint>,
    /// The video processor, made for one size of picture.
    tools: Option<Tools>,
    /// Where a few points of a picture are read, for [`Convert::dark`].
    points: Option<ID3D11Texture2D>,
}

struct Paint {
    planes: Planes,
    from: (u32, u32),
    input: Views<ID3D11ShaderResourceView>,
    output: Views<Two>,
}

struct Tools {
    from: (u32, u32),
    all: ID3D11VideoProcessorEnumerator,
    p: ID3D11VideoProcessor,
    part: RECT,
    input: Views<ID3D11VideoProcessorInputView>,
    output: Views<ID3D11VideoProcessorOutputView>,
}

impl Drop for Convert {
    fn drop(&mut self) {
        (self.paint, self.tools) = (None, None);
        unsafe {
            let _ = self.samples.UninitializeSampleAllocator();
        }
    }
}

/// The picture as an ordinary screen would show it. (On a screen that shows more light, a game that fills it may still
/// give an ordinary one.)
fn plain(tone: &mut Option<Tone>, shot: &Shot) -> Result<(ID3D11Texture2D, RECT)> {
    let mut d = D3D11_TEXTURE2D_DESC::default();
    unsafe { shot.tex.GetDesc(&mut d) };
    match tone {
        Some(t) if d.Format == DXGI_FORMAT_R16G16B16A16_FLOAT => t.apply(shot),
        _ => Ok((shot.tex.clone(), shot.part)),
    }
}

/// The picture a sample of the encoder holds, and which one of its texture it is.
fn picture(sample: &IMFSample) -> Result<(ID3D11Texture2D, u32)> {
    unsafe {
        let buf: IMFDXGIBuffer = sample.GetBufferByIndex(0)?.cast()?;
        let mut raw = std::ptr::null_mut();
        buf.GetResource(&ID3D11Texture2D::IID, &mut raw)?;
        // SAFETY: GetResource succeeded and gave this reference away
        Ok((ID3D11Texture2D::from_raw(raw), buf.GetSubresourceIndex()?))
    }
}

impl Convert {
    /// `white`: the screen is an HDR one, and its ordinary white is that bright (see [`Tone`]).
    pub fn new(card: &Card, v: &Video, manager: &IMFDXGIDeviceManager, white: Option<f32>) -> Result<Convert> {
        let tone = white.map(|w| Tone::new(card, w)).transpose()?;
        unsafe {
            let samples = mf::allocator()?;
            samples.SetDirectXManager(manager)?;
            let at = mf::attributes()?;
            at.SetUINT32(&MF_SA_D3D11_BINDFLAGS, (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_VIDEO_ENCODER.0) as u32)?;
            // (as many pictures wait for the encoder at most; past that, some are left out)
            let ty = mf::nv12(v)?;
            #[cfg(feature = "test-hook")]
            let most = std::env::var("PLUME_REPLAY_POOL").ok().and_then(|v| v.parse().ok()).unwrap_or(POOL);
            #[cfg(not(feature = "test-hook"))]
            let most = POOL;
            if samples.InitializeSampleAllocatorEx(2, most, &at, &ty).is_err() {
                at.SetUINT32(&MF_SA_D3D11_BINDFLAGS, D3D11_BIND_RENDER_TARGET.0 as u32)?;
                samples.InitializeSampleAllocatorEx(2, most, &at, &ty)?;
            }
            // (tried on one of the encoder's own pictures, which goes back to the others right after)
            let tried = || {
                let sample = samples.AllocateSample()?;
                let (tex, slice) = picture(&sample)?;
                Planes::new(card, &tex, slice, (v.w, v.h))
            };
            // (the variable is read in every build: the way out for a person whose card passes the trial, and whose clips still
            // have wrong colours)
            let not = Card::falls() > 0 || std::env::var_os("PLUME_REPLAY_BLT").is_some();
            let planes = if not { Err(MF_E_UNEXPECTED.into()) } else { tried() };
            #[cfg(feature = "test-hook")]
            let planes = planes.inspect_err(|e| eprintln!("the video processor converts: {e}"));
            let paint = planes.ok().map(|planes| Paint { planes, from: (0, 0), input: Views(vec![]), output: Views(vec![]) });
            let shared = card.ctx.cast().ok();
            Ok(Convert { dev: card.dev.cast()?, ctx: card.ctx.cast()?, shared, samples, video: *v, tone, paint, tools: None, points: None })
        }
    }

    fn prepare(&mut self, tex: &ID3D11Texture2D, part: RECT) -> Result<()> {
        let mut d = D3D11_TEXTURE2D_DESC::default();
        unsafe { tex.GetDesc(&mut d) };
        let (from, v) = ((d.Width, d.Height), self.video);
        if let Some(t) = &mut self.tools
            && t.from == from
        {
            // (the window moved its inside, or changed its size within the same picture)
            if t.part != part {
                t.part = part;
                place(&self.ctx, &t.p, &part, &v);
            }
            return Ok(());
        }
        let rate = DXGI_RATIONAL { Numerator: v.fps, Denominator: 1 };
        let d = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: from.0,
            InputHeight: from.1,
            OutputFrameRate: rate,
            OutputWidth: v.w,
            OutputHeight: v.h,
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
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
            place(&self.ctx, &p, &part, &v);
            self.tools = Some(Tools { from, all, p, part, input: Views(vec![]), output: Views(vec![]) });
        }
        Ok(())
    }

    /// None: the encoder is late, this picture is left out.
    pub fn sample(&mut self, shot: &Shot) -> Result<Option<IMFSample>> {
        let sample = match unsafe { self.samples.AllocateSample() } {
            Ok(s) => s,
            Err(e) if e.code() == MF_E_SAMPLEALLOCATOR_EMPTY => return Ok(None),
            Err(e) => return Err(e),
        };
        let _alone = Alone::on(&self.shared);
        let (from, part) = plain(&mut self.tone, shot)?;
        unsafe {
            let (tex, slice) = picture(&sample)?;
            if let Some(p) = &mut self.paint {
                if p.paint(&from, &part, &tex, slice, &self.video).is_ok() {
                    return Ok(Some(sample));
                }
                self.paint = None;
            }
            self.prepare(&from, part)?;
            let Some(t) = &mut self.tools else { return Ok(None) };
            let out = t.output.get(&tex, slice, || {
                let mut out = None;
                let d = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                    ViewDimension: if slice == 0 { D3D11_VPOV_DIMENSION_TEXTURE2D } else { D3D11_VPOV_DIMENSION_TEXTURE2DARRAY },
                    Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                        Texture2DArray: D3D11_TEX2D_ARRAY_VPOV { MipSlice: 0, FirstArraySlice: slice, ArraySize: 1 },
                    },
                };
                self.dev.CreateVideoProcessorOutputView(&tex, &t.all, &d, Some(&mut out))?;
                out.ok_or_else(|| MF_E_UNEXPECTED.into())
            })?;
            let input = t.input.get(&from, 0, || {
                let mut input = None;
                let d = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
                    FourCC: 0,
                    ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 { Texture2D: D3D11_TEX2D_VPIV { MipSlice: 0, ArraySlice: 0 } },
                };
                self.dev.CreateVideoProcessorInputView(&from, &t.all, &d, Some(&mut input))?;
                input.ok_or_else(|| MF_E_UNEXPECTED.into())
            })?;
            let mut stream = [D3D11_VIDEO_PROCESSOR_STREAM { Enable: true.into(), pInputSurface: ManuallyDrop::new(Some(input)), ..Default::default() }];
            let r = self.ctx.VideoProcessorBlt(&t.p, &out, 0, &stream);
            ManuallyDrop::drop(&mut stream[0].pInputSurface);
            r?;
            // (as `Planes` does: Windows may draw its next picture over this one as soon as it has it back)
            if let Ok(c) = self.ctx.cast::<ID3D11DeviceContext>() {
                c.Flush();
            }
            Ok(Some(sample))
        }
    }

    /// This picture is all black, by looking at 25 points of it: what an application that cannot be captured gives.
    /// It makes the processor wait for the card: only when the encoded pictures are suspiciously small.
    pub fn dark(&mut self, card: &Card, shot: &Shot) -> Result<bool> {
        const SIDE: u32 = 5;
        // (on an HDR screen the finished picture is looked at: its values are simple ones)
        let (from, part) = {
            let _alone = Alone::on(&self.shared);
            plain(&mut self.tone, shot)?
        };
        let (w, h) = ((part.right - part.left) as u32, (part.bottom - part.top) as u32);
        unsafe {
            if self.points.is_none() {
                let d = D3D11_TEXTURE2D_DESC {
                    Width: SIDE * SIDE,
                    Height: 1,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_STAGING,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    ..Default::default()
                };
                card.dev.CreateTexture2D(&d, None, Some(&mut self.points))?;
            }
            let Some(points) = &self.points else { return Ok(false) };
            for n in 0..SIDE * SIDE {
                let (x, y) = (part.left as u32 + w * (2 * (n % SIDE) + 1) / (2 * SIDE), part.top as u32 + h * (2 * (n / SIDE) + 1) / (2 * SIDE));
                let b = D3D11_BOX { left: x, top: y, front: 0, right: x + 1, bottom: y + 1, back: 1 };
                card.ctx.CopySubresourceRegion(points, 0, n, 0, 0, &from, 0, Some(&b));
            }
            let mut m = D3D11_MAPPED_SUBRESOURCE::default();
            card.ctx.Map(points, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
            // SAFETY: a line of 25 pixels of 4 bytes, ours until Unmap
            let black = std::slice::from_raw_parts(m.pData as *const [u8; 4], (SIDE * SIDE) as usize).iter().all(|p| p[..3].iter().all(|v| *v <= 6));
            card.ctx.Unmap(points, 0);
            Ok(black)
        }
    }
}

impl Paint {
    fn paint(&mut self, from: &ID3D11Texture2D, part: &RECT, tex: &ID3D11Texture2D, slice: u32, v: &Video) -> Result<()> {
        let mut d = D3D11_TEXTURE2D_DESC::default();
        unsafe { from.GetDesc(&mut d) };
        if self.from != (d.Width, d.Height) {
            self.from = (d.Width, d.Height);
            self.input.0.clear();
        }
        let p = &self.planes;
        let picture = self.input.get(from, 0, || p.source(from))?;
        let two = self.output.get(tex, slice, || p.planes(tex, slice))?;
        self.planes.paint(&picture, self.from, part, &two, (v.w, v.h), &placed(part, v));
        Ok(())
    }
}

/// Where this part of a picture goes in the video.
fn placed(part: &RECT, v: &Video) -> RECT {
    inside((part.right - part.left).max(1) as u32, (part.bottom - part.top).max(1) as u32, v.wide, v.w, v.h)
}

fn place(ctx: &ID3D11VideoContext, p: &ID3D11VideoProcessor, part: &RECT, v: &Video) {
    let to = placed(part, v);
    unsafe {
        ctx.VideoProcessorSetStreamSourceRect(p, 0, true, Some(part));
        ctx.VideoProcessorSetStreamDestRect(p, 0, true, Some(&to));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_encoders_take() {
        assert_eq!(size_for(1920, 1080, 1.0, 0), (1920, 1080));
        assert_eq!(size_for(2560, 1440, 1.0, 1080), (1920, 1080));
        assert_eq!(size_for(1280, 720, 1.0, 1080), (1280, 720), "never larger than the game");
        assert_eq!(size_for(3440, 1440, 1.0, 1080), (2580, 1080));
        assert_eq!(size_for(5120, 1440, 1.0, 0), (4096, 1152), "as wide as a card can");
        assert_eq!(size_for(1080, 1920, 1.0, 1080), (1080, 1920), "a standing window keeps its size");
        // on a screen that stretches: as it is seen
        assert_eq!(size_for(1280, 1080, 1.5, 1080), (1920, 1080));
        assert_eq!(size_for(1440, 1080, 4.0 / 3.0, 720), (1280, 720));
        assert_eq!(size_for(1920, 1080, 0.9, 0), (1920, 1200));
        for (w, h) in [(1, 1), (1367, 769), (9999, 9999), (161, 3000)] {
            for tall in [0, 720, 1080, 1440] {
                let (a, b) = size_for(w, h, 1.0, tall);
                assert!(a % 2 == 0 && b % 2 == 0 && a >= MIN && b >= MIN && a <= MAX.0 && b <= MAX.1, "{w} {h} {tall}: {a} {b}");
            }
        }
    }

    #[test]
    fn a_game_that_changes_shape_stays_whole() {
        let r = |left, top, right, bottom| RECT { left, top, right, bottom };
        assert_eq!(inside(1920, 1080, 1.0, 1280, 720), r(0, 0, 1280, 720));
        assert_eq!(inside(1366, 768, 1.0, 1280, 720), r(0, 0, 1280, 720), "a missing line is not a black line");
        assert_eq!(inside(1024, 768, 1.0, 1920, 1080), r(240, 0, 1680, 1080));
        assert_eq!(inside(3440, 1440, 1.0, 1920, 1080), r(0, 138, 1920, 942));
        assert_eq!(inside(1280, 1080, 1.5, 1920, 1080), r(0, 0, 1920, 1080), "no black: stretched as on the screen");
        assert_eq!(inside(1440, 1080, 4.0 / 3.0, 1280, 720), r(0, 0, 1280, 720));
    }
}
