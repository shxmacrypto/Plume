//! Appearance: the theme, the accent colour and the size of the interface, chosen once for every Plume app.
//!
//! The choice goes into the hub's settings file (`look_core::writes`), the hub takes it at once ([`apply`]), and
//! every other app reads it when it opens (`plume_ui::look`; the size through `plume_ui::window::zoom`).

#[path = "look_core.rs"]
pub mod core;

use self::core::*;
use super::{Page, i18n::fill, tr};
use crate::ui::Hub;
use plume_ui::{
    Align, Canvas, Color, Cx, Font, Rect,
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
    /// The switch of the preview (it changes nothing else).
    preview_on: bool,
    seen: Seen,
}

impl Look {
    pub fn new() -> Look {
        Look { choice: read(&super::settings()), preview_on: true, seen: Seen::default() }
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

const PAD: f32 = 20.0;
const GAP: f32 = 14.0;
const TITLE_H: f32 = 24.0;
const PILL_H: f32 = 32.0;
const DOT: f32 = 30.0;

/// Pills side by side, on more lines when they do not fit in `w`: their rectangles (from `x`, 0) and the height.
pub(crate) fn flow(c: &mut Canvas, x: f32, w: f32, labels: &[String]) -> (Vec<Rect>, f32) {
    let (mut px, mut py, mut out) = (x, 0.0, Vec::new());
    for l in labels {
        let pw = (c.text_width(l, Font::BodyBold) + 32.0).min(w);
        if px + pw > x + w && px > x {
            px = x;
            py += PILL_H + 8.0;
        }
        out.push(rect(px, py, pw, PILL_H));
        px += pw + 8.0;
    }
    (out, if labels.is_empty() { 0.0 } else { py + PILL_H })
}

/// A card's title and its explanation (if any); returns the height they take.
pub(crate) fn heading(c: &mut Canvas, hub: &Hub, x: f32, y: f32, w: f32, title: &str, text: Option<&str>) -> f32 {
    let t = &hub.theme;
    c.text(title, rect(x, y, w, TITLE_H), Font::Large, t.t1, Align::Left);
    let Some(text) = text else { return TITLE_H };
    let h = c.text_height(text, w, Font::Small);
    c.text_block(text, rect(x, y + TITLE_H + 4.0, w, h), Font::Small, t.t2);
    TITLE_H + 4.0 + h
}

pub(crate) fn text_h(c: &mut Canvas, text: Option<&str>, w: f32) -> f32 {
    text.map_or(TITLE_H, |s| TITLE_H + 4.0 + c.text_height(s, w, Font::Small))
}

impl Page for Look {
    fn shown(&mut self, hub: &mut Hub, _cx: &mut Cx) {
        self.choice = read(&super::settings());
        self.see(hub);
    }

    fn paint(&mut self, hub: &mut Hub, c: &mut Canvas, x: f32, y0: f32, w: f32) -> f32 {
        self.see(hub);
        let t = hub.theme.clone();
        let (ix, iw) = (x + PAD, (w - 2.0 * PAD).max(40.0));
        let mut y = y0;

        // one line: where it applies
        let note = tr("Applied here at once, and in the other Plume apps the next time they open.");
        let h = c.text_height(note, w, Font::Body);
        c.text_block(note, rect(x, y, w, h), Font::Body, t.t2);
        y += h + GAP;

        // theme
        let labels: Vec<String> = MODES.iter().map(|m| mode_name(*m).to_string()).collect();
        let (pills, ph) = flow(c, ix, iw, &labels);
        let head = text_h(c, None, iw);
        let card = rect(x, y, w, PAD + head + 12.0 + ph + PAD);
        hub.card(c, card);
        heading(c, hub, ix, y + PAD, iw, tr("Theme"), None);
        let top = y + PAD + head + 12.0;
        for (i, r) in pills.iter().enumerate() {
            let on = self.choice.mode == MODES[i];
            hub.page_button(c, r.offset(0.0, top), &labels[i], on, Some(THEME + i as u16));
        }
        y = card.bottom() + GAP;

        // glass
        let explain = tr("Panes of frosted glass over a soft background in each app's colour, in every Plume app. It asks a little more of the graphics card.");
        let head = text_h(c, Some(explain), iw);
        let card = rect(x, y, w, PAD + head + 12.0 + 24.0 + PAD);
        hub.card(c, card);
        heading(c, hub, ix, y + PAD, iw, tr("Glass"), Some(explain));
        hub.toggle(c, ix, y + PAD + head + 12.0, tr("Glass in every app"), self.choice.glass, GLASS);
        y = card.bottom() + GAP;

        // accent colour
        let explain = tr("Buttons, switches and what is chosen take this colour. Plume's default keeps each app's own colour.");
        let labels = vec![tr("Like Windows").to_string(), tr("Plume's default").to_string()];
        let (pills, ph) = flow(c, ix, iw, &labels);
        let head = text_h(c, Some(explain), iw);
        let per_row = (((iw + 10.0) / (DOT + 10.0)).floor() as usize).max(1);
        let rows = SWATCHES.len().div_ceil(per_row);
        let dots_h = rows as f32 * (DOT + 10.0) - 10.0;
        let card = rect(x, y, w, PAD + head + 12.0 + ph + 16.0 + dots_h + 8.0 + 18.0 + PAD);
        hub.card(c, card);
        heading(c, hub, ix, y + PAD, iw, tr("Accent colour"), Some(explain));
        let top = y + PAD + head + 12.0;
        let place = accent_place(self.choice.accent);
        for (i, r) in pills.iter().enumerate() {
            let n = if i == 0 { ACCENT_WINDOWS } else { ACCENT_DEFAULT };
            hub.page_button(c, r.offset(0.0, top), &labels[i], place == Some(n), Some(n));
        }
        let top = top + ph + 16.0;
        let mut named = None;
        for (i, (rgb, _)) in SWATCHES.iter().enumerate() {
            let n = SWATCH + i as u16;
            let r = rect(ix + (i % per_row) as f32 * (DOT + 10.0), top + (i / per_row) as f32 * (DOT + 10.0), DOT, DOT);
            let col = Color::hex(*rgb);
            let (on, hot) = (place == Some(n), hub.hot(n));
            c.fill_round(r, DOT / 2.0, col);
            if on {
                c.stroke_round(r.inset(-4.0), DOT / 2.0 + 4.0, col, 2.0);
                c.glyph('\u{E73E}', r, Color::hex(0xffffff));
            } else if hot {
                c.stroke_round(r.inset(-3.0), DOT / 2.0 + 3.0, t.t3, 1.5);
            }
            if hot || (on && named.is_none()) {
                named = Some(i);
            }
            hub.page_hit(r.inset(-4.0), n);
        }
        // the name of the colour under the pointer, else of the chosen one
        let name = match (named, self.choice.accent) {
            (Some(i), _) => swatch_name(i).to_string(),
            (None, Accent::Color(col)) => look::hex(col),
            _ => String::new(),
        };
        c.text(&name, rect(ix, top + dots_h + 8.0, iw, 18.0), Font::Small, t.t2, Align::Left);
        y = card.bottom() + GAP;

        // size
        let explain = tr("Makes everything bigger or smaller in every Plume app, on top of Windows' display scale.");
        let labels: Vec<String> = SCALES.iter().map(|s| fill(tr("{n}%"), &[("n", &percent(*s))])).collect();
        let (pills, ph) = flow(c, ix, iw, &labels);
        let head = text_h(c, Some(explain), iw);
        let card = rect(x, y, w, PAD + head + 12.0 + ph + PAD);
        hub.card(c, card);
        heading(c, hub, ix, y + PAD, iw, tr("Size of text and interface"), Some(explain));
        let top = y + PAD + head + 12.0;
        let place = scale_place(self.choice.scale);
        for (i, r) in pills.iter().enumerate() {
            let n = SCALE + i as u16;
            hub.page_button(c, r.offset(0.0, top), &labels[i], place == Some(n), Some(n));
        }
        y = card.bottom() + GAP;

        // preview: a small window of a Plume app drawn with the chosen look
        let (title, text, open, switch) =
            (tr("Your Plume apps"), tr("Titles, text, buttons and switches will look like this."), tr("Open"), tr("Notifications"));
        let (px, pw) = (ix + 16.0, (iw - 32.0).max(20.0));
        let th = c.text_height(text, pw, Font::Body);
        let bw = c.text_width(open, Font::BodyBold) + 32.0;
        let sw = 46.0 + c.text_width(switch, Font::Body);
        let side = bw + 16.0 + sw <= pw;
        let controls_h = if side { PILL_H } else { PILL_H + 10.0 + 24.0 };
        let inner_h = 16.0 + 22.0 + 6.0 + th + 14.0 + controls_h + 16.0;
        let card = rect(x, y, w, PAD + TITLE_H + 12.0 + inner_h + PAD);
        hub.card(c, card);
        heading(c, hub, ix, y + PAD, iw, tr("Preview"), None);
        let inner = rect(ix, y + PAD + TITLE_H + 12.0, iw, inner_h);
        c.fill_round(inner, 12.0, t.bg);
        c.stroke_round(inner, 12.0, t.sep, 1.0);
        let mut py = inner.y + 16.0;
        c.text(title, rect(px, py, pw, 22.0), Font::Title, t.t1, Align::Left);
        py += 28.0;
        c.text_block(text, rect(px, py, pw, th), Font::Body, t.t2);
        py += th + 14.0;
        hub.page_button(c, rect(px, py, bw.min(pw), PILL_H), open, true, Some(PREVIEW_BUTTON));
        let (sx, sy) = if side { (px + bw + 16.0, py + 4.0) } else { (px, py + PILL_H + 10.0) };
        hub.toggle(c, sx, sy, switch, self.preview_on, PREVIEW_SWITCH);
        y = card.bottom() + GAP;

        // back to the defaults (shown greyed when they are already chosen)
        let back = tr("Back to the defaults");
        let bw = (c.text_width(back, Font::BodyBold) + 32.0).min(w);
        let is_default = self.choice == Choice::default();
        hub.page_button(c, rect(x, y, bw, PILL_H), back, false, (!is_default).then_some(DEFAULTS));
        y += PILL_H;
        y - y0
    }

    fn act(&mut self, n: u16, hub: &mut Hub, cx: &mut Cx) {
        match n {
            PREVIEW_SWITCH => {
                self.preview_on = !self.preview_on;
                cx.repaint();
            }
            PREVIEW_BUTTON => hub.say(tr("This is only a preview.").to_string(), cx),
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
            "accent_place": accent_place(c.accent),
            "scale_place": scale_place(c.scale),
            "is_default": c == Choice::default(),
            "preview_on": self.preview_on,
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
