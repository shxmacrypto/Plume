//! Reads the MP4 files Plume Replay wrote (and most others): how long, how large, where the whole pictures are, and
//! the packets of a part of it.
//!
//! Only the index is read. Nothing it says is believed: a file may be damaged, and a wrong number must give no answer,
//! never a crash nor a memory that fills up.

use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

/// What the index of a file says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub secs: f64,
    pub w: u32,
    pub h: u32,
    pub fps: f64,
    /// When it was made (seconds since 1904, universal time; 0: not said).
    pub when: u32,
    /// The names of its sound tracks.
    pub sounds: Vec<String>,
    /// The times of its whole pictures, in seconds: a part can start there without anything being encoded again.
    pub whole: Vec<f64>,
    /// The bytes before each of them, sound included, then all the bytes: what a part weighs.
    pub heavy: Vec<u64>,
}

/// Reads the index only: a millisecond, whatever the size of the file.
pub fn facts(path: &Path) -> Option<Facts> {
    // (others may rename it, write in it or bin it meanwhile: this is how Rust opens files on Windows)
    Movie::read(&mut File::open(path).ok()?).map(|m| m.facts())
}

/// The most an index may weigh (twenty hours of a clip take half of it).
const MOST: u64 = 96 << 20;
/// The most samples a track written little by little may have, and the most pictures (two days): a wrong count must not
/// fill the memory.
const SAMPLES: u64 = 24 << 20;
const PICTURES: u32 = 10_000_000;
/// No time of a real file is past this, in units of its track.
const FAR: i64 = 1 << 52;

/// Samples that follow each other in the file.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Chunk {
    at: u64,
    first: u32,
    n: u32,
    /// Which description (box "stsd") they follow, from 1.
    kind: u32,
}

/// Samples that follow each other and last as long as each other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Run {
    pub first: u32,
    pub at: i64,
    pub each: u32,
}

#[derive(Clone, Debug, PartialEq)]
enum Sizes {
    /// All alike, and how many (raw sound: 48 000 a second).
    Same(u32, u32),
    Each(Vec<u32>),
}

/// A stretch of the file: `n` samples of the same description.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub at: u64,
    pub len: u64,
    pub n: u32,
    pub kind: u32,
}

/// A picture, in the order of the file. `at`: when it is shown, in the track's units, from the beginning of the clip.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picture {
    pub at: i64,
    pub key: bool,
}

#[derive(Clone, Debug)]
pub struct Track {
    /// Played (the others are for editors).
    pub on: bool,
    pub name: String,
    /// Its units in a second.
    pub scale: u32,
    pub w: u32,
    pub h: u32,
    /// The kind of its packets ("avc1", "mp4a").
    pub code: [u8; 4],
    /// Its box, as it is in the file.
    pub boxed: Vec<u8>,
    id: u32,
    /// How many, and how long each lasts; how much later each is shown than it is decoded; the whole ones, from 0.
    times: Vec<(u32, u32)>,
    late: Vec<(u32, i32)>,
    keys: Option<Vec<u32>>,
    sizes: Sizes,
    chunks: Vec<Chunk>,
    /// The same as `times`, laid out; and the end of the last.
    runs: Vec<Run>,
    end: i64,
    /// What the file asks to leave out: the time that is 0 for who watches, and where it stops.
    pub shift: i64,
    stop: Option<i64>,
}

pub struct Movie {
    pub picture: Track,
    pub sounds: Vec<Track>,
    pub when: u32,
    /// The first box of a QuickTime file, whose sounds are described another way.
    pub quicktime: Option<Vec<u8>>,
    /// It was written little by little: its index is in pieces all along the file.
    pub pieces: bool,
}

fn word(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(d.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

fn long(d: &[u8], at: usize) -> Option<u64> {
    Some((word(d, at)? as u64) << 32 | word(d, at.checked_add(4)?)? as u64)
}

/// The lines of a table: its count is at `at`, each line has `N` numbers. None when the box is too short for them.
fn lines<const N: usize>(d: &[u8], at: usize) -> Option<impl Iterator<Item = [u32; N]> + '_> {
    let n = word(d, at)? as usize;
    let all = d.get(at + 4..)?.get(..n.checked_mul(4 * N)?)?;
    Some(all.chunks_exact(4 * N).map(|l| std::array::from_fn(|i| word(l, 4 * i).unwrap_or(0))))
}

/// The boxes of `d`: name, content, and all of it. It stops at the first that makes no sense.
pub fn boxes(d: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8], &[u8])> {
    let mut rest = d;
    std::iter::from_fn(move || {
        let name: [u8; 4] = rest.get(4..8)?.try_into().ok()?;
        let (n, head) = match word(rest, 0)? {
            0 => (rest.len() as u64, 8),
            1 => (long(rest, 8)?, 16),
            n => (n as u64, 8),
        };
        let whole = rest.get(..usize::try_from(n).ok()?)?;
        let inside = whole.get(head..)?;
        rest = &rest[whole.len()..];
        Some((name, inside, whole))
    })
}

pub fn inside<'a>(d: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
    boxes(d).find(|b| b.0 == *name).map(|b| b.1)
}

fn text(b: &[u8]) -> String {
    let b = b.split(|c| *c == 0).next().unwrap_or(&[]);
    // (QuickTime writes the length first)
    let b = if b.first().is_some_and(|n| *n as usize == b.len() - 1) { &b[1..] } else { b };
    String::from_utf8_lossy(b).trim().to_string()
}

impl Sizes {
    fn count(&self) -> u32 {
        match self {
            Sizes::Same(_, n) => *n,
            Sizes::Each(v) => v.len() as u32,
        }
    }

    fn sum(&self, a: u32, b: u32) -> u64 {
        match self {
            Sizes::Same(size, _) => *size as u64 * b.saturating_sub(a) as u64,
            Sizes::Each(v) => v.get(a as usize..b as usize).map_or(0, |v| v.iter().map(|n| *n as u64).sum()),
        }
    }
}

impl Track {
    /// A track as its box describes it. `file`: the bytes of the whole file. None in it: a kind that is of no use here.
    fn read(d: &[u8], movie: u32, file: u64) -> Option<Option<(bool, Track)>> {
        let (mut on, mut id, mut w, mut h) = (true, 0, 0, 0);
        if let Some(k) = inside(d, b"tkhd") {
            on = word(k, 0)? & 1 != 0;
            id = word(k, if k.first() == Some(&1) { 20 } else { 12 })?;
            let end = k.len().checked_sub(8)?;
            (w, h) = (word(k, end)? >> 16, word(k, end + 4)? >> 16);
        }
        let media = inside(d, b"mdia")?;
        let kind = inside(media, b"hdlr")?;
        let sound = match kind.get(8..12)? {
            b"vide" => false,
            b"soun" => true,
            _ => return Some(None),
        };
        let mut name = text(kind.get(24..).unwrap_or(&[]));
        if let Some(n) = inside(d, b"udta").and_then(|u| inside(u, b"name")) {
            name = Some(text(n)).filter(|n| !n.is_empty()).unwrap_or(name);
        }
        let m = inside(media, b"mdhd")?;
        let scale = word(m, if m.first() == Some(&1) { 20 } else { 12 })?;
        if scale == 0 {
            return None;
        }
        let tables = inside(inside(media, b"minf")?, b"stbl")?;
        let about = inside(tables, b"stsd")?;
        let code = about.get(12..16)?.try_into().ok()?;
        if !sound && (w == 0 || h == 0) {
            let of = |at| about.get(at..at + 2).map(|b| u16::from_be_bytes([b[0], b[1]]) as u32);
            (w, h) = (of(40)?, of(42)?);
        }
        let mut t = Track {
            on,
            name,
            scale,
            w,
            h,
            code,
            boxed: d.to_vec(),
            id,
            times: vec![],
            late: vec![],
            keys: None,
            sizes: Sizes::Each(vec![]),
            chunks: vec![],
            runs: vec![],
            end: 0,
            shift: 0,
            stop: None,
        };
        t.tables(tables, file, sound)?;
        if let Some(e) = inside(d, b"edts").and_then(|e| inside(e, b"elst")) {
            t.edits(e, movie)?;
        }
        Some(Some((sound, t)))
    }

    fn tables(&mut self, d: &[u8], file: u64, sound: bool) -> Option<()> {
        let (mut each, mut by) = (vec![], vec![]);
        for (name, b, _) in boxes(d) {
            match &name {
                b"stts" => self.times = lines::<2>(b, 4)?.map(|[n, long]| (n, long)).collect(),
                // (written without a sign by most; those that mean "later than four billion" mean "earlier")
                b"ctts" => self.late = lines::<2>(b, 4)?.map(|[n, by]| (n, by as i32)).collect(),
                b"stss" => self.keys = Some(lines::<1>(b, 4)?.map(|[n]| n.wrapping_sub(1)).collect()),
                b"stsz" => {
                    self.sizes = match word(b, 4)? {
                        0 => Sizes::Each(lines::<1>(b, 8)?.map(|[n]| n).collect()),
                        size => Sizes::Same(size, word(b, 8)?),
                    }
                }
                b"stco" => each = lines::<1>(b, 4)?.map(|[at]| at as u64).collect(),
                b"co64" => each = lines::<2>(b, 4)?.map(|[a, b]| (a as u64) << 32 | b as u64).collect(),
                b"stsc" => by = lines::<3>(b, 4)?.collect(),
                _ => {}
            }
        }
        // (as many samples as the file can hold; every picture is looked at one by one: never millions of nothings)
        if let Sizes::Same(size, n) = self.sizes
            && (size as u64 * n as u64 > file || !sound && size < 16)
        {
            return None;
        }
        let all = self.sizes.count();
        let (mut first, mut line) = (0u32, 0);
        self.chunks.reserve_exact(each.len());
        for (i, at) in each.into_iter().enumerate() {
            while by.get(line + 1).is_some_and(|l| l[0] as usize <= i + 1) {
                line += 1;
            }
            let [_, n, kind] = *by.get(line)?;
            let n = n.min(all - first);
            if n > 0 {
                self.chunks.push(Chunk { at, first, n, kind });
                first += n;
            }
        }
        // (the pieces of a file written little by little go on from there)
        self.end = self.times.iter().try_fold(0i64, |t, (n, each)| t.checked_add(*n as i64 * *each as i64)).unwrap_or(0);
        (first == all).then_some(())
    }

    /// What is left out at the beginning (the pictures and the sound that decoders need first), and at the end.
    fn edits(&mut self, d: &[u8], movie: u32) -> Option<()> {
        let wide = d.first() == Some(&1);
        let n = word(d, 4)?.min(1000) as usize;
        let mut late = 0i128;
        for i in 0..n {
            let at = 8 + i * if wide { 20 } else { 12 };
            let (lasts, from) = if wide { (long(d, at)?, long(d, at + 8)? as i64) } else { (word(d, at)? as u64, word(d, at + 4)? as i32 as i64) };
            let lasts = lasts as i128 * self.scale as i128 / movie.max(1) as i128;
            if from == -1 {
                late += lasts;
                continue;
            }
            self.shift = i64::try_from(from as i128 - late).ok().filter(|s| s.abs() < FAR)?;
            // (nothing told: until the end; several stretches: their beginning is what counts)
            if lasts > 0 && i + 1 == n {
                self.stop = i64::try_from(late + lasts).ok();
            }
            break;
        }
        Some(())
    }

    /// Lays the times out, once every piece is known, and sees that all is in the file.
    fn settle(&mut self, file: u64) -> Option<()> {
        let all = self.sizes.count();
        let (mut first, mut at) = (0u32, 0i64);
        for (n, each) in std::mem::take(&mut self.times) {
            let n = n.min(all - first);
            if n == 0 {
                continue;
            }
            self.runs.push(Run { first, at, each });
            first += n;
            at = at.checked_add((n as i64).checked_mul(each as i64)?).filter(|t| *t < FAR)?;
        }
        if first < all {
            // (a table cut short: the last ones last as long as the one before)
            at = at.checked_add((all - first) as i64 * self.runs.last()?.each as i64).filter(|t| *t < FAR)?;
        }
        self.end = at;
        if let Some(k) = &mut self.keys {
            k.retain(|k| *k < all);
            k.sort_unstable();
        }
        self.chunks.iter().all(|c| c.at.checked_add(self.sizes.sum(c.first, c.first + c.n)).is_some_and(|e| e <= file)).then_some(())
    }

    pub fn count(&self) -> u32 {
        self.sizes.count()
    }

    pub fn bytes(&self) -> u64 {
        self.sizes.sum(0, self.count())
    }

    /// The samples by stretches that last the same, on the track's own time (`shift` is still to be taken off).
    pub fn runs(&self) -> &[Run] {
        &self.runs
    }

    /// The end, for who watches, in the track's units.
    pub fn end(&self) -> i64 {
        let e = self.end - self.shift;
        self.stop.map_or(e, |s| s.min(e))
    }

    /// The bytes of samples `a` to `b` (not included).
    pub fn weight(&self, a: u32, b: u32) -> u64 {
        self.sizes.sum(a, b.min(self.count()))
    }

    /// The size of each sample; None: all have the first one's.
    pub fn sizes(&self, a: u32, b: u32) -> (u32, Option<&[u32]>) {
        match &self.sizes {
            Sizes::Same(size, _) => (*size, None),
            Sizes::Each(v) => (0, v.get(a as usize..b as usize)),
        }
    }

    /// Where samples `a` to `b` (not included) are in the file.
    pub fn places(&self, a: u32, b: u32) -> Vec<Place> {
        let mut i = self.chunks.partition_point(|c| c.first + c.n <= a);
        let mut out = vec![];
        while let Some(c) = self.chunks.get(i).filter(|c| c.first < b) {
            let (from, to) = (a.max(c.first), b.min(c.first + c.n));
            out.push(Place { at: c.at + self.sizes.sum(c.first, from), len: self.sizes.sum(from, to), n: to - from, kind: c.kind });
            i += 1;
        }
        out
    }

    /// Every picture, in the order of the file.
    pub fn pictures(&self) -> Vec<Picture> {
        let all = self.count();
        let mut out = Vec::with_capacity(all as usize);
        let mut late = self.late.iter().flat_map(|(n, by)| std::iter::repeat_n(*by, *n as usize));
        let mut keys = self.keys.as_ref().map(|k| k.iter().copied().peekable());
        for (i, r) in self.runs.iter().enumerate() {
            let end = self.runs.get(i + 1).map_or(all, |n| n.first);
            for n in r.first..end {
                let mut key = true;
                if let Some(k) = &mut keys {
                    key = false;
                    while k.next_if(|k| *k <= n).inspect(|k| key |= *k == n).is_some() {}
                }
                out.push(Picture { at: r.at + (n - r.first) as i64 * r.each as i64 + late.next().unwrap_or(0) as i64 - self.shift, key });
            }
        }
        // (a file that marks no whole picture at all starts with one all the same)
        if let Some(p) = out.first_mut()
            && self.keys.as_ref().is_some_and(|k| k.is_empty())
        {
            p.key = true;
        }
        out
    }

    /// The pieces of a file that was written little by little (OBS): `d` is the inside of one "moof", at `at`.
    fn piece(&mut self, d: &[u8], at: u64, usual: &[u32; 3], next: &mut u64, file: u64) -> Option<()> {
        let head = inside(d, b"tfhd")?;
        let flags = word(head, 0)?;
        let mut p = 8;
        let mut take = |bit: u32| -> Option<Option<u32>> {
            if flags & bit == 0 {
                return Some(None);
            }
            p += 4;
            word(head, p - 4).map(Some)
        };
        // where the bytes are counted from: said, or the "moof", or where the piece before ended
        let base = match (take(1)?, if flags & 1 != 0 { take(1)? } else { None }) {
            (Some(a), Some(b)) => (a as u64) << 32 | b as u64,
            _ if flags & 0x2_0000 != 0 => at,
            _ => *next,
        };
        let kind = take(2)?.unwrap_or(1);
        let (each, size, how) = (take(8)?.unwrap_or(usual[0]), take(0x10)?.unwrap_or(usual[1]), take(0x20)?.unwrap_or(usual[2]));
        let mut from = base;
        if let Some(t) = inside(d, b"tfdt") {
            let t = if t.first() == Some(&1) { long(t, 4)? } else { word(t, 4)? as u64 };
            let t = i64::try_from(t).ok().filter(|t| *t < FAR)?;
            // (a hole between two pieces: the last sample before it lasts until there; a track starts where it says)
            let hole = u32::try_from(t.saturating_sub(self.end)).unwrap_or(0);
            if hole > 0 {
                match self.times.last_mut() {
                    Some((1, long)) => *long = long.checked_add(hole)?,
                    Some((n, long)) => {
                        *n -= 1;
                        let long = long.checked_add(hole)?;
                        self.times.push((1, long));
                    }
                    None => self.shift -= hole as i64,
                }
                self.end = t;
            }
        }
        let Sizes::Each(sizes) = &mut self.sizes else { return None };
        for (_, r, _) in boxes(d).filter(|b| b.0 == *b"trun") {
            let (flags, n) = (word(r, 0)?, word(r, 4)?);
            let signed = r.first() == Some(&1);
            let mut p = 8;
            if flags & 1 != 0 {
                from = base.checked_add_signed(word(r, p)? as i32 as i64)?;
                p += 4;
            }
            let mut first_how = None;
            if flags & 4 != 0 {
                first_how = word(r, p);
                p += 4;
            }
            let each_line = (flags >> 8 & 0xf).count_ones() as usize * 4;
            // (lines that are there, or samples that weigh something: a wrong count goes no further)
            if each_line == 0 && (size == 0 || n as u64 * size as u64 > file) || n as usize * each_line > r.len() || sizes.len() as u64 + n as u64 > SAMPLES {
                return None;
            }
            let first = sizes.len() as u32;
            let mut bytes = 0u64;
            for i in 0..n {
                let mut get = |bit: u32, usual: u32| {
                    if flags & bit == 0 {
                        return Some(usual);
                    }
                    p += 4;
                    word(r, p - 4)
                };
                let (long, len, how) = (get(0x100, each)?, get(0x200, size)?, get(0x400, if i == 0 { first_how.unwrap_or(how) } else { how })?);
                let by = get(0x800, 0)?;
                let by = if signed { by as i32 } else { i32::try_from(by).ok()? };
                match self.times.last_mut() {
                    Some(t) if t.1 == long => t.0 += 1,
                    _ => self.times.push((1, long)),
                }
                match self.late.last_mut() {
                    Some(t) if t.1 == by => t.0 += 1,
                    _ => self.late.push((1, by)),
                }
                // (bit 16: it needs others)
                if how & 0x1_0000 == 0 {
                    self.keys.get_or_insert_default().push(first + i);
                }
                self.end = self.end.checked_add(long as i64).filter(|t| *t < FAR)?;
                sizes.push(len);
                bytes += len as u64;
            }
            if n > 0 {
                self.chunks.push(Chunk { at: from, first, n, kind });
            }
            from = from.checked_add(bytes)?;
        }
        *next = from;
        Some(())
    }
}

impl Movie {
    /// None: it is no MP4, or it is damaged.
    pub fn read(f: &mut (impl Read + Seek)) -> Option<Movie> {
        let file = f.seek(SeekFrom::End(0)).ok()?;
        let (mut movie, mut quicktime): (Option<Movie>, _) = (None, None);
        // what each piece of a file written little by little leaves unsaid: track, how long, how heavy, which
        let mut usual: Vec<(u32, [u32; 3])> = vec![];
        let (mut at, mut budget) = (0u64, MOST);
        for _ in 0..400_000 {
            // (the head of each box: its size on four bytes or eight, its name)
            let mut head = [0u8; 16];
            let have = (file - at).min(16) as usize;
            if have < 8 || f.seek(SeekFrom::Start(at)).is_err() {
                break;
            }
            f.read_exact(&mut head[..have]).ok()?;
            let (n, skip) = match word(&head, 0)? {
                0 => (file - at, 8),
                1 => (long(&head, 8)?, 16),
                n => (n as u64, 8),
            };
            let name = &head[4..8];
            if n < skip || at == 0 && !(name.iter().all(|c| c.is_ascii_alphanumeric() || *c == b' ')) {
                break;
            }
            let Some(end) = at.checked_add(n).filter(|e| *e <= file) else { break };
            if matches!(name, b"moov" | b"moof" | b"ftyp") {
                budget = budget.checked_sub(n)?;
                let mut d = vec![];
                d.try_reserve_exact(n as usize).ok()?;
                d.resize(n as usize, 0);
                f.seek(SeekFrom::Start(at)).ok()?;
                f.read_exact(&mut d).ok()?;
                let inner = d.get(skip as usize..)?;
                match name {
                    b"ftyp" => quicktime = (inner.get(..4) == Some(b"qt  ")).then(|| d.clone()),
                    b"moov" if movie.is_none() => {
                        let m = Movie::index(inner, file)?;
                        if let Some(more) = inside(inner, b"mvex") {
                            for (_, t, _) in boxes(more).filter(|b| b.0 == *b"trex") {
                                usual.push((word(t, 4)?, [word(t, 12)?, word(t, 16)?, word(t, 20)?]));
                            }
                        }
                        movie = Some(m);
                        // (nothing else to look for)
                        if usual.is_empty() {
                            break;
                        }
                    }
                    b"moof" => {
                        let m = movie.as_mut()?;
                        m.pieces = true;
                        let mut next = at;
                        for (_, t, _) in boxes(inner).filter(|b| b.0 == *b"traf") {
                            let id = inside(t, b"tfhd").and_then(|h| word(h, 4))?;
                            let usual = usual.iter().find(|u| u.0 == id).map_or([0; 3], |u| u.1);
                            if let Some(k) = std::iter::once(&mut m.picture).chain(&mut m.sounds).find(|k| k.id == id) {
                                k.piece(t, at, &usual, &mut next, file)?;
                            }
                        }
                    }
                    _ => {}
                }
            }
            at = end;
        }
        let mut m = movie?;
        m.quicktime = quicktime;
        for t in std::iter::once(&mut m.picture).chain(&mut m.sounds) {
            t.settle(file)?;
        }
        m.sounds.retain(|s| s.count() > 0);
        (1..=PICTURES).contains(&m.picture.count()).then_some(m)
    }

    fn index(d: &[u8], file: u64) -> Option<Movie> {
        let head = inside(d, b"mvhd")?;
        let wide = head.first() == Some(&1);
        let when = if wide { u32::try_from(long(head, 4)?).unwrap_or(0) } else { word(head, 4)? };
        let scale = word(head, if wide { 20 } else { 12 })?;
        let (mut pictures, mut sounds) = (vec![], vec![]);
        for (_, t, _) in boxes(d).filter(|b| b.0 == *b"trak").take(64) {
            if let Some((sound, t)) = Track::read(t, scale, file)? {
                if sound { sounds.push(t) } else { pictures.push(t) }
            }
        }
        // (a cover may be there too, as a track of a single picture)
        let real = pictures.iter().position(|t: &Track| t.count() != 1).unwrap_or(0);
        (!pictures.is_empty()).then(|| Movie { picture: pictures.swap_remove(real), sounds, when, quicktime: None, pieces: false })
    }

    /// The sound that is played.
    pub fn heard(&self) -> Option<&Track> {
        self.sounds.iter().find(|s| s.on).or(self.sounds.first())
    }

    pub fn facts(&self) -> Facts {
        let t = &self.picture;
        let pictures = t.pictures();
        let secs = |at: i64, scale: u32| at.max(0) as f64 / scale as f64;
        let mut shown: Vec<i64> = pictures.iter().map(|p| p.at).collect();
        shown.sort_unstable();
        // the rate: from the steps between pictures, without the longest (a screen that did not move leaves holes) nor the
        // shortest; a mean of the others, for some programs round their times to the millisecond
        let mut steps: Vec<i64> = shown.windows(2).map(|w| w[1] - w[0]).collect();
        steps.sort_unstable();
        let most = &steps[steps.len() / 10..steps.len() - steps.len() / 10];
        let mean = most.iter().sum::<i64>() as f64 / most.len().max(1) as f64;
        let usual = most.get(most.len() / 2).copied().unwrap_or(0) as f64;
        let step = if mean > usual * 1.5 { usual } else { mean };
        let fps = if step > 0.0 { t.scale as f64 / step } else { 0.0 };
        let heard: u64 = self.sounds.iter().map(|s| s.bytes()).sum();
        let long = self.sounds.iter().map(|s| secs(s.end(), s.scale)).fold(secs(t.end(), t.scale), f64::max);
        let (mut whole, mut heavy, mut bytes): (Vec<f64>, Vec<u64>, u64) = (vec![], vec![], 0);
        for (i, p) in pictures.iter().enumerate() {
            if p.key && secs(p.at, t.scale) < long {
                let at = secs(p.at, t.scale);
                // (whole pictures the file asks to leave out: the last of them is where it starts)
                if at == 0.0 {
                    whole.clear();
                    heavy.clear();
                }
                whole.push(at);
                heavy.push(bytes + (heard as f64 * at / long.max(0.001)) as u64);
            }
            bytes += t.weight(i as u32, i as u32 + 1);
        }
        heavy.push(bytes + heard);
        Facts { secs: long, w: t.w, h: t.h, fps, when: self.when, sounds: self.sounds.iter().map(|s| s.name.clone()).collect(), whole, heavy }
    }
}

/// Clips made up for the tests, written as the app writes them.
#[cfg(test)]
pub mod sample {
    use super::{boxes, inside};
    use crate::engine::{
        clock::SECOND,
        mp4::{self, AAC, About, SOUND, Shape, Sound, be32, boxed, full},
        ring::Ring,
    };

    /// `heavy`: the bytes of a picture, by its number. A whole picture each second, two sounds.
    pub fn clip(secs: i64, fps: i64, heavy: impl Fn(i64) -> usize) -> Vec<u8> {
        let mut r = Ring::new((secs + 1) * SECOND, 1 << 30);
        for n in 0..secs * fps {
            r.picture(100 * SECOND + n * SECOND / fps, n % fps == 0, |b| b.extend((0..heavy(n)).map(|i| (n as usize + i) as u8)));
        }
        let long = |n: i64| n * AAC * SECOND / SOUND as i64;
        for n in 0..secs * SOUND as i64 / AAC {
            for track in 0..2 {
                r.sound(track, 100 * SECOND + long(n), |b| b.extend([track, n as u8, (n >> 8) as u8, 9]));
            }
        }
        let cut = r.before(i64::MAX, 1000 * SECOND).unwrap();
        let shape = Shape { w: 1920, h: 1080, fps: fps as u32, sps: vec![0x67, 100, 0, 40], pps: vec![0x68, 1] };
        let sounds = [0, 1].map(|track| Sound { track, name: ["All", "Mic\u{e9}"][track as usize].into(), bits: 160_000 });
        let mut out = vec![];
        mp4::write(&mut out, &cut, &About { shape: &shape, sounds: &sounds, title: "A clip", when: 3_800_000_000 }, 0).unwrap();
        out
    }

    /// A file written little by little: an empty index, then three pieces of 30 pictures of 40 bytes each, their data right after.
    pub fn pieces() -> Vec<u8> {
        let mut d = vec![];
        let blank = {
            let whole = clip(1, 30, |_| 50);
            let track = boxes(inside(&whole, b"moov").unwrap()).find(|b| b.0 == *b"trak").unwrap().2.to_vec();
            let from = track.windows(4).position(|w| w == b"stts").unwrap() - 4;
            let mut t = track[..from].to_vec();
            for (n, zeros) in [(b"stts", 1), (b"stsc", 1), (b"stsz", 2), (b"stco", 1)] {
                full(&mut t, n, 0, 0, |o| (0..zeros).for_each(|_| be32(o, 0)));
            }
            // the boxes around it are shorter now
            for name in [&b"trak"[..], b"mdia", b"minf", b"stbl"] {
                let at = t.windows(4).position(|w| w == name).unwrap() - 4;
                let n = (t.len() - at) as u32;
                t[at..at + 4].copy_from_slice(&n.to_be_bytes());
            }
            t
        };
        boxed(&mut d, b"moov", |o| {
            full(o, b"mvhd", 0, 0, |o| (0..24).for_each(|_| be32(o, 1000)));
            o.extend(&blank);
            boxed(o, b"mvex", |o| full(o, b"trex", 0, 0, |o| [1, 1, 3000, 40, 0x1_0000].iter().for_each(|v| be32(o, *v))));
        });
        for n in 0..3u32 {
            let from = d.len() as u32;
            let size = 8 + 16 + 8 + 16 + 16 + 24;
            boxed(&mut d, b"moof", |o| {
                full(o, b"mfhd", 0, 0, |o| be32(o, n + 1));
                boxed(o, b"traf", |o| {
                    full(o, b"tfhd", 0, 0x2_0000, |o| be32(o, 1));
                    full(o, b"tfdt", 0, 0, |o| be32(o, n * 90_000));
                    // 30 of them, the first a whole one
                    full(o, b"trun", 0, 5, |o| [30, size + 8, 0].iter().for_each(|v| be32(o, *v)));
                })
            });
            assert_eq!(d.len() as u32 - from, size);
            boxed(&mut d, b"mdat", |o| o.extend([n as u8; 1200]));
        }
        d
    }

    /// Numbers that always come in the same order.
    pub struct Dice(pub u64);

    impl Dice {
        pub fn roll(&mut self, most: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 % most.max(1) as u64) as usize
        }
    }

    /// Spoils a file: numbers of its index replaced, bytes changed, its end cut off.
    pub fn spoil(d: &[u8], dice: &mut Dice) -> Vec<u8> {
        let mut d = d.to_vec();
        let index = d.windows(4).position(|w| w == b"mdat").unwrap_or(d.len()).min(d.len());
        match dice.roll(8) {
            0 => d.truncate(dice.roll(d.len())),
            1 => {
                let at = dice.roll(index);
                d.drain(at..(at + 1 + dice.roll(40)).min(index));
            }
            _ => {
                for _ in 0..1 + dice.roll(3) {
                    let at = dice.roll(index - 4);
                    let v = [0, 1, 2, 7, 0xff, 0x7fff_ffff, 0x8000_0000, 0xffff_ffff, 0x00ff_ffff, dice.roll(1 << 32) as u32][dice.roll(10)];
                    // (as often as not where a number is)
                    let at = if dice.roll(2) == 0 { at & !3 } else { at };
                    match dice.roll(3) {
                        0 => d[at] = v as u8,
                        _ => d[at..at + 4].copy_from_slice(&v.to_be_bytes()),
                    }
                }
            }
        }
        d
    }
}

#[cfg(test)]
mod tests {
    use super::{sample::*, *};
    use crate::engine::mp4::{be32, boxed, full};
    use std::io::Cursor;

    fn read(d: &[u8]) -> Option<Movie> {
        Movie::read(&mut Cursor::new(d))
    }

    /// The same file with its index at the end, as most programs write it.
    fn index_last(d: &[u8]) -> Vec<u8> {
        let all: Vec<_> = boxes(d).collect();
        let (first, index, data) = (all[0].2, all[1].2, all[2].2);
        let mut index = index.to_vec();
        // (the places of the data: this much nearer)
        for i in 0..index.len() - 8 {
            if &index[i..i + 4] == b"co64" {
                for k in 0..word(&index, i + 8).unwrap() as usize {
                    let at = i + 12 + 8 * k;
                    let v = long(&index, at).unwrap() - index.len() as u64;
                    index[at..at + 8].copy_from_slice(&v.to_be_bytes());
                }
            }
        }
        [first, data, &index].concat()
    }

    /// Where a number is in the counts of "trun".
    fn be32_of(d: &[u8], v: u32) -> Vec<usize> {
        d.windows(4).enumerate().filter(|(_, w)| *w == b"trun").map(|(i, _)| i + 8).filter(|i| word(d, *i) == Some(v)).collect()
    }

    #[test]
    fn what_the_app_wrote() {
        let d = clip(5, 60, |n| 100 + (n % 7) as usize);
        let f = read(&d).unwrap().facts();
        assert_eq!((f.w, f.h, f.when, f.sounds.join("/")), (1920, 1080, 3_800_000_000, "All/Mic\u{e9}".into()));
        assert!((f.secs - 5.0).abs() < 0.03 && (f.fps - 60.0).abs() < 1e-9, "{f:?}");
        assert_eq!(f.whole, [0.0, 1.0, 2.0, 3.0, 4.0]);
        assert!(f.heavy.is_sorted() && f.heavy.len() == 6 && *f.heavy.last().unwrap() < d.len() as u64);
        assert_eq!(read(&index_last(&d)).unwrap().facts(), f, "the index may be at the end");
        // the bytes told are those of the picture
        let m = read(&d).unwrap();
        let p = m.picture.places(61, 62)[0];
        assert_eq!((p.len, d[p.at as usize + 4]), (100 + 61 % 7, (61 + 4) as u8));
        assert!(read(b"").is_none() && read(&[0; 5000]).is_none() && read(&d[..d.len() - 10]).is_none(), "what is not whole is not read");
    }

    #[test]
    fn a_still_screen_does_not_change_the_rate() {
        // (one picture in four was not there)
        let mut d = clip(4, 60, |_| 50);
        let at = d.windows(4).position(|w| w == b"stts").unwrap();
        d[at + 12..at + 16].copy_from_slice(&239u32.to_be_bytes());
        d[at + 16..at + 20].copy_from_slice(&1500u32.to_be_bytes());
        assert!((read(&d).unwrap().facts().fps - 60.0).abs() < 0.01);
    }

    #[test]
    fn what_a_file_asks_to_leave_out() {
        let d = clip(3, 30, |_| 50);
        let m = read(&d).unwrap();
        // half a second late, then from a tenth of a second on, for a second and a half
        let mut e = vec![];
        full(&mut e, b"elst", 0, 0, |o| [2, 500, u32::MAX, 0x1_0000, 1500, 9000, 0x1_0000].iter().for_each(|v| be32(o, *v)));
        let mut t = m.picture.clone();
        t.edits(&e[8..], 1000).unwrap();
        assert_eq!((t.shift, t.end()), (9000 - 45_000, 180_000));
        let mut whole = Movie { picture: t, sounds: vec![], when: 0, quicktime: None, pieces: false };
        assert_eq!(whole.facts().whole, [0.4, 1.4]);
        whole.picture.shift = 95_000;
        assert_eq!(whole.facts().whole[0], 0.0, "it starts on the whole picture before");
    }

    #[test]
    fn a_file_written_little_by_little() {
        let d = pieces();
        let m = read(&d).unwrap();
        assert_eq!((m.facts().secs, m.facts().whole, m.pieces), (3.0, vec![0.0, 1.0, 2.0], true));
        let p = m.picture.places(60, 61)[0];
        assert_eq!((d[p.at as usize - 1], d[p.at as usize], p.len), (b't', 2, 40));
        // (counts that nothing backs, again and again)
        let mut much = d.clone();
        for _ in 0..200 {
            boxed(&mut much, b"moof", |o| {
                boxed(o, b"traf", |o| {
                    full(o, b"tfhd", 0, 0x10, |o| [1, 1].iter().for_each(|v| be32(o, *v)));
                    full(o, b"trun", 0, 0, |o| be32(o, 3000));
                })
            });
        }
        much.resize(4 << 20, 0);
        let wrong = be32_of(&much, 3000);
        assert!(read(&much).is_some());
        for at in wrong {
            much[at..at + 4].copy_from_slice(&(4u32 << 20).to_be_bytes());
        }
        assert!(read(&much).is_none());
        let mut dice = Dice(5);
        for _ in 0..3000 {
            let mut bad = d.clone();
            for _ in 0..1 + dice.roll(3) {
                let at = dice.roll(bad.len());
                bad[at] = [0, 1, 0x7f, 0x80, 0xff][dice.roll(5)];
            }
            let _ = read(&bad).map(|m| m.facts());
        }
    }

    #[test]
    fn damaged_files_are_refused_quietly() {
        let d = clip(4, 30, |n| 40 + n as usize % 5);
        let last = index_last(&d);
        let mut dice = Dice(20_261_224);
        let (mut read_all, t) = (0, std::time::Instant::now());
        for i in 0..6000 {
            let bad = spoil(if i % 4 == 0 { &last } else { &d }, &mut dice);
            if let Some(f) = read(&bad).map(|m| m.facts()) {
                read_all += 1;
                assert!(f.secs.is_finite() && f.fps.is_finite() && f.whole.len() + 1 == f.heavy.len(), "{f:?}");
            }
        }
        // (many changes are harmless: a name, a date)
        assert!((100..5900).contains(&read_all), "{read_all}");
        assert!(t.elapsed().as_secs() < 30, "no wrong number makes it work for long");
    }
}
