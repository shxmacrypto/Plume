//! A folder sent to the phones as one ZIP file, made while it is sent. A phone's browser can only save single files;
//! a ZIP keeps the folder's paths on arrival (and so two files of the same name in different folders). Files are
//! stored as they are, not compressed (photos and videos are compressed already); nothing is written on the disk and
//! nothing is held whole in memory. The folder is walked again for each download: a phone gets it as it is now.
//!
//! Each file is read twice: once for its checksum, which goes in its header before its bytes (where every unzipper
//! looks for it, phones' included), then to send it. A file that changed in between ends the download, which the
//! phone then shows as failed, rather than giving it a damaged ZIP. Links inside the folder (symbolic links,
//! junctions) are never followed: they could lead out of it, or round in a loop.

use std::{
    collections::HashSet,
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

/// At most this many files and folders in one ZIP, and this many levels of folders.
pub const MAX_ITEMS: usize = 10_000;
pub const MAX_DEPTH: usize = 64;
/// Sizes and offsets from this one on are written the ZIP64 way (their 32-bit field says "see the 64-bit one").
const LIMIT32: u64 = 0xFFFF_FFFF;
const CHUNK: usize = 64 * 1024;
/// What is written so far is sent at once before a file of this size or more is read for its checksum.
const FLUSH_FROM: u64 = 4 * 1024 * 1024;
/// Bit 11: names are in UTF-8.
const FLAGS: u16 = 0x0800;
/// 1980-01-01 00:00, the first moment a ZIP can tell.
const DOS_START: (u16, u16) = (0, (1 << 5) | 1);

/// One file or folder of the ZIP.
#[derive(Clone, Debug)]
pub struct Item {
    /// Its path in the ZIP: "Holiday/2024/IMG_1.jpg", or "Holiday/2024/" for a folder.
    pub name: String,
    /// The file on this PC (None: a folder).
    pub path: Option<PathBuf>,
    pub size: u64,
    /// Last change, as MS-DOS time and date (local time).
    time: u16,
    date: u16,
}

/// What a folder holds, ready to be sent as a ZIP.
#[derive(Debug)]
pub struct Tree {
    /// The folder's own name: the first part of every path in the ZIP.
    pub root: String,
    pub items: Vec<Item>,
    /// How many files.
    pub files: usize,
    /// Links, and what could not be read: not in the ZIP.
    pub left_out: usize,
    /// Sizes and offsets from this one on are written the ZIP64 way (LIMIT32; the tests lower it).
    zip64_from: u64,
}

/// Why a folder cannot be sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// It holds no file.
    Empty,
    /// More than MAX_ITEMS files and folders, or more than MAX_DEPTH levels.
    TooBig,
    /// It cannot be read, or none of its files can.
    Unreadable,
}

/// The folder at `root`, for a ZIP.
pub fn walk(root: &Path) -> Result<Tree, Refusal> {
    walk_within(root, MAX_ITEMS, MAX_DEPTH)
}

fn walk_within(root: &Path, max_items: usize, max_depth: usize) -> Result<Tree, Refusal> {
    // the folder itself may be a link (the person chose it); links inside it are not followed
    let meta = std::fs::metadata(root).map_err(|_| Refusal::Unreadable)?;
    if !meta.is_dir() {
        return Err(Refusal::Unreadable);
    }
    let base = root_name(root);
    let mut tree = Tree { root: base.clone(), items: Vec::new(), files: 0, left_out: 0, zip64_from: LIMIT32 };
    // names already in the ZIP, in lower case: phones' disks often ignore case, like Windows'
    let mut taken = HashSet::new();
    taken.insert(base.to_lowercase());
    // folders still to read: on this PC, in the ZIP, how deep, its date (an explicit list: no recursion, however deep)
    let mut todo = vec![(root.to_path_buf(), base, 0usize, dos(&meta))];
    while let Some((dir, name, depth, (time, date))) = todo.pop() {
        let mut entries: Vec<std::fs::DirEntry> = match std::fs::read_dir(&dir) {
            Ok(list) => list
                .filter_map(|e| {
                    if e.is_err() {
                        tree.left_out += 1;
                    }
                    e.ok()
                })
                .collect(),
            Err(_) if depth == 0 => return Err(Refusal::Unreadable),
            Err(_) => {
                tree.left_out += 1;
                continue;
            }
        };
        entries.sort_by_key(|e| e.file_name());
        let prefix = format!("{name}/");
        if prefix.len() > u16::MAX as usize {
            return Err(Refusal::TooBig);
        }
        tree.items.push(Item { name: prefix.clone(), path: None, size: 0, time, date });
        let mut inner = Vec::new();
        for e in entries {
            let Ok(kind) = e.file_type() else {
                tree.left_out += 1;
                continue;
            };
            // a symbolic link or a junction (Windows counts both as links): left out
            if kind.is_symlink() {
                tree.left_out += 1;
                continue;
            }
            let own = e.file_name().to_string_lossy().to_string();
            if kind.is_dir() {
                if depth + 1 > max_depth {
                    return Err(Refusal::TooBig);
                }
                let when = e.metadata().map(|m| dos(&m)).unwrap_or(DOS_START);
                inner.push((e.path(), unique(&mut taken, &prefix, &own, true), depth + 1, when));
            } else if kind.is_file() {
                // readable now? (a file another program keeps locked, or one this user may not read, is left out)
                let Ok(meta) = File::open(e.path()).and_then(|f| f.metadata()) else {
                    tree.left_out += 1;
                    continue;
                };
                let name = unique(&mut taken, &prefix, &own, false);
                if name.len() > u16::MAX as usize {
                    return Err(Refusal::TooBig);
                }
                let (time, date) = dos(&meta);
                tree.items.push(Item { name, path: Some(e.path()), size: meta.len(), time, date });
                tree.files += 1;
            } else {
                tree.left_out += 1;
            }
            if tree.items.len() + inner.len() + todo.len() > max_items {
                return Err(Refusal::TooBig);
            }
        }
        // read in the order of their names
        todo.extend(inner.into_iter().rev());
    }
    match tree.files {
        0 if tree.left_out > 0 => Err(Refusal::Unreadable),
        0 => Err(Refusal::Empty),
        _ => Ok(tree),
    }
}

/// The folder's name ("Holiday"); for a drive, its letter ("E").
fn root_name(root: &Path) -> String {
    let name = match root.file_name() {
        Some(n) => n.to_string_lossy().to_string(),
        None => root.to_string_lossy().chars().filter(|c| c.is_alphanumeric()).collect(),
    };
    if name.is_empty() { "Folder".into() } else { name }
}

/// `prefix` + `own`, or "own (2).ext"… when a file or folder of that name (in any case) is in the ZIP already.
fn unique(taken: &mut HashSet<String>, prefix: &str, own: &str, folder: bool) -> String {
    let p = Path::new(own);
    let (stem, ext) = match (folder, p.file_stem(), p.extension()) {
        (false, Some(s), Some(e)) => (s.to_string_lossy().to_string(), format!(".{}", e.to_string_lossy())),
        _ => (own.to_string(), String::new()),
    };
    let mut n = 1u32;
    loop {
        let name = if n == 1 { format!("{prefix}{own}") } else { format!("{prefix}{stem} ({n}){ext}") };
        if taken.insert(name.to_lowercase()) {
            return name;
        }
        n += 1;
    }
}

/// A file's last change as MS-DOS time and date, in local time (what unzippers show).
fn dos(meta: &std::fs::Metadata) -> (u16, u16) {
    use std::os::windows::fs::MetadataExt;
    use windows::Win32::{
        Foundation::{FILETIME, SYSTEMTIME},
        System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
    };
    let t = meta.last_write_time();
    let ft = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
    let (mut utc, mut loc) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc).is_err() || SystemTimeToTzSpecificLocalTime(None, &utc, &mut loc).is_err() {
            return DOS_START;
        }
    }
    if loc.wYear < 1980 {
        return DOS_START;
    }
    let year = loc.wYear.min(2107) - 1980;
    ((loc.wHour << 11) | (loc.wMinute << 5) | (loc.wSecond / 2), (year << 9) | (loc.wMonth << 5) | loc.wDay)
}

impl Tree {
    /// What the phones receive: "Holiday.zip".
    pub fn zip_name(&self) -> String {
        format!("{}.zip", self.root)
    }

    /// The ZIP's exact size, announced before it is sent (headers do not depend on the checksums).
    pub fn len(&self) -> u64 {
        let (mut at, mut directory) = (0u64, 0u64);
        for it in &self.items {
            directory += central(it, 0, at, self.zip64_from).len() as u64;
            at += local(it, 0, self.zip64_from).len() as u64 + it.size;
        }
        at + directory + end(self.items.len() as u64, directory, at, self.zip64_from).len() as u64
    }

    /// Writes the ZIP: exactly `len()` bytes, or an error (a file that cannot be read any more, or changed).
    pub fn write(&self, w: &mut impl Write) -> io::Result<u64> {
        let mut buf = vec![0u8; CHUNK];
        let mut at = 0u64;
        let mut placed = Vec::with_capacity(self.items.len());
        for it in &self.items {
            let crc = match &it.path {
                Some(p) => {
                    // (a big file is read whole before its first byte leaves: what is written already does not wait for it)
                    if it.size >= FLUSH_FROM {
                        w.flush()?;
                    }
                    pass(p, it.size, &mut buf, None)?
                }
                None => 0,
            };
            let head = local(it, crc, self.zip64_from);
            w.write_all(&head)?;
            placed.push((crc, at));
            at += head.len() as u64;
            if let Some(p) = &it.path {
                if pass(p, it.size, &mut buf, Some(&mut *w))? != crc {
                    return Err(io::Error::other("changed while it was sent"));
                }
                at += it.size;
            }
        }
        let start = at;
        for (it, (crc, offset)) in self.items.iter().zip(&placed) {
            let c = central(it, *crc, *offset, self.zip64_from);
            w.write_all(&c)?;
            at += c.len() as u64;
        }
        let e = end(self.items.len() as u64, at - start, start, self.zip64_from);
        w.write_all(&e)?;
        Ok(at + e.len() as u64)
    }
}

/// Reads the first `size` bytes of a file (sending them to `out` if given) and returns their checksum. An error if
/// the file is shorter now.
fn pass(path: &Path, size: u64, buf: &mut [u8], mut out: Option<&mut dyn Write>) -> io::Result<u32> {
    let mut src = File::open(path)?.take(size);
    let mut crc = Crc::new();
    let mut done = 0u64;
    loop {
        let n = src.read(buf)?;
        if n == 0 {
            break;
        }
        crc.update(&buf[..n]);
        if let Some(w) = out.as_mut() {
            w.write_all(&buf[..n])?;
        }
        done += n as u64;
    }
    if done != size {
        return Err(io::Error::other("shorter than when the folder was read"));
    }
    Ok(crc.finish())
}

fn put16(v: &mut Vec<u8>, n: u16) {
    v.extend_from_slice(&n.to_le_bytes());
}

fn put32(v: &mut Vec<u8>, n: u32) {
    v.extend_from_slice(&n.to_le_bytes());
}

fn put64(v: &mut Vec<u8>, n: u64) {
    v.extend_from_slice(&n.to_le_bytes());
}

/// The 32-bit field of a size or offset: the value, or "in the ZIP64 field".
fn field32(n: u64, zip64_from: u64) -> u32 {
    if n >= zip64_from { u32::MAX } else { n as u32 }
}

/// A local header, before the item's bytes.
fn local(it: &Item, crc: u32, zip64_from: u64) -> Vec<u8> {
    let big = it.size >= zip64_from;
    let mut v = Vec::with_capacity(50 + it.name.len());
    put32(&mut v, 0x0403_4b50);
    put16(&mut v, if big { 45 } else { 20 });
    put16(&mut v, FLAGS);
    put16(&mut v, 0); // stored
    put16(&mut v, it.time);
    put16(&mut v, it.date);
    put32(&mut v, crc);
    put32(&mut v, field32(it.size, zip64_from));
    put32(&mut v, field32(it.size, zip64_from));
    put16(&mut v, it.name.len() as u16);
    put16(&mut v, if big { 20 } else { 0 });
    v.extend_from_slice(it.name.as_bytes());
    if big {
        // ZIP64 extra field: both sizes, always, in a local header
        put16(&mut v, 1);
        put16(&mut v, 16);
        put64(&mut v, it.size);
        put64(&mut v, it.size);
    }
    v
}

/// An item's record in the central directory, at the end.
fn central(it: &Item, crc: u32, offset: u64, zip64_from: u64) -> Vec<u8> {
    let (big, far) = (it.size >= zip64_from, offset >= zip64_from);
    // ZIP64 extra field: only the values whose 32-bit field is full, in this order
    let mut extra = Vec::new();
    if big {
        put64(&mut extra, it.size);
        put64(&mut extra, it.size);
    }
    if far {
        put64(&mut extra, offset);
    }
    let mut v = Vec::with_capacity(70 + it.name.len());
    put32(&mut v, 0x0201_4b50);
    put16(&mut v, 45); // made by: MS-DOS attributes, version 4.5
    put16(&mut v, if big || far { 45 } else { 20 });
    put16(&mut v, FLAGS);
    put16(&mut v, 0);
    put16(&mut v, it.time);
    put16(&mut v, it.date);
    put32(&mut v, crc);
    put32(&mut v, field32(it.size, zip64_from));
    put32(&mut v, field32(it.size, zip64_from));
    put16(&mut v, it.name.len() as u16);
    put16(&mut v, if extra.is_empty() { 0 } else { extra.len() as u16 + 4 });
    put16(&mut v, 0); // no comment
    put16(&mut v, 0); // disk
    put16(&mut v, 0); // internal attributes
    put32(&mut v, if it.path.is_none() { 0x10 } else { 0x20 }); // folder, or file
    put32(&mut v, field32(offset, zip64_from));
    v.extend_from_slice(it.name.as_bytes());
    if !extra.is_empty() {
        put16(&mut v, 1);
        put16(&mut v, extra.len() as u16);
        v.extend_from_slice(&extra);
    }
    v
}

/// The end records: ZIP64 ones first when a count, size or offset does not fit the classic record.
fn end(count: u64, size: u64, offset: u64, zip64_from: u64) -> Vec<u8> {
    let wide = count >= 0xFFFF || size >= zip64_from || offset >= zip64_from;
    let mut v = Vec::with_capacity(98);
    if wide {
        put32(&mut v, 0x0606_4b50);
        put64(&mut v, 44);
        put16(&mut v, 45);
        put16(&mut v, 45);
        put32(&mut v, 0);
        put32(&mut v, 0);
        put64(&mut v, count);
        put64(&mut v, count);
        put64(&mut v, size);
        put64(&mut v, offset);
        // the locator: where that record starts (right after the central directory)
        put32(&mut v, 0x0706_4b50);
        put32(&mut v, 0);
        put64(&mut v, offset + size);
        put32(&mut v, 1);
    }
    put32(&mut v, 0x0605_4b50);
    put16(&mut v, 0);
    put16(&mut v, 0);
    let n = if wide { u16::MAX } else { count as u16 };
    put16(&mut v, n);
    put16(&mut v, n);
    put32(&mut v, if wide { u32::MAX } else { size as u32 });
    put32(&mut v, if wide { u32::MAX } else { offset as u32 });
    put16(&mut v, 0);
    v
}

/// CRC-32 (the one of ZIP), eight bytes at a time.
struct Crc(u32);

const fn crc_tables() -> [[u32; 256]; 8] {
    let mut t = [[0u32; 256]; 8];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        t[0][i] = c;
        i += 1;
    }
    let mut i = 0;
    while i < 256 {
        let mut s = 1;
        while s < 8 {
            t[s][i] = (t[s - 1][i] >> 8) ^ t[0][(t[s - 1][i] & 0xFF) as usize];
            s += 1;
        }
        i += 1;
    }
    t
}

static CRC_TABLES: [[u32; 256]; 8] = crc_tables();

impl Crc {
    fn new() -> Crc {
        Crc(!0)
    }

    fn update(&mut self, data: &[u8]) {
        let t = &CRC_TABLES;
        let mut c = self.0;
        let (eights, rest) = data.as_chunks::<8>();
        for b in eights {
            let lo = c ^ u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
            let hi = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
            c = t[7][(lo & 0xFF) as usize]
                ^ t[6][((lo >> 8) & 0xFF) as usize]
                ^ t[5][((lo >> 16) & 0xFF) as usize]
                ^ t[4][(lo >> 24) as usize]
                ^ t[3][(hi & 0xFF) as usize]
                ^ t[2][((hi >> 8) & 0xFF) as usize]
                ^ t[1][((hi >> 16) & 0xFF) as usize]
                ^ t[0][(hi >> 24) as usize];
        }
        for &b in rest {
            c = t[0][((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
        }
        self.0 = c;
    }

    fn finish(&self) -> u32 {
        !self.0
    }
}

#[cfg(test)]
#[path = "zip_tests.rs"]
pub mod tests;
