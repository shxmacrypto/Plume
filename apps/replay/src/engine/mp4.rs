//! Writes a clip as an ordinary MP4: its index first, so that it plays while it is still being sent. The pictures and
//! the sound are the bytes the encoders gave: nothing is encoded again, a clip is on the disk in the time of a copy.

use super::{
    clock::SECOND,
    ring::{Cut, Packet, Piece, Track},
};
use std::{
    io::{self, Write},
    sync::Arc,
};

/// What the picture's decoder must know first (H.264: SPS and PPS), and its size.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    pub w: u32,
    pub h: u32,
    pub fps: u32,
    pub sps: Vec<u8>,
    pub pps: Vec<u8>,
}

/// A sound: AAC, two channels, 48 000 a second.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sound {
    pub track: u8,
    /// Its name in editors.
    pub name: String,
    pub bits: u32,
}

/// Units a second of the picture's track: each picture is a whole number of them at 24, 25, 30, 50, 60, 120 or 144.
pub const PICTURE: u32 = 90_000;
pub const SOUND: u32 = 48_000;
/// Samples in a packet of AAC.
pub const AAC: i64 = 1024;
/// A packet of silence (AAC-LC, two channels), and the place it has in a line: no piece holds it.
const SILENCE: &[u8] = &[0x21, 0x10, 0x04, 0x60, 0x8c, 0x1c];
const NOWHERE: usize = usize::MAX;

fn units(t: i64, scale: u32) -> i64 {
    ((t as i128 * scale as i128 + SECOND as i128 / 2) / SECOND as i128) as i64
}

/// One track being laid out.
struct Line {
    /// Its packets: which piece ([`NOWHERE`]: silence), which packet.
    packets: Vec<(usize, Packet)>,
    /// When each starts, in the track's units, from the beginning of the clip; and the end of the last.
    times: Vec<i64>,
    /// Which stretch of the file each run of packets is in: (first packet, how many).
    runs: Vec<(usize, usize)>,
}

fn sorted(pieces: &[Arc<Piece>], track: Track, from: i64, until: i64) -> Vec<(usize, Packet)> {
    let mut v: Vec<(usize, Packet)> = vec![];
    for (i, p) in pieces.iter().enumerate() {
        v.extend(p.packets.iter().filter(|k| k.track == track && k.at >= from && k.at < until).map(|k| (i, *k)));
    }
    v
}

/// A box: its size, its name, what is in it.
pub fn boxed(out: &mut Vec<u8>, name: &[u8; 4], f: impl FnOnce(&mut Vec<u8>)) {
    let at = out.len();
    out.extend([0; 4]);
    out.extend(name);
    f(out);
    let n = (out.len() - at) as u32;
    out[at..at + 4].copy_from_slice(&n.to_be_bytes());
}

pub fn full(out: &mut Vec<u8>, name: &[u8; 4], version: u8, flags: u32, f: impl FnOnce(&mut Vec<u8>)) {
    boxed(out, name, |o| {
        o.extend(((version as u32) << 24 | flags).to_be_bytes());
        f(o);
    });
}

pub fn be16(o: &mut Vec<u8>, v: u16) {
    o.extend(v.to_be_bytes());
}
pub fn be32(o: &mut Vec<u8>, v: u32) {
    o.extend(v.to_be_bytes());
}
pub fn be64(o: &mut Vec<u8>, v: u64) {
    o.extend(v.to_be_bytes());
}

pub fn matrix(o: &mut Vec<u8>) {
    for v in [0x1_0000u32, 0, 0, 0, 0x1_0000, 0, 0, 0, 0x4000_0000] {
        be32(o, v);
    }
}

/// A length of the "descriptors" of AAC: always on four bytes.
fn descriptor(o: &mut Vec<u8>, tag: u8, f: impl FnOnce(&mut Vec<u8>)) {
    let mut inner = vec![];
    f(&mut inner);
    let n = inner.len() as u32;
    o.push(tag);
    o.extend([(n >> 21 & 0x7f) as u8 | 0x80, (n >> 14 & 0x7f) as u8 | 0x80, (n >> 7 & 0x7f) as u8 | 0x80, (n & 0x7f) as u8]);
    o.extend(inner);
}

/// The kind of the pictures (box "avc1").
pub fn picture_kind(o: &mut Vec<u8>, s: &Shape) {
    boxed(o, b"avc1", |o| {
        o.extend([0; 6]);
        be16(o, 1);
        o.extend([0; 16]);
        be16(o, s.w as u16);
        be16(o, s.h as u16);
        be32(o, 0x48_0000);
        be32(o, 0x48_0000);
        be32(o, 0);
        be16(o, 1);
        o.extend([0; 32]);
        be16(o, 24);
        be16(o, 0xffff);
        boxed(o, b"avcC", |o| {
            let at = |i: usize| s.sps.get(i).copied().unwrap_or(0);
            // (lengths on four bytes, one SPS, one PPS)
            o.extend([1, at(1), at(2), at(3), 0xff, 0xe1]);
            be16(o, s.sps.len() as u16);
            o.extend(&s.sps);
            o.push(1);
            be16(o, s.pps.len() as u16);
            o.extend(&s.pps);
            // High profile: 4:2:0, 8 bits, nothing more
            if matches!(at(1), 100 | 110 | 122 | 144) {
                o.extend([0xfd, 0xf8, 0xf8, 0]);
            }
        });
        boxed(o, b"colr", |o| {
            o.extend(b"nclx");
            // BT.709, limited range
            be16(o, 1);
            be16(o, 1);
            be16(o, 1);
            o.push(0);
        });
        boxed(o, b"pasp", |o| {
            be32(o, 1);
            be32(o, 1);
        });
    });
}

pub fn sound_kind(o: &mut Vec<u8>, s: &Sound) {
    boxed(o, b"mp4a", |o| {
        o.extend([0; 6]);
        be16(o, 1);
        o.extend([0; 8]);
        be16(o, 2);
        be16(o, 16);
        be32(o, 0);
        be32(o, SOUND << 16);
        full(o, b"esds", 0, 0, |o| {
            descriptor(o, 3, |o| {
                be16(o, 0);
                o.push(0);
                descriptor(o, 4, |o| {
                    // AAC, sound; no buffer size told
                    o.extend([0x40, 0x15, 0, 0, 0]);
                    be32(o, s.bits);
                    be32(o, s.bits);
                    // AAC-LC, 48 kHz, two channels
                    descriptor(o, 5, |o| o.extend([0x11, 0x90]));
                });
                descriptor(o, 6, |o| o.push(2));
            });
        });
    });
}

/// The tables of a track.
fn tables(o: &mut Vec<u8>, l: &Line, offsets: &[u64], kind: impl FnOnce(&mut Vec<u8>), picture: bool) {
    boxed(o, b"stbl", |o| {
        full(o, b"stsd", 0, 0, |o| {
            be32(o, 1);
            kind(o);
        });
        full(o, b"stts", 0, 0, |o| {
            let mut runs: Vec<(u32, u32)> = vec![];
            for t in l.times.windows(2) {
                let d = (t[1] - t[0]) as u32;
                match runs.last_mut() {
                    Some(r) if r.1 == d => r.0 += 1,
                    _ => runs.push((1, d)),
                }
            }
            be32(o, runs.len() as u32);
            for (n, d) in runs {
                be32(o, n);
                be32(o, d);
            }
        });
        if picture {
            full(o, b"stss", 0, 0, |o| {
                let keys: Vec<u32> = l.packets.iter().enumerate().filter(|(_, p)| p.1.key).map(|(i, _)| i as u32 + 1).collect();
                be32(o, keys.len() as u32);
                keys.iter().for_each(|k| be32(o, *k));
            });
        }
        full(o, b"stsc", 0, 0, |o| {
            let mut rows: Vec<(u32, u32)> = vec![];
            for (i, r) in l.runs.iter().enumerate() {
                if rows.last().is_none_or(|x| x.1 != r.1 as u32) {
                    rows.push((i as u32 + 1, r.1 as u32));
                }
            }
            be32(o, rows.len() as u32);
            for (first, n) in rows {
                be32(o, first);
                be32(o, n);
                be32(o, 1);
            }
        });
        full(o, b"stsz", 0, 0, |o| {
            be32(o, 0);
            be32(o, l.packets.len() as u32);
            l.packets.iter().for_each(|p| be32(o, p.1.len));
        });
        full(o, b"co64", 0, 0, |o| {
            be32(o, offsets.len() as u32);
            offsets.iter().for_each(|v| be64(o, *v));
        });
        if !picture {
            // each packet needs the one before to sound right
            full(o, b"sgpd", 1, 0, |o| {
                o.extend(b"roll");
                be32(o, 2);
                be32(o, 1);
                o.extend((-1i16).to_be_bytes());
            });
            full(o, b"sbgp", 0, 0, |o| {
                o.extend(b"roll");
                be32(o, 1);
                be32(o, l.packets.len() as u32);
                be32(o, 1);
            });
        }
    });
}

/// What is written about a clip.
pub struct About<'a> {
    pub shape: &'a Shape,
    pub sounds: &'a [Sound],
    pub title: &'a str,
    /// When it happened (see [`now`]; 0: not said).
    pub when: u32,
}

/// The time of an MP4: seconds since 1904, universal time.
pub fn now() -> u32 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| (d.as_secs() + EPOCH) as u32)
}

/// From 1904 to 1970, in seconds.
pub const EPOCH: u64 = 2_082_844_800;

/// Writes the clip. `delay`: how late the sound's encoder is (samples), taken off its times.
pub fn write(out: &mut impl Write, cut: &Cut, about: &About, delay: i64) -> io::Result<u64> {
    let bad = |t: &str| io::Error::new(io::ErrorKind::InvalidData, t.to_string());
    // the pictures: up to and with the one that was shown when the key was pressed
    let step = units(SECOND / about.shape.fps.max(1) as i64, PICTURE).max(1);
    let pictures = sorted(&cut.pieces, Track::Picture, cut.from, cut.until + 1);
    if pictures.first().is_none_or(|p| !p.1.key) {
        return Err(bad("no whole picture to start with"));
    }
    let mut times: Vec<i64> = vec![];
    for (_, p) in &pictures {
        let t = units(p.at - cut.from, PICTURE);
        // (two pictures never share a moment)
        times.push(t.max(times.last().map_or(0, |l| l + 1)));
    }
    times.push(times.last().copied().unwrap_or(0) + step);
    let end = times.last().copied().unwrap_or(0) as i128 * SECOND as i128 / PICTURE as i128;
    let mut lines = vec![Line { packets: pictures, times, runs: vec![] }];

    // the sounds: one packet after the other from the first picture on, silence where nothing was kept. No track ever
    // starts late nor has a hole: not every player understands them.
    let late = delay * SECOND / SOUND as i64;
    let long = AAC * SECOND / SOUND as i64;
    for s in about.sounds {
        let mut packets: Vec<(usize, Packet)> = vec![];
        for p in sorted(&cut.pieces, Track::Sound(s.track), cut.from + late - long / 2, cut.from + late + end as i64) {
            // (its place, to half a packet: a hundredth of a second, that nobody hears)
            let place = (units(p.1.at - late - cut.from, SOUND) + AAC / 2).max(0) / AAC;
            while (packets.len() as i64) < place {
                packets.push((NOWHERE, Packet { track: p.1.track, at: 0, key: false, from: 0, len: SILENCE.len() as u32 }));
            }
            if packets.len() as i64 <= place + 1 {
                packets.push(p);
            }
        }
        let times = (0..=packets.len() as i64).map(|i| i * AAC).collect();
        lines.push(Line { packets, times, runs: vec![] });
    }

    // the order in the file: half a second of each track in turn, so that a player finds them side by side
    let mut order: Vec<(usize, usize, usize)> = vec![];
    let mut next = vec![0usize; lines.len()];
    let mut until = SECOND as i128 / 2;
    while lines.iter().zip(&next).any(|(l, n)| *n < l.packets.len()) {
        for (k, l) in lines.iter_mut().enumerate() {
            let scale = if k == 0 { PICTURE } else { SOUND } as i128;
            let from = next[k];
            while next[k] < l.packets.len() && (l.times[next[k]] as i128 * SECOND as i128 / scale) < until {
                next[k] += 1;
            }
            if next[k] > from {
                l.runs.push((from, next[k] - from));
                order.push((k, from, next[k] - from));
            }
        }
        until += SECOND as i128 / 2;
    }

    let total: u64 = lines.iter().flat_map(|l| &l.packets).map(|p| p.1.len as u64).sum();
    let head = |offsets: &[Vec<u64>]| header(&lines, about, offsets);
    // (the index has the same size whatever the places it tells: made once to know where the data starts)
    let blank: Vec<Vec<u64>> = lines.iter().map(|l| vec![0; l.runs.len()]).collect();
    let data = head(&blank).len() as u64 + 16;
    let mut offsets: Vec<Vec<u64>> = lines.iter().map(|_| vec![]).collect();
    let mut at = data;
    for (k, from, n) in &order {
        offsets[*k].push(at);
        at += lines[*k].packets[*from..from + n].iter().map(|p| p.1.len as u64).sum::<u64>();
    }
    let mut h = head(&offsets);
    // the data, its size on eight bytes
    be32(&mut h, 1);
    h.extend(b"mdat");
    be64(&mut h, total + 16);
    out.write_all(&h)?;
    for (k, from, n) in order {
        for (i, p) in &lines[k].packets[from..from + n] {
            out.write_all(cut.pieces.get(*i).map_or(SILENCE, |c| c.data(p)))?;
        }
    }
    Ok(h.len() as u64 + total)
}

fn header(lines: &[Line], about: &About, offsets: &[Vec<u64>]) -> Vec<u8> {
    let mut o = vec![];
    boxed(&mut o, b"ftyp", |o| {
        o.extend(b"isom");
        be32(o, 0x200);
        o.extend(b"isomiso2avc1mp41");
    });
    let scale = |k: usize| if k == 0 { PICTURE } else { SOUND };
    let long = |k: usize, l: &Line| (l.times.last().copied().unwrap_or(0) as i128 * 1000 / scale(k) as i128) as u32;
    boxed(&mut o, b"moov", |o| {
        full(o, b"mvhd", 0, 0, |o| {
            be32(o, about.when);
            be32(o, about.when);
            be32(o, 1000);
            be32(o, lines.iter().enumerate().map(|(k, l)| long(k, l)).max().unwrap_or(0));
            be32(o, 0x1_0000);
            be16(o, 0x100);
            o.extend([0; 10]);
            matrix(o);
            o.extend([0; 24]);
            be32(o, lines.len() as u32 + 1);
        });
        for (k, l) in lines.iter().enumerate() {
            let picture = k == 0;
            boxed(o, b"trak", |o| {
                // (only the picture and the first sound are played; the other sounds are for editors)
                full(o, b"tkhd", 0, if k < 2 { 3 } else { 2 }, |o| {
                    be32(o, about.when);
                    be32(o, about.when);
                    be32(o, k as u32 + 1);
                    be32(o, 0);
                    be32(o, long(k, l));
                    o.extend([0; 8]);
                    be16(o, 0);
                    be16(o, if picture { 0 } else { 1 });
                    be16(o, if picture { 0 } else { 0x100 });
                    be16(o, 0);
                    matrix(o);
                    let (w, h) = if picture { (about.shape.w, about.shape.h) } else { (0, 0) };
                    be32(o, w << 16);
                    be32(o, h << 16);
                });
                boxed(o, b"mdia", |o| {
                    full(o, b"mdhd", 1, 0, |o| {
                        be64(o, about.when as u64);
                        be64(o, about.when as u64);
                        be32(o, scale(k));
                        be64(o, l.times.last().copied().unwrap_or(0) as u64);
                        // "und"
                        be16(o, 0x55c4);
                        be16(o, 0);
                    });
                    full(o, b"hdlr", 0, 0, |o| {
                        be32(o, 0);
                        o.extend(if picture { b"vide" } else { b"soun" });
                        o.extend([0; 12]);
                        o.extend(if picture { "Video" } else { about.sounds[k - 1].name.as_str() }.bytes().filter(|b| *b != 0));
                        o.push(0);
                    });
                    boxed(o, b"minf", |o| {
                        if picture {
                            full(o, b"vmhd", 0, 1, |o| o.extend([0; 8]));
                        } else {
                            full(o, b"smhd", 0, 0, |o| o.extend([0; 4]));
                        }
                        boxed(o, b"dinf", |o| {
                            full(o, b"dref", 0, 0, |o| {
                                be32(o, 1);
                                full(o, b"url ", 0, 1, |_| {});
                            })
                        });
                        tables(
                            o,
                            l,
                            &offsets[k],
                            |o| {
                                if picture { picture_kind(o, about.shape) } else { sound_kind(o, &about.sounds[k - 1]) }
                            },
                            picture,
                        );
                    });
                });
            });
        }
        if !about.title.is_empty() {
            boxed(o, b"udta", |o| {
                full(o, b"meta", 0, 0, |o| {
                    full(o, b"hdlr", 0, 0, |o| {
                        be32(o, 0);
                        o.extend(b"mdirappl");
                        o.extend([0; 9]);
                    });
                    boxed(o, b"ilst", |o| {
                        boxed(o, &[0xa9, b'n', b'a', b'm'], |o| {
                            boxed(o, b"data", |o| {
                                be32(o, 1);
                                be32(o, 0);
                                o.extend(about.title.as_bytes());
                            })
                        })
                    });
                })
            });
        }
    });
    o
}

/// Goes over the parts ("NAL units") of an encoded picture, whose beginnings are marked 00 00 01.
pub fn parts(d: &[u8], mut f: impl FnMut(&[u8])) {
    let mut start: Option<usize> = None;
    let mut i = 0;
    while i + 2 < d.len() {
        if d[i + 2] > 1 {
            i += 3;
        } else if d[i] == 0 && d[i + 1] == 0 && d[i + 2] == 1 {
            if let Some(s) = start {
                f(end(&d[s..i]));
            }
            start = Some(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    if let Some(s) = start {
        f(end(&d[s..]));
    }
}

/// Without the zeros that belong to the next mark.
fn end(d: &[u8]) -> &[u8] {
    let n = d.iter().rposition(|b| *b != 0).map_or(0, |i| i + 1);
    &d[..n]
}

/// Lays an encoded picture as an MP4 wants it (each part after its length), without what is of no use there. What the
/// decoder must know first goes to `shape`; true when it changed.
pub fn lay(d: &[u8], out: &mut Vec<u8>, shape: &mut Shape) -> bool {
    let mut new = false;
    parts(d, |p| {
        let Some(kind) = p.first().map(|b| b & 0x1f) else { return };
        match kind {
            7 if shape.sps != p => {
                shape.sps = p.to_vec();
                new = true;
            }
            8 if shape.pps != p => {
                shape.pps = p.to_vec();
                new = true;
            }
            // (7, 8: said once for the file; 9: a mark between pictures; 12: filling)
            7 | 8 | 9 | 12 => {}
            _ => {
                out.extend((p.len() as u32).to_be_bytes());
                out.extend(p);
            }
        }
    });
    new
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The boxes of a file, one inside the other: (path, where its content is).
    fn boxes(d: &[u8], at: usize, path: &str, out: &mut Vec<(String, usize, usize)>) {
        let mut i = at;
        while i + 8 <= d.len() {
            let (mut n, name) = (u32::from_be_bytes(d[i..i + 4].try_into().unwrap()) as usize, String::from_utf8_lossy(&d[i + 4..i + 8]).to_string());
            let mut head = 8;
            if n == 1 {
                (n, head) = (u64::from_be_bytes(d[i + 8..i + 16].try_into().unwrap()) as usize, 16);
            }
            assert!(n >= head && i + n <= d.len(), "{path}/{name}: {n}");
            let p = format!("{path}/{name}");
            out.push((p.clone(), i + head, i + n));
            if ["moov", "trak", "mdia", "minf", "stbl"].contains(&name.as_str()) {
                boxes(&d[..i + n], i + head, &p, out);
            }
            i += n;
        }
        assert_eq!(i, d.len(), "{path}");
    }

    #[test]
    fn a_sound_that_starts_late_is_silent_first() {
        use crate::engine::ring::Ring;
        let s = SECOND;
        let mut r = Ring::new(10 * s, 1 << 20);
        for n in 0..60i64 {
            r.picture(100 * s + n * s / 30, n % 30 == 0, |b| b.extend([0, 0, 0, 1, 0x65]));
        }
        // nothing in the first half second, then a hole of four packets
        let long = AAC * s / SOUND as i64;
        for n in (24..40i64).chain(44..90) {
            r.sound(0, 100 * s + n * long + 7, |b| b.extend([n as u8; 9]));
        }
        let cut = r.before(i64::MAX, 60 * s).unwrap();
        let shape = Shape { w: 640, h: 360, fps: 30, sps: vec![0x67, 100, 0, 40], pps: vec![0x68, 1] };
        let sounds = [Sound { track: 0, name: "All".into(), bits: 160_000 }];
        let mut out = vec![];
        let n = write(&mut out, &cut, &About { shape: &shape, sounds: &sounds, title: "A clip", when: now() }, 0).unwrap();
        assert_eq!(n as usize, out.len());
        let mut all = vec![];
        boxes(&out, 0, "", &mut all);
        assert!(all.iter().position(|b| b.0 == "/moov") < all.iter().position(|b| b.0 == "/mdat"), "the index comes first");
        let sizes: Vec<&(String, usize, usize)> = all.iter().filter(|b| b.0.ends_with("/stsz")).collect();
        let word = |at: usize| u32::from_be_bytes(out[at..at + 4].try_into().unwrap());
        let of = sizes[1].1;
        let list: Vec<u32> = (0..word(of + 8) as usize).map(|i| word(of + 12 + 4 * i)).collect();
        assert!(
            list[..24].iter().all(|v| *v == 6) && list[24..40].iter().all(|v| *v == 9) && list[40..44].iter().all(|v| *v == 6) && list[44] == 9,
            "{list:?}"
        );
        // every packet lasts as long as the others
        let stts = all.iter().filter(|b| b.0.ends_with("/stts")).nth(1).unwrap().1;
        assert_eq!((word(stts + 4), word(stts + 8), word(stts + 12)), (1, list.len() as u32, AAC as u32));
        // what is told of the first piece of sound is where its first packet is
        let co = all.iter().filter(|b| b.0.ends_with("/co64")).nth(1).unwrap().1;
        let at = u64::from_be_bytes(out[co + 8..co + 16].try_into().unwrap()) as usize;
        assert_eq!(&out[at..at + 6], SILENCE);
    }

    #[test]
    fn parts_of_a_picture() {
        let d = [0, 0, 0, 1, 0x67, 1, 2, 0, 0, 0, 1, 0x68, 3, 0, 0, 1, 0x65, 0, 0, 2, 9, 0, 0, 0, 1, 0x0c, 0xff, 0x80];
        let mut got = vec![];
        parts(&d, |p| got.push(p.to_vec()));
        assert_eq!(got, [vec![0x67, 1, 2], vec![0x68, 3], vec![0x65, 0, 0, 2, 9], vec![0x0c, 0xff, 0x80]]);
        let (mut out, mut s) = (vec![], Shape::default());
        assert!(lay(&d, &mut out, &mut s));
        assert_eq!((s.sps.as_slice(), s.pps.as_slice()), (&[0x67, 1, 2][..], &[0x68, 3][..]));
        assert_eq!(out, [0, 0, 0, 5, 0x65, 0, 0, 2, 9]);
        assert!(!lay(&d, &mut out, &mut s), "the same again");
        let mut none = vec![];
        parts(&[1, 2], |p| none.push(p.len()));
        parts(&[], |p| none.push(p.len()));
        assert!(none.is_empty());
    }
}
