//! Reading inside a ZIP without unpacking it: only its list, then the entries asked for, in memory. Nothing is ever
//! written, the names inside are only read (never used as places on the disk), and every size is checked against a
//! limit before and while it is unpacked. An export of several gigabytes (videos in it) is fine: they are not read.

use std::io::{Cursor, Read, Seek, SeekFrom};

/// The most entries looked at.
const MAX_ENTRIES: usize = 50_000;
/// The list of the entries itself.
const MAX_DIR: u64 = 32 << 20;
/// The biggest entry read, once unpacked.
pub const MAX_ENTRY: usize = 160 << 20;
/// All that is unpacked for one import.
pub const MAX_ALL: usize = 768 << 20;

pub struct Entry {
    pub name: String,
    method: u16,
    packed: u64,
    size: u64,
    at: u64,
}

pub struct Archive<R> {
    from: R,
    pub entries: Vec<Entry>,
}

fn u16le(d: &[u8], i: usize) -> u64 {
    d.get(i..i + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as u64)
}
fn u32le(d: &[u8], i: usize) -> u64 {
    d.get(i..i + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as u64)
}
fn u64le(d: &[u8], i: usize) -> u64 {
    u32le(d, i) | u32le(d, i + 4) << 32
}

pub fn is_zip(b: &[u8]) -> bool {
    b.starts_with(b"PK\x03\x04") || b.starts_with(b"PK\x05\x06")
}

/// An archive held in memory (one inside another).
pub fn inside(b: Vec<u8>) -> Option<Archive<Cursor<Vec<u8>>>> {
    Archive::open(Cursor::new(b))
}

impl<R: Read + Seek> Archive<R> {
    fn bytes(from: &mut R, at: u64, len: u64) -> Option<Vec<u8>> {
        from.seek(SeekFrom::Start(at)).ok()?;
        let mut b = Vec::new();
        from.take(len).read_to_end(&mut b).ok()?;
        (b.len() as u64 == len).then_some(b)
    }

    pub fn open(mut from: R) -> Option<Archive<R>> {
        let end = from.seek(SeekFrom::End(0)).ok()?;
        // the end record: at the very end, before a comment of 65,535 bytes at most
        let tail_at = end.saturating_sub(65_557);
        let tail = Self::bytes(&mut from, tail_at, end - tail_at)?;
        let e = (0..tail.len().saturating_sub(21)).rev().find(|i| tail[*i..].starts_with(b"PK\x05\x06"))?;
        let (mut count, mut size, mut at) = (u16le(&tail, e + 10), u32le(&tail, e + 12), u32le(&tail, e + 16));
        // an archive past 4 GB: the real numbers are in another record
        if (count == 0xffff || size == 0xffff_ffff || at == 0xffff_ffff)
            && let Some(l) = e.checked_sub(20)
            && tail[l..].starts_with(b"PK\x06\x07")
        {
            let big = Self::bytes(&mut from, u64le(&tail, l + 8), 56)?;
            if !big.starts_with(b"PK\x06\x06") {
                return None;
            }
            (count, size, at) = (u64le(&big, 32), u64le(&big, 40), u64le(&big, 48));
        }
        if size > MAX_DIR || at.checked_add(size)? > end {
            return None;
        }
        let dir = Self::bytes(&mut from, at, size)?;
        let (mut entries, mut p) = (Vec::new(), 0);
        for _ in 0..count.min(MAX_ENTRIES as u64) {
            if !dir.get(p..)?.starts_with(b"PK\x01\x02") {
                break;
            }
            let (nlen, elen, clen) = (u16le(&dir, p + 28) as usize, u16le(&dir, p + 30) as usize, u16le(&dir, p + 32) as usize);
            let Some(name) = dir.get(p + 46..p + 46 + nlen) else { break };
            let mut e = Entry {
                name: String::from_utf8_lossy(name).replace('\\', "/"),
                method: u16le(&dir, p + 10) as u16,
                packed: u32le(&dir, p + 20),
                size: u32le(&dir, p + 24),
                at: u32le(&dir, p + 42),
            };
            // (locked with a password: nothing can be read)
            let locked = u16le(&dir, p + 8) & 1 != 0;
            let extra = dir.get(p + 46 + nlen..p + 46 + nlen + elen).unwrap_or_default();
            let mut x = 0;
            while x + 4 <= extra.len() {
                let len = u16le(extra, x + 2) as usize;
                if u16le(extra, x) == 1 {
                    let mut f = x + 4;
                    for v in [&mut e.size, &mut e.packed, &mut e.at] {
                        if *v == 0xffff_ffff {
                            *v = u64le(extra, f);
                            f += 8;
                        }
                    }
                }
                x += 4 + len;
            }
            if !locked && !e.name.ends_with('/') {
                entries.push(e);
            }
            p += 46 + nlen + elen + clen;
        }
        Some(Archive { from, entries })
    }

    /// What an entry holds. `left`: the bytes that may still be unpacked for this import.
    pub fn read(&mut self, i: usize, left: &mut usize) -> Option<Vec<u8>> {
        let e = self.entries.get(i)?;
        let most = MAX_ENTRY.min(*left);
        if e.packed as usize > most || e.size as usize > most {
            return None;
        }
        let head = Self::bytes(&mut self.from, e.at, 30)?;
        if !head.starts_with(b"PK\x03\x04") {
            return None;
        }
        let at = e.at + 30 + u16le(&head, 26) + u16le(&head, 28);
        let raw = Self::bytes(&mut self.from, at, e.packed)?;
        let out = match e.method {
            0 => raw,
            // (the size said may be a lie: the limit is held while it unpacks)
            8 => miniz_oxide::inflate::decompress_to_vec_with_limit(&raw, most).ok()?,
            _ => return None,
        };
        *left -= out.len().min(*left);
        Some(out)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A small archive (packed when it helps), for the tests of the exports.
    pub fn pack(files: &[(&str, &[u8])]) -> Vec<u8> {
        let (mut out, mut dir) = (Vec::new(), Vec::new());
        for (name, b) in files {
            let packed = miniz_oxide::deflate::compress_to_vec(b, 6);
            let (method, data) = if packed.len() < b.len() { (8u16, &packed[..]) } else { (0, *b) };
            let at = out.len() as u32;
            let mut h = Vec::new();
            h.extend_from_slice(&20u16.to_le_bytes());
            h.extend_from_slice(&0u16.to_le_bytes());
            h.extend_from_slice(&method.to_le_bytes());
            h.extend_from_slice(&[0; 8]); // time, date, checksum (not looked at)
            h.extend_from_slice(&(data.len() as u32).to_le_bytes());
            h.extend_from_slice(&(b.len() as u32).to_le_bytes());
            h.extend_from_slice(&(name.len() as u16).to_le_bytes());
            h.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&h);
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);
            dir.extend_from_slice(b"PK\x01\x02\x14\x00");
            dir.extend_from_slice(&h);
            dir.extend_from_slice(&[0; 10]);
            dir.extend_from_slice(&at.to_le_bytes());
            dir.extend_from_slice(name.as_bytes());
        }
        let at = out.len() as u32;
        out.extend_from_slice(&dir);
        out.extend_from_slice(b"PK\x05\x06\0\0\0\0");
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(files.len() as u16).to_le_bytes());
        out.extend_from_slice(&(dir.len() as u32).to_le_bytes());
        out.extend_from_slice(&at.to_le_bytes());
        out.extend_from_slice(&[0, 0]);
        out
    }

    #[test]
    fn reads_what_it_holds() {
        let long = "a line that repeats, ".repeat(2000);
        let z = pack(&[("a/one.txt", b"1"), ("two.json", long.as_bytes()), ("../../evil.json", b"[]")]);
        let mut a = inside(z).unwrap();
        assert_eq!(a.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["a/one.txt", "two.json", "../../evil.json"]);
        let mut left = MAX_ALL;
        assert_eq!(a.read(0, &mut left).unwrap(), b"1");
        assert_eq!(a.read(1, &mut left).unwrap(), long.as_bytes());
        assert_eq!(left, MAX_ALL - 1 - long.len());
        assert!(a.read(9, &mut left).is_none());
    }

    /// An entry that says it is small and is not: stopped at the limit.
    #[test]
    fn a_bomb_is_stopped() {
        let mut z = pack(&[("big.json", &vec![0u8; 3 << 20])]);
        // (its size said: 10 bytes, in the list of the archive)
        let dir = z.windows(4).position(|w| w == b"PK\x01\x02").unwrap();
        z[dir + 24..dir + 28].copy_from_slice(&10u32.to_le_bytes());
        let mut left = 1 << 20;
        assert!(inside(z).unwrap().read(0, &mut left).is_none());
        assert_eq!(left, 1 << 20);
    }

    /// Cut or damaged anywhere: nothing, or less, never a crash.
    #[test]
    fn a_damaged_archive_never_crashes() {
        let z = pack(&[("one.json", b"[1,2,3]"), ("two.csv", b"title,artist\na,b\n")]);
        for n in 0..z.len() {
            if let Some(mut a) = inside(z[..n].to_vec()) {
                (0..a.entries.len()).for_each(|i| drop(a.read(i, &mut 1000)));
            }
            for x in [0u8, 0x7f, 0xff] {
                let mut d = z.clone();
                d[n] = x;
                if let Some(mut a) = inside(d) {
                    (0..a.entries.len()).for_each(|i| drop(a.read(i, &mut 1000)));
                }
            }
        }
        assert!(inside(Vec::new()).is_none());
    }
}
