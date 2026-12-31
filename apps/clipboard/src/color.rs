//! A copied text that is a colour ("#c026d3", "rgb(192, 38, 211)", "hsl(293 69% 49%)"): it is shown as one.

/// Red, green and blue of a text that is only a colour, as web pages write them. What it says of its transparency is left out.
pub fn of(text: &str) -> Option<[u8; 3]> {
    let t = text.trim().trim_end_matches(';').trim_end();
    if t.len() > 48 || !t.is_ascii() {
        return None;
    }
    if let Some(h) = t.strip_prefix('#') {
        return hex(h);
    }
    let (name, rest) = t.split_once('(')?;
    let name = name.trim().to_ascii_lowercase();
    let parts: Vec<&str> = rest.strip_suffix(')')?.split([',', ' ', '/']).filter(|p| !p.is_empty()).collect();
    if !(3..=4).contains(&parts.len()) {
        return None;
    }
    // a number, or a share of `whole` ("50%")
    let n = |s: &str, whole: f32| match s.strip_suffix('%') {
        Some(p) => p.parse::<f32>().ok().map(|v| v / 100.0 * whole),
        None => s.parse::<f32>().ok(),
    };
    match name.as_str() {
        "rgb" | "rgba" => {
            let mut out = [0; 3];
            for (o, p) in out.iter_mut().zip(&parts) {
                *o = n(p, 255.0).filter(|v| (0.0..=255.0).contains(v))?.round() as u8;
            }
            Some(out)
        }
        "hsl" | "hsla" => {
            let h = n(parts[0].strip_suffix("deg").unwrap_or(parts[0]), 360.0).filter(|v| v.is_finite())?.rem_euclid(360.0);
            let share = |p: &str| n(p, 100.0).filter(|v| (0.0..=100.0).contains(v)).map(|v| v / 100.0);
            Some(from_hsl(h, share(parts[1])?, share(parts[2])?))
        }
        _ => None,
    }
}

fn hex(h: &str) -> Option<[u8; 3]> {
    if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    // ("#123" and "#1234" are more often the number of something; "#000" is a colour)
    let number = h.bytes().all(|b| b.is_ascii_digit()) && !h.bytes().all(|b| Some(b) == h.bytes().next());
    let two = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    let one = |i: usize| u8::from_str_radix(&h[i..i + 1], 16).ok().map(|v| v * 17);
    match h.len() {
        3 | 4 if !number => Some([one(0)?, one(1)?, one(2)?]),
        6 | 8 => Some([two(0)?, two(2)?, two(4)?]),
        _ => None,
    }
}

fn from_hsl(h: f32, s: f32, l: f32) -> [u8; 3] {
    let a = s * l.min(1.0 - l);
    [0.0, 8.0, 4.0].map(|n: f32| {
        let k = (n + h / 30.0) % 12.0;
        ((l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0).round() as u8
    })
}

#[cfg(test)]
mod tests {
    use super::of;

    #[test]
    fn colours() {
        let pink = Some([0xc0, 0x26, 0xd3]);
        for s in ["#c026d3", " #C026D3; ", "#c026d3ff", "rgb(192, 38, 211)", "rgba(192,38,211,0.5)", "rgb(192 38 211 / 50%)"] {
            assert_eq!(of(s), pink, "{s}");
        }
        assert_eq!(of("#fff"), Some([255; 3]));
        assert_eq!(of("#0f08"), Some([0, 255, 0]));
        assert_eq!((of("#000"), of("#123456")), (Some([0; 3]), Some([0x12, 0x34, 0x56])));
        assert_eq!(of("hsl(0, 100%, 50%)"), Some([255, 0, 0]));
        assert_eq!(of("hsl(120deg 100% 25%)"), Some([0, 128, 0]));
        assert_eq!(of("hsl(-120, 100%, 50%)"), Some([0, 0, 255]));
    }

    #[test]
    fn what_is_no_colour() {
        for s in [
            "",
            "#",
            "#123",
            "#1234",
            "#12345",
            "#ggg",
            "#hashtag",
            "rgb(1,2)",
            "rgb(300,0,0)",
            "rgb(a,b,c)",
            "hsl(nan,1%,1%)",
            "f(1,2,3)",
            "c026d3",
            "#c026d3 and more",
            "#é",
        ] {
            assert_eq!(of(s), None, "{s}");
        }
    }
}
