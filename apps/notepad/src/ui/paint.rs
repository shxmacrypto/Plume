//! Drawing the main window.

use super::{App, DialogKind, FIND_H, Field, FindPart, Hit, STATUS_H, Status, TITLE_H, TOOL_H, Tool, draw, draw::ic};
use crate::{
    editor::Colors,
    i18n::{fill, tr},
};
use plume_ui::{
    Align, Btn, Canvas, Font, PaintCx, Rect, Role, St, Theme, Tone, icons,
    icons::Icon,
    parts::{self, MenuItem, Word},
    rect,
};

pub fn editor_colors(t: &Theme) -> Colors {
    let bg = if t.dark { t.bg2 } else { t.solid };
    Colors {
        bg,
        text: t.t1,
        gutter: bg,
        numbers: t.t3,
        numbers_cur: t.t2,
        line: t.hover.fade(0.55),
        sel: t.accent.fade(if t.dark { 0.38 } else { 0.26 }),
        caret: draw::accent_ink(t),
        wrong: t.red,
        found: t.orange.fade(0.22),
        found_cur: t.orange.fade(0.5),
        bar: t.t4.fade(0.7),
        bar_hot: t.t3,
    }
}

/// "1 234" with a thin space, "1,234" in English.
pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let sep = if crate::i18n::french() { '\u{202f}' } else { ',' };
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(ch);
    }
    out
}

/// What a tool of the bar does, as its tooltip says it, and its word on the bar.
fn tool_words(tool: Tool) -> (String, &'static str) {
    let with = |name: &'static str, keys: &str| (format!("{name} ({keys})"), name);
    match tool {
        Tool::New => with(tr("New tab"), "Ctrl+N"),
        Tool::Open => with(tr("Open"), "Ctrl+O"),
        Tool::Recent => (tr("Recent files").to_string(), tr("Recent files")),
        Tool::Save => with(tr("Save"), "Ctrl+S"),
        Tool::Undo => with(tr("Undo"), "Ctrl+Z"),
        Tool::Redo => with(tr("Redo"), "Ctrl+Y"),
        Tool::Find => with(tr("Find"), "Ctrl+F"),
        Tool::Replace => with(tr("Replace"), "Ctrl+H"),
        Tool::Lines => with(tr("Lines"), "Ctrl+Shift+L"),
        Tool::Wrap => with(tr("Word wrap"), "Alt+Z"),
        Tool::Pad => with(tr("New sticky pad"), crate::sys::hotkey_name()),
        Tool::More => (tr("More").to_string(), tr("More")),
        Tool::Settings => with(tr("Settings"), "Ctrl+,"),
    }
}

fn tool_icon(tool: Tool) -> &'static Icon {
    match tool {
        Tool::New => &ic::NEW,
        Tool::Open => &icons::FOLDER,
        Tool::Recent => &icons::CHEVRON_DOWN,
        Tool::Save => &ic::SAVE,
        Tool::Undo => &ic::UNDO,
        Tool::Redo => &ic::REDO,
        Tool::Find => &icons::SEARCH,
        Tool::Replace => &ic::REPLACE,
        Tool::Lines => &ic::LINES,
        Tool::Wrap => &ic::WRAP,
        Tool::Pad => &ic::PAD,
        Tool::More => &icons::MORE,
        Tool::Settings => &icons::GEAR,
    }
}

impl App {
    /// How a control is now, for the kit.
    pub fn st(&self, hit: &Hit) -> St {
        St::of(hit, self.hover.as_ref(), self.pressed.as_ref())
    }

    /// A button; nothing to click when it is off.
    pub fn btn(&mut self, c: &mut Canvas, r: Rect, b: &Btn, on: bool, off: bool, hit: Hit) {
        c.btn(r, b, self.st(&hit).on(on).off(off), &hit);
        if !off {
            self.hits.add(r, hit);
        }
    }

    pub fn paint_all(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let t = self.theme();
        c.skin(&t);
        self.hits.clear();
        self.field_rects.clear();
        c.clear(t.bg);
        let (w, h) = (cx.w, cx.h);
        if self.settings {
            self.paint_settings(c, rect(0.0, TITLE_H, w, h - TITLE_H));
        } else {
            let status = self.sh.borrow().set.status;
            let find_h = if self.find.open { FIND_H * if self.find.replace { 2.0 } else { 1.0 } - if self.find.replace { 4.0 } else { 0.0 } } else { 0.0 };
            let top = TITLE_H + TOOL_H + find_h;
            let bottom = if status { h - STATUS_H } else { h };
            let panel = self.results_h(bottom - top);
            let (list, bottom) = (rect(0.0, bottom - panel, w, panel), bottom - panel);
            let area = rect(0.0, top, w, bottom - top);
            // (the text is one thing for screen readers: Windows' own narrators read it from the caret)
            self.hits.add(area, Hit::Editor);
            let found = self.find.open;
            let cur = {
                let s = self.tab().ed.doc.sel;
                (!s.is_empty()).then(|| (s.start(), s.end()))
            };
            let colors = editor_colors(&t);
            let m = self.find.matcher.take();
            {
                let i = self.active.min(self.tabs.len() - 1);
                let spelling = self.sh.borrow().set.spell && super::is_prose(self.tabs[i].path.as_deref());
                let ed = &mut self.tabs[i].ed;
                (ed.spelling, ed.speller) = (spelling, self.speller.clone());
                ed.focused = cx.active && !self.field_focus && self.dialog.is_none() && self.menu.is_none() && !self.on_controls;
                let matcher = if found { m.as_ref().and_then(|r| r.as_ref().ok()) } else { None };
                ed.paint(c, area, &colors, matcher, cur);
            }
            self.find.matcher = m;
            if self.tab().ed.unchecked && !self.spell_armed {
                self.spell_armed = true;
                self.win.timer(super::SPELL, Some(if self.speller.is_some() { 60 } else { 400 }));
            }
            c.hline(0.0, top, w, t.sep);
            self.paint_tools(c, w);
            if self.find.open {
                self.paint_find(c, rect(0.0, TITLE_H + TOOL_H, w, find_h));
            }
            if panel > 0.0 {
                self.paint_results(c, list);
            }
            if status {
                self.paint_status(c, rect(0.0, h - STATUS_H, w, STATUS_H));
            }
        }
        self.paint_title(c, w, cx);
        self.paint_dialog(c, w, h);
        self.paint_menu(c, w, h);
        if let Some((text, _)) = self.toast.clone() {
            let r = c.toast(w, h, None, &text, &Hit::Toast);
            self.hits.add(r, Hit::Toast);
        }
    }

    fn paint_title(&mut self, c: &mut Canvas, w: f32, cx: &PaintCx) {
        let t = self.theme();
        let name = "Plume Notepad";
        let nw = c.text_width(name, Font::BodyBold).ceil();
        c.app_name(16.0, nw + 34.0, name, cx.active, draw::LOGO_KEY, || draw::drawable(draw::LOGO));
        // the tabs
        let x0 = 46.0 + nw + 18.0;
        let caps = w - 3.0 * parts::CAPTION_W;
        let avail = (caps - 48.0 - 40.0 - x0).max(120.0);
        let n = self.tabs.len();
        let tw = (avail / n as f32).clamp(110.0, 210.0);
        let fit = ((avail / tw).floor() as usize).max(1);
        let first = if self.active >= fit { self.active + 1 - fit } else { 0 };
        let mut x = x0;
        for i in first..n.min(first + fit) {
            let r = rect(x, 7.0, tw - 4.0, 30.0);
            let (hit, shut) = (Hit::Tab(i), Hit::TabClose(i));
            let active = i == self.active && !self.settings;
            let over = self.hover.as_ref().is_some_and(|h| *h == hit || *h == shut);
            let hot = c.ease(&hit, 0, (over && !active) as u8 as f32, 0.12);
            if active {
                c.fill_round(r, 9.0, t.fill);
                c.stroke_round(r, 9.0, t.ring, 1.0);
            } else {
                c.fill_round(r, 9.0, t.hover.fade(hot));
            }
            let tab = &self.tabs[i];
            let (label, dirty) = (tab.name(), tab.dirty());
            // (where the file is: two tabs can have the same name)
            let place = tab.path.as_ref().map(|p| p.display().to_string());
            let st = self.st(&hit).on(active);
            match &place {
                Some(p) => c.note_tip(r, Role::Tab, p, st, &hit),
                None => c.note(r, Role::Tab, &label, st, &hit),
            }
            self.hits.add(r, hit);
            let ink = if active { t.t1 } else { t.t2.mix(t.t1, hot) };
            c.secret(|c| c.text(&label, rect(r.x + 12.0, r.y, r.w - 40.0, r.h), if active { Font::BodyBold } else { Font::Body }, ink, Align::Left));
            let close = rect(r.right() - 27.0, r.y + 4.0, 22.0, 22.0);
            if dirty && !over {
                c.fill_round(close.centered(8.0, 8.0), 4.0, if active { draw::accent_ink(&t) } else { t.t3 });
            }
            if over || active {
                if !dirty || over {
                    let keys = format!("{} (Ctrl+W)", parts::word(Word::Close));
                    c.btn(close, &Btn::round(&icons::CLOSE, &keys), self.st(&shut), &shut);
                }
                self.hits.add(close, shut);
            }
            x += tw;
        }
        let words = tool_words(Tool::New).0;
        self.btn(c, rect(x + 2.0, 8.0, 28.0, 28.0), &Btn::round(&icons::PLUS, &words), false, false, Hit::NewTab);
        let ids = [Hit::Min, Hit::Max, Hit::Close];
        let hot = ids.iter().position(|h| self.hover.as_ref() == Some(h) || self.pressed.as_ref() == Some(h));
        for (r, id) in c.window_buttons(w, cx.maximized, cx.active, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
    }

    /// The width of a word of the bars (measured once: they are drawn at each letter typed).
    fn word_w(&mut self, c: &mut Canvas, word: &'static str) -> f32 {
        *self.widths.entry(word).or_insert_with(|| c.text_width(word, Font::BodyBold).ceil())
    }

    /// The tool bar. Each tool has its word while the window is wide enough; the last ones lose theirs first.
    fn paint_tools(&mut self, c: &mut Canvas, w: f32) {
        let t = self.theme();
        let (wrap, can_undo, can_redo) = {
            let s = self.sh.borrow();
            let d = &self.tab().ed.doc;
            (s.set.wrap, d.can_undo(), d.can_redo())
        };
        let groups: [&[Tool]; 4] = [
            &[Tool::New, Tool::Open, Tool::Recent, Tool::Save],
            &[Tool::Undo, Tool::Redo],
            &[Tool::Find, Tool::Replace, Tool::Lines],
            &[Tool::Wrap, Tool::Pad],
        ];
        const ROUND: f32 = 32.0;
        const GAP: f32 = 2.0;
        const SEP: f32 = 13.0;
        // which ones can have a word, the most useful first
        let order = [Tool::Open, Tool::Save, Tool::Find, Tool::New, Tool::Wrap, Tool::Replace, Tool::Lines, Tool::Pad];
        let right = w - 12.0 - 2.0 * ROUND - GAP;
        let mut room = right - 12.0 - 11.0 * (ROUND + GAP) - 3.0 * SEP + 12.0;
        let mut named = vec![];
        for tool in order {
            let more = self.word_w(c, tool_words(tool).1) + 44.0 - ROUND;
            if room < more {
                break;
            }
            room -= more;
            named.push(tool);
        }
        let y = TITLE_H + (TOOL_H - ROUND) / 2.0;
        let mut x = 10.0;
        for (gi, g) in groups.iter().enumerate() {
            if gi > 0 {
                c.vline(x + SEP / 2.0 - 1.0, y + 8.0, 16.0, t.sep);
                x += SEP;
            }
            for &tool in g.iter() {
                let on = match tool {
                    Tool::Wrap => wrap,
                    Tool::Find => self.find.open && !self.find.replace,
                    Tool::Replace => self.find.open && self.find.replace,
                    Tool::Recent | Tool::Lines => self.menu.as_ref().is_some_and(|m| m.of == Hit::Tool(tool)),
                    _ => false,
                };
                let off = match tool {
                    Tool::Undo => !can_undo,
                    Tool::Redo => !can_redo,
                    _ => false,
                };
                let (tip, word) = tool_words(tool);
                let hit = Hit::Tool(tool);
                if named.contains(&tool) {
                    let r = rect(x, y, self.word_w(c, word) + 44.0, ROUND);
                    self.btn(c, r, &Btn::new(word).icon(tool_icon(tool)).tone(Tone::Ghost), on, off, hit);
                    // (its keys)
                    c.tip(r, &tip, &("tip", tool));
                    x += r.w + GAP;
                } else {
                    let rw = if tool == Tool::Recent { 24.0 } else { ROUND };
                    self.btn(c, rect(x, y + (ROUND - rw) / 2.0, rw, rw), &Btn::round(tool_icon(tool), &tip), on, off, hit);
                    x += rw + GAP;
                }
            }
        }
        for (k, tool) in [Tool::More, Tool::Settings].into_iter().enumerate() {
            let on = self.menu.as_ref().is_some_and(|m| m.of == Hit::Tool(tool));
            self.btn(c, rect(right + k as f32 * (ROUND + GAP), y, ROUND, ROUND), &Btn::round(tool_icon(tool), &tool_words(tool).0), on, false, Hit::Tool(tool));
        }
    }

    /// A text field drawn by the app (the native one sits on it while typing).
    fn field(&mut self, c: &mut Canvas, f: Field, r: Rect, name: &str, value: &str, placeholder: &str) {
        let t = self.theme();
        let hit = Hit::Field(f);
        c.field(r, name, self.field == Some(f) && self.field_focus, self.st(&hit), &hit);
        if self.field_shown != Some(f) {
            let inner = rect(r.x + 13.0, r.y, r.w - 26.0, r.h);
            if value.is_empty() {
                c.text(placeholder, inner, Font::Body, t.t3, Align::Left);
            } else {
                c.text(value, inner, Font::Body, t.t1, Align::Left);
            }
        }
        self.field_rects.push((f, r));
        self.hits.add(r, hit);
    }

    fn paint_find(&mut self, c: &mut Canvas, r: Rect) {
        let t = self.theme();
        c.hline(0.0, r.y, r.w, t.sep);
        let fw = (r.w * 0.36).clamp(178.0, 340.0);
        const H: f32 = 32.0;
        let y = r.y + (FIND_H - H) / 2.0;
        let q = self.find.q.text.clone();
        let fr = rect(12.0, y, fw, H);
        self.field(c, Field::Find, fr, tr("Find"), &q, tr("Find"));
        // how many, or what is wrong with the expression, at the end of the field
        let mut wrong = false;
        let count = match &self.find.matcher {
            Some(Err(e)) => {
                wrong = true;
                e.clone()
            }
            Some(Ok(_)) if self.find.all => match self.count_all() {
                Some((0, ..)) => tr("No results").to_string(),
                Some((n, 0, more)) => format!("{}{}", thousands(n), if more { "+" } else { "" }),
                Some((n, i, more)) => fill(tr("{i} of {n}"), &[&thousands(i), &format!("{}{}", thousands(n), if more { "+" } else { "" })]),
                None => String::new(),
            },
            Some(Ok(_)) => match self.match_count() {
                Some((0, _)) => tr("No results").to_string(),
                Some((n, 0)) => thousands(n),
                Some((n, i)) => fill(tr("{i} of {n}"), &[&thousands(i), &thousands(n)]),
                None => String::new(),
            },
            None => String::new(),
        };
        if wrong {
            c.stroke_round(fr, 11.0, t.red, 1.6);
            c.tip(fr, &count, &"wrong");
        }
        let ink = if wrong {
            parts::readable(t.red, t.bg)
        } else if count == tr("No results") {
            parts::readable(t.orange, t.bg)
        } else {
            t.t2
        };
        self.count_w = if count.is_empty() { 0.0 } else { (c.text_width(&count, Font::Small).ceil() + 14.0).min(fw * 0.55) };
        c.text(&count, rect(fr.right() - self.count_w, y, self.count_w - 10.0, H), Font::Small, ink, Align::Right);
        let mut x = fr.right() + 8.0;
        let none = q.is_empty() || wrong;
        let tips = [format!("{} (Shift+F3)", tr("Previous result")), format!("{} (F3)", tr("Next result"))];
        for (icon, tip, part) in [(&ic::ARROW_UP, &tips[0], FindPart::Prev), (&ic::ARROW_DOWN, &tips[1], FindPart::Next)] {
            self.btn(c, rect(x, y, H, H), &Btn::round(icon, tip), false, none, Hit::Find(part));
            x += H + 2.0;
        }
        x += 8.0;
        // on the right: replacing, and closing
        let close = rect(r.w - 12.0 - H, y, H, H);
        let keys = format!("{} (Esc)", parts::word(Word::Close));
        let replace = self.find.replace;
        let mut rep = Btn::new(tr("Replace")).icon(&ic::REPLACE).tone(Tone::Ghost);
        let mut rw = c.text_width(rep.label, Font::BodyBold).ceil() + 44.0;
        // (a narrow window: a sign with its tooltip)
        if x + 4.0 * (H + 2.0) > close.x - 12.0 - rw {
            (rep, rw) = (Btn::round(&ic::REPLACE, tr("Replace")), H);
        }
        let rep_r = rect(close.x - 4.0 - rw, y, rw, H);
        // how to search: said in words where there is room, else by a sign with its tooltip
        let (case, word, re) = (self.find.q.case, self.find.q.word, self.find.q.regex);
        let all_tabs = self.find.all;
        let ways: [(&str, Option<&Icon>, &str, bool, FindPart); 4] = [
            (tr("Match case"), Some(&ic::CASE), "", case, FindPart::Case),
            (tr("Whole word"), Some(&ic::WORD), "", word, FindPart::Word),
            (tr("Regular expression"), None, ".*", re, FindPart::Regex),
            (tr("All tabs"), Some(&ic::TABS), "", all_tabs, FindPart::Tabs),
        ];
        let tabs_tip = format!("{} (Ctrl+Shift+F)", tr("Find in all open tabs"));
        let all: f32 = ways.iter().map(|k| c.text_width(k.0, Font::BodyBold).ceil() + 28.0).sum();
        let in_words = x + all < rep_r.x - 8.0;
        for (name, icon, sign, on, part) in ways {
            let hit = Hit::Find(part);
            if in_words {
                let ww = c.text_width(name, Font::BodyBold).ceil() + 26.0;
                let q = rect(x, y, ww, H);
                self.btn(c, q, &Btn::new(name).tone(Tone::Ghost), on, false, hit);
                if part == FindPart::Tabs {
                    c.tip(q, &tabs_tip, &("tip", part));
                }
                x += ww + 2.0;
            } else {
                let b = match icon {
                    Some(i) => Btn::round(i, if part == FindPart::Tabs { &tabs_tip } else { name }),
                    None => Btn::new(sign).tone(Tone::Ghost).named(name),
                };
                let q = rect(x, y, H, H);
                self.btn(c, q, &b, on, false, hit);
                if icon.is_none() {
                    c.tip(q, name, &("tip", part));
                }
                x += H + 2.0;
            }
        }
        self.btn(c, rep_r, &rep, replace, false, Hit::Find(FindPart::Mode));
        self.btn(c, close, &Btn::round(&icons::CLOSE, &keys), false, false, Hit::Find(FindPart::Close));
        if replace {
            let y = y + FIND_H - 4.0;
            let with = self.find.with.clone();
            self.field(c, Field::Replace, rect(12.0, y, fw, H), tr("Replace with"), &with, tr("Replace with"));
            let mut x = 12.0 + fw + 8.0;
            for (label, part) in [(tr("Replace"), FindPart::One), (tr("Replace all"), FindPart::All)] {
                let b = Btn::new(label);
                let bw = c.btn_w(&b);
                self.btn(c, rect(x, y, bw, H), &b, false, none, Hit::Find(part));
                x += bw + 8.0;
            }
        }
    }

    /// Something of the status bar that can be pressed; `opens`: a list. Returns its width.
    #[allow(clippy::too_many_arguments)]
    fn status_item(&mut self, c: &mut Canvas, x: f32, y: f32, label: &str, tip: &str, opens: bool, hit: Status) -> f32 {
        let t = self.theme();
        let hit = Hit::Status(hit);
        let w = c.text_width(label, Font::Small).ceil() + 20.0 + if opens { 16.0 } else { 0.0 };
        // (`x`: its left edge, or its right one when negative)
        let r = rect(if x < 0.0 { -x - w } else { x }, y + 4.0, w, STATUS_H - 8.0);
        let st = self.st(&hit).on(self.menu.as_ref().is_some_and(|m| m.of == hit));
        let k = c.ease(&hit, 0, (st.hot || st.on) as u8 as f32, 0.12);
        c.fill_round(r, r.h / 2.0, t.fill.fade(k));
        c.secret(|c| c.text(label, rect(r.x + 10.0, r.y, r.w - 20.0, r.h), Font::Small, t.t1.mix(t.t2, 1.0 - k), Align::Left));
        if opens {
            c.icon(&icons::CHEVRON_DOWN, rect(r.right() - 20.0, r.y + (r.h - 10.0) / 2.0, 10.0, 10.0), t.t3);
        }
        c.note(r, Role::Button, label, st, &hit);
        c.tip(r, tip, &("tip", &hit));
        self.hits.add(r, hit);
        w
    }

    fn paint_status(&mut self, c: &mut Canvas, r: Rect) {
        let t = self.theme();
        c.fill(r, t.bg);
        c.hline(0.0, r.y, r.w, t.sep);
        self.count_words(false);
        let (line, col, chars, sel, enc, eol, words) = {
            let tab = self.tab();
            let d = &tab.ed.doc;
            let car = d.sel.caret;
            let col = d.line(car.line)[..car.col].chars().count() + 1;
            let sel = if d.sel.is_empty() || d.chars() > 20_000_000 { 0 } else { d.selected().chars().count() };
            (car.line + 1, col, d.chars(), sel, tab.enc.label(), tab.eol.label(), tab.words.map(|w| w.1))
        };
        let pos = fill(tr("Ln {l}, Col {c}"), &[&thousands(line), &thousands(col)]);
        let x = 8.0 + self.status_item(c, 8.0, r.y, &pos, &format!("{} (Ctrl+G)", tr("Go to line")), false, Status::Pos) + 6.0;
        let zoom = format!("{} %", (self.sh.borrow().set.zoom * 100.0).round());
        let mut edge = r.w - 8.0;
        edge -= self.status_item(c, -edge, r.y, &enc, tr("Encoding"), true, Status::Enc) + 2.0;
        edge -= self.status_item(c, -edge, r.y, eol, tr("Line endings"), true, Status::Eol) + 2.0;
        edge -= self.status_item(c, -edge, r.y, &zoom, &format!("{} (Ctrl+0)", tr("Reset zoom")), false, Status::Zoom) + 2.0;
        let mut count = if sel > 0 {
            fill(tr("{n} characters ({s} selected)"), &[&thousands(chars), &thousands(sel)])
        } else {
            fill(tr("{n} characters"), &[&thousands(chars)])
        };
        if let Some(n) = words {
            let n = if n == 1 { tr("1 word").to_string() } else { fill(tr("{n} words"), &[&thousands(n)]) };
            count = format!("{n}   \u{b7}   {count}");
        }
        c.text(&count, rect(x, r.y, (edge - x - 8.0).max(0.0), r.h), Font::Small, t.t2, Align::Left);
    }

    fn paint_dialog(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let t = self.theme();
        let Some(d) = &self.dialog else { return };
        let (title, text, buttons, goto) = (d.title.clone(), d.text.clone(), d.buttons.clone(), d.kind == DialogKind::Goto);
        self.hits.add(rect(0.0, 0.0, w, h), Hit::Scrim);
        // as wide as its buttons need (long words in some languages)
        let btns: Vec<Btn> = buttons.iter().map(|(l, k)| Btn::new(l).tone([Tone::Plain, Tone::Accent, Tone::Danger][*k as usize % 3])).collect();
        let widths: Vec<f32> = btns.iter().map(|b| c.btn_w(b).max(84.0)).collect();
        let row = widths.iter().sum::<f32>() + 10.0 * (widths.len() - 1) as f32 + 48.0;
        let dw = row.max(440.0).min(w - 32.0);
        let inner = dw - 48.0;
        let text_h = c.text_height(&text, inner, Font::Body);
        let dh = 28.0 + 28.0 + 12.0 + text_h + if goto { 12.0 + parts::FIELD_H } else { 0.0 } + 26.0 + parts::BTN_H + 24.0;
        let r = c.sheet(w, h, dw, dh, &"dialog");
        c.text(&title, rect(r.x + 24.0, r.y + 28.0, inner, 28.0), Font::Large, t.t1, Align::Left);
        c.text_block(&text, rect(r.x + 24.0, r.y + 68.0, inner, text_h), Font::Body, t.t2);
        if goto {
            let gt = self.goto_text.clone();
            self.field(c, Field::Goto, rect(r.x + 24.0, r.y + 68.0 + text_h + 12.0, inner, parts::FIELD_H), &title, &gt, "");
        }
        let k = (inner / (row - 48.0)).min(1.0);
        let mut x = r.right() - 24.0 - (row - 48.0) * k;
        let by = r.bottom() - 24.0 - parts::BTN_H;
        for (i, (b, bw)) in btns.iter().zip(widths).enumerate() {
            self.btn(c, rect(x, by, bw * k, parts::BTN_H), b, false, false, Hit::Dialog(i));
            x += (bw + 10.0) * k;
        }
    }

    /// The open menu, over everything; a click beside it closes it.
    fn paint_menu(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(m) = &self.menu else { return };
        let items: Vec<MenuItem> = m
            .items
            .iter()
            .map(|i| {
                let (label, keys) = i.label.split_once('\t').unwrap_or((&i.label, ""));
                MenuItem { keys, ticked: i.checked, off: i.disabled, ..MenuItem::new(label) }
            })
            .collect();
        let ids: Vec<Hit> = (0..items.len()).map(Hit::Menu).collect();
        let rects = c.menu(m.at, (w, h), &items, m.sel, &ids);
        self.hits.add(rect(0.0, 0.0, w, h), Hit::MenuShut);
        for (r, id) in rects.into_iter().zip(ids).filter(|(r, _)| !r.is_empty()) {
            self.hits.add(r, id);
        }
    }
}
