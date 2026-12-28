//! The compositor: draws the document at any scale, or only a part of it, layer by layer — the same code for the
//! screen (at the zoom shown) and for export (at the size asked).

use super::{
    adjust::{Prepared, vignette},
    blend,
    doc::{Doc, Kind, Layer, TextL},
    img::{Buf, IRect, Img, P4, blur, blur_reach, par_rows},
    shape,
    textfx::{self, Glyphs},
};
use std::{
    cell::RefCell,
    collections::HashMap,
    hash::{Hash, Hasher},
    sync::{Arc, Weak},
};

/// The largest side of the bitmap a text is drawn into at once (Direct2D on WIC).
pub const MAX_GLYPHS: u32 = 16_384;
/// The pixels of one band of an export (at least one row): a few times 16 bytes each while it is drawn.
const BAND_PX: usize = 4 << 20;
/// The drawn texts kept (bytes, 16 a pixel): enough for all the texts of a large export, which asks for them at every
/// band.
const TEXT_BYTES: usize = 512 << 20;

/// Draws text as coverage: `width` (pixels) is where lines wrap; the letters are `t.size * scale` pixels.
pub trait TextRaster {
    fn glyphs(&self, t: &TextL, width: f32, scale: f32, pad: u32) -> Option<Glyphs>;
    /// Height (document pixels) of the text wrapped in `width` document pixels.
    fn measure(&self, t: &TextL, width: f32) -> f32;
}

/// A raster in a layer's own box: pixel (i, j) covers box point ((i + .5) / ppu + ou, (j + .5) / ppu + ov).
pub struct Local {
    pub w: u32,
    pub h: u32,
    pub px: Vec<P4>,
    pub ou: f32,
    pub ov: f32,
    pub ppu: f32,
}

impl Local {
    #[inline]
    fn sample(&self, u: f32, v: f32) -> P4 {
        let x = (u - self.ou) * self.ppu - 0.5;
        let y = (v - self.ov) * self.ppu - 0.5;
        let (x0, y0) = (x.floor(), y.floor());
        let (tx, ty) = (x - x0, y - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let (w, h) = (self.w as i64, self.h as i64);
        let at = |x: i64, y: i64| if x < 0 || y < 0 || x >= w || y >= h { [0.0; 4] } else { self.px[(y * w + x) as usize] };
        let (a, b, c, d) = (at(x0, y0), at(x0 + 1, y0), at(x0, y0 + 1), at(x0 + 1, y0 + 1));
        let mut o = [0.0; 4];
        for k in 0..4 {
            let top = a[k] + (b[k] - a[k]) * tx;
            let bot = c[k] + (d[k] - c[k]) * tx;
            o[k] = top + (bot - top) * ty;
        }
        o
    }
}

/// The softening that sharpening takes away, at `s` output pixels per document pixel.
fn sharpen_radius(s: f32) -> f32 {
    (1.6 * s).clamp(0.8, 3.0)
}

/// How far (output pixels) a layer's own blur and sharpening carry its pixels.
fn own_spread(l: &Layer, s: f32) -> i32 {
    let blur_px = if l.adj.blur > 0.0 { blur_reach(l.adj.blur * 40.0 * s) } else { 0 };
    let sharp = if l.adj.sharpen > 0.0 { blur_reach(sharpen_radius(s)) } else { 0 };
    blur_px + sharp
}

/// How far (output pixels) a layer's drawing reaches past its bounds: its own blur and sharpening, and in a group,
/// its layers' as well.
fn spread(l: &Layer, s: f32) -> i32 {
    own_spread(l, s) + l.children().iter().filter(|c| c.visible).map(|c| spread(c, s)).max().unwrap_or(0)
}

/// Text that draws nothing (tests of other parts, and a fallback).
pub struct NoText;
impl TextRaster for NoText {
    fn glyphs(&self, _t: &TextL, _w: f32, _s: f32, _p: u32) -> Option<Glyphs> {
        None
    }
    fn measure(&self, t: &TextL, _w: f32) -> f32 {
        t.size * t.line * t.text.lines().count().max(1) as f32
    }
}

type Mips = (Weak<Img>, Vec<Arc<Img>>);

/// The texts drawn, kept for the next picture of the window or the next band of an export. A text drawn large weighs
/// a thousand times one drawn small, so they are limited by what they weigh, not by their number.
struct Texts {
    /// By [`text_key`]: when it was last asked for, and the raster.
    drawn: HashMap<u64, (u64, Arc<Local>)>,
    asked: u64,
    /// `asked` when the picture being drawn was begun.
    picture: u64,
    /// The most kept, in bytes.
    max: usize,
}

impl Texts {
    fn get(&mut self, key: u64) -> Option<Arc<Local>> {
        self.asked += 1;
        let (at, l) = self.drawn.get_mut(&key)?;
        *at = self.asked;
        Some(l.clone())
    }
    fn bytes(&self) -> usize {
        self.drawn.values().map(|(_, l)| l.px.len() * size_of::<P4>()).sum()
    }
    /// Another picture (or band) is begun.
    fn begin(&mut self) {
        self.picture = self.asked;
    }
    /// Lets go of the texts asked for the longest ago until one of `more` bytes fits (it is kept whatever its size).
    /// Two large texts of one picture both stay, up to three times the limit: else each would drive the other out,
    /// and both be drawn again at every move of the view.
    fn room(&mut self, more: usize) {
        let mut bytes = self.bytes();
        while bytes + more > self.max
            && let Some((&key, &(at, _))) = self.drawn.iter().min_by_key(|(_, (at, _))| *at)
            && (at <= self.picture || bytes + more > 3 * self.max)
        {
            bytes -= self.drawn.remove(&key).map_or(0, |(_, l)| l.px.len() * size_of::<P4>());
        }
    }
    fn keep(&mut self, key: u64, l: Arc<Local>) {
        self.asked += 1;
        self.drawn.insert(key, (self.asked, l));
    }
}

pub struct Renderer {
    pub text: Box<dyn TextRaster>,
    mips: RefCell<HashMap<usize, Mips>>,
    texts: RefCell<Texts>,
}

fn text_key(t: &TextL, w: f32, s: f32) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_string(t).unwrap_or_default().hash(&mut h);
    w.to_bits().hash(&mut h);
    s.to_bits().hash(&mut h);
    h.finish()
}

impl Renderer {
    pub fn new(text: Box<dyn TextRaster>) -> Renderer {
        Renderer { text, mips: RefCell::new(HashMap::new()), texts: RefCell::new(Texts { drawn: HashMap::new(), asked: 0, picture: 0, max: TEXT_BYTES }) }
    }

    /// Another document, or none: what was kept to draw the last one goes.
    pub fn forget(&self) {
        self.mips.borrow_mut().clear();
        self.texts.borrow_mut().drawn.clear();
    }

    /// Smaller copies of a picture (each half the last), made when first needed.
    fn level(&self, img: &Arc<Img>, k: usize) -> Arc<Img> {
        if k == 0 {
            return img.clone();
        }
        let key = Arc::as_ptr(img) as usize;
        let mut mips = self.mips.borrow_mut();
        let fresh = mips.get(&key).is_none_or(|(w, _)| !w.upgrade().is_some_and(|a| Arc::ptr_eq(&a, img)));
        if fresh {
            // pictures no longer used are let go
            mips.retain(|_, (w, _)| w.strong_count() > 0);
            mips.insert(key, (Arc::downgrade(img), vec![]));
        }
        let levels = &mut mips.get_mut(&key).unwrap().1;
        while levels.len() < k {
            let next = levels.last().map_or_else(|| img.half(), |l| l.half());
            levels.push(Arc::new(next));
        }
        mips.get(&key).unwrap().1[k - 1].clone()
    }

    /// Takes the smaller copies of a picture about to be painted on, to be given back to [`Renderer::painted`]. It is
    /// changed in place only if nothing here points to it any more: `Arc::make_mut` would move it.
    pub fn lend(&self, img: &Arc<Img>) -> Vec<Arc<Img>> {
        let key = Arc::as_ptr(img) as usize;
        let kept = self.mips.borrow_mut().remove(&key);
        kept.filter(|(w, _)| w.upgrade().is_some_and(|a| Arc::ptr_eq(&a, img))).map_or(vec![], |(_, levels)| levels)
    }

    /// A picture was painted on: its smaller copies (of the picture before, from [`Renderer::lend`]) are brought up
    /// to date over the changed area (x0, y0, x1, y1 in its pixels).
    pub fn painted(&self, img: &Arc<Img>, mut levels: Vec<Arc<Img>>, area: Option<(u32, u32, u32, u32)>) {
        if levels.is_empty() {
            return;
        }
        if let Some(area) = area {
            Self::refresh(img, &mut levels, area);
        }
        let mut mips = self.mips.borrow_mut();
        mips.retain(|_, (w, _)| w.strong_count() > 0);
        mips.insert(Arc::as_ptr(img) as usize, (Arc::downgrade(img), levels));
    }

    fn refresh(img: &Arc<Img>, levels: &mut [Arc<Img>], area: (u32, u32, u32, u32)) {
        let (mut x0, mut y0, mut x1, mut y1) = area;
        let mut prev: Arc<Img> = img.clone();
        for lvl in levels.iter_mut() {
            x0 /= 2;
            y0 /= 2;
            x1 = x1.div_ceil(2) + 1;
            y1 = y1.div_ceil(2) + 1;
            let dst = Arc::make_mut(lvl);
            for y in y0..y1.min(dst.h) {
                for x in x0..x1.min(dst.w) {
                    let mut acc = [0.0f32; 4];
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let p = prev.p4((x * 2 + dx).min(prev.w - 1), (y * 2 + dy).min(prev.h - 1));
                        for k in 0..4 {
                            acc[k] += p[k] * 0.25;
                        }
                    }
                    dst.set(x, y, super::img::unpremul8(acc));
                }
            }
            prev = lvl.clone();
        }
    }

    fn text_local(&self, t: &TextL, w: f32, s: f32) -> Option<Arc<Local>> {
        let mut s = s;
        let mut key = text_key(t, w, s);
        if let Some(l) = self.texts.borrow_mut().get(key) {
            return Some(l);
        }
        // a text bigger than one bitmap of letters is drawn smaller and stretched: whole, a little softer (any size
        // that fits is drawn as it is)
        let longest = w.max(self.text.measure(t, w)) + 2.0 * t.reach();
        let most = (MAX_GLYPHS as f32 * 0.9 - 8.0) / longest;
        if s > most {
            // (whatever the zoom past that, one and the same raster)
            s = most;
            key = text_key(t, w, s);
            if let Some(l) = self.texts.borrow_mut().get(key) {
                return Some(l);
            }
        }
        let mut k = 1.0;
        let mut tries = 0;
        let (g, s) = loop {
            let sk = s * k;
            let pad = (t.reach() * sk).ceil() as u32 + 2;
            match self.text.glyphs(t, w * sk, sk, pad) {
                Some(g) => break (g, sk),
                None if tries < 4 && !t.text.trim().is_empty() => {
                    tries += 1;
                    k /= 2.0;
                }
                None => return None,
            }
        };
        self.texts.borrow_mut().room(g.w as usize * g.h as usize * size_of::<P4>());
        let px = textfx::compose(t, &g, s);
        let local = Arc::new(Local { w: g.w, h: g.h, px, ou: -(g.pad as f32) / s, ov: -(g.pad as f32) / s, ppu: s });
        self.texts.borrow_mut().keep(key, local.clone());
        Some(local)
    }

    /// Height of a text in a box `width` wide (document pixels).
    pub fn measure(&self, t: &TextL, width: f32) -> f32 {
        self.text.measure(t, width)
    }

    /// The document at `scale` (output pixels per document pixel), the part `region` of the output.
    pub fn render(&self, doc: &Doc, scale: f32, region: IRect) -> Buf {
        self.texts.borrow_mut().begin();
        let mut out = Buf::new(region);
        for l in &doc.layers {
            self.layer(l, scale, &mut out);
        }
        out
    }

    /// The size of the document drawn at `scale`.
    pub fn size(doc: &Doc, scale: f32) -> (u32, u32) {
        (((doc.w as f32 * scale).round() as u32).max(1), ((doc.h as f32 * scale).round() as u32).max(1))
    }

    /// The whole document at `scale`, straight RGBA. Drawn in bands of rows, so that it never holds the whole
    /// picture in floating point (16 bytes a pixel per buffer).
    #[cfg(test)]
    pub fn image(&self, doc: &Doc, scale: f32) -> Img {
        self.image_in_bands(doc, scale, BAND_PX)
    }

    /// [`Renderer::image`], `band_px` pixels at most a band (at least one row).
    #[cfg(test)]
    fn image_in_bands(&self, doc: &Doc, scale: f32, band_px: usize) -> Img {
        let (w, h) = Self::size(doc, scale);
        let mut img = Img::new(w, h);
        let mut at = 0;
        for part in self.bands_of(doc, scale, band_px) {
            img.data[at..at + part.data.len()].copy_from_slice(&part.data);
            at += part.data.len();
        }
        img
    }

    /// The whole document at `scale` (its [`Renderer::size`]) in bands of rows, top first, straight RGBA, each band
    /// drawn when it is asked for: an export hands them to the encoder one after the other and never holds the
    /// whole picture.
    pub fn bands<'a>(&'a self, doc: &'a Doc, scale: f32) -> impl Iterator<Item = Img> + 'a {
        self.bands_of(doc, scale, BAND_PX)
    }

    /// [`Renderer::bands`], `band_px` pixels at most a band (at least one row).
    fn bands_of<'a>(&'a self, doc: &'a Doc, scale: f32, band_px: usize) -> impl Iterator<Item = Img> + 'a {
        let (w, h) = Self::size(doc, scale);
        let rows = (band_px / w as usize).clamp(1, h as usize) as u32;
        (0..h).step_by(rows as usize).map(move |y| self.render(doc, scale, IRect::new(0, y as i32, w as i32, rows.min(h - y) as i32)).to_img())
    }

    /// One layer drawn alone (thumbnails, previews of looks).
    pub fn layer_alone(&self, l: &Layer, scale: f32, region: IRect) -> Buf {
        let mut out = Buf::new(region);
        self.layer(l, scale, &mut out);
        out
    }

    fn layer(&self, l: &Layer, s: f32, out: &mut Buf) {
        if !l.visible || l.opacity <= 0.0 {
            return;
        }
        let Some(b) = l.bounds() else { return };
        let blur_px = l.adj.blur * 40.0 * s;
        // what the layer draws reaches past its bounds by its blur (a group: and its layers'); the part drawn takes
        // the pixels its own blur and sharpening read from around it
        let own = own_spread(l, s);
        let bb = IRect::covering(b.0 * s, b.1 * s, b.2 * s, b.3 * s).grow(spread(l, s));
        let area = bb.intersect(&out.r.grow(own));
        if area.is_empty() || bb.intersect(&out.r).is_empty() {
            return;
        }
        let mut buf = Buf::new(area);
        match &l.kind {
            Kind::Group(ch) => {
                for c in ch {
                    self.layer(c, s, &mut buf);
                }
            }
            _ => self.content(l, s, &mut buf),
        }
        let (w, h) = (area.w as usize, area.h as usize);
        if l.adj.blur > 0.0 {
            blur(&mut buf.px, w, h, blur_px);
        }
        if l.adj.sharpen > 0.0 {
            let mut soft = buf.px.clone();
            blur(&mut soft, w, h, sharpen_radius(s));
            let k = l.adj.sharpen * 1.8;
            for (p, q) in buf.px.iter_mut().zip(&soft) {
                for c in 0..3 {
                    p[c] = (p[c] + (p[c] - q[c]) * k).clamp(0.0, p[3].max(0.0));
                }
            }
        }
        // tone, colour, vignette, mask, then onto what is below
        let prep = Prepared::new(&l.adj);
        let frame = l.frame();
        let inv = frame.to_doc().invert();
        let mask = l.mask.as_ref().filter(|m| m.on && !l.is_group()).map(|m| m.px.clone());
        let vig = l.adj.vignette;
        let (fw, fh) = (frame.w.max(1e-3), frame.h.max(1e-3));
        let part = area.intersect(&out.r);
        let (ox, ow) = (out.r.x, out.r.w as usize);
        let blend = l.blend;
        let opacity = l.opacity;
        let rows = &mut out.px[((part.y - out.r.y) as usize * ow)..((part.bottom() - out.r.y) as usize * ow)];
        par_rows(rows, ow, |first, chunk| {
            for (ri, row) in chunk.chunks_exact_mut(ow).enumerate() {
                let y = part.y + (first + ri) as i32;
                let src_row = (y - area.y) as usize * w;
                for x in part.x..part.right() {
                    let mut p = buf.px[src_row + (x - area.x) as usize];
                    if p[3] <= 0.0 {
                        continue;
                    }
                    let need_uv = vig != 0.0 || mask.is_some();
                    let (u, v) = if need_uv { inv.apply((x as f32 + 0.5) / s, (y as f32 + 0.5) / s) } else { (0.0, 0.0) };
                    if prep.pointwise() || vig != 0.0 {
                        let a = p[3];
                        let mut c = [p[0] / a, p[1] / a, p[2] / a];
                        if prep.pointwise() {
                            c = prep.apply(c);
                        }
                        if vig != 0.0 {
                            let k = vignette(vig, u / fw, v / fh);
                            for ch in &mut c {
                                *ch = if vig > 0.0 { *ch * (1.0 - k) } else { *ch + (1.0 - *ch) * k };
                            }
                        }
                        p = [c[0] * a, c[1] * a, c[2] * a, a];
                    }
                    if let Some(m) = &mask {
                        let k = m.sample_edge(u / fw * m.w as f32, v / fh * m.h as f32);
                        p = [p[0] * k, p[1] * k, p[2] * k, p[3] * k];
                    }
                    let o = &mut row[(x - ox) as usize];
                    *o = blend::over(blend, *o, p, opacity);
                }
            }
        });
    }

    /// The layer's own pixels into `buf` (normal mode, full opacity).
    fn content(&self, l: &Layer, s: f32, buf: &mut Buf) {
        let inv = l.xf.to_doc().invert();
        let (bw, area) = (buf.r.w as usize, buf.r);
        match &l.kind {
            Kind::Image(im) => {
                let img = &im.px;
                if img.w == 0 || img.h == 0 || l.xf.w <= 0.0 || l.xf.h <= 0.0 {
                    return;
                }
                // a smaller copy when the picture is drawn much smaller than it is
                let ratio = (img.w as f32 / (l.xf.w * s)).min(img.h as f32 / (l.xf.h * s));
                let mut k = 0usize;
                let mut r = ratio;
                while r >= 2.0 && k < 12 {
                    r /= 2.0;
                    k += 1;
                }
                let lvl = self.level(img, k);
                let (kx, ky) = (lvl.w as f32 / l.xf.w, lvl.h as f32 / l.xf.h);
                let (lw, lh) = (l.xf.w, l.xf.h);
                par_rows(&mut buf.px, bw, |first, chunk| {
                    for (ri, row) in chunk.chunks_exact_mut(bw).enumerate() {
                        let y = area.y + (first + ri) as i32;
                        for (xi, o) in row.iter_mut().enumerate() {
                            let x = area.x + xi as i32;
                            let (u, v) = inv.apply((x as f32 + 0.5) / s, (y as f32 + 0.5) / s);
                            if u < -1.0 || v < -1.0 || u > lw + 1.0 || v > lh + 1.0 {
                                continue;
                            }
                            // the colour at the edge goes up to the edge, and the edge is as wide as a pixel drawn: a
                            // photo drawn larger than it is has no see-through border
                            // (a picture 1 pixel wide has both ends in its middle, and rounding may cross them: no `clamp`)
                            let (iu, iv) = (u.min(lw - 0.5 / kx).max(0.5 / kx), v.min(lh - 0.5 / ky).max(0.5 / ky));
                            let cover = (u.min(lw - u) * s + 0.5).clamp(0.0, 1.0) * (v.min(lh - v) * s + 0.5).clamp(0.0, 1.0);
                            *o = lvl.sample(iu * kx, iv * ky).map(|c| c * cover);
                        }
                    }
                });
            }
            Kind::Shape(sh) => {
                let (w, h) = (l.xf.w, l.xf.h);
                let aa = 1.0 / s;
                let pad = l.pad();
                par_rows(&mut buf.px, bw, |first, chunk| {
                    for (ri, row) in chunk.chunks_exact_mut(bw).enumerate() {
                        let y = area.y + (first + ri) as i32;
                        for (xi, o) in row.iter_mut().enumerate() {
                            let x = area.x + xi as i32;
                            let (u, v) = inv.apply((x as f32 + 0.5) / s, (y as f32 + 0.5) / s);
                            if u < -pad || v < -pad || u > w + pad || v > h + pad {
                                continue;
                            }
                            *o = shape::shade(sh, w, h, u, v, aa);
                        }
                    }
                });
            }
            Kind::Text(t) => {
                let Some(local) = self.text_local(t, l.xf.w, s) else { return };
                par_rows(&mut buf.px, bw, |first, chunk| {
                    for (ri, row) in chunk.chunks_exact_mut(bw).enumerate() {
                        let y = area.y + (first + ri) as i32;
                        for (xi, o) in row.iter_mut().enumerate() {
                            let x = area.x + xi as i32;
                            let (u, v) = inv.apply((x as f32 + 0.5) / s, (y as f32 + 0.5) / s);
                            *o = local.sample(u, v);
                        }
                    }
                });
            }
            Kind::Group(_) => {}
        }
    }

    /// The colour of the document at a point (eyedropper), straight RGBA.
    pub fn pick(&self, doc: &Doc, x: f32, y: f32) -> [u8; 4] {
        let b = self.render(doc, 1.0, IRect::new(x.floor() as i32, y.floor() as i32, 1, 1));
        super::img::unpremul8(b.px[0])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::doc::{Adjust, Blend, ImageL, Mask, Paint, Rgba, ShapeKind, ShapeL, Xf};
    use crate::engine::img::Gray;

    fn r() -> Renderer {
        Renderer::new(Box::new(NoText))
    }
    fn rect_layer(id: u64, x: f32, y: f32, w: f32, h: f32, c: Rgba) -> Layer {
        let sh = ShapeL { kind: ShapeKind::Rect, fill: Some(Paint::Solid(c)), stroke: None, stroke_w: 0.0, radius: 0.0 };
        Layer::new(id, "r", Xf::new(x + w / 2.0, y + h / 2.0, w, h), Kind::Shape(sh))
    }
    fn image_layer(id: u64, img: Img, x: f32, y: f32, w: f32, h: f32) -> Layer {
        Layer::new(id, "i", Xf::new(x + w / 2.0, y + h / 2.0, w, h), Kind::Image(ImageL { px: Arc::new(img), key: 0 }))
    }

    /// A photo that fills the canvas, exported larger, is opaque up to its last pixel (its edge used to fade over a
    /// pixel and more: a white line around a JPEG).
    #[test]
    fn an_enlarged_photo_has_no_see_through_border() {
        let mut d = Doc::new(20, 10);
        d.layers.push(image_layer(1, Img::filled(20, 10, [90, 140, 200, 255]), 0.0, 0.0, 20.0, 10.0));
        for s in [1.0, 2.0, 3.7, 0.5] {
            let img = r().image(&d, s);
            for (x, y) in [(0, 0), (img.w - 1, 0), (0, img.h - 1), (img.w - 1, img.h - 1), (img.w / 2, 0)] {
                // (3.7 times: the last column is only partly covered)
                if s != 3.7 || (x == 0 && y == 0) {
                    assert_eq!(img.get(x, y), [90, 140, 200, 255], "x{s} at {x},{y}");
                }
            }
        }
    }

    #[test]
    fn layer_stack_order_and_opacity() {
        let mut d = Doc::new(100, 100);
        d.layers.push(rect_layer(1, 0.0, 0.0, 100.0, 100.0, Rgba::hex(0x0000ff)));
        d.layers.push(rect_layer(2, 25.0, 25.0, 50.0, 50.0, Rgba::hex(0xff0000)));
        let img = r().image(&d, 1.0);
        assert_eq!(img.get(50, 50), [255, 0, 0, 255]);
        assert_eq!(img.get(5, 5), [0, 0, 255, 255]);
        d.layers[1].opacity = 0.5;
        let p = r().image(&d, 1.0).get(50, 50);
        assert!((p[0] as i32 - 128).abs() <= 1 && (p[2] as i32 - 127).abs() <= 1);
        d.layers[1].visible = false;
        assert_eq!(r().image(&d, 1.0).get(50, 50), [0, 0, 255, 255]);
        // half size: half as many pixels, same picture
        d.layers[1].visible = true;
        d.layers[1].opacity = 1.0;
        let half = r().image(&d, 0.5);
        assert_eq!((half.w, half.h), (50, 50));
        assert_eq!(half.get(25, 25), [255, 0, 0, 255]);
    }

    #[test]
    fn blend_mode_and_group() {
        let mut d = Doc::new(10, 10);
        d.layers.push(rect_layer(1, 0.0, 0.0, 10.0, 10.0, Rgba([128, 128, 128, 255])));
        let mut top = rect_layer(2, 0.0, 0.0, 10.0, 10.0, Rgba([128, 128, 128, 255]));
        top.blend = Blend::Multiply;
        d.layers.push(top.clone());
        let p = r().image(&d, 1.0).get(5, 5);
        assert!((p[0] as i32 - 64).abs() <= 1, "{p:?}");
        // in a group, the group's own mode counts: normal inside an isolated group
        d.layers.pop();
        let g = Layer::new(3, "g", Xf::new(0.0, 0.0, 0.0, 0.0), Kind::Group(vec![top]));
        d.layers.push(g);
        assert!((r().image(&d, 1.0).get(5, 5)[0] as i32 - 128).abs() <= 1);
        if let Some(l) = d.find_mut(3) {
            l.blend = Blend::Screen;
        }
        assert!(r().image(&d, 1.0).get(5, 5)[0] > 180);
    }

    #[test]
    fn images_turned_and_masked() {
        let mut img = Img::filled(20, 10, [0, 255, 0, 255]);
        for y in 0..10 {
            for x in 0..10 {
                img.set(x, y, [255, 0, 0, 255]);
            }
        }
        let mut d = Doc::new(40, 40);
        d.layers.push(image_layer(1, img, 10.0, 15.0, 20.0, 10.0));
        let out = r().image(&d, 1.0);
        assert_eq!(out.get(12, 20), [255, 0, 0, 255]);
        assert_eq!(out.get(27, 20), [0, 255, 0, 255]);
        assert_eq!(out.get(5, 5)[3], 0);
        // half a turn: red goes right
        d.layers[0].xf.rot = 180.0;
        let out = r().image(&d, 1.0);
        assert_eq!(out.get(27, 20), [255, 0, 0, 255]);
        // mirrored back
        d.layers[0].xf.flip_x = true;
        d.layers[0].xf.flip_y = true;
        assert_eq!(r().image(&d, 1.0).get(12, 20), [255, 0, 0, 255]);
        // a mask hiding the right half
        let mut m = Gray::new(2, 1, 255);
        m.set(1, 0, 0);
        d.layers[0].mask = Some(Mask { px: Arc::new(m), key: 0, on: true });
        let out = r().image(&d, 1.0);
        assert_eq!(out.get(12, 20)[3], 255);
        assert_eq!(out.get(28, 20)[3], 0);
        // big picture drawn small uses a smaller copy, same colours
        let big = Img::filled(400, 400, [10, 200, 30, 255]);
        let mut d2 = Doc::new(10, 10);
        d2.layers.push(image_layer(1, big, 0.0, 0.0, 10.0, 10.0));
        assert_eq!(r().image(&d2, 1.0).get(5, 5), [10, 200, 30, 255]);
    }

    fn same(a: &Buf, b: &Buf, r: IRect, what: &str) {
        for y in r.y..r.bottom() {
            for x in r.x..r.right() {
                let (p, q) = (a.at(x, y), b.at(x, y));
                assert!(p.iter().zip(q).all(|(u, v)| (u - v).abs() < 1e-3), "{what}: {x},{y} {p:?} {q:?}");
            }
        }
    }

    /// A4: a part drawn alone (the screen at a zoom, an export drawn in bands) has the pixels of the whole, also
    /// where a sharpened picture is drawn bigger than its pixels.
    #[test]
    fn parts_match_the_whole_when_sharpened() {
        let mut img = Img::new(40, 40);
        let mut seed = 3u32;
        for y in 0..40 {
            for x in 0..40 {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                img.set(x, y, [(seed >> 16) as u8, (seed >> 8) as u8, (x * 6) as u8, 255]);
            }
        }
        let mut d = Doc::new(40, 40);
        let mut l = image_layer(1, img, 0.0, 0.0, 40.0, 40.0);
        l.adj = Adjust { sharpen: 1.0, ..Adjust::default() };
        d.layers.push(l);
        for s in [1.0, 2.0, 3.0] {
            let n = (40.0 * s) as i32;
            let whole = r().render(&d, s, IRect::new(0, 0, n, n));
            let band = IRect::new(0, n / 3, n, n / 4);
            same(&whole, &r().render(&d, s, band), band, &format!("sharpen at {s}x"));
        }
    }

    /// A4: a blurred layer inside a group keeps its soft edge (the group used to cut it at the layer's box).
    #[test]
    fn blur_inside_a_group_is_not_cut() {
        let mut sq = rect_layer(1, 20.0, 20.0, 20.0, 20.0, Rgba::WHITE);
        sq.adj = Adjust { blur: 0.1, ..Adjust::default() };
        let mut alone = Doc::new(60, 60);
        alone.layers.push(sq.clone());
        let mut grouped = Doc::new(60, 60);
        grouped.layers.push(Layer::new(2, "g", Xf::new(0.0, 0.0, 0.0, 0.0), Kind::Group(vec![sq])));
        let all = IRect::new(0, 0, 60, 60);
        let (a, g) = (r().render(&alone, 1.0, all), r().render(&grouped, 1.0, all));
        assert!(a.at(16, 30)[3] > 0.05, "the halo reaches past the box: {:?}", a.at(16, 30));
        same(&a, &g, all, "grouped");
        // and drawn in parts, too
        let part = IRect::new(10, 25, 12, 10);
        same(&g, &r().render(&grouped, 1.0, part), part, "grouped part");
    }

    /// A3: an export drawn in bands of rows is the picture drawn whole (blur, sharpening, vignette, a group).
    #[test]
    fn an_export_in_bands_is_the_whole_picture() {
        let mut img = Img::new(30, 30);
        for y in 0..30 {
            for x in 0..30 {
                img.set(x, y, [(x * 8) as u8, (y * 8) as u8, ((x ^ y) * 9) as u8, 255]);
            }
        }
        let mut d = Doc::new(60, 45);
        d.layers.push(rect_layer(1, 0.0, 0.0, 60.0, 45.0, Rgba::WHITE));
        let mut pic = image_layer(2, img, 5.0, 4.0, 30.0, 30.0);
        pic.adj = Adjust { sharpen: 0.8, vignette: 0.6, ..Adjust::default() };
        d.layers.push(pic);
        let mut soft = rect_layer(3, 30.0, 20.0, 20.0, 15.0, Rgba::BLACK);
        soft.adj = Adjust { blur: 0.08, ..Adjust::default() };
        d.layers.push(Layer::new(4, "g", Xf::new(0.0, 0.0, 0.0, 0.0), Kind::Group(vec![soft])));
        // (bands of one row at 1x only: at 2.5x they take a minute in a debug build)
        for (s, bands) in [(1.0, [1, 7 * 60, 1 << 30]), (2.5, [3 * 150, 1000, 1 << 30])] {
            let whole = r().render(&d, s, IRect::new(0, 0, (60.0 * s) as i32, (45.0 * s).round() as i32)).to_img();
            for band in bands {
                let parts = r().image_in_bands(&d, s, band);
                assert_eq!((parts.w, parts.h), (whole.w, whole.h));
                let worst = parts.data.iter().zip(&whole.data).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
                assert!(worst <= 1, "scale {s}, bands of {band} px: off by {worst}");
            }
        }
        assert_eq!(r().image(&d, 2.0).data, r().image_in_bands(&d, 2.0, 1 << 30).data);
    }

    #[test]
    fn adjustments_apply_to_their_layer_only() {
        let mut d = Doc::new(20, 10);
        d.layers.push(rect_layer(1, 0.0, 0.0, 10.0, 10.0, Rgba([100, 100, 100, 255])));
        let mut l = rect_layer(2, 10.0, 0.0, 10.0, 10.0, Rgba([100, 100, 100, 255]));
        l.adj = Adjust { brightness: 0.6, ..Adjust::default() };
        d.layers.push(l);
        let out = r().image(&d, 1.0);
        assert_eq!(out.get(5, 5), [100, 100, 100, 255]);
        assert!(out.get(15, 5)[0] > 130);
        // blur spreads past the box
        let mut lone = Doc::new(30, 10);
        lone.layers.push(rect_layer(1, 10.0, 0.0, 10.0, 10.0, Rgba::WHITE));
        lone.layers[0].adj = Adjust { blur: 0.1, ..Adjust::default() };
        let out = r().image(&lone, 1.0);
        assert!(out.get(8, 5)[3] > 20 && out.get(8, 5)[3] < 200, "{:?}", out.get(8, 5));
        d.layers[1].adj = Adjust { blur: 0.1, ..Adjust::default() };
        // part of the document draws the same pixels as the whole
        let whole = r().render(&d, 1.0, IRect::new(0, 0, 20, 10));
        let part = r().render(&d, 1.0, IRect::new(8, 2, 5, 5));
        for y in 2..7 {
            for x in 8..13 {
                let (a, b) = (whole.at(x, y), part.at(x, y));
                assert!(a.iter().zip(b).all(|(p, q)| (p - q).abs() < 1e-4), "{x},{y}");
            }
        }
    }

    /// Blurred and sharpened at once: what the blur leaves around a shape is never below nothing (Create stopped).
    #[test]
    fn a_layer_can_be_blurred_and_sharpened() {
        let mut round = rect_layer(2, 20.0, 15.0, 60.0, 40.0, Rgba::hex(0xdb2b9a));
        if let Kind::Shape(s) = &mut round.kind {
            s.kind = ShapeKind::Ellipse;
        }
        let photo = image_layer(3, Img::filled(30, 20, [90, 140, 200, 255]), 20.0, 15.0, 60.0, 40.0);
        for mut l in [rect_layer(1, 5.0, 5.0, 90.0, 60.0, Rgba::hex(0x3377aa)), round, photo] {
            for (blur, sharpen) in [(0.01, 1.0), (0.05, 0.4), (0.3, 1.0)] {
                l.adj = Adjust { blur, sharpen, ..Adjust::default() };
                for s in [0.3, 1.0, 2.0] {
                    let b = r().layer_alone(&l, s, IRect::new(-20, -20, (140.0 * s) as i32 + 20, (110.0 * s) as i32 + 20));
                    assert!(b.px.iter().flatten().all(|v| *v >= 0.0), "{} blur {blur} sharpen {sharpen} at {s}", l.id);
                }
            }
        }
    }

    /// A picture drawn from a copy 1 pixel wide or high, whatever the size of its box (Create stopped for one size in
    /// twelve).
    #[test]
    fn a_picture_one_pixel_wide_is_drawn_at_any_size() {
        let red = [200, 40, 10, 255];
        let draw = |img: Img, w: f32, h: f32, s: f32| {
            let l = image_layer(1, img, 0.0, 0.0, w, h);
            let (x, y) = ((w * s / 2.0) as i32, (h * s / 2.0) as i32);
            r().layer_alone(&l, s, IRect::new(x, y, 1, 1)).px[0]
        };
        let sizes = [61.0, 109.0, 121.0, 218.0].into_iter().chain((0..1000).map(|i| 2.0 + i as f32 * 1.998));
        for side in sizes {
            for p in [draw(Img::filled(1, 40, red), side, 40.0, 1.0), draw(Img::filled(40, 1, red), 40.0, side, 1.0)] {
                assert!((p[0] - 200.0 / 255.0).abs() < 0.01 && p[3] > 0.99, "{side}: {p:?}");
            }
        }
        // the thumbnail of a group: a small logo in a design 4000 pixels wide
        let logo = image_layer(1, Img::filled(121, 121, red), 1900.0, 1900.0, 121.0, 121.0);
        let g = Layer::new(2, "g", Xf::new(0.0, 0.0, 0.0, 0.0), Kind::Group(vec![logo]));
        let b = r().layer_alone(&g, 34.0 / 4000.0, IRect::new(0, 0, 34, 34));
        assert!(b.px.iter().any(|p| p[3] > 0.3));
    }

    /// Letters that are a full box, any size a bitmap can hold (counts how often they were drawn).
    struct Boxes(std::rc::Rc<std::cell::Cell<usize>>);
    impl TextRaster for Boxes {
        fn glyphs(&self, t: &TextL, width: f32, scale: f32, pad: u32) -> Option<Glyphs> {
            let (w, h) = (width.ceil() as u32 + 2 * pad, (self.measure(t, width) * scale).ceil() as u32 + 2 * pad);
            self.0.set(self.0.get() + 1);
            (w <= MAX_GLYPHS && h <= MAX_GLYPHS).then(|| Glyphs { w, h, a: vec![1.0; w as usize * h as usize], pad })
        }
        fn measure(&self, t: &TextL, _w: f32) -> f32 {
            t.size
        }
    }

    /// Zooming into a text used to keep one picture of it per step, whatever its size: the memory ran out.
    #[test]
    fn the_texts_kept_have_a_weight_limit() {
        let drawn = std::rc::Rc::new(std::cell::Cell::new(0));
        let r = Renderer::new(Box::new(Boxes(drawn.clone())));
        r.texts.borrow_mut().max = 1 << 20;
        let t = TextL { text: "Hi".into(), size: 20.0, ..TextL::default() };
        for i in 0..25 {
            let s = 1.06f32.powi(i);
            r.texts.borrow_mut().begin();
            let l = r.text_local(&t, 60.0, s).unwrap();
            assert_eq!(l.ppu, s);
            assert!(r.texts.borrow().bytes() <= 1 << 20);
            // the last one is there for the next picture, or the next band of an export
            assert!(Arc::ptr_eq(&l, &r.text_local(&t, 60.0, s).unwrap()));
        }
        assert_eq!(drawn.get(), 25);
        // the ones asked for last are the ones kept: two texts of one picture, band after band
        let (a, b) = (r.text_local(&t, 61.0, 2.0).unwrap(), r.text_local(&t, 62.0, 2.0).unwrap());
        for i in 0..40 {
            r.texts.borrow_mut().begin();
            r.text_local(&t, 70.0 + i as f32, 2.0).unwrap();
            assert!(Arc::ptr_eq(&a, &r.text_local(&t, 61.0, 2.0).unwrap()) && Arc::ptr_eq(&b, &r.text_local(&t, 62.0, 2.0).unwrap()));
        }
        // one heavier than the limit is kept alone
        r.texts.borrow_mut().begin();
        let big = r.text_local(&t, 1000.0, 5.0).unwrap();
        assert!(big.px.len() * 16 > 1 << 20 && Arc::ptr_eq(&big, &r.text_local(&t, 1000.0, 5.0).unwrap()));
        assert_eq!(r.texts.borrow().drawn.len(), 1);
        // past the largest bitmap of letters, one and the same whatever the zoom
        let thin = TextL { size: 1.0, ..t };
        let far = r.text_local(&thin, 1000.0, 20.0).unwrap();
        assert!(far.ppu < 15.0 && far.w <= MAX_GLYPHS);
        for s in [21.0, 23.7, 40.0] {
            assert!(Arc::ptr_eq(&far, &r.text_local(&thin, 1000.0, s).unwrap()), "{s}");
        }
        r.forget();
        assert_eq!(r.texts.borrow().bytes(), 0);
    }

    /// Two large texts in view weigh more than the limit together: moving the view draws neither again.
    #[test]
    fn the_texts_of_one_picture_stay_together() {
        let drawn = std::rc::Rc::new(std::cell::Cell::new(0));
        let r = Renderer::new(Box::new(Boxes(drawn.clone())));
        r.texts.borrow_mut().max = 1 << 20;
        let doc = |n: u64| {
            let mut d = Doc::new(400, 400);
            for i in 0..n {
                let t = TextL { text: format!("Hi {i}"), size: 100.0, ..TextL::default() };
                d.layers.push(Layer::new(i + 1, "t", Xf::new(200.0, 60.0 + 10.0 * i as f32, 400.0, 100.0), Kind::Text(t)));
            }
            d
        };
        let two = doc(2);
        for i in 0..8 {
            r.render(&two, 1.0, IRect::new(i, 0, 300, 200));
        }
        assert_eq!(drawn.get(), 2);
        assert!(r.texts.borrow().bytes() > 1 << 20);
        // another zoom: those of the picture before go
        r.render(&two, 1.1, IRect::new(0, 0, 300, 200));
        assert_eq!((drawn.get(), r.texts.borrow().drawn.len()), (4, 2));
        // however many there are, never more than three times the limit
        r.render(&doc(12), 1.0, IRect::new(0, 0, 300, 300));
        assert!(r.texts.borrow().bytes() <= 3 << 20);
    }

    /// Painting on a large photo shown small: its smaller copies follow the brush in place (they used to be made
    /// again from the whole photo at every picture drawn, and sixty sets were kept).
    #[test]
    fn a_stroke_keeps_one_set_of_smaller_copies_up_to_date() {
        use crate::engine::paint::{Brush, Stroke, Target};
        // (an odd size: its last column and row are in no smaller copy)
        let mut img = Img::new(203, 141);
        for (i, v) in img.data.iter_mut().enumerate() {
            *v = (i * 37 % 251) as u8;
        }
        let base = Arc::new(img);
        let r = r();
        let first = r.level(&base, 3);
        let mut st = Stroke::new(
            Brush::Paint(Rgba([250, 10, 60, 200])),
            14.0,
            0.5,
            0.8,
            Target::Image(base.clone()),
            crate::engine::doc::Affine { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 },
            None,
        );
        let mut at = std::collections::HashSet::new();
        for i in 0..100 {
            let Target::Image(cur) = &st.out else { panic!() };
            let levels = r.lend(cur);
            st.to(-5.0 + i as f32 * 2.2, 5.0 + (i as f32 * 0.35).sin() * 60.0 + i as f32);
            let area = st.dirty.take();
            let Target::Image(out) = &st.out else { panic!() };
            r.painted(out, levels, area);
            at.insert(Arc::as_ptr(out) as usize);
            r.level(out, 3);
            assert_eq!(r.mips.borrow().len(), 1);
        }
        assert!(at.len() <= 2, "painted in place: {} places", at.len());
        let Target::Image(out) = &st.out else { panic!() };
        assert!(!Arc::ptr_eq(out, &base) && **out != *base);
        let mut want = (**out).clone();
        for k in 1..=3 {
            want = want.half();
            assert!(*r.level(out, k) == want, "level {k}");
        }
        // undone: the picture before has copies of its own again
        assert!(*r.level(&base, 3) == *first && *first == base.half().half().half());
        // a picture nobody holds any more takes its copies along
        drop(st);
        let other = Arc::new(Img::filled(64, 64, [1, 2, 3, 255]));
        r.level(&other, 1);
        assert_eq!(r.mips.borrow().len(), 2);
        r.forget();
        assert!(r.mips.borrow().is_empty());
    }
}
