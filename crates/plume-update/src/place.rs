//! Putting a program in the place of the installed one, so that whatever happens on the way (power cut, full disk, a
//! file held by an antivirus) the folder always holds a working program: the one before, or the new one.
//!
//! This file has two users: the installer (launcher/src/main.rs compiles it by its path, so it needs nothing but the
//! standard library) and Plume Suite, which puts back what an interrupted installer left ([`recover`]).
//!
//! How a file is replaced ([`write_file`]):
//! 1. the new one is written next to it, `<name>.new`, and flushed to the disk; a write that fails leaves nothing;
//! 2. it takes the old one's place in one step, which Windows either did or did not do after a power cut;
//! 3. a program that is running cannot be replaced that way, only renamed: it is set aside (`<name>.old`, `.old1`…
//!    `.old9`), then the new one is renamed in; if it cannot be, the old one comes back.
//!
//! Cut between the two renames of 3, the folder has no program under its name, but always both others, whole:
//! [`recover`] sees exactly that and finishes the job.

use std::{
    fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

/// What writing a file did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Put {
    /// The file was already this one: nothing written.
    Same,
    /// The new file is in place.
    New,
    /// The new file is in place; the one before is still running (it was set aside).
    Open,
}

/// How often, and how far apart, a replacement that fails is tried again: an antivirus reads a program that was just
/// written, and holds it for a moment.
const TRIES: u32 = 12;
const PAUSE: Duration = Duration::from_millis(250);

/// Where a file is written before it takes its place.
pub fn waiting(path: &Path) -> PathBuf {
    path.with_extension("new")
}

/// The places where the file before is set aside while it runs: `.old`, `.old1`… `.old9`.
fn asides(path: &Path) -> impl Iterator<Item = PathBuf> + '_ {
    (0..10).map(|n| path.with_extension(if n == 0 { "old".into() } else { format!("old{n}") }))
}

/// Writes `bytes` in the place of `path`, even if that program is running. On an error the file before is still there.
pub fn write_file(path: &Path, bytes: &[u8]) -> io::Result<Put> {
    if fs::metadata(path).is_ok_and(|m| m.len() == bytes.len() as u64) && fs::read(path).is_ok_and(|b| b == bytes) {
        return Ok(Put::Same);
    }
    let new = waiting(path);
    // flushed to the disk before it takes the old one's place: after a power cut, never an empty or zeroed program;
    // a write that fails partway (disk full) leaves no partial file in the folder
    let written = fs::File::create(&new).and_then(|mut f| io::Write::write_all(&mut f, bytes).and_then(|_| f.sync_all()));
    if let Err(e) = written {
        let _ = fs::remove_file(&new);
        return Err(e);
    }
    let mut done = swap(&new, path);
    for _ in 1..TRIES {
        if done.is_ok() {
            break;
        }
        std::thread::sleep(PAUSE);
        done = swap(&new, path);
    }
    // (without a program in its place, both files stay: `recover` needs them)
    if done.is_err() && path.exists() {
        let _ = fs::remove_file(&new);
    }
    done
}

/// Moves `new` in the place of `path`.
fn swap(new: &Path, path: &Path) -> io::Result<Put> {
    let busy = |e: io::Error| io::Error::new(io::ErrorKind::ResourceBusy, e);
    // in one step: refused by Windows when the program there is running
    match fs::rename(new, path) {
        Ok(()) => return Ok(Put::New),
        Err(e) if !path.exists() => return Err(busy(e)),
        Err(_) => {}
    }
    let old = asides(path).find(|old| {
        let _ = fs::remove_file(old);
        fs::rename(path, old).is_ok()
    });
    let Some(old) = old else { return Err(busy(io::Error::other("file in use"))) };
    if let Err(e) = fs::rename(new, path) {
        let _ = fs::rename(&old, path);
        return Err(busy(e));
    }
    // (it cannot be deleted while it runs)
    Ok(if fs::remove_file(old).is_err() { Put::Open } else { Put::New })
}

/// Finishes what a power cut (or an installer that was ended) left in `dir`, for the files `names`; no installer may
/// be running. A file missing from its place while its `.new` and an `.old` wait next to it was being replaced: the
/// new one goes in if it is whole, else the last one before. A `.new` next to a file in its place was never needed:
/// it goes. A file removed on purpose has no `.new`: it never comes back. Returns the names put back.
pub fn recover<'a>(dir: &Path, names: impl IntoIterator<Item = &'a str>) -> Vec<&'a str> {
    let mut back = Vec::new();
    for name in names {
        let path = dir.join(name);
        let new = waiting(&path);
        if !new.is_file() {
            continue;
        }
        if path.exists() {
            let _ = fs::remove_file(&new);
            continue;
        }
        let mut old: Vec<PathBuf> = asides(&path).filter(|p| p.is_file()).collect();
        if old.is_empty() {
            // a first installation that was cut: there was no program before, and none is offered as installed
            let _ = fs::remove_file(&new);
            continue;
        }
        // the last one set aside was written last
        old.sort_by_key(|p| std::cmp::Reverse(fs::metadata(p).and_then(|m| m.modified()).ok()));
        let from = std::iter::once(&new).chain(&old).find(|p| whole(p) && fs::rename(p, &path).is_ok());
        if from.is_some() {
            back.push(name);
            let _ = fs::remove_file(&new);
        }
    }
    back
}

/// A set-aside file that must not be deleted: the program it was is missing from its place and [`recover`] could not
/// put anything there yet.
pub fn needed(old: &Path) -> bool {
    waiting(old).is_file() && !["exe", "dll", "ttf", "txt"].iter().any(|e| old.with_extension(e).is_file())
}

/// The file was written to its end: a power cut can leave a file with its size but without its last parts (zeros).
/// A program must have its header and every section it announces.
pub fn whole(path: &Path) -> bool {
    let Ok(bytes) = fs::read(path) else { return false };
    let some = |b: &[u8]| b.iter().any(|&x| x != 0);
    let tail = &bytes[bytes.len().saturating_sub(4096)..];
    if !some(&bytes[..bytes.len().min(512)]) || !some(tail) {
        return false;
    }
    if !bytes.starts_with(b"MZ") {
        // (the font, its licence)
        return bytes.starts_with(b"\0\x01\0\0") || bytes.starts_with(b"OTTO") || std::str::from_utf8(&bytes).is_ok_and(|t| !t.contains('\0'));
    }
    let u32_at = |at: usize| bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let u16_at = |at: usize| bytes.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize);
    let sections = || {
        let pe = u32_at(0x3C)?;
        if bytes.get(pe..pe + 4)? != b"PE\0\0" {
            return None;
        }
        let first = pe + 24 + u16_at(pe + 20)?;
        let mut end = first;
        for i in 0..u16_at(pe + 6)? {
            let s = first + i * 40;
            end = end.max(u32_at(s + 20)?.checked_add(u32_at(s + 16)?)?);
        }
        Some(end)
    };
    sections().is_some_and(|end| end <= bytes.len())
}

/// The name of the Windows mutex an installer holds while it writes in `dir`: one installer at a time per folder.
pub fn lock_name(dir: &Path) -> String {
    let key = dir.to_string_lossy().trim_end_matches('\\').to_lowercase();
    // FNV-1a: only to have one short name per folder
    let h = key.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
    format!("Local\\PlumeSetup-{h:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Tmp(PathBuf);
    impl Tmp {
        fn new(name: &str) -> Tmp {
            let d = std::env::temp_dir().join(format!("plume-place-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&d);
            fs::create_dir_all(&d).unwrap();
            Tmp(d)
        }
        fn files(&self) -> Vec<String> {
            let mut v: Vec<String> = fs::read_dir(&self.0).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
            v.sort();
            v
        }
    }
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// The smallest file that reads as a whole program: one section, filled with `b`.
    fn program(b: u8) -> Vec<u8> {
        let mut v = vec![0u8; 0x200];
        v[..2].copy_from_slice(b"MZ");
        v[0x3C] = 0x80;
        v[0x80..0x84].copy_from_slice(b"PE\0\0");
        v[0x86] = 1; // one section
        v[0x94] = 0xF0; // the size of the optional header
        let s = 0x80 + 24 + 0xF0;
        v[s + 16..s + 20].copy_from_slice(&0x3000u32.to_le_bytes());
        v[s + 20..s + 24].copy_from_slice(&0x200u32.to_le_bytes());
        v.extend(std::iter::repeat_n(b, 0x3000));
        v
    }

    #[test]
    fn a_file_is_written_skipped_when_identical_and_replaced() {
        let t = Tmp::new("write");
        let path = t.0.join("plume-fex.exe");
        assert_eq!(write_file(&path, b"MZ one").unwrap(), Put::New);
        let when = fs::metadata(&path).unwrap().modified().unwrap();
        std::thread::sleep(Duration::from_millis(20));
        assert_eq!(write_file(&path, b"MZ one").unwrap(), Put::Same);
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), when);
        assert_eq!(write_file(&path, b"MZ two").unwrap(), Put::New);
        assert_eq!(fs::read(&path).unwrap(), b"MZ two");
        assert_eq!(t.files(), ["plume-fex.exe"]);
    }

    /// A program that runs: its file is set aside, the new one takes its name, and the old one goes once it is closed.
    #[test]
    fn a_running_program_is_set_aside() {
        let t = Tmp::new("running");
        let path = t.0.join("plume-fex.exe");
        let ping = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\ping.exe");
        fs::copy(ping, &path).unwrap();
        let mut child = std::process::Command::new(&path).args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let r = write_file(&path, &program(7));
        let files = t.files();
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(r.unwrap(), Put::Open);
        assert_eq!(files, ["plume-fex.exe", "plume-fex.old"]);
        assert_eq!(fs::read(&path).unwrap(), program(7));
        // closed: the next write clears it away
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(write_file(&path, &program(8)).unwrap(), Put::New);
        assert!(fs::read(&path).unwrap() == program(8));
    }

    /// The new file cannot take the place of the old one (another program holds it without letting it be renamed): the
    /// old program stays where it was, never a folder without it.
    #[test]
    fn a_new_file_that_cannot_be_moved_in_leaves_the_old_one_in_place() {
        use std::os::windows::fs::OpenOptionsExt;
        let t = Tmp::new("held");
        let path = t.0.join("plume-fex.exe");
        fs::write(&path, b"MZ old version").unwrap();
        // FILE_SHARE_READ | FILE_SHARE_WRITE, no FILE_SHARE_DELETE: it can be written, not renamed
        let held = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).share_mode(1 | 2).open(waiting(&path)).unwrap();
        assert_eq!(write_file(&path, b"MZ new version").unwrap_err().kind(), io::ErrorKind::ResourceBusy);
        assert_eq!(fs::read(&path).ok().as_deref(), Some(&b"MZ old version"[..]), "the installed program must still be there");
        drop(held);
        // once let go, the update goes through and nothing is left aside
        assert_eq!(write_file(&path, b"MZ new version").unwrap(), Put::New);
        assert_eq!(fs::read(&path).unwrap(), b"MZ new version");
        assert_eq!(t.files(), ["plume-fex.exe"]);
    }

    /// An antivirus that reads the new program for a moment only delays the update.
    #[test]
    fn a_file_held_for_a_moment_is_waited_for() {
        use std::os::windows::fs::OpenOptionsExt;
        let t = Tmp::new("moment");
        let path = t.0.join("plume-fex.exe");
        fs::write(&path, b"MZ old version").unwrap();
        let held = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).share_mode(1 | 2).open(waiting(&path)).unwrap();
        let free = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(700));
            drop(held);
        });
        assert_eq!(write_file(&path, b"MZ new version").unwrap(), Put::New);
        free.join().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"MZ new version");
        assert_eq!(t.files(), ["plume-fex.exe"]);
    }

    /// Writing the new file fails partway (a full disk; here another program locks a range of it): the error comes
    /// back, the installed program is untouched, and no partial *.new is left in the programs folder.
    #[test]
    fn a_new_file_that_cannot_be_written_whole_leaves_nothing_behind() {
        use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
        #[link(name = "kernel32", kind = "raw-dylib")]
        unsafe extern "system" {
            fn LockFile(file: *mut std::ffi::c_void, offset_low: u32, offset_high: u32, len_low: u32, len_high: u32) -> i32;
        }
        let t = Tmp::new("partial");
        let path = t.0.join("plume-fex.exe");
        fs::write(&path, b"MZ old version").unwrap();
        // shared for everything (it can be opened, written and deleted), but bytes 1000..2000 are locked: a write
        // that reaches them fails
        let held = fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).share_mode(1 | 2 | 4).open(waiting(&path)).unwrap();
        assert_ne!(unsafe { LockFile(held.as_raw_handle(), 1000, 0, 1000, 0) }, 0);
        let new: Vec<u8> = (0..5000u32).map(|i| i as u8).collect();
        assert!(write_file(&path, &new).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"MZ old version", "the installed program must still be there");
        drop(held);
        assert_eq!(t.files(), ["plume-fex.exe"], "no partial new file left behind");
    }

    /// The new file is flushed to the disk before it takes the old one's place: after a power cut, the program is
    /// the old one or the whole new one, never an empty or zeroed file. (A flush cannot be watched from a test: this
    /// reads the code path of `write_file`.)
    #[test]
    fn the_new_file_reaches_the_disk_before_it_takes_the_old_ones_place() {
        let src = include_str!("place.rs");
        let start = src.find("\npub fn write_file(").expect("write_file");
        let body = &src[start..start + src[start..].find("\n}").expect("end of write_file")];
        let flush = body.find(".sync_all()").expect("the new file is flushed with sync_all");
        let swap = body.find("swap(&new, path)").expect("the new file is moved in");
        assert!(flush < swap, "flushed before it is moved in");
        assert!(!body.contains("fs::write("), "fs::write does not flush");
    }

    /// The power goes at every point of a replacement: the folder always ends with a working program.
    #[test]
    fn an_update_cut_anywhere_ends_with_a_working_program() {
        let t = Tmp::new("cut");
        let (one, two) = (program(1), program(2));
        let at = |ext: &str| t.0.join(format!("plume-music.{ext}"));
        // (what is on the disk when the power goes: program, new, set aside), what must be there after
        type Case<'a> = (Option<&'a [u8]>, Option<&'a [u8]>, Option<&'a [u8]>, Option<&'a [u8]>);
        let (half, zeros) = (&two[..two.len() / 2], [&two[..0x200], &vec![0u8; 0x3000][..]].concat());
        let cases: [Case; 8] = [
            // while the new one was written: the old one stays, the rest goes
            (Some(&one), Some(half), None, Some(&one)),
            (Some(&one), Some(&two), None, Some(&one)),
            // between the two renames: the new one goes in
            (None, Some(&two), Some(&one), Some(&two)),
            // the same, but the new one never reached the disk whole (an installer that did not flush): the old one
            (None, Some(half), Some(&one), Some(&one)),
            (None, Some(&zeros), Some(&one), Some(&one)),
            // after both renames: nothing to do
            (Some(&two), None, Some(&one), Some(&two)),
            // an app removed while its version before was still running does not come back
            (None, None, Some(&one), None),
            // a first installation that was cut is not an installed app
            (None, Some(half), None, None),
        ];
        for (i, (exe, new, old, want)) in cases.into_iter().enumerate() {
            for (ext, bytes) in [("exe", exe), ("new", new), ("old", old)] {
                let _ = fs::remove_file(at(ext));
                if let Some(b) = bytes {
                    fs::write(at(ext), b).unwrap();
                }
            }
            let back = recover(&t.0, ["plume-music.exe", "plume.exe"]);
            assert_eq!(fs::read(at("exe")).ok().as_deref(), want, "case {i}");
            assert_eq!(back.len(), usize::from(exe.is_none() && want.is_some()), "case {i}");
            assert!(!at("new").exists(), "case {i}");
            assert!(!needed(&at("old")), "case {i}");
        }
    }

    /// Several versions were set aside (an app left open over several updates): the last one comes back. While nothing
    /// could be put back, none of them may be deleted.
    #[test]
    fn the_last_version_set_aside_comes_back() {
        let t = Tmp::new("last");
        let at = |ext: &str| t.0.join(format!("plume-music.{ext}"));
        fs::write(at("old1"), program(1)).unwrap();
        std::thread::sleep(Duration::from_millis(30));
        fs::write(at("old"), program(2)).unwrap();
        fs::write(at("new"), b"MZ cut").unwrap();
        assert!(needed(&at("old")) && needed(&at("old1")));
        assert_eq!(recover(&t.0, ["plume-music.exe"]), ["plume-music.exe"]);
        assert!(fs::read(at("exe")).unwrap() == program(2));
        assert!(!needed(&at("old1")));
        assert_eq!(t.files(), ["plume-music.exe", "plume-music.old1"]);
    }

    #[test]
    fn whole_files() {
        let t = Tmp::new("whole");
        let is = |b: &[u8]| {
            fs::write(t.0.join("x"), b).unwrap();
            whole(&t.0.join("x"))
        };
        assert!(is(&program(3)) && is(b"Copyright 2016 The Inter Project Authors"));
        assert!(!is(b"") && !is(&[0; 9000]) && !is(b"MZ") && !is(&program(3)[..0x2000]));
        assert!(!whole(&t.0.join("missing")));
        // a real one
        assert!(whole(&std::env::current_exe().unwrap()));
    }

    #[test]
    fn one_lock_per_folder() {
        let a = lock_name(Path::new(r"C:\Users\x\AppData\Local\Programs\Plume"));
        assert_eq!(a, lock_name(Path::new(r"c:\users\X\appdata\local\programs\plume\")));
        assert_ne!(a, lock_name(Path::new(r"C:\t\Programs\Plume")));
        assert!(a.starts_with("Local\\PlumeSetup-") && a.len() == 33, "{a}");
    }
}
