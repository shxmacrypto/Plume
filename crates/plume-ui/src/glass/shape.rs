//! Glass in any shape (letters). The shape is a picture of how much glass there is at each pixel; from it come, once:
//! the map that bends what is behind at its edges (the shape seen as a rounded relief), its light (bright where the
//! relief faces the lamp at the top left, darker where it turns away) and its soft shadow. Each image then draws,
//! inside the shape, the frosted picture bent by that map, a tint, and the light.

use super::*;
use windows::Win32::Graphics::Direct2D::{
    Common::D2D1_COMPOSITE_MODE_SOURCE_OVER, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_BRUSH_PROPERTIES, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_LAYER_OPTIONS_NONE, D2D1_LAYER_PARAMETERS,
};

/// What a shape is made of, in pixels (blue, green, red, alpha).
pub struct Maps {
    /// White where there is glass.
    pub mask: Vec<u8>,
    /// Red and green: how far the picture is taken from, across and down (128: from right there).
    pub map: Vec<u8>,
    /// White for the light, black for the shade, as transparent as they are faint.
    pub light: Vec<u8>,
    /// Black, soft, wider than the shape.
    pub shadow: Vec<u8>,
}

/// How many threads share the work on a picture of `n` pixels (small ones: not worth starting any).
fn workers(n: usize) -> usize {
    if n < 60_000 { 1 } else { std::thread::available_parallelism().map_or(1, |p| p.get()).clamp(1, 4) }
}

/// Splits `out` (rows of `row` values) into about `parts` bands of whole rows: (the first row, the band).
fn bands<T>(out: &mut [T], row: usize, parts: usize) -> impl Iterator<Item = (usize, &mut [T])> {
    let rows = out.len() / row.max(1);
    let per = rows.div_ceil(parts.max(1)).max(1);
    out.chunks_mut(per * row.max(1)).enumerate().map(move |(i, b)| (i * per, b))
}

/// `x` (0 to 255, more is 255) rounded like `f32::round` then made a byte: that call is a slow library one with the GNU
/// toolchain.
fn round_u8(x: f32) -> u8 {
    let i = x as i32;
    // (for these values the part after the point is exact)
    (i + (x - i as f32 >= 0.5) as i32).clamp(0, 255) as u8
}

/// Three passes of a box blur: close to a Gaussian one, in time that does not grow with the radius. (The columns
/// are walked a row at a time, with a running sum for each: the same sums in the same order as one column after
/// the other, without jumping across memory at each pixel.)
fn blur(src: &[f32], w: usize, h: usize, radius: usize) -> Vec<f32> {
    let r = radius.max(1);
    let n = (2 * r + 1) as f32;
    let (mut a, mut b) = (src.to_vec(), vec![0.0f32; src.len()]);
    let mut sum = vec![0.0f32; w];
    for _ in 0..3 {
        // along the rows (outside the picture: nothing)
        for (row, out) in a.chunks_exact(w).zip(b.chunks_exact_mut(w)) {
            let mut s: f32 = row.iter().take((r + 1).min(w)).sum();
            for x in 0..w {
                out[x] = s / n;
                if x + r + 1 < w {
                    s += row[x + r + 1];
                }
                if x >= r {
                    s -= row[x - r];
                }
            }
        }
        // then down the columns
        sum.fill(0.0);
        for y in 0..(r + 1).min(h) {
            for (s, v) in sum.iter_mut().zip(&b[y * w..(y + 1) * w]) {
                *s += v;
            }
        }
        for y in 0..h {
            for (o, s) in a[y * w..(y + 1) * w].iter_mut().zip(&sum) {
                *o = s / n;
            }
            if y + r + 1 < h {
                for (s, v) in sum.iter_mut().zip(&b[(y + r + 1) * w..(y + r + 2) * w]) {
                    *s += v;
                }
            }
            if y >= r {
                for (s, v) in sum.iter_mut().zip(&b[(y - r) * w..(y - r + 1) * w]) {
                    *s -= v;
                }
            }
        }
    }
    a
}

/// `m` (0..1) to the power 1.2, from a table: `powf` costs some 80 ns here (the GNU toolchain's), and it was
/// called for every pixel of every letter. (Within 1e-5 of it: the same light to the 255th.)
fn pow_1_2(m: f32) -> f32 {
    const N: usize = 1024;
    static TABLE: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
    let t = TABLE.get_or_init(|| (0..=N).map(|i| (i as f32 / N as f32).powf(1.2)).collect());
    let x = m.clamp(0.0, 1.0) * N as f32;
    let i = (x as usize).min(N - 1);
    t[i] + (t[i + 1] - t[i]) * (x - i as f32)
}

/// The maps of a shape `w` × `h` pixels from how much glass there is at each pixel (0 to 255). `bevel`: the width, in
/// pixels, of the rounded edge that bends the light.
pub fn shape_maps(w: usize, h: usize, alpha: &[u8], bevel: f32) -> Maps {
    let n = w * h;
    let a: Vec<f32> = alpha.iter().take(n).map(|v| *v as f32 / 255.0).chain(std::iter::repeat(0.0)).take(n).collect();
    let r = (bevel * 0.5).round().max(1.0) as usize;
    // the relief and the shadow's blur at once
    let (relief, soft) = std::thread::scope(|sc| {
        let soft = sc.spawn(|| blur(&a, w, h, (bevel * 0.9).round().max(2.0) as usize));
        let relief = blur(&a, w, h, r);
        (relief, soft.join().unwrap_or_else(|_| blur(&a, w, h, (bevel * 0.9).round().max(2.0) as usize)))
    });
    // the steepest slope of a straight edge blurred like this
    let steep = 0.4 / (r as f32 + 0.5);
    // where the light comes from (up and left)
    let lamp = (-0.5f32, -0.866f32);
    let mut map = [128u8, 128, 128, 255].repeat(n);
    let mut light = vec![0u8; n * 4];
    let mut mask = vec![0u8; n * 4];
    let parts = workers(n);
    std::thread::scope(|sc| {
        let rows = bands(&mut map, w * 4, parts).zip(bands(&mut light, w * 4, parts)).zip(bands(&mut mask, w * 4, parts));
        for (((y0, map), (_, light)), (_, mask)) in rows {
            let (a, relief) = (&a, &relief);
            sc.spawn(move || {
                for dy in 0..map.len() / (w * 4) {
                    let y = y0 + dy;
                    for x in 0..w {
                        let (i, o) = (y * w + x, (dy * w + x) * 4);
                        let v = round_u8(a[i] * 255.0);
                        mask[o..o + 4].copy_from_slice(&[v, v, v, v]);
                        if a[i] <= 0.0 || x == 0 || y == 0 || x + 1 == w || y + 1 == h {
                            continue;
                        }
                        let (gx, gy) = ((relief[i + 1] - relief[i - 1]) / 2.0, (relief[i + w] - relief[i - w]) / 2.0);
                        let slope = (gx * gx + gy * gy).sqrt();
                        // the way out of the shape, and how much of an edge this is (0 on the flat, 1 at the rim)
                        let (nx, ny) = if slope > 1e-6 { (-gx / slope, -gy / slope) } else { (0.0, 0.0) };
                        let m = (slope / steep).clamp(0.0, 1.0);
                        let bend = m * m * (3.0 - 2.0 * m);
                        map[o + 1] = encode(ny * bend);
                        map[o + 2] = encode(nx * bend);
                        let facing = nx * lamp.0 + ny * lamp.1;
                        // clear glass catches the light on a thin line at its very edge: bright where the edge
                        // faces the lamp, a fainter line where the light comes out on the other side, and a darker
                        // line just inside it (the thickness of the glass); its flat middle catches nothing
                        let rim = ((m - 0.3) / 0.55).clamp(0.0, 1.0);
                        let rim = rim * rim.sqrt();
                        let toward = facing.max(0.0);
                        let away = (-facing).max(0.0);
                        let lit = rim * (0.34 + 0.66 * toward * toward.sqrt()) + rim * away * away * away * 0.55;
                        let white = ((lit + pow_1_2(m) * 0.1) * a[i]).clamp(0.0, 1.0);
                        let dark = ((m * (1.0 - rim) * (0.22 + 0.34 * away)) * a[i]).clamp(0.0, 1.0);
                        let alpha = white + dark * (1.0 - white);
                        let wv = round_u8(white * 255.0);
                        light[o..o + 4].copy_from_slice(&[wv, wv, wv, round_u8(alpha * 255.0)]);
                    }
                }
            });
        }
    });
    let mut shadow = vec![0u8; n * 4];
    for (i, s) in soft.iter().enumerate() {
        shadow[i * 4 + 3] = round_u8(s.clamp(0.0, 1.0) * 255.0);
    }
    Maps { mask, map, light, shadow }
}

/// A shape of glass, ready to be drawn (its maps on the graphics card).
pub struct Shape {
    mask: ID2D1Bitmap,
    map: ID2D1Bitmap,
    light: ID2D1Bitmap,
    shadow: ID2D1Bitmap,
    /// Its size in pixels, and the pixels per DIP it was made for.
    px: (u32, u32),
    scale: f32,
    /// The surface it was made on: its pictures are of no use on another.
    home: ID2D1RenderTarget,
}

impl Shape {
    /// Its size in DIP.
    pub fn size(&self) -> (f32, f32) {
        (self.px.0 as f32 / self.scale, self.px.1 as f32 / self.scale)
    }
}

/// How a shape of glass looks.
#[derive(Clone, Copy, Debug)]
pub struct ShapeLook {
    /// How far the edge pulls the picture from outside, at most (DIP).
    pub refract: f32,
    /// Laid over the frosted picture (white: milky glass, easier to read).
    pub tint: Color,
    /// The shape when there is no picture to bend (Direct2D 1.1 missing).
    pub frost: Color,
    /// 0..1: how bright its edges are.
    pub light: f32,
    /// 0..1: the soft shadow under it, and how far below it falls (DIP).
    pub shadow: f32,
    pub drop: f32,
    /// The whole shape (appearing, going).
    pub opacity: f32,
    /// 0..1: red and blue bent further than green at the edge (the colors of a prism).
    pub chroma: f32,
    /// Clear glass: the picture behind is seen sharp through it (bent, not frosted).
    pub clear: bool,
    /// Only this part of the shape is drawn (in its own DIP, before any stretch): a letter of a word, moved apart
    /// from the others.
    pub part: Option<Rect>,
    /// False: only its shadow is drawn (the shadow of a whole word under letters drawn one by one).
    pub body: bool,
}

impl Default for ShapeLook {
    fn default() -> ShapeLook {
        ShapeLook {
            refract: 10.0,
            tint: Color::hexa(0xffffff, 0.16),
            frost: Color::hexa(0xe8e8f0, 0.82),
            light: 1.0,
            shadow: 0.6,
            drop: 3.0,
            opacity: 1.0,
            chroma: 0.0,
            clear: false,
            part: None,
            body: true,
        }
    }
}

impl State {
    /// The frosted picture bent by the shape's map, the shape being at `q`.
    fn shape_picture(&mut self, q: Rect, s: &Shape, look: &ShapeLook) -> Option<ID2D1Image> {
        if !self.fresh {
            return None;
        }
        let dc = self.dc.clone()?;
        if self.used == self.chains.len() {
            self.chains.push(Chain::new(&dc)?);
        }
        // through clear glass: the copy itself, sharp; else the frosted one
        let soft: ID2D1Image = match self.src.as_ref().filter(|_| look.clear) {
            Some(src) => src.cast().ok()?,
            None => unsafe { self.stage.as_ref()?.edge.GetOutput() }.ok()?,
        };
        let refract = look.refract;
        let ch = &self.chains[self.used];
        self.used += 1;
        let (w, h) = s.size();
        unsafe {
            let m: ID2D1Image = s.map.cast().ok()?;
            input_image(&ch.place, 0, &m);
            set(&ch.place, D2D1_2DAFFINETRANSFORM_PROP_TRANSFORM_MATRIX.0 as u32, D2D1_PROPERTY_TYPE_MATRIX_3X2, translate_scale(q.x, q.y, q.w / w, q.h / h));
            input_image(&ch.disp, 0, &soft);
            set_float(&ch.disp, D2D1_DISPLACEMENTMAP_PROP_SCALE.0, refract * 2.0);
            let mut out: ID2D1Image = ch.disp.GetOutput().ok()?;
            if look.chroma > 0.01 {
                // red bent a little further, blue a little less, green as it is: the three added again
                for (d, k) in [(&ch.disp_r, 1.0 + look.chroma), (&ch.disp_b, 1.0 - look.chroma * 0.6)] {
                    input_image(d, 0, &soft);
                    set_float(d, D2D1_DISPLACEMENTMAP_PROP_SCALE.0, refract * 2.0 * k);
                }
                input_image(&ch.pick[1], 0, &out);
                out = ch.sum.GetOutput().ok()?;
            }
            Some(out)
        }
    }
}

impl Canvas {
    /// A shape of glass from how much glass there is at each of its `w` × `h` pixels (0 to 255), with a rounded edge
    /// of `bevel` DIP. Made for this surface, at its pixels per DIP.
    pub fn glass_shape_new(&mut self, w: u32, h: u32, alpha: &[u8], bevel: f32) -> Option<Shape> {
        if w < 3 || h < 3 || alpha.len() < (w * h) as usize {
            return None;
        }
        let scale = self.scale();
        let maps = shape_maps(w as usize, h as usize, alpha, bevel * scale);
        let rt: ID2D1RenderTarget = self.rt().cast().ok()?;
        let make = |px: &[u8]| State::bitmap(&rt, w, h, scale * 96.0, px);
        Some(Shape { mask: make(&maps.mask)?, map: make(&maps.map)?, light: make(&maps.light)?, shadow: make(&maps.shadow)?, px: (w, h), scale, home: rt })
    }

    /// Draws a shape of glass at `q`, over what the last `glass_source` copied (stretched when `q` is not its size).
    /// False when the shape is of another surface (the graphics card was lost): it has to be made again.
    pub fn glass_shape(&mut self, s: &Shape, q: Rect, look: &ShapeLook) -> bool {
        let (st, rt) = self.glass_state();
        if rt.as_raw() != s.home.as_raw() {
            return false;
        }
        let op = look.opacity.clamp(0.0, 1.0);
        if q.w < 1.0 || q.h < 1.0 || op <= 0.003 {
            return true;
        }
        let (w, h) = s.size();
        if !look.body {
            if look.shadow > 0.0 {
                let below = Rect { x: q.x, y: q.y + look.drop, w: q.w, h: q.h };
                unsafe { rt.DrawBitmap(&s.shadow, Some(&rf(below)), (look.shadow * op).min(1.0), D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) };
            }
            return true;
        }
        let picture = st.shape_picture(q, s, look);
        let dc = st.dc.clone();
        // the part drawn: of the shape's own pictures (`from`), and where it lands (`to`)
        let from = look.part.map(|p| Rect { x: p.x.max(0.0), y: p.y.max(0.0), w: p.w.min(w - p.x.max(0.0)), h: p.h.min(h - p.y.max(0.0)) });
        let to = match from {
            Some(p) => Rect { x: q.x + p.x * q.w / w, y: q.y + p.y * q.h / h, w: p.w * q.w / w, h: p.h * q.h / h },
            None => q,
        };
        if to.w < 0.5 || to.h < 0.5 {
            return true;
        }
        let from = from.map(rf);
        let from = from.as_ref().map(|r| r as *const D2D_RECT_F);
        unsafe {
            if look.shadow > 0.0 {
                let below = Rect { x: to.x, y: to.y + look.drop, w: to.w, h: to.h };
                rt.DrawBitmap(&s.shadow, Some(&rf(below)), (look.shadow * op).min(1.0), D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, from);
            }
            // everything else only where there is glass: a layer the shape makes transparent elsewhere
            let bp = D2D1_BITMAP_BRUSH_PROPERTIES {
                extendModeX: D2D1_EXTEND_MODE_CLAMP,
                extendModeY: D2D1_EXTEND_MODE_CLAMP,
                interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            };
            let place = D2D1_BRUSH_PROPERTIES { opacity: 1.0, transform: translate_scale(q.x, q.y, q.w / w, q.h / h) };
            let Ok(cut) = rt.CreateBitmapBrush(&s.mask, Some(&bp), Some(&place)) else { return true };
            let Ok(cut) = cut.cast::<ID2D1Brush>() else { return true };
            let mut params = D2D1_LAYER_PARAMETERS {
                contentBounds: rf(to),
                geometricMask: std::mem::ManuallyDrop::new(None),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: translate_scale(0.0, 0.0, 1.0, 1.0),
                opacity: op,
                opacityBrush: std::mem::ManuallyDrop::new(Some(cut)),
                layerOptions: D2D1_LAYER_OPTIONS_NONE,
            };
            rt.PushLayer(&params, None);
            let drawn = match (&picture, &dc) {
                (Some(img), Some(dc)) => {
                    let at = Vector2 { X: to.x, Y: to.y };
                    dc.DrawImage(img, Some(&at), Some(&rf(to)), D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
                    true
                }
                _ => false,
            };
            for c in [(!drawn).then_some(look.frost), Some(look.tint)].into_iter().flatten() {
                if c.a > 0.0
                    && let Ok(b) = rt.CreateSolidColorBrush(&col(c), None)
                {
                    rt.FillRectangle(&rf(to), &b);
                }
            }
            if look.light > 0.0 {
                rt.DrawBitmap(&s.light, Some(&rf(to)), look.light.min(1.0), D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, from);
            }
            rt.PopLayer();
            // (the layer's parameters hold the brush: given back)
            std::mem::ManuallyDrop::drop(&mut params.opacityBrush);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A filled disc of radius `r` in a square of `n` pixels.
    fn disc(n: usize, r: f32) -> Vec<u8> {
        let c = n as f32 / 2.0;
        (0..n * n)
            .map(|i| {
                let (x, y) = ((i % n) as f32 + 0.5 - c, (i / n) as f32 + 0.5 - c);
                ((r + 0.5 - (x * x + y * y).sqrt()).clamp(0.0, 1.0) * 255.0) as u8
            })
            .collect()
    }

    fn bend(m: &Maps, n: usize, x: usize, y: usize) -> (i32, i32) {
        let i = (y * n + x) * 4;
        (m.map[i + 2] as i32 - 128, m.map[i + 1] as i32 - 128)
    }

    #[test]
    fn blur_keeps_what_there_is() {
        let (w, h) = (40usize, 30usize);
        let mut a = vec![0.0f32; w * h];
        a[15 * w + 20] = 1.0;
        let b = blur(&a, w, h, 3);
        assert!((b.iter().sum::<f32>() - 1.0).abs() < 1e-3, "nothing lost away from the borders");
        assert!(b[15 * w + 20] > b[15 * w + 24] && b[15 * w + 24] > b[15 * w + 28], "highest where it was, lower further");
        assert!((b[15 * w + 17] - b[15 * w + 23]).abs() < 1e-6 && (b[12 * w + 20] - b[18 * w + 20]).abs() < 1e-6, "the same on every side");
    }

    #[test]
    fn a_disc_of_glass() {
        let n = 96;
        let m = shape_maps(n, n, &disc(n, 30.0), 12.0);
        // flat in the middle: the picture straight behind, no light of the edge
        assert_eq!(bend(&m, n, 48, 48), (0, 0));
        // at the rim, the picture comes from outside: from the left at the left, from above at the top
        let (left, top, right, bottom) = (bend(&m, n, 20, 48), bend(&m, n, 48, 20), bend(&m, n, 76, 48), bend(&m, n, 48, 76));
        assert!(left.0 < -60 && left.1.abs() < 12, "{left:?}");
        assert!(top.1 < -60 && top.0.abs() < 12, "{top:?}");
        assert!(right.0 > 60 && bottom.1 > 60, "{right:?} {bottom:?}");
        // nothing bends outside the shape, and the mask is the shape
        assert_eq!(bend(&m, n, 4, 4), (0, 0));
        assert_eq!((m.mask[(48 * n + 48) * 4 + 3], m.mask[(4 * n + 4) * 4 + 3]), (255, 0));
        // clear glass: its rim catches the light all around, most where it faces the lamp (top left), least on
        // the sides the lamp grazes; its flat middle catches nothing
        let px = |x: usize, y: usize| {
            let i = (y * n + x) * 4;
            (m.light[i], m.light[i + 3])
        };
        let (lit, side, middle) = (px(30, 26), px(28, 68), px(48, 48));
        assert!(lit.0 > 200, "{lit:?}");
        assert!(side.0 > 40 && side.0 + 60 < lit.0, "{side:?}");
        assert_eq!(middle, (0, 0));
        // the shadow is wider than the shape and never darker than it
        let sh = |x: usize, y: usize| m.shadow[(y * n + x) * 4 + 3];
        assert!(sh(48, 48) > 200 && sh(10, 48) > 0 && sh(10, 48) < 110 && sh(2, 2) == 0);
        // premultiplied: a color is never more than its alpha
        assert!(m.light.as_chunks::<4>().0.iter().all(|p| p[0] <= p[3] && p[1] <= p[3] && p[2] <= p[3]));
    }

    #[test]
    fn quick_powers_and_rounding_are_the_library_ones() {
        // (what the maps used before: `powf` and `round`)
        for i in 0..=100_000 {
            let m = i as f32 / 100_000.0;
            assert!((pow_1_2(m) - m.powf(1.2)).abs() < 2e-5, "{m}");
            let x = m * 255.5;
            assert_eq!(round_u8(x), x.round() as u8, "{x}");
        }
        for x in [0.0f32, 0.5, 1.4999999, 1.5, 2.5, 254.49998, 254.5, 255.0] {
            assert_eq!(round_u8(x), x.round() as u8, "{x}");
        }
    }

    #[test]
    fn a_thin_stroke_is_round_too() {
        // a vertical bar 6 pixels wide: both of its sides bend, opposite ways, nothing along it
        let (w, h) = (40usize, 60usize);
        let a: Vec<u8> = (0..w * h).map(|i| if (17..23).contains(&(i % w)) && (8..52).contains(&(i / w)) { 255 } else { 0 }).collect();
        let m = shape_maps(w, h, &a, 6.0);
        let at = |x: usize, y: usize| {
            let i = (y * w + x) * 4;
            (m.map[i + 2] as i32 - 128, m.map[i + 1] as i32 - 128)
        };
        assert!(at(17, 30).0 < -40 && at(22, 30).0 > 40, "{:?} {:?}", at(17, 30), at(22, 30));
        assert!(at(17, 30).1.abs() < 6 && at(22, 30).1.abs() < 6);
    }
}
