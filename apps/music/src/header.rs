//! A look at a sound file's header before it is given to the decoder: a file cut or damaged there (a sample rate of
//! zero, no channel) is refused with a message like any other unreadable song. Symphonia (used as it is) takes such
//! numbers as they come.

use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
};
use symphonia::core::io::MediaSource;

/// Rates a sound can have (samples a second). Real files go from 8 000 to 768 000.
const RATES: std::ops::RangeInclusive<u32> = 1_000..=1_536_000;
/// How far into the file a header may start, after its ID3 tag.
const WINDOW: usize = 1 << 20;

pub fn good_rate(rate: u32) -> bool {
    RATES.contains(&rate)
}

fn bad(what: &str) -> Result<(), String> {
    Err(format!("damaged file ({what})"))
}

fn le16(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}
fn le32(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}
fn be16(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(i..i + 2)?.try_into().ok()?))
}
fn be32(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

/// The whole part of an 80-bit number, as AIFF writes its sample rate.
fn extended(b: &[u8]) -> Option<u32> {
    let exp = be16(b, 0)?;
    let mantissa = u64::from_be_bytes(b.get(2..10)?.try_into().ok()?);
    if exp & 0x8000 != 0 {
        return Some(0);
    }
    let shift = 16383 + 63 - exp as i32;
    Some(match shift {
        0..=63 => (mantissa >> shift).min(u32::MAX as u64) as u32,
        s if s < 0 => u32::MAX,
        _ => 0,
    })
}

/// Reads up to `n` bytes at `at`.
fn part(f: &mut (impl Read + Seek), at: u64, n: usize) -> std::io::Result<Vec<u8>> {
    f.seek(SeekFrom::Start(at))?;
    let mut v = Vec::new();
    f.by_ref().take(n as u64).read_to_end(&mut v)?;
    Ok(v)
}

/// Where the sound may start: after the ID3v2 tags at the start.
fn after_tags(f: &mut (impl Read + Seek)) -> std::io::Result<u64> {
    let mut at = 0u64;
    for _ in 0..8 {
        let h = part(f, at, 10)?;
        if h.len() < 10 || !h.starts_with(b"ID3") {
            break;
        }
        let size = h[6..10].iter().fold(0u64, |s, b| s << 7 | (*b & 0x7f) as u64);
        at += 10 + size + if h[5] & 0x10 != 0 { 10 } else { 0 };
    }
    Ok(at)
}

/// The chunks of a RIFF or AIFF file from `at` (a chunk: 4 letters, a length, its content, padded to an even length).
/// `each` gets (name, the start of the content, where the length is written) and says when to stop.
fn chunks(f: &mut (impl Read + Seek), mut at: u64, big: bool, mut each: impl FnMut(&[u8], &[u8], u64) -> Option<Result<(), String>>) -> Result<(), String> {
    for _ in 0..4096 {
        let Ok(b) = part(f, at, 8 + 64) else { return Ok(()) };
        let Some(len) = (if big { be32(&b, 4) } else { le32(&b, 4) }) else { return Ok(()) };
        let body = &b[8..b.len().min(8 + len as usize)];
        if let Some(r) = each(&b[..4], body, at + 4) {
            return r;
        }
        at += 8 + len as u64 + (len as u64 & 1);
    }
    Ok(())
}

fn wave(f: &mut (impl Read + Seek), at: u64) -> Result<(), String> {
    chunks(f, at + 12, false, |name, b, _| {
        if name == b"data" {
            return Some(Ok(()));
        }
        if name != b"fmt " {
            return None;
        }
        let (Some(kind), Some(ch), Some(rate), Some(block)) = (le16(b, 0), le16(b, 2), le32(b, 4), le16(b, 12)) else { return Some(bad("no format")) };
        let head = match kind {
            2 => 7 * ch as u32,
            0x11 => 4 * ch as u32,
            _ => 1,
        };
        Some(if !(1..=64).contains(&ch) {
            bad("channels")
        } else if !good_rate(rate) {
            bad("sample rate")
        } else if (block as u32) < head {
            bad("block size")
        } else {
            Ok(())
        })
    })
}

/// Where the length of the sound is written.
fn aiff(f: &mut (impl Read + Seek), at: u64) -> Result<Option<u64>, String> {
    let (mut known, mut sound) = (false, None);
    chunks(f, at + 12, true, |name, b, len_at| {
        if name == b"SSND" {
            // (the format always comes first: a sound before it could not be read)
            sound = Some(len_at);
            return Some(if known { Ok(()) } else { bad("no format") });
        }
        if name != b"COMM" {
            return None;
        }
        let (Some(ch), Some(bits), Some(rate)) = (be16(b, 0), be16(b, 6), b.get(8..18).and_then(extended)) else { return Some(bad("no format")) };
        Some(if !(1..=64).contains(&ch) {
            bad("channels")
        } else if !(8..=64).contains(&bits) {
            bad("sample size")
        } else if !good_rate(rate) {
            bad("sample rate")
        } else {
            known = true;
            return None;
        })
    })?;
    Ok(sound)
}

/// The boxes of an MP4 between `at` and `end`: (name, content start, content end).
fn boxes(f: &mut (impl Read + Seek), mut at: u64, end: u64) -> Vec<([u8; 4], u64, u64)> {
    let mut out = Vec::new();
    while at + 8 <= end && out.len() < 4096 {
        let Ok(h) = part(f, at, 16) else { break };
        let Some(size) = be32(&h, 0) else { break };
        let name = [h[4], h[5], h[6], h[7]];
        let (head, size) = match size {
            0 => (8, end - at),
            1 => match h.get(8..16) {
                Some(b) => (16, u64::from_be_bytes(b.try_into().unwrap_or_default())),
                None => break,
            },
            s => (8, s as u64),
        };
        let Some(stop) = at.checked_add(size).filter(|_| size >= head) else { break };
        out.push((name, at + head, stop.min(end)));
        at = stop;
    }
    out
}

fn mp4(f: &mut (impl Read + Seek), at: u64) -> Result<(), String> {
    let end = f.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
    let inside = |f: &mut _, v: Vec<([u8; 4], u64, u64)>, name: &[u8; 4]| -> Vec<([u8; 4], u64, u64)> {
        v.into_iter().filter(|b| &b.0 == name).flat_map(|b| boxes(f, b.1, b.2)).collect()
    };
    let top = boxes(f, at, end);
    let moov = inside(f, top, b"moov");
    let trak = inside(f, moov, b"trak");
    let mdia = inside(f, trak, b"mdia");
    for (_, from, _) in mdia.into_iter().filter(|b| &b.0 == b"mdhd") {
        let b = part(f, from, 24).map_err(|e| e.to_string())?;
        if be32(&b, if b.first() == Some(&1) { 20 } else { 12 }).is_none_or(|t| t == 0) {
            return bad("time scale");
        }
    }
    Ok(())
}

/// Err: the header says something no sound can be. Ok: nothing wrong seen (the decoder says the rest); for an AIFF,
/// where the length of its sound is written.
fn check(f: &mut (impl Read + Seek)) -> Result<Option<u64>, String> {
    let mut sound = None;
    let io = |e: std::io::Error| e.to_string();
    let from = after_tags(f).map_err(io)?;
    let b = part(f, from, WINDOW + 12).map_err(io)?;
    // (the decoder looks for a header in the same way: the first one it knows, wherever it starts)
    for i in 0..b.len().saturating_sub(11) {
        let at = from + i as u64;
        match &b[i..i + 4] {
            b"RIFF" if &b[i + 8..i + 12] == b"WAVE" => wave(f, at)?,
            b"FORM" if matches!(&b[i + 8..i + 12], b"AIFF" | b"AIFC") => {
                let s = aiff(f, at)?;
                sound = sound.or(s);
            }
            _ if &b[i + 4..i + 8] == b"ftyp" => mp4(f, at)?,
            _ => {}
        }
    }
    Ok(sound)
}

/// A sound file for the decoder, its header checked.
pub fn source(mut f: File) -> Result<Box<dyn MediaSource>, String> {
    let io = |e: std::io::Error| e.to_string();
    let sound = check(&mut f)?;
    // an AIFF counts 8 bytes that are not sound in the length of its sound; Symphonia takes them for sound and reads 8
    // bytes too far (the start of a tag heard, or the last moments lost): the length is given to it without them
    let len = match sound {
        Some(at) => be32(&part(&mut f, at, 4).map_err(io)?, 0).map(|n| (at, n.saturating_sub(8).to_be_bytes())),
        None => None,
    };
    f.rewind().map_err(io)?;
    Ok(match len {
        Some((at, with)) => Box::new(Corrected { f, pos: 0, at, with }),
        None => Box::new(f),
    })
}

/// A file read as it is, but for 4 bytes.
struct Corrected {
    f: File,
    pos: u64,
    at: u64,
    with: [u8; 4],
}

impl Read for Corrected {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.f.read(buf)?;
        for (i, b) in self.with.iter().enumerate() {
            if let Some(x) = (self.at + i as u64).checked_sub(self.pos).and_then(|k| buf[..n].get_mut(k as usize)) {
                *x = *b;
            }
        }
        self.pos += n as u64;
        Ok(n)
    }
}

impl Seek for Corrected {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.pos = self.f.seek(to)?;
        Ok(self.pos)
    }
}

impl MediaSource for Corrected {
    fn is_seekable(&self) -> bool {
        true
    }
    fn byte_len(&self) -> Option<u64> {
        self.f.metadata().ok().map(|m| m.len())
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::Cursor;

    /// A 16-bit WAV of silence whose header says these numbers.
    pub fn wav(rate: u32, channels: u16, block: u16, frames: usize) -> Vec<u8> {
        let data = vec![0u8; frames * block.max(1) as usize];
        let mut w = b"RIFF".to_vec();
        w.extend((36 + data.len() as u32).to_le_bytes());
        w.extend_from_slice(b"WAVEfmt ");
        w.extend(16u32.to_le_bytes());
        w.extend(1u16.to_le_bytes());
        w.extend(channels.to_le_bytes());
        w.extend(rate.to_le_bytes());
        w.extend(rate.wrapping_mul(block as u32).to_le_bytes());
        w.extend(block.to_le_bytes());
        w.extend(16u16.to_le_bytes());
        w.extend_from_slice(b"data");
        w.extend((data.len() as u32).to_le_bytes());
        w.extend(data);
        w
    }

    /// A 16-bit AIFF; `rate`: the 80-bit number as written.
    pub fn aiff(rate: [u8; 10], channels: u16, samples: &[i16]) -> Vec<u8> {
        let mut comm = channels.to_be_bytes().to_vec();
        comm.extend((samples.len() as u32 / channels.max(1) as u32).to_be_bytes());
        comm.extend(16u16.to_be_bytes());
        comm.extend(rate);
        let mut ssnd = vec![0u8; 8];
        samples.iter().for_each(|s| ssnd.extend(s.to_be_bytes()));
        let mut body = b"AIFF".to_vec();
        for (name, c) in [(b"COMM", comm), (b"SSND", ssnd)] {
            body.extend_from_slice(name);
            body.extend((c.len() as u32).to_be_bytes());
            body.extend(c);
        }
        let mut w = b"FORM".to_vec();
        w.extend((body.len() as u32).to_be_bytes());
        w.extend(body);
        w
    }

    /// 44 100 as an 80-bit number.
    pub const R44100: [u8; 10] = [0x40, 0x0e, 0xac, 0x44, 0, 0, 0, 0, 0, 0];

    fn bx(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut v = (body.len() as u32 + 8).to_be_bytes().to_vec();
        v.extend_from_slice(name);
        v.extend_from_slice(body);
        v
    }

    fn m4a(scale: u32) -> Vec<u8> {
        let mut mdhd = vec![0u8; 12];
        mdhd.extend(scale.to_be_bytes());
        mdhd.extend([0; 8]);
        let trak = bx(b"trak", &bx(b"mdia", &bx(b"mdhd", &mdhd)));
        [bx(b"ftyp", b"M4A \0\0\0\0"), bx(b"mdat", &[0; 100]), bx(b"moov", &trak)].concat()
    }

    #[test]
    fn numbers_no_sound_has_are_refused() {
        let ok = |b: Vec<u8>| check(&mut Cursor::new(b)).is_ok();
        assert!(ok(wav(44_100, 2, 4, 100)) && ok(wav(8_000, 1, 2, 0)));
        assert!(!ok(wav(0, 2, 4, 100)), "rate 0");
        assert!(!ok(wav(u32::MAX, 2, 4, 100)), "rate too high");
        assert!(!ok(wav(44_100, 0, 4, 100)), "no channel");
        assert!(!ok(wav(44_100, 2, 0, 100)), "blocks of nothing");
        assert!(ok(aiff(R44100, 2, &[0; 200])));
        assert_eq!(extended(&R44100), Some(44_100));
        assert!(!ok(aiff([0; 10], 2, &[0; 200])) && !ok(aiff([0xff; 10], 2, &[0; 200])) && !ok(aiff(R44100, 0, &[0; 200])));
        assert!(ok(m4a(44_100)) && !ok(m4a(0)));
        // behind a tag, or after bytes that are nothing
        let tag = [b"ID3\x04\0\0\0\0\0\x05".to_vec(), vec![0; 5]].concat();
        assert!(!ok([tag.clone(), wav(0, 2, 4, 9)].concat()) && ok([tag, wav(44_100, 2, 4, 9)].concat()));
        assert!(!ok([vec![7; 999], wav(0, 2, 4, 9)].concat()));
        // anything else is the decoder's business, however short
        for n in 0..48 {
            assert!(ok(wav(44_100, 2, 4, 9)[..n].to_vec()) || (20..44).contains(&n), "{n}");
        }
        assert!(ok(Vec::new()) && ok(b"OggS".to_vec()) && ok(vec![0xff; 5000]));
    }
}
