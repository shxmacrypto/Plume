//! The library: sidebar, the timeline (month by month, each photo in its own proportions), videos, folders,
//! favorites, what is selected; and what shows above everything (menus, questions, messages).

use super::{App, Hit, MenuAct, Page, Pal, Row, SIDEBAR_W, Thumb, draw, draw::ic, justify::GAP, scrub::RAIL_W};
use crate::{
    files,
    i18n::{fill, tr},
    library,
};
use plume_ui::{
    Align, Btn, Canvas, Color, Font, PaintCx, Rect, St, Tone, icons,
    icons::Icon,
    parts::{self, BTN_H, MenuItem, NAV_H, PAGE_PAD},
    pt, rect,
};

/// Top of the grid, under the page's title (and under a pinned folder's bar).
const GRID_Y: f32 = 108.0;
const GRID_Y_PIN: f32 = 152.0;
/// Corners of a thumbnail.
const TILE_R: f32 = 8.0;
const WHITE: Color = Color::hex(0xffffff);
const BLACK: Color = Color::hex(0x000000);

impl App {
    pub fn paint_all(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        self.hits.clear();
        self.size = (cx.w, cx.h);
        self.scale = c.scale();
        let rt = c.target();
        if self.bitmaps.begin(&rt) {
            self.thumbs.retain(|_, t| *t == Thumb::Failed);
        }
        self.active = cx.active;
        // the viewer stays dark around pictures, whatever the theme
        let page_pal = self.open.is_some().then(|| std::mem::replace(&mut self.pal, Pal::new(true)));
        c.skin(&self.pal.skin);
        if self.open.is_some() {
            self.paint_viewer(c, cx);
        } else {
            c.clear(self.pal.bg);
            self.paint_sidebar(c, cx.h);
            match self.page.clone() {
                Page::Settings => self.paint_settings(c, cx),
                Page::Folders => self.paint_folders(c, cx),
                _ => self.paint_grid_page(c, cx),
            }
            if self.full.is_none() {
                self.paint_caption(c, cx);
            }
        }
        self.paint_drag_ghost(c);
        self.paint_menu(c, cx.w, cx.h);
        self.paint_ask(c, cx.w, cx.h);
        self.paint_delete(c, cx.w, cx.h);
        self.paint_toast(c, cx.w, cx.h);
        self.place_rename();
        self.place_search();
        if let Some(pal) = page_pal {
            self.pal = pal;
        }
        // thumbnails far from view are let go (graphics memory)
        let keep = (self.cols * 30).max(180);
        self.bitmaps.trim(keep);
    }

    pub fn st(&self, hit: &Hit) -> St {
        St::of(hit, self.hover.as_ref(), self.pressed.as_ref())
    }

    /// A button at `r`.
    pub fn button(&mut self, c: &mut Canvas, r: Rect, b: &Btn, hit: Hit) {
        c.btn(r, b, self.st(&hit), &hit);
        self.hits.add(r, hit);
    }

    /// Buttons side by side from the right edge `right`, the last one given at the right. Returns the x where they start.
    pub fn buttons_right(&mut self, c: &mut Canvas, right: f32, y: f32, list: &[(Btn, Hit)]) -> f32 {
        let mut x = right;
        for (b, hit) in list.iter().rev() {
            let w = c.btn_w(b);
            x -= w;
            self.button(c, rect(x, y, w, BTN_H), b, hit.clone());
            x -= 8.0;
        }
        x + 8.0
    }

    /// A few choices side by side at `x`; returns their right edge.
    pub fn choices(&mut self, c: &mut Canvas, x: f32, y: f32, opts: &[(&str, Hit, bool)]) -> f32 {
        let labels: Vec<&str> = opts.iter().map(|o| o.0).collect();
        let ids: Vec<Hit> = opts.iter().map(|o| o.1.clone()).collect();
        let chosen = opts.iter().position(|o| o.2).unwrap_or(usize::MAX);
        let hot = ids.iter().position(|h| self.hovered(h));
        let w = c.choices_w(&labels);
        for (r, id) in c.choices(rect(x, y, w, BTN_H), &labels, chosen, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
        x + w
    }

    pub fn paint_caption(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let ids = [Hit::Min, Hit::Max, Hit::Close];
        let hot = ids.iter().position(|h| self.hovered(h) || self.pressed.as_ref() == Some(h));
        for (r, id) in c.window_buttons(cx.w, cx.maximized, cx.active, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
    }

    fn paint_sidebar(&mut self, c: &mut Canvas, h: f32) {
        let p = self.pal.clone();
        c.sidebar(h);
        let wic = c.gfx.wic.clone();
        c.app_name(18.0, SIDEBAR_W - 30.0, "Plume Media", self.active, 7, || draw::png(&wic, crate::LOGO));
        const STEP: f32 = NAV_H + 4.0;
        let lib_h = 30.0 + 6.0 * STEP + 16.0;
        let mut y = self.paint_pins(c, parts::TITLE_H + 10.0, h - lib_h - 130.0);
        if !self.set.pins.is_empty() {
            c.hline(24.0, y + 4.0, SIDEBAR_W - 48.0, p.line);
            y += 14.0;
        }
        c.text(tr("Library"), rect(24.0, y, SIDEBAR_W - 48.0, 20.0), Font::SmallBold, p.t3, Align::Left);
        y += 26.0;
        let pages = [
            (Page::Timeline, &ic::PHOTOS, tr("Timeline")),
            (Page::Videos, &ic::VIDEO, tr("Videos")),
            (Page::Folders, &icons::FOLDER, tr("Folders")),
            (Page::Favorites, &icons::STAR, tr("Favorites")),
        ];
        for (pg, icon, label) in pages {
            let on = self.page == pg || (matches!(self.page, Page::Folder(_)) && pg == Page::Folders);
            self.nav_item(c, y, icon, label, on, Hit::Nav(pg));
            y += STEP;
        }
        self.nav_item(c, y, &icons::PLUS, tr("Add a folder"), false, Hit::AddFolder);
        self.paint_pin_add(c, y + STEP);
        // the scan, while it runs
        if let Some(pr) = &self.scanning {
            let n = pr.files.load(std::sync::atomic::Ordering::Relaxed);
            c.text(tr("Looking for photos and videos…"), rect(24.0, h - 102.0, SIDEBAR_W - 36.0, 18.0), Font::Small, p.t3, Align::Left);
            c.text(&Self::count_text(n), rect(24.0, h - 84.0, SIDEBAR_W - 36.0, 18.0), Font::Small, p.t3, Align::Left);
        }
        let on = self.page == Page::Settings;
        self.nav_item(c, h - NAV_H - 14.0, &icons::GEAR, tr("Settings"), on, Hit::Nav(Page::Settings));
    }

    fn nav_item(&mut self, c: &mut Canvas, y: f32, icon: &Icon, label: &str, on: bool, hit: Hit) {
        let r = rect(10.0, y, SIDEBAR_W - 20.0, NAV_H);
        c.nav(r, icon, label, "", self.st(&hit).on(on), &hit);
        self.hits.add(r, hit);
    }

    pub fn count_text(n: usize) -> String {
        if n == 1 { tr("1 item").to_string() } else { fill(tr("{n} items"), &[&group(n)]) }
    }

    /// The scroll position of this image (it moves smoothly to where it was asked to go).
    pub fn scroll_step(&mut self) {
        self.scroll_to = self.scroll_to.clamp(0.0, self.max_scroll());
        let d = self.scroll_to - self.scroll;
        self.scroll = if d.abs() < 0.5 { self.scroll_to } else { self.scroll + d * 0.3 };
    }

    pub fn paint_scrollbar(&mut self, c: &mut Canvas, area: Rect) {
        let mut st = self.st(&Hit::Scrollbar);
        st.down |= matches!(self.drag, Some(super::Drag::Scroll { .. }));
        if let Some(r) = c.scroll_bar(area, self.content_h, self.scroll, st, &Hit::Scrollbar) {
            self.hits.add(r, Hit::Scrollbar);
        }
    }

    // ───────────────────────── the timeline ─────────────────────────

    /// The title of a grid page, or what is selected in it, with what can be done.
    fn paint_grid_title(&mut self, c: &mut Canvas, x0: f32, right: f32) {
        if !self.sel.is_empty() {
            let size: u64 = self.list.iter().map(|&i| self.item(i)).filter(|i| self.sel.contains(&i.path)).map(|i| i.size).sum();
            let list = [
                (Btn::new(tr("Select all")), Hit::SelAll),
                (Btn::round(&icons::STAR, tr("Add to favorites")).tone(Tone::Plain), Hit::SelFav),
                (Btn::round(&icons::COPY, tr("Copy")).tone(Tone::Plain), Hit::SelCopy),
                (Btn::round(&icons::TRASH, tr("Move to the Recycle Bin")).tone(Tone::Plain), Hit::SelDelete),
                (Btn::round(&icons::CLOSE, tr("Cancel")), Hit::SelClear),
            ];
            let bx = self.buttons_right(c, right, parts::TITLE_H + 2.0, &list);
            c.page_title(x0, parts::TITLE_H, bx - x0 - 12.0, &fill(tr("{n} selected"), &[&group(self.sel.len())]), &library::bytes(size));
            return;
        }
        let (title, back) = match &self.page {
            Page::Timeline => (tr("Timeline").to_string(), false),
            Page::Videos => (tr("Videos").to_string(), false),
            Page::Favorites => (tr("Favorites").to_string(), false),
            Page::Folder(d) => (folder_name(d), true),
            Page::Pin(_) => (self.current_pin().map(|p| p.label()).unwrap_or_default(), false),
            _ => (String::new(), false),
        };
        let mut x = x0;
        if back {
            self.button(c, rect(x0 - 8.0, parts::TITLE_H, 32.0, 32.0), &Btn::round(&icons::BACK, tr("Folders")), Hit::Nav(Page::Folders));
            x += 32.0;
        }
        let mut bx = right;
        if !self.list.is_empty() || self.searching() || self.search_on {
            bx = self.paint_search(c, right, parts::TITLE_H + 2.0, ((right - x0) * 0.36).clamp(150.0, 260.0)) - 8.0;
        }
        // a folder of the library can be pinned from its page
        if let Page::Folder(d) = &self.page
            && crate::settings::pin_index(&self.set.pins, d).is_none()
        {
            bx = self.buttons_right(c, bx, parts::TITLE_H + 2.0, &[(Btn::new(tr("Pin to sidebar")).icon(&icons::PIN), Hit::PinHere)]);
        }
        let sub = Self::count_text(self.list.len());
        c.page_title(x, parts::TITLE_H, bx - x - 12.0, &title, &sub);
        if let Page::Folder(d) | Page::Pin(d) = &self.page {
            let w = c.text_width(&sub, Font::Body);
            let r = rect(x + w + 8.0, parts::TITLE_H + 35.0, bx - x - w - 20.0, 20.0);
            c.text(&format!("· {}", d.display()), r, Font::Body, self.pal.t3, Align::Left);
        }
    }

    fn paint_grid_page(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let p = self.pal.clone();
        let x0 = SIDEBAR_W + PAGE_PAD;
        let gw = (cx.w - x0 - RAIL_W - 16.0).max(200.0);
        let pinned = matches!(self.page, Page::Pin(_));
        let gy = if pinned { GRID_Y_PIN } else { GRID_Y };
        self.paint_grid_title(c, x0, cx.w - PAGE_PAD);
        if pinned {
            self.paint_pin_bar(c, x0, 108.0, cx.w - PAGE_PAD - x0);
        }
        if self.list.is_empty() {
            self.paint_empty(c, rect(SIDEBAR_W, gy, cx.w - SIDEBAR_W, cx.h - gy));
            return;
        }
        if (self.rows_w - gw).abs() > 0.5 {
            self.layout(gw);
        }
        self.view_h = cx.h - gy;
        self.scroll_step();
        let area = rect(x0 - 3.0, gy, gw + 6.0, self.view_h);
        let (top, bottom) = (self.scroll, self.scroll + self.view_h);
        // what to have ready: a screen above and below
        let (pre_top, pre_bottom) = (top - self.view_h, bottom + self.view_h);
        let first = self.rows.partition_point(|r| r.bottom() < pre_top);
        let rows: Vec<Row> = self.rows[first..].iter().take_while(|r| r.y() <= pre_bottom).cloned().collect();
        let tiles = |r: &Row| if let Row::Tiles { first, count, .. } = r { *first..first + count } else { 0..0 };
        {
            let mut want = self.wanted.lock().unwrap();
            want.clear();
            want.extend(rows.iter().flat_map(tiles).map(|k| self.item(self.list[k]).key()));
        }
        // asked first, served last: the screens around, then what is seen
        for r in rows.iter().filter(|r| r.bottom() < top || r.y() > bottom) {
            for k in tiles(r) {
                let idx = self.list[k];
                let key = self.item(idx).key();
                if !self.bitmaps.has(key) && !self.thumb_px.contains_key(&key) {
                    self.request_thumb(idx);
                }
            }
        }
        self.stop = self.tab_stop();
        c.clip(area);
        for r in rows.iter().filter(|r| r.bottom() >= top && r.y() <= bottom) {
            let y = gy + r.y() - self.scroll;
            match r {
                Row::Head { title, n, .. } => {
                    let tw = c.text_width(title, Font::Large);
                    c.text(title, rect(x0, y + 12.0, gw, 28.0), Font::Large, p.t1, Align::Left);
                    c.text(&Self::count_text(*n), rect(x0 + tw + 10.0, y + 13.0, 200.0, 28.0), Font::Small, p.t3, Align::Left);
                }
                Row::Tiles { h, .. } => {
                    for k in tiles(r) {
                        let (x, w) = self.places[k];
                        self.paint_tile(c, k, rect(x0 + x, y, w, *h), area);
                    }
                }
            }
        }
        c.unclip();
        self.paint_rail(c, rect(cx.w - RAIL_W - 4.0, gy, RAIL_W, self.view_h));
    }

    fn paint_tile(&mut self, c: &mut Canvas, k: usize, cell: Rect, area: Rect) {
        let p = self.pal.clone();
        let idx = self.list[k];
        let it = self.item(idx).clone();
        let key = it.key();
        let hit = Hit::Tile(k);
        let ids = [Hit::Tile(k), Hit::Pick(k), Hit::TileFav(k)];
        let hot = ids.iter().any(|h| self.hovered(h)) && self.menu.is_none();
        let (picked, picking) = (self.sel.contains(&it.path), !self.sel.is_empty());
        let k_hot = c.ease(&("tile", k), 0, hot as u8 as f32, 0.12);
        // what is selected steps back a little, on a ground of the accent
        let r = if picked { cell.inset(7.0) } else { cell };
        c.list_row(cell, &files::name(&it.path), St { on: picked, ..St::default() }, self.stop == Some(k), &hit);
        match self.thumb_bitmap(c, key) {
            Some(b) => {
                let turns = self.store.rotation(&it.path);
                draw::cover(c, &b, r, turns, TILE_R, if it.away { 0.4 } else { 1.0 });
            }
            None => {
                if self.thumbs.get(&key) == Some(&Thumb::Failed) {
                    self.paint_no_picture(c, r, if it.video { &ic::VIDEO } else { &ic::PHOTOS });
                } else {
                    c.fill_round(r, TILE_R, p.tile);
                    self.request_thumb(idx);
                }
            }
        }
        if it.away {
            c.tip(cell, tr("Its folder can't be reached right now."), &hit);
        }
        if k_hot > 0.0 {
            c.stroke_round(r.inset(-2.0), TILE_R + 2.0, p.accent.fade(k_hot), 2.0);
        }
        let vis = cell.intersect(&area);
        if vis.is_empty() {
            return;
        }
        self.hits.add(vis, hit);
        if it.video {
            let dur = self.durs.get(&key).copied().filter(|d| *d > 0.0).map(library::clock);
            let w = 26.0 + dur.as_ref().map_or(0.0, |d| c.text_width(d, Font::SmallBold) + 6.0);
            let b = rect(r.x + 7.0, r.bottom() - 29.0, w, 22.0);
            c.fill_round(b, 11.0, BLACK.fade(0.6));
            c.icon_fill(&ic::PLAY, rect(b.x + 6.0, b.y + 5.0, 12.0, 12.0), WHITE);
            if let Some(d) = dur {
                c.text(&d, rect(b.x + 22.0, b.y, w - 24.0, 22.0), Font::SmallBold, WHITE, Align::Left);
            }
        }
        // the star, top right: gold on a favorite, offered under the pointer
        let fav = self.store.is_favorite(&it.path);
        if fav || (hot && !picking) {
            let q = rect(r.right() - 31.0, r.y + 7.0, 24.0, 24.0);
            let over = self.hovered(&ids[2]);
            c.fill_round(q, 12.0, BLACK.fade(if over { 0.75 } else { 0.5 }));
            if fav {
                c.icon_fill(&icons::STAR, q.centered(14.0, 14.0), p.accent);
            } else {
                c.icon(&icons::STAR, q.centered(14.0, 14.0), WHITE);
            }
            if hot && !picking {
                c.tip(q, tr(if fav { "Remove from favorites" } else { "Add to favorites" }), &ids[2]);
                self.hits.add(q.intersect(&area), ids[2].clone());
            }
        }
        // the tick, top left
        if picked || picking || hot {
            let q = rect(r.x + 7.0, r.y + 7.0, 24.0, 24.0);
            let over = self.hovered(&ids[1]);
            if picked {
                c.fill_round(q, 12.0, p.accent);
                c.icon_stroke(&icons::CHECK, q.centered(14.0, 14.0), plume_ui::parts::ink_on(p.accent), 2.4);
            } else {
                c.fill_round(q, 12.0, BLACK.fade(if over { 0.6 } else { 0.35 }));
                c.stroke_round(q.inset(2.0), 10.0, WHITE.fade(if over { 1.0 } else { 0.85 }), 1.6);
            }
            if !picked {
                c.tip(q, tr("Select"), &ids[1]);
            }
            self.hits.add(q.inset(-4.0).intersect(&area), ids[1].clone());
        }
    }

    /// In place of a picture that cannot be read: what it is, on a soft tint of the accent.
    fn paint_no_picture(&self, c: &mut Canvas, r: Rect, icon: &Icon) {
        let s = (r.w.min(r.h) * 0.26).clamp(14.0, 34.0);
        c.fill_round(r, TILE_R, self.pal.accent.fade(if self.pal.dark { 0.14 } else { 0.18 }));
        c.icon(icon, r.centered(s, s), plume_ui::parts::readable(self.pal.accent, if self.pal.dark { Color::hex(0x2a2412) } else { Color::hex(0xfbf3dc) }));
    }

    // ───────────────────────── empty pages, folders ─────────────────────────

    fn paint_empty(&mut self, c: &mut Canvas, r: Rect) {
        if (self.scanning.is_some() && self.lib.is_empty()) || (matches!(self.page, Page::Pin(_)) && self.pin_scanning.is_some()) {
            c.text(tr("Looking for photos and videos…"), rect(r.x, r.y + r.h * 0.4, r.w, 24.0), Font::Title, self.pal.t2, Align::Center);
            return;
        }
        let (icon, title, words, button): (&Icon, &str, &str, Option<(&str, Hit)>) = if self.searching() {
            let words = tr("Try a name, a folder, a year, a month, a camera or a place.");
            (&icons::SEARCH, tr("Nothing found"), words, Some((tr("Clear the search"), Hit::SearchClear)))
        } else if let Some(pin) = self.current_pin() {
            let all = pin.show == "all";
            let words = if all { tr("This folder has no photos or videos.") } else { tr("Nothing matches this filter in this folder.") };
            let button = if !all { Some((tr("Show all"), Hit::Show("all"))) } else { (!pin.subfolders).then(|| (tr("Include subfolders"), Hit::Subfolders)) };
            (&icons::FOLDER, tr("Nothing to show here"), words, button)
        } else {
            let add = Some((tr("Add a folder"), Hit::EmptyAdd));
            let words = tr("Add a folder to see its photos and videos here.");
            match self.page {
                Page::Favorites => (&icons::STAR, tr("No favorites yet"), tr("Press the star on a photo or a video to find it here."), None),
                Page::Videos if !self.lib.is_empty() => (&ic::VIDEO, tr("No videos yet"), words, add),
                _ => (&ic::PHOTOS, tr("No photos or videos yet"), words, add),
            }
        };
        let y = c.empty(r, icon, title, words);
        if let Some((label, hit)) = button {
            let b = Btn::new(label).primary();
            let w = c.btn_w(&b);
            self.button(c, rect(r.x + (r.w - w) / 2.0, y, w, BTN_H), &b, hit);
        }
    }

    fn paint_folders(&mut self, c: &mut Canvas, cx: &PaintCx) {
        let p = self.pal.clone();
        let x0 = SIDEBAR_W + PAGE_PAD;
        let gw = (cx.w - x0 - PAGE_PAD).max(200.0);
        let n = self.folders.len();
        let sub = if n == 1 { tr("1 folder").to_string() } else { fill(tr("{n} folders"), &[&group(n)]) };
        c.page_title(x0, parts::TITLE_H, gw - 140.0, tr("Folders"), &sub);
        if self.folders.is_empty() {
            self.paint_empty(c, rect(SIDEBAR_W, GRID_Y, cx.w - SIDEBAR_W, cx.h - GRID_Y));
            return;
        }
        let gap = 16.0;
        let cols = (((gw + gap) / (230.0 + gap)).floor() as usize).max(1);
        let cw = (gw - gap * (cols as f32 - 1.0)) / cols as f32;
        let ph = (cw * 0.62).round();
        let ch = ph + 62.0;
        self.content_h = n.div_ceil(cols) as f32 * (ch + gap) + 24.0;
        self.view_h = cx.h - GRID_Y;
        self.scroll_step();
        let area = rect(x0 - 3.0, GRID_Y, gw + 6.0, self.view_h);
        {
            // the four newest pictures of each folder
            let mut want = self.wanted.lock().unwrap();
            want.clear();
            want.extend(self.folders.iter().flat_map(|(_, items)| items.iter().take(4)).map(|&i| self.lib[i].key()));
        }
        c.clip(area);
        for i in 0..n {
            let y = GRID_Y + 3.0 + (i / cols) as f32 * (ch + gap) - self.scroll;
            if y > cx.h || y + ch < GRID_Y {
                continue;
            }
            let r = rect(x0 + (i % cols) as f32 * (cw + gap), y, cw, ch);
            let hit = Hit::FolderCard(i);
            let (dir, items) = self.folders[i].clone();
            let name = folder_name(&dir);
            c.card_pick(r, &name, self.st(&hit), &hit);
            // one large picture and up to three small ones beside it
            let img = rect(r.x + 8.0, r.y + 8.0, r.w - 16.0, ph - 8.0);
            let small = if items.len() >= 4 { ((img.h - 2.0 * GAP) / 3.0).round() } else { 0.0 };
            let big = rect(img.x, img.y, img.w - if small > 0.0 { small * 1.25 + GAP } else { 0.0 }, img.h);
            for (k, &it) in items.iter().take(if small > 0.0 { 4 } else { 1 }).enumerate() {
                let q = if k == 0 { big } else { rect(big.right() + GAP, img.y + (k - 1) as f32 * (small + GAP), small * 1.25, small) };
                let key = self.lib[it].key();
                match self.thumb_bitmap(c, key) {
                    Some(b) => draw::cover(c, &b, q, self.store.rotation(&self.lib[it].path), TILE_R, 1.0),
                    None if self.thumbs.get(&key) == Some(&Thumb::Failed) => {
                        self.paint_no_picture(c, q, if self.lib[it].video { &ic::VIDEO } else { &ic::PHOTOS });
                    }
                    None => {
                        c.fill_round(q, TILE_R, p.tile);
                        self.request_thumb(it);
                    }
                }
            }
            c.text(&name, rect(r.x + 14.0, img.bottom() + 9.0, r.w - 28.0, 20.0), Font::BodyBold, p.t1, Align::Left);
            c.text(&Self::count_text(items.len()), rect(r.x + 14.0, img.bottom() + 29.0, r.w - 28.0, 18.0), Font::Small, p.t3, Align::Left);
            let vis = r.intersect(&area);
            if !vis.is_empty() {
                self.hits.add(vis, hit);
            }
        }
        c.unclip();
        self.paint_scrollbar(c, rect(cx.w - 20.0, GRID_Y, 20.0, self.view_h));
    }

    // ───────────────────────── over everything ─────────────────────────

    fn paint_menu(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(menu) = self.menu.clone() else { return };
        let items: Vec<MenuItem> = menu
            .items
            .iter()
            .map(|(label, on, act)| {
                let (icon, keys): (Option<&Icon>, &str) = match act {
                    MenuAct::Copy(_) => (Some(&icons::COPY), "Ctrl+C"),
                    MenuAct::Delete(_) => (Some(&icons::TRASH), ""),
                    MenuAct::Favorite(_) => (Some(&icons::STAR), ""),
                    MenuAct::Rename(_) => (Some(&icons::PENCIL), ""),
                    MenuAct::PinPath(_) | MenuAct::Unpin(_) => (Some(&icons::PIN), ""),
                    MenuAct::Explorer(_) | MenuAct::ExplorerPath(_) => (Some(&icons::FOLDER), ""),
                    _ => (None, ""),
                };
                MenuItem { icon, keys, ticked: *on, danger: matches!(act, MenuAct::Delete(_)), ..MenuItem::new(label) }
            })
            .collect();
        let ids: Vec<Hit> = (0..items.len()).map(Hit::Menu).collect();
        let hot = ids.iter().position(|h| self.hovered(h));
        let a = menu.anchor;
        let at = if menu.up { pt(a.x, a.y - 6.0) } else { pt(a.x, a.bottom() + if a.w > 1.0 { 4.0 } else { 0.0 }) };
        let (mw, mh) = c.menu_size(&items);
        // (over the player's button there is always room: the menu opens upward)
        let at = if menu.up && at.y + mh <= h - 8.0 { pt(at.x, at.y - mh) } else { at };
        let at = if menu.up { pt(at.x + a.w / 2.0 - mw / 2.0, at.y) } else { at };
        for (r, id) in c.menu(at, (w, h), &items, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
    }

    /// The frame of a question: a title, words, and its answers from the left to the main one on the right.
    fn question(&mut self, c: &mut Canvas, (w, h): (f32, f32), title: &str, words: &str, answers: &[(Btn, Hit)], id: &'static str) {
        let p = self.pal.clone();
        let sw = 480.0f32.min(w - 48.0);
        let th = c.text_height(words, sw - 48.0, Font::Body);
        let sh = 24.0 + 26.0 + 10.0 + th + 24.0 + BTN_H + 20.0;
        let r = c.sheet(w, h, sw, sh, &id);
        self.hits.add(rect(0.0, 0.0, w, h), Hit::AskScrim);
        c.text(title, rect(r.x + 24.0, r.y + 22.0, sw - 48.0, 26.0), Font::Large, p.t1, Align::Left);
        c.text_block(words, rect(r.x + 24.0, r.y + 58.0, sw - 48.0, th), Font::Body, p.t2);
        self.buttons_right(c, r.right() - 24.0, r.bottom() - 20.0 - BTN_H, answers);
    }

    /// "Rotate the file itself?": what the file would lose, and three answers.
    fn paint_ask(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(a) = self.ask.clone() else { return };
        let (title, text) = super::rotate_question(&a);
        let answers = [
            (Btn::new(tr("Rewrite anyway")), Hit::Ask(2)),
            (Btn::new(tr("Cancel")), Hit::Ask(0)),
            (Btn::new(tr("In Plume Media only")).primary(), Hit::Ask(1)),
        ];
        self.question(c, (w, h), &title, &text, &answers, "ask");
    }

    /// "Move to the Recycle Bin?"
    fn paint_delete(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(list) = &self.deleting else { return };
        let words = match list.as_slice() {
            [one] => files::name(one),
            many => Self::count_text(many.len()),
        };
        let words = format!("{words}\n{}", tr("Until you empty it, the Recycle Bin can give everything back."));
        let answers = [(Btn::new(tr("Cancel")), Hit::Delete(false)), (Btn::new(tr("Move to the Recycle Bin")).tone(Tone::Danger), Hit::Delete(true))];
        self.question(c, (w, h), tr("Move to the Recycle Bin?"), &words, &answers, "delete");
    }

    fn paint_toast(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some((text, _)) = self.toast.clone() else { return };
        // (over the controls of a video, the strip of a photo; at the top when subtitles have their place below)
        let bottom = if self.video().is_some_and(|v| v.sub.is_some()) {
            (h - super::TOP_H - 76.0).max(0.0)
        } else if self.video().is_some() {
            96.0
        } else if self.strip_shown() {
            super::STRIP_H
        } else {
            0.0
        };
        c.toast(w, h - bottom, None, &text, &"toast");
    }
}

/// The name of a folder (its whole path for a drive).
pub fn folder_name(d: &std::path::Path) -> String {
    d.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| d.display().to_string())
}

/// 12345 → "12,345" (English) or "12 345" (French).
pub fn group(n: usize) -> String {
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

#[cfg(test)]
mod tests {
    #[test]
    fn grouping() {
        let _l = crate::i18n::TEST_LOCK.lock();
        crate::i18n::set("en");
        assert_eq!(super::group(1234567), "1,234,567");
        assert_eq!(super::group(12), "12");
    }
}
