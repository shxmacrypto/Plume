//! Plume Replay's settings, in settings.json. The start with Windows lives in the registry (`sys`).

use crate::files;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// What the person said of a program: a game to keep, or one to leave alone.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    /// The name of its program file, in small letters ("cs2.exe").
    pub exe: String,
    /// Its name, as it is shown.
    pub name: String,
    /// Kept, or never.
    pub take: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// "system", "dark", "light".
    pub theme: String,
    /// "system", or the code of a language of Plume (`plume_ui::lang::ALL`).
    pub lang: String,
    /// The first start was seen to its end.
    pub asked: bool,

    /// The last moments of games are kept (false: nothing is, until it is turned on again).
    pub on: bool,
    /// The key that saves a clip ("" : none). Plume Suite reads it for its list of shortcuts.
    pub key_save: String,
    /// How many seconds a clip holds.
    pub length: u32,

    /// "light", "normal", "best".
    pub sharp: String,
    /// The height of the clips at most (0: as the game).
    pub tall: u32,
    /// A game that the screen stretches is stretched in its clips too.
    pub stretch: bool,
    pub fps: u32,
    pub pointer: bool,

    /// "all": everything that is heard; "game": the game alone; "none".
    pub sound: String,
    pub mic: bool,
    /// The microphone for Windows ("" : the usual one), and its name, shown when it is not plugged in.
    pub mic_id: String,
    pub mic_name: String,
    /// In hundredths: 100 is as it is.
    pub mic_gain: u32,
    /// The microphone also has a track of its own, for editors.
    pub apart: bool,

    /// Where the clips are saved ("" : Videos\Plume Replay).
    pub folder: String,
    /// The limit of "Copy, small", in MB: what the place it is sent to accepts.
    pub small_mb: u32,

    /// A short sound once a clip is saved, and its volume (0 to 100).
    pub chime: bool,
    pub volume: u32,
    /// A word over the game once a clip is saved.
    pub toast: bool,

    /// The main screen is kept when no game is there.
    pub screen: bool,
    pub games: Vec<Rule>,
    /// Programs the question "is it a game?" was already asked about.
    pub met: Vec<String>,

    /// The volume of the player (0 to 100).
    pub player: u32,
    /// Where the window was: x, y, width, height, maximised.
    pub win: Option<(i32, i32, i32, i32, bool)>,
    /// It was said once that closing the window leaves the app near the clock.
    pub told: bool,

    /// The file on disk could be neither read nor moved aside: it is not written over.
    #[serde(skip)]
    pub hold: bool,
}

pub const LENGTHS: [u32; 5] = [15, 30, 60, 120, 300];
pub const SHARPS: [&str; 3] = ["light", "normal", "best"];
pub const TALLS: [u32; 4] = [720, 1080, 1440, 0];
pub const FPS: [u32; 2] = [30, 60];
pub const SOUNDS: [&str; 3] = ["all", "game", "none"];
/// Discord without Nitro (20 MB since August 2026), with its Basic offer, and other places.
pub const SMALLS: [u32; 4] = [10, 20, 50, 100];

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "system".into(),
            lang: "system".into(),
            asked: false,
            on: true,
            key_save: "Alt+F8".into(),
            length: 60,
            sharp: "normal".into(),
            tall: 1080,
            stretch: true,
            fps: 60,
            pointer: false,
            sound: "all".into(),
            mic: false,
            mic_id: String::new(),
            mic_name: String::new(),
            mic_gain: 100,
            apart: true,
            folder: String::new(),
            small_mb: 20,
            chime: true,
            volume: 60,
            toast: false,
            screen: false,
            games: vec![],
            met: vec![],
            player: 80,
            win: None,
            told: false,
            hold: false,
        }
    }
}

fn one_of<T: PartialEq + Clone>(v: &mut T, list: &[T], or: T) {
    if !list.contains(v) {
        *v = or;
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
        one_of(&mut self.length, &LENGTHS, 60);
        one_of(&mut self.tall, &TALLS, 1080);
        one_of(&mut self.fps, &FPS, 60);
        one_of(&mut self.small_mb, &SMALLS, 20);
        if !SHARPS.contains(&self.sharp.as_str()) {
            self.sharp = "normal".into();
        }
        if !SOUNDS.contains(&self.sound.as_str()) {
            self.sound = "all".into();
        }
        self.mic_gain = self.mic_gain.min(200);
        self.volume = self.volume.min(100);
        self.player = self.player.min(100);
        for r in &mut self.games {
            r.exe = r.exe.trim().to_lowercase();
        }
        self.games.retain(|r| !r.exe.is_empty());
        let extra = self.met.len().saturating_sub(300);
        self.met.drain(..extra);
    }

    pub fn save(&self, dir: &Path) -> bool {
        if self.hold {
            return false;
        }
        let _ = std::fs::create_dir_all(dir);
        serde_json::to_vec_pretty(self).is_ok_and(|b| files::write_whole(&dir.join("settings.json"), &b).is_ok())
    }

    /// Where the clips are saved.
    pub fn save_dir(&self) -> PathBuf {
        if self.folder.is_empty() { files::default_folder() } else { PathBuf::from(&self.folder) }
    }

    /// Says what a program is, in place of what was said before.
    pub fn rule(&mut self, exe: &str, name: &str, take: bool) {
        let exe = exe.to_lowercase();
        self.games.retain(|r| r.exe != exe);
        self.games.push(Rule { exe, name: name.into(), take });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("plume-replay-test-set-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn nothing_personal_is_kept_by_default() {
        let s = Settings::default();
        assert!(!s.mic, "the microphone is chosen, never supposed");
        assert!(!s.screen, "the screen outside games is chosen too");
        assert!(!s.asked);
        let mut c = s.clone();
        c.clean();
        assert_eq!(c, s, "the defaults are among the choices");
    }

    #[test]
    fn saved_and_read_back() {
        let d = folder("round");
        let mut s = Settings { length: 120, mic: true, folder: "D:\\Clips".into(), ..Default::default() };
        s.rule("CS2.exe", "Counter-Strike 2", true);
        s.rule("cs2.EXE", "Counter-Strike 2", false);
        assert_eq!(s.games.len(), 1, "the last word counts");
        assert!(s.save(&d));
        assert_eq!(Settings::load(&d), s);
        // an older or partial file: the rest by default; values the app does not offer are brought back
        std::fs::write(d.join("settings.json"), br#"{"theme":"dark","fps":7,"length":61,"sharp":"x","games":[{"exe":" A.EXE "},{"name":"no program"}]}"#)
            .unwrap();
        let s = Settings::load(&d);
        assert_eq!((s.theme.as_str(), s.fps, s.length, s.sharp.as_str(), s.chime), ("dark", 60, 60, "normal", true));
        assert_eq!(s.games, [Rule { exe: "a.exe".into(), ..Default::default() }]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_damaged_file_is_kept_aside() {
        let d = folder("bad");
        let bad = br#"{"folder": "D:\\Mine", "leng"#;
        std::fs::write(d.join("settings.json"), bad).unwrap();
        let s = Settings::load(&d);
        assert_eq!(s, Settings::default());
        assert!(s.save(&d));
        assert_eq!(std::fs::read(d.join("settings.json.bad")).unwrap(), bad);
        let _ = std::fs::remove_dir_all(&d);
    }
}
