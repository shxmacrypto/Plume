//! Folders of the app, safe writing, file names, the Recycle Bin, free space.
//!
//! `PLUME_REPLAY_DIR` (tests) moves everything there: the settings and the clips.

use std::path::{Path, PathBuf};
use windows::{
    Win32::{
        Storage::FileSystem::GetDiskFreeSpaceExW,
        System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree},
        System::SystemInformation::GetLocalTime,
        UI::Shell::{
            FILEOPERATION_FLAGS, FOF_ALLOWUNDO, FOF_NO_UI, FOFX_RECYCLEONDELETE, FOLDERID_Videos, FileOperation, IFileOperation, IShellItem, KF_FLAG_DEFAULT,
            SHCreateItemFromParsingName, SHGetKnownFolderPath,
        },
    },
    core::HSTRING,
};

/// The app's own folder: the settings, the favourites, the thumbnails.
pub fn dir() -> PathBuf {
    if let Some(d) = std::env::var_os("PLUME_REPLAY_DIR") {
        return PathBuf::from(d).join("data");
    }
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Plume").join("Replay")
}

/// Where the clips are saved by default: Videos\Plume Replay.
pub fn default_folder() -> PathBuf {
    if let Some(d) = std::env::var_os("PLUME_REPLAY_DIR") {
        return PathBuf::from(d).join("Videos").join("Plume Replay");
    }
    let known = unsafe {
        SHGetKnownFolderPath(&FOLDERID_Videos, KF_FLAG_DEFAULT, None).ok().and_then(|p| {
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as _));
            s
        })
    };
    known.map(PathBuf::from).unwrap_or_else(|| PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("Videos")).join("Plume Replay")
}

/// Reads a file another program may hold for a moment (an antivirus, a sync program).
pub fn read_patiently(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut tries = 0;
    loop {
        match std::fs::read(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound && tries < 20 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(120));
            }
            r => return r,
        }
    }
}

/// What the name of a clip being written ends with: a name nobody else gives, so that what a power cut left behind can be
/// deleted later (`library.rs`).
pub const UNDONE: &str = ".plume-tmp";

/// The file a clip is written in before it has its name.
pub fn undone(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(UNDONE);
    p.into()
}

/// Gives a written file its name. An antivirus, or a program that copies the folder elsewhere, may hold it (or the one
/// whose place it takes) for a moment: it is tried `most` times, a little apart.
pub fn name_patiently(from: &Path, to: &Path, most: u32) -> std::io::Result<()> {
    let mut tries = 1;
    while let Err(e) = std::fs::rename(from, to) {
        if tries >= most || e.kind() == std::io::ErrorKind::NotFound {
            return Err(e);
        }
        tries += 1;
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Ok(())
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
        // (a third of a second at most: the window may be waiting)
        name_patiently(&tmp, path, 4)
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

/// A name Windows takes for a file or a folder: "Tom Clancy's The Division®2: Warlords" loses its ":".
pub fn safe(name: &str) -> String {
    Some(clean(name, 80)).filter(|s| !s.is_empty()).unwrap_or_else(|| "Game".into())
}

/// The same for a name the person types, of `most` letters (as Windows counts them) at most: "" when nothing is left.
pub fn clean(name: &str, most: usize) -> String {
    let s: String = name.chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c }).collect();
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut long = 0;
    let s: String = s
        .chars()
        .take_while(|c| {
            long += c.len_utf16();
            long <= most
        })
        .collect();
    let s = s.trim_matches(['.', ' ']).to_string();
    // (names Windows keeps for itself since the seventies)
    let stem = s.split('.').next().unwrap_or("").trim().to_uppercase();
    let kept = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit();
    if kept { format!("{s} -") } else { s }
}

/// The name of a new clip: "Rocket League 2026-12-22 14.03.22" (no ":", which Windows refuses).
pub fn name_for(game: &str, t: When) -> String {
    format!("{} {}", safe(game), t.code().replace(':', "."))
}

/// The date at the end of a clip's name, and what is before it ("Game 2026-12-22 14.03.22 (2)" too).
pub fn date_of(name: &str) -> Option<(&str, When)> {
    let name = match name.strip_suffix(')').and_then(|n| n.rsplit_once(" (")) {
        Some((n, k)) if !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit()) => n,
        _ => name,
    };
    let at = name.char_indices().map(|(i, _)| i).rfind(|i| name.len() - i == 19)?;
    let (day, time) = name[at..].split_once(' ')?;
    let t = When::parse(&format!("{day} {}", time.replace('.', ":")))?;
    Some((name[..at].trim_end(), t))
}

/// A path in `dir` that is not taken: "name.png", "name (2).png"…
pub fn free_path(dir: &Path, name: &str, ext: &str) -> PathBuf {
    let first = dir.join(format!("{name}.{ext}"));
    if !first.exists() {
        return first;
    }
    (2..10_000).map(|n| dir.join(format!("{name} ({n}).{ext}"))).find(|p| !p.exists()).unwrap_or(first)
}

/// Sends files to the Recycle Bin. Returns those which stayed (no bin on that disk, or a file in use): nothing is
/// deleted for good.
pub fn to_bin(paths: &[PathBuf]) -> Vec<PathBuf> {
    let left = |list: &[PathBuf]| -> Vec<PathBuf> { list.iter().filter(|p| p.exists()).cloned().collect() };
    // (one operation for all: one each takes far longer. A refusal ends it: the others are then done one by one)
    let all = left(paths);
    bin(&all);
    let mut rest = left(&all);
    if all.len() > 1 {
        rest.iter().for_each(|p| bin(std::slice::from_ref(p)));
        rest = left(&rest);
    }
    rest
}

fn bin(paths: &[PathBuf]) {
    // (tests put nothing in the real bin)
    #[cfg(any(test, feature = "test-hook"))]
    if std::env::var_os("PLUME_REPLAY_DIR").is_some() || cfg!(test) {
        for p in paths {
            let bin = p.with_file_name("bin");
            let _ = std::fs::create_dir_all(&bin);
            let _ = std::fs::rename(p, bin.join(p.file_name().unwrap_or_default()));
        }
        return;
    }
    if paths.is_empty() {
        return;
    }
    let (sink, _) = plume_ui::recycle_bin::only();
    unsafe {
        let Ok(op) = CoCreateInstance::<_, IFileOperation>(&FileOperation, None, CLSCTX_ALL) else { return };
        let _ = op.SetOperationFlags(FILEOPERATION_FLAGS(FOF_NO_UI.0 | FOF_ALLOWUNDO.0 | FOFX_RECYCLEONDELETE.0));
        for p in paths {
            if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(p.as_path()), None) {
                let _ = op.DeleteItem(&item, &sink);
            }
        }
        let _ = op.PerformOperations();
    }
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
        let d = std::env::temp_dir().join(format!("plume-replay-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn dates_and_names() {
        let t = When { y: 2026, mo: 12, d: 3, h: 4, mi: 5, s: 6 };
        assert_eq!(t.code(), "2026-12-03 04:05:06");
        assert_eq!(When::parse(&t.code()), Some(t));
        assert_eq!(name_for("Tom Clancy's: X/Y", t), "Tom Clancy's X Y 2026-12-03 04.05.06");
        assert_eq!(date_of("Tom Clancy's X Y 2026-12-03 04.05.06"), Some(("Tom Clancy's X Y", t)));
        assert_eq!(date_of("2026-12-03 04.05.06"), Some(("", t)));
        assert_eq!(date_of("A (2) 2026-12-03 04.05.06 (3)"), Some(("A (2)", t)));
        for bad in ["", "a clip", "été 2026-12-03 04.05", "Game 2026-13-03 04.05.06", "ééééééééééééééééééé"] {
            assert_eq!(date_of(bad), None, "{bad}");
        }
        for bad in ["", "2026-13-03 04:05:06", "2026-12-03", "a-b-c d:e:f", "2026-12-03 24:00:00"] {
            assert_eq!(When::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn names_windows_takes() {
        for (a, b) in [
            ("Half-Life: Alyx", "Half-Life Alyx"),
            ("  a\tb  ", "a b"),
            ("...", "Game"),
            ("", "Game"),
            ("NUL", "NUL -"),
            ("com1.x", "com1.x -"),
            ("Command", "Command"),
            ("Dr. Who.", "Dr. Who"),
            ("原神", "原神"),
        ] {
            assert_eq!(safe(a), b, "{a}");
        }
        assert_eq!(safe(&"é".repeat(200)).chars().count(), 80);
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
    fn a_file_held_for_a_moment_gets_its_name() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = folder("held");
        let (new, to) = (d.join("new"), d.join("a.json"));
        // (3: it may be read and written by others, not renamed nor deleted)
        let hold = |p: &Path| std::fs::OpenOptions::new().read(true).share_mode(3).open(p).unwrap();
        std::fs::write(&to, "old").unwrap();
        for held in [&new, &to] {
            std::fs::write(&new, "new").unwrap();
            let h = hold(held);
            assert!(name_patiently(&new, &to, 2).is_err() && new.exists());
            let t = std::thread::spawn(move || (std::thread::sleep(std::time::Duration::from_millis(250)), drop(h)));
            assert!(name_patiently(&new, &to, 30).is_ok() && !new.exists());
            t.join().unwrap();
        }
        assert_eq!(std::fs::read(&to).unwrap(), b"new");
        assert!(name_patiently(&new, &to, 30).is_err(), "nothing to wait for");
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
