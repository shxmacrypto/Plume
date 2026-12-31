//! The pages, and what clicks, drags and menus do.

use super::{
    App, Card, CardKind, Dl, Drag, Hit, ImportStage, Menu, MenuAct, Modal, Panel, ROW_H, TOP_H, View,
    draw::{self, ic},
    liquid,
};
use crate::{
    art,
    audio::Cmd,
    i18n::{fill, tr},
    library::{Track, clock},
    order::Sort,
};
use plume_ui::{
    Align, Btn, Canvas, Color, Cx, Font, Pt, Rect, Role, St, icons,
    icons::Icon,
    parts::{BTN_H, CARD_R, FIELD_H},
    rect,
};

fn greeting() -> &'static str {
    use windows::Win32::System::SystemInformation::GetLocalTime;
    let h = unsafe { GetLocalTime() }.wHour;
    if (5..12).contains(&h) {
        tr("Good morning")
    } else if (12..18).contains(&h) {
        tr("Good afternoon")
    } else {
        tr("Good evening")
    }
}

/// The library's albums and artists as Home, Albums and Artists show them, kept until the library changes. Each
/// image used to make them again: a look at the disk for every song, and on Artists every song for every artist (a
/// big library drew a page in a quarter of a second).
#[derive(Default)]
pub struct Shelf {
    /// What they were made from (`lib_stamp`); None: not made yet.
    stamp: Option<super::LibStamp>,
    /// (artist, album, its songs, cover), the most recently added first.
    albums: Vec<(String, String, Vec<String>, Option<String>)>,
    /// (artist, how many songs, picture).
    artists: Vec<(String, usize, Option<String>)>,
}

impl App {
    /// The songs of the page, in order (what Play plays).
    pub fn page_keys(&mut self) -> Vec<String> {
        match &self.view {
            View::Search if self.query.trim().is_empty() => self.foryou_keys(),
            View::Search => {
                let mut v = self.local_results.clone();
                let (first, last) = if self.loose_first { (&self.loose, &self.results) } else { (&self.results, &self.loose) };
                for k in first.iter().chain(last) {
                    if !v.contains(k) {
                        v.push(k.clone());
                    }
                }
                v
            }
            View::Home | View::Albums | View::Artists | View::Settings | View::Accounts | View::Account => {
                self.lib.recent.iter().filter(|k| self.lib.tracks.contains_key(*k)).take(50).cloned().collect()
            }
            _ => {
                self.refresh_rows();
                self.rows.clone()
            }
        }
    }

    pub fn page_title(&self) -> String {
        match &self.view {
            View::Home => tr("Home").into(),
            View::Search if self.query.trim().is_empty() => tr("For you").into(),
            View::Search => self.query.clone(),
            View::Songs => tr("Songs").into(),
            View::Albums => tr("Albums").into(),
            View::Artists => tr("Artists").into(),
            View::Liked => tr("Liked songs").into(),
            View::Downloads => tr("Downloads").into(),
            View::Playlist(id) => self.lib.playlist(id).map(|p| p.name.clone()).unwrap_or_default(),
            View::Album(k) => k.split('\u{1}').nth(1).unwrap_or("").to_string(),
            View::Artist(a) => super::artist::target(a).0,
            View::Release(id) => self.release_title(id),
            View::Settings => tr("Settings").into(),
            View::Made(id) => self.made_title(id),
            View::Recap => tr("Recap").into(),
            View::Accounts => tr("Accounts").into(),
            View::Account => tr("Plume account").into(),
        }
    }

    pub fn paint_page(&mut self, c: &mut Canvas, page: Rect) {
        let p = self.pal.clone();
        c.clip(page);
        self.view_h = page.h;
        self.row_tops.clear();
        self.row_stop = false;
        self.find_rect = None;
        // a glow of the accent (or of the cover of the page) at the top
        let tint = self.page_tint().unwrap_or(p.accent);
        let glow = if p.dark { 0.32 } else { 0.18 };
        draw::fade_v(c, rect(page.x, page.y, page.w, 340.0), tint.fade(glow), tint.fade(0.0));
        let glass = self.set.glass;
        if glass
            && matches!(self.view, View::Home | View::Search | View::Albums | View::Artists | View::Recap | View::Settings | View::Accounts | View::Account)
        {
            // the cards of the page are glass over the background
            c.unclip();
            self.glass_copy(c, liquid::Pane::Card);
            c.clip(page);
        }
        let x = page.x + 28.0;
        let w = page.w - 56.0;
        // (with the glass: a new page rises in on a spring)
        let arrive = self.page_in();
        let top = TOP_H + 16.0 - self.scroll + (1.0 - arrive) * 46.0;
        let mut h = 0.0;
        draw::layer(c, page, (arrive * 1.6).clamp(0.0, 1.0), |c| {
            h = match self.view.clone() {
                View::Home => self.paint_home(c, x, top, w, page),
                View::Search => self.paint_search(c, x, top, w, page),
                View::Albums => self.paint_albums(c, x, top, w, page),
                View::Artists => self.paint_artists(c, x, top, w, page),
                View::Settings => self.paint_settings(c, x, top, w, page),
                View::Made(_) => self.paint_made(c, x, top, w, page),
                View::Recap => self.paint_recap(c, x, top, w, page),
                View::Accounts => self.paint_accounts(c, x, top, w, page),
                View::Account => self.paint_account(c, x, top, w),
                View::Artist(_) => self.paint_artist(c, x, top, w, page),
                _ => self.paint_list(c, x, top, w, page),
            }
        });
        self.content_h = h + TOP_H + 60.0;
        let max = (self.content_h - self.view_h).max(0.0);
        if self.scroll_to > max {
            self.scroll_to = max;
        }
        if !glass {
            self.paint_top_veil(c, page, tint, glow);
        }
        let area = rect(page.x, page.y + TOP_H, page.w - 3.0, page.h - TOP_H - 8.0);
        let mut st = self.st(&Hit::Scrollbar);
        st.down |= matches!(self.drag, Some(Drag::Scrollbar(..)));
        // (the page is seen from under the search bar: its own height is longer by that much)
        if let Some(r) = c.scroll_bar(area, self.content_h - self.view_h + area.h, self.scroll, st, &Hit::Scrollbar) {
            self.hits.add(r, Hit::Scrollbar);
        }
        c.unclip();
    }

    /// A veil of the page's own background under the back, forward and search buttons: what scrolls up melts into
    /// it instead of being cut under the buttons. It comes in with the first pixels of scrolling, so the top of a
    /// page at rest looks the same as before.
    fn paint_top_veil(&self, c: &mut Canvas, page: Rect, tint: Color, glow: f32) {
        let k = (self.scroll / 48.0).clamp(0.0, 1.0);
        if k <= 0.0 {
            return;
        }
        let p = &self.pal;
        // the background at a height: the window's color under the glow, which fades out over 340 px
        let bg_at = |y: f32| tint.fade(glow * (1.0 - y / 340.0).max(0.0)).over(p.bg);
        let (solid, end) = (TOP_H - 14.0, TOP_H + 14.0);
        // behind the buttons nothing of the page is read any more; under them, a short fall to nothing
        c.gradient_v(rect(page.x, page.y, page.w, solid), bg_at(0.0).fade(0.97 * k), bg_at(solid).fade(0.94 * k));
        c.gradient_v(rect(page.x, page.y + solid, page.w, end - solid), bg_at(solid).fade(0.94 * k), bg_at(end).fade(0.0));
    }

    /// The color of the page's picture (a playlist's cover), for the glow at the top.
    fn page_tint(&mut self) -> Option<Color> {
        let src = match &self.view {
            View::Playlist(id) => {
                self.lib.playlist(id).and_then(|pl| pl.cover.clone().or_else(|| pl.tracks.first().and_then(|k| self.lib.tracks.get(k)).and_then(art::source)))
            }
            View::Album(_) | View::Artist(_) | View::Release(_) => {
                self.refresh_rows();
                self.rows.first().and_then(|k| self.lib.tracks.get(k)).and_then(art::source)
            }
            View::Liked => return Some(Color::hex(0x6d4aff)),
            _ => return None,
        }?;
        self.ensure_palette(&src);
        self.palette_of(&src).and_then(|p| p.first().copied()).map(art::vivid)
    }

    pub(super) fn section(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, title: &str) -> f32 {
        let p = self.pal.clone();
        let r = rect(x, y, w, 34.0);
        draw::text(c, title, r, 22.0, 700, p.t1, Align::Left);
        c.note(r, Role::Heading, title, St::default(), &("section", title, (y + self.scroll) as i32));
        y + 44.0
    }

    /// The name of a page, big, at its top.
    pub(super) fn big_title(&mut self, c: &mut Canvas, r: Rect, title: &str) {
        draw::text(c, title, r, 32.0, 800, self.pal.t1, Align::Left);
        c.note(r, Role::Heading, title, St::default(), &"page title");
    }

    /// How many cards go side by side in `w`, for `n` of them: about 176 wide; fewer and wider ones, or more and
    /// narrower ones, when that fills every row (no hole at the end of a short row).
    pub(super) fn per_row(w: f32, n: usize) -> usize {
        const GAP: f32 = 18.0;
        let fit = |cw: f32| ((w + GAP) / (cw + GAP)).floor().max(1.0) as usize;
        let usual = fit(176.0);
        if n == 0 || n.is_multiple_of(usual) || n > 3 * usual {
            return usual;
        }
        // (never wider than 320, the size their pictures are read at)
        let (least, most) = (((w + GAP) / (320.0 + GAP)).ceil().max(1.0) as usize, fit(148.0));
        (least..=most).filter(|c| n.is_multiple_of(*c)).min_by_key(|c| c.abs_diff(usual)).unwrap_or(usual)
    }

    /// Cards in a row (or a grid when `wrap`), each a cover, a title and a line. Returns the bottom.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn cards_grid(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, page: Rect, cards: Vec<Card>, wrap: bool, round: bool) -> f32 {
        let p = self.pal.clone();
        let gap = 18.0;
        // (one row: as many as fit; a page of its own: its rows are full but the last)
        let usual = Self::per_row(w, 0);
        let per_row = if wrap || cards.len() < usual { Self::per_row(w, cards.len()) } else { usual };
        let cw = (w - gap * (per_row as f32 - 1.0)) / per_row as f32;
        let count = if wrap { cards.len() } else { cards.len().min(per_row) };
        let ch = cw + 64.0;
        let base = self.cards.len();
        let mut bottom = y;
        for (i, card) in cards.into_iter().take(count).enumerate() {
            let (col, row) = (i % per_row, i / per_row);
            let r = rect(x + col as f32 * (cw + gap), y + row as f32 * (ch + gap), cw, ch);
            bottom = r.bottom();
            let idx = base + i;
            let hit = Hit::Card(idx);
            // (said even out of sight: Tab goes there and the page scrolls)
            let name = if card.sub.is_empty() { card.title.clone() } else { format!("{}, {}", card.title, card.sub) };
            c.note(r, Role::Item, &name, self.st(&hit), &hit);
            if r.bottom() < page.y || r.y > page.bottom() {
                self.cards.push(card);
                continue;
            }
            let hot = self.hovered(&hit) || self.hovered(&Hit::CardPlay(idx));
            if self.set.glass {
                // a pane of glass under each card, swelling in one after the other
                let k = self.card_in(i);
                let pane = liquid::squeeze(r.inset(-8.0), (0.9 + 0.1 * k, 0.86 + 0.14 * k));
                let sq = self.squish(&hit);
                self.glass_pane_with(c, liquid::squeeze(pane, sq), 16.0, liquid::Pane::Card, k.clamp(0.0, 1.0), Some((r.w + 16.0, r.h + 16.0)));
            } else {
                let k = c.ease_from(&("card", idx), 0, 0.0, hot as u8 as f32, 0.13);
                c.fill_round(r.inset(-8.0), CARD_R, p.t1.fade(0.07 * k));
            }
            let cover = rect(r.x, r.y, cw, cw);
            if matches!(card.kind, CardKind::Liked) {
                draw::rounded(c, cover, 10.0, |c| c.gradient_v(cover, Color::hex(0x6d4aff), Color::hex(0xc3b7ff)));
                c.icon_fill(&ic::HEART, rect(cover.x + cw * 0.35, cover.y + cw * 0.35, cw * 0.3, cw * 0.3), Color::hex(0xffffff));
            } else if let CardKind::Made(id) = &card.kind {
                self.made_cover(c, id, cover, 10.0, 320);
            } else {
                self.cover(c, card.cover.as_deref(), cover, if round { cw / 2.0 } else { 10.0 }, 320);
            }
            // (Tab has the card itself: it opens, and its page plays)
            if hot && !matches!(card.kind, CardKind::Artist(_)) {
                let pb = rect(cover.right() - 54.0, cover.bottom() - 54.0, 44.0, 44.0);
                c.fill_round(pb, 22.0, p.accent);
                c.icon_fill(&ic::PLAY, rect(pb.x + 13.0, pb.y + 12.0, 20.0, 20.0), p.on_accent);
                self.hits.add(pb, Hit::CardPlay(idx));
            }
            let align = if round { Align::Center } else { Align::Left };
            c.text(&card.title, rect(r.x, cover.bottom() + 10.0, cw, 22.0), Font::BodyBold, p.t1, align);
            self.hits.add(r, hit);
            // a song's or an album's line is its artists: each one a link
            match &card.kind {
                CardKind::Track(k) => {
                    let k = k.clone();
                    self.artist_links(c, &card.sub, &k, rect(r.x, cover.bottom() + 32.0, cw, 20.0), Font::Small, p.t3, p.t1, align);
                }
                CardKind::Album(_) => {
                    self.artist_links(c, &card.sub, "", rect(r.x, cover.bottom() + 32.0, cw, 20.0), Font::Small, p.t3, p.t1, align);
                }
                _ => c.text(&card.sub, rect(r.x, cover.bottom() + 32.0, cw, 20.0), Font::Small, p.t3, align),
            }
            self.cards.push(card);
        }
        bottom + 18.0
    }

    fn playlist_card(&self, id: &str) -> Option<Card> {
        let pl = self.lib.playlist(id)?;
        let cover = pl.cover.clone().or_else(|| pl.tracks.first().and_then(|k| self.lib.tracks.get(k)).and_then(art::source));
        let n = pl.tracks.len();
        Some(Card {
            kind: CardKind::Playlist(pl.id.clone()),
            title: pl.name.clone(),
            sub: if n == 1 { tr("1 song").into() } else { fill(tr("{n} songs"), &[&n.to_string()]) },
            cover,
        })
    }

    /// The albums and artists of the library, made again only when the page is opened or the library changed.
    fn shelf(&mut self) {
        let fresh = self.rows_for.as_ref() != Some(&self.view);
        // (these pages have no rows of their own: this marks the page as up to date, as for the others)
        self.refresh_rows();
        let stamp = self.lib_stamp();
        if !fresh && self.shelf.stamp == Some(stamp) {
            return;
        }
        self.shelf.stamp = Some(stamp);
        let albums: Vec<(String, String, Vec<String>, Option<String>)> = self
            .lib
            .albums()
            .into_iter()
            .map(|(ar, al, keys)| {
                let cover = keys.first().and_then(|k| self.lib.tracks.get(k)).and_then(art::source);
                (ar, al, keys, cover)
            })
            .collect();
        // an artist's picture: the cover of the first song (by its key) whose artists start with that name, found in
        // the songs sorted by artists (each artist used to go through every song)
        let mut lines: Vec<(String, &str)> = self.lib.tracks.values().map(|t| (t.artist.to_lowercase(), t.key.as_str())).collect();
        lines.sort_unstable();
        let artists = self
            .lib
            .artists()
            .into_iter()
            .map(|(name, n)| {
                let lower = name.to_lowercase();
                let from = lines.partition_point(|(a, _)| a.as_str() < lower.as_str());
                let first = lines[from..].iter().take_while(|(a, _)| a.starts_with(&lower)).map(|(_, k)| *k).min();
                (name, n, first.and_then(|k| self.lib.tracks.get(k)).and_then(art::source))
            })
            .collect();
        self.shelf.albums = albums;
        self.shelf.artists = artists;
    }

    fn album_card((ar, al, _, cover): &(String, String, Vec<String>, Option<String>)) -> Card {
        Card {
            kind: CardKind::Album(format!("{}\u{1}{}", ar.split([',', '&']).next().unwrap_or("").trim().to_lowercase(), al.to_lowercase())),
            title: al.clone(),
            sub: ar.clone(),
            cover: cover.clone(),
        }
    }

    fn paint_home(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, page: Rect) -> f32 {
        let p = self.pal.clone();
        self.cards.clear();
        self.shelf();
        let mut y = y;
        self.big_title(c, rect(x, y, w, 44.0), greeting());
        y += 60.0;
        // quick tiles: liked songs and the playlists
        let mut tiles: Vec<Card> = Vec::new();
        if self.lib.tracks.values().any(|t| t.liked) {
            tiles.push(Card { kind: CardKind::Liked, title: tr("Liked songs").into(), sub: String::new(), cover: None });
        }
        let ids: Vec<String> = self.lib.playlists.iter().map(|pl| pl.id.clone()).collect();
        for id in ids.iter().take(7) {
            if let Some(card) = self.playlist_card(id) {
                tiles.push(card);
            }
        }
        let first_run = tiles.is_empty() && self.lib.recent.is_empty();
        // (full rows: a row begun is ended with the last albums, else it is left out)
        let cols = if w > 1320.0 {
            5
        } else if w > 860.0 {
            4
        } else {
            3
        };
        let cols = if tiles.len() < cols { tiles.len().max(1) } else { cols };
        let albums = self.shelf.albums.iter().map(Self::album_card);
        let missing = (cols - tiles.len() % cols) % cols;
        tiles.extend(albums.take(missing).collect::<Vec<_>>());
        tiles.truncate(tiles.len() / cols * cols);
        if first_run {
            // first launch
            y = self.start_box(c, x, y, w, tr("Start listening"), true);
        }
        if !tiles.is_empty() {
            let gap = 12.0;
            let tw = (w - gap * (cols as f32 - 1.0)) / cols as f32;
            let base = self.cards.len();
            for (i, card) in tiles.iter().enumerate() {
                let r = rect(x + (i % cols) as f32 * (tw + gap), y + (i / cols) as f32 * 68.0, tw, 58.0);
                let hit = Hit::Card(base + i);
                if self.set.glass {
                    let k = self.card_in(i);
                    let pane = liquid::squeeze(r, (0.94 + 0.06 * k, 0.9 + 0.1 * k));
                    let pane = liquid::squeeze(pane, self.squish(&hit));
                    self.glass_pane_with(c, pane, 12.0, liquid::Pane::Card, k.clamp(0.0, 1.0), Some((r.w, r.h)));
                } else {
                    let k = c.ease_from(&("tile", i), 0, 0.0, self.hovered(&hit) as u8 as f32, 0.13);
                    c.fill_round(r, 8.0, p.t1.fade(0.08 + 0.08 * k));
                }
                c.note(r, Role::Item, &card.title, self.st(&hit), &hit);
                let cr = rect(r.x, r.y, 58.0, 58.0);
                if matches!(card.kind, CardKind::Liked) {
                    draw::rounded(c, cr, 8.0, |c| c.gradient_v(cr, Color::hex(0x6d4aff), Color::hex(0xc3b7ff)));
                    c.icon_fill(&ic::HEART, rect(cr.x + 19.0, cr.y + 19.0, 20.0, 20.0), Color::hex(0xffffff));
                } else {
                    self.cover(c, card.cover.as_deref(), cr, 8.0, 128);
                }
                c.text(&card.title, rect(r.x + 72.0, r.y, r.w - 84.0, r.h), Font::BodyBold, p.t1, Align::Left);
                self.hits.add(r, hit);
            }
            self.cards.extend(tiles.iter().cloned());
            y += tiles.len().div_ceil(cols) as f32 * 68.0 + 24.0;
        }
        // mixes made for the person
        y = self.paint_home_mixes(c, x, y, w, page, first_run);
        // recently played
        let recent: Vec<Card> = self
            .lib
            .recent
            .iter()
            .filter_map(|k| self.lib.tracks.get(k))
            .take(12)
            .map(|t| Card { kind: CardKind::Track(t.key.clone()), title: t.title.clone(), sub: t.artist.clone(), cover: art::source(t) })
            .collect();
        if !recent.is_empty() {
            y = self.section(c, x, y, w, tr("Recently played"));
            y = self.cards_grid(c, x, y, w, page, recent, false, false);
        }
        // playlists shared by people and published by the Plume team
        y = self.paint_community_row(c, x, y, w, page);
        // made for you: radios of the most played songs
        let mut top: Vec<&Track> = self.lib.tracks.values().filter(|t| t.plays > 0 && t.yt.is_some()).collect();
        top.sort_by(|a, b| b.plays.cmp(&a.plays).then(a.key.cmp(&b.key)));
        let mut seen = std::collections::HashSet::new();
        let mixes: Vec<Card> = top
            .into_iter()
            .filter(|t| seen.insert(t.artist.clone()))
            .take(8)
            .map(|t| Card {
                kind: CardKind::Mix(t.key.clone()),
                title: format!("{} · {}", tr("Radio"), t.artist.split(',').next().unwrap_or("")),
                sub: tr("Similar songs").into(),
                cover: art::source(t),
            })
            .collect();
        if !mixes.is_empty() {
            y = self.section(c, x, y, w, tr("Made for you"));
            y = self.cards_grid(c, x, y, w, page, mixes, false, false);
        }
        // recently added albums
        let albums: Vec<Card> = self.shelf.albums.iter().take(12).map(Self::album_card).collect();
        if !albums.is_empty() {
            y = self.section(c, x, y, w, tr("Recently added"));
            y = self.cards_grid(c, x, y, w, page, albums, false, false);
        }
        y + self.scroll
    }

    fn paint_search(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, page: Rect) -> f32 {
        let p = self.pal.clone();
        self.cards.clear();
        let mut y = y;
        if self.query.trim().is_empty() {
            if !self.lib.searches.is_empty() {
                y = self.section(c, x, y, w, tr("Recent searches"));
                let mut cx_ = x;
                let mut cy = y;
                let list = self.lib.searches.clone();
                for (i, s) in list.iter().enumerate() {
                    let tw = c.btn_w(&Btn::new(s)).min(w);
                    if cx_ + tw > x + w {
                        cx_ = x;
                        cy += BTN_H + 8.0;
                    }
                    self.pill(c, rect(cx_, cy, tw, BTN_H), s, false, Hit::Recent(i));
                    cx_ += tw + 8.0;
                }
                y = cy + BTN_H + 24.0;
            }
            y = self.paint_foryou(c, x, y, w, page);
            return self.start_box(c, x, y, w, "", false) + self.scroll;
        }
        // suggestions
        if !self.suggestions.is_empty() {
            let mut cx_ = x;
            let list = self.suggestions.clone();
            for (i, s) in list.iter().enumerate() {
                let tw = c.btn_w(&Btn::new(s));
                if cx_ + tw > x + w {
                    break;
                }
                self.pill(c, rect(cx_, y, tw, BTN_H), s, false, Hit::Suggestion(i));
                cx_ += tw + 8.0;
            }
            y += BTN_H + 18.0;
        }
        let keys = self.page_keys();
        let nlocal = self.local_results.len();
        if nlocal > 0 {
            y = self.section(c, x, y, w, tr("In your library"));
            y = self.track_rows(c, x, y, w, page, &keys[..nlocal], 0, false);
            y += 16.0;
        }
        // the songs that never came out: first when they were asked for ("… unreleased")
        let nloose = self.loose.iter().filter(|k| !self.local_results.contains(k) && (self.loose_first || !self.results.contains(k))).count();
        let nloose = nloose.min(keys.len() - nlocal);
        let (from, to) = if self.loose_first { (nlocal + nloose, keys.len()) } else { (nlocal, keys.len() - nloose) };
        if self.loose_first && nloose > 0 {
            y = self.section(c, x, y, w, tr("Unreleased songs"));
            y = self.track_rows(c, x, y, w, page, &keys[nlocal..from], nlocal, false) + 16.0;
        }
        y = self.section(c, x, y, w, tr("On YouTube Music"));
        if self.searching && self.results.is_empty() {
            c.text(tr("Searching…"), rect(x, y, w, 24.0), Font::Body, p.t3, Align::Left);
            y += 40.0;
        } else if let Some(e) = self.search_error.clone() {
            c.text(&e, rect(x, y, w, 24.0), Font::Body, p.t3, Align::Left);
            y += 40.0;
        } else if self.results.is_empty() {
            c.text(tr("No results"), rect(x, y, w, 24.0), Font::Body, p.t3, Align::Left);
            y += 40.0;
        } else {
            y = self.track_rows(c, x, y, w, page, &keys[from..to], from, false);
        }
        if !self.loose_first && nloose > 0 {
            y = self.section(c, x, y + 16.0, w, tr("Unreleased songs"));
            y = self.track_rows(c, x, y, w, page, &keys[to..], to, false);
        }
        y + self.scroll
    }

    fn paint_albums(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, page: Rect) -> f32 {
        self.cards.clear();
        self.big_title(c, rect(x, y, w, 44.0), tr("Albums"));
        self.shelf();
        let mut cards: Vec<Card> = self.shelf.albums.iter().map(Self::album_card).collect();
        cards.extend(self.acc_albums(&cards));
        if cards.is_empty() {
            return self.start_box(c, x, y + 64.0, w, "", true) + self.scroll;
        }
        self.cards_grid(c, x, y + 64.0, w, page, cards, true, false) + self.scroll
    }

    fn paint_artists(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, page: Rect) -> f32 {
        self.cards.clear();
        self.big_title(c, rect(x, y, w, 44.0), tr("Artists"));
        self.shelf();
        let mut cards: Vec<Card> = self
            .shelf
            .artists
            .iter()
            .map(|(name, n, cover)| Card {
                kind: CardKind::Artist(name.clone()),
                title: name.clone(),
                sub: if *n == 1 { tr("1 song").into() } else { fill(tr("{n} songs"), &[&n.to_string()]) },
                cover: cover.clone(),
            })
            .collect();
        cards.extend(self.acc_artists(&cards));
        if cards.is_empty() {
            return self.start_box(c, x, y + 64.0, w, "", true) + self.scroll;
        }
        self.cards_grid(c, x, y + 64.0, w, page, cards, true, true) + self.scroll
    }

    /// An empty library: what to do, and the two ways to do it. Returns the bottom.
    fn start_box(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, title: &str, search: bool) -> f32 {
        let p = self.pal.clone();
        let words = tr("Search for a song, an artist or an album, or import a playlist from Spotify, Apple Music, Deezer or SoundCloud.");
        let bw = w.min(720.0);
        let th = c.text_height(words, bw - 48.0, Font::Body);
        let head = if title.is_empty() { 0.0 } else { 34.0 };
        let b = rect(x, y, bw, 24.0 + head + th + 18.0 + BTN_H + 24.0);
        self.panel_card(c, b);
        if !title.is_empty() {
            c.text(title, rect(b.x + 24.0, b.y + 22.0, b.w - 48.0, 26.0), Font::Large, p.t1, Align::Left);
        }
        c.text_block(words, rect(b.x + 24.0, b.y + 24.0 + head, b.w - 48.0, th), Font::Body, p.t2);
        let by = b.bottom() - 24.0 - BTN_H;
        let mut bx = b.x + 24.0;
        if search {
            let sw = c.btn_w(&Btn::new(tr("Search")));
            self.pill(c, rect(bx, by, sw, BTN_H), tr("Search"), true, Hit::Action("start_search"));
            bx += sw + 10.0;
        }
        let iw = c.btn_w(&Btn::new(tr("Import a playlist")));
        self.pill(c, rect(bx, by, iw, BTN_H), tr("Import a playlist"), !search, Hit::Action("start_import"));
        b.bottom() + 24.0
    }

    /// A card of the page: glass with the glass, else the shared card.
    pub(super) fn panel_card(&mut self, c: &mut Canvas, r: Rect) {
        if self.set.glass {
            self.glass_pane(c, r, CARD_R, liquid::Pane::Card);
        } else {
            c.card(r);
        }
    }

    /// The round Play button at the top of a list.
    pub(super) fn play_btn(&mut self, c: &mut Canvas, r: Rect) {
        let p = self.pal.clone();
        let st = self.st(&Hit::PlayAll);
        let k = c.ease_from(&Hit::PlayAll, 0, 0.0, st.hot as u8 as f32, 0.13);
        let q = liquid::squeeze(r.inset(-2.0 * k), self.squish(&Hit::PlayAll));
        c.fill_round(q, q.h.min(q.w) / 2.0, p.accent.mix(Color::hex(0xffffff), 0.1 * k));
        let s = (r.w * 0.42).round();
        c.icon_fill(&ic::PLAY, r.centered(s, s).offset(1.0, 0.0), p.on_accent);
        c.note_tip(r, Role::Button, tr("Play"), st, &Hit::PlayAll);
        self.hits.add(r, Hit::PlayAll);
    }

    /// At the right of a list's buttons: how it is sorted, and the field that finds in it; on a line of their own when
    /// there is no room beside the buttons. `x0`: where the buttons end, `line`: their line. Returns the height added.
    fn list_tools(&mut self, c: &mut Canvas, x0: f32, line: Rect) -> f32 {
        let p = self.pal.clone();
        let label = self.sort_label(self.sorting());
        let dw = c.drop_w(label);
        let right = line.right();
        let below = right - dw - 10.0 - x0 < 150.0;
        let (x0, y, more) = if below { (line.x, line.bottom() + 10.0, FIELD_H + 10.0) } else { (x0, line.y + 8.0, 0.0) };
        let d = rect(right - dw, y, dw, BTN_H);
        let open = self.menu.as_ref().is_some_and(|m| m.items.iter().any(|i| matches!(i.1, MenuAct::Sort(..))));
        c.drop(d, tr("Sort by"), label, self.st(&Hit::SortBy).on(open), &Hit::SortBy);
        self.hits.add(d, Hit::SortBy);
        let room = d.x - 10.0 - x0;
        let fw = if below { room.max(60.0) } else { room.min(240.0) };
        let f = rect(d.x - 10.0 - fw, y - (FIELD_H - BTN_H) / 2.0, fw, FIELD_H);
        let lit = self.edit_for == Some("find");
        // (opaque under the field of Windows, which has this very colour; glass shows through it otherwise)
        if lit || !self.set.glass {
            c.fill_round(f, 11.0, p.bg);
        }
        c.field(f, tr("Find in this list"), lit, self.st(&Hit::Find), &Hit::Find);
        c.icon(&icons::SEARCH, rect(f.x + 12.0, f.y + 9.0, 16.0, 16.0), p.t2);
        if !lit {
            let (text, ink) = if self.find.is_empty() { (tr("Find in this list").to_string(), p.t3) } else { (self.find.clone(), p.t1) };
            c.text(&text, rect(f.x + 40.0, f.y, f.w - 70.0, f.h), Font::Body, ink, Align::Left);
        }
        self.hits.add(f, Hit::Find);
        self.find_rect = Some(f);
        if !self.find.is_empty() {
            self.icon_btn(c, &icons::CLOSE, rect(f.right() - 30.0, f.y + 4.0, 26.0, 26.0), Hit::FindClear, false);
        }
        more
    }

    /// A page of songs with its header (playlist, album, artist, liked songs, downloads, all songs).
    fn paint_list(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, page: Rect) -> f32 {
        let p = self.pal.clone();
        self.refresh_rows();
        let keys = self.rows.clone();
        // (the cover is the list's, not that of what the field finds)
        let first = self.rows_all.first().and_then(|k| self.lib.tracks.get(k)).and_then(art::source);
        let (kind, title, cover): (&str, String, Option<String>) = match &self.view {
            View::Playlist(id) => (
                tr(if self.smart_of(id).is_some() { "Smart playlist" } else { "Playlist" }),
                self.page_title(),
                self.lib.playlist(id).and_then(|pl| pl.cover.clone()).or_else(|| first.clone()),
            ),
            View::Album(_) => (tr("Album"), self.page_title(), first.clone()),
            View::Artist(_) => (tr("Artist"), self.page_title(), first.clone()),
            View::Release(id) => {
                let id = id.clone();
                (tr("Album"), self.page_title(), self.album_page(&id).and_then(|a| a.cover).or_else(|| first.clone()))
            }
            _ => ("", self.page_title(), None),
        };
        let mut y = y;
        let big = 172.0;

        let hx = if matches!(self.view, View::Liked) {
            let cr = rect(x, y, big, big);
            draw::rounded(c, cr, 12.0, |c| c.gradient_v(cr, Color::hex(0x6d4aff), Color::hex(0xc3b7ff)));
            c.icon_fill(&ic::HEART, cr.centered(56.0, 56.0), Color::hex(0xffffff));
            x + big + 28.0
        } else if !kind.is_empty() {
            let round = matches!(self.view, View::Artist(_));
            self.cover(c, cover.as_deref(), rect(x, y, big, big), if round { big / 2.0 } else { 12.0 }, 400);
            x + big + 28.0
        } else {
            x
        };
        let hw = x + w - hx;
        if !kind.is_empty() {
            c.text(kind, rect(hx, y + 38.0, hw, 20.0), Font::SmallBold, p.t2, Align::Left);
        }
        // the biggest size that fits
        // (a page of the library has its name like the other pages; a playlist, an album: a name as big as it fits)
        let plain = kind.is_empty() && !matches!(self.view, View::Liked);
        let size = if plain { 32.0 } else { Self::name_size(c, &title, hw) };
        let ty = if plain { y } else { y + 58.0 };
        let tr_ = rect(hx, ty, hw, size * 1.4);
        draw::text(c, &title, tr_, size, 800, p.t1, Align::Left);
        c.note(tr_, Role::Heading, &title, St::default(), &"page title");
        let (total, all_local) = match self.rows_sum {
            Some(sum) => sum,
            None => {
                let all = &self.rows_all;
                let total: f64 = all.iter().filter_map(|k| self.lib.tracks.get(k)).map(|t| t.dur).sum();
                let local = all.iter().all(|k| self.lib.tracks.get(k).is_some_and(|t| t.local()));
                self.rows_sum = Some((total, local));
                (total, local)
            }
        };
        // (what is said of the list is said of all of it, whatever the field finds)
        let n = self.rows_all.len();
        let mut sub = if n == 1 { tr("1 song").to_string() } else { fill(tr("{n} songs"), &[&n.to_string()]) };
        if total > 0.0 {
            sub.push_str(&format!(" · {}", clock(total)));
        }
        if let View::Playlist(id) = &self.view
            && let Some(src) = self.lib.playlist(id).and_then(|pl| pl.source.clone())
        {
            let svc = match crate::import::service(&src) {
                Some(crate::import::Service::Spotify) => " · Spotify",
                Some(crate::import::Service::Apple) => " · Apple Music",
                Some(crate::import::Service::Deezer) => " · Deezer",
                Some(crate::import::Service::SoundCloud) => " · SoundCloud",
                Some(crate::import::Service::YouTube) => " · YouTube",
                None => "",
            };
            sub.push_str(svc);
        }
        if let View::Release(id) = self.view.clone() {
            // its artists, each a link, then what it is
            self.paint_release_line(c, &id, rect(hx, ty + size + 14.0, hw, 22.0));
        } else {
            c.text(&sub, rect(hx, ty + size + 14.0, hw, 20.0), Font::Body, p.t2, Align::Left);
        }
        let smart = match &self.view {
            View::Playlist(id) => self.smart_of(id).map(super::smart::said),
            _ => None,
        };
        if let Some(rules) = &smart {
            let r = rect(hx, ty + size + 36.0, hw, 18.0);
            c.text(rules, r, Font::Small, p.t3, Align::Left);
            c.note_tip(r, Role::Text, rules, St::default(), &"smart rules");
        }
        y += if plain { size + 48.0 } else { big + 18.0 };
        // play, shuffle, download all, more
        if n > 0 {
            self.play_btn(c, rect(x, y, 48.0, 48.0));
            let mut bx = x + 60.0;
            let mut round = |app: &mut App, c: &mut Canvas, icon: &Icon, hit: Hit, on: bool| {
                app.icon_btn(c, icon, rect(bx, y + 6.0, 36.0, 36.0), hit, on);
                bx += 40.0;
            };
            round(self, c, &ic::SHUFFLE, Hit::ShuffleAll, self.set.shuffle);
            round(self, c, if all_local { &ic::DONE } else { &ic::DOWNLOAD }, Hit::DownloadAll, false);
            if smart.is_some() {
                round(self, c, &ic::SMART, Hit::Smart(super::smart::On::Edit), false);
            }
            if matches!(self.view, View::Playlist(_)) {
                round(self, c, &icons::MORE, Hit::HeaderMore, false);
            }
            if self.list_name().is_some() {
                y += self.list_tools(c, bx + 12.0, rect(x, y, w, 48.0));
            }
            y += 48.0 + 16.0;
        } else if matches!(&self.view, View::Release(id) if self.artists.loading.contains(id)) {
            c.text(tr("Loading…"), rect(x, y, w, 24.0), Font::Body, p.t3, Align::Left);
            y += 40.0;
        } else if smart.is_some() {
            return self.paint_smart_empty(c, x, y, w) + self.scroll;
        } else {
            return self.start_box(c, x, y, w, "", true) + self.scroll;
        }
        if n > 0 && keys.is_empty() {
            // (nothing in the list for what the field looks for)
            c.text(tr("No results"), rect(x, y + 8.0, w, 24.0), Font::Body, p.t2, Align::Left);
            return y + 60.0 + self.scroll;
        }
        // the table
        let numbered = !matches!(self.view, View::Downloads);
        y = self.track_rows(c, x, y, w, page, &keys, 0, numbered);
        y + self.scroll
    }

    /// The biggest size a name fits in, in the header of a list.
    pub(super) fn name_size(c: &mut Canvas, title: &str, w: f32) -> f32 {
        [52.0, 44.0, 36.0, 30.0, 24.0].into_iter().find(|s| draw::text_width(c, title, *s, 800) <= w).unwrap_or(24.0)
    }

    /// Rows of songs (only those in view are drawn). `base`: index of the first in the page's songs.
    #[allow(clippy::too_many_arguments)]
    pub fn track_rows(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, page: Rect, keys: &[String], base: usize, numbered: bool) -> f32 {
        let p = self.pal.clone();
        // (the column of the albums only when a song of the list has one)
        let wide = w > 680.0 && keys.iter().any(|k| self.lib.tracks.get(k).is_some_and(|t| !t.album.is_empty()));
        // (sorted by tempo: the tempo and the key take the place of the album)
        let tempo = self.list_name().is_some() && self.sorting() == Sort::Tempo;
        let wide = wide || tempo && w > 680.0;
        let album_x = x + w * 0.56;
        let playing_key = self.cur.as_ref().map(|(_, k)| k.clone()).or(self.loading.clone());
        // column titles: a press sorts by that column, another puts the list back in its order
        let mut yy = y;
        if numbered {
            c.text("#", rect(x + 4.0, yy, 36.0, 30.0), Font::Small, p.t3, Align::Center);
            let mut cols = vec![(Sort::Title, tr("Title"), x + 102.0, Align::Left)];
            if wide {
                cols.push(if tempo { (Sort::Tempo, tr("Tempo and key"), album_x, Align::Left) } else { (Sort::Album, tr("Album"), album_x, Align::Left) });
            }
            cols.push((Sort::Length, tr("Duration"), x + w - 54.0, Align::Right));
            let sorts = self.list_name().is_some();
            for (by, label, cx, align) in cols {
                let tw = c.text_width(label, Font::Small) + 2.0;
                let r = if align == Align::Left { rect(cx, yy, tw, 30.0) } else { rect(cx - tw, yy, tw, 30.0) };
                let hit = Hit::SortCol(by);
                let on = sorts && self.sorting() == by;
                let ink = if on {
                    p.accent
                } else if sorts && self.hovered(&hit) {
                    p.t1
                } else {
                    p.t3
                };
                c.text(label, r, if on { Font::SmallBold } else { Font::Small }, ink, align);
                if sorts {
                    c.tip(r, &format!("{} · {label}", tr("Sort by")), &hit);
                    self.hits.add(r.inset_xy(-6.0, 0.0), hit);
                }
            }
            yy += 34.0;
            c.hline(x, yy - 2.0, w, p.line);
        }
        if !keys.is_empty() {
            self.row_tops.push((base, keys.len(), yy + self.scroll));
        }
        let dragged: Vec<usize> = match &self.drag {
            Some(Drag::Rows(rows, _)) => rows.clone(),
            _ => Vec::new(),
        };
        let row_at = |j: usize| rect(x, yy + j as f32 * ROW_H, w, ROW_H - 2.0);
        // Tab stops on the song picked when it is in view, else on the first one in view, else on the first of all (the
        // page then scrolls to it); once in the page
        let seen = |r: &Rect| r.y >= page.y + TOP_H - 8.0 && r.bottom() <= page.bottom() + 8.0;
        let picked = self.sel.filter(|s| (base..base + keys.len()).contains(s) && seen(&row_at(s - base)));
        let stop = picked.or_else(|| (0..keys.len()).find(|j| seen(&row_at(*j))).or((!keys.is_empty()).then_some(0)).map(|j| base + j));
        let stop = stop.filter(|_| !std::mem::replace(&mut self.row_stop, true));
        for (j, key) in keys.iter().enumerate() {
            let i = base + j;
            let r = row_at(j);
            let away = r.bottom() < page.y + TOP_H - 40.0 || r.y > page.bottom();
            if away && stop != Some(i) {
                continue;
            }
            let Some(t) = self.lib.tracks.get(key).cloned() else { continue };
            // (a quiet word: what kind of video it is, or that it never came out)
            let film = self.artists.films.get(key).copied();
            let tag = film.map(tr).or_else(|| super::song::upload_label(&t));
            let name =
                [t.title.as_str(), t.artist.as_str(), t.album.as_str(), tag.unwrap_or("")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
            let hit = Hit::Row(i);
            let hot = self.hovered(&hit)
                || self.hovered(&Hit::RowPlay(i))
                || self.hovered(&Hit::RowLike(i))
                || self.hovered(&Hit::RowMore(i))
                || self.hovered(&Hit::RowDownload(i))
                || self.link_hovered(key);
            let st = St { hot, ..St::default() }.on(self.picked.contains(&i));
            c.list_row(r, &name, st, stop == Some(i), &hit);
            if away {
                continue;
            }
            self.hits.add(r, hit);
            let is_playing = playing_key.as_deref() == Some(key.as_str());
            // number, or play on hover, or the bars of the song playing
            let nr = rect(r.x + 4.0, r.y, 36.0, r.h);
            if hot {
                c.icon_fill(&ic::PLAY, rect(nr.x + 10.0, nr.y + (nr.h - 16.0) / 2.0, 16.0, 16.0), p.t1);
                self.hits.add(nr, Hit::RowPlay(i));
            } else if is_playing && self.st.playing {
                let t0 = self.t0.elapsed().as_secs_f32();
                for b in 0..3 {
                    let hgt = 5.0 + (((t0 * (5.0 + b as f32 * 1.7)).sin() + 1.0) * 5.0);
                    c.fill_round(rect(nr.x + 10.0 + b as f32 * 6.0, nr.y + nr.h / 2.0 + 8.0 - hgt, 4.0, hgt), 1.0, p.accent);
                }
            } else if numbered {
                c.text(&(j + 1).to_string(), nr, Font::Body, if is_playing { p.accent } else { p.t3 }, Align::Center);
            } else {
                c.icon(&ic::NOTE, rect(nr.x + 10.0, nr.y + (nr.h - 16.0) / 2.0, 16.0, 16.0), p.t3);
            }
            let cr = rect(r.x + 48.0, r.y + 8.0, if film.is_some() { 74.0 } else { 42.0 }, 42.0);
            let src = art::source(&t);
            if film.is_some() {
                self.cover_wide(c, src.as_deref(), cr, 5.0, 160);
            } else {
                self.cover(c, src.as_deref(), cr, 5.0, 96);
            }
            let tx = cr.right() + 12.0;
            let title_w = if wide { album_x - tx - 16.0 } else { r.right() - 190.0 - tx };
            c.text(&t.title, rect(tx, r.y + 9.0, title_w, 22.0), Font::BodyBold, if is_playing { p.accent } else { p.t1 }, Align::Left);
            let mut ax = tx;
            if t.explicit {
                let e = rect(tx, r.y + 33.0, 15.0, 15.0);
                c.fill_round(e, 3.0, p.t3);
                c.text("E", e, Font::SmallBold, p.bg, Align::Center);
                ax += 20.0;
            }
            if let Some(tag) = tag {
                let q = rect(ax, r.y + 32.0, c.text_width(tag, Font::Small).ceil() + 12.0, 17.0);
                c.fill_round(q, 4.0, p.t1.fade(0.08));
                c.text(tag, q, Font::Small, p.t2, Align::Center);
                ax += q.w + 7.0;
            }
            // (a narrow window has no room for the column: the tempo ends the artist's line)
            let what = if tempo && !wide { super::song::tempo_text(t.bpm, t.tone) } else { String::new() };
            let taken = if what.is_empty() { 0.0 } else { c.text_width(&what, Font::Small).ceil() + 12.0 };
            c.text(&what, rect(tx, r.y + 30.0, title_w, 20.0), Font::Small, p.t2, Align::Right);
            self.artist_links(c, &t.artist, key, rect(ax, r.y + 30.0, title_w - (ax - tx) - taken, 20.0), Font::Small, p.t2, p.t1, Align::Left);
            if wide {
                let what = if tempo { super::song::tempo_text(t.bpm, t.tone) } else { t.album.clone() };
                c.text(&what, rect(album_x, r.y, r.right() - 190.0 - album_x, r.h), Font::Small, p.t2, Align::Left);
            }
            // download state, like, duration, more
            let dl = self.downloads.get(key).cloned();
            let dr = rect(r.right() - 182.0, r.y + 13.0, 32.0, 32.0);
            match (&dl, t.local()) {
                (_, true) => {
                    // (on this PC: quiet, it is only a state)
                    c.icon(&ic::DONE, dr.inset(8.0), p.t3);
                    c.tip(dr, tr("Downloaded"), &("local", i));
                }
                (Some(Dl::Queued | Dl::Running), _) => {
                    let a = self.t0.elapsed().as_secs_f32() * 4.0;
                    c.icon(&ic::DOWNLOAD, rect(dr.x + 8.0, dr.y + 8.0 + a.sin() * 2.0, 16.0, 16.0), p.accent);
                }
                (Some(Dl::Failed(why)), _) => {
                    c.icon(&ic::DOWNLOAD, dr.inset(8.0), p.skin.red);
                    c.tip(dr, why, &("failed", i));
                }
                _ if hot => self.icon_btn(c, &ic::DOWNLOAD, dr, Hit::RowDownload(i), false),
                _ => {}
            }
            let lr = rect(r.right() - 146.0, r.y + 13.0, 32.0, 32.0);
            if t.liked || hot {
                self.like_btn(c, lr, Hit::RowLike(i), t.liked);
            }
            if t.dur > 0.0 {
                c.text(&clock(t.dur), rect(r.right() - 110.0, r.y, 56.0, r.h), Font::Small, p.t3, Align::Right);
            }
            if hot {
                self.icon_btn(c, &icons::MORE, rect(r.right() - 44.0, r.y + 13.0, 32.0, 32.0), Hit::RowMore(i), false);
            }
            // on its way elsewhere
            if dragged.contains(&i) {
                c.fill_round(r, 8.0, p.bg.fade(0.55));
            }
        }
        self.paint_drop_line(c, x, w, page);
        yy + keys.len() as f32 * ROW_H + 10.0
    }

    // ───────────────────────── what clicks do ─────────────────────────

    pub fn act(&mut self, hit: Hit, p: Pt, cx: &mut Cx) {
        match hit {
            Hit::Min => cx.after(|w| w.minimize()),
            Hit::Max if self.full.is_some() => self.set_fullscreen(false),
            Hit::Max => cx.after(|w| w.toggle_maximize()),
            Hit::Close => cx.after(|w| w.close()),
            Hit::Back => self.nav_back(cx),
            Hit::Forward => self.nav_forward(cx),
            Hit::SearchBox => {
                if self.view != View::Search {
                    self.go(View::Search, cx);
                }
                self.edit_for = Some("search");
                self.edit_shown = None;
            }
            Hit::Suggestion(i) => {
                if let Some(s) = self.suggestions.get(i).cloned() {
                    self.query = s;
                    self.win.edit_set_text(&self.query);
                    self.remember_search();
                    self.run_search(cx);
                }
            }
            Hit::Recent(i) => {
                if let Some(s) = self.lib.searches.get(i).cloned() {
                    self.query = s;
                    self.edit_shown = None;
                    self.local_results = self.lib.search(&self.query);
                    self.run_search(cx);
                }
            }
            Hit::Nav(v) => self.go(v, cx),
            Hit::NavPlaylist(id) => self.go(View::Playlist(id), cx),
            Hit::NewPlaylist => {
                self.modal = Some(Modal::NewPlaylist { with: None });
                self.modal_text = fill(tr("My playlist #{n}"), &[&(self.lib.playlists.len() + 1).to_string()]);
                self.edit_for = Some("modal");
                self.edit_shown = None;
            }
            Hit::ImportOpen => self.go(View::Accounts, cx),
            Hit::Acc(on) => self.acc_act(on, cx),
            Hit::Me(on) => self.me_act(on, cx),
            Hit::SidebarToggle => {
                self.set.sidebar_small = !self.set.sidebar_small;
                self.set.save();
            }
            Hit::Find => {
                self.edit_for = Some("find");
                self.edit_shown = None;
            }
            Hit::FindClear => self.find_clear(cx),
            Hit::SortBy => self.sort_menu(cx),
            Hit::SortCol(by) => {
                let to = if self.sorting() == by { Sort::Own } else { by };
                self.sort_by(to, cx);
            }
            Hit::Group(i) => self.go_group(i),
            Hit::Row(i) => {
                self.qs.sel = None;
                self.click_row(i);
            }
            Hit::RowPlay(i) => self.play_rows(i, cx),
            Hit::RowLike(i) => {
                if let Some(k) = self.page_keys().get(i).cloned() {
                    self.toggle_like(&k, cx);
                }
            }
            Hit::RowDownload(i) => {
                if let Some(k) = self.page_keys().get(i).cloned() {
                    self.download(&k, cx);
                }
            }
            Hit::RowMore(i) => self.row_menu(i, p, cx),
            Hit::Card(i) => self.open_card(i, false, cx),
            Hit::CardPlay(i) => self.open_card(i, true, cx),
            Hit::PlayAll | Hit::ShuffleAll if matches!(self.view, View::Artist(_)) => {
                let View::Artist(v) = self.view.clone() else { return };
                let keys = self.artist_play_keys(&v);
                if hit == Hit::ShuffleAll && !self.set.shuffle {
                    self.set.shuffle = true;
                    self.set.save();
                }
                let start = if self.set.shuffle && !keys.is_empty() { (crate::library::now() as usize) % keys.len() } else { 0 };
                let ctx = self.page_title();
                self.play_list(keys, start, ctx, cx);
            }
            Hit::PlayAll => {
                let keys = self.page_keys();
                let ctx = self.page_title();
                let start = if self.set.shuffle && !keys.is_empty() { (crate::library::now() as usize) % keys.len() } else { 0 };
                self.play_list(keys, start, ctx, cx);
                self.queue_is_page();
            }
            Hit::ShuffleAll => {
                if !self.set.shuffle {
                    self.set.shuffle = true;
                    self.set.save();
                }
                let keys = self.page_keys();
                let ctx = self.page_title();
                let start = if keys.is_empty() { 0 } else { (crate::library::now() as usize) % keys.len() };
                self.play_list(keys, start, ctx, cx);
                self.queue_is_page();
            }
            Hit::DownloadAll => {
                let keys = self.page_keys();
                for k in keys {
                    self.download(&k, cx);
                }
            }
            Hit::HeaderMore => match self.view.clone() {
                View::Playlist(id) => self.playlist_menu(&id, p, cx),
                View::Made(_) => {
                    let keys = self.page_keys();
                    self.menu = Some(Menu { x: p.x, y: p.y, items: vec![(tr("Add to queue").into(), MenuAct::QueueMany(keys))] });
                }
                _ => {}
            },
            Hit::PlayPause => self.toggle_play(cx),
            Hit::Next => self.skip(1, cx),
            Hit::Prev => self.skip(-1, cx),
            Hit::Shuffle => self.toggle_shuffle(cx),
            Hit::Repeat => self.cycle_repeat(cx),
            Hit::Mute => {
                self.set.toggle_mute();
                self.engine.send(Cmd::Volume(self.set.volume));
            }
            Hit::LikeNow => {
                if let Some(k) = self.current().map(|t| t.key.clone()) {
                    self.toggle_like(&k, cx);
                }
            }
            Hit::LyricsBtn => {
                if self.now_open {
                    self.toggle_now_panel(Panel::Lyrics);
                } else {
                    self.toggle_panel(Panel::Lyrics, cx);
                }
            }
            Hit::QueueBtn => {
                if self.now_open {
                    self.toggle_now_panel(Panel::Queue);
                } else {
                    self.toggle_panel(Panel::Queue, cx);
                }
            }
            Hit::NowOpen => self.show_now(true),
            Hit::Mini => self.mini_toggle(cx),
            Hit::NowClose | Hit::NowCover => self.show_now(false),
            Hit::NowTab(t) => {
                if self.now_open {
                    self.toggle_now_panel(t);
                } else {
                    self.toggle_panel(t, cx);
                }
            }
            Hit::NowBackground => self.background_menu(p, cx),
            Hit::Stage => self.toggle_stage(),
            Hit::StageStyle => {
                self.set.stage_one = !self.set.stage_one;
                self.set.save();
            }
            Hit::JamBtn => self.jam_button(cx),
            Hit::Jam(a) => self.jam_act(a, cx),
            Hit::JamPerson(i) => self.jam_person_menu(i, p, cx),
            Hit::LyricsMore => self.lyrics_menu(p, cx),
            Hit::Lyrics(a) => self.lyrics_act(a, cx),
            Hit::LyricsPick(i) => self.choose_lyrics(i, cx),
            Hit::Nothing => {}
            Hit::ArtistLink(name, hint) => self.open_artist(&name, &hint, cx),
            Hit::More(_) | Hit::ArtistRetry => self.artist_act(hit, cx),
            Hit::NowTitle => {
                if let Some(a) = self.current().map(|t| t.artist.split(',').next().unwrap_or("").trim().to_string())
                    && !a.is_empty()
                {
                    self.query = a;
                    self.edit_shown = None;
                    self.go(View::Search, cx);
                    self.local_results = self.lib.search(&self.query);
                    self.run_search(cx);
                }
            }
            Hit::LyricLine(i) => {
                if let Some(l) = self.lyrics.as_ref().and_then(|(_, a)| a.lyrics.as_ref())
                    && l.synced
                    && let Some(t) = l.time_of(i)
                {
                    self.seek_to(t);
                    self.lyr_manual = None;
                }
            }
            Hit::QueueRow(i) => self.play_at(i, cx),
            Hit::QueueRemove(i) => self.queue_remove(i, cx),
            Hit::QueueClear => self.queue_clear(cx),
            Hit::Timer => {
                let items = self.sleep_items();
                self.menu = Some(Menu { x: p.x - 100.0, y: p.y - 10.0, items });
            }
            Hit::Outputs => self.outputs_menu(p.x - 120.0, p.y - 10.0),
            Hit::MenuItem(i) => {
                if let Some(m) = self.menu.take()
                    && let Some((_, a)) = m.items.get(i).cloned()
                {
                    self.menu_act(a, cx);
                }
            }
            Hit::ModalOk => self.modal_ok(cx),
            Hit::ModalCancel => self.close_modal(cx),
            Hit::ModalField => {
                self.edit_for = Some("modal");
                self.edit_shown = None;
            }
            Hit::Toast => self.toast = None,
            Hit::ToastUndo => {
                self.toast = None;
                self.undo_last(cx);
            }
            Hit::ForYou(a) => self.foryou_act(a, cx),
            Hit::Share(f) => self.share_field(f),
            Hit::Tags(f) => self.tags_hit(f, cx),
            Hit::Smart(on) => self.smart_hit(on, cx),
            Hit::Day(d) => self.calendar_day(d, cx),
            Hit::Recap(a) => self.recap_act(a, cx),
            Hit::Action("lang") => self.lang_menu(p, cx),
            Hit::Choice(..) | Hit::Toggle(_) | Hit::Action(_) | Hit::Preset(_) | Hit::FolderRemove(_) => self.settings_act(hit, cx),
            Hit::Seek | Hit::Volume | Hit::Slider(_) | Hit::EqBand(_) | Hit::Scrollbar => {}
        }
        cx.repaint();
    }

    fn open_card(&mut self, i: usize, play: bool, cx: &mut Cx) {
        let Some(card) = self.cards.get(i).cloned() else { return };
        match card.kind {
            CardKind::Playlist(id) => {
                if play {
                    let keys = self.lib.playlist(&id).map(|p| p.tracks.clone()).unwrap_or_default();
                    self.play_list(keys, 0, card.title, cx);
                    self.queue_from = Some(id);
                } else {
                    self.go(View::Playlist(id), cx);
                }
            }
            CardKind::Album(k) => {
                if play {
                    self.go(View::Album(k), cx);
                    let keys = self.page_keys();
                    self.play_list(keys, 0, card.title, cx);
                } else {
                    self.go(View::Album(k), cx);
                }
            }
            CardKind::Artist(a) => {
                // a choice among artists of the same name stays on this page, remembered
                if !self.artist_chosen(&a) {
                    self.go(View::Artist(a), cx);
                }
            }
            CardKind::Release(id) => {
                self.go(View::Release(id), cx);
                if play {
                    let keys = self.page_keys();
                    self.play_list(keys, 0, card.title, cx);
                }
            }
            CardKind::Liked => {
                if play {
                    let keys = self.lib.liked();
                    self.play_list(keys, 0, tr("Liked songs").into(), cx);
                } else {
                    self.go(View::Liked, cx);
                }
            }
            CardKind::Mix(k) => self.start_radio(&k, cx),
            CardKind::Made(id) => self.open_made(&id, play, cx),
            CardKind::Saved(title, artist) => self.acc_open_album(title, artist, play, cx),
            CardKind::Track(k) => {
                // a recently played song: from there on, the recent ones
                let keys: Vec<String> = self.lib.recent.iter().filter(|k| self.lib.tracks.contains_key(*k)).take(50).cloned().collect();
                let start = keys.iter().position(|x| *x == k).unwrap_or(0);
                self.play_list(keys, start, tr("Recently played").into(), cx);
            }
        }
    }

    fn modal_ok(&mut self, cx: &mut Cx) {
        let Some(m) = self.modal.clone() else { return };
        let text = self.win.edit_text().filter(|_| self.edit_shown == Some("modal")).unwrap_or_else(|| self.modal_text.clone());
        self.modal_text = text.clone();
        match m {
            Modal::Import { stage: ImportStage::Done { playlist, .. } } => {
                self.close_modal(cx);
                self.go(View::Playlist(playlist), cx);
            }
            Modal::Import { .. } => {
                if !matches!(&m, Modal::Import { stage: ImportStage::Reading | ImportStage::Scrolling { .. } | ImportStage::Matching { .. } }) {
                    self.start_import(cx);
                }
            }
            Modal::NewPlaylist { with } => {
                let name = text.trim();
                if name.is_empty() {
                    return;
                }
                let id = self.lib.new_playlist(name);
                if let Some(k) = with {
                    self.add_to_playlist(&k, &id, cx);
                }
                self.lib.save();
                self.close_modal(cx);
                self.go(View::Playlist(id), cx);
            }
            Modal::Rename(id) => {
                let name = text.trim().to_string();
                if let Some(pl) = self.lib.playlist_mut(&id)
                    && !name.is_empty()
                {
                    pl.name = name;
                }
                self.close_modal(cx);
            }
            Modal::DeletePlaylist(id) => {
                self.close_modal(cx);
                self.delete_playlist(&id, cx);
            }
            Modal::Tools => self.install_tools(false, cx),
            Modal::Lyrics => self.close_modal(cx),
            Modal::Jam(a) => self.jam_modal_ok(a, &text, cx),
            Modal::Share(_) => self.share_send(cx),
            Modal::Tags(_) => self.tags_save(cx),
            Modal::Smart(_) => self.smart_save(cx),
            Modal::Song(_) => self.close_modal(cx),
        }
    }

    // ───────────────────────── drags ─────────────────────────

    pub fn drag_start(&self, h: &Hit, _p: Pt) -> Option<Drag> {
        match h {
            Hit::Seek if self.cur.is_some() => Some(Drag::Seek(0.0)),
            Hit::Volume => Some(Drag::Volume),
            Hit::Slider(s) => Some(Drag::Slider(s)),
            Hit::EqBand(i) => Some(Drag::EqBand(*i)),
            Hit::Scrollbar => Some(Drag::Scrollbar(0.0, 0.0)),
            _ => None,
        }
    }

    fn rect_of(&self, h: &Hit) -> Option<Rect> {
        self.hits.rect_of(|x| x == h)
    }

    pub fn drag_to(&mut self, d: Drag, p: Pt, cx: &mut Cx) {
        let frac = |r: Rect| ((p.x - r.x) / r.w.max(1.0)).clamp(0.0, 1.0);
        match d {
            Drag::Rows(rows, _) => self.drag = Some(Drag::Rows(rows, p)),
            Drag::Queue(i, _, k) => self.drag = Some(Drag::Queue(i, p, k)),
            Drag::Seek(_) => {
                if let Some(r) = self.rect_of(&Hit::Seek) {
                    self.drag = Some(Drag::Seek(frac(r)));
                }
            }
            Drag::Volume => {
                if let Some(r) = self.rect_of(&Hit::Volume) {
                    self.set.move_volume(frac(r));
                    self.engine.send(Cmd::Volume(self.set.volume));
                }
            }
            Drag::Slider(name) => {
                if let Some(r) = self.rect_of(&Hit::Slider(name)) {
                    self.set_slider(name, frac(r));
                }
            }
            Drag::EqBand(i) => {
                if let Some(r) = self.rect_of(&Hit::EqBand(i)) {
                    self.set_band(i, (r.bottom() - p.y) / r.h);
                }
            }
            Drag::Scrollbar(..) => {
                let track = self.view_h - super::TOP_H - 8.0;
                let max = (self.content_h - self.view_h).max(0.0);
                let f = ((p.y - super::TOP_H) / track.max(1.0)).clamp(0.0, 1.0);
                self.scroll_to = f * max;
                self.scroll = self.scroll_to;
            }
        }
        cx.repaint();
    }

    pub fn drag_end(&mut self, d: Drag, p: Pt, cx: &mut Cx) {
        match d {
            Drag::Seek(v) => {
                let dur = self.shown_position().1;
                if dur > 0.0 {
                    self.seek_to(v as f64 * dur);
                }
            }
            Drag::Volume | Drag::Slider(_) | Drag::EqBand(_) => self.set.save(),
            Drag::Scrollbar(..) => {}
            Drag::Rows(rows, _) => self.drop_rows(&rows, p, cx),
            Drag::Queue(i, _, k) => self.drop_queue(i, &k, p, cx),
        }
    }

    // ───────────────────────── menus ─────────────────────────

    pub fn row_menu(&mut self, i: usize, p: Pt, cx: &mut Cx) {
        let Some(k) = self.page_keys().get(i).cloned() else { return };
        // several selected: the menu is theirs
        if self.picked.len() > 1 && self.picked.contains(&i) {
            self.many_menu(p, cx);
            return;
        }
        self.pick_one(i);
        let pos = match &self.view {
            View::Playlist(id) if self.smart_of(id).is_none() => Some((id.clone(), self.rows_at.get(i).copied().unwrap_or(i))),
            _ => None,
        };
        self.track_menu(&k, pos, p, cx);
    }

    pub fn track_menu(&mut self, key: &str, in_playlist: Option<(String, usize)>, p: Pt, cx: &mut Cx) {
        let Some(t) = self.lib.tracks.get(key).cloned() else { return };
        let k = key.to_string();
        let mut items: Vec<(String, MenuAct)> =
            vec![(tr("Play next").into(), MenuAct::PlayNext(k.clone())), (tr("Add to queue").into(), MenuAct::AddQueue(k.clone()))];
        // (a song of a Jam only known by its name lasts as long as the Jam: nothing to keep)
        let keep = !crate::jam::bridge::only_named(&k);
        if keep {
            items.push(((if t.liked { "♥ " } else { "♡ " }).to_string() + tr("Like"), MenuAct::Like(k.clone())));
        }
        if keep && !t.local() {
            items.push((tr("Download").into(), MenuAct::Download(k.clone())));
        }
        if t.yt.is_some() {
            items.push((tr("Song radio").into(), MenuAct::Radio(k.clone())));
        }
        if !t.album.is_empty() {
            items.push((tr("Go to album").into(), MenuAct::GoAlbum(k.clone())));
        }
        let names = crate::artist::names(&t.artist, &k);
        if names.len() > 1 {
            for n in names {
                items.push((format!("{} · {n}", tr("Go to artist")), MenuAct::GoArtistNamed(n, k.clone())));
            }
        } else if !t.artist.is_empty() {
            items.push((tr("Go to artist").into(), MenuAct::GoArtist(k.clone())));
        }
        if t.local() {
            items.push((tr("Show in folder").into(), MenuAct::ShowFile(k.clone())));
            items.push((tr("Edit song info").into(), MenuAct::EditTags(vec![k.clone()])));
        }
        if keep {
            items.push((tr("Song details").into(), MenuAct::Details(k.clone())));
        }
        if t.yt.is_some() || t.url.is_some() {
            items.push((tr("Copy link").into(), MenuAct::CopyLink(k.clone())));
        }
        if let Some((id, i)) = in_playlist {
            if !self.arranged() {
                items.push((tr("Move to top").into(), MenuAct::MoveEnd(id.clone(), vec![i], true)));
                items.push((tr("Move to bottom").into(), MenuAct::MoveEnd(id.clone(), vec![i], false)));
            }
            items.push((tr("Remove from playlist").into(), MenuAct::RemoveFrom(id, i)));
        }
        if keep {
            items.push((tr("Add to playlist").into(), MenuAct::Header));
            items.push(("+ ".to_string() + tr("New playlist"), MenuAct::NewPlaylistWith(k.clone())));
            // as many playlists as the window holds, then the others a menu further (before: the first 8 only, the newer
            // ones could never get a song from here)
            let fit = Self::menu_room(self.win_h).saturating_sub(items.len());
            self.more_playlists(&mut items, &k, 0, fit, p);
        }
        self.menu = Some(Menu { x: p.x, y: p.y, items });
        self.menu_sel = None;
        cx.repaint();
    }

    /// The sleep timer's lines: its own button's menu, and the end of "Play on" when the bar has no room for the button.
    pub(super) fn sleep_items(&self) -> Vec<(String, MenuAct)> {
        let mut items: Vec<(String, MenuAct)> = vec![(tr("Sleep timer").into(), MenuAct::Header)];
        for m in [15, 30, 45, 60, 90] {
            items.push((fill(tr("Stop in {n} min"), &[&m.to_string()]), MenuAct::Sleep(m)));
        }
        items.push((tr("End of song").into(), MenuAct::SleepEnd));
        if self.sleep_at.is_some() || self.sleep_end_of_song {
            items.push((tr("Off").into(), MenuAct::SleepOff));
        }
        items
    }

    /// How many lines a menu can have in a window this high (paint_menu: lines of 22 px at the least).
    fn menu_room(h: f32) -> usize {
        (((h - 28.0) / 22.0).floor() as usize).max(6)
    }

    /// The playlists from `from` on that fit in `fit` lines, as "add to" lines; a last "More playlists" line when
    /// some are left.
    fn more_playlists(&self, items: &mut Vec<(String, MenuAct)>, k: &str, from: usize, fit: usize, p: Pt) {
        // (a smart playlist takes no song by hand)
        let lists: Vec<_> = self.lib.playlists.iter().filter(|p| p.smart.is_none()).collect();
        let all = lists.len();
        let from = from.min(all);
        let end = if all - from <= fit { all } else { from + fit.saturating_sub(1).max(1) };
        for pl in &lists[from..end.min(all)] {
            items.push((format!("   {}", pl.name), MenuAct::AddTo(k.to_string(), pl.id.clone())));
        }
        if end < all {
            items.push((format!("   {}", tr("More playlists…")), MenuAct::MorePlaylists(k.to_string(), end, p.x, p.y)));
        }
    }

    pub fn playlist_menu(&mut self, id: &str, p: Pt, cx: &mut Cx) {
        let mut items = self.smart_menu(id);
        items.extend([
            (tr("Download all").into(), MenuAct::DownloadPlaylist(id.to_string())),
            (tr("Share on Plume Music").into(), MenuAct::Share(id.to_string())),
            (tr("Save as a playlist file (M3U8)…").into(), MenuAct::Export(id.to_string())),
            (tr("Rename").into(), MenuAct::Rename(id.to_string())),
            (tr("Delete playlist").into(), MenuAct::DeletePlaylist(id.to_string())),
        ]);
        self.menu = Some(Menu { x: p.x, y: p.y, items });
        cx.repaint();
    }

    /// The backgrounds of "Now playing", from its own button.
    fn background_menu(&mut self, p: Pt, cx: &mut Cx) {
        let cur = self.set.background.clone();
        let mut items: Vec<(String, MenuAct)> = Vec::new();
        for (i, (name, label)) in super::settings_view::backgrounds().into_iter().enumerate() {
            if i == 0 {
                items.push((tr("Background").into(), MenuAct::Header));
            }
            if i == 5 {
                items.push((tr("Follows the music").into(), MenuAct::Header));
            }
            items.push((format!("{} {label}", if cur == name { "✓" } else { "    " }), MenuAct::Background(name)));
        }
        self.menu = Some(Menu { x: p.x, y: p.y + 14.0, items });
        cx.repaint();
    }

    pub(super) fn menu_act(&mut self, a: MenuAct, cx: &mut Cx) {
        match a {
            MenuAct::PlayNext(k) => {
                self.play_next(&k);
                self.say(tr("Added to the queue"), cx);
            }
            MenuAct::AddQueue(k) => {
                self.add_queue(&k);
                self.say(tr("Added to the queue"), cx);
            }
            MenuAct::AddTo(k, id) => self.add_to_playlist(&k, &id, cx),
            MenuAct::MorePlaylists(k, from, x, y) => {
                let mut items = vec![(tr("Add to playlist").to_string(), MenuAct::Header)];
                let fit = Self::menu_room(self.win_h) - 1;
                self.more_playlists(&mut items, &k, from, fit, Pt { x, y });
                self.menu = Some(Menu { x, y, items });
                self.menu_sel = None;
                cx.repaint();
            }
            MenuAct::NewPlaylistWith(k) => {
                self.modal = Some(Modal::NewPlaylist { with: Some(k) });
                self.modal_text = fill(tr("My playlist #{n}"), &[&(self.lib.playlists.len() + 1).to_string()]);
                self.edit_for = Some("modal");
                self.edit_shown = None;
            }
            MenuAct::Like(k) => self.toggle_like(&k, cx),
            MenuAct::Download(k) => self.download(&k, cx),
            MenuAct::GoAlbum(k) => {
                if let Some(t) = self.lib.tracks.get(&k) {
                    let key = t.album_key();
                    if !t.local() && !t.liked {
                        // an album known only from YouTube Music: search it there
                        self.query = format!("{} {}", t.artist.split(',').next().unwrap_or(""), t.album);
                        self.edit_shown = None;
                        self.go(View::Search, cx);
                        self.local_results = self.lib.search(&self.query);
                        self.run_search(cx);
                    } else {
                        self.go(View::Album(key), cx);
                    }
                }
            }
            MenuAct::GoArtist(k) => {
                // its page
                if let Some(a) = self.lib.tracks.get(&k).and_then(|t| crate::artist::names(&t.artist, &k).into_iter().next()) {
                    self.open_artist(&a, &k, cx);
                }
            }
            MenuAct::GoArtistNamed(name, k) => self.open_artist(&name, &k, cx),
            // (the song the menu was opened on, wherever it is now; gone from the queue: nothing)
            MenuAct::QueueNext(i, k) => {
                if let Some(i) = super::queue::find_entry(&self.queue, i, &k) {
                    self.queue_next(i, cx);
                }
            }
            MenuAct::QueueRemove(i, k) => {
                if let Some(i) = super::queue::find_entry(&self.queue, i, &k) {
                    self.queue_remove(i, cx);
                }
            }
            MenuAct::Radio(k) => self.start_radio(&k, cx),
            MenuAct::RemoveFrom(id, i) => self.remove_rows(&id, &[i], cx),
            MenuAct::RemoveMany(id, rows) => self.remove_rows(&id, &rows, cx),
            MenuAct::Sort(s, _) => self.sort_by(s, cx),
            MenuAct::MoveEnd(id, rows, top) => self.move_to_end(&id, &rows, top, cx),
            MenuAct::QueueMany(keys) => {
                for k in keys {
                    self.add_queue(&k);
                }
                self.say(tr("Added to the queue"), cx);
            }
            MenuAct::Lyrics(a) => self.lyrics_act(a, cx),
            MenuAct::Lang(code) => {
                // the interface changes at once
                self.set.lang = code.into();
                self.settings_changed(cx);
            }
            MenuAct::Background(b) => {
                self.set.background = b.into();
                if b == "gif" && self.set.gif.is_none() {
                    self.pick_gif();
                }
                self.settings_changed(cx);
            }
            MenuAct::ShowFile(k) => {
                if let Some(p) = self.lib.tracks.get(&k).and_then(|t| t.path.clone()) {
                    plume_ui::folder::show(&p);
                }
            }
            MenuAct::Details(k) => self.song_open(&k, cx),
            MenuAct::EditTags(keys) => self.tags_open(&keys, cx),
            MenuAct::SmartEdit(id) => self.smart_open(Some(id), cx),
            MenuAct::SmartKeep(id) => self.smart_keep(&id, cx),
            MenuAct::Smart(p) => self.smart_pick(p, cx),
            MenuAct::Export(id) => self.export_list(&id, cx),
            MenuAct::CopyLink(k) => {
                if let Some(t) = self.lib.tracks.get(&k) {
                    let link = t.yt.as_ref().map(|id| format!("https://music.youtube.com/watch?v={id}")).or(t.url.clone()).unwrap_or_default();
                    if self.win.copy_text(&link) {
                        self.say(tr("Copied"), cx);
                    }
                }
            }
            MenuAct::Rename(id) => {
                self.modal_text = self.lib.playlist(&id).map(|p| p.name.clone()).unwrap_or_default();
                self.modal = Some(Modal::Rename(id));
                self.edit_for = Some("modal");
                self.edit_shown = None;
            }
            MenuAct::JamHost(id) => self.jam_cmd(crate::jam::proto::Cmd::Host(id), cx),
            MenuAct::JamKick(id) => self.jam_cmd(crate::jam::proto::Cmd::Kick(id), cx),
            // (asked first: a playlist and its order cannot be made again)
            MenuAct::DeletePlaylist(id) => {
                if self.lib.playlist(&id).is_some() {
                    self.modal = Some(Modal::DeletePlaylist(id));
                    self.edit_for = None;
                }
            }
            MenuAct::DownloadPlaylist(id) => {
                let keys = self.lib.playlist(&id).map(|p| p.tracks.clone()).unwrap_or_default();
                for k in keys {
                    self.download(&k, cx);
                }
            }
            MenuAct::Sleep(min) => {
                self.sleep_at = Some(std::time::Instant::now() + std::time::Duration::from_secs(min as u64 * 60));
                self.sleep_end_of_song = false;
                self.say(fill(tr("Stop in {n} min"), &[&min.to_string()]), cx);
            }
            MenuAct::SleepEnd => {
                self.sleep_end_of_song = true;
                self.sleep_at = None;
                self.say(tr("End of song"), cx);
            }
            MenuAct::SleepOff => {
                self.sleep_at = None;
                self.sleep_end_of_song = false;
            }
            MenuAct::Share(id) => self.share_open(&id, cx),
            a @ (MenuAct::Output(..) | MenuAct::BtConnect(..) | MenuAct::BtSettings | MenuAct::OtherDevices) => self.outputs_act(a, cx),
            MenuAct::Header => {}
        }
        cx.repaint();
    }
}

#[cfg(test)]
mod tests {
    use super::App;

    #[test]
    fn rows_of_cards_are_full() {
        // (the page of a window 1000, 1280 and 1920 wide)
        for w in [728.0, 1008.0, 1648.0] {
            let usual = App::per_row(w, 0);
            assert!((3..=9).contains(&usual));
            for n in 1..=usual * 3 {
                let c = App::per_row(w, n);
                let cw = (w - 18.0 * (c as f32 - 1.0)) / c as f32;
                assert!((148.0..=320.0).contains(&cw), "{w} {n}: {c} of {cw}");
                assert!(n % c == 0 || c == usual, "{w} {n}: {c}");
            }
        }
        // five mixes: one full row wherever five fit, never five and a hole
        assert_eq!(App::per_row(1008.0, 5), 5);
        assert_eq!(App::per_row(1648.0, 5), 5);
        // many albums: the usual size
        assert_eq!(App::per_row(1008.0, 100), App::per_row(1008.0, 0));
    }
}
