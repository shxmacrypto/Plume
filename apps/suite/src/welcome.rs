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
        rows::{self, PAD, Row},
        tr,
    },
    state::State,
    ui::{Hub, Id, SUITE_LOGO},
};
use plume_ui::{
    Align, Btn, Canvas, Cx, Font, PaintCx, Tone,
    lang::{self, Lang},
    parts::TITLE_H,
    rect,
};
use serde_json::{Value, json};

/// The places of the screen: a language (+ its place in `lang::ALL`), a theme (+ its place in `MODES`), Glass.
pub const LANG: u16 = 0;
pub const THEME: u16 = 20;
pub const GLASS: u16 = 30;
/// Height of the bar at the bottom that holds "Get started" (always in view; the rest scrolls above it).
const BAR_H: f32 = 68.0;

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
        pages::set_setting("welcome", Value::from(plume_update::SUITE_VERSION));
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
        self.view = rect(0.0, TITLE_H, cx.w, (cx.h - TITLE_H - BAR_H).max(0.0));
        self.clamp_scroll();
        let cw = (cx.w - 64.0).clamp(300.0, 620.0);
        let x = ((cx.w - cw) / 2.0).round();
        let choice = look_core::read(&pages::settings());
        // in the middle of a tall window (its height is the one of the image before)
        let spare = ((self.view.h - self.content_h) * 0.4).max(0.0).round();
        let top = TITLE_H - self.scroll;
        self.scrolled = true;
        c.clip(self.view);
        let mut y = top + spare + 28.0;

        // the logo, the welcome and one line, in the middle
        self.logo(c, SUITE_LOGO, rect(x + (cw - 64.0) / 2.0, y, 64.0, 64.0));
        y += 64.0 + 18.0;
        let title = tr("Welcome to Plume Suite");
        c.text(title, rect(x, y, cw, 34.0), Font::Hero, t.t1, Align::Center);
        y += 40.0;
        let sub = tr("Choose your language and how Plume looks. You can change all of this later in Settings.");
        if c.text_width(sub, Font::Body) <= cw {
            c.text(sub, rect(x, y, cw, 20.0), Font::Body, t.t2, Align::Center);
            y += 20.0;
        } else {
            let h = c.text_height(sub, cw, Font::Body);
            c.text_block(sub, rect(x, y, cw, h), Font::Body, t.t2);
            y += h;
        }
        y += 26.0;

        // language: each in its own language
        y = c.group_title(x, y, cw, tr("Language"));
        let now = lang::current();
        let (ix, iw) = (x + PAD, cw - 2.0 * PAD);
        let mut at = Vec::new();
        let (mut px, mut py) = (0.0, 0.0);
        for l in &lang::ALL {
            let w = c.btn_w(&Btn::new(l.2));
            if px > 0.0 && px + w > iw {
                px = 0.0;
                py += 40.0;
            }
            at.push(rect(ix + px, y + PAD + py, w, 32.0));
            px += w + 8.0;
        }
        let card = rect(x, y, cw, 2.0 * PAD + py + 32.0);
        c.card(card);
        for (i, r) in at.into_iter().enumerate() {
            let id = Id::Page(LANG + i as u16);
            let on = lang::ALL[i].0 == now;
            c.btn(r, &Btn::new(lang::ALL[i].2).tone(if on { Tone::Accent } else { Tone::Plain }), self.st(&id).on(on), &id);
            self.place(r, id);
        }
        y = card.bottom() + rows::GROUP;

        // the choices of Appearance that matter first
        y = c.group_title(x, y, cw, tr("Appearance"));
        let labels = MODES.map(look::mode_name);
        let list = [
            Row { label: tr("Theme"), keep: c.choices_w(&labels), ..Row::default() },
            Row {
                label: tr("Glass in every app"),
                sub: tr("Frosted glass over a soft coloured background, in every Plume app."),
                keep: 42.0,
                ..Row::default()
            },
        ];
        let (at, bottom) = rows::card(self, c, x, y, cw, &list);
        let mode = MODES.iter().position(|m| *m == choice.mode).unwrap_or(0);
        self.page_choices(c, at[0].0.centered(at[0].0.w, 32.0), &labels, mode, &[THEME, THEME + 1, THEME + 2]);
        self.page_switch(c, at[1].0, list[1].label, choice.glass, GLASS);
        c.unclip();
        self.scrolled = false;
        let content = bottom + 24.0 - top - spare;
        if (content - self.content_h).abs() > 0.5 {
            self.content_h = content;
            self.again = true;
        }
        self.paint_scrollbar(c);

        // the bar at the bottom: "Get started", the only thing to click to go on
        let by = cx.h - BAR_H;
        c.hline(0.0, by, cx.w, t.sep);
        let go = Btn::new(tr("Get started")).primary();
        let bw = c.btn_w(&go).max(140.0).min(cw);
        self.btn(c, rect(x + (cw - bw) / 2.0, by + (BAR_H - 36.0) / 2.0, bw, 36.0), &go, Some(Id::GetStarted));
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
