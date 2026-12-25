//! Move to another PC, without drawing: what each app keeps, the file that carries it, and putting it back.
//!
//! # What is saved
//!
//! [`TABLE`] has one line per app (and one for Plume Suite's shared settings): the folder under
//! `%LOCALAPPDATA%\Plume`, which files are in (`include` minus `exclude`), which are left out, the extras a person may
//! add (Plume Music's offline songs, Plume Mail's messages), and what can never move: anything Windows protects for
//! this user on this PC (DPAPI, Windows Hello). Those files are never read nor copied; the page says so per app.
//! Patterns are paths relative to the app's folder, `/` between folders, `*` and `?` inside a name, `**` for any
//! number of folders, compared without case (Windows).
//!
//! # The file (`.plumepack`), format 1, little endian
//!
//! ```text
//! header   "PLUMEPACK" | format u8 (1) | mode u8 (0: plain, 1: password) | 0 u8
//!          mode 1 only: Argon2id memory KiB u32 | passes u32 | lanes u32 | salt 16 | STREAM nonce 7
//! body     the "logical stream", as is (mode 0) or cut into 64 KiB pieces, each sealed with AES-256-GCM in the
//!          STREAM construction (aead::stream::StreamBE32: piece number and "last piece" flag in the nonce, the
//!          whole header as associated data), each piece 16 bytes longer than its plain text (mode 1)
//! logical  every file's bytes one after the other (stored, or deflate when it is smaller), then the manifest
//!          (JSON, UTF-8), then the trailer: manifest offset u64 | manifest length u64 | SHA-256 of the manifest 32 |
//!          "PLUMEEND"
//! ```
//!
//! The manifest: `{"format":1, "plume":"1.6.0", "date":"2026-12-05 14:30", "created":<unix s>, "pc":"NAME",
//! "apps":[{"key":"music", "dir":"Music", "extras":["offline"], "left":false, "dirs":["lyrics"],
//! "files":[{"path":"library.json", "size":123, "sha256":"<hex>", "offset":0, "stored":80, "method":"deflate"}]}]}`.
//! Opening checks the header, the trailer, the manifest's hash, the version (a newer Plume's file asks for an
//! update), and every path (no `..`, no absolute path, no device name, and only names the app's line allows, so a
//! file can never land outside its app's folder). Each file is checked against its size and SHA-256 as it is read.
//! A password derives the key with Argon2id (the parameters of Plume Passwords' vault) from a fresh salt.
//!
//! # Putting it back
//!
//! Everything chosen is first unpacked and checked in `%LOCALAPPDATA%\Plume\.restoring`. Only then, app by app, the
//! files that would be replaced are moved into a dated folder next to the app's (`Music (before restore
//! 2026-12-05 14-30-05)`) and the new ones moved in (renames on the same disk). A failure puts every move back. The
//! list of moves is kept in `Suite\moving\last-restore.json` for "Undo the last restore".

use crate::apps::App;
use aes_gcm::{
    Aes256Gcm, KeyInit,
    aead::{
        OsRng, Payload,
        generic_array::GenericArray,
        rand_core::RngCore,
        stream::{NewStream, StreamBE32, StreamPrimitive},
    },
};
use argon2::{Algorithm, Argon2, Params, Version};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use zeroize::Zeroizing;

// ───────────────────────── what each app keeps ─────────────────────────

/// Where an app's files are looked for.
pub enum Scope {
    /// Everything in its own folder.
    Folder,
    /// The Plume folder itself (Plume Web): its files, and only these sub-folders (the others belong to other apps).
    Root(&'static [&'static str]),
}

/// Something more a person may add to the file.
pub struct Extra {
    pub id: &'static str,
    /// English (the page translates it).
    pub label: &'static str,
    pub patterns: &'static [&'static str],
}

/// One line of [`TABLE`]. Texts are English; the page shows them through `tr`.
pub struct AppData {
    pub key: &'static str,
    pub app: Option<App>,
    /// Under `%LOCALAPPDATA%\Plume` ("": that folder itself).
    pub dir: &'static str,
    pub scope: Scope,
    pub include: &'static [&'static str],
    pub exclude: &'static [&'static str],
    /// Protected by Windows for this user on this PC: never read, never copied, reported.
    pub locked: &'static [&'static str],
    /// Locked files that only make sense with the data they sit next to: moved aside with it on a restore.
    pub tied: &'static [&'static str],
    /// A restore moves the whole folder aside (what is left would not match the new data).
    pub aside_all: bool,
    /// What is saved, in plain words.
    pub what: &'static str,
    /// What is left out ("": nothing worth saying).
    pub not: &'static str,
    /// Said when one of the locked files is there.
    pub locked_note: &'static str,
    /// Said whenever the app is saved or restored ("": nothing).
    pub always_note: &'static str,
    pub extras: &'static [Extra],
}

/// Never worth carrying, in any app: files being written, locks, logs.
const COMMON_OUT: &[&str] = &["**/*.tmp", "**/*.part", "**/*.lock", "**/*.log", "**/*.old", "**/desktop.ini", "**/Thumbs.db"];

const ALL_FILES: &[&str] = &["**"];
const NONE: &[&str] = &[];

const fn settings_only(key: &'static str, app: App, dir: &'static str, what: &'static str) -> AppData {
    AppData {
        key,
        app: Some(app),
        dir,
        scope: Scope::Folder,
        include: ALL_FILES,
        exclude: NONE,
        locked: NONE,
        tied: NONE,
        aside_all: false,
        what,
        not: "",
        locked_note: "",
        always_note: "",
        extras: &[],
    }
}

/// Apps that keep nothing worth moving (each app of [`crate::apps::ALL`] is either here or in [`TABLE`]: a test
/// checks it). Empty today: every app keeps at least its settings.
#[cfg_attr(not(test), allow(dead_code))]
pub const NOTHING: &[App] = &[];

/// What each app keeps, decided from its own code (see each app's README and its `settings.rs` / `store.rs`).
pub const TABLE: &[AppData] = &[
    AppData {
        key: "web",
        app: Some(App::Web),
        dir: "",
        // the browser's own files sit in the Plume folder itself, next to the other apps' folders
        scope: Scope::Root(&["reading", "extensions"]),
        include: &[
            "plume.json",
            "archive.json",
            "sessions.json",
            "todo.json",
            "custom.json",
            "stats.json",
            "reading.json",
            "reading/**",
            "notes.json",
            "notes.bin",
            "vault.bin",
            "extensions/**",
            "ntp-bg.*",
        ],
        exclude: NONE,
        // EBWebView: the WebView2 profile (cookies, site sign-ins and the engine's saved forms are sealed with a key
        // Windows keeps for this user, DPAPI; plus caches). hello.bin: the vault key behind this PC's Windows Hello.
        locked: &["EBWebView/**", "hello.bin"],
        tied: &["hello.bin"],
        aside_all: false,
        what: "Favourites, history, open tabs, reading list, notes, extensions, settings, and the passwords vault (still locked by its master password)",
        not: "Not the website caches, nor the daily background picture",
        locked_note: "Website sign-ins and cookies are locked by Windows to this PC: you will sign in to websites again. Windows Hello unlock must be turned on again.",
        always_note: "",
        extras: &[],
    },
    AppData {
        key: "fex",
        app: Some(App::Fex),
        dir: "FEx",
        scope: Scope::Folder,
        include: ALL_FILES,
        exclude: &["index.bin"],
        locked: NONE,
        tied: NONE,
        aside_all: false,
        what: "Pinned folders, recent places, saved servers and settings",
        not: "Not the search index (it is built again)",
        locked_note: "",
        always_note: "",
        extras: &[],
    },
    AppData {
        key: "mail",
        app: Some(App::Mail),
        dir: "Mail",
        scope: Scope::Folder,
        include: &["accounts.json", "settings.json", "unsent", "unsent/**"],
        exclude: NONE,
        locked: NONE,
        tied: NONE,
        // the account folders (a1, a2…) would not match accounts brought from elsewhere
        aside_all: true,
        what: "Your accounts (without their passwords), signatures and settings",
        not: "Not the messages kept on this PC (they come back from the mail server)",
        locked_note: "",
        // passwords and sign-in tokens live in Windows' Credential Manager, sealed for this user on this PC
        always_note: "Passwords and sign-ins are kept by Windows on the old PC: you will sign in to your mail accounts again.",
        extras: &[Extra { id: "messages", label: "Also the messages kept on this PC", patterns: &["*/**"] }],
    },
    AppData {
        key: "viewer",
        app: Some(App::Viewer),
        dir: "Viewer",
        scope: Scope::Folder,
        include: ALL_FILES,
        exclude: NONE,
        // its settings file (viewer.json) also holds the PC's own ID and its token, and the permanent password's key
        // sealed by DPAPI: it never travels, so its settings do not either (what is left is its line on the hub's
        // Today page, today.json; files made since 1.6.0 carry it, so it stays allowed)
        locked: &["viewer.json"],
        tied: NONE,
        aside_all: false,
        what: "Not its settings: they stay with this PC's Viewer ID",
        not: "",
        locked_note: "This PC's Viewer ID and permanent password stay with it: the new PC gets its own ID, and you set a permanent password again.",
        always_note: "",
        extras: &[],
    },
    AppData {
        key: "music",
        app: Some(App::Music),
        dir: "Music",
        scope: Scope::Folder,
        include: ALL_FILES,
        exclude: &["cache/**", "covers/**", "motion/**", "captions/**"],
        locked: NONE,
        tied: NONE,
        aside_all: false,
        what: "Your playlists, likes, play history, kept lyrics and settings",
        not: "Not the songs kept for offline listening, nor the covers (fetched again)",
        locked_note: "",
        always_note: "",
        extras: &[Extra { id: "offline", label: "Also the songs kept for offline listening", patterns: &["cache/**"] }],
    },
    settings_only("drop", App::Drop, "Drop", "Trusted devices, transfer history and settings"),
    AppData {
        key: "launcher",
        app: Some(App::Launcher),
        dir: "Launcher",
        scope: Scope::Folder,
        include: ALL_FILES,
        exclude: &["files.bin"],
        locked: NONE,
        tied: NONE,
        aside_all: false,
        what: "What you pick most, and settings",
        not: "Not the file index (it is built again)",
        locked_note: "",
        always_note: "",
        extras: &[],
    },
    AppData {
        key: "passwords",
        app: Some(App::Passwords),
        dir: "Passwords",
        scope: Scope::Folder,
        include: ALL_FILES,
        exclude: NONE,
        // the data key sealed by DPAPI for Windows Hello
        locked: &["hello.bin"],
        tied: &["hello.bin"],
        aside_all: false,
        what: "Your vault, copied as it is (still locked by its master password), and settings",
        not: "",
        locked_note: "Windows Hello unlock stays with this PC: turn it on again on the new one.",
        always_note: "",
        extras: &[],
    },
    AppData {
        key: "media",
        app: Some(App::Media),
        dir: "Media",
        scope: Scope::Folder,
        include: ALL_FILES,
        exclude: &["thumbs/**", "library.tsv"],
        locked: NONE,
        tied: NONE,
        aside_all: false,
        what: "Favourites, where each video stopped, and settings",
        not: "Not the thumbnails and the list of files (made again)",
        locked_note: "",
        always_note: "",
        extras: &[],
    },
    settings_only("task", App::Task, "Task", "Your settings"),
    settings_only("clean", App::Clean, "Clean", "Your settings"),
    AppData {
        key: "backup",
        app: Some(App::Backup),
        dir: "Backup",
        scope: Scope::Folder,
        include: ALL_FILES,
        exclude: &["cli/**"],
        locked: NONE,
        tied: NONE,
        aside_all: false,
        what: "Your backup plans and settings",
        not: "Not the backups themselves: they stay where they were made",
        locked_note: "",
        always_note: "",
        extras: &[],
    },
    AppData {
        key: "clipboard",
        app: Some(App::Clipboard),
        dir: "Clipboard",
        scope: Scope::Folder,
        include: ALL_FILES,
        exclude: NONE,
        // the encrypted history (the default) and its pictures are sealed by DPAPI
        locked: &["history.dat", "images/*.dat"],
        tied: &["history.dat", "images/*.dat"],
        aside_all: false,
        what: "Clipboard history that is not encrypted, pinned items and settings",
        not: "",
        locked_note: "The encrypted clipboard history is locked by Windows to this PC: it stays there.",
        always_note: "",
        extras: &[],
    },
    settings_only("pdf", App::Pdf, "PDF", "Your signature, where you stopped in each file, and settings"),
    settings_only("calendar", App::Calendar, "Calendar", "Your calendars, events, subscriptions and settings"),
    settings_only("convert", App::Convert, "Convert", "Your settings and last choices"),
    settings_only("notepad", App::Notepad, "Notepad", "Open tabs, sticky notes and settings"),
    settings_only("cut", App::Cut, "Cut", "Your settings and recent projects"),
    settings_only("create", App::Create, "Create", "Your settings and recent files"),
    AppData {
        key: "boost",
        app: Some(App::Boost),
        dir: "Boost",
        scope: Scope::Folder,
        include: &["settings.json"],
        exclude: NONE,
        locked: NONE,
        tied: NONE,
        aside_all: false,
        what: "Your settings",
        not: "Not the snapshots, the undo list nor the graphics profiles: they describe this PC only",
        locked_note: "",
        always_note: "",
        extras: &[],
    },
    AppData {
        key: "snap",
        app: Some(App::Snap),
        dir: "Snap",
        scope: Scope::Folder,
        include: &["settings.json"],
        exclude: NONE,
        locked: NONE,
        tied: NONE,
        aside_all: false,
        what: "Your settings, shortcuts included",
        not: "Not your captures: the saved ones are in your Pictures folder, the others stay on this PC",
        locked_note: "",
        always_note: "",
        extras: &[],
    },
    AppData {
        key: "replay",
        app: Some(App::Replay),
        dir: "Replay",
        scope: Scope::Folder,
        // (a favourite is known by its place in the folder of the clips: it is one again once its clip is copied there)
        include: &["settings.json", "stars.json"],
        exclude: NONE,
        locked: NONE,
        tied: NONE,
        aside_all: false,
        what: "Your settings, shortcuts included, and your favourites",
        not: "Not your clips: they are ordinary videos in your Videos folder, copy them yourself",
        locked_note: "",
        always_note: "",
        extras: &[],
    },
    AppData {
        key: "suite",
        app: None,
        dir: "Suite",
        scope: Scope::Folder,
        include: &["settings.json"],
        exclude: NONE,
        locked: NONE,
        tied: NONE,
        aside_all: false,
        what: "The language and look shared by every app",
        not: "",
        locked_note: "",
        always_note: "",
        extras: &[],
    },
];

/// Where a file of an app's folder stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    In,
    /// Only with this extra of the app's line.
    Extra(usize),
    Out,
    Locked,
}

/// `*` and `?` inside one name, without case.
fn wild(p: &[char], s: &[char]) -> bool {
    match p.first() {
        None => s.is_empty(),
        Some('*') => (0..=s.len()).any(|k| wild(&p[1..], &s[k..])),
        Some('?') => !s.is_empty() && wild(&p[1..], &s[1..]),
        Some(c) => s.first() == Some(c) && wild(&p[1..], &s[1..]),
    }
}

fn segs(p: &[&str], s: &[&str]) -> bool {
    match p.first() {
        None => s.is_empty(),
        Some(&"**") => (0..=s.len()).any(|k| segs(&p[1..], &s[k..])),
        Some(x) => !s.is_empty() && wild(&x.chars().collect::<Vec<_>>(), &s[0].chars().collect::<Vec<_>>()) && segs(&p[1..], &s[1..]),
    }
}

/// A path relative to an app's folder (`/` between folders) against a pattern.
pub fn glob(pattern: &str, rel: &str) -> bool {
    let (p, r) = (pattern.to_lowercase(), rel.to_lowercase());
    segs(&p.split('/').collect::<Vec<_>>(), &r.split('/').collect::<Vec<_>>())
}

fn any(patterns: &[&str], rel: &str) -> bool {
    patterns.iter().any(|p| glob(p, rel))
}

/// A relative path that stays inside its folder on Windows: no `..`, no root or drive, no stream (`:`), no device
/// name, no name Windows would change (ending in a dot or a space), no control character.
pub fn safe_rel(rel: &str) -> bool {
    const DEVICES: &[&str] = &["con", "prn", "aux", "nul", "conin$", "conout$"];
    if rel.is_empty() || rel.len() > 2048 || rel.contains('\\') {
        return false;
    }
    rel.split('/').all(|s| {
        let stem = s.split('.').next().unwrap_or("").trim_end().to_lowercase();
        let numbered = (stem.starts_with("com") || stem.starts_with("lpt")) && stem.len() == 4 && stem.as_bytes()[3].is_ascii_digit();
        !s.is_empty()
            && s != "."
            && s != ".."
            && !s.ends_with('.')
            && !s.ends_with(' ')
            && !s.chars().any(|c| c < ' ' || matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|'))
            && !DEVICES.contains(&stem.as_str())
            && !numbered
    })
}

/// A relative path as Windows' file system compares names: in its upper case, for every letter (É and é too, not
/// only A to Z). Two paths with the same key are the same file.
fn name_key(s: &str) -> Vec<u16> {
    use windows::Win32::{
        Foundation::LPARAM,
        Globalization::{LCMAP_UPPERCASE, LCMapStringEx, LOCALE_NAME_INVARIANT},
    };
    let src: Vec<u16> = s.encode_utf16().collect();
    if src.is_empty() || src.len() > 1 << 20 {
        return src;
    }
    // without LCMAP_LINGUISTIC_CASING: the file system's rules, one unit for one
    let mut up = vec![0u16; src.len()];
    let n = unsafe { LCMapStringEx(LOCALE_NAME_INVARIANT, LCMAP_UPPERCASE, &src, Some(&mut up), None, None, LPARAM(0)) };
    if n as usize == src.len() { up } else { src }
}

/// Turns a checked relative path into a path under `base`.
fn under(base: &Path, rel: &str) -> PathBuf {
    let mut p = base.to_path_buf();
    for s in rel.split('/') {
        p.push(s);
    }
    p
}

/// One file found in an app's folder.
#[derive(Clone, Debug)]
pub struct Found {
    pub rel: String,
    pub size: u64,
    pub class: Class,
}

/// What an app's folder holds now.
#[derive(Clone, Debug, Default)]
pub struct Scan {
    pub files: Vec<Found>,
    /// Empty folders that would be saved (Plume Notepad's `tabs` with no tab yet…).
    pub dirs: Vec<String>,
    /// One of the locked files (or folders) is there.
    pub locked: bool,
}

impl Scan {
    pub fn size(&self, class: Class) -> u64 {
        self.files.iter().filter(|f| f.class == class).map(|f| f.size).sum()
    }
    /// The files that go into the file with these extras.
    pub fn taken(&self, extras: &[bool]) -> impl Iterator<Item = &Found> {
        self.files.iter().filter(move |f| match f.class {
            Class::In => true,
            Class::Extra(k) => extras.get(k).copied().unwrap_or(false),
            _ => false,
        })
    }
    pub fn has_data(&self) -> bool {
        self.files.iter().any(|f| f.class == Class::In)
    }
}

impl AppData {
    /// The display name.
    pub fn name(&self) -> &'static str {
        self.app.map_or("Plume Suite", |a| a.name())
    }

    /// The app's folder under the Plume folder `root`.
    pub fn folder(&self, root: &Path) -> PathBuf {
        if self.dir.is_empty() { root.to_path_buf() } else { root.join(self.dir) }
    }

    pub fn class(&self, rel: &str) -> Class {
        if any(self.locked, rel) {
            return Class::Locked;
        }
        if any(self.include, rel) && !any(self.exclude, rel) && !any(COMMON_OUT, rel) {
            return Class::In;
        }
        if !any(COMMON_OUT, rel)
            && let Some(k) = self.extras.iter().position(|e| any(e.patterns, rel))
        {
            return Class::Extra(k);
        }
        Class::Out
    }

    /// The file may be written back with these extras.
    pub fn allows(&self, rel: &str, extras: &[String]) -> bool {
        match self.class(rel) {
            Class::In => true,
            Class::Extra(k) => extras.iter().any(|e| e == self.extras[k].id),
            _ => false,
        }
    }

    pub fn scan(&self, root: &Path) -> Scan {
        let mut scan = Scan::default();
        let folder = self.folder(root);
        match self.scope {
            Scope::Folder => self.walk(&folder, "", &mut scan),
            Scope::Root(subs) => {
                if let Ok(rd) = fs::read_dir(&folder) {
                    for e in rd.flatten() {
                        let Ok(ft) = e.file_type() else { continue };
                        let name = e.file_name().to_string_lossy().to_string();
                        if ft.is_file() {
                            self.found(&name, e.metadata().map(|m| m.len()).unwrap_or(0), &mut scan);
                        }
                    }
                }
                for s in subs {
                    self.walk(&folder.join(s), s, &mut scan);
                }
            }
        }
        // a locked folder is only looked at, never walked (a browser profile holds thousands of files)
        for p in self.locked {
            if let Some(d) = p.strip_suffix("/**")
                && folder.join(d).is_dir()
            {
                scan.locked = true;
            }
        }
        scan
    }

    fn found(&self, rel: &str, size: u64, scan: &mut Scan) {
        let class = self.class(rel);
        scan.locked |= class == Class::Locked;
        scan.files.push(Found { rel: rel.to_string(), size, class });
    }

    fn walk(&self, dir: &Path, rel: &str, scan: &mut Scan) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        let mut empty = true;
        for e in rd.flatten() {
            empty = false;
            let Ok(ft) = e.file_type() else { continue };
            let name = e.file_name().to_string_lossy().to_string();
            let r = if rel.is_empty() { name } else { format!("{rel}/{name}") };
            if ft.is_symlink() {
                continue; // never follow a link out of the folder
            }
            if ft.is_dir() {
                if self.locked.iter().any(|p| p.strip_suffix("/**").is_some_and(|d| d.eq_ignore_ascii_case(&r))) {
                    scan.locked = true;
                    continue;
                }
                self.walk(&e.path(), &r, scan);
            } else if ft.is_file() {
                self.found(&r, e.metadata().map(|m| m.len()).unwrap_or(0), scan);
            }
        }
        if empty && !rel.is_empty() && self.class(&format!("{rel}/x")) == Class::In {
            scan.dirs.push(rel.to_string());
        }
    }
}

/// The line of the table for this key.
pub fn entry(key: &str) -> Option<usize> {
    TABLE.iter().position(|e| e.key == key)
}

// ───────────────────────── errors ─────────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    Io(String),
    Cancelled,
    /// Not a Plume file at all.
    Foreign,
    /// A Plume file that does not read back as written.
    Damaged,
    /// Made by a newer Plume.
    Newer,
    NeedPassword,
    /// The password does not open it (or the file is damaged: the two cannot be told apart).
    WrongPassword,
    /// The disk has not enough free space for what the restore unpacks (these many bytes).
    NoRoom(u64),
    /// These apps were opened meanwhile: nothing was replaced.
    Open(Vec<App>),
}

impl From<io::Error> for Error {
    fn from(e: io::Error) -> Error {
        Error::Io(e.to_string())
    }
}

// ───────────────────────── the file ─────────────────────────

pub const EXT: &str = "plumepack";
const MAGIC: &[u8; 9] = b"PLUMEPACK";
const END: &[u8; 8] = b"PLUMEEND";
pub const FORMAT: u8 = 1;
/// The format in the manifest of a file with a part of the apps' files: a Plume from before 2.0.0, which would set the
/// whole of each app aside for it, says that a newer Plume made it.
const PART: u8 = 2;
const HEAD_PLAIN: usize = 12;
const HEAD_SEALED: usize = HEAD_PLAIN + 12 + 16 + 7;
const TRAILER: u64 = 8 + 8 + 32 + 8;
/// Plain text of one sealed piece.
const PIECE: u64 = 64 * 1024;
const TAG: u64 = 16;
/// Files up to this size are tried with deflate (in memory); bigger ones are stored as they are, read in blocks.
const DEFLATE_MAX: u64 = 8 << 20;
/// The largest manifest: about a million files (an entry is 150 to 300 bytes), far above a Plume folder with every
/// message of a large mailbox kept. A save that would need more stops, so every file written can be opened. (Files
/// made before this limit was checked on saving were refused above it on opening already.)
#[cfg(not(test))]
const MANIFEST_MAX: u64 = 256 << 20;
#[cfg(test)]
const MANIFEST_MAX: u64 = 64 << 10;
const BLOCK: usize = 1 << 20;

/// Argon2id (memory KiB, passes, lanes): Plume Passwords' setting. Tests use a light one.
#[cfg(not(test))]
pub const KDF: (u32, u32, u32) = (64 * 1024, 3, 1);
#[cfg(test)]
pub const KDF: (u32, u32, u32) = (1024, 1, 1);
/// The shortest password accepted.
pub const MIN_PASSWORD: usize = 8;

/// The most a file may ask of Argon2id (memory KiB, passes, lanes): four times what Plume writes ([`KDF`]), so
/// opening a crafted file can neither take minutes nor exhaust the memory of a small PC.
const KDF_MAX: (u32, u32, u32) = (256 * 1024, 8, 4);

fn derive(pw: &str, salt: &[u8], kdf: (u32, u32, u32)) -> Result<Zeroizing<[u8; 32]>, Error> {
    // a file asking for absurd parameters is not ours (and must not eat all the memory)
    if kdf.0 < 8 || kdf.0 > KDF_MAX.0 || kdf.1 == 0 || kdf.1 > KDF_MAX.1 || kdf.2 == 0 || kdf.2 > KDF_MAX.2 {
        return Err(Error::Damaged);
    }
    let params = Params::new(kdf.0, kdf.1, kdf.2, Some(32)).map_err(|_| Error::Damaged)?;
    let mut key = Zeroizing::new([0u8; 32]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params).hash_password_into(pw.as_bytes(), salt, key.as_mut()).map_err(|_| Error::Damaged)?;
    Ok(key)
}

fn stream(key: &[u8; 32], nonce: &[u8; 7]) -> StreamBE32<Aes256Gcm> {
    StreamBE32::from_aead(Aes256Gcm::new(GenericArray::from_slice(key)), GenericArray::from_slice(nonce))
}

/// Writes the logical stream, sealed or not, and counts where it is.
struct Out {
    f: io::BufWriter<fs::File>,
    seal: Option<(StreamBE32<Aes256Gcm>, Vec<u8>)>,
    buf: Vec<u8>,
    piece: u32,
    pos: u64,
}

impl Out {
    fn new(f: fs::File, password: Option<&str>, kdf: (u32, u32, u32)) -> Result<Out, Error> {
        let mut head = MAGIC.to_vec();
        head.extend([FORMAT, password.is_some() as u8, 0]);
        let mut seal = None;
        if let Some(pw) = password {
            let (mut salt, mut nonce) = ([0u8; 16], [0u8; 7]);
            OsRng.fill_bytes(&mut salt);
            OsRng.fill_bytes(&mut nonce);
            for v in [kdf.0, kdf.1, kdf.2] {
                head.extend(v.to_le_bytes());
            }
            head.extend(salt);
            head.extend(nonce);
            let key = derive(pw, &salt, kdf)?;
            seal = Some((stream(&key, &nonce), head.clone()));
        }
        let mut f = io::BufWriter::with_capacity(BLOCK, f);
        f.write_all(&head)?;
        Ok(Out { f, seal, buf: Vec::new(), piece: 0, pos: 0 })
    }

    fn put(&mut self, data: &[u8]) -> Result<(), Error> {
        self.pos += data.len() as u64;
        let Some((s, aad)) = &self.seal else {
            self.f.write_all(data)?;
            return Ok(());
        };
        self.buf.extend_from_slice(data);
        // a full piece is sealed only once more follows: the last one must carry the "last" flag
        let mut at = 0;
        while self.buf.len() - at > PIECE as usize {
            let ct = s.encrypt(self.piece, false, Payload { msg: &self.buf[at..at + PIECE as usize], aad }).map_err(|_| Error::Io("seal".into()))?;
            self.f.write_all(&ct)?;
            self.piece = self.piece.checked_add(1).ok_or(Error::Io("too big".into()))?;
            at += PIECE as usize;
        }
        self.buf.drain(..at);
        Ok(())
    }

    fn finish(mut self) -> Result<(), Error> {
        if let Some((s, aad)) = &self.seal {
            let ct = s.encrypt(self.piece, true, Payload { msg: &self.buf, aad }).map_err(|_| Error::Io("seal".into()))?;
            self.f.write_all(&ct)?;
        }
        let f = self.f.into_inner().map_err(|e| Error::Io(e.to_string()))?;
        f.sync_all()?;
        Ok(())
    }
}

/// Reads the logical stream at any place.
struct In {
    f: fs::File,
    head_len: u64,
    logical: u64,
    seal: Option<(StreamBE32<Aes256Gcm>, Vec<u8>, u64)>,
    cache: Option<(u64, Vec<u8>)>,
}

impl In {
    fn piece(&mut self, i: u64) -> Result<&[u8], Error> {
        if self.cache.as_ref().is_none_or(|(k, _)| *k != i) {
            let Some((s, aad, pieces)) = &self.seal else { return Err(Error::Damaged) };
            let last = i + 1 == *pieces;
            let start = self.head_len + i * (PIECE + TAG);
            let len = if last { self.logical - i * PIECE + TAG } else { PIECE + TAG };
            let mut ct = vec![0u8; len as usize];
            self.f.seek(SeekFrom::Start(start))?;
            self.f.read_exact(&mut ct)?;
            let pos = u32::try_from(i).map_err(|_| Error::Damaged)?;
            let plain = s.decrypt(pos, last, Payload { msg: &ct, aad }).map_err(|_| Error::Damaged)?;
            self.cache = Some((i, plain));
        }
        Ok(&self.cache.as_ref().map(|c| &c.1).expect("just read")[..])
    }

    fn read_at(&mut self, mut off: u64, mut buf: &mut [u8]) -> Result<(), Error> {
        if off + buf.len() as u64 > self.logical {
            return Err(Error::Damaged);
        }
        if self.seal.is_none() {
            self.f.seek(SeekFrom::Start(self.head_len + off))?;
            self.f.read_exact(buf).map_err(|_| Error::Damaged)?;
            return Ok(());
        }
        while !buf.is_empty() {
            let (i, at) = (off / PIECE, (off % PIECE) as usize);
            let p = self.piece(i)?;
            let n = (p.len() - at).min(buf.len());
            buf[..n].copy_from_slice(&p[at..at + n]);
            buf = &mut buf[n..];
            off += n as u64;
        }
        Ok(())
    }
}

/// Who made the file, and when.
#[derive(Clone, Debug, Default)]
pub struct Info {
    pub pc: String,
    pub date: String,
    pub created: u64,
    /// Not whole apps, only some of their files (the weekly copy of the settings, weekly.rs): putting it back
    /// replaces these files and leaves the rest of each app where it is.
    pub part: bool,
}

/// One app to save, and the extras chosen for it.
#[derive(Clone, Debug)]
pub struct Plan {
    pub entry: usize,
    pub extras: Vec<bool>,
}

/// What a save wrote: per app (line of the table, files, bytes, locked files left behind).
#[derive(Clone, Debug, Default)]
pub struct Saved {
    pub apps: Vec<(usize, usize, u64, bool)>,
    pub bytes: u64,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<[u8; 32]> {
    let mut out = [0u8; 32];
    if s.len() != 64 {
        return None;
    }
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(s.get(i * 2..i * 2 + 2)?, 16).ok()?;
    }
    Some(out)
}

/// The file being written next to `dest` (renamed to `dest` once complete).
pub fn part_of(dest: &Path) -> PathBuf {
    let mut name = dest.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".part");
    dest.with_file_name(name)
}

/// Writes the chosen apps of the Plume folder `root` into `dest`. `progress(done, total)` in bytes. Nothing is
/// left under `dest` unless the whole file was written.
pub fn save(
    root: &Path,
    plans: &[Plan],
    dest: &Path,
    password: Option<&str>,
    info: &Info,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<Saved, Error> {
    let part = part_of(dest);
    let r = write_pack(root, plans, &part, password, info, cancel, progress);
    match r {
        Ok(saved) => {
            fs::rename(&part, dest).inspect_err(|_| {
                let _ = fs::remove_file(&part);
            })?;
            Ok(saved)
        }
        Err(e) => {
            let _ = fs::remove_file(&part);
            Err(e)
        }
    }
}

fn write_pack(
    root: &Path,
    plans: &[Plan],
    part: &Path,
    password: Option<&str>,
    info: &Info,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<Saved, Error> {
    let scans: Vec<Scan> = plans.iter().map(|p| TABLE[p.entry].scan(root)).collect();
    let total: u64 = plans.iter().zip(&scans).map(|(p, s)| s.taken(&p.extras).map(|f| f.size).sum::<u64>()).sum();
    let mut out = Out::new(fs::File::create(part)?, password, KDF)?;
    let (mut done, mut apps, mut saved) = (0u64, Vec::new(), Saved::default());
    progress(0, total);
    for (plan, scan) in plans.iter().zip(&scans) {
        let e = &TABLE[plan.entry];
        let folder = e.folder(root);
        let mut files = Vec::new();
        let mut bytes = 0;
        for f in scan.taken(&plan.extras) {
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            // gone since the scan: not there any more. Any other failure (another program holds it) stops the save: a
            // file that silently lacks some data would be found out only on the new PC.
            let mut src = match fs::File::open(under(&folder, &f.rel)) {
                Ok(src) => src,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(err) => return Err(Error::Io(format!("{}, {}: {err}", e.name(), f.rel))),
            };
            let off = out.pos;
            let mut sha = Sha256::new();
            let (size, stored, deflate);
            if f.size <= DEFLATE_MAX {
                let mut data = Vec::with_capacity(f.size as usize);
                src.read_to_end(&mut data)?;
                sha.update(&data);
                size = data.len() as u64;
                // it may have grown since the scan: only what `Pack::open` accepts is deflated
                let z = if size <= DEFLATE_MAX { miniz_oxide::deflate::compress_to_vec(&data, 6) } else { Vec::new() };
                deflate = !z.is_empty() && z.len() + 64 < data.len();
                let body = if deflate { &z } else { &data };
                out.put(body)?;
                stored = body.len() as u64;
                done += f.size;
                progress(done.min(total), total);
            } else {
                let (mut n, mut block) = (0u64, vec![0u8; BLOCK]);
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        return Err(Error::Cancelled);
                    }
                    let k = src.read(&mut block)?;
                    if k == 0 {
                        break;
                    }
                    sha.update(&block[..k]);
                    out.put(&block[..k])?;
                    n += k as u64;
                    progress((done + n).min(total), total);
                }
                done += f.size;
                (size, stored, deflate) = (n, n, false);
            }
            bytes += size;
            files.push(json!({ "path": f.rel, "size": size, "sha256": hex(&sha.finalize()), "offset": off, "stored": stored,
                "method": if deflate { "deflate" } else { "store" } }));
        }
        let extras: Vec<&str> = e.extras.iter().zip(&plan.extras).filter(|(_, on)| **on).map(|(x, _)| x.id).collect();
        saved.apps.push((plan.entry, files.len(), bytes, scan.locked));
        saved.bytes += bytes;
        apps.push(json!({ "key": e.key, "dir": e.dir, "extras": extras, "left": scan.locked, "dirs": scan.dirs, "files": files }));
    }
    let manifest = json!({
        "format": if info.part { PART } else { FORMAT }, "plume": plume_update::SUITE_VERSION, "date": info.date, "created": info.created, "pc": info.pc,
        "part": info.part, "apps": apps,
    })
    .to_string();
    if manifest.len() as u64 > MANIFEST_MAX {
        return Err(Error::Io(format!("too many files for one Plume file ({} bytes of list)", manifest.len())));
    }
    let m_off = out.pos;
    out.put(manifest.as_bytes())?;
    let mut trailer = Vec::with_capacity(TRAILER as usize);
    trailer.extend(m_off.to_le_bytes());
    trailer.extend((manifest.len() as u64).to_le_bytes());
    trailer.extend(Sha256::digest(manifest.as_bytes()));
    trailer.extend(END);
    out.put(&trailer)?;
    if cancel.load(Ordering::Relaxed) {
        return Err(Error::Cancelled);
    }
    out.finish()?;
    Ok(saved)
}

/// One file inside a pack.
#[derive(Clone, Debug)]
pub struct PackFile {
    pub path: String,
    pub size: u64,
    pub sha: [u8; 32],
    pub off: u64,
    pub stored: u64,
    pub deflate: bool,
}

/// One app inside a pack.
#[derive(Clone, Debug)]
pub struct PackApp {
    pub entry: usize,
    pub extras: Vec<String>,
    /// Locked files were left on the old PC.
    pub left: bool,
    pub dirs: Vec<String>,
    pub files: Vec<PackFile>,
}

impl PackApp {
    pub fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

/// An opened `.plumepack`: what it holds, and what is needed to read it.
#[derive(Clone)]
pub struct Pack {
    pub path: PathBuf,
    pub plume: String,
    pub date: String,
    pub created: u64,
    pub pc: String,
    /// See [`Info::part`].
    pub part: bool,
    pub apps: Vec<PackApp>,
    pub sealed: bool,
    key: Option<Zeroizing<[u8; 32]>>,
    nonce: [u8; 7],
    head: Vec<u8>,
}

/// The header of a file: (its length, sealed, KDF, salt, nonce).
type Head = (Vec<u8>, bool, (u32, u32, u32), [u8; 16], [u8; 7]);

fn read_head(f: &mut fs::File) -> Result<Head, Error> {
    let mut h = [0u8; HEAD_SEALED];
    let n = f.read(&mut h)?;
    if n < HEAD_PLAIN || &h[..9] != MAGIC {
        return Err(Error::Foreign);
    }
    if h[9] > FORMAT {
        return Err(Error::Newer);
    }
    if h[9] == 0 || h[11] != 0 {
        return Err(Error::Damaged);
    }
    match h[10] {
        0 => Ok((h[..HEAD_PLAIN].to_vec(), false, (0, 0, 0), [0; 16], [0; 7])),
        1 if n == HEAD_SEALED => {
            let u = |i: usize| u32::from_le_bytes([h[i], h[i + 1], h[i + 2], h[i + 3]]);
            let (mut salt, mut nonce) = ([0u8; 16], [0u8; 7]);
            salt.copy_from_slice(&h[24..40]);
            nonce.copy_from_slice(&h[40..47]);
            Ok((h.to_vec(), true, (u(12), u(16), u(20)), salt, nonce))
        }
        _ => Err(Error::Damaged),
    }
}

/// The file asks for a password.
pub fn sealed(path: &Path) -> Result<bool, Error> {
    Ok(read_head(&mut fs::File::open(path)?)?.1)
}

impl Pack {
    fn reader(&self) -> Result<In, Error> {
        let mut f = fs::File::open(&self.path)?;
        let len = f.metadata()?.len();
        let head_len = self.head.len() as u64;
        let body = len.checked_sub(head_len).ok_or(Error::Damaged)?;
        f.seek(SeekFrom::Start(head_len))?;
        Ok(match &self.key {
            None => In { f, head_len, logical: body, seal: None, cache: None },
            Some(key) => {
                let pieces = body.div_ceil(PIECE + TAG);
                let last = body.checked_sub(pieces.saturating_sub(1) * (PIECE + TAG)).ok_or(Error::Damaged)?;
                if pieces == 0 || last < TAG + 1 {
                    return Err(Error::Damaged);
                }
                let logical = (pieces - 1) * PIECE + last - TAG;
                In { f, head_len, logical, seal: Some((stream(key, &self.nonce), self.head.clone(), pieces)), cache: None }
            }
        })
    }

    /// Opens a file: refuses a foreign, damaged or newer one, and checks every name it holds.
    pub fn open(path: &Path, password: Option<&str>) -> Result<Pack, Error> {
        let mut f = fs::File::open(path)?;
        let (head, sealed, kdf, salt, nonce) = read_head(&mut f)?;
        let key = match (sealed, password) {
            (false, _) => None,
            (true, None) => return Err(Error::NeedPassword),
            (true, Some(pw)) => Some(derive(pw, &salt, kdf)?),
        };
        let mut pack = Pack {
            path: path.to_path_buf(),
            plume: String::new(),
            date: String::new(),
            created: 0,
            pc: String::new(),
            part: false,
            apps: vec![],
            sealed,
            key,
            nonce,
            head,
        };
        let mut r = pack.reader()?;
        if r.logical < TRAILER {
            return Err(Error::Damaged);
        }
        let mut t = [0u8; TRAILER as usize];
        match r.read_at(r.logical - TRAILER, &mut t) {
            Ok(()) => {}
            // the last piece is the first one read: it tells a wrong password
            Err(Error::Damaged) if sealed => return Err(Error::WrongPassword),
            Err(e) => return Err(e),
        }
        let u = |i: usize| u64::from_le_bytes(t[i..i + 8].try_into().unwrap_or_default());
        let (m_off, m_len) = (u(0), u(8));
        if &t[48..] != END || m_off.checked_add(m_len).and_then(|e| e.checked_add(TRAILER)) != Some(r.logical) || m_len > MANIFEST_MAX {
            return Err(Error::Damaged);
        }
        // read block by block: what is held grows only with what was really read (and, sealed, opened)
        let mut m = Vec::new();
        let mut block = vec![0u8; (m_len as usize).min(BLOCK)];
        while (m.len() as u64) < m_len {
            let n = ((m_len - m.len() as u64) as usize).min(BLOCK);
            r.read_at(m_off + m.len() as u64, &mut block[..n])?;
            m.extend_from_slice(&block[..n]);
        }
        if Sha256::digest(&m).as_slice() != &t[16..48] {
            return Err(Error::Damaged);
        }
        let v: Value = serde_json::from_slice(&m).map_err(|_| Error::Damaged)?;
        pack.plume = v["plume"].as_str().unwrap_or("").to_string();
        pack.part = v["part"].as_bool().unwrap_or(false);
        if v["format"].as_u64().unwrap_or(0) > PART as u64 || plume_update::newer(&pack.plume, plume_update::SUITE_VERSION) {
            return Err(Error::Newer);
        }
        pack.date = v["date"].as_str().unwrap_or("").to_string();
        pack.pc = v["pc"].as_str().unwrap_or("").to_string();
        pack.created = v["created"].as_u64().unwrap_or(0);
        // the table must be exactly what `write_pack` writes: each app once, each file once, the files one after the
        // other from the start of the stream up to the manifest (no gap, no overlap). An app listed twice would be
        // swapped twice and overwrite the copies a restore keeps aside; files sharing bytes would make a small file
        // ask for any amount of disk.
        let mut next = 0u64;
        for a in v["apps"].as_array().ok_or(Error::Damaged)? {
            let entry = a["key"].as_str().and_then(entry).ok_or(Error::Damaged)?;
            if pack.apps.iter().any(|p| p.entry == entry) {
                return Err(Error::Damaged);
            }
            let e = &TABLE[entry];
            let strs =
                |k: &str| -> Vec<String> { a[k].as_array().map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() };
            let extras = strs("extras");
            let dirs = strs("dirs");
            if extras.iter().any(|x| !e.extras.iter().any(|y| y.id == x)) || dirs.iter().any(|d| !safe_rel(d) || e.class(&format!("{d}/x")) != Class::In) {
                return Err(Error::Damaged);
            }
            let (mut files, mut names) = (Vec::new(), std::collections::HashSet::new());
            for x in a["files"].as_array().ok_or(Error::Damaged)? {
                let path = x["path"].as_str().unwrap_or("").to_string();
                let (size, off, stored) = (x["size"].as_u64(), x["offset"].as_u64(), x["stored"].as_u64());
                let (Some(size), Some(off), Some(stored), Some(sha)) = (size, off, stored, x["sha256"].as_str().and_then(unhex)) else {
                    return Err(Error::Damaged);
                };
                let deflate = match x["method"].as_str() {
                    Some("deflate") => true,
                    Some("store") => false,
                    _ => return Err(Error::Damaged),
                };
                // inside the file, and only a name the app's line allows (so nothing lands outside its folder)
                if !safe_rel(&path)
                    || !e.allows(&path, &extras)
                    || off != next
                    || off.checked_add(stored).is_none_or(|end| end > m_off)
                    || (deflate && (size > DEFLATE_MAX || stored > DEFLATE_MAX))
                    || (!deflate && stored != size)
                    || !names.insert(name_key(&path))
                {
                    return Err(Error::Damaged);
                }
                next = off + stored;
                files.push(PackFile { path, size, sha, off, stored, deflate });
            }
            pack.apps.push(PackApp { entry, extras, left: a["left"].as_bool().unwrap_or(false), dirs, files });
        }
        if next != m_off {
            return Err(Error::Damaged);
        }
        Ok(pack)
    }

    /// Writes one file of the pack to `to`, checking its size and SHA-256.
    fn extract(&self, r: &mut In, f: &PackFile, to: &Path, cancel: &AtomicBool, step: &mut dyn FnMut(u64)) -> Result<(), Error> {
        if let Some(d) = to.parent() {
            fs::create_dir_all(d)?;
        }
        let mut sha = Sha256::new();
        let mut w = io::BufWriter::with_capacity(BLOCK, fs::File::create(to)?);
        if f.deflate {
            let mut z = vec![0u8; f.stored as usize];
            r.read_at(f.off, &mut z)?;
            let data = miniz_oxide::inflate::decompress_to_vec_with_limit(&z, f.size as usize).map_err(|_| Error::Damaged)?;
            if data.len() as u64 != f.size {
                return Err(Error::Damaged);
            }
            sha.update(&data);
            w.write_all(&data)?;
            step(f.size);
        } else {
            let (mut at, mut block) = (0u64, vec![0u8; BLOCK]);
            while at < f.size {
                if cancel.load(Ordering::Relaxed) {
                    return Err(Error::Cancelled);
                }
                let n = (f.size - at).min(BLOCK as u64) as usize;
                r.read_at(f.off + at, &mut block[..n])?;
                sha.update(&block[..n]);
                w.write_all(&block[..n])?;
                at += n as u64;
                step(n as u64);
            }
        }
        if sha.finalize().as_slice() != f.sha {
            return Err(Error::Damaged);
        }
        w.into_inner().map_err(|e| Error::Io(e.to_string()))?.sync_all()?;
        Ok(())
    }
}

// ───────────────────────── putting it back ─────────────────────────

/// The folder where a restore unpacks before anything is replaced.
const STAGE: &str = ".restoring";

fn record_path(root: &Path) -> PathBuf {
    root.join("Suite").join("moving").join("last-restore.json")
}

/// What the last restore changed, for "Undo the last restore".
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Record {
    pub stamp: String,
    pub apps: Vec<RecordApp>,
    /// Folders kept by earlier restores (only deleted, never put back).
    pub older: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecordApp {
    pub key: String,
    /// The folder under the Plume folder where the replaced files wait ("": nothing was replaced).
    pub aside: String,
    pub moved: Vec<String>,
    pub written: Vec<String>,
    pub dirs: Vec<String>,
    /// Folders the restore created to put the files in (relative to the Plume folder, outermost first): an undo
    /// removes those that are empty again.
    pub made: Vec<String>,
}

impl Record {
    pub fn load(root: &Path) -> Option<Record> {
        let v: Value = serde_json::from_str(&fs::read_to_string(record_path(root)).ok()?).ok()?;
        let strs = |v: &Value| -> Vec<String> { v.as_array().map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default() };
        let apps = v["apps"]
            .as_array()?
            .iter()
            .map(|a| RecordApp {
                key: a["key"].as_str().unwrap_or("").into(),
                aside: a["aside"].as_str().unwrap_or("").into(),
                moved: strs(&a["moved"]),
                written: strs(&a["written"]),
                dirs: strs(&a["dirs"]),
                made: strs(&a["made"]),
            })
            .collect();
        Some(Record { stamp: v["stamp"].as_str().unwrap_or("").into(), apps, older: strs(&v["older"]) })
    }

    fn save(&self, root: &Path) -> Result<(), Error> {
        let p = record_path(root);
        if let Some(d) = p.parent() {
            fs::create_dir_all(d)?;
        }
        let apps: Vec<Value> = self
            .apps
            .iter()
            .map(|a| json!({ "key": a.key, "aside": a.aside, "moved": a.moved, "written": a.written, "dirs": a.dirs, "made": a.made }))
            .collect();
        let tmp = p.with_extension("tmp");
        fs::write(&tmp, json!({ "stamp": self.stamp, "apps": apps, "older": self.older }).to_string())?;
        fs::rename(&tmp, &p)?;
        Ok(())
    }

    /// Every kept folder that is still there (a plain name in the Plume folder).
    pub fn kept(&self, root: &Path) -> Vec<String> {
        self.apps.iter().map(|a| a.aside.clone()).chain(self.older.iter().cloned()).filter(|a| aside_ok(a) && root.join(a).is_dir()).collect()
    }
}

/// The name of a kept folder: one plain name, nothing that climbs out.
fn aside_ok(name: &str) -> bool {
    !name.is_empty() && !name.contains('/') && safe_rel(name)
}

/// The folder that keeps an app's replaced files, next to the app's folder.
pub fn aside_name(e: &AppData, stamp: &str) -> String {
    format!("{} (before restore {stamp})", if e.dir.is_empty() { "Web" } else { e.dir })
}

/// What a restore did.
#[derive(Clone, Debug, Default)]
pub struct Restored {
    /// Lines of the table restored.
    pub apps: Vec<usize>,
    /// Kept folders made (names in the Plume folder).
    pub kept: Vec<String>,
}

/// Creates the folder `d` and those above it that are missing; each folder created is added to `made` (outermost
/// first), so that a restore that fails, or an undo, removes only folders it made.
fn make_dirs(d: &Path, made: &mut Vec<PathBuf>) -> io::Result<()> {
    let mut missing = vec![];
    let mut p = Some(d);
    while let Some(q) = p.filter(|q| !q.as_os_str().is_empty() && !q.is_dir()) {
        missing.push(q.to_path_buf());
        p = q.parent();
    }
    let r = fs::create_dir_all(d);
    made.extend(missing.into_iter().rev().filter(|q| q.is_dir()));
    r
}

/// Removes the folders of `made` that are empty, deepest first (a folder that holds anything stays).
fn remove_made(made: &[PathBuf]) {
    for d in made.iter().rev() {
        let _ = fs::remove_dir(d);
    }
}

/// `p` relative to the Plume folder, `/` between folders (None: not under it).
fn rel_to(root: &Path, p: &Path) -> Option<String> {
    let parts: Option<Vec<&str>> = p.strip_prefix(root).ok()?.components().map(|c| c.as_os_str().to_str()).collect();
    parts.filter(|v| !v.is_empty()).map(|v| v.join("/"))
}

fn move_file(from: &Path, to: &Path, journal: &mut Vec<(PathBuf, PathBuf)>, made: &mut Vec<PathBuf>) -> Result<(), Error> {
    if let Some(d) = to.parent() {
        make_dirs(d, made)?;
    }
    // never onto a file that is there (a kept copy above all): a restore only ever moves into empty places
    if fs::symlink_metadata(to).is_ok() {
        return Err(Error::Io(format!("{} already exists", to.display())));
    }
    fs::rename(from, to)?;
    journal.push((from.to_path_buf(), to.to_path_buf()));
    Ok(())
}

/// Room kept free on the disk after a restore has unpacked everything (Windows and the other programs need some).
const SPARE: u64 = 256 << 20;

/// The free space on the disk of `dir` for this user (None: unknown).
fn free_space(dir: &Path) -> Option<u64> {
    use windows::{Win32::Storage::FileSystem::GetDiskFreeSpaceExW, core::HSTRING};
    let mut free = 0u64;
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(dir), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

/// Unpacking `need` bytes leaves enough room on a disk with `free` bytes free.
fn fits(need: u64, free: Option<u64>) -> bool {
    free.is_none_or(|f| need.checked_add(SPARE).is_some_and(|n| n <= f))
}

/// Puts the apps `chosen` (places in `pack.apps`) back into the Plume folder `root`. `stamp` names the kept folders.
/// The apps must be closed. `progress(done, total)` in bytes.
#[cfg(test)]
pub fn restore(pack: &Pack, chosen: &[usize], root: &Path, stamp: &str, cancel: &AtomicBool, progress: &mut dyn FnMut(u64, u64)) -> Result<Restored, Error> {
    restore_closed(pack, chosen, root, stamp, cancel, &|| Vec::new(), progress)
}

/// [`restore`], asking `open_now` which of the apps concerned are open right before the first file is moved (after
/// the unpacking, which can take minutes): an app opened meanwhile would keep its old data in memory and write it
/// over what comes back, so nothing is replaced and its name comes back in [`Error::Open`].
pub fn restore_closed(
    pack: &Pack,
    chosen: &[usize],
    root: &Path,
    stamp: &str,
    cancel: &AtomicBool,
    open_now: &dyn Fn() -> Vec<App>,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<Restored, Error> {
    // everything is unpacked next to the apps' folders first: the disk must hold it
    let need: u64 = chosen.iter().filter_map(|&i| pack.apps.get(i)).map(|a| a.size()).sum();
    let _ = fs::create_dir_all(root);
    if !fits(need, free_space(root)) {
        return Err(Error::NoRoom(need));
    }
    let stage = root.join(STAGE);
    let _ = fs::remove_dir_all(&stage);
    let r = unpack(pack, chosen, &stage, cancel, progress).and_then(|_| {
        if cancel.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let open = open_now();
        if !open.is_empty() {
            return Err(Error::Open(open));
        }
        swap(pack, chosen, root, &stage, stamp)
    });
    let _ = fs::remove_dir_all(&stage);
    r
}

fn unpack(pack: &Pack, chosen: &[usize], stage: &Path, cancel: &AtomicBool, progress: &mut dyn FnMut(u64, u64)) -> Result<(), Error> {
    let total: u64 = chosen.iter().filter_map(|&i| pack.apps.get(i)).map(|a| a.size()).sum();
    let mut done = 0u64;
    let mut r = pack.reader()?;
    progress(0, total);
    for &i in chosen {
        let a = pack.apps.get(i).ok_or(Error::Damaged)?;
        let base = stage.join(TABLE[a.entry].key);
        fs::create_dir_all(&base)?;
        for f in &a.files {
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            pack.extract(&mut r, f, &under(&base, &f.path), cancel, &mut |n| {
                done += n;
                progress(done.min(total), total);
            })?;
        }
    }
    Ok(())
}

/// Moves what would be replaced aside, and the unpacked files in. On any failure, every move is put back, and the
/// folders made for them (kept folders, the new files' folders) go again when empty.
fn swap(pack: &Pack, chosen: &[usize], root: &Path, stage: &Path, stamp: &str) -> Result<Restored, Error> {
    let (mut journal, mut made) = (Vec::new(), Vec::new());
    let r = swap_all(pack, chosen, root, stage, stamp, &mut journal, &mut made);
    if r.is_err() {
        for (from, to) in journal.iter().rev() {
            if let Some(d) = from.parent() {
                let _ = fs::create_dir_all(d);
            }
            let _ = fs::rename(to, from);
        }
        remove_made(&made);
    }
    r
}

fn swap_all(
    pack: &Pack,
    chosen: &[usize],
    root: &Path,
    stage: &Path,
    stamp: &str,
    journal: &mut Vec<(PathBuf, PathBuf)>,
    made: &mut Vec<PathBuf>,
) -> Result<Restored, Error> {
    let mut record = Record { stamp: stamp.to_string(), ..Default::default() };
    if let Some(old) = Record::load(root) {
        record.older = old.kept(root);
    }
    let mut done = Restored::default();
    for &i in chosen {
        let a = &pack.apps[i];
        let e = &TABLE[a.entry];
        let folder = e.folder(root);
        let aside = aside_name(e, stamp);
        let scan = e.scan(root);
        let mut ra = RecordApp { key: e.key.to_string(), ..Default::default() };
        let brought: std::collections::HashSet<Vec<u16>> = a.files.iter().map(|p| name_key(&p.path)).collect();
        // what is there now and belongs to what is brought back (the whole folder for some apps)
        for f in &scan.files {
            let take = if pack.part {
                brought.contains(&name_key(&f.rel))
            } else {
                e.aside_all
                || f.class == Class::In
                // an extra only when the file brings it (offline songs stay unless new ones come)
                || matches!(f.class, Class::Extra(k) if a.extras.iter().any(|x| x == e.extras[k].id))
                || (f.class == Class::Locked && any(e.tied, &f.rel))
                || brought.contains(&name_key(&f.rel))
            };
            if take {
                move_file(&under(&folder, &f.rel), &under(&root.join(&aside), &f.rel), journal, made)?;
                ra.moved.push(f.rel.clone());
            }
        }
        // the folders those moves emptied go too (an old account's folder would look like a new one's)
        for m in &ra.moved {
            let mut p = under(&folder, m);
            while p.pop() && p.starts_with(&folder) && p != folder && fs::remove_dir(&p).is_ok() {}
        }
        let base = stage.join(e.key);
        let first = made.len();
        for f in &a.files {
            move_file(&under(&base, &f.path), &under(&folder, &f.path), journal, made)?;
            ra.written.push(f.path.clone());
        }
        for d in &a.dirs {
            let p = under(&folder, d);
            if !p.is_dir() {
                make_dirs(&p, made)?;
                ra.dirs.push(d.clone());
            }
        }
        ra.made = made[first..].iter().filter_map(|p| rel_to(root, p)).collect();
        if !ra.moved.is_empty() {
            ra.aside = aside.clone();
            done.kept.push(aside);
        }
        done.apps.push(a.entry);
        record.apps.push(ra);
    }
    record.save(root)?;
    Ok(done)
}

/// Puts back what the last restore replaced, and removes what it brought. The apps must be closed.
pub fn undo(root: &Path) -> Result<(), Error> {
    let rec = Record::load(root).ok_or(Error::Io("nothing to undo".into()))?;
    for a in &rec.apps {
        let Some(e) = entry(&a.key).map(|i| &TABLE[i]) else { continue };
        let folder = e.folder(root);
        let kept = root.join(&a.aside);
        let moved: std::collections::HashSet<Vec<u16>> = a.moved.iter().map(|m| name_key(m)).collect();
        for w in a.written.iter().filter(|w| safe_rel(w)) {
            // a file the restore replaced whose kept copy is no longer kept was already put back (an undo stopped
            // half-way and asked again) or cannot come back: what is there now is never deleted
            let replaced = moved.contains(&name_key(w));
            if replaced && !(aside_ok(&a.aside) && under(&kept, w).is_file()) {
                continue;
            }
            let _ = fs::remove_file(under(&folder, w));
        }
        for d in a.dirs.iter().filter(|d| safe_rel(d)) {
            let _ = fs::remove_dir(under(&folder, d));
        }
        if aside_ok(&a.aside) {
            for m in a.moved.iter().filter(|m| safe_rel(m)) {
                let (from, to) = (under(&kept, m), under(&folder, m));
                if !from.is_file() {
                    continue;
                }
                if let Some(d) = to.parent() {
                    fs::create_dir_all(d)?;
                }
                let _ = fs::remove_file(&to);
                fs::rename(&from, &to)?;
            }
            let _ = fs::remove_dir_all(&kept);
        }
        // the folders the restore made for what it brought, once empty again (only inside the app's own folder)
        let made: Vec<PathBuf> = a.made.iter().filter(|m| safe_rel(m)).map(|m| under(root, m)).filter(|p| p.starts_with(&folder)).collect();
        remove_made(&made);
    }
    // earlier kept folders stay (they can still be deleted from the page)
    let rest = Record { stamp: String::new(), apps: vec![], older: rec.older.clone() };
    if rest.kept(root).is_empty() {
        let _ = fs::remove_file(record_path(root));
    } else {
        rest.save(root)?;
    }
    Ok(())
}

/// Deletes every kept folder (the last restore can no longer be undone).
pub fn forget_kept(root: &Path) -> Result<(), Error> {
    if let Some(rec) = Record::load(root) {
        for k in rec.kept(root) {
            fs::remove_dir_all(root.join(k))?;
        }
    }
    let _ = fs::remove_file(record_path(root));
    Ok(())
}

/// The size of a folder (for "kept copy: 12 MB").
pub fn folder_size(p: &Path) -> u64 {
    let Ok(rd) = fs::read_dir(p) else { return 0 };
    rd.flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => folder_size(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map(|m| m.len()).unwrap_or(0),
            _ => 0,
        })
        .sum()
}

// ───────────────────────── this PC ─────────────────────────

/// The Plume folder: `%LOCALAPPDATA%\Plume`.
pub fn root() -> PathBuf {
    crate::apps::data_dir().parent().map(Path::to_path_buf).unwrap_or_default()
}

/// The Plume apps among `apps` that are open now. PLUME_SUITE_RUNNING_FILE (tests) names a file that lists the
/// keys of the apps to treat as open (missing file: none), so a test never depends on what runs on the PC.
pub fn open_apps(apps: &[App]) -> Vec<App> {
    if let Some(f) = std::env::var_os("PLUME_SUITE_RUNNING_FILE") {
        let t = fs::read_to_string(f).unwrap_or_default().to_lowercase();
        let keys: Vec<&str> = t.split(|c: char| !c.is_ascii_alphanumeric()).filter(|s| !s.is_empty()).collect();
        return apps.iter().copied().filter(|a| keys.contains(&a.key())).collect();
    }
    open_among(apps, &running_exes())
}

/// The apps of `apps` that one of these running programs is: its own program, or the one an update set aside while
/// it ran (`plume-music.old`, `plume-notepad.old2`: the app still runs its version before, with its data open).
fn open_among(apps: &[App], exes: &[String]) -> Vec<App> {
    apps.iter().copied().filter(|a| exes.iter().any(|e| e.eq_ignore_ascii_case(a.exe_name()) || crate::stale::app_of(e) == Some(*a))).collect()
}

fn running_exes() -> Vec<String> {
    use windows::Win32::{
        Foundation::CloseHandle,
        System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS},
    };
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let n = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            out.push(String::from_utf16_lossy(&e.szExeFile[..n]));
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// This PC's name.
pub fn pc_name() -> String {
    std::env::var("COMPUTERNAME").unwrap_or_default()
}

/// The local date and time now: (year, month, day, hour, minute, second).
pub fn now() -> (i64, u32, u32, u32, u32, u32) {
    let t = crate::state::local_now();
    let (days, secs) = (t.div_euclid(86_400), t.rem_euclid(86_400));
    // days since 1970-01-01 to a civil date (H. Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + (m <= 2) as i64;
    (y, m, d, (secs / 3600) as u32, (secs / 60 % 60) as u32, (secs % 60) as u32)
}

pub fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    struct Tmp(PathBuf);
    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn tmp(name: &str) -> Tmp {
        let d = std::env::temp_dir().join(format!("plume-moving-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        Tmp(d)
    }
    fn put(p: &Path, data: &[u8]) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, data).unwrap();
    }
    fn plan(key: &str) -> Plan {
        let e = entry(key).unwrap();
        Plan { entry: e, extras: vec![false; TABLE[e].extras.len()] }
    }
    fn info() -> Info {
        Info { pc: "TEST-PC".into(), date: "2026-12-05 10:00".into(), created: 1, part: false }
    }
    fn no() -> AtomicBool {
        AtomicBool::new(false)
    }

    /// A small Plume folder with invented data.
    fn fill(root: &Path) {
        put(&root.join(r"Music\library.json"), br#"{"playlists":[{"name":"Invented songs"}]}"#);
        put(&root.join(r"Music\settings.json"), b"{\"volume\":0}");
        put(&root.join(r"Music\cache\yt-abc.m4a"), &[7u8; 5000]);
        put(&root.join(r"Music\covers\00ff.img"), &[1u8; 300]);
        put(&root.join(r"Music\lyrics\0001.lrc"), "[00:01.00] an invented line, é ü 日本".as_bytes());
        put(&root.join(r"Passwords\vault.ppw"), b"PPW1 sealed bytes");
        put(&root.join(r"Passwords\hello.bin"), b"DPAPI sealed");
        put(&root.join("plume.json"), br#"{"cfg":{"lang":"fr"},"bookmarks":[]}"#);
        put(&root.join("vault.bin"), b"PLV1 sealed");
        put(&root.join(r"EBWebView\Default\Network\Cookies"), b"sqlite");
        put(&root.join(r"Notepad\settings.json"), b"{}");
        fs::create_dir_all(root.join(r"Notepad\tabs")).unwrap();
        put(&root.join(r"Suite\settings.json"), br#"{"lang":"fr"}"#);
        put(&root.join(r"Suite\updates\PlumeSetup.exe"), b"MZ");
        put(&root.join(r"Clipboard\history.dat"), b"DPAPI");
        put(&root.join(r"Clipboard\settings.json"), b"{}");
        put(&root.join(r"Mail\accounts.json"), b"[]");
        put(&root.join(r"Mail\a1\INBOX\1.eml"), b"Subject: hello");
    }

    fn all_plans() -> Vec<Plan> {
        TABLE.iter().enumerate().map(|(i, e)| Plan { entry: i, extras: vec![false; e.extras.len()] }).collect()
    }

    #[test]
    fn every_app_is_decided() {
        for app in crate::apps::ALL {
            let listed = TABLE.iter().filter(|e| e.app == Some(app)).count();
            assert_eq!(listed + NOTHING.iter().filter(|a| **a == app).count(), 1, "{}", app.key());
        }
        let mut keys: Vec<_> = TABLE.iter().map(|e| e.key).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), TABLE.len());
        for e in TABLE {
            assert!(!e.what.is_empty());
            if let Some(a) = e.app {
                assert_eq!(a.key(), e.key);
            }
            // a locked file is never taken, whatever the extras
            for l in e.locked {
                let sample = l.replace("**", "x").replace('*', "x");
                assert_eq!(e.class(&sample), Class::Locked, "{} {l}", e.key);
            }
            assert!(e.tied.iter().all(|t| e.locked.contains(t)));
            assert_eq!(e.locked.is_empty(), e.locked_note.is_empty(), "{}", e.key);
        }
        // a few decisions that matter
        let w = &TABLE[entry("web").unwrap()];
        assert_eq!(w.class("plume.json"), Class::In);
        assert_eq!(w.class("vault.bin"), Class::In);
        assert_eq!(w.class("EBWebView/Default/Network/Cookies"), Class::Locked);
        assert_eq!(w.class("hello.bin"), Class::Locked);
        assert_eq!(w.class("ntp-daily.jpg"), Class::Out);
        assert_eq!(w.class("Music/library.json"), Class::Out); // another app's folder
        let m = &TABLE[entry("music").unwrap()];
        assert_eq!(m.class("library.json"), Class::In);
        assert_eq!(m.class("cache/yt-1.m4a"), Class::Extra(0));
        assert_eq!(m.class("covers/1.img"), Class::Out);
        assert_eq!(m.class("library.json.tmp"), Class::Out);
        let mail = &TABLE[entry("mail").unwrap()];
        assert_eq!(mail.class("accounts.json"), Class::In);
        assert_eq!(mail.class("a1/INBOX/1.eml"), Class::Extra(0));
        assert!(!mail.always_note.is_empty());
        assert_eq!(TABLE[entry("passwords").unwrap()].class("vault.ppw"), Class::In);
        assert_eq!(TABLE[entry("clipboard").unwrap()].class("images/3.dat"), Class::Locked);
        assert_eq!(TABLE[entry("clipboard").unwrap()].class("images/3.png"), Class::In);
        assert_eq!(TABLE[entry("boost").unwrap()].class("Snapshots/x/snapshot.json"), Class::Out);
        // Plume Replay: its settings and its favourites, never a video or a picture of one that would be in its folder
        let replay = &TABLE[entry("replay").unwrap()];
        assert!(["settings.json", "stars.json"].iter().all(|f| replay.class(f) == Class::In));
        assert!(["clip.mp4", "thumbs/1.jpg", "library.json", "settings.json.tmp"].iter().all(|f| replay.class(f) == Class::Out));
        assert_eq!(TABLE[entry("launcher").unwrap()].class("files.bin"), Class::Out);
    }

    #[test]
    fn patterns_and_names() {
        assert!(glob("**", "a/b/c"));
        assert!(glob("cache/**", "Cache/x/y.m4a"));
        assert!(glob("*.json", "a.JSON"));
        assert!(!glob("*.json", "d/a.json"));
        assert!(glob("**/*.tmp", "a/b.tmp") && glob("**/*.tmp", "b.tmp"));
        assert!(glob("ntp-bg.*", "ntp-bg.png") && !glob("ntp-bg.*", "ntp-daily.jpg"));
        assert!(glob("images/*.da?", "images/1.dat"));
        for bad in ["", "..", "a/../b", "/a", "C:/a", "c:", "a\\b", "a//b", "CON", "con.txt", "a/nul", "LPT1.log", "com9", "a.", "a ", "a:b", "x\u{1}"] {
            assert!(!safe_rel(bad), "{bad:?}");
        }
        for good in ["a", "a/b.json", "été/日本語.txt", ".hidden", "console.txt", "com10", &"n".repeat(250)] {
            assert!(safe_rel(good), "{good:?}");
        }
    }

    #[test]
    fn round_trip_plain_and_sealed() {
        for pw in [None, Some("correct horse battery")] {
            let t = tmp(if pw.is_some() { "rt-sealed" } else { "rt-plain" });
            let (src, dst) = (t.0.join("src"), t.0.join("dst"));
            fill(&src);
            // Unicode and long names, an empty folder, a file bigger than a sealed piece and than DEFLATE_MAX
            let long = format!("{}/{}.txt", "dossier é".repeat(12), "nom très long 日本".repeat(10));
            put(&under(&src.join("Notepad"), &format!("tabs/{long}")), "une ligne inventée".as_bytes());
            let big: Vec<u8> = (0..(DEFLATE_MAX + 300_001)).map(|i| (i * 7 % 251) as u8).collect();
            put(&src.join(r"Music\lyrics\big.json"), &big);
            fs::create_dir_all(src.join(r"Calendar\events")).unwrap();
            put(&src.join(r"Calendar\settings.json"), b"{}");
            let file = t.0.join("Plume-test.plumepack");
            let mut last = (0, 0);
            let saved = save(&src, &all_plans(), &file, pw, &info(), &no(), &mut |d, t| last = (d, t)).unwrap();
            assert_eq!(last.0, last.1);
            assert!(file.is_file() && !part_of(&file).exists());
            assert_eq!(sealed(&file).unwrap(), pw.is_some());
            if pw.is_some() {
                assert_eq!(Pack::open(&file, None).err(), Some(Error::NeedPassword));
                assert_eq!(Pack::open(&file, Some("wrong password")).err(), Some(Error::WrongPassword));
            }
            let pack = Pack::open(&file, pw).unwrap();
            assert_eq!(pack.pc, "TEST-PC");
            assert_eq!(pack.plume, plume_update::SUITE_VERSION);
            let keys: Vec<&str> = pack.apps.iter().map(|a| TABLE[a.entry].key).collect();
            assert!(keys.contains(&"music") && keys.contains(&"web") && keys.contains(&"suite"));
            assert!(saved.bytes > big.len() as u64);
            // nothing that should stay out went in
            for a in &pack.apps {
                for f in &a.files {
                    assert!(!f.path.starts_with("cache/") && !f.path.starts_with("covers/") && !f.path.starts_with("EBWebView"), "{}", f.path);
                    assert!(f.path != "hello.bin" && f.path != "history.dat" && !f.path.starts_with("updates"), "{}", f.path);
                }
            }
            let pw_app = pack.apps.iter().find(|a| TABLE[a.entry].key == "passwords").unwrap();
            assert!(pw_app.left);
            let chosen: Vec<usize> = (0..pack.apps.len()).collect();
            restore(&pack, &chosen, &dst, "2026-12-05 10-00-00", &no(), &mut |_, _| {}).unwrap();
            for rel in ["Music/library.json", "Music/lyrics/0001.lrc", "plume.json", "vault.bin", "Passwords/vault.ppw", "Suite/settings.json"] {
                assert_eq!(fs::read(under(&dst, rel)).unwrap(), fs::read(under(&src, rel)).unwrap(), "{rel}");
            }
            assert_eq!(fs::read(dst.join(r"Music\lyrics\big.json")).unwrap(), big);
            assert_eq!(fs::read(under(&dst.join("Notepad"), &format!("tabs/{long}"))).unwrap(), "une ligne inventée".as_bytes());
            assert!(dst.join(r"Calendar\events").is_dir());
            assert!(!dst.join(r"Music\cache").exists() && !dst.join("EBWebView").exists() && !dst.join(r"Passwords\hello.bin").exists());
            assert!(!dst.join(STAGE).exists());
        }
    }

    #[test]
    fn extras_are_taken_only_when_chosen() {
        let t = tmp("extras");
        let src = t.0.join("src");
        fill(&src);
        let mut p = plan("music");
        p.extras[0] = true;
        let file = t.0.join("a.plumepack");
        save(&src, &[p], &file, None, &info(), &no(), &mut |_, _| {}).unwrap();
        let pack = Pack::open(&file, None).unwrap();
        assert!(pack.apps[0].files.iter().any(|f| f.path == "cache/yt-abc.m4a"));
        assert_eq!(pack.apps[0].extras, ["offline"]);
    }

    #[test]
    fn cancel_leaves_no_file() {
        let t = tmp("cancel");
        let src = t.0.join("src");
        fill(&src);
        let file = t.0.join("c.plumepack");
        let stop = AtomicBool::new(true);
        assert_eq!(save(&src, &all_plans(), &file, None, &info(), &stop, &mut |_, _| {}).err(), Some(Error::Cancelled));
        assert!(!file.exists() && !part_of(&file).exists());
        // cancelling a restore changes nothing
        save(&src, &all_plans(), &file, None, &info(), &no(), &mut |_, _| {}).unwrap();
        let pack = Pack::open(&file, None).unwrap();
        let dst = t.0.join("dst");
        put(&dst.join(r"Music\library.json"), b"mine");
        assert_eq!(restore(&pack, &[0, 1, 2], &dst, "s", &stop, &mut |_, _| {}).err(), Some(Error::Cancelled));
        assert_eq!(fs::read(dst.join(r"Music\library.json")).unwrap(), b"mine");
        assert!(!dst.join(STAGE).exists() && Record::load(&dst).is_none());
    }

    #[test]
    fn damaged_foreign_and_newer_files_are_refused() {
        let t = tmp("damaged");
        let src = t.0.join("src");
        fill(&src);
        for pw in [None, Some("a long password")] {
            let file = t.0.join("d.plumepack");
            save(&src, &all_plans(), &file, pw, &info(), &no(), &mut |_, _| {}).unwrap();
            let good = fs::read(&file).unwrap();
            // one byte changed anywhere in the body: refused on opening or on reading the file it hits
            for at in [HEAD_SEALED + 5, good.len() / 2, good.len() - 20, good.len() - 70] {
                let mut bad = good.clone();
                bad[at] ^= 0x40;
                fs::write(&file, &bad).unwrap();
                let r = Pack::open(&file, pw).and_then(|p| {
                    let all: Vec<usize> = (0..p.apps.len()).collect();
                    restore(&p, &all, &t.0.join("out"), "s", &no(), &mut |_, _| {})
                });
                assert!(matches!(r, Err(Error::Damaged) | Err(Error::WrongPassword)), "{at} {:?}", r.err());
            }
            // cut short
            fs::write(&file, &good[..good.len() - 3]).unwrap();
            assert!(Pack::open(&file, pw).is_err());
        }
        let file = t.0.join("x.plumepack");
        fs::write(&file, b"PK\x03\x04 a zip file").unwrap();
        assert_eq!(Pack::open(&file, None).err(), Some(Error::Foreign));
        fs::write(&file, b"").unwrap();
        assert_eq!(Pack::open(&file, None).err(), Some(Error::Foreign));
        // a newer format
        let mut v = MAGIC.to_vec();
        v.extend([FORMAT + 1, 0, 0]);
        fs::write(&file, &v).unwrap();
        assert_eq!(Pack::open(&file, None).err(), Some(Error::Newer));
        // a newer Plume (same format)
        assert_eq!(Pack::open(&forge(&t.0, "99.0.0", "music", "library.json"), None).err(), Some(Error::Newer));
    }

    /// A plain file written by hand with one file of `key` at `path`.
    fn forge(dir: &Path, plume: &str, key: &str, path: &str) -> PathBuf {
        let data = b"invented";
        let mut body = data.to_vec();
        let files = json!([{ "path": path, "size": data.len(), "sha256": hex(&Sha256::digest(data)), "offset": 0, "stored": data.len(), "method": "store" }]);
        let m = json!({ "format": 1, "plume": plume, "date": "", "pc": "", "apps": [{ "key": key, "dir": "", "extras": [], "dirs": [], "files": files }] })
            .to_string();
        let off = body.len() as u64;
        body.extend(m.as_bytes());
        body.extend(off.to_le_bytes());
        body.extend((m.len() as u64).to_le_bytes());
        body.extend(Sha256::digest(m.as_bytes()));
        body.extend(END);
        let mut f = MAGIC.to_vec();
        f.extend([FORMAT, 0, 0]);
        f.extend(body);
        let p = dir.join(format!("forged-{}.plumepack", path.len()));
        fs::write(&p, f).unwrap();
        p
    }

    #[test]
    fn paths_that_escape_are_refused() {
        let t = tmp("escape");
        assert!(Pack::open(&forge(&t.0, "1.0.0", "music", "library.json"), None).is_ok());
        for bad in ["../evil.txt", "a/../../evil.txt", "/abs.txt", "C:/Windows/evil.dll", "con", "x:stream", "cache/yt.m4a", "lyrics/a."] {
            assert_eq!(Pack::open(&forge(&t.0, "1.0.0", "music", bad), None).err(), Some(Error::Damaged), "{bad}");
        }
        // Plume Web's folder is the Plume folder itself: it can never write into another app's folder
        assert_eq!(Pack::open(&forge(&t.0, "1.0.0", "web", "Music/library.json"), None).err(), Some(Error::Damaged));
        assert_eq!(Pack::open(&forge(&t.0, "1.0.0", "web", "hello.bin"), None).err(), Some(Error::Damaged));
        assert_eq!(Pack::open(&forge(&t.0, "1.0.0", "nothing", "a.json"), None).err(), Some(Error::Damaged));
    }

    #[test]
    fn restore_keeps_aside_and_undo_puts_back() {
        let t = tmp("undo");
        let (src, dst) = (t.0.join("src"), t.0.join("dst"));
        fill(&src);
        let file = t.0.join("u.plumepack");
        save(&src, &[plan("music"), plan("passwords"), plan("web"), plan("mail")], &file, None, &info(), &no(), &mut |_, _| {}).unwrap();
        // the PC that receives it already has data, some of it newer
        put(&dst.join(r"Music\library.json"), b"this PC's playlists");
        put(&dst.join(r"Music\queue.json"), b"this PC's queue");
        put(&dst.join(r"Music\cache\keep.m4a"), b"cached here");
        put(&dst.join(r"Passwords\hello.bin"), b"this PC's DPAPI");
        put(&dst.join(r"EBWebView\Default\Cookies"), b"this PC's cookies");
        put(&dst.join("plume.json"), b"this PC's browser");
        put(&dst.join(r"Mail\a1\folders.json"), b"another account");
        let pack = Pack::open(&file, None).unwrap();
        let all: Vec<usize> = (0..pack.apps.len()).collect();
        let done = restore(&pack, &all, &dst, "2026-12-05 11-00-00", &no(), &mut |_, _| {}).unwrap();
        assert_eq!(done.apps.len(), 4);
        let kept = dst.join("Music (before restore 2026-12-05 11-00-00)");
        assert_eq!(fs::read(kept.join("library.json")).unwrap(), b"this PC's playlists");
        assert_eq!(fs::read(kept.join("queue.json")).unwrap(), b"this PC's queue");
        assert_eq!(fs::read(dst.join(r"Music\library.json")).unwrap(), fs::read(src.join(r"Music\library.json")).unwrap());
        assert!(!dst.join(r"Music\queue.json").exists());
        // caches stay, the browser profile stays, a Windows Hello key tied to the old vault goes aside
        assert_eq!(fs::read(dst.join(r"Music\cache\keep.m4a")).unwrap(), b"cached here");
        assert!(dst.join(r"EBWebView\Default\Cookies").is_file());
        assert!(!dst.join(r"Passwords\hello.bin").exists());
        assert!(dst.join(r"Passwords (before restore 2026-12-05 11-00-00)\hello.bin").is_file());
        assert!(dst.join(r"Web (before restore 2026-12-05 11-00-00)\plume.json").is_file());
        // Plume Mail's whole folder went aside
        assert!(!dst.join(r"Mail\a1").exists());
        let rec = Record::load(&dst).unwrap();
        assert_eq!(rec.kept(&dst).len(), 4);
        undo(&dst).unwrap();
        assert_eq!(fs::read(dst.join(r"Music\library.json")).unwrap(), b"this PC's playlists");
        assert_eq!(fs::read(dst.join(r"Music\queue.json")).unwrap(), b"this PC's queue");
        assert_eq!(fs::read(dst.join(r"Passwords\hello.bin")).unwrap(), b"this PC's DPAPI");
        assert_eq!(fs::read(dst.join("plume.json")).unwrap(), b"this PC's browser");
        assert_eq!(fs::read(dst.join(r"Mail\a1\folders.json")).unwrap(), b"another account");
        assert!(!dst.join(r"Passwords\vault.ppw").exists() && !dst.join("vault.bin").exists());
        assert!(!kept.exists() && Record::load(&dst).is_none());
        // restore twice: the first kept copy stays deletable, then everything kept is deleted
        restore(&pack, &all, &dst, "a", &no(), &mut |_, _| {}).unwrap();
        restore(&pack, &all, &dst, "b", &no(), &mut |_, _| {}).unwrap();
        let rec = Record::load(&dst).unwrap();
        assert!(rec.kept(&dst).iter().any(|k| k.ends_with("(before restore a)")));
        forget_kept(&dst).unwrap();
        assert!(Record::load(&dst).is_none());
        assert!(!fs::read_dir(&dst).unwrap().flatten().any(|e| e.file_name().to_string_lossy().contains("before restore")));
    }

    /// Rewrites the manifest of a plain file (the files' bytes stay as they are).
    fn remanifest(file: &Path, edit: impl FnOnce(&mut Value)) {
        let mut b = fs::read(file).unwrap();
        let t = b.len() - TRAILER as usize;
        let u = |i: usize| u64::from_le_bytes(b[t + i..t + i + 8].try_into().unwrap()) as usize;
        let m_off = HEAD_PLAIN + u(0);
        let mut v: Value = serde_json::from_slice(&b[m_off..t]).unwrap();
        edit(&mut v);
        let m = v.to_string();
        b.truncate(m_off);
        b.extend(m.as_bytes());
        b.extend(((m_off - HEAD_PLAIN) as u64).to_le_bytes());
        b.extend((m.len() as u64).to_le_bytes());
        b.extend(Sha256::digest(m.as_bytes()));
        b.extend(END);
        fs::write(file, b).unwrap();
    }

    fn music_pack(t: &Tmp) -> PathBuf {
        let src = t.0.join("src");
        fill(&src);
        let file = t.0.join("m.plumepack");
        save(&src, &[plan("music"), plan("notepad")], &file, None, &info(), &no(), &mut |_, _| {}).unwrap();
        assert!(Pack::open(&file, None).is_ok());
        file
    }

    #[test]
    fn a_table_other_than_the_hubs_own_is_refused() {
        let t = tmp("table");
        let good = fs::read(music_pack(&t)).unwrap();
        let file = t.0.join("m.plumepack");
        let again = |edit: &dyn Fn(&mut Value)| {
            fs::write(&file, &good).unwrap();
            remanifest(&file, |v| edit(v));
            Pack::open(&file, None).err()
        };
        // untouched, it opens
        assert_eq!(again(&|_| {}), None);
        // the same app twice (the second time with only a folder): refused
        assert_eq!(
            again(&|v| {
                let mut twice = v["apps"][0].clone();
                twice["files"] = json!([]);
                twice["dirs"] = json!(["lyrics"]);
                v["apps"].as_array_mut().unwrap().push(twice);
            }),
            Some(Error::Damaged)
        );
        // the same file twice in an app (also written differently)
        assert_eq!(
            again(&|v| {
                let mut f = v["apps"][0]["files"][0].clone();
                f["path"] = json!(f["path"].as_str().unwrap().to_uppercase());
                v["apps"][0]["files"].as_array_mut().unwrap().insert(1, f);
            }),
            Some(Error::Damaged)
        );
        // two files sharing the same bytes, or a hole, or bytes nobody owns before the list
        assert_eq!(again(&|v| v["apps"][0]["files"][1]["offset"] = json!(0)), Some(Error::Damaged));
        assert_eq!(
            again(&|v| {
                let o = v["apps"][0]["files"][1]["offset"].as_u64().unwrap();
                v["apps"][0]["files"][1]["offset"] = json!(o + 1);
            }),
            Some(Error::Damaged)
        );
        assert_eq!(
            again(&|v| {
                let last = v["apps"][1]["files"].as_array_mut().unwrap();
                last.pop();
            }),
            Some(Error::Damaged)
        );
    }

    #[test]
    fn a_restore_never_writes_over_a_kept_copy() {
        let t = tmp("kept");
        let pack = Pack::open(&music_pack(&t), None).unwrap();
        let dst = t.0.join("dst");
        put(&dst.join(r"Music\library.json"), b"this PC's playlists");
        let music = pack.apps.iter().position(|a| TABLE[a.entry].key == "music").unwrap();
        restore(&pack, &[music], &dst, "same second", &no(), &mut |_, _| {}).unwrap();
        let kept = dst.join(r"Music (before restore same second)\library.json");
        assert_eq!(fs::read(&kept).unwrap(), b"this PC's playlists");
        // a second restore that would keep its copy in the same folder stops, and puts everything back
        assert!(restore(&pack, &[music], &dst, "same second", &no(), &mut |_, _| {}).is_err());
        assert_eq!(fs::read(&kept).unwrap(), b"this PC's playlists", "the person's own data was overwritten");
        assert_eq!(fs::read(dst.join(r"Music\library.json")).unwrap(), fs::read(t.0.join(r"src\Music\library.json")).unwrap());
    }

    #[test]
    fn an_undo_stopped_half_way_can_be_run_again_without_loss() {
        let t = tmp("undo-again");
        let pack = Pack::open(&music_pack(&t), None).unwrap();
        let dst = t.0.join("dst");
        put(&dst.join(r"Music\library.json"), b"this PC's playlists");
        put(&dst.join(r"Music\queue.json"), b"this PC's queue");
        let music = pack.apps.iter().position(|a| TABLE[a.entry].key == "music").unwrap();
        restore(&pack, &[music], &dst, "s1", &no(), &mut |_, _| {}).unwrap();
        // something holds the place of queue.json: the undo puts library.json back, then stops
        put(&dst.join(r"Music\queue.json\in the way"), b"x");
        assert!(undo(&dst).is_err());
        assert_eq!(fs::read(dst.join(r"Music\library.json")).unwrap(), b"this PC's playlists");
        // the person clears the way and asks again: what was already put back must stay
        fs::remove_dir_all(dst.join(r"Music\queue.json")).unwrap();
        undo(&dst).unwrap();
        assert_eq!(fs::read(dst.join(r"Music\library.json")).ok().as_deref(), Some(&b"this PC's playlists"[..]), "the person's own data was deleted");
        assert_eq!(fs::read(dst.join(r"Music\queue.json")).unwrap(), b"this PC's queue");
        assert!(!dst.join(r"Music\settings.json").exists() && Record::load(&dst).is_none());
    }

    #[test]
    fn a_file_that_cannot_be_read_stops_the_save() {
        use std::os::windows::fs::OpenOptionsExt;
        let t = tmp("held");
        let src = t.0.join("src");
        fill(&src);
        // another program holds the file and lets nobody read it
        let held = fs::OpenOptions::new().read(true).share_mode(0).open(src.join(r"Music\library.json")).unwrap();
        let file = t.0.join("h.plumepack");
        let r = save(&src, &[plan("music")], &file, None, &info(), &no(), &mut |_, _| {});
        drop(held);
        let kept = Pack::open(&file, None).ok().map(|p| p.apps[0].files.iter().any(|f| f.path == "library.json"));
        assert!(matches!(r, Err(Error::Io(_))), "saved without library.json: {kept:?}");
        assert!(!file.exists() && !part_of(&file).exists());
        // a file that went away since the scan is simply not there
        let gone = src.join(r"Music\lyrics\gone.lrc");
        put(&gone, b"x");
        let mut once = false;
        save(&src, &[plan("music")], &file, None, &info(), &no(), &mut |_, _| {
            if !once {
                once = true;
                fs::remove_file(&gone).unwrap();
            }
        })
        .unwrap();
        assert!(Pack::open(&file, None).unwrap().apps[0].files.iter().all(|f| f.path != "lyrics/gone.lrc"));
    }

    #[test]
    fn a_file_that_grows_during_the_save_still_opens() {
        let t = tmp("grow");
        let src = t.0.join("src");
        fill(&src);
        let p = src.join(r"Music\lyrics\grows.json");
        put(&p, b"small");
        let big = vec![b'a'; (DEFLATE_MAX + 10) as usize];
        let file = t.0.join("g.plumepack");
        let mut once = false;
        // the app writes the file again, bigger, between the scan and the read
        save(&src, &[plan("music")], &file, None, &info(), &no(), &mut |_, _| {
            if !once {
                once = true;
                fs::write(&p, &big).unwrap();
            }
        })
        .unwrap();
        let pack = Pack::open(&file, None).expect("the file it just wrote opens");
        let dst = t.0.join("dst");
        restore(&pack, &[0], &dst, "s", &no(), &mut |_, _| {}).unwrap();
        assert!(fs::read(dst.join(r"Music\lyrics\grows.json")).unwrap() == big);
    }

    #[test]
    fn a_file_cannot_ask_for_absurd_work_or_space() {
        // Argon2id: at most four times what Plume itself asks
        let salt = [7u8; 16];
        for kdf in [(512 * 1024, 3, 1), (2 << 20, 64, 1), (1024, 9, 1), (1024, 1, 5), (4, 1, 1), (1024, 0, 1)] {
            assert_eq!(derive("password", &salt, kdf).err(), Some(Error::Damaged), "{kdf:?}");
        }
        assert!(derive("password", &salt, (1024, 1, 1)).is_ok());
        assert!(KDF_MAX.0 >= 64 * 1024 && KDF_MAX.1 >= 3 && KDF_MAX.2 >= 1, "Plume's own files still open");
        // the disk must hold what is unpacked, and some more
        assert!(fits(10, Some(SPARE + 10)) && !fits(11, Some(SPARE + 10)) && !fits(u64::MAX, Some(u64::MAX)) && fits(5, None));
    }

    #[test]
    fn an_app_still_running_its_old_program_is_open() {
        let running = |names: &[&str]| open_among(&[App::Music, App::Notepad, App::Web], &names.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(running(&["explorer.exe", "plume-music.exe"]), [App::Music]);
        // after an update, the app still runs the program set aside
        assert_eq!(running(&["plume-music.old"]), [App::Music]);
        assert_eq!(running(&["PLUME-NOTEPAD.OLD3", "plume.old"]), [App::Notepad, App::Web]);
        assert!(running(&["plume-suite.old", "plume-music.older", "plume-music.new"]).is_empty());
    }

    #[test]
    fn scan_reports_locked_items() {
        let t = tmp("scan");
        fill(&t.0);
        let s = TABLE[entry("web").unwrap()].scan(&t.0);
        assert!(s.locked && s.files.iter().all(|f| !f.rel.starts_with("EBWebView")));
        assert!(!s.files.iter().any(|f| f.rel.starts_with("Music")));
        let c = TABLE[entry("clipboard").unwrap()].scan(&t.0);
        assert!(c.locked && c.taken(&[]).all(|f| f.rel != "history.dat"));
        let n = TABLE[entry("notepad").unwrap()].scan(&t.0);
        assert_eq!(n.dirs, ["tabs"]);
        let m = TABLE[entry("music").unwrap()].scan(&t.0);
        assert_eq!(m.size(Class::Extra(0)), 5000);
        assert!(!m.locked && m.size(Class::Out) == 300);
    }

    #[test]
    fn a_failed_restore_leaves_no_empty_folder_behind() {
        let t = tmp("failed-folders");
        let pack = Pack::open(&music_pack(&t), None).unwrap();
        let dst = t.0.join("dst");
        put(&dst.join(r"Music\library.json"), b"this PC's playlists");
        put(&dst.join(r"Notepad\settings.json"), b"this PC's notepad");
        // a copy kept by an earlier restore sits where Plume Notepad's would go: the restore stops at Plume Notepad
        put(&dst.join(r"Notepad (before restore s)\settings.json"), b"kept earlier");
        let all: Vec<usize> = (0..pack.apps.len()).collect();
        assert!(restore(&pack, &all, &dst, "s", &no(), &mut |_, _| {}).is_err());
        assert_eq!(fs::read(dst.join(r"Music\library.json")).unwrap(), b"this PC's playlists");
        assert_eq!(fs::read(dst.join(r"Notepad\settings.json")).unwrap(), b"this PC's notepad");
        // what was there before stays, what the restore made empty goes
        assert_eq!(fs::read(dst.join(r"Notepad (before restore s)\settings.json")).unwrap(), b"kept earlier");
        let left: Vec<String> = fs::read_dir(&dst).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        assert!(!dst.join("Music (before restore s)").exists(), "empty kept folder left: {left:?}");
        let music: Vec<String> = fs::read_dir(dst.join("Music")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        assert_eq!(music, ["library.json"], "empty folders left in Plume Music's folder");
    }

    /// A save whose list of files would be larger than a manifest may be stops, and leaves no file: every file
    /// written can be opened again.
    #[test]
    fn a_save_too_large_to_open_again_is_refused() {
        let t = tmp("manifest-cap");
        let src = t.0.join("src");
        for i in 0..900 {
            put(&src.join(format!(r"Notepad\tabs\a-rather-long-name-for-a-tab-number-{i:04}.txt")), b"x");
        }
        let dest = t.0.join("big.plumepack");
        let r = save(&src, &[plan("notepad")], &dest, None, &info(), &no(), &mut |_, _| {});
        assert!(matches!(r, Err(Error::Io(ref e)) if e.contains("too many files")), "{r:?}");
        assert!(!dest.exists() && !part_of(&dest).exists());
        // a smaller one is written and opens
        let few = t.0.join("few");
        put(&few.join(r"Notepad\tabs\one.txt"), b"x");
        save(&few, &[plan("notepad")], &dest, None, &info(), &no(), &mut |_, _| {}).unwrap();
        assert_eq!(Pack::open(&dest, None).unwrap().apps[0].files.len(), 1);
    }

    /// An app opened while the file was unpacked: nothing is replaced, the app is named, and once it is closed the
    /// same restore goes through.
    #[test]
    fn an_app_opened_during_the_unpacking_stops_the_restore_before_anything_moves() {
        let t = tmp("opened-meanwhile");
        let pack = Pack::open(&music_pack(&t), None).unwrap();
        let dst = t.0.join("dst");
        put(&dst.join(r"Music\library.json"), b"this PC's playlists");
        let all: Vec<usize> = (0..pack.apps.len()).collect();
        let asked = std::cell::Cell::new(0);
        let opened = || {
            asked.set(asked.get() + 1);
            vec![App::Music]
        };
        let r = restore_closed(&pack, &all, &dst, "s", &no(), &opened, &mut |_, _| {});
        assert_eq!(r.err(), Some(Error::Open(vec![App::Music])));
        assert_eq!(asked.get(), 1);
        assert_eq!(fs::read(dst.join(r"Music\library.json")).unwrap(), b"this PC's playlists");
        assert!(!dst.join("Music (before restore s)").exists() && !dst.join(STAGE).exists() && Record::load(&dst).is_none());
        restore_closed(&pack, &all, &dst, "s", &no(), &|| Vec::new(), &mut |_, _| {}).unwrap();
        assert!(dst.join(r"Music\lyrics\0001.lrc").is_file());
    }

    #[test]
    fn an_undo_leaves_no_empty_folder_the_restore_made() {
        let t = tmp("undo-folders");
        let pack = Pack::open(&music_pack(&t), None).unwrap();
        let dst = t.0.join("dst");
        // Plume Music's folder was there (empty) before: it stays; Plume Notepad's was not
        fs::create_dir_all(dst.join("Music")).unwrap();
        let all: Vec<usize> = (0..pack.apps.len()).collect();
        restore(&pack, &all, &dst, "s", &no(), &mut |_, _| {}).unwrap();
        assert!(dst.join(r"Music\lyrics\0001.lrc").is_file() && dst.join(r"Notepad\tabs").is_dir());
        undo(&dst).unwrap();
        assert!(dst.join("Music").is_dir(), "a folder that was there before was removed");
        assert!(!dst.join(r"Music\lyrics").exists(), "empty folder left: Music\\lyrics");
        assert!(!dst.join("Notepad").exists(), "empty folder left: Notepad");
    }

    #[test]
    fn names_differing_only_by_accented_case_are_the_same_file() {
        let t = tmp("accents");
        let src = t.0.join("src");
        fill(&src);
        put(&src.join(r"Music\lyrics\été.lrc"), b"from the old PC");
        let file = t.0.join("a.plumepack");
        save(&src, &[plan("music")], &file, None, &info(), &no(), &mut |_, _| {}).unwrap();
        let pack = Pack::open(&file, None).unwrap();
        let dst = t.0.join("dst");
        // this PC has the same file, written with a capital É (Windows sees one file)
        put(&dst.join(r"Music\lyrics\Été.lrc"), b"this PC's lyrics");
        put(&dst.join(r"Music\queue.json"), b"this PC's queue");
        restore(&pack, &[0], &dst, "s1", &no(), &mut |_, _| {}).unwrap();
        assert_eq!(fs::read(dst.join(r"Music\lyrics\été.lrc")).unwrap(), b"from the old PC");
        // an undo stopped half-way (after putting Été.lrc back), then asked again: Été.lrc must stay
        put(&dst.join(r"Music\queue.json\in the way"), b"x");
        assert!(undo(&dst).is_err());
        assert_eq!(fs::read(dst.join(r"Music\lyrics\Été.lrc")).unwrap(), b"this PC's lyrics");
        fs::remove_dir_all(dst.join(r"Music\queue.json")).unwrap();
        undo(&dst).unwrap();
        assert_eq!(fs::read(dst.join(r"Music\lyrics\Été.lrc")).ok().as_deref(), Some(&b"this PC's lyrics"[..]), "the person's own data was deleted");
        // a file listing the same name twice, once with É and once with é, is refused (they are one file on Windows)
        remanifest(&file, |v| {
            let files = v["apps"][0]["files"].as_array_mut().unwrap();
            let k = files.iter().position(|f| f["path"] == "lyrics/été.lrc").unwrap();
            let mut twice = files[k].clone();
            twice["path"] = json!("lyrics/Été.lrc");
            twice["offset"] = json!(files[k]["offset"].as_u64().unwrap() + files[k]["stored"].as_u64().unwrap());
            twice["stored"] = json!(0);
            twice["size"] = json!(0);
            twice["method"] = json!("store");
            twice["sha256"] = json!(hex(&Sha256::digest(b"")));
            files.insert(k + 1, twice);
        });
        assert_eq!(Pack::open(&file, None).err(), Some(Error::Damaged));
        let same = |a: &str, b: &str| name_key(a) == name_key(b);
        assert!(same("lyrics/Été.lrc", "LYRICS/été.LRC") && !same("a/été", "a/ete") && same("Σ", "σ") && !same("a", "b"));
    }

    #[test]
    fn name_keys_follow_windows() {
        use windows::Win32::Globalization::{CSTR_EQUAL, CompareStringOrdinal};
        let os_same = |a: &[u16], b: &[u16]| unsafe { CompareStringOrdinal(a, b, true) == CSTR_EQUAL };
        // every character of the basic plane, against its lower case: equal keys exactly when Windows says one name
        for u in (0u32..=0xffff).filter(|u| !(0xd800..0xe000).contains(u)) {
            let c = char::from_u32(u).unwrap();
            let mut l = c.to_lowercase();
            let (Some(l), None) = (l.next(), l.next()) else { continue };
            let (a, b) = (c.to_string(), l.to_string());
            let (ua, ub): (Vec<u16>, Vec<u16>) = (a.encode_utf16().collect(), b.encode_utf16().collect());
            assert_eq!(name_key(&a) == name_key(&b), os_same(&ua, &ub), "U+{u:04X}");
            assert!(os_same(&ua, &name_key(&a)), "U+{u:04X}");
        }
    }

    #[test]
    fn plume_viewer_does_not_claim_its_settings_travel() {
        let t = tmp("viewer");
        // what Plume Viewer keeps: its ID, token, sealed key and settings (viewer.json), and its line for the hub's
        // Today page
        put(&t.0.join(r"Viewer\viewer.json"), br#"{"id":"123456789","token":"0123456789abcdef0123456789abcdef","pw_sealed":"00","autostart":true}"#);
        put(&t.0.join(r"Viewer\today.json"), br#"{"pid":1,"lines":[]}"#);
        let e = &TABLE[entry("viewer").unwrap()];
        let s = e.scan(&t.0);
        assert!(s.locked);
        let taken: Vec<&str> = s.taken(&[]).map(|f| f.rel.as_str()).collect();
        assert_eq!(taken, ["today.json"], "only the Today line can travel");
        assert!(e.what.starts_with("Not its settings"), "the page says Plume Viewer's settings travel: {}", e.what);
        // a file made by Plume 1.6 to 1.8.1, which carried Plume Viewer's today.json, still opens
        assert!(Pack::open(&forge(&t.0, "1.8.1", "viewer", "today.json"), None).is_ok());
    }

    #[test]
    fn dates() {
        let (y, m, d, h, mi, s) = now();
        assert!(y >= 2024 && (1..=12).contains(&m) && (1..=31).contains(&d) && h < 24 && mi < 60 && s < 60);
    }
}
