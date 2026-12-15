//! The Settings page: language, theme, how often the numbers refresh, how the list is laid out, and what Plume Task
//! costs itself. Grouped cards of rows, a segmented control or a switch on the right of each row.

use super::{App, Hit, Menu, MenuAct, startup_view::switch};
use crate::{
    i18n::{fill, tr},
    model,
};
use plume_ui::{Align, Canvas, Cx, Font, Rect, icons, rect};

/// The language setting's choices: "system" (Plume's or Windows' language), then every language of Plume under its
/// own name.
pub fn lang_choices() -> Vec<(&'static str, &'static str)> {
    std::iter::once(("system", tr("Same as Windows"))).chain(plume_ui::lang::ALL.iter().map(|l| (l.1, l.2))).collect()
}

/// The setting as the list knows it: a code of Plume's languages, anything else is "system".
pub fn lang_code(setting: &str) -> &'static str {
    plume_ui::lang::ALL.iter().find(|l| l.1 == setting).map_or("system", |l| l.1)
}

/// What the language drop-down shows: the language's own name, or "Same as Windows".
pub fn lang_label(setting: &str) -> &'static str {
    let code = lang_code(setting);
    lang_choices().into_iter().find(|c| c.0 == code).map_or("", |c| c.1)
}
const THEMES: [(&str, &str); 3] = [("system", "Same as Windows"), ("dark", "Dark"), ("light", "Light")];
const SPEEDS: [(u32, &str); 4] = [(500, "Fast (½ s)"), (1000, "Normal (1 s)"), (2000, "Slow (2 s)"), (0, "Paused")];

const ROW: f32 = 64.0;
const PAD: f32 = 20.0;

impl App {
    pub fn paint_settings(&mut self, c: &mut Canvas, page: Rect) {
        let p = self.pal.clone();
        let top = self.page_title(c, page, tr("Settings"), "");
        let x = page.x + 24.0;
        let w = (page.w - 48.0).min(820.0);
        let area = rect(page.x, top, page.w, page.h - top);
        self.view_h = area.h;
        let scroll = self.scroll();
        c.clip(area);
        let mut y = area.y - scroll;
        let theme = THEMES.iter().position(|t| t.0 == self.set.theme).unwrap_or(0);
        let speed = SPEEDS.iter().position(|s| s.0 == self.set.interval).unwrap_or(1);

        // appearance
        y = self.group_title(c, x, y, w, tr("Appearance"));
        let card = self.group_card(c, x, y, w, 2);
        let r = self.row(c, card, 0, tr("Language"), "");
        self.lang_drop(c, r);
        let r = self.row(c, card, 1, tr("Theme"), "");
        self.segmented(c, r, &THEMES.map(|t| tr(t.1)), theme, "theme");
        y = card.bottom() + 14.0;

        // the numbers
        y = self.group_title(c, x, y, w, tr("Numbers"));
        let card = self.group_card(c, x, y, w, 2);
        let r = self.row(c, card, 0, tr("Refresh"), tr("Slower uses even less of the processor."));
        self.segmented(c, r, &SPEEDS.map(|s| tr(s.1)), speed, "speed");
        let r = self.row(c, card, 1, tr("Apps apart from background processes"), tr("Programs with a window come first, in their own section."));
        let sw = rect(r.right() - 48.0, r.y + (r.h - 28.0) / 2.0, 48.0, 28.0);
        switch(c, &p, sw, self.set.sections);
        self.hits.add(rect(sw.x - 8.0, r.y, sw.w + 8.0, r.h), Hit::Toggle("sections"));
        y = card.bottom() + 14.0;

        // about
        y = self.group_title(c, x, y, w, tr("About"));
        let card = rect(x, y, w, 104.0);
        c.fill_round(card, 18.0, p.card);
        c.stroke_round(card, 18.0, p.line, 1.0);
        c.text(
            &format!("Plume Task {}", plume_update::VERSION),
            rect(card.x + PAD, card.y + 16.0, card.w - 2.0 * PAD, 22.0),
            Font::BodyBold,
            p.t1,
            Align::Left,
        );
        let own = fill(tr("Plume Task itself uses {} of the processor (average of the last minute)."), &[&model::percent(self.own_cpu_avg())]);
        c.text(&own, rect(card.x + PAD, card.y + 42.0, card.w - 2.0 * PAD, 20.0), Font::Body, p.t2, Align::Left);
        c.text(
            tr("Everything stays on this PC: Plume Task sends nothing online."),
            rect(card.x + PAD, card.y + 66.0, card.w - 2.0 * PAD, 20.0),
            Font::Body,
            p.t3,
            Align::Left,
        );
        y = card.bottom() + 24.0;
        c.unclip();
        self.content_h = y + scroll - area.y;
        self.scrollbar(c, area);
    }

    fn group_title(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, title: &str) -> f32 {
        c.text(title, rect(x + 4.0, y, w, 24.0), Font::Title, self.pal.t1, Align::Left);
        y + 24.0 + 8.0
    }

    /// A card holding `rows` rows, separated by hairlines.
    fn group_card(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, rows: usize) -> Rect {
        let p = self.pal.clone();
        let card = rect(x, y, w, rows as f32 * ROW);
        c.fill_round(card, 18.0, p.card);
        c.stroke_round(card, 18.0, p.line, 1.0);
        for i in 1..rows {
            c.hline(card.x + PAD, card.y + i as f32 * ROW, card.w - 2.0 * PAD, p.line);
        }
        card
    }

    /// Row `i` of a card: its label (and a line under it) on the left; returns the area for the control.
    fn row(&mut self, c: &mut Canvas, card: Rect, i: usize, label: &str, sub: &str) -> Rect {
        let p = self.pal.clone();
        let r = rect(card.x + PAD, card.y + i as f32 * ROW, card.w - 2.0 * PAD, ROW);
        if sub.is_empty() {
            c.text(label, rect(r.x, r.y, r.w * 0.4, r.h), Font::Body, p.t1, Align::Left);
        } else {
            c.text(label, rect(r.x, r.y + 12.0, r.w * 0.5, 20.0), Font::Body, p.t1, Align::Left);
            c.text(sub, rect(r.x, r.y + 32.0, r.w * 0.5, 20.0), Font::Small, p.t3, Align::Left);
        }
        r
    }

    /// A segmented control on the right of a row: a pill track, the chosen segment raised.
    fn segmented(&mut self, c: &mut Canvas, r: Rect, labels: &[&str], cur: usize, key: &'static str) {
        let p = self.pal.clone();
        let widths: Vec<f32> = labels.iter().map(|l| c.text_width(l, Font::Small) + 28.0).collect();
        let total: f32 = widths.iter().sum::<f32>() + 8.0;
        let track = rect(r.right() - total, r.y + (r.h - 36.0) / 2.0, total, 36.0);
        c.fill_round(track, 18.0, p.fill);
        let mut x = track.x + 4.0;
        for (i, (l, w)) in labels.iter().zip(widths).enumerate() {
            let b = rect(x, track.y + 4.0, w, 28.0);
            let hit = Hit::Choice(key, i);
            if i == cur {
                c.fill_round(b, 14.0, p.fill2.over(p.card));
                c.stroke_round(b, 14.0, p.ring, 1.0);
            } else if self.hovered(&hit) {
                c.fill_round(b, 14.0, p.hover);
            }
            c.text(l, b, if i == cur { Font::SmallBold } else { Font::Small }, if i == cur { p.t1 } else { p.t2 }, Align::Center);
            self.hits.add(b, hit);
            x += w;
        }
    }

    /// The language drop-down on the right of a row: the language in use and a chevron; a click opens the list.
    fn lang_drop(&mut self, c: &mut Canvas, r: Rect) {
        let p = self.pal.clone();
        let label = lang_label(&self.set.lang);
        let w = c.text_width(label, Font::SmallBold) + 56.0;
        let b = rect(r.right() - w, r.y + (r.h - 36.0) / 2.0, w, 36.0);
        let hit = Hit::Choice("lang", 0);
        let open = self.menu.as_ref().is_some_and(|m| m.items.iter().any(|i| matches!(i.1, MenuAct::Lang(_))));
        c.fill_round(b, 18.0, if open || self.hovered(&hit) { p.fill2 } else { p.fill });
        c.text(label, rect(b.x + 18.0, b.y, w - 44.0, b.h), Font::SmallBold, p.t1, Align::Left);
        c.icon(&icons::CHEVRON_DOWN, rect(b.right() - 30.0, b.y + 11.0, 14.0, 14.0), p.t2);
        self.hits.add(b, hit);
    }

    /// The list of languages, under the language drop-down.
    fn open_lang_menu(&mut self, cx: &mut Cx) {
        let at = self.hits.rect_of(|h| *h == Hit::Choice("lang", 0)).unwrap_or_default();
        let items = lang_choices().into_iter().map(|(code, name)| (name.to_string(), MenuAct::Lang(code))).collect();
        self.menu = Some(Menu { x: at.x, y: at.bottom() + 4.0, items });
        cx.repaint();
    }

    pub fn settings_act(&mut self, hit: Hit, cx: &mut Cx) {
        match hit {
            Hit::Choice("lang", _) => {
                self.open_lang_menu(cx);
                return;
            }
            Hit::Choice("theme", i) => self.set.theme = THEMES[i.min(2)].0.into(),
            Hit::Choice("speed", i) => self.set.interval = SPEEDS[i.min(3)].0,
            Hit::Toggle("sections") => self.set.sections = !self.set.sections,
            _ => return,
        }
        self.settings_changed(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plume_ui::lang::{ALL, Lang};

    #[test]
    fn every_language_is_offered() {
        let _lang = crate::i18n::test_lang();
        let list = lang_choices();
        assert_eq!(list.len(), ALL.len() + 1);
        assert_eq!(list[0].0, "system");
        for (l, code, name) in ALL {
            assert!(list.contains(&(code, name)), "{code}");
            assert_eq!((lang_code(code), lang_label(code)), (code, name));
            // the code kept in the settings is the one `i18n::set` turns into that language
            assert_eq!(Lang::parse(lang_code(code)), Some(l));
        }
        for other in ["system", "", "xx", "english"] {
            assert_eq!((lang_code(other), lang_label(other)), ("system", list[0].1));
        }
    }
}
