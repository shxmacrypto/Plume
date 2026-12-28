//! Plume Drop's settings and history, in %LOCALAPPDATA%\Plume\Drop (PLUME_DROP_DIR in tests).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("PLUME_DROP_DIR") {
        return PathBuf::from(d);
    }
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Plume").join("Drop")
}

/// Windows' Downloads folder (moved or not).
pub fn downloads() -> PathBuf {
    use windows::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
    };
    unsafe {
        if let Ok(p) = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None) {
            let path = PathBuf::from(String::from_utf16_lossy(p.as_wide()));
            CoTaskMemFree(Some(p.0 as _));
            return path;
        }
    }
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Downloads")
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// Where received files go.
    pub folder: PathBuf,
    /// Received text goes to the clipboard.
    pub copy_text: bool,
    /// Received links open in the browser.
    pub open_links: bool,
    /// "system", or the code of a language of Plume ("en", "fr", "de"…; see `plume_ui::lang::ALL`).
    pub lang: String,
    /// The code in the QR code. It stays the same between launches, so a phone that scanned it once can come back;
    /// "New code" changes it.
    pub token: String,
    pub port: u16,
    /// The file could not be read: it is left as it is, and nothing is saved this time.
    #[serde(skip)]
    pub hold: bool,
}

pub const PORT: u16 = 53917;

impl Default for Settings {
    fn default() -> Self {
        Settings {
            folder: downloads().join("Plume Drop"),
            copy_text: true,
            open_links: false,
            lang: "system".into(),
            token: String::new(),
            port: PORT,
            hold: false,
        }
    }
}

/// Writes through a temporary file: a crash never leaves half a file.
pub fn write_json<T: Serialize>(path: &Path, v: &T) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("tmp");
    // on the disk before it takes the file's place: after a power cut, the old file or the whole new one
    if let Ok(b) = serde_json::to_vec_pretty(v)
        && std::fs::File::create(&tmp).and_then(|mut f| std::io::Write::write_all(&mut f, &b).and_then(|_| f.sync_all())).is_ok()
    {
        let _ = std::fs::rename(&tmp, path);
    }
}

/// What a file holds, and whether it must be left alone from now on. No file yet: the default. A file that cannot be
/// understood is moved aside (`settings.json.bad`, `.bad2`…) before the default takes its place. One that another program
/// holds is asked again for about a second; if it can be neither read nor moved: the default for this time, and `true`,
/// so that nothing is written over it.
pub fn load_json<T: for<'a> Deserialize<'a> + Default>(path: &Path) -> (T, bool) {
    let mut tries = 0;
    let read = loop {
        match std::fs::read(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound && tries < 10 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            r => break r,
        }
    };
    match read {
        Ok(b) => match serde_json::from_slice(&b) {
            Ok(v) => (v, false),
            Err(_) => (T::default(), !set_aside(path)),
        },
        Err(e) => (T::default(), e.kind() != std::io::ErrorKind::NotFound),
    }
}

/// Moves a file that cannot be understood out of the way. False if it could not be.
fn set_aside(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let free = (1..100).map(|n| path.with_file_name(if n == 1 { format!("{name}.bad") } else { format!("{name}.bad{n}") })).find(|p| !p.exists());
    free.is_some_and(|to| std::fs::rename(path, to).is_ok())
}

impl Settings {
    fn file() -> PathBuf {
        data_dir().join("settings.json")
    }
    pub fn load() -> Settings {
        Self::load_from(&Self::file())
    }
    fn load_from(file: &Path) -> Settings {
        let (mut s, hold): (Settings, bool) = load_json(file);
        s.hold = hold;
        // (a file that could not be read keeps its code: the one made here is for this time only)
        if s.token.len() < 16 {
            s.token = crate::util::new_token();
            s.save_to(file);
        }
        if s.port == 0 {
            s.port = PORT;
        }
        s
    }
    pub fn save(&self) {
        self.save_to(&Self::file());
    }
    fn save_to(&self, file: &Path) {
        if !self.hold {
            write_json(file, self);
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Dir {
    /// From a phone to this PC.
    In,
    /// From this PC to the phones.
    Out,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Kind {
    File,
    Text,
    Link,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum State {
    Running,
    Done,
    Failed,
    /// Offered to the phones (sent items, while Plume Drop runs).
    Shared,
}

/// One line of the history.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    pub id: u64,
    pub dir: Dir,
    pub kind: Kind,
    /// File name, or the text itself.
    pub name: String,
    pub path: Option<PathBuf>,
    pub size: u64,
    #[serde(skip)]
    pub done: u64,
    pub state: State,
    /// The phone it came from, or the last one that saved it.
    pub device: String,
    pub at: u64,
    /// Sent items: how many times a phone saved it.
    #[serde(default)]
    pub saves: u32,
}

pub const HISTORY_MAX: usize = 300;

pub fn history_file() -> PathBuf {
    data_dir().join("history.json")
}

/// The numbers of the lines read from the file start here: without this, an old line and a new one could have the same
/// number, and a click on the old one would act on the new one. The server counts from the clock in milliseconds, which
/// is past 2^40 + HISTORY_MAX since 2004.
pub const OLD_IDS: u64 = 1 << 40;

/// The history, and whether its file must be left alone (see `load_json`).
pub fn load_history() -> (Vec<Entry>, bool) {
    let (mut h, hold): (Vec<Entry>, bool) = load_json(&history_file());
    settle(&mut h);
    (h, hold)
}

fn settle(h: &mut [Entry]) {
    for (k, e) in h.iter_mut().enumerate() {
        e.id = OLD_IDS + k as u64;
        match e.state {
            // the app stopped during the transfer
            State::Running => e.state = State::Failed,
            // offers end with the app
            State::Shared => e.state = State::Done,
            _ => {}
        }
    }
}

pub fn save_history(h: &[Entry]) {
    let keep: Vec<&Entry> = h.iter().filter(|e| e.state != State::Running).take(HISTORY_MAX).collect();
    write_json(&history_file(), &keep);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_fill_missing_fields() {
        let s: Settings = serde_json::from_str(r#"{"copy_text":false}"#).unwrap();
        assert!(!s.copy_text);
        assert_eq!(s.port, PORT);
        assert!(s.folder.ends_with("Plume Drop"));
    }

    /// Written whole to the disk before it replaces the file (read from the code: a flush cannot be watched).
    #[test]
    fn a_saved_file_reaches_the_disk_before_it_takes_its_place() {
        let src = include_str!("settings.rs");
        let body = &src[src.find("pub fn write_json").unwrap()..];
        let body = &body[..body.find("\n}").unwrap()];
        assert!(body.find(".sync_all()").expect("sync_all") < body.find("rename(").unwrap());
        assert!(!body.contains("fs::write("));
        let dir = std::env::temp_dir().join(format!("plume-drop-json-{}", crate::util::random_text(8)));
        write_json(&dir.join("a.json"), &vec![1, 2]);
        assert_eq!(load_json::<Vec<i32>>(&dir.join("a.json")), (vec![1, 2], false));
        assert!(!dir.join("a.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn folder(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("plume-drop-{tag}-{}", crate::util::random_text(8)));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// The file is held by another program (a backup, an antivirus) when Plume Drop starts: its code is the one the phones
    /// know, and it is still there afterwards.
    #[test]
    fn a_file_that_cannot_be_read_now_is_not_replaced() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = folder("held");
        let file = dir.join("settings.json");
        let old = Settings { token: "CodeOfThePhones1234567".into(), copy_text: false, ..Settings::default() };
        write_json(&file, &old);
        let before = std::fs::read(&file).unwrap();
        // (it can be written over, as with a program that shares all but reading)
        let held = std::fs::File::options().read(true).share_mode(6).open(&file).unwrap();
        let mut s = Settings::load_from(&file);
        assert!(s.hold && s.token.len() >= 16 && s.token != old.token, "{s:?}");
        s.open_links = true;
        s.save_to(&file);
        drop(held);
        assert_eq!(std::fs::read(&file).unwrap(), before);
        assert_eq!(Settings::load_from(&file), old);
        // held for a moment only: waited for
        let held = std::fs::File::options().read(true).share_mode(0).open(&file).unwrap();
        let wait = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(held);
        });
        assert_eq!(Settings::load_from(&file), old);
        wait.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_file_is_moved_aside_and_a_first_start_is_as_before() {
        let dir = folder("bad");
        let file = dir.join("settings.json");
        // no file: a code is made and kept
        let first = Settings::load_from(&file);
        assert!(!first.hold && first.token.len() == 22);
        assert_eq!(Settings::load_from(&file), first);
        // from before the code: one is made, the rest stays
        std::fs::write(&file, br#"{"copy_text":false}"#).unwrap();
        let s = Settings::load_from(&file);
        assert!(!s.copy_text && s.token.len() == 22);
        assert_eq!(Settings::load_from(&file).token, s.token);
        // damaged, twice: each is found again
        for (bad, text) in [("settings.json.bad", "{\"token\":\"Cod"), ("settings.json.bad2", "")] {
            std::fs::write(&file, text).unwrap();
            let s = Settings::load_from(&file);
            assert!(!s.hold && s.token.len() == 22);
            assert_eq!(std::fs::read(dir.join(bad)).unwrap(), text.as_bytes());
            assert_eq!(Settings::load_from(&file).token, s.token);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_round_trip() {
        let e = Entry {
            id: 7,
            dir: Dir::In,
            kind: Kind::File,
            name: "a.jpg".into(),
            path: Some("C:\\x\\a.jpg".into()),
            size: 10,
            done: 10,
            state: State::Shared,
            device: "Pixel".into(),
            at: 1,
            saves: 2,
        };
        let text = serde_json::to_string(&vec![e.clone()]).unwrap();
        let back: Vec<Entry> = serde_json::from_str(&text).unwrap();
        assert_eq!(back[0].name, "a.jpg");
        assert_eq!(back[0].done, 0);
        assert_eq!(back[0].saves, 2);
        // read again at the next launch: the offer is over, and no line keeps a number the server will give again
        let mut old = vec![e.clone(), Entry { state: State::Running, ..e }];
        settle(&mut old);
        assert_eq!((old[0].state, old[1].state), (State::Done, State::Failed));
        assert!(old[0].id != old[1].id && old.iter().all(|e| e.id >= OLD_IDS));
    }
}
