//! Hiding a part of a picture for good. Both ways keep only one average colour per block, moved by a little noise: what
//! was there is no longer in the pixels, and blocks cannot be compared one by one with guessed texts. The blurred look
//! is drawn from those blocks, never from the original pixels.

use crate::{area::Px, pic::Bgra};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hide {
    Blur,
    Pixels,
}

/// The smallest block, in pixels: under it, a text could still be guessed.
pub const MIN_BLOCK: u32 = 16;

/// The size of the blocks for a strength (the thickness chosen, 1 to 40) and a region.
pub fn block(strength: f32, r: Px) -> u32 {
    let want = MIN_BLOCK as f32 + strength.max(0.0) * 0.9;
    // (a tall region holds taller letters)
    let tall = r.w.min(r.h) as f32 / 7.0;
    want.max(tall).round().min(160.0) as u32
}

/// xorshift: the same region gives the same noise from one image to the next, or it would flicker.
struct Noise(u32);

impl Noise {
    fn next(&mut self) -> i32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 % 21) as i32 - 10
    }
}

/// What covers the region `r` of `src` (cut to the picture): its pixels, all rebuilt from the averages.
pub fn cover(src: &Bgra, r: Px, how: Hide, strength: f32, seed: u32) -> Option<(Px, Bgra)> {
    let r = r.intersect(&Px { x: 0, y: 0, w: src.w as i32, h: src.h as i32 });
    if r.is_empty() {
        return None;
    }
    let n = block(strength, r) as usize;
    let (w, h) = (r.w as usize, r.h as usize);
    let (cols, rows) = (w.div_ceil(n), h.div_ceil(n));
    let mut noise = Noise(seed | 1);
    let mut avg = vec![[0f32; 3]; cols * rows];
    for (i, a) in avg.iter_mut().enumerate() {
        let (bx, by) = ((i % cols) * n, (i / cols) * n);
        let mut sum = [0u64; 3];
        let (ex, ey) = ((bx + n).min(w), (by + n).min(h));
        for y in by..ey {
            let row = (r.y as usize + y) * src.w as usize + r.x as usize;
            for p in src.px[(row + bx) * 4..(row + ex) * 4].as_chunks::<4>().0 {
                for c in 0..3 {
                    sum[c] += p[c] as u64;
                }
            }
        }
        let count = ((ex - bx) * (ey - by)) as f32;
        let shift = noise.next() as f32;
        for c in 0..3 {
            a[c] = (sum[c] as f32 / count + shift + noise.next() as f32 * 0.4).clamp(0.0, 255.0);
        }
    }
    let mut out = Bgra::new(w as u32, h as u32);
    let at = |x: isize, y: isize| avg[y.clamp(0, rows as isize - 1) as usize * cols + x.clamp(0, cols as isize - 1) as usize];
    let soft = |t: f32| t * t * (3.0 - 2.0 * t);
    for y in 0..h {
        for x in 0..w {
            let c = match how {
                Hide::Pixels => at((x / n) as isize, (y / n) as isize),
                Hide::Blur => {
                    // between the centres of the four nearest blocks
                    let (fx, fy) = ((x as f32 + 0.5) / n as f32 - 0.5, (y as f32 + 0.5) / n as f32 - 0.5);
                    let (ix, iy) = (fx.floor(), fy.floor());
                    let (tx, ty) = (soft(fx - ix), soft(fy - iy));
                    let (ix, iy) = (ix as isize, iy as isize);
                    let (a, b, c, d) = (at(ix, iy), at(ix + 1, iy), at(ix, iy + 1), at(ix + 1, iy + 1));
                    std::array::from_fn(|k| (a[k] * (1.0 - tx) + b[k] * tx) * (1.0 - ty) + (c[k] * (1.0 - tx) + d[k] * tx) * ty)
                }
            };
            let i = (y * w + x) * 4;
            out.px[i..i + 4].copy_from_slice(&[c[0] as u8, c[1] as u8, c[2] as u8, 255]);
        }
    }
    Some((r, out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::area::px;
    use std::collections::HashSet;

    /// Black and white stripes of one pixel: the finest detail there is.
    fn stripes() -> Bgra {
        let mut b = Bgra::filled(200, 120, [255, 255, 255]);
        for (i, p) in b.px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            if (i % 200) % 2 == 0 {
                *p = [0, 0, 0, 255];
            }
        }
        b
    }

    #[test]
    fn nothing_of_the_detail_is_left() {
        let src = stripes();
        for how in [Hide::Pixels, Hide::Blur] {
            let (r, c) = cover(&src, px(20, 10, 100, 60), how, 4.0, 7).unwrap();
            assert_eq!(r, px(20, 10, 100, 60));
            // black and white became greys, everywhere
            assert!(c.px.as_chunks::<4>().0.iter().all(|p| (100..=155).contains(&p[0])), "{how:?}");
        }
    }

    /// Two different originals with the same averages give the same picture: the rest is gone.
    #[test]
    fn only_the_averages_count() {
        let a = stripes();
        let mut b = stripes();
        for p in b.px.as_chunks_mut::<4>().0 {
            let v = 255 - p[0];
            *p = [v, v, v, 255];
        }
        let r = px(0, 0, 100, 100);
        // (a block of an even size holds as many black columns as white ones in both)
        let n = block(0.0, r);
        assert_eq!(n % 2, 0);
        for how in [Hide::Pixels, Hide::Blur] {
            assert_eq!(cover(&a, r, how, 0.0, 3).unwrap().1, cover(&b, r, how, 0.0, 3).unwrap().1);
        }
    }

    #[test]
    fn one_colour_per_block() {
        let src = stripes();
        let r = px(0, 0, 100, 60);
        let n = block(4.0, r) as usize;
        let (_, c) = cover(&src, r, Hide::Pixels, 4.0, 9).unwrap();
        let set: HashSet<[u8; 4]> = c.px.as_chunks::<4>().0.iter().copied().collect();
        assert!(set.len() <= 100usize.div_ceil(n) * 60usize.div_ceil(n));
        assert!(block(0.0, r) >= MIN_BLOCK && block(40.0, r) > block(1.0, r));
        assert!(block(0.0, px(0, 0, 900, 700)) >= 50, "a large region: larger blocks");
    }

    #[test]
    fn cut_to_the_picture() {
        let src = stripes();
        let (r, c) = cover(&src, px(-20, 100, 50, 500), Hide::Blur, 4.0, 1).unwrap();
        assert_eq!((r, c.w, c.h), (px(0, 100, 30, 20), 30, 20));
        assert!(cover(&src, px(500, 0, 10, 10), Hide::Blur, 4.0, 1).is_none());
    }
}
