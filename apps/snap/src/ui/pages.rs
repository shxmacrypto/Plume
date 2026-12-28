//! Painting the main window: the sidebar, the page that captures, the history.

use super::{App, Hit, LOGO, Line, Menu, Page, TOAST_SECS, settings_view::lang_choices};
use crate::{
    area,
    cli::{DELAYS, Goal, Pick},
    draw::{self, ic},
    files,
    history::{self, Item, Kind},
    i18n::{fill, tr},
    keys::Hotkey,
    pic, screen,
    settings::Act as Key,
    share,
};
use plume_ui::{
    Align, Btn, Canvas, Color, Font, PaintCx, Rect, Role, St,
    icons::{self, Icon},
    parts::{self, BTN_H, FIELD_H, MenuItem, PAGE_PAD, SIDEBAR_W, TITLE_H},
    rect,
};

const LOGO_KEY: u64 = 1 << 61;
const GAP: f32 = 14.0;
/// Under the picture of a capture: its title, when and how large.
const WORDS_H: f32 = 54.0;
const START_H: f32 = 78.0;

fn thumb_key(id: u64) -> u64 {
    (1 << 60) | id
}

/// How many captures side by side in a width, how wide and how tall each is.
pub fn grid(w: f32) -> (usize, f32, f32) {
    let n = ((w + GAP) / (212.0 + GAP)).floor().max(1.0) as usize;
    let cw = (w - (n - 1) as f32 * GAP) / n as f32;
    (n, cw, (cw * 0.6).round() + WORDS_H)
}

fn cell(i: usize, w: f32) -> Rect {
    let (n, cw, ch) = grid(w);
    rect((i % n) as f32 * (cw + GAP), (i / n) as f32 * (ch + GAP), cw, ch)
}

impl App {
    pub fn st(&self, h: &Hit) -> St {
        St::of(h, self.hover.as_ref(), self.pressed.as_ref())
    }

    /// A control of a scrolled page: nothing to press where it is hidden.
    pub fn put(&mut self, r: Rect, hit: Hit, area: Rect) {
        let r = r.intersect(&area);
        if !r.is_empty() {
            self.hits.add(r, hit);
        }
    }

    pub fn button(&mut self, c: &mut Canvas, r: Rect, b: &Btn, hit: Hit) {
        c.btn(r, b, self.st(&hit), &hit);
        self.hits.add(r, hit);
    }

    pub fn paint_all(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        let t = self.theme.clone();
        let (w, h) = (cx.w, cx.h);
        c.skin(&t);
        c.clear(t.bg);
        self.hits.clear();
        let content = rect(SIDEBAR_W, 0.0, w - SIDEBAR_W, h);
        match self.page {
            Page::Home => self.paint_home(c, content),
            Page::History => self.paint_history(c, content),
            Page::Settings => self.paint_settings(c, content),
        }
        self.paint_sidebar(c, h, cx.active);
        let ids = [Hit::Min, Hit::Max, Hit::Close];
        let hot = ids.iter().position(|i| self.hover == Some(*i) || self.pressed == Some(*i));
        for (r, id) in c.window_buttons(w, cx.maximized, cx.active, hot, &ids).into_iter().zip(ids) {
            self.hits.add(r, id);
        }
        self.paint_menu(c, w, h);
        if let Some((words, at)) = &self.toast
            && at.elapsed().as_secs_f32() < TOAST_SECS
        {
            let r = c.toast(w, h, Some(&icons::CHECK), words, &"toast");
            self.hits.add(r, Hit::Toast);
        }
    }

    fn paint_menu(&mut self, c: &mut Canvas, w: f32, h: f32) {
        let Some(m) = &self.menu else { return };
        let none = MenuItem::new("");
        let items: Vec<MenuItem> = m
            .lines
            .iter()
            .map(|l| match l {
                Some(l) => MenuItem { icon: l.icon, keys: l.keys, danger: l.danger, ticked: l.ticked, ..MenuItem::new(&l.label) },
                None => MenuItem { ..none },
            })
            .collect();
        let ids: Vec<Hit> = (0..items.len()).map(Hit::Line).collect();
        let (mw, _) = c.menu_size(&items);
        let mut at = m.at;
        at.x = at.x.min(w - mw - 8.0).max(8.0);
        self.hits.add(rect(0.0, 0.0, w, h), Hit::Shut);
        for (r, id) in c.menu(at, (w, h), &items, m.hot, &ids).into_iter().zip(ids) {
            if !r.is_empty() {
                self.hits.add(r, id);
            }
        }
    }

    /// The languages, under their button.
    pub fn lang_menu(&mut self) {
        let Some(r) = self.hits.rect_of(|h| *h == Hit::Lang) else { return };
        let cur = super::settings_view::lang_index(&self.set.lang);
        let lines = lang_choices()
            .into_iter()
            .enumerate()
            .map(|(i, (code, name))| Some(Line { label: name.into(), icon: None, keys: "", danger: false, ticked: i == cur, act: super::Pickable::Lang(code) }))
            .collect();
        // (it is moved left so that its right edge is the button's: see `paint_menu`)
        self.menu = Some(Menu { at: plume_ui::pt(r.right() - 176.0, r.bottom() + 4.0), lines, hot: Some(cur) });
    }

    fn paint_sidebar(&mut self, c: &mut Canvas, h: f32, active: bool) {
        let t = self.theme.clone();
        c.sidebar(h);
        c.app_name(18.0, SIDEBAR_W - 30.0, "Plume Snap", active, LOGO_KEY, || pic::png_source(LOGO));
        let mut y = TITLE_H + 14.0;
        let n = self.history.items.len();
        for (page, icon, label, badge) in [
            (Page::Home, &ic::CAMERA, tr("Capture"), String::new()),
            (Page::History, &ic::HISTORY, tr("History"), if n > 0 { n.to_string() } else { String::new() }),
        ] {
            let r = rect(10.0, y, SIDEBAR_W - 20.0, parts::NAV_H);
            let hit = Hit::Nav(page);
            c.nav(r, icon, label, &badge, self.st(&hit).on(self.page == page), &hit);
            self.hits.add(r, hit);
            y += parts::NAV_H + 4.0;
        }
        let bottom = h - parts::NAV_H - 14.0;
        let r = rect(10.0, bottom, SIDEBAR_W - 20.0, parts::NAV_H);
        let hit = Hit::Nav(Page::Settings);
        c.nav(r, &icons::GEAR, tr("Settings"), "", self.st(&hit).on(self.page == Page::Settings), &hit);
        self.hits.add(r, hit);

        // the key that captures, and what happens to it
        let print = self.set.print_screen && (self.print_ok || crate::keys::off_for_test());
        let key = if print { tr("Print Screen").to_string() } else { Hotkey::parse(&self.set.key_area).map(|k| k.label()).unwrap_or_default() };
        let ok = print || self.key_ok[0];
        let line = if key.is_empty() {
            tr("No shortcut: choose one in the settings.")
        } else if !ok {
            tr("Another app uses it: choose other keys in the settings.")
        } else {
            tr("Freezes the screen, from any app.")
        };
        let tw = SIDEBAR_W - 56.0;
        let lh = c.text_height(line, tw, Font::Small);
        let ch = 14.0 + 22.0 + 4.0 + lh + 12.0;
        let card = rect(14.0, bottom - 12.0 - ch, SIDEBAR_W - 28.0, ch);
        c.card(card);
        c.icon(&ic::KEYS, rect(card.x + 14.0, card.y + 17.0, 16.0, 16.0), draw::accent_ink(&t));
        c.text(if key.is_empty() { "—" } else { &key }, rect(card.x + 38.0, card.y + 14.0, card.w - 46.0, 22.0), Font::BodyBold, t.t1, Align::Left);
        let ink = if ok { t.t2 } else { parts::readable(t.red, t.bg2) };
        c.text_block(line, rect(card.x + 14.0, card.y + 40.0, tw, lh), Font::Small, ink);
    }

    // ---- capture ----

    fn paint_home(&mut self, c: &mut Canvas, content: Rect) {
        let t = self.theme.clone();
        let area = rect(content.x, TITLE_H - 6.0, content.w, content.h - TITLE_H + 6.0);
        let (x, w) = (area.x + PAGE_PAD, area.w - 2.0 * PAGE_PAD);
        self.scroll = self.scroll.clamp(0.0, (self.content_h - area.h).max(0.0));
        self.view_h = area.h;
        c.clip(area);
        let mut y = TITLE_H - self.scroll;

        // the delay, at the right of the title
        let labels: Vec<String> = DELAYS.iter().map(|d| if *d == 0 { tr("At once").to_string() } else { format!("{d} s") }).collect();
        let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let dw = c.choices_w(&refs);
        let r = rect(x + w - dw, y + 2.0, dw, BTN_H);
        let ids: Vec<Hit> = (0..refs.len()).map(Hit::Delay).collect();
        let hot = ids.iter().position(|h| self.hover == Some(*h));
        for (q, id) in c.choices(r, &refs, self.delay_index(), hot, &ids).into_iter().zip(ids) {
            self.put(q, id, area);
        }
        let lw = c.text_width(tr("Delay"), Font::Small) + 12.0;
        c.text(tr("Delay"), rect(r.x - lw, r.y, lw, BTN_H), Font::Small, t.t3, Align::Left);
        y = c.page_title(x, y, r.x - lw - x - 12.0, tr("Capture"), tr("The screen freezes: choose, draw on it, and it is copied or saved."));

        let screens = screen::monitors().len();
        let keys = Key::ALL.map(|k| Hotkey::parse(self.set.key(k)).map(|h| h.label()).unwrap_or_default());
        let of = |k: Key| keys[k as usize].clone();
        let area_key = if self.set.print_screen { tr("Print Screen").to_string() } else { of(Key::Area) };
        let pic = |p| Hit::Start(Goal::Picture, p);
        let mut list: Vec<(Hit, &Icon, &str, &str, String)> = vec![
            (pic(Pick::Area), &ic::AREA, tr("Area"), tr("Drag, then adjust and draw"), area_key),
            (pic(Pick::Window), &ic::WINDOW, tr("Window"), tr("Click the one you want"), of(Key::Window)),
            (pic(Pick::Screen), &ic::SCREEN, tr("Whole screen"), tr("The one with the pointer"), of(Key::Screen)),
        ];
        if screens > 1 {
            list.push((pic(Pick::All), &ic::SCREENS, tr("All screens"), tr("In one picture"), String::new()));
        }
        if self.set.last.is_some() {
            list.push((Hit::Again, &ic::AGAIN, tr("Same area again"), tr("Exactly where it was"), of(Key::Again)));
        }
        y = self.starts(c, x, y, w, area, &list);

        y = c.group_title(x, y + 10.0, w, tr("More than a picture"));
        let going = self.going.is_some();
        let list = [
            (
                Hit::Start(Goal::Record, Pick::Area),
                if going { &ic::STOP } else { &ic::RECORD },
                if going { tr("Stop and save") } else { tr("Record the screen") },
                tr("A video of an area, a window or a screen"),
                of(Key::Record),
            ),
            (Hit::Start(Goal::Text, Pick::Area), &ic::READ, tr("Read text"), tr("Copies the words of an area"), of(Key::Text)),
            (Hit::Start(Goal::Color, Pick::Area), &ic::DROPPER, tr("Colour"), tr("Copies the colour of a pixel"), of(Key::Color)),
        ];
        y = self.starts(c, x, y, w, area, &list);

        let (n, _, ch) = grid(w);
        let recent: Vec<u64> = self.history.items.iter().take(n).map(|i| i.id).collect();
        if recent.is_empty() {
            self.keep_thumbs(c, &[]);
        } else {
            y = c.group_title(x, y + 10.0, w, tr("Recent"));
            for (i, id) in recent.iter().enumerate() {
                self.paint_item(c, cell(i, w).offset(x, y), *id, area);
            }
            self.keep_thumbs(c, &recent);
            y += ch + GAP;
        }
        c.unclip();
        self.content_h = y + self.scroll - area.y + 12.0;
        self.scrollbar(c, area);
    }

    /// The large buttons that start something, as many in a row as fit. Returns the y under them.
    fn starts(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, area: Rect, list: &[(Hit, &Icon, &str, &str, String)]) -> f32 {
        let t = self.theme.clone();
        let n = ((w + GAP) / (250.0 + GAP)).floor().clamp(1.0, 3.0) as usize;
        let cw = (w - (n - 1) as f32 * GAP) / n as f32;
        for (i, (hit, icon, label, sub, key)) in list.iter().enumerate() {
            let r = rect(x + (i % n) as f32 * (cw + GAP), y + (i / n) as f32 * (START_H + GAP), cw, START_H);
            let name = if key.is_empty() { format!("{label}. {sub}") } else { format!("{label}. {sub}. {key}") };
            c.card_pick(r, &name, self.st(hit), hit);
            self.put(r, *hit, area);
            let q = rect(r.x + 16.0, r.y + (START_H - 42.0) / 2.0, 42.0, 42.0);
            c.fill_round(q, 12.0, t.accent.fade(if t.dark { 0.2 } else { 0.13 }));
            c.icon(icon, q.centered(21.0, 21.0), draw::accent_ink(&t));
            let tx = q.right() + 14.0;
            let sh = c.text_height(sub, r.right() - tx - 12.0, Font::Small).min(32.0);
            let top = r.y + (START_H - 20.0 - sh) / 2.0;
            let mut tw = r.right() - tx - 14.0;
            if !key.is_empty() {
                let kw = c.text_width(key, Font::Small) + 14.0;
                if c.text_width(label, Font::BodyBold) + kw + 8.0 < tw {
                    let k = rect(r.right() - 12.0 - kw, top, kw, 20.0);
                    c.fill_round(k, 6.0, t.fill2);
                    c.text(key, k, Font::Small, t.t2, Align::Center);
                    tw -= kw + 8.0;
                }
            }
            c.text(label, rect(tx, top, tw, 20.0), Font::BodyBold, t.t1, Align::Left);
            c.text_block(sub, rect(tx, top + 20.0, r.right() - tx - 12.0, sh), Font::Small, t.t3);
        }
        y + list.len().div_ceil(n) as f32 * (START_H + GAP)
    }

    // ---- history ----

    /// The captures that answer the search.
    pub fn found(&self) -> Vec<u64> {
        self.history.find(&self.query, plume_ui::dates::lang(crate::i18n::french()))
    }

    fn list_area(&self, w: f32, h: f32) -> Rect {
        rect(SIDEBAR_W, TITLE_H + 76.0, w - SIDEBAR_W, h - TITLE_H - 76.0)
    }

    /// Scrolls so that the capture at this place of the list is seen whole.
    pub fn reveal(&mut self, i: usize) {
        let Some((w, _)) = crate::sys::window_client(self.win.hwnd) else { return };
        let r = cell(i, w as f32 / self.win.scale() - SIDEBAR_W - 2.0 * PAGE_PAD);
        self.scroll = self.scroll.min(r.y).max(r.bottom() + GAP - self.view_h).max(0.0);
    }

    fn paint_history(&mut self, c: &mut Canvas, content: Rect) {
        let t = self.theme.clone();
        let area = self.list_area(content.right(), content.h);
        let (x, w) = (area.x + PAGE_PAD, area.w - 2.0 * PAGE_PAD);
        let list = self.found();
        let total = self.history.items.len();
        self.view_h = area.h;

        // the search and the folder, at the right of the title
        let mut right = x + w;
        let b = Btn::new(tr("Open the folder")).icon(&icons::FOLDER);
        let bw = c.btn_w(&b);
        self.button(c, rect(right - bw, TITLE_H + 1.0, bw, BTN_H), &b, Hit::Folder);
        right -= bw + 10.0;
        let sw = (w - bw - 190.0).clamp(170.0, 280.0);
        let sr = rect(right - sw, TITLE_H, sw, FIELD_H);
        c.field(sr, tr("Search"), self.searching, self.st(&Hit::Search), &Hit::Search);
        c.icon(&icons::SEARCH, rect(sr.x + 12.0, sr.y + 9.0, 16.0, 16.0), t.t3);
        self.hits.add(sr, Hit::Search);
        if !self.searching {
            c.text(tr("Search a title, an app, a date"), rect(sr.x + 34.0, sr.y, sr.w - 44.0, sr.h), Font::Body, t.t3, Align::Left);
        } else if !self.query.is_empty() {
            let q = rect(sr.right() - 29.0, sr.y + 5.0, 24.0, 24.0);
            c.btn(q, &Btn::round(&icons::CLOSE, tr("Clear the search")), self.st(&Hit::ClearSearch), &Hit::ClearSearch);
            self.hits.add(q, Hit::ClearSearch);
        }
        let old = std::mem::replace(&mut self.search_at, sr);
        if self.searching && old != sr {
            // (the field of Windows follows its frame)
            self.win.edit_place(rect(sr.x + 32.0, sr.y + 2.0, sr.w - 62.0, sr.h - 4.0));
        }
        let sub = if !self.query.is_empty() {
            fill(tr("{} found"), &[&list.len().to_string()])
        } else if total == 0 {
            tr("On this PC only.").to_string()
        } else {
            fill(tr("Captures: {}   ·   Not saved elsewhere: {}"), &[&total.to_string(), &files::size_text(self.history.weight())])
        };
        c.page_title(x, TITLE_H, sr.x - x - 12.0, tr("History"), &sub);

        if list.is_empty() {
            let r = rect(x, area.y, w, area.h - 20.0);
            if total == 0 {
                c.empty(r, &ic::CAMERA, tr("No capture yet"), tr("What you capture is kept here, so that you find it again even when you forgot to save it."));
            } else {
                c.empty(r, &icons::SEARCH, tr("Nothing found"), tr("Try a word of the window's title, the name of an app, or a month."));
            }
            self.content_h = 0.0;
            self.keep_thumbs(c, &[]);
            return;
        }
        let (n, _, ch) = grid(w);
        self.columns = n;
        self.content_h = list.len().div_ceil(n) as f32 * (ch + GAP) + 10.0;
        self.scroll = self.scroll.clamp(0.0, (self.content_h - area.h).max(0.0));
        c.clip(area);
        let mut seen = vec![];
        for (i, id) in list.iter().enumerate() {
            let r = cell(i, w).offset(x, area.y - self.scroll);
            if r.bottom() < area.y || r.y > area.bottom() {
                continue;
            }
            seen.push(*id);
            self.paint_item(c, r, *id, area);
        }
        self.keep_thumbs(c, &seen);
        c.unclip();
        self.scrollbar(c, area);
    }

    /// Only the pictures on the screen stay in memory.
    fn keep_thumbs(&mut self, c: &mut Canvas, seen: &[u64]) {
        for id in std::mem::take(&mut self.thumbs) {
            if seen.contains(&id) {
                self.thumbs.insert(id);
            } else {
                c.forget_image(thumb_key(id));
            }
        }
    }

    fn paint_item(&mut self, c: &mut Canvas, r: Rect, id: u64, area: Rect) {
        let t = self.theme.clone();
        let Some(i) = self.history.get(id).cloned() else { return };
        let hit = Hit::Item(id);
        let on = self.sel == Some(id) && self.page == Page::History;
        let l = plume_ui::dates::lang(crate::i18n::french());
        let when = history::when_text(&i.at, l);
        let title = name_of(&i);
        let hot = self.hover == Some(hit) || self.hover == Some(Hit::ItemMenu(id));
        c.card_pick(r, &format!("{title}, {when}"), self.st(&hit).on(on), &hit);
        self.put(r, hit, area);

        let p = rect(r.x + 6.0, r.y + 6.0, r.w - 12.0, r.h - WORDS_H - 4.0);
        c.fill_round(p, 8.0, t.fill);
        let (pw, ph) = area::fit(i.w.max(1) as f32, i.h.max(1) as f32, p.w - 8.0, p.h - 8.0);
        let file = self.history.thumb(id);
        if !self.thumbs.contains(&id) {
            c.forget_image(thumb_key(id));
            if file.is_file() {
                self.thumbs.insert(id);
            }
        }
        if self.thumbs.contains(&id) {
            // (never larger than it is)
            let k = (i.w as f32 / pw / c.scale()).min(1.0);
            c.image(thumb_key(id), p.centered(pw * k, ph * k), 1.0, || std::fs::read(&file).ok().and_then(|b| pic::decode(&b)).and_then(|b| pic::source(&b)));
        } else {
            c.icon(if i.kind == Kind::Video { &ic::FILM } else { &ic::CAMERA }, p.centered(26.0, 26.0), t.t3);
        }
        let mut bx = p.x + 7.0;
        let by = p.bottom() - 27.0;
        let mut pill = |c: &mut Canvas, icon: &Icon, words: &str| {
            let w = c.text_width(words, Font::SmallBold) + 31.0;
            let q = rect(bx, by, w, 20.0);
            c.fill_round(q, 10.0, Color::hexa(0x16171b, 0.8));
            c.icon(icon, rect(q.x + 7.0, q.y + 4.0, 12.0, 12.0), Color::hex(0xffffff));
            c.text(words, rect(q.x + 23.0, q.y, w - 26.0, q.h), Font::SmallBold, Color::hex(0xffffff), Align::Left);
            bx += w + 6.0;
        };
        // (a video saved without having been read: nothing is known of it)
        let known = i.w > 0 && i.h > 0;
        if i.kind == Kind::Video && known {
            pill(c, &ic::PLAY, &history::length(i.secs));
        }
        let left = if i.link.is_empty() { 0 } else { share::days_left(i.link_end, share::now()) };
        if left > 0 {
            pill(c, &ic::SHARE, &if left == 1 { tr("1 day left").to_string() } else { fill(tr("{} days left"), &[&left.to_string()]) });
        }
        if hot || on {
            let q = rect(p.right() - 33.0, p.y + 5.0, 28.0, 28.0);
            let m = Hit::ItemMenu(id);
            c.fill_round(q, 8.0, t.solid.fade(0.94));
            c.btn(q, &Btn::round(&icons::MORE, tr("More")), self.st(&m), &m);
            self.put(q, m, area);
        }
        let ty = r.bottom() - WORDS_H + 8.0;
        c.text(&title, rect(r.x + 12.0, ty, r.w - 24.0, 19.0), Font::BodyBold, t.t1, Align::Left);
        let size = if known { format!("{} × {}", i.w, i.h) } else { String::new() };
        let zw = c.text_width(&size, Font::Small) + 2.0;
        c.text(&when, rect(r.x + 12.0, ty + 19.0, r.w - 30.0 - zw, 18.0), Font::Small, t.t3, Align::Left);
        c.text(&size, rect(r.right() - 12.0 - zw, ty + 19.0, zw, 18.0), Font::Small, t.t3, Align::Left);
        c.note(
            rect(r.x + 12.0, ty + 19.0, r.w - 24.0, 18.0),
            Role::Text,
            &if known { format!("{when}, {size}") } else { when.clone() },
            St::default(),
            &("when", id),
        );
    }

    pub fn scrollbar(&mut self, c: &mut Canvas, area: Rect) {
        self.view_h = area.h;
        let mut st = self.st(&Hit::Scroll);
        st.down |= self.drag.is_some();
        if let Some(r) = c.scroll_bar(area, self.content_h, self.scroll, st, &Hit::Scroll) {
            self.hits.add(r, Hit::Scroll);
        }
    }
}

/// The title of the window it shows, else the app, else what it is.
fn name_of(i: &Item) -> String {
    [&i.title, &i.app]
        .into_iter()
        .find(|s| !s.trim().is_empty())
        .cloned()
        .unwrap_or_else(|| if i.kind == Kind::Video { tr("Video") } else { tr("Capture") }.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captures_fill_the_width_and_never_overlap() {
        for w in [180.0, 430.0, 760.0, 1500.0] {
            let (n, cw, ch) = grid(w);
            assert!((n as f32 * (cw + GAP) - GAP - w).abs() < 0.1, "{w}");
            assert!(n == 1 || cw >= 212.0);
            for i in 1..12 {
                let (a, b) = (cell(i - 1, w), cell(i, w));
                assert!(b.x >= a.right() || b.y >= a.bottom());
                assert!(b.right() <= w + 0.1 && b.h == ch);
            }
        }
    }
}
