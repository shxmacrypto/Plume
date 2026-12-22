//! The rows of the timeline: photos keep their own proportions, and each row fills the width exactly.

/// Between two pictures, across and down.
pub const GAP: f32 = 6.0;

/// One row: how many pictures, its height, and their widths.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub h: f32,
    pub widths: Vec<f32>,
}

/// Very long or very tall pictures are cropped to these proportions.
fn bounded(r: f32) -> f32 {
    if r.is_finite() && r > 0.0 { r.clamp(0.56, 2.6) } else { 1.0 }
}

/// Puts pictures of these proportions (width / height) in rows `w` wide and about `target` high. The last row keeps
/// the target height and may stop before the end.
pub fn rows(ratios: &[f32], w: f32, target: f32) -> Vec<Line> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < ratios.len() {
        // the height that makes the first `n` pictures fill the row
        let height = |n: usize| (w - GAP * (n as f32 - 1.0)) / ratios[i..i + n].iter().map(|r| bounded(*r)).sum::<f32>();
        let left = ratios.len() - i;
        let mut n = 1;
        while n < left && height(n) > target {
            n += 1;
        }
        // with or without the last one: whichever is nearer to the wanted height
        if n > 1 && height(n) < target && height(n - 1) - target < target - height(n) {
            n -= 1;
        }
        let full = height(n) <= target * 1.18 || i + n < ratios.len();
        let h = if full { height(n).min(target * 1.9) } else { target };
        out.push(Line { h, widths: ratios[i..i + n].iter().map(|r| bounded(*r) * h).collect() });
        i += n;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_fill_the_width_and_keep_every_picture() {
        let ratios: Vec<f32> = (0..57).map(|i| [1.5, 0.66, 1.33, 1.0, 2.3, 0.75][i * 7 % 6]).collect();
        for w in [420.0, 940.0, 1800.0] {
            let lines = rows(&ratios, w, 170.0);
            assert_eq!(lines.iter().map(|l| l.widths.len()).sum::<usize>(), ratios.len());
            for (k, l) in lines.iter().enumerate() {
                let total = l.widths.iter().sum::<f32>() + GAP * (l.widths.len() as f32 - 1.0);
                assert!(total <= w + 0.5, "row {k}: {total} in {w}");
                if k + 1 < lines.len() {
                    assert!((total - w).abs() < 0.5, "row {k} fills the width: {total}");
                    assert!((95.0..=323.0).contains(&l.h), "row {k}: {}", l.h);
                }
            }
        }
    }

    #[test]
    fn a_few_pictures_are_not_stretched() {
        let l = rows(&[1.5], 1000.0, 170.0);
        assert_eq!(l, [Line { h: 170.0, widths: vec![255.0] }]);
        // proportions never read, or absurd: a square, a bounded strip
        assert_eq!(rows(&[0.0, f32::NAN, 40.0], 2000.0, 100.0)[0].widths, [100.0, 100.0, 260.0]);
        assert!(rows(&[], 500.0, 100.0).is_empty());
    }
}
