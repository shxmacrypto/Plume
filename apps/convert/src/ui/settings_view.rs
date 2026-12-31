//! The settings page.

use super::{App, Hit, Tools};
use crate::{
    i18n::{fill, tr},
    tools,
};
use plume_ui::{
    Btn, Canvas, Font, Rect, icons,
    parts::{self, BTN_H, PAGE_PAD},
    rect,
};

const ROW: f32 = 60.0;
const GAP: f32 = 24.0;

impl App {
    pub fn paint_settings(&mut self, c: &mut Canvas, page: Rect) {
        let t = self.pal.skin.clone();
        let from = self.hits_len();
        c.clip(page);
        let w = (page.w - 2.0 * PAGE_PAD).min(820.0);
        let x = page.x + (page.w - w) / 2.0;
        let top = page.y - self.queue_scroll;
        self.button(c, rect(x - 6.0, top, BTN_H, BTN_H), &Btn::round(&icons::BACK, parts::word(parts::Word::Back)), false, Hit::Back);
        let mut y = c.page_title(x + 34.0, top, w - 34.0, tr("Settings"), "");

        y = c.group_title(x, y, w, tr("Appearance"));
        let card = c.rows_card(x, y, w, 2, ROW);
        let (labels, _) = self.chips_of("theme");
        let cw = c.choices_w(&labels.iter().map(String::as_str).collect::<Vec<_>>());
        let q = c.setting(card, 0, ROW, tr("Theme"), "", cw);
        self.chips(c, q.centered(cw, BTN_H), "theme");
        let q = c.setting(card, 1, ROW, tr("Language"), "", 200.0);
        self.drop_down(c, q, tr("Language"), "lang", Hit::LangOpen);
        y = card.bottom() + GAP;

        y = c.group_title(x, y, w, tr("Converting"));
        let card = c.rows_card(x, y, w, 5, ROW);
        let dest = match &self.set.out_dir {
            Some(d) => d.display().to_string(),
            None => tr("Next to the original").to_string(),
        };
        let choose = Btn::new(tr("Choose a folder…"));
        let near = Btn::new(tr("Next to the original"));
        let (cw, nw) = (c.btn_w(&choose), if self.set.out_dir.is_some() { c.btn_w(&near) + 8.0 } else { 0.0 });
        let q = c.setting(card, 0, ROW, tr("Save results"), &dest, cw + nw).centered(cw + nw, BTN_H);
        if nw > 0.0 {
            self.button(c, rect(q.x, q.y, nw - 8.0, BTN_H), &near, false, Hit::OutReset);
        }
        self.button(c, rect(q.x + nw, q.y, cw, BTN_H), &choose, false, Hit::OutFolder);
        let label = tr("Keep metadata");
        let q = c.setting(card, 1, ROW, label, tr("Title, date, place and chapters of videos and sounds."), parts::TOGGLE_W);
        self.switch(c, q, label, self.set.keep_meta, "keep_meta");
        let label = tr("Keep the file's date");
        let q = c.setting(card, 2, ROW, label, tr("The result has the date of the original, not today's."), parts::TOGGLE_W);
        self.switch(c, q, label, self.set.keep_date, "keep_date");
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
        let label = tr("Graphics card encoding");
        let q = c.setting(card, 3, ROW, label, &sub, parts::TOGGLE_W);
        self.switch(c, q, label, self.set.hw, "hw");
        let label = tr("Explorer menu");
        let q = c.setting(card, 4, ROW, label, tr("Adds \"Convert with Plume\" when you right-click a file."), parts::TOGGLE_W);
        self.switch(c, q, label, self.menu_on, "context_menu");
        y = card.bottom() + GAP;

        y = c.group_title(x, y, w, "FFmpeg");
        let card = c.rows_card(x, y, w, 1, ROW);
        let (sub, show_btn) = match &self.tools {
            Tools::Ready => (fill(tr("Installed in {path}"), &[&tools::tools_dir().display().to_string()]), false),
            Tools::Missing => (tr("Downloaded the first time a video or a sound is converted (about 120 MB).").to_string(), true),
            Tools::Installing(f) => (fill(tr("Downloading FFmpeg… {n} %"), &[&((f * 100.0) as u32).to_string()]), false),
            Tools::Failed(e) => (crate::i18n::colon(tr("FFmpeg could not be downloaded"), e), true),
        };
        let get = Btn::new(tr("Download now"));
        let bw = if show_btn { c.btn_w(&get) } else { 0.0 };
        let q = c.setting(card, 0, ROW, tr("Video and sound engine"), &sub, bw);
        if show_btn {
            self.button(c, q.centered(bw, BTN_H), &get, false, Hit::Action("install"));
        }
        y = card.bottom() + 16.0;
        let about = format!(
            "{} Plume Convert {}.",
            tr("Plume Convert works on this PC: your files are never uploaded. The only download is FFmpeg, from GitHub."),
            plume_update::VERSION
        );
        let h = c.text_height(&about, w - 4.0, Font::Small);
        c.text_block(&about, rect(x + 2.0, y, w - 4.0, h), Font::Small, t.t3);
        y += h + PAGE_PAD;
        c.unclip();
        self.queue_h = (y - top) - page.h;
        self.queue_view = page.h;
        self.queue_scroll = self.queue_scroll.clamp(0.0, self.queue_h.max(0.0));
        self.clip_hits(from, page);
        self.scrollbar(c, page, false);
    }
}
