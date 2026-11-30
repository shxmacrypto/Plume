//! The backgrounds that follow the music: bars, a circle around the cover, waves, particles, an aurora. Drawn with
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
            D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_OPACITY_MASK_CONTENT_GRAPHICS, D2D1_ROUNDED_RECT, ID2D1Bitmap, ID2D1LinearGradientBrush,
            ID2D1PathGeometry, ID2D1RenderTarget, ID2D1SolidColorBrush,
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
}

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
    pub colors: [Color; 4],
}

impl Motion {
    pub fn new(accent: Color) -> Motion {
        Motion { last: Instant::now(), phase: 0.0, energy: 0.0, flight: 0.0, colors: [accent; 4] }
    }

    pub fn advance(&mut self, f: &Frame, colors: [Color; 4]) {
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

    /// The four colors of the song's cover, made bright.
    pub fn cover_colors(&self) -> [Color; 4] {
        let pal = self
            .current()
            .and_then(art::source)
            .and_then(|s| self.palette_of(&s))
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| vec![super::accent_named("rose", true), Color::hex(0x8b5cf6), Color::hex(0x3b82f6)]);
        let mut out = [pal[0]; 4];
        for (i, o) in out.iter_mut().enumerate() {
            *o = art::vivid(pal[i % pal.len()]);
        }
        // a cover of one color: its neighbours
        if pal.len() == 1 {
            out[1] = out[0].mix(Color::hex(0x8b5cf6), 0.5);
            out[2] = out[0].mix(Color::hex(0xffffff), 0.35);
            out[3] = out[0].mix(Color::hex(0x3b82f6), 0.4);
        }
        out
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
            rt.CreateBitmap(D2D_SIZE_U { width: DOT as u32, height: DOT as u32 }, Some(px.as_ptr() as *const _), DOT as u32, &props)
                .and_then(|dot| Ok(Res { dot, brush: rt.CreateSolidColorBrush(&draw::col(Color::hex(0)), None)?, rt: rt.clone(), bars: None }))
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
        let colors = self.cover_colors();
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
        let [a, b, d, _] = m.colors;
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
        let [a, b, d, _] = m.colors;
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
