//! The frame of the window: sidebar, top bar, player bar, side panel, menus, dialogs and messages.

use super::{
    App, Hit, ImportStage, Modal, PANEL_W, PLAYER_H, Panel, SIDEBAR_SMALL, SIDEBAR_W, TOP_H, View,
    anim::ramp,
    draw::{self, ic},
    liquid::{Pane, scaled_from, squeeze},
};
use crate::{
    art,
    i18n::{fill, tr},
    library::clock,
};
use plume_ui::{Align, Canvas, Color, EditStyle, Font, PaintCx, Rect, icons, icons::Icon, m, rect};
use windows_numerics::Matrix3x2;

impl App {
    pub fn hovered(&self, h: &Hit) -> bool {
        self.hover.as_ref() == Some(h)
    }

    pub fn sidebar_w(&self) -> f32 {
        if self.set.sidebar_small { SIDEBAR_SMALL } else { SIDEBAR_W }
    }

    /// A cover (or its placeholder while it arrives).
    pub fn cover(&mut self, c: &mut Canvas, src: Option<&str>, r: Rect, radius: f32, px: u32) {
        let p = self.pal.clone();
        if let Some(s) = src {
            if let Some(path) = art::cached(s) {
                let key = art::key(s) ^ (px as u64) << 48;
                self.drawn.push(key);
                let wic = self.wic.clone();
                draw::image_fill(c, key, r, radius, 1.0, || art::decode_file(&wic, &path, px));
                return;
            }
            self.request_cover(s);
        }
        c.fill_round(r, radius, p.solid2);
        let s = (r.w * 0.4).min(48.0);
        c.icon(&ic::NOTE, rect(r.x + (r.w - s) / 2.0, r.y + (r.h - s) / 2.0, s, s), p.t3);
    }

    /// A cover without round corners, already in the cache (nothing is asked).
    pub fn cover_plain(&mut self, c: &mut Canvas, src: &str, r: Rect, px: u32, opacity: f32) {
        match art::cached(src) {
            Some(path) => {
                let key = art::key(src) ^ (px as u64) << 48;
                self.drawn.push(key);
                let wic = self.wic.clone();
                c.image(key, r, opacity, || art::decode_file(&wic, &path, px));
            }
            None => {
                c.fill(r, self.pal.solid2.fade(opacity));
                let s = (r.w * 0.4).min(48.0);
                c.icon(&ic::NOTE, r.centered(s, s), self.pal.t3.fade(opacity));
            }
        }
    }

    pub fn icon_btn(&mut self, c: &mut Canvas, icon: &Icon, r: Rect, hit: Hit, color: Color) {
        let hot = self.hovered(&hit);
        // over "Now playing", always white
        let hot_ink = if self.over_now { Color::hex(0xffffff) } else { self.pal.t1 };
        // (pressed with the glass on: squeezed like jelly)
        let k = self.squish(&hit);
        if hot {
            let q = squeeze(r, k);
            c.fill_round(q, q.h / 2.0, hot_ink.fade(0.08));
        }
        let s = (r.w * 0.5 * (k.0 * k.1).sqrt()).round();
        let ink = if hot { hot_ink } else { color };
        c.icon(icon, rect(r.x + (r.w - s) / 2.0, r.y + (r.h - s) / 2.0, s, s), ink);
        self.hits.add(r, hit);
    }

    pub fn icon_fill_btn(&mut self, c: &mut Canvas, icon: &Icon, r: Rect, hit: Hit, color: Color) {
        let k = self.squish(&hit);
        let s = (r.w * 0.5 * (k.0 * k.1).sqrt()).round();
        c.icon_fill(icon, rect(r.x + (r.w - s) / 2.0, r.y + (r.h - s) / 2.0, s, s), color);
        self.hits.add(r, hit);
    }

    /// A round button: primary (accent) or quiet.
    pub fn pill(&mut self, c: &mut Canvas, r: Rect, label: &str, primary: bool, hit: Hit) {
        let p = self.pal.clone();
        let hot = self.hovered(&hit);
        let fill = if primary {
            if hot { p.accent.mix(Color::hex(0xffffff), 0.12) } else { p.accent }
        } else if hot {
            p.fill2
        } else {
            p.fill
        };
        let q = squeeze(r, self.squish(&hit));
        c.fill_round(q, q.h / 2.0, fill);
        c.text(label, r, Font::BodyBold, if primary { p.on_accent } else { p.t1 }, Align::Center);
        self.hits.add(r, hit);
    }

    /// A horizontal slider (0..1); returns nothing, the drag does the rest.
    pub fn slider(&mut self, c: &mut Canvas, r: Rect, v: f32, hit: Hit, on: Color) {
        let p = self.pal.clone();
        let hot = self.hovered(&hit) || self.drag.is_some() && self.pressed.as_ref() == Some(&hit);
        let y = r.y + r.h / 2.0;
        let track = rect(r.x, y - 2.0, r.w, 4.0);
        let ink = if self.over_now { Color::hex(0xffffff) } else { p.t1 };
        c.fill_round(track, 2.0, ink.fade(0.18));
        let w = r.w * v.clamp(0.0, 1.0);
        c.fill_round(rect(r.x, y - 2.0, w, 4.0), 2.0, if hot { on } else { ink.fade(0.85) });
        if hot {
            c.fill_round(rect(r.x + w - 6.0, y - 6.0, 12.0, 12.0), 6.0, Color::hex(0xffffff));
        }
        self.hits.add(r, hit);
    }

    pub fn paint_all(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let p = self.pal.clone();
        self.hits.clear();
        #[cfg(feature = "test-hook")]
        self.laid.clear();
        c.clear(p.bg);
        if self.set.glass {
            self.liquid_frame();
        }
        let (w, h) = (cx.w, cx.h);
        self.win_w = w;
        self.win_h = h;
        // smooth scrolling
        let k = if self.reduced() { 1.0 } else { 0.28 };
        self.scroll += (self.scroll_to - self.scroll) * k;
        if (self.scroll - self.scroll_to).abs() < 0.5 {
            self.scroll = self.scroll_to;
        }
        self.now_p.step();
        self.side_p.step();
        self.upload_art(c);
        // a crossfade of the songs: how far the sound is, for everything drawn in this image
        self.cross_frame();
        #[cfg(feature = "test-hook")]
        self.xf_frame_begin();
        // "Now playing" hides the rest once its background is opaque
        let hidden = self.now_p.x >= if self.reduced() { 1.0 } else { 0.62 };
        if !self.now_p.moving() {
            self.snap = None;
        }
        match &self.snap {
            // on the way: the window as it was when the movement began (nothing to lay out again)
            Some(s) if s.size == (w, h) => {
                if !hidden {
                    let bmp = s.bmp.clone();
                    draw::bitmap(c, &bmp, rect(0.0, 0.0, w, h));
                }
                for (r, hit) in s.hits.clone() {
                    self.hits.add(r, hit);
                }
            }
            _ if !hidden || self.now_p.moving() => {
                self.paint_main(c, cx, w, h);
                if self.now_p.moving()
                    && let Some(bmp) = draw::snapshot(c)
                {
                    self.snap = Some(super::Snap { bmp, hits: self.hits.iter().cloned().collect(), size: (w, h) });
                }
            }
            _ => {}
        }
        if self.now_shown() {
            // only one of the two answers clicks
            let main = std::mem::take(&mut self.hits);
            self.over_now = true;
            self.paint_now(c, w, h);
            self.over_now = false;
            if self.now_open {
                self.paint_caption(c, w, cx, true);
            } else {
                self.hits = main;
                self.paint_caption(c, w, cx, self.now_p.x > 0.5);
                // a click on the cover on its way back opens it again
                if let Some(r) = self.now_cover_rect {
                    self.hits.add(r, Hit::NowOpen);
                }
            }
        }
        // the glass of menus, dialogs and messages bends all that is under them
        if self.set.glass && (self.menu.is_some() || self.modal.is_some() || self.toast.is_some()) {
            self.glass_copy(c, Pane::Menu);
        }
        self.paint_menu(c, w, h);
        let field = self.paint_modal(c, w, h);
        self.paint_drag_chip(c, w, h);
        self.paint_queue_chip(c, w, h);
        self.paint_toast(c, w, h);
        self.place_edit(field);
        self.after_paint();
    }

    /// The window without "Now playing" over it.
    fn paint_main(&mut self, c: &mut Canvas, cx: &mut PaintCx, w: f32, h: f32) {
        let glass = self.set.glass;
        if glass {
            self.paint_ambient(c, rect(0.0, 0.0, w, h));
        }
        if self.set.gif_everywhere {
            self.paint_gif(c, rect(0.0, 0.0, w, h), 0.18);
        }
        let sw = self.sidebar_w();
        let pw = if self.panel.is_some() && w > 980.0 { PANEL_W } else { 0.0 };
        let side = rect(0.0, 0.0, sw, h - PLAYER_H);
        let page = rect(sw, 0.0, w - sw - pw, h - PLAYER_H);
        self.paint_page(c, page);
        // the bars and panels bend the page and the background under them
        if glass {
            self.glass_copy(c, Pane::Chrome);
        }
        self.paint_top(c, page);
        if pw > 0.0 {
            let panel = rect(w - pw, 0.0, pw, h - PLAYER_H);
            self.paint_panel(c, panel);
        }
        self.paint_sidebar(c, side);
        self.paint_bar(c, rect(0.0, h - PLAYER_H, w, PLAYER_H));
        if !self.now_open {
            self.paint_caption(c, w, cx, false);
        }
    }

    /// The single text field of the window: in the search box, or in the open dialog.
    fn place_edit(&mut self, modal_field: Option<Rect>) {
        let p = self.pal.clone();
        let want = match self.edit_for {
            Some("modal") => modal_field.map(|r| (r, self.modal_text.clone(), p.fill.over(p.solid))),
            Some(f @ ("share_desc" | "share_by")) => modal_field.map(|r| (r, self.share_text(f), p.fill.over(p.solid))),
            // (the very colour the focused search pill is filled with in `paint_top`: any other shows as a rectangle in it)
            Some("search") if !self.now_open && self.modal.is_none() => self.search_rect.map(|r| (r, self.query.clone(), Self::search_fill(&p, true))),
            _ => None,
        };
        match want {
            Some((r, text, bg)) => {
                let inner = rect(r.x + 40.0, r.y + 6.0, r.w - 52.0, r.h - 12.0);
                if self.edit_shown != self.edit_for {
                    let style = EditStyle {
                        fg: p.t1,
                        bg,
                        size: 14.0,
                        select: Some((0, text.encode_utf16().count())),
                        placeholder: String::new(),
                        password: false,
                        multiline: false,
                    };
                    self.win.edit_show(inner, &text, &style);
                    self.win.edit_focus();
                    self.edit_shown = self.edit_for;
                } else {
                    self.win.edit_place(inner);
                }
            }
            None => {
                if self.edit_shown.is_some() {
                    self.win.edit_hide();
                    self.edit_shown = None;
                }
            }
        }
    }

    fn paint_caption(&mut self, c: &mut Canvas, w: f32, cx: &PaintCx, over: bool) {
        let p = self.pal.clone();
        let cap_x = w - 3.0 * m::CAPTION_W;
        let glyphs = [(Hit::Min, '\u{E921}'), (Hit::Max, if cx.maximized { '\u{E923}' } else { '\u{E922}' }), (Hit::Close, '\u{E8BB}')];
        for (k, (id, glyph)) in glyphs.into_iter().enumerate() {
            let r = rect(cap_x + k as f32 * m::CAPTION_W, 0.0, m::CAPTION_W, 34.0);
            let hot = self.hovered(&id) || self.pressed.as_ref() == Some(&id);
            if hot {
                c.fill(r, if id == Hit::Close { p.close_hover } else { p.t1.fade(0.1) });
            }
            let ink = if id == Hit::Close && hot {
                Color::hex(0xffffff)
            } else if over {
                Color::hex(0xffffff).fade(0.85)
            } else {
                p.t2
            };
            c.glyph(glyph, r, ink);
            self.hits.add(r, id);
        }
    }

    fn paint_sidebar(&mut self, c: &mut Canvas, r: Rect) {
        let p = self.pal.clone();
        if self.set.glass {
            self.glass_pane(c, rect(r.x + 8.0, r.y + 8.0, r.w - 12.0, r.h - 12.0), 22.0, Pane::Chrome);
        } else {
            c.fill(r, p.side);
        }
        let small = self.set.sidebar_small;
        // the name
        let logo = rect(r.x + 18.0, 18.0, 30.0, 30.0);
        let wic = self.wic.clone();
        c.image(7, logo, 1.0, || art::decode_bytes(&wic, crate::LOGO, 64));
        if !small {
            draw::text(c, "Plume Music", rect(r.x + 58.0, 16.0, r.w - 100.0, 34.0), 18.0, 700, p.t1, Align::Left);
        }
        let tb = if small { rect(r.x + 22.0, 58.0, 32.0, 28.0) } else { rect(r.right() - 44.0, 19.0, 28.0, 28.0) };
        self.icon_btn(c, &icons::SIDEBAR, tb, Hit::SidebarToggle, p.t3);
        let mut y = if small { 96.0 } else { 70.0 };
        // all below the name, Settings aside, scrolls under the wheel (mod.rs `wheel`): every playlist can be reached,
        // however many, the smallest window included (before, the playlists past the room could not be)
        let top = y;
        let bottom = r.bottom() - 52.0;
        let room = rect(r.x, top, r.w, (bottom - top).max(0.0));
        let content = 8.0 * 40.0 + if small { 36.0 } else { 30.0 + 32.0 } + 22.0 + self.lib.playlists.len() as f32 * 54.0;
        self.side_room = room;
        self.side_max = (content - room.h).max(0.0);
        self.side_scroll = self.side_scroll.clamp(0.0, self.side_max);
        // what shows of a row (only that answers clicks: not the name above, nor Settings below)
        let part = |row: Rect| {
            let (t, b) = (row.y.max(top), row.bottom().min(bottom));
            (b > t).then(|| rect(row.x, t, row.w, b - t))
        };
        let whole = |b: Rect| b.y >= top - 0.5 && b.bottom() <= bottom + 0.5;
        c.clip(room);
        y -= self.side_scroll;
        let navs: [(&Icon, &str, View); 8] = [
            (&icons::HOME, tr("Home"), View::Home),
            (&icons::SEARCH, tr("Search"), View::Search),
            (&ic::RECAP, tr("Recap"), View::Recap),
            (&ic::NOTE, tr("Songs"), View::Songs),
            (&ic::ALBUM, tr("Albums"), View::Albums),
            (&ic::MIC, tr("Artists"), View::Artists),
            (&ic::HEART, tr("Liked songs"), View::Liked),
            (&ic::DOWNLOAD, tr("Downloads"), View::Downloads),
        ];
        for (i, (icon, label, v)) in navs.into_iter().enumerate() {
            if i == 3 && !small {
                c.text(tr("Library"), rect(r.x + 22.0, y + 6.0, r.w - 40.0, 22.0), Font::SmallBold, p.t3, Align::Left);
                y += 30.0;
            }
            let row = rect(r.x + 10.0, y, r.w - 20.0, 38.0);
            let active = self.view == v;
            let hit = Hit::Nav(v);
            if active {
                c.fill_round(row, 9.0, p.t1.fade(0.1));
            } else if self.hovered(&hit) {
                c.fill_round(row, 9.0, p.t1.fade(0.05));
            }
            let ink = if active { p.t1 } else { p.t2 };
            let ix = if small { row.x + (row.w - 20.0) / 2.0 } else { row.x + 12.0 };
            if active && icon.name == ic::HEART.name {
                c.icon_fill(icon, rect(ix, row.y + 9.0, 20.0, 20.0), p.accent);
            } else {
                c.icon(icon, rect(ix, row.y + 9.0, 20.0, 20.0), if active { p.accent } else { ink });
            }
            if !small {
                c.text(label, rect(row.x + 44.0, row.y, row.w - 50.0, row.h), if active { Font::BodyBold } else { Font::Body }, ink, Align::Left);
            }
            if let Some(shown) = part(row) {
                self.hits.add(shown, hit);
            }
            y += 40.0;
        }
        // playlists
        y += 10.0;
        c.hline(r.x + 18.0, y, r.w - 36.0, p.line);
        y += 12.0;
        if !small {
            if whole(rect(r.x, y - 1.0, r.w, 28.0)) {
                c.text(tr("Playlists"), rect(r.x + 22.0, y, r.w - 110.0, 26.0), Font::SmallBold, p.t3, Align::Left);
                self.icon_btn(c, &ic::IMPORT, rect(r.right() - 74.0, y - 1.0, 28.0, 28.0), Hit::ImportOpen, p.t2);
                self.icon_btn(c, &icons::PLUS, rect(r.right() - 42.0, y - 1.0, 28.0, 28.0), Hit::NewPlaylist, p.t2);
            }
            y += 32.0;
        } else {
            if whole(rect(r.x, y, r.w, 30.0)) {
                self.icon_btn(c, &icons::PLUS, rect(r.x + 22.0, y, 32.0, 30.0), Hit::NewPlaylist, p.t2);
            }
            y += 36.0;
        }
        let lists: Vec<(String, String, usize, Option<String>)> = self
            .lib
            .playlists
            .iter()
            .map(|pl| {
                let cover = pl.cover.clone().or_else(|| pl.tracks.first().and_then(|k| self.lib.tracks.get(k)).and_then(art::source));
                (pl.id.clone(), pl.name.clone(), pl.tracks.len(), cover)
            })
            .collect();
        for (id, name, n, cover) in lists {
            if y > bottom {
                break;
            }
            if y + 52.0 < top {
                y += 54.0;
                continue;
            }
            let row = rect(r.x + 10.0, y, r.w - 20.0, 52.0);
            let hit = Hit::NavPlaylist(id.clone());
            let active = self.view == View::Playlist(id.clone());
            if active {
                c.fill_round(row, 9.0, p.t1.fade(0.1));
            } else if self.hovered(&hit) {
                c.fill_round(row, 9.0, p.t1.fade(0.05));
            }
            let cx_ = if small { row.x + (row.w - 40.0) / 2.0 } else { row.x + 6.0 };
            self.cover(c, cover.as_deref(), rect(cx_, row.y + 6.0, 40.0, 40.0), 6.0, 96);
            if !small {
                c.text(&name, rect(row.x + 56.0, row.y + 7.0, row.w - 62.0, 20.0), Font::BodyBold, if active { p.accent } else { p.t1 }, Align::Left);
                let sub = if n == 1 { tr("1 song").to_string() } else { fill(tr("{n} songs"), &[&n.to_string()]) };
                c.text(&format!("{} · {}", tr("Playlist"), sub), rect(row.x + 56.0, row.y + 26.0, row.w - 62.0, 18.0), Font::Small, p.t3, Align::Left);
            }
            if let Some(shown) = part(row) {
                self.hits.add(shown, hit);
            }
            y += 54.0;
        }
        c.unclip();
        // settings, at the bottom
        let row = rect(r.x + 10.0, r.bottom() - 48.0, r.w - 20.0, 38.0);
        let hit = Hit::Nav(View::Settings);
        let active = self.view == View::Settings;
        if active || self.hovered(&hit) {
            c.fill_round(row, 9.0, p.t1.fade(if active { 0.1 } else { 0.05 }));
        }
        let ix = if small { row.x + (row.w - 20.0) / 2.0 } else { row.x + 12.0 };
        c.icon(&icons::GEAR, rect(ix, row.y + 9.0, 20.0, 20.0), if active { p.accent } else { p.t2 });
        if !small {
            c.text(tr("Settings"), rect(row.x + 44.0, row.y, row.w - 50.0, row.h), Font::Body, if active { p.t1 } else { p.t2 }, Align::Left);
        }
        self.hits.add(row, hit);
    }

    /// Back, forward and the search box, over the top of the page.
    /// The search pill's fill, opaque. One place for it: the field of Windows shown in the focused pill takes exactly
    /// this colour as its background, so that no rectangle shows inside the pill.
    fn search_fill(p: &super::Pal, focused: bool) -> Color {
        p.t1.fade(if focused { 0.12 } else { 0.08 }).over(p.bg)
    }

    fn paint_top(&mut self, c: &mut Canvas, page: Rect) {
        let p = self.pal.clone();
        let y = 14.0;
        let can_back = !self.back.is_empty();
        let can_fwd = !self.fwd.is_empty();
        let glass = self.set.glass;
        // with the glass: a bar of glass comes in with the first pixels of scrolling, under round panes of glass
        if glass && self.scroll > 0.5 {
            let k = (self.scroll / 48.0).clamp(0.0, 1.0);
            self.glass_pane_with(c, rect(page.x + 10.0, 6.0, page.w - 20.0, TOP_H - 8.0), 24.0, Pane::Chrome, k, None);
        }
        let round = |app: &mut App, c: &mut Canvas, r: Rect| {
            if glass {
                app.glass_pane(c, r, r.h / 2.0, Pane::Pill);
            } else {
                c.fill_round(r, r.h / 2.0, p.bg.fade(0.7));
            }
        };
        let b = rect(page.x + 20.0, y, 34.0, 34.0);
        round(self, c, b);
        self.icon_btn(c, &icons::BACK, b, Hit::Back, if can_back { p.t1 } else { p.t3 });
        let f = rect(page.x + 60.0, y, 34.0, 34.0);
        round(self, c, f);
        self.icon_btn(c, &icons::FORWARD, f, Hit::Forward, if can_fwd { p.t1 } else { p.t3 });
        let sw = (page.w - 300.0).clamp(220.0, 460.0);
        let s = rect(page.x + 108.0, y - 1.0, sw, 36.0);
        let focused = self.edit_for == Some("search");
        // (focused: the field of Windows is in it, solid; glass around it would not match)
        if glass && !focused {
            self.glass_pane(c, s, 18.0, Pane::Pill);
        } else {
            c.fill_round(s, 18.0, Self::search_fill(&p, focused));
        }
        if focused {
            c.stroke_round(s, 18.0, p.t1.fade(0.5), 1.5);
        }
        c.icon(&icons::SEARCH, rect(s.x + 13.0, s.y + 9.0, 18.0, 18.0), p.t2);
        if !focused {
            let (text, ink) = if self.query.is_empty() { (tr("What do you want to listen to?").to_string(), p.t3) } else { (self.query.clone(), p.t1) };
            c.text(&text, rect(s.x + 40.0, s.y, s.w - 52.0, s.h), Font::Body, ink, Align::Left);
        }
        self.search_rect = Some(s);
        self.hits.add(s, Hit::SearchBox);
        // the import button, on the right of the search
        let ir = rect(s.right() + 10.0, y, 34.0, 34.0);
        if ir.right() < page.right() - 150.0 {
            round(self, c, ir);
            self.icon_btn(c, &ic::IMPORT, ir, Hit::ImportOpen, p.t2);
        }
    }

    fn paint_bar(&mut self, c: &mut Canvas, r: Rect) {
        let p = self.pal.clone();
        if self.set.glass {
            self.glass_pane(c, Self::bar_pane(r), 24.0, Pane::Chrome);
        } else {
            c.fill(r, p.bar);
            c.hline(r.x, r.y, r.w, p.line);
        }
        let t = self.current().cloned();
        // left: the song
        let left_w = (r.w * 0.3).clamp(200.0, 380.0);
        if let Some(t) = &t {
            let cr = rect(r.x + 16.0, r.y + 16.0, 60.0, 60.0);
            let src = art::source(t);
            // away while it travels to "Now playing" and back
            if !self.now_shown() || self.reduced() {
                self.cover(c, src.as_deref(), cr, 8.0, 128);
            }
            self.hits.add(cr, Hit::NowOpen);
            let tx = cr.right() + 14.0;
            let tw = left_w - (tx - r.x) - 44.0;
            c.text(&t.title, rect(tx, r.y + 22.0, tw, 22.0), Font::BodyBold, p.t1, Align::Left);
            if self.loading.is_some() {
                c.text(tr("Downloading…"), rect(tx, r.y + 44.0, tw, 20.0), Font::Small, p.t2, Align::Left);
            } else {
                // each artist a link
                self.artist_links(c, &t.artist, &t.key, rect(tx, r.y + 44.0, tw, 20.0), Font::Small, p.t2, p.t1, Align::Left);
            }
            let heart = rect(r.x + left_w - 40.0, r.y + 30.0, 32.0, 32.0);
            if t.liked {
                self.icon_fill_btn(c, &ic::HEART, heart, Hit::LikeNow, p.accent);
            } else {
                self.icon_btn(c, &ic::HEART, heart, Hit::LikeNow, p.t2);
            }
        }
        // middle: the controls and the progress
        let mid = r.x + r.w / 2.0;
        let cy = r.y + 12.0;
        let on = |b: bool| if b { p.accent } else { p.t2 };
        self.icon_btn(c, &ic::SHUFFLE, rect(mid - 112.0, cy + 2.0, 32.0, 32.0), Hit::Shuffle, on(self.set.shuffle));
        if self.set.shuffle {
            c.fill_round(rect(mid - 97.5, cy + 34.0, 3.0, 3.0), 1.5, p.accent);
        }
        self.icon_fill_btn(c, &ic::PREV, rect(mid - 68.0, cy + 2.0, 32.0, 32.0), Hit::Prev, p.t1);
        let pr = rect(mid - 20.0, cy - 2.0, 40.0, 40.0);
        let hot = self.hovered(&Hit::PlayPause);
        let q = squeeze(if hot { pr.inset(-1.5) } else { pr }, self.squish(&Hit::PlayPause));
        c.fill_round(q, q.h.min(q.w) / 2.0, p.t1);
        let busy = self.loading.is_some() || self.st.buffering;
        let icon = if self.st.playing && !busy { &ic::PAUSE } else { &ic::PLAY };
        if busy {
            // a turning arc while the sound arrives
            let a = self.t0.elapsed().as_secs_f32() * 5.0;
            for i in 0..8 {
                let ang = a + i as f32 * 0.785;
                let (x, y) = (pr.x + 20.0 + ang.cos() * 9.0, pr.y + 20.0 + ang.sin() * 9.0);
                c.fill_round(rect(x - 2.0, y - 2.0, 4.0, 4.0), 2.0, p.bg.fade(0.25 + i as f32 * 0.09));
            }
        } else {
            c.icon_fill(icon, rect(pr.x + 11.0, pr.y + 11.0, 18.0, 18.0), p.bg);
        }
        self.hits.add(pr, Hit::PlayPause);
        self.icon_fill_btn(c, &ic::NEXT, rect(mid + 36.0, cy + 2.0, 32.0, 32.0), Hit::Next, p.t1);
        self.icon_btn(c, &ic::REPEAT, rect(mid + 80.0, cy + 2.0, 32.0, 32.0), Hit::Repeat, on(self.set.repeat > 0));
        if self.set.repeat == 2 {
            c.text("1", rect(mid + 101.0, cy + 2.0, 12.0, 12.0), Font::SmallBold, p.accent, Align::Center);
        }
        if self.set.repeat > 0 {
            c.fill_round(rect(mid + 94.5, cy + 34.0, 3.0, 3.0), 1.5, p.accent);
        }
        let bw = if r.w < 1000.0 { (r.w * 0.3).max(240.0) } else { (r.w * 0.38).clamp(260.0, 620.0) };
        // the seek bar leaves room for the buttons at its right, the sleep timer included (before, the timer was
        // left out below 1,440 px wide: the default window had none), but stays 200 wide at the least
        let (step, vw) = if r.w < 1290.0 { (34.0, 86.0) } else { (38.0, 100.0) };
        let (pos, dur) = self.shown_position();
        let label = c.text_width(&clock(dur), Font::Small) + 12.0;
        let timer_x = r.right() - 60.0 - vw - 6.0 * step;
        let bw = bw.min(2.0 * (timer_x - mid - label)).max(200.0);
        let by = r.y + 56.0;
        c.text(&clock(pos), rect(mid - bw / 2.0 - 52.0, by, 44.0, 20.0), Font::Small, p.t3, Align::Right);
        c.text(&clock(dur), rect(mid + bw / 2.0 + 8.0, by, 44.0, 20.0), Font::Small, p.t3, Align::Left);
        let v = if dur > 0.0 { (pos / dur) as f32 } else { 0.0 };
        let accent = p.accent;
        self.slider(c, rect(mid - bw / 2.0, by, bw, 20.0), v, Hit::Seek, accent);
        // right: lyrics, queue, "Play on", volume, full screen
        let mut x = r.right() - 20.0;
        x -= 32.0;
        self.icon_btn(c, &ic::EXPAND, rect(x, r.y + 30.0, 32.0, 32.0), Hit::NowOpen, p.t2);
        // seven buttons: closer when the window is not wide (step and vw above)
        x -= vw + 10.0;
        let vol = self.set.volume;
        self.slider(c, rect(x, r.y + 36.0, vw, 20.0), vol, Hit::Volume, accent);
        x -= step - 2.0;
        let vicon = if vol <= 0.001 { &ic::MUTE } else { &ic::VOLUME };
        self.icon_btn(c, vicon, rect(x, r.y + 30.0, 32.0, 32.0), Hit::Mute, p.t2);
        x -= step;
        // "Play on": lit while the sound goes to an output chosen here
        self.icon_btn(c, &ic::DEVICES, rect(x, r.y + 30.0, 32.0, 32.0), Hit::Outputs, on(!self.st.following && self.st.output.is_some()));
        x -= step;
        let qon = self.panel == Some(Panel::Queue);
        self.icon_btn(c, &ic::QUEUE, rect(x, r.y + 30.0, 32.0, 32.0), Hit::QueueBtn, on(qon));
        x -= step;
        let lon = self.panel == Some(Panel::Lyrics);
        self.icon_btn(c, &ic::LYRICS, rect(x, r.y + 30.0, 32.0, 32.0), Hit::LyricsBtn, on(lon));
        x -= step;
        let jr = rect(x, r.y + 30.0, 32.0, 32.0);
        // (its round only touches the end of the time label when hovered)
        if x > mid + bw / 2.0 + 4.0 {
            self.icon_btn(c, &ic::JAM, jr, Hit::JamBtn, on(self.panel == Some(Panel::Jam) || self.jam.is_some()));
            self.paint_jam_badge(c, jr, p.accent, p.on_accent);
        }
        x -= step;
        let timer_on = self.sleep_at.is_some() || self.sleep_end_of_song;
        // (not on the time at the right of the seek bar, nor on Repeat)
        if x > mid + bw / 2.0 + label - 0.5 && x > mid + 116.0 {
            self.icon_btn(c, &ic::TIMER, rect(x, r.y + 30.0, 32.0, 32.0), Hit::Timer, on(timer_on));
        }
    }

    /// The glass of the player bar (`r`: the bar).
    pub fn bar_pane(r: Rect) -> Rect {
        rect(r.x + 8.0, r.y + 2.0, r.w - 16.0, r.h - 8.0)
    }

    /// Position shown: the dragged one while seeking.
    pub fn shown_position(&self) -> (f64, f64) {
        let dur = if self.st.dur > 0.0 { self.st.dur } else { self.current().map(|t| t.dur).unwrap_or(0.0) };
        if let Some(super::Drag::Seek(v)) = &self.drag {
            return (*v as f64 * dur, dur);
        }
        // in a Jam, a song still on its way (or not to be had here) shows where the others are
        if let Some(t) = self.jam_position() {
            return (t.min(dur.max(t)), dur);
        }
        if self.loading.is_some() || self.cur.is_none() {
            return (0.0, dur);
        }
        (self.st.pos.min(dur.max(self.st.pos)), dur)
    }

    /// How many people are in the Jam, on its button.
    pub fn paint_jam_badge(&mut self, c: &mut Canvas, r: Rect, fill: Color, ink: Color) {
        let Some(n) = self.jam.as_ref().filter(|_| self.in_jam()).map(|j| j.s.sync.people.len().max(1)) else { return };
        let label = n.to_string();
        let w = (c.text_width(&label, Font::SmallBold) + 8.0).max(16.0);
        let b = rect(r.right() - 11.0, r.y - 2.0, w, 16.0);
        c.fill_round(b, 8.0, fill);
        draw::text(c, &label, b, 10.5, 700, ink, Align::Center);
    }

    fn paint_panel(&mut self, c: &mut Canvas, r: Rect) {
        let p = self.pal.clone();
        if self.set.glass {
            self.glass_pane(c, rect(r.x + 4.0, r.y + 8.0, r.w - 12.0, r.h - 12.0), 22.0, Pane::Chrome);
        } else {
            c.fill(r, p.side);
            c.vline(r.x, r.y, r.h, p.line);
        }
        if self.panel == Some(Panel::Jam) {
            self.paint_jam(c, rect(r.x, 52.0, r.w, r.h - 52.0), false);
            return;
        }
        let tabs = [(Panel::Lyrics, tr("Lyrics")), (Panel::Queue, tr("Queue"))];
        let mut x = r.x + 20.0;
        for (tab, label) in tabs {
            let w = c.text_width(label, Font::BodyBold) + 28.0;
            let tr_ = rect(x, 52.0, w, 32.0);
            let active = self.panel == Some(tab);
            c.fill_round(tr_, 16.0, if active { p.t1 } else { p.t1.fade(0.08) });
            c.text(label, tr_, Font::BodyBold, if active { p.bg } else { p.t1 }, Align::Center);
            self.hits.add(tr_, Hit::NowTab(tab));
            x += w + 8.0;
        }
        let body = rect(r.x, 96.0, r.w, r.h - 96.0);
        match self.panel {
            Some(Panel::Lyrics) => self.paint_lyrics(c, body, false),
            Some(Panel::Queue) => self.paint_queue(c, body, false),
            Some(Panel::Jam) | None => {}
        }
    }

    fn paint_menu(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(menu) = &self.menu else { return };
        let p = self.pal.clone();
        // (label, a heading, ticked: the output in use)
        let items: Vec<(String, bool, bool)> =
            menu.items.iter().map(|(l, a)| (l.clone(), matches!(a, super::MenuAct::Header), matches!(a, super::MenuAct::Output(_, true)))).collect();
        let ticks = items.iter().any(|i| i.2);
        let mw = items.iter().map(|(l, _, _)| c.text_width(l, Font::Body)).fold(160.0f32, f32::max) + 44.0 + if ticks { 24.0 } else { 0.0 };
        // a long menu in a small window: closer lines
        let rh = ((h - 28.0) / items.len().max(1) as f32).clamp(22.0, 36.0);
        let mh = items.len() as f32 * rh + 12.0;
        let x = menu.x.min(w - mw - 8.0).max(8.0);
        let y = if menu.y + mh > h - 8.0 { (menu.y - mh).max(8.0) } else { menu.y };
        let box_ = rect(x, y, mw, mh);
        if self.set.glass {
            // it opens like jelly from where it was asked (its top corner, or its bottom one when it goes up)
            let (mx, my) = (menu.x, menu.y);
            let (sx, sy, words) = self.menu_jelly(mx, my);
            let (ax, ay) = (mx.clamp(x, x + mw), if y < my { y + mh } else { y });
            let morph = scaled_from(box_, ax, ay, sx, sy);
            self.glass_pane_with(c, morph, 14.0, Pane::Menu, ramp(sx, 0.6, 0.75), Some((mw, mh)));
            let rt = c.target();
            unsafe { rt.SetTransform(&Matrix3x2 { M11: sx, M12: 0.0, M21: 0.0, M22: sy, M31: ax - ax * sx, M32: ay - ay * sy }) };
            draw::layer(c, box_, words, |c| self.menu_items(c, &items, x, y, mw, rh));
            unsafe { rt.SetTransform(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 }) };
            return;
        }
        c.fill_round(box_.offset(0.0, 6.0).inset(-2.0), 14.0, Color::hex(0).fade(0.25));
        c.fill_round(box_, 12.0, p.solid);
        c.stroke_round(box_, 12.0, p.ring, 1.0);
        self.menu_items(c, &items, x, y, mw, rh);
    }

    fn menu_items(&mut self, c: &mut Canvas, items: &[(String, bool, bool)], x: f32, y: f32, mw: f32, rh: f32) {
        let p = self.pal.clone();
        for (i, (label, header, ticked)) in items.iter().enumerate() {
            let row = rect(x + 6.0, y + 6.0 + i as f32 * rh, mw - 12.0, rh - 2.0);
            if *header {
                c.text(label, rect(row.x + 12.0, row.y, row.w - 20.0, row.h), Font::SmallBold, p.t3, Align::Left);
                continue;
            }
            let hit = Hit::MenuItem(i);
            if self.hovered(&hit) || self.menu_sel == Some(i) {
                c.fill_round(row, 8.0, p.t1.fade(0.08));
            }
            c.text(label, rect(row.x + 12.0, row.y, row.w - 20.0, row.h), Font::Body, p.t1, Align::Left);
            if *ticked {
                c.icon(&icons::CHECK, rect(row.right() - 26.0, row.y + (row.h - 16.0) / 2.0, 16.0, 16.0), p.accent);
            }
            self.hits.add(row, hit);
        }
    }

    /// Dialogs. Returns where the text field goes.
    fn paint_modal(&mut self, c: &mut Canvas, w: f32, h: f32) -> Option<Rect> {
        #[cfg(feature = "test-hook")]
        {
            self.modal_texts = (Vec::new(), Rect::default());
        }
        let modal = self.modal.clone()?;
        if matches!(modal, Modal::Lyrics) {
            self.paint_others(c, w, h);
            return None;
        }
        if matches!(modal, Modal::Share(_)) {
            return self.paint_share(c, w, h);
        }
        let p = self.pal.clone();
        c.fill(rect(0.0, 0.0, w, h), Color::hex(0).fade(if p.dark { 0.5 } else { 0.28 }));
        let mw = (w - 80.0).min(520.0);
        let (title, body, ok, cancel, field): (String, String, Option<String>, String, bool) = match &modal {
            Modal::Import { stage } => {
                let (b, ok, f) = match stage {
                    // the services and how to bring each one (drawn as a list below)
                    ImportStage::Link => (String::new(), Some(tr("Import").to_string()), true),
                    ImportStage::Reading => (tr("Reading the link…").to_string(), None, false),
                    ImportStage::Scrolling { done, total } => {
                        (fill(tr("Reading the playlist's page: {a} of {b} songs"), &[&done.to_string(), &total.to_string()]), None, false)
                    }
                    ImportStage::Matching { done, total, name } => (
                        format!("{name}\n{}", fill(tr("Finding the songs on YouTube Music: {a} of {b}"), &[&done.to_string(), &total.to_string()])),
                        None,
                        false,
                    ),
                    ImportStage::Done { found, missing, capped, again, listed, declared, .. } => (
                        {
                            let mut t = if let Some(new) = again {
                                // a playlist already here: the person's order stays
                                let n =
                                    if *new == 0 { tr("No new song.").to_string() } else { fill(tr("New songs added at the end: {n}."), &[&new.to_string()]) };
                                format!("{} {n}\n{}", tr("This playlist was already here: it was updated."), tr("Your order was kept."))
                            } else if missing.is_empty() {
                                fill(tr("Imported: {a} songs"), &[&found.to_string()])
                            } else {
                                fill(tr("Imported: {a} songs, {b} not found"), &[&found.to_string(), &missing.len().to_string()])
                            };
                            for m in missing.iter().take(6) {
                                t.push_str(&format!("\n  · {m}"));
                            }
                            if missing.len() > 6 {
                                t.push_str(&format!("\n  · … +{}", missing.len() - 6));
                            }
                            // fewer songs read than the list has: say how many, plainly
                            let short = declared.filter(|d| d > listed);
                            if let Some(d) = short {
                                t.push_str("\n\n");
                                t.push_str(&fill(tr("This link gave {a} of the {b} songs of the playlist."), &[&listed.to_string(), &d.to_string()]));
                            }
                            // a Spotify list not read whole (or whose size Spotify did not say): then how to get the rest
                            if *capped {
                                if short.is_some() {
                                    t.push(' ');
                                } else {
                                    t.push_str("\n\n");
                                    t.push_str(tr("Spotify did not say how many songs this playlist has: some may be missing."));
                                    t.push(' ');
                                }
                                t.push_str(tr(
                                    "To get the missing songs: open the playlist in Spotify, press Ctrl+A then Ctrl+C, then click Paste copied songs.",
                                ));
                            }
                            t
                        },
                        Some(tr("Playlist").to_string()),
                        false,
                    ),
                    ImportStage::Failed(e) => (e.clone(), Some(tr("Import").to_string()), true),
                };
                (tr("Import a playlist").to_string(), b, ok, tr(if matches!(stage, ImportStage::Done { .. }) { "Close" } else { "Cancel" }).to_string(), f)
            }
            Modal::NewPlaylist { .. } => (tr("New playlist").to_string(), String::new(), Some(tr("Create").to_string()), tr("Cancel").to_string(), true),
            Modal::Rename(_) => (tr("Rename").to_string(), String::new(), Some(tr("Save").to_string()), tr("Cancel").to_string(), true),
            Modal::Lyrics | Modal::Share(_) => return None,
            Modal::Jam(a) => {
                use super::jam::Ask;
                let cancel = tr("Cancel").to_string();
                let name = tr("The name your friends see:");
                match a {
                    Ask::Start => (tr("Start a Jam").to_string(), name.to_string(), Some(tr("Start").to_string()), cancel, true),
                    Ask::Link(bad) => (
                        tr("Join a Jam").to_string(),
                        if *bad { tr("This is not the link of a Jam.") } else { tr("Paste the link a friend sent you:") }.to_string(),
                        Some(tr("Continue").to_string()),
                        cancel,
                        true,
                    ),
                    Ask::Join(_) => (
                        tr("Join this Jam?").to_string(),
                        format!("{}\n\n{name}", tr("Your player follows the Jam until you leave it. Your own queue comes back after.")),
                        Some(tr("Join").to_string()),
                        cancel,
                        true,
                    ),
                    Ask::Name => (tr("Your name").to_string(), name.to_string(), Some(tr("Save").to_string()), cancel, true),
                    Ask::End => (
                        tr("End the Jam for everyone?").to_string(),
                        tr("Everybody goes back to their own music.").to_string(),
                        Some(tr("End for everyone").to_string()),
                        cancel,
                        false,
                    ),
                }
            }
            Modal::Tools => (
                "yt-dlp".to_string(),
                format!(
                    "{}\n\n{}",
                    tr("Plume Music needs yt-dlp to play songs from YouTube and SoundCloud (a free tool, 20 MB, shared with Plume Web)."),
                    tr("Only download music you have the right to keep.")
                ),
                Some(if self.tools_busy { tr("Installing…") } else { tr("Install yt-dlp") }.to_string()),
                tr("Cancel").to_string(),
                false,
            ),
        };
        let body_h = if body.is_empty() { 0.0 } else { c.text_height(&body, mw - 56.0, Font::Body) + 12.0 };
        let howto = matches!(&modal, Modal::Import { stage: ImportStage::Link });
        let howto_h = if howto { 5.0 * 38.0 + 8.0 } else { 0.0 };
        let mh = 76.0 + body_h + howto_h + if field { 56.0 } else { 0.0 } + 70.0;
        let b = rect((w - mw) / 2.0, (h - mh) / 2.0, mw, mh);
        if self.set.glass {
            self.glass_copy(c, Pane::Menu);
            self.glass_pane(c, b, 22.0, Pane::Menu);
        } else {
            c.fill_round(b, 20.0, p.solid);
            c.stroke_round(b, 20.0, p.ring, 1.0);
        }
        c.text(&title, rect(b.x + 28.0, b.y + 24.0, mw - 56.0, 28.0), Font::Large, p.t1, Align::Left);
        #[cfg(feature = "test-hook")]
        {
            self.modal_texts.1 = b;
        }
        self.said(&title);
        self.said(&body);
        let mut y = b.y + 66.0;
        if !body.is_empty() {
            c.text_block(&body, rect(b.x + 28.0, y, mw - 56.0, body_h), Font::Body, p.t2);
            y += body_h;
        }
        if howto {
            y = self.paint_howto(c, b.x + 28.0, y, mw - 56.0);
        }
        // a progress bar while matching
        if let Modal::Import { stage: ImportStage::Matching { done, total, .. } | ImportStage::Scrolling { done, total } } = &modal {
            let bar = rect(b.x + 28.0, y - 4.0, mw - 56.0, 6.0);
            c.fill_round(bar, 3.0, p.t1.fade(0.1));
            c.fill_round(rect(bar.x, bar.y, bar.w * (*done as f32 / (*total).max(1) as f32), 6.0), 3.0, p.accent);
        }
        let mut field_rect = None;
        if field {
            let f = rect(b.x + 28.0, y, mw - 56.0, 42.0);
            c.fill_round(f, 10.0, p.fill.over(p.solid));
            c.stroke_round(f, 10.0, p.accent, 1.5);
            let icon = if matches!(modal, Modal::Import { .. } | Modal::Jam(super::jam::Ask::Link(_))) { &ic::LINK } else { &icons::PENCIL };
            c.icon(icon, rect(f.x + 13.0, f.y + 12.0, 18.0, 18.0), p.t3);
            if self.edit_for != Some("modal") {
                c.text(&self.modal_text, rect(f.x + 40.0, f.y, f.w - 52.0, f.h), Font::Body, p.t1, Align::Left);
            }
            self.hits.add(f, Hit::ModalField);
            field_rect = Some(f);
        }
        let by = b.bottom() - 60.0;
        let mut x = b.right() - 28.0;
        if let Some(ok) = ok {
            let bw = c.text_width(&ok, Font::BodyBold) + 40.0;
            x -= bw;
            self.pill(c, rect(x, by, bw, 36.0), &ok, true, Hit::ModalOk);
            self.said(&ok);
            x -= 10.0;
        }
        let cw = c.text_width(&cancel, Font::BodyBold) + 36.0;
        x -= cw;
        self.pill(c, rect(x, by, cw, 36.0), &cancel, false, Hit::ModalCancel);
        self.said(&cancel);
        // songs copied in Spotify: the way to get what a link could not give (and to bring songs copied one by one)
        if let Modal::Import { stage: ImportStage::Link | ImportStage::Failed(_) | ImportStage::Done { capped: true, .. } } = &modal {
            let label = tr("Paste copied songs");
            let pw = c.text_width(label, Font::BodyBold) + 36.0;
            self.pill(c, rect(b.x + 28.0, by, pw, 36.0), label, false, Hit::Action("paste_songs"));
            self.said(label);
        }
        field_rect
    }

    /// Tests: a text laid out, its box and its measured width (or height) (`laid`); nothing in a normal build.
    pub(super) fn lay(&mut self, _what: &'static str, _text: &str, _b: Rect, _measured: f32) {
        #[cfg(feature = "test-hook")]
        self.laid.push((_what, _text.to_string(), _b, _measured));
    }

    /// Tests: a text the open dialog drew (`modal_texts`); nothing in a normal build.
    fn said(&mut self, _text: &str) {
        #[cfg(feature = "test-hook")]
        if !_text.is_empty() {
            self.modal_texts.0.push(_text.to_string());
        }
    }

    /// In the import dialog: each service, and what its link gives (every song, Spotify's included: a long Spotify
    /// list is read from its public page; when that page cannot be read, the result says so and how to get the rest).
    fn paint_howto(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let p = self.pal.clone();
        let every = tr("Link: every song");
        let rows: [(&str, Color); 5] = [
            ("Spotify", Color::hex(0x1ed760)),
            ("Apple Music", Color::hex(0xfa2d48)),
            ("Deezer", Color::hex(0xa238ff)),
            ("SoundCloud", Color::hex(0xff5500)),
            ("YouTube Music", Color::hex(0xff0033)),
        ];
        let mut y = y;
        for (name, col) in rows {
            let r = rect(x, y, w, 36.0);
            c.fill_round(rect(r.x, r.y + 13.0, 10.0, 10.0), 5.0, col);
            c.text(name, rect(r.x + 20.0, r.y, 140.0, r.h), Font::BodyBold, p.t1, Align::Left);
            self.said(name);
            let badge = rect(r.x + 160.0, r.y + 7.0, c.text_width(every, Font::SmallBold) + 18.0, 22.0);
            c.fill_round(badge, 11.0, p.t2.fade(0.18));
            c.text(every, badge, Font::SmallBold, p.t2, Align::Center);
            self.said(every);
            y += 38.0;
        }
        y + 8.0
    }

    fn paint_toast(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some((text, at)) = self.toast.clone() else { return };
        let text = text.as_str();
        let p = self.pal.clone();
        let age = at.elapsed().as_secs_f32();
        let a = if age < 0.2 {
            age / 0.2
        } else if age > 3.6 {
            ((4.0 - age) / 0.4).max(0.0)
        } else {
            1.0
        };
        let tw = (c.text_width(text, Font::Body) + 44.0).min(w - 40.0);
        let r = rect((w - tw) / 2.0, h - PLAYER_H - 66.0 + (1.0 - a) * 10.0, tw, 42.0);
        if self.set.glass {
            self.glass_pane_with(c, r, 21.0, Pane::Menu, a, None);
        } else {
            c.fill_round(r, 21.0, p.solid2.fade(a));
            c.stroke_round(r, 21.0, p.ring.fade(a), 1.0);
        }
        c.text(text, r.inset_xy(18.0, 0.0), Font::Body, p.t1.fade(a), Align::Center);
        self.hits.add(r, Hit::Toast);
    }

    /// The GIF background (when chosen): its next frame when its delay is over.
    pub fn paint_gif(&mut self, c: &mut Canvas, r: Rect, opacity: f32) -> bool {
        if self.gif.is_none() && !self.gif_failed {
            let path = self.set.gif.clone();
            self.gif = path.as_ref().and_then(|p| art::Gif::open(&self.wic, p));
            self.gif_failed = self.gif.is_none();
            self.gif_due = std::time::Instant::now();
        }
        let still = self.reduced();
        let Some(g) = self.gif.as_mut() else { return false };
        let key_base = 0x6900_0000_0000_0000u64;
        let now = std::time::Instant::now();
        let mut src = None;
        if now >= self.gif_due && !still {
            src = g.advance(&self.wic);
            self.gif_due = now + std::time::Duration::from_millis(g.delay as u64);
            c.forget_image(key_base + self.gif_frame);
            self.gif_frame += 1;
        }
        let (w, h) = (g.w as f32, g.h as f32);
        let key = key_base + self.gif_frame;
        draw::image_cover(c, key, r, w, h, opacity, || src);
        true
    }
}
