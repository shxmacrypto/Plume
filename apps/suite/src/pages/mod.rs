//! The pages of Plume Suite next to the list of apps: Today, and the four pages of Settings (Appearance, Startup
//! and shortcuts, Move to another PC, Repair). Each page is one file that implements [`Page`]; the window
//! (`ui.rs`) owns the tabs, the scrolling, the hover and the dialogs, and hands the page a column to paint in.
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
/// (its theme, `hub.page_button`, `hub.toggle`, `hub.card`, `hub.page_hit`, `hub.hot`, `hub.down`, `hub.say`, `hub.ask`, `hub.win`),
/// except reach its own slot.
pub trait Page: Any {
    /// The page comes on screen (its tab is chosen, or the window comes back to the front while it shows): read
    /// again what may have changed outside.
    fn shown(&mut self, _hub: &mut Hub, _cx: &mut Cx) {}

    /// The page leaves the screen (another tab or page is chosen): close what floats over it (a text field, a
    /// little menu).
    fn hidden(&mut self, _hub: &mut Hub, _cx: &mut Cx) {}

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
    let mut all = settings();
    if value.is_null() {
        all.remove(key);
    } else {
        all.insert(key.to_string(), value);
    }
    let dir = crate::apps::data_dir();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("settings.json"), serde_json::Value::Object(all).to_string());
}
