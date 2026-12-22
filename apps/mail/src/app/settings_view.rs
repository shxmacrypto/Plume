//! La page des réglages : les comptes, la liste, l'envoi, la langue et le thème. Des cartes de lignes, la commande à
//! droite de chacune.

use super::{Action, App, Id, Item, Menu, lang_code, words};
use plume_ui::{
    Align, Btn, Canvas, Font, Rect, Theme,
    parts::{self, BTN_H, BTN_SMALL_H, PAGE_PAD, TITLE_H, Tone, Word, word},
    pt, rect,
};

const ROW: f32 = 60.0;
const THEMES: [&str; 3] = ["system", "dark", "light"];
/// Le délai avant qu'un message parte, en secondes.
pub const DELAYS: [u32; 4] = [0, 5, 10, 20];

/// « Thème : sombre » : le nom du réglage et son choix, chacun de son côté (les deux points de chaque langue).
fn split(text: &'static str) -> (&'static str, String) {
    match text.split_once([':', '：']) {
        Some((name, choice)) => (name.trim(), plume_ui::dates::cap(choice.trim())),
        None => (text, text.to_string()),
    }
}

impl App {
    /// La langue choisie ici, « auto » quand elle suit Plume ou Windows.
    fn lang_set(&self) -> &'static str {
        if self.set.own_lang { lang_code(&self.set.lang) } else { "auto" }
    }

    /// La langue réglée, sous son propre nom, ou « Comme Windows ».
    fn lang_name(&self) -> String {
        let code = self.lang_set();
        plume_ui::lang::ALL.iter().find(|l| l.1 == code).map_or_else(|| split(self.s.lang_auto).1, |l| l.2.to_string())
    }

    pub fn paint_settings(&mut self, c: &mut Canvas, t: &Theme, page: Rect) {
        let s = self.s;
        let x = page.x + PAGE_PAD;
        let w = (page.w - 2.0 * PAGE_PAD).min(820.0);
        let top = c.page_title(x, TITLE_H, w - 140.0, word(Word::Settings), "");
        let area = rect(page.x, top, page.w, (page.h - top).max(0.0));
        // la molette sur la page la fait défiler
        self.lay.list = Rect::default();
        self.lay.read = area;
        self.hits.add(area, Id::Reading);
        self.page_scroll = self.page_scroll.clamp(0.0, (self.page_h - area.h).max(0.0));
        let scroll = c.snap(self.page_scroll);
        c.clip(area);
        let mut y = area.y - scroll;

        // ── les comptes : ce que l'on règle de chacun
        y = c.group_title(x, y, w, words::accounts(s));
        let n = self.boxes.len();
        let card = c.rows_card(x, y, w, n + 1, ROW);
        for b in 0..n {
            let (email, name, error) = {
                let mb = &self.boxes[b];
                (mb.account.email.clone(), mb.account.name.clone(), mb.error.clone())
            };
            let sub = error.map_or(name, |why| words::trouble(s, &why, self.kind_of(b)));
            let buttons = [
                (Id::AccountEdit(b), Btn::new(word(Word::Settings))),
                (Id::AccountSign(b), Btn::new(s.signature_title)),
                (Id::AccountRemove(b), Btn::new(s.remove).tone(Tone::Ghost)),
            ];
            let widths: Vec<f32> = buttons.iter().map(|(_, b)| c.btn_w(b)).collect();
            let r = c.setting(card, b, ROW, &email, &sub, widths.iter().sum::<f32>() + 16.0);
            let mut bx = r.x;
            for ((id, b), bw) in buttons.into_iter().zip(widths) {
                self.put(c, rect(bx, r.y + (ROW - BTN_H) / 2.0, bw, BTN_H), &b, id, &area);
                bx += bw + 8.0;
            }
        }
        let add = Btn::new(s.add_account).icon(&plume_ui::icons::PLUS);
        let aw = c.btn_w(&add);
        let add = if n == 0 { add.primary() } else { add };
        self.put(c, rect(card.x + 18.0, card.bottom() - ROW + (ROW - BTN_H) / 2.0, aw, BTN_H), &add, Id::AddAccountHere, &area);
        y = card.bottom() + 24.0;

        // ── les messages
        y = c.group_title(x, y, w, words::messages(s));
        let card = c.rows_card(x, y, w, 2, ROW);
        let r = c.setting(card, 0, ROW, s.threads_on, "", parts::TOGGLE_W);
        let id = Id::Toggle("threads");
        c.toggle(r, s.threads_on, self.st(id).on(self.set.threads), &id);
        self.hits.add(r.intersect(&area), id);
        let labels: Vec<String> = DELAYS.iter().map(|d| if *d == 0 { words::no_delay(s).to_string() } else { format!("{d} s") }).collect();
        let cur = DELAYS.iter().position(|d| *d == self.set.undo_send).unwrap_or(1);
        self.choice_row(c, card, 1, (words::undo_send(s), words::undo_send_sub(s)), &labels, cur, "undo_send", &area);
        y = card.bottom() + 24.0;

        // ── le courrier qui arrive
        y = c.group_title(x, y, w, words::new_mail(s));
        let rows = [
            ("notices", words::notices(s), words::notices_sub(s), self.set.notices),
            ("notice_names", words::notice_names(s), "", self.set.notice_names),
            ("tray", words::keep_running(s), words::keep_running_sub(s), self.set.tray),
        ];
        let card = c.rows_card(x, y, w, rows.len(), ROW);
        for (i, (key, name, sub, on)) in rows.into_iter().enumerate() {
            let r = c.setting(card, i, ROW, name, sub, parts::TOGGLE_W);
            let id = Id::Toggle(key);
            c.toggle(r, name, self.st(id).on(on), &id);
            self.hits.add(r.intersect(&area), id);
        }
        y = card.bottom() + 24.0;

        // ── l'apparence
        y = c.group_title(x, y, w, words::appearance(s));
        let card = c.rows_card(x, y, w, 2, ROW);
        let (name, now) = (split(s.lang_auto).0, self.lang_name());
        let dw = c.drop_w(&now);
        let r = c.setting(card, 0, ROW, name, "", dw).centered(dw, BTN_H);
        let open = self.menu.as_ref().is_some_and(|m| m.items.iter().any(|i| matches!(i.action, Some(Action::Lang(_)))));
        c.drop(r, name, &now, self.st(Id::LangMenu).on(open), &Id::LangMenu);
        self.hits.add(r.intersect(&area), Id::LangMenu);
        let labels: Vec<String> = [s.theme_system, s.theme_dark, s.theme_light].iter().map(|l| split(l).1).collect();
        let cur = if self.set.own_theme { THEMES.iter().position(|t| *t == self.set.theme).unwrap_or(0) } else { 0 };
        self.choice_row(c, card, 1, (split(s.theme_dark).0, ""), &labels, cur, "theme", &area);
        y = card.bottom() + 24.0;

        // ── la version, et ce que l'on promet
        c.text(&format!("Plume Mail {}", env!("CARGO_PKG_VERSION")), rect(x + 2.0, y, w, 20.0), Font::SmallBold, t.t2, Align::Left);
        let h = c.text_height(s.account_hint, w, Font::Small);
        c.text_block(s.account_hint, rect(x + 2.0, y + 22.0, w, h), Font::Small, t.t3);
        y += 22.0 + h + 28.0;
        c.unclip();
        self.page_h = y + scroll - area.y;
        self.bar(c, area, self.page_h, self.page_scroll, Id::PageBar);
    }

    /// Un bouton de la page, qui ne se clique que là où il se voit.
    fn put(&mut self, c: &mut Canvas, r: Rect, b: &Btn, id: Id, area: &Rect) {
        let r = if r.h > BTN_H { r.centered(r.w, BTN_SMALL_H) } else { r };
        c.btn(r, b, self.st(id), &id);
        self.hits.add(r.intersect(area), id);
    }

    /// Une ligne de carte dont la commande est quelques choix côte à côte.
    #[allow(clippy::too_many_arguments)]
    fn choice_row(&mut self, c: &mut Canvas, card: Rect, i: usize, words: (&str, &str), labels: &[String], cur: usize, key: &'static str, area: &Rect) {
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        let w = c.choices_w(&labels);
        let r = c.setting(card, i, ROW, words.0, words.1, w);
        let ids: Vec<Id> = (0..labels.len()).map(|k| Id::Choice(key, k)).collect();
        let hot = ids.iter().position(|id| self.hover == Some(*id));
        for (q, id) in c.choices(r.centered(w, BTN_H), &labels, cur, hot, &ids).into_iter().zip(ids) {
            self.hits.add(q.intersect(area), id);
        }
    }

    /// Une commande de la page des réglages.
    pub fn settings_click(&mut self, id: Id, cx: &mut plume_ui::Cx) {
        match id {
            Id::AccountEdit(b) => self.act(Action::EditAccount(b), cx),
            Id::AccountSign(b) => self.act(Action::Signature(b), cx),
            Id::AccountRemove(b) => self.act(Action::RemoveAccount(b), cx),
            Id::Toggle("threads") => self.act(Action::Threads, cx),
            Id::Toggle(key) => {
                let on = match key {
                    "notices" => &mut self.set.notices,
                    "notice_names" => &mut self.set.notice_names,
                    _ => &mut self.set.tray,
                };
                *on = !*on;
                self.set.save();
                self.place_icon();
            }
            Id::Choice("theme", k) => self.act(Action::Theme(THEMES[k.min(2)]), cx),
            Id::Choice(_, k) => {
                self.set.undo_send = DELAYS[k.min(DELAYS.len() - 1)];
                self.set.save();
            }
            Id::LangMenu => {
                // « comme Windows », puis chaque langue de Plume sous son propre nom ; celle qui sert est cochée
                let at = self.hits.rect_of(|h| *h == Id::LangMenu).unwrap_or_default();
                let cur = self.lang_set();
                let mut items = vec![Item::new(split(self.s.lang_auto).1, Action::Lang("auto"))];
                items.extend(plume_ui::lang::ALL.iter().map(|l| Item::new(l.2, Action::Lang(l.1))));
                for i in &mut items {
                    i.ticked = i.action == Some(Action::Lang(cur));
                }
                self.menu = Some(Menu::new(pt(at.x, at.bottom() + 6.0), items));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Les libellés « Thème : sombre » se coupent en deux dans toutes les langues.
    #[test]
    fn labels_are_cut_in_every_language() {
        assert_eq!(split("Thème : sombre"), ("Thème", "Sombre".to_string()));
        assert_eq!(split("主题：深色"), ("主题", "深色".to_string()));
        let mut seen = 0;
        for line in include_str!("i18n.rs").lines().chain(include_str!("i18n_more.rs").lines()) {
            let line = line.trim();
            if ["theme_system: \"", "theme_dark: \"", "theme_light: \"", "lang_auto: \""].iter().any(|k| line.starts_with(k)) {
                let text = line.split_once('"').unwrap().1.trim_end_matches(['"', ',']);
                assert!(text.contains([':', '：']) && !text.ends_with([':', '：']), "{text}");
                seen += 1;
            }
        }
        assert_eq!(seen, 4 * plume_ui::lang::ALL.len());
    }
}
