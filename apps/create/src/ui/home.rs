//! The start page: open a photo to edit, or start a design from a size or a template; the files opened lately.

use super::{Act, App, Dialog, Hit, draw, icons, with_app};
use crate::{
    engine::{
        doc::TextL,
        img::IRect,
        templates::{PRESETS, TEMPLATES, template},
    },
    i18n::tr,
};
use plume_ui::{
    Align, Btn, Canvas, Font, PaintCx, Rect, St, icons as ui_icons,
    parts::{BTN_H, PAGE_PAD, TITLE_H},
    rect,
};
use std::path::PathBuf;

/// Corners of a picture of this page.
const PIC_R: f32 = 9.0;

/// When a copy was written: "November 11, 14:05" ("" when it is not known).
pub fn when(at: &[u16; 5]) -> String {
    let [y, m, d, hour, min] = *at;
    if y == 0 || !(1..=12).contains(&m) {
        return String::new();
    }
    let l = plume_ui::dates::lang(crate::i18n::french());
    format!("{}, {hour}:{min:02}", plume_ui::dates::day_month(l, d as u32, m as u32))
}

impl App {
    pub fn paint_home(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let w = (cx.w - 2.0 * PAGE_PAD).min(1120.0);
        let x = ((cx.w - w) / 2.0).round();
        let area = rect(0.0, TITLE_H, cx.w, cx.h - TITLE_H);
        let mark = self.hits.iter().count();
        c.clip(area);
        let start = area.y + 16.0 - self.home_scroll;
        let sub = tr("Edit a photo, or start a design from a size or a template. Everything stays on this PC.");
        let mut y = c.page_title(x, start, w, tr("What will you create?"), sub) + 4.0;
        if !self.kept.is_empty() {
            y = c.group_title(x, y, w, tr("Not saved"));
            y = self.paint_kept(c, x, y, w) + 20.0;
        }
        y = self.paint_ways(c, x, y, w) + 24.0;
        y = c.group_title(x, y, w, tr("Templates"));
        y = self.paint_templates(c, x, y, w) + 20.0;
        let recent: Vec<PathBuf> = self.set.recent.iter().filter(|p| p.exists()).cloned().collect();
        if !recent.is_empty() {
            y = c.group_title(x, y, w, tr("Recent"));
            y = self.paint_recent(c, x, y, w, &recent) + 20.0;
        }
        c.unclip();
        let content = y - start + 16.0;
        self.home_max = (content - area.h).max(0.0);
        self.home_scroll = self.home_scroll.min(self.home_max);
        c.scroll_bar(area, content, self.home_scroll, St::default(), &"home");
        // what is scrolled under the title bar is not clicked
        let all: Vec<(Rect, Hit)> = self.hits.iter().cloned().collect();
        self.hits.clear();
        for (i, (r, h)) in all.into_iter().enumerate() {
            let r = if i >= mark { r.intersect(&area) } else { r };
            if !r.is_empty() {
                self.hits.add(r, h);
            }
        }
    }

    /// The two ways to begin: a photo on the left, the sizes on the right. Returns the y under them.
    fn paint_ways(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let p = self.pal.clone();
        const H: f32 = 196.0;
        let photo = rect(x, y, (w * 0.27).clamp(236.0, 300.0), H);
        c.card(photo);
        let ix = photo.x + 18.0;
        let iw = photo.w - 36.0;
        c.fill_round(rect(ix, y + 18.0, 40.0, 40.0), 12.0, p.accent.fade(0.16));
        c.icon(&icons::IMAGE, rect(ix + 10.0, y + 28.0, 20.0, 20.0), p.ink);
        c.text(tr("Edit a photo"), rect(ix + 52.0, y + 18.0, iw - 52.0, 40.0), Font::Title, p.t1, Align::Left);
        // the formats, on two lines at the " · "
        let formats = tr("PNG, JPEG, WebP, HEIC, GIF, BMP · or a .plumecreate project");
        let (kinds, project) = formats.split_once(" · ").unwrap_or((formats, ""));
        c.text(kinds, rect(ix, y + 74.0, iw, 18.0), Font::Small, p.t3, Align::Left);
        c.text(project, rect(ix, y + 92.0, iw, 18.0), Font::Small, p.t3, Align::Left);
        let b = Btn::new(tr("Open a photo…")).icon(&ui_icons::FOLDER).primary();
        self.button(c, rect(ix, y + H - 18.0 - BTN_H, iw, BTN_H), &b, Hit::Act(Act::Open));
        // the sizes: the shape of the canvas, its name, its pixels
        let design = rect(photo.right() + 16.0, y, w - photo.w - 16.0, H);
        c.card(design);
        c.text(tr("Start a design"), rect(design.x + 18.0, y + 14.0, design.w - 36.0, 24.0), Font::Title, p.t1, Align::Left);
        let cols = 4;
        let gw = design.w - 28.0;
        let tw = (gw - (cols - 1) as f32 * 8.0) / cols as f32;
        let th = 62.0;
        for i in 0..PRESETS.len() + 1 {
            let r = rect(design.x + 14.0 + (i % cols) as f32 * (tw + 8.0), y + 48.0 + (i / cols) as f32 * (th + 8.0), tw, th);
            let hit = if i < PRESETS.len() { Hit::Preset(i) } else { Hit::Act(Act::StartCustom) };
            let (name, size, pw, ph) = match PRESETS.get(i) {
                Some(pr) => (tr(pr.name), format!("{} × {}", pr.w, pr.h), pr.w as f32, pr.h as f32),
                None => (tr("Custom size"), tr("Any width and height").to_string(), 4.0, 3.0),
            };
            c.card_pick(r, name, self.st(&hit), &hit);
            let hot = self.hovered(&hit);
            let k = (32.0 / pw).min(32.0 / ph);
            let sh = rect(r.x + 10.0, r.y, 36.0, r.h).centered((pw * k).max(5.0), (ph * k).max(5.0));
            c.fill_round(sh, 3.0, p.accent.fade(if hot { 0.3 } else { 0.14 }));
            c.stroke_round(sh, 3.0, if hot { p.ink } else { p.ink.fade(0.65) }, 1.4);
            if i == PRESETS.len() {
                c.icon(&ui_icons::PLUS, sh.centered(12.0, 12.0), p.ink);
            }
            let tx = r.x + 56.0;
            c.text(name, rect(tx, r.y + 12.0, r.right() - tx - 6.0, 20.0), Font::BodyBold, p.t1, Align::Left);
            c.text(&size, rect(tx, r.y + 32.0, r.right() - tx - 6.0, 18.0), Font::Small, p.t3, Align::Left);
            self.hits.add(r, hit);
        }
        y + H
    }

    /// The templates in one row, all of them: their height follows the room there is. Returns the y under them.
    fn paint_templates(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let p = self.pal.clone();
        self.ensure_template_previews(c);
        let gap = 16.0;
        let ratio = |t: &crate::engine::templates::Template| (t.w as f32 / t.h as f32).max(0.56);
        let ratios: f32 = TEMPLATES.iter().map(ratio).sum();
        let tile_h = ((w - gap * (TEMPLATES.len() - 1) as f32) / ratios).clamp(80.0, 190.0);
        let mut tx = x;
        for (i, t) in TEMPLATES.iter().enumerate() {
            let r = rect(tx, y, tile_h * ratio(t), tile_h);
            let hit = Hit::Template(i);
            let hot = self.hovered(&hit);
            c.fill_round(r, PIC_R, p.fill);
            if let Some(Some(b)) = self.tpl_bitmaps.get(i).cloned() {
                draw::cover(c, &b, r, PIC_R);
            }
            c.note(r, plume_ui::Role::Item, tr(t.name), self.st(&hit), &hit);
            c.stroke_round(
                if hot { r.inset(-2.0) } else { r },
                PIC_R + if hot { 2.0 } else { 0.0 },
                if hot { p.accent } else { p.line },
                if hot { 2.0 } else { 1.0 },
            );
            // its name, a little wider than a narrow tile
            c.text(tr(t.name), rect(r.x - 8.0, r.bottom() + 6.0, r.w + 16.0, 20.0), Font::Small, if hot { p.t1 } else { p.t2 }, Align::Center);
            self.hits.add(rect(r.x, r.y, r.w, r.h + 26.0), hit);
            tx += r.w + gap;
        }
        y + tile_h + 26.0
    }

    /// The copies of designs that were not saved, until they are opened or deleted. Returns the y under them.
    fn paint_kept(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let p = self.pal.clone();
        let (gap, h) = (12.0, 60.0);
        let cols = ((w + gap) / (260.0 + gap)).floor().max(2.0) as usize;
        let tw = (w - gap * (cols - 1) as f32) / cols as f32;
        for (i, copy) in self.kept.clone().iter().enumerate() {
            let r = rect(x + (i % cols) as f32 * (tw + gap), y + (i / cols) as f32 * (h + gap), tw, h);
            let hit = Hit::Kept(i);
            let name = if copy.note.name.is_empty() { tr("Untitled") } else { &copy.note.name };
            c.card_pick(r, name, self.st(&hit), &hit);
            c.icon(&icons::LAYERS, rect(r.x + 16.0, r.y + 20.0, 20.0, 20.0), p.ink);
            c.text(name, rect(r.x + 50.0, r.y + 11.0, r.w - 62.0, 20.0), Font::BodyBold, p.t1, Align::Left);
            c.text(&when(&copy.note.at), rect(r.x + 50.0, r.y + 31.0, r.w - 62.0, 18.0), Font::Small, p.t3, Align::Left);
            self.hits.add(r, hit);
        }
        y + self.kept.len().div_ceil(cols) as f32 * (h + gap)
    }

    /// The files opened lately: a small picture of each photo, its name. Returns the y under them.
    fn paint_recent(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, recent: &[PathBuf]) -> f32 {
        let p = self.pal.clone();
        self.ask_pictures(recent);
        let gap = 12.0;
        let cols = ((w + gap) / (150.0 + gap)).floor().max(2.0) as usize;
        let tw = (w - gap * (cols - 1) as f32) / cols as f32;
        let ph = (tw * 0.62).round();
        let h = ph + 36.0;
        for (i, path) in recent.iter().enumerate() {
            let r = rect(x + (i % cols) as f32 * (tw + gap), y + (i / cols) as f32 * (h + gap), tw, h);
            let hit = Hit::Recent(i);
            let name = path.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            c.card_pick(r, &name, self.st(&hit), &hit);
            c.tip(r, &path.display().to_string(), &("path", i));
            let pic = rect(r.x + 6.0, r.y + 6.0, r.w - 12.0, ph - 6.0);
            let project = crate::wic::ext(path) == crate::engine::project::EXT;
            if !self.recent_bmps.contains_key(path)
                && let Some(Some(img)) = self.recent_pics.get(path)
                && let Some(b) = draw::bitmap(&c.target(), img.w, img.h, &img.to_bgra_premul())
            {
                self.recent_bmps.insert(path.clone(), b);
            }
            match self.recent_bmps.get(path).cloned() {
                Some(b) => draw::cover(c, &b, pic, PIC_R),
                None => {
                    c.fill_round(pic, PIC_R, p.accent.fade(if p.dark { 0.12 } else { 0.1 }));
                    c.icon(if project { &icons::LAYERS } else { &icons::IMAGE }, pic.centered(24.0, 24.0), p.ink);
                }
            }
            c.text(&name, rect(r.x + 10.0, pic.bottom() + 5.0, r.w - 20.0, 22.0), Font::Small, p.t1, Align::Left);
            self.hits.add(r, hit);
        }
        y + recent.len().div_ceil(cols) as f32 * (h + gap)
    }

    /// Reads the photos lately opened, small, away from the window.
    fn ask_pictures(&mut self, files: &[PathBuf]) {
        let list: Vec<PathBuf> = files.iter().filter(|f| crate::wic::is_picture(f) && !self.recent_pics.contains_key(*f)).cloned().collect();
        if list.is_empty() {
            return;
        }
        for f in &list {
            self.recent_pics.insert(f.clone(), None);
        }
        let s = self.win.sender();
        std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            for f in list {
                let Some(img) = std::fs::read(&f).ok().and_then(|b| crate::wic::decode_bytes(&b, 320)) else { continue };
                s.send(move |h, cx| {
                    if let Some(app) = with_app(h) {
                        app.recent_pics.insert(f, Some(img));
                        cx.repaint();
                    }
                });
            }
        });
    }

    fn ensure_template_previews(&mut self, c: &mut Canvas) {
        if self.tpl_bitmaps.len() == TEMPLATES.len() {
            return;
        }
        let rt = c.target();
        let r = &self.renderer;
        let measure = |t: &TextL, w: f32| r.measure(t, w);
        let fr = crate::i18n::french();
        let h = 200.0 * c.scale();
        self.tpl_bitmaps = TEMPLATES
            .iter()
            .map(|t| {
                let d = template(t.key, fr, &measure)?;
                let s = h / d.h as f32;
                let region = IRect::new(0, 0, (d.w as f32 * s).ceil() as i32, (d.h as f32 * s).ceil() as i32);
                let b = self.renderer.render(&d, s, region);
                draw::bitmap(&rt, region.w as u32, region.h as u32, &b.to_bgra())
            })
            .collect();
    }

    /// A click on the start page.
    pub fn home_click(&mut self, hit: &Hit, cx: &mut plume_ui::Cx) -> bool {
        match hit {
            Hit::Preset(i) => {
                let pr = PRESETS[*i];
                self.new_design(pr.w, pr.h, tr(pr.name));
            }
            Hit::Act(Act::StartCustom) if self.dialog.is_none() => {
                self.dialog = Some(Dialog::Custom { w: self.set.custom_w, h: self.set.custom_h });
            }
            Hit::Template(i) => {
                let key = TEMPLATES[*i].key;
                self.start_template(key);
            }
            Hit::Kept(i) => self.dialog = Some(Dialog::Recover(*i)),
            Hit::Recent(i) => {
                let recent: Vec<_> = self.set.recent.iter().filter(|p| p.exists()).cloned().collect();
                if let Some(p) = recent.get(*i).cloned() {
                    self.open_path(&p, cx);
                }
            }
            _ => return false,
        }
        cx.repaint();
        true
    }
}
