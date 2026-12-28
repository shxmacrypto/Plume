//! Plume Media's settings, in %LOCALAPPDATA%\Plume\Media\settings.json (PLUME_MEDIA_DIR moves the whole data
//! folder: tests use it so they never touch the real one).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use windows::Win32::{
    System::Com::CoTaskMemFree,
    UI::Shell::{FOLDERID_Pictures, FOLDERID_Videos, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
};

pub fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("PLUME_MEDIA_DIR") {
        return PathBuf::from(d);
    }
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Plume").join("Media")
}

fn known(id: &windows::core::GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s.map(PathBuf::from)
    }
}

/// The folders a new library starts with: Pictures and Videos. None when the data folder is moved (tests), so a
/// test never reads the real ones.
pub fn default_folders() -> Vec<PathBuf> {
    if let Ok(list) = std::env::var("PLUME_MEDIA_LIBRARY") {
        return list.split(';').filter(|s| !s.trim().is_empty()).map(PathBuf::from).collect();
    }
    if std::env::var_os("PLUME_MEDIA_DIR").is_some() {
        return vec![];
    }
    [known(&FOLDERID_Pictures), known(&FOLDERID_Videos)].into_iter().flatten().collect()
}

pub const SPEEDS: [u32; 5] = [3, 5, 8, 12, 20];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// "system", "dark", "light".
    pub theme: String,
    /// "system" (Plume's or Windows' language) or a code of `plume_ui::lang::ALL` ("en", "fr", "es"…).
    pub lang: String,
    /// Library folders (searched with their subfolders).
    pub folders: Vec<PathBuf>,
    /// How a photo opens: "fit" (whole, never enlarged), "fill" (whole, enlarged to the window), "actual" (100 %).
    pub zoom: String,
    /// Seconds per photo in a slideshow.
    pub slideshow: u32,
    /// 0 small, 1 medium, 2 large thumbnails.
    pub tiles: u8,
    pub volume: f32,
    pub muted: bool,
    pub info_open: bool,
    /// The strip of thumbnails under a photo.
    pub strip: bool,
    /// Subtitles found next to a video are shown.
    pub subtitles: bool,
    /// Folders pinned to the sidebar, in their order.
    pub pins: Vec<Pin>,
    /// The file is there but could be neither read nor moved aside: nothing is saved this session.
    #[serde(skip)]
    pub hold: bool,
}

/// A folder pinned to the sidebar, and how its timeline shows.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Pin {
    pub path: PathBuf,
    /// Its own name in the sidebar (empty: the folder's name).
    pub name: String,
    /// "taken" (date taken) or "modified" (the file's date).
    pub sort: String,
    /// "all", "photos", "videos", "favorites".
    pub show: String,
    /// The pictures of its subfolders too.
    pub subfolders: bool,
}

impl Default for Pin {
    fn default() -> Self {
        Pin { path: PathBuf::new(), name: String::new(), sort: "taken".into(), show: "all".into(), subfolders: true }
    }
}

impl Pin {
    pub fn new(path: PathBuf) -> Pin {
        Pin { path, ..Default::default() }
    }
    /// What the sidebar shows.
    pub fn label(&self) -> String {
        if !self.name.trim().is_empty() {
            return self.name.trim().to_string();
        }
        self.path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| self.path.display().to_string())
    }
}

/// The same folder (case and a final separator aside).
pub fn same(a: &std::path::Path, b: &std::path::Path) -> bool {
    a.to_string_lossy().trim_end_matches(['\\', '/']).eq_ignore_ascii_case(b.to_string_lossy().trim_end_matches(['\\', '/']))
}

/// Where a folder is among the pins.
pub fn pin_index(pins: &[Pin], path: &std::path::Path) -> Option<usize> {
    pins.iter().position(|p| same(&p.path, path))
}

/// Pins a folder at the end; false when it already is.
pub fn add_pin(pins: &mut Vec<Pin>, path: PathBuf) -> bool {
    if pin_index(pins, &path).is_some() {
        return false;
    }
    pins.push(Pin::new(path));
    true
}

/// Moves the pin at `from` so it ends at `to` (dragged in the sidebar).
pub fn move_pin(pins: &mut [Pin], from: usize, to: usize) {
    if from >= pins.len() {
        return;
    }
    let to = to.min(pins.len() - 1);
    if from < to {
        pins[from..=to].rotate_left(1);
    } else {
        pins[to..=from].rotate_right(1);
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "system".into(),
            lang: "system".into(),
            folders: default_folders(),
            zoom: "fit".into(),
            slideshow: 5,
            tiles: 1,
            volume: 0.8,
            muted: false,
            info_open: false,
            strip: true,
            subtitles: true,
            pins: vec![],
            hold: false,
        }
    }
}

/// Writes a file whole: beside it and down to the disk first, then in its place. A power cut leaves the old or the new one.
pub fn write_whole(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let tmp = path.with_extension("tmp");
    let mut f = std::fs::File::create(&tmp)?;
    f.write_all(bytes)?;
    f.sync_all()?;
    drop(f);
    std::fs::rename(&tmp, path)
}

impl Settings {
    fn file() -> PathBuf {
        data_dir().join("settings.json")
    }
    /// The settings kept from last time. A file another program holds is waited for a moment; one that stays held is not
    /// written over this session (`hold`); a damaged one is kept aside as "settings.json.bad" before the defaults take over.
    pub fn load() -> Settings {
        let mut s = Self::read(&Self::file());
        if let Ok(list) = std::env::var("PLUME_MEDIA_LIBRARY") {
            s.folders = list.split(';').filter(|x| !x.trim().is_empty()).map(PathBuf::from).collect();
        }
        if !SPEEDS.contains(&s.slideshow) {
            s.slideshow = 5;
        }
        s.tiles = s.tiles.min(2);
        s.volume = s.volume.clamp(0.0, 1.0);
        s
    }
    fn read(f: &std::path::Path) -> Settings {
        // ERROR_SHARING_VIOLATION, ERROR_LOCK_VIOLATION
        let busy = |e: &std::io::Error| matches!(e.raw_os_error(), Some(32 | 33));
        let mut found = std::fs::read(f);
        for _ in 0..10 {
            if !found.as_ref().is_err_and(busy) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
            found = std::fs::read(f);
        }
        match found {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Settings::default(),
            // (it is not damaged: the next start finds it)
            Err(e) if busy(&e) => Settings { hold: true, ..Settings::default() },
            r => {
                r.ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| Settings { hold: !crate::library::keep_aside(f), ..Settings::default() })
            }
        }
    }
    pub fn save(&self) {
        if self.hold {
            return;
        }
        let _ = std::fs::create_dir_all(data_dir());
        if let Ok(b) = serde_json::to_vec_pretty(self) {
            let _ = write_whole(&Self::file(), &b);
        }
    }
}

/// Sound is never heard from a test build, nor when PLUME_MEDIA_MUTE is set.
pub fn sound_allowed() -> bool {
    !cfg!(feature = "test-hook") && std::env::var_os("PLUME_MEDIA_MUTE").is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_saved_reordered_restored() {
        let mut s = Settings::default();
        assert!(add_pin(&mut s.pins, PathBuf::from(r"C:\Photos\Trips")));
        assert!(add_pin(&mut s.pins, PathBuf::from(r"D:\Family")));
        assert!(add_pin(&mut s.pins, PathBuf::from(r"E:\Work\Shoots")));
        // the same folder twice (case, trailing slash): once
        assert!(!add_pin(&mut s.pins, PathBuf::from(r"c:\photos\trips\")));
        s.pins[1].name = "Home".into();
        s.pins[2].sort = "modified".into();
        s.pins[2].show = "videos".into();
        s.pins[2].subfolders = false;
        move_pin(&mut s.pins, 2, 0);
        let order: Vec<String> = s.pins.iter().map(Pin::label).collect();
        assert_eq!(order, ["Shoots", "Trips", "Home"]);
        move_pin(&mut s.pins, 0, 2);
        assert_eq!(s.pins.iter().map(Pin::label).collect::<Vec<_>>(), ["Trips", "Home", "Shoots"]);
        move_pin(&mut s.pins, 9, 0);
        // written and read back as the settings file is
        let back: Settings = serde_json::from_slice(&serde_json::to_vec_pretty(&s).unwrap()).unwrap();
        assert_eq!(back.pins, s.pins);
        assert_eq!(back.pins[2].show, "videos");
        assert!(!back.pins[2].subfolders);
        assert_eq!(pin_index(&back.pins, std::path::Path::new(r"D:\FAMILY")), Some(1));
        // a settings file from before pins: none
        let old: Settings = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        assert!(old.pins.is_empty());
    }

    #[test]
    fn settings_that_cannot_be_read_are_not_lost() {
        let _l = crate::library::tests::STORE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let f = crate::library::tests::fresh_store().with_file_name("settings.json");
        // no file: the defaults, and they are written
        Settings::load().save();
        assert!(f.is_file());
        assert!(!std::fs::read_to_string(&f).unwrap().contains("hold"));
        // cut short, or a field of another kind: kept byte for byte
        for (i, damaged) in [r#"{"theme":"dark","pins":[{"path":"C:\\Trips","na"#, r#"{"pins":[{"path":"D:\\Family"}],"tiles":"x"}"#].into_iter().enumerate() {
            std::fs::write(&f, damaged).unwrap();
            let s = Settings::load();
            assert!(s.pins.is_empty() && !s.hold);
            s.save();
            let kept = f.with_file_name(["settings.json.bad", "settings.json.bad1"][i]);
            assert_eq!(std::fs::read_to_string(kept).unwrap(), damaged);
            assert_eq!(Settings::load(), s);
        }
        // held by another program: left alone, and there again at the next start
        let good = r#"{"pins":[{"path":"D:\\Family","name":"Home"}]}"#;
        std::fs::write(&f, good).unwrap();
        let held = crate::library::tests::hold(&f);
        let s = Settings::load();
        drop(held);
        s.save();
        assert_eq!(std::fs::read_to_string(&f).unwrap(), good);
        assert_eq!(Settings::load().pins[0].label(), "Home");
        // held for a moment only: read
        let held = crate::library::tests::hold(&f);
        let t = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(held);
        });
        let s = Settings::load();
        t.join().unwrap();
        assert!(!s.hold && s.pins.len() == 1);
    }

    #[test]
    fn unknown_fields_and_defaults() {
        let s: Settings = serde_json::from_str(r#"{"theme":"dark","whatever":1}"#).unwrap();
        assert_eq!(s.theme, "dark");
        assert_eq!(s.slideshow, 5);
        assert!(!sound_allowed() || std::env::var_os("PLUME_MEDIA_MUTE").is_none());
    }
}
