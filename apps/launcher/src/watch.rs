//! The indexed folders are watched: Windows says which names came, went or changed, and the index is put right the next
//! time the box opens (`files.rs`). Only the folders where something happened are noted: nothing is read here, and the
//! thread sleeps until Windows wakes it. A folder on a network or on a drive that can be unplugged is not watched (held
//! open, the drive could no longer be removed safely): it is read again every half hour, as a whole.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, mpsc},
    thread::JoinHandle,
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
        Storage::FileSystem::*,
        System::{
            IO::{CancelIoEx, DeviceIoControl, GetOverlappedResult, OVERLAPPED},
            Ioctl::{IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery, STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_QUERY, StorageDeviceProperty},
            Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects},
        },
    },
    core::HSTRING,
};

/// More folders than this changed: the whole is read again rather than each of them.
const MANY: usize = 1000;
/// What Windows can write at once, for each folder watched. More: it says only that something was lost.
const BUFFER: usize = 32 * 1024;

/// What happened since it was last taken.
#[derive(Debug, Default, PartialEq)]
pub struct Changes {
    /// The folders in which something came, went or changed its name.
    pub dirs: BTreeSet<PathBuf>,
    /// Too much happened to be told: only reading the whole again puts the index right.
    pub lost: bool,
}

impl Changes {
    fn note(&mut self, root: &Path, name: &str) {
        if self.lost {
            return;
        }
        let Some(dir) = folder_of(name) else { return };
        self.dirs.insert(if dir.is_empty() { root.to_path_buf() } else { root.join(dir) });
        if self.dirs.len() > MANY {
            self.lose();
        }
    }
    pub fn lose(&mut self) {
        self.dirs.clear();
        self.lost = true;
    }
}

/// The folder of what changed (`name`: from the folder watched on). None: it is in a folder that is not indexed.
fn folder_of(name: &str) -> Option<&str> {
    let dir = name.rsplit_once('\\').map_or("", |d| d.0);
    // (any "target": a build writes thousands of files there, and saying which are Rust's would cost a look at the disk)
    (!dir.split('\\').any(|part| super::files::skip_dir(part, true))).then_some(dir)
}

pub struct Watch {
    /// Every folder is watched: what is not told did not happen.
    pub whole: bool,
    changes: Arc<Mutex<Changes>>,
    stop: Arc<Event>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            let _ = SetEvent(self.stop.0);
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Watch {
    /// Watches `roots`, from the moment this returns.
    pub fn start(roots: Vec<PathBuf>) -> Option<Watch> {
        let stop = Arc::new(Event::new()?);
        let changes = Arc::new(Mutex::new(Changes::default()));
        let (tx, rx) = mpsc::channel();
        let (c, s) = (changes.clone(), stop.clone());
        let thread = std::thread::Builder::new().name("watch".into()).spawn(move || run(&roots, &c, &s, &tx)).ok()?;
        let whole = rx.recv_timeout(Duration::from_secs(10)).unwrap_or(false);
        Some(Watch { whole, changes, stop, thread: Some(thread) })
    }
    /// What happened since the last call.
    pub fn take(&self) -> Changes {
        std::mem::take(&mut *self.changes.lock().unwrap())
    }
    /// To be told again at the next call.
    pub fn give_back(&self, dirs: BTreeSet<PathBuf>) {
        let mut c = self.changes.lock().unwrap();
        if !c.lost {
            c.dirs.extend(dirs);
        }
    }
    pub fn lose(&self) {
        self.changes.lock().unwrap().lose();
    }
    pub fn lost(&self) -> bool {
        self.changes.lock().unwrap().lost
    }
}

struct Event(HANDLE);
// SAFETY: an event is made to be used from several threads
unsafe impl Send for Event {}
unsafe impl Sync for Event {}
impl Event {
    fn new() -> Option<Event> {
        // (it goes back to rest once seen)
        unsafe { CreateEventW(None, false, false, None) }.ok().map(Event)
    }
}
impl Drop for Event {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// A folder under watch. Windows writes in `buf` and `ov` while it waits: they stay where they are.
struct Folder<'a> {
    root: &'a Path,
    dir: Event,
    event: Event,
    ov: Box<OVERLAPPED>,
    buf: Vec<u32>,
}

impl Folder<'_> {
    fn open(root: &Path) -> Option<Folder<'_>> {
        if !stays(root) {
            return None;
        }
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        let flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED;
        let dir = Event(unsafe { CreateFileW(&HSTRING::from(root), FILE_LIST_DIRECTORY.0, share, None, OPEN_EXISTING, flags, None) }.ok()?);
        let mut f = Folder { root, dir, event: Event::new()?, ov: Box::default(), buf: vec![0; BUFFER / 4] };
        f.ask().then_some(f)
    }

    /// Asks what happens next. (Names only: a file written over in place, or a log that grows, wakes nobody.)
    fn ask(&mut self) -> bool {
        *self.ov = OVERLAPPED { hEvent: self.event.0, ..Default::default() };
        let told = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME;
        unsafe { ReadDirectoryChangesW(self.dir.0, self.buf.as_mut_ptr() as _, BUFFER as u32, true, told, None, Some(&mut *self.ov), None) }.is_ok()
    }

    /// What Windows wrote. False: the folder can no longer be watched.
    fn hear(&mut self, changes: &Mutex<Changes>) -> bool {
        let mut got = 0u32;
        if unsafe { GetOverlappedResult(self.dir.0, &*self.ov, &mut got, false) }.is_err() {
            return false;
        }
        let bytes: Vec<u8> = self.buf.iter().flat_map(|w| w.to_le_bytes()).take(got as usize).collect();
        {
            let mut c = changes.lock().unwrap();
            // (nothing written: more happened than there was room for)
            if got == 0 {
                c.lose();
            }
            told(&bytes, |name| c.note(self.root, name));
        }
        self.ask()
    }
}

impl Drop for Folder<'_> {
    fn drop(&mut self) {
        unsafe {
            let mut got = 0u32;
            // (Windows writes in the buffer until its reading is really over; an error: there was none)
            if CancelIoEx(self.dir.0, Some(&*self.ov)).is_ok() {
                let _ = GetOverlappedResult(self.dir.0, &*self.ov, &mut got, true);
            }
        }
    }
}

fn run(roots: &[PathBuf], changes: &Mutex<Changes>, stop: &Event, ready: &mpsc::Sender<bool>) {
    let mut folders: Vec<Folder> = roots.iter().filter_map(|r| Folder::open(r)).take(60).collect();
    let _ = ready.send(folders.len() == roots.len());
    loop {
        let wait: Vec<HANDLE> = std::iter::once(stop.0).chain(folders.iter().map(|f| f.event.0)).collect();
        let woken = unsafe { WaitForMultipleObjects(&wait, false, INFINITE) }.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
        if woken == 0 || woken >= wait.len() {
            return;
        }
        if !folders[woken - 1].hear(changes) {
            // the folder went away: what it held is no longer there
            folders.remove(woken - 1);
            changes.lock().unwrap().lose();
        }
    }
}

/// The names in what Windows wrote, from the folder watched on.
fn told(b: &[u8], mut each: impl FnMut(&str)) {
    let u32_at = |i: usize| b.get(i..i + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize);
    let mut at = 0usize;
    while let (Some(next), Some(len)) = (u32_at(at), u32_at(at + 8)) {
        let Some(name) = b.get(at + 12..at + 12 + len) else { return };
        let name: Vec<u16> = name.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        each(&String::from_utf16_lossy(&name));
        if next == 0 {
            return;
        }
        at += next;
    }
}

/// The folder is on a disk that stays in the PC: not on a network, nor on something that can be unplugged.
fn stays(folder: &Path) -> bool {
    const FIXED: u32 = 3;
    let mut root = [0u16; 300];
    unsafe {
        if GetVolumePathNameW(&HSTRING::from(folder), &mut root).is_err() {
            return false;
        }
        let root = String::from_utf16_lossy(&root[..root.iter().position(|c| *c == 0).unwrap_or(0)]);
        if GetDriveTypeW(&HSTRING::from(root.as_str())) != FIXED {
            return false;
        }
        // (an external disk says that it is a fixed one: how it is plugged tells)
        let Some(letter) = root.strip_suffix('\\').filter(|r| r.len() == 2) else { return true };
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE;
        let Ok(h) = CreateFileW(&HSTRING::from(format!(r"\\.\{letter}")), 0, share, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) else {
            return true;
        };
        let h = Event(h);
        let q = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceProperty, QueryType: PropertyStandardQuery, ..Default::default() };
        // (the descriptor, then texts that are not needed)
        let mut out = [0u64; 128];
        let mut got = 0u32;
        let (from, to) = ((&raw const q).cast(), out.as_mut_ptr().cast());
        let asked =
            DeviceIoControl(h.0, IOCTL_STORAGE_QUERY_PROPERTY, Some(from), size_of_val(&q) as u32, Some(to), size_of_val(&out) as u32, Some(&mut got), None);
        if asked.is_err() || (got as usize) < size_of::<STORAGE_DEVICE_DESCRIPTOR>() {
            return true;
        }
        let d = &*(out.as_ptr() as *const STORAGE_DEVICE_DESCRIPTOR);
        // FireWire, USB, SD, MMC
        !(d.RemovableMedia || matches!(d.BusType.0, 4 | 7 | 12 | 13))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_not_indexed_is_not_noted() {
        let mut c = Changes::default();
        let root = Path::new(r"C:\Docs");
        for name in ["a.txt", r"Work\b.txt", r"Work\c.txt", r".git\index", r"app\node_modules\x\y.js", r"app\target\debug\z", r"Work\$x\t"] {
            c.note(root, name);
        }
        assert_eq!(c.dirs.iter().map(|d| d.display().to_string()).collect::<Vec<_>>(), [r"C:\Docs", r"C:\Docs\Work"]);
        // too many folders to look at one by one
        for i in 0..MANY {
            c.note(root, &format!(r"many {i}\x"));
        }
        assert!(c.lost && c.dirs.is_empty());
        c.note(root, "a.txt");
        assert!(c.dirs.is_empty(), "nothing is kept once the whole must be read");
    }

    #[test]
    fn a_cut_answer_is_not_read_past_its_end() {
        let mut b = Vec::new();
        for (next, name) in [(24u32, "ab.txt"), (0, "é")] {
            let n: Vec<u8> = name.encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
            b.extend(next.to_le_bytes());
            b.extend(1u32.to_le_bytes());
            b.extend((n.len() as u32).to_le_bytes());
            b.extend(n);
        }
        let mut names = vec![];
        told(&b, |n| names.push(n.to_string()));
        assert_eq!(names, ["ab.txt", "é"]);
        (0..b.len()).for_each(|n| told(&b[..n], |_| {}));
    }
}
