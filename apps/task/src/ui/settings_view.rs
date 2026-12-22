//! The Settings page: language, theme, how often the numbers refresh, how the list is laid out, and what Plume Task
//! costs itself. Grouped cards of rows, a segmented control or a switch on the right of each row.

use super::{App, Hit, Menu, MenuAct};
use crate::{
    i18n::{fill, tr},
    model,
};
use plume_ui::{
    Align, Canvas, Cx, Font, Rect,
    parts::{self, PAGE_PAD},
    rect,
};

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

const ROW: f32 = 60.0;
const PAD: f32 = 18.0;

impl App {
    pub fn paint_settings(&mut self, c: &mut Canvas, page: Rect) {
        let p = self.pal.clone();
        let top = self.page_title(c, page, tr("Settings"), "");
        let x = page.x + PAGE_PAD;
        let w = (page.w - 2.0 * PAGE_PAD).min(820.0);
        let area = rect(page.x, top, page.w, page.h - top);
        self.view_h = area.h;
        let scroll = self.scroll();
        c.clip(area);
        let mut y = area.y - scroll;
        let theme = THEMES.iter().position(|t| t.0 == self.set.theme).unwrap_or(0);
        let speed = SPEEDS.iter().position(|s| s.0 == self.set.interval).unwrap_or(1);

        // appearance
        y = c.group_title(x, y, w, tr("Appearance"));
        let card = c.rows_card(x, y, w, 2, ROW);
        self.lang_drop(c, card, 0);
        self.choice_row(c, card, 1, tr("Theme"), "", &THEMES.map(|t| tr(t.1)), theme, "theme");
        y = card.bottom() + 24.0;

        // the numbers
        y = c.group_title(x, y, w, tr("Numbers"));
        let card = c.rows_card(x, y, w, 2, ROW);
        self.choice_row(c, card, 0, tr("Refresh"), tr("Slower uses even less of the processor."), &SPEEDS.map(|s| tr(s.1)), speed, "speed");
        let label = tr("Apps apart from background processes");
        let r = c.setting(card, 1, ROW, label, tr("Programs with a window come first, in their own section."), parts::TOGGLE_W);
        let hit = Hit::Toggle("sections");
        c.toggle(r, label, self.st(&hit).on(self.set.sections), &hit);
        self.hits.add(r, hit);
        y = card.bottom() + 24.0;

        // about
        y = c.group_title(x, y, w, tr("About"));
        let card = rect(x, y, w, 104.0);
        c.card(card);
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

    /// Row `i` of a card with a few choices on its right.
    #[allow(clippy::too_many_arguments)]
    fn choice_row(&mut self, c: &mut Canvas, card: Rect, i: usize, label: &str, sub: &str, labels: &[&str], cur: usize, key: &'static str) {
        let w = c.choices_w(labels);
        let r = c.setting(card, i, ROW, label, sub, w);
        let ids: Vec<Hit> = (0..labels.len()).map(|k| Hit::Choice(key, k)).collect();
        let hot = ids.iter().position(|h| self.hovered(h));
        for (q, id) in c.choices(r.centered(w, parts::BTN_H), labels, cur, hot, &ids).into_iter().zip(ids) {
            self.hits.add(q, id);
        }
    }

    /// The language drop-down on the right of row `i`: the language in use; a click opens the list.
    fn lang_drop(&mut self, c: &mut Canvas, card: Rect, i: usize) {
        let label = lang_label(&self.set.lang);
        let w = c.drop_w(label);
        let r = c.setting(card, i, ROW, tr("Language"), "", w).centered(w, parts::BTN_H);
        let hit = Hit::Choice("lang", 0);
        let open = self.menu.as_ref().is_some_and(|m| m.items.iter().any(|i| matches!(i.1, MenuAct::Lang(_))));
        c.drop(r, tr("Language"), label, self.st(&hit).on(open), &hit);
        self.hits.add(r, hit);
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
