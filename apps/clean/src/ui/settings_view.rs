//! The settings page: look, language, how files are removed, and the limits of the suggestions. Grouped in cards,
//! one setting per row: its name and a line on the left, its control on the right.

use super::{App, Bar, Hit, lang_choices, lang_index};
use crate::{
    clean::human,
    i18n::{fill, tr},
    settings::{DUP_MB, LARGE_MB, OLD_DAYS},
};
use plume_ui::{
    Align, Btn, Canvas, Font, Rect,
    parts::{self, PAGE_PAD, TITLE_H},
    rect,
};

const ROW: f32 = 60.0;

impl App {
    /// Row `i` of a card with a few choices on its right.
    #[allow(clippy::too_many_arguments)]
    fn choice_row(&mut self, c: &mut Canvas, card: Rect, i: usize, title: &str, sub: &str, key: &'static str, labels: &[String], on: usize) {
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let w = c.choices_w(&refs).min(card.w * 0.66);
        let r = c.setting(card, i, ROW, title, sub, w).centered(w, parts::BTN_H);
        let ids: Vec<Hit> = (0..refs.len()).map(|k| Hit::Choice(key, k)).collect();
        let hot = ids.iter().position(|h| self.hovered(h));
        for (q, id) in c.choices(r, &refs, on, hot, &ids).into_iter().zip(ids) {
            self.hit(q, id);
        }
    }

    pub fn paint_settings(&mut self, c: &mut Canvas, page: Rect) {
        let p = self.pal.clone();
        let x = page.x + PAGE_PAD;
        let w = (page.w - 2.0 * PAGE_PAD).min(820.0);
        let top = c.page_title(x, TITLE_H, w, tr("Settings"), "");
        let area = rect(page.x, top, page.w, page.h - top);
        self.clean_rect = area;
        self.sight = Some(area);
        c.clip(area);
        let mut y = top - self.set_scroll;

        // look
        y = c.group_title(x, y, w, tr("Look"));
        let card = c.rows_card(x, y, w, 2, ROW);
        let on = ["system", "dark", "light"].iter().position(|t| *t == self.set.theme).unwrap_or(0);
        self.choice_row(c, card, 0, tr("Theme"), "", "theme", &[tr("System").into(), tr("Dark").into(), tr("Light").into()], on);
        let name = lang_choices()[lang_index(&self.set.lang)].1;
        let dw = c.drop_w(name);
        let r = c.setting(card, 1, ROW, tr("Language"), "", dw).centered(dw, parts::BTN_H);
        let open = self.menu.as_ref().is_some_and(|m| m.items.iter().any(|i| matches!(i.1, super::MenuAct::Lang(_))));
        c.drop(r, tr("Language"), name, self.st(&Hit::LangMenu).on(open), &Hit::LangMenu);
        self.hit(r, Hit::LangMenu);
        y = card.bottom() + 24.0;

        // cleanup
        y = c.group_title(x, y, w, tr("Cleanup"));
        let card = c.rows_card(x, y, w, 4, ROW);
        let label = tr("Send to the Recycle Bin");
        let r = c.setting(card, 0, ROW, label, tr("In the Recycle Bin you can still get them back until you empty it."), parts::TOGGLE_W);
        let hit = Hit::Toggle("recycle");
        c.toggle(r, label, self.st(&hit).on(self.set.recycle), &hit);
        self.hit(r, hit);
        let labels: Vec<String> = OLD_DAYS.iter().map(|d| fill(tr("{n} days"), &[&d.to_string()])).collect();
        let on = OLD_DAYS.iter().position(|d| *d == self.set.old_days).unwrap_or(1);
        self.choice_row(c, card, 1, tr("Old downloads"), tr("Not touched for at least:"), "old_days", &labels, on);
        let labels: Vec<String> = LARGE_MB.iter().map(|m| human(m * 1_000_000)).collect();
        let on = LARGE_MB.iter().position(|m| *m == self.set.large_mb).unwrap_or(1);
        self.choice_row(c, card, 2, tr("Large files"), tr("From this size:"), "large_mb", &labels, on);
        let labels: Vec<String> = DUP_MB.iter().map(|m| human(m * 1_000_000)).collect();
        let on = DUP_MB.iter().position(|m| *m == self.set.dup_mb).unwrap_or(1);
        self.choice_row(c, card, 3, tr("Duplicate files"), tr("Looked for among files from:"), "dup_mb", &labels, on);
        y = card.bottom() + 24.0;

        // what the user asked to leave alone (nothing to show to who never asked)
        if !self.set.never.is_empty() {
            const LINE: f32 = 52.0;
            y = c.group_title(x, y, w, tr("Never suggested"));
            let card = c.rows_card(x, y, w, self.set.never.len(), LINE);
            let label = tr("Suggest again");
            let bw = c.btn_w(&Btn::new(label));
            for (i, path) in self.set.never.clone().iter().enumerate() {
                let top = card.y + i as f32 * LINE;
                if top > area.bottom() || top + LINE < area.y {
                    continue;
                }
                let at = std::path::Path::new(path);
                let name = at.file_name().unwrap_or(at.as_os_str()).to_string_lossy();
                let folder = at.parent().map(|d| d.to_string_lossy()).unwrap_or_default();
                c.setting(card, i, LINE, &name, &folder, bw);
                self.button_left_of(c, card.right() - 18.0, top, LINE, &Btn::new(label).named(&format!("{label}: {name}")), false, Hit::Again(i));
            }
            y = card.bottom() + 24.0;
        }

        // about
        let about = rect(x, y, w, ROW);
        c.card(about);
        c.text(&format!("Plume Clean {}", plume_update::VERSION), rect(x + 18.0, y + 10.0, w - 36.0, 20.0), Font::BodyBold, p.t1, Align::Left);
        let line = tr("Nothing goes online. Scans stay on this PC and are not saved.");
        c.text(line, rect(x + 18.0, y + 30.0, w - 36.0, 18.0), Font::Small, p.t3, Align::Left);
        y = about.bottom() + 24.0;
        c.unclip();
        self.sight = None;
        let content = y + self.set_scroll - top;
        self.set_scroll = self.set_scroll.min((content - area.h).max(0.0));
        self.bar(c, area, content, self.set_scroll, Bar::Page);
    }
}
