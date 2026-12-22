//! Appearance: the theme, the accent colour and the size of the interface, chosen once for every Plume app.
//!
//! The choice goes into the hub's settings file (`look_core::writes`), the hub takes it at once ([`apply`]), and
//! every other app reads it when it opens (`plume_ui::look`; the size through `plume_ui::window::zoom`).

#[path = "look_core.rs"]
pub mod core;

use self::core::*;
use super::{
    Page,
    i18n::fill,
    rows::{self, GROUP, Row},
    tr,
};
use crate::ui::Hub;
use plume_ui::{
    Align, Btn, Canvas, Color, Cx, Font, Role, Tone, icons,
    look::{self, Accent, Choice, Mode, SCALES, SWATCHES},
    rect, window,
};
use serde_json::json;
use std::any::Any;

/// What the hub shows now (for the test hook).
#[derive(Default)]
#[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
struct Seen {
    dark: bool,
    accent: String,
    zoom: f32,
    scale: f32,
}

#[derive(Default)]
pub struct Look {
    choice: Choice,
    /// The feather at the start of Plume Suite (`crate::splash`).
    splash: bool,
    seen: Seen,
}

impl Look {
    pub fn new() -> Look {
        let all = super::settings();
        Look { choice: read(&all), splash: crate::splash::switched_on(&all), seen: Seen::default() }
    }

    fn see(&mut self, hub: &Hub) {
        self.seen = Seen { dark: hub.theme.dark, accent: look::hex(hub.theme.accent), zoom: window::zoom(), scale: hub.win.scale() };
    }

    /// Writes the new choice and shows it at once.
    fn choose(&mut self, new: Choice, hub: &mut Hub, cx: &mut Cx) {
        for (key, value) in writes(self.choice, new) {
            super::set_setting(key, value);
        }
        self.choice = new;
        apply(hub, cx);
        self.see(hub);
    }
}

/// The hub takes the appearance written in its settings file (and Windows' when it follows Windows): theme,
/// accent, frame and size. Also when Windows changes its theme.
pub fn apply(hub: &mut Hub, cx: &mut Cx) {
    look::reload();
    hub.theme = crate::theme();
    hub.win.set_dark(hub.theme.dark);
    let z = look::scale();
    if (window::zoom() - z).abs() > 0.001 {
        window::set_zoom(z);
        cx.after(|w| w.rezoom());
    }
    cx.repaint();
}

fn swatch_name(i: usize) -> &'static str {
    match i {
        0 => tr("Blue"),
        1 => tr("Indigo"),
        2 => tr("Purple"),
        3 => tr("Pink"),
        4 => tr("Red"),
        5 => tr("Orange"),
        6 => tr("Amber"),
        7 => tr("Green"),
        8 => tr("Teal"),
        _ => tr("Graphite"),
    }
}

pub(crate) fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::System => tr("Like Windows"),
        Mode::Light => tr("Light"),
        Mode::Dark => tr("Dark"),
    }
}

const DOT: f32 = 26.0;

/// The sizes as they are written, and where the chosen one is.
fn sizes(choice: Choice) -> (Vec<String>, usize) {
    let labels = SCALES.iter().map(|s| fill(tr("{n}%"), &[("n", &percent(*s))])).collect();
    (labels, scale_place(choice.scale).map_or(usize::MAX, |n| (n - SCALE) as usize))
}

impl Page for Look {
    fn shown(&mut self, hub: &mut Hub, _cx: &mut Cx) {
        let all = super::settings();
        self.choice = read(&all);
        self.splash = crate::splash::switched_on(&all);
        self.see(hub);
    }

    fn intro(&self) -> &'static str {
        tr("Applied here at once, and in the other Plume apps the next time they open.")
    }

    fn paint(&mut self, hub: &mut Hub, c: &mut Canvas, x: f32, y0: f32, w: f32) -> f32 {
        self.see(hub);
        let t = hub.theme.clone();
        let mut y = y0;

        // the language, the theme, the size
        let lang = hub.lang_choice.map_or(hub.s.lang_auto, |l| l.name());
        let modes = MODES.map(mode_name);
        let (sizes, size) = sizes(self.choice);
        let sizes: Vec<&str> = sizes.iter().map(String::as_str).collect();
        let (lw, mw, sw) = (c.drop_w(lang), c.choices_w(&modes), c.choices_w(&sizes));
        let list = [
            Row { label: tr("Language"), keep: lw, ..Row::default() },
            Row { label: tr("Theme"), keep: mw, ..Row::default() },
            Row { label: tr("Size of text and interface"), sub: tr("On top of Windows' display scale."), keep: sw, ..Row::default() },
        ];
        let (at, bottom) = rows::card(hub, c, x, y, w, &list);
        let r = at[0].0.centered(lw, 32.0);
        c.drop(r, tr("Language"), lang, hub.page_st(LANGUAGE).on(hub.lang_open), &crate::ui::Id::Page(LANGUAGE));
        hub.page_hit(r, LANGUAGE);
        let mode = MODES.iter().position(|m| *m == self.choice.mode).unwrap_or(0);
        hub.page_choices(c, at[1].0.centered(at[1].0.w, 32.0), &modes, mode, &[THEME, THEME + 1, THEME + 2]);
        let places: Vec<u16> = (0..SCALES.len()).map(|i| SCALE + i as u16).collect();
        hub.page_choices(c, at[2].0.centered(at[2].0.w, 32.0), &sizes, size, &places);
        y = bottom + GROUP;

        // the accent colour: each app's own, Windows', or one of these for all
        let explain = tr("Buttons, switches and what is chosen take this colour. Plume's default keeps each app's own colour.");
        y = rows::group(hub, c, x, y, w, tr("Accent colour"), explain);
        let named = [tr("Plume's default"), tr("Like Windows")];
        let nw = c.choices_w(&named).min(w - 2.0 * rows::PAD);
        let (ix, iw) = (x + rows::PAD, w - 2.0 * rows::PAD);
        let dots_w = SWATCHES.len() as f32 * (DOT + 10.0) - 10.0;
        // the ten colours beside the two names when everything fits on one line, else under them
        let beside = nw + 24.0 + dots_w + 110.0 <= iw;
        let per_row = (((iw + 10.0) / (DOT + 10.0)).floor() as usize).clamp(1, SWATCHES.len());
        let lines = SWATCHES.len().div_ceil(per_row);
        let dots_h = lines as f32 * (DOT + 10.0) - 10.0;
        let h = if beside { 64.0 } else { 16.0 + 32.0 + 14.0 + dots_h + 16.0 };
        c.card(rect(x, y, w, h));
        let place = accent_place(self.choice.accent);
        let chosen = match place {
            Some(ACCENT_DEFAULT) => 0,
            Some(ACCENT_WINDOWS) => 1,
            _ => usize::MAX,
        };
        hub.page_choices(c, rect(ix, y + 16.0, nw, 32.0), &named, chosen, &[ACCENT_DEFAULT, ACCENT_WINDOWS]);
        let (dx, dy) = if beside { (ix + nw + 24.0, y + (64.0 - DOT) / 2.0) } else { (ix, y + 16.0 + 32.0 + 14.0) };
        for (i, (rgb, _)) in SWATCHES.iter().enumerate() {
            let n = SWATCH + i as u16;
            let id = crate::ui::Id::Page(n);
            let r = rect(dx + (i % per_row) as f32 * (DOT + 10.0), dy + (i / per_row) as f32 * (DOT + 10.0), DOT, DOT);
            let col = Color::hex(*rgb);
            let st = hub.page_st(n).on(place == Some(n));
            let hot = c.ease(&id, 0, st.hot as u8 as f32, 0.13);
            c.fill_round(r.inset(-hot), DOT / 2.0 + hot, col);
            if st.on {
                c.stroke_round(r.inset(-3.5), DOT / 2.0 + 3.5, col, 2.0);
                c.icon_stroke(&icons::CHECK, r.centered(14.0, 14.0), Color::hex(0xffffff), 2.4);
            }
            c.note_tip(r.inset(-4.0), Role::Choice, swatch_name(i), st, &id);
            hub.page_hit(r.inset(-5.0), n);
        }
        if beside {
            let name = match self.choice.accent {
                Accent::Color(col) => SWATCHES.iter().position(|s| Color::hex(s.0) == col).map_or_else(|| look::hex(col), |i| swatch_name(i).to_string()),
                _ => String::new(),
            };
            c.text(&name, rect(dx + dots_w + 16.0, y, iw - nw - 24.0 - dots_w - 16.0, h), Font::Small, t.t2, Align::Left);
        }
        y += h + GROUP;

        // what moves or shines
        let list = [
            Row {
                label: tr("Glass in every app"),
                sub: tr("Frosted glass over a soft coloured background. It asks a little more of the graphics card."),
                keep: 42.0,
                ..Row::default()
            },
            Row {
                label: tr("Feather at startup"),
                sub: tr("A feather appears for a moment in the middle of the screen when Plume Suite starts."),
                keep: 42.0,
                ..Row::default()
            },
        ];
        y = c.group_title(x, y, w, tr("Effects"));
        let (at, bottom) = rows::card(hub, c, x, y, w, &list);
        hub.page_switch(c, at[0].0, list[0].label, self.choice.glass, GLASS);
        hub.page_switch(c, at[1].0, list[1].label, self.splash, SPLASH);
        y = bottom + 16.0;

        // back to the defaults (greyed when they are already chosen)
        let b = Btn::new(tr("Back to the defaults")).tone(Tone::Ghost);
        let bw = c.btn_w(&b);
        hub.btn(c, rect(x, y, bw, 32.0), &b, (self.choice != Choice::default()).then_some(crate::ui::Id::Page(DEFAULTS)));
        y + 32.0 - y0
    }

    fn act(&mut self, n: u16, hub: &mut Hub, cx: &mut Cx) {
        match n {
            // the list of languages, under its drop-down
            LANGUAGE => {
                let r = hub.hits.rect_of(|id| *id == crate::ui::Id::Page(LANGUAGE)).unwrap_or_default();
                hub.lang_at = plume_ui::pt(r.x, r.bottom() + 4.0);
                hub.lang_open = true;
            }
            SPLASH => {
                self.splash = !crate::splash::switched_on(&super::settings());
                super::set_setting(crate::splash::KEY, crate::splash::written(self.splash));
                cx.repaint();
            }
            _ => {
                // the file may have changed since the page was shown (another hub, a test)
                self.choice = read(&super::settings());
                if let Some(new) = chosen(n, self.choice) {
                    self.choose(new, hub, cx);
                }
            }
        }
    }

    fn state(&self) -> serde_json::Value {
        let c = self.choice;
        json!({
            "theme": c.mode.code(),
            "accent": c.accent.code(),
            "scale": scale_value(c.scale),
            "glass": c.glass,
            "splash": self.splash,
            "accent_place": accent_place(c.accent),
            "scale_place": scale_place(c.scale),
            "is_default": c == Choice::default(),
            "swatches": SWATCHES.iter().map(|s| look::hex(Color::hex(s.0))).collect::<Vec<_>>(),
            "scales": SCALES.iter().map(|s| scale_value(*s)).collect::<Vec<_>>(),
            // what the hub shows now
            "hub": { "dark": self.seen.dark, "accent": self.seen.accent, "zoom": self.seen.zoom, "scale": self.seen.scale },
        })
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}
