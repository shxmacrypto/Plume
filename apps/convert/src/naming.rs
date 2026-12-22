//! Where results go: next to the original or in the chosen folder, named "name (converted).ext". Nothing is ever
//! overwritten: the name is taken by creating the file (or folder) first, and a number is added when it exists.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

/// "clip (converted).mp4", then "clip (converted 2).mp4", "clip (converted 3).mp4"…
pub fn candidate(src: &Path, dir: &Path, label: &str, ext: Option<&str>, n: u32) -> PathBuf {
    let stem = src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "file".into());
    let tag = if n <= 1 { format!("{stem} ({label})") } else { format!("{stem} ({label} {n})") };
    match ext {
        Some(e) => dir.join(format!("{tag}.{e}")),
        None => dir.join(tag),
    }
}

/// The folder results go to: next to the original, or in the one chosen, under the folders `sub` the file came with
/// (made when they are not there: the second value names those).
pub fn out_dir(src: &Path, chosen: Option<&Path>, sub: &Path) -> io::Result<(PathBuf, Vec<PathBuf>)> {
    let Some(d) = chosen.filter(|d| d.is_dir()) else { return Ok((src.parent().map(Path::to_path_buf).unwrap_or_default(), Vec::new())) };
    let (mut dir, mut made) = (d.to_path_buf(), Vec::new());
    for part in sub.components() {
        // (only names: nothing leads out of the folder chosen)
        let std::path::Component::Normal(name) = part else { continue };
        dir.push(name);
        match fs::create_dir(&dir) {
            Ok(()) => made.push(dir.clone()),
            Err(_) if dir.is_dir() => {}
            Err(e) => {
                unmake(&made);
                return Err(e);
            }
        }
    }
    Ok((dir, made))
}

/// Nothing came of the job: the folders made for it go, unless something is in them.
pub fn unmake(made: &[PathBuf]) {
    for d in made.iter().rev() {
        let _ = fs::remove_dir(d);
    }
}

/// How many files are taken from the folders dropped at once.
pub const MOST: usize = 5000;

/// The videos, sounds and pictures of a folder and of its sub-folders, in the order a person reads them, each with
/// the folders it came with ("Holiday\Day 1" for the folder "Holiday"). Links to other places are not followed.
pub fn walk(root: &Path, most: usize) -> Vec<(PathBuf, PathBuf)> {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
    // (a whole disk has no name)
    let first = PathBuf::from(root.file_name().unwrap_or_default());
    let mut out = Vec::new();
    let mut todo = vec![(root.to_path_buf(), first)];
    while let Some((dir, sub)) = todo.pop() {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        let (mut dirs, mut files) = (Vec::new(), Vec::new());
        for e in rd.flatten() {
            let Ok(m) = e.metadata() else { continue };
            if m.file_attributes() & HIDDEN_OR_SYSTEM != 0 {
                continue;
            }
            let path = e.path();
            // (a link, to a folder too, is neither)
            if m.is_dir() {
                dirs.push(path);
            } else if m.is_file() && crate::opts::known(&path) {
                files.push(path);
            }
        }
        files.sort_by(|a, b| by_name(a, b));
        dirs.sort_by(|a, b| by_name(b, a));
        for f in files {
            out.push((f, sub.clone()));
            if out.len() == most {
                return out;
            }
        }
        todo.extend(dirs.into_iter().map(|d| {
            let s = sub.join(d.file_name().unwrap_or_default());
            (d, s)
        }));
    }
    out
}

/// Takes a free name by creating an empty file there (FFmpeg then writes into it). Never an existing file.
pub fn reserve_file(src: &Path, dir: &Path, ext: &str) -> io::Result<PathBuf> {
    for n in 1..10_000 {
        let p = candidate(src, dir, "converted", Some(ext), n);
        if same(&p, src) {
            continue;
        }
        match fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(_) => return Ok(p),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("no free name"))
}

/// Takes a free folder name ("clip (frames)", "clip (frames 2)"…) by creating it.
pub fn reserve_folder(src: &Path, dir: &Path, label: &str) -> io::Result<PathBuf> {
    for n in 1..10_000 {
        let p = candidate(src, dir, label, None, n);
        match fs::create_dir(&p) {
            Ok(()) => return Ok(p),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("no free name"))
}

fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
}

/// File names in the order a person reads them: "photo 2" before "photo 10", "B" next to "b".
pub fn by_name(a: &Path, b: &Path) -> std::cmp::Ordering {
    fn parts(p: &Path) -> Vec<(bool, String)> {
        let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        let mut out: Vec<(bool, String)> = Vec::new();
        for ch in name.chars() {
            let digit = ch.is_ascii_digit();
            match out.last_mut() {
                Some((d, s)) if *d == digit => s.push(ch),
                _ => out.push((digit, ch.to_string())),
            }
        }
        out
    }
    let (pa, pb) = (parts(a), parts(b));
    for (x, y) in pa.iter().zip(&pb) {
        let o = match (x, y) {
            ((true, n), (true, m)) => {
                let (n, m) = (n.trim_start_matches('0'), m.trim_start_matches('0'));
                n.len().cmp(&m.len()).then_with(|| n.cmp(m))
            }
            _ => x.1.cmp(&y.1),
        };
        if o.is_ne() {
            return o;
        }
    }
    pa.len().cmp(&pb.len())
}

/// "3.4 MB", "820 KB".
pub fn size_text(bytes: u64) -> String {
    plume_ui::lang::size(plume_ui::dates::lang(crate::i18n::french()), &size_english(bytes))
}

fn size_english(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1e9 {
        format!("{:.2} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} MB", b / 1e6)
    } else if b >= 1e3 {
        format!("{:.0} KB", b / 1e3)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plume-convert-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn names() {
        let src = Path::new(r"C:\v\Holiday.MOV");
        assert_eq!(candidate(src, Path::new(r"C:\o"), "converted", Some("mp4"), 1), PathBuf::from(r"C:\o\Holiday (converted).mp4"));
        assert_eq!(candidate(src, Path::new(r"C:\o"), "converted", Some("mp4"), 3), PathBuf::from(r"C:\o\Holiday (converted 3).mp4"));
        assert_eq!(candidate(src, Path::new(r"C:\o"), "frames", None, 2), PathBuf::from(r"C:\o\Holiday (frames 2)"));
        let sub = Path::new(r"Trip\Day 1");
        assert_eq!(out_dir(src, None, sub).unwrap(), (PathBuf::from(r"C:\v"), vec![]));
        assert_eq!(out_dir(src, Some(Path::new(r"Z:\does\not\exist")), sub).unwrap().0, PathBuf::from(r"C:\v"));
    }

    /// A folder dropped: its files and those of its sub-folders, not what is no video, sound or picture; the results
    /// find the same folders where they go, and folders made for nothing go away.
    #[test]
    fn a_folder_keeps_its_structure() {
        let d = temp("walk");
        let root = d.join("Trip");
        for f in ["b 2.mp4", "b 10.mp4", "notes.txt", "Thumbs.db", r"Day 1\x.jpg", r"Day 1\Raw\y.png", r"Day 2\x.jpg", r"Empty\readme.md"] {
            let f = root.join(f);
            fs::create_dir_all(f.parent().unwrap()).unwrap();
            fs::write(f, b"x").unwrap();
        }
        let got: Vec<(String, String)> =
            walk(&root, MOST).into_iter().map(|(f, s)| (f.strip_prefix(&root).unwrap().display().to_string(), s.display().to_string())).collect();
        let want = [
            ("b 2.mp4", "Trip"),
            ("b 10.mp4", "Trip"),
            (r"Day 1\x.jpg", r"Trip\Day 1"),
            (r"Day 1\Raw\y.png", r"Trip\Day 1\Raw"),
            (r"Day 2\x.jpg", r"Trip\Day 2"),
        ];
        assert_eq!(got, want.map(|(a, b)| (a.to_string(), b.to_string())));
        assert_eq!(walk(&root, 2).len(), 2);
        let out = d.join("out");
        fs::create_dir_all(out.join("Trip")).unwrap();
        let (dir, made) = out_dir(&root.join("a.mp4"), Some(&out), Path::new(r"Trip\Day 1\Raw")).unwrap();
        assert_eq!((dir.clone(), made.len(), dir.is_dir()), (out.join("Trip").join("Day 1").join("Raw"), 2, true));
        unmake(&made);
        assert!(out.join("Trip").is_dir() && !out.join("Trip").join("Day 1").exists());
        // nothing leads out of the folder chosen
        assert_eq!(out_dir(&root, Some(&out), Path::new(r"..\..\up")).unwrap().0, out.join("up"));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn never_overwrites() {
        let d = temp("naming");
        let src = d.join("clip.mp4");
        fs::write(&src, b"original").unwrap();
        let a = reserve_file(&src, &d, "mp4").unwrap();
        let b = reserve_file(&src, &d, "mp4").unwrap();
        assert_eq!(a.file_name().unwrap(), "clip (converted).mp4");
        assert_eq!(b.file_name().unwrap(), "clip (converted 2).mp4");
        // something already there under the next name stays untouched
        fs::write(d.join("clip (converted 3).mp4"), b"keep me").unwrap();
        let c = reserve_file(&src, &d, "mp4").unwrap();
        assert_eq!(c.file_name().unwrap(), "clip (converted 4).mp4");
        assert_eq!(fs::read(d.join("clip (converted 3).mp4")).unwrap(), b"keep me");
        assert_eq!(fs::read(&src).unwrap(), b"original");
        let f1 = reserve_folder(&src, &d, "frames").unwrap();
        let f2 = reserve_folder(&src, &d, "frames").unwrap();
        assert!(f1.is_dir() && f2.is_dir() && f1 != f2);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn name_order() {
        let mut v: Vec<PathBuf> = ["IMG 10.jpg", "img 2.jpg", "b.png", "IMG 1.jpg", "a.png", "img 02b.jpg"].iter().map(PathBuf::from).collect();
        v.sort_by(|a, b| by_name(a, b));
        let names: Vec<String> = v.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["a.png", "b.png", "IMG 1.jpg", "img 2.jpg", "img 02b.jpg", "IMG 10.jpg"]);
    }

    #[test]
    fn sizes() {
        assert_eq!(size_english(512), "512 B");
        assert_eq!(size_english(820_000), "820 KB");
        assert_eq!(size_english(3_400_000), "3.4 MB");
        assert_eq!(size_english(2_500_000_000), "2.50 GB");
    }
}
