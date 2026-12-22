//! The small controls: the kit's, tied to this app's hits, sliders, fields and colours.

use super::{App, Ct, Drag, Field, Hit, Sg, Sl, Tg, draw};
use plume_ui::{
    Align, Btn, Canvas, Color, Font, Rect, Role, St,
    icons::Icon,
    parts::{BTN_H, TOGGLE_W},
    rect,
};

/// The height of a slider with its label.
pub const SLIDER_H: f32 = 48.0;

impl App {
    /// How a control is now, for the kit.
    pub fn st(&self, hit: &Hit) -> St {
        St::of(hit, self.hover.as_ref(), self.pressed.as_ref())
    }

    pub fn button(&mut self, c: &mut Canvas, r: Rect, b: &Btn, hit: Hit) {
        c.btn(r, b, self.st(&hit), &hit);
        self.hits.add(r, hit);
    }

    /// A button with words: the main one of the place (accent) or a quiet one.
    pub fn pill(&mut self, c: &mut Canvas, r: Rect, label: &str, primary: bool, hit: Hit) {
        let b = Btn::new(label);
        self.button(c, r, &if primary { b.primary() } else { b }, hit);
    }

    pub fn pill_icon(&mut self, c: &mut Canvas, r: Rect, icon: &Icon, label: &str, primary: bool, hit: Hit) {
        let b = Btn::new(label).icon(icon);
        self.button(c, r, &if primary { b.primary() } else { b }, hit);
    }

    /// Buttons side by side, the last one given against the right edge `right`.
    pub fn buttons_right(&mut self, c: &mut Canvas, right: f32, y: f32, list: &[(Btn, Hit)]) -> f32 {
        let mut x = right;
        for (b, hit) in list.iter().rev() {
            let w = c.btn_w(b).max(88.0);
            x -= w;
            self.button(c, rect(x, y, w, BTN_H), b, hit.clone());
            x -= 8.0;
        }
        x + 8.0
    }

    /// A round button with only an icon; `name`: what it does; `on`: shown chosen.
    pub fn icon_btn(&mut self, c: &mut Canvas, icon: &Icon, r: Rect, name: &str, hit: Hit, on: bool) {
        c.btn(r, &Btn::round(icon, name), self.st(&hit).on(on), &hit);
        self.hits.add(r, hit);
    }

    /// The value of a slider in a small field: a click types another.
    fn value_box(&mut self, c: &mut Canvas, r: Rect, label: &str, sl: Sl, text: &str) {
        let f = Field::Value(sl);
        let hit = Hit::Field(f.clone());
        let editing = self.field == Some(f);
        c.field(r, label, editing, self.st(&hit), &hit);
        if !editing {
            c.text(text, r, Font::SmallBold, self.pal.t1, Align::Center);
        }
        self.hits.add(r, hit);
    }

    fn track(&mut self, c: &mut Canvas, r: Rect, label: &str, sl: Sl, text: &str) {
        let (v, lo, hi) = self.slider_get(sl);
        let hit = Hit::Slider(sl);
        let mut st = self.st(&hit);
        st.down |= matches!(&self.drag, Some(Drag::Slider { sl: s, .. }) if *s == sl);
        // −…+ sliders fill from their zero, the midtones from 1
        let zero = if matches!(sl, Sl::Adj(9)) {
            (1.0 - lo) / (hi - lo)
        } else if lo < 0.0 && hi > 0.0 {
            -lo / (hi - lo)
        } else {
            0.0
        };
        c.slider_from(r, label, text, (v - lo) / (hi - lo), zero, st, &hit);
        self.hits.add(r, hit);
    }

    /// A label on the left, its value on the right (a click types it), the track below. Returns the height used.
    pub fn slider(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, label: &str, sl: Sl) -> f32 {
        let text = self.slider_text(sl, self.slider_get(sl).0);
        let vw = (c.text_width(&text, Font::SmallBold).ceil() + 16.0).max(48.0);
        c.text(label, rect(x, y, w - vw - 8.0, 20.0), Font::Small, self.pal.t2, Align::Left);
        self.value_box(c, rect(x + w - vw, y - 1.0, vw, 22.0), label, sl, &text);
        self.track(c, rect(x - 8.0, y + 21.0, w + 16.0, 20.0), label, sl, &text);
        SLIDER_H
    }

    /// A slider on one line, for the bars: label (when there is room: `words`; else a tooltip), track, value. `w`: all
    /// of it.
    pub fn mini_slider(&mut self, c: &mut Canvas, (x, mid, w): (f32, f32, f32), label: &str, words: bool, sl: Sl) {
        let text = self.slider_text(sl, self.slider_get(sl).0);
        let lw = if words { c.text_width(label, Font::Small).ceil() + 2.0 } else { 0.0 };
        let vw = 56.0;
        if words {
            c.text(label, rect(x, mid - 10.0, lw, 20.0), Font::Small, self.pal.t2, Align::Left);
        } else {
            c.tip(rect(x, mid - 11.0, w - vw, 22.0), label, &("name", sl));
        }
        self.track(c, rect(x + lw, mid - 11.0, (w - lw - vw - 2.0).max(40.0), 22.0), label, sl, &text);
        self.value_box(c, rect(x + w - vw, mid - 11.0, vw, 22.0), label, sl, &text);
    }

    /// The width such a slider wants, its track `track` long.
    pub fn mini_w(&self, c: &mut Canvas, label: &str, track: f32) -> f32 {
        c.text_width(label, Font::Small).ceil() + 2.0 + track + 58.0
    }

    /// A few choices filling `r`.
    pub fn segmented(&mut self, c: &mut Canvas, r: Rect, items: &[&str], sel: usize, sg: Sg) {
        let ids: Vec<Hit> = (0..items.len()).map(|i| Hit::Seg(sg, i)).collect();
        let hot = ids.iter().position(|h| self.hovered(h));
        for (q, id) in c.choices(r, items, sel, hot, &ids).into_iter().zip(ids) {
            self.hits.add(q, id);
        }
    }

    /// Choices shown as icons, each with its name.
    pub fn segmented_icons(&mut self, c: &mut Canvas, r: Rect, items: &[(&Icon, &str)], sel: usize, sg: Sg) {
        let p = self.pal.clone();
        c.fill_round(r, r.h / 2.0, p.fill);
        let w = (r.w - 6.0) / items.len() as f32;
        for (i, (ic, name)) in items.iter().enumerate() {
            let s = rect(r.x + 3.0 + i as f32 * w, r.y + 3.0, w, r.h - 6.0);
            let hit = Hit::Seg(sg, i);
            let on = i == sel;
            if on {
                c.fill_round(s, s.h / 2.0, if p.dark { Color::hexa(0xffffff, 0.16) } else { Color::hex(0xffffff) });
            } else if self.hovered(&hit) {
                c.fill_round(s, s.h / 2.0, p.hover);
            }
            c.icon(ic, s.centered(16.0, 16.0), if on { p.ink } else { p.t2 });
            c.note_tip(s, Role::Button, name, self.st(&hit).on(on), &hit);
            self.hits.add(s, hit);
        }
    }

    /// A switch with its label on the left.
    pub fn switch(&mut self, c: &mut Canvas, row: Rect, label: &str, on: bool, tg: Tg) -> f32 {
        c.text(label, rect(row.x, row.y, row.w - TOGGLE_W - 10.0, row.h), Font::Body, self.pal.t2, Align::Left);
        let hit = Hit::Toggle(tg);
        c.toggle(rect(row.right() - TOGGLE_W, row.y, TOGGLE_W, row.h), label, self.st(&hit).on(on), &hit);
        self.hits.add(row, hit);
        36.0
    }

    /// A colour (over a checkerboard when it is see-through); a click opens the picker.
    pub fn swatch(&mut self, c: &mut Canvas, r: Rect, name: &str, colour: crate::engine::doc::Rgba, ct: Ct) {
        let hit = Hit::Swatch(ct);
        let open = matches!(&self.popup, Some(super::Popup::Colour { target, .. }) if *target == ct);
        draw::colour(c, r, colour);
        let p = &self.pal;
        let hot = self.hovered(&hit);
        c.stroke_round(r, 8.0, if open { p.accent } else { p.t3.fade(if hot { 1.0 } else { 0.55 }) }, if open { 2.0 } else { 1.0 });
        c.note_tip(r, Role::Button, name, self.st(&hit).on(open), &hit);
        self.hits.add(r, hit);
    }

    /// A field showing a value; a click edits it.
    pub fn field_box(&mut self, c: &mut Canvas, r: Rect, name: &str, text: &str, f: Field) {
        let editing = self.field.as_ref() == Some(&f);
        let hit = Hit::Field(f);
        c.field(r, name, editing, self.st(&hit), &hit);
        if !editing {
            c.text(text, r.inset_xy(10.0, 0.0), Font::Body, self.pal.t1, Align::Left);
        }
        self.hits.add(r, hit);
    }

    pub fn section(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, title: &str) -> f32 {
        c.text(title, rect(x, y, w, 22.0), Font::BodyBold, self.pal.t1, Align::Left);
        32.0
    }
}
