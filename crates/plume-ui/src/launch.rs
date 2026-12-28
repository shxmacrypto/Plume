//! One window for everything that is opened: several starts of a program at the same moment (two quick clicks on its icon,
//! a click while Windows starts it at sign-in, several files opened together from Explorer) end with one copy, which has
//! received what the others were asked.

use super::window::{Handed, find, folder_key};
use std::{
    ffi::OsString,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, ERROR_ACCESS_DENIED, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0},
        System::Threading::{CreateMutexExW, ReleaseMutex, SYNCHRONIZATION_SYNCHRONIZE, WaitForSingleObject},
    },
    core::HSTRING,
};

/// What becomes of this start of the program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[must_use]
pub enum Start {
    /// No other copy: this one opens its window, and marks it ([`super::Window::mark`]).
    Open,
    /// The copy that is open has it: this one has nothing left to do and ends.
    Given,
    /// A copy is open and does not take the text: it is stuck, or it runs as administrator and this one does not. An app
    /// that keeps its data in memory ends here (two copies would write over each other's); another one may open.
    Silent,
}

/// How long a start waits for the window of another copy that is starting, or for the end of one that is closing.
const PATIENCE: Duration = Duration::from_secs(10);

/// To call in `main` before anything is read or opened, after the switches that need no window: is there another copy,
/// open, starting or closing? `id` is the mark of the window; `text`, what that copy receives (`Event::Opened`), `None`
/// when this start only wanted the program to be running (`--background`).
///
/// The place is kept until the end of the program, by the thread that calls this: the main one.
pub fn start(id: &str, text: Option<&str>) -> Start {
    start_within(id, text, PATIENCE)
}

fn start_within(id: &str, text: Option<&str>, patience: Duration) -> Start {
    let mut turn = Turn::new(id);
    let end = Instant::now() + patience;
    let mut mine = turn.take(0);
    loop {
        // (looked for even when the place was free: a copy from before the update, or one that did not ask for it)
        let there = find(id);
        let handed = match (there, text) {
            (None, _) if mine => return turn.keep(),
            (None, _) => Handed::NotNow,
            (Some(_), None) => Handed::Taken,
            (Some(w), Some(text)) => w.hand(text),
        };
        match handed {
            Handed::Taken => return Start::Given,
            Handed::Refused => return Start::Silent,
            Handed::NotNow if Instant::now() < end => {}
            Handed::NotNow if there.is_some() => return Start::Silent,
            // (nobody after all this time: as if there were no other copy)
            Handed::NotNow => return turn.keep(),
        }
        // that copy is opening, or closing: the place is free once it has ended
        if mine {
            std::thread::sleep(Duration::from_millis(50));
        } else {
            mine = turn.take(50);
        }
    }
}

/// The place of the copy that has the window: a mutex of the session, one per app, folder of programs and account.
struct Turn {
    name: HSTRING,
    lock: Option<HANDLE>,
    mine: bool,
}

impl Turn {
    fn new(id: &str) -> Turn {
        let folder = std::env::current_exe().ok().and_then(|p| folder_key(&p)).unwrap_or_default();
        // (a program started with another account's rights has its own data, and cannot be handed anything)
        let who = std::env::var_os("USERNAME").unwrap_or_default().to_string_lossy().to_lowercase();
        // FNV-1a: the same number whatever the version of the program
        let hash = format!("{folder}|{who}").bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
        Turn { name: format!("Local\\{id}Starting-{hash:016x}").into(), lock: None, mine: false }
    }

    /// Takes the place, if it is free within `ms`.
    fn take(&mut self, ms: u32) -> bool {
        if self.lock.is_none() {
            match unsafe { CreateMutexExW(None, &self.name, 0, SYNCHRONIZATION_SYNCHRONIZE.0) } {
                Ok(lock) => self.lock = Some(lock),
                // held by a copy that runs as administrator: asked again until it ends
                Err(e) if e.code() == ERROR_ACCESS_DENIED.to_hresult() => {
                    std::thread::sleep(Duration::from_millis(ms as u64));
                    return false;
                }
                Err(_) => return true,
            }
        }
        // (abandoned: the copy that had it has ended without giving it back, as all do)
        self.mine = self.lock.is_some_and(|lock| matches!(unsafe { WaitForSingleObject(lock, ms) }, WAIT_OBJECT_0 | WAIT_ABANDONED));
        self.mine
    }

    /// This copy opens: the place stays taken until the end of the program, when Windows gives it back.
    fn keep(self) -> Start {
        std::mem::forget(self);
        Start::Open
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        if let Some(lock) = self.lock.take() {
            unsafe {
                if self.mine {
                    let _ = ReleaseMutex(lock);
                }
                let _ = CloseHandle(lock);
            }
        }
    }
}

/// What the program was started with, its own name left out. A name that is not proper Unicode, which Windows allows for
/// a file, has U+FFFD in place of what cannot be read: `std::env::args` ends the program there.
pub fn args() -> Vec<String> {
    readable(std::env::args_os().skip(1))
}

fn readable(args: impl Iterator<Item = OsString>) -> Vec<String> {
    args.map(|a| a.to_string_lossy().into_owned()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window::{self, Event, Window};
    use std::{
        cell::{Cell, RefCell},
        os::windows::ffi::OsStringExt,
        path::{Path, PathBuf},
        process::{Child, Command},
        rc::Rc,
    };

    /// One start of a program in a process of its own: this same test program, asked for the test `one_start` alone.
    /// `how`: what the program does (below). It writes what became of it, and the texts it received, in the file `out`.
    fn begin(mark: &str, how: &str, text: &str, out: &Path) -> Child {
        use std::os::windows::process::CommandExt;
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "launch::tests::one_start", "--test-threads=1"])
            .env("PLUME_TEST_START", format!("{mark}|{how}|{text}|{}", out.display()))
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(0x0800_0000)
            .spawn()
            .unwrap()
    }

    #[test]
    fn one_start() {
        let Ok(asked) = std::env::var("PLUME_TEST_START") else { return };
        let [mark, how, text, out] = asked.splitn(4, '|').collect::<Vec<_>>()[..] else { return };
        let note = |line: &str| std::fs::write(out, line).unwrap();
        let began = start(mark, (how != "background").then_some(text));
        if began != Start::Open {
            return note(&format!("{began:?}"));
        }
        note("Open");
        // (its data, its first image)
        std::thread::sleep(Duration::from_millis(400));
        let got = Rc::new(RefCell::new(vec!["Open".to_string()]));
        let (g, o) = (got.clone(), out.to_string());
        let closing = Rc::new(Cell::new(false));
        let c = closing.clone();
        let hwnd = window::tests::unseen(move |ev, _| match ev {
            Event::Opened(text) => {
                g.borrow_mut().push(text.clone());
                std::fs::write(&o, g.borrow().join(",")).unwrap();
            }
            Event::Close => c.set(true),
            _ => {}
        });
        let win = Window { hwnd };
        win.mark(mark);
        if how == "closes" {
            // (it is asked to close, and finishes something before it ends)
            win.close();
            window::tests::pump(200, || closing.get());
            std::thread::sleep(Duration::from_millis(900));
            return note("Finished");
        }
        // (ended by the test)
        window::tests::pump(30_000, || false);
    }

    struct Folder(PathBuf, Vec<Child>);
    impl Folder {
        fn new(name: &str) -> (Folder, String) {
            let dir = std::env::temp_dir().join(format!("plume-ui-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            (Folder(dir, vec![]), format!("PlumeTest{name}{}", std::process::id()))
        }
        fn begin(&mut self, mark: &str, how: &str, text: &str) {
            let out = self.0.join(format!("{text}.txt"));
            self.1.push(begin(mark, how, text, &out));
        }
        fn said(&self, text: &str) -> String {
            std::fs::read_to_string(self.0.join(format!("{text}.txt"))).unwrap_or_default()
        }
        /// Waits until `right`, for at most twelve seconds.
        fn wait(&self, right: impl Fn(&Folder) -> bool) {
            let end = Instant::now() + Duration::from_secs(12);
            while !right(self) && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            for c in &mut self.1 {
                let _ = c.kill();
                let _ = c.wait();
            }
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Five files opened together from Explorer, five starts: one window, with the four other files. A start that only
    /// wanted the program to be running hands nothing.
    #[test]
    fn starts_at_the_same_moment_make_one_window() {
        let (mut f, mark) = Folder::new("Together");
        let texts = ["a", "b", "c", "d", "e"];
        for t in texts {
            f.begin(&mark, "stays", t);
        }
        f.begin(&mark, "background", "none");
        let of = |f: &Folder, what: &str| texts.into_iter().filter(|t| f.said(t).split(',').next() == Some(what)).collect::<Vec<_>>();
        // (until each has said what became of it)
        f.wait(|f| texts.iter().all(|t| !f.said(t).is_empty()) && !f.said("none").is_empty() && of(f, "Open").len() + of(f, "Given").len() == texts.len());
        let (open, given) = (of(&f, "Open"), of(&f, "Given"));
        // (the start without a text may have been the first)
        let all = if f.said("none").starts_with("Open") { f.said("none") } else { open.first().map(|t| f.said(t)).unwrap_or_default() };
        assert_eq!(open.len() + usize::from(f.said("none").starts_with("Open")), 1, "one window: {open:?}, {given:?}, {}", f.said("none"));
        let mut had: Vec<&str> = all.split(',').skip(1).collect();
        had.sort();
        assert_eq!(had, given, "it received what the others were asked, once each");
    }

    /// The person closes the app and opens it again at once: the second start waits for the first to be gone, and opens.
    #[test]
    fn a_start_waits_for_the_copy_that_is_closing() {
        let (mut f, mark) = Folder::new("Closing");
        f.begin(&mark, "closes", "first");
        f.wait(|f| f.said("first") == "Open");
        let at = Instant::now();
        f.begin(&mark, "stays", "second");
        f.wait(|f| !f.said("second").is_empty());
        let waited = at.elapsed();
        assert_eq!((f.said("first").as_str(), f.said("second").as_str()), ("Finished", "Open"));
        assert!(waited < Duration::from_secs(8), "{waited:?}");
    }

    /// A window that refuses what it is handed (its app is closing), then takes it; one that never does.
    #[test]
    fn a_window_that_refuses_is_asked_again() {
        for (refusals, wanted) in [(2, Start::Given), (usize::MAX, Start::Silent)] {
            let mark = format!("PlumeTestRefuses{}-{}", std::process::id(), refusals.min(9));
            let m = mark.clone();
            let (ready, wait) = std::sync::mpsc::channel();
            let there = std::thread::spawn(move || {
                let hwnd = window::tests::unseen(|_, _| {});
                let (win, left) = (Window { hwnd }, Cell::new(refusals));
                win.set_hook(Some(Rc::new(move |msg, _, _| {
                    use windows::Win32::{Foundation::LRESULT, UI::WindowsAndMessaging::WM_COPYDATA};
                    (msg == WM_COPYDATA && left.get() > 0).then(|| {
                        left.set(left.get() - 1);
                        LRESULT(0)
                    })
                })));
                win.mark(&m);
                ready.send(()).unwrap();
                window::tests::pump(3_000, || window::tests::gone(hwnd));
            });
            wait.recv().unwrap();
            let began = start_within(&mark, Some("hello"), Duration::from_millis(600));
            if let Some(w) = find(&mark) {
                w.close();
            }
            there.join().unwrap();
            assert_eq!(began, wanted);
        }
    }

    /// Nobody: the place is free at once, and taken for whoever comes next.
    #[test]
    fn a_start_alone_opens_at_once() {
        let mark = format!("PlumeTestAlone{}", std::process::id());
        let at = Instant::now();
        assert_eq!(start(&mark, Some("x")), Start::Open);
        assert!(at.elapsed() < Duration::from_secs(1), "{:?}", at.elapsed());
        let m = mark.clone();
        assert!(!std::thread::spawn(move || Turn::new(&m).take(0)).join().unwrap(), "the place is taken");
        // another app has its own
        assert!(Turn::new(&format!("{mark}Other")).take(0));
    }

    /// A file whose name holds half of a pair of UTF-16 units, which NTFS allows.
    #[test]
    fn a_name_that_is_not_unicode_can_be_read() {
        let odd = OsString::from_wide(&[0x61, 0xD800, 0x62]);
        assert_eq!(readable([odd, "--background".into(), "é.txt".into()].into_iter()), ["a\u{FFFD}b", "--background", "é.txt"]);
    }
}
