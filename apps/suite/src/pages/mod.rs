//! The pages of Plume Suite next to the list of apps: Today, and the four pages of Settings (Appearance, Startup
//! and shortcuts, Move to another PC, Repair). Each page is one file that implements [`Page`]; the window
//! (`ui.rs`) owns the titles, the scrolling, the hover and the dialogs, and hands the page a column to paint in.
//!
//! A page's texts are written in English with [`tr`], with their French in `i18n.rs` of this folder; the other
//! languages come from `tools/i18n/<code>/suite-pages.json` (the generated `i18n_more.rs`).

use crate::ui::Hub;
use plume_ui::{Canvas, Cx, Event, Sender};
use std::any::Any;

pub mod autostart;
pub mod autostart_core;
pub mod i18n;
#[rustfmt::skip]
pub mod i18n_more;
pub mod look;
pub mod moving;
pub mod moving_core;
pub mod repair;
pub mod repair_core;
pub mod rows;
pub mod today;
pub mod today_core;

pub use i18n::tr;

/// The place of each page in [`Hub::pages`].
pub const TODAY: usize = 0;
pub const LOOK: usize = 1;
pub const AUTOSTART: usize = 2;
pub const MOVING: usize = 3;
pub const REPAIR: usize = 4;
pub const COUNT: usize = 5;

/// One page. The window takes the page out of its slot for the time of a call, so a page may use `hub` freely
/// (its theme, `hub.page_button`, `hub.toggle`, `hub.page_choices`, `hub.page_hit`, `hub.page_st`, `hub.say`, `hub.ask`, `hub.win`),
/// except reach its own slot.
pub trait Page: Any {
    /// The page comes on screen (its tab is chosen, or the window comes back to the front while it shows): read
    /// again what may have changed outside.
    fn shown(&mut self, _hub: &mut Hub, _cx: &mut Cx) {}

    /// The page leaves the screen (another tab or page is chosen): close what floats over it (a text field, a
    /// little menu).
    fn hidden(&mut self, _hub: &mut Hub, _cx: &mut Cx) {}

    /// One line under the page's title.
    fn intro(&self) -> &'static str {
        ""
    }

    /// Paints the page in the column that starts at `x`, `y` and is `w` wide (`y` already holds the scrolling:
    /// paint everything, the window clips), and returns the height it took. Clickable places are declared with
    /// `hub.page_hit(rect, n)` or by the helpers that take an `n`; `n` is the page's own number for that place.
    fn paint(&mut self, hub: &mut Hub, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32;

    /// A click on the place `n` (also: the OK of a dialog opened with `hub.ask(.., n)`).
    fn act(&mut self, n: u16, hub: &mut Hub, cx: &mut Cx);

    /// Every event of the window while the page shows, before the window uses it. True: the page took it.
    fn event(&mut self, _ev: &Event, _hub: &mut Hub, _cx: &mut Cx) -> bool {
        false
    }

    /// What the page shows, for the test hook (`{"cmd":"page"}`).
    #[cfg_attr(not(feature = "test-hook"), allow(dead_code))] // read by the test hook only
    fn state(&self) -> serde_json::Value {
        serde_json::Value::Null
    }

    fn as_any(&mut self) -> &mut dyn Any;
}

/// The five pages, in the order of the constants above.
pub fn all() -> [Option<Box<dyn Page>>; COUNT] {
    [
        Some(Box::new(today::Today::new())),
        Some(Box::new(look::Look::new())),
        Some(Box::new(autostart::Autostart::new())),
        Some(Box::new(moving::Moving::new())),
        Some(Box::new(repair::Repair::new())),
    ]
}

/// From another thread: runs `f` on the page `k` (of type `T`) in the window's thread, then repaints. The way a
/// page gets the result of its background work (`let sender = hub.win.sender();` before the thread starts).
pub fn later<T: Page>(sender: &Sender, k: usize, f: impl FnOnce(&mut T, &mut Hub, &mut Cx) + Send + 'static) {
    sender.send(move |h, cx| {
        if let Some(hub) = h.as_any().downcast_mut::<Hub>() {
            hub.with_page(k, cx, |page, hub, cx| {
                if let Some(t) = page.as_any().downcast_mut::<T>() {
                    f(t, hub, cx);
                }
            });
            cx.repaint();
        }
    });
}

/// Plume Suite's own settings file (`%LOCALAPPDATA%\Plume\Suite\settings.json`), which every Plume app reads when
/// it opens: one flat JSON object, written compact (the apps look for `"lang":"fr"` without spaces).
pub fn settings() -> serde_json::Map<String, serde_json::Value> {
    std::fs::read_to_string(crate::apps::data_dir().join("settings.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(t.trim_start_matches('\u{feff}')).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

/// Changes one value of the settings file and keeps the others (null: removes it).
pub fn set_setting(key: &str, value: serde_json::Value) {
    set_setting_in(&crate::apps::data_dir(), key, value);
}

/// [`set_setting`] in the folder `dir`. The file is written whole, through a temporary file renamed over it: an
/// interrupted write never leaves half a file. A file that is there but cannot be read now (another program holds it)
/// is left alone and nothing is written; one that is read but is not a settings object is kept aside as
/// `settings.damaged.json` before a new one is written. Returns whether the value was written.
pub fn set_setting_in(dir: &std::path::Path, key: &str, value: serde_json::Value) -> bool {
    let path = dir.join("settings.json");
    let mut all = match std::fs::read(&path) {
        Ok(bytes) => {
            let parsed = std::str::from_utf8(&bytes)
                .ok()
                .and_then(|t| serde_json::from_str::<serde_json::Value>(t.trim_start_matches('\u{feff}')).ok())
                .and_then(|v| v.as_object().cloned());
            match parsed {
                Some(all) => all,
                None => {
                    if std::fs::rename(&path, dir.join("settings.damaged.json")).is_err() {
                        return false;
                    }
                    serde_json::Map::new()
                }
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::Map::new(),
        // there, but not readable now: never replaced by a file that would hold only this value
        Err(_) => return false,
    };
    if value.is_null() {
        all.remove(key);
    } else {
        all.insert(key.to_string(), value);
    }
    let _ = std::fs::create_dir_all(dir);
    let tmp = dir.join("settings.json.tmp");
    // on the disk before it takes the old one's place: a power cut leaves one or the other, whole
    let written = std::fs::File::create(&tmp).and_then(|mut f| {
        std::io::Write::write_all(&mut f, serde_json::Value::Object(all).to_string().as_bytes())?;
        f.sync_all()
    });
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
        return false;
    }
    // an app reading the file at that very moment can make the rename wait a little
    for _ in 0..5 {
        if std::fs::rename(&tmp, &path).is_ok() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(40));
    }
    let _ = std::fs::remove_file(&tmp);
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::os::windows::fs::OpenOptionsExt;

    fn temp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("plume-suite-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn read(dir: &std::path::Path) -> Value {
        serde_json::from_slice(&std::fs::read(dir.join("settings.json")).unwrap()).unwrap()
    }

    /// One value changes, the others stay, nothing is left behind, and the file stays compact.
    #[test]
    fn one_value_changes_and_the_others_stay() {
        let d = temp("keep");
        assert!(set_setting_in(&d, "lang", Value::from("fr")));
        assert!(set_setting_in(&d, "theme", Value::from("dark")));
        assert!(set_setting_in(&d, "glass", Value::Bool(true)));
        assert!(set_setting_in(&d, "glass", Value::Null));
        assert_eq!(read(&d), serde_json::json!({"lang": "fr", "theme": "dark"}));
        let text = std::fs::read_to_string(d.join("settings.json")).unwrap();
        assert!(text.contains(r#""lang":"fr""#), "{text}");
        let names: Vec<String> = std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["settings.json"]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A file another program holds right now is not replaced by one that would hold a single value.
    #[test]
    fn a_file_held_elsewhere_is_never_emptied() {
        let d = temp("held");
        assert!(set_setting_in(&d, "lang", Value::from("de")));
        assert!(set_setting_in(&d, "accent", Value::from("#dc2626")));
        let before = std::fs::read(d.join("settings.json")).unwrap();
        {
            // another program holds it: nobody may read it now, writing it would still be allowed
            let _held = std::fs::OpenOptions::new().read(true).share_mode(2).open(d.join("settings.json")).unwrap();
            assert!(!set_setting_in(&d, "theme", Value::from("light")));
        }
        assert_eq!(std::fs::read(d.join("settings.json")).unwrap(), before);
        assert!(set_setting_in(&d, "theme", Value::from("light")));
        assert_eq!(read(&d), serde_json::json!({"lang": "de", "accent": "#dc2626", "theme": "light"}));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// A damaged file (cut by a crash, or not an object) is kept aside before a new one is written.
    #[test]
    fn a_damaged_file_is_kept_aside() {
        let d = temp("damaged");
        std::fs::write(d.join("settings.json"), br#"{"lang":"fr","theme":"da"#).unwrap();
        assert!(set_setting_in(&d, "theme", Value::from("dark")));
        assert_eq!(std::fs::read(d.join("settings.damaged.json")).unwrap(), br#"{"lang":"fr","theme":"da"#);
        assert_eq!(read(&d), serde_json::json!({"theme": "dark"}));
        // with a BOM, as some editors write it: read, not damaged
        std::fs::write(d.join("settings.json"), "\u{feff}{\"lang\":\"it\"}").unwrap();
        assert!(set_setting_in(&d, "scale", serde_json::json!(1.1)));
        assert_eq!(read(&d), serde_json::json!({"lang": "it", "scale": 1.1}));
        let _ = std::fs::remove_dir_all(&d);
    }
}
