//! The settings page.

use super::{App, Hit};
use crate::{
    i18n::{fill, tr},
    keys::Hotkey,
    settings::{Act as Key, COLORS, FPS, LIMITS, PREVIEW_SECS, VIDEO},
    share, sys,
};
use plume_ui::{
    Align, Btn, Canvas, Cx, Font, Rect,
    parts::{self, BTN_H, PAGE_PAD, TITLE_H},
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

const THEMES: [&str; 3] = ["system", "dark", "light"];
const FORMATS: [&str; 2] = ["png", "jpg"];

fn at<T: PartialEq>(list: &[T], v: &T, or: usize) -> usize {
    list.iter().position(|x| x == v).unwrap_or(or)
}

impl App {
    pub fn toggle(&mut self, name: &str, cx: &mut Cx) {
        let s = &mut self.set;
        match name {
            "print" => {
                let on = !self.set.print_screen;
                self.take_print(on);
                sys::tray_add(self.win.hwnd, &self.tray_tip());
                return;
            }
            "autostart" => {
                let on = !self.autostart;
                if !sys::set_autostart(on) {
                    self.say(tr("Windows refused the change."), cx);
                }
                self.autostart = sys::autostart();
                return;
            }
            "auto_copy" => s.auto_copy = !s.auto_copy,
            "auto_save" => s.auto_save = !s.auto_save,
            "notice" => s.notice = !s.notice,
            "preview" => s.preview = !s.preview,
            "pointer" => s.pointer = !s.pointer,
            "share" => s.share = !s.share,
            "video_pointer" => s.video_pointer = !s.video_pointer,
            "sound" => s.sound = !s.sound,
            "mic" => s.mic = !s.mic,
            _ => return,
        }
        self.save();
    }

    pub fn choose(&mut self, name: &str, i: usize, cx: &mut Cx) {
        let s = &mut self.set;
        match name {
            "format" => s.format = FORMATS[i.min(1)].into(),
            "preview_secs" => s.preview_secs = PREVIEW_SECS[i.min(3)],
            "color" => s.color = COLORS[i.min(2)].into(),
            "fps" => s.fps = FPS[i.min(2)],
            "video" => s.video = VIDEO[i.min(2)].into(),
            "limit" => {
                s.limit_mb = LIMITS[i.min(3)];
                self.history.trim(self.set.limit_mb);
                self.history.save();
            }
            "theme" => {
                s.theme = THEMES[i.min(2)].into();
                self.new_look(cx);
            }
            _ => return,
        }
        self.save();
    }

    /// Row `i` of a card with a switch.
    #[allow(clippy::too_many_arguments)]
    fn switch(&mut self, c: &mut Canvas, card: Rect, i: usize, (label, sub): (&str, &str), on: bool, name: &'static str, area: Rect) {
        let r = c.setting(card, i, ROW, label, sub, parts::TOGGLE_W);
        let hit = Hit::Toggle(name);
        c.toggle(r, label, self.st(&hit).on(on), &hit);
        self.put(r, hit, area);
    }

    /// Row `i` of a card with a few choices.
    #[allow(clippy::too_many_arguments)]
    fn picks(&mut self, c: &mut Canvas, card: Rect, i: usize, (label, sub): (&str, &str), labels: &[&str], cur: usize, name: &'static str, area: Rect) {
        let w = c.choices_w(labels);
        let r = c.setting(card, i, ROW, label, sub, w).centered(w, BTN_H);
        let ids: Vec<Hit> = (0..labels.len()).map(|k| Hit::Choice(name, k)).collect();
        let hot = ids.iter().position(|h| self.hover == Some(*h));
        for (q, id) in c.choices(r, labels, cur, hot, &ids).into_iter().zip(ids) {
            self.put(q, id, area);
        }
    }

    pub fn paint_settings(&mut self, c: &mut Canvas, content: Rect) {
        let t = self.theme.clone();
        let x = content.x + PAGE_PAD;
        let w = (content.w - 2.0 * PAGE_PAD).min(820.0);
        let top = c.page_title(
            x,
            TITLE_H,
            w,
            tr("Settings"),
            if share::base().is_some() { tr("No capture leaves this PC unless you press Share.") } else { tr("No capture leaves this PC.") },
        );
        let area = rect(content.x, top, content.w, content.h - top);
        self.scroll = self.scroll.clamp(0.0, (self.content_h - area.h).max(0.0));
        let mut y = area.y - self.scroll;
        let s = self.set.clone();
        c.clip(area);

        y = c.group_title(x, y, w, tr("Shortcuts"));
        let card = c.rows_card(x, y, w, 1 + Key::ALL.len(), ROW);
        let sub = if self.print_ok {
            tr("Instead of the capture tool of Windows, which gets its key back when you turn this off.")
        } else {
            tr("Another app holds the key: close it, then turn this off and on again.")
        };
        self.switch(c, card, 0, (tr("Capture with Print Screen"), sub), s.print_screen, "print", area);
        let names = [
            (tr("Capture an area"), tr("The other choices are one click away on the frozen screen.")),
            (tr("Capture a window"), ""),
            (tr("Capture the whole screen"), ""),
            (tr("Same area again"), ""),
            (tr("Read text"), ""),
            (tr("Pick a colour"), ""),
            (tr("Record the screen"), tr("The same keys stop the recording.")),
        ];
        for (i, k) in Key::ALL.into_iter().enumerate() {
            let typing = self.typing_key == Some(i);
            let h = Hotkey::parse(s.key(k));
            let label = if typing { tr("Press the new keys…").to_string() } else { h.map_or(tr("None").to_string(), |h| h.label()) };
            let (name, sub) = names[i];
            let wrong = !self.key_ok[i] && !typing;
            let sub = if wrong { tr("Another app uses it: try other keys.") } else { sub };
            let b = Btn::new(&label).named(name);
            let bw = c.btn_w(&b);
            let more = if h.is_some() && !typing { 36.0 } else { 0.0 };
            let r = c.setting(card, i + 1, ROW, name, sub, bw + more);
            let q = rect(r.right() - bw, r.y + (r.h - BTN_H) / 2.0, bw, BTN_H);
            let hit = Hit::Key(i);
            c.btn(q, &b, self.st(&hit).on(typing), &hit);
            self.put(q, hit, area);
            if more > 0.0 {
                let q = rect(q.x - 34.0, q.y + 1.0, 30.0, 30.0);
                let hit = Hit::KeyClear(i);
                c.btn(q, &Btn::round(&plume_ui::icons::CLOSE, tr("Remove this shortcut")), self.st(&hit), &hit);
                self.put(q, hit, area);
            }
        }
        y = card.bottom() + 24.0;

        y = c.group_title(x, y, w, tr("Captures"));
        let card = c.rows_card(x, y, w, 8, ROW);
        let folder = s.save_dir().display().to_string();
        let b = Btn::new(tr("Change…"));
        let bw = c.btn_w(&b);
        let r = c.setting(card, 0, ROW, tr("Where they are saved"), &folder, bw).centered(bw, BTN_H);
        self.button_in(c, r, &b, Hit::ChooseFolder, area);
        self.picks(
            c,
            card,
            1,
            (tr("Format"), tr("PNG keeps every pixel, JPEG is lighter.")),
            &["PNG", "JPEG"],
            at(&FORMATS, &s.format.as_str(), 0),
            "format",
            area,
        );
        self.switch(c, card, 2, (tr("Copying also saves"), tr("In the folder above. Otherwise it is only in the history.")), s.auto_save, "auto_save", area);
        self.switch(c, card, 3, (tr("Saving also copies"), ""), s.auto_copy, "auto_copy", area);
        self.switch(c, card, 4, (tr("Say when a capture is saved"), tr("A small notice, for four seconds.")), s.notice, "notice", area);
        self.switch(c, card, 5, (tr("Small preview after a capture"), tr("To drag it out, pin it or draw on it again.")), s.preview, "preview", area);
        let secs: Vec<String> = PREVIEW_SECS.iter().map(|n| if *n == 0 { tr("Until closed").to_string() } else { format!("{n} s") }).collect();
        let refs: Vec<&str> = secs.iter().map(String::as_str).collect();
        self.picks(c, card, 6, (tr("The preview stays"), ""), &refs, at(&PREVIEW_SECS, &s.preview_secs, 1), "preview_secs", area);
        self.switch(c, card, 7, (tr("The pointer in the picture"), ""), s.pointer, "pointer", area);
        y = card.bottom() + 24.0;

        y = c.group_title(x, y, w, tr("Videos"));
        let card = c.rows_card(x, y, w, 5, ROW);
        let fps: Vec<String> = FPS.iter().map(u32::to_string).collect();
        let refs: Vec<&str> = fps.iter().map(String::as_str).collect();
        self.picks(c, card, 0, (tr("Images per second"), ""), &refs, at(&FPS, &s.fps, 1), "fps", area);
        let q = [tr("Low"), tr("Normal"), tr("High")];
        self.picks(c, card, 1, (tr("Quality"), tr("The higher it is, the larger the file.")), &q, at(&VIDEO, &s.video.as_str(), 1), "video", area);
        self.switch(c, card, 2, (tr("The pointer in the video"), ""), s.video_pointer, "video_pointer", area);
        self.switch(c, card, 3, (tr("Sound of the PC"), tr("What you hear while it records.")), s.sound, "sound", area);
        self.switch(c, card, 4, (tr("Microphone"), ""), s.mic, "mic", area);
        y = card.bottom() + 24.0;

        y = c.group_title(x, y, w, tr("History"));
        let card = c.rows_card(x, y, w, 1, ROW);
        let l = plume_ui::dates::lang(crate::i18n::french());
        let sizes: Vec<String> = LIMITS
            .iter()
            .map(|n| match n {
                0 => tr("No limit").to_string(),
                n if *n >= 1000 => plume_ui::lang::size(l, &format!("{} GB", n / 1000)),
                n => plume_ui::lang::size(l, &format!("{n} MB")),
            })
            .collect();
        let refs: Vec<&str> = sizes.iter().map(String::as_str).collect();
        let sub = tr("Beyond that the oldest go. Those you saved are never touched.");
        self.picks(c, card, 0, (tr("Captures you did not save"), sub), &refs, at(&LIMITS, &s.limit_mb, 1), "limit", area);
        y = card.bottom() + 24.0;

        if share::base().is_some() {
            y = c.group_title(x, y, w, tr("Sharing"));
            let card = c.rows_card(x, y, w, 1, ROW);
            let sub = tr("A file goes to Plume's server only when you press Share, and is erased after 7 days.");
            self.switch(c, card, 0, (tr("The Share button"), sub), s.share, "share", area);
            y = card.bottom() + 24.0;
        }

        y = c.group_title(x, y, w, tr("General"));
        let card = c.rows_card(x, y, w, 4, ROW);
        self.switch(c, card, 0, (tr("Start with Windows"), tr("In the background: it only waits for its shortcut.")), self.autostart, "autostart", area);
        self.picks(c, card, 1, (tr("Colours are copied as"), ""), &["HEX", "RGB", "HSL"], at(&COLORS, &s.color.as_str(), 0), "color", area);
        self.picks(c, card, 2, (tr("Theme"), ""), &[tr("System"), tr("Dark"), tr("Light")], at(&THEMES, &s.theme.as_str(), 0), "theme", area);
        let name = lang_choices()[lang_index(&s.lang)].1;
        let dw = c.drop_w(name);
        let r = c.setting(card, 3, ROW, tr("Language"), "", dw).centered(dw, BTN_H);
        c.drop(r, tr("Language"), name, self.st(&Hit::Lang).on(self.menu.is_some()), &Hit::Lang);
        self.put(r, Hit::Lang, area);
        y = card.bottom() + 16.0;
        c.text(&fill("Plume Snap {}", &[plume_update::VERSION.as_str()]), rect(x, y, w, 20.0), Font::Small, t.t3, Align::Left);
        y += 20.0 + 24.0;

        c.unclip();
        self.content_h = y + self.scroll - area.y;
        self.scrollbar(c, area);
    }

    fn button_in(&mut self, c: &mut Canvas, r: Rect, b: &Btn, hit: Hit, area: Rect) {
        c.btn(r, b, self.st(&hit), &hit);
        self.put(r, hit, area);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_language_is_offered() {
        let choices = lang_choices();
        assert_eq!(choices.len(), plume_ui::lang::ALL.len() + 1);
        for (i, (_, code, name)) in plume_ui::lang::ALL.iter().enumerate() {
            assert_eq!(choices[i + 1], (*code, *name));
            assert_eq!(lang_index(code), i + 1);
        }
        assert_eq!(lang_index("klingon"), 0);
    }
}
