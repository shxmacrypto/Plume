//! What the main window and the pads share: the settings, the theme, the pads and their windows, where data goes,
//! and which registry roots are used (test roots in a test build).

use crate::{
    layout::Measure,
    registry::Root,
    store::{Pads, Settings},
};
use plume_ui::{Color, Gfx, Theme, Window};
use std::{
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

/// Plume Notepad's accent: the sand of its icon (darker in light mode, for white text on it).
pub const ACCENT_DARK: u32 = 0xc8894e;
pub const ACCENT_LIGHT: u32 = 0xa0652e;

/// Dark or not when the app's own setting says "system": Plume Suite's choice (Settings > Appearance), else
/// Plume Web's, else Windows' (`plume_ui::look`).
pub fn system_dark() -> bool {
    plume_ui::look::dark("system")
}

pub fn theme_for(set: &Settings) -> Theme {
    let dark = match set.theme.as_str() {
        "dark" => true,
        "light" => false,
        _ => system_dark(),
    };
    Theme::new(dark, plume_ui::look::accent(Some(Color::hex(if dark { ACCENT_DARK } else { ACCENT_LIGHT }))))
}

/// The registry root for the machine-wide keys (Windows Notepad's replacement): a test root in a test build.
pub fn machine_root() -> Root {
    #[cfg(feature = "test-hook")]
    {
        Root::test(&std::env::var("PLUME_NOTEPAD_TEST_HKLM").unwrap_or_else(|_| r"Software\PlumeNotepadTest\HKLM".into()))
    }
    #[cfg(not(feature = "test-hook"))]
    {
        Root::machine()
    }
}

/// The registry root for the user's keys (Run, file types): a test root in a test build.
pub fn user_root() -> Root {
    #[cfg(feature = "test-hook")]
    {
        Root::test(&std::env::var("PLUME_NOTEPAD_TEST_HKCU").unwrap_or_else(|_| r"Software\PlumeNotepadTest\HKCU".into()))
    }
    #[cfg(not(feature = "test-hook"))]
    {
        Root::user()
    }
}

pub fn exe() -> String {
    std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default()
}

/// The fixed-width font: Cascadia Mono (Windows 11), else Consolas.
pub fn mono_font(gfx: &Gfx) -> &'static str {
    use windows::core::{BOOL, w};
    unsafe {
        let mut fonts = None;
        if gfx.dw.GetSystemFontCollection(&mut fonts, false).is_ok()
            && let Some(f) = fonts
        {
            let (mut i, mut ok) = (0u32, BOOL(0));
            if f.FindFamilyName(w!("Cascadia Mono"), &mut i, &mut ok).is_ok() && ok.as_bool() {
                return "Cascadia Mono";
            }
        }
    }
    "Consolas"
}

/// The editor's font as GDI names it, for printing: the fixed-width one, or the interface's (Inter, loaded for
/// this process by plume-ui, else Segoe UI).
pub fn print_font(gfx: &Gfx, set: &Settings) -> String {
    if set.font == "sans" { gfx.edit_font.to_string() } else { mono_font(gfx).to_string() }
}

/// How long after a change it is written.
pub const SAVE_MS: u32 = 1500;

/// The same for a text of `bytes` that took `took` to write last time: a very big file is written less often, so that
/// typing in it stops for a twentieth of the time at most (and a crash loses half a minute at most).
pub fn save_delay(bytes: usize, took: Duration) -> u32 {
    const BIG: usize = 1 << 20;
    if bytes < BIG { SAVE_MS } else { took.as_millis().saturating_mul(20).clamp(SAVE_MS as u128, 30_000) as u32 }
}

/// When to write after a change made in the tab `front`: later only when the text slow to write (its tab and its delay) is
/// the one just changed, and the only one not written yet (`waiting`). Saved in its file, or with a short text changed
/// too ("Replace all" in every tab): as soon as ever.
pub fn save_in(slow: Option<(u64, u32)>, front: u64, waiting: impl Iterator<Item = u64>) -> u32 {
    let mut waiting = waiting.peekable();
    match slow {
        Some((id, ms)) if id == front && waiting.peek().is_some() && waiting.all(|t| t == id) => ms,
        _ => SAVE_MS,
    }
}

pub struct Shared {
    pub dir: PathBuf,
    pub gfx: Rc<Gfx>,
    pub set: Settings,
    pub theme: Theme,
    pub pads: Pads,
    pub pads_dirty: bool,
    pub pad_wins: HashMap<u64, Window>,
    pub main: Option<Window>,
    /// The font of the pads (they all share it).
    pub pad_measure: Rc<Measure>,
    pub quitting: bool,
    /// When the main window's write timer rings, if it runs.
    pub save_due: Option<Instant>,
    /// Test windows never take the focus.
    pub noactivate: bool,
    pub log: Vec<String>,
}

impl Shared {
    pub fn note(&mut self, s: impl Into<String>) {
        self.log.push(s.into());
        if self.log.len() > 60 {
            self.log.remove(0);
        }
    }

    /// Tabs and pads are written soon: at most a moment after the first change not written yet (typing on does
    /// not push it back, so a crash loses little).
    pub fn arm_save(&mut self) {
        self.arm_save_in(SAVE_MS);
    }

    /// The same, `ms` later at most: the text just changed takes long to write ([`save_delay`]).
    pub fn arm_save_in(&mut self, ms: u32) {
        let due = Instant::now() + Duration::from_millis(ms as u64);
        if self.save_due.is_none_or(|d| due < d)
            && let Some(m) = self.main
        {
            self.save_due = Some(due);
            m.timer(crate::ui::SAVE, Some(ms));
        }
    }

    /// Kept running when the window is closed: pads to look after, or they open at sign-in.
    pub fn keep_alive(&self) -> bool {
        self.pads.list.iter().any(|p| p.open) || crate::registry::run_on(&user_root())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_big_text_slow_to_write_is_written_less_often() {
        let ms = Duration::from_millis;
        assert_eq!(save_delay(33 << 20, ms(20)), 1500);
        assert_eq!(save_delay(33 << 20, ms(120)), 2400);
        assert_eq!(save_delay(300 << 20, ms(800)), 16_000);
        assert_eq!(save_delay(300 << 20, ms(60_000)), 30_000);
        // a short text always soon, even when the disk is busy
        assert_eq!(save_delay(5000, ms(900)), 1500);
    }

    /// Only the big text itself waits: never a short one changed with it, nor the list of tabs once it is saved.
    #[test]
    fn a_big_text_does_not_make_the_others_wait() {
        let slow = Some((7, 20_000));
        assert_eq!(save_in(slow, 7, [7].into_iter()), 20_000);
        assert_eq!(save_in(slow, 7, [3, 7].into_iter()), 1500);
        assert_eq!(save_in(slow, 7, [].into_iter()), 1500);
        assert_eq!(save_in(slow, 3, [3, 7].into_iter()), 1500);
        assert_eq!(save_in(None, 7, [7].into_iter()), 1500);
    }
}
