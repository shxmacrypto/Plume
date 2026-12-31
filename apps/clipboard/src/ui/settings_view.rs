//! The settings page.

use super::{App, Field, Hit, LIST_TOP, draw, menu::MenuOf, paint};
use crate::{
    i18n::{fill, tr},
    settings::{IMAGE_MB, Limit, SECRET_MINUTES},
    store,
};
use plume_ui::{
    Align, Btn, Canvas, Font, Rect, Tone,
    parts::{self, PAGE_PAD},
    rect,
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

/// A limit as it is shown: "14 days", "500 items", "250 MB", "Always".
pub fn limit_label(limit: Limit, n: u32) -> String {
    let size = |s: String| plume_ui::lang::size(plume_ui::dates::lang(crate::i18n::french()), &s);
    match (limit, n) {
        (Limit::Days, 0) => tr("Always").into(),
        (Limit::Days, 1) => tr("1 day").into(),
        (Limit::Days, 365) => tr("1 year").into(),
        (Limit::Days, n) => fill(tr("{n} days"), &[&n.to_string()]),
        (Limit::Items, n) => fill(tr("{n} items"), &[&n.to_string()]),
        (Limit::Room, 0) => tr("No limit").into(),
        (Limit::Room, n) if n % 1024 == 0 => size(format!("{} GB", n / 1024)),
        (Limit::Room, n) => size(format!("{n} MB")),
    }
}

impl App {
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

    /// Row `i` of a card with a limit of the history: its choices in a list, or the field where a number is typed.
    fn limit_row(&mut self, c: &mut Canvas, card: Rect, i: usize, (label, sub): (&str, &str), limit: Limit) {
        if self.typing == Some(limit) {
            // (the number, its unit, the button)
            let t = self.theme();
            let unit = match limit {
                Limit::Days => tr("days").to_string(),
                Limit::Items => tr("items").to_string(),
                Limit::Room => plume_ui::lang::size(plume_ui::dates::lang(crate::i18n::french()), "1 MB").trim_start_matches(['1', ' ']).to_string(),
            };
            let ok = Btn::new(tr("OK")).primary();
            let (uw, ow) = (c.text_width(&unit, Font::Body).ceil() + 2.0, c.btn_w(&ok));
            let r = c.setting(card, i, ROW, label, sub, 96.0 + 10.0 + uw + 14.0 + ow);
            let f = rect(r.x, r.y + (r.h - parts::FIELD_H) / 2.0, 96.0, parts::FIELD_H);
            let value = self.number.clone();
            self.field(c, Field::Number, f, label, &value, "");
            self.whole(Field::Number);
            c.text(&unit, rect(f.right() + 10.0, r.y, uw, r.h), Font::Body, t.t2, Align::Left);
            let b = rect(r.right() - ow, r.y, ow, r.h).centered(ow, parts::BTN_H);
            c.btn(b, &ok, self.st(&Hit::NumberOk), &Hit::NumberOk);
            self.put(b, Hit::NumberOk);
            return;
        }
        let now = limit_label(limit, limit.get(&self.model.borrow().set));
        let w = c.drop_w(&now);
        let r = c.setting(card, i, ROW, label, sub, w).centered(w, parts::BTN_H);
        let hit = Hit::LimitOpen(limit);
        let open = self.menu.is_some_and(|m| m.of == MenuOf::Limit(limit));
        c.drop(r, label, &now, self.st(&hit).on(open), &hit);
        self.put(r, hit);
    }

    /// Windows' own field cannot be cut by the edge of the page: it is there only when its place is seen whole.
    fn whole(&mut self, field: Field) {
        let bottom = LIST_TOP + self.view_h;
        self.field_rects.retain(|(f, r)| *f != field || r.y >= LIST_TOP && r.bottom() <= bottom);
    }

    /// Chips on as many lines as they need, in a width `w`: the place of each one, and the height of all.
    fn chip_places(c: &mut Canvas, words: &[String], w: f32) -> (Vec<(f32, f32)>, f32) {
        let (mut x, mut y) = (0.0, 0.0);
        let mut places = vec![];
        for s in words {
            let cw = Self::chip_w(c, s);
            if x > 0.0 && x + cw > w {
                (x, y) = (0.0, y + 38.0);
            }
            places.push((x, y));
            x += cw + 8.0;
        }
        (places, if words.is_empty() { 0.0 } else { y + 38.0 })
    }

    /// A list of names to ignore, from `y`: its title, its chips, the field that adds one. Returns where it ends.
    #[allow(clippy::too_many_arguments)]
    fn ignored(
        &mut self,
        c: &mut Canvas,
        (x, y, w): (f32, f32, f32),
        (title, sub): (&str, &str),
        names: &[String],
        remove: fn(usize) -> Hit,
        (field, hint): (Field, &str),
        add: Hit,
    ) -> f32 {
        let t = self.theme();
        c.text(title, rect(x, y, w, 20.0), Font::Body, t.t1, Align::Left);
        c.text(sub, rect(x, y + 19.0, w, 18.0), Font::Small, t.t3, Align::Left);
        let y = y + 46.0;
        let (places, h) = Self::chip_places(c, names, w);
        for (i, (name, (dx, dy))) in names.iter().zip(places).enumerate() {
            self.chip(c, x + dx, y + dy, name, &format!("{} {name}", tr("Delete")), remove(i));
        }
        let fr = rect(x, y + h, 220.0, parts::FIELD_H);
        let value = if field == Field::Site { self.site_text.clone() } else { self.ignored_text.clone() };
        self.field(c, field, fr, title, &value, hint);
        self.whole(field);
        let b = Btn::new(tr("Add"));
        let bw = c.btn_w(&b);
        self.button(c, rect(fr.right() + 10.0, fr.y + 1.0, bw, parts::BTN_H), &b, add);
        fr.bottom()
    }

    /// How high `ignored` is with these names.
    fn ignored_h(c: &mut Canvas, names: &[String], w: f32) -> f32 {
        46.0 + Self::chip_places(c, names, w).1 + parts::FIELD_H
    }

    /// The history: how long, how many, how much room, each with what is used now; then what is kept and how.
    fn paint_history_group(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let (set, used) = {
            let m = self.model.borrow();
            (m.set.clone(), m.store.used())
        };
        let y = c.group_title(x, y, w, tr("History"));
        let card = c.rows_card(x, y, w, 9, ROW);
        let now = store::now();
        let oldest = used.oldest.map_or(tr("Nothing is kept yet.").to_string(), |at| fill(tr("Oldest item now: {when}"), &[&paint::ago(at, now)]));
        self.limit_row(c, card, 0, (tr("Keep what I copied for"), &oldest), Limit::Days);
        let n = fill(tr("{n} now. Pinned items do not count."), &[&used.items.to_string()]);
        self.limit_row(c, card, 1, (tr("Keep at most"), &n), Limit::Items);
        let room = fill(tr("{size} now, pictures included"), &[&paint::size_label(used.room)]);
        self.limit_row(c, card, 2, (tr("Room on the disk"), &room), Limit::Room);
        let size = |n: &u32| plume_ui::lang::size(plume_ui::dates::lang(crate::i18n::french()), &format!("{n} MB"));
        let labels: Vec<String> = IMAGE_MB.iter().map(size).collect();
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let cur = IMAGE_MB.iter().position(|n| *n == set.max_image_mb).unwrap_or(1);
        self.choices(c, card, 3, (tr("Largest picture"), ""), &refs, cur, "image_mb");
        self.switch(c, card, 4, (tr("Keep pictures"), ""), set.images, "images");
        self.switch(c, card, 5, (tr("Keep copied files"), tr("Their paths: the files themselves stay where they are.")), set.files, "files");
        self.switch(c, card, 6, (tr("Encrypt the history"), tr("Windows locks it to your account (DPAPI).")), set.encrypt, "encrypt");
        self.switch(c, card, 7, (tr("Pause"), tr("Nothing new is kept until you turn this off.")), set.paused, "paused");
        let b = if self.confirm_clear.is_some() { Btn::new(tr("Click again to clear")).tone(Tone::Danger) } else { Btn::new(tr("Clear")) };
        self.button_row(c, card, 8, (tr("Clear the history"), tr("Pinned items and snippets stay.")), &b, false, Hit::Clear);
        card.bottom() + 24.0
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

        y = self.paint_history_group(c, x, y, w);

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
        let (apps, sites) = (set.ignored.clone(), set.ignored_sites.clone());
        let lists = Self::ignored_h(c, &apps, inner) + Self::ignored_h(c, &sites, inner);
        let card = rect(x, y, w, 18.0 + wh + 16.0 + 14.0 + lists + 18.0 + 14.0 + 18.0);
        c.card(card);
        let ix = card.x + 18.0;
        c.icon(&draw::ic::SHIELD, rect(ix, card.y + 19.0, 18.0, 18.0), t.green);
        c.text_block(words, rect(ix + 30.0, card.y + 18.0, inner - 30.0, wh), Font::Body, t.t2);
        let iy = card.y + 18.0 + wh + 16.0;
        c.hline(ix, iy, inner, t.sep);
        let words = (tr("Ignored apps"), tr("What you copy in these apps is never kept."));
        let iy = self.ignored(c, (ix, iy + 14.0, inner), words, &apps, Hit::IgnoredRemove, (Field::Ignored, "app.exe"), Hit::IgnoredAdd) + 18.0;
        c.hline(ix, iy, inner, t.sep);
        let words = (tr("Ignored sites"), tr("What you copy on these sites is never kept, nor on their subdomains."));
        self.ignored(c, (ix, iy + 14.0, inner), words, &sites, Hit::SiteRemove, (Field::Site, "example.com"), Hit::SiteAdd);
        y = card.bottom() + 24.0;

        y = c.group_title(x, y, w, tr("General"));
        let card = c.rows_card(x, y, w, 3, ROW);
        self.switch(c, card, 0, (tr("Start with Windows"), tr("In the background, with its icon near the clock.")), autostart, "autostart");
        let cur = ["system", "dark", "light"].iter().position(|s| *s == set.theme).unwrap_or(0);
        self.choices(c, card, 1, (tr("Theme"), ""), &[tr("System"), tr("Dark"), tr("Light")], cur, "theme");
        let name = lang_choices()[lang_index(&set.lang)].1;
        let dw = c.drop_w(name);
        let r = c.setting(card, 2, ROW, tr("Language"), "", dw).centered(dw, parts::BTN_H);
        c.drop(r, tr("Language"), name, self.st(&Hit::LangOpen).on(self.menu.is_some_and(|m| m.of == MenuOf::Lang)), &Hit::LangOpen);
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
