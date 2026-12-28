//! Plume Cut's settings, in %LOCALAPPDATA%\Plume\Cut\settings.json (PLUME_CUT_DIR moves the folder, for tests).

use serde::{Deserialize, Serialize};
use std::{io::Write, path::PathBuf};
use windows::{
    Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_Videos, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath},
    },
    core::GUID,
};

pub fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("PLUME_CUT_DIR") {
        return PathBuf::from(d);
    }
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join(r"Plume\Cut")
}

/// Where Windows has one of the person's folders (Documents moved to OneDrive or to another disk…); `name` in the home
/// folder when it does not say. The disk is not asked: the folder may lie on one that is slow.
pub fn known_folder(id: &GUID, name: &str) -> PathBuf {
    let known = unsafe {
        SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None).ok().and_then(|p| {
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as _));
            s
        })
    };
    known
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join(name))
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// "system", "dark", "light".
    pub theme: String,
    /// "system", or the code of a language of Plume ("en", "fr", "de"…; see `plume_ui::lang::ALL`).
    pub lang: String,
    /// Use the graphics card's encoder when there is one.
    pub hw: bool,
    /// Where exports go; None: Videos\Plume Cut.
    pub out_dir: Option<PathBuf>,
    /// Projects opened lately, newest first.
    pub recent: Vec<PathBuf>,
    pub snap: bool,
    /// The export choices last used.
    pub export_res: u32,
    pub export_aspect: String,
    pub export_codec: String,
    /// What past exports weighed and took, by encoder.
    pub learned: std::collections::HashMap<String, crate::export::Learned>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "system".into(),
            lang: "system".into(),
            hw: true,
            out_dir: None,
            recent: Vec::new(),
            snap: true,
            export_res: 1080,
            export_aspect: "project".into(),
            export_codec: "h264".into(),
            learned: Default::default(),
        }
    }
}

impl Settings {
    fn file() -> PathBuf {
        data_dir().join("settings.json")
    }
    pub fn load() -> Settings {
        std::fs::read(Self::file()).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        let _ = std::fs::create_dir_all(data_dir());
        let tmp = Self::file().with_extension("tmp");
        // on the disk before it takes the file's place: after a power cut, the old settings or the whole new ones
        if let Ok(b) = serde_json::to_vec_pretty(self)
            && std::fs::File::create(&tmp).and_then(|mut f| f.write_all(&b).and_then(|_| f.sync_all())).is_ok()
        {
            let _ = std::fs::rename(&tmp, Self::file());
        }
    }
    /// A project goes to the top of the recent list (12 kept).
    pub fn opened(&mut self, file: &std::path::Path) {
        self.recent.retain(|p| !p.as_os_str().eq_ignore_ascii_case(file.as_os_str()));
        self.recent.insert(0, file.to_path_buf());
        self.recent.truncate(12);
        self.save();
    }
    pub fn out_dir(&self) -> PathBuf {
        match &self.out_dir {
            Some(d) if d.is_dir() => d.clone(),
            _ => {
                if let Some(d) = std::env::var_os("PLUME_CUT_OUT") {
                    return PathBuf::from(d);
                }
                known_folder(&FOLDERID_Videos, "Videos").join("Plume Cut")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_files_load() {
        let s: Settings = serde_json::from_str(r#"{"theme":"dark"}"#).unwrap();
        assert_eq!(s.theme, "dark");
        assert!(s.hw && s.snap);
        assert_eq!(s.export_res, 1080);
    }

    /// Whole on the disk before they replace the file (read from the code: a flush cannot be watched).
    #[test]
    fn settings_reach_the_disk_before_they_take_the_place_of_the_old_ones() {
        let src = include_str!("settings.rs");
        let body = &src[src.find("pub fn save(").unwrap()..];
        let body = &body[..body.find("\n    }").unwrap()];
        assert!(body.find(".sync_all()").expect("sync_all") < body.find("rename(").unwrap());
    }

    /// Projects and exports go under the folders Windows says (they may have been moved), whatever the home folder is.
    #[test]
    fn documents_and_videos_are_where_windows_has_them() {
        use windows::Win32::UI::Shell::{FOLDERID_Documents, SHGetFolderPathW};
        // asked in another way: the older call, by number (Documents 5, Videos 14)
        let old = |n: i32| {
            let mut b = [0u16; 260];
            unsafe { SHGetFolderPathW(None, n, None, 0, &mut b) }
                .ok()
                .map(|_| PathBuf::from(String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap()])))
        };
        for (id, n, name) in [(&FOLDERID_Documents, 5, "Documents"), (&FOLDERID_Videos, 14, "Videos")] {
            if let Some(o) = old(n) {
                assert_eq!(known_folder(id, name), o);
            }
        }
        // a folder Windows does not know: in the home folder
        assert!(known_folder(&GUID::from_u128(1), "Documents").ends_with("Documents"));
        if std::env::var_os("PLUME_CUT_PROJECTS").is_none() && std::env::var_os("PLUME_CUT_OUT").is_none() {
            assert_eq!(crate::project::projects_dir(), known_folder(&FOLDERID_Documents, "").join("Plume Cut"));
            assert_eq!(Settings::default().out_dir(), known_folder(&FOLDERID_Videos, "").join("Plume Cut"));
        }
    }
}
