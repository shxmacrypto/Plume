//! The settings page.

use super::{
    App, Hit, Tools,
    choices::{lang_choices, lang_index},
    draw,
};
use crate::{
    i18n::{fill, tr},
    tools,
};
use plume_ui::{Align, Canvas, Cx, Rect, icons, rect};

/// The height of a line of the language list.
pub const LANG_ROW: f32 = 32.0;

impl App {
    /// The Language setting, on the right of its row: the language in use by its own name; a click opens the list.
    fn lang_row(&mut self, c: &mut Canvas, r: Rect) {
        let p = self.pal.clone();
        let name = lang_choices()[lang_index(&self.set.lang)].1;
        let w = (draw::text_width(c, name, 12.0, 600) + 56.0).max(180.0);
        let b = rect(r.right() - w, r.y + (r.h - 34.0) / 2.0, w, 34.0);
        let open = self.lang_menu.is_some();
        c.fill_round(b, 17.0, if open || self.hover == Some(Hit::LangOpen) { p.fill2 } else { p.fill });
        if open {
            c.stroke_round(b, 17.0, p.ring, 1.0);
        }
        draw::text(c, name, rect(b.x + 16.0, b.y, b.w - 44.0, b.h), 12.0, 600, p.t1, Align::Left);
        c.icon(&icons::CHEVRON_DOWN, rect(b.right() - 30.0, b.y + 9.0, 16.0, 16.0), p.t2);
        self.hits.add(b, Hit::LangOpen);
        self.lang_at = b;
    }

    /// The open list of languages, under its row (above it when there is more room there), the current one ticked.
    /// Over everything: a click outside it closes it. Its lines are the chips of the "lang" row.
    pub fn paint_lang_menu(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(hi) = self.lang_menu else { return };
        let p = self.pal.clone();
        let items = lang_choices();
        let cur = lang_index(&self.set.lang);
        let a = self.lang_at;
        let full = items.len() as f32 * LANG_ROW + 12.0;
        let (below, above) = (h - 8.0 - (a.bottom() + 6.0), a.y - 6.0 - (super::TOP_H + 8.0));
        let bh = full.min(below.max(above)).max(LANG_ROW + 12.0);
        let y = if below >= full || below >= above { a.bottom() + 6.0 } else { a.y - 6.0 - bh };
        let bw = a.w.max(200.0);
        let r = rect((a.right() - bw).max(8.0), y, bw, bh);
        self.lang_box = r;
        self.lang_scroll = self.lang_scroll.clamp(0.0, (full - bh).max(0.0));
        self.hits.add(rect(0.0, 0.0, w, h), Hit::LangShut);
        c.fill_round(r, 14.0, if p.dark { p.solid2 } else { p.solid });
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
            draw::text(c, name, rect(line.x + 12.0, line.y, line.w - 44.0, line.h), 13.0, if on { 600 } else { 400 }, p.t1, Align::Left);
            if on {
                c.icon(&icons::CHECK, rect(line.right() - 28.0, line.y + (line.h - 16.0) / 2.0, 16.0, 16.0), p.accent);
            }
            let vis = line.intersect(&inner);
            if !vis.is_empty() {
                self.hits.add(vis, Hit::Chip("lang", k));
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
            0x0D | 0x20 => return self.act(Hit::Chip("lang", hi), cx),
            0x1B => {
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

    fn group(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, title: &str) -> f32 {
        let p = self.pal.clone();
        draw::text(c, title, rect(x, y, w, 30.0), 17.0, 600, p.t1, Align::Left);
        y + 40.0
    }

    /// A row: label (and a line under it) on the left; returns the row's rect for the control on the right.
    fn row(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, label: &str, sub: &str) -> Rect {
        let p = self.pal.clone();
        let h = if sub.is_empty() { 50.0 } else { 62.0 };
        let r = rect(x, y, w, h);
        let lw = w * 0.5;
        if sub.is_empty() {
            draw::text(c, label, rect(x, y, lw, h), 13.0, 400, p.t1, Align::Left);
        } else {
            draw::text(c, label, rect(x, y + 9.0, lw, 22.0), 13.0, 400, p.t1, Align::Left);
            draw::text(c, sub, rect(x, y + 32.0, w * 0.62, 20.0), 12.0, 400, p.t3, Align::Left);
        }
        c.hline(x, y + h, w, p.line);
        r
    }

    /// A segmented control on the right of a row.
    fn row_chips(&mut self, c: &mut Canvas, r: Rect, key: &'static str) {
        let w = self.segmented_width(c, key);
        self.segmented(c, r.right() - w, r.y + (r.h - 34.0) / 2.0, None, key);
    }

    pub fn paint_settings(&mut self, c: &mut Canvas, page: Rect) {
        let p = self.pal.clone();
        c.clip(page);
        let w = (page.w - 96.0).min(760.0);
        let x = page.x + (page.w - w) / 2.0;
        let top = page.y + 20.0 - self.left_scroll;
        let mut y = top;
        draw::text(c, tr("Settings"), rect(x, y, w, 44.0), 24.0, 700, p.t1, Align::Left);
        y += 64.0;

        y = self.group(c, x, y, w, tr("Appearance"));
        let r = self.row(c, x, y, w, tr("Theme"), "");
        self.row_chips(c, r, "theme");
        y += r.h + 1.0;
        let r = self.row(c, x, y, w, tr("Language"), "");
        self.lang_row(c, r);
        y += r.h + 28.0;

        y = self.group(c, x, y, w, tr("Converting"));
        let dest = match &self.set.out_dir {
            Some(d) => d.display().to_string(),
            None => tr("Next to the original").to_string(),
        };
        let r = self.row(c, x, y, w, tr("Save results"), &dest);
        let l = tr("Choose a folder…");
        let bw = draw::text_width(c, l, 13.0, 600) + 32.0;
        let mut bx = r.right() - bw;
        self.pill(c, rect(bx, r.y + 13.0, bw, 36.0), l, false, Hit::OutFolder, true);
        if self.set.out_dir.is_some() {
            let l2 = tr("Next to the original");
            let bw2 = draw::text_width(c, l2, 13.0, 600) + 32.0;
            bx -= bw2 + 8.0;
            self.pill(c, rect(bx, r.y + 13.0, bw2, 36.0), l2, false, Hit::OutReset, true);
        }
        y += r.h + 1.0;
        let r = self.row(c, x, y, w, tr("Keep metadata"), tr("Title, date, place and chapters of videos and sounds."));
        let on = self.set.keep_meta;
        self.switch(c, r, on, "keep_meta");
        y += r.h + 1.0;
        let sub = if !self.set.hw {
            tr("Off: the processor does everything.").to_string()
        } else if self.hw_checking {
            tr("Looking for the graphics card's encoder…").to_string()
        } else {
            match &self.hw_label {
                Some(l) if !l.is_empty() => fill(tr("Found: {name}. Falls back to the processor if it fails."), &[l]),
                Some(_) => tr("None found: the processor does it").to_string(),
                None => tr("Faster H.264, H.265 and AV1 with NVIDIA, Intel or AMD.").to_string(),
            }
        };
        let r = self.row(c, x, y, w, tr("Graphics card encoding"), &sub);
        let on = self.set.hw;
        self.switch(c, r, on, "hw");
        y += r.h + 1.0;
        let r = self.row(c, x, y, w, tr("Explorer menu"), tr("Adds \"Convert with Plume\" when you right-click a file."));
        let on = self.menu_on;
        self.switch(c, r, on, "context_menu");
        y += r.h + 28.0;

        y = self.group(c, x, y, w, "FFmpeg");
        let (sub, show_btn) = match &self.tools {
            Tools::Ready => (fill(tr("Installed in {path}"), &[&tools::tools_dir().display().to_string()]), false),
            Tools::Missing => (tr("Downloaded the first time a video or a sound is converted (about 100 MB).").to_string(), true),
            Tools::Installing(f) => (fill(tr("Downloading FFmpeg… {n} %"), &[&((f * 100.0) as u32).to_string()]), false),
            Tools::Failed(e) => (crate::i18n::colon(tr("FFmpeg could not be downloaded"), e), true),
        };
        let r = self.row(c, x, y, w, tr("Video and sound engine"), &sub);
        if show_btn {
            let l = tr("Download now");
            let bw = draw::text_width(c, l, 13.0, 600) + 32.0;
            self.pill(c, rect(r.right() - bw, r.y + 13.0, bw, 36.0), l, true, Hit::Action("install"), true);
        }
        y += r.h + 18.0;
        let about = tr("Plume Convert works on this PC: your files are never uploaded. The only download is FFmpeg, from gyan.dev.");
        let h = draw::text_wrap(c, about, rect(x, y, w, 100.0), 12.0, 400, p.t3, Align::Left);
        y += h + 10.0;
        draw::text(c, &format!("Plume Convert {}", plume_update::VERSION), rect(x, y, w, 20.0), 12.0, 400, p.t3, Align::Left);
        y += 40.0;
        self.left_h = (y - top) - page.h;
        if self.left_h <= 0.0 {
            self.left_scroll = 0.0;
        }
        c.unclip();
    }
}
