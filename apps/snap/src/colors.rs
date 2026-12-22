//! A colour of the screen as people write it: HEX, RGB, HSL.

/// Red, green, blue.
pub type Rgb = (u8, u8, u8);

pub fn hex((r, g, b): Rgb) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

pub fn rgb((r, g, b): Rgb) -> String {
    format!("rgb({r}, {g}, {b})")
}

/// Hue 0 to 360, saturation and lightness 0 to 100, rounded.
pub fn hsl_parts((r, g, b): Rgb) -> (u32, u32, u32) {
    let (r, g, b) = (r as f64 / 255.0, g as f64 / 255.0, b as f64 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((max + min) / 2.0, max - min);
    if d == 0.0 {
        return (0, 0, (l * 100.0).round() as u32);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (((h * 60.0).round() as u32) % 360, (s * 100.0).round() as u32, (l * 100.0).round() as u32)
}

pub fn hsl(c: Rgb) -> String {
    let (h, s, l) = hsl_parts(c);
    format!("hsl({h}, {s}%, {l}%)")
}

/// The form chosen in the settings ("hex", "rgb", "hsl").
pub fn written(c: Rgb, form: &str) -> String {
    match form {
        "rgb" => rgb(c),
        "hsl" => hsl(c),
        _ => hex(c),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forms() {
        assert_eq!(hex((30, 144, 255)), "#1E90FF");
        assert_eq!(rgb((30, 144, 255)), "rgb(30, 144, 255)");
        assert_eq!(hsl((30, 144, 255)), "hsl(210, 100%, 56%)");
        assert_eq!(hsl((255, 255, 255)), "hsl(0, 0%, 100%)");
        assert_eq!(hsl((255, 0, 4)), "hsl(359, 100%, 50%)");
        assert_eq!(hsl((255, 0, 1)), "hsl(0, 100%, 50%)", "never 360");
        assert_eq!(written((1, 2, 3), "anything"), "#010203");
    }
}
