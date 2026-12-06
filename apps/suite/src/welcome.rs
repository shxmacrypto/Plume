//! The first-launch screen: on a PC where Plume Suite has never run, one screen before the hub where the person
//! chooses the language, the theme and Glass, each applied at once. "Get started" (also Enter, Esc) opens the hub.
//!
//! When it shows: Plume Suite's settings file (`Suite\settings.json`) does not exist yet, and nothing else in the
//! suite's folder says an earlier version was used ([`first_launch`]). The settings file is written the moment the
//! screen opens, so it never shows twice, even when the window is closed in the middle. An update never shows it:
//! the installer's `--register` of an update creates the settings file when it is missing ([`after_update`]), and
//! an update leaves the earlier version in `whatsnew.json` anyway.
//!
//! The theme and Glass are the choices of Settings › Appearance, written by that page's own code (the page is asked
//! to act on its places); the language is written like the footer's list of languages.

use crate::{
    apps,
    pages::{
        self, look,
        look::core::{self as look_core, MODES},
        tr,
    },
    state::State,
    ui::{Hub, Id, SUITE_LOGO},
};
use plume_ui::{
    Canvas, Cx, Font, PaintCx,
    lang::{self, Lang},
    m, rect,
};
use serde_json::{Value, json};

/// The places of the screen: a language (+ its place in `lang::ALL`), a theme (+ its place in `MODES`), Glass.
pub const LANG: u16 = 0;
pub const THEME: u16 = 20;
pub const GLASS: u16 = 30;
/// Height of the bar at the bottom that holds "Get started" (always in view; the rest scrolls above it).
const BAR_H: f32 = 68.0;
const PAD: f32 = 20.0;
const GAP: f32 = 14.0;

/// The screen is open (nothing to keep: every choice is in the settings file at once).
pub struct Welcome;

/// What the suite's folder holds before the window opens.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Traces {
    /// `settings.json` exists.
    pub settings: bool,
    /// What `whatsnew.json` says.
    pub state: State,
    /// "Set as default" was explained once (`defaults-explained`), an update was downloaded (`updates`).
    pub explained: bool,
    pub updates: bool,
}

/// The suite's folder as it is now.
pub fn traces() -> Traces {
    let dir = apps::data_dir();
    Traces {
        settings: dir.join("settings.json").exists(),
        state: State::load(),
        explained: dir.join("defaults-explained").exists(),
        updates: dir.join("updates").exists(),
    }
}

/// First launch on this PC: no settings file, and no sign of an earlier version. The installer writes
/// `whatsnew.json` before the first launch too (`seen` = this version), so its mere presence says nothing; a `seen`
/// of another version, a skipped or postponed version, the start-up switch turned off (also: a damaged file), the
/// "Set as default" explanation or a downloaded update all say Plume Suite ran here before.
pub fn first_launch(t: &Traces, version: &str) -> bool {
    let s = &t.state;
    !t.settings && (s.seen.is_empty() || s.seen == version) && s.skipped.is_empty() && s.later.is_none() && !s.startup_off && !t.explained && !t.updates
}

/// A test window shows the screen only when its test asks for it (`PLUME_SUITE_WELCOME`): every other test starts in
/// an empty folder, which looks like a first launch, and wants the hub. A normal build always allows it.
pub fn allowed() -> bool {
    !cfg!(feature = "test-hook") || std::env::var_os("PLUME_SUITE_WELCOME").is_some()
}

/// `--register` of an update (an earlier version was installed): the settings file is created if it is missing,
/// so the first-launch screen can never show to someone who updates.
pub fn after_update() {
    if !apps::data_dir().join("settings.json").exists() {
        pages::set_setting("welcome", Value::from("update"));
    }
}

impl Hub {
    /// Opens the screen, and writes the settings file at once (it never opens again). What's new does not open
    /// over it in this launch.
    pub fn open_welcome(&mut self) {
        pages::set_setting("welcome", Value::from(plume_update::VERSION));
        self.welcome = Some(Welcome);
        self.offered = true;
        self.scroll = 0.0;
    }

    /// Done ("Get started", Enter, Esc): the hub as usual.
    pub fn welcome_done(&mut self, cx: &mut Cx) {
        self.welcome = None;
        self.scroll = 0.0;
        self.hover = None;
        cx.repaint();
    }

    pub fn welcome_act(&mut self, n: u16, cx: &mut Cx) {
        let n_lang = lang::ALL.len() as u16;
        match n {
            _ if (LANG..LANG + n_lang).contains(&n) => {
                let l = lang::ALL[(n - LANG) as usize].0;
                if l != lang::current() {
                    // as the footer's list does: kept for every Plume app, and this window speaks it at once
                    pages::set_setting("lang", l.code().into());
                    lang::choose(l.code());
                    self.lang_choice = Some(l);
                    self.s = crate::i18n::strings(l == Lang::Fr);
                }
            }
            // the Appearance page writes and applies its own choices
            _ if (THEME..THEME + MODES.len() as u16).contains(&n) => {
                self.with_page(pages::LOOK, cx, |page, hub, cx| page.act(look_core::THEME + (n - THEME), hub, cx));
            }
            GLASS => {
                self.with_page(pages::LOOK, cx, |page, hub, cx| page.act(look_core::GLASS, hub, cx));
            }
            _ => {}
        }
        cx.repaint();
    }

    pub fn paint_welcome(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let t = self.theme.clone();
        self.view = rect(0.0, m::TITLE_H, cx.w, (cx.h - m::TITLE_H - BAR_H).max(0.0));
        self.clamp_scroll();
        let top = m::TITLE_H - self.scroll;
        let cw = (cx.w - 64.0).clamp(300.0, 720.0);
        let x = ((cx.w - cw) / 2.0).round();
        let (ix, iw) = (x + PAD, (cw - 2.0 * PAD).max(40.0));
        let choice = look_core::read(&pages::settings());
        c.clip(self.view);
        let mut y = top + 32.0;

        // the logo, the welcome and one line
        self.logo(c, SUITE_LOGO, rect(x, y, 48.0, 48.0));
        y += 48.0 + 16.0;
        let title = tr("Welcome to Plume Suite");
        let h = c.text_height(title, cw, Font::Hero);
        c.text_block(title, rect(x, y, cw, h), Font::Hero, t.t1);
        y += h + 8.0;
        let sub = tr("Choose your language and how Plume looks. You can change all of this later in Settings.");
        let h = c.text_height(sub, cw, Font::Body);
        c.text_block(sub, rect(x, y, cw, h), Font::Body, t.t2);
        y += h + 24.0;

        // language: each in its own language
        let names: Vec<String> = lang::ALL.iter().map(|l| l.2.to_string()).collect();
        let (pills, ph) = look::flow(c, ix, iw, &names);
        let head = look::text_h(c, None, iw);
        let card = rect(x, y, cw, PAD + head + 12.0 + ph + PAD);
        self.card(c, card);
        look::heading(c, self, ix, y + PAD, iw, tr("Language"), None);
        let at = y + PAD + head + 12.0;
        let now = lang::current();
        for (i, r) in pills.iter().enumerate() {
            self.page_button(c, r.offset(0.0, at), &names[i], lang::ALL[i].0 == now, Some(LANG + i as u16));
        }
        y = card.bottom() + GAP;

        // theme: the choices of Appearance
        let labels: Vec<String> = MODES.iter().map(|m| look::mode_name(*m).to_string()).collect();
        let (pills, ph) = look::flow(c, ix, iw, &labels);
        let card = rect(x, y, cw, PAD + head + 12.0 + ph + PAD);
        self.card(c, card);
        look::heading(c, self, ix, y + PAD, iw, tr("Theme"), None);
        let at = y + PAD + head + 12.0;
        for (i, r) in pills.iter().enumerate() {
            self.page_button(c, r.offset(0.0, at), &labels[i], choice.mode == MODES[i], Some(THEME + i as u16));
        }
        y = card.bottom() + GAP;

        // glass: its switch and one line
        let explain = tr("Frosted glass over a soft coloured background, in every Plume app.");
        let head = look::text_h(c, Some(explain), iw);
        let label = tr("Glass in every app");
        let card = rect(x, y, cw, PAD + head + 12.0 + 24.0 + PAD);
        self.card(c, card);
        look::heading(c, self, ix, y + PAD, iw, tr("Glass"), Some(explain));
        self.toggle(c, ix, y + PAD + head + 12.0, label, choice.glass, GLASS);
        y = card.bottom() + 24.0;
        c.unclip();
        self.content_h = y - top;
        self.paint_scrollbar(c, cx);

        // the bar at the bottom: "Get started", the only thing to click to go on
        let by = cx.h - BAR_H;
        c.fill(rect(0.0, by, cx.w, BAR_H), t.bg);
        c.hline(0.0, by, cx.w, t.sep);
        let go = tr("Get started");
        let bw = (c.text_width(go, Font::BodyBold) + 48.0).min(cw);
        self.button(c, rect(x + cw - bw, by + (BAR_H - 36.0) / 2.0, bw, 36.0), go, true, Some(Id::GetStarted));
    }

    /// For the test hook: what the screen shows and chooses.
    #[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
    pub fn welcome_state(&self) -> Value {
        if self.welcome.is_none() {
            return Value::Null;
        }
        let choice = look_core::read(&pages::settings());
        json!({
            "lang": lang::current().code(),
            "langs": lang::ALL.iter().map(|l| l.2).collect::<Vec<_>>(),
            "theme": choice.mode.code(),
            "glass": choice.glass,
            "dark": self.theme.dark,
            "places": { "lang": LANG, "theme": THEME, "glass": GLASS },
            "texts": [
                tr("Welcome to Plume Suite"), tr("Language"), tr("Theme"), tr("Glass"), tr("Get started"),
            ],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_on_a_pc_that_never_had_it() {
        let v = "1.7.0";
        // nothing at all (a build run by hand), or what the installer writes before the first launch
        assert!(first_launch(&Traces::default(), v));
        let installed = Traces { state: State { seen: v.into(), startup_written: true, ..State::default() }, ..Traces::default() };
        assert!(first_launch(&installed, v));
        // a settings file: never (an update creates it, the screen itself writes it)
        assert!(!first_launch(&Traces { settings: true, ..installed.clone() }, v));
        // an update from 1.6.0 that somehow has no settings file: the version seen before says so
        let updated = Traces { state: State { seen: "1.6.0".into(), ..State::default() }, ..Traces::default() };
        assert!(!first_launch(&updated, v));
        // went back to an earlier version: a newer version was seen
        assert!(!first_launch(&Traces { state: State { seen: "1.8.0".into(), ..State::default() }, ..Traces::default() }, v));
        // other signs of an earlier use
        for t in [
            Traces { state: State { skipped: "1.6.1".into(), ..installed.state.clone() }, ..Traces::default() },
            Traces { state: State { later: Some(("1.6.1".into(), 5)), ..installed.state.clone() }, ..Traces::default() },
            Traces { state: State { startup_off: true, ..installed.state.clone() }, ..Traces::default() },
            Traces { explained: true, ..installed.clone() },
            Traces { updates: true, ..installed.clone() },
        ] {
            assert!(!first_launch(&t, v), "{t:?}");
        }
    }
}
