//! The music folders watched: a song copied there, changed, renamed or deleted is seen a few seconds later, without a
//! rescan of everything. One thread per folder, asleep until Windows tells something (ReadDirectoryChangesW). A folder
//! on a USB drive is not held open (the drive could not be removed safely any more): it is only read again when it
//! comes back.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
        Storage::FileSystem::*,
        System::{
            IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
            Threading::{CreateEventW, ResetEvent, WaitForSingleObject},
        },
    },
    core::HSTRING,
};

/// Nothing new for this long: what changed is told (a copy of many songs is told once).
const CALM: Duration = Duration::from_millis(1500);
/// Told anyway after this long, when changes never stop.
const AT_MOST: Duration = Duration::from_secs(20);
/// More changes than this: the folder is read whole.
const MANY: usize = 2000;
/// A folder that is not there is looked for this often.
const LOOK: Duration = Duration::from_secs(5);

#[derive(Debug, PartialEq)]
pub enum Change {
    /// These files or folders are new, changed or gone.
    Paths(Vec<PathBuf>),
    /// This whole folder (it came back, or too much changed to be told).
    Whole(PathBuf),
}

pub struct Watcher {
    pub folders: Vec<PathBuf>,
    stop: Arc<AtomicBool>,
    /// A folder is watched from now on (or is not there): the tests wait for it.
    #[cfg_attr(not(test), allow(dead_code))]
    ready: Arc<AtomicBool>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

impl Watcher {
    /// `on` is called on the watching threads.
    pub fn start(folders: &[PathBuf], on: impl Fn(Change) + Send + Clone + 'static) -> Watcher {
        let (stop, ready) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        for (i, f) in folders.iter().enumerate() {
            // (a folder inside another one of the list is watched with it)
            if folders.iter().enumerate().any(|(j, o)| f.starts_with(o) && (f != o || j < i)) {
                continue;
            }
            let (f, on, stop, ready) = (f.clone(), on.clone(), stop.clone(), ready.clone());
            let _ = std::thread::Builder::new().name("watch".into()).spawn(move || run(&f, &stop, &ready, &on));
        }
        Watcher { folders: folders.to_vec(), stop, ready }
    }
}

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// The folder is on a drive that can be unplugged (a USB stick or disk).
fn unpluggable(folder: &Path) -> bool {
    use windows::Win32::System::{
        IO::DeviceIoControl,
        Ioctl::{IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery, STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_QUERY, StorageDeviceProperty},
    };
    let mut root = [0u16; 300];
    unsafe {
        if GetVolumePathNameW(&HSTRING::from(folder), &mut root).is_err() {
            return false;
        }
        let end = root.iter().position(|c| *c == 0).unwrap_or(0);
        let root = String::from_utf16_lossy(&root[..end]);
        if GetDriveTypeW(&HSTRING::from(root.as_str())) == 2 {
            return true; // DRIVE_REMOVABLE
        }
        // (an external disk says it is a fixed one: how it is plugged tells)
        let Some(letter) = root.strip_suffix('\\').filter(|r| r.len() == 2) else { return false };
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
        let Ok(h) = CreateFileW(&HSTRING::from(format!(r"\\.\{letter}")), 0, share, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) else {
            return false;
        };
        let h = Handle(h);
        let q = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceProperty, QueryType: PropertyStandardQuery, ..Default::default() };
        // (the descriptor, then texts that are not needed)
        let mut out = [0u64; 128];
        let mut got = 0;
        let r = DeviceIoControl(
            h.0,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some(&raw const q as *const _),
            size_of_val(&q) as u32,
            Some(out.as_mut_ptr() as *mut _),
            size_of_val(&out) as u32,
            Some(&mut got),
            None,
        );
        if r.is_err() || (got as usize) < size_of::<STORAGE_DEVICE_DESCRIPTOR>() {
            return false;
        }
        let d = &*(out.as_ptr() as *const STORAGE_DEVICE_DESCRIPTOR);
        // BusTypeUsb, BusType1394, BusTypeSd, BusTypeMmc
        d.RemovableMedia || matches!(d.BusType.0, 7 | 4 | 12 | 13)
    }
}

fn sleep(stop: &AtomicBool, d: Duration) {
    let end = Instant::now() + d;
    while !stop.load(Ordering::Acquire) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(200));
    }
}

fn run(folder: &Path, stop: &AtomicBool, ready: &AtomicBool, on: &impl Fn(Change)) {
    let mut there = folder.is_dir();
    if !there {
        ready.store(true, Ordering::Release);
    }
    while !stop.load(Ordering::Acquire) {
        if folder.is_dir() {
            if !there {
                there = true;
                on(Change::Whole(folder.to_path_buf()));
            }
            if unpluggable(folder) {
                sleep(stop, LOOK);
            } else if watch(folder, stop, ready, on).is_err() {
                // (the folder went away, or a network share that cannot tell)
                sleep(stop, LOOK);
            }
        } else {
            there = false;
            sleep(stop, LOOK);
        }
    }
}

/// Until the folder goes away (Err) or the watch stops.
fn watch(folder: &Path, stop: &AtomicBool, ready: &AtomicBool, on: &impl Fn(Change)) -> windows::core::Result<()> {
    const TOLD: FILE_NOTIFY_CHANGE =
        FILE_NOTIFY_CHANGE(FILE_NOTIFY_CHANGE_FILE_NAME.0 | FILE_NOTIFY_CHANGE_DIR_NAME.0 | FILE_NOTIFY_CHANGE_LAST_WRITE.0 | FILE_NOTIFY_CHANGE_SIZE.0);
    unsafe {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        let flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED;
        let dir = Handle(CreateFileW(&HSTRING::from(folder), FILE_LIST_DIRECTORY.0, share, None, OPEN_EXISTING, flags, None)?);
        let event = Handle(CreateEventW(None, true, false, None)?);
        // (64 KB at most: what a network share takes)
        let mut buf = vec![0u32; 16 * 1024];
        let mut changed: BTreeSet<PathBuf> = BTreeSet::new();
        let (mut first, mut last) = (Instant::now(), Instant::now());
        loop {
            let mut ov = OVERLAPPED { hEvent: event.0, ..Default::default() };
            let _ = ResetEvent(event.0);
            ReadDirectoryChangesW(dir.0, buf.as_mut_ptr() as *mut _, (buf.len() * 4) as u32, true, TOLD, None, Some(&mut ov), None)?;
            ready.store(true, Ordering::Release);
            let mut got = 0u32;
            let r = loop {
                if WaitForSingleObject(event.0, 300) == WAIT_OBJECT_0 {
                    break GetOverlappedResult(dir.0, &ov, &mut got, false);
                }
                if !changed.is_empty() && (last.elapsed() > CALM || first.elapsed() > AT_MOST) {
                    on(Change::Paths(std::mem::take(&mut changed).into_iter().collect()));
                }
                if stop.load(Ordering::Acquire) {
                    // (Windows writes in `buf` until the reading is really over)
                    let _ = CancelIoEx(dir.0, Some(&ov));
                    let _ = GetOverlappedResult(dir.0, &ov, &mut got, true);
                    return Ok(());
                }
            };
            r?;
            if changed.is_empty() {
                first = Instant::now();
            }
            last = Instant::now();
            // nothing given: more happened than the buffer holds
            if got == 0 || changed.len() > MANY {
                changed.clear();
                on(Change::Whole(folder.to_path_buf()));
                continue;
            }
            let bytes = std::slice::from_raw_parts(buf.as_ptr() as *const u8, (got as usize).min(buf.len() * 4));
            for (action, name) in told(bytes) {
                let p = folder.join(name);
                // (a folder is "changed" by each file put in it: only the file counts)
                if action == FILE_ACTION_MODIFIED.0 && p.is_dir() {
                    continue;
                }
                changed.insert(p);
            }
        }
    }
}

/// What Windows wrote: (what happened, the name under the folder).
fn told(b: &[u8]) -> Vec<(u32, String)> {
    let u32_at = |i: usize| b.get(i..i + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]));
    let mut out = Vec::new();
    let mut at = 0usize;
    while let (Some(next), Some(action), Some(len)) = (u32_at(at), u32_at(at + 4), u32_at(at + 8)) {
        let Some(name) = b.get(at + 12..at + 12 + len as usize) else { break };
        let name: Vec<u16> = name.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        out.push((action, String::from_utf16_lossy(&name)));
        if next == 0 {
            break;
        }
        at += next as usize;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    /// (a busy PC starts a thread late)
    fn started(w: &Watcher) {
        let end = Instant::now() + Duration::from_secs(60);
        while !w.ready.load(Ordering::Acquire) {
            assert!(Instant::now() < end, "never watched");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn paths(rx: &mpsc::Receiver<Change>, want: &Path) -> bool {
        let end = Instant::now() + Duration::from_secs(60);
        while Instant::now() < end {
            if let Ok(Change::Paths(p)) = rx.recv_timeout(Duration::from_millis(200))
                && p.iter().any(|x| x == want)
            {
                return true;
            }
        }
        false
    }

    #[test]
    fn a_folder_tells_what_changes_in_it() {
        let d = crate::files::tests::scratch("watch");
        std::fs::create_dir_all(d.join("sub")).unwrap();
        let (tx, rx) = mpsc::channel();
        let on = move |c| {
            let _ = tx.send(c);
        };
        let w = Watcher::start(&[d.clone(), d.join("sub")], on);
        started(&w);
        let song = d.join("sub").join("Été 1.mp3");
        std::fs::write(&song, b"x").unwrap();
        assert!(paths(&rx, &song), "a new file");
        let other = d.join("b.mp3");
        std::fs::rename(&song, &other).unwrap();
        assert!(paths(&rx, &other), "a file moved");
        std::fs::remove_file(&other).unwrap();
        assert!(paths(&rx, &other), "a file deleted");
        drop(w);
        std::thread::sleep(Duration::from_millis(1500));
        std::fs::write(d.join("late.mp3"), b"x").unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(3)).is_err(), "stopped");
        // (and the folder is free: it can be deleted)
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_folder_that_comes_back_is_read_whole() {
        let d = crate::files::tests::scratch("watch-back").join("music");
        let (tx, rx) = mpsc::channel();
        let on = move |c| {
            let _ = tx.send(c);
        };
        let w = Watcher::start(std::slice::from_ref(&d), on);
        started(&w);
        std::fs::create_dir_all(&d).unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_secs(60)), Ok(Change::Whole(d.clone())));
        drop(w);
        std::thread::sleep(Duration::from_millis(700));
        let _ = std::fs::remove_dir_all(d.parent().unwrap());
    }

    #[test]
    fn a_cut_answer_is_not_read_past_its_end() {
        let mut b = Vec::new();
        for (next, name) in [(24u32, "ab.mp3"), (0, "c")] {
            let n: Vec<u8> = name.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
            b.extend(next.to_le_bytes());
            b.extend(1u32.to_le_bytes());
            b.extend((n.len() as u32).to_le_bytes());
            b.extend(n);
        }
        assert_eq!(told(&b), vec![(1, "ab.mp3".into()), (1, "c".into())]);
        for n in 0..b.len() {
            let _ = told(&b[..n]);
        }
    }
}
