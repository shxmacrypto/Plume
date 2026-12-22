//! An MP4 with its index first. Windows writes the index ("moov") after the pictures: a browser would have to load the
//! whole video before its first picture. Here the index is moved to the front, and the places it gives moved with it.

use std::path::Path;

/// A box: its name, where it starts, its header, its whole length.
struct Part {
    name: [u8; 4],
    at: usize,
    head: usize,
    len: usize,
}

fn parts(b: &[u8]) -> Option<Vec<Part>> {
    let mut out = vec![];
    let mut at = 0;
    while at < b.len() {
        let h = b.get(at..at + 8)?;
        let name = [h[4], h[5], h[6], h[7]];
        let (mut head, mut len) = (8, u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as u64);
        if len == 1 {
            len = u64::from_be_bytes(b.get(at + 8..at + 16)?.try_into().ok()?);
            head = 16;
        } else if len == 0 {
            len = (b.len() - at) as u64;
        }
        let len = usize::try_from(len).ok().filter(|l| *l >= head && at.checked_add(*l).is_some_and(|e| e <= b.len()))?;
        out.push(Part { name, at, head, len });
        at += len;
    }
    Some(out)
}

/// Adds `by` to every place given in an index.
fn shift(b: &mut [u8], by: u64, deep: u8) -> Option<()> {
    for p in parts(b)? {
        let inside = &mut b[p.at + p.head..p.at + p.len];
        match &p.name {
            b"trak" | b"mdia" | b"minf" | b"stbl" if deep < 8 => shift(inside, by, deep + 1)?,
            b"stco" | b"co64" => {
                let n = u32::from_be_bytes(inside.get(4..8)?.try_into().ok()?) as usize;
                let wide = if &p.name == b"co64" { 8 } else { 4 };
                let list = inside.get_mut(8..8usize.checked_add(n.checked_mul(wide)?)?)?;
                for e in list.chunks_exact_mut(wide) {
                    if wide == 8 {
                        let v = u64::from_be_bytes(e.try_into().ok()?).checked_add(by)?;
                        e.copy_from_slice(&v.to_be_bytes());
                    } else {
                        let v = u32::try_from(u32::from_be_bytes(e.try_into().ok()?) as u64 + by).ok()?;
                        e.copy_from_slice(&v.to_be_bytes());
                    }
                }
            }
            _ => {}
        }
    }
    Some(())
}

/// The file with its index before its pictures. None: it is not an MP4 that can be read.
pub fn index_first(b: Vec<u8>) -> Option<Vec<u8>> {
    let all = parts(&b)?;
    let index = all.iter().position(|p| &p.name == b"moov")?;
    let data = all.iter().position(|p| &p.name == b"mdat")?;
    if index < data {
        return Some(b);
    }
    let mut moov = b[all[index].at..all[index].at + all[index].len].to_vec();
    let head = all[index].head;
    let by = moov.len() as u64;
    shift(&mut moov[head..], by, 0)?;
    let cut = all[data].at;
    let mut out = Vec::with_capacity(b.len());
    out.extend_from_slice(&b[..cut]);
    out.extend_from_slice(&moov);
    out.extend_from_slice(&b[cut..all[index].at]);
    out.extend_from_slice(&b[all[index].at + all[index].len..]);
    Some(out)
}

/// A video of the disk, ready to be sent.
pub fn read(file: &Path) -> Option<Vec<u8>> {
    index_first(std::fs::read(file).ok()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(name: &[u8; 4], inside: &[u8]) -> Vec<u8> {
        [&(inside.len() as u32 + 8).to_be_bytes()[..], name, inside].concat()
    }

    #[test]
    fn the_index_comes_first_and_still_points_at_the_pictures() {
        let ftyp = boxed(b"ftyp", b"isommp42");
        let mdat = boxed(b"mdat", b"....PICTURE");
        let place = (ftyp.len() + 8 + 4) as u32;
        let stco = boxed(b"stco", &[&[0; 4][..], &1u32.to_be_bytes(), &place.to_be_bytes()].concat());
        let co64 = boxed(b"co64", &[&[0; 4][..], &1u32.to_be_bytes(), &(place as u64).to_be_bytes()].concat());
        let trak = |s: &[u8]| boxed(b"trak", &boxed(b"mdia", &boxed(b"minf", &boxed(b"stbl", s))));
        let moov = boxed(b"moov", &[boxed(b"mvhd", &[1; 20]), trak(&stco), trak(&co64)].concat());
        let b = [ftyp, mdat, moov].concat();
        let out = index_first(b.clone()).unwrap();
        assert_eq!(out.len(), b.len());
        let find = |n: &[u8]| out.windows(n.len()).position(|w| w == n).unwrap();
        assert!(find(b"moov") < find(b"mdat"));
        let at = find(b"stco") + 12;
        let v = u32::from_be_bytes(out[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!(&out[v..v + 7], b"PICTURE");
        let at = find(b"co64") + 12;
        let v = u64::from_be_bytes(out[at..at + 8].try_into().unwrap()) as usize;
        assert_eq!(&out[v..v + 7], b"PICTURE");
        assert_eq!(index_first(out.clone()), Some(out), "done already: nothing to do");
    }

    #[test]
    fn a_damaged_file_is_refused() {
        for bad in [&b"not a video"[..], b"\0\0\0\x05moov", b"\xff\xff\xff\xffmdat", b""] {
            assert!(index_first(bad.to_vec()).is_none());
        }
        // an index that lies about its number of places
        let stco = boxed(b"stco", &[&[0; 4][..], &u32::MAX.to_be_bytes()].concat());
        let moov = boxed(b"moov", &boxed(b"trak", &boxed(b"mdia", &boxed(b"minf", &boxed(b"stbl", &stco)))));
        assert!(index_first([boxed(b"mdat", b"x"), moov].concat()).is_none());
    }
}
