//! Plume Snap's settings, in settings.json. The start with Windows lives in the registry (`sys`).

use crate::{area::Px, files};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// What has a global shortcut. The number of each is its identifier for Windows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Area,
    Window,
    Screen,
    Again,
    Text,
    Color,
    Record,
}

impl Act {
    pub const ALL: [Act; 7] = [Act::Area, Act::Window, Act::Screen, Act::Again, Act::Text, Act::Color, Act::Record];
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// "system", "dark", "light".
    pub theme: String,
    /// "system", or the code of a language of Plume (`plume_ui::lang::ALL`).
    pub lang: String,
    /// The shortcuts, in the order of [`Act::ALL`] ("" : none).
    pub key_area: String,
    pub key_window: String,
    pub key_screen: String,
    pub key_again: String,
    pub key_text: String,
    pub key_color: String,
    pub key_record: String,
    /// Print Screen starts a capture here instead of the Snipping Tool.
    pub print_screen: bool,
    /// What Windows had for its own use of Print Screen before (None: we changed nothing; -1: no value).
    pub print_screen_was: Option<i32>,

    /// The question of the first start (which key captures) was answered.
    pub asked: bool,

    /// Saving also copies the picture; copying also saves it.
    pub auto_copy: bool,
    pub auto_save: bool,
    /// A discreet word once a picture is saved or copied.
    pub notice: bool,
    /// The Share button, and whether what it does was explained.
    pub share: bool,
    pub share_known: bool,
    /// Where pictures and videos are saved ("" : Pictures\Plume Snap).
    pub folder: String,
    /// "png" or "jpg".
    pub format: String,
    /// JPEG quality, 1 to 100.
    pub quality: u8,
    /// The small preview after a capture, and for how long, in seconds (0: until it is closed).
    pub preview: bool,
    pub preview_secs: u32,
    /// The pointer is in the pictures.
    pub pointer: bool,
    /// The delay chosen in the window, in seconds.
    pub delay: u32,
    /// The area of last time.
    pub last: Option<Px>,
    /// "hex", "rgb", "hsl".
    pub color: String,

    /// Images per second of the videos.
    pub fps: u32,
    /// "small", "normal", "high".
    pub video: String,
    pub video_pointer: bool,
    /// The sound of the PC, the microphone.
    pub sound: bool,
    pub mic: bool,

    /// How much the captures kept without being saved may take, in MB (0: no limit).
    pub limit_mb: u32,

    /// The last colour and thickness (DIP) drawn with.
    pub ink: u32,
    pub thick: f32,

    /// The file on disk could be neither read nor moved aside: it is not written over.
    #[serde(skip)]
    pub hold: bool,
}

pub const LIMITS: [u32; 4] = [200, 500, 2000, 0];
pub const PREVIEW_SECS: [u32; 4] = [5, 8, 15, 0];
pub const FPS: [u32; 3] = [15, 30, 60];
pub const VIDEO: [&str; 3] = ["small", "normal", "high"];
pub const COLORS: [&str; 3] = ["hex", "rgb", "hsl"];

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "system".into(),
            lang: "system".into(),
            key_area: "Win+Alt+S".into(),
            key_window: String::new(),
            key_screen: String::new(),
            key_again: String::new(),
            key_text: String::new(),
            key_color: String::new(),
            key_record: String::new(),
            print_screen: false,
            print_screen_was: None,
            asked: false,
            auto_copy: false,
            auto_save: false,
            notice: true,
            share: true,
            share_known: false,
            folder: String::new(),
            format: "png".into(),
            quality: 90,
            preview: false,
            preview_secs: 8,
            pointer: false,
            delay: 0,
            last: None,
            color: "hex".into(),
            fps: 30,
            video: "normal".into(),
            video_pointer: true,
            sound: false,
            mic: false,
            limit_mb: 500,
            ink: 0xff3b30,
            thick: 4.0,
            hold: false,
        }
    }
}

impl Settings {
    /// The saved settings. A file that cannot be understood is moved aside before the defaults take over; one that can
    /// be neither read nor moved is left alone and nothing is saved this session (`hold`).
    pub fn load(dir: &Path) -> Settings {
        let path = dir.join("settings.json");
        let mut s = match files::read_patiently(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Settings::default(),
            r => r.ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_else(|| Settings { hold: !files::set_aside(&path), ..Settings::default() }),
        };
        s.clean();
        s
    }

    /// Brings values edited by hand back to what the app offers.
    fn clean(&mut self) {
        self.quality = self.quality.clamp(10, 100);
        self.thick = if self.thick.is_finite() { self.thick.clamp(1.0, 40.0) } else { 4.0 };
        self.ink &= 0xffffff;
        if !FPS.contains(&self.fps) {
            self.fps = 30;
        }
        if !crate::cli::DELAYS.contains(&self.delay) {
            self.delay = 0;
        }
        self.preview_secs = self.preview_secs.min(600);
        self.last = self.last.filter(|r| r.w > 0 && r.h > 0 && [r.x, r.y, r.w, r.h].iter().all(|v| v.abs() < 1_000_000));
    }

    pub fn save(&self, dir: &Path) -> bool {
        if self.hold {
            return false;
        }
        let _ = std::fs::create_dir_all(dir);
        serde_json::to_vec_pretty(self).is_ok_and(|b| files::write_whole(&dir.join("settings.json"), &b).is_ok())
    }

    /// Where pictures and videos are saved.
    pub fn save_dir(&self) -> PathBuf {
        if self.folder.is_empty() { files::default_folder() } else { PathBuf::from(&self.folder) }
    }

    pub fn key(&self, a: Act) -> &str {
        match a {
            Act::Area => &self.key_area,
            Act::Window => &self.key_window,
            Act::Screen => &self.key_screen,
            Act::Again => &self.key_again,
            Act::Text => &self.key_text,
            Act::Color => &self.key_color,
            Act::Record => &self.key_record,
        }
    }

    pub fn set_key(&mut self, a: Act, keys: String) {
        *match a {
            Act::Area => &mut self.key_area,
            Act::Window => &mut self.key_window,
            Act::Screen => &mut self.key_screen,
            Act::Again => &mut self.key_again,
            Act::Text => &mut self.key_text,
            Act::Color => &mut self.key_color,
            Act::Record => &mut self.key_record,
        } = keys;
    }

    pub fn picture_format(&self) -> crate::pic::Format {
        if self.format == "jpg" { crate::pic::Format::Jpeg(self.quality) } else { crate::pic::Format::Png }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plume-snap-test-set-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn nothing_is_listened_to_nor_taken_over_by_default() {
        let s = Settings::default();
        assert!(!s.sound && !s.mic, "no sound before it is chosen");
        assert!(!s.print_screen && s.print_screen_was.is_none());
        assert_eq!(Act::ALL.iter().filter(|a| !s.key(**a).is_empty()).count(), 1);
        assert!(crate::keys::Hotkey::parse(&s.key_area).is_some());
    }

    #[test]
    fn saved_and_read_back() {
        let d = folder("round");
        let mut s = Settings { last: Some(crate::area::px(-1900, 20, 300, 200)), ..Default::default() };
        for (i, a) in Act::ALL.iter().enumerate() {
            s.set_key(*a, format!("Ctrl+Alt+{i}"));
        }
        assert!(s.save(&d));
        assert_eq!(Settings::load(&d), s);
        // an older or partial file: the rest by default; values out of range are brought back
        std::fs::write(d.join("settings.json"), br#"{"theme":"dark","fps":7,"quality":0,"last":{"x":0,"y":0,"w":0,"h":5}}"#).unwrap();
        let s = Settings::load(&d);
        assert_eq!((s.theme.as_str(), s.fps, s.quality, s.last, s.notice), ("dark", 30, 10, None, true));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_damaged_file_is_kept_aside() {
        let d = folder("bad");
        let bad = br#"{"folder": "D:\\Mine", "forma"#;
        std::fs::write(d.join("settings.json"), bad).unwrap();
        let s = Settings::load(&d);
        assert_eq!(s, Settings::default());
        assert!(s.save(&d));
        assert_eq!(std::fs::read(d.join("settings.json.bad")).unwrap(), bad);
        let _ = std::fs::remove_dir_all(&d);
    }
}
