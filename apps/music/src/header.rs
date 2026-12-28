//! A look at a sound file's header before it is given to the decoder: a file cut or damaged there (a sample rate of
//! zero, no channel, a table longer than the file) is refused with a message like any other unreadable song. Symphonia
//! (used as it is) takes such numbers as they come. What is not understood here is left to the decoder.

use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
};
use symphonia::core::io::MediaSource;

/// Rates a sound can have (samples a second). Real files go from 8 000 to 768 000.
const RATES: std::ops::RangeInclusive<u32> = 1_000..=1_536_000;
/// How far into the file a header may start, after its ID3 tag.
const WINDOW: usize = 1 << 20;
/// Boxes looked at in one place of an MP4 (a mix of ten hours in pieces of ten seconds has some 7 000).
const BOXES: usize = 1 << 16;
/// How far the setup of an Ogg Vorbis file is looked for (its cover is before it).
const SETUP_WITHIN: u64 = 64 << 20;
/// Numbers all the codebooks of a Vorbis file may unpack to (real ones: under a million).
const NUMBERS: u64 = 1 << 26;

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

/// 4 bytes given to the decoder in place of those of the file.
type Patch = (u64, [u8; 4]);

/// A box of an MP4: where it starts, its content (cut where the box around it ends), and the length its content is said
/// to have (0: "to the end").
struct Bx {
    name: [u8; 4],
    at: u64,
    from: u64,
    to: u64,
    len: u64,
}

impl Bx {
    fn room(&self) -> u64 {
        self.to - self.from
    }
    /// Its content is not there whole, or shorter than `least`.
    fn short(&self, least: u64) -> bool {
        self.len < least || self.len > self.room()
    }
}

/// The boxes between `at` and `end`, up to the first one of `until`.
fn boxes(f: &mut (impl Read + Seek), mut at: u64, end: u64, until: &[&[u8; 4]]) -> Vec<Bx> {
    let mut out = Vec::new();
    while at.checked_add(8).is_some_and(|x| x <= end) && out.len() < BOXES {
        let Ok(h) = part(f, at, 16) else { break };
        let Some(size) = be32(&h, 0) else { break };
        let Some(name) = h.get(4..8).and_then(|b| <[u8; 4]>::try_from(b).ok()) else { break };
        if until.contains(&&name) {
            break;
        }
        let (head, size, len) = match size {
            0 => (8, end - at, 0),
            1 => match h.get(8..16) {
                Some(b) => {
                    let n = u64::from_be_bytes(b.try_into().unwrap_or_default());
                    (16, n, n.saturating_sub(16))
                }
                None => break,
            },
            s => (8, s as u64, (s as u64).saturating_sub(8)),
        };
        let Some(stop) = at.checked_add(size).filter(|_| size >= head) else { break };
        out.push(Bx { name, at, from: at + head, to: stop.min(end).max(at + head), len });
        at = stop;
    }
    out
}

/// What the boxes of this name hold (after `skip` bytes that are not boxes).
fn within(f: &mut (impl Read + Seek), of: &[Bx], name: &[u8; 4], skip: u64) -> Vec<Bx> {
    of.iter().filter(|b| &b.name == name).flat_map(|b| boxes(f, b.from + skip, b.to, &[])).collect()
}

/// The sample entries that are sounds for the decoder.
const SOUNDS: [&[u8; 4]; 16] =
    [b"mp4a", b"alac", b"fLaC", b"Opus", b".mp3", b"lpcm", b"wave", b"alaw", b"ulaw", b"raw ", b"sowt", b"twos", b"in24", b"in32", b"fl32", b"fl64"];

/// How the sound of a track is coded (the first entry: the decoder reads no other).
fn sample_entry(f: &mut (impl Read + Seek), stsd: &Bx) -> Result<(), String> {
    let entries = boxes(f, stsd.from + 8, stsd.to, &[]);
    let Some(e) = entries.first().filter(|e| SOUNDS.contains(&&e.name)) else { return Ok(()) };
    let Some(version) = part(f, e.from, 10).ok().and_then(|b| be16(&b, 8)) else { return Ok(()) };
    let fixed = match version {
        0 => 28,
        1 => 44,
        2 => 64,
        _ => return Ok(()),
    };
    if e.short(fixed) || (&e.name == b"lpcm" && version < 2) {
        return bad("format");
    }
    let mut inner = boxes(f, e.from + fixed, e.to, &[]);
    let wave = within(f, &inner, b"wave", 0);
    inner.retain(|_| &e.name == b"mp4a");
    for b in inner.iter().chain(&wave).filter(|b| &b.name == b"esds") {
        descriptors(&part(f, b.from, b.room().min(1 << 20) as usize).map_err(|e| e.to_string())?)?;
    }
    Ok(())
}

/// The description of an AAC sound: a list of (kind, length, content), one of kind 3 among them.
fn descriptors(b: &[u8]) -> Result<(), String> {
    let mut i = 4;
    while b.len().saturating_sub(i) > 2 {
        if b[i] == 3 {
            return Ok(());
        }
        i += 1;
        let mut len = 0usize;
        for _ in 0..4 {
            let Some(x) = b.get(i) else { return bad("format") };
            i += 1;
            len = len << 7 | (x & 0x7f) as usize;
            if x & 0x80 == 0 {
                break;
            }
        }
        i += len;
    }
    bad("format")
}

/// A table of a track holds the entries it says it has.
fn table(f: &mut (impl Read + Seek), b: &Bx) -> Result<(), String> {
    let (head, entry) = match &b.name {
        b"stts" | b"co64" => (8, 8),
        b"stsc" => (8, 12),
        b"stco" => (8, 4),
        b"stsz" => (12, 4),
        _ => return Ok(()),
    };
    let Ok(h) = part(f, b.from, 12) else { return Ok(()) };
    // (samples all of one size: no entry follows)
    if &b.name == b"stsz" && be32(&h, 4) != Some(0) {
        return Ok(());
    }
    let count = be32(&h, head as usize - 4).unwrap_or(0) as u64;
    if count * entry > b.room().saturating_sub(head) { bad("tables") } else { Ok(()) }
}

/// The samples of a piece of a fragmented MP4: what is said of the first one alone is there.
fn run(f: &mut (impl Read + Seek), b: &Bx) -> Result<(), String> {
    let Ok(h) = part(f, b.from, 16) else { return Ok(()) };
    let (Some(flags), Some(count)) = (be32(&h, 0), be32(&h, 4)) else { return Ok(()) };
    if flags & 4 == 0 || count == 0 {
        return Ok(());
    }
    let first = be32(&h, if flags & 1 != 0 { 12 } else { 8 }).unwrap_or(0);
    if (first & 4 != 0 && flags & 0x100 == 0) || (first & 0x200 != 0 && flags & 0x200 == 0) { bad("fragment") } else { Ok(()) }
}

/// `top`: the outer boxes. A list of tags with a broken value is hidden from the decoder (`patches`), which only needs
/// the sound: the song plays all the same.
fn mp4(f: &mut (impl Read + Seek), top: &[Bx], patches: &mut Vec<Patch>) -> Result<(), String> {
    let moov = within(f, top, b"moov", 0);
    let trak = within(f, &moov, b"trak", 0);
    let mdia = within(f, &trak, b"mdia", 0);
    for b in &mdia {
        if &b.name == b"mdhd" {
            let h = part(f, b.from, 24).map_err(|e| e.to_string())?;
            if be32(&h, if h.first() == Some(&1) { 20 } else { 12 }).is_none_or(|t| t == 0) {
                return bad("time scale");
            }
        } else if &b.name == b"hdlr" && b.short(24) {
            return bad("track");
        }
    }
    let minf = within(f, &mdia, b"minf", 0);
    for b in within(f, &minf, b"stbl", 0) {
        if &b.name == b"stsd" { sample_entry(f, &b)? } else { table(f, &b)? }
    }
    let moof = within(f, top, b"moof", 0);
    for b in within(f, &moof, b"traf", 0).iter().filter(|b| &b.name == b"trun") {
        run(f, b)?;
    }
    let udta = within(f, &moov, b"udta", 0);
    let mut lists = within(f, &udta, b"meta", 4);
    lists.extend(within(f, top, b"meta", 4));
    for l in lists.iter().filter(|b| &b.name == b"ilst") {
        let broken = boxes(f, l.from, l.to, &[]).iter().any(|tag| {
            boxes(f, tag.from, tag.to, &[]).iter().any(|v| match &v.name {
                b"data" => v.short(8),
                b"mean" | b"name" => v.short(4),
                _ => false,
            })
        });
        if broken {
            patches.push((l.at + 4, *b"free"));
        }
    }
    Ok(())
}

/// The bits of a Vorbis header, the lowest of each byte first.
struct Bits<'a> {
    b: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    /// The next `n` bits (32 at most). None: past the end.
    fn get(&mut self, n: usize) -> Option<u32> {
        if self.at + n > self.b.len() * 8 {
            return None;
        }
        let from = self.at / 8;
        let v = self.b[from..self.b.len().min(from + 5)].iter().rev().fold(0u64, |v, x| v << 8 | *x as u64);
        let v = (v >> (self.at % 8)) & ((1u64 << n) - 1);
        self.at += n;
        Some(v as u32)
    }
    fn left(&self) -> u64 {
        (self.b.len() * 8 - self.at) as u64
    }
}

/// How many bits a number takes.
fn ilog(x: u32) -> u32 {
    32 - x.leading_zeros()
}

/// How many numbers a codebook of the first kind has, counted as the decoder does. None: no count fits this book.
fn lattice(entries: u32, dims: u32) -> Option<u32> {
    let v = (entries as f32).powf(1.0 / dims as f32).floor() as u32;
    (v.wrapping_pow(dims) <= entries && v.wrapping_add(1).wrapping_pow(dims) > entries).then_some(v)
}

/// The codebooks of a Vorbis setup. Some(false): one of them cannot be. None: not read to the end, the decoder says why.
fn codebooks(b: &[u8]) -> Option<bool> {
    let mut b = Bits { b, at: 0 };
    let mut numbers = 0u64;
    for _ in 0..b.get(8)? + 1 {
        if b.get(24)? != 0x564342 {
            return None;
        }
        let (dims, entries) = (b.get(16)?, b.get(24)?);
        // (the limit of the format's own library)
        if dims == 0 || ilog(dims) + ilog(entries) > 24 {
            return Some(false);
        }
        if b.get(1)? == 1 {
            // (as many entries of each length, the lengths going up)
            let (mut done, mut len) = (0u32, b.get(5)? + 1);
            while done < entries {
                let n = b.get(ilog(entries - done) as usize)?;
                done += n;
                if done > entries {
                    return None;
                }
                if n > 0 && len > 32 {
                    return Some(false);
                }
                len += 1;
            }
        } else if b.get(1)? == 1 {
            for _ in 0..entries {
                if b.get(1)? == 1 {
                    b.get(5)?;
                }
            }
        } else {
            let all = entries as u64 * 5;
            if all > b.left() {
                return None;
            }
            b.at += all as usize;
        }
        let kind = b.get(4)?;
        if kind == 0 {
            continue;
        }
        if kind > 2 {
            return None;
        }
        b.get(32)?;
        b.get(32)?;
        let bits = b.get(4)? as u64 + 1;
        b.get(1)?;
        let values = if kind == 2 {
            entries as u64 * dims as u64
        } else {
            match lattice(entries, dims) {
                Some(n) => n as u64,
                None => return Some(false),
            }
        };
        if values * bits > b.left() {
            return Some(false);
        }
        b.at += (values * bits) as usize;
        numbers += entries as u64 * dims as u64;
        if numbers > NUMBERS {
            return Some(false);
        }
    }
    Some(true)
}

const VORBIS: &[u8] = b"\x01vorbis";
const SETUP: &[u8] = b"\x05vorbis";

/// The Vorbis sounds of an Ogg file: their setup (the third packet of each) is put together from its pages.
fn ogg(f: &mut (impl Read + Seek), at: u64) -> Result<(), String> {
    let mut pos = at;
    // (the sounds whose setup is still to come: their number, the packet being put together)
    let mut open: Vec<(u32, Vec<u8>)> = Vec::new();
    while pos < at + SETUP_WITHIN {
        let Ok(p) = part(f, pos, 27 + 255 + 255 * 255) else { return Ok(()) };
        if p.len() < 27 {
            return Ok(());
        }
        if !p.starts_with(b"OggS") {
            pos += p.windows(4).position(|w| w == b"OggS").unwrap_or(p.len() - 3) as u64;
            continue;
        }
        let (flags, serial) = (p[5], le32(&p, 14).unwrap_or(0));
        let mut from = 27 + p[26] as usize;
        let Some(sizes) = p.get(27..from) else { return Ok(()) };
        let size: usize = sizes.iter().map(|x| *x as usize).sum();
        let Some(body) = p.get(from..from + size) else { return Ok(()) };
        if flags & 2 != 0 {
            if body.starts_with(VORBIS) {
                open.push((serial, Vec::new()));
            }
        } else if let Some(i) = open.iter().position(|s| s.0 == serial) {
            let packet = &mut open[i].1;
            if flags & 1 == 0 {
                packet.clear();
            }
            let mut read = false;
            for n in sizes {
                // (of the other packets, only how they start)
                if packet.len() < SETUP.len() || packet.starts_with(SETUP) {
                    packet.extend_from_slice(&p[from..from + *n as usize]);
                }
                from += *n as usize;
                if *n < 255 {
                    if let Some(books) = packet.strip_prefix(SETUP) {
                        if codebooks(books) == Some(false) {
                            return bad("codebook");
                        }
                        read = true;
                        break;
                    }
                    packet.clear();
                }
            }
            if read {
                open.remove(i);
            }
        }
        // (the first pages of all its sounds come first)
        if flags & 2 == 0 && open.is_empty() {
            return Ok(());
        }
        pos += (27 + sizes.len() + size) as u64;
    }
    Ok(())
}

/// Err: the header says something no sound can be. Ok: nothing wrong seen (the decoder says the rest); what the decoder
/// is to read otherwise than it is written.
fn check(f: &mut (impl Read + Seek)) -> Result<Vec<Patch>, String> {
    let mut patches = Vec::new();
    let mut sound = None;
    let mut pages = false;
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
            b"OggS" if !pages => {
                pages = true;
                ogg(f, at)?;
            }
            _ if &b[i + 4..i + 8] == b"ftyp" => {
                let end = f.seek(SeekFrom::End(0)).map_err(io)?;
                let top = boxes(f, at, end, &[]);
                mp4(f, &top, &mut patches)?;
            }
            _ => {}
        }
    }
    // an AIFF counts 8 bytes that are not sound in the length of its sound; Symphonia takes them for sound and reads 8
    // bytes too far (the start of a tag heard, or the last moments lost): the length is given to it without them
    if let Some(at) = sound
        && let Some(n) = be32(&part(f, at, 4).map_err(io)?, 0)
    {
        patches.push((at, n.saturating_sub(8).to_be_bytes()));
    }
    Ok(patches)
}

/// The start of a song still arriving, read no further than the decoder must read it to begin: the MP4 boxes before the
/// first sound (`f` waits for what is not there yet).
pub fn check_start(f: &mut (impl Read + Seek)) -> Result<(), String> {
    if part(f, 0, 8).is_ok_and(|b| b.ends_with(b"ftyp")) {
        let top = boxes(f, 0, u64::MAX, &[b"mdat", b"moof"]);
        mp4(f, &top, &mut Vec::new())?;
    }
    f.rewind().map_err(|e| e.to_string())
}

/// A sound file for the decoder, its header checked.
pub fn source(mut f: File) -> Result<Box<dyn MediaSource>, String> {
    let io = |e: std::io::Error| e.to_string();
    let patches = check(&mut f)?;
    f.rewind().map_err(io)?;
    Ok(if patches.is_empty() { Box::new(f) } else { Box::new(Corrected { f, pos: 0, patches }) })
}

/// A file read as it is, but for a few bytes.
struct Corrected {
    f: File,
    pos: u64,
    patches: Vec<Patch>,
}

impl Read for Corrected {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.f.read(buf)?;
        for (at, with) in &self.patches {
            for (i, b) in with.iter().enumerate() {
                if let Some(x) = (at + i as u64).checked_sub(self.pos).and_then(|k| buf[..n].get_mut(k as usize)) {
                    *x = *b;
                }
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

    /// The parts of an M4A a test may write otherwise.
    struct M4a {
        scale: u32,
        hdlr: Vec<u8>,
        /// The whole sample entry, and the tables after it.
        entry: Vec<u8>,
        tables: Vec<Vec<u8>>,
        /// What follows the track in `moov`, and what follows `moov`.
        more: Vec<u8>,
        after: Vec<u8>,
    }

    /// The description of an AAC sound (44 100, stereo).
    const ESDS: &[u8] = &[0, 0, 0, 0, 3, 25, 0, 0, 0, 4, 17, 0x40, 0x15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 5, 2, 0x12, 0x10, 6, 1, 2];

    /// A sample entry of this version, with these boxes in it.
    fn entry(name: &[u8; 4], version: u16, inner: &[u8]) -> Vec<u8> {
        let mut b = vec![0, 0, 0, 0, 0, 0, 0, 1];
        b.extend(version.to_be_bytes());
        b.extend([0; 6]);
        b.extend([0, 2, 0, 16, 0, 0, 0, 0, 0xac, 0x44, 0, 0]);
        b.extend(vec![0; [0, 16, 36][version as usize]]);
        b.extend(inner);
        bx(name, &b)
    }

    /// A table: what comes before its count, the count said, the entries there.
    fn tab(name: &[u8; 4], before: &[u8], count: u32, entries: &[u8]) -> Vec<u8> {
        bx(name, &[&[0, 0, 0, 0], before, &count.to_be_bytes()[..], entries].concat())
    }

    impl Default for M4a {
        /// One packet of 1024 samples.
        fn default() -> M4a {
            M4a {
                scale: 44_100,
                hdlr: [&[0u8; 8][..], b"soun", &[0; 12]].concat(),
                entry: entry(b"mp4a", 0, &bx(b"esds", ESDS)),
                tables: vec![
                    tab(b"stts", &[], 1, &[0, 0, 0, 1, 0, 0, 4, 0]),
                    tab(b"stsc", &[], 1, &[0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1]),
                    tab(b"stsz", &[0; 4], 1, &[0, 0, 0, 9]),
                    tab(b"stco", &[], 1, &[0, 0, 0, 28]),
                ],
                more: Vec::new(),
                after: Vec::new(),
            }
        }
    }

    impl M4a {
        fn bytes(&self) -> Vec<u8> {
            let mut mdhd = vec![0u8; 12];
            mdhd.extend(self.scale.to_be_bytes());
            mdhd.extend(1024u32.to_be_bytes());
            mdhd.extend([0; 4]);
            let stsd = bx(b"stsd", &[&[0, 0, 0, 0, 0, 0, 0, 1], &self.entry[..]].concat());
            let stbl = bx(b"stbl", &[stsd, self.tables.concat()].concat());
            let mdia = bx(b"mdia", &[bx(b"mdhd", &mdhd), bx(b"hdlr", &self.hdlr), bx(b"minf", &stbl)].concat());
            let trak = bx(b"trak", &[bx(b"tkhd", &[0; 84]), mdia].concat());
            let mut mvhd = vec![0u8; 100];
            mvhd[12..16].copy_from_slice(&1000u32.to_be_bytes());
            let moov = bx(b"moov", &[bx(b"mvhd", &mvhd), trak, self.more.clone()].concat());
            [bx(b"ftyp", b"M4A \0\0\0\0"), bx(b"mdat", &[0; 100]), moov, self.after.clone()].concat()
        }
    }

    /// The sum an Ogg page carries of itself.
    fn ogg_sum(page: &[u8]) -> u32 {
        page.iter().fold(0u32, |c, b| (0..8).fold(c ^ (*b as u32) << 24, |c, _| if c >> 31 == 1 { c << 1 ^ 0x04c1_1db7 } else { c << 1 }))
    }

    /// An Ogg page of one packet or two (`sizes`: how each is cut).
    fn page(flags: u8, no: u32, packets: &[&[u8]]) -> Vec<u8> {
        let mut sizes = Vec::new();
        for p in packets {
            sizes.extend(vec![255u8; p.len() / 255]);
            sizes.push((p.len() % 255) as u8);
        }
        let mut b = b"OggS\0".to_vec();
        b.push(flags);
        b.extend([0; 8]);
        b.extend(7u32.to_le_bytes());
        b.extend(no.to_le_bytes());
        b.extend([0; 4]);
        b.push(sizes.len() as u8);
        b.extend(sizes);
        b.extend(packets.concat());
        let sum = ogg_sum(&b);
        b[22..26].copy_from_slice(&sum.to_le_bytes());
        b
    }

    /// An Ogg Vorbis file whose setup has a good codebook, then this one: (number, its bits), the lowest first.
    fn ogg_book(bits: &[(u64, u32)]) -> Vec<u8> {
        let good = [(0x564342, 24), (1, 16), (2, 24), (0, 1), (0, 1), (0, 5), (0, 5), (0, 4)];
        let (mut setup, mut n) = (SETUP.to_vec(), 0);
        for (v, len) in [(1, 8)].iter().chain(&good).chain(bits).chain(&[(0, 64)]) {
            for i in 0..*len {
                if n % 8 == 0 {
                    setup.push(0);
                }
                *setup.last_mut().unwrap() |= ((v >> i & 1) as u8) << (n % 8);
                n += 1;
            }
        }
        let id = [VORBIS, &[0, 0, 0, 0, 2, 0x44, 0xac, 0, 0], &[0; 12], &[0xb8, 1]].concat();
        let words = [&b"\x03vorbis"[..], &[0; 8], &[1]].concat();
        [page(2, 0, &[&id]), page(0, 1, &[&words, &setup]), page(4, 2, &[&[0; 300]])].concat()
    }

    /// A codebook: its dimensions, its entries (each 5 bits long), what follows them.
    fn a_book(dims: u64, entries: u64, more: &[(u64, u32)]) -> Vec<u8> {
        let mut v = vec![(0x564342, 24), (dims, 16), (entries, 24), (0, 1), (0, 1)];
        v.extend(vec![(4, 5); entries.min(4000) as usize]);
        v.extend(more);
        ogg_book(&v)
    }

    /// Files whose header says what cannot be: (what, the file's extension, its bytes).
    pub fn broken() -> Vec<(&'static str, &'static str, Vec<u8>)> {
        let m = |what, f: &dyn Fn(&mut M4a)| {
            let mut a = M4a::default();
            f(&mut a);
            (what, "m4a", a.bytes())
        };
        let zeros = bx(b"esds", &[0; 31]);
        let mut v = vec![
            m("no description", &|a| a.entry = entry(b"mp4a", 0, &zeros)),
            m("no description, version 1", &|a| a.entry = entry(b"mp4a", 1, &zeros)),
            m("no description, in wave", &|a| a.entry = entry(b"mp4a", 1, &bx(b"wave", &zeros))),
            m("description cut", &|a| a.entry = entry(b"mp4a", 0, &bx(b"esds", &[0, 0, 0, 0, 4]))),
            m("lpcm, version 0", &|a| a.entry = entry(b"lpcm", 0, &[])),
            m("lpcm, version 1", &|a| a.entry = entry(b"lpcm", 1, &[])),
            m("short track name", &|a| a.hdlr = vec![0; 20]),
        ];
        for (i, name) in [b"stts", b"stsc", b"stsz", b"stco"].into_iter().enumerate() {
            let before: &[u8] = if name == b"stsz" { &[0; 4] } else { &[] };
            v.push(m("table", &|a| a.tables[i] = tab(name, before, u32::MAX, &[0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1])));
        }
        v.push(m("table", &|a| a.tables[3] = tab(b"co64", &[], u32::MAX, &[0; 8])));
        let numbers = |kind| [(kind, 4), (0, 32), (0, 32), (15, 4), (0, 1)];
        v.push(("no dimension", "ogg", a_book(0, 32, &numbers(1))));
        v.push(("no dimension, kind 2", "ogg", a_book(0, 32, &numbers(2))));
        v.push(("more dimensions than entries", "ogg", a_book(40, 32, &numbers(1))));
        v.push(("more numbers than there are", "ogg", a_book(900, 32, &numbers(2))));
        v.push(("more numbers than any file", "ogg", a_book(65_535, 32, &numbers(2))));
        // (one entry 1 bit long, none 2 to 33 bits long, one of 34)
        let long = [&[(0x564342, 24), (1, 16), (2, 24), (1, 1), (0, 5), (1, 2)][..], &[(0, 1); 32], &[(1, 1), (0, 4)]].concat();
        v.push(("lengths", "ogg", ogg_book(&long)));
        v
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
        assert!(ok(M4a::default().bytes()) && !ok(M4a { scale: 0, ..Default::default() }.bytes()));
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

    #[test]
    fn broken_tables_and_books_are_refused() {
        for (what, _, b) in broken() {
            assert!(check(&mut Cursor::new(b)).is_err(), "{what}");
        }
        // the same said of a song still arriving
        let mut late = M4a::default();
        late.tables[1] = tab(b"stsc", &[], u32::MAX, &[]);
        let b = late.bytes();
        let sound = b.windows(4).position(|w| w == b"mdat").unwrap() - 4;
        let front = [&b[..sound], &b[sound + 108..]].concat();
        assert!(check_start(&mut Cursor::new([&front[..], &[0, 0, 0, 0], b"mdat"].concat())).is_err());
        assert!(check_start(&mut Cursor::new(b)).is_ok(), "nothing is looked at past the first sound");
    }

    /// What real files hold is let through, however unusual.
    #[test]
    fn unusual_files_are_let_through() {
        let ok = |a: M4a| check(&mut Cursor::new(a.bytes())).is_ok_and(|p| p.is_empty());
        // a fragmented file: empty tables, then its pieces
        let run = |flags: u32, first: u32| {
            let trun = bx(b"trun", &[&flags.to_be_bytes()[..], &9u32.to_be_bytes(), &[0; 4], &first.to_be_bytes()].concat());
            bx(b"moof", &bx(b"traf", &trun))
        };
        let empty = || vec![tab(b"stts", &[], 0, &[]), tab(b"stsc", &[], 0, &[]), tab(b"stsz", &[0; 4], 0, &[]), tab(b"stco", &[], 0, &[])];
        assert!(ok(M4a { tables: empty(), after: run(5, 0x0200_0000), ..Default::default() }));
        assert!(ok(M4a { tables: empty(), after: run(0x305, 0x204), ..Default::default() }));
        assert!(!ok(M4a { tables: empty(), after: run(5, 4), ..Default::default() }));
        assert!(!ok(M4a { tables: empty(), after: run(5, 0x200), ..Default::default() }));
        // samples of one size, no place of the chunks, an entry that is no sound
        let mut a = M4a::default();
        a.tables[2] = tab(b"stsz", &[0, 0, 0, 9], u32::MAX, &[]);
        a.tables.pop();
        assert!(ok(a));
        assert!(ok(M4a { entry: bx(b"avc1", &[0xff; 3]), ..Default::default() }));
        assert!(ok(M4a { entry: entry(b"mp4a", 1, &bx(b"wave", &bx(b"esds", ESDS))), ..Default::default() }));
        assert!(ok(M4a { entry: entry(b"mp4a", 2, &bx(b"esds", ESDS)), ..Default::default() }));
        assert!(ok(M4a { entry: entry(b"mp4a", 0, &bx(b"esds", &[&[0, 0, 0, 0, 9, 0x80, 0x80, 1, 7], &ESDS[4..]].concat())), ..Default::default() }));
        for b in [&include_bytes!("testdata/tone.m4a")[..], include_bytes!("testdata/tone.ogg"), include_bytes!("testdata/tone.opus")] {
            assert!(check(&mut Cursor::new(b)).is_ok_and(|p| p.is_empty()));
            assert!(check_start(&mut Cursor::new(b)).is_ok());
            // cut or damaged anywhere: an answer, whatever it is
            for n in (0..b.len()).step_by(b.len() / 97) {
                let _ = check(&mut Cursor::new(&b[..n]));
                let mut c = b.to_vec();
                c[n..(n + 9).min(b.len())].fill(0xff);
                let _ = check(&mut Cursor::new(c));
            }
        }
    }

    /// A broken value among the tags: the list of tags is hidden from the decoder, the sound is read.
    #[test]
    fn broken_tags_do_not_stop_a_song() {
        let tags = |data: &[u8]| {
            let ilst = bx(b"ilst", &bx(b"\xa9nam", &bx(b"data", data)));
            bx(b"udta", &bx(b"meta", &[&[0, 0, 0, 0], &ilst[..]].concat()))
        };
        let good = M4a { more: tags(&[0, 0, 0, 1, 0, 0, 0, 0, b'A']), ..Default::default() }.bytes();
        assert_eq!(check(&mut Cursor::new(good)).unwrap(), []);
        let short = M4a { more: tags(&[0, 0, 0]), ..Default::default() }.bytes();
        let at = short.windows(4).position(|w| w == b"ilst").unwrap() as u64;
        assert_eq!(check(&mut Cursor::new(short)).unwrap(), [(at, *b"free")]);
    }

    #[test]
    fn codebooks_are_counted_as_the_decoder_does() {
        // (a good book of each kind; the rest of the setup is the decoder's business)
        for more in [&[(0, 4)][..], &[(1, 4), (0, 64), (3, 4), (0, 1), (0, 24)], &[(2, 4), (0, 64), (0, 4), (0, 1), (0, 64)]] {
            assert!(check(&mut Cursor::new(a_book(2, 32, more))).is_ok());
        }
        assert_eq!((ilog(0), ilog(1), ilog(4), ilog(u32::MAX)), (0, 1, 3, 32));
        assert_eq!((lattice(81, 4), lattice(80, 4), lattice(1, 1), lattice(0, 3)), (Some(3), Some(2), Some(1), Some(0)));
        assert_eq!(lattice(9, 40), None);
        let mut b = Bits { b: &[0b1010_0101, 0xff, 1], at: 0 };
        assert_eq!((b.get(4), b.get(4), b.get(9), b.left(), b.get(8)), (Some(5), Some(10), Some(0x1ff), 7, None));
    }
}
