//! The frame of the window: sidebar, top bar, player bar, side panel, menus, dialogs and messages.

use super::{
    App, Hit, ImportStage, Modal, PANEL_MAX, PANEL_W, PLAYER_H, Pal, Panel, SIDEBAR_SMALL, SIDEBAR_W, TOP_H, View,
    anim::ramp,
    draw::{self, ic},
    liquid::{Pane, scaled_from, squeeze},
};
use crate::{
    art,
    i18n::{fill, filled, tr},
    library::clock,
};
use plume_ui::{
    Align, Btn, Canvas, Color, EditStyle, Font, PaintCx, Rect, Role, St, icons,
    icons::Icon,
    parts::{self, BTN_H, FIELD_H, NAV_H, TITLE_H, Word, word},
    rect,
};
use windows_numerics::Matrix3x2;

impl App {
    pub fn hovered(&self, h: &Hit) -> bool {
        self.hover.as_ref() == Some(h)
    }

    /// How a control is now, for the shared controls.
    pub fn st(&self, h: &Hit) -> St {
        St::of(h, self.hover.as_ref(), self.pressed.as_ref())
    }

    /// What a control without a word does: its tooltip, and what a screen reader says.
    pub fn name_of(&self, h: &Hit) -> &'static str {
        match h {
            Hit::Back | Hit::NowClose => word(Word::Back),
            Hit::Forward => word(Word::Forward),
            Hit::SidebarToggle if self.set.sidebar_small => tr("Show the names"),
            Hit::SidebarToggle => tr("Hide the names"),
            Hit::NewPlaylist => tr("New playlist"),
            Hit::Recap("before") => tr("The year before"),
            Hit::Recap("after") => tr("The year after"),
            Hit::Smart(super::smart::On::Edit) => tr("Change the rules"),
            Hit::Smart(super::smart::On::Out(_)) => tr("Remove this rule"),
            Hit::ImportOpen => tr("Accounts and imports"),
            Hit::RowLike(_) | Hit::LikeNow => tr("Like"),
            Hit::RowMore(_) | Hit::HeaderMore | Hit::LyricsMore => word(Word::More),
            Hit::RowDownload(_) => tr("Download"),
            Hit::DownloadAll if self.rows_sum.is_some_and(|s| s.1) => tr("Downloaded"),
            Hit::DownloadAll => tr("Download all"),
            Hit::PlayPause if self.st.playing => tr("Pause"),
            Hit::PlayAll | Hit::PlayPause => tr("Play"),
            Hit::ShuffleAll | Hit::Shuffle => tr("Shuffle"),
            Hit::Prev => tr("Previous"),
            Hit::Next => tr("Next"),
            Hit::Repeat => tr("Repeat"),
            Hit::Seek => tr("Place in the song"),
            Hit::Volume => tr("Volume"),
            Hit::Mute => tr("Mute"),
            Hit::Outputs => tr("Play on"),
            Hit::Timer => tr("Sleep timer"),
            Hit::LyricsBtn => tr("Lyrics"),
            Hit::QueueBtn => tr("Queue"),
            Hit::JamBtn => tr("Listen together"),
            Hit::NowOpen => tr("Now playing"),
            Hit::Mini => tr("Mini player"),
            Hit::NowBackground => tr("Background"),
            Hit::Stage => word(Word::Back),
            Hit::StageStyle => tr("One word at a time"),
            Hit::QueueRemove(_) => tr("Remove from the queue"),
            Hit::Jam("dismiss") => word(Word::Close),
            Hit::FindClear => word(Word::Clear),
            _ => "",
        }
    }

    pub fn sidebar_w(&self) -> f32 {
        if self.set.sidebar_small { SIDEBAR_SMALL } else { SIDEBAR_W }
    }

    /// A cover (or its placeholder while it arrives).
    pub fn cover(&mut self, c: &mut Canvas, src: Option<&str>, r: Rect, radius: f32, px: u32) {
        let p = self.pal.clone();
        if let Some(s) = src {
            if let Some(path) = art::cached(s) {
                let key = self.covers.show(art::key(s), px);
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

    /// The picture of a video, in its own shape.
    pub fn cover_wide(&mut self, c: &mut Canvas, src: Option<&str>, r: Rect, radius: f32, px: u32) {
        let Some(s) = src else { return self.cover(c, None, r, radius, px) };
        let Some(path) = art::cached(s) else { return self.cover(c, src, r, radius, px) };
        let key = self.covers.show(art::key(s) ^ super::covers::WIDE, px);
        let wic = self.wic.clone();
        draw::image_fill(c, key, r, radius, 1.0, || art::decode_wide(&wic, &path, px));
    }

    /// A cover without round corners, already in the cache (nothing is asked).
    pub fn cover_plain(&mut self, c: &mut Canvas, src: &str, r: Rect, px: u32, opacity: f32) {
        match art::cached(src) {
            Some(path) => {
                let key = self.covers.show(art::key(src), px);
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

    /// A round button with only an icon (`on`: what it shows or does is on).
    pub fn icon_btn(&mut self, c: &mut Canvas, icon: &Icon, r: Rect, hit: Hit, on: bool) {
        // (pressed with the glass on: squeezed like jelly)
        let q = squeeze(r, self.squish(&hit));
        c.btn(q, &Btn::round(icon, self.name_of(&hit)), self.st(&hit).on(on), &hit);
        self.hits.add(r, hit);
    }

    /// The same with a filled icon (previous, next).
    pub fn icon_fill_btn(&mut self, c: &mut Canvas, icon: &Icon, r: Rect, hit: Hit, color: Color) {
        let st = self.st(&hit);
        let k = c.ease_from(&hit, 0, 0.0, st.hot as u8 as f32, 0.13);
        let q = squeeze(r, self.squish(&hit));
        c.fill_round(q, q.h.min(q.w) / 2.0, color.fade(0.1 * k));
        let s = (q.w.min(q.h) * 0.5).round();
        c.icon_fill(icon, q.centered(s, s), color);
        c.note_tip(r, Role::Button, self.name_of(&hit), st, &hit);
        self.hits.add(r, hit);
    }

    /// The heart: filled when the song is liked.
    pub fn like_btn(&mut self, c: &mut Canvas, r: Rect, hit: Hit, liked: bool) {
        if !liked {
            return self.icon_btn(c, &ic::HEART, r, hit, false);
        }
        let ink = if self.over_now { Color::hex(0xffffff) } else { self.pal.accent };
        let st = self.st(&hit).on(true);
        let k = c.ease_from(&hit, 0, 0.0, st.hot as u8 as f32, 0.13);
        let q = squeeze(r, self.squish(&hit));
        c.fill_round(q, q.h.min(q.w) / 2.0, ink.fade(0.12 * k));
        let s = (q.w.min(q.h) * 0.5).round();
        c.icon_fill(&ic::HEART, q.centered(s, s), ink);
        c.note_tip(r, Role::Toggle, self.name_of(&hit), st, &hit);
        self.hits.add(r, hit);
    }

    /// A button with words: the main one (accent), or a quiet one.
    pub fn pill(&mut self, c: &mut Canvas, r: Rect, label: &str, primary: bool, hit: Hit) {
        let b = Btn::new(label);
        self.button(c, r, &if primary { b.primary() } else { b }, hit);
    }

    pub fn button(&mut self, c: &mut Canvas, r: Rect, b: &Btn, hit: Hit) {
        c.btn(squeeze(r, self.squish(&hit)), b, self.st(&hit), &hit);
        self.hits.add(r, hit);
    }

    /// The song's bar and the volume: a thin line, its knob under the pointer. `value`: how a screen reader says it.
    pub fn slider(&mut self, c: &mut Canvas, r: Rect, v: f32, hit: Hit, on: Color, value: &str) {
        let held = self.drag.is_some() && self.pressed.as_ref() == Some(&hit);
        let hot = self.hovered(&hit) || held;
        let k = c.ease_from(&hit, 0, 0.0, hot as u8 as f32, 0.13);
        let y = r.y + r.h / 2.0;
        let ink = if self.over_now { Color::hex(0xffffff) } else { self.pal.t1 };
        let v = v.clamp(0.0, 1.0);
        let h = 4.0 + k;
        c.fill_round(rect(r.x, y - h / 2.0, r.w, h), h / 2.0, ink.fade(0.18));
        let w = r.w * v;
        c.fill_round(rect(r.x, y - h / 2.0, w, h), h / 2.0, ink.fade(0.85).mix(on, k));
        if k > 0.0 {
            let d = 12.0 * k;
            c.fill_round(rect(r.x + w - d / 2.0, y - d / 2.0 + 1.0, d, d), d / 2.0, Color::hex(0).fade(0.25 * k));
            c.fill_round(rect(r.x + w - d / 2.0, y - d / 2.0, d, d), d / 2.0, Color::hex(0xffffff));
        }
        c.note_slider(r, self.name_of(&hit), value, v, self.st(&hit), &hit);
        self.hits.add(r, hit);
    }

    pub fn paint_all(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let p = self.pal.clone();
        c.skin(&p.skin);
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
        // the page of the first start, alone
        self.me_open();
        if self.me.first {
            self.paint_first(c, w, h);
            self.paint_caption(c, w, cx);
            self.paint_toast(c, w, h);
            self.place_edit(None);
            self.after_paint();
            return;
        }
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
            if self.now_open {
                // (nor the keyboard: Tab stays in "Now playing")
                Self::cover_controls(c);
            }
            self.over_now = true;
            c.skin(&Pal::over());
            self.paint_now(c, w, h);
            self.over_now = false;
            if self.now_open {
                self.paint_caption(c, w, cx);
                c.skin(&p.skin);
            } else {
                self.hits = main;
                if self.now_p.x <= 0.5 {
                    c.skin(&p.skin);
                }
                self.paint_caption(c, w, cx);
                c.skin(&p.skin);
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
        self.paint_seek_tip(c, w);
        self.paint_calendar_tip(c, w);
        // (a list of a dialog opens over it)
        let over = self.modal.is_some();
        if !over {
            self.paint_menu(c, w, h);
        }
        let field = self.paint_modal(c, w, h);
        if over && self.menu.is_some() {
            if self.set.glass {
                self.glass_copy(c, Pane::Menu);
            }
            self.paint_menu(c, w, h);
        }
        self.paint_drag_chip(c, w, h);
        self.paint_queue_chip(c, w, h);
        self.paint_toast(c, w, h);
        self.place_edit(field);
        self.after_paint();
    }

    /// What was drawn so far is out of the keyboard's reach (something is over it): a veil of no size.
    fn cover_controls(c: &mut Canvas) {
        c.veil(0.0, 0.0, &"covered");
    }

    /// How wide the side panel is: more in a wide window (a line of lyrics is then cut less often).
    fn panel_w(w: f32) -> f32 {
        if w > 980.0 { (w * 0.26).clamp(PANEL_W, PANEL_MAX).round() } else { 0.0 }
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
        let pw = if self.panel.is_some() { Self::panel_w(w) } else { 0.0 };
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
            self.paint_caption(c, w, cx);
        }
    }

    /// The single text field of the window: in the search box, or in the open dialog.
    fn place_edit(&mut self, modal_field: Option<Rect>) {
        let p = self.pal.clone();
        let want = match self.edit_for {
            Some("modal") => modal_field.map(|r| (r, self.modal_text.clone(), p.fill.over(p.solid))),
            Some(f @ ("share_desc" | "share_by")) => modal_field.map(|r| (r, self.share_text(f), p.fill.over(p.solid))),
            Some(f) if super::tags::FIELDS.contains(&f) => modal_field.map(|r| (r, self.tags_text(f), p.fill.over(p.solid))),
            Some(f) if super::smart::FIELDS.contains(&f) => modal_field.map(|r| (r, self.smart_text(f), p.fill.over(p.solid))),
            Some(f) if super::accounts::FIELDS.contains(&f) => {
                let r = self.accounts.fields.iter().find(|(n, _)| *n == f).map(|(_, r)| *r).filter(|r| !self.acc_field_hidden(*r));
                r.map(|r| (r, self.acc_text(f), p.fill.over(p.solid)))
            }
            // (the very colour the focused search pill is filled with in `paint_top`: any other shows as a rectangle in it)
            Some("find") if !self.now_open && self.modal.is_none() => self.find_rect.map(|r| (r, self.find.clone(), p.fill.over(p.bg))),
            Some("search") if !self.now_open && self.modal.is_none() => self.search_rect.map(|r| (r, self.query.clone(), Self::search_fill(&p, true))),
            _ => None,
        };
        match want {
            Some((r, text, bg)) => {
                // (the cross of the find field stays free)
                let end = if self.edit_for == Some("find") { 72.0 } else { 52.0 };
                // (no sign at the start of the fields of a song's information)
                let (start, end) = if self
                    .edit_for
                    .is_some_and(|f| super::tags::FIELDS.contains(&f) || super::smart::FIELDS.contains(&f) || super::accounts::FIELDS.contains(&f))
                {
                    (13.0, 26.0)
                } else {
                    (40.0, end)
                };
                let inner = rect(r.x + start, r.y + 6.0, r.w - end, r.h - 12.0);
                if self.edit_shown != self.edit_for {
                    let style = EditStyle {
                        fg: p.t1,
                        bg,
                        size: 14.0,
                        select: Some((0, text.encode_utf16().count())),
                        placeholder: String::new(),
                        password: self.edit_for == Some("acc_token"),
                        multiline: false,
                    };
                    self.win.edit_show(inner, &text, &style);
                    self.win.edit_focus();
                    self.edit_shown = self.edit_for;
                } else {
                    self.win.edit_place(inner);
                }
                self.edit_now();
            }
            None => {
                if self.edit_shown.is_some() {
                    self.win.edit_hide();
                    self.edit_shown = None;
                }
            }
        }
    }

    /// Draws the text field at once when it has something to draw. Windows leaves a field for last: while music plays
    /// the window is drawn again and again, and the field would show what was under it for a moment.
    fn edit_now(&self) {
        use windows::Win32::{Graphics::Gdi::UpdateWindow, UI::WindowsAndMessaging::FindWindowExW};
        unsafe {
            if let Ok(edit) = FindWindowExW(Some(self.win.hwnd), None, windows::core::w!("EDIT"), None) {
                let _ = UpdateWindow(edit);
            }
        }
    }

    fn paint_caption(&mut self, c: &mut Canvas, w: f32, cx: &PaintCx) {
        let ids = [Hit::Min, Hit::Max, Hit::Close];
        let hot = ids.iter().position(|h| self.hovered(h) || self.pressed.as_ref() == Some(h));
        for (r, id) in c.window_buttons(w, cx.maximized, cx.active, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
    }

    /// An entry of the sidebar; small: its icon alone, and its name as a tooltip.
    fn nav_row(&mut self, c: &mut Canvas, row: Rect, icon: &Icon, label: &str, v: View) {
        let on = self.view == v;
        let hit = Hit::Nav(v);
        let st = self.st(&hit).on(on);
        if self.set.sidebar_small {
            // (the icon is 14 from the left of an entry: this one is as wide as it needs to be in the middle)
            let r = row.centered(45.0, row.h);
            c.nav(r, icon, label, "", st, &hit);
            c.tip(r, label, &("small", &hit));
        } else {
            c.nav(row, icon, label, "", st, &hit);
        }
    }

    fn paint_sidebar(&mut self, c: &mut Canvas, r: Rect) {
        let p = self.pal.clone();
        if self.set.glass {
            self.glass_pane(c, rect(r.x + 8.0, r.y + 8.0, r.w - 12.0, r.h - 12.0), 22.0, Pane::Chrome);
        } else {
            c.fill(r, p.side);
            c.vline(r.right(), r.y, r.h, p.line);
        }
        let small = self.set.sidebar_small;
        // the name
        let wic = self.wic.clone();
        let logo = move || art::decode_bytes(&wic, crate::LOGO, 64);
        let tb = if small {
            c.image(7, rect(r.x + (r.w - 28.0) / 2.0, 14.0, 28.0, 28.0), 1.0, logo);
            rect(r.x + (r.w - 30.0) / 2.0, 50.0, 30.0, 30.0)
        } else {
            // (with the glass: the pane begins 8 px lower)
            let dy = if self.set.glass { 6.0 } else { 0.0 };
            let l = rect(r.x + 20.0, (TITLE_H - 22.0) / 2.0 + dy, 22.0, 22.0);
            c.image(7, l, 1.0, logo);
            c.text("Plume Music", rect(l.right() + 10.0, dy, r.w - 100.0, TITLE_H), Font::BodyBold, p.t1, Align::Left);
            rect(r.right() - 40.0, 7.0 + dy, 30.0, 30.0)
        };
        self.icon_btn(c, &icons::SIDEBAR, tb, Hit::SidebarToggle, false);
        let mut y = if small { 88.0 } else { TITLE_H + 14.0 };
        // all below the name, Settings aside, scrolls under the wheel (mod.rs `wheel`): every playlist can be reached,
        // however many, the smallest window included
        const STEP: f32 = NAV_H + 2.0;
        const LIST: f32 = 50.0;
        let top = y;
        let bottom = r.bottom() - 14.0 - NAV_H - 8.0;
        let room = rect(r.x, top, r.w, (bottom - top).max(0.0));
        let content = 8.0 * STEP + if small { 36.0 } else { 28.0 + 32.0 } + 18.0 + self.lib.playlists.len() as f32 * LIST;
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
                c.text(tr("Library"), rect(r.x + 24.0, y + 4.0, r.w - 40.0, 22.0), Font::SmallBold, p.t3, Align::Left);
                y += 28.0;
            }
            let row = rect(r.x + 10.0, y, r.w - 20.0, NAV_H);
            self.nav_row(c, row, icon, label, v.clone());
            if let Some(shown) = part(row) {
                self.hits.add(shown, Hit::Nav(v));
            }
            y += STEP;
        }
        // playlists
        y += 8.0;
        c.hline(r.x + 24.0, y, r.w - 48.0, p.line);
        y += 10.0;
        if !small {
            if whole(rect(r.x, y - 1.0, r.w, 28.0)) {
                c.text(tr("Playlists"), rect(r.x + 24.0, y, r.w - 110.0, 26.0), Font::SmallBold, p.t3, Align::Left);
                self.icon_btn(c, &ic::IMPORT, rect(r.right() - 72.0, y - 1.0, 28.0, 28.0), Hit::ImportOpen, false);
                self.icon_btn(c, &icons::PLUS, rect(r.right() - 40.0, y - 1.0, 28.0, 28.0), Hit::NewPlaylist, false);
            }
            y += 32.0;
        } else {
            if whole(rect(r.x, y, r.w, 30.0)) {
                self.icon_btn(c, &icons::PLUS, rect(r.x + (r.w - 30.0) / 2.0, y, 30.0, 30.0), Hit::NewPlaylist, false);
            }
            y += 36.0;
        }
        let lists: Vec<(String, String, usize, Option<String>, bool)> = self
            .lib
            .playlists
            .iter()
            .map(|pl| {
                let cover = pl.cover.clone().or_else(|| pl.tracks.first().and_then(|k| self.lib.tracks.get(k)).and_then(art::source));
                (pl.id.clone(), pl.name.clone(), pl.tracks.len(), cover, pl.smart.is_some())
            })
            .collect();
        for (id, name, n, cover, smart) in lists {
            let row = rect(r.x + 10.0, y, r.w - 20.0, LIST - 2.0);
            y += LIST;
            let hit = Hit::NavPlaylist(id.clone());
            let on = self.view == View::Playlist(id);
            let st = self.st(&hit).on(on);
            // (said even out of sight: Tab goes there and the list scrolls)
            c.note(row, Role::Tab, &name, st, &hit);
            // (nor for its first pixels, in a small window: a line of colour that says nothing)
            if row.bottom() < top + 10.0 || row.y > bottom - 10.0 {
                continue;
            }
            let hot = c.ease_from(&hit, 1, 0.0, st.hot as u8 as f32, 0.13);
            c.fill_round(row, 10.0, if on { p.accent.fade(if p.dark { 0.2 } else { 0.14 }) } else { p.skin.hover.fade(hot) });
            let cx_ = if small { row.x + (row.w - 38.0) / 2.0 } else { row.x + 7.0 };
            self.cover(c, cover.as_deref(), rect(cx_, row.y + 5.0, 38.0, 38.0), 6.0, 96);
            if small {
                c.tip(row, &name, &("small", &hit));
            } else {
                let t = rect(row.x + 55.0, row.y + 5.0, row.w - 62.0, 20.0);
                c.text(&name, t, Font::BodyBold, if on { parts::readable(p.accent, p.bg) } else { p.t1 }, Align::Left);
                if c.text_width(&name, Font::BodyBold) > t.w {
                    c.tip(row, &name, &("long name", &hit));
                }
                let sub = if n == 1 { tr("1 song").to_string() } else { fill(tr("{n} songs"), &[&n.to_string()]) };
                let sx = if smart { 18.0 } else { 0.0 };
                if smart {
                    c.icon(&ic::SMART, rect(t.x, row.y + 26.5, 13.0, 13.0), p.t3);
                }
                c.text(&sub, rect(t.x + sx, row.y + 24.0, t.w - sx, 18.0), Font::Small, p.t3, Align::Left);
            }
            if let Some(shown) = part(row) {
                self.hits.add(shown, hit);
            }
        }
        c.unclip();
        // settings, at the bottom
        let row = rect(r.x + 10.0, r.bottom() - NAV_H - 14.0, r.w - 20.0, NAV_H);
        self.nav_row(c, row, &icons::GEAR, tr("Settings"), View::Settings);
        self.hits.add(row, Hit::Nav(View::Settings));
        self.me_sign_of(c, row);
    }

    /// The search pill's fill, opaque. One place for it: the field of Windows shown in the focused pill takes exactly
    /// this colour as its background, so that no rectangle shows inside the pill.
    fn search_fill(p: &super::Pal, focused: bool) -> Color {
        p.t1.fade(if focused { 0.12 } else { 0.08 }).over(p.bg)
    }

    /// Back, forward and the search box, over the top of the page.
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
        self.way_btn(c, &icons::BACK, b, Hit::Back, can_back);
        let f = rect(page.x + 60.0, y, 34.0, 34.0);
        round(self, c, f);
        self.way_btn(c, &icons::FORWARD, f, Hit::Forward, can_fwd);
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
        // (a button for Tab: a field would open the Search page as soon as Tab passes)
        c.note(s, Role::Button, tr("Search"), self.st(&Hit::SearchBox), &Hit::SearchBox);
        self.hits.add(s, Hit::SearchBox);
        // the import button, on the right of the search
        let ir = rect(s.right() + 10.0, y, 34.0, 34.0);
        if ir.right() < page.right() - 150.0 {
            round(self, c, ir);
            // (another id than the sidebar's: the same thing twice in one image)
            let hit = Hit::Action("import");
            c.btn(ir, &Btn::round(&ic::IMPORT, tr("Import a playlist")), self.st(&hit), &hit);
            self.hits.add(ir, hit);
        }
    }

    /// Back, forward: nothing to press when there is nowhere to go.
    fn way_btn(&mut self, c: &mut Canvas, icon: &Icon, r: Rect, hit: Hit, can: bool) {
        c.btn(r, &Btn::round(icon, self.name_of(&hit)), self.st(&hit).off(!can), &hit);
        self.hits.add(r, hit);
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
            c.text(&t.title, rect(tx, r.y + 24.0, tw, 22.0), Font::BodyBold, p.t1, Align::Left);
            let mut used = c.text_width(&t.title, Font::BodyBold);
            if used > tw {
                c.tip(rect(tx, r.y + 24.0, tw, 22.0), &t.title, &"title now");
            }
            if self.loading.is_some() {
                let said = tr(if self.trouble.wait.is_some() { "Waiting for the connection…" } else { "Downloading…" });
                let q = rect(tx, r.y + 45.0, tw, 20.0);
                c.text(said, q, Font::Small, p.t2, Align::Left);
                if c.text_width(said, Font::Small) > tw {
                    c.tip(q, said, &"loading");
                }
                used = used.max(c.text_width(said, Font::Small));
            } else {
                // each artist a link
                self.artist_links_tab(c, &t.artist, &t.key, rect(tx, r.y + 45.0, tw, 20.0), Font::Small, p.t2, p.t1, Align::Left);
                used = used.max(c.text_width(&t.artist, Font::Small));
            }
            // the heart beside the words, not across an empty space
            if !crate::jam::bridge::only_named(&t.key) {
                self.like_btn(c, rect(tx + used.min(tw) + 8.0, r.y + 30.0, 32.0, 32.0), Hit::LikeNow, t.liked);
            }
        }
        // middle: the controls and the progress
        let mid = r.x + r.w / 2.0;
        let cy = r.y + 12.0;
        self.icon_btn(c, &ic::SHUFFLE, rect(mid - 112.0, cy + 2.0, 32.0, 32.0), Hit::Shuffle, self.set.shuffle);
        self.icon_fill_btn(c, &ic::PREV, rect(mid - 68.0, cy + 2.0, 32.0, 32.0), Hit::Prev, p.t1);
        let pr = rect(mid - 20.0, cy - 2.0, 40.0, 40.0);
        let busy = self.loading.is_some() || self.st.buffering;
        self.play_pause(c, pr, p.t1, p.bg, busy);
        self.icon_fill_btn(c, &ic::NEXT, rect(mid + 36.0, cy + 2.0, 32.0, 32.0), Hit::Next, p.t1);
        self.repeat_btn(c, rect(mid + 80.0, cy + 2.0, 32.0, 32.0), parts::readable(p.accent, p.bg));
        // right, from the edge: the window whole; the sound (volume, output, sleep timer); what the panel shows (queue,
        // lyrics, Jam). A little space between the three
        let (step, vw, gap) = if r.w < 1140.0 {
            (33.0, 72.0, 8.0)
        } else if r.w < 1290.0 {
            (34.0, 86.0, 12.0)
        } else {
            (38.0, 100.0, 14.0)
        };
        let (pos, dur) = self.shown_position();
        let label = c.text_width(&clock(dur), Font::Small) + 12.0;
        let x_full = r.right() - 20.0 - 32.0;
        // (the mini player's button, when the seek bar keeps enough room; Ctrl+M and "Now playing" have it anyway)
        let mini = r.w >= 1180.0;
        let x_mini = if mini { x_full - step } else { x_full };
        let x_vol = x_mini - gap - vw;
        let x_mute = x_vol - step + 2.0;
        let x_out = x_mute - step;
        let x_timer = x_out - step;
        let x_queue = x_timer - gap - step;
        let x_lyrics = x_queue - step;
        let x_jam = x_lyrics - step;
        // the seek bar leaves room for all of them, but stays 200 wide at the least: then the Jam gives way, then the
        // timer (it is in the "Play on" menu then)
        let bw = if r.w < 1000.0 { (r.w * 0.3).max(240.0) } else { (r.w * 0.38).clamp(260.0, 620.0) };
        let bw = bw.min(2.0 * (x_jam - mid - label)).max(200.0);
        let by = r.y + 56.0;
        c.text(&clock(pos), rect(mid - bw / 2.0 - 52.0, by, 44.0, 20.0), Font::Small, p.t3, Align::Right);
        c.text(&clock(dur), rect(mid + bw / 2.0 + 8.0, by, 44.0, 20.0), Font::Small, p.t3, Align::Left);
        let v = if dur > 0.0 { (pos / dur) as f32 } else { 0.0 };
        let accent = p.accent;
        let said = format!("{} / {}", clock(pos), clock(dur));
        self.seek_bar(c, rect(mid - bw / 2.0, by, bw, 20.0), v, accent, parts::readable(accent, p.bar), &said);
        let at = |x: f32| rect(x, r.y + 30.0, 32.0, 32.0);
        // (not on the time at the right of the seek bar, nor on Repeat)
        let free = (mid + bw / 2.0 + label - 0.5).max(mid + 116.0);
        // without them, the ones that are left keep to their group: the panel's buttons move over
        let timer = x_jam > free || x_lyrics > free;
        let jam = x_jam > free || (!timer && x_lyrics + step > free);
        let shift = if timer { 0.0 } else { step };
        if jam {
            let jr = at(x_jam + shift);
            self.icon_btn(c, &ic::JAM, jr, Hit::JamBtn, self.panel == Some(Panel::Jam) || self.jam.is_some());
            self.paint_jam_badge(c, jr, p.accent, p.on_accent);
        }
        self.icon_btn(c, &ic::LYRICS, at(x_lyrics + shift), Hit::LyricsBtn, self.panel == Some(Panel::Lyrics));
        self.icon_btn(c, &ic::QUEUE, at(x_queue + shift), Hit::QueueBtn, self.panel == Some(Panel::Queue));
        if timer {
            self.icon_btn(c, &ic::TIMER, at(x_timer), Hit::Timer, self.sleep_at.is_some() || self.sleep_end_of_song);
        }
        // "Play on": lit while the sound goes to an output chosen here
        self.icon_btn(c, &ic::DEVICES, at(x_out), Hit::Outputs, !self.st.following && self.st.output.is_some());
        let vol = self.set.volume;
        self.icon_btn(c, if vol <= 0.001 { &ic::MUTE } else { &ic::VOLUME }, at(x_mute), Hit::Mute, false);
        self.slider(c, rect(x_vol, r.y + 36.0, vw, 20.0), vol, Hit::Volume, accent, &format!("{:.0} %", vol * 100.0));
        if mini {
            self.mini_btn(c, at(x_mini));
        }
        self.icon_btn(c, &ic::EXPAND, at(x_full), Hit::NowOpen, false);
    }

    /// Play and pause: a full round of `ink`, its sign in `sign`; `busy`: an arc turns while the sound arrives.
    pub fn play_pause(&mut self, c: &mut Canvas, r: Rect, ink: Color, sign: Color, busy: bool) {
        let hit = Hit::PlayPause;
        let st = self.st(&hit);
        let k = c.ease_from(&hit, 0, 0.0, st.hot as u8 as f32, 0.13);
        let q = squeeze(r.inset(-1.5 * k), self.squish(&hit));
        c.fill_round(q, q.h.min(q.w) / 2.0, ink);
        if busy {
            let a = self.t0.elapsed().as_secs_f32() * 5.0;
            for i in 0..8 {
                let ang = a + i as f32 * 0.785;
                let (x, y) = (r.x + r.w / 2.0 + ang.cos() * r.w * 0.225, r.y + r.h / 2.0 + ang.sin() * r.w * 0.225);
                c.fill_round(rect(x - 2.0, y - 2.0, 4.0, 4.0), 2.0, sign.fade(0.25 + i as f32 * 0.09));
            }
        } else {
            let s = (r.w * 0.44).round();
            c.icon_fill(if self.st.playing { &ic::PAUSE } else { &ic::PLAY }, r.centered(s, s), sign);
        }
        c.note_tip(r, Role::Button, self.name_of(&hit), st, &hit);
        self.hits.add(r, hit);
    }

    /// Repeat: off, all, or one (a small 1 on it).
    pub fn repeat_btn(&mut self, c: &mut Canvas, r: Rect, ink: Color) {
        self.icon_btn(c, &ic::REPEAT, r, Hit::Repeat, self.set.repeat > 0);
        if self.set.repeat == 2 {
            draw::text(c, "1", rect(r.right() - 12.0, r.y + 1.0, 12.0, 12.0), 10.5, 700, ink, Align::Center);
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
            return (self.song_place().min(dur.max(0.0)), dur);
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
        let ids = tabs.map(|t| Hit::NowTab(t.0));
        let labels = tabs.map(|t| t.1);
        let chosen = tabs.iter().position(|t| self.panel == Some(t.0)).unwrap_or(0);
        let hot = ids.iter().position(|h| self.hovered(h));
        let tw = c.choices_w(&labels).min(r.w - 40.0);
        for (q, id) in c.choices(rect(r.x + 20.0, 52.0, tw, BTN_H), &labels, chosen, hot, &ids).into_iter().zip(ids) {
            self.hits.add(q, id);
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
        Self::cover_controls(c);
        let p = self.pal.clone();
        let items: Vec<Line> = menu.items.iter().map(|(l, a)| Line::of(l, a)).collect();
        let signs = items.iter().any(|i| i.icon.is_some() || i.ticked);
        let mw = items.iter().map(|i| c.text_width(&i.label, Font::Body)).fold(150.0f32, f32::max) + if signs { 62.0 } else { 40.0 };
        let mw = mw.min(w - 16.0);
        // a long menu in a small window: closer lines
        let rh = ((h - 28.0) / items.len().max(1) as f32).clamp(22.0, parts::MENU_ROW);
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
            draw::layer(c, box_, words, |c| self.menu_items(c, &items, box_, rh, signs));
            unsafe { rt.SetTransform(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 }) };
            return;
        }
        let k = c.ease_from(&("menu", x as i32, y as i32), 0, 0.0, 1.0, 0.12);
        c.soft_shadow(box_, 13.0, 14.0, 0.2 * k);
        c.fill_round(box_, 13.0, p.solid.fade(0.4 + 0.6 * k));
        c.stroke_round(box_, 13.0, p.ring, 1.0);
        self.menu_items(c, &items, box_, rh, signs);
    }

    fn menu_items(&mut self, c: &mut Canvas, items: &[Line], b: Rect, rh: f32, signs: bool) {
        let p = self.pal.clone();
        for (i, it) in items.iter().enumerate() {
            let row = rect(b.x + 6.0, b.y + 6.0 + i as f32 * rh, b.w - 12.0, rh);
            let tx = row.x + if signs { 34.0 } else { 12.0 };
            if it.head {
                if i > 0 {
                    c.hline(row.x + 6.0, row.y, row.w - 12.0, p.line);
                }
                c.text(&it.label, rect(row.x + 10.0, row.y, row.w - 20.0, row.h), Font::SmallBold, p.t3, Align::Left);
                continue;
            }
            let hit = Hit::MenuItem(i);
            let red = if it.danger { parts::readable(p.skin.red, p.solid) } else { p.t1 };
            if self.hovered(&hit) || self.menu_sel == Some(i) {
                c.fill_round(row.inset_xy(0.0, if rh < 28.0 { 0.0 } else { 1.0 }), 8.0, if it.danger { p.skin.red.fade(0.2) } else { p.fill });
            }
            c.note(row, Role::Button, &it.label, self.st(&hit).on(it.ticked), &hit);
            let sign = rect(row.x + 10.0, row.y + (row.h - 15.0) / 2.0, 15.0, 15.0);
            if it.ticked {
                c.icon(&icons::CHECK, sign, parts::readable(p.accent, p.solid));
            } else if let Some(ic) = it.icon {
                if it.full { c.icon_fill(ic, sign, p.accent) } else { c.icon(ic, sign, if it.danger { red } else { p.t2 }) }
            }
            c.text(&it.label, rect(tx, row.y, row.right() - tx - 10.0, row.h), Font::Body, red, Align::Left);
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
        if matches!(modal, Modal::Tags(_)) {
            return self.paint_tags(c, w, h);
        }
        if matches!(modal, Modal::Song(_)) {
            self.paint_song(c, w, h);
            return None;
        }
        if matches!(modal, Modal::Smart(_)) {
            return self.paint_smart(c, w, h);
        }
        let p = self.pal.clone();
        let veil = c.veil(w, h, &"dialog");
        // (a dialog swallows the clicks around it)
        self.hits.add(rect(0.0, 0.0, w, h), Hit::Nothing);
        let mw = (w - 80.0).min(520.0);
        let (title, body, ok, cancel, field): (String, String, Option<String>, String, bool) = match &modal {
            Modal::Import { stage } => {
                let (b, ok, f) = match stage {
                    // the services and how to bring each one (drawn as a list below)
                    ImportStage::Link => (String::new(), Some(tr("Import").to_string()), true),
                    ImportStage::Reading => (tr("Reading the link…").to_string(), None, false),
                    ImportStage::Scrolling { done, total } => {
                        (filled("Reading the playlist's page: {a} of {b} songs", &[&done.to_string(), &total.to_string()]), None, false)
                    }
                    ImportStage::Matching { done, total, name } => {
                        (format!("{name}\n{}", filled("Finding the songs on YouTube Music: {a} of {b}", &[&done.to_string(), &total.to_string()])), None, false)
                    }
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
                                filled("Imported: {a} songs, {b} not found", &[&found.to_string(), &missing.len().to_string()])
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
                                t.push_str(&filled("This link gave {a} of the {b} songs of the playlist.", &[&listed.to_string(), &d.to_string()]));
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
            Modal::DeletePlaylist(id) => (
                tr("Delete playlist").to_string(),
                self.lib.playlist(id).map(|p| p.name.clone()).unwrap_or_default(),
                Some(tr("Delete playlist").to_string()),
                tr("Cancel").to_string(),
                false,
            ),
            Modal::Lyrics | Modal::Share(_) | Modal::Tags(_) | Modal::Smart(_) | Modal::Song(_) => return None,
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
        let howto_h = if howto { 5.0 * 28.0 + 12.0 + BTN_H + 14.0 } else { 0.0 };
        let mh = 68.0 + body_h + howto_h + if field { FIELD_H + 24.0 } else { 6.0 } + BTN_H + 24.0;
        let b = self.dialog(c, w, h, mw, mh, veil);
        let head = rect(b.x + 28.0, b.y + 22.0, mw - 56.0, 28.0);
        c.text(&title, head, Font::Large, p.t1, Align::Left);
        c.note(head, Role::Heading, &title, St::default(), &"dialog title");
        #[cfg(feature = "test-hook")]
        {
            self.modal_texts.1 = b;
        }
        self.said(&title);
        self.said(&body);
        let mut y = b.y + 62.0;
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
            c.progress(bar, *done as f32 / (*total).max(1) as f32, &"import");
        }
        let mut field_rect = None;
        if field {
            let f = rect(b.x + 28.0, y, mw - 56.0, FIELD_H + 4.0);
            let lit = self.edit_for == Some("modal");
            self.dialog_field(c, f, &title, lit, Hit::ModalField);
            let icon = if matches!(modal, Modal::Import { .. } | Modal::Jam(super::jam::Ask::Link(_))) { &ic::LINK } else { &icons::PENCIL };
            c.icon(icon, rect(f.x + 13.0, f.y + 11.0, 16.0, 16.0), p.t3);
            if !lit {
                c.text(&self.modal_text, rect(f.x + 40.0, f.y, f.w - 52.0, f.h), Font::Body, p.t1, Align::Left);
            }
            field_rect = Some(f);
        }
        let by = b.bottom() - 24.0 - BTN_H;
        let mut x = b.right() - 28.0;
        if let Some(ok) = ok {
            let btn = if matches!(modal, Modal::DeletePlaylist(_) | Modal::Jam(super::jam::Ask::End)) {
                Btn::new(&ok).tone(plume_ui::Tone::Danger)
            } else {
                Btn::new(&ok).primary()
            };
            let bw = c.btn_w(&btn);
            x -= bw;
            self.button(c, rect(x, by, bw, BTN_H), &btn, Hit::ModalOk);
            self.said(&ok);
            x -= 10.0;
        }
        let cw = c.btn_w(&Btn::new(&cancel));
        x -= cw;
        self.pill(c, rect(x, by, cw, BTN_H), &cancel, false, Hit::ModalCancel);
        self.said(&cancel);
        // songs copied in Spotify: the way to get what a link could not give (and to bring songs copied one by one)
        if let Modal::Import { stage: ImportStage::Link | ImportStage::Failed(_) | ImportStage::Done { capped: true, .. } } = &modal {
            let label = tr("Paste copied songs");
            let pw = c.btn_w(&Btn::new(label));
            self.pill(c, rect(b.x + 28.0, by, pw, BTN_H), label, false, Hit::Action("paste_songs"));
            self.said(label);
        }
        // (not when a song waits for it: a smart playlist takes none by hand)
        if let Modal::NewPlaylist { with: None } = &modal {
            let btn = Btn::new(tr("Smart playlist…")).icon(&ic::SMART);
            let w = c.btn_w(&btn);
            self.button(c, rect(b.x + 28.0, by, w, BTN_H), &btn, Hit::Smart(super::smart::On::New));
        }
        field_rect
    }

    /// The sheet of a dialog, over the veil (`veil`: what `Canvas::veil` returned); glass with the glass.
    pub fn dialog(&mut self, c: &mut Canvas, w: f32, h: f32, mw: f32, mh: f32, veil: f32) -> Rect {
        let b = rect(((w - mw) / 2.0).round(), ((h - mh) / 2.0).max(10.0).round(), mw, mh);
        if !self.set.glass {
            return c.sheet_at(b, veil);
        }
        self.glass_copy(c, Pane::Menu);
        self.glass_pane(c, b, 20.0, Pane::Menu);
        b
    }

    /// The frame of a text field in a dialog (opaque: the field of Windows in it has this very colour).
    pub fn dialog_field(&mut self, c: &mut Canvas, f: Rect, name: &str, lit: bool, hit: Hit) {
        c.fill_round(f, 11.0, self.pal.solid);
        c.field(f, name, lit, St::default(), &hit);
        self.hits.add(f, hit);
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
            let r = rect(x, y, w, 28.0);
            c.fill_round(rect(r.x, r.y + 9.0, 10.0, 10.0), 5.0, col);
            c.text(name, rect(r.x + 20.0, r.y, 140.0, r.h), Font::BodyBold, p.t1, Align::Left);
            self.said(name);
            c.text(every, rect(r.x + 160.0, r.y, w - 160.0, r.h), Font::Small, p.t2, Align::Left);
            self.said(every);
            y += 28.0;
        }
        // (a playlist saved by another player)
        let file = tr("Open a playlist file (M3U8)…");
        let bw = c.btn_w(&Btn::new(file)).min(w);
        self.pill(c, rect(x, y + 6.0, bw, BTN_H), file, false, Hit::Action("pick_list"));
        self.said(file);
        y + 12.0 + BTN_H + 14.0
    }

    fn paint_toast(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some((text, at)) = self.toast.clone() else { return };
        let (text, undo) = (text.as_str(), self.toast_undo);
        // over the player bar, in the middle of the window
        let floor = if self.now_open { h } else { h - PLAYER_H + 14.0 };
        let word = tr("Undo");
        if !self.set.glass {
            if undo {
                let (r, q) = c.toast_act(w, floor, None, text, word, self.st(&Hit::ToastUndo), &Hit::Toast, &Hit::ToastUndo);
                self.hits.add(r, Hit::Toast);
                self.hits.add(q, Hit::ToastUndo);
            } else {
                let r = c.toast(w, floor, None, text, &Hit::Toast);
                self.hits.add(r, Hit::Toast);
            }
            return;
        }
        let p = self.pal.clone();
        let (age, stays) = (at.elapsed().as_secs_f32(), self.toast_time().as_secs_f32());
        let a = ramp(age, 0.0, 0.2) * (1.0 - ramp(age, stays - 0.4, stays));
        let aw = if undo { c.text_width(word, Font::BodyBold) + 28.0 } else { 0.0 };
        let tw = (c.text_width(text, Font::BodyBold) + 44.0 + aw).min(w - 40.0);
        let r = rect((w - tw) / 2.0, floor - 70.0 + (1.0 - a) * 10.0, tw, 40.0);
        self.glass_pane_with(c, r, 20.0, Pane::Menu, a, None);
        c.text(text, rect(r.x + 20.0, r.y, r.w - 38.0 - aw, r.h), Font::BodyBold, p.t1.fade(a), Align::Left);
        self.hits.add(r, Hit::Toast);
        if undo {
            let q = rect(r.right() - aw - 5.0, r.y + 5.0, aw, r.h - 10.0);
            self.pill(c, q, word, false, Hit::ToastUndo);
        }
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

/// A line of a menu, as it is drawn: some labels carry a sign of their own in front (kept: the tests read them).
struct Line {
    label: String,
    icon: Option<&'static Icon>,
    /// A filled icon (the heart of a liked song).
    full: bool,
    ticked: bool,
    danger: bool,
    /// The title of a part of the menu.
    head: bool,
}

impl Line {
    fn of(label: &str, act: &super::MenuAct) -> Line {
        use super::MenuAct as A;
        let icon = match act {
            A::PlayNext(_) | A::QueueNext(..) => Some(&ic::NEXT),
            A::AddQueue(_) | A::QueueMany(_) => Some(&ic::QUEUE),
            A::Like(_) => Some(&ic::HEART),
            A::Download(_) | A::DownloadPlaylist(_) => Some(&ic::DOWNLOAD),
            A::Radio(_) => Some(&ic::BARS),
            A::GoAlbum(_) => Some(&ic::ALBUM),
            A::GoArtist(_) | A::GoArtistNamed(..) => Some(&ic::MIC),
            A::ShowFile(_) => Some(&icons::FOLDER),
            A::CopyLink(_) => Some(&ic::LINK),
            A::MoveEnd(_, _, true) => Some(&icons::SORT_UP),
            A::MoveEnd(_, _, false) => Some(&icons::SORT_DOWN),
            A::RemoveFrom(..) | A::RemoveMany(..) | A::QueueRemove(..) | A::JamKick(_) => Some(&icons::CLOSE),
            A::NewPlaylistWith(_) => Some(&icons::PLUS),
            A::Rename(_) | A::EditTags(_) => Some(&icons::PENCIL),
            A::SmartEdit(_) => Some(&ic::SMART),
            A::Details(_) => Some(&ic::INFO),
            A::Export(_) => Some(&icons::FILE),
            A::DeletePlaylist(_) => Some(&icons::TRASH),
            A::Share(_) => Some(&icons::SEND),
            A::Lyrics("again") => Some(&icons::SEARCH),
            A::Lyrics("others") => Some(&ic::LYRICS),
            A::Lyrics("import") => Some(&ic::IMPORT),
            _ => None,
        };
        let full = label.starts_with('♥');
        let ticked = matches!(act, A::Output(_, true) | A::Sort(_, true)) || label.starts_with('✓') || label.ends_with('✓');
        Line {
            label: label.trim_matches(|ch: char| ch == '♥' || ch == '♡' || ch == '✓' || ch == '+' || ch.is_whitespace()).to_string(),
            icon,
            full,
            ticked,
            danger: matches!(act, A::DeletePlaylist(_)),
            head: matches!(act, A::Header),
        }
    }
}
