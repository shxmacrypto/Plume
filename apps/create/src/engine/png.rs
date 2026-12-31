//! PNG for the pictures kept inside a project file: RGBA or grey, 8 bits. Written here (zlib by miniz_oxide) so a
//! project opens the same on any PC, and read back (all five row filters; no interlacing, as written).

use super::img::{Gray, Img};

fn crc_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    for (n, v) in t.iter_mut().enumerate() {
        let mut c = n as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *v = c;
    }
    t
}

fn crc(t: &[u32; 256], parts: &[&[u8]]) -> u32 {
    let mut c = 0xffff_ffffu32;
    for p in parts {
        for b in *p {
            c = t[((c ^ *b as u32) & 0xff) as usize] ^ (c >> 8);
        }
    }
    c ^ 0xffff_ffff
}

fn chunk(out: &mut Vec<u8>, t: &[u32; 256], kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    out.extend_from_slice(&crc(t, &[kind, data]).to_be_bytes());
}

fn encode(w: u32, h: u32, channels: usize, data: &[u8]) -> Vec<u8> {
    let t = crc_table();
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, if channels == 4 { 6 } else { 0 }, 0, 0, 0]);
    chunk(&mut out, &t, b"IHDR", &ihdr);
    for z in strips(w as usize * channels, data, &t) {
        out.extend_from_slice(&z);
    }
    chunk(&mut out, &t, b"IEND", &[]);
    out
}

/// About how many bytes of pixels go in one IDAT chunk.
const STRIP: usize = 1 << 20;

/// The IDAT chunks: the picture cut in strips of rows, each shrunk on its own, so that several threads share the work
/// (a 24-megapixel photo takes seconds on one). End to end they are one zlib stream, as any PNG has.
fn strips(stride: usize, data: &[u8], t: &[u32; 256]) -> Vec<Vec<u8>> {
    use miniz_oxide::deflate::core::{CompressorOxide, TDEFLFlush, compress_to_output, create_comp_flags_from_zip_params};
    let rows = data.len() / stride.max(1);
    let per = (STRIP / stride.max(1)).max(1);
    let n = rows.div_ceil(per).max(1);
    // each row with the "up" filter (photos and flat areas both shrink well)
    let strip = |k: usize| {
        let (from, to) = (k * per, ((k + 1) * per).min(rows));
        let mut raw = Vec::with_capacity((stride + 1) * (to - from));
        for y in from..to {
            raw.push(2);
            let row = &data[y * stride..(y + 1) * stride];
            if y == 0 {
                raw.extend_from_slice(row);
            } else {
                let prev = &data[(y - 1) * stride..y * stride];
                raw.extend(row.iter().zip(prev).map(|(a, b)| a.wrapping_sub(*b)));
            }
        }
        // (the head of the zlib stream, then its parts: each ends on a whole byte, the last one closes it)
        let mut z = if k == 0 { vec![0x78, 0x9c] } else { vec![] };
        let mut c = CompressorOxide::new(create_comp_flags_from_zip_params(6, 0, 0));
        let flush = if k + 1 == n { TDEFLFlush::Finish } else { TDEFLFlush::Sync };
        compress_to_output(&mut c, &raw, flush, |b| {
            z.extend_from_slice(b);
            true
        });
        (z, adler(&raw), raw.len())
    };
    let done: Vec<std::sync::OnceLock<(Vec<u8>, u32, usize)>> = (0..n).map(|_| Default::default()).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let work = || {
        loop {
            let k = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let Some(d) = done.get(k) else { return };
            let _ = d.set(strip(k));
        }
    };
    // (half of the processor: a copy is written while one goes on drawing)
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 8).min(n);
    std::thread::scope(|s| {
        for _ in 1..threads {
            s.spawn(work);
        }
        work();
    });
    let mut sum = 1;
    let mut out = Vec::with_capacity(n);
    for (k, d) in done.into_iter().enumerate() {
        let (mut z, a, len) = d.into_inner().unwrap_or_default();
        sum = adler_join(sum, a, len);
        if k + 1 == n {
            z.extend_from_slice(&sum.to_be_bytes());
        }
        let mut c = Vec::with_capacity(z.len() + 12);
        chunk(&mut c, t, b"IDAT", &z);
        out.push(c);
    }
    out
}

/// The checksum at the end of a zlib stream (Adler-32).
fn adler(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    // (5552: as many bytes as can be added before a sum outgrows 32 bits)
    for part in data.chunks(5552) {
        for v in part {
            a += *v as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    b << 16 | a
}

/// The checksum of two pieces end to end, from theirs and the length of the second.
fn adler_join(first: u32, second: u32, len: usize) -> u32 {
    const M: u64 = 65521;
    let (a1, b1, a2, b2) = ((first & 0xffff) as u64, (first >> 16) as u64, (second & 0xffff) as u64, (second >> 16) as u64);
    let a = (a1 + a2 + M - 1) % M;
    let b = (b1 + b2 + (a1 + M - 1) % M * (len as u64 % M)) % M;
    (b << 16 | a) as u32
}

pub fn encode_rgba(img: &Img) -> Vec<u8> {
    encode(img.w, img.h, 4, &img.data)
}

pub fn encode_gray(g: &Gray) -> Vec<u8> {
    encode(g.w, g.h, 1, &g.data)
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = a as i16 + b as i16 - c as i16;
    let (pa, pb, pc) = ((p - a as i16).abs(), (p - b as i16).abs(), (p - c as i16).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// The largest side of a picture read back (Create's own text pictures reach 16 384).
pub const MAX_SIDE: u32 = 16_384;
/// The most pixels of a picture read back: 16 384 x 16 384.
const MAX_PIXELS: u64 = 1 << 28;

/// (width, height, channels, pixels). Only 8-bit grey (1), grey+alpha (2), RGB (3) and RGBA (4).
/// Anything else, damaged, or larger than [`MAX_SIDE`] / [`MAX_PIXELS`]: None.
pub fn decode(bytes: &[u8]) -> Option<(u32, u32, usize, Vec<u8>)> {
    if bytes.len() < 8 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" {
        return None;
    }
    let mut at = 8;
    let (mut w, mut h, mut ch) = (0u32, 0u32, 0usize);
    let mut idat = vec![];
    while at + 8 <= bytes.len() {
        let len = u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize;
        let kind = bytes.get(at + 4..at + 8)?;
        let data = bytes.get(at + 8..(at + 8).checked_add(len)?)?;
        match kind {
            b"IHDR" => {
                let head: &[u8; 13] = data.get(..13)?.try_into().ok()?;
                w = u32::from_be_bytes(head[0..4].try_into().ok()?);
                h = u32::from_be_bytes(head[4..8].try_into().ok()?);
                if head[8] != 8 || head[12] != 0 || w > MAX_SIDE || h > MAX_SIDE || w as u64 * h as u64 > MAX_PIXELS {
                    return None;
                }
                ch = match head[9] {
                    0 => 1,
                    4 => 2,
                    2 => 3,
                    6 => 4,
                    _ => return None,
                };
            }
            b"IDAT" => idat.extend_from_slice(data),
            b"IEND" => break,
            _ => {}
        }
        at = at.checked_add(12 + len)?;
    }
    if w == 0 || h == 0 || ch == 0 {
        return None;
    }
    let stride = w as usize * ch;
    let need = (stride + 1).checked_mul(h as usize)?;
    // never more than the rows the header declares: a small chunk that inflates to gigabytes stops there
    let raw = match miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&idat, need) {
        Ok(r) => r,
        Err(e) if e.status == miniz_oxide::inflate::TINFLStatus::HasMoreOutput => e.output,
        Err(_) => return None,
    };
    if raw.len() < need {
        return None;
    }
    let mut out = vec![0u8; stride * h as usize];
    for y in 0..h as usize {
        let f = raw[y * (stride + 1)];
        let src = &raw[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
        for x in 0..stride {
            let a = if x >= ch { out[y * stride + x - ch] } else { 0 };
            let b = if y > 0 { out[(y - 1) * stride + x] } else { 0 };
            let c = if y > 0 && x >= ch { out[(y - 1) * stride + x - ch] } else { 0 };
            let v = src[x];
            out[y * stride + x] = match f {
                0 => v,
                1 => v.wrapping_add(a),
                2 => v.wrapping_add(b),
                3 => v.wrapping_add(((a as u16 + b as u16) / 2) as u8),
                4 => v.wrapping_add(paeth(a, b, c)),
                _ => return None,
            };
        }
    }
    Some((w, h, ch, out))
}

pub fn decode_rgba(bytes: &[u8]) -> Option<Img> {
    let (w, h, ch, px) = decode(bytes)?;
    let mut img = Img::new(w, h);
    for (d, s) in img.data.as_chunks_mut::<4>().0.iter_mut().zip(px.chunks_exact(ch)) {
        match ch {
            1 => d.copy_from_slice(&[s[0], s[0], s[0], 255]),
            2 => d.copy_from_slice(&[s[0], s[0], s[0], s[1]]),
            3 => d.copy_from_slice(&[s[0], s[1], s[2], 255]),
            _ => d.copy_from_slice(s),
        }
    }
    Some(img)
}

pub fn decode_gray(bytes: &[u8]) -> Option<Gray> {
    let (w, h, ch, px) = decode(bytes)?;
    Some(Gray { w, h, data: px.chunks_exact(ch).map(|s| s[0]).collect() })
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= c.len() {
                out.push(B64[(n >> (18 - 6 * k)) as usize & 63] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

pub fn unbase64(s: &str) -> Option<Vec<u8>> {
    let mut val = [255u8; 256];
    for (i, c) in B64.iter().enumerate() {
        val[*c as usize] = i as u8;
    }
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let mut acc = 0u32;
    let mut bits = 0;
    for b in s.bytes() {
        if b == b'=' || b.is_ascii_whitespace() {
            continue;
        }
        let v = val[b as usize];
        if v == 255 {
            return None;
        }
        acc = acc << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips() {
        let mut img = Img::new(17, 9);
        for y in 0..9 {
            for x in 0..17 {
                img.set(x, y, [(x * 15) as u8, (y * 28) as u8, ((x * y) % 256) as u8, (255 - x * 3) as u8]);
            }
        }
        let png = encode_rgba(&img);
        assert_eq!(decode_rgba(&png), Some(img));
        let g = Gray { w: 5, h: 3, data: (0..15).map(|v| v * 17).collect() };
        assert_eq!(decode_gray(&encode_gray(&g)), Some(g));
        for s in ["", "a", "ab", "abc", "abcd", "hello world!"] {
            assert_eq!(unbase64(&base64(s.as_bytes())).unwrap(), s.as_bytes());
        }
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert!(decode(b"not a png").is_none());
    }

    /// A picture shrunk in several strips is one whole zlib stream, checksum included, and Windows reads it too.
    #[test]
    fn a_large_picture_is_shrunk_in_strips() {
        let (w, h) = (1100u32, 977u32);
        let mut img = Img::new(w, h);
        let mut seed = 7u32;
        for (i, v) in img.data.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let x = i as u32 % w;
            *v = [(x / 5) as u8, (i as u32 / w / 4) as u8, (seed >> 28) as u8, if x < 40 { 90 } else { 255 }];
        }
        let png = encode_rgba(&img);
        let (mut at, mut z, mut parts) = (8, vec![], 0);
        while at < png.len() {
            let len = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
            if &png[at + 4..at + 8] == b"IDAT" {
                z.extend_from_slice(&png[at + 8..at + 8 + len]);
                parts += 1;
            }
            at += len + 12;
        }
        assert!(parts > 3, "{parts}");
        // (this one checks the sum at the end, `decode` does not have to)
        let raw = miniz_oxide::inflate::decompress_to_vec_zlib(&z).unwrap();
        assert_eq!(raw.len(), (w as usize * 4 + 1) * h as usize);
        assert_eq!(z[z.len() - 4..], adler(&raw).to_be_bytes());
        assert_eq!(decode_rgba(&png).as_ref(), Some(&img));
        assert_eq!(crate::wic::decode_bytes(&png, 8192).unwrap().data, img.data);
        // hardly larger than in one piece
        let whole = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6).len();
        assert!(z.len() < whole + whole / 50, "{} {whole}", z.len());
    }

    fn png_of(ihdr: &[u8], raw: &[u8]) -> Vec<u8> {
        let t = crc_table();
        let mut out = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        chunk(&mut out, &t, b"IHDR", ihdr);
        chunk(&mut out, &t, b"IDAT", &miniz_oxide::deflate::compress_to_vec_zlib(raw, 9));
        chunk(&mut out, &t, b"IEND", &[]);
        out
    }

    /// R1: a damaged or hostile picture inside a project is refused, never read past its end or blown up.
    #[test]
    fn bad_pictures_are_refused() {
        // IHDR shorter than 13 bytes
        assert!(decode(&png_of(&[0, 0, 0, 2, 0, 0, 0, 2], &[0; 16])).is_none());
        assert!(decode(&png_of(&[], &[0; 16])).is_none());
        // a header asking for 100 000 x 100 000 pixels
        let mut big = Vec::new();
        big.extend_from_slice(&100_000u32.to_be_bytes());
        big.extend_from_slice(&100_000u32.to_be_bytes());
        big.extend_from_slice(&[8, 6, 0, 0, 0]);
        assert!(decode(&png_of(&big, &[0; 64])).is_none());
        // sizes whose product does not fit
        let mut huge = Vec::new();
        huge.extend_from_slice(&u32::MAX.to_be_bytes());
        huge.extend_from_slice(&u32::MAX.to_be_bytes());
        huge.extend_from_slice(&[8, 6, 0, 0, 0]);
        assert!(decode(&png_of(&huge, &[0; 64])).is_none());
        // a 2 x 2 picture whose data inflates to 64 MB: read no further than the 2 x 2 it declares
        let mut small = Vec::new();
        small.extend_from_slice(&2u32.to_be_bytes());
        small.extend_from_slice(&2u32.to_be_bytes());
        small.extend_from_slice(&[8, 0, 0, 0, 0]);
        let bomb = png_of(&small, &vec![0u8; 64 << 20]);
        assert!(bomb.len() < 200_000);
        assert_eq!(decode(&bomb).map(|d| d.3.len()), Some(4));
    }
}
