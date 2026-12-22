//! The settings page.

use super::{App, Field, Hit, LIST_TOP, draw};
use crate::{
    i18n::{fill, tr},
    settings::{DAYS, IMAGE_MB, MAX_ITEMS, SECRET_MINUTES},
};
use plume_ui::{
    Align, Btn, Canvas, Cx, Font, Rect, Tone,
    parts::{self, MenuItem, PAGE_PAD},
    pt, rect,
};

/// The height of a row of a card.
const ROW: f32 = 60.0;

/// The choices of the Language setting: System, then every language of Plume under its own name (code, label).
pub fn lang_choices() -> Vec<(&'static str, &'static str)> {
    std::iter::once(("system", tr("System"))).chain(plume_ui::lang::ALL.iter().map(|&(_, code, name)| (code, name))).collect()
}

/// Where a stored Language setting is in `lang_choices`; anything that is not a language of Plume is System (0).
pub fn lang_index(code: &str) -> usize {
    let l = plume_ui::lang::Lang::parse(code);
    plume_ui::lang::ALL.iter().position(|a| Some(a.0) == l).map_or(0, |i| i + 1)
}

impl App {
    /// The open list of languages, over everything: a click outside it closes it.
    pub fn paint_lang_menu(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(hi) = self.lang_menu else { return };
        let Some(at) = self.hits.rect_of(|h| *h == Hit::LangOpen) else { return };
        let cur = lang_index(&self.model.borrow().set.lang);
        let items: Vec<MenuItem> = lang_choices().into_iter().enumerate().map(|(i, l)| MenuItem { ticked: i == cur, ..MenuItem::new(l.1) }).collect();
        let ids: Vec<Hit> = (0..items.len()).map(Hit::Lang).collect();
        self.hits.add(rect(0.0, 0.0, w, h), Hit::LangShut);
        let mw = c.menu_size(&items).0;
        for (r, id) in c.menu(pt(at.right() - mw, at.bottom() + 4.0), (w, h), &items, Some(hi), &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
    }

    pub fn lang_act(&mut self, h: Hit, cx: &mut Cx) {
        match h {
            Hit::LangOpen => self.lang_menu = Some(lang_index(&self.model.borrow().set.lang)),
            Hit::Lang(i) => {
                self.lang_menu = None;
                let choices = lang_choices();
                let code = choices[i.min(choices.len() - 1)].0;
                self.change_setting(|s| s.lang = code.into(), cx);
            }
            _ => self.lang_menu = None,
        }
        cx.repaint();
    }

    /// The keys of the open list of languages: arrows, Home, End, Enter, Esc.
    pub fn lang_key(&mut self, vk: u16, cx: &mut Cx) {
        let Some(hi) = self.lang_menu else { return };
        let last = lang_choices().len() - 1;
        self.lang_menu = Some(match vk {
            0x26 => hi.checked_sub(1).unwrap_or(last),
            0x28 => (hi + 1) % (last + 1),
            0x24 => 0,
            0x23 => last,
            0x0D | 0x20 => return self.lang_act(Hit::Lang(hi), cx),
            0x1B => return self.lang_act(Hit::LangShut, cx),
            _ => return,
        });
        cx.repaint();
    }

    /// A control of a scrolled page: nothing to press where it is hidden.
    fn put(&mut self, r: Rect, hit: Hit) {
        let r = r.intersect(&rect(r.x, LIST_TOP, r.w, self.view_h));
        if !r.is_empty() {
            self.hits.add(r, hit);
        }
    }

    /// Row `i` of a card with a switch.
    fn switch(&mut self, c: &mut Canvas, card: Rect, i: usize, (label, sub): (&str, &str), on: bool, name: &'static str) {
        let r = c.setting(card, i, ROW, label, sub, parts::TOGGLE_W);
        let hit = Hit::Toggle(name);
        c.toggle(r, label, self.st(&hit).on(on), &hit);
        self.put(r, hit);
    }

    /// Row `i` of a card with a few choices.
    #[allow(clippy::too_many_arguments)]
    fn choices(&mut self, c: &mut Canvas, card: Rect, i: usize, (label, sub): (&str, &str), labels: &[&str], cur: usize, name: &'static str) {
        let w = c.choices_w(labels);
        let r = c.setting(card, i, ROW, label, sub, w).centered(w, parts::BTN_H);
        let ids: Vec<Hit> = (0..labels.len()).map(|k| Hit::Choice(name, k)).collect();
        let hot = ids.iter().position(|h| self.hover.as_ref() == Some(h));
        for (q, id) in c.choices(r, labels, cur, hot, &ids).into_iter().zip(ids) {
            self.put(q, id);
        }
    }

    /// Row `i` of a card with a button.
    #[allow(clippy::too_many_arguments)]
    fn button_row(&mut self, c: &mut Canvas, card: Rect, i: usize, (label, sub): (&str, &str), b: &Btn, on: bool, hit: Hit) {
        let w = c.btn_w(b);
        let r = c.setting(card, i, ROW, label, sub, w).centered(w, parts::BTN_H);
        c.btn(r, b, self.st(&hit).on(on), &hit);
        self.put(r, hit);
    }

    pub fn paint_settings(&mut self, c: &mut Canvas, content: Rect) {
        let t = self.theme();
        let area = rect(content.x, LIST_TOP, content.w, content.h - LIST_TOP);
        let x = area.x + PAGE_PAD;
        let w = (area.w - 2.0 * PAGE_PAD).min(820.0);
        self.scroll = self.scroll.clamp(0.0, (self.content_h - area.h).max(0.0));
        let mut y = area.y - self.scroll;
        let set = self.model.borrow().set.clone();
        let (autostart, hk, hk_ok) = {
            let m = self.model.borrow();
            (m.autostart, m.hotkey.map(|h| h.label()), m.hotkey_ok)
        };
        c.clip(area);

        y = c.group_title(x, y, w, tr("Shortcut"));
        let card = c.rows_card(x, y, w, 2, ROW);
        let label = if self.capturing { tr("Press the new keys…").to_string() } else { hk.clone().unwrap_or_else(|| set.hotkey.clone()) };
        let wrong =
            self.hotkey_error.clone().or_else(|| (!hk_ok && !self.capturing && hk.is_some()).then(|| tr("Another app uses it: try other keys.").into()));
        let title = tr("Open the panel");
        let sub = if wrong.is_some() { "\u{a0}" } else { tr("Search it, then Enter pastes into the app you were in.") };
        self.button_row(c, card, 0, (title, sub), &Btn::new(&label).named(title), self.capturing, Hit::Hotkey);
        if let Some(why) = wrong {
            // (what is wrong, where the explanation was)
            let ink = parts::readable(t.red, t.card.over(t.bg));
            c.text(&why, rect(card.x + 18.0, card.y + ROW / 2.0, card.w - 220.0, 18.0), Font::Small, ink, Align::Left);
        }
        self.switch(c, card, 1, (tr("Paste after picking"), tr("Off: the item is only put back on the clipboard.")), set.paste, "paste");
        y = card.bottom() + 24.0;

        y = c.group_title(x, y, w, tr("History"));
        let card = c.rows_card(x, y, w, 8, ROW);
        let labels: Vec<String> = MAX_ITEMS.iter().map(|n| fill(tr("{n} items"), &[&n.to_string()])).collect();
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let cur = MAX_ITEMS.iter().position(|n| *n == set.max_items).unwrap_or(1);
        self.choices(c, card, 0, (tr("Keep up to"), tr("Pinned items do not count.")), &refs, cur, "max_items");
        let cur = DAYS.iter().position(|n| *n == set.days).unwrap_or(2);
        self.choices(c, card, 1, (tr("Keep for"), ""), &[tr("1 day"), tr("7 days"), tr("30 days"), tr("1 year"), tr("Always")], cur, "days");
        let labels: Vec<String> = IMAGE_MB.iter().map(|n| format!("{n} MB")).collect();
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let cur = IMAGE_MB.iter().position(|n| *n == set.max_image_mb).unwrap_or(1);
        self.choices(c, card, 2, (tr("Largest picture"), ""), &refs, cur, "image_mb");
        self.switch(c, card, 3, (tr("Keep pictures"), ""), set.images, "images");
        self.switch(c, card, 4, (tr("Keep copied files"), tr("Their paths: the files themselves stay where they are.")), set.files, "files");
        self.switch(c, card, 5, (tr("Encrypt the history"), tr("Windows locks it to your account (DPAPI).")), set.encrypt, "encrypt");
        self.switch(c, card, 6, (tr("Pause"), tr("Nothing new is kept until you turn this off.")), set.paused, "paused");
        let b = if self.confirm_clear.is_some() { Btn::new(tr("Click again to clear")).tone(Tone::Danger) } else { Btn::new(tr("Clear")) };
        self.button_row(c, card, 7, (tr("Clear the history"), tr("Pinned items and snippets stay.")), &b, false, Hit::Clear);
        y = card.bottom() + 24.0;

        c.group_title(x, y, w, tr("Sensitive copies"));
        let note = tr("Shown hidden, sealed on this PC even if the history is not encrypted, and kept a short time.");
        let nh = c.text_height(note, w, Font::Body);
        c.text_block(note, rect(x, y + 26.0, w, nh), Font::Body, t.t3);
        y += 26.0 + nh + 12.0;
        let card = c.rows_card(x, y, w, 6, ROW);
        self.switch(c, card, 0, (tr("Hide passwords"), tr("One word mixing capitals, digits and symbols.")), set.hide_passwords, "hide_passwords");
        self.switch(c, card, 1, (tr("Hide IP addresses"), ""), set.hide_ips, "hide_ips");
        self.switch(c, card, 2, (tr("Hide keys and tokens"), tr("API keys, tokens, JWTs and private keys.")), set.hide_keys, "hide_keys");
        let cur = SECRET_MINUTES.iter().position(|n| *n == set.secret_minutes).unwrap_or(2);
        let labels = [tr("5 min"), tr("15 min"), tr("1 hour"), tr("8 hours"), tr("1 day")];
        self.choices(c, card, 3, (tr("Keep them for"), tr("Unless pinned.")), &labels, cur, "secret_minutes");
        self.switch(c, card, 4, (tr("Never keep sensitive items"), tr("Skipped like private content.")), set.never_keep_secrets, "never_keep_secrets");
        self.button_row(c, card, 5, (tr("Clear sensitive items"), tr("Pinned ones too.")), &Btn::new(tr("Clear")), false, Hit::ClearSecrets);
        y = card.bottom() + 24.0;

        y = c.group_title(x, y, w, tr("Privacy"));
        let words =
            tr("What apps mark as private is never kept: password managers mark the passwords they copy. Everything stays on this PC, nothing goes online.");
        let inner = w - 36.0;
        let wh = c.text_height(words, inner - 30.0, Font::Body);
        // the chips, on as many lines as they need
        let ignored = set.ignored.clone();
        let (mut cx_, mut lines) = (0.0, 1.0f32);
        let mut places = vec![];
        for app in &ignored {
            let cw = Self::chip_w(c, app);
            if cx_ > 0.0 && cx_ + cw > inner {
                (cx_, lines) = (0.0, lines + 1.0);
            }
            places.push((cx_, (lines - 1.0) * 38.0));
            cx_ += cw + 8.0;
        }
        let chips = if ignored.is_empty() { 0.0 } else { lines * 38.0 };
        let card = rect(x, y, w, 18.0 + wh + 16.0 + 1.0 + 14.0 + 42.0 + chips + 4.0 + parts::FIELD_H + 18.0);
        c.card(card);
        let ix = card.x + 18.0;
        c.icon(&draw::ic::SHIELD, rect(ix, card.y + 19.0, 18.0, 18.0), t.green);
        c.text_block(words, rect(ix + 30.0, card.y + 18.0, inner - 30.0, wh), Font::Body, t.t2);
        let mut iy = card.y + 18.0 + wh + 16.0;
        c.hline(ix, iy, inner, t.sep);
        iy += 14.0;
        c.text(tr("Ignored apps"), rect(ix, iy, inner, 20.0), Font::Body, t.t1, Align::Left);
        c.text(tr("What you copy in these apps is never kept."), rect(ix, iy + 19.0, inner, 18.0), Font::Small, t.t3, Align::Left);
        iy += 42.0 + 4.0;
        for (i, (app, (dx, dy))) in ignored.iter().zip(places).enumerate() {
            self.chip(c, ix + dx, iy + dy, app, Hit::IgnoredRemove(i));
        }
        iy += chips;
        let fr = rect(ix, iy, 220.0, parts::FIELD_H);
        let value = self.ignored_text.clone();
        self.field(c, Field::Ignored, fr, tr("Ignored apps"), &value, "app.exe");
        if fr.y < LIST_TOP || fr.bottom() > area.bottom() {
            // (Windows' own field cannot be cut by the edge of the page)
            self.field_rects.retain(|(f, _)| *f != Field::Ignored);
        }
        let add = Btn::new(tr("Add"));
        let aw = c.btn_w(&add);
        self.button(c, rect(fr.right() + 10.0, iy + 1.0, aw, parts::BTN_H), &add, Hit::IgnoredAdd);
        y = card.bottom() + 24.0;

        y = c.group_title(x, y, w, tr("General"));
        let card = c.rows_card(x, y, w, 3, ROW);
        self.switch(c, card, 0, (tr("Start with Windows"), tr("In the background, with its icon near the clock.")), autostart, "autostart");
        let cur = ["system", "dark", "light"].iter().position(|s| *s == set.theme).unwrap_or(0);
        self.choices(c, card, 1, (tr("Theme"), ""), &[tr("System"), tr("Dark"), tr("Light")], cur, "theme");
        let name = lang_choices()[lang_index(&set.lang)].1;
        let dw = c.drop_w(name);
        let r = c.setting(card, 2, ROW, tr("Language"), "", dw).centered(dw, parts::BTN_H);
        c.drop(r, tr("Language"), name, self.st(&Hit::LangOpen).on(self.lang_menu.is_some()), &Hit::LangOpen);
        self.put(r, Hit::LangOpen);
        y = card.bottom() + 16.0;
        c.text(&format!("Plume Clipboard {}", plume_update::VERSION), rect(x, y, w, 20.0), Font::Small, t.t3, Align::Left);
        y += 20.0 + 24.0;

        c.unclip();
        self.content_h = y + self.scroll - area.y;
        self.scrollbar(c, area);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_is_offered() {
        use crate::settings::Settings;
        let choices = lang_choices();
        assert_eq!(choices.len(), plume_ui::lang::ALL.len() + 1);
        assert_eq!((choices[0].0, lang_index("system")), ("system", 0));
        for (i, (_, code, name)) in plume_ui::lang::ALL.iter().enumerate() {
            assert_eq!(choices[i + 1], (*code, *name));
            // a settings file with that code keeps it, and the list finds it
            let set: Settings = serde_json::from_str(&format!(r#"{{"lang":"{code}"}}"#)).unwrap();
            assert_eq!((set.lang.as_str(), lang_index(&set.lang)), (*code, i + 1));
        }
        // an older file ("en", "fr", "system") still works; an unknown code is System
        assert_eq!((lang_index("en"), lang_index("fr")), (1, 2));
        for unknown in ["", "auto", "xx", "klingon"] {
            assert_eq!(lang_index(unknown), 0, "{unknown}");
        }
    }
}
