//! Settings: language, theme, the restore point offered before applying, and what Plume Boost is.

use super::{App, Hit};
use crate::i18n::tr;
use plume_ui::{Align, Canvas, Cx, Font, Rect, icons, m, rect};

const THEMES: [(&str, &str); 3] = [("system", "Same as Windows"), ("dark", "Dark"), ("light", "Light")];
const ROW: f32 = 64.0;
const PAD: f32 = 20.0;
/// The height of a line of the language list.
const LANG_ROW: f32 = 32.0;

/// The choices of the Language setting: Same as Windows, then every language of Plume under its own name (code, label).
pub fn lang_choices() -> Vec<(&'static str, &'static str)> {
    std::iter::once(("system", tr("Same as Windows"))).chain(plume_ui::lang::ALL.iter().map(|&(_, code, name)| (code, name))).collect()
}

/// Where a stored Language setting is in `lang_choices`; anything that is not a language of Plume is the first choice.
pub fn lang_index(code: &str) -> usize {
    let l = plume_ui::lang::Lang::parse(code);
    plume_ui::lang::ALL.iter().position(|a| Some(a.0) == l).map_or(0, |i| i + 1)
}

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

        y = self.group_title(c, x, y, w, tr("Appearance"));
        let card = self.group_card(c, x, y, w, 2);
        let r = self.row(c, card, 0, tr("Language"), "");
        self.lang_row(c, r);
        let r = self.row(c, card, 1, tr("Theme"), "");
        self.segmented(c, r, &THEMES.map(|t| tr(t.1)), Some(theme), "theme");
        y = card.bottom() + 14.0;

        y = self.group_title(c, x, y, w, tr("Safety"));
        let card = self.group_card(c, x, y, w, 2);
        let r = self.row(
            c,
            card,
            0,
            tr("Offer a System Restore point before applying"),
            tr("The Apply dialog starts with its switch on. A restore point needs administrator rights."),
        );
        let on = self.set.restore_point;
        self.switch(c, rect(r.right() - 48.0, r.y + (r.h - 28.0) / 2.0, 48.0, 28.0), on, Hit::Toggle("restore"));
        let r = self.row(
            c,
            card,
            1,
            crate::i18n::tf("Keep a copy of each snapshot with Plume Backup", "Garder une copie de chaque instantané avec Plume Backup"),
            crate::i18n::tf(
                "Snapshots are always saved on this PC; Plume Backup keeps dated copies elsewhere.",
                "Les instantanés sont toujours enregistrés sur ce PC ; Plume Backup en garde des copies datées ailleurs.",
            ),
        );
        let on = self.set.backup;
        self.switch(c, rect(r.right() - 48.0, r.y + (r.h - 28.0) / 2.0, 48.0, 28.0), on, Hit::Toggle("backup"));
        y = card.bottom() + 14.0;

        y = self.group_title(c, x, y, w, tr("About"));
        let card = rect(x, y, w, 128.0);
        self.card(c, card);
        c.text(
            &format!("Plume Boost {}", plume_update::VERSION),
            rect(card.x + PAD, card.y + 16.0, card.w - 2.0 * PAD, 22.0),
            Font::BodyBold,
            p.t1,
            Align::Left,
        );
        let lines = [
            tr("Only Windows' own settings, each one explained and reversible. Nothing is applied until you tick it and press Apply."),
            tr("Everything stays on this PC: Plume Boost sends nothing online."),
            if self.be.is_test() {
                tr("Test mode: an imaginary PC kept in a file. This PC is not changed.")
            } else {
                tr("Removing Plume Boost puts back everything it changed.")
            },
        ];
        let mut ly = card.y + 42.0;
        for l in lines {
            c.text(l, rect(card.x + PAD, ly, card.w - 2.0 * PAD, 20.0), Font::Body, p.t2, Align::Left);
            ly += 24.0;
        }
        y = card.bottom() + 24.0;
        c.unclip();
        self.content_h = y + scroll - area.y;
        self.scrollbar(c, area);
    }

    fn group_card(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, rows: usize) -> Rect {
        let p = self.pal.clone();
        let card = rect(x, y, w, rows as f32 * ROW);
        self.card(c, card);
        for i in 1..rows {
            c.hline(card.x + PAD, card.y + i as f32 * ROW, card.w - 2.0 * PAD, p.line);
        }
        card
    }

    fn row(&mut self, c: &mut Canvas, card: Rect, i: usize, label: &str, sub: &str) -> Rect {
        let p = self.pal.clone();
        let r = rect(card.x + PAD, card.y + i as f32 * ROW, card.w - 2.0 * PAD, ROW);
        if sub.is_empty() {
            c.text(label, rect(r.x, r.y, r.w * 0.4, r.h), Font::Body, p.t1, Align::Left);
        } else {
            c.text(label, rect(r.x, r.y + 12.0, r.w - 80.0, 20.0), Font::Body, p.t1, Align::Left);
            c.text(sub, rect(r.x, r.y + 32.0, r.w - 80.0, 20.0), Font::Small, p.t3, Align::Left);
        }
        r
    }

    /// The Language setting, right-aligned in `r`: the language in use by its own name; a click opens the list.
    fn lang_row(&mut self, c: &mut Canvas, r: Rect) {
        let p = self.pal.clone();
        let name = lang_choices()[lang_index(&self.set.lang)].1;
        let w = (c.text_width(name, Font::Body) + 60.0).max(200.0);
        let b = rect(r.right() - w, r.y + (r.h - 36.0) / 2.0, w, 36.0);
        let open = self.lang_menu.is_some();
        c.fill_round(b, 18.0, if open || self.hovered(&Hit::LangOpen) { p.fill2 } else { p.fill });
        if open {
            c.stroke_round(b, 18.0, p.ring, 1.0);
        }
        c.text(name, rect(b.x + 18.0, b.y, b.w - 52.0, b.h), Font::Body, p.t1, Align::Left);
        c.icon(&icons::CHEVRON_DOWN, rect(b.right() - 32.0, b.y + 10.0, 16.0, 16.0), p.t2);
        self.hits.add(b, Hit::LangOpen);
        self.lang_at = b;
    }

    /// The open list of languages, under its row (above it when there is more room there), the current one ticked.
    /// Over everything: a click outside it closes it.
    pub fn paint_lang_menu(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(hi) = self.lang_menu else { return };
        let p = self.pal.clone();
        let items = lang_choices();
        let cur = lang_index(&self.set.lang);
        let a = self.lang_at;
        let full = items.len() as f32 * LANG_ROW + 12.0;
        let (below, above) = (h - 8.0 - (a.bottom() + 6.0), a.y - 6.0 - (m::TITLE_H + 8.0));
        let bh = full.min(below.max(above)).max(LANG_ROW + 12.0);
        let y = if below >= full || below >= above { a.bottom() + 6.0 } else { a.y - 6.0 - bh };
        let bw = a.w.max(220.0);
        let r = rect((a.right() - bw).max(8.0), y, bw, bh);
        self.lang_box = r;
        self.lang_scroll = self.lang_scroll.clamp(0.0, (full - bh).max(0.0));
        self.hits.add(rect(0.0, 0.0, w, h), Hit::LangShut);
        c.fill_round(r, 14.0, p.solid2);
        c.stroke_round(r, 14.0, p.ring, 1.0);
        let inner = r.inset_xy(6.0, 6.0);
        c.clip(inner);
        for (k, (_, name)) in items.iter().enumerate() {
            let line = rect(inner.x, inner.y + k as f32 * LANG_ROW - self.lang_scroll, inner.w, LANG_ROW);
            if line.bottom() < inner.y || line.y > inner.bottom() {
                continue;
            }
            if k == hi {
                c.fill_round(line, 9.0, p.hover);
            }
            let on = k == cur;
            c.text(name, rect(line.x + 12.0, line.y, line.w - 44.0, line.h), if on { Font::BodyBold } else { Font::Body }, p.t1, Align::Left);
            if on {
                c.icon(&icons::CHECK, rect(line.right() - 28.0, line.y + (line.h - 16.0) / 2.0, 16.0, 16.0), p.accent);
            }
            let vis = line.intersect(&inner);
            if !vis.is_empty() {
                self.hits.add(vis, Hit::Lang(k));
            }
        }
        c.unclip();
    }

    /// The keys of the open list of languages: arrows, Home, End, Enter, Esc.
    pub fn lang_key(&mut self, vk: u16, cx: &mut Cx) {
        let Some(hi) = self.lang_menu else { return };
        let last = lang_choices().len() - 1;
        let hi = match vk {
            0x26 => hi.saturating_sub(1),
            0x28 => (hi + 1).min(last),
            0x24 => 0,
            0x23 => last,
            0x0d | 0x20 => return self.act(Hit::Lang(hi), cx),
            0x1b => {
                self.lang_menu = None;
                return cx.repaint();
            }
            _ => return,
        };
        self.lang_menu = Some(hi);
        // the line stays in sight
        let (top, h) = (hi as f32 * LANG_ROW, self.lang_box.h - 12.0);
        if top < self.lang_scroll {
            self.lang_scroll = top;
        } else if top + LANG_ROW > self.lang_scroll + h {
            self.lang_scroll = top + LANG_ROW - h;
        }
        cx.repaint();
    }

    pub fn settings_act(&mut self, hit: Hit, cx: &mut Cx) {
        match hit {
            Hit::LangOpen => {
                let cur = lang_index(&self.set.lang);
                self.lang_menu = Some(cur);
                self.lang_scroll = (cur as f32 * LANG_ROW - 3.0 * LANG_ROW).max(0.0);
                return cx.repaint();
            }
            Hit::LangShut => {
                self.lang_menu = None;
                return cx.repaint();
            }
            Hit::Lang(i) => {
                self.lang_menu = None;
                let choices = lang_choices();
                self.set.lang = choices[i.min(choices.len() - 1)].0.into();
            }
            Hit::Choice("theme", i) => self.set.theme = THEMES[i.min(2)].0.into(),
            Hit::Toggle("restore") => self.set.restore_point = !self.set.restore_point,
            Hit::Toggle("backup") => self.set.backup = !self.set.backup,
            _ => return,
        }
        self.settings_changed(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Settings;

    #[test]
    fn every_language_is_offered() {
        let choices = lang_choices();
        assert_eq!(choices.len(), plume_ui::lang::ALL.len() + 1);
        assert_eq!((choices[0].0, lang_index("system")), ("system", 0));
        for (i, (_, code, name)) in plume_ui::lang::ALL.iter().enumerate() {
            assert_eq!(choices[i + 1], (*code, *name));
            // a settings file with that code keeps it, and the list finds it
            let set: Settings = serde_json::from_str(&format!(r#"{{"lang":"{code}"}}"#)).unwrap();
            assert_eq!((set.lang.as_str(), lang_index(&set.lang)), (*code, i + 1));
        }
        // an older file ("en", "fr", "system") still works; an unknown code is Same as Windows
        assert_eq!((lang_index("en"), lang_index("fr")), (1, 2));
        for unknown in ["", "auto", "xx", "klingon"] {
            assert_eq!(lang_index(unknown), 0, "{unknown}");
        }
    }
}
