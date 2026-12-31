//! What the kit has not: a key drawn as a key, the program an item comes from, and Plume Clipboard's icons.

use crate::{image, origin::Origin};
use plume_ui::{Align, Canvas, Color, Font, Rect, Theme, icons::Icon, icons::Part, parts, rect};

/// The accent as text or a small icon, readable on the window's background.
pub fn accent_ink(t: &Theme) -> Color {
    parts::readable(t.accent, t.bg)
}

/// A key drawn as a key, and what it does. Returns where the next one goes.
pub fn cap(c: &mut Canvas, t: &Theme, x: f32, cy: f32, keys: &str, label: &str) -> f32 {
    let kw = (c.text_width(keys, Font::SmallBold).ceil() + 14.0).max(22.0);
    let k = rect(x, cy - 10.0, kw, 20.0);
    c.fill_round(k, 6.0, t.fill);
    c.stroke_round(k, 6.0, t.ring, 1.0);
    c.text(keys, k, Font::SmallBold, t.t2, Align::Center);
    let lw = c.text_width(label, Font::Small).ceil() + 2.0;
    c.text(label, rect(k.right() + 7.0, cy - 10.0, lw, 20.0), Font::Small, t.t2, Align::Left);
    k.right() + 7.0 + lw + 14.0
}

pub fn cap_w(c: &mut Canvas, keys: &str, label: &str) -> f32 {
    (c.text_width(keys, Font::SmallBold).ceil() + 14.0).max(22.0) + 7.0 + c.text_width(label, Font::Small).ceil() + 2.0
}

/// The icon of a program at `r`. False if there is none (yet).
pub fn origin_icon(c: &mut Canvas, o: &Origin, r: Rect) -> bool {
    let Some(png) = &o.icon else { return false };
    let key = parts::key_of(&("origin", &o.name, png.len())) | 1 << 60;
    let png = png.clone();
    c.image(key, r, 1.0, || image::drawable(&png));
    true
}

/// Where a copy comes from: the program, and the site if it was a web page ("Google Chrome  ·  github.com").
pub fn origin_words(o: &Origin, site: &str) -> String {
    if o.name.is_empty() || site.is_empty() { format!("{}{site}", o.name) } else { format!("{}  ·  {site}", o.name) }
}

/// The icon of a program and `words` (`origin_words`) on one line, starting at `r.x`. Returns the width used.
pub fn origin(c: &mut Canvas, o: &Origin, words: &str, r: Rect, ink: Color) -> f32 {
    let w = if origin_icon(c, o, rect(r.x, r.y + (r.h - 16.0) / 2.0, 16.0, 16.0)) { 22.0 } else { 0.0 };
    let tw = c.text_width(words, Font::Small).ceil().min(r.w - w) + 1.0;
    c.text(words, rect(r.x + w, r.y, tw, r.h), Font::Small, ink, Align::Left);
    w + tw
}

/// Plume Clipboard's icons (16 × 16, like Plume's).
pub mod ic {
    use super::*;
    use Part::{C, P, R};

    macro_rules! icons {
        ($($id:ident = [$($part:expr),+ $(,)?];)+) => {
            $(pub const $id: Icon = Icon { name: concat!("clip_", stringify!($id)), vb: 16.0, parts: &[$($part),+] };)+
        };
    }

    icons! {
        BOARD = [P("M5.5 3H4.5A1.5 1.5 0 0 0 3 4.5v8A1.5 1.5 0 0 0 4.5 14h7a1.5 1.5 0 0 0 1.5-1.5v-8A1.5 1.5 0 0 0 11.5 3h-1"), R(5.5, 1.8, 5.0, 2.6, 1.0)];
        ALL = [P("M8 2 2.5 5 8 8l5.5-3z"), P("M2.5 8 8 11l5.5-3"), P("M2.5 11 8 14l5.5-3")];
        TEXT = [P("M3 3.5h10M3 6.5h10M3 9.5h10M3 12.5h6")];
        LINK = [P("M6.8 9.2a2.5 2.5 0 0 0 3.6 0l2.2-2.2a2.5 2.5 0 0 0-3.6-3.6l-.8.8M9.2 6.8a2.5 2.5 0 0 0-3.6 0L3.4 9a2.5 2.5 0 0 0 3.6 3.6l.8-.8")];
        IMAGE = [R(2.0, 3.0, 12.0, 10.0, 2.0), C(5.8, 6.4, 1.2), P("M2.5 12l3.5-3.5 2.5 2.5 2-2 3.5 3.5")];
        FILES = [P("M5 2.5h4.5l3 3V12a1.5 1.5 0 0 1-1.5 1.5H5A1.5 1.5 0 0 1 3.5 12V4A1.5 1.5 0 0 1 5 2.5z"), P("M9.5 2.5v3h3")];
        READ = [P("M2.5 5V3.5a1 1 0 0 1 1-1H5M11 2.5h1.5a1 1 0 0 1 1 1V5M13.5 11v1.5a1 1 0 0 1-1 1H11M5 13.5H3.5a1 1 0 0 1-1-1V11"), P("M5 5.8h6M8 5.8v5")];
        OPEN = [P("M6.5 3.5h-3v9h9v-3"), P("M9 3h4v4"), P("M12.7 3.3 7.5 8.5")];
        SNIPPET = [P("M6 2.5c-1.5 0-2 .7-2 2v1.3c0 .9-.5 1.6-1.5 2.2 1 .6 1.5 1.3 1.5 2.2v1.3c0 1.3.5 2 2 2"), P("M10 2.5c1.5 0 2 .7 2 2v1.3c0 .9.5 1.6 1.5 2.2-1 .6-1.5 1.3-1.5 2.2v1.3c0 1.3-.5 2-2 2")];
        KEYBOARD = [R(1.5, 4.0, 13.0, 8.5, 1.8), P("M4.5 7h.01M7 7h.01M9.5 7h.01M12 7h.01M5 10h6")];
        PAUSE = [R(4.0, 3.0, 2.6, 10.0, 0.8), R(9.4, 3.0, 2.6, 10.0, 0.8)];
        ARROW_UP = [P("M8 13V3.5M4 7.5 8 3.5l4 4")];
        ARROW_DOWN = [P("M8 3v9.5M4 8.5l4 4 4-4")];
        SHIELD = [P("M8 2 3 4v4c0 3 2.2 5.2 5 6 2.8-.8 5-3 5-6V4z")];
        LOCK = [R(3.5, 7.0, 9.0, 7.0, 1.8), P("M5.5 7V5a2.5 2.5 0 0 1 5 0v2")];
        KEY = [C(5.5, 10.5, 2.8), P("M7.5 8.5 13.5 2.5M11.5 4.5l1.5 1.5M9.8 6.2l1.4 1.4")];
        GLOBE = [C(8.0, 8.0, 6.0), P("M2 8h12M8 2c1.8 1.8 2.6 3.8 2.6 6S9.8 12.2 8 14M8 2C6.2 3.8 5.4 5.8 5.4 8S6.2 12.2 8 14")];
        EYE = [P("M1.5 8S4 3.5 8 3.5 14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8z"), C(8.0, 8.0, 2.0)];
        EYE_OFF = [P("M1.5 8S4 3.5 8 3.5 14.5 8 14.5 8 12 12.5 8 12.5 1.5 8 1.5 8z"), C(8.0, 8.0, 2.0), P("M2.5 13.5l11-11")];
    }
}
