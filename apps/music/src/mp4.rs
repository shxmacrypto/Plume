//! YouTube sends its videos in fragments (DASH: a header without any sample, then a hundred pieces, each with its own
//! little table). Windows' Media Foundation plays such a file from its start but cannot seek in it: it jumps to the end
//! and stops. A music video follows its song by seeking, so the file is rewritten as a plain MP4 once downloaded: one
//! table of all the samples in the header, then the pictures, untouched (nothing is decoded or encoded again).

use std::{
    fs::File,
    io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    path::Path,
};

/// One box of a buffer: its type, the whole box and what is inside it.
struct Bx<'a> {
    kind: [u8; 4],
    whole: &'a [u8],
    body: &'a [u8],
}

fn be32(b: &[u8], i: usize) -> Result<u32, String> {
    b.get(i..i + 4).map(|x| u32::from_be_bytes([x[0], x[1], x[2], x[3]])).ok_or_else(|| "mp4: cut short".to_string())
}
fn be64(b: &[u8], i: usize) -> Result<u64, String> {
    Ok(((be32(b, i)? as u64) << 32) | be32(b, i + 4)? as u64)
}

/// The boxes one after the other in `b`.
fn boxes(b: &[u8]) -> Result<Vec<Bx<'_>>, String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 8 <= b.len() {
        let size = be32(b, i)? as u64;
        let kind = [b[i + 4], b[i + 5], b[i + 6], b[i + 7]];
        let (head, size) = match size {
            0 => (8, (b.len() - i) as u64),
            1 => (16, be64(b, i + 8)?),
            s => (8, s),
        };
        let end = i.checked_add(size as usize).filter(|e| *e <= b.len() && size >= head as u64).ok_or("mp4: bad box size")?;
        out.push(Bx { kind, whole: &b[i..end], body: &b[i + head..end] });
        i = end;
    }
    Ok(out)
}

fn find<'a>(b: &'a [u8], kind: &[u8; 4]) -> Result<Option<Bx<'a>>, String> {
    Ok(boxes(b)?.into_iter().find(|x| &x.kind == kind))
}

fn need<'a>(b: &'a [u8], kind: &[u8; 4]) -> Result<Bx<'a>, String> {
    find(b, kind)?.ok_or_else(|| format!("mp4: no {}", String::from_utf8_lossy(kind)))
}

/// A new box.
fn make(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(body.len() + 8);
    v.extend_from_slice(&(body.len() as u32 + 8).to_be_bytes());
    v.extend_from_slice(kind);
    v.extend_from_slice(body);
    v
}

/// A "full box": version and flags, then `body`.
fn make_full(kind: &[u8; 4], version: u8, body: &[u8]) -> Vec<u8> {
    let mut b = vec![version, 0, 0, 0];
    b.extend_from_slice(body);
    make(kind, &b)
}

/// The top-level boxes of a file (type, where it starts, its length), read without loading the file.
fn top_level(f: &mut File) -> Result<Vec<([u8; 4], u64, u64)>, String> {
    let len = f.metadata().map_err(|e| e.to_string())?.len();
    let mut out = Vec::new();
    let mut at = 0u64;
    while at + 8 <= len {
        f.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
        let mut h = [0u8; 16];
        f.read_exact(&mut h[..8]).map_err(|e| e.to_string())?;
        let kind = [h[4], h[5], h[6], h[7]];
        let size = match be32(&h, 0)? {
            0 => len - at,
            1 => {
                f.read_exact(&mut h[8..]).map_err(|e| e.to_string())?;
                be64(&h, 8)?
            }
            s => s as u64,
        };
        // (a size from the file: never added past u64, which would wrap and read the same boxes for ever)
        if size < 8 || at.checked_add(size).is_none_or(|end| end > len) {
            return Err("mp4: bad box size".into());
        }
        out.push((kind, at, size));
        at += size;
    }
    Ok(out)
}

/// Is this an MP4 in fragments?
pub fn fragmented(path: &Path) -> bool {
    File::open(path).ok().and_then(|mut f| top_level(&mut f).ok()).is_some_and(|b| b.iter().any(|(k, _, _)| k == b"moof"))
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Sample {
    /// Where its bytes are in the file.
    pos: u64,
    size: u32,
    dur: u32,
    sync: bool,
    /// Composition offset (shown this long after it is decoded).
    cto: i64,
}

/// What the header says about the samples of the track, when a fragment does not say it.
#[derive(Clone, Copy, Default)]
struct Defaults {
    dur: u32,
    size: u32,
    flags: u32,
}

fn non_sync(flags: u32) -> bool {
    flags & 0x0001_0000 != 0
}

/// The samples of the track `track` in one fragment (`moof` read at `moof_at` of the file).
fn fragment_samples(moof: &[u8], moof_at: u64, track: u32, trex: Defaults, out: &mut Vec<Sample>) -> Result<(), String> {
    for traf in boxes(moof)?.into_iter().filter(|b| &b.kind == b"traf") {
        let tfhd = need(traf.body, b"tfhd")?.body;
        let flags = be32(tfhd, 0)? & 0x00ff_ffff;
        if be32(tfhd, 4)? != track {
            continue;
        }
        let mut i = 8;
        let mut base = moof_at;
        let mut d = trex;
        if flags & 0x1 != 0 {
            base = be64(tfhd, i)?;
            i += 8;
        }
        if flags & 0x2 != 0 {
            i += 4;
        }
        if flags & 0x8 != 0 {
            d.dur = be32(tfhd, i)?;
            i += 4;
        }
        if flags & 0x10 != 0 {
            d.size = be32(tfhd, i)?;
            i += 4;
        }
        if flags & 0x20 != 0 {
            d.flags = be32(tfhd, i)?;
        }
        let mut next = base;
        for trun in boxes(traf.body)?.into_iter().filter(|b| &b.kind == b"trun") {
            let t = trun.body;
            let version = t.first().copied().unwrap_or(0);
            let tf = be32(t, 0)? & 0x00ff_ffff;
            let count = be32(t, 4)?;
            let mut i = 8;
            if tf & 0x1 != 0 {
                next = base.checked_add_signed(be32(t, i)? as i32 as i64).ok_or("mp4: bad data offset")?;
                i += 4;
            }
            let mut first = None;
            if tf & 0x4 != 0 {
                first = Some(be32(t, i)?);
                i += 4;
            }
            for n in 0..count {
                let mut s = Sample { pos: next, size: d.size, dur: d.dur, sync: false, cto: 0 };
                let mut sflags = if n == 0 { first.unwrap_or(d.flags) } else { d.flags };
                if tf & 0x100 != 0 {
                    s.dur = be32(t, i)?;
                    i += 4;
                }
                if tf & 0x200 != 0 {
                    s.size = be32(t, i)?;
                    i += 4;
                }
                if tf & 0x400 != 0 {
                    sflags = be32(t, i)?;
                    i += 4;
                }
                if tf & 0x800 != 0 {
                    let v = be32(t, i)?;
                    s.cto = if version == 0 { v as i64 } else { v as i32 as i64 };
                    i += 4;
                }
                s.sync = !non_sync(sflags);
                next += s.size as u64;
                out.push(s);
            }
        }
    }
    Ok(())
}

/// A copy of a box with its "duration" changed (mvhd, tkhd, mdhd; version 0 or 1).
fn with_duration(b: &Bx, dur: u64) -> Result<Vec<u8>, String> {
    let head = b.whole.len() - b.body.len();
    let v1 = b.body.first() == Some(&1);
    let at = match (&b.kind, v1) {
        (b"tkhd", false) => 20,
        (b"tkhd", true) => 28,
        (_, false) => 16,
        (_, true) => 24,
    };
    let mut w = b.whole.to_vec();
    if v1 {
        w.get_mut(head + at..head + at + 8).ok_or("mp4: short header")?.copy_from_slice(&dur.to_be_bytes());
    } else {
        w.get_mut(head + at..head + at + 4).ok_or("mp4: short header")?.copy_from_slice(&(dur.min(u32::MAX as u64) as u32).to_be_bytes());
    }
    Ok(w)
}

/// The timescale of an mvhd or mdhd.
fn timescale(b: &Bx) -> Result<u32, String> {
    be32(b.body, if b.body.first() == Some(&1) { 20 } else { 12 })
}

/// The tables of a plain MP4 for these samples, their bytes starting at `data_at` (one chunk per sample).
fn tables(stsd: &[u8], samples: &[Sample], data_at: u64) -> Vec<u8> {
    let mut stbl = stsd.to_vec();
    // decoding times: runs of equal durations
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for s in samples {
        match runs.last_mut() {
            Some((n, d)) if *d == s.dur => *n += 1,
            _ => runs.push((1, s.dur)),
        }
    }
    let mut b = (runs.len() as u32).to_be_bytes().to_vec();
    runs.iter().for_each(|(n, d)| b.extend(n.to_be_bytes().iter().chain(d.to_be_bytes().iter())));
    stbl.extend(make_full(b"stts", 0, &b));
    // key frames (none listed: every sample is one)
    if samples.iter().any(|s| !s.sync) {
        let keys: Vec<u32> = samples.iter().enumerate().filter(|(_, s)| s.sync).map(|(i, _)| i as u32 + 1).collect();
        let mut b = (keys.len() as u32).to_be_bytes().to_vec();
        keys.iter().for_each(|k| b.extend(k.to_be_bytes()));
        stbl.extend(make_full(b"stss", 0, &b));
    }
    // composition offsets
    if samples.iter().any(|s| s.cto != 0) {
        let mut runs: Vec<(u32, i64)> = Vec::new();
        for s in samples {
            match runs.last_mut() {
                Some((n, c)) if *c == s.cto => *n += 1,
                _ => runs.push((1, s.cto)),
            }
        }
        let signed = runs.iter().any(|(_, c)| *c < 0);
        let mut b = (runs.len() as u32).to_be_bytes().to_vec();
        runs.iter().for_each(|(n, c)| b.extend(n.to_be_bytes().iter().chain((*c as i32 as u32).to_be_bytes().iter())));
        stbl.extend(make_full(b"ctts", signed as u8, &b));
    }
    // one sample per chunk, each at its own place
    let mut b = 1u32.to_be_bytes().to_vec();
    b.extend([1u32, 1, 1].iter().flat_map(|x| x.to_be_bytes()));
    stbl.extend(make_full(b"stsc", 0, &b));
    let mut b = 0u32.to_be_bytes().to_vec();
    b.extend((samples.len() as u32).to_be_bytes());
    samples.iter().for_each(|s| b.extend(s.size.to_be_bytes()));
    stbl.extend(make_full(b"stsz", 0, &b));
    let mut b = (samples.len() as u32).to_be_bytes().to_vec();
    let mut at = data_at;
    for s in samples {
        b.extend(at.to_be_bytes());
        at += s.size as u64;
    }
    stbl.extend(make_full(b"co64", 0, &b));
    make(b"stbl", &stbl)
}

/// The header of the plain file: the original one without its fragment defaults, with durations and full tables.
fn plain_moov(moov: &[u8], samples: &[Sample], data_at: u64) -> Result<Vec<u8>, String> {
    let media: u64 = samples.iter().map(|s| s.dur as u64).sum();
    let mvhd = need(moov, b"mvhd")?;
    let movie_ts = timescale(&mvhd)?.max(1) as u64;
    let mut out = Vec::new();
    for b in boxes(moov)? {
        match &b.kind {
            b"mvex" => {}
            b"trak" => {
                let mdhd = need(need(b.body, b"mdia")?.body, b"mdhd")?;
                let media_ts = timescale(&mdhd)?.max(1) as u64;
                let movie = media * movie_ts / media_ts;
                let mut trak = Vec::new();
                for t in boxes(b.body)? {
                    match &t.kind {
                        b"tkhd" => trak.extend(with_duration(&t, movie)?),
                        b"mdia" => {
                            let mut mdia = Vec::new();
                            for m in boxes(t.body)? {
                                match &m.kind {
                                    b"mdhd" => mdia.extend(with_duration(&m, media)?),
                                    b"minf" => {
                                        let mut minf = Vec::new();
                                        for n in boxes(m.body)? {
                                            if &n.kind == b"stbl" {
                                                minf.extend(tables(need(n.body, b"stsd")?.whole, samples, data_at));
                                            } else {
                                                minf.extend_from_slice(n.whole);
                                            }
                                        }
                                        mdia.extend(make(b"minf", &minf));
                                    }
                                    _ => mdia.extend_from_slice(m.whole),
                                }
                            }
                            trak.extend(make(b"mdia", &mdia));
                        }
                        _ => trak.extend_from_slice(t.whole),
                    }
                }
                out.extend(make(b"trak", &trak));
            }
            b"mvhd" => {
                let mdhd = need(need(need(moov, b"trak")?.body, b"mdia")?.body, b"mdhd")?;
                let media_ts = timescale(&mdhd)?.max(1) as u64;
                out.extend(with_duration(&b, media * movie_ts / media_ts)?);
            }
            _ => out.extend_from_slice(b.whole),
        }
    }
    Ok(make(b"moov", &out))
}

/// Rewrites the fragmented MP4 `src` (one track) as the plain MP4 `dst`.
pub fn defragment(src: &Path, dst: &Path) -> Result<(), String> {
    let mut f = File::open(src).map_err(|e| e.to_string())?;
    let len = f.metadata().map_err(|e| e.to_string())?.len();
    let top = top_level(&mut f)?;
    let read = |f: &mut File, at: u64, size: u64| -> Result<Vec<u8>, String> {
        if size > 64 * 1024 * 1024 {
            return Err("mp4: header too big".into());
        }
        let mut v = vec![0u8; size as usize];
        f.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
        f.read_exact(&mut v).map_err(|e| e.to_string())?;
        Ok(v)
    };
    let &(_, at, size) = top.iter().find(|(k, _, _)| k == b"moov").ok_or("mp4: no moov")?;
    let moov_box = read(&mut f, at, size)?;
    let moov = boxes(&moov_box)?.into_iter().next().ok_or("mp4: no moov")?.body.to_vec();
    let traks: Vec<Bx> = boxes(&moov)?.into_iter().filter(|b| &b.kind == b"trak").collect();
    if traks.len() != 1 {
        return Err(format!("mp4: {} tracks", traks.len()));
    }
    let tkhd = need(traks[0].body, b"tkhd")?;
    let track = be32(tkhd.body, if tkhd.body.first() == Some(&1) { 20 } else { 12 })?;
    let mut trex = Defaults::default();
    if let Some(mvex) = find(&moov, b"mvex")? {
        for t in boxes(mvex.body)?.into_iter().filter(|b| &b.kind == b"trex") {
            if be32(t.body, 4)? == track {
                trex = Defaults { dur: be32(t.body, 12)?, size: be32(t.body, 16)?, flags: be32(t.body, 20)? };
            }
        }
    }
    let mut samples = Vec::new();
    for &(kind, at, size) in &top {
        if &kind == b"moof" {
            let m = read(&mut f, at, size)?;
            let body = boxes(&m)?.into_iter().next().ok_or("mp4: empty moof")?.body;
            fragment_samples(body, at, track, trex, &mut samples)?;
        }
    }
    if samples.is_empty() {
        return Err("mp4: no samples".into());
    }
    if samples.iter().any(|s| s.pos + s.size as u64 > len) {
        return Err("mp4: samples past the end".into());
    }
    let total: u64 = samples.iter().map(|s| s.size as u64).sum();
    let mut ftyp = b"isom".to_vec();
    ftyp.extend(512u32.to_be_bytes());
    ftyp.extend_from_slice(b"isomiso2avc1mp41");
    let ftyp = make(b"ftyp", &ftyp);
    let large = total + 8 > u32::MAX as u64;
    let mdat_head = if large { 16 } else { 8 };
    // the header's length does not depend on where the data is (64-bit offsets): measured once, then written
    let moov_len = plain_moov(&moov, &samples, 0)?.len() as u64;
    let data_at = ftyp.len() as u64 + moov_len + mdat_head;
    let new_moov = plain_moov(&moov, &samples, data_at)?;
    let out = File::create(dst).map_err(|e| e.to_string())?;
    let mut w = BufWriter::with_capacity(1 << 20, out);
    let io = |e: std::io::Error| e.to_string();
    w.write_all(&ftyp).map_err(io)?;
    w.write_all(&new_moov).map_err(io)?;
    if large {
        w.write_all(&1u32.to_be_bytes()).map_err(io)?;
        w.write_all(b"mdat").map_err(io)?;
        w.write_all(&(total + 16).to_be_bytes()).map_err(io)?;
    } else {
        w.write_all(&(total as u32 + 8).to_be_bytes()).map_err(io)?;
        w.write_all(b"mdat").map_err(io)?;
    }
    let mut r = BufReader::with_capacity(1 << 20, f);
    let mut cur = u64::MAX;
    for s in &samples {
        if s.pos != cur {
            r.seek(SeekFrom::Start(s.pos)).map_err(io)?;
        }
        let n = std::io::copy(&mut (&mut r).take(s.size as u64), &mut w).map_err(io)?;
        if n != s.size as u64 {
            return Err("mp4: cut short".into());
        }
        cur = s.pos + s.size as u64;
    }
    w.flush().map_err(io)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 64-bit box size that would wrap around: refused, never a loop (audit #15).
    #[test]
    fn a_box_size_that_wraps_is_refused() {
        let path = std::env::temp_dir().join(format!("plume-music-test-wrap-{}.mp4", std::process::id()));
        let mut b = make(b"ftyp", b"isom\0\0\0\0");
        b.extend_from_slice(&1u32.to_be_bytes());
        b.extend_from_slice(b"free");
        b.extend_from_slice(&(u64::MAX - b.len() as u64 + 9).to_be_bytes());
        b.extend_from_slice(&[0u8; 32]);
        std::fs::write(&path, &b).unwrap();
        let r = top_level(&mut File::open(&path).unwrap());
        let _ = std::fs::remove_file(&path);
        assert!(r.is_err(), "{r:?}");
    }

    fn full(kind: &[u8; 4], version: u8, flags: u32, body: &[u8]) -> Vec<u8> {
        let mut b = ((version as u32) << 24 | flags).to_be_bytes().to_vec();
        b.extend_from_slice(body);
        make(kind, &b)
    }
    fn u32s(v: &[u32]) -> Vec<u8> {
        v.iter().flat_map(|x| x.to_be_bytes()).collect()
    }

    /// A small file as YouTube makes them: a header, then two fragments of three samples each.
    fn dash() -> (Vec<u8>, Vec<Vec<u8>>) {
        let ftyp = make(b"ftyp", b"dash\0\0\0\0iso6avc1mp41");
        let mvhd = full(b"mvhd", 0, 0, &u32s(&[0, 0, 1000, 0, 0x10000, 0x0100_0000]));
        let tkhd = full(b"tkhd", 0, 3, &u32s(&[0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        let mdhd = full(b"mdhd", 0, 0, &u32s(&[0, 0, 90000, 0, 0x55c4_0000]));
        let stsd = full(b"stsd", 0, 0, &u32s(&[0]));
        let empty = |k: &[u8; 4], n: usize| full(k, 0, 0, &u32s(&vec![0; n]));
        let stbl = make(b"stbl", &[stsd, empty(b"stts", 1), empty(b"stsc", 1), empty(b"stsz", 2), empty(b"stco", 1)].concat());
        let minf = make(b"minf", &stbl);
        let mdia = make(b"mdia", &[mdhd, minf].concat());
        let trak = make(b"trak", &[tkhd, mdia].concat());
        let trex = full(b"trex", 0, 0, &u32s(&[1, 1, 3000, 0, 0x0001_0000]));
        let mvex = make(b"mvex", &trex);
        let moov = make(b"moov", &[mvhd, trak, mvex].concat());
        let mut file = [ftyp, moov, make(b"sidx", &[0; 20])].concat();
        let mut pics = Vec::new();
        for frag in 0..2u32 {
            let frames: Vec<Vec<u8>> = (0..3u32).map(|i| vec![(frag * 3 + i) as u8 + 1; 10 + (frag * 3 + i) as usize]).collect();
            // default base is the moof; sizes and composition offsets per sample; the first is a key frame
            let tfhd = full(b"tfhd", 0, 0x20000, &u32s(&[1]));
            let mut run = vec![3u32, 0, 0x0200_0000];
            for (i, p) in frames.iter().enumerate() {
                run.extend([p.len() as u32, if i == 1 { 6000 } else { 0 }]);
            }
            let trun_len = 8 + 4 + 12 + 3 * 8;
            let traf_len = 8 + 16 + trun_len;
            let moof_len = 8 + 16 + traf_len;
            run[1] = moof_len as u32 + 8;
            let trun = full(b"trun", 0, 0x1 | 0x4 | 0x200 | 0x800, &u32s(&run));
            let traf = make(b"traf", &[tfhd, trun].concat());
            let moof = make(b"moof", &[full(b"mfhd", 0, 0, &u32s(&[frag + 1])), traf].concat());
            assert_eq!(moof.len(), moof_len);
            file.extend(moof);
            file.extend(make(b"mdat", &frames.concat()));
            pics.extend(frames);
        }
        (file, pics)
    }

    #[test]
    fn rewrites_fragments_as_one_table() {
        let dir = std::env::temp_dir().join(format!("plume-mp4-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (src, dst) = (dir.join("a.mp4"), dir.join("b.mp4"));
        let (file, pics) = dash();
        std::fs::write(&src, &file).unwrap();
        assert!(fragmented(&src));
        defragment(&src, &dst).unwrap();
        assert!(!fragmented(&dst));
        let out = std::fs::read(&dst).unwrap();
        let top = boxes(&out).unwrap();
        let kinds: Vec<&[u8]> = top.iter().map(|b| &b.kind[..]).collect();
        assert_eq!(kinds, [&b"ftyp"[..], b"moov", b"mdat"]);
        let moov = top[1].body;
        assert!(find(moov, b"mvex").unwrap().is_none());
        let trak = need(moov, b"trak").unwrap();
        let mdia = need(trak.body, b"mdia").unwrap();
        // 6 samples of 3000 at 90 kHz: 0.2 s; the movie counts in ms
        assert_eq!(be32(need(mdia.body, b"mdhd").unwrap().body, 16).unwrap(), 18000);
        assert_eq!(be32(need(moov, b"mvhd").unwrap().body, 16).unwrap(), 200);
        assert_eq!(be32(need(trak.body, b"tkhd").unwrap().body, 20).unwrap(), 200);
        let stbl = need(need(mdia.body, b"minf").unwrap().body, b"stbl").unwrap();
        let stsz = need(stbl.body, b"stsz").unwrap().body;
        let co64 = need(stbl.body, b"co64").unwrap().body;
        assert_eq!(be32(co64, 4).unwrap(), 6);
        for (i, p) in pics.iter().enumerate() {
            assert_eq!(be32(stsz, 12 + i * 4).unwrap() as usize, p.len());
            let at = be64(co64, 8 + i * 8).unwrap() as usize;
            assert_eq!(&out[at..at + p.len()], &p[..], "sample {i}");
        }
        // only the first sample of each fragment is a key frame
        assert_eq!(need(stbl.body, b"stss").unwrap().body[4..], u32s(&[2, 1, 4]));
        assert_eq!(need(stbl.body, b"stts").unwrap().body[4..], u32s(&[1, 6, 3000]));
        assert_eq!(need(stbl.body, b"ctts").unwrap().body[4..], u32s(&[5, 1, 0, 1, 6000, 2, 0, 1, 6000, 1, 0]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn leaves_other_files_alone() {
        let dir = std::env::temp_dir().join(format!("plume-mp4b-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("plain.mp4");
        std::fs::write(&p, [make(b"ftyp", b"isom\0\0\0\0"), make(b"moov", &[]), make(b"mdat", &[1, 2, 3])].concat()).unwrap();
        assert!(!fragmented(&p));
        assert!(defragment(&p, &dir.join("x.mp4")).is_err());
        std::fs::write(&p, b"not a video at all").unwrap();
        assert!(!fragmented(&p));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
