//! Plume Music's settings, in %LOCALAPPDATA%\Plume\Music\settings.json.

use crate::library::{data_dir, music_folder};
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
    /// Behind "Now playing": "cover" (moving colors of the cover), "blur" (the cover, blurred), "gif", "plain", or a
    /// style that follows the music (`VISUALIZERS`).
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
    pub glass: bool,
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
    /// The person's own DeepL key, to translate lyrics with DeepL ("": MyMemory's free service, no key).
    pub deepl_key: String,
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
            stage_one: false,
            stage_shake: 2,
            lyrics_latin: false,
            foryou: true,
            history: true,
            deepl_key: String::new(),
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
        if let Ok(b) = serde_json::to_vec_pretty(self)
            && std::fs::write(&tmp, b).is_ok()
        {
            let _ = std::fs::rename(&tmp, Self::file());
        }
    }
    pub fn eq_cmd(&self) -> crate::eq::Params {
        crate::eq::Params { on: self.eq_on, gains: self.eq, preamp: self.preamp, auto: self.eq_auto }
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

    /// The height of the music videos (auto: by the window's height).
    pub fn clip_height(&self, window_h: f32) -> u32 {
        match self.clip_quality.parse::<u32>() {
            Ok(h) if (144..=2160).contains(&h) => h,
            _ => [360, 480, 720, 1080].into_iter().find(|h| *h as f32 >= window_h * 0.75).unwrap_or(1080),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
