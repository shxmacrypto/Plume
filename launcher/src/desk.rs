//! What the installer asks Windows: which Plume programs run from the folder and closing them properly, the version of
//! a program file, the question with buttons, and the lock that lets one installer write at a time.
//!
//! Only DLLs that Windows always takes from its own folder are linked (user32, kernel32): the installer starts from
//! Downloads, where a file named like another system DLL could sit. comctl32 is loaded by hand, from System32.

use crate::wide;
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

#[link(name = "user32", kind = "raw-dylib")]
unsafe extern "system" {
    fn EnumWindows(each: unsafe extern "system" fn(isize, isize) -> i32, lp: isize) -> i32;
    fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    fn IsWindowVisible(hwnd: isize) -> i32;
    fn PostMessageW(hwnd: isize, msg: u32, wp: usize, lp: isize) -> i32;
    fn MessageBoxW(hwnd: isize, text: *const u16, caption: *const u16, kind: u32) -> i32;
}
#[link(name = "kernel32", kind = "raw-dylib")]
unsafe extern "system" {
    fn K32EnumProcesses(pids: *mut u32, bytes: u32, needed: *mut u32) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
    fn QueryFullProcessImageNameW(h: isize, flags: u32, name: *mut u16, len: *mut u32) -> i32;
    fn TerminateProcess(h: isize, code: u32) -> i32;
    fn CloseHandle(h: isize) -> i32;
    fn WaitForSingleObject(h: isize, ms: u32) -> u32;
    fn CreateMutexW(sa: *const u8, own: i32, name: *const u16) -> isize;
    fn LoadLibraryExW(name: *const u16, file: isize, flags: u32) -> isize;
    fn GetProcAddress(module: isize, name: *const u8) -> *const u8;
}

// ───────────────────────── the programs that run ─────────────────────────

/// A process whose program file is in the folder (its handle keeps its number from being given to another one).
pub struct Running {
    handle: isize,
    pid: u32,
    /// The program's file name: `plume-music.exe`, or `plume-music.old` for one an update set aside.
    pub file: String,
}

impl Drop for Running {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.handle) };
    }
}

impl Running {
    fn ended(&self, wait: Duration) -> bool {
        unsafe { WaitForSingleObject(self.handle, wait.as_millis() as u32) == 0 }
    }
    /// The windows of the process that the person sees.
    fn windows(&self) -> Vec<isize> {
        struct Find(u32, Vec<isize>);
        unsafe extern "system" fn each(h: isize, l: isize) -> i32 {
            unsafe {
                let f = &mut *(l as *mut Find);
                let mut pid = 0;
                GetWindowThreadProcessId(h, &mut pid);
                if pid == f.0 && IsWindowVisible(h) != 0 {
                    f.1.push(h);
                }
            }
            1
        }
        let mut f = Find(self.pid, Vec::new());
        unsafe { EnumWindows(each, &mut f as *mut Find as isize) };
        f.1
    }
    /// It shows a window (an app near the clock, or a helper without a window, does not).
    pub fn windowed(&self) -> bool {
        !self.ended(Duration::ZERO) && !self.windows().is_empty()
    }
}

/// The programs that run from `dir`, this one apart.
pub fn running(dir: &Path) -> Vec<Running> {
    let key = |p: &Path| fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()).to_string_lossy().trim_start_matches(r"\\?\").to_lowercase();
    let folder = key(dir);
    let mut pids = vec![0u32; 8192];
    let mut bytes = 0;
    unsafe { K32EnumProcesses(pids.as_mut_ptr(), (pids.len() * 4) as u32, &mut bytes) };
    pids.truncate(bytes as usize / 4);
    pids.retain(|&p| p > 4 && p != std::process::id());
    pids.into_iter()
        .filter_map(|pid| unsafe {
            // PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE | PROCESS_TERMINATE
            let handle = OpenProcess(0x1000 | 0x0010_0000 | 0x1, 0, pid);
            if handle == 0 {
                return None;
            }
            let mut r = Running { handle, pid, file: String::new() };
            let mut buf = [0u16; 1024];
            let mut n = buf.len() as u32;
            if QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut n) == 0 {
                return None;
            }
            let exe = PathBuf::from(String::from_utf16_lossy(&buf[..n as usize]));
            r.file = exe.file_name()?.to_string_lossy().to_lowercase();
            (key(exe.parent()?) == folder).then_some(r)
        })
        .collect()
}

/// Asks the windows of these programs to close, as a click on their X does, and waits until none of them shows any
/// more (at most `limit`): an app that has unsaved work asks its own question and stays. Never by force. Returns those
/// that still show a window.
pub fn close(list: Vec<Running>, limit: Duration) -> Vec<Running> {
    for h in list.iter().flat_map(|r| r.windows()) {
        unsafe { PostMessageW(h, 0x0010, 0, 0) }; // WM_CLOSE
    }
    let until = Instant::now() + limit;
    loop {
        let left = list.iter().filter(|r| r.windowed()).count();
        if left == 0 || Instant::now() >= until {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    // (a window that is gone may leave its program a moment to write its settings)
    for r in &list {
        if !r.windowed() {
            r.ended(Duration::from_millis(1500));
        }
    }
    list.into_iter().filter(|r| r.windowed()).collect()
}

/// Ends these programs if they show no window. Only for Plume Suite itself while everything is removed: without a
/// window it waits for the right moment after Windows started, and has nothing to save.
pub fn end_hidden(list: &[Running]) {
    for r in list.iter().filter(|r| !r.windowed() && !r.ended(Duration::ZERO)) {
        unsafe { TerminateProcess(r.handle, 0) };
        r.ended(Duration::from_secs(2));
    }
}

// ───────────────────────── one installer at a time ─────────────────────────

/// Waits for the turn to write in the folder of `name` (`place::lock_name`), at most `limit`; kept until this program
/// ends, even badly. False: another installer still has it.
pub fn lock(name: &str, limit: Duration) -> bool {
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 0, wide(name).as_ptr());
        // (a mutex that cannot be made must not keep anyone from installing) 0: taken; 0x80: its holder died
        h == 0 || matches!(WaitForSingleObject(h, limit.as_millis() as u32), 0 | 0x80)
    }
}

// ───────────────────────── a program's version ─────────────────────────

/// The version in a program file's version information ("a.b.c"), found through its resource table. (Not by looking for
/// the signature of that information: published versions of Plume Suite read the version of this installer that way,
/// and must not meet a copy of the signature in its code first.)
pub fn version_of(path: &Path) -> Option<String> {
    let mut f = fs::File::open(path).ok()?;
    let mut head = vec![0u8; 4096];
    let n = f.read(&mut head).ok()?;
    head.truncate(n);
    let u16_at = |b: &[u8], o: usize| b.get(o..o + 2).map(|x| u16::from_le_bytes([x[0], x[1]]) as usize);
    let u32_at = |b: &[u8], o: usize| b.get(o..o + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize);
    let pe = u32_at(&head, 0x3C)?;
    if head.get(..2)? != b"MZ" || head.get(pe..pe + 4)? != b"PE\0\0" || u16_at(&head, pe + 24)? != 0x20B {
        return None;
    }
    let rva = u32_at(&head, pe + 24 + 112 + 16)?;
    let sections = pe + 24 + u16_at(&head, pe + 20)?;
    let (start, size, at) = (0..u16_at(&head, pe + 6)?).find_map(|i| {
        let s = sections + i * 40;
        let (start, size, at) = (u32_at(&head, s + 12)?, u32_at(&head, s + 16)?, u32_at(&head, s + 20)?);
        (rva >= start && rva < start + size).then_some((start, size, at))
    })?;
    if size > 32 << 20 {
        return None;
    }
    let mut data = vec![0u8; size];
    f.seek(SeekFrom::Start(at as u64)).ok()?;
    f.read_exact(&mut data).ok()?;
    // three levels: the kind (16: version), its name, its language
    let root = rva - start;
    let mut node = root;
    for level in 0..3 {
        let count = u16_at(&data, node + 12)? + u16_at(&data, node + 14)?;
        let next = (0..count).find_map(|i| {
            let e = node + 16 + i * 8;
            (level > 0 || u32_at(&data, e)? == 16).then(|| u32_at(&data, e + 4)).flatten()
        })?;
        node = root + (next & 0x7FFF_FFFF);
    }
    let info = u32_at(&data, node)?.checked_sub(start)?;
    // three lengths, "VS_VERSION_INFO", then the numbers
    let title: Vec<u8> = "VS_VERSION_INFO".encode_utf16().flat_map(u16::to_le_bytes).collect();
    if data.get(info + 6..info + 6 + title.len())? != title {
        return None;
    }
    let (high, low) = (u32_at(&data, info + 40 + 8)?, u32_at(&data, info + 40 + 12)?);
    Some(format!("{}.{}.{}", high >> 16, high & 0xFFFF, low >> 16))
}

/// `a` is newer than `b` ("a.b.c", compared as numbers).
pub fn newer(a: &str, b: &str) -> bool {
    let n = |v: &str| v.split('.').map(|x| x.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    n(a) > n(b)
}

// ───────────────────────── a question with buttons ─────────────────────────

#[repr(C, packed)]
struct Button {
    id: i32,
    text: *const u16,
}

/// TASKDIALOGCONFIG (commctrl.h, packed).
#[repr(C, packed)]
struct Config {
    size: u32,
    parent: isize,
    instance: isize,
    flags: u32,
    common: u32,
    window_title: *const u16,
    icon: usize,
    title: *const u16,
    text: *const u16,
    count: u32,
    buttons: *const Button,
    default: i32,
    radio_count: u32,
    radios: *const Button,
    default_radio: i32,
    verification: *const u16,
    expanded: *const u16,
    expanded_label: *const u16,
    collapsed_label: *const u16,
    footer_icon: usize,
    footer: *const u16,
    callback: usize,
    callback_data: isize,
    width: u32,
}
const _: () = assert!(size_of::<Config>() == 160 && size_of::<Button>() == 12);

/// A plain message (`kind`: the signs and buttons of MessageBoxW); the number of the button pressed.
pub fn message(text: &str, kind: u32) -> i32 {
    unsafe { MessageBoxW(0, wide(text).as_ptr(), wide("Plume Suite").as_ptr(), kind) }
}

/// The first button's number: the others follow.
pub const FIRST: i32 = 100;

/// Asks a question; the place of the button pressed (None: closed with Esc or the X). `warn`: with the warning sign.
/// `default`: the button Enter presses. Without the task dialog of Windows: OK for the first button, else Cancel.
pub fn ask(title: &str, text: &str, buttons: &[&str], default: usize, warn: bool) -> Option<usize> {
    let labels: Vec<Vec<u16>> = buttons.iter().map(|b| wide(b)).collect();
    let list: Vec<Button> = labels.iter().enumerate().map(|(i, l)| Button { id: FIRST + i as i32, text: l.as_ptr() }).collect();
    let (window_title, title_w, text_w) = (wide("Plume Suite"), wide(title), wide(text));
    let c = Config {
        size: size_of::<Config>() as u32,
        parent: 0,
        instance: 0,
        // TDF_ALLOW_DIALOG_CANCELLATION | TDF_SIZE_TO_CONTENT
        flags: 0x8 | 0x0100_0000,
        common: 0,
        window_title: window_title.as_ptr(),
        // TD_WARNING_ICON, TD_INFORMATION_ICON
        icon: if warn { 0xFFFF } else { 0xFFFD },
        title: title_w.as_ptr(),
        text: text_w.as_ptr(),
        count: list.len() as u32,
        buttons: list.as_ptr(),
        default: FIRST + default as i32,
        radio_count: 0,
        radios: std::ptr::null(),
        default_radio: 0,
        verification: std::ptr::null(),
        expanded: std::ptr::null(),
        expanded_label: std::ptr::null(),
        collapsed_label: std::ptr::null(),
        footer_icon: 0,
        footer: std::ptr::null(),
        callback: 0,
        callback_data: 0,
        width: 0,
    };
    type TaskDialog = unsafe extern "system" fn(*const Config, *mut i32, *mut i32, *mut i32) -> i32;
    unsafe {
        // LOAD_LIBRARY_SEARCH_SYSTEM32 (the manifest makes it version 6, the one that has the function)
        let lib = LoadLibraryExW(wide("comctl32.dll").as_ptr(), 0, 0x800);
        let f = if lib == 0 { std::ptr::null() } else { GetProcAddress(lib, c"TaskDialogIndirect".as_ptr().cast()) };
        if !f.is_null() {
            let f: TaskDialog = std::mem::transmute(f);
            let mut pressed = 0;
            if f(&c, &mut pressed, std::ptr::null_mut(), std::ptr::null_mut()) == 0 {
                return usize::try_from(pressed - FIRST).ok().filter(|&i| i < buttons.len());
            }
        }
        // MB_OKCANCEL, with the sign, and Cancel as the default when the first button is not
        let text = format!("{title}\n\n{text}\n\nOK: {}", buttons.first().unwrap_or(&""));
        let kind = 1 | if warn { 0x30 } else { 0x40 } | if default == 0 { 0 } else { 0x100 };
        (message(&text, kind) == 1).then_some(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_read_and_compared() {
        let mut files = crate::unpacker();
        let dir = std::env::temp_dir().join(format!("plume-setup-version-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let mut seen = 0;
        for f in crate::FILES.iter().filter(|f| f.name.ends_with(".exe")) {
            fs::write(dir.join(f.name), files.get(f.name).unwrap()).unwrap();
            assert_eq!(version_of(&dir.join(f.name)).as_deref(), crate::carried_version(f.name), "{}", f.name);
            seen += 1;
        }
        assert!(seen > 15);
        fs::write(dir.join("cut.exe"), &files.get("plume.exe").unwrap()[..5000]).unwrap();
        assert_eq!(version_of(&dir.join("cut.exe")), None);
        fs::write(dir.join("text.exe"), b"not a program").unwrap();
        assert_eq!(version_of(&dir.join("text.exe")), None);
        assert_eq!(version_of(&dir.join("missing.exe")), None);
        fs::remove_dir_all(&dir).unwrap();
        assert!(newer("1.10.0", "1.9.9") && newer("2.0.0", "1.99.99") && !newer("2.0.0", "2.0.0") && !newer("1.9.0", "1.10.0"));
    }

    /// Only the programs of the folder are listed, never those of another one, nor this one.
    #[test]
    fn the_programs_of_the_folder() {
        let dir = std::env::temp_dir().join(format!("plume-setup-running-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let ping = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\ping.exe");
        let exe = dir.join("plume-music.exe");
        fs::copy(&ping, &exe).unwrap();
        assert!(running(&dir).is_empty());
        let start = |p: &Path| std::process::Command::new(p).args(["-n", "30", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let (mut ours, mut other) = (start(&exe), start(&ping));
        let list = running(&dir);
        let names: Vec<_> = list.iter().map(|r| (r.pid, r.file.clone(), r.windowed())).collect();
        // no window: it is neither asked nor ended by `close`
        let left = close(running(&dir), Duration::from_millis(200));
        let alive = ours.try_wait().unwrap().is_none();
        end_hidden(&list);
        let ended = ours.try_wait().unwrap().is_some();
        let (_, other_alive) = (ours.kill(), other.try_wait().unwrap().is_none());
        let _ = (other.kill(), ours.wait(), other.wait());
        assert_eq!(names, [(ours.id(), "plume-music.exe".to_string(), false)]);
        assert!(left.is_empty() && alive && ended && other_alive);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_installer_at_a_time() {
        let name = format!("Local\\PlumeSetupUnitTest-{}", std::process::id());
        let (tx, rx) = std::sync::mpsc::channel();
        let n = name.clone();
        // (a mutex belongs to a thread) held, then let go by a thread that ends without releasing it
        let t = std::thread::spawn(move || {
            assert!(lock(&n, Duration::ZERO));
            tx.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(500));
        });
        rx.recv().unwrap();
        assert!(!lock(&name, Duration::from_millis(50)), "the other one still writes");
        assert!(lock(&name, Duration::from_secs(10)), "its holder is gone: the turn is free");
        t.join().unwrap();
    }
}
