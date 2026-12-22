//! The settings page.

use super::{App, Hit};
use crate::i18n::tr;
use plume_ui::{
    Align, Btn, Canvas, Font, Rect, icons,
    parts::{self, BTN_H, PAGE_PAD, Word},
    rect,
};

const ROW: f32 = 60.0;
const GAP: f32 = 24.0;

/// The language setting's choices: "system" (Plume's or Windows' language), then every language of Plume under its
/// own name.
pub fn lang_choices() -> Vec<(&'static str, &'static str)> {
    std::iter::once(("system", tr("System"))).chain(plume_ui::lang::ALL.iter().map(|l| (l.1, l.2))).collect()
}

/// The setting as the list knows it: a code of Plume's languages, anything else is "system".
pub fn lang_code(setting: &str) -> &'static str {
    plume_ui::lang::ALL.iter().find(|l| l.1 == setting).map_or("system", |l| l.1)
}

/// What the language drop-down shows: the language's own name, or "System".
pub fn lang_label(setting: &str) -> &'static str {
    let code = lang_code(setting);
    lang_choices().into_iter().find(|c| c.0 == code).map_or("", |c| c.1)
}

impl App {
    /// The control on the right of row `i` of a card, a few choices side by side.
    #[allow(clippy::too_many_arguments)]
    fn choice_row(&mut self, c: &mut Canvas, card: Rect, i: usize, label: &str, labels: &[&str], cur: usize, key: &'static str) {
        let w = c.choices_w(labels);
        let r = c.setting(card, i, ROW, label, "", w);
        let ids: Vec<Hit> = (0..labels.len()).map(|k| Hit::Choice(key, k)).collect();
        let hot = ids.iter().position(|h| self.hovered(h));
        for (q, id) in c.choices(r.centered(w, BTN_H), labels, cur, hot, &ids).into_iter().zip(ids) {
            self.hits.add(q, id);
        }
    }

    fn switch_row(&mut self, c: &mut Canvas, card: Rect, i: usize, (label, sub): (&str, &str), on: bool, name: &'static str) {
        let r = c.setting(card, i, ROW, label, sub, parts::TOGGLE_W);
        let hit = Hit::Toggle(name);
        c.toggle(r, label, self.st(&hit).on(on), &hit);
        self.hits.add(r, hit);
    }

    fn button_row(&mut self, c: &mut Canvas, card: Rect, i: usize, (label, sub): (&str, &str), words: &str, id: &'static str) {
        let b = Btn::new(words);
        let w = c.btn_w(&b);
        let r = c.setting(card, i, ROW, label, sub, w);
        self.button_at(c, r.centered(w, BTN_H), &b, false, Hit::Btn(id));
    }

    pub fn paint_settings(&mut self, c: &mut Canvas, body: Rect) {
        let t = self.pal.skin.clone();
        let w = (body.w - 2.0 * PAGE_PAD).min(760.0);
        let x = body.x + ((body.w - w) / 2.0).round();
        let from = self.hits.iter().len();
        self.settings_scroll = self.settings_scroll.clamp(0.0, (self.settings_h - body.h).max(0.0));
        c.clip(body);
        let top = body.y - self.settings_scroll;
        self.button_at(c, rect(x - 6.0, top + 8.0, BTN_H, BTN_H), &Btn::round(&icons::BACK, parts::word(Word::Back)), false, Hit::Btn("close_settings"));
        let mut y = c.page_title(x + 34.0, top + 8.0, w - 34.0, tr("Settings"), "");

        y = c.group_title(x, y, w, tr("Appearance"));
        let card = c.rows_card(x, y, w, 3, ROW);
        let cur = ["system", "dark", "light"].iter().position(|t| *t == self.set.theme).unwrap_or(0);
        self.choice_row(c, card, 0, tr("Theme"), &[tr("System"), tr("Dark"), tr("Light")], cur, "theme");
        let label = lang_label(&self.set.lang);
        let dw = c.drop_w(label);
        let r = c.setting(card, 1, ROW, tr("Language"), "", dw).centered(dw, BTN_H);
        let hit = Hit::Btn("lang_menu");
        let open = self.menu.as_ref().is_some_and(|m| m.langs);
        c.drop(r, tr("Language"), label, self.st(&hit).on(open), &hit);
        self.hits.add(r, hit);
        self.switch_row(c, card, 2, (tr("Dark pages"), tr("Shows pages in dark colors (the file is not changed).")), self.set.dark_pages, "dark_pages");
        y = card.bottom() + GAP;

        y = c.group_title(x, y, w, tr("Reading"));
        let card = c.rows_card(x, y, w, 3, ROW);
        let cur = ["width", "page", "100"].iter().position(|t| *t == self.set.zoom).unwrap_or(0);
        self.choice_row(c, card, 0, tr("Zoom when a file opens"), &[tr("Fit width"), tr("Whole page"), "100 %"], cur, "zoom");
        let words = (tr("Reopen files where I left them"), tr("Remembers the last page read in each file."));
        self.switch_row(c, card, 1, words, self.set.remember_page, "remember_page");
        let words = (tr("Turn pages to fill the paper"), tr("When printing, a wide page is laid along the length of the paper."));
        self.switch_row(c, card, 2, words, self.set.turn_pages, "turn_pages");
        y = card.bottom() + GAP;

        y = c.group_title(x, y, w, tr("Signature and files"));
        let card = c.rows_card(x, y, w, 2, ROW);
        let has = self.sig.is_some();
        let (label, id) = if has { (tr("Forget"), "forget_signature") } else { (tr("Draw…"), "new_signature") };
        self.button_row(c, card, 0, (tr("Your signature"), if has { tr("Saved on this computer only.") } else { tr("None yet.") }), label, id);
        let words = (tr("Open PDF files with Plume PDF"), tr("Choose it in Windows' default apps."));
        self.button_row(c, card, 1, words, tr("Default apps…"), "default_app");
        y = card.bottom() + 16.0;

        let about = format!("Plume PDF {} · {}", plume_update::VERSION, tr("Nothing leaves your computer."));
        c.text(&about, rect(x + 2.0, y, w, 20.0), Font::Small, t.t3, Align::Left);
        y += 20.0 + PAGE_PAD;
        c.unclip();
        self.settings_h = y - top;
        // what is scrolled out of the page cannot be clicked
        let all: Vec<(Rect, Hit)> = self.hits.iter().cloned().collect();
        self.hits.clear();
        for (i, (r, id)) in all.into_iter().enumerate() {
            let r = if i < from { r } else { r.intersect(&body) };
            if !r.is_empty() {
                self.hits.add(r, id);
            }
        }
        let st = self.st(&Hit::VScroll);
        c.scroll_bar(body, self.settings_h, self.settings_scroll, st, &Hit::VScroll);
    }

    /// The list of languages, under the language drop-down.
    pub(super) fn open_lang_menu(&mut self) {
        let at = self.hits.rect_of(|h| *h == Hit::Btn("lang_menu")).unwrap_or_default();
        let items = lang_choices().into_iter().map(|(code, name)| (name.to_string(), code)).collect();
        self.menu = Some(super::Menu { langs: true, ..super::Menu::new(at.x, at.bottom() + 4.0, items) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plume_ui::lang::{ALL, Lang};

    #[test]
    fn every_language_is_offered() {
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
