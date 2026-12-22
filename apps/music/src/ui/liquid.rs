//! Liquid glass (Settings > Appearance, off by default). On: a soft living background of the cover's colors behind
//! the whole window, and the sidebar, the player bar, the top bar, the side panel, menus, dialogs, cards and the
//! panels of "Now playing" are panes of glass over it (plume-ui's `glass`: bent at the rim, frosted, lit). Movements
//! get bouncier: pages arrive on a spring, menus open like jelly, the player bar stretches into "Now playing",
//! buttons squish, a light follows the pointer over the glass and the line sung glows through it.
//! Fewer animations (Plume's setting or Windows'): the glass stays, nothing bounces or follows.
//! Off: nothing here draws; the window is exactly as before.

use super::{
    App, Hit,
    anim::{Wobble, bounce, ramp},
    draw,
};
use plume_ui::{Canvas, Color, Frost, Look, Pt, Rect, rect};
use std::time::Instant;
use windows::Win32::Graphics::Direct2D::{
    Common::D2D1_GRADIENT_STOP, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES,
};
use windows_numerics::Vector2;

/// What a pane is for: how frosted, how deep its shadow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    /// The sidebar, the player bar, the side panel, the top bar.
    Chrome,
    /// A card of a page.
    Card,
    /// A small round button or field.
    Pill,
    /// Menus, dialogs, messages: over everything, more frosted.
    Menu,
    /// Over "Now playing" (its background is always dark).
    Over,
}

pub struct Liquid {
    /// The pointer over the window, and the light that follows it.
    pub mouse: Option<Pt>,
    light: Pt,
    light_at: Instant,
    /// When the page shown arrived.
    pub page_at: Instant,
    /// The open menu (where it was asked) and since when.
    menu: Option<(f32, f32, Instant)>,
    /// The button pressed, and how it springs back.
    squish: Option<(Hit, Wobble)>,
    /// The line sung and since when (its glow).
    line: Option<(usize, Instant)>,
    /// The time of the drifting background (it stands still while nothing plays), and its colors on their way to
    /// those of the song.
    ambient_t: f32,
    ambient_at: Instant,
    ambient: Option<[Color; 5]>,
    ambient_fading: bool,
    /// Where the panes of the last image are (the light follows the pointer over them).
    pub panes: Vec<Rect>,
}

impl Liquid {
    pub fn new() -> Liquid {
        let now = Instant::now();
        Liquid {
            mouse: None,
            light: Pt { x: 0.0, y: 0.0 },
            light_at: now,
            page_at: now - std::time::Duration::from_secs(10),
            menu: None,
            squish: None,
            line: None,
            ambient_t: 0.0,
            ambient_at: now,
            ambient: None,
            ambient_fading: false,
            panes: Vec::new(),
        }
    }

    /// The pointer is over a pane (or near it).
    pub fn over_glass(&self, p: Pt) -> bool {
        self.panes.iter().any(|r| r.inset(-24.0).contains(p))
    }

    fn light_moving(&self) -> bool {
        self.mouse.is_some_and(|m| (m.x - self.light.x).abs() + (m.y - self.light.y).abs() > 0.6 && self.over_glass(m))
    }
}

/// What squeezes when pressed: buttons, cards, tabs (not rows, fields, sliders, menu lines nor the window's buttons).
pub fn squishy(h: &Hit) -> bool {
    !matches!(
        h,
        Hit::Min
            | Hit::Max
            | Hit::Close
            | Hit::SearchBox
            | Hit::Find
            | Hit::SortCol(_)
            | Hit::Suggestion(_)
            | Hit::Recent(_)
            | Hit::Nav(_)
            | Hit::NavPlaylist(_)
            | Hit::Row(_)
            | Hit::NowTitle
            | Hit::NowCover
            | Hit::JamPerson(_)
            | Hit::LyricLine(_)
            | Hit::LyricsPick(_)
            | Hit::QueueRow(_)
            | Hit::MenuItem(_)
            | Hit::ModalField
            | Hit::Toast
            | Hit::Choice(..)
            | Hit::Toggle(_)
            | Hit::Slider(_)
            | Hit::EqBand(_)
            | Hit::Seek
            | Hit::Volume
            | Hit::Scrollbar
            | Hit::Nothing
    )
}

/// `r` squeezed around its center (across, down).
pub fn squeeze(r: Rect, (sx, sy): (f32, f32)) -> Rect {
    let (w, h) = (r.w * sx, r.h * sy);
    rect(r.x + (r.w - w) / 2.0, r.y + (r.h - h) / 2.0, w, h)
}

/// `r` scaled from the point `(ax, ay)`.
pub fn scaled_from(r: Rect, ax: f32, ay: f32, sx: f32, sy: f32) -> Rect {
    rect(ax + (r.x - ax) * sx, ay + (r.y - ay) * sy, r.w * sx, r.h * sy)
}

/// How frosted what is seen through the panes over a copy is: the strength chosen, the theme, what they are for.
pub fn frost_for(kind: Pane, strong: bool, dark: bool) -> Frost {
    let dark = dark || kind == Pane::Over;
    let blur = if strong { 9.0 } else { 18.0 };
    Frost {
        // menus and dialogs are read over anything: more frost
        blur: if kind == Pane::Menu { blur * 1.5 } else { blur },
        vibrance: if strong { 1.55 } else { 1.3 },
        lift: if dark { 0.02 } else { 0.07 },
    }
}

/// How a pane looks: the strength chosen, the theme, what it is for. Pure, for the tests.
pub fn look_for(kind: Pane, strong: bool, dark: bool) -> Look {
    let dark = dark || kind == Pane::Over;
    let white = Color::hex(0xffffff);
    let black = Color::hex(0x000000);
    let mut l = Look {
        refract: if strong { 22.0 } else { 11.0 },
        bevel: if strong { 24.0 } else { 15.0 },
        chroma: if strong { 0.5 } else { 0.0 },
        tint: if dark { black.fade(if strong { 0.14 } else { 0.24 }) } else { white.fade(if strong { 0.26 } else { 0.42 }) },
        frost: if dark { Color::hex(0x1b1b20).fade(0.9) } else { Color::hex(0xf4f4f6).fade(0.92) },
        rim: if dark { 0.55 } else { 0.9 },
        shadow: if dark { 0.7 } else { 0.4 },
        ..Look::default()
    };
    match kind {
        Pane::Card => {
            l.shadow *= 0.5;
            l.bevel *= 0.8;
        }
        Pane::Pill => {
            l.shadow *= 0.35;
            l.refract *= 0.7;
        }
        Pane::Menu => {
            // read over anything: a deeper tint
            l.tint = if dark { Color::hex(0x101014).fade(0.55) } else { white.fade(0.62) };
            l.shadow = 1.0;
        }
        Pane::Over => {
            l.tint = black.fade(if strong { 0.12 } else { 0.2 });
            l.rim = 0.6;
        }
        Pane::Chrome => {}
    }
    l
}

impl App {
    /// The glass is on, and things may move.
    fn lively(&self) -> bool {
        self.set.glass && !self.reduced()
    }

    /// At the start of each image.
    pub fn liquid_frame(&mut self) {
        let now = Instant::now();
        let dt = (now - self.liquid.light_at).as_secs_f32().min(0.2);
        self.liquid.light_at = now;
        self.liquid.panes.clear();
        if let Some(m) = self.liquid.mouse {
            let k = if self.reduced() { 1.0 } else { 1.0 - (-dt / 0.075).exp() };
            self.liquid.light.x += (m.x - self.liquid.light.x) * k;
            self.liquid.light.y += (m.y - self.liquid.light.y) * k;
        }
        if let Some((_, w)) = &mut self.liquid.squish {
            w.step();
            if !w.moving() && w.target == 1.0 {
                self.liquid.squish = None;
            }
        }
        if self.menu.is_none() {
            self.liquid.menu = None;
        }
    }

    /// The pointer moved: true when the glass under it must be drawn again.
    pub fn liquid_mouse(&mut self, p: Option<Pt>) -> bool {
        if !self.set.glass {
            return false;
        }
        let before = std::mem::replace(&mut self.liquid.mouse, p);
        if before.is_none()
            && let Some(p) = p
        {
            self.liquid.light = p;
        }
        p.is_some_and(|p| self.liquid.over_glass(p)) || before.is_some_and(|b| self.liquid.over_glass(b))
    }

    /// Something of the glass moves (an image is wanted at every beat of the screen).
    pub fn liquid_moving(&self) -> bool {
        if !self.lively() || self.hidden {
            return false;
        }
        let page = self.liquid.page_at.elapsed().as_secs_f32() < 1.6;
        let menu = self.liquid.menu.is_some_and(|m| m.2.elapsed().as_secs_f32() < 1.4);
        let line = self.liquid.line.is_some_and(|l| l.1.elapsed().as_secs_f32() < 0.4);
        let squish = self.liquid.squish.as_ref().is_some_and(|(_, w)| w.moving());
        page || menu || line || squish || self.liquid.ambient_fading || self.liquid.light_moving()
    }

    /// The background of the window drifts slowly while music plays (a slower beat is enough).
    pub fn ambient_drifting(&self) -> bool {
        self.lively() && !self.hidden && self.st.playing && (!self.now_open || self.now_p.moving())
    }

    /// A new page arrives: its words rise in on a spring.
    pub fn liquid_page(&mut self) {
        self.liquid.page_at = Instant::now();
    }

    /// How far the page has arrived (1: in place; a little past 1 on its way back).
    pub fn page_in(&self) -> f32 {
        if !self.lively() { 1.0 } else { bounce(self.liquid.page_at.elapsed().as_secs_f32(), 1.7, 0.55) }
    }

    /// The same for the `i`-th card of the page, a little after the one before.
    pub fn card_in(&self, i: usize) -> f32 {
        if !self.lively() {
            return 1.0;
        }
        bounce(self.liquid.page_at.elapsed().as_secs_f32() - 0.035 * i.min(16) as f32, 2.1, 0.42)
    }

    /// The menu opening like jelly: how far across and down it is stretched, and how much its words show.
    pub fn menu_jelly(&mut self, x: f32, y: f32) -> (f32, f32, f32) {
        if !self.lively() {
            return (1.0, 1.0, 1.0);
        }
        match self.liquid.menu {
            Some((mx, my, _)) if mx == x && my == y => {}
            _ => self.liquid.menu = Some((x, y, Instant::now())),
        }
        let t = self.liquid.menu.map_or(10.0, |m| m.2.elapsed().as_secs_f32());
        let sx = 0.6 + 0.4 * bounce(t, 2.7, 0.36);
        let sy = 0.3 + 0.7 * bounce(t - 0.015, 2.2, 0.4);
        (sx, sy, ramp(t, 0.05, 0.2))
    }

    /// A press: the button under it squeezes (rows, fields, sliders and menu lines do not).
    pub fn press_squish(&mut self, hit: Option<&Hit>) {
        if !self.lively() {
            return;
        }
        if let Some(h) = hit.filter(|h| squishy(h)) {
            let mut w = Wobble::new(1.0, 3.4, 0.3);
            w.go(0.8);
            self.liquid.squish = Some((h.clone(), w));
        }
    }

    /// Let go: it springs back past its size and settles.
    pub fn release_squish(&mut self) {
        if let Some((_, w)) = &mut self.liquid.squish {
            w.go(1.0);
        }
    }

    /// How a button is squeezed now: across and down (1, 1 at rest).
    pub fn squish(&self, hit: &Hit) -> (f32, f32) {
        match &self.liquid.squish {
            Some((h, w)) if h == hit && self.set.glass => (1.0 + (1.0 - w.x) * 0.6, w.x),
            _ => (1.0, 1.0),
        }
    }

    /// How a pane looks here: with the light near the pointer when it is over it (and a lens, on strong glass).
    pub fn look(&self, r: Rect, kind: Pane) -> Look {
        let strong = self.set.glass_strength >= 1;
        let mut l = look_for(kind, strong, self.pal.dark);
        let near = self.liquid.mouse.filter(|m| r.inset(-24.0).contains(*m)).map(|_| self.liquid.light);
        let size = r.w.max(r.h);
        l.light = Some(match near {
            Some(at) if !self.reduced() => (at, (r.w.min(r.h) * 0.9).clamp(60.0, 150.0), 1.0),
            // a soft light from the top left
            _ => (Pt { x: r.x + r.w * 0.22, y: r.y }, (size * 0.5).clamp(60.0, 360.0), 0.45),
        });
        if strong
            && !self.reduced()
            && let Some(at) = near.filter(|a| r.contains(*a))
        {
            let rad = (r.h * 0.9).clamp(26.0, 60.0);
            l.lens = Some((at, rad, rad * 0.22));
        }
        l
    }

    /// Copies what is drawn so far for the panes of `kind` drawn next, and frosts it.
    pub fn glass_copy(&self, c: &mut Canvas, kind: Pane) {
        c.glass_source(&frost_for(kind, self.set.glass_strength >= 1, self.pal.dark));
    }

    /// A pane of glass over what was copied last (`glass_copy`).
    pub fn glass_pane(&mut self, c: &mut Canvas, r: Rect, radius: f32, kind: Pane) {
        self.glass_pane_with(c, r, radius, kind, 1.0, None);
    }

    /// The same, more or less there, and stretched from the size its edge was made for.
    pub fn glass_pane_with(&mut self, c: &mut Canvas, r: Rect, radius: f32, kind: Pane, opacity: f32, map_for: Option<(f32, f32)>) {
        let mut l = self.look(r, kind);
        l.opacity = opacity;
        l.map_for = map_for;
        c.glass(r, radius, &l);
        self.liquid.panes.push(r);
    }

    /// The living background behind the glass: the cover's colors, drifting while music plays.
    pub fn paint_ambient(&mut self, c: &mut Canvas, r: Rect) {
        let now = Instant::now();
        let dt = (now - self.liquid.ambient_at).as_secs_f32().min(0.25);
        self.liquid.ambient_at = now;
        if self.st.playing && !self.reduced() {
            self.liquid.ambient_t += dt;
        }
        let t = self.liquid.ambient_t;
        let dark = self.pal.dark;
        // a new song: its colors come in softly
        let want = self.backdrop_colors();
        let cols = match self.liquid.ambient {
            Some(mut c) if !self.reduced() => {
                let k = 1.0 - (-dt / 0.45).exp();
                let mut far: f32 = 0.0;
                for (c, w) in c.iter_mut().zip(want) {
                    *c = c.mix(w, k);
                    far = far.max((c.r - w.r).abs() + (c.g - w.g).abs() + (c.b - w.b).abs());
                }
                self.liquid.ambient_fading = far > 0.01;
                c
            }
            _ => want,
        };
        self.liquid.ambient = Some(cols);
        let size = r.w.max(r.h) * 0.6;
        let strong = if dark { 0.5 } else { 0.42 };
        for (i, col) in cols.iter().enumerate() {
            let f = i as f32;
            let cx = r.x + r.w * (0.5 + 0.44 * (t * (0.045 + f * 0.011) + f * 1.7).sin());
            let cy = r.y + r.h * (0.5 + 0.42 * (t * (0.038 + f * 0.015) + f * 2.9).cos());
            let rad = size * (0.78 + 0.2 * (t * 0.06 + f).sin());
            let col = if dark { col.mix(Color::hex(0), 0.18) } else { col.mix(Color::hex(0xffffff), 0.3) };
            draw::glow(c, cx, cy, rad, col.fade(strong));
        }
    }

    /// The glow behind the line sung (`q`): it comes in with the line and breathes while the music plays.
    pub fn line_glow(&mut self, c: &mut Canvas, i: usize, q: Rect, color: Color) {
        if !self.set.glass {
            return;
        }
        if self.liquid.line.map(|l| l.0) != Some(i) {
            self.liquid.line = Some((i, Instant::now()));
        }
        let t = self.liquid.line.map_or(1.0, |l| l.1.elapsed().as_secs_f32());
        let k = if self.reduced() { 1.0 } else { ramp(t, 0.0, 0.35) };
        let breath = if self.reduced() || !self.st.playing { 1.0 } else { 0.86 + 0.14 * (self.t0.elapsed().as_secs_f32() * 2.4).sin() };
        let (cx, cy) = (q.x + q.w * 0.38, q.y + q.h / 2.0);
        let (rx, ry) = (q.w * 0.66, q.h * 0.5 + 40.0);
        let rt = c.target();
        let a = 0.7 * k * breath;
        let stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: draw::col(color.fade(a)) },
            D2D1_GRADIENT_STOP { position: 0.5, color: draw::col(color.fade(a * 0.4)) },
            D2D1_GRADIENT_STOP { position: 1.0, color: draw::col(color.fade(0.0)) },
        ];
        unsafe {
            let Ok(coll) = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
            let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                center: Vector2 { X: cx, Y: cy },
                gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 },
                radiusX: rx,
                radiusY: ry,
            };
            if let Ok(b) = rt.CreateRadialGradientBrush(&props, None, &coll) {
                rt.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: rx, radiusY: ry }, &b);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strong_glass_bends_more_and_splits_colors() {
        let (s, m) = (look_for(Pane::Chrome, true, true), look_for(Pane::Chrome, false, true));
        assert!(s.refract > m.refract && s.bevel > m.bevel);
        assert!(frost_for(Pane::Chrome, true, true).blur < frost_for(Pane::Chrome, false, true).blur);
        assert!(s.chroma > 0.0 && m.chroma == 0.0);
    }

    #[test]
    fn light_glass_is_white_and_dark_glass_is_dark() {
        let light = look_for(Pane::Chrome, false, false);
        let dark = look_for(Pane::Chrome, false, true);
        assert!(light.tint.r > 0.9 && dark.tint.r < 0.1);
        // over "Now playing" it is dark whatever the theme
        assert!(look_for(Pane::Over, false, false).tint.r < 0.1);
    }

    #[test]
    fn menus_are_more_frosted_than_the_chrome() {
        let (menu, chrome) = (look_for(Pane::Menu, false, true), look_for(Pane::Chrome, false, true));
        assert!(menu.tint.a > chrome.tint.a);
        assert!(frost_for(Pane::Menu, false, true).blur > frost_for(Pane::Chrome, false, true).blur);
    }

    #[test]
    fn buttons_squish_rows_do_not() {
        assert!(squishy(&Hit::PlayPause) && squishy(&Hit::Card(3)) && squishy(&Hit::NowTab(super::super::Panel::Lyrics)));
        assert!(!squishy(&Hit::Row(2)) && !squishy(&Hit::Seek) && !squishy(&Hit::MenuItem(0)) && !squishy(&Hit::Close));
    }

    #[test]
    fn squeeze_and_scale_keep_their_anchor() {
        let r = rect(10.0, 20.0, 100.0, 40.0);
        let s = squeeze(r, (1.2, 0.5));
        assert!((s.x + s.w / 2.0 - 60.0).abs() < 1e-4 && (s.y + s.h / 2.0 - 40.0).abs() < 1e-4);
        let f = scaled_from(r, 10.0, 20.0, 0.5, 0.5);
        assert_eq!((f.x, f.y, f.w, f.h), (10.0, 20.0, 50.0, 20.0));
    }
}
