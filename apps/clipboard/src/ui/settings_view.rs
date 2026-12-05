//! The settings page.

use super::{App, Field, Hit, LIST_TOP, draw};
use crate::{
    i18n::{fill, tr},
    settings::{DAYS, IMAGE_MB, MAX_ITEMS, SECRET_MINUTES},
};
use plume_ui::{Align, Canvas, Color, Cx, Font, Rect, icons, m, rect};

/// The height of a line of the language list.
const LANG_ROW: f32 = 32.0;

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
    /// The Language setting, right-aligned in `r`: the language in use by its own name; a click opens the list.
    fn lang_row(&mut self, c: &mut Canvas, r: Rect, current: &str) {
        let t = self.theme();
        let name = lang_choices()[lang_index(current)].1;
        let w = (c.text_width(name, Font::SmallBold) + 56.0).max(180.0);
        let b = rect(r.right() - w, r.y + (r.h - 34.0) / 2.0, w, 34.0);
        let open = self.lang_menu.is_some();
        c.fill_round(b, 17.0, if open || self.hovered(&Hit::LangOpen) { t.fill2 } else { t.fill });
        if open {
            c.stroke_round(b.inset(0.5), 17.0, t.ring, 1.0);
        }
        c.text(name, rect(b.x + 16.0, b.y, b.w - 44.0, b.h), Font::SmallBold, t.t1, Align::Left);
        c.icon(&icons::CHEVRON_DOWN, rect(b.right() - 30.0, b.y + 9.0, 16.0, 16.0), t.t2);
        self.hits.add(b, Hit::LangOpen);
        self.lang_at = b;
    }

    /// The open list of languages, under its row (above it when there is more room there), the current one ticked.
    /// Over everything: a click outside it closes it.
    pub fn paint_lang_menu(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(hi) = self.lang_menu else { return };
        let t = self.theme();
        let items = lang_choices();
        let cur = lang_index(&self.model.borrow().set.lang);
        let a = self.lang_at;
        let full = items.len() as f32 * LANG_ROW + 12.0;
        let (below, above) = (h - 8.0 - (a.bottom() + 6.0), a.y - 6.0 - (m::TITLE_H + 8.0));
        let bh = full.min(below.max(above)).max(LANG_ROW + 12.0);
        let y = if below >= full || below >= above { a.bottom() + 6.0 } else { a.y - 6.0 - bh };
        let bw = a.w.max(200.0);
        let r = rect((a.right() - bw).max(8.0), y, bw, bh);
        self.lang_box = r;
        self.lang_scroll = self.lang_scroll.clamp(0.0, (full - bh).max(0.0));
        self.hits.add(rect(0.0, 0.0, w, h), Hit::LangShut);
        c.fill_round(r, 14.0, if t.dark { t.solid2 } else { t.solid });
        c.stroke_round(r, 14.0, t.ring, 1.0);
        let inner = r.inset_xy(6.0, 6.0);
        c.clip(inner);
        for (k, (_, name)) in items.iter().enumerate() {
            let line = rect(inner.x, inner.y + k as f32 * LANG_ROW - self.lang_scroll, inner.w, LANG_ROW);
            if line.bottom() < inner.y || line.y > inner.bottom() {
                continue;
            }
            if k == hi {
                c.fill_round(line, 9.0, t.hover);
            }
            let on = k == cur;
            c.text(name, rect(line.x + 12.0, line.y, line.w - 44.0, line.h), if on { Font::BodyBold } else { Font::Body }, t.t1, Align::Left);
            if on {
                c.icon(&icons::CHECK, rect(line.right() - 28.0, line.y + (line.h - 16.0) / 2.0, 16.0, 16.0), t.accent);
            }
            let vis = line.intersect(&inner);
            if !vis.is_empty() {
                self.hits.add(vis, Hit::Lang(k));
            }
        }
        c.unclip();
    }

    pub fn lang_act(&mut self, h: Hit, cx: &mut Cx) {
        match h {
            Hit::LangOpen => {
                let cur = lang_index(&self.model.borrow().set.lang);
                self.lang_menu = Some(cur);
                self.lang_scroll = (cur as f32 * LANG_ROW - 3.0 * LANG_ROW).max(0.0);
            }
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
        let hi = match vk {
            0x26 => hi.saturating_sub(1),
            0x28 => (hi + 1).min(last),
            0x24 => 0,
            0x23 => last,
            0x0D | 0x20 => return self.lang_act(Hit::Lang(hi), cx),
            0x1B => return self.lang_act(Hit::LangShut, cx),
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

    fn group(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, title: &str) -> f32 {
        let t = self.theme();
        c.text(title, rect(x, y, w, 28.0), Font::Large, t.t1, Align::Left);
        y + 36.0
    }

    /// A row: its label (and a line under it) on the left; returns the row's rect for the control on the right.
    fn row(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, label: &str, sub: &str) -> Rect {
        let t = self.theme();
        let h = if sub.is_empty() { 50.0 } else { 64.0 };
        if sub.is_empty() {
            c.text(label, rect(x, y, w * 0.5, h), Font::Body, t.t1, Align::Left);
        } else {
            c.text(label, rect(x, y + 9.0, w * 0.5, 22.0), Font::Body, t.t1, Align::Left);
            c.text(sub, rect(x, y + 33.0, w * 0.56, 20.0), Font::Small, t.t3, Align::Left);
        }
        c.hline(x, y + h, w, t.sep);
        rect(x, y, w, h)
    }

    fn switch(&mut self, c: &mut Canvas, r: Rect, on: bool, name: &'static str) {
        let t = self.theme();
        let sw = rect(r.right() - 46.0, r.y + (r.h - 26.0) / 2.0, 46.0, 26.0);
        c.fill_round(sw, 13.0, if on { t.accent } else { t.fill2 });
        let k = if on { sw.right() - 23.0 } else { sw.x + 3.0 };
        c.fill_round(rect(k, sw.y + 3.0, 20.0, 20.0), 10.0, Color::hex(0xffffff));
        self.hits.add(r, Hit::Toggle(name));
    }

    /// A segmented choice on the right of a row: a pill track, the chosen segment raised.
    fn choices(&mut self, c: &mut Canvas, r: Rect, labels: &[&str], cur: usize, name: &'static str) {
        let t = self.theme();
        let widths: Vec<f32> = labels.iter().map(|l| c.text_width(l, Font::SmallBold) + 24.0).collect();
        let total: f32 = widths.iter().sum::<f32>() + 6.0;
        let bg = rect(r.right() - total, r.y + (r.h - 34.0) / 2.0, total, 34.0);
        c.fill_round(bg, 17.0, t.fill);
        let mut x = bg.x + 3.0;
        for (i, (l, w)) in labels.iter().zip(widths).enumerate() {
            let b = rect(x, bg.y + 3.0, w, 28.0);
            let hit = Hit::Choice(name, i);
            if i == cur {
                c.fill_round(b, 14.0, t.fill2.over(t.bg));
                c.stroke_round(b.inset(0.5), 14.0, t.ring, 1.0);
            } else if self.hovered(&hit) {
                c.fill_round(b, 14.0, t.hover);
            }
            c.text(l, b, if i == cur { Font::SmallBold } else { Font::Small }, if i == cur { t.t1 } else { t.t2 }, Align::Center);
            self.hits.add(b, hit);
            x += w;
        }
    }

    pub fn paint_settings(&mut self, c: &mut Canvas, content: Rect) {
        let t = self.theme();
        let area = rect(content.x, LIST_TOP, content.w, content.h - LIST_TOP);
        let x = area.x + 24.0;
        let w = (area.w - 48.0).min(780.0);
        let mut y = area.y + 4.0 - self.scroll;
        let set = self.model.borrow().set.clone();
        let (autostart, hk, hk_ok) = {
            let m = self.model.borrow();
            (m.autostart, m.hotkey.map(|h| h.label()), m.hotkey_ok)
        };
        c.clip(area);

        // the shortcut
        y = self.group(c, x, y, w, tr("Shortcut"));
        let r = self.row(c, x, y, w, tr("Open the panel"), tr("Search it, then Enter pastes into the app you were in."));
        let label = if self.capturing { tr("Press the new keys…").to_string() } else { hk.clone().unwrap_or_else(|| set.hotkey.clone()) };
        let bw = c.text_width(&label, Font::BodyBold) + 40.0;
        let hr = rect(r.right() - bw, r.y + 14.0, bw, 36.0);
        let hit = Hit::Hotkey;
        c.fill_round(
            hr,
            18.0,
            if self.capturing {
                draw::selection(&t)
            } else if self.hovered(&hit) {
                t.fill2
            } else {
                t.fill
            },
        );
        if self.capturing {
            c.stroke_round(hr.inset(0.5), 18.0, t.accent, 1.5);
        }
        c.text(&label, hr, Font::BodyBold, t.t1, Align::Center);
        self.hits.add(hr, hit);
        if self.hotkey_error || (!hk_ok && !self.capturing && hk.is_some()) {
            c.text(tr("Another app uses it: try other keys."), rect(r.right() - bw - 300.0, r.y + 14.0, 290.0, 36.0), Font::Small, t.red, Align::Right);
        }
        y += r.h + 1.0;
        let r = self.row(c, x, y, w, tr("Paste after picking"), tr("Off: the item is only put back on the clipboard."));
        self.switch(c, r, set.paste, "paste");
        y += r.h + 26.0;

        // the history
        y = self.group(c, x, y, w, tr("History"));
        let r = self.row(c, x, y, w, tr("Keep up to"), tr("Pinned items do not count."));
        let labels: Vec<String> = MAX_ITEMS.iter().map(|n| fill(tr("{n} items"), &[&n.to_string()])).collect();
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let cur = MAX_ITEMS.iter().position(|n| *n == set.max_items).unwrap_or(1);
        self.choices(c, r, &refs, cur, "max_items");
        y += r.h + 1.0;
        let r = self.row(c, x, y, w, tr("Keep for"), "");
        let cur = DAYS.iter().position(|n| *n == set.days).unwrap_or(2);
        self.choices(c, r, &[tr("1 day"), tr("7 days"), tr("30 days"), tr("1 year"), tr("Always")], cur, "days");
        y += r.h + 1.0;
        let r = self.row(c, x, y, w, tr("Largest picture"), "");
        let labels: Vec<String> = IMAGE_MB.iter().map(|n| format!("{n} MB")).collect();
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let cur = IMAGE_MB.iter().position(|n| *n == set.max_image_mb).unwrap_or(1);
        self.choices(c, r, &refs, cur, "image_mb");
        y += r.h + 1.0;
        for (name, label, sub, on) in [
            ("images", tr("Keep pictures"), "", set.images),
            ("files", tr("Keep copied files"), tr("Their paths: the files themselves stay where they are."), set.files),
            ("encrypt", tr("Encrypt the history"), tr("Windows locks it to your account (DPAPI)."), set.encrypt),
            ("paused", tr("Pause"), tr("Nothing new is kept until you turn this off."), set.paused),
        ] {
            let r = self.row(c, x, y, w, label, sub);
            self.switch(c, r, on, name);
            y += r.h + 1.0;
        }
        let r = self.row(c, x, y, w, tr("Clear the history"), tr("Pinned items and snippets stay."));
        let confirm = self.confirm_clear.is_some();
        let label = if confirm { tr("Click again to clear") } else { tr("Clear") };
        let bw = Self::pill_w(c, label);
        self.pill(c, rect(r.right() - bw, r.y + 14.0, bw, 36.0), label, 2, Hit::Clear);
        y += r.h + 26.0;

        // sensitive copies
        y = self.group(c, x, y, w, tr("Sensitive copies"));
        c.text(
            tr("Shown hidden, sealed on this PC even if the history is not encrypted, and kept a short time."),
            rect(x, y - 8.0, w, 22.0),
            Font::Body,
            t.t3,
            Align::Left,
        );
        y += 22.0;
        for (name, label, sub, on) in [
            ("hide_passwords", tr("Hide passwords"), tr("One word mixing capitals, digits and symbols."), set.hide_passwords),
            ("hide_ips", tr("Hide IP addresses"), "", set.hide_ips),
            ("hide_keys", tr("Hide keys and tokens"), tr("API keys, tokens, JWTs and private keys."), set.hide_keys),
        ] {
            let r = self.row(c, x, y, w, label, sub);
            self.switch(c, r, on, name);
            y += r.h + 1.0;
        }
        let r = self.row(c, x, y, w, tr("Keep them for"), tr("Unless pinned."));
        let cur = SECRET_MINUTES.iter().position(|n| *n == set.secret_minutes).unwrap_or(2);
        self.choices(c, r, &[tr("5 min"), tr("15 min"), tr("1 hour"), tr("8 hours"), tr("1 day")], cur, "secret_minutes");
        y += r.h + 1.0;
        let r = self.row(c, x, y, w, tr("Never keep sensitive items"), tr("Skipped like private content."));
        self.switch(c, r, set.never_keep_secrets, "never_keep_secrets");
        y += r.h + 1.0;
        let r = self.row(c, x, y, w, tr("Clear sensitive items"), tr("Pinned ones too."));
        let label = tr("Clear");
        let bw = Self::pill_w(c, label);
        self.pill(c, rect(r.right() - bw, r.y + 14.0, bw, 36.0), label, 2, Hit::ClearSecrets);
        y += r.h + 26.0;

        // privacy
        y = self.group(c, x, y, w, tr("Privacy"));
        let note = rect(x, y, w, 76.0);
        c.fill_round(note, 16.0, t.card);
        c.stroke_round(note.inset(0.5), 16.0, t.sep, 1.0);
        c.icon(&draw::ic::SHIELD, rect(note.x + 20.0, note.y + 20.0, 18.0, 18.0), t.green);
        draw::text_box(
            c,
            tr("What apps mark as private is never kept: password managers mark the passwords they copy. Everything stays on this PC, nothing goes online."),
            rect(note.x + 52.0, note.y + 18.0, note.w - 72.0, 44.0),
            13.0,
            400,
            t.t2,
        );
        y += note.h + 10.0;
        let r = self.row(c, x, y, w, tr("Ignored apps"), tr("What you copy in these apps is never kept."));
        y += r.h + 10.0;
        let mut cx_ = x;
        let ignored = set.ignored.clone();
        for (i, app) in ignored.iter().enumerate() {
            let tw = c.text_width(app, Font::Small) + 44.0;
            if cx_ + tw > x + w {
                cx_ = x;
                y += 36.0;
            }
            let chip = rect(cx_, y, tw, 30.0);
            c.fill_round(chip, 15.0, t.fill);
            c.text(app, rect(chip.x + 12.0, chip.y, tw - 36.0, 30.0), Font::Small, t.t1, Align::Left);
            let xr = rect(chip.right() - 28.0, chip.y + 3.0, 24.0, 24.0);
            let hit = Hit::IgnoredRemove(i);
            if self.hovered(&hit) {
                c.fill_round(xr, 12.0, t.hover);
            }
            c.icon(&icons::CLOSE, xr.centered(9.0, 9.0), t.t2);
            self.hits.add(xr, hit);
            cx_ += tw + 8.0;
        }
        if !ignored.is_empty() {
            y += 42.0;
        }
        let value = self.ignored_text.clone();
        let fr = rect(x, y, 240.0, 38.0);
        let on = self.edit_for == Some(Field::Ignored);
        c.fill_round(fr, 10.0, t.fill);
        if on {
            c.stroke_round(fr.inset(0.5), 10.0, t.accent.fade(0.7), 1.5);
        } else {
            let (s, col) = if value.is_empty() { ("app.exe", t.t3) } else { (value.as_str(), t.t1) };
            c.text(s, rect(fr.x + 12.0, fr.y, fr.w - 24.0, fr.h), Font::Body, col, Align::Left);
        }
        self.hits.add(fr, Hit::Field(Field::Ignored));
        if fr.y >= LIST_TOP {
            self.field_rects.push((Field::Ignored, fr));
        }
        let add = tr("Add");
        let aw = Self::pill_w(c, add);
        self.pill(c, rect(fr.right() + 10.0, y + 1.0, aw, 36.0), add, 0, Hit::IgnoredAdd);
        y += 64.0;

        // general
        y = self.group(c, x, y, w, tr("General"));
        let r = self.row(c, x, y, w, tr("Start with Windows"), tr("In the background, with its icon near the clock."));
        self.switch(c, r, autostart, "autostart");
        y += r.h + 1.0;
        let r = self.row(c, x, y, w, tr("Theme"), "");
        let cur = ["system", "dark", "light"].iter().position(|s| *s == set.theme).unwrap_or(0);
        self.choices(c, r, &[tr("System"), tr("Dark"), tr("Light")], cur, "theme");
        y += r.h + 1.0;
        let r = self.row(c, x, y, w, tr("Language"), "");
        self.lang_row(c, r, &set.lang);
        y += r.h + 26.0;
        c.text(&format!("Plume Clipboard {}", plume_update::VERSION), rect(x, y, w, 20.0), Font::Small, t.t3, Align::Left);
        y += 40.0;

        c.unclip();
        self.content_h = y + self.scroll - area.y;
        self.scroll = self.scroll.min((self.content_h - area.h).max(0.0));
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
