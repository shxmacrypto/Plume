//! A program that opens a file in Notepad and reads it once it is closed (git and its messages, `start /wait`) waits for
//! the process it started. In place of notepad.exe, that process hands the file over to the Plume Notepad that has the
//! window, so it stays there until the tab of that file is closed, or the window.
//!
//! The one that waits makes a semaphore and gives its name to the one that has the window (the message
//! `wait\n<name>\n<file>`, or the variable `VAR` when it starts it). That one adds one to it when it has taken the
//! request, and one more when the file is closed; if it ends without a word, the end of its process says it.

use plume_ui::Window;
use std::path::Path;
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_EVENT, WAIT_OBJECT_0},
        System::Threading::{
            CreateSemaphoreW, INFINITE, OpenProcess, OpenSemaphoreW, PROCESS_SYNCHRONIZE, ReleaseSemaphore, SEMAPHORE_MODIFY_STATE, WaitForMultipleObjects,
        },
        UI::WindowsAndMessaging::GetWindowThreadProcessId,
    },
    core::HSTRING,
};

/// The name of the semaphore, for a Plume Notepad started by one that waits.
pub const VAR: &str = "PLUME_NOTEPAD_WAIT";
const NAME: &str = r"Local\PlumeNotepadWait-";

/// How long a window has to say that it took the request (one of an older version never does).
const TAKEN: u32 = 5000;

struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// The name given by the one that started this process and waits. Taken out of the variables: a program started from here
/// later is not waited for by it.
pub fn asked() -> Option<String> {
    let name = std::env::var(VAR).ok();
    // (at the very start: no other thread reads the variables)
    unsafe { std::env::remove_var(VAR) };
    name
}

/// The side that waits.
struct Waiter {
    sem: Handle,
    name: String,
}

impl Waiter {
    fn new() -> Option<Waiter> {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let name = format!("{NAME}{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed));
        let sem = unsafe { CreateSemaphoreW(None, 0, 2, &HSTRING::from(name.as_str())) }.ok()?;
        Some(Waiter { sem: Handle(sem), name })
    }

    /// Until the file is closed or `process` ends. `taken`: how many ms the request may take to be answered.
    fn closed(&self, process: HANDLE, taken: u32) {
        for ms in [taken, INFINITE] {
            let r = unsafe { WaitForMultipleObjects(&[process, self.sem.0], false, ms) };
            if r != WAIT_EVENT(WAIT_OBJECT_0.0 + 1) {
                return;
            }
        }
    }
}

/// `program` started with this launch's own arguments. With a file, waits until it is closed. The exit code for this
/// process; None: it could not be started.
pub fn start(program: &Path, args: &str, file: bool) -> Option<i32> {
    use std::os::windows::{io::AsRawHandle, process::CommandExt};
    let waiter = if file { Waiter::new() } else { None };
    let mut c = std::process::Command::new(program);
    c.raw_arg(args);
    if let Some(w) = &waiter {
        c.env(VAR, &w.name);
    }
    let mut child = c.spawn().ok()?;
    let Some(w) = waiter else { return Some(0) };
    crate::sys::no_window(child.id());
    w.closed(HANDLE(child.as_raw_handle()), INFINITE);
    // (ended: its own answer, printed or not)
    Some(child.try_wait().ok().flatten().and_then(|s| s.code()).unwrap_or(0))
}

/// The file was just handed over to `window`: waits until it is closed there.
pub fn until_closed(window: Window, file: &str) {
    let Some(w) = Waiter::new() else { return };
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(window.hwnd, Some(&mut pid)) };
    let Ok(process) = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, pid) }).map(Handle) else { return };
    crate::sys::no_window(pid);
    if window.send_text(&format!("wait\n{}\n{file}", w.name)) {
        w.closed(process.0, TAKEN);
    }
}

/// The side that has the window: somebody waits for the file of a tab. Dropped: it is closed.
pub struct Waited {
    pub tab: u64,
    sem: Handle,
}

impl Waited {
    /// Takes the request of the one that made the semaphore `name`.
    pub fn new(name: &str, tab: u64) -> Option<Waited> {
        // (only a name made here)
        let own = name.strip_prefix(NAME).is_some_and(|n| n.len() < 30 && n.bytes().all(|b| b.is_ascii_digit() || b == b'-'));
        if !own {
            return None;
        }
        let sem = Handle(unsafe { OpenSemaphoreW(SEMAPHORE_MODIFY_STATE, false, &HSTRING::from(name)) }.ok()?);
        let w = Waited { tab, sem };
        w.add();
        Some(w)
    }

    fn add(&self) {
        unsafe {
            let _ = ReleaseSemaphore(self.sem.0, 1, None);
        }
    }
}

impl Drop for Waited {
    fn drop(&mut self) {
        self.add();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// It waits while the file is open, whatever the time; it does not when nobody takes the request.
    #[test]
    fn waits_until_the_file_is_closed() {
        // (this process, that does not end; a real handle: several cannot be waited for with the one Windows gives for free)
        let me = Handle(unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, std::process::id()) }.unwrap());
        let w = Waiter::new().unwrap();
        let name = w.name.clone();
        let window = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            let open = Waited::new(&name, 1).expect("taken");
            std::thread::sleep(Duration::from_millis(400));
            drop(open);
        });
        let start = Instant::now();
        w.closed(me.0, 300);
        assert!(start.elapsed() >= Duration::from_millis(450), "{:?}", start.elapsed());
        window.join().unwrap();
        // closed before the first look (a file that could not be opened): not waited for
        let w = Waiter::new().unwrap();
        drop(Waited::new(&w.name, 0));
        let start = Instant::now();
        w.closed(me.0, 5000);
        // an older Plume Notepad: no answer
        let w = Waiter::new().unwrap();
        w.closed(me.0, 100);
        assert!(start.elapsed() < Duration::from_secs(3), "{:?}", start.elapsed());
        assert!(Waited::new("something else", 0).is_none() && Waited::new(r"Local\PlumeNotepadWait-1-999999", 0).is_none());
    }

    /// The process that had the window ends: nothing is left to wait for.
    #[test]
    fn the_end_of_the_window_is_the_end() {
        use std::os::windows::{io::AsRawHandle, process::CommandExt};
        let mut child = std::process::Command::new("cmd.exe").args(["/c", "exit 0"]).creation_flags(0x0800_0000).spawn().unwrap();
        let w = Waiter::new().unwrap();
        let open = Waited::new(&w.name, 1);
        w.closed(HANDLE(child.as_raw_handle()), 5000);
        drop(open);
        child.wait().unwrap();
    }
}
