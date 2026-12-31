//! The main page, read from left to right: the files; what one wants of them (the presets that fit them, the choices of
//! the one picked), where the results go, Convert. And the frame: title bar, lists, messages.

use super::{App, Hit, Item, Menu, PANEL_W, ROW_H, State, Tools, View, draw::ic};
use crate::{
    ffmpeg,
    i18n::{fill, tr},
    naming::size_text,
    opts::{Media, Preset, clock, media},
};
use plume_ui::{
    Align, Btn, Canvas, Color, EditStyle, Font, PaintCx, Rect, St,
    icons::{self, Icon},
    parts::{self, BTN_H, BTN_SMALL_H, FIELD_H, MenuItem, PAGE_PAD, TITLE_H, Tone},
    rect,
};

/// The margin inside the panel.
const PAD: f32 = 20.0;

pub fn preset_icon(p: Preset) -> &'static Icon {
    match p {
        Preset::Phone => &ic::PHONE,
        Preset::Discord => &ic::CHAT,
        Preset::Smaller => &ic::SHRINK,
        Preset::Audio => &ic::NOTE,
        Preset::Gif => &ic::GIF,
        Preset::Images => &ic::IMAGE,
        Preset::Frames => &ic::FRAMES,
        Preset::Trim => &ic::SCISSORS,
        Preset::Mute => &ic::MUTE,
        Preset::Rotate => &ic::ROTATE,
        Preset::Custom => &ic::SLIDERS,
    }
}

fn kind_of(p: &std::path::Path) -> &'static Icon {
    match media(p) {
        Media::Picture => &ic::IMAGE,
        Media::Sound => &ic::NOTE,
        Media::Video => &ic::VIDEO,
        Media::Other if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("gif")) => &ic::GIF,
        Media::Other => &ic::VIDEO,
    }
}

/// How much lighter (or heavier) a result is: "−81 %".
fn change(before: u64, after: u64) -> Option<(String, bool)> {
    if before == 0 || after == 0 {
        return None;
    }
    let pct = ((after as f64 / before as f64 - 1.0) * 100.0).round();
    if pct <= -1.0 {
        Some((format!("−{} %", -pct), true))
    } else if pct >= 1.0 {
        Some((format!("+{pct} %"), false))
    } else {
        None
    }
}

impl App {
    /// How a control is now, for the kit.
    pub fn st(&self, hit: &Hit) -> St {
        St::of(hit, self.hover.as_ref(), self.pressed.as_ref())
    }

    /// A button at `r`; nothing to click when it is `off`.
    pub fn button(&mut self, c: &mut Canvas, r: Rect, b: &Btn, off: bool, hit: Hit) {
        c.btn(r, b, self.st(&hit).off(off), &hit);
        if !off {
            self.hits.add(r, hit);
        }
    }

    /// Few choices side by side in `r`; returns nothing: the clicks are `Chip(key, i)`.
    pub fn chips(&mut self, c: &mut Canvas, r: Rect, key: &'static str) {
        let (labels, cur) = self.chips_of(key);
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        let ids: Vec<Hit> = (0..labels.len()).map(|i| Hit::Chip(key, i)).collect();
        let hot = ids.iter().position(|h| self.hover.as_ref() == Some(h));
        for (q, id) in c.choices(r, &labels, cur, hot, &ids).into_iter().zip(ids) {
            self.hits.add(q, id);
        }
    }

    /// The choices of `key` in a drop-down, against the right edge of `r`.
    pub fn drop_down(&mut self, c: &mut Canvas, r: Rect, name: &str, key: &'static str, hit: Hit) {
        let (labels, cur) = self.chips_of(key);
        let label = labels.get(cur).cloned().unwrap_or_default();
        let w = c.drop_w(&label).max(104.0).min(r.w);
        let q = rect(r.right() - w, r.y + (r.h - BTN_H) / 2.0, w, BTN_H);
        let open = self.menu.is_some_and(|m| m.key == key);
        c.drop(q, name, &label, self.st(&hit).on(open), &hit);
        self.hits.add(q, hit);
    }

    /// An option of the preset: its name over its choices when they fit side by side, else its name and a drop-down on
    /// one line. Returns the y below it.
    fn option(&mut self, c: &mut Canvas, at: (f32, f32, f32), label: &str, key: &'static str) -> f32 {
        let (x, y, w) = at;
        let t = self.pal.skin.clone();
        let (labels, _) = self.chips_of(key);
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        // (an advanced setting is always on one line: nine of them have to be read at a glance)
        if self.set.preset == Preset::Custom || c.choices_w(&refs) > w * 1.1 {
            c.text(label, rect(x, y, w * 0.55, FIELD_H), Font::Body, t.t1, Align::Left);
            self.drop_down(c, rect(x + w * 0.4, y, w * 0.6, FIELD_H), label, key, Hit::Drop(key));
            return y + FIELD_H + 8.0;
        }
        c.text(label, rect(x, y, w, 18.0), Font::SmallBold, t.t2, Align::Left);
        self.chips(c, rect(x, y + 23.0, w, BTN_H), key);
        y + 23.0 + BTN_H + 14.0
    }

    pub fn paint_all(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let t = self.pal.skin.clone();
        c.skin(&t);
        self.hits.clear();
        for key in std::mem::take(&mut self.stale) {
            c.forget_image(key);
        }
        self.keep_preview();
        c.clear(t.bg);
        let (w, h) = (cx.w, cx.h);
        let mut fields = Vec::new();
        match self.view {
            View::Main => {
                self.panel_x = Some(w - PANEL_W);
                self.paint_files(c, rect(0.0, TITLE_H, w - PANEL_W, h - TITLE_H));
                self.paint_panel(c, rect(w - PANEL_W, 0.0, PANEL_W, h), &mut fields);
            }
            View::Settings => {
                self.panel_x = None;
                self.paint_settings(c, rect(0.0, TITLE_H, w, h - TITLE_H));
            }
        }
        self.paint_top(c, cx);
        self.paint_menu(c, w, h);
        if self.ask {
            self.paint_ask(c, w, h);
        }
        if let Some((text, _)) = self.toast.clone() {
            let r = c.toast(w, h, None, &text, &Hit::Toast);
            self.hits.add(r, Hit::Toast);
        }
        self.place_edit(&fields);
    }

    /// Closing while files are converted: go on, or stop.
    fn paint_ask(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let t = self.pal.skin.clone();
        let r = c.sheet(w, h, 480.0, 176.0, &"ask");
        self.hits.add(rect(0.0, 0.0, w, h), Hit::AskBack);
        self.hits.add(r, Hit::AskCard);
        let r = r.inset(24.0);
        c.text(tr("Files are still being converted"), rect(r.x, r.y - 2.0, r.w, 26.0), Font::Large, t.t1, Align::Left);
        c.text_block(tr("Closing now stops it: what is not finished is not made."), rect(r.x, r.y + 36.0, r.w, 44.0), Font::Body, t.t2);
        let mut x = r.right();
        for (b, hit) in [(Btn::new(tr("Keep converting")).primary(), Hit::Ask(false)), (Btn::new(tr("Stop and close")).tone(Tone::Danger), Hit::Ask(true))] {
            let bw = c.btn_w(&b);
            x -= bw;
            self.button(c, rect(x, r.bottom() - BTN_H, bw, BTN_H), &b, false, hit);
            x -= 8.0;
        }
    }

    fn paint_top(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let wic = self.wic.clone();
        c.app_name(18.0, 200.0, "Plume Convert", cx.active, 7, || crate::image::decode_bytes(&wic, crate::LOGO, 64));
        let r = rect(cx.w - 3.0 * parts::CAPTION_W - 40.0, 6.0, BTN_H, BTN_H);
        if self.view == View::Main {
            self.button(c, r, &Btn::round(&icons::GEAR, tr("Settings")), false, Hit::Gear);
        }
        let ids = [Hit::Min, Hit::Max, Hit::Close];
        let hot = ids.iter().position(|h| self.hover.as_ref() == Some(h) || self.pressed.as_ref() == Some(h));
        for (r, id) in c.window_buttons(cx.w, cx.maximized, cx.active, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
    }

    /// What was registered since `from` and is scrolled out of `area` cannot be clicked.
    pub fn clip_hits(&mut self, from: usize, area: Rect) {
        let all: Vec<(Rect, Hit)> = self.hits.iter().cloned().collect();
        self.hits.clear();
        for (i, (r, id)) in all.into_iter().enumerate() {
            let r = if i < from { r } else { r.intersect(&area) };
            if !r.is_empty() {
                self.hits.add(r, id);
            }
        }
    }

    pub fn hits_len(&self) -> usize {
        self.hits.iter().len()
    }

    /// The scroll bar of the files or the settings (`panel` false) or of the panel.
    pub fn scrollbar(&mut self, c: &mut Canvas, area: Rect, panel: bool) {
        let (over, top) = if panel { (self.left_h, self.left_scroll) } else { (self.queue_h, self.queue_scroll) };
        let hit = Hit::Scroll(panel);
        let mut st = self.st(&hit);
        st.down |= self.drag.is_some_and(|d| d.0 == panel);
        if let Some(r) = c.scroll_bar(area, area.h + over, top, st, &hit) {
            self.hits.add(r, hit);
        }
    }

    // ───────────────────────── left: the files ─────────────────────────

    fn paint_files(&mut self, c: &mut Canvas, r: Rect) {
        let t = self.pal.skin.clone();
        let (x, w) = (r.x + PAGE_PAD, r.w - 2.0 * PAGE_PAD);
        if self.items.is_empty() {
            (self.queue_scroll, self.queue_h, self.queue_view) = (0.0, 0.0, r.h);
            self.paint_drop(c, rect(x, r.y + 8.0, w, r.h - 8.0 - PAGE_PAD));
            return;
        }
        // the title, the files in one line, the two buttons
        let mut right = x + w;
        let add = Btn::new(tr("Add files")).icon(&icons::PLUS);
        let bw = c.btn_w(&add);
        right -= bw;
        self.button(c, rect(right, r.y + 2.0, bw, BTN_H), &add, false, Hit::AddFiles);
        if self.items.iter().any(|i| matches!(i.state, State::Done | State::Failed(_) | State::Cancelled)) {
            let clear = Btn::new(tr("Clear finished")).tone(Tone::Ghost);
            let bw = c.btn_w(&clear);
            right -= bw + 6.0;
            self.button(c, rect(right, r.y + 2.0, bw, BTN_H), &clear, false, Hit::ClearDone);
        }
        let y = c.page_title(x, r.y, right - x - 12.0, tr("Files"), "") - 16.0;
        let over = !self.busy() && !self.items.iter().any(|i| i.state == State::Ready) && self.items.iter().any(|i| i.state == State::Done);
        let line = self.summary();
        let mut lx = x;
        if over {
            // everything is converted: said with a sign, not only with words
            c.fill_round(rect(x, y + 2.0, 18.0, 18.0), 9.0, t.green);
            c.icon_stroke(&icons::CHECK, rect(x + 4.0, y + 6.0, 10.0, 10.0), parts::ink_on(t.green), 2.6);
            lx += 26.0;
        }
        c.text(&line, rect(lx, y, w - (lx - x), 22.0), if over { Font::BodyBold } else { Font::Body }, if over { t.t1 } else { t.t2 }, Align::Left);
        // the list, then the place where more files are dropped
        let area = rect(r.x, y + 34.0, r.w, r.bottom() - y - 34.0);
        let n = self.items.len();
        let total = n as f32 * ROW_H + 12.0 + 12.0 + 52.0 + PAGE_PAD;
        self.queue_h = total - area.h;
        self.queue_view = area.h;
        self.queue_scroll = self.queue_scroll.clamp(0.0, self.queue_h.max(0.0));
        let from = self.hits_len();
        c.clip(area);
        let top = area.y - self.queue_scroll;
        let card = rect(x, top, w, n as f32 * ROW_H + 12.0);
        c.card(card);
        let items = self.items.clone();
        for (i, it) in items.iter().enumerate() {
            let row = rect(x + 6.0, top + 6.0 + i as f32 * ROW_H, w - 12.0, ROW_H);
            if row.bottom() < area.y - ROW_H || row.y > area.bottom() + ROW_H {
                continue;
            }
            self.paint_item(c, row, it);
        }
        let more = rect(x, card.bottom() + 12.0, w, 52.0);
        let hot = c.ease(&"more", 0, (self.hover == Some(Hit::DropZone)) as u8 as f32, 0.13);
        dashes(c, more, t.t4.mix(t.accent, hot), t.fill.fade(0.25 + 0.5 * hot));
        let words = format!("{} {}", tr("Drop more files here"), tr("or click to choose them"));
        c.text(&words, more.inset_xy(16.0, 0.0), Font::Body, t.t2, Align::Center);
        c.note(more, plume_ui::Role::Button, &words, self.st(&Hit::DropZone), &Hit::DropZone);
        self.hits.add(more, Hit::DropZone);
        c.unclip();
        self.clip_hits(from, area);
        self.scrollbar(c, area, false);
    }

    /// No file yet: the whole page is where they are dropped.
    fn paint_drop(&mut self, c: &mut Canvas, r: Rect) {
        let t = self.pal.skin.clone();
        let hot = c.ease(&"drop", 0, (self.hover == Some(Hit::DropZone)) as u8 as f32, 0.13);
        dashes(c, r, t.t4.mix(t.accent, hot), t.fill.fade(0.3 + 0.4 * hot));
        self.hits.add(r, Hit::DropZone);
        let y = c.empty(rect(r.x, r.y, r.w, r.h), &ic::DROP, tr("Drop files here"), tr("Videos, sounds and pictures. Nothing leaves this PC."));
        let add = Btn::new(tr("Add files")).icon(&icons::PLUS).primary();
        let bw = c.btn_w(&add);
        self.button(c, rect(r.x + (r.w - bw) / 2.0, y, bw, BTN_H), &add, false, Hit::AddFiles);
        c.text(tr("or paste copied files with Ctrl+V"), rect(r.x + 16.0, y + BTN_H + 10.0, r.w - 32.0, 18.0), Font::Small, t.t3, Align::Center);
    }

    /// What is said of a file under its name.
    fn state_line(&self, it: &Item) -> (String, Color) {
        let t = &self.pal.skin;
        let ink = |c: Color| parts::readable(c, if t.dark { Color::hex(0x242426) } else { Color::hex(0xffffff) });
        let asked = it.spec.as_ref().map(|s| tr(s.preset.name())).unwrap_or_default();
        match &it.state {
            State::Ready => match self.misfit(it) {
                Some(why) => (format!("{} · {why}", size_text(it.size)), ink(t.orange)),
                // (where it is, in the folder dropped)
                None if it.sub.components().count() > 1 => (format!("{} · {}", it.sub.display(), size_text(it.size)), t.t3),
                None => (size_text(it.size), t.t3),
            },
            State::Waiting if matches!(self.tools, Tools::Installing(_)) && super::waits_for_ffmpeg(it) => {
                (format!("{} · {asked}", tr("Waiting for FFmpeg")), t.t3)
            }
            State::Waiting => (format!("{} · {asked}", tr("Waiting")), t.t3),
            State::Running => {
                let mut s = format!("{} %", (it.frac * 100.0).floor() as u32);
                if let Some(left) = it.started.and_then(|t| ffmpeg::time_left(t.elapsed().as_secs_f64(), it.frac)) {
                    s.push_str(" · ");
                    s.push_str(&fill(tr("{t} left"), &[&clock(left.ceil(), false)]));
                }
                let more = if it.note.is_empty() { asked } else { tr_dyn(&it.note) };
                (format!("{s} · {more}"), t.t2)
            }
            State::Done if it.out.as_ref().is_some_and(|o| o.is_dir()) => {
                let n = it.out.as_ref().map(|o| crate::queue::count_files(o)).unwrap_or(0);
                (format!("{} · {}", fill(tr("{n} pictures"), &[&n.to_string()]), size_text(it.out_size)), t.t2)
            }
            State::Done => (format!("{} → {} · {asked}", size_text(it.size), size_text(it.out_size)), t.t2),
            State::Failed(e) => (crate::i18n::colon(tr("Failed"), tr_dyn(e)), ink(t.red)),
            State::Cancelled => (tr("Cancelled").to_string(), t.t3),
        }
    }

    fn paint_item(&mut self, c: &mut Canvas, row: Rect, it: &Item) {
        let t = self.pal.skin.clone();
        let source = || it.src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        // done: the name of what was made, which is what one looks for
        let name = match (&it.out, &it.spec) {
            (Some(o), _) if it.state == State::Done => o.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            (_, Some(s)) if !s.extra.is_empty() => fill(tr("Slideshow of {n} photos"), &[&(s.extra.len() + 1).to_string()]),
            _ => source(),
        };
        // the sign: what the file is, then how it ended
        let badge = rect(row.x + 12.0, row.y + 13.0, 38.0, 38.0);
        let (icon, ink) = match it.state {
            State::Done => (&icons::CHECK, t.green),
            State::Failed(_) => (&icons::CLOSE, t.red),
            State::Running => (kind_of(&it.src), t.accent),
            _ => (kind_of(&it.src), t.t2),
        };
        c.fill_round(badge, 19.0, if ink == t.t2 { t.fill } else { ink.fade(0.16) });
        let s = if matches!(it.state, State::Failed(_)) { 12.0 } else { 18.0 };
        c.icon(icon, badge.centered(s, s), ink);
        // buttons, from the right
        let mut bx = row.right() - 8.0;
        let by = row.y + (row.h - BTN_H) / 2.0;
        let mut round = |app: &mut App, c: &mut Canvas, icon: &Icon, name: &str, hit: Hit| {
            bx -= BTN_H;
            app.button(c, rect(bx, by, BTN_H, BTN_H), &Btn::round(icon, name), false, hit);
            bx -= 2.0;
        };
        match it.state {
            State::Running | State::Waiting => round(self, c, &icons::CLOSE, tr("Cancel"), Hit::ItemCancel(it.id)),
            State::Done => {
                round(self, c, &icons::CLOSE, tr("Remove from the list"), Hit::ItemRemove(it.id));
                round(self, c, &icons::FOLDER, tr("Show in folder"), Hit::ItemOpen(it.id));
            }
            State::Failed(_) | State::Cancelled => {
                round(self, c, &icons::CLOSE, tr("Remove from the list"), Hit::ItemRemove(it.id));
                if it.spec.is_some() {
                    round(self, c, &icons::RELOAD, tr("Try again"), Hit::ItemRetry(it.id));
                }
            }
            State::Ready => round(self, c, &icons::CLOSE, tr("Remove from the list"), Hit::ItemRemove(it.id)),
        }
        if it.state == State::Done {
            let open = Btn::new(tr("Open"));
            let bw = c.btn_w(&open);
            bx -= bw + 4.0;
            self.button(c, rect(bx, row.y + (row.h - BTN_SMALL_H) / 2.0, bw, BTN_SMALL_H), &open, false, Hit::ItemPlay(it.id));
            // what was gained, in sight
            if let Some((words, lighter)) = change(it.size, it.out_size).filter(|_| it.out.as_ref().is_some_and(|o| !o.is_dir())) {
                let bw = c.text_width(&words, Font::SmallBold).ceil() + 16.0;
                bx -= bw + 12.0;
                c.badge(bx, row.y + row.h / 2.0, &words, if lighter { t.green } else { t.t2 });
            }
        }
        let tx = badge.right() + 14.0;
        let tw = bx - tx - 12.0;
        let running = it.state == State::Running;
        let ty = row.y + if running { 9.0 } else { 13.0 };
        c.text(&name, rect(tx, ty, tw, 20.0), Font::BodyBold, t.t1, Align::Left);
        let (line, color) = self.state_line(it);
        c.text(&line, rect(tx, ty + 19.0, tw, 18.0), Font::Small, color, Align::Left);
        if running {
            c.progress(rect(tx, ty + 41.0, tw, 4.0), it.frac as f32, &("item", it.id));
        }
    }

    // ───────────────────────── right: what, where, Convert ─────────────────────────

    fn paint_panel(&mut self, c: &mut Canvas, r: Rect, fields: &mut Vec<(&'static str, Rect)>) {
        let t = self.pal.skin.clone();
        c.fill(r, t.bg2);
        c.vline(r.x, 0.0, r.h, t.sep);
        let (x, w) = (r.x + PAD, r.w - 2.0 * PAD);
        let installing = matches!(self.tools, Tools::Installing(_));
        let foot_h = 122.0 + if installing { 34.0 } else { 0.0 };
        let area = rect(r.x, TITLE_H, r.w, r.h - TITLE_H - foot_h);
        let from = self.hits_len();
        c.clip(area);
        let top = area.y - self.left_scroll;
        let mut y = c.group_title(x, top + 6.0, w, tr("What do you want?")) + 2.0;
        // the presets, two by two
        let presets = self.presets();
        let (gap, th) = (8.0, 42.0);
        let tw = (w - gap) / 2.0;
        for (i, preset) in presets.iter().enumerate() {
            let q = rect(x + (i % 2) as f32 * (tw + gap), y + (i / 2) as f32 * (th + gap), tw, th);
            let on = self.set.preset == *preset;
            let hit = Hit::Preset(*preset);
            let name = tr(preset.name());
            c.card_pick(q, name, self.st(&hit).on(on), &hit);
            c.icon(preset_icon(*preset), rect(q.x + 13.0, q.y + 13.0, 16.0, 16.0), if on { parts::readable(t.accent, t.bg2) } else { t.t2 });
            c.text(name, rect(q.x + 38.0, q.y, q.w - 44.0, q.h), if on { Font::BodyBold } else { Font::Body }, t.t1, Align::Left);
            self.hits.add(q, hit);
        }
        y += presets.len().div_ceil(2) as f32 * (th + gap) + 14.0;
        y = self.paint_options(c, x, y, w, fields) + 8.0;
        c.unclip();
        self.left_view = area.h;
        self.left_h = (y - top) - area.h;
        self.left_scroll = self.left_scroll.clamp(0.0, self.left_h.max(0.0));
        self.clip_hits(from, area);
        self.scrollbar(c, area, true);
        self.paint_foot(c, rect(x, area.bottom(), w, foot_h));
    }

    /// The choices of the chosen preset.
    fn paint_options(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, fields: &mut Vec<(&'static str, Rect)>) -> f32 {
        let t = self.pal.skin.clone();
        let preset = self.set.preset;
        let mut y = y;
        c.text(tr(preset.name()), rect(x, y, w, 22.0), Font::Title, t.t1, Align::Left);
        y += 24.0;
        let line = |c: &mut Canvas, y: &mut f32, s: &str| {
            let h = c.text_height(s, w, Font::Small);
            c.text_block(s, rect(x, *y, w, h), Font::Small, t.t2);
            *y += h + 14.0;
        };
        // one sentence: the one that says more when there is one
        let words = match preset {
            Preset::Phone => tr("MP4 with H.264 and AAC, at most 1080p: plays on every phone, TV and browser."),
            Preset::Discord => tr("Two passes find the quality that fills the size without going over."),
            Preset::Smaller => tr("H.264 at a lower quality and at most 1080p. Often a third of the size."),
            Preset::Mute => tr("Same picture, copied as it is, without the sound. Takes a second."),
            Preset::Frames => tr("The pictures go in a new folder next to the video."),
            _ => tr(preset.sub()),
        };
        line(c, &mut y, words);
        // GIF: only what concerns the files there are
        let (mut films, mut photos) = (true, true);
        if !self.items.is_empty() {
            films = self.items.iter().any(|i| media(&i.src) != Media::Picture);
            photos = self.items.iter().any(|i| media(&i.src) == Media::Picture);
        }
        match preset {
            Preset::Phone | Preset::Smaller | Preset::Mute => {}
            Preset::Discord => y = self.option(c, (x, y, w), tr("Stay under"), "discord"),
            Preset::Audio => y = self.option(c, (x, y, w), tr("Format"), "audio_fmt"),
            Preset::Gif => {
                y = self.option(c, (x, y, w), tr("Longest side"), "gif_width");
                let head = |c: &mut Canvas, y: &mut f32, s: &str| {
                    if films && photos {
                        c.text(s, rect(x, *y + 2.0, w, 20.0), Font::BodyBold, t.t1, Align::Left);
                        *y += 28.0;
                    }
                };
                if films {
                    head(c, &mut y, tr("From a video"));
                    y = self.option(c, (x, y, w), tr("Frames per second"), "gif_fps");
                    line(c, &mut y, tr("Trim the video first: GIFs grow fast."));
                }
                if photos {
                    head(c, &mut y, tr("From photos"));
                    y = self.option(c, (x, y, w), tr("Each photo stays"), "gif_secs");
                    y = self.option(c, (x, y, w), tr("Several photos"), "gif_together");
                    y = self.option(c, (x, y, w), tr("Plays"), "gif_loop");
                    line(c, &mut y, tr("One photo makes a still GIF. Several play one after the other, in name order."));
                }
            }
            Preset::Images => {
                y = self.option(c, (x, y, w), tr("Format"), "img_fmt");
                if matches!(self.set.opts.img_fmt.as_str(), "jpeg" | "webp") {
                    y = self.option(c, (x, y, w), tr("Quality"), "img_quality");
                }
                y = self.option(c, (x, y, w), tr("Longest side"), "img_max");
            }
            Preset::Frames => {
                y = self.option(c, (x, y, w), tr("Take"), "frames_every");
                y = self.option(c, (x, y, w), tr("As"), "frames_fmt");
            }
            Preset::Trim => {
                y = self.paint_preview(c, x, y, w);
                let half = (w - 10.0) / 2.0;
                let (a, b) = self.trim_text.clone();
                for (fx, label, key, text, empty) in [(x, tr("Start"), "trim_start", a, "0:00"), (x + half + 10.0, tr("End"), "trim_end", b, tr("The end"))] {
                    c.text(label, rect(fx, y, half, 18.0), Font::SmallBold, t.t2, Align::Left);
                    self.field(c, rect(fx, y + 23.0, half, FIELD_H), (key, label), &text, empty, fields);
                }
                y += 23.0 + FIELD_H + 10.0;
                let o = &self.set.opts;
                let span = if let Some(why) = super::trim_wrong(&self.trim_text) {
                    tr(why).to_string()
                } else if o.trim_end > o.trim_start {
                    fill(tr("Keeps {t}"), &[&clock(o.trim_end - o.trim_start, true)])
                } else {
                    tr("Keeps everything after the start").to_string()
                };
                line(c, &mut y, &span);
                y = self.option(c, (x, y, w), tr("Cut"), "trim_mode");
            }
            Preset::Rotate => y = self.option(c, (x, y, w), tr("Turn"), "rotate"),
            Preset::Custom => {
                y = self.option(c, (x, y, w), tr("Container"), "container");
                y = self.option(c, (x, y, w), tr("Video codec"), "vcodec");
                y = self.option(c, (x, y, w), tr("Audio codec"), "acodec");
                y = self.option(c, (x, y, w), tr("Resolution"), "height");
                y = self.option(c, (x, y, w), tr("Frame rate"), "fps");
                y = self.option(c, (x, y, w), tr("Video size by"), "rate_mode");
                if self.set.opts.vbitrate > 0 {
                    y = self.option(c, (x, y, w), tr("Video bitrate"), "vbitrate");
                } else {
                    y = self.option(c, (x, y, w), tr("Quality"), "crf");
                }
                y = self.option(c, (x, y, w), tr("Audio bitrate"), "abitrate");
                y = self.option(c, (x, y, w), tr("Sample rate"), "sample_rate");
                // hardware encoding, also in the settings
                let label = tr("Graphics card encoding");
                c.text(label, rect(x, y, w - 60.0, 20.0), Font::Body, t.t1, Align::Left);
                let sub = match &self.hw_label {
                    Some(l) if !l.is_empty() => l.clone(),
                    Some(_) => tr("None found: the processor does it").to_string(),
                    None => tr("H.264, H.265 and AV1, when the PC has one").to_string(),
                };
                c.text(&sub, rect(x, y + 20.0, w - 60.0, 18.0), Font::Small, t.t3, Align::Left);
                self.switch(c, rect(x + w - parts::TOGGLE_W, y, parts::TOGGLE_W, 40.0), label, self.set.hw, "hw");
                y += 52.0;
            }
        }
        y
    }

    pub fn switch(&mut self, c: &mut Canvas, r: Rect, label: &str, on: bool, name: &'static str) {
        let hit = Hit::Toggle(name);
        c.toggle(r, label, self.st(&hit).on(on), &hit);
        self.hits.add(r, hit);
    }

    /// A text field drawn by the app (the real edit control is placed on it when clicked). `what`: its key, its name.
    fn field(&mut self, c: &mut Canvas, r: Rect, what: (&'static str, &str), text: &str, placeholder: &str, fields: &mut Vec<(&'static str, Rect)>) {
        let t = self.pal.skin.clone();
        let (key, label) = what;
        let on = self.edit_for == Some(key);
        let hit = Hit::Field(key);
        c.field(r, label, on, self.st(&hit), &hit);
        let inner = r.inset_xy(12.0, 0.0);
        if text.is_empty() {
            c.text(placeholder, inner, Font::Body, t.t3, Align::Left);
        } else if !on {
            c.text(text, inner, Font::Body, t.t1, Align::Left);
        }
        self.hits.add(r, hit);
        fields.push((key, r));
    }

    /// Where the results go, and the main button: always in sight, whatever the options above.
    fn paint_foot(&mut self, c: &mut Canvas, r: Rect) {
        let t = self.pal.skin.clone();
        c.hline(r.x - PAD, r.y, r.w + 2.0 * PAD, t.sep);
        let mut y = r.y + 16.0;
        let label = tr("Save to");
        let lw = c.text_width(label, Font::Body).ceil() + 14.0;
        c.text(label, rect(r.x, y, lw, BTN_H), Font::Body, t.t2, Align::Left);
        let dest = match &self.set.out_dir {
            Some(d) => d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| d.display().to_string()),
            None => tr("Next to the original").to_string(),
        };
        let back = self.set.out_dir.is_some();
        let b = Btn::new(&dest).icon(&icons::FOLDER);
        let room = r.w - lw - if back { BTN_H + 4.0 } else { 0.0 };
        let bw = c.btn_w(&b).min(room);
        let right = r.right() - if back { BTN_H + 4.0 } else { 0.0 };
        self.button(c, rect(right - bw, y, bw, BTN_H), &b, false, Hit::OutFolder);
        if back {
            self.button(c, rect(r.right() - BTN_H, y, BTN_H, BTN_H), &Btn::round(&icons::CLOSE, tr("Next to the original")), false, Hit::OutReset);
        }
        y += BTN_H + 14.0;
        if let Tools::Installing(f) = self.tools {
            let s = fill(tr("Downloading FFmpeg… {n} %"), &[&((f * 100.0) as u32).to_string()]);
            c.text(&s, rect(r.x, y - 4.0, r.w, 18.0), Font::Small, t.t2, Align::Left);
            c.progress(rect(r.x, y + 17.0, r.w, 4.0), f, &"install");
            y += 34.0;
        }
        let n = self.to_start();
        let label = if n > 1 { fill(tr("Convert {n} files"), &[&n.to_string()]) } else { tr("Convert").to_string() };
        let mut q = rect(r.x, y, r.w, 40.0);
        if self.busy() {
            // while it works: stop it all, and what was added since can join
            let stop = Btn::new(tr("Cancel all"));
            let sw = if n > 0 { c.btn_w(&stop) } else { r.w };
            self.button(c, rect(q.right() - sw, y, sw, 40.0), &stop, false, Hit::CancelAll);
            if n == 0 {
                return;
            }
            q.w -= sw + 8.0;
        }
        // (no file yet: the main button is "Add files"; Enter still opens the picker)
        self.button(c, q, &Btn::new(&label).icon(&ic::CONVERT).primary(), n == 0, Hit::Convert);
    }

    // ───────────────────────── lists, the text field ─────────────────────────

    /// The open list, over everything: a click outside it closes it.
    fn paint_menu(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(Menu { key, at, hot }) = self.menu else { return };
        self.hits.add(rect(0.0, 0.0, w, h), Hit::LangShut);
        let (labels, cur) = self.chips_of(key);
        let items: Vec<MenuItem> = labels.iter().enumerate().map(|(i, l)| MenuItem { ticked: i == cur, ..MenuItem::new(l) }).collect();
        let ids: Vec<Hit> = (0..items.len()).map(|i| Hit::Chip(key, i)).collect();
        // (a list too long to fit under its button nor over it: beside, as low as the window allows)
        let (mut at, mh) = (at, c.menu_size(&items).1);
        if at.y + mh > h - 8.0 && at.y - mh < 8.0 {
            at.y = (h - mh - 8.0).max(8.0);
        }
        for (r, id) in c.menu(at, (w, h), &items, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
    }

    /// The window's single edit control, over the field being typed in.
    fn place_edit(&mut self, fields: &[(&'static str, Rect)]) {
        let t = self.pal.skin.clone();
        let want = self.edit_for.and_then(|k| fields.iter().find(|(f, _)| *f == k).map(|(_, r)| (k, *r)));
        match want {
            Some((k, r)) => {
                let inner = rect(r.x + 10.0, r.y + 7.0, r.w - 20.0, r.h - 14.0);
                if self.edit_shown != Some(k) {
                    let text = if k == "trim_start" { self.trim_text.0.clone() } else { self.trim_text.1.clone() };
                    let style = EditStyle {
                        fg: t.t1,
                        bg: t.fill.over(t.bg2),
                        size: 13.0,
                        select: Some((0, text.encode_utf16().count())),
                        placeholder: String::new(),
                        password: false,
                        multiline: false,
                    };
                    self.win.edit_show(inner, &text, &style);
                    self.win.edit_focus();
                    self.edit_shown = Some(k);
                } else {
                    self.win.edit_place(inner);
                }
            }
            None => {
                if self.edit_shown.is_some() {
                    self.win.edit_hide();
                    self.edit_shown = None;
                }
                self.edit_for = None;
            }
        }
    }
}

/// A soft surface with a dashed edge: files can be dropped there.
fn dashes(c: &mut Canvas, r: Rect, ink: Color, ground: Color) {
    const R: f32 = parts::CARD_R;
    c.fill_round(r, R, ground);
    let (dash, step) = (7.0f32, 13.0);
    let mut x = r.x + R;
    while x < r.right() - R {
        let w = dash.min(r.right() - R - x);
        c.fill_round(rect(x, r.y, w, 1.5), 0.75, ink);
        c.fill_round(rect(x, r.bottom() - 1.5, w, 1.5), 0.75, ink);
        x += step;
    }
    let mut y = r.y + R;
    while y < r.bottom() - R {
        let h = dash.min(r.bottom() - R - y);
        c.fill_round(rect(r.x, y, 1.5, h), 0.75, ink);
        c.fill_round(rect(r.right() - 1.5, y, 1.5, h), 0.75, ink);
        y += step;
    }
}

/// Messages made by the worker (English) shown translated when they are known.
pub fn tr_dyn(s: &str) -> &str {
    crate::i18n::tr_known(s).unwrap_or(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_gained() {
        assert_eq!(change(100, 19), Some(("−81 %".into(), true)));
        assert_eq!(change(100, 150), Some(("+50 %".into(), false)));
        // the same size, or nothing to compare
        assert_eq!((change(1000, 1001), change(0, 5), change(5, 0)), (None, None, None));
    }
}
