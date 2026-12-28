//! The files opened from a server. Each one is a copy in the temporary folder of this PC, which its program may well save
//! into: a copy that someone changed is theirs, it is never replaced nor removed. To tell, a list remembers the size and
//! the dates of each copy as it arrived. What is not in the list is treated as changed.

use super::ops;
use serde_json::{Value, json};
use std::{
    io,
    os::windows::fs::MetadataExt,
    path::{Component, Path, PathBuf},
    sync::Mutex,
};

/// How long a copy nobody changed stays: seven days, in FILETIME units.
const KEPT: u64 = 7 * 24 * 3600 * 10_000_000;
const REPARSE: u32 = 0x400;
/// The list, in the data folder of FEx.
pub const LIST_FILE: &str = "copies.json";

/// The list is read, changed and written by one thread at a time.
static LIST: Mutex<()> = Mutex::new(());

#[derive(Clone, Debug, PartialEq)]
struct Copy {
    path: PathBuf,
    size: u64,
    modified: u64,
    arrived: u64,
}

/// Where all the copies are.
pub fn root() -> PathBuf {
    std::env::temp_dir().join("PlumeFEx").join("sftp")
}

/// Where the copies of the folder `dir` of a server go: two folders that hold a file of the same name do not share it.
/// (a number stands for the folder: its whole path could be too long for Windows)
pub fn folder(server: &str, dir: &str) -> PathBuf {
    // FNV-1a: the same number at every start
    let hash = dir.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    root().join(ops::windows_name(server)).join(format!("{hash:016x}"))
}

fn read(list: &Path) -> Vec<Copy> {
    let Some(v) = std::fs::read(list).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return vec![] };
    let one = |c: &Value| {
        Some(Copy { path: PathBuf::from(c["path"].as_str()?), size: c["size"].as_u64()?, modified: c["modified"].as_u64()?, arrived: c["arrived"].as_u64()? })
    };
    v["copies"].as_array().map(|a| a.iter().filter_map(one).collect()).unwrap_or_default()
}

/// (a list that cannot be written only makes FEx more careful: copies it does not know are kept)
fn write(list: &Path, copies: &[Copy]) {
    let all: Vec<Value> =
        copies.iter().filter_map(|c| Some(json!({ "path": c.path.to_str()?, "size": c.size, "modified": c.modified, "arrived": c.arrived }))).collect();
    let tmp = list.with_extension("json.tmp");
    if std::fs::write(&tmp, json!({ "copies": all }).to_string()).is_ok() {
        let _ = std::fs::rename(&tmp, list);
    }
}

/// Is this file still as it arrived?
fn untouched(c: &Copy) -> bool {
    std::fs::symlink_metadata(&c.path)
        .is_ok_and(|m| m.is_file() && m.file_attributes() & REPARSE == 0 && m.len() == c.size && m.last_write_time() == c.modified)
}

/// Puts the file `part`, which has just arrived, at `wanted`, in place of the copy of last time; beside it, under a free
/// name, if someone changed that one. Returns where it is. `now`: FILETIME.
pub fn place(list: &Path, part: &Path, wanted: &Path, now: u64) -> io::Result<PathBuf> {
    let _one = LIST.lock().unwrap_or_else(|e| e.into_inner());
    let mut copies = read(list);
    let name = wanted.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mut n = 0u32;
    let at = loop {
        n += 1;
        if n > 9999 {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let to = wanted.with_file_name(ops::numbered(&name, n, false));
        if std::fs::symlink_metadata(&to).is_err_and(|e| e.kind() == io::ErrorKind::NotFound) {
            match ops::move_new(part, &to) {
                Ok(()) => break to,
                Err(e) if std::fs::symlink_metadata(&to).is_err() => return Err(e),
                Err(_) => {}
            }
        } else if copies.iter().any(|c| c.path == to && untouched(c)) && std::fs::rename(part, &to).is_ok() {
            // (a program that holds the old copy open refuses: the next name)
            break to;
        }
    };
    copies.retain(|c| c.path != at);
    if let Ok(m) = std::fs::symlink_metadata(&at) {
        copies.push(Copy { path: at.clone(), size: m.len(), modified: m.last_write_time(), arrived: now });
    }
    write(list, &copies);
    Ok(at)
}

/// Is `path` really in the folder `root`, with no link on the way?
fn inside(path: &Path, root: &Path) -> bool {
    let Ok(rest) = path.strip_prefix(root) else { return false };
    let real = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && m.file_attributes() & REPARSE == 0);
    rest.components().all(|c| matches!(c, Component::Normal(_)))
        && root.parent().is_some_and(real)
        && path.ancestors().skip(1).take_while(|p| p.starts_with(root)).all(real)
}

/// Removes from `root` the copies that arrived more than seven days ago and that nobody changed. One that a program holds
/// open waits for the next time.
pub fn clean(list: &Path, root: &Path, now: u64) {
    let _one = LIST.lock().unwrap_or_else(|e| e.into_inner());
    let mut copies = read(list);
    let before = copies.len();
    copies.retain(|c| {
        if now.saturating_sub(c.arrived) < KEPT {
            return true;
        }
        // changed, gone or elsewhere: no longer ours to follow
        if !inside(&c.path, root) || !untouched(c) {
            return false;
        }
        if std::fs::remove_file(&c.path).is_err() {
            return true;
        }
        for dir in c.path.ancestors().skip(1).take_while(|p| *p != root) {
            // (only an empty folder goes)
            if std::fs::remove_dir(dir).is_err() {
                break;
            }
        }
        false
    });
    if copies.len() != before {
        write(list, &copies);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: u64 = 24 * 3600 * 10_000_000;

    struct Bench {
        dir: PathBuf,
        root: PathBuf,
        list: PathBuf,
    }

    impl Bench {
        fn new(tag: &str) -> Bench {
            let dir = std::env::temp_dir().join(format!("fex-copies-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let root = dir.join("PlumeFEx").join("sftp");
            std::fs::create_dir_all(root.join("host").join("one")).unwrap();
            Bench { list: dir.join("copies.json"), root, dir }
        }

        /// A file arrives and is put in its place.
        fn open(&self, folder: &str, text: &str, now: u64) -> PathBuf {
            let to = self.root.join("host").join(folder).join("notes.txt");
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            let part = ops::part_name(&to);
            std::fs::write(&part, text).unwrap();
            place(&self.list, &part, &to, now).unwrap()
        }
    }

    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn text(p: &Path) -> String {
        std::fs::read_to_string(p).unwrap()
    }

    /// Work saved into a copy survives the next opening of the same file, even after a restart (only the list on the disk
    /// remembers), and a copy nobody changed is replaced, not piled up.
    #[test]
    fn a_changed_copy_is_never_replaced() {
        let b = Bench::new("place");
        let first = b.open("one", "from the server", 1);
        assert_eq!(first.file_name().unwrap(), "notes.txt");
        let again = b.open("one", "a newer version", 2);
        assert_eq!((again == first, text(&first).as_str()), (true, "a newer version"));
        std::fs::write(&first, "MY OWN WORK").unwrap();
        let beside = b.open("one", "a newer version", 3);
        assert_eq!(beside.file_name().unwrap(), "notes (2).txt");
        assert_eq!((text(&first).as_str(), text(&beside).as_str()), ("MY OWN WORK", "a newer version"));
        assert_eq!(b.open("one", "third", 4), beside, "the copy beside it is replaced in turn");
        // same size, another date: changed too
        std::fs::write(&beside, "3rd!!").unwrap();
        std::fs::File::options().write(true).open(&beside).unwrap().set_modified(std::time::SystemTime::UNIX_EPOCH).unwrap();
        assert_eq!(b.open("one", "4th", 5).file_name().unwrap(), "notes (3).txt");
        // without the list, nothing is known: nothing is replaced
        std::fs::remove_file(&b.list).unwrap();
        assert_eq!(b.open("one", "5th", 6).file_name().unwrap(), "notes (4).txt");
        assert_eq!(text(&first), "MY OWN WORK");
        assert_eq!(std::fs::read_dir(first.parent().unwrap()).unwrap().count(), 4, "no part is left");
    }

    #[test]
    fn two_folders_do_not_share_a_copy() {
        assert_eq!(folder("sam@host", "/srv/a"), folder("sam@host", "/srv/a"));
        assert_ne!(folder("sam@host", "/srv/a"), folder("sam@host", "/srv/b"));
        assert!(folder("sam@host:2222", "/").starts_with(root().join("sam@host_2222")));
    }

    #[test]
    fn only_old_untouched_copies_go() {
        let b = Bench::new("clean");
        let old = b.open("old", "old", DAY);
        let changed = b.open("changed", "changed", DAY);
        let recent = b.open("recent", "recent", 6 * DAY);
        let held = b.open("held", "held", DAY);
        std::fs::write(&changed, "changed by me").unwrap();
        let stranger = old.with_file_name("not in the list.txt");
        std::fs::write(&stranger, "x").unwrap();
        let beside = b.root.parent().unwrap().join("beside.txt");
        std::fs::write(&beside, "x").unwrap();
        // the list says a file of another folder is one of the copies: not touched
        let mut all = read(&b.list);
        let m = std::fs::metadata(&beside).unwrap();
        for path in [beside.clone(), b.root.join("..").join("beside.txt")] {
            all.push(Copy { path, size: m.len(), modified: m.last_write_time(), arrived: DAY });
        }
        write(&b.list, &all);
        let lock = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::File::options().read(true).share_mode(1).open(&held).unwrap()
        };
        clean(&b.list, &b.root, 9 * DAY);
        assert!(!old.exists() && stranger.exists(), "the old copy goes, what is beside it stays");
        assert!(changed.exists() && recent.exists() && held.exists() && beside.exists());
        let known: Vec<PathBuf> = read(&b.list).into_iter().map(|c| c.path).collect();
        assert_eq!(known, [recent.clone(), held.clone()]);
        // released, it goes at the next start, with its empty folder; the root stays
        drop(lock);
        clean(&b.list, &b.root, 9 * DAY);
        assert!(!held.parent().unwrap().exists() && b.root.exists() && recent.exists());
        clean(&b.list, &b.root, 30 * DAY);
        assert!(!recent.exists() && read(&b.list).is_empty());
        assert_eq!(text(&changed), "changed by me");
    }
}
