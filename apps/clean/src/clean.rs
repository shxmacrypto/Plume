//! Cleanup suggestions and the cleanup itself.
//!
//! Each suggestion says what it is in plain words, how much space it holds, and is never ticked by default. Files go
//! to the Recycle Bin (IFileOperation with FOF_ALLOWUNDO) unless the user turned that off; what the Recycle Bin cannot
//! take (too big for it, a drive without one) Windows deletes for good, and the confirmation says so. Places that belong to
//! Windows need administrator rights: the app says so and offers to restart elevated, it never asks silently.
//!
//! Sandbox: with PLUME_CLEAN_SANDBOX=<folder>, every place below lives inside that folder, the real Recycle Bin is
//! neither filled nor emptied (removals there are permanent), and nothing outside the folder can be removed.

use crate::scan::{self, Tree};
use fex_core::listing::{ATTR_OFFLINE, ATTR_RECALL_ON_DATA_ACCESS};
use std::{
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Browser {
    Edge,
    Chrome,
    Firefox,
    PlumeWeb,
}

impl Browser {
    pub fn name(self) -> &'static str {
        match self {
            Browser::Edge => "Microsoft Edge",
            Browser::Chrome => "Google Chrome",
            Browser::Firefox => "Firefox",
            Browser::PlumeWeb => "Plume Web",
        }
    }
    pub fn exe(self) -> &'static str {
        match self {
            Browser::Edge => "msedge.exe",
            Browser::Chrome => "chrome.exe",
            Browser::Firefox => "firefox.exe",
            Browser::PlumeWeb => "plume.exe",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Temp,
    SystemTemp,
    RecycleBin,
    Browser(Browser),
    Thumbnails,
    CrashDumps,
    SystemDumps,
    UpdateLeftovers,
    OldDownloads,
    Large,
    Duplicates,
    EmptyFolders,
}

pub const ALL: [Kind; 15] = [
    Kind::Temp,
    Kind::RecycleBin,
    Kind::Browser(Browser::Edge),
    Kind::Browser(Browser::Chrome),
    Kind::Browser(Browser::Firefox),
    Kind::Browser(Browser::PlumeWeb),
    Kind::Thumbnails,
    Kind::CrashDumps,
    Kind::SystemTemp,
    Kind::SystemDumps,
    Kind::UpdateLeftovers,
    Kind::OldDownloads,
    Kind::Large,
    Kind::Duplicates,
    Kind::EmptyFolders,
];

impl Kind {
    pub fn key(self) -> &'static str {
        match self {
            Kind::Temp => "temp",
            Kind::SystemTemp => "system_temp",
            Kind::RecycleBin => "recycle_bin",
            Kind::Browser(Browser::Edge) => "edge",
            Kind::Browser(Browser::Chrome) => "chrome",
            Kind::Browser(Browser::Firefox) => "firefox",
            Kind::Browser(Browser::PlumeWeb) => "plume_web",
            Kind::Thumbnails => "thumbnails",
            Kind::CrashDumps => "crash_dumps",
            Kind::SystemDumps => "system_dumps",
            Kind::UpdateLeftovers => "update",
            Kind::OldDownloads => "old_downloads",
            Kind::Large => "large",
            Kind::Duplicates => "duplicates",
            Kind::EmptyFolders => "empty_folders",
        }
    }
    /// The title, in English (the interface translates it).
    pub fn title(self) -> &'static str {
        match self {
            Kind::Temp => "Temporary files",
            Kind::SystemTemp => "Windows temporary files",
            Kind::RecycleBin => "Recycle Bin",
            Kind::Browser(Browser::Edge) => "Edge cache",
            Kind::Browser(Browser::Chrome) => "Chrome cache",
            Kind::Browser(Browser::Firefox) => "Firefox cache",
            Kind::Browser(Browser::PlumeWeb) => "Plume Web cache",
            Kind::Thumbnails => "Thumbnail cache",
            Kind::CrashDumps => "Crash reports",
            Kind::SystemDumps => "Windows crash dumps",
            Kind::UpdateLeftovers => "Windows Update leftovers",
            Kind::OldDownloads => "Old downloads",
            Kind::Large => "Large files",
            Kind::Duplicates => "Duplicate files",
            Kind::EmptyFolders => "Empty folders",
        }
    }
    pub fn explain(self) -> &'static str {
        match self {
            Kind::Temp => "Files apps left behind while they worked. Those in use, or changed in the last 24 hours, stay.",
            Kind::SystemTemp => "The same for Windows itself and its services.",
            Kind::RecycleBin => "Files you already deleted. Emptying it removes them for good.",
            Kind::Browser(_) => {
                "Copies of web pages and pictures kept to load sites faster. Sites load a bit slower the first time again. Your history, passwords and sign-ins stay."
            }
            Kind::Thumbnails => "Small previews of your pictures and videos. Windows draws them again when you open a folder.",
            Kind::CrashDumps => "Reports written when an app crashed. Only useful to send to its makers.",
            Kind::SystemDumps => "Memory copies Windows wrote after a crash or an error report.",
            Kind::UpdateLeftovers => "Update files Windows already installed. Windows downloads them again if it needs them.",
            Kind::OldDownloads => "Things in your Downloads folder you have not touched for a long time. Look before you tick.",
            Kind::Large => "The biggest files of the last scan. Nothing is ticked: choose what you no longer need.",
            Kind::Duplicates => "Files with exactly the same content in several places. Keeping one copy is enough.",
            Kind::EmptyFolders => "Folders with nothing inside, from the last scan.",
        }
    }
    pub fn needs_admin(self) -> bool {
        matches!(self, Kind::SystemTemp | Kind::SystemDumps | Kind::UpdateLeftovers)
    }
    /// The user picks the files one by one.
    pub fn review(self) -> bool {
        matches!(self, Kind::OldDownloads | Kind::Large | Kind::Duplicates | Kind::EmptyFolders)
    }
    /// Found from the last scan.
    pub fn scan_based(self) -> bool {
        matches!(self, Kind::Large | Kind::Duplicates | Kind::EmptyFolders)
    }
}

/// Where things are. Real places, or all inside the sandbox folder.
#[derive(Clone, Debug)]
pub struct Places {
    pub local: PathBuf,
    pub temp: PathBuf,
    pub windows: PathBuf,
    pub program_data: PathBuf,
    pub downloads: PathBuf,
    /// The sandbox folder, when testing.
    pub sandbox: Option<PathBuf>,
    /// This window runs with the rights of another account than the person's (see [`asked_by`]): the temporary files, the
    /// browsers, the downloads and the Recycle Bin it sees are that account's, so it only cleans Windows' own files.
    pub other: bool,
}

static OTHER: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

/// Started as administrator by the copy of the person whose profile is `home`. Windows may have given the rights of another
/// account: the one whose password was typed, or the one Administrator protection keeps for this.
pub fn asked_by(home: &Path) {
    let _ = OTHER.set(own_home().is_some_and(|own| !same_folder(&own, home)));
}

/// The profile folder of the account this program runs as.
pub fn own_home() -> Option<PathBuf> {
    known(&windows::Win32::UI::Shell::FOLDERID_Profile)
}

fn same_folder(a: &Path, b: &Path) -> bool {
    norm(a) == norm(b)
}

/// The suggestions made: all, or only Windows' own files for a window that runs as another account.
pub fn kinds(places: &Places) -> Vec<Kind> {
    ALL.into_iter().filter(|k| !places.other || k.needs_admin()).collect()
}

fn env_path(k: &str) -> Option<PathBuf> {
    std::env::var_os(k).map(PathBuf::from).filter(|p| !p.as_os_str().is_empty())
}

/// A folder Windows knows by its number (None: this account has none).
fn known(id: &windows::core::GUID) -> Option<PathBuf> {
    use windows::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{KF_FLAG_DEFAULT, SHGetKnownFolderPath},
    };
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = String::from_utf16_lossy(p.as_wide());
        CoTaskMemFree(Some(p.0 as _));
        Some(PathBuf::from(s)).filter(|p| !p.as_os_str().is_empty())
    }
}

fn downloads_folder() -> PathBuf {
    known(&windows::Win32::UI::Shell::FOLDERID_Downloads).unwrap_or_else(|| env_path("USERPROFILE").unwrap_or_default().join("Downloads"))
}

impl Places {
    pub fn real() -> Places {
        Places {
            local: env_path("LOCALAPPDATA").unwrap_or_default(),
            temp: std::env::temp_dir(),
            windows: env_path("SystemRoot").unwrap_or_else(|| PathBuf::from(r"C:\Windows")),
            program_data: env_path("ProgramData").unwrap_or_else(|| PathBuf::from(r"C:\ProgramData")),
            downloads: downloads_folder(),
            sandbox: None,
            other: OTHER.get().copied().unwrap_or(false),
        }
    }
    pub fn sandbox(dir: &Path) -> Places {
        Places {
            local: dir.join("LocalAppData"),
            temp: dir.join("LocalAppData").join("Temp"),
            windows: dir.join("Windows"),
            program_data: dir.join("ProgramData"),
            downloads: dir.join("Downloads"),
            sandbox: Some(dir.to_path_buf()),
            other: std::env::var("PLUME_CLEAN_SANDBOX_OTHER").is_ok_and(|v| v == "1"),
        }
    }
    /// The sandbox when PLUME_CLEAN_SANDBOX is set, the real places otherwise.
    pub fn current() -> Places {
        match env_path("PLUME_CLEAN_SANDBOX") {
            Some(d) => Places::sandbox(&d),
            None => Places::real(),
        }
    }
    /// Folders the temp folder may never be, nor hold: the profile, the known folders, Windows and the program
    /// folders (in the sandbox, the sandbox's own stand-ins).
    pub fn guarded(&self) -> Vec<PathBuf> {
        let mut v = vec![self.local.clone(), self.windows.clone(), self.program_data.clone(), self.downloads.clone()];
        match &self.sandbox {
            Some(sb) => v.push(sb.clone()),
            None => {
                v.extend(
                    ["USERPROFILE", "APPDATA", "LOCALAPPDATA", "ProgramFiles", "ProgramFiles(x86)", "PUBLIC", "OneDrive"].iter().filter_map(|k| env_path(k)),
                );
                v.extend(known_folders());
            }
        }
        v.retain(|p| !p.as_os_str().is_empty());
        v
    }
    /// Folders whose content is never offered from a scan, whatever folder the scan started at: Windows, the program
    /// folders, ProgramData, AppData (in the sandbox, the sandbox's own stand-ins).
    pub fn system(&self) -> Vec<PathBuf> {
        let mut v = vec![self.windows.clone(), self.program_data.clone(), self.local.clone()];
        if self.sandbox.is_none() {
            v.extend(["APPDATA", "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"].iter().filter_map(|k| env_path(k)));
            v.extend(env_path("USERPROFILE").map(|h| h.join("AppData")));
        }
        v.retain(|p| !p.as_os_str().is_empty());
        v
    }
    /// The stand-in for the Recycle Bin in the sandbox.
    pub fn fake_bin(&self) -> Option<PathBuf> {
        self.sandbox.as_ref().map(|d| d.join("RecycleBin"))
    }

    /// Folders whose content a suggestion removes (the folders themselves stay).
    pub fn folders(&self, kind: Kind) -> Vec<PathBuf> {
        let l = &self.local;
        let wer = |base: &Path| vec![base.join(r"Microsoft\Windows\WER\ReportArchive"), base.join(r"Microsoft\Windows\WER\ReportQueue")];
        match kind {
            Kind::Temp => {
                let guarded = self.guarded();
                // the folder the path really leads to passes the same rule: a Temp that is a junction to Documents
                // is not a temporary folder
                let real = std::fs::canonicalize(&self.temp).ok().map(|p| plain_path(&p));
                let real_guarded: Vec<PathBuf> = guarded.iter().filter_map(|g| std::fs::canonicalize(g).ok()).map(|p| plain_path(&p)).collect();
                let all_guarded: Vec<PathBuf> = guarded.iter().cloned().chain(real_guarded).collect();
                if temp_folder_ok(&self.temp, &guarded) && real.is_some_and(|r| temp_folder_ok(&r, &all_guarded)) { vec![self.temp.clone()] } else { vec![] }
            }
            Kind::SystemTemp => vec![self.windows.join("Temp")],
            Kind::Browser(b) => browser_folders(l, b),
            Kind::CrashDumps => {
                let mut v = vec![l.join("CrashDumps")];
                v.extend(wer(l));
                v
            }
            Kind::SystemDumps => {
                let mut v = vec![self.windows.join("Minidump"), self.windows.join("LiveKernelReports")];
                v.extend(wer(&self.program_data));
                v
            }
            Kind::UpdateLeftovers => vec![self.windows.join(r"SoftwareDistribution\Download")],
            _ => vec![],
        }
    }

    /// Single files a suggestion removes.
    pub fn files(&self, kind: Kind) -> Vec<PathBuf> {
        match kind {
            Kind::Thumbnails => {
                let dir = self.local.join(r"Microsoft\Windows\Explorer");
                let mut v: Vec<PathBuf> = std::fs::read_dir(&dir)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        let n = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
                        n.starts_with("thumbcache_") && n.ends_with(".db")
                    })
                    .collect();
                v.sort();
                v
            }
            Kind::SystemDumps => vec![self.windows.join("MEMORY.DMP")].into_iter().filter(|p| p.is_file()).collect(),
            _ => vec![],
        }
    }
}

/// The user's known folders (profile, Desktop, Documents…), as Windows reports them.
fn known_folders() -> Vec<PathBuf> {
    use windows::Win32::UI::Shell::{
        FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_LocalAppData, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Profile,
        FOLDERID_ProgramData, FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86, FOLDERID_Public, FOLDERID_RoamingAppData, FOLDERID_SkyDrive,
        FOLDERID_UserProfiles, FOLDERID_Videos, FOLDERID_Windows,
    };
    [
        FOLDERID_Profile,
        FOLDERID_Desktop,
        FOLDERID_Documents,
        FOLDERID_Downloads,
        FOLDERID_Pictures,
        FOLDERID_Music,
        FOLDERID_Videos,
        FOLDERID_LocalAppData,
        FOLDERID_RoamingAppData,
        FOLDERID_ProgramData,
        FOLDERID_Windows,
        FOLDERID_ProgramFiles,
        FOLDERID_ProgramFilesX86,
        FOLDERID_Public,
        FOLDERID_SkyDrive,
        FOLDERID_UserProfiles,
    ]
    .iter()
    .filter_map(known)
    .collect()
}

/// The folders Windows makes in every profile for the user's things: Windows and the programs look for them there, so an
/// empty one is no "empty folder" to remove.
fn made_by_windows() -> Vec<PathBuf> {
    use windows::Win32::UI::Shell::{
        FOLDERID_CameraRoll, FOLDERID_Contacts, FOLDERID_Favorites, FOLDERID_Links, FOLDERID_Objects3D, FOLDERID_PublicDesktop, FOLDERID_PublicDocuments,
        FOLDERID_PublicDownloads, FOLDERID_PublicMusic, FOLDERID_PublicPictures, FOLDERID_PublicVideos, FOLDERID_SavedGames, FOLDERID_SavedPictures,
        FOLDERID_SavedSearches, FOLDERID_Screenshots,
    };
    [
        FOLDERID_CameraRoll,
        FOLDERID_Contacts,
        FOLDERID_Favorites,
        FOLDERID_Links,
        FOLDERID_Objects3D,
        FOLDERID_PublicDesktop,
        FOLDERID_PublicDocuments,
        FOLDERID_PublicDownloads,
        FOLDERID_PublicMusic,
        FOLDERID_PublicPictures,
        FOLDERID_PublicVideos,
        FOLDERID_SavedGames,
        FOLDERID_SavedPictures,
        FOLDERID_SavedSearches,
        FOLDERID_Screenshots,
    ]
    .iter()
    .filter_map(known)
    .collect()
}

/// What tells the files of the other users of this PC: the folder of all profiles, this user's own, and the shared one.
struct Users {
    all: String,
    mine: String,
    shared: String,
}

impl Users {
    fn of(places: &Places) -> Option<Users> {
        use windows::Win32::UI::Shell::{FOLDERID_Public, FOLDERID_UserProfiles};
        if places.sandbox.is_some() {
            return None;
        }
        let name = |p: Option<PathBuf>| p.map(|p| norm(&p)).unwrap_or_default();
        Some(Users { all: name(known(&FOLDERID_UserProfiles)), mine: name(own_home()), shared: name(known(&FOLDERID_Public)) })
    }
    /// Whether `path` is in the profile of somebody else.
    fn other(&self, path: &Path) -> bool {
        let p = norm(path);
        !self.all.is_empty() && p != self.all && holds(&self.all, &p) && !holds(&self.mine, &p) && !holds(&self.shared, &p)
    }
}

/// Whether the folder `a` is `b` or holds it (both as [`norm`] writes them).
fn holds(a: &str, b: &str) -> bool {
    !a.is_empty() && b.strip_prefix(a).is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
}

/// Lowercase, `/` as `\`, no trailing `\`: for comparing paths the way Windows does.
fn norm(p: &Path) -> String {
    p.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

/// A path as `canonicalize` gives it (`\\?\C:\…`, `\\?\UNC\server\…`) written the usual way.
fn plain_path(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        p.to_path_buf()
    }
}

/// Which file or folder a path names right now: its volume and file index, the last part of the path not followed
/// when it is a link or a junction (those have an index of their own). Recorded when an item is listed and compared
/// again just before it is removed: a folder on the way swapped for a junction since leads to another file, so to
/// another id, and nothing is removed.
pub type FileId = (u32, u64);

pub fn file_id(path: &Path) -> Option<FileId> {
    const FILE_READ_ATTRIBUTES: u32 = 0x80;
    crate::dupes::identity(&open_itself(path, FILE_READ_ATTRIBUTES, 7).ok()?)
}

/// Opens a file or a folder with these rights, sharing it this way; a link or a junction itself, not what it leads to.
fn open_itself(path: &Path, access: u32, share: u32) -> std::io::Result<std::fs::File> {
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    std::fs::OpenOptions::new().access_mode(access).share_mode(share).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS).open(path)
}

/// Whether something works in the folder `dir`: a file of it is open or running, or a program's current folder is in it.
/// Windows would remove all the rest around it, and leave that program with half of its files. (Nothing is written: the files
/// are only opened the way that is refused while another program has them.)
fn in_use(dir: &Path) -> bool {
    const FILE_WRITE_DATA: u32 = 0x2;
    const DELETE: u32 = 0x1_0000;
    const DENIED: i32 = 5;
    const SHARING_VIOLATION: i32 = 32;
    let refusal = |p: &Path, access, share| open_itself(p, access, share).err().and_then(|e| e.raw_os_error());
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(d) = dirs.pop() {
        if refusal(&d, DELETE, 7) == Some(SHARING_VIOLATION) {
            return true;
        }
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let (Ok(kind), Ok(meta)) = (e.file_type(), e.metadata()) else { continue };
            if kind.is_dir() {
                dirs.push(e.path());
            } else if !kind.is_symlink() && meta.file_attributes() & (ATTR_OFFLINE | ATTR_RECALL_ON_DATA_ACCESS) == 0 {
                let p = e.path();
                let mut said = refusal(&p, FILE_WRITE_DATA | DELETE, 0);
                if said == Some(DENIED) {
                    // (read-only)
                    said = refusal(&p, DELETE, 0);
                }
                if said == Some(SHARING_VIOLATION) {
                    return true;
                }
            }
        }
    }
    false
}

/// Whether `temp` (TMP/TEMP) is clearly a temporary folder whose whole content may go: not a drive or share root,
/// not one of the `guarded` folders nor a folder holding one of them, and named "Temp"/"Tmp" (or a numbered
/// per-session folder inside one, as Remote Desktop makes). Anything else offers nothing to delete.
pub fn temp_folder_ok(temp: &Path, guarded: &[PathBuf]) -> bool {
    use std::path::Component;
    if !temp.is_absolute() || temp.components().any(|c| matches!(c, Component::ParentDir)) {
        return false;
    }
    let names: Vec<String> =
        temp.components().filter_map(|c| if let Component::Normal(n) = c { Some(n.to_string_lossy().to_lowercase()) } else { None }).collect();
    let is_temp = |n: &str| n == "temp" || n == "tmp";
    let named = match names.as_slice() {
        [] => false,
        [.., last] if is_temp(last) => true,
        [.., parent, last] => is_temp(parent) && !last.is_empty() && last.chars().all(|c| c.is_ascii_digit()),
        _ => false,
    };
    if !named {
        return false;
    }
    let t = norm(temp);
    !guarded.iter().any(|g| holds(&t, &norm(g)))
}

fn subdirs(p: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> =
        std::fs::read_dir(p).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect();
    v.sort();
    v
}

/// The cache folders of a browser, in every profile it has.
fn browser_folders(local: &Path, b: Browser) -> Vec<PathBuf> {
    let chromium = |data: PathBuf| {
        let mut v = vec![data.join("ShaderCache"), data.join("GrShaderCache")];
        for profile in subdirs(&data) {
            if profile.join("Cache").is_dir() || profile.join("Code Cache").is_dir() {
                v.extend(["Cache", "Code Cache", "GPUCache"].iter().map(|c| profile.join(c)));
            }
        }
        v
    };
    let mut v = match b {
        Browser::Edge => chromium(local.join(r"Microsoft\Edge\User Data")),
        Browser::Chrome => chromium(local.join(r"Google\Chrome\User Data")),
        Browser::PlumeWeb => chromium(local.join(r"Plume\EBWebView")),
        Browser::Firefox => subdirs(&local.join(r"Mozilla\Firefox\Profiles")).into_iter().flat_map(|p| [p.join("cache2"), p.join("startupCache")]).collect(),
    };
    v.retain(|p| p.is_dir());
    v
}

/// One thing a suggestion would remove.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub path: PathBuf,
    pub size: u64,
    pub mtime: u64,
    pub dir: bool,
    pub selected: bool,
    /// Duplicates: the group, and whether this is the copy kept by "keep the oldest".
    pub group: u32,
    /// The file it was when listed ([`file_id`]); removed only if the path still names that one.
    pub id: Option<FileId>,
}

/// What a cleanup removes: the path, its size when listed, the file it was then.
pub type Target = (PathBuf, u64, Option<FileId>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Blocked {
    /// Found from a scan: none yet.
    NeedScan,
    /// The browser is open.
    Close(&'static str),
    /// Windows' own files.
    Admin,
}

#[derive(Clone, Debug)]
pub struct Suggestion {
    pub kind: Kind,
    pub items: Vec<Item>,
    /// Everything it holds (for the Recycle Bin: what Windows reports).
    pub size: u64,
    pub count: u64,
    pub blocked: Option<Blocked>,
    /// Ticked for the next cleanup.
    pub selected: bool,
}

impl Suggestion {
    /// What a cleanup would free now.
    pub fn selected_size(&self) -> u64 {
        if !self.selected || self.blocked.is_some() {
            return 0;
        }
        if self.kind.review() { self.items.iter().filter(|i| i.selected).map(|i| i.size).sum() } else { self.size }
    }
    pub fn to_remove(&self) -> Vec<Target> {
        if self.kind == Kind::RecycleBin {
            return vec![];
        }
        self.items.iter().filter(|i| !self.kind.review() || i.selected).map(|i| (i.path.clone(), i.size, i.id)).collect()
    }
}

/// Now, as a FILETIME.
pub fn now_filetime() -> u64 {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    (secs + 11_644_473_600) * 10_000_000
}

pub fn filetime_of(t: SystemTime) -> u64 {
    let d = t.duration_since(UNIX_EPOCH).unwrap_or_default();
    (d.as_secs() + 11_644_473_600) * 10_000_000 + d.subsec_nanos() as u64 / 100
}

/// Folders that belong to Windows or to apps, or are hidden on purpose (".git"…): never offered as empty folders,
/// large files or duplicates.
pub fn protected(path: &Path, root: &Path) -> bool {
    const SYSTEM: [&str; 10] = [
        "windows",
        "program files",
        "program files (x86)",
        "programdata",
        "appdata",
        "$recycle.bin",
        "system volume information",
        "recovery",
        "$windows.~bt",
        "$windows.~ws",
    ];
    let rel = path.strip_prefix(root).unwrap_or(path);
    rel.components().any(|c| {
        let s = c.as_os_str().to_string_lossy().to_lowercase();
        s.starts_with('.') || SYSTEM.contains(&s.as_str())
    })
}

/// Entries directly inside `folders`, with their sizes.
fn contents(folders: &[PathBuf]) -> Vec<Item> {
    let mut v = Vec::new();
    for f in folders {
        for e in std::fs::read_dir(f).into_iter().flatten().flatten() {
            let path = e.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
            let dir = meta.is_dir();
            let (size, _) = if dir { scan::size_of(&path) } else { (meta.len(), 1) };
            let mtime = meta.modified().map(filetime_of).unwrap_or(0);
            let id = file_id(&path);
            v.push(Item { path, size, mtime, dir, selected: true, group: 0, id });
        }
    }
    v
}

/// What the temp folders hold that nothing touched for a day: an installer at work, a document opened from a mail or an
/// unpacked archive may need the rest (their files are not always open).
fn old_temp(folders: &[PathBuf], now: u64) -> Vec<Item> {
    const DAY: u64 = 86_400 * 10_000_000;
    let mut v = Vec::new();
    for e in folders.iter().filter_map(|f| std::fs::read_dir(f).ok()).flatten().flatten() {
        let path = e.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        let (size, newest) = last_touched(&path, &meta);
        if newest < now.saturating_sub(DAY) {
            let id = file_id(&path);
            v.push(Item { path, size, mtime: newest, dir: meta.is_dir(), selected: true, group: 0, id });
        }
    }
    v
}

/// Names of the programs running now (lowercase). In the sandbox, PLUME_CLEAN_SANDBOX_RUNNING (comma list) can
/// stand for it.
pub fn running() -> Vec<String> {
    if std::env::var_os("PLUME_CLEAN_SANDBOX").is_some()
        && let Ok(list) = std::env::var("PLUME_CLEAN_SANDBOX_RUNNING")
    {
        return list.split(',').map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty()).collect();
    }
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
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            out.push(String::from_utf16_lossy(&e.szExeFile[..len]).to_lowercase());
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out.sort();
    out.dedup();
    out
}

/// Running with administrator rights. In the sandbox, PLUME_CLEAN_SANDBOX_ADMIN=1 can stand for it.
pub fn elevated() -> bool {
    if std::env::var_os("PLUME_CLEAN_SANDBOX").is_some() {
        return std::env::var("PLUME_CLEAN_SANDBOX_ADMIN").is_ok_and(|v| v == "1");
    }
    unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() }
}

/// The Recycle Bin's size and item count, as Windows reports them (all drives).
pub fn bin_size(places: &Places) -> (u64, u64) {
    if let Some(fake) = places.fake_bin() {
        return scan::size_of(&fake);
    }
    use windows::Win32::UI::Shell::{SHQUERYRBINFO, SHQueryRecycleBinW};
    let mut info = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    match unsafe { SHQueryRecycleBinW(windows::core::PCWSTR::null(), &mut info) } {
        Ok(()) => (info.i64Size.max(0) as u64, info.i64NumItems.max(0) as u64),
        Err(_) => (0, 0),
    }
}

/// The files and folders the user asked never to be suggested (as [`norm`] writes them).
#[derive(Clone, Debug, Default)]
pub struct Alone(Vec<String>);

impl Alone {
    pub fn new(paths: &[String]) -> Alone {
        Alone(paths.iter().map(|p| norm(Path::new(p))).filter(|p| !p.is_empty()).collect())
    }
    /// `path` is one of them.
    pub fn is(&self, path: &Path) -> bool {
        self.0.contains(&norm(path))
    }
    /// `path` is one of them or in one of them.
    pub fn holds(&self, path: &Path) -> bool {
        !self.0.is_empty() && {
            let p = norm(path);
            self.0.iter().any(|a| holds(a, &p))
        }
    }
    /// `path` stays: one of them, in one of them, or a folder that has one in it.
    pub fn keeps(&self, path: &Path) -> bool {
        !self.0.is_empty() && {
            let p = norm(path);
            self.0.iter().any(|a| holds(a, &p) || holds(&p, a))
        }
    }
    /// They leave a suggestion already made (a group of duplicates of which one copy is left is no group any more).
    pub fn leave(&self, s: &mut Suggestion) {
        let before = s.items.len();
        s.items.retain(|i| !self.keeps(&i.path));
        if s.items.len() == before {
            return;
        }
        if s.kind == Kind::Duplicates {
            let mut copies = std::collections::HashMap::new();
            s.items.iter().for_each(|i| *copies.entry(i.group).or_insert(0u64) += 1);
            s.items.retain(|i| copies[&i.group] > 1);
            let mut seen = std::collections::HashSet::new();
            s.size = s.items.iter().filter(|i| !seen.insert(i.group)).map(|i| i.size).sum();
        } else {
            s.size = s.items.iter().map(|i| i.size).sum();
        }
        s.count = s.items.len() as u64;
        s.selected &= if s.kind.review() { s.items.iter().any(|i| i.selected) } else { s.count > 0 };
    }
}

/// What the suggestion rules need besides the places.
pub struct Rules {
    pub alone: Alone,
    pub old_days: u32,
    pub large_bytes: u64,
    pub running: Vec<String>,
    pub elevated: bool,
    pub now: u64,
}

/// One suggestion, measured now. Duplicates come from [`with_duplicates`] (they need reading the files).
pub fn suggest(kind: Kind, places: &Places, tree: Option<&Tree>, rules: &Rules) -> Suggestion {
    let mut items = match kind {
        Kind::RecycleBin => vec![],
        Kind::OldDownloads => old_downloads(&places.downloads, rules.old_days, rules.now),
        Kind::Large => tree.map(|t| large_files(t, rules.large_bytes, places, &rules.alone)).unwrap_or_default(),
        Kind::EmptyFolders => tree.map(|t| empty_folders(t, places, &rules.alone)).unwrap_or_default(),
        Kind::Duplicates => vec![],
        Kind::Temp | Kind::SystemTemp => old_temp(&places.folders(kind), rules.now),
        _ => {
            let mut v = contents(&places.folders(kind));
            for f in places.files(kind) {
                let meta = std::fs::metadata(&f).ok();
                let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
                let mtime = meta.and_then(|m| m.modified().ok()).map(filetime_of).unwrap_or(0);
                let id = file_id(&f);
                v.push(Item { path: f, size, mtime, dir: false, selected: true, group: 0, id });
            }
            v
        }
    };
    items.retain(|i| !rules.alone.keeps(&i.path));
    if kind.review() {
        for i in items.iter_mut() {
            i.selected = false;
        }
    }
    items.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    let (size, count) = if kind == Kind::RecycleBin { bin_size(places) } else { (items.iter().map(|i| i.size).sum(), items.len() as u64) };
    let blocked = if kind.scan_based() && tree.is_none() {
        Some(Blocked::NeedScan)
    } else if let Kind::Browser(b) = kind
        && rules.running.iter().any(|r| r == b.exe())
        && count > 0
    {
        Some(Blocked::Close(b.name()))
    } else if kind.needs_admin() && !rules.elevated && count > 0 {
        Some(Blocked::Admin)
    } else {
        None
    };
    Suggestion { kind, items, size, count, blocked, selected: false }
}

/// Duplicates from the groups found by [`crate::dupes::find`]: every copy listed, none ticked.
pub fn with_duplicates(groups: &[crate::dupes::Group]) -> Suggestion {
    let mut items = Vec::new();
    for (g, group) in groups.iter().enumerate() {
        for (path, size, mtime) in group {
            items.push(Item { path: path.clone(), size: *size, mtime: *mtime, dir: false, selected: false, group: g as u32, id: file_id(path) });
        }
    }
    // what could be freed: all copies but one
    let size = groups.iter().map(|g| g[0].1 * (g.len() as u64 - 1)).sum();
    let count = items.len() as u64;
    Suggestion { kind: Kind::Duplicates, items, size, count, blocked: None, selected: false }
}

/// Ticks every copy but the oldest of each group.
pub fn keep_oldest(items: &mut [Item]) {
    let mut seen = std::collections::HashSet::new();
    for i in items.iter_mut() {
        i.selected = !seen.insert(i.group);
    }
}

/// Top-level things in Downloads whose newest file is older than `days`.
pub fn old_downloads(dir: &Path, days: u32, now: u64) -> Vec<Item> {
    let limit = now.saturating_sub(days as u64 * 86_400 * 10_000_000);
    let mut v = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        let name = path.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        // (a file OneDrive keeps online only takes no place on this PC)
        let online = !meta.is_dir() && meta.file_attributes() & (ATTR_OFFLINE | ATTR_RECALL_ON_DATA_ACCESS) != 0;
        if name == "desktop.ini" || online {
            continue;
        }
        let dir = meta.is_dir();
        let (size, newest) = last_touched(&path, &meta);
        if newest > 0 && newest < limit {
            let id = file_id(&path);
            v.push(Item { path, size, mtime: newest, dir, selected: false, group: 0, id });
        }
    }
    v
}

/// The size of a thing in Downloads or in a temp folder, and the last time something happened to it: written, or put there
/// (a copy, and what comes out of an archive, keep the date they had). For a folder: to it, or to anything inside.
fn last_touched(path: &Path, meta: &std::fs::Metadata) -> (u64, u64) {
    if meta.is_dir() {
        let tree = scan::scan(path, 2, &scan::Progress::default());
        (tree.node(0).size, tree.node(0).mtime.max(written_or_put(meta)))
    } else {
        (meta.len(), written_or_put(meta))
    }
}

/// When a file or folder was last written, or put where it is if that came later.
fn written_or_put(meta: &std::fs::Metadata) -> u64 {
    [meta.modified(), meta.created()].into_iter().flatten().map(filetime_of).max().unwrap_or(0)
}

/// Whether an old download is still as it was when listed: same size, same newest date (nothing saved in it since).
fn download_unchanged(i: &Item) -> bool {
    std::fs::symlink_metadata(&i.path).is_ok_and(|m| m.is_dir() == i.dir && last_touched(&i.path, &m) == (i.size, i.mtime))
}

/// Whether a scan started at `root` lies inside a folder the app never offers from (Windows, the program folders,
/// ProgramData, AppData, a folder whose name starts with a dot): then nothing of it is offered, since [`protected`]
/// only sees the part of a path below the scanned folder.
pub fn root_protected(root: &Path, places: &Places) -> bool {
    let r = norm(root);
    let dotted = root.components().any(|c| matches!(c, std::path::Component::Normal(n) if n.to_string_lossy().starts_with('.')));
    dotted || places.system().iter().any(|g| holds(&norm(g), &r))
}

pub fn large_files(tree: &Tree, min: u64, places: &Places, alone: &Alone) -> Vec<Item> {
    if root_protected(&tree.root, places) {
        return vec![];
    }
    let users = Users::of(places);
    let mut v: Vec<Item> = tree
        .files_at_least(min)
        .into_iter()
        .filter(|&i| tree.node(i).flags & (scan::SYSTEM | scan::LINK | scan::CLOUD) == 0)
        .map(|i| (i, tree.path(i)))
        .filter(|(_, p)| !protected(p, &tree.root) && !users.as_ref().is_some_and(|u| u.other(p)) && !alone.keeps(p))
        .map(|(i, path)| Item { path, size: tree.node(i).size, mtime: tree.node(i).mtime, dir: false, selected: false, group: 0, id: None })
        .collect();
    v.sort_by_key(|i| std::cmp::Reverse(i.size));
    v.truncate(500);
    for i in v.iter_mut() {
        i.id = file_id(&i.path);
    }
    v
}

/// Files of the scan worth comparing for duplicates (path, size, mtime).
pub fn duplicate_candidates(tree: &Tree, min: u64, places: &Places, alone: &Alone) -> Vec<(PathBuf, u64, u64)> {
    if root_protected(&tree.root, places) {
        return vec![];
    }
    let users = Users::of(places);
    tree.files_at_least(min.max(1))
        .into_iter()
        .filter(|&i| tree.node(i).flags & (scan::SYSTEM | scan::LINK | scan::CLOUD) == 0)
        .map(|i| (tree.path(i), tree.node(i).size, tree.node(i).mtime))
        .filter(|(p, _, _)| !protected(p, &tree.root) && !users.as_ref().is_some_and(|u| u.other(p)) && !alone.keeps(p))
        .collect()
}

pub fn empty_folders(tree: &Tree, places: &Places, alone: &Alone) -> Vec<Item> {
    if root_protected(&tree.root, places) {
        return vec![];
    }
    // the user's own folders stay, whatever they hold (a folder that holds one of them stays too)
    let mut own = places.guarded();
    if places.sandbox.is_none() {
        own.extend(made_by_windows());
    }
    let own: std::collections::HashSet<String> = own.iter().map(|p| norm(p)).collect();
    let users = Users::of(places);
    let stays = |p: &Path| protected(p, &tree.root) || own.contains(&norm(p)) || users.as_ref().is_some_and(|u| u.other(p)) || alone.keeps(p);
    tree.empty_dirs(|i| stays(&tree.path(i)))
        .into_iter()
        .map(|i| (i, tree.path(i)))
        .map(|(i, path)| {
            let id = file_id(&path);
            Item { path, size: 0, mtime: tree.node(i).mtime, dir: true, selected: false, group: 0, id }
        })
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    pub freed: u64,
    pub removed: u64,
    /// Still there (in use, refused).
    pub failed: u64,
    /// Not touched because the path is not allowed.
    pub refused: u64,
}

impl Outcome {
    pub fn add(&mut self, o: &Outcome) {
        self.freed += o.freed;
        self.removed += o.removed;
        self.failed += o.failed;
        self.refused += o.refused;
    }
}

/// Paths the app never removes, whatever a list says: drive roots, Windows, the user folder itself, and in the
/// sandbox anything outside the sandbox folder.
pub fn allowed(path: &Path, places: &Places) -> bool {
    if !path.is_absolute() || path.parent().is_none() || path.components().count() < 3 {
        return false;
    }
    if let Some(sb) = &places.sandbox {
        return path.starts_with(sb) && path != sb;
    }
    let same = |a: &Path, b: &Path| a.to_string_lossy().trim_end_matches('\\').eq_ignore_ascii_case(b.to_string_lossy().trim_end_matches('\\'));
    let home = env_path("USERPROFILE").unwrap_or_default();
    let mut never = vec![places.windows.clone(), places.program_data.clone(), places.local.clone(), places.downloads.clone(), home.join("AppData")];
    never.extend(["ProgramFiles", "ProgramFiles(x86)", "APPDATA", "USERPROFILE"].iter().filter_map(|k| env_path(k)));
    !never.iter().any(|n| !n.as_os_str().is_empty() && same(path, n))
}

/// Whether Windows reads `path` as written. A name ending in a dot or a space (made with a `\\?\` path), a device
/// name (`nul`…) or a `..` is rewritten on the way (`big.bin.` becomes `big.bin`): such a path can name another file
/// than the one listed, a neighbour, so nothing is removed through it. Nor through a name that is not valid Unicode
/// (the removal passes the path as text).
fn named_exactly(path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::GetFullPathNameW;
    if path.to_str().is_none() {
        return false;
    }
    let w: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut buf = vec![0u16; w.len() + 8];
    let n = unsafe { GetFullPathNameW(windows::core::PCWSTR(w.as_ptr()), Some(&mut buf), None) } as usize;
    n > 0 && n < buf.len() && buf[..n] == w[..w.len() - 1]
}

/// Whether `path` still names the file or folder `id` it was when listed (see [`file_id`]). Not known: no.
fn still(path: &Path, id: Option<FileId>) -> bool {
    id.is_some() && file_id(path) == id
}

/// Removes `paths` (path, size and file known before), to the Recycle Bin when `recycle`. A path that names another
/// file than when it was listed (a folder on the way swapped for a junction…) is left alone and counted as failed, and so
/// is a folder something works in, whole.
/// Links and junctions are removed themselves, never what they lead to. Runs IFileOperation on the calling thread
/// (initializes COM there). In the sandbox, never to the Recycle Bin.
pub fn remove(paths: &[Target], recycle: bool, places: &Places) -> Outcome {
    let recycle = recycle && places.sandbox.is_none();
    let mut out = Outcome::default();
    let mut todo = Vec::new();
    for (p, size, id) in paths {
        if !allowed(p, places) || !named_exactly(p) {
            out.refused += 1;
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(p) else { continue }; // already gone
        if !still(p, *id) || meta.is_dir() && in_use(p) {
            out.failed += 1;
        } else {
            todo.push((p.clone(), *size, *id));
        }
    }
    if todo.is_empty() {
        return out;
    }
    let all: Vec<&Path> = todo.iter().map(|(p, ..)| p.as_path()).collect();
    if !recycle {
        delete(&all, false, false);
    } else if !delete(&all, true, true) {
        // One of them cannot go to the Recycle Bin, and Windows would then delete them all for good: nothing has left,
        // so each goes by itself, and only what the bin cannot take is deleted for good (the question asked says so).
        for (p, _, id) in &todo {
            if still(p, *id) {
                delete(&[p.as_path()], true, false);
            }
        }
    }
    for (p, size, _) in &todo {
        if std::fs::symlink_metadata(p).is_err() {
            out.freed += size;
            out.removed += 1;
        } else {
            // a folder partly emptied: what left it counts
            let (left, _) = scan::size_of(p);
            out.freed += size.saturating_sub(left);
            out.failed += 1;
        }
    }
    out
}

/// One operation of Windows on `paths`, to the Recycle Bin when `recycle`. With `only_bin`, false (and nothing has
/// left) when one of them cannot go there.
fn delete(paths: &[&Path], recycle: bool, only_bin: bool) -> bool {
    use windows::Win32::{
        System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx},
        UI::Shell::{
            FOF_ALLOWUNDO, FOF_NO_UI, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE, FileOperation, IFileOperation, IShellItem, SHCreateItemFromParsingName,
        },
    };
    let (sink, refused) = plume_ui::recycle_bin::only();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if let Ok(op) = CoCreateInstance::<_, IFileOperation>(&FileOperation, None, CLSCTX_ALL) {
            let mut flags = FOF_NO_UI.0;
            if recycle {
                flags |= FOF_ALLOWUNDO.0 | FOFX_RECYCLEONDELETE.0;
            }
            // keep going past a file in use
            flags &= !FOFX_EARLYFAILURE.0;
            let _ = op.SetOperationFlags(windows::Win32::UI::Shell::FILEOPERATION_FLAGS(flags));
            for p in paths {
                let w: Vec<u16> = p.as_os_str().to_string_lossy().encode_utf16().chain(Some(0)).collect();
                if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(windows::core::PCWSTR(w.as_ptr()), None) {
                    let _ = if only_bin { op.DeleteItem(&item, &sink) } else { op.DeleteItem(&item, None) };
                }
            }
            let _ = op.PerformOperations();
        }
    }
    !refused.get()
}

/// The ticked suggestions "Clean selected" works on: those whose content is picked one by one when at least one
/// item is ticked, whatever its size (empty folders weigh 0 bytes), the others when they hold something. The Recycle Bin
/// comes first: what the others send there afterwards can still be got back.
pub fn to_clean(sugg: &[Suggestion]) -> Vec<Suggestion> {
    let mut jobs: Vec<Suggestion> = sugg.iter().filter(|s| will_clean(s)).cloned().collect();
    jobs.sort_by_key(|s| s.kind != Kind::RecycleBin);
    jobs
}

/// What a cleanup of `jobs` has removed, as nodes of the scan.
pub fn gone(jobs: &[Suggestion], tree: &Tree) -> Vec<u32> {
    let left = |p: &Path| std::fs::symlink_metadata(p).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
    jobs.iter().flat_map(|s| s.to_remove()).filter(|(p, ..)| p.starts_with(&tree.root) && left(p)).filter_map(|(p, ..)| tree.find(&p)).collect()
}

fn will_clean(s: &Suggestion) -> bool {
    s.selected && s.blocked.is_none() && if s.kind.review() { s.items.iter().any(|i| i.selected) } else { s.selected_size() > 0 }
}

/// The root of the drive `path` is on ("D:\\").
pub fn drive_of(path: &Path) -> PathBuf {
    use std::path::Component::{Prefix, RootDir};
    let root: PathBuf = path.components().take_while(|c| matches!(c, Prefix(_) | RootDir)).collect();
    root.to_string_lossy().to_uppercase().into()
}

/// The drive most of what is ticked is on, and how much of it: that drive's free space is the one shown. (What is in the
/// Recycle Bin counts for the drive of the profile.)
pub fn main_drive(sugg: &[Suggestion], places: &Places) -> (PathBuf, u64) {
    let home = drive_of(&places.local);
    let mut on: Vec<(PathBuf, u64)> = vec![(home.clone(), 0)];
    let mut add = |drive: PathBuf, size: u64| match on.iter_mut().find(|d| d.0 == drive) {
        Some(d) => d.1 += size,
        None => on.push((drive, size)),
    };
    for s in sugg.iter().filter(|s| will_clean(s)) {
        if s.kind.review() {
            s.items.iter().filter(|i| i.selected).for_each(|i| add(drive_of(&i.path), i.size));
        } else {
            // (all in one place)
            add(s.items.first().map_or(home.clone(), |i| drive_of(&i.path)), s.size);
        }
    }
    // (as much on two drives: the one of the profile, which comes first)
    on.into_iter().reduce(|a, b| if b.1 > a.1 { b } else { a }).unwrap_or_default()
}

/// Where the list looked at (`was`, its place in `old`) is once everything is measured again: the places change with what
/// each one holds. None: it holds nothing any more.
pub fn place_after(old: &[Suggestion], was: usize, new: &[Suggestion]) -> Option<usize> {
    let kind = old.get(was)?.kind;
    new.iter().position(|s| s.kind == kind && s.count > 0)
}

/// How many items are ticked in a suggestion picked one by one (its whole count otherwise).
pub fn ticked_count(s: &Suggestion) -> u64 {
    if s.kind.review() { s.items.iter().filter(|i| i.selected).count() as u64 } else { s.count }
}

/// "Clean selected" has something to do (the Recycle Bin counts even when Windows reports it empty).
pub fn ready(sugg: &[Suggestion]) -> bool {
    !to_clean(sugg).is_empty() || sugg.iter().any(|s| s.selected && s.kind == Kind::RecycleBin && s.blocked.is_none())
}

/// Where what is cleaned goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goes {
    ToTheBin,
    /// The Recycle Bin is off in the settings.
    ForGood,
    /// For good: the Recycle Bin of this window is another account's ([`Places::other`]).
    NotMyBin,
    /// The test folder.
    Sandbox,
}

pub fn goes(recycle: bool, places: &Places) -> Goes {
    match (places.sandbox.is_some(), places.other, recycle) {
        (_, true, _) => Goes::NotMyBin,
        (true, ..) => Goes::Sandbox,
        (.., true) => Goes::ToTheBin,
        _ => Goes::ForGood,
    }
}

/// The lines of the "Clean now?" confirmation: what each ticked suggestion removes, then where it goes.
pub fn confirm_lines(sugg: &[Suggestion], goes: Goes) -> Vec<String> {
    use crate::i18n::tr;
    let mut lines = Vec::new();
    let jobs: Vec<&Suggestion> = sugg.iter().filter(|s| will_clean(s) || s.selected && s.kind == Kind::RecycleBin && s.blocked.is_none()).collect();
    for s in &jobs {
        let n = ticked_count(s);
        let size = if s.kind == Kind::RecycleBin { s.size } else { s.selected_size() };
        lines.push(if s.kind == Kind::EmptyFolders {
            format!("•  {} — {}", tr(s.kind.title()), crate::i18n::folders(n))
        } else {
            format!("•  {} — {}, {}", tr(s.kind.title()), human(size), crate::i18n::items(n))
        });
    }
    lines.push(String::new());
    let bin = goes == Goes::ToTheBin;
    if jobs.iter().any(|s| s.kind == Kind::RecycleBin) {
        lines.push(tr("The Recycle Bin is emptied: what is in it is gone for good.").to_string());
    }
    if bin && jobs.iter().any(|s| s.kind == Kind::EmptyFolders) {
        lines.push(tr("Empty folders are removed directly: there is nothing in them to get back.").to_string());
    }
    // (nothing else ticked: nothing else to say)
    if goes != Goes::Sandbox && jobs.iter().all(|s| matches!(s.kind, Kind::RecycleBin | Kind::EmptyFolders)) {
        return lines;
    }
    lines.push(
        match goes {
            Goes::Sandbox => tr("Test mode: files in the test folder are removed for good."),
            Goes::ToTheBin => tr("Everything else goes to the Recycle Bin: you can still get it back."),
            Goes::ForGood => tr("Files are removed for good (the Recycle Bin is off in the settings)."),
            Goes::NotMyBin => tr("Files are removed for good: the Recycle Bin of this account is not yours."),
        }
        .to_string(),
    );
    // Windows deletes for good, without asking, what its Recycle Bin cannot take (see `remove`): said before
    if bin {
        lines.push(tr("What the Recycle Bin cannot take (too big for it, or on a drive without one, like a network folder) is deleted for good.").to_string());
    }
    let cloud = onedrives();
    let online = |i: &Item| i.selected && cloud.iter().any(|d| holds(d, &norm(&i.path)));
    if !cloud.is_empty() && jobs.iter().any(|s| s.kind.review() && s.items.iter().any(online)) {
        lines.push(tr("OneDrive also removes its files from your other devices.").to_string());
    }
    lines
}

/// The cleanup of one ticked suggestion (what "Clean selected" runs, on a worker thread).
pub fn clean(s: &Suggestion, recycle: bool, places: &Places) -> Outcome {
    match s.kind {
        Kind::RecycleBin => empty_bin(places),
        Kind::EmptyFolders => remove_empty(&s.to_remove(), places),
        Kind::Duplicates => remove(&duplicates_to_remove(&s.items), recycle, places),
        Kind::Large => {
            // a file written again in place since the scan keeps its id: its size and date tell; it stays (what
            // `remove` refuses or finds gone goes on to it)
            let (keep, changed): (Vec<Target>, Vec<Target>) = s
                .to_remove()
                .into_iter()
                .partition(|(p, ..)| !named_exactly(p) || std::fs::symlink_metadata(p).is_err() || s.items.iter().any(|i| &i.path == p && unchanged(i)));
            let mut out = remove(&keep, recycle, places);
            out.failed += changed.len() as u64;
            out
        }
        Kind::OldDownloads => {
            // read again just before: something saved in it since (another size, a newer date) keeps it
            let (keep, changed): (Vec<Target>, Vec<Target>) = s.to_remove().into_iter().partition(|(p, ..)| {
                !named_exactly(p) || std::fs::symlink_metadata(p).is_err() || s.items.iter().any(|i| &i.path == p && download_unchanged(i))
            });
            let mut out = remove(&keep, recycle, places);
            out.failed += changed.len() as u64;
            out
        }
        Kind::Temp | Kind::SystemTemp => {
            // measured again just before: what something wrote in since stays
            let same = |i: &&Item| std::fs::symlink_metadata(&i.path).map_or(true, |m| last_touched(&i.path, &m) == (i.size, i.mtime));
            let (keep, changed): (Vec<&Item>, Vec<&Item>) = s.items.iter().partition(same);
            let keep: Vec<Target> = keep.into_iter().map(|i| (i.path.clone(), i.size, i.id)).collect();
            let mut out = remove(&keep, recycle, places);
            out.failed += changed.len() as u64;
            out
        }
        // opened since the measure: its cache stays, as when it was already open then
        Kind::Browser(b) if running().iter().any(|r| r == b.exe()) => Outcome { failed: s.count, ..Default::default() },
        _ => remove(&s.to_remove(), recycle, places),
    }
}

/// What became of a file or folder the user chose in the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Binned {
    /// In the Recycle Bin (removed for good in the sandbox).
    Done,
    /// The Recycle Bin cannot take it (too big, a drive without one): nothing was touched.
    NoBin,
    /// In use, or Windows said no: it is still there, whole or not.
    Stays,
    /// Another file has its name now, or it is gone.
    Changed,
    /// One of those the app never removes.
    Never,
}

/// Whether the map may offer to remove `path`: not Windows nor the programs, whatever they hold, not the user's own
/// folders (Documents, Downloads, AppData…), not a folder that holds one of all those.
pub fn removable(path: &Path, places: &Places) -> bool {
    const AT_THE_ROOT: [&str; 12] = [
        "windows",
        "program files",
        "program files (x86)",
        "programdata",
        "$recycle.bin",
        "system volume information",
        "recovery",
        "boot",
        "efi",
        "$windows.~bt",
        "$windows.~ws",
        "$winreagent",
    ];
    if !allowed(path, places) || !named_exactly(path) {
        return false;
    }
    let p = norm(path);
    let mut own = places.guarded();
    let mut system = vec![places.windows.clone(), places.program_data.clone()];
    if places.sandbox.is_none() {
        system.extend(["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"].iter().filter_map(|k| env_path(k)));
        let home = env_path("USERPROFILE").unwrap_or_default();
        own.extend([home.join("AppData"), home.join(r"AppData\LocalLow")]);
        if Users::of(places).is_some_and(|u| u.other(path)) {
            return false;
        }
        let first = path.components().find_map(|c| if let std::path::Component::Normal(n) = c { Some(n.to_string_lossy().to_lowercase()) } else { None });
        if first.is_some_and(|f| AT_THE_ROOT.contains(&f.as_str())) {
            return false;
        }
    }
    !own.iter().any(|g| holds(&p, &norm(g))) && !system.iter().any(|g| holds(&norm(g), &p))
}

/// Moves one file or folder of the map to the Recycle Bin, or leaves it as it is: never deleted for good. `id` is the
/// file it was when the question was asked.
pub fn to_bin(path: &Path, id: Option<FileId>, places: &Places) -> Binned {
    if !removable(path, places) {
        return Binned::Never;
    }
    if !still(path, id) {
        return Binned::Changed;
    }
    let recycle = places.sandbox.is_none();
    if !delete(&[path], recycle, recycle) {
        return Binned::NoBin;
    }
    if std::fs::symlink_metadata(path).is_err() { Binned::Done } else { Binned::Stays }
}

/// The folders OneDrive keeps the same on the user's other devices.
fn onedrives() -> Vec<String> {
    ["OneDrive", "OneDriveCommercial", "OneDriveConsumer"].iter().filter_map(|k| env_path(k)).map(|d| norm(&d)).collect()
}

/// Whether `path` is in one of them.
pub fn synced(path: &Path) -> bool {
    let p = norm(path);
    onedrives().iter().any(|d| holds(d, &p))
}

/// Whether `path` is in the folder where programs keep their settings and their data.
pub fn programs_data(path: &Path, places: &Places) -> bool {
    let p = norm(path);
    let mut dirs = vec![places.local.clone()];
    if places.sandbox.is_none() {
        dirs.extend(env_path("USERPROFILE").map(|h| h.join("AppData")));
    }
    dirs.iter().any(|d| !d.as_os_str().is_empty() && p.starts_with(&format!("{}\\", norm(d))))
}

/// Whether a file listed from the scan is still as it was then: a file, same size, same date.
fn unchanged(i: &Item) -> bool {
    std::fs::symlink_metadata(&i.path).is_ok_and(|m| m.is_file() && m.len() == i.size && m.modified().map(filetime_of).ok() == Some(i.mtime))
}

/// The ticked copies of each duplicate group that are still as they were when compared (same size and date), minus
/// one when no unticked copy of that group is still there unchanged: the last copy is never deleted, whatever was
/// ticked (the oldest one stays). A copy changed since the comparison is not a duplicate any more: never deleted.
pub fn duplicates_to_remove(items: &[Item]) -> Vec<Target> {
    // the same file still (a folder swapped for a junction to another copy's folder leads to that copy: not this one)
    let same = |i: &Item| {
        std::fs::symlink_metadata(&i.path).is_ok_and(|m| m.is_file() && m.len() == i.size && m.modified().map(filetime_of).ok() == Some(i.mtime))
            && still(&i.path, i.id)
    };
    let mut groups: Vec<u32> = items.iter().map(|i| i.group).collect();
    groups.sort_unstable();
    groups.dedup();
    let mut out = Vec::new();
    for g in groups {
        let copies: Vec<&Item> = items.iter().filter(|i| i.group == g).collect();
        let mut ticked: Vec<&Item> = copies.iter().copied().filter(|i| i.selected && same(i)).collect();
        let kept = copies.iter().any(|i| !i.selected && same(i));
        if !kept && let Some(k) = ticked.iter().enumerate().min_by_key(|(k, i)| (i.mtime, *k)).map(|(k, _)| k) {
            ticked.remove(k);
        }
        out.extend(ticked.iter().map(|i| (i.path.clone(), i.size, i.id)));
    }
    out
}

/// Every folder of `p`, parents before children, when nothing but folders lies anywhere inside (no file, no link,
/// no junction); None otherwise.
fn empty_tree(p: &Path) -> Option<Vec<PathBuf>> {
    const REPARSE: u32 = 0x400;
    let mut dirs = vec![p.to_path_buf()];
    let mut i = 0;
    while let Some(d) = dirs.get(i).cloned() {
        let m = std::fs::symlink_metadata(&d).ok()?;
        if !m.is_dir() || m.file_attributes() & REPARSE != 0 {
            return None;
        }
        for e in std::fs::read_dir(&d).ok()? {
            dirs.push(e.ok()?.path());
        }
        i += 1;
    }
    Some(dirs)
}

/// Removes "empty folders": each is read again right now and skipped (counted as failed) unless it still holds
/// nothing but empty folders; then removed bottom-up with RemoveDirectoryW, which refuses a folder that is not
/// empty, so a file saved there meanwhile can never go with it.
fn remove_empty(paths: &[Target], places: &Places) -> Outcome {
    let mut out = Outcome::default();
    for (p, _, id) in paths {
        if !allowed(p, places) || !named_exactly(p) {
            out.refused += 1;
            continue;
        }
        if std::fs::symlink_metadata(p).is_err() {
            continue;
        }
        let ok = still(p, *id) && empty_tree(p).is_some_and(|dirs| dirs.iter().rev().all(|d| std::fs::remove_dir(d).is_ok()));
        if ok {
            out.removed += 1;
        } else {
            out.failed += 1;
        }
    }
    out
}

/// Empties the Recycle Bin (the sandbox's stand-in when testing: the real one is never touched there).
pub fn empty_bin(places: &Places) -> Outcome {
    let (size, count) = bin_size(places);
    if let Some(fake) = places.fake_bin() {
        let items: Vec<Target> = contents(&[fake]).into_iter().map(|i| (i.path, i.size, i.id)).collect();
        return remove(&items, false, places);
    }
    use windows::Win32::UI::Shell::{SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND, SHEmptyRecycleBinW};
    let ok = unsafe { SHEmptyRecycleBinW(None, windows::core::PCWSTR::null(), SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND) }.is_ok();
    let (after, left) = bin_size(places);
    Outcome { freed: size.saturating_sub(after), removed: count.saturating_sub(left), failed: if ok { 0 } else { left }, refused: 0 }
}

/// The size of a folder and how many files make it ("4 MB in 12 files"); one file alone is just its size.
pub fn size_in(bytes: u64, files: u64) -> String {
    if files == 1 { human(bytes) } else { crate::i18n::filled("{size} in {n} files", &[&human(bytes), &crate::i18n::count(files)]) }
}

/// "1.2 GB", "340 MB", "12 KB", "0 B" (decimal units, like Windows' drive bars).
pub fn human(bytes: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut u = 0;
    while v >= 1000.0 && u < U.len() - 1 {
        v /= 1000.0;
        u += 1;
    }
    let s = if u == 0 || v >= 100.0 {
        format!("{v:.0}")
    } else if v >= 10.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.2}")
    };
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    plume_ui::lang::size(plume_ui::dates::lang(crate::i18n::french()), &format!("{s} {}", U[u]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::tests::TempDir;

    fn rules(old_days: u32) -> Rules {
        // (two days from now: what a test has just made in a temp folder is old enough to go)
        Rules { alone: Alone::default(), old_days, large_bytes: 1000, running: vec![], elevated: false, now: now_filetime() + 2 * 86_400 * 10_000_000 }
    }

    /// Written, and put there, `days` ago.
    fn set_old(p: &Path, days: u64) {
        use std::os::windows::fs::{FileTimesExt, OpenOptionsExt};
        let t = SystemTime::now() - std::time::Duration::from_secs(days * 86_400);
        // (the right to set the dates, and the flag that opens a folder too)
        let f = std::fs::File::options().access_mode(0x100).custom_flags(0x0200_0000).open(p).unwrap();
        f.set_times(std::fs::FileTimes::new().set_modified(t).set_created(t)).unwrap();
    }

    /// Written `days` ago, but put there today (a copy keeps the date of the original).
    fn set_written(p: &Path, days: u64) {
        let t = SystemTime::now() - std::time::Duration::from_secs(days * 86_400);
        std::fs::File::options().write(true).open(p).unwrap().set_modified(t).unwrap();
    }

    fn ticked(kind: Kind) -> Suggestion {
        let i = Item { path: PathBuf::from(r"C:\sandbox-x\a"), size: 10, mtime: 1, dir: false, selected: true, group: 0, id: None };
        Suggestion { kind, items: vec![i], size: 10, count: 1, blocked: None, selected: true }
    }

    /// The Recycle Bin is emptied before anything is sent there: what a cleanup sends can always be got back.
    #[test]
    fn the_bin_is_emptied_before_it_receives() {
        let page = [Kind::Temp, Kind::RecycleBin, Kind::Thumbnails, Kind::OldDownloads].map(ticked);
        let kinds = |s: &[Suggestion]| s.iter().map(|s| s.kind).collect::<Vec<_>>();
        assert_eq!(kinds(&to_clean(&page)), [Kind::RecycleBin, Kind::Temp, Kind::Thumbnails, Kind::OldDownloads]);
        // (the order of the page does not matter)
        let other = [Kind::OldDownloads, Kind::Temp, Kind::RecycleBin].map(ticked);
        assert_eq!(kinds(&to_clean(&other)), [Kind::RecycleBin, Kind::OldDownloads, Kind::Temp]);
    }

    /// The list being looked at stays the same one when a measure moves the others.
    #[test]
    fn the_list_looked_at_is_followed_by_its_kind() {
        let empty = |kind| Suggestion { items: vec![], size: 0, count: 0, ..ticked(kind) };
        let old = [Kind::Temp, Kind::OldDownloads, Kind::Large].map(ticked);
        let new = [ticked(Kind::OldDownloads), ticked(Kind::Large), empty(Kind::Temp)];
        assert_eq!(place_after(&old, 1, &new), Some(0));
        assert_eq!(place_after(&old, 2, &new), Some(1));
        assert_eq!(place_after(&old, 0, &new), None, "it holds nothing any more");
        assert_eq!(place_after(&old, 9, &new), None);
        assert_eq!(place_after(&old, 1, &[]), None);
    }

    /// A file copied into Downloads today keeps the date of the original: it is not an old download.
    #[test]
    fn a_file_put_in_downloads_today_is_not_old() {
        let t = TempDir::new("olddl-copied");
        let places = Places::sandbox(&t.0);
        set_written(&t.file(r"Downloads\from-a-usb-stick.exe", 2000), 200);
        let old = t.file(r"Downloads\really-old.exe", 1000);
        set_old(&old, 200);
        // (one put there long ago and written today is not old either)
        let edited = t.file(r"Downloads\edited.docx", 500);
        set_old(&edited, 200);
        std::fs::write(&edited, b"today").unwrap();
        let today = Rules { now: now_filetime(), ..rules(90) };
        let mut s = suggest(Kind::OldDownloads, &places, None, &today);
        assert_eq!(s.items.iter().map(|i| &i.path).collect::<Vec<_>>(), [&old]);
        // and the check made just before the removal reads the same dates
        s.items[0].selected = true;
        s.selected = true;
        let out = clean(&s, false, &places);
        assert_eq!((out.removed, out.failed), (1, 0));
        assert!(!old.exists() && edited.is_file());
    }

    /// A folder unpacked or copied into Downloads today holds old files: it is not an old download.
    #[test]
    fn a_folder_put_in_downloads_today_is_not_old() {
        let t = TempDir::new("olddl-folder");
        let places = Places::sandbox(&t.0);
        set_old(&t.file(r"Downloads\unpacked-today\photo.jpg", 2000), 900);
        let old = t.file(r"Downloads\old\photo.jpg", 1000);
        for p in [&old, old.parent().unwrap()] {
            set_old(p, 900);
        }
        let s = suggest(Kind::OldDownloads, &places, None, &Rules { now: now_filetime(), ..rules(90) });
        assert_eq!(s.items.iter().map(|i| i.path.as_path()).collect::<Vec<_>>(), [old.parent().unwrap()]);
    }

    /// A file OneDrive keeps online only takes no place here: it is no old download to remove.
    #[test]
    fn a_download_that_is_only_online_is_not_offered() {
        let t = TempDir::new("olddl-online");
        let places = Places::sandbox(&t.0);
        let (here, online) = (t.file(r"Downloads\here.zip", 10), t.file(r"Downloads\online.zip", 10));
        for p in [&here, &online] {
            set_old(p, 200);
        }
        assert!(std::process::Command::new("attrib").arg("+O").arg(&online).status().unwrap().success());
        let s = suggest(Kind::OldDownloads, &places, None, &rules(90));
        assert_eq!(s.items.iter().map(|i| &i.path).collect::<Vec<_>>(), [&here]);
    }

    /// A folder something works in stays whole: a file open (even one that may be removed while open), a program started
    /// from it, a program whose current folder it is.
    #[test]
    fn a_folder_in_use_stays_whole() {
        use std::{
            os::windows::fs::OpenOptionsExt,
            process::{Command, Stdio},
        };
        let t = TempDir::new("in-use");
        let places = Places::sandbox(&t.0);
        for d in ["open", "program", "current", "idle"] {
            t.file(&format!(r"LocalAppData\Temp\{d}\data\a.pak"), 100);
            t.file(&format!(r"LocalAppData\Temp\{d}\z.pak"), 100);
        }
        let app = places.temp.join(r"program\app.exe");
        std::fs::copy(places_cmd(), &app).unwrap();
        let held = std::fs::File::options().read(true).share_mode(7).open(places.temp.join(r"open\data\a.pak")).unwrap();
        let wait = |c: &mut Command| c.arg("/k").stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
        let mut running = [wait(&mut Command::new(&app)), wait(Command::new(places_cmd()).current_dir(places.temp.join("current").join("data")))];
        std::thread::sleep(std::time::Duration::from_millis(300));
        let mut s = suggest(Kind::Temp, &places, None, &rules(90));
        assert_eq!(s.count, 4);
        s.selected = true;
        let out = clean(&s, false, &places);
        for c in &mut running {
            let _ = c.kill();
            let _ = c.wait();
        }
        drop(held);
        for d in ["open", "program", "current"] {
            for f in [r"data\a.pak", "z.pak"] {
                assert!(places.temp.join(d).join(f).is_file(), "{d}\\{f} went while the folder was in use");
            }
        }
        assert!(!places.temp.join("idle").exists());
        assert_eq!((out.removed, out.failed, out.freed), (1, 3, 200));
        // once nothing uses them, they go; a file that is read-only too
        let mut p = std::fs::metadata(places.temp.join(r"open\z.pak")).unwrap().permissions();
        p.set_readonly(true);
        std::fs::set_permissions(places.temp.join(r"open\z.pak"), p).unwrap();
        assert_eq!(clean(&s, false, &places).removed, 3);
    }

    fn places_cmd() -> PathBuf {
        env_path("SystemRoot").unwrap().join(r"System32\cmd.exe")
    }

    /// The user's own folders are not "empty folders" to remove, even when they hold nothing, nor is one that holds them.
    #[test]
    fn the_users_own_folders_are_never_empty_folders() {
        let t = TempDir::new("own-empty");
        let mut places = Places::sandbox(&t.0);
        places.downloads = t.0.join(r"Moved\Downloads");
        std::fs::create_dir_all(&places.downloads).unwrap();
        std::fs::create_dir_all(t.0.join(r"Projects\empty")).unwrap();
        t.file(r"Projects\notes.txt", 5);
        let tree = scan::scan(&t.0, 2, &scan::Progress::default());
        let s = suggest(Kind::EmptyFolders, &places, Some(&tree), &rules(90));
        assert_eq!(s.items.iter().map(|i| &i.path).collect::<Vec<_>>(), [&t.0.join(r"Projects\empty")]);
    }

    /// What a cleanup removed leaves the scan: it is offered no more, and weighs nothing in the map.
    #[test]
    fn what_was_cleaned_leaves_the_scan() {
        let t = TempDir::new("cleaned-leaves");
        let places = Places::sandbox(&t.0);
        t.file(r"Videos\a.mkv", 5000);
        t.file(r"Videos\b.mkv", 4000);
        std::fs::create_dir_all(t.0.join(r"Videos\empty\deeper")).unwrap();
        let mut tree = scan::scan(&t.0, 2, &scan::Progress::default());
        let mut jobs = [Kind::Large, Kind::EmptyFolders].map(|k| suggest(k, &places, Some(&tree), &rules(90)));
        for s in jobs.iter_mut() {
            s.selected = true;
            s.items[0].selected = true;
            clean(s, false, &places);
        }
        assert_eq!(gone(&jobs, &tree).len(), 2);
        for n in gone(&jobs, &tree) {
            tree.forget(n);
        }
        let large = suggest(Kind::Large, &places, Some(&tree), &rules(90));
        assert_eq!(large.items.iter().map(|i| i.path.file_name().unwrap()).collect::<Vec<_>>(), ["b.mkv"]);
        assert_eq!((suggest(Kind::EmptyFolders, &places, Some(&tree), &rules(90)).count, tree.node(0).size), (0, 4000));
    }

    /// What the user asked never to be suggested is not, nor what is in it, nor a folder it is in; the rest still is.
    #[test]
    fn what_is_left_alone_is_never_suggested() {
        let t = TempDir::new("alone");
        let places = Places::sandbox(&t.0);
        for f in [r"VMs\work.vhdx", r"VMs2\old.vhdx", r"Videos\a.mkv", r"Videos\keep\b.mkv"] {
            t.file(f, 5000);
        }
        let old = t.file(r"Downloads\project\notes\a.txt", 10);
        for p in [&old, old.parent().unwrap(), &t.0.join(r"Downloads\project")] {
            set_old(p, 200);
        }
        std::fs::create_dir_all(t.0.join(r"Projects\empty\deeper")).unwrap();
        std::fs::create_dir_all(t.0.join(r"Projects\unused")).unwrap();
        let tree = scan::scan(&t.0, 2, &scan::Progress::default());
        let upper = |rel: &str| t.0.join(rel).to_string_lossy().to_uppercase();
        let r = Rules {
            alone: Alone::new(&[upper("VMs") + "\\", upper(r"Videos\keep\b.mkv"), upper(r"Downloads\project\notes"), upper(r"Projects\empty\deeper")]),
            ..rules(90)
        };
        let names = |k| {
            suggest(k, &places, Some(&tree), &r).items.iter().map(|i| i.path.strip_prefix(&t.0).unwrap().to_string_lossy().into_owned()).collect::<Vec<_>>()
        };
        assert_eq!(names(Kind::Large), [r"VMs2\old.vhdx", r"Videos\a.mkv"]);
        assert_eq!(names(Kind::OldDownloads), Vec::<String>::new());
        assert_eq!(names(Kind::EmptyFolders), [r"Projects\unused"]);
        assert_eq!(duplicate_candidates(&tree, 1000, &places, &r.alone).len(), 2);
        assert!(r.alone.is(&t.0.join("vms")) && !r.alone.is(&t.0.join(r"VMs\work.vhdx")) && r.alone.holds(&t.0.join(r"VMs\work.vhdx")));
        assert!(!r.alone.holds(&t.0.join("Videos")) && r.alone.keeps(&t.0.join("Videos")) && !Alone::default().keeps(&t.0));
    }

    /// Asked while a list is shown: it leaves it at once, and a copy left alone is no duplicate.
    #[test]
    fn what_is_left_alone_leaves_the_list_shown() {
        let copy = |d: &str, size| (PathBuf::from(format!(r"C:\sandbox-x\{d}\a.bin")), size, 1);
        let mut s = with_duplicates(&[vec![copy("A", 100), copy("B", 100)], vec![copy("C", 30), copy("D", 30), copy("E", 30)]]);
        s.selected = true;
        s.items.iter_mut().for_each(|i| i.selected = i.group == 0);
        Alone::new(&[r"C:\sandbox-x\Z".into()]).leave(&mut s);
        assert_eq!((s.count, s.size, s.selected), (5, 160, true));
        Alone::new(&[r"C:\sandbox-x\B".into(), r"C:\sandbox-x\E\a.bin".into()]).leave(&mut s);
        assert_eq!(s.items.iter().map(|i| i.path.parent().unwrap().file_name().unwrap()).collect::<Vec<_>>(), ["C", "D"]);
        assert_eq!((s.count, s.size, s.selected), (2, 30, false));
    }

    /// Only the bin to empty, or a list ticked with nothing picked in it: the question speaks of nothing else.
    #[test]
    fn the_question_only_says_what_will_happen() {
        use crate::i18n::tr;
        let lines = confirm_lines(&[ticked(Kind::RecycleBin)], Goes::ToTheBin);
        assert!(lines.iter().any(|l| l == tr("The Recycle Bin is emptied: what is in it is gone for good.")));
        assert!(!lines.iter().any(|l| l == tr("Everything else goes to the Recycle Bin: you can still get it back.")), "{lines:?}");
        let mut none = ticked(Kind::Large);
        none.items[0].selected = false;
        let lines = confirm_lines(&[ticked(Kind::Temp), none], Goes::ToTheBin);
        assert_eq!(lines.iter().filter(|l| l.starts_with('•')).count(), 1, "{lines:?}");
        assert!(lines.iter().any(|l| l == tr("Everything else goes to the Recycle Bin: you can still get it back.")));
    }

    /// Started with the rights of another account: only Windows' own files, and for good (its bin is not the person's).
    #[test]
    fn another_account_only_cleans_windows_files() {
        let home = own_home().unwrap();
        assert!(same_folder(&home, Path::new(&format!("{}\\", home.display().to_string().to_uppercase()))));
        assert!(!same_folder(&home, &home.parent().unwrap().join("someone else")));
        let mine = Places::sandbox(Path::new(r"C:\sandbox-x"));
        let other = Places { other: true, ..mine.clone() };
        assert_eq!(kinds(&mine), ALL);
        assert_eq!(kinds(&other), [Kind::SystemTemp, Kind::SystemDumps, Kind::UpdateLeftovers]);
        assert_eq!((goes(true, &mine), goes(true, &other)), (Goes::Sandbox, Goes::NotMyBin));
        let real = Places { sandbox: None, ..mine };
        assert_eq!((goes(true, &real), goes(false, &real)), (Goes::ToTheBin, Goes::ForGood));
    }

    #[test]
    fn the_files_of_the_other_users_are_told_from_the_rest() {
        let u = Users { all: r"c:\users".into(), mine: r"c:\users\ann".into(), shared: r"c:\users\public".into() };
        for theirs in [r"C:\Users\Bob", r"C:\Users\bob\Documents\a.txt", r"C:\Users\Anna\a.txt", r"C:\Users\Default\x"] {
            assert!(u.other(Path::new(theirs)), "{theirs}");
        }
        for not in [r"C:\Users", r"C:\Users\Ann", r"C:\Users\Ann\Videos\a.mp4", r"C:\Users\Public\a.mp4", r"C:\Users2\Bob", r"D:\Bob"] {
            assert!(!u.other(Path::new(not)), "{not}");
        }
    }

    /// The space shown is the one of the drive that gains the most.
    #[test]
    fn the_space_shown_is_the_one_of_the_drive_that_gains() {
        let places = Places::sandbox(Path::new(r"C:\sandbox-x"));
        assert_eq!(main_drive(&[], &places), (PathBuf::from(r"C:\"), 0));
        assert_eq!(main_drive(&[ticked(Kind::Temp)], &places), (PathBuf::from(r"C:\"), 10));
        let mut films = ticked(Kind::Large);
        films.items[0].path = PathBuf::from(r"d:\Films\a.mkv");
        films.items[0].size = 500;
        films.items.push(Item { path: PathBuf::from(r"D:\Films\b.mkv"), selected: false, ..films.items[0].clone() });
        assert_eq!(main_drive(&[ticked(Kind::Temp), films.clone()], &places), (PathBuf::from(r"D:\"), 500));
        films.items[0].size = 10;
        assert_eq!(main_drive(&[ticked(Kind::Temp), films], &places), (PathBuf::from(r"C:\"), 10));
    }

    /// A browser opened since the measure keeps its cache, and the result says so. (The variables are those of the whole
    /// program, so the test starts itself again, alone, with them.)
    #[test]
    fn a_browser_opened_since_the_measure_keeps_its_cache() {
        const ALONE: &str = "PLUME_CLEAN_TEST_ALONE";
        if std::env::var_os(ALONE).is_none() {
            let t = TempDir::new("browser-opened");
            let out = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "clean::tests::a_browser_opened_since_the_measure_keeps_its_cache", "--nocapture"])
                .env(ALONE, "1")
                .env("PLUME_CLEAN_SANDBOX", &t.0)
                .env("PLUME_CLEAN_SANDBOX_RUNNING", "chrome.exe")
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
            assert!(out.status.success() && said.contains("1 passed"), "{said}");
            return;
        }
        let places = Places::current();
        let sandbox = places.sandbox.clone().unwrap();
        let put = |rel: &str| {
            let p = sandbox.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, [0u8; 100]).unwrap();
            p
        };
        let chrome = put(r"LocalAppData\Google\Chrome\User Data\Default\Cache\f_0001");
        let edge = put(r"LocalAppData\Microsoft\Edge\User Data\Default\Cache\f_0001");
        // measured while both were closed
        let closed = |b| Suggestion { selected: true, ..suggest(Kind::Browser(b), &places, None, &rules(90)) };
        let (c, e) = (closed(Browser::Chrome), closed(Browser::Edge));
        assert!(c.blocked.is_none() && c.count == 1 && e.count == 1);
        assert_eq!(clean(&c, false, &places), Outcome { failed: 1, ..Default::default() });
        assert!(chrome.is_file());
        assert_eq!(clean(&e, false, &places).removed, 1);
        assert!(!edge.exists());
    }

    /// By hand only (it uses the real Recycle Bin): PLUME_CLEAN_BIN_TEST holds two folders of a test, "with a bin;without".
    #[test]
    #[ignore]
    fn one_file_without_a_bin_does_not_cost_the_others() {
        let v = std::env::var("PLUME_CLEAN_BIN_TEST").unwrap();
        let (with, without) = v.split_once(';').unwrap();
        let make = |d: &str, n: &str| {
            let p = Path::new(d).join(n);
            std::fs::write(&p, b"plume test").unwrap();
            p
        };
        let (a, b, c) = (make(with, "plume-clean-a.txt"), make(without, "plume-clean-b.txt"), make(with, "plume-clean-c.txt"));
        assert!(!delete(&[&a, &b, &c], true, true));
        assert!(a.exists() && b.exists() && c.exists(), "nothing leaves when one cannot go to the bin");
        assert!(delete(&[&a, &c], true, true));
        assert!(!a.exists() && !c.exists());
        std::fs::remove_file(b).unwrap();
    }

    /// What was touched in the last 24 hours stays in the temp folder: by its date, by the newest file of a folder, by
    /// the day it was put there; and so does what something wrote in since the measure.
    #[test]
    fn a_temporary_file_of_today_stays() {
        let t = TempDir::new("temp-today");
        let places = Places::sandbox(&t.0);
        let days = |n: u64| Rules { now: now_filetime() + n * 86_400 * 10_000_000, ..rules(90) };
        let old = t.file(r"LocalAppData\Temp\old.tmp", 10);
        t.file(r"LocalAppData\Temp\unpacked\setup.dll", 20);
        // its own date is old: it was put there today all the same
        set_written(&old, 400);
        assert_eq!(suggest(Kind::Temp, &places, None, &days(0)).count, 0);
        assert_eq!(suggest(Kind::Temp, &places, None, &days(2)).count, 2);
        // a file written today deep in a folder keeps the whole folder
        let deep = t.file(r"LocalAppData\Temp\job\a\b.tmp", 30);
        let in_three_days = SystemTime::now() + std::time::Duration::from_secs(3 * 86_400);
        std::fs::File::options().write(true).open(&deep).unwrap().set_modified(in_three_days).unwrap();
        let mut s = suggest(Kind::Temp, &places, None, &days(2));
        assert_eq!(s.count, 2);
        // written in since the measure
        t.file(r"LocalAppData\Temp\unpacked\late.dll", 5);
        s.selected = true;
        let out = clean(&s, true, &places);
        assert_eq!((out.removed, out.failed), (1, 1));
        assert!(!old.exists() && places.temp.join(r"unpacked\setup.dll").is_file() && deep.is_file());
    }

    /// Paths longer than 260 characters are listed, and go like the others.
    #[test]
    fn long_paths_go_too() {
        let t = TempDir::new("long");
        let places = Places::sandbox(&t.0);
        let deep = places.temp.join("d").join("x".repeat(120)).join("y".repeat(120)).join("z".repeat(60));
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("a.tmp"), [0u8; 100]).unwrap();
        let mut s = suggest(Kind::Temp, &places, None, &rules(90));
        assert_eq!((s.count, s.size), (1, 100));
        s.selected = true;
        let out = clean(&s, true, &places);
        assert_eq!((out.removed, out.failed, out.freed), (1, 0, 100));
        // and one chosen by its own long path
        std::fs::create_dir_all(&deep).unwrap();
        let file = deep.join("b.tmp");
        std::fs::write(&file, [0u8; 100]).unwrap();
        assert_eq!(remove(&[(file.clone(), 100, file_id(&file))], false, &places).removed, 1);
        assert_eq!(to_bin(&places.temp.join("d"), file_id(&places.temp.join("d")), &places), Binned::Done);
    }

    /// What the map never offers to remove, on this very PC (nothing is touched: only the answer is read).
    #[test]
    fn the_map_never_removes_windows_programs_or_the_folders_of_the_user() {
        let real = Places::real();
        let home = env_path("USERPROFILE").unwrap();
        for never in [
            PathBuf::from(r"C:\"),
            real.windows.clone(),
            real.windows.join(r"System32\drivers\etc\hosts"),
            env_path("ProgramFiles").unwrap().join("Some app"),
            real.program_data.join("Some app"),
            home.parent().unwrap().to_path_buf(),
            home.clone(),
            home.parent().unwrap().join("Someone else"),
            home.parent().unwrap().join(r"Someone else\Documents\thesis.docx"),
            home.join("AppData"),
            home.join(r"AppData\Roaming"),
            real.local.clone(),
            real.downloads.clone(),
            PathBuf::from(r"D:\Windows\explorer.exe"),
            PathBuf::from(r"D:\System Volume Information"),
            PathBuf::from(r"D:\folder.\a.txt"),
        ] {
            assert!(!removable(&never, &real), "{}", never.display());
        }
        for d in known_folders() {
            assert!(!removable(&d, &real), "{}", d.display());
        }
        for yes in [
            real.downloads.join("old.iso"),
            home.join(r"Videos\Holiday\a.mp4"),
            real.local.join(r"Game\cache"),
            home.parent().unwrap().join(r"Public\Videos\a.mp4"),
            PathBuf::from(r"D:\Games\Old"),
        ] {
            assert!(removable(&yes, &real), "{}", yes.display());
        }
    }

    #[test]
    fn one_thing_of_the_map_goes_and_only_it() {
        use std::os::windows::fs::OpenOptionsExt;
        let t = TempDir::new("to-bin");
        let places = Places::sandbox(&t.0);
        let (a, b) = (t.file(r"Films\a.mp4", 10), t.file(r"Films\b.mp4", 10));
        let id = file_id(&a);
        // another file took its name since the question
        std::fs::rename(&a, t.0.join("elsewhere.mp4")).unwrap();
        std::fs::write(&a, b"new").unwrap();
        assert_eq!(to_bin(&a, id, &places), Binned::Changed);
        assert_eq!(std::fs::read(&a).unwrap(), b"new");
        // open in a program
        let held = std::fs::File::options().read(true).share_mode(1).open(&a).unwrap();
        assert_eq!(to_bin(&a, file_id(&a), &places), Binned::Stays);
        drop(held);
        assert_eq!(to_bin(&a, file_id(&a), &places), Binned::Done);
        assert!(!a.exists() && b.exists());
        // outside the test folder
        assert_eq!(to_bin(&std::env::temp_dir(), file_id(&std::env::temp_dir()), &places), Binned::Never);
    }

    #[test]
    fn human_sizes() {
        assert_eq!(human(0), "0 B");
        assert_eq!(human(999), "999 B");
        assert_eq!(human(1_500), "1.5 KB");
        assert_eq!(human(12_340_000), "12.3 MB");
        assert_eq!(human(2_000_000_000), "2 GB");
        assert_eq!(human(476_000_000_000), "476 GB");
        assert_eq!(size_in(4_000_000, 12), "4 MB in 12 files");
        assert_eq!(size_in(4_000_000, 1), "4 MB");
    }

    #[test]
    fn protected_paths() {
        let root = Path::new(r"C:\");
        assert!(protected(Path::new(r"C:\Windows\Temp\x"), root));
        assert!(protected(Path::new(r"C:\Users\a\AppData\Local\x"), root));
        assert!(protected(Path::new(r"C:\code\proj\.git\refs\tags"), root));
        assert!(!protected(Path::new(r"C:\Users\a\Videos\big.mkv"), root));
        // relative to the scanned folder: a scan of AppData itself still protects
        assert!(protected(Path::new(r"D:\scan\Program Files\x"), Path::new(r"D:\scan")));
    }

    #[test]
    fn allowed_paths() {
        let real = Places::real();
        assert!(!allowed(Path::new(r"C:\"), &real));
        assert!(!allowed(Path::new(r"C:\Windows"), &real));
        assert!(!allowed(Path::new("relative"), &real));
        assert!(!allowed(&real.local, &real));
        if let Some(pf) = env_path("ProgramFiles") {
            assert!(!allowed(&pf, &real));
        }
        let sb = Places::sandbox(Path::new(r"C:\sandbox-x"));
        assert!(allowed(Path::new(r"C:\sandbox-x\Temp\a.tmp"), &sb));
        assert!(!allowed(Path::new(r"C:\sandbox-x"), &sb));
        assert!(!allowed(Path::new(r"C:\Users\someone\file.txt"), &sb));
    }

    #[test]
    fn sandbox_cleanup_and_rules() {
        let t = TempDir::new("sandbox");
        let places = Places::sandbox(&t.0);
        t.file(r"LocalAppData\Temp\a.tmp", 1000);
        t.file(r"LocalAppData\Temp\sub\b.tmp", 3000);
        t.file(r"LocalAppData\Microsoft\Edge\User Data\Default\Cache\Cache_Data\f_0001", 5000);
        t.file(r"LocalAppData\Microsoft\Windows\Explorer\thumbcache_256.db", 700);
        t.file(r"LocalAppData\Microsoft\Windows\Explorer\iconcache_16.db", 99);
        t.file(r"Windows\SoftwareDistribution\Download\kb.cab", 4000);
        t.file(r"RecycleBin\deleted.txt", 300);
        let old = t.file(r"Downloads\old-setup.exe", 2000);
        t.file(r"Downloads\new.pdf", 10);
        set_old(&old, 400);
        let unpacked = t.file(r"Downloads\unpacked\readme.txt", 30);
        set_old(&unpacked, 200);
        set_old(unpacked.parent().unwrap(), 200);
        t.file(r"Downloads\fresh\a.txt", 30);
        let r = rules(90);

        let temp = suggest(Kind::Temp, &places, None, &r);
        assert_eq!((temp.size, temp.count, temp.blocked.clone()), (4000, 2, None));
        assert!(!temp.selected);

        let edge = suggest(Kind::Browser(Browser::Edge), &places, None, &r);
        assert_eq!(edge.size, 5000);
        let open = Rules { running: vec!["msedge.exe".into()], ..rules(90) };
        assert_eq!(suggest(Kind::Browser(Browser::Edge), &places, None, &open).blocked, Some(Blocked::Close("Microsoft Edge")));

        let thumbs = suggest(Kind::Thumbnails, &places, None, &r);
        assert_eq!((thumbs.size, thumbs.count), (700, 1));

        let update = suggest(Kind::UpdateLeftovers, &places, None, &r);
        assert_eq!((update.size, update.blocked.clone()), (4000, Some(Blocked::Admin)));

        let old_dl = suggest(Kind::OldDownloads, &places, None, &r);
        assert_eq!(old_dl.items.len(), 2);
        assert!(old_dl.items[0].path.ends_with("old-setup.exe") && !old_dl.items[0].selected);
        assert!(old_dl.items[1].path.ends_with("unpacked") && old_dl.items[1].dir);

        assert_eq!(suggest(Kind::Large, &places, None, &r).blocked, Some(Blocked::NeedScan));
        assert_eq!(suggest(Kind::RecycleBin, &places, None, &r).size, 300);

        // the cleanup: everything in the temp folder goes, the folder stays
        let mut temp = temp;
        temp.selected = true;
        assert_eq!(temp.selected_size(), 4000);
        let out = remove(&temp.to_remove(), true, &places);
        assert_eq!((out.freed, out.removed, out.failed), (4000, 2, 0));
        assert!(places.temp.is_dir() && std::fs::read_dir(&places.temp).unwrap().next().is_none());

        let bin = empty_bin(&places);
        assert_eq!(bin.freed, 300);

        // nothing outside the sandbox, even if asked
        let outside = std::env::temp_dir().join(format!("plume-clean-outside-{}", std::process::id()));
        std::fs::write(&outside, b"keep").unwrap();
        let out = remove(&[(outside.clone(), 4, file_id(&outside))], false, &places);
        assert_eq!(out.refused, 1);
        assert!(outside.exists());
        let _ = std::fs::remove_file(outside);
    }

    /// C1: a temp folder that is a drive root, the profile, a known folder or anything not clearly a temp folder
    /// offers nothing to delete.
    #[test]
    fn bad_temp_folder_offers_nothing() {
        let t = TempDir::new("badtemp");
        t.file(r"Documents\thesis.docx", 100);
        t.file(r"LocalAppData\Temp\a.tmp", 10);
        t.file(r"LocalAppData\keep.db", 10);
        t.file(r"Work\notes.txt", 10);
        let r = rules(90);
        for bad in [t.0.clone(), t.0.join("LocalAppData"), t.0.join("Work"), t.0.join("Documents"), t.0.join("Downloads")] {
            let mut places = Places::sandbox(&t.0);
            places.temp = bad.clone();
            let s = suggest(Kind::Temp, &places, None, &r);
            assert_eq!(s.count, 0, "temp = {} must offer nothing", bad.display());
            assert!(s.to_remove().is_empty());
        }
        let good = suggest(Kind::Temp, &Places::sandbox(&t.0), None, &r);
        assert_eq!(good.count, 1);
    }

    #[test]
    fn temp_folder_rule() {
        let g: Vec<PathBuf> =
            [r"C:\Users\a", r"C:\Users\a\Documents", r"C:\Users\a\AppData\Local", r"C:\Windows", r"D:\Data\Pictures"].iter().map(PathBuf::from).collect();
        for ok in [r"C:\Users\a\AppData\Local\Temp", r"C:\Users\a\AppData\Local\Temp\2", r"D:\Temp", r"R:\TMP\", r"C:\Windows\Temp"] {
            assert!(temp_folder_ok(Path::new(ok), &g), "{ok} is a temp folder");
        }
        for bad in [
            r"D:\",
            r"C:\",
            r"\\server\share",
            r"\\server\share\",
            r"C:\Users\a",
            r"c:\users\A\",
            r"C:\Users\a\Documents",
            r"C:\Users\a\AppData\Local",
            r"C:\Users\a\AppData",
            r"C:\Users",
            r"C:\Windows",
            r"D:\Data",
            r"D:\Scratch",
            r"D:\Temp\..\Data",
            r"C:\Users\a\Documents\Temp\..",
            r"D:\Temp\work",
            "relative\\Temp",
            "",
        ] {
            assert!(!temp_folder_ok(Path::new(bad), &g), "{bad} must be refused");
        }
        // a folder named Temp that holds a known folder is refused too
        let inside: Vec<PathBuf> = vec![PathBuf::from(r"E:\Temp\Users\a")];
        assert!(!temp_folder_ok(Path::new(r"E:\Temp"), &inside));
        // the real places of this PC: the real temp folder passes, a drive root or the profile never does
        let real = Places::real();
        let guarded = real.guarded();
        assert!(!temp_folder_ok(Path::new(r"C:\"), &guarded));
        if let Some(local) = env_path("LOCALAPPDATA") {
            assert!(temp_folder_ok(&local.join("Temp"), &guarded), "the usual temp folder still works");
        }
        if let Some(home) = env_path("USERPROFILE") {
            assert!(!temp_folder_ok(&home, &guarded));
            assert!(!temp_folder_ok(&home.join("Documents"), &guarded));
        }
    }

    /// C2: an "empty folder" that got content after the scan is kept, with its content.
    #[test]
    fn empty_folder_that_got_content_is_kept() {
        let t = TempDir::new("emptyagain");
        std::fs::create_dir_all(t.0.join(r"Projects\empty\deeper")).unwrap();
        std::fs::create_dir_all(t.0.join(r"Projects\stays_empty\inner")).unwrap();
        t.file(r"Projects\notes.txt", 5);
        let tree = scan::scan(&t.0, 4, &scan::Progress::default());
        let places = Places::sandbox(&t.0);
        let mut s = suggest(Kind::EmptyFolders, &places, Some(&tree), &rules(90));
        assert_eq!(s.items.len(), 2);
        for i in s.items.iter_mut() {
            i.selected = true;
        }
        s.selected = true;
        // (in 1.7.0 the window never got here: ticked empty folders weigh 0 bytes, and "Clean selected" skips every
        // suggestion whose ticked size is 0)
        assert_eq!(s.selected_size(), 0);
        // after the scan, a file is saved deep inside one of them
        let saved = t.file(r"Projects\empty\deeper\report.docx", 50);
        let out = clean(&s, false, &places);
        assert!(saved.is_file(), "a file saved there after the scan is never deleted");
        assert!(!t.0.join(r"Projects\stays_empty").exists(), "the folder still empty goes");
        assert_eq!((out.removed, out.failed), (1, 1));
    }

    /// Ticked empty folders (0 bytes) are cleaned: "Clean selected" takes them, the clean step removes the ones
    /// still empty and keeps any that got content. Another kind that weighs 0 bytes still does nothing.
    #[test]
    fn ticked_empty_folders_are_cleaned() {
        let t = TempDir::new("emptyticked");
        std::fs::create_dir_all(t.0.join(r"Projects\old\deeper")).unwrap();
        std::fs::create_dir_all(t.0.join(r"Projects\unused")).unwrap();
        std::fs::create_dir_all(t.0.join(r"Projects\filled")).unwrap();
        std::fs::create_dir_all(t.0.join(r"Projects\not_ticked")).unwrap();
        t.file(r"Projects\notes.txt", 5);
        let zero = t.file(r"LocalAppData\Temp\zero.tmp", 0);
        let tree = scan::scan(&t.0, 4, &scan::Progress::default());
        let places = Places::sandbox(&t.0);
        let r = rules(90);
        let mut empty = suggest(Kind::EmptyFolders, &places, Some(&tree), &r);
        assert_eq!(empty.items.len(), 4);
        for i in empty.items.iter_mut() {
            i.selected = !i.path.ends_with("not_ticked");
        }
        empty.selected = true;
        // a suggestion of another kind ticked, weighing 0 bytes
        let mut temp = suggest(Kind::Temp, &places, None, &r);
        assert_eq!((temp.size, temp.count), (0, 1));
        temp.selected = true;
        let sugg = vec![empty.clone(), temp];
        assert!(ready(&sugg), "the Clean button works with only empty folders ticked");
        let jobs = to_clean(&sugg);
        assert_eq!(jobs.iter().map(|s| s.kind).collect::<Vec<_>>(), [Kind::EmptyFolders]);
        // meanwhile a file is saved into one of them
        let saved = t.file(r"Projects\filled\new.docx", 9);
        let mut out = Outcome::default();
        for s in &jobs {
            out.add(&clean(s, true, &places));
        }
        assert_eq!((out.removed, out.failed), (2, 1));
        assert!(!t.0.join(r"Projects\old").exists() && !t.0.join(r"Projects\unused").exists());
        assert!(saved.is_file() && t.0.join(r"Projects\not_ticked").is_dir() && zero.is_file());
        // nothing ticked inside: nothing to do
        let mut none = empty;
        for i in none.items.iter_mut() {
            i.selected = false;
        }
        assert!(!ready(&[none.clone()]) && to_clean(&[none]).is_empty());
    }

    /// C3: whatever is ticked, the clean step itself keeps one copy of each duplicate group.
    #[test]
    fn last_copy_of_a_duplicate_group_is_kept() {
        let t = TempDir::new("lastcopy");
        let mk = |rel: &str, n: usize| {
            let p = t.file(rel, n);
            let m = std::fs::metadata(&p).unwrap();
            (p, m.len(), filetime_of(m.modified().unwrap()))
        };
        let (a, b, c, d, e, f) =
            (mk(r"A\photo.jpg", 100), mk(r"B\photo.jpg", 100), mk(r"C\x.bin", 70), mk(r"D\x.bin", 70), mk(r"E\y.bin", 30), mk(r"F\y.bin", 30));
        let mut s = with_duplicates(&[vec![a.clone(), b.clone()], vec![c.clone(), d.clone()], vec![e.clone(), f.clone()]]);
        let (a, b, c, d, e, f) = (a.0, b.0, c.0, d.0, e.0, f.0);
        // "Tick all", then one copy of the second group unticked
        for i in s.items.iter_mut() {
            i.selected = true;
        }
        s.items.iter_mut().find(|i| i.path == d).unwrap().selected = false;
        // the unticked copy of the third group was deleted elsewhere since: the ticked one is now the last one
        s.items.iter_mut().find(|i| i.path == f).unwrap().selected = false;
        std::fs::remove_file(&f).unwrap();
        s.selected = true;
        let places = Places::sandbox(&t.0);
        let _ = clean(&s, false, &places);
        assert!(a.is_file() || b.is_file(), "one copy of the first group stays");
        assert!(!c.is_file() && d.is_file(), "a ticked copy with another left goes");
        assert!(e.is_file(), "the only copy left is never deleted");
    }

    /// C4: a copy changed since the comparison is not a duplicate any more: neither deleted, nor counted as the copy
    /// that stays.
    #[test]
    fn duplicates_changed_since_the_comparison_are_kept() {
        let t = TempDir::new("changedcopy");
        let info = |p: &Path| {
            let m = std::fs::metadata(p).unwrap();
            (m.len(), filetime_of(m.modified().unwrap()))
        };
        let mk = |rel: &str| {
            let p = t.file(rel, 40);
            let (size, mtime) = info(&p);
            (p, size, mtime)
        };
        let (a, b, c, d) = (mk(r"A\doc.txt"), mk(r"B\doc.txt"), mk(r"C\pic.png"), mk(r"D\pic.png"));
        // the scan records the very same size and date as the check reads (else no duplicate could ever go)
        let tree = scan::scan(&t.0, 4, &scan::Progress::default());
        let found = duplicate_candidates(&tree, 1, &Places::sandbox(&t.0), &Alone::default());
        assert_eq!(found.len(), 4);
        for (p, size, mtime) in found {
            assert_eq!((size, mtime), info(&p), "{}", p.display());
        }
        let mut s = with_duplicates(&[vec![a.clone(), b.clone()], vec![c.clone(), d.clone()]]);
        for i in s.items.iter_mut() {
            i.selected = i.path == b.0 || i.path == d.0;
        }
        s.selected = true;
        // after the comparison: the ticked copy B becomes a working document, the kept copy C is edited
        std::fs::write(&b.0, b"edited, now different").unwrap();
        std::fs::write(&c.0, b"also edited").unwrap();
        set_old(&c.0, 1);
        let _ = clean(&s, false, &Places::sandbox(&t.0));
        assert!(b.0.is_file(), "a ticked copy changed since is not deleted");
        assert!(d.0.is_file(), "the kept copy changed: D is now the only copy of that content");
        assert!(a.0.is_file() && c.0.is_file());
    }

    #[test]
    fn scan_based_rules() {
        let t = TempDir::new("scanrules");
        t.file(r"Videos\big.mkv", 5000);
        t.file(r"Videos\small.txt", 10);
        t.file(r"AppData\Local\huge.bin", 9000);
        std::fs::create_dir_all(t.0.join(r"Projects\empty\deeper")).unwrap();
        std::fs::create_dir_all(t.0.join(r"Projects\.git\refs")).unwrap();
        let tree = scan::scan(&t.0, 4, &scan::Progress::default());
        let r = rules(90);
        let large = suggest(Kind::Large, &PathsOnly::places(&t.0), Some(&tree), &r);
        assert_eq!(large.items.len(), 1, "AppData is left out");
        assert!(large.items[0].path.ends_with("big.mkv"));
        let empty = suggest(Kind::EmptyFolders, &PathsOnly::places(&t.0), Some(&tree), &r);
        assert_eq!(empty.items.len(), 1);
        assert!(empty.items[0].path.ends_with("empty"));

        let mut d = with_duplicates(&[vec![(t.0.join("a"), 10, 1), (t.0.join("b"), 10, 2), (t.0.join("c"), 10, 3)]]);
        assert_eq!(d.size, 20);
        keep_oldest(&mut d.items);
        assert_eq!(d.items.iter().map(|i| i.selected).collect::<Vec<_>>(), [false, true, true]);
        d.selected = true;
        assert_eq!(d.selected_size(), 20);
    }

    /// A junction `link` to `target` (mklink /J needs no administrator rights).
    fn junction(link: &Path, target: &Path) {
        std::fs::create_dir_all(link.parent().unwrap()).unwrap();
        let ok = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .stdout(std::process::Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        assert!(ok, "junction {} -> {}", link.display(), target.display());
    }

    /// Folders outside the sandbox, holding files that must survive every cleanup of the sandbox.
    fn outside(tag: &str) -> TempDir {
        let o = TempDir::new(&format!("{tag}-outside"));
        o.file("keep.txt", 11);
        o.file(r"deep\keep2.txt", 12);
        o.file("a.tmp", 13);
        o
    }

    fn outside_intact(o: &TempDir) {
        for f in ["keep.txt", r"deep\keep2.txt", "a.tmp"] {
            assert!(o.0.join(f).is_file(), "{} outside the cleanup place was deleted", o.0.join(f).display());
        }
    }

    /// Links and junctions inside a cleanup place: the link goes, never what it points to (IFileOperation does not
    /// follow them, checked here so it stays true): a junction in Temp, one inside a folder of Temp, a folder of Temp
    /// swapped for a junction after the measure, an old junction in Downloads.
    #[test]
    fn links_inside_places_are_removed_not_followed() {
        let r = rules(90);
        // right inside Temp
        let t = TempDir::new("link1");
        let o = outside("link1");
        let places = Places::sandbox(&t.0);
        t.file(r"LocalAppData\Temp\a.tmp", 10);
        junction(&places.temp.join("link"), &o.0);
        let mut s = suggest(Kind::Temp, &places, None, &r);
        s.selected = true;
        let _ = clean(&s, false, &places);
        assert!(std::fs::symlink_metadata(places.temp.join("link")).is_err(), "the junction itself goes");
        outside_intact(&o);
        // inside a folder of Temp
        let t = TempDir::new("link2");
        let o = outside("link2");
        let places = Places::sandbox(&t.0);
        t.file(r"LocalAppData\Temp\sub\b.tmp", 10);
        junction(&places.temp.join(r"sub\link"), &o.0);
        let mut s = suggest(Kind::Temp, &places, None, &r);
        s.selected = true;
        let _ = clean(&s, false, &places);
        assert!(!places.temp.join("sub").exists());
        outside_intact(&o);
        // a folder of Temp swapped for a junction after the measure
        let t = TempDir::new("link3");
        let o = outside("link3");
        let places = Places::sandbox(&t.0);
        t.file(r"LocalAppData\Temp\sub\b.tmp", 10);
        let mut s = suggest(Kind::Temp, &places, None, &r);
        std::fs::remove_dir_all(places.temp.join("sub")).unwrap();
        junction(&places.temp.join("sub"), &o.0);
        s.selected = true;
        let _ = clean(&s, false, &places);
        outside_intact(&o);
        // an old junction in Downloads, ticked
        let t = TempDir::new("link4");
        let o = outside("link4");
        let places = Places::sandbox(&t.0);
        junction(&places.downloads.join("Projects"), &o.0);
        let later = Rules { now: now_filetime() + 400 * 86_400 * 10_000_000, ..rules(90) };
        let mut s = suggest(Kind::OldDownloads, &places, None, &later);
        assert_eq!(s.items.len(), 1);
        s.items[0].selected = true;
        s.selected = true;
        let _ = clean(&s, false, &places);
        outside_intact(&o);
    }

    /// A cleanup place swapped for a junction between the measure and the cleanup (here Temp itself, pointing to a
    /// folder holding files of the same names): the paths listed now lead outside, and nothing there is deleted.
    #[test]
    fn place_swapped_for_a_junction_deletes_nothing_outside() {
        let t = TempDir::new("swap-place");
        let o = outside("swap-place");
        let places = Places::sandbox(&t.0);
        t.file(r"LocalAppData\Temp\a.tmp", 10);
        t.file(r"LocalAppData\Temp\deep\keep2.txt", 10);
        let mut s = suggest(Kind::Temp, &places, None, &rules(90));
        assert_eq!(s.count, 2);
        std::fs::remove_dir_all(&places.temp).unwrap();
        junction(&places.temp, &o.0);
        s.selected = true;
        let out = clean(&s, false, &places);
        outside_intact(&o);
        assert_eq!((out.removed, out.failed), (0, 2), "both listed entries are left alone");
    }

    /// A scanned folder swapped for a junction between the scan and the cleanup of a large file in it: the file of
    /// the same name the junction leads to is not deleted.
    #[test]
    fn scanned_folder_swapped_for_a_junction_deletes_nothing_outside() {
        let t = TempDir::new("swap-scan");
        let o = outside("swap-scan");
        let other = o.file(r"proj\big.bin", 5000);
        t.file(r"Videos\proj\big.bin", 5000);
        std::fs::create_dir_all(t.0.join(r"Videos\proj\empty")).unwrap();
        std::fs::create_dir_all(o.0.join(r"proj\empty")).unwrap();
        let tree = scan::scan(&t.0, 2, &scan::Progress::default());
        let places = Places::sandbox(&t.0);
        let mut large = suggest(Kind::Large, &places, Some(&tree), &rules(90));
        let mut empty = suggest(Kind::EmptyFolders, &places, Some(&tree), &rules(90));
        assert_eq!((large.items.len(), empty.items.len()), (1, 1));
        std::fs::remove_dir_all(t.0.join("Videos")).unwrap();
        junction(&t.0.join("Videos"), &o.0);
        for s in [&mut large, &mut empty] {
            s.items[0].selected = true;
            s.selected = true;
        }
        let out = clean(&large, false, &places);
        let _ = clean(&empty, false, &places);
        assert!(other.is_file(), "a file outside the scan was deleted through the junction");
        assert!(o.0.join(r"proj\empty").is_dir(), "a folder outside the scan was deleted through the junction");
        assert_eq!((out.removed, out.failed), (0, 1));
    }

    /// Two copies in two folders; the folder of the ticked copy is swapped for a junction to the folder of the kept
    /// copy (same name, same size, same date): deleting the ticked path would delete the kept copy, the last one.
    #[test]
    fn duplicate_folder_swapped_for_a_junction_keeps_the_last_copy() {
        let t = TempDir::new("swap-dup");
        let a = t.file(r"A\photo.jpg", 3000);
        let b = t.file(r"B\photo.jpg", 3000);
        // copies keep the date of the original
        let when = SystemTime::now() - std::time::Duration::from_secs(86_400);
        for p in [&a, &b] {
            std::fs::File::options().write(true).open(p).unwrap().set_modified(when).unwrap();
        }
        let tree = scan::scan(&t.0, 2, &scan::Progress::default());
        let places = Places::sandbox(&t.0);
        let groups = crate::dupes::find(duplicate_candidates(&tree, 1, &places, &Alone::default()), 2, &crate::dupes::Progress::default());
        assert_eq!(groups.len(), 1);
        let mut s = with_duplicates(&groups);
        for i in s.items.iter_mut() {
            i.selected = i.path == b;
        }
        s.selected = true;
        std::fs::remove_dir_all(t.0.join("B")).unwrap();
        junction(&t.0.join("B"), &t.0.join("A"));
        let _ = clean(&s, false, &places);
        assert!(a.is_file(), "the last copy was deleted through the junction");
    }

    /// A temp folder that is a junction to a folder the app guards (here Downloads) offers nothing: its content is
    /// not temporary files. A temp folder that is a junction to another folder named Temp still works.
    #[test]
    fn temp_folder_that_is_a_junction_to_a_guarded_folder_offers_nothing() {
        let t = TempDir::new("temp-junction");
        let places = Places::sandbox(&t.0);
        t.file(r"Downloads\contract.pdf", 100);
        junction(&places.temp, &places.downloads);
        let s = suggest(Kind::Temp, &places, None, &rules(90));
        assert_eq!(s.count, 0, "Downloads offered as temporary files: {:?}", s.items);
        let o = TempDir::new("temp-junction-ramdisk");
        o.file(r"Temp\x.tmp", 10);
        std::fs::remove_dir(&places.temp).unwrap();
        junction(&places.temp, &o.0.join("Temp"));
        assert_eq!(suggest(Kind::Temp, &places, None, &rules(90)).count, 1);
    }

    /// A scan of a folder the app never touches (its own AppData stand-in, a folder whose name starts with a dot),
    /// started at that folder itself: nothing in it is offered as a large file, a duplicate or an empty folder.
    #[test]
    fn scan_started_inside_a_protected_folder_offers_nothing() {
        let t = TempDir::new("scan-inside");
        let places = Places::sandbox(&t.0);
        for root in [t.0.join(r"LocalAppData\SomeApp"), t.0.join(r"Windows\System32"), t.0.join(r"code\.git")] {
            let rel = root.strip_prefix(&t.0).unwrap().to_string_lossy().to_string();
            t.file(&format!(r"{rel}\big.bin"), 5000);
            t.file(&format!(r"{rel}\copy\big.bin"), 5000);
            std::fs::create_dir_all(root.join("empty")).unwrap();
            let tree = scan::scan(&root, 2, &scan::Progress::default());
            assert_eq!(suggest(Kind::Large, &places, Some(&tree), &rules(90)).count, 0, "{rel}: large files offered");
            assert_eq!(suggest(Kind::EmptyFolders, &places, Some(&tree), &rules(90)).count, 0, "{rel}: empty folders offered");
            assert!(duplicate_candidates(&tree, 1, &places, &Alone::default()).is_empty(), "{rel}: duplicates offered");
        }
        // the same files in an ordinary folder are offered
        t.file(r"Videos\big.bin", 5000);
        let tree = scan::scan(&t.0.join("Videos"), 2, &scan::Progress::default());
        assert_eq!(suggest(Kind::Large, &places, Some(&tree), &rules(90)).count, 1);
    }

    /// "To the Recycle Bin" is not a promise Windows keeps for everything: what the Recycle Bin cannot take (bigger
    /// than its size on that drive, or on a drive without one, like a network folder) is deleted for good, without a
    /// word, with the flags the removal uses (FOF_NO_UI answers "Yes to all"; checked on \\localhost\C$, notes of the
    /// second pass, w2_a_repro.out). The confirmation says so before, whenever the Recycle Bin is on.
    #[test]
    fn confirmation_says_what_the_recycle_bin_cannot_take() {
        let warn = crate::i18n::tr("What the Recycle Bin cannot take (too big for it, or on a drive without one, like a network folder) is deleted for good.");
        let t = TempDir::new("confirm-bin");
        t.file(r"LocalAppData\Temp\a.tmp", 10);
        let mut s = suggest(Kind::Temp, &Places::sandbox(&t.0), None, &rules(90));
        s.selected = true;
        let sugg = [s];
        assert!(confirm_lines(&sugg, Goes::ToTheBin).iter().any(|l| l == warn), "Recycle Bin on: {:?}", confirm_lines(&sugg, Goes::ToTheBin));
        assert!(!confirm_lines(&sugg, Goes::ForGood).iter().any(|l| l == warn), "Recycle Bin off: everything is already said to go for good");
        assert!(!confirm_lines(&sugg, Goes::Sandbox).iter().any(|l| l == warn), "test mode never uses the Recycle Bin");
    }

    /// A large file written again in place after the scan (same file, so the same id: a new recording over the old
    /// one, a disk image rebuilt) is not the file the person ticked: it stays. One that grew, one rewritten to the very
    /// same size with a new date, and one left as it was (that one goes).
    #[test]
    fn large_file_rewritten_since_the_scan_is_kept() {
        use std::io::Write as _;
        let t = TempDir::new("large-rewritten");
        let grown = t.file(r"Videos\grown.mkv", 5000);
        let same_size = t.file(r"Videos\same_size.vhdx", 6000);
        let untouched = t.file(r"Videos\untouched.iso", 7000);
        for p in [&grown, &same_size, &untouched] {
            set_old(p, 30);
        }
        let tree = scan::scan(&t.0, 2, &scan::Progress::default());
        let places = Places::sandbox(&t.0);
        let mut s = suggest(Kind::Large, &places, Some(&tree), &rules(90));
        assert_eq!(s.items.len(), 3);
        for i in s.items.iter_mut() {
            i.selected = true;
        }
        s.selected = true;
        let id = file_id(&grown);
        std::fs::OpenOptions::new().append(true).open(&grown).unwrap().write_all(&[b'y'; 3000]).unwrap();
        std::fs::OpenOptions::new().write(true).open(&same_size).unwrap().write_all(&[b'z'; 6000]).unwrap();
        assert_eq!(file_id(&grown), id, "written in place: still the same file");
        assert_eq!(std::fs::metadata(&same_size).unwrap().len(), 6000);
        let out = clean(&s, false, &places);
        assert!(grown.is_file(), "a large file that grew since the scan was deleted");
        assert!(same_size.is_file(), "a large file rewritten since the scan was deleted");
        assert!(!untouched.exists(), "the file left as it was goes");
        assert_eq!((out.removed, out.failed, out.freed), (1, 2, 7000));
    }

    /// An old download ticked, then something saved in it (or it grew) before the cleanup: it stays.
    #[test]
    fn old_download_changed_since_it_was_listed_is_kept() {
        let t = TempDir::new("olddl-changed");
        let places = Places::sandbox(&t.0);
        let a = t.file(r"Downloads\project\a.txt", 30);
        let b = t.file(r"Downloads\setup.exe", 2000);
        let c = t.file(r"Downloads\left\c.txt", 40);
        for p in [&a, &b, &c, &t.0.join(r"Downloads\project"), &t.0.join(r"Downloads\left")] {
            set_old(p, 200);
        }
        let mut s = suggest(Kind::OldDownloads, &places, None, &rules(90));
        assert_eq!(s.items.len(), 3);
        for i in s.items.iter_mut() {
            i.selected = true;
        }
        s.selected = true;
        // saved since: a new file in the folder, and the file itself written again with an old date
        std::fs::write(t.0.join(r"Downloads\project\new-notes.txt"), b"today").unwrap();
        std::fs::write(&b, vec![1u8; 2500]).unwrap();
        set_old(&b, 200);
        let out = clean(&s, false, &places);
        assert!(t.0.join(r"Downloads\project\new-notes.txt").is_file(), "a file saved since in an old folder was deleted");
        assert!(b.is_file(), "an old download written again since was deleted");
        assert!(!c.exists(), "the folder left as it was goes");
        assert_eq!((out.removed, out.failed), (1, 2));
    }

    /// Names ending in a dot or a space can be made (with `\\?\` paths) but not named the usual way: Windows drops
    /// the dot or the space, so `big.bin.` names its neighbour `big.bin`. Ticking the odd one must never remove the
    /// neighbour: what cannot be named exactly is not touched. Large files, an old download, an empty folder.
    #[test]
    fn names_ending_in_a_dot_or_a_space_never_remove_their_neighbour() {
        let t = TempDir::new("odd-names");
        let verbatim = |p: &Path| PathBuf::from(format!(r"\\?\{}", p.display()));
        let big = t.file(r"Videos\big.bin", 5000);
        let big_dot = t.0.join(r"Videos\big.bin.");
        std::fs::write(verbatim(&big_dot), vec![b'd'; 5000]).unwrap();
        let movie = t.file(r"Videos\movie.mkv", 6000);
        let movie_space = t.0.join(r"Videos\movie.mkv ");
        std::fs::write(verbatim(&movie_space), vec![b's'; 6000]).unwrap();
        t.file(r"Projects\notes.txt", 10);
        std::fs::create_dir_all(t.0.join(r"Projects\empty")).unwrap();
        std::fs::create_dir_all(verbatim(&t.0.join(r"Projects\empty."))).unwrap();
        let tree = scan::scan(&t.0, 2, &scan::Progress::default());
        let places = Places::sandbox(&t.0);
        let r = rules(90);
        let mut large = suggest(Kind::Large, &places, Some(&tree), &r);
        let mut empty = suggest(Kind::EmptyFolders, &places, Some(&tree), &r);
        assert_eq!(large.items.len(), 4, "{:?}", large.items);
        assert_eq!(empty.items.len(), 2, "{:?}", empty.items);
        for i in large.items.iter_mut() {
            i.selected = i.path == big_dot || i.path == movie_space;
        }
        for i in empty.items.iter_mut() {
            i.selected = i.path.ends_with("empty.");
        }
        large.selected = true;
        empty.selected = true;
        let out_large = clean(&large, false, &places);
        let out_empty = clean(&empty, false, &places);
        assert!(big.is_file() && movie.is_file(), "the neighbour of an odd name was deleted");
        assert!(t.0.join(r"Projects\empty").is_dir(), "the neighbour of an odd folder name was removed");
        assert!(std::fs::symlink_metadata(verbatim(&big_dot)).is_ok() && std::fs::symlink_metadata(verbatim(&movie_space)).is_ok());
        assert_eq!((out_large.removed, out_large.refused), (0, 2));
        assert_eq!((out_empty.removed, out_empty.refused), (0, 1));
        // an old download with a name ending in a space, next to one of the same name
        let later = Rules { now: now_filetime() + 400 * 86_400 * 10_000_000, ..rules(90) };
        let setup = t.file(r"Downloads\setup.exe", 10);
        std::fs::write(verbatim(&t.0.join(r"Downloads\setup.exe ")), b"other").unwrap();
        let mut old = suggest(Kind::OldDownloads, &places, None, &later);
        for i in old.items.iter_mut() {
            i.selected = i.path.to_string_lossy().ends_with(' ');
        }
        old.selected = true;
        let out_old = clean(&old, false, &places);
        assert!(setup.is_file(), "the neighbour of an old download with an odd name was deleted");
        assert_eq!((out_old.removed, out_old.refused), (0, 1));
        // the odd names themselves go away with the test folder
        for p in [big_dot, movie_space, t.0.join(r"Downloads\setup.exe ")] {
            let _ = std::fs::remove_file(verbatim(&p));
        }
        let _ = std::fs::remove_dir(verbatim(&t.0.join(r"Projects\empty.")));
    }

    struct PathsOnly;
    impl PathsOnly {
        fn places(dir: &Path) -> Places {
            Places::sandbox(dir)
        }
    }
}
