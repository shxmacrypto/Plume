//! Order keys: short texts whose alphabetical order is the order of a playlist. Moving a song writes its own key only.

const DIGITS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

fn digit(c: u8) -> Option<u64> {
    DIGITS.iter().position(|d| *d == c).map(|i| i as u64)
}

/// A key this code can go on from.
pub fn good(k: &str) -> bool {
    (1..=200).contains(&k.len()) && !k.ends_with('0') && k.bytes().all(|c| digit(c).is_some())
}

/// A key strictly between two ("" for the start, None for the end).
pub fn between(a: &str, b: Option<&str>) -> String {
    let (a, mut b) = (a.as_bytes(), b.map(str::as_bytes));
    let mut out = String::new();
    for i in 0.. {
        let x = a.get(i).and_then(|c| digit(*c)).unwrap_or(0);
        let y = b.and_then(|b| b.get(i)).and_then(|c| digit(*c)).unwrap_or(62);
        let m = (x + y) / 2;
        if m > x {
            out.push(DIGITS[m as usize] as char);
            break;
        }
        out.push(DIGITS[x as usize] as char);
        if x != y {
            b = None;
        }
    }
    out
}

fn digits(mut x: u64, w: usize) -> String {
    let mut v = vec![b'0'; w];
    for c in v.iter_mut().rev() {
        *c = DIGITS[(x % 62) as usize];
        x /= 62;
    }
    String::from_utf8_lossy(&v).into_owned()
}

/// `n` keys between two, in order, kept together even when another device puts songs at the same place.
pub fn run(a: &str, b: Option<&str>, n: usize, dice: [u8; 2]) -> Vec<String> {
    let mut k = None;
    if b.is_none() {
        // at the end: small steps, the keys stay short
        let at = if a.is_empty() { 62u64.pow(4) * 31 } else { (0..5).fold(0, |s, i| s * 62 + a.as_bytes().get(i).and_then(|c| digit(*c)).unwrap_or(0)) + 3844 };
        k = (at < 62u64.pow(5)).then(|| digits(at, 5));
    }
    let mut k = k.unwrap_or_else(|| between(a, b));
    k.push(DIGITS[dice[0] as usize % 62] as char);
    k.push(DIGITS[1 + dice[1] as usize % 61] as char);
    if n <= 1 {
        return vec![k];
    }
    let mut w = 1;
    while 62u64.pow(w) < n as u64 + 1 {
        w += 1;
    }
    (1..=n as u64).map(|i| format!("{k}{}V", digits(i, w as usize))).collect()
}
