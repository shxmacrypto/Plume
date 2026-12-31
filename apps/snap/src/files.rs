//! Folders of the app, safe writing, file names, the Recycle Bin, free space.
//!
//! `PLUME_SNAP_DIR` (tests) moves everything there: the captures, the settings and the folder of saved pictures.

use std::path::{Path, PathBuf};
use windows::{
    Win32::{
        Storage::FileSystem::GetDiskFreeSpaceExW,
        System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree},
        System::SystemInformation::GetLocalTime,
        UI::Shell::{
            FILEOPERATION_FLAGS, FOF_ALLOWUNDO, FOF_NO_UI, FOFX_RECYCLEONDELETE, FOLDERID_Pictures, FileOperation, IFileOperation, IShellItem, KF_FLAG_DEFAULT,
            SHCreateItemFromParsingName, SHGetKnownFolderPath,
        },
    },
    core::HSTRING,
};

/// The app's own folder: settings, list of the captures, captures not saved elsewhere, thumbnails.
pub fn dir() -> PathBuf {
    if let Some(d) = std::env::var_os("PLUME_SNAP_DIR") {
        return PathBuf::from(d).join("data");
    }
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Plume").join("Snap")
}

/// Where the pictures and the videos are saved by default: Pictures\Plume Snap.
pub fn default_folder() -> PathBuf {
    if let Some(d) = std::env::var_os("PLUME_SNAP_DIR") {
        return PathBuf::from(d).join("Pictures").join("Plume Snap");
    }
    let known = unsafe {
        SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None).ok().and_then(|p| {
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as _));
            s
        })
    };
    known.map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("Pictures")).join("Plume Snap")
}

/// Reads a file another program may hold for a moment (an antivirus, a sync program).
pub fn read_patiently(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut tries = 0;
    loop {
        match std::fs::read(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound && tries < 5 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(120));
            }
            r => return r,
        }
    }
}

/// Writes a file in one step: whole, or not at all. Its folder is made if needed.
pub fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    let write = || -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    };
    let r = write();
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r
}

/// Moves a file that could not be understood out of the way (`settings.json.bad`, `.bad2`…). False: it stays there.
pub fn set_aside(path: &Path) -> bool {
    let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else { return false };
    (1..100)
        .map(|n| path.with_file_name(if n == 1 { format!("{name}.bad") } else { format!("{name}.bad{n}") }))
        .find(|p| !p.exists())
        .is_some_and(|p| std::fs::rename(path, p).is_ok())
}

/// A date and time of this PC.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct When {
    pub y: i64,
    pub mo: u32,
    pub d: u32,
    pub h: u32,
    pub mi: u32,
    pub s: u32,
}

impl When {
    pub fn now() -> When {
        let t = unsafe { GetLocalTime() };
        When { y: t.wYear as i64, mo: t.wMonth as u32, d: t.wDay as u32, h: t.wHour as u32, mi: t.wMinute as u32, s: t.wSecond as u32 }
    }

    /// "2026-12-22 14:03:22": how the list keeps it, and it sorts as it is.
    pub fn code(&self) -> String {
        format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", self.y, self.mo, self.d, self.h, self.mi, self.s)
    }

    pub fn parse(s: &str) -> Option<When> {
        let n: Vec<u32> = s.split(['-', ' ', ':']).map(|p| p.parse().ok()).collect::<Option<_>>()?;
        let [y, mo, d, h, mi, s] = n[..] else { return None };
        ((1..=12).contains(&mo) && (1..=31).contains(&d) && h < 24 && mi < 60 && s < 60).then_some(When { y: y as i64, mo, d, h, mi, s })
    }
}

/// The name of a new file: "Plume Snap 2026-12-22 14.03.22" (no ":", which Windows refuses).
pub fn name_for(t: When) -> String {
    format!("Plume Snap {}", t.code().replace(':', "."))
}

/// "name.png", "name (2).png"…
fn nth_path(dir: &Path, name: &str, ext: &str, n: u32) -> PathBuf {
    dir.join(if n < 2 { format!("{name}.{ext}") } else { format!("{name} ({n}).{ext}") })
}

/// A path in `dir` that is not taken.
pub fn free_path(dir: &Path, name: &str, ext: &str) -> PathBuf {
    (1..10_000).map(|n| nth_path(dir, name, ext, n)).find(|p| !p.exists()).unwrap_or_else(|| nth_path(dir, name, ext, 1))
}

/// Writes a new file under a name that is not taken; its path. Two threads that ask for the same name at once get two,
/// and neither waits for the disk of the other.
pub fn write_new(dir: &Path, name: &str, ext: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    static BUSY: std::sync::Mutex<std::collections::BTreeSet<PathBuf>> = std::sync::Mutex::new(std::collections::BTreeSet::new());
    let busy = || BUSY.lock().unwrap_or_else(|e| e.into_inner());
    for n in 1..10_000 {
        let path = nth_path(dir, name, ext, n);
        if !busy().insert(path.clone()) {
            continue;
        }
        // (looked for once the name is ours: the one who had it may just have finished)
        let done = (!path.exists()).then(|| write_whole(&path, bytes));
        busy().remove(&path);
        if let Some(r) = done {
            return r.map(|()| path);
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

/// Sends files to the Recycle Bin, one operation each. Returns those which stayed (no bin on that disk, or a file in
/// use): nothing is deleted for good.
pub fn to_bin(paths: &[PathBuf]) -> Vec<PathBuf> {
    let one = |p: &PathBuf| -> bool {
        if !p.exists() {
            return true;
        }
        // (tests put nothing in the real bin)
        #[cfg(any(test, feature = "test-hook"))]
        if std::env::var_os("PLUME_SNAP_DIR").is_some() || cfg!(test) {
            let bin = p.with_file_name("bin");
            let _ = std::fs::create_dir_all(&bin);
            return p.file_name().is_some_and(|n| std::fs::rename(p, bin.join(n)).is_ok());
        }
        let (sink, refused) = plume_ui::recycle_bin::only();
        unsafe {
            let Ok(op) = CoCreateInstance::<_, IFileOperation>(&FileOperation, None, CLSCTX_ALL) else { return false };
            let _ = op.SetOperationFlags(FILEOPERATION_FLAGS(FOF_NO_UI.0 | FOF_ALLOWUNDO.0 | FOFX_RECYCLEONDELETE.0));
            let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(p.as_path()), None) else { return false };
            let _ = op.DeleteItem(&item, &sink);
            let _ = op.PerformOperations();
        }
        !refused.get() && !p.exists()
    };
    paths.iter().filter(|p| !one(p)).cloned().collect()
}

/// Free bytes for this user on the disk of a folder (the nearest one that exists).
pub fn free_space(dir: &Path) -> Option<u64> {
    let there = dir.ancestors().find(|p| p.is_dir())?;
    let mut free = 0u64;
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(there), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

/// "12.3 MB" in the language in use.
pub fn size_text(bytes: u64) -> String {
    let (v, unit) = match bytes {
        b if b >= 1 << 30 => (b as f64 / (1u64 << 30) as f64, "GB"),
        b if b >= 1 << 20 => (b as f64 / (1u64 << 20) as f64, "MB"),
        b => ((b as f64 / 1024.0).max(if b > 0 { 1.0 } else { 0.0 }), "KB"),
    };
    let digits = if v >= 10.0 || unit == "KB" { 0 } else { 1 };
    let mut n = format!("{v:.digits$}");
    if crate::i18n::decimal_comma() {
        n = n.replace('.', ",");
    }
    if crate::i18n::french() {
        return format!("{n} {}", unit.replace('B', "o"));
    }
    plume_ui::lang::size(plume_ui::lang::current(), &format!("{n} {unit}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plume-snap-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn dates_and_names() {
        let t = When { y: 2026, mo: 12, d: 3, h: 4, mi: 5, s: 6 };
        assert_eq!(t.code(), "2026-12-03 04:05:06");
        assert_eq!(When::parse(&t.code()), Some(t));
        assert_eq!(name_for(t), "Plume Snap 2026-12-03 04.05.06");
        for bad in ["", "2026-13-03 04:05:06", "2026-12-03", "a-b-c d:e:f", "2026-12-03 24:00:00"] {
            assert_eq!(When::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_taken_name_is_not_written_over() {
        let d = folder("names");
        assert_eq!(free_path(&d, "a", "png"), d.join("a.png"));
        write_whole(&d.join("a.png"), b"1").unwrap();
        assert_eq!(free_path(&d, "a", "png"), d.join("a (2).png"));
        write_whole(&d.join("a (2).png"), b"2").unwrap();
        assert_eq!(free_path(&d, "a", "png"), d.join("a (3).png"));
        assert!(!d.join("a.png.tmp").exists());
        assert!(write_whole(&d.join("new folder").join("b"), b"x").is_ok(), "its folder is made");
        assert!(write_whole(&d.join("a.png").join("b"), b"x").is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn bin_and_space() {
        let d = folder("bin");
        std::fs::write(d.join("x.png"), b"x").unwrap();
        assert!(to_bin(&[d.join("x.png"), d.join("never there.png")]).is_empty());
        assert!(!d.join("x.png").exists() && d.join("bin").join("x.png").exists());
        assert!(free_space(&d.join("not").join("yet")).unwrap() > 0);
        let _ = std::fs::remove_dir_all(&d);
    }
}
