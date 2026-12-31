//! Plume Music's settings, in %LOCALAPPDATA%\Plume\Music\settings.json.

use crate::library::{Track, data_dir, music_folder};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Backgrounds of "Now playing" that follow the music.
pub const VISUALIZERS: [&str; 9] = ["bars", "circle", "waves", "particles", "aurora", "fluid", "silk", "spectrum", "tide"];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// "system", "dark", "light".
    pub theme: String,
    /// "cover" (the playing song's color), or a fixed color: "rose", "teal", "blue", "green", "orange", "violet".
    pub accent: String,
    /// Behind "Now playing": "cover" (moving colors of the cover), "blur" (the cover, blurred), "gif", "plain", "video"
    /// (the song's music video), or a style that follows the music (`VISUALIZERS`).
    pub background: String,
    /// How much the visualizer moves, and how softly (0..1).
    pub viz_sensitivity: f32,
    pub viz_smoothing: f32,
    pub gif: Option<PathBuf>,
    /// The GIF also behind the whole window, softly.
    pub gif_everywhere: bool,
    /// Apple Music's motion covers when the album has one (needs FFmpeg).
    pub animated_covers: bool,
    /// Fewer animations (also follows Windows' setting).
    pub reduce_motion: bool,
    /// Liquid glass: the sidebar, the player bar, menus, cards and the panels of "Now playing" become glass that bends
    /// and frosts what is behind it, with bouncier movements (asks more of the graphics card). Off: as before.
    /// This is the glass IN EFFECT (`settle_glass`): the person's own choice once they made one, otherwise the Glass
    /// switch of Plume Suite. Not written to the file.
    #[serde(skip)]
    pub glass: bool,
    /// The person's own choice of Liquid glass (kept under the old name: files from before say what they chose).
    #[serde(rename = "glass")]
    pub glass_own: bool,
    /// The person has set Music's own switch: from then on their choice wins over Plume Suite's Glass switch.
    pub glass_chosen: bool,
    /// 0 subtle (more frost, a light bend), 1 strong (clearer, a deep bend, colors split at the rim).
    pub glass_strength: u8,
    pub crossfade: f32,
    pub gapless: bool,
    pub normalize: bool,
    pub eq_on: bool,
    pub eq: [f32; 10],
    pub preamp: f32,
    pub preset: String,
    /// Lowers the preamp by as much as the curve rises (the equalizer never clips).
    pub eq_auto: bool,
    pub volume: f32,
    /// The volume the speaker button gives back (what was heard before the silence).
    pub volume_before: f32,
    /// When the queue ends, keep playing similar songs (YouTube Music radio).
    pub autoplay: bool,
    pub explicit: bool,
    /// The version of a song to pick when both exist: "" (no preference), "explicit" or "clean".
    pub version: String,
    /// "m4a" (as YouTube serves it, no loss) or "mp3" (320 kbps, needs FFmpeg).
    pub format: String,
    pub download_dir: PathBuf,
    /// Room for streamed songs (MB; 0: no limit). The often played ones stay, the others go first.
    pub cache_mb: u64,
    /// Streamed songs played less than this are "heard once"; from it (or liked) they stay in the cache.
    pub cache_keep_plays: u32,
    /// A song heard once is deleted this many songs after it (0: kept until the room runs out).
    pub cache_drop_after: u32,
    /// Height of the music videos behind "Now playing" ("auto", "360", "480", "720", "1080").
    pub clip_quality: String,
    /// 0 small, 1 medium, 2 large.
    pub lyrics_size: u8,
    pub lang: String,
    pub sidebar_small: bool,
    /// The lists of songs shown by one of their columns (`order::Sort`): the list ("songs", "liked", a playlist's id…)
    /// and the column. A list not here is in its own order.
    pub sorts: std::collections::BTreeMap<String, String>,
    pub shuffle: bool,
    /// 0 off, 1 all, 2 one.
    pub repeat: u8,
    pub show_lyrics_panel: bool,
    /// Beside the cover in "Now playing": "" (nothing), "lyrics", "queue".
    pub now_panel: String,
    pub notify: bool,
    /// The name shown to the others in a Jam ("": Guest).
    pub jam_name: String,
    /// The song playing, on the person's Discord profile: on unless the person switches it off. (Kept under a new
    /// name: under the old one every settings file says "off", from the time no build could show anything.)
    #[serde(rename = "discord_presence")]
    pub discord: bool,
    /// The lyrics over games: its theme (`overlay::THEMES`), the color of the line sung (`overlay::COLORS`),
    /// the size of the words (0 small, 1 medium, 2 large) and how dark behind them (0..1).
    pub overlay_theme: String,
    pub overlay_color: String,
    pub overlay_size: u8,
    pub overlay_bg: f32,
    /// Where each theme was left on the screen (pixels: x, y, width, height).
    pub overlay_rects: std::collections::BTreeMap<String, [i32; 4]>,
    /// Plume Music goes down to the taskbar when the overlay is shown.
    pub overlay_minimize: bool,
    /// The seek bar shows the shape of the song (ui/wave.rs).
    pub seek_wave: bool,
    /// The mini player (ui/mini.rs): its shape (0 strip, 1 card, 2 big cover), its width (0: the usual one), where it was
    /// left on the screen (pixels), and whether it shows the line being sung.
    pub mini_form: u8,
    pub mini_w: f32,
    pub mini_at: Option<[i32; 2]>,
    pub mini_lines: bool,
    /// The stage (the music video and the words alone): one word at a time instead of the line filling up.
    pub stage_one: bool,
    /// How hard a heavy bass shakes the letters of the stage: 0 off, 1 soft, 2 normal, 3 strong.
    pub stage_shake: u8,
    /// The lyrics' lines also in Latin letters, under them (when their script is read so: `romanize`).
    pub lyrics_latin: bool,
    /// "For you" on the Search page: the genres of the person's songs learned from Apple's search, songs and mixes
    /// from YouTube Music. Off: nothing is asked.
    pub foryou: bool,
    /// The listening history (history.tsv, on this PC only), for the Recap and "For you". Off: nothing is kept.
    pub history: bool,
    /// "Play on": the output Plume Music plays to (Windows' endpoint id), "" for Windows' default output. Windows' own
    /// default is never changed.
    pub output: String,
    /// The person's own DeepL key, to translate lyrics with DeepL ("": MyMemory's free service, no key). In memory
    /// only: the file holds it protected by Windows for this user (`deepl_sealed`, DPAPI).
    #[serde(skip)]
    pub deepl_key: String,
    /// The key as versions before 2.0 wrote it, in clear: read once (then written protected), always written empty
    /// (an older version then finds no key and asks for it again).
    #[serde(rename = "deepl_key")]
    deepl_clear: String,
    /// The key protected by DPAPI, base64url.
    deepl_sealed: String,
    /// settings.json was there but could not be read (another program held it): never written over this session.
    #[serde(skip)]
    pub frozen: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "system".into(),
            accent: "rose".into(),
            background: "cover".into(),
            viz_sensitivity: 0.5,
            viz_smoothing: 0.5,
            gif: None,
            gif_everywhere: false,
            animated_covers: true,
            reduce_motion: false,
            glass: false,
            glass_own: false,
            glass_chosen: false,
            glass_strength: 0,
            crossfade: 0.0,
            gapless: true,
            normalize: true,
            eq_on: false,
            eq: [0.0; 10],
            preamp: 0.0,
            preset: "Flat".into(),
            eq_auto: true,
            volume: 0.8,
            volume_before: 0.8,
            output: String::new(),
            autoplay: true,
            explicit: true,
            version: String::new(),
            format: "m4a".into(),
            download_dir: music_folder().join("Plume Music"),
            cache_mb: 2048,
            cache_keep_plays: 3,
            cache_drop_after: 0,
            clip_quality: "720".into(),
            lyrics_size: 1,
            lang: "system".into(),
            sidebar_small: false,
            sorts: Default::default(),
            shuffle: false,
            repeat: 0,
            show_lyrics_panel: false,
            now_panel: String::new(),
            notify: true,
            jam_name: String::new(),
            discord: true,
            overlay_theme: "shadow".into(),
            overlay_color: "cover".into(),
            overlay_size: 1,
            overlay_bg: 0.0,
            overlay_rects: Default::default(),
            overlay_minimize: true,
            seek_wave: true,
            mini_form: 1,
            mini_w: 0.0,
            mini_at: None,
            mini_lines: true,
            stage_one: false,
            stage_shake: 2,
            lyrics_latin: false,
            foryou: true,
            history: true,
            deepl_key: String::new(),
            deepl_clear: String::new(),
            deepl_sealed: String::new(),
            frozen: false,
        }
    }
}

impl Settings {
    fn file() -> PathBuf {
        data_dir().join("settings.json")
    }
    pub fn load() -> Settings {
        let mut s = Self::load_from(&Self::file());
        s.settle_glass(plume_ui::look::suite_glass());
        s
    }

    /// The settings of a file (a damaged one is set aside, one held by another program is never written over: see
    /// `library::read_state`).
    fn load_from(path: &std::path::Path) -> Settings {
        let (s, may_write) = crate::library::read_state::<Settings>(path);
        let mut s = s.unwrap_or_default();
        s.frozen = !may_write;
        // the DeepL key: protected, or in clear from an older version (then written protected at once)
        let opened = crate::link::store::open(&s.deepl_sealed).and_then(|b| String::from_utf8(b).ok());
        let clear = std::mem::take(&mut s.deepl_clear);
        s.deepl_key = opened.unwrap_or_default();
        if s.deepl_key.is_empty() && !clear.trim().is_empty() {
            s.deepl_key = clear;
            s.save_to(path);
        }
        s
    }

    /// Sets `glass`, the Liquid glass in effect, from the person's choice and Plume Suite's Glass switch (`suite`).
    pub fn settle_glass(&mut self, suite: bool) {
        self.glass = glass_in_effect(self.glass_own, self.glass_chosen, suite);
    }

    /// The person sets Music's own switch: their choice, from now on.
    pub fn choose_glass(&mut self, on: bool) {
        self.glass_own = on;
        self.glass_chosen = true;
        self.glass = on;
    }
    pub fn save(&self) {
        self.save_to(&Self::file());
    }

    fn save_to(&self, path: &std::path::Path) {
        if self.frozen {
            return;
        }
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let tmp = path.with_extension("tmp");
        let mut disk = self.clone();
        disk.deepl_clear.clear();
        disk.deepl_sealed = if self.deepl_key.is_empty() { String::new() } else { crate::link::store::seal(self.deepl_key.as_bytes()) };
        if let Ok(b) = serde_json::to_vec_pretty(&disk)
            && std::fs::write(&tmp, b).is_ok()
        {
            let _ = std::fs::rename(&tmp, path);
        }
    }
    pub fn eq_cmd(&self) -> crate::eq::Params {
        crate::eq::Params { on: self.eq_on, gains: self.eq, preamp: self.preamp, auto: self.eq_auto }
    }

    /// The volume, moved by the person.
    pub fn move_volume(&mut self, to: f32) {
        let to = to.clamp(0.0, 1.0);
        self.volume = if to < HEARD { 0.0 } else { to };
    }

    /// Before the volume is moved (a slider dragged: when the drag begins, it goes through every value): the speaker
    /// button gives this one back if it ends in silence.
    pub fn keep_volume(&mut self) {
        if self.volume >= HEARD {
            self.volume_before = self.volume;
        }
    }

    /// The speaker button: silence, or the sound as it was before (also when the silence is from last time).
    pub fn toggle_mute(&mut self) {
        let before = if self.volume_before >= HEARD { self.volume_before } else { Settings::default().volume };
        self.keep_volume();
        self.move_volume(if self.volume >= HEARD { 0.0 } else { before });
    }

    /// The version to prefer: Some(true) explicit, Some(false) clean (also when explicit songs are not allowed).
    pub fn want_explicit(&self) -> Option<bool> {
        if !self.explicit {
            return Some(false);
        }
        match self.version.as_str() {
            "explicit" => Some(true),
            "clean" => Some(false),
            _ => None,
        }
    }

    /// The song may be proposed ("Allow explicit songs").
    pub fn allows(&self, t: &Track) -> bool {
        self.explicit || !t.explicit
    }

    /// Songs found (a search, a radio): the wanted version of each when both are there, none that is not allowed.
    pub fn versions(&self, list: Vec<Track>) -> Vec<Track> {
        let mut list = crate::yt::prefer(list, self.want_explicit());
        list.retain(|t| self.allows(t));
        list
    }

    /// The height of the music videos (auto: by the window's height).
    pub fn clip_height(&self, window_h: f32) -> u32 {
        match self.clip_quality.parse::<u32>() {
            Ok(h) if (144..=2160).contains(&h) => h,
            _ => [360, 480, 720, 1080].into_iter().find(|h| *h as f32 >= window_h * 0.75).unwrap_or(1080),
        }
    }
}

/// Under this volume nothing is heard: the same as 0.
const HEARD: f32 = 0.005;

/// Liquid glass in effect: the person's own choice once they set Music's switch (`chosen`); before that, Plume
/// Suite's Glass switch (`suite`). A file from before this rule that says "on" was the person's doing (the switch was
/// off by default), so it stays on.
pub fn glass_in_effect(own: bool, chosen: bool, suite: bool) -> bool {
    if chosen { own } else { own || suite }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A damaged settings.json is set aside (kept), one held by another program is never written over (audit #2).
    #[test]
    fn settings_that_cannot_be_read_are_not_lost() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = std::env::temp_dir().join(format!("plume-music-test-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let path = d.join("settings.json");
        std::fs::write(&path, br#"{"theme":"light","volume":"#).unwrap();
        let s = Settings::load_from(&path);
        assert!(!s.frozen && s.theme == Settings::default().theme);
        s.save_to(&path);
        let aside: Vec<_> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.path()).filter(|p| p != &path).collect();
        assert_eq!(aside.len(), 1);
        assert_eq!(std::fs::read(&aside[0]).unwrap(), br#"{"theme":"light","volume":"#);
        // held by another program
        let mine = br#"{"theme":"light"}"#;
        std::fs::write(&path, mine).unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
        let s = Settings::load_from(&path);
        drop(held);
        assert!(s.frozen);
        s.save_to(&path);
        assert_eq!(std::fs::read(&path).unwrap(), mine);
        assert_eq!(Settings::load_from(&path).theme, "light");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The DeepL key is never in clear in the file; one written in clear by an older version is read, then written
    /// protected; the file still opens in an older version (its key field is empty: it asks for the key again).
    #[test]
    fn the_deepl_key_is_protected_in_the_file() {
        let d = std::env::temp_dir().join(format!("plume-music-test-deepl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let path = d.join("settings.json");
        let key = "0123456789abcdef0123-4567:fx";
        // as 1.9.0 wrote it
        std::fs::write(&path, format!(r#"{{"theme":"dark","deepl_key":"{key}"}}"#)).unwrap();
        let s = Settings::load_from(&path);
        assert_eq!(s.deepl_key, key);
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(!text.contains(key), "written protected at once: {text}");
        assert_eq!(Settings::load_from(&path).deepl_key, key);
        // what an older version reads of it: a settings file with no key
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["deepl_key"], "");
        assert_eq!(v["theme"], "dark");
        // removed: nothing left
        let mut s = Settings::load_from(&path);
        s.deepl_key.clear();
        s.save_to(&path);
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!((v["deepl_key"].as_str(), v["deepl_sealed"].as_str()), (Some(""), Some("")));
        assert_eq!(Settings::load_from(&path).deepl_key, "");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Closed while muted, or the volume moved down to 0: the speaker button always brings the sound back.
    #[test]
    fn the_speaker_button_gives_the_sound_back() {
        let again = |s: &Settings| serde_json::from_str::<Settings>(&serde_json::to_string(s).unwrap()).unwrap();
        let mut s = Settings { volume: 0.6, ..Default::default() };
        s.toggle_mute();
        assert_eq!(s.volume, 0.0);
        let mut s = again(&s);
        s.toggle_mute();
        assert_eq!(s.volume, 0.6);
        // a file from before, closed while muted
        let mut old: Settings = serde_json::from_str(r#"{"volume":0.0}"#).unwrap();
        old.toggle_mute();
        assert_eq!(old.volume, 0.8);
        // the slider dragged to 0: back where the drag began
        let mut s = Settings { volume: 0.3, ..Default::default() };
        s.keep_volume();
        for v in [0.2, 0.01, 0.0] {
            s.move_volume(v);
        }
        s.toggle_mute();
        assert_eq!(s.volume, 0.3);
        // the wheel, down to 0
        for _ in 0..9 {
            s.keep_volume();
            s.move_volume(s.volume - 0.05);
        }
        assert_eq!(s.volume, 0.0);
        s.toggle_mute();
        assert!(s.volume > 0.0);
        s.move_volume(1.4);
        assert_eq!(s.volume, 1.0);
    }

    #[test]
    fn liquid_glass_follows_the_suite_until_the_person_chooses() {
        // never touched: Plume Suite's Glass switch decides
        assert!(!glass_in_effect(false, false, false));
        assert!(glass_in_effect(false, false, true));
        // their own choice wins, either way
        assert!(glass_in_effect(true, true, false));
        assert!(!glass_in_effect(false, true, true));
        assert!(glass_in_effect(true, true, true));
        // a file from before (1.4 to 1.6) with the glass switched on by the person: still on
        assert!(glass_in_effect(true, false, false));
    }

    #[test]
    fn liquid_glass_in_a_settings_file() {
        // a file from before: "glass" is the person's own choice, nothing says they chose
        let mut old: Settings = serde_json::from_str(r#"{"glass":false}"#).unwrap();
        old.settle_glass(true);
        assert!(old.glass && !old.glass_own && !old.glass_chosen);
        let mut on: Settings = serde_json::from_str(r#"{"glass":true}"#).unwrap();
        on.settle_glass(false);
        assert!(on.glass);
        // the switch set to off by the person while the suite's Glass is on: off, and it stays so in the file
        let mut s = Settings::default();
        s.settle_glass(true);
        assert!(s.glass);
        s.choose_glass(false);
        assert!(!s.glass);
        let text = serde_json::to_string(&s).unwrap();
        let mut again: Settings = serde_json::from_str(&text).unwrap();
        again.settle_glass(true);
        assert!(!again.glass && again.glass_chosen);
        // the glass in effect is never written: following the suite does not become the person's choice
        let mut follows = Settings::default();
        follows.settle_glass(true);
        let v: serde_json::Value = serde_json::to_value(&follows).unwrap();
        assert_eq!((v["glass"].as_bool(), v["glass_chosen"].as_bool()), (Some(false), Some(false)));
        // and chosen on: written on
        follows.choose_glass(true);
        let v: serde_json::Value = serde_json::to_value(&follows).unwrap();
        assert_eq!((v["glass"].as_bool(), v["glass_chosen"].as_bool()), (Some(true), Some(true)));
    }

    /// What a radio gives, with "Allow explicit songs" on and off.
    #[test]
    fn songs_found_follow_the_explicit_choice() {
        let song = |id: &str, title: &str, explicit| Track {
            key: format!("yt:{id}"),
            title: title.into(),
            artist: "The Tin Boats".into(),
            dur: 200.0,
            explicit,
            ..Default::default()
        };
        let list = vec![song("a", "Paper Kettle", true), song("b", "Slow Harbour", false), song("c", "Paper Kettle", false), song("d", "Night Bus", true)];
        let keys = |s: &Settings| s.versions(list.clone()).into_iter().map(|t| t.key).collect::<Vec<_>>();
        let mut s = Settings::default();
        assert_eq!(keys(&s), ["yt:a", "yt:b", "yt:c", "yt:d"]);
        s.explicit = false;
        assert_eq!(keys(&s), ["yt:c", "yt:b"]);
    }

    #[test]
    fn glass_is_off_by_default_and_old_files_keep_it_off() {
        let s = Settings::default();
        assert!(!s.glass);
        assert_eq!(s.glass_strength, 0);
        // a settings file from before the glass
        let old: Settings = serde_json::from_str(r#"{"theme":"dark","overlay_theme":"card"}"#).unwrap();
        assert!(!old.glass && old.glass_strength == 0 && old.overlay_theme == "card");
    }

    #[test]
    fn the_stage_shakes_as_before_and_latin_letters_are_asked_for() {
        // a settings file from before these two: the shake of before (normal), no Latin letters
        let old: Settings = serde_json::from_str(r#"{"theme":"dark","stage_one":true}"#).unwrap();
        assert_eq!((old.stage_shake, old.lyrics_latin, old.stage_one), (2, false, true));
        assert_eq!(Settings::default().stage_shake, 2);
    }
}
