//! The backgrounds that follow the music: bars, a circle around the cover, waves, particles, an aurora, and the soft
//! ones (fluid clouds, a silk ribbon, a soft spectrum, a tide). Drawn with
//! Direct2D in the colors of the cover, from the spectrum of the sound (`viz.rs`). Everything moves with the sound and
//! by real time: in silence, nothing moves.

use super::{App, draw};
use crate::{
    art,
    settings::VISUALIZERS,
    viz::{BANDS, Frame},
};
use plume_ui::{Canvas, Color, Rect, rect};
use std::time::Instant;
use windows::{
    Win32::Graphics::{
        Direct2D::{
            Common::{
                D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW,
                D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
            },
            D2D1_ANTIALIAS_MODE_ALIASED, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_PROPERTIES, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2,
            D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_OPACITY_MASK_CONTENT_GRAPHICS, D2D1_QUADRATIC_BEZIER_SEGMENT, D2D1_ROUNDED_RECT, ID2D1Bitmap,
            ID2D1LinearGradientBrush, ID2D1PathGeometry, ID2D1RenderTarget, ID2D1SolidColorBrush,
        },
        Dxgi::Common::DXGI_FORMAT_A8_UNORM,
    },
    core::Interface,
};
use windows_numerics::Vector2;

const DOT: usize = 128;

/// What the styles draw with, made once per drawing surface.
pub struct Res {
    /// The surface they belong to (kept, so that another one never takes its address).
    rt: ID2D1RenderTarget,
    /// A soft round spot (an opacity mask, tinted by the brush).
    dot: ID2D1Bitmap,
    brush: ID2D1SolidColorBrush,
    /// The bars' gradient, for a place and colors.
    bars: Option<([u32; 5], ID2D1LinearGradientBrush)>,
    /// The soft styles' gradients, each in its slot, kept while their place and colors stay.
    grads: Vec<Option<(Vec<u32>, ID2D1LinearGradientBrush)>>,
}

/// How many bands the soft spectrum shows.
const SOFT: usize = 48;

/// What moves on between two images.
pub struct Motion {
    last: Instant,
    /// Runs with the sound, stops with it.
    pub phase: f32,
    /// How much there is to hear, slowly (0..1).
    pub energy: f32,
    /// How far the particles have flown.
    flight: f32,
    /// The colors shown, on their way to those of the cover.
    pub colors: [Color; 5],
    /// A clock that runs with the sound: the clouds, the silk and the tide drift on it.
    pub drift: f32,
    /// The kick, swelling and falling back slowly (0..1).
    pub kick: f32,
    /// The middle of the sound, breathing (0..1).
    pub mid: f32,
    /// The spectrum, slower and softer.
    pub soft: [f32; SOFT],
}

impl Motion {
    pub fn new(accent: Color) -> Motion {
        Motion { last: Instant::now(), phase: 0.0, energy: 0.0, flight: 0.0, colors: [accent; 5], drift: 0.0, kick: 0.0, mid: 0.0, soft: [0.0; SOFT] }
    }

    pub fn advance(&mut self, f: &Frame, colors: [Color; 5]) {
        let dt = self.last.elapsed().as_secs_f32().min(0.1);
        self.last = Instant::now();
        let k = 1.0 - (-dt / 0.35).exp();
        for (c, to) in self.colors.iter_mut().zip(colors) {
            *c = c.mix(to, k);
            if (c.r - to.r).abs() + (c.g - to.g).abs() + (c.b - to.b).abs() < 0.004 {
                *c = to;
            }
        }
        let to = if f.level > 0.003 { (f.level * 1.6).min(1.0) } else { 0.0 };
        self.energy += (to - self.energy) * (1.0 - (-dt / 0.7).exp());
        if self.energy < 0.004 && to == 0.0 {
            self.energy = 0.0;
        }
        self.phase += dt * self.energy * (0.35 + f.bass * 0.9);
        self.flight += dt * self.energy * (0.05 + f.level * 0.16 + f.beat * 0.5);
        self.drift += dt * (self.energy * 1.5).min(1.0);
        self.kick += (f.bass.max(f.beat * 0.8) - self.kick) * (1.0 - (-dt * 9.0).exp());
        self.mid += ((f.level * 1.4).min(1.0) - self.mid) * (1.0 - (-dt * 3.0).exp());
        let k = 1.0 - (-dt / 0.14).exp();
        for (i, s) in self.soft.iter_mut().enumerate() {
            *s += (at(f, i as f32 / (SOFT - 1) as f32) - *s) * k;
        }
    }
}

fn v(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

fn bits(c: Color) -> u32 {
    c.colorref() | ((c.a * 255.0) as u32) << 24
}

/// A number that looks random, always the same for the same `i`.
fn rnd(i: usize, salt: u32) -> f32 {
    let mut x = (i as u32).wrapping_mul(0x9E37_79B1) ^ salt.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 15;
    x = x.wrapping_mul(0x2C1B_3C6D);
    x ^= x >> 12;
    (x & 0xffff) as f32 / 65_535.0
}

/// The spectrum at `t` (0..1), between two bands.
fn at(f: &Frame, t: f32) -> f32 {
    let x = t.clamp(0.0, 1.0) * (BANDS - 1) as f32;
    let i = x as usize;
    let k = x - i as f32;
    f.bands[i] * (1.0 - k) + f.bands[(i + 1).min(BANDS - 1)] * k
}

impl App {
    /// The background chosen follows the music (and may: Windows' "reduce motion" wins).
    pub fn viz_style(&self) -> Option<&'static str> {
        if self.reduced() {
            return None;
        }
        VISUALIZERS.iter().copied().find(|s| *s == self.set.background)
    }

    /// Five colors of the song's cover, made bright: as many of its own as it has, then blends of them.
    pub fn cover_colors(&self) -> [Color; 5] {
        // a crossfade of the songs: from the song going's colors to the coming one's, with the sound
        if let Some(x) = &self.xf {
            let (a, b) = (self.colors_of(self.lib.tracks.get(&x.from)), self.colors_of(self.lib.tracks.get(&x.to)));
            return std::array::from_fn(|i| a[i].mix(b[i], x.kx));
        }
        self.colors_of(self.current())
    }

    /// The colors of a song's cover (made lively), five of them.
    fn colors_of(&self, t: Option<&crate::library::Track>) -> [Color; 5] {
        let pal = t
            .and_then(art::source)
            .and_then(|s| self.palette_of(&s))
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| vec![super::accent_named("rose", true), Color::hex(0x8b5cf6), Color::hex(0x3b82f6)]);
        let n = pal.len();
        let mut out = [pal[0]; 5];
        for (i, o) in out.iter_mut().enumerate() {
            let own = art::lively(pal[i % n]);
            // past its own colors: halfway to the next one
            *o = if i < n { own } else { own.mix(art::lively(pal[(i + 1) % n]), 0.5) };
        }
        // a cover of one color: its own lighter and deeper shades (no color it does not have)
        if n == 1 {
            out[1] = out[0].mix(Color::hex(0xffffff), 0.45);
            out[2] = out[0].mix(Color::hex(0xffffff), 0.2);
            out[3] = out[0].mix(Color::hex(0x000000), 0.22);
            out[4] = out[0].mix(Color::hex(0xffffff), 0.65);
        }
        out
    }

    /// The cover's colors for a background: as they are, or deep and dark when the cover is mostly black.
    pub fn backdrop_colors(&self) -> [Color; 5] {
        let dark =
            |t: Option<&crate::library::Track>| t.and_then(art::source).and_then(|s| self.darks.get(&art::key(&s)).copied()).map(art::dimming).unwrap_or(0.0);
        let k = match &self.xf {
            Some(x) => dark(self.lib.tracks.get(&x.from)) * (1.0 - x.kx) + dark(self.lib.tracks.get(&x.to)) * x.kx,
            None => dark(self.current()),
        };
        self.cover_colors().map(|c| c.mix(Color::hex(0x050507), 0.78 * k))
    }

    fn viz_res(&mut self, c: &mut Canvas) -> bool {
        let rt = c.target();
        if self.viz_res.as_ref().is_some_and(|r| r.rt.as_raw() == rt.as_raw()) {
            return true;
        }
        let mut px = vec![0u8; DOT * DOT];
        for y in 0..DOT {
            for x in 0..DOT {
                let (dx, dy) = ((x as f32 + 0.5) / DOT as f32 * 2.0 - 1.0, (y as f32 + 0.5) / DOT as f32 * 2.0 - 1.0);
                let d = (1.0 - (dx * dx + dy * dy).sqrt()).max(0.0);
                px[y * DOT + x] = (d * d * (3.0 - 2.0 * d) * 255.0) as u8;
            }
        }
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let made = unsafe {
            rt.CreateBitmap(D2D_SIZE_U { width: DOT as u32, height: DOT as u32 }, Some(px.as_ptr() as *const _), DOT as u32, &props).and_then(|dot| {
                Ok(Res { dot, brush: rt.CreateSolidColorBrush(&draw::col(Color::hex(0)), None)?, rt: rt.clone(), bars: None, grads: Vec::new() })
            })
        };
        self.viz_res = made.ok();
        self.viz_res.is_some()
    }

    /// The moving background `style`, over the whole of `r`; `cover`: where the cover is.
    pub fn paint_viz(&mut self, c: &mut Canvas, style: &str, r: Rect, cover: Rect) {
        if !self.viz_res(c) {
            return;
        }
        let f = self.viz.frame();
        let colors = self.backdrop_colors();
        self.motion_viz.advance(&f, colors);
        let m = &self.motion_viz;
        let Some(res) = self.viz_res.as_mut() else { return };
        c.fill(r, Color::hex(0x0a0a0d).mix(m.colors[0], 0.10));
        unsafe {
            match style {
                "bars" => res.bars(r, cover, &f, m),
                "circle" => res.circle(r, cover, &f, m),
                "waves" => res.waves(c, r, &f, m),
                "particles" => res.particles(r, cover, &f, m),
                "fluid" => res.fluid(r, m),
                "silk" => res.silk(c, r, m),
                "spectrum" => res.spectrum(c, r, m),
                "tide" => res.tide(c, r, m),
                _ => res.aurora(r, &f, m),
            }
        }
    }
}

impl Res {
    /// Soft spots: the pixels are blended by a mask, no edge to smooth.
    unsafe fn spots(&self, list: impl Iterator<Item = (f32, f32, f32, f32, Color)>) {
        unsafe {
            self.rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            for (x, y, rx, ry, col) in list {
                if col.a < 0.004 {
                    continue;
                }
                self.brush.SetColor(&draw::col(col));
                let to = D2D_RECT_F { left: x - rx, top: y - ry, right: x + rx, bottom: y + ry };
                self.rt.FillOpacityMask(&self.dot, &self.brush, D2D1_OPACITY_MASK_CONTENT_GRAPHICS, Some(&to), None);
            }
            self.rt.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
    }

    /// A gradient from the bottom of the bars to their top, kept while nothing changes.
    unsafe fn bar_brush(&mut self, y0: f32, y1: f32, a: Color, b: Color, d: Color) -> Option<ID2D1LinearGradientBrush> {
        let key = [y0.to_bits(), y1.to_bits(), bits(a), bits(b), bits(d)];
        if let Some((k, b)) = &self.bars
            && *k == key
        {
            return Some(b.clone());
        }
        unsafe {
            let stops = [
                D2D1_GRADIENT_STOP { position: 0.0, color: draw::col(a) },
                D2D1_GRADIENT_STOP { position: 0.55, color: draw::col(b) },
                D2D1_GRADIENT_STOP { position: 1.0, color: draw::col(d) },
            ];
            let coll = self.rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: v(0.0, y0), endPoint: v(0.0, y1) };
            let brush = self.rt.CreateLinearGradientBrush(&props, None, &coll).ok()?;
            self.bars = Some((key, brush.clone()));
            Some(brush)
        }
    }

    /// The spectrum, mirrored left and right (the bass in the middle), over its reflection.
    unsafe fn bars(&mut self, r: Rect, cover: Rect, f: &Frame, m: &Motion) {
        let mid = cover.x + cover.w * 0.5;
        let [a, b, d, ..] = m.colors;
        let base = r.y + r.h * 0.68;
        let tall = r.h * 0.56;
        unsafe {
            // a glow that breathes with the bass
            self.spots(
                [
                    (mid, base, r.w * 0.55, r.h * (0.30 + 0.16 * f.bass), a.fade(0.22 + 0.30 * f.bass + 0.12 * f.beat)),
                    (mid, base, r.w * 0.26, r.h * (0.18 + 0.12 * f.bass), b.fade(0.10 + 0.20 * f.bass)),
                ]
                .into_iter(),
            );
            let Some(brush) = self.bar_brush(base, base - tall, a, b, d.mix(Color::hex(0xffffff), 0.25)) else { return };
            let n = 48usize;
            let step = r.w / (n as f32 * 2.0);
            let bw = (step * 0.62).max(2.0);
            for i in 0..n {
                let h = 3.0 + at(f, i as f32 / (n - 1) as f32) * tall;
                for side in [-1.0f32, 1.0] {
                    let x = mid + side * (i as f32 + 0.5) * step - bw * 0.5;
                    brush.SetOpacity(0.92);
                    self.rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: x, top: base - h, right: x + bw, bottom: base }, radiusX: bw * 0.5, radiusY: bw * 0.5 },
                        &brush,
                    );
                    // the reflection
                    brush.SetOpacity(0.16);
                    self.rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F { left: x, top: base + 5.0, right: x + bw, bottom: base + 5.0 + h * 0.4 },
                            radiusX: bw * 0.5,
                            radiusY: bw * 0.5,
                        },
                        &brush,
                    );
                }
            }
        }
    }

    /// Rays of the spectrum around the cover, and a halo on the beat.
    unsafe fn circle(&mut self, r: Rect, cover: Rect, f: &Frame, m: &Motion) {
        let [a, b, d, ..] = m.colors;
        let (cx, cy) = (cover.x + cover.w * 0.5, cover.y + cover.h * 0.5);
        let inner = cover.w * 0.5 + 10.0 + 6.0 * f.beat;
        let long = (cover.w * 0.34).min(150.0);
        unsafe {
            let halo = inner * (1.75 + 0.35 * f.bass);
            self.spots(
                [
                    (r.x + r.w * 0.5, r.y + r.h * 0.5, r.w * 0.6, r.h * 0.7, a.fade(0.10 + 0.08 * f.level)),
                    (cx, cy, halo, halo, a.fade(0.22 + 0.34 * f.bass + 0.16 * f.beat)),
                ]
                .into_iter(),
            );
            let n = 72usize;
            let width = (std::f32::consts::TAU * inner / (n as f32 * 2.0) * 0.55).clamp(2.0, 6.0);
            for i in 0..n {
                let t = (i as f32 + 0.5) / n as f32;
                let len = 3.0 + at(f, t * 0.92) * long;
                let color = if t < 0.5 { a.mix(b, t * 2.0) } else { b.mix(d, t * 2.0 - 1.0) };
                self.brush.SetColor(&draw::col(color.fade(0.95)));
                // mirrored: the bass at the bottom, the highs at the top
                for side in [-1.0f32, 1.0] {
                    let angle = std::f32::consts::FRAC_PI_2 + side * t * std::f32::consts::PI;
                    let (sin, cos) = angle.sin_cos();
                    self.rt.DrawLine(v(cx + cos * inner, cy + sin * inner), v(cx + cos * (inner + len), cy + sin * (inner + len)), &self.brush, width, None);
                }
            }
        }
    }

    /// Layers of water, each moved by its part of the sound, and the sound itself as a thin line.
    unsafe fn waves(&mut self, c: &mut Canvas, r: Rect, f: &Frame, m: &Motion) {
        let cols = m.colors;
        unsafe {
            self.spots(
                [
                    (r.x + r.w * 0.28, r.y + r.h * 0.30, r.w * 0.45, r.h * 0.5, cols[1].fade(0.16 + 0.12 * f.level)),
                    (r.x + r.w * 0.78, r.y + r.h * 0.42, r.w * 0.40, r.h * 0.5, cols[0].fade(0.14 + 0.16 * f.bass)),
                ]
                .into_iter(),
            );
            const LAYERS: usize = 4;
            const N: usize = 48;
            for k in 0..LAYERS {
                let t = k as f32 / (LAYERS - 1) as f32;
                let base = r.y + r.h * (0.52 + 0.13 * k as f32);
                let mut pts = [(0.0f32, 0.0f32); N + 1];
                for (i, p) in pts.iter_mut().enumerate() {
                    let x = i as f32 / N as f32;
                    // each layer hears its octaves; the ends of the window hear less
                    let mirror = (x * 2.0 - 1.0).abs();
                    let s = at(f, 0.06 + (1.0 - t) * 0.46 + mirror * 0.28);
                    let swell = (x * (5.0 + t * 3.0) + m.phase * (1.5 - t * 0.5) + k as f32 * 1.7).sin() * 0.5
                        + (x * (9.0 - t * 2.0) - m.phase * (0.9 + t * 0.6) + k as f32 * 0.6).sin() * 0.3;
                    let lift = r.h * (0.03 * swell + (0.09 * swell + 0.20) * s * (0.6 + 0.8 * t));
                    *p = (r.x + x * r.w, base - lift);
                }
                if let Some(g) = smooth(c, &pts, Some(r.bottom() + 4.0)) {
                    let col = cols[(LAYERS - 1 - k) % 4].mix(Color::hex(0x05060a), 0.05 + 0.22 * t);
                    self.brush.SetColor(&draw::col(col.fade(0.52)));
                    self.rt.FillGeometry(&g, &self.brush, None);
                }
            }
            // the sound as it is
            let mut pts = [(0.0f32, 0.0f32); 65];
            for (i, p) in pts.iter_mut().enumerate() {
                let x = i as f32 / 64.0;
                let edge = (x * std::f32::consts::PI).sin();
                *p = (r.x + x * r.w, r.y + r.h * 0.40 - f.wave[(i * 4).min(255)] * r.h * 0.34 * edge);
            }
            if let Some(g) = smooth(c, &pts, None) {
                self.brush.SetColor(&draw::col(cols[2].mix(Color::hex(0xffffff), 0.4).fade(0.25 + 0.5 * f.level)));
                self.rt.DrawGeometry(&g, &self.brush, 2.0, None);
            }
        }
    }

    /// Lights that fly out from the cover, faster on each beat.
    unsafe fn particles(&mut self, r: Rect, cover: Rect, f: &Frame, m: &Motion) {
        let cols = m.colors;
        let (cx, cy) = (cover.x + cover.w * 0.5, cover.y + cover.h * 0.5);
        let far = (r.w * r.w + r.h * r.h).sqrt() * 0.62;
        unsafe {
            let halo = cover.w * (0.85 + 0.25 * f.bass + 0.15 * f.beat);
            self.spots(
                [
                    (cx, cy, halo, halo, cols[0].fade(0.20 + 0.32 * f.bass + 0.18 * f.beat)),
                    (r.x + r.w * 0.75, r.y + r.h * 0.4, r.w * 0.4, r.h * 0.55, cols[1].fade(0.10 + 0.10 * f.level)),
                ]
                .into_iter(),
            );
            self.spots((0..260).map(|i| {
                let angle = rnd(i, 1) * std::f32::consts::TAU + m.phase * 0.12 * (rnd(i, 5) - 0.5);
                let life = (rnd(i, 2) + m.flight * (0.5 + rnd(i, 3))).fract();
                let dist = cover.w * 0.30 + life.powf(1.25) * far;
                // each light hears one band
                let s = f.bands[(rnd(i, 4) * (BANDS - 1) as f32) as usize];
                let size = (3.0 + rnd(i, 6) * rnd(i, 6) * 12.0) * (1.0 + 1.6 * s + 0.9 * f.beat) * (0.6 + life * 1.6);
                let fade = (life * 8.0).min(1.0) * (1.0 - life).min(0.35) / 0.35;
                let col = cols[i % 4].mix(Color::hex(0xffffff), 0.25 * rnd(i, 7));
                (cx + angle.cos() * dist, cy + angle.sin() * dist, size, size, col.fade((0.42 + 0.58 * s) * fade))
            }));
        }
    }

    /// Curtains of light.
    unsafe fn aurora(&mut self, r: Rect, f: &Frame, m: &Motion) {
        let cols = m.colors;
        unsafe {
            self.spots([(r.x + r.w * 0.5, r.y + r.h * 0.2, r.w * 0.7, r.h * 0.6, cols[3].fade(0.12 + 0.10 * f.level))].into_iter());
            const N: usize = 26;
            for k in 0..3usize {
                let kf = k as f32;
                self.spots((0..N).map(|i| {
                    let x = i as f32 / (N - 1) as f32;
                    let s = at(f, 0.04 + 0.30 * kf + 0.26 * (x * 2.0 - 1.0).abs());
                    let y = 0.30 + 0.09 * kf + 0.08 * (x * 5.0 + m.phase * 0.55 + kf * 2.1).sin() + 0.04 * (x * 11.0 - m.phase * 0.8 + kf).sin();
                    let sway = 0.03 * (m.phase * 0.5 + kf * 1.3 + x * 3.0).sin();
                    let tall = r.h * (0.16 + 0.05 * (x * 8.0 + kf * 2.0).sin().abs() + 0.34 * s + 0.05 * f.beat);
                    let col = cols[k].mix(cols[(k + 1) % 4], x);
                    (r.x + r.w * (x + sway), r.y + r.h * y - tall * 0.25, r.w * 0.075, tall, col.fade(0.15 + 0.36 * s + 0.04 * f.beat))
                }));
            }
        }
    }
    /// A gradient along a line, kept in `slot` while its line and colors stay the same.
    unsafe fn grad(&mut self, slot: usize, from: Vector2, to: Vector2, stops: &[(f32, Color)]) -> Option<ID2D1LinearGradientBrush> {
        let mut key = vec![from.X.to_bits(), from.Y.to_bits(), to.X.to_bits(), to.Y.to_bits()];
        key.extend(stops.iter().flat_map(|(at, c)| [at.to_bits(), bits(*c)]));
        if self.grads.len() <= slot {
            self.grads.resize_with(slot + 1, || None);
        }
        if let Some((k, b)) = &self.grads[slot]
            && *k == key
        {
            return Some(b.clone());
        }
        unsafe {
            let list: Vec<D2D1_GRADIENT_STOP> = stops.iter().map(|(at, c)| D2D1_GRADIENT_STOP { position: *at, color: draw::col(*c) }).collect();
            let coll = self.rt.CreateGradientStopCollection(&list, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
            let brush = self.rt.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: from, endPoint: to }, None, &coll).ok()?;
            self.grads[slot] = Some((key, brush.clone()));
            Some(brush)
        }
    }

    /// The cover's colors as big soft clouds that drift and melt into each other; the kick breathes in them.
    unsafe fn fluid(&mut self, r: Rect, m: &Motion) {
        let (t, k) = (m.drift, m.kick);
        let cols = m.colors;
        let cloud = |i: usize| {
            let f = i as f32;
            let x = r.x + r.w * (0.5 + 0.38 * (t * 0.07 * (f + 1.3) + f * 1.7).sin());
            let y = r.y + r.h * (0.5 + 0.36 * (t * 0.06 * (f + 2.1) + f * 2.3).cos());
            let rad = r.h * (0.62 + 0.14 * (t * 0.21 + f).sin()) * (1.0 + 0.1 * k);
            (x, y, rad)
        };
        unsafe {
            // wide clouds first, then their brighter hearts over all of them
            self.spots((0..5).map(|i| {
                let (x, y, rad) = cloud(i);
                (x, y, rad * 1.4, rad * 1.4, cols[i].fade(0.6))
            }));
            self.spots((0..5).map(|i| {
                let (x, y, rad) = cloud(i);
                (x, y, rad * 0.72, rad * 0.72, cols[i].mix(Color::hex(0xffffff), 0.12).fade(0.38 + 0.14 * k))
            }));
            self.brush.SetColor(&draw::col(Color::hex(0).fade(0.16 - 0.08 * k)));
            self.rt.FillRectangle(&rf(r), &self.brush);
        }
    }

    /// Fine threads making one ribbon in the cover's colors: it waves, and opens when the music is louder.
    unsafe fn silk(&mut self, c: &Canvas, r: Rect, m: &Motion) {
        let (t, k, mid) = (m.drift, m.kick, m.mid);
        let cols = m.colors;
        // drawn on a 1280 × 720 picture, stretched to the window
        let (sx, sy) = (r.w / 1280.0, r.h / 720.0);
        unsafe {
            self.spots(
                [
                    (r.x + r.w * 0.3, r.y + r.h * 0.5, r.w * 0.4, r.h * 0.42, cols[0].fade(0.10 + 0.12 * mid)),
                    (r.x + r.w * 0.72, r.y + r.h * 0.5, r.w * 0.4, r.h * 0.42, cols[1].fade(0.08 + 0.12 * mid)),
                ]
                .into_iter(),
            );
            let stops = [(0.0, cols[2]), (0.25, cols[0]), (0.5, cols[4]), (0.75, cols[1]), (1.0, cols[3])];
            let Some(brush) = self.grad(0, v(r.x, 0.0), v(r.right(), 0.0), &stops) else { return };
            const THREADS: usize = 42;
            const STEPS: usize = 72;
            // the threads in four groups, brighter toward the middle of the ribbon: one drawing per group
            let mut groups: Vec<Vec<Vec<(f32, f32)>>> = vec![Vec::new(); 4];
            for j in 0..THREADS {
                let f = j as f32 / (THREADS - 1) as f32;
                let pts = (0..=STEPS)
                    .map(|i| {
                        let x = -20.0 + 1320.0 * i as f32 / STEPS as f32;
                        let env = 0.55 + 0.45 * (x * 0.0021 - t * 0.35).sin();
                        let a = (70.0 + 90.0 * mid + 40.0 * k) * env;
                        let y = 360.0 + a * (x * 0.0042 + t * 0.55 + f * 2.2).sin() + (f - 0.5) * (60.0 + 70.0 * mid) * (x * 0.003 - t * 0.4).cos();
                        (r.x + x * sx, r.y + y * sy)
                    })
                    .collect();
                groups[(((f * std::f32::consts::PI).sin() * 3.0).round() as usize).min(3)].push(pts);
            }
            for (g, list) in groups.iter().enumerate() {
                if let Some(shape) = lines(c, list) {
                    brush.SetOpacity(0.18 + 0.26 * g as f32 / 3.0);
                    self.rt.DrawGeometry(&shape, &brush, 1.4, None);
                }
            }
            brush.SetOpacity(1.0);
        }
    }

    /// The spectrum as three soft hills, one before the other, over their reflection.
    unsafe fn spectrum(&mut self, c: &Canvas, r: Rect, m: &Motion) {
        let cols = m.colors;
        let base = r.y + r.h * 0.72;
        let tall = r.h * 0.36;
        // each band softened with its neighbours: round hills, no teeth
        let near = |b: usize, d: isize| m.soft[(b as isize + d).clamp(0, SOFT as isize - 1) as usize];
        let pts: Vec<(f32, f32)> = (0..SOFT)
            .map(|b| {
                let s = (near(b, -2) + 2.0 * near(b, -1) + 3.0 * near(b, 0) + 2.0 * near(b, 1) + near(b, 2)) / 9.0;
                let bf = b as f32;
                let kick = if b < 9 { 0.25 * m.kick * (1.0 - bf / 9.0) } else { 0.0 };
                let v = (0.05 + s * (1.0 - bf / 90.0) + kick).min(1.1);
                (r.x + r.w * bf / (SOFT - 1) as f32, base - v * tall)
            })
            .collect();
        unsafe {
            self.spots([(r.x + r.w * 0.5, base, r.w * 0.55, tall * 0.9, cols[0].fade(0.10 + 0.18 * m.kick))].into_iter());
            for (i, (col, scale)) in [(cols[2], 1.0), (cols[0], 0.78), (cols[1], 0.55)].into_iter().enumerate() {
                let stops = [(0.0, col.fade(0.9)), (1.0, cols[(i + 3) % 5].fade(0.25))];
                if let (Some(brush), Some(g)) = (self.grad(1 + i, v(0.0, base - tall * 1.07), v(0.0, base), &stops), hill(c, &pts, base, scale)) {
                    self.rt.FillGeometry(&g, &brush, None);
                }
                // the reflection, fading away downward
                let stops = [(0.0, col.fade(0.16)), (1.0, col.fade(0.0))];
                if let (Some(brush), Some(g)) = (self.grad(8 + i, v(0.0, base), v(0.0, base + tall * scale * 0.6), &stops), hill(c, &pts, base, -scale * 0.6)) {
                    self.rt.FillGeometry(&g, &brush, None);
                }
            }
        }
    }

    /// Layers of light waves rising from the bottom, each a color of the cover, sliding at their own pace.
    unsafe fn tide(&mut self, c: &Canvas, r: Rect, m: &Motion) {
        let (t, k, mid) = (m.drift, m.kick, m.mid);
        let cols = m.colors;
        let (sx, sy) = (r.w / 1280.0, r.h / 720.0);
        unsafe {
            if let Some(sky) = self.grad(4, v(0.0, r.y), v(0.0, r.bottom()), &[(0.0, cols[2].fade(0.0)), (1.0, cols[2].fade(0.45))]) {
                self.rt.FillRectangle(&rf(r), &sky);
            }
            const N: usize = 64;
            let mut pts = [(0.0f32, 0.0f32); N + 1];
            for (l, col) in cols.iter().enumerate() {
                let lf = l as f32;
                let yb = 720.0 * (0.48 + lf * 0.1);
                let amp = (26.0 + lf * 10.0) * (0.7 + 0.5 * mid) + 30.0 * k * (1.0 - lf * 0.15);
                for (i, p) in pts.iter_mut().enumerate() {
                    let x = 1280.0 * i as f32 / N as f32;
                    let y = yb
                        + amp * (x * (0.0035 + lf * 0.0007) + t * (0.35 + lf * 0.12) + lf * 1.9).sin()
                        + amp * 0.4 * (x * 0.009 - t * (0.5 + lf * 0.1)).sin();
                    *p = (r.x + x * sx, r.y + y * sy);
                }
                let stops = [(0.0, col.fade(0.55)), (1.0, col.fade(0.05))];
                if let (Some(brush), Some(g)) =
                    (self.grad(5 + l, v(0.0, r.y + (yb - 70.0) * sy), v(0.0, r.bottom()), &stops), smooth(c, &pts, Some(r.bottom() + 4.0)))
                {
                    self.rt.FillGeometry(&g, &brush, None);
                }
            }
        }
    }
}

fn rf(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: r.x, top: r.y, right: r.right(), bottom: r.bottom() }
}

/// Open lines through points, all in one shape (drawn at once).
fn lines(c: &Canvas, list: &[Vec<(f32, f32)>]) -> Option<ID2D1PathGeometry> {
    if list.is_empty() {
        return None;
    }
    unsafe {
        let g = c.gfx.d2d.CreatePathGeometry().ok()?;
        let s = g.Open().ok()?;
        for p in list {
            s.BeginFigure(v(p[0].0, p[0].1), D2D1_FIGURE_BEGIN_HOLLOW);
            let rest: Vec<Vector2> = p[1..].iter().map(|q| v(q.0, q.1)).collect();
            s.AddLines(&rest);
            s.EndFigure(D2D1_FIGURE_END_OPEN);
        }
        s.Close().ok()?;
        Some(g)
    }
}

/// A hill through the points, from `base` (`scale` < 0: upside down, below it), its top rounded.
fn hill(c: &Canvas, p: &[(f32, f32)], base: f32, scale: f32) -> Option<ID2D1PathGeometry> {
    let y = |py: f32| base + (py - base) * scale;
    unsafe {
        let g = c.gfx.d2d.CreatePathGeometry().ok()?;
        let s = g.Open().ok()?;
        s.BeginFigure(v(p[0].0, base), D2D1_FIGURE_BEGIN_FILLED);
        s.AddLine(v(p[0].0, y(p[0].1)));
        for i in 1..p.len() {
            let (a, b) = (p[i - 1], p[i]);
            s.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: v(a.0, y(a.1)), point2: v((a.0 + b.0) / 2.0, (y(a.1) + y(b.1)) / 2.0) });
        }
        let last = p[p.len() - 1];
        s.AddLine(v(last.0, y(last.1)));
        s.AddLine(v(last.0, base));
        s.EndFigure(D2D1_FIGURE_END_CLOSED);
        s.Close().ok()?;
        Some(g)
    }
}

/// A soft line through points; closed down to `floor` to be filled.
fn smooth(c: &Canvas, p: &[(f32, f32)], floor: Option<f32>) -> Option<ID2D1PathGeometry> {
    unsafe {
        let g = c.gfx.d2d.CreatePathGeometry().ok()?;
        let s = g.Open().ok()?;
        s.BeginFigure(v(p[0].0, p[0].1), if floor.is_some() { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
        for i in 0..p.len() - 1 {
            let before = p[i.saturating_sub(1)];
            let after = p[(i + 2).min(p.len() - 1)];
            let (a, b) = (p[i], p[i + 1]);
            s.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: v(a.0 + (b.0 - before.0) / 6.0, a.1 + (b.1 - before.1) / 6.0),
                point2: v(b.0 - (after.0 - a.0) / 6.0, b.1 - (after.1 - a.1) / 6.0),
                point3: v(b.0, b.1),
            });
        }
        if let Some(y) = floor {
            s.AddLine(v(p[p.len() - 1].0, y));
            s.AddLine(v(p[0].0, y));
        }
        s.EndFigure(if floor.is_some() { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
        s.Close().ok()?;
        Some(g)
    }
}

/// The whole window, darker where words are read.
pub fn veil(c: &mut Canvas, r: Rect, side: f32, all: f32, right: f32) {
    c.fill(r, Color::hex(0).fade(all));
    if side > 1.0 && right > 0.0 {
        let soft = 240.0;
        let x = r.right() - side - soft * 0.7;
        draw::gradient_h(c, rect(x, r.y, soft, r.h), Color::hex(0).fade(0.0), Color::hex(0).fade(right));
        c.fill(rect(x + soft, r.y, r.right() - x - soft, r.h), Color::hex(0).fade(right));
    }
}
