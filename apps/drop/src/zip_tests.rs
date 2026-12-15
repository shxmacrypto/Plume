//! The ZIP of a folder, read back the way an unzipper reads it.

use super::*;
use crate::util::random_text;

fn u16le(z: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([z[at], z[at + 1]])
}

fn u32le(z: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(z[at..at + 4].try_into().unwrap())
}

fn u64le(z: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(z[at..at + 8].try_into().unwrap())
}

pub fn crc32(data: &[u8]) -> u32 {
    let mut c = Crc::new();
    c.update(data);
    c.finish()
}

/// Every item of a ZIP, (name, bytes), found from its central directory (ZIP64 understood), each checked against its
/// local header and its checksum.
pub fn unzip(z: &[u8]) -> Vec<(String, Vec<u8>)> {
    let e = z.len() - 22;
    assert_eq!(u32le(z, e), 0x0605_4b50, "end record");
    let (mut count, mut size, mut offset) = (u16le(z, e + 10) as u64, u32le(z, e + 12) as u64, u32le(z, e + 16) as u64);
    if count == 0xFFFF || size == 0xFFFF_FFFF || offset == 0xFFFF_FFFF {
        let loc = e - 20;
        assert_eq!(u32le(z, loc), 0x0706_4b50, "ZIP64 locator");
        let rec = u64le(z, loc + 8) as usize;
        assert_eq!(u32le(z, rec), 0x0606_4b50, "ZIP64 end record");
        (count, size, offset) = (u64le(z, rec + 32), u64le(z, rec + 40), u64le(z, rec + 48));
        assert_eq!(rec as u64, offset + size);
    } else {
        assert_eq!(offset + size, e as u64, "nothing between the directory and its end");
    }
    let mut p = offset as usize;
    let mut out = Vec::new();
    let mut next_local = 0u64;
    for _ in 0..count {
        assert_eq!(u32le(z, p), 0x0201_4b50, "central record at {p}");
        let flags = u16le(z, p + 8);
        assert_eq!((flags & 0x0800, flags & 0x0008, u16le(z, p + 10)), (0x0800, 0, 0), "UTF-8 names, no data descriptor, stored");
        let crc = u32le(z, p + 16);
        let (mut csize, mut usize_) = (u32le(z, p + 20) as u64, u32le(z, p + 24) as u64);
        let (nlen, xlen, clen) = (u16le(z, p + 28) as usize, u16le(z, p + 30) as usize, u16le(z, p + 32) as usize);
        let mut lho = u32le(z, p + 42) as u64;
        let name = String::from_utf8(z[p + 46..p + 46 + nlen].to_vec()).unwrap();
        let mut x = p + 46 + nlen;
        while x < p + 46 + nlen + xlen {
            let (id, len) = (u16le(z, x), u16le(z, x + 2) as usize);
            if id == 1 {
                let mut q = x + 4;
                for v in [&mut usize_, &mut csize, &mut lho] {
                    if *v == 0xFFFF_FFFF {
                        *v = u64le(z, q);
                        q += 8;
                    }
                }
                assert_eq!(q, x + 4 + len, "ZIP64 field of {name}");
            }
            x += 4 + len;
        }
        assert_eq!(csize, usize_);
        assert_eq!(lho, next_local, "{name}: items one after the other");
        let l = lho as usize;
        assert_eq!(u32le(z, l), 0x0403_4b50, "local header of {name}");
        assert_eq!((u16le(z, l + 6), u32le(z, l + 14)), (flags, crc), "{name}");
        let (lnlen, lxlen) = (u16le(z, l + 26) as usize, u16le(z, l + 28) as usize);
        assert_eq!(&z[l + 30..l + 30 + lnlen], name.as_bytes());
        if u32le(z, l + 18) == 0xFFFF_FFFF {
            assert_eq!((u16le(z, l + 30 + lnlen), u64le(z, l + 34 + lnlen), u64le(z, l + 42 + lnlen)), (1, usize_, csize), "{name}");
        } else {
            assert_eq!((u32le(z, l + 18) as u64, u32le(z, l + 22) as u64, lxlen), (csize, usize_, 0), "{name}");
        }
        let start = l + 30 + lnlen + lxlen;
        let data = z[start..start + csize as usize].to_vec();
        assert_eq!(crc32(&data), crc, "checksum of {name}");
        assert_eq!(name.ends_with('/'), data.is_empty() && u32le(z, p + 38) == 0x10, "{name}: a folder is marked as one");
        next_local = (start as u64) + csize;
        out.push((name, data));
        p += 46 + nlen + xlen + clen;
    }
    assert_eq!(p as u64, offset + size);
    assert_eq!(next_local, offset, "the directory follows the last item");
    out
}

fn temp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("plume-drop-zip-{tag}-{}", random_text(8)));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Holiday/: a.txt, empty.bin, été 🌞.txt, nothing/ (empty), sub/a.txt (same name, other folder), sub/deeper/c.txt.
fn holiday(base: &Path) -> PathBuf {
    let root = base.join("Holiday");
    std::fs::create_dir_all(root.join("sub").join("deeper")).unwrap();
    std::fs::create_dir_all(root.join("nothing")).unwrap();
    std::fs::write(root.join("a.txt"), b"alpha").unwrap();
    std::fs::write(root.join("empty.bin"), b"").unwrap();
    std::fs::write(root.join("été 🌞.txt"), "accent").unwrap();
    std::fs::write(root.join("sub").join("a.txt"), b"beta").unwrap();
    std::fs::write(root.join("sub").join("deeper").join("c.txt"), vec![7u8; 200_000]).unwrap();
    root
}

fn written(tree: &Tree) -> Vec<u8> {
    let mut z = Vec::new();
    let n = tree.write(&mut z).unwrap();
    assert_eq!((n, z.len() as u64), (tree.len(), tree.len()), "the size announced is the size sent");
    z
}

fn names(items: &[(String, Vec<u8>)]) -> Vec<&str> {
    items.iter().map(|(n, _)| n.as_str()).collect()
}

const HOLIDAY: [&str; 9] = [
    "Holiday/",
    "Holiday/a.txt",
    "Holiday/empty.bin",
    "Holiday/été 🌞.txt",
    "Holiday/nothing/",
    "Holiday/sub/",
    "Holiday/sub/a.txt",
    "Holiday/sub/deeper/",
    "Holiday/sub/deeper/c.txt",
];

#[test]
fn checksums() {
    assert_eq!(crc32(b""), 0);
    assert_eq!(crc32(b"a"), 0xE8B7_BE43);
    assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    assert_eq!(crc32(b"The quick brown fox jumps over the lazy dog"), 0x414F_A339);
    // eight at a time = one at a time = the plain definition, whatever the length and the cut
    let data: Vec<u8> = (0..3000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
    let slow = |d: &[u8]| {
        let mut c = !0u32;
        for &b in d {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
        }
        !c
    };
    for len in [0, 1, 7, 8, 9, 15, 16, 17, 63, 64, 65, 1000, 2999, 3000] {
        let mut c = Crc::new();
        let (a, b) = data[..len].split_at(len / 3);
        c.update(a);
        c.update(b);
        assert_eq!(c.finish(), slow(&data[..len]), "{len}");
    }
}

#[test]
fn a_folder_keeps_its_paths() {
    let base = temp("paths");
    let tree = walk(&holiday(&base)).unwrap();
    assert_eq!((tree.root.as_str(), tree.zip_name().as_str(), tree.files, tree.left_out), ("Holiday", "Holiday.zip", 5, 0));
    let items = unzip(&written(&tree));
    assert_eq!(names(&items), HOLIDAY);
    let get = |n: &str| items.iter().find(|(m, _)| m == n).map(|(_, d)| d.clone()).unwrap();
    assert_eq!((get("Holiday/a.txt"), get("Holiday/sub/a.txt")), (b"alpha".to_vec(), b"beta".to_vec()));
    assert_eq!(get("Holiday/été 🌞.txt"), "accent".as_bytes());
    assert_eq!(get("Holiday/sub/deeper/c.txt"), vec![7u8; 200_000]);
    assert!(get("Holiday/empty.bin").is_empty());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn sizes_past_four_gigabytes_are_written_the_zip64_way() {
    // every size and offset counts as too big for 32 bits: the ZIP64 fields and end records are all used
    let base = temp("zip64");
    let mut tree = walk(&holiday(&base)).unwrap();
    tree.zip64_from = 0;
    let z = written(&tree);
    assert_eq!(names(&unzip(&z)), HOLIDAY);
    assert_eq!(u32le(&z, z.len() - 22 - 20), 0x0706_4b50);
    // and only where needed: a plain ZIP has none of it
    tree.zip64_from = LIMIT32;
    let z = written(&tree);
    assert!(!z.windows(4).any(|w| w == 0x0606_4b50u32.to_le_bytes()), "no ZIP64 end record");
    // a real size of 5 GB: ZIP64 fields in its headers, and for every offset after it
    let big = Item { name: "Holiday/film.mkv".into(), path: Some(PathBuf::from("x")), size: 5 << 30, time: 0, date: DOS_START.1 };
    assert_eq!(local(&big, 0, LIMIT32).len(), 30 + big.name.len() + 20);
    assert_eq!(field32(5 << 30, LIMIT32), u32::MAX);
    assert_eq!(central(&big, 0, 10, LIMIT32).len(), 46 + big.name.len() + 4 + 16);
    assert_eq!(central(&tree.items[1], 0, 6 << 30, LIMIT32).len(), 46 + tree.items[1].name.len() + 4 + 8);
    assert_eq!(end(3, 100, 6 << 30, LIMIT32).len(), 56 + 20 + 22);
    assert_eq!(end(3, 100, 1000, LIMIT32).len(), 22);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn too_many_files_or_too_deep_is_said() {
    let base = temp("limits");
    let root = holiday(&base);
    // Holiday/, a.txt, empty.bin, été, nothing/, sub/, sub/a.txt, sub/deeper/, c.txt: 9 items, 2 levels below
    assert!(walk_within(&root, 9, 2).is_ok());
    assert_eq!(walk_within(&root, 8, 2).unwrap_err(), Refusal::TooBig);
    assert_eq!(walk_within(&root, 100, 1).unwrap_err(), Refusal::TooBig);
    // a very deep tree: no recursion, the limit says it
    let mut deep = base.join("deep");
    for _ in 0..(MAX_DEPTH + 2) {
        deep = deep.join("d");
    }
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::write(deep.join("bottom.txt"), b"x").unwrap();
    assert_eq!(walk(&base.join("deep")).unwrap_err(), Refusal::TooBig);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn nothing_to_send_is_said() {
    let base = temp("empty");
    std::fs::create_dir_all(base.join("Empty").join("inside")).unwrap();
    assert_eq!(walk(&base.join("Empty")).unwrap_err(), Refusal::Empty);
    assert_eq!(walk(&base.join("missing")).unwrap_err(), Refusal::Unreadable);
    std::fs::write(base.join("file.txt"), b"x").unwrap();
    assert_eq!(walk(&base.join("file.txt")).unwrap_err(), Refusal::Unreadable);
    let _ = std::fs::remove_dir_all(&base);
}

/// A junction (made by `mklink /J`, which needs no administrator).
fn junction(link: &Path, target: &Path) {
    let ok = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .stdout(std::process::Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    assert!(ok && link.exists(), "junction {link:?}");
}

#[test]
fn links_inside_are_left_out_never_followed() {
    let base = temp("links");
    let root = holiday(&base);
    let outside = base.join("Private");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("secret.txt"), b"not for phones").unwrap();
    junction(&root.join("elsewhere"), &outside);
    // a loop: a link to the folder itself
    junction(&root.join("sub").join("again"), &root);
    let tree = walk(&root).unwrap();
    assert_eq!((tree.files, tree.left_out), (5, 2));
    let items = unzip(&written(&tree));
    assert_eq!(names(&items), HOLIDAY);
    // the folder chosen may itself be a link: it is what the person picked
    junction(&base.join("Shortcut"), &root);
    let via = walk(&base.join("Shortcut")).unwrap();
    assert_eq!((via.root.as_str(), via.files, via.left_out), ("Shortcut", 5, 2));
    // removing a junction removes the link, not what it points to
    for j in [root.join("elsewhere"), root.join("sub").join("again"), base.join("Shortcut")] {
        std::fs::remove_dir(j).unwrap();
    }
    assert!(outside.join("secret.txt").exists());
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_file_that_cannot_be_read_is_left_out_and_counted() {
    use std::os::windows::fs::OpenOptionsExt;
    let base = temp("locked");
    let root = holiday(&base);
    // another program holds it with no sharing at all
    let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(root.join("a.txt")).unwrap();
    let tree = walk(&root).unwrap();
    assert_eq!((tree.files, tree.left_out), (4, 1));
    assert!(!names(&unzip(&written(&tree))).contains(&"Holiday/a.txt"));
    drop(lock);
    // nothing readable at all: said, not an empty ZIP
    let only = base.join("Only");
    std::fs::create_dir_all(&only).unwrap();
    std::fs::write(only.join("x.txt"), b"x").unwrap();
    let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(only.join("x.txt")).unwrap();
    assert_eq!(walk(&only).unwrap_err(), Refusal::Unreadable);
    drop(lock);
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn a_file_that_shrinks_or_gets_locked_after_the_walk_fails_the_download() {
    use std::os::windows::fs::OpenOptionsExt;
    let base = temp("changed");
    let root = holiday(&base);
    let tree = walk(&root).unwrap();
    std::fs::write(root.join("sub").join("a.txt"), b"b").unwrap();
    assert!(tree.write(&mut Vec::new()).is_err());
    let tree = walk(&root).unwrap();
    let lock = std::fs::OpenOptions::new().read(true).share_mode(0).open(root.join("a.txt")).unwrap();
    assert!(tree.write(&mut Vec::new()).is_err());
    drop(lock);
    // the same size, other bytes: both readings agree, the ZIP holds the new bytes
    let tree = walk(&root).unwrap();
    std::fs::write(root.join("sub").join("a.txt"), b"z").unwrap();
    let items = unzip(&written(&tree));
    assert_eq!(items.iter().find(|(n, _)| n == "Holiday/sub/a.txt").unwrap().1, b"z");
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn names_that_clash_in_any_case_get_a_number() {
    let mut taken = HashSet::new();
    taken.insert("x".to_string());
    assert_eq!(unique(&mut taken, "x/", "IMG.jpg", false), "x/IMG.jpg");
    assert_eq!(unique(&mut taken, "x/", "img.JPG", false), "x/img (2).JPG");
    assert_eq!(unique(&mut taken, "x/", "Img.jpg", false), "x/Img (3).jpg");
    // a folder and a file of the same name
    assert_eq!(unique(&mut taken, "x/", "Photos", true), "x/Photos");
    assert_eq!(unique(&mut taken, "x/", "photos", false), "x/photos (2)");
    assert_eq!(unique(&mut taken, "x/", "photos.d", true), "x/photos.d");
    assert_eq!(unique(&mut taken, "x/", "Photos.D", true), "x/Photos.D (2)");
    // the same name in another folder is another path
    assert_eq!(unique(&mut taken, "x/Photos/", "IMG.jpg", false), "x/Photos/IMG.jpg");
}

#[test]
fn names_and_dates() {
    assert_eq!(root_name(Path::new(r"C:\Users\x\Holiday")), "Holiday");
    assert_eq!(root_name(Path::new(r"E:\")), "E");
    assert_eq!(root_name(Path::new(r"\\?\E:\")), "E");
    let base = temp("dates");
    let f = base.join("x.txt");
    std::fs::write(&f, b"x").unwrap();
    // 2024-06-15 12:00 UTC: the 14th, 15th or 16th wherever this PC is
    let at = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_718_452_800);
    std::fs::File::options().write(true).open(&f).unwrap().set_modified(at).unwrap();
    let (_, date) = dos(&std::fs::metadata(&f).unwrap());
    assert_eq!((1980 + (date >> 9), (date >> 5) & 15), (2024, 6));
    assert!((14..=16).contains(&(date & 31)));
    let _ = std::fs::remove_dir_all(&base);
}

/// Writes sample ZIPs for other unzippers to check (Python's zipfile, .NET's ZipFile): run with
/// `PLUME_DROP_ZIP_SAMPLES=<folder> cargo test -p plume-drop --release -- --ignored zip_samples`, and with
/// `PLUME_DROP_ZIP_BIG=1` also one of a 4.2 GB file (8.5 GB of disk while it runs).
#[test]
#[ignore]
fn zip_samples() {
    let out = PathBuf::from(std::env::var_os("PLUME_DROP_ZIP_SAMPLES").expect("PLUME_DROP_ZIP_SAMPLES"));
    std::fs::create_dir_all(&out).unwrap();
    let base = temp("samples");
    let root = holiday(&base);
    let mut tree = walk(&root).unwrap();
    std::fs::write(out.join("plain.zip"), written(&tree)).unwrap();
    tree.zip64_from = 0;
    std::fs::write(out.join("zip64-forced.zip"), written(&tree)).unwrap();
    if std::env::var_os("PLUME_DROP_ZIP_BIG").is_some() {
        // a file past 4 GB (zeros, set by its length), then a small one after it: a real ZIP64 size and offset
        let big = base.join("Big");
        std::fs::create_dir_all(&big).unwrap();
        let f = std::fs::File::create(big.join("film.bin")).unwrap();
        f.set_len((4 << 30) + 123_457).unwrap();
        drop(f);
        std::fs::write(big.join("zz after.txt"), b"after the big one").unwrap();
        let tree = walk(&big).unwrap();
        let mut file = std::io::BufWriter::new(std::fs::File::create(out.join("big.zip")).unwrap());
        assert_eq!(tree.write(&mut file).unwrap(), tree.len());
        file.flush().unwrap();
    }
    let _ = std::fs::remove_dir_all(&base);
}
