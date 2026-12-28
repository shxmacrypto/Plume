//! Plume Boost's settings, in %LOCALAPPDATA%\Plume\Boost\settings.json, next to the undo log (undo.json).
//! PLUME_BOOST_DIR replaces the folder; with the imaginary PC of the tests, both files live in its folder instead, so
//! a test never mixes with the real log.

use serde::{Deserialize, Serialize};
use std::{io::Write, path::PathBuf, sync::OnceLock};

static DIR: OnceLock<PathBuf> = OnceLock::new();

pub fn init_dir(test_dir: Option<PathBuf>) {
    let d = if let Some(d) = std::env::var_os("PLUME_BOOST_DIR") {
        PathBuf::from(d)
    } else if let Some(t) = test_dir {
        t
    } else {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Plume").join("Boost")
    };
    let _ = DIR.set(d);
}

pub fn data_dir() -> PathBuf {
    DIR.get().cloned().unwrap_or_else(|| std::env::temp_dir().join("plume-boost"))
}

/// Writes a file through a temporary one renamed over it: never half-written, and the old one stays when it fails.
/// `flush`: it is on the disk, under its name, when this returns. For what must still be there if the PC stops a moment
/// later (a graphics card change can freeze it).
pub fn put(file: &std::path::Path, bytes: &[u8], flush: bool) -> std::io::Result<()> {
    if let Some(d) = file.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = file.with_extension("tmp");
    let write = || {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        if flush {
            f.sync_all()?;
        }
        drop(f);
        std::fs::rename(&tmp, file)
    };
    write().inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    if flush {
        // (its new name too; the contents are safe already, so a refusal here is not a failure)
        let _ = std::fs::OpenOptions::new().write(true).open(file).and_then(|f| f.sync_all());
    }
    Ok(())
}

/// Writes a JSON file that must survive a PC that stops right after (see [`put`]). False when it could not be written.
pub fn save_json<T: Serialize>(file: &std::path::Path, v: &T) -> bool {
    serde_json::to_vec_pretty(v).is_ok_and(|b| put(file, &b, true).is_ok())
}

/// What is said when a file could not be written.
pub fn disk_refused() -> &'static str {
    crate::i18n::tf("The disk refused to write.", "Le disque a refusé l'écriture.")
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// "system", "dark", "light".
    pub theme: String,
    /// "system", or the code of a language of Plume ("en", "fr", "de"…; see `plume_ui::lang::ALL`).
    pub lang: String,
    /// "overview", "tweaks", "cpu", "gpu", "changes", "settings".
    pub page: String,
    /// "gaming", "balanced", "battery", or "" when the ticks were changed by hand.
    pub profile: String,
    /// The ticked tweaks (kept across a restart as administrator).
    pub ticked: Vec<String>,
    /// The tweaks switched off again, waiting for Apply (kept across that restart too).
    pub offs: Vec<String>,
    /// Offer a System Restore point before applying (the switch of the Apply dialog starts on).
    pub restore_point: bool,
    /// Keep a copy of each snapshot with Plume Backup.
    pub backup: bool,
    /// The graphics card shown on the Graphics page (its id).
    pub gpu_card: String,
    /// The always-on-top monitor is open.
    pub monitor: bool,
    /// Applying the graphics profile at sign-in is paused (after a crash or a driver reset blamed on it).
    pub gpu_signin_blocked: bool,
    /// Why it was paused (a `gpu::Reason` code, translated when shown), shown on the Graphics page.
    pub gpu_notice: String,
    /// The user accepted Intel's overclocking waiver.
    pub intel_waiver: bool,
    /// The unreadable undo lists kept aside (their names) that the person was told about.
    pub told_logs: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "system".into(),
            lang: "system".into(),
            page: "overview".into(),
            profile: String::new(),
            ticked: Vec::new(),
            offs: Vec::new(),
            restore_point: true,
            backup: true,
            gpu_card: String::new(),
            monitor: false,
            gpu_signin_blocked: false,
            gpu_notice: String::new(),
            intel_waiver: false,
            told_logs: Vec::new(),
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
    /// (not flushed: saved on the window's thread at each switch, and nothing there is needed to put the PC back)
    pub fn save(&self) {
        if let Ok(b) = serde_json::to_vec_pretty(self) {
            let _ = put(&Self::file(), &b, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_or_partial_files_still_load() {
        let s: Settings = serde_json::from_str(r#"{"profile":"gaming","ticked":["hags"]}"#).unwrap();
        assert_eq!((s.profile.as_str(), s.ticked.len(), s.restore_point, s.theme.as_str()), ("gaming", 1, true, "system"));
        let back: Settings = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
    }

    /// What a change of a graphics card relies on is on the disk before the change: its bytes, then its name.
    #[test]
    fn what_undo_needs_is_flushed_before_it_takes_its_name() {
        let src = include_str!("settings.rs");
        let body = &src[src.find("pub fn put(").unwrap()..src.find("pub fn save_json").unwrap()];
        let (flush, name) = (body.find("sync_all()").unwrap(), body.find("fs::rename(").unwrap());
        assert!(flush < name && body[name..].contains("sync_all()"));
        let engine = include_str!("engine.rs");
        let save = &engine[engine.find("fn save(&self)").unwrap()..];
        assert!(save[..save.find("\n    }\n").unwrap()].contains("crate::settings::put(f, &b, true)"));

        let d = std::env::temp_dir().join(format!("plume-boost-put-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let f = d.join("a.json");
        assert!(save_json(&f, &1) && save_json(&f, &2));
        assert_eq!(std::fs::read(&f).unwrap(), b"2");
        // the name can't be taken: the old file stays, and nothing else
        std::fs::remove_file(&f).unwrap();
        std::fs::create_dir_all(f.join("in the way")).unwrap();
        assert!(!save_json(&f, &3));
        assert!(!d.join("a.tmp").exists() && f.join("in the way").is_dir());
        let _ = std::fs::remove_dir_all(&d);
    }
}
