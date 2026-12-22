//! The settings page.

use super::{App, Hit, TITLE_H};
use crate::{
    i18n::{fill, tr},
    model, pads, registry, sys,
};
use plume_ui::{Align, Btn, Canvas, Cx, Font, Rect, icons, parts, rect};

/// The ids of the language menu's lines: this one, then one more for each choice of `lang_choices`.
pub const LANG_MENU: u32 = 400;

/// The language setting's choices: "system" (Plume's or Windows' language), then every language of Plume under its
/// own name.
pub fn lang_choices() -> Vec<(&'static str, &'static str)> {
    std::iter::once(("system", tr("System"))).chain(plume_ui::lang::ALL.iter().map(|l| (l.1, l.2))).collect()
}

/// Where the setting is in `lang_choices`: a code of Plume's languages, anything else is "system" (0).
pub fn lang_index(setting: &str) -> usize {
    plume_ui::lang::ALL.iter().position(|l| l.1 == setting).map_or(0, |i| i + 1)
}

/// The language menu, the current one checked.
pub fn lang_items(setting: &str) -> Vec<sys::Item> {
    let cur = lang_index(setting);
    lang_choices()
        .into_iter()
        .enumerate()
        .map(|(k, (_, name))| {
            let mut it = sys::item(LANG_MENU + k as u32, name);
            it.checked = k == cur;
            it
        })
        .collect()
}

const ROW: f32 = 60.0;
const PAD: f32 = 18.0;

impl App {
    /// A control of the page: nothing to press where it is hidden.
    fn put(&mut self, r: Rect, hit: Hit) {
        let r = r.intersect(&rect(r.x, TITLE_H, r.w, self.settings_view));
        if !r.is_empty() {
            self.hits.add(r, hit);
        }
    }

    /// Row `i` of a card with a switch.
    #[allow(clippy::too_many_arguments)]
    fn switch(&mut self, c: &mut Canvas, card: Rect, i: usize, label: &str, sub: &str, on: bool, name: &'static str) {
        let r = c.setting(card, i, ROW, label, sub, parts::TOGGLE_W);
        self.knob(c, r, label, on, name);
    }

    fn knob(&mut self, c: &mut Canvas, r: Rect, label: &str, on: bool, name: &'static str) {
        let hit = Hit::Toggle(name);
        c.toggle(r, label, self.st(&hit).on(on), &hit);
        self.put(r, hit);
    }

    /// Row `i` of a card with a few choices.
    #[allow(clippy::too_many_arguments)]
    fn choices(&mut self, c: &mut Canvas, card: Rect, i: usize, label: &str, labels: &[&str], cur: usize, name: &'static str) {
        let w = c.choices_w(labels);
        let r = c.setting(card, i, ROW, label, "", w).centered(w, parts::BTN_H);
        let ids: Vec<Hit> = (0..labels.len()).map(|k| Hit::Choice(name, k)).collect();
        let hot = ids.iter().position(|h| self.hover.as_ref() == Some(h));
        for (q, id) in c.choices(r, labels, cur, hot, &ids).into_iter().zip(ids) {
            self.put(q, id);
        }
    }

    /// Row `i` of a card with a button.
    #[allow(clippy::too_many_arguments)]
    fn button_row(&mut self, c: &mut Canvas, card: Rect, i: usize, label: &str, sub: &str, button: &str, name: &'static str) {
        let b = Btn::new(button);
        let w = c.btn_w(&b);
        let r = c.setting(card, i, ROW, label, sub, w).centered(w, parts::BTN_H);
        let hit = Hit::Button(name);
        c.btn(r, &b, self.st(&hit), &hit);
        self.put(r, hit);
    }

    pub fn paint_settings(&mut self, c: &mut Canvas, area: Rect) {
        let t = self.theme();
        self.settings_view = area.h;
        self.settings_scroll = self.settings_scroll.clamp(0.0, self.settings_h.max(0.0));
        let s = self.sh.borrow().set.clone();
        let (run_on, npads) = (registry::run_on(&model::user_root()), self.sh.borrow().pads.list.len());
        let w = (area.w - 2.0 * parts::PAGE_PAD).min(720.0);
        let x = (area.x + (area.w - w) / 2.0).round();
        c.clip(area);
        let y = area.y + 14.0 - self.settings_scroll;
        let back = rect(x - 8.0, y, 32.0, 32.0);
        c.btn(back, &Btn::round(&icons::BACK, parts::word(parts::Word::Back)), self.st(&Hit::Back), &Hit::Back);
        self.put(back, Hit::Back);
        let mut y = c.page_title(x + 34.0, y, w - 34.0, tr("Settings"), tr("Plume Notepad: plain text, tabs, and sticky pads.")) + 4.0;
        let idx = |v: &str, list: &[&str]| list.iter().position(|x| *x == v).unwrap_or(0);

        y = c.group_title(x, y, w, tr("Appearance"));
        let card = c.rows_card(x, y, w, 3, ROW);
        self.choices(c, card, 0, tr("Theme"), &[tr("System"), tr("Dark"), tr("Light")], idx(&s.theme, &["system", "dark", "light"]), "theme");
        let lang = lang_choices()[lang_index(&s.lang)].1;
        let dw = c.drop_w(lang);
        let r = c.setting(card, 1, ROW, tr("Language"), "", dw).centered(dw, parts::BTN_H);
        let hit = Hit::Button("lang");
        let open = self.menu.as_ref().is_some_and(|m| m.of == hit);
        c.drop(r, tr("Language"), lang, self.st(&hit).on(open), &hit);
        self.put(r, hit);
        self.choices(c, card, 2, tr("Font"), &[tr("Fixed width"), tr("Sans serif")], idx(&s.font, &["mono", "sans"]), "font");
        y = card.bottom() + 24.0;

        y = c.group_title(x, y, w, tr("Editor"));
        let card = c.rows_card(x, y, w, 4, ROW);
        self.switch(c, card, 0, tr("Word wrap"), "", s.wrap, "wrap");
        self.switch(c, card, 1, tr("Line numbers"), "", s.numbers, "numbers");
        self.switch(c, card, 2, tr("Status bar"), "", s.status, "status");
        self.switch(c, card, 3, tr("Check spelling"), tr("In notes, .txt and .md files, with Windows' dictionaries, on this PC."), s.spell, "spell");
        y = card.bottom() + 24.0;

        // Windows' Notepad: longer explanations, on as many lines as they need
        y = c.group_title(x, y, w, tr("Windows Notepad"));
        let sub = if self.default_unprotected {
            tr(
                "Windows starts Plume Notepad from a folder your account can change. Turn this on to move it to a protected folder (an administrator's permission is asked).",
            )
        } else {
            tr("For notepad.exe, the Run box and apps that open Notepad. Windows asks for an administrator's permission.")
        };
        let label = tr("Open Plume Notepad instead of Windows Notepad");
        let texts =
            [(label, sub), (tr("Default app for text files"), tr("Windows lets only you choose it: Plume Notepad is listed for .txt, .log, .ini, .md…"))];
        let tw = w - 2.0 * PAD - 150.0;
        let subs = texts.map(|(_, sub)| c.text_height(sub, tw, Font::Small));
        let heights = subs.map(|h| 12.0 + 20.0 + 2.0 + h + 14.0);
        let card = rect(x, y, w, heights[0] + heights[1]);
        c.card(card);
        c.hline(x + PAD, y + heights[0], w - 2.0 * PAD, t.sep);
        for (i, (name, sub)) in texts.into_iter().enumerate() {
            let ry = y + if i == 0 { 0.0 } else { heights[0] };
            c.text(name, rect(x + PAD, ry + 12.0, tw, 20.0), Font::Body, t.t1, Align::Left);
            c.text_block(sub, rect(x + PAD, ry + 34.0, tw, subs[i]), Font::Small, t.t3);
        }
        let right = card.right() - PAD;
        if self.default_busy {
            c.text(tr("Waiting for Windows…"), rect(right - 140.0, y, 140.0, heights[0]), Font::Small, t.t2, Align::Right);
        } else {
            self.knob(c, rect(right - parts::TOGGLE_W, y, parts::TOGGLE_W, heights[0]), label, self.default_on, "default");
        }
        let choose = Btn::new(tr("Choose…"));
        let bw = c.btn_w(&choose);
        let hit = Hit::Button("default_apps");
        let r = rect(right - bw, y + heights[0], bw, heights[1]).centered(bw, parts::BTN_H);
        c.btn(r, &choose, self.st(&hit), &hit);
        self.put(r, hit);
        y = card.bottom() + 24.0;

        y = c.group_title(x, y, w, tr("Sticky pads"));
        let card = c.rows_card(x, y, w, 3, ROW);
        self.switch(c, card, 0, tr("Open my pads when I sign in"), tr("Plume Notepad stays near the clock when its window is closed."), run_on, "autostart");
        self.button_row(
            c,
            card,
            1,
            tr("New pad"),
            &crate::i18n::fill(tr("Anywhere in Windows: {keys}"), &[crate::sys::hotkey_name()]),
            tr("New pad"),
            "new_pad",
        );
        let n = if npads == 1 { tr("1 pad").to_string() } else { fill(tr("{n} pads"), &[&npads.to_string()]) };
        self.button_row(c, card, 2, &n, "", tr("Show all"), "show_pads");
        y = card.bottom() + 16.0;
        c.text(&format!("Plume Notepad {}", plume_update::VERSION), rect(x, y, w, 20.0), Font::Small, t.t3, Align::Left);
        y += 20.0 + 24.0;
        self.settings_h = (y + self.settings_scroll - area.bottom()).max(0.0);
        c.unclip();
        let mut st = self.st(&Hit::Scrollbar);
        st.down |= self.drag.is_some();
        if let Some(r) = c.scroll_bar(area, area.h + self.settings_h, self.settings_scroll, st, &Hit::Scrollbar) {
            self.hits.add(r, Hit::Scrollbar);
        }
    }

    pub fn toggle(&mut self, name: &str, cx: &mut Cx) {
        match name {
            "wrap" => self.change_setting(|s| s.wrap = !s.wrap, cx),
            "numbers" => self.change_setting(|s| s.numbers = !s.numbers, cx),
            "status" => self.change_setting(|s| s.status = !s.status, cx),
            "spell" => self.change_setting(|s| s.spell = !s.spell, cx),
            "default" => {
                let on = !self.default_on;
                self.set_default(on, cx);
            }
            "autostart" => {
                let on = !registry::run_on(&model::user_root());
                self.set_autostart(on, cx);
            }
            _ => {}
        }
    }

    pub fn choice(&mut self, name: &str, i: usize, cx: &mut Cx) {
        match name {
            "theme" => self.change_setting(|s| s.theme = ["system", "dark", "light"][i.min(2)].into(), cx),
            "font" => self.change_setting(|s| s.font = ["mono", "sans"][i.min(1)].into(), cx),
            _ => {}
        }
    }

    pub fn button(&mut self, name: &str, cx: &mut Cx) {
        match name {
            "lang" => self.lang_menu(cx),
            "default_apps" => self.default_apps(cx),
            "new_pad" => self.new_pad(cx),
            "show_pads" => {
                let sh = self.sh.clone();
                let activate = !sh.borrow().noactivate;
                cx.after(move |_| pads::show_all(&sh, activate));
            }
            _ => {}
        }
    }

    /// The menu of languages, under the language button.
    fn lang_menu(&mut self, cx: &mut Cx) {
        let items = lang_items(&self.sh.borrow().set.lang);
        self.open_menu(Hit::Button("lang"), items, cx);
    }

    /// The language menu's lines (for the test socket).
    #[cfg(feature = "test-hook")]
    pub fn lang_menu_items(&self) -> Vec<sys::Item> {
        lang_items(&self.sh.borrow().set.lang)
    }

    /// A line of the language menu chosen (anything else: nothing).
    pub fn lang_command(&mut self, cmd: u32, cx: &mut Cx) {
        let list = lang_choices();
        if let Some(&(code, _)) = cmd.checked_sub(LANG_MENU).and_then(|k| list.get(k as usize)) {
            self.change_setting(|s| s.lang = code.into(), cx);
        }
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
        assert_eq!((list[0].0, lang_index("system")), ("system", 0));
        for (l, code, name) in ALL {
            assert_eq!(list[lang_index(code)], (code, name));
            // the code kept in the settings is the one `i18n::set` turns into that language
            assert_eq!(Lang::parse(list[lang_index(code)].0), Some(l));
            // the menu: every language, this one checked
            let items = lang_items(code);
            assert_eq!(items.len(), list.len());
            assert_eq!(items.iter().filter(|i| i.checked).map(|i| i.label.as_str()).collect::<Vec<_>>(), [name]);
        }
        for other in ["", "xx", "english", "auto"] {
            assert_eq!(lang_index(other), 0, "{other}");
            assert!(lang_items(other)[0].checked);
        }
    }
}
