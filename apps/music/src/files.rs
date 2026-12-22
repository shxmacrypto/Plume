//! The person's own music files are written in two steps: a copy beside them under a name no player takes for music,
//! then, once it is whole, that copy takes its place. A cut, a full disk or an error leaves the files as they were.

use std::path::{Path, PathBuf};
use windows::{
    Win32::{
        Storage::FileSystem::{MOVEFILE_WRITE_THROUGH, MoveFileExW, REPLACE_FILE_FLAGS, ReplaceFileW},
        UI::Shell::StrCmpLogicalW,
    },
    core::HSTRING,
};

/// The end of the name of a file still being written.
pub const PART: &str = "plume-part";

/// The working copy of `dest`, in the same folder (so on the same drive).
pub fn part_of(dest: &Path) -> PathBuf {
    let name = dest.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // (a hidden kind of name, never longer than Windows takes)
    let short: String = name.chars().take(80).collect();
    dest.with_file_name(format!("{short}.{:08x}.{PART}", crate::yt::fnv(&dest.to_string_lossy()) as u32))
}

fn sync(p: &Path) -> std::io::Result<()> {
    std::fs::OpenOptions::new().write(true).open(p)?.sync_all()
}

/// Gives the finished `part` its name in `folder`: "<base>.<ext>", or "<base> (2).<ext>"… when it is taken. Never over
/// another file.
pub fn put_new(part: &Path, folder: &Path, base: &str, ext: &str) -> std::io::Result<PathBuf> {
    sync(part)?;
    for n in 1..1000 {
        let dest = folder.join(if n == 1 { format!("{base}.{ext}") } else { format!("{base} ({n}).{ext}") });
        if dest.exists() {
            continue;
        }
        match unsafe { MoveFileExW(&HSTRING::from(part), &HSTRING::from(dest.as_path()), MOVEFILE_WRITE_THROUGH) } {
            Ok(()) => return Ok(dest),
            // (taken at that very moment)
            Err(_) if dest.exists() => continue,
            Err(e) => return Err(e.into()),
        }
    }
    Err(std::io::Error::other("no free name"))
}

/// The finished `part` takes the place of `dest`, which keeps its dates of creation, its rights and its other
/// streams. Err: `dest` is as it was (another program holds it, for instance).
pub fn replace(part: &Path, dest: &Path) -> std::io::Result<()> {
    sync(part)?;
    unsafe { ReplaceFileW(&HSTRING::from(dest), &HSTRING::from(part), None, REPLACE_FILE_FLAGS(0), None, None)? };
    Ok(())
}

/// A file the person chose the place and name of: written whole, over the one that was there or not at all.
pub fn save(dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let part = part_of(dest);
    std::fs::write(&part, bytes).and_then(|()| sync(&part)).and_then(|()| std::fs::rename(&part, dest)).inspect_err(|_| drop(std::fs::remove_file(&part)))
}

/// The order of names in Explorer ("2" before "10").
pub fn by_name(a: &Path, b: &Path) -> std::cmp::Ordering {
    unsafe { StrCmpLogicalW(&HSTRING::from(a), &HSTRING::from(b)) }.cmp(&0)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join("plume-next").join("music").join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_new_file_never_covers_another() {
        let d = scratch("put");
        for (i, want) in ["Song.m4a", "Song (2).m4a", "Song (3).m4a"].iter().enumerate() {
            let part = part_of(&d.join("Song.m4a"));
            assert!(!crate::library::AUDIO_EXT.contains(&part.extension().unwrap().to_str().unwrap()));
            std::fs::write(&part, [i as u8]).unwrap();
            let got = put_new(&part, &d, "Song", "m4a").unwrap();
            assert_eq!(got, d.join(want));
            assert!(std::fs::read(&got).unwrap() == [i as u8] && !part.exists());
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_held_file_stays_as_it_was() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = scratch("replace");
        let (dest, part) = (d.join("a.mp3"), part_of(&d.join("a.mp3")));
        std::fs::write(&dest, b"old").unwrap();
        std::fs::write(&part, b"new").unwrap();
        // (read by another program that lets nobody else in)
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&dest).unwrap();
        assert!(replace(&part, &dest).is_err());
        assert!(std::fs::read(&dest).unwrap() == b"old" && part.exists());
        drop(held);
        replace(&part, &dest).unwrap();
        assert!(std::fs::read(&dest).unwrap() == b"new" && !part.exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn names_in_explorers_order() {
        let mut v = ["10 x.mp3", "2 x.mp3", "a.mp3", "1 x.mp3"].map(PathBuf::from).to_vec();
        v.sort_by(|a, b| by_name(a, b));
        assert_eq!(v, ["1 x.mp3", "2 x.mp3", "10 x.mp3", "a.mp3"].map(PathBuf::from));
    }
}
