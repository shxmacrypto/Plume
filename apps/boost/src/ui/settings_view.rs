//! Settings: language, theme, the restore point offered before applying, and what Plume Boost is.

use super::{App, Hit};
use crate::i18n::{tf, tr};
use plume_ui::{
    Align, Canvas, Cx, Font, Rect,
    parts::{self, MenuItem, PAGE_PAD},
    pt, rect,
};

const THEMES: [(&str, &str); 3] = [("system", "Same as Windows"), ("dark", "Dark"), ("light", "Light")];
const ROW: f32 = 60.0;
const PAD: f32 = 18.0;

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
        let x = page.x + PAGE_PAD;
        let w = (page.w - 2.0 * PAGE_PAD).min(820.0);
        let area = rect(page.x, top, page.w, page.h - top);
        let mut y = self.begin_scroll(c, area);

        y = c.group_title(x, y, w, tr("Appearance"));
        let card = c.rows_card(x, y, w, 2, ROW);
        let name = lang_choices()[lang_index(&self.set.lang)].1;
        let dw = c.drop_w(name);
        let r = c.setting(card, 0, ROW, tr("Language"), "", dw).centered(dw, parts::BTN_H);
        c.drop(r, tr("Language"), name, self.st(&Hit::LangOpen).on(self.lang_menu.is_some()), &Hit::LangOpen);
        self.hit(r, Hit::LangOpen);
        self.lang_at = r;
        let labels = THEMES.map(|t| tr(t.1));
        let cw = c.choices_w(&labels);
        let r = c.setting(card, 1, ROW, tr("Theme"), "", cw);
        self.choices(c, r, &labels, Some(THEMES.iter().position(|t| t.0 == self.set.theme).unwrap_or(0)), "theme");
        y = card.bottom() + 24.0;

        y = c.group_title(x, y, w, tr("Safety"));
        let card = c.rows_card(x, y, w, 2, ROW);
        let rows = [
            (
                tr("Offer a System Restore point before applying"),
                tr("The Apply dialog starts with its switch on. A restore point needs administrator rights."),
                self.set.restore_point,
                "restore",
            ),
            (
                tf("Keep a copy of each snapshot with Plume Backup", "Garder une copie de chaque instantané avec Plume Backup"),
                tf(
                    "Snapshots are always saved on this PC; Plume Backup keeps dated copies elsewhere.",
                    "Les instantanés sont toujours enregistrés sur ce PC ; Plume Backup en garde des copies datées ailleurs.",
                ),
                self.set.backup,
                "backup",
            ),
        ];
        for (i, (label, sub, on, key)) in rows.into_iter().enumerate() {
            let r = c.setting(card, i, ROW, label, sub, parts::TOGGLE_W);
            self.toggle(c, r, label, on, false, Hit::Toggle(key));
        }
        y = card.bottom() + 24.0;

        y = c.group_title(x, y, w, tr("About"));
        let lines = [
            tf(
                "Only Windows' own settings, each one explained and reversible. Nothing changes until you press Apply.",
                "Seulement les réglages de Windows, chacun expliqué et réversible. Rien ne change avant que vous n'appuyiez sur Appliquer.",
            ),
            tr("Everything stays on this PC: Plume Boost sends nothing online."),
            if self.be.is_test() {
                tr("Test mode: an imaginary PC kept in a file. This PC is not changed.")
            } else {
                tr("Removing Plume Boost puts back everything it changed.")
            },
        ];
        let iw = w - 2.0 * PAD;
        let hs = lines.map(|l| c.text_height(l, iw, Font::Body) + 6.0);
        let card = rect(x, y, w, 16.0 + 26.0 + hs.iter().sum::<f32>() + 10.0);
        c.card(card);
        let name = format!("Plume Boost {}", plume_update::VERSION);
        c.text(&name, rect(card.x + PAD, card.y + 14.0, iw, 22.0), Font::BodyBold, p.t1, Align::Left);
        let mut ly = card.y + 42.0;
        for (l, h) in lines.iter().zip(hs) {
            c.text_block(l, rect(card.x + PAD, ly, iw, h), Font::Body, p.t2);
            ly += h;
        }
        y = card.bottom() + 24.0;
        self.end_scroll(c, area, y);
    }

    /// The open list of languages, under its row, the current one ticked. A click outside it closes it.
    pub fn paint_lang_menu(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(hi) = self.lang_menu else { return };
        let list = lang_choices();
        let cur = lang_index(&self.set.lang);
        let items: Vec<MenuItem> = list.iter().enumerate().map(|(i, l)| MenuItem { ticked: i == cur, ..MenuItem::new(l.1) }).collect();
        let ids: Vec<Hit> = (0..items.len()).map(Hit::Lang).collect();
        self.hits.add(rect(0.0, 0.0, w, h), Hit::LangShut);
        let at = self.lang_at;
        let mw = c.menu_size(&items).0;
        for (r, id) in c.menu(pt(at.right() - mw, at.bottom() + 4.0), (w, h), &items, Some(hi), &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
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
        cx.repaint();
    }

    pub fn settings_act(&mut self, hit: Hit, cx: &mut Cx) {
        match hit {
            Hit::LangOpen => {
                self.lang_menu = Some(lang_index(&self.set.lang));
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
