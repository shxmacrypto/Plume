//! An artist's page (its picture, most played songs, every album, single and EP, music videos, the albums it appears
//! on, similar artists, and what the person's library holds by it), an album of YouTube Music, and the artists' names
//! as links everywhere a song shows them.

use super::{App, Card, CardKind, Hit, View, draw, with_app};
use crate::{
    art,
    artist::{self, AlbumPage, ArtistPage, Found, Someone},
    i18n::{fill, tr},
    library::{Track, clock},
};
use plume_ui::{Align, Btn, Canvas, Color, Cx, Font, Rect, parts::BTN_H, rect};
use std::collections::{HashMap, HashSet};

/// The rows shown of a list before "Show all".
const TOP_SHOWN: usize = 5;
const VIDEOS_SHOWN: usize = 4;
const LOOSE_SHOWN: usize = 5;

/// What an artist's NAME led to.
#[derive(Clone, Debug, PartialEq)]
pub enum Look {
    Searching,
    One(String),
    Choices(Vec<Someone>),
    None,
    Failed(String),
}

#[derive(Default)]
pub struct Artists {
    /// Pages fetched (by "UC…" id).
    pub pages: HashMap<String, ArtistPage>,
    pub albums: HashMap<String, AlbumPage>,
    /// Names looked for (lower case).
    pub names: HashMap<String, Look>,
    /// What is on its way ("UC…", "MPREb_…", "name:<name>").
    pub loading: HashSet<String>,
    pub failed: HashMap<String, String>,
    /// What kind of video the rows being drawn are (their keys: "Official video", "Live"…): drawn as videos.
    pub films: HashMap<String, &'static str>,
    /// The long lists opened in full on the page shown ("top", "albums", "singles", "videos", "lives", "loose",
    /// "appears", "similar").
    pub open: HashSet<&'static str>,
    /// Where the pointer is (only the name under it is underlined, not the same name elsewhere).
    pub mouse: Option<plume_ui::Pt>,
    /// How many pages were asked of YouTube Music (tests).
    pub fetches: u32,
    /// Something changed (a page arrived, a list opened): the rows are made again.
    pub stamp: u64,
    rows: Option<(String, u64, usize, Rows)>,
}

/// The songs drawn on an artist's page, section by section, in the order of the page.
#[derive(Clone, Debug, Default)]
pub struct Rows {
    top: Vec<String>,
    vids: Vec<String>,
    lives: Vec<String>,
    /// Those that never came out.
    loose: Vec<String>,
    mine: Vec<String>,
}

impl Rows {
    pub fn all(self) -> Vec<String> {
        [self.top, self.vids, self.lives, self.loose, self.mine].concat()
    }
}

/// What a video is, by what its title says and what YouTube Music says of it.
fn film(title: &str, official: bool, live: bool) -> &'static str {
    let w = crate::yt::fold_words(title);
    let says = |list: &[&str]| w.iter().any(|x| list.contains(&x.as_str()));
    if says(&["visualizer", "visualiser"]) {
        "Visualizer"
    } else if says(&["lyric", "lyrics", "paroles", "letra"]) {
        "Lyric video"
    } else if live || says(&["live", "concert", "session", "sessions", "unplugged", "festival"]) {
        "Live"
    } else if says(&["audio"]) {
        "Audio"
    } else if official && !says(&["teaser", "trailer", "interview", "making", "behind", "recap", "episode", "documentary"]) {
        "Official video"
    } else {
        "Video"
    }
}

/// An artist view's name and page id ("name" or "name \u{1} UC…").
pub fn target(s: &str) -> (String, Option<String>) {
    match s.split_once('\u{1}') {
        Some((n, id)) if !id.is_empty() => (n.to_string(), Some(id.to_string())),
        Some((n, _)) => (n.to_string(), None),
        None => (s.to_string(), None),
    }
}

pub fn view_of(name: &str, id: Option<&str>) -> View {
    match id {
        Some(id) => View::Artist(format!("{name}\u{1}{id}")),
        None => View::Artist(name.to_string()),
    }
}

/// A song kept by the person (not a search result only seen).
fn kept(t: &Track) -> bool {
    t.added != 0 || t.plays > 0 || t.liked || !t.left() && t.local()
}

impl App {
    // ───────────────────────── the links ─────────────────────────

    /// A song's artists, each one a link (`key`: the song, whose YouTube Music byline says who is who). Draws the line
    /// as `c.text` would, then lays a link on each name: underlined under the pointer, a hand, a click opens its page.
    #[allow(clippy::too_many_arguments)]
    pub fn artist_links(&mut self, c: &mut Canvas, line: &str, key: &str, r: Rect, font: Font, ink: Color, hot: Color, align: Align) {
        c.text(line, r, font, ink, align);
        if line.is_empty() {
            return;
        }
        let full = c.text_width(line, font);
        let x0 = match align {
            Align::Left => r.x,
            Align::Center => r.x + ((r.w - full) / 2.0).max(0.0),
            Align::Right => r.right() - full.min(r.w),
        };
        let size = font.size();
        let h = (size * 1.5).min(r.h);
        let y = r.y + (r.h - h) / 2.0;
        for (a, b) in artist::split(line, key) {
            let lx = x0 + c.text_width(&line[..a], font);
            if lx >= r.right() - 6.0 {
                break;
            }
            let lw = c.text_width(&line[a..b], font).min(r.right() - lx);
            let name = line[a..b].to_string();
            let hit = Hit::ArtistLink(name.clone(), key.to_string());
            if self.hovered(&hit) && self.artists.mouse.is_some_and(|m| rect(lx, y, lw, h).contains(m)) {
                // the name brighter, underlined like a link
                c.clip(rect(lx, r.y, lw, r.h));
                c.text(&name, rect(lx, r.y, lw + 40.0, r.h), font, hot, Align::Left);
                c.unclip();
                c.fill(rect(lx, r.y + r.h / 2.0 + size * 0.58, lw, 1.0), hot);
            }
            self.hits.add(rect(lx, y, lw, h), hit);
        }
    }

    /// The same where Tab stops too (the player, "Now playing": the rows of lists have it in their menu).
    #[allow(clippy::too_many_arguments)]
    pub fn artist_links_tab(&mut self, c: &mut Canvas, line: &str, key: &str, r: Rect, font: Font, ink: Color, hot: Color, align: Align) {
        let before = self.hits.iter().count();
        self.artist_links(c, line, key, r, font, ink, hot, align);
        let links: Vec<(Rect, Hit)> = self.hits.iter().skip(before).cloned().collect();
        for (q, hit) in links {
            if let Hit::ArtistLink(name, _) = &hit {
                c.note(q, plume_ui::Role::Button, name, self.st(&hit), &hit);
            }
        }
    }

    /// The pointer is on one of this song's artists.
    pub fn link_hovered(&self, key: &str) -> bool {
        matches!(&self.hover, Some(Hit::ArtistLink(_, k)) if k == key)
    }

    /// A click on an artist's name (or "Go to artist"): its page, by the id the song's byline gave when there is one.
    pub fn open_artist(&mut self, name: &str, hint: &str, cx: &mut Cx) {
        let id = if hint.starts_with("UC") { Some(hint.to_string()) } else { artist::id_of(hint, name) };
        // (from "Now playing" or the stage: the page, in the window)
        if self.staged() {
            self.toggle_stage();
        }
        self.menu = None;
        self.go(view_of(name, id.as_deref()), cx);
    }

    // ───────────────────────── what a page needs ─────────────────────────

    /// The page id of the artist shown (None: still looked for, or not on YouTube Music).
    fn artist_id(&mut self, name: &str, id: Option<String>) -> Option<String> {
        if id.is_some() {
            return id;
        }
        let low = name.to_lowercase();
        match self.artists.names.get(&low) {
            Some(Look::One(id)) => return Some(id.clone()),
            Some(_) => return None,
            None => {}
        }
        // chosen before (or found by a song's byline in the library)
        if let Some(id) = artist::chosen(name) {
            self.artists.names.insert(low, Look::One(id.clone()));
            return Some(id);
        }
        let titles: Vec<String> = self.artist_library(name).iter().filter_map(|k| self.lib.tracks.get(k)).map(|t| t.title.clone()).collect();
        let ids: Vec<String> = self.artist_library(name).iter().filter_map(|k| artist::id_of(k, name)).collect();
        if let Some(id) = ids.first().filter(|first| ids.iter().all(|i| i == *first)) {
            self.artists.names.insert(low, Look::One(id.clone()));
            return Some(id.clone());
        }
        self.artists.names.insert(low.clone(), Look::Searching);
        self.artists.fetches += 1;
        let sender = self.win.sender();
        let n = name.to_string();
        self.pool.run(move || {
            let found = artist::find(&n, &titles);
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    let look = match found {
                        Ok(Found::One(id)) => Look::One(id),
                        Ok(Found::Choices(v)) => Look::Choices(v),
                        Ok(Found::None) => Look::None,
                        Err(e) => Look::Failed(e),
                    };
                    app.note(format!("artist {n}: {look:?}"));
                    app.artists.names.insert(low, look);
                    app.artists.stamp += 1;
                    app.rows_for = None;
                    cx.repaint();
                }
            });
        });
        None
    }

    /// The page of an artist: from memory, from the disk (at once), or fetched (and fetched again when it is old).
    fn artist_page(&mut self, id: &str) -> Option<ArtistPage> {
        if let Some(p) = self.artists.pages.get(id) {
            return Some(p.clone());
        }
        let mut stale = true;
        if let Some((p, fresh)) = artist::cached(id) {
            stale = !fresh || !p.complete;
            self.page_arrived(p);
        }
        if stale && !self.artists.loading.contains(id) && !self.artists.failed.contains_key(id) {
            self.artists.loading.insert(id.to_string());
            self.artists.fetches += 1;
            let sender = self.win.sender();
            let first = self.win.sender();
            let id_ = id.to_string();
            std::thread::spawn(move || {
                let r = artist::fetch(&id_, |p| {
                    first.send(move |h, cx| {
                        if let Some(app) = with_app(h) {
                            app.page_arrived(p);
                            cx.repaint();
                        }
                    });
                });
                sender.send(move |h, cx| {
                    if let Some(app) = with_app(h) {
                        app.artists.loading.remove(&id_);
                        match r {
                            Ok(p) => app.page_arrived(p),
                            Err(e) => {
                                app.note(format!("artist page {id_}: {e}"));
                                app.artists.failed.insert(id_, e);
                            }
                        }
                        cx.repaint();
                    }
                });
            });
        }
        self.artists.pages.get(id).cloned()
    }

    /// The songs of an artist that never came out, looked for once its page is there (nobody waits for them; they are
    /// kept with the page for days).
    fn loose_start(&mut self, p: &ArtistPage) {
        if !p.loose_old() || !self.artists.loading.insert(format!("loose:{}", p.id)) {
            return;
        }
        let (sender, p) = (self.win.sender(), p.clone());
        std::thread::spawn(move || {
            let r = artist::find_loose(&p);
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    match r {
                        // (asked again the next time the app runs)
                        Err(e) => app.note(format!("unreleased of {}: {e}", p.id)),
                        Ok(p) => {
                            app.note(format!("unreleased of {}: {}", p.id, p.loose.len()));
                            app.page_arrived(p);
                            cx.repaint();
                        }
                    }
                }
            });
        });
    }

    /// An artist's page is here: its songs become known (to be drawn and played), the page is redrawn.
    fn page_arrived(&mut self, p: ArtistPage) {
        for t in &p.loose {
            self.lib.settle(t.clone());
        }
        for t in p.top.iter().chain(&p.videos).chain(&p.lives) {
            if !self.lib.tracks.contains_key(&t.key) {
                self.lib.tracks.insert(t.key.clone(), Track { added: 0, ..t.clone() });
            }
        }
        // (a full page shown is not replaced by the first part of its refresh)
        if !p.complete
            && let Some(old) = self.artists.pages.get_mut(&p.id).filter(|old| old.complete)
        {
            // (but for its name, when it was kept without one)
            if old.name.is_empty() {
                old.name = p.name;
            }
            return;
        }
        self.loose_start(&p);
        self.artists.pages.insert(p.id.clone(), p);
        self.artists.stamp += 1;
        self.rows_for = None;
    }

    /// An album of YouTube Music (from memory, the disk, or fetched).
    pub fn album_page(&mut self, id: &str) -> Option<AlbumPage> {
        if let Some(a) = self.artists.albums.get(id) {
            return Some(a.clone());
        }
        if let Some(a) = artist::cached_album(id) {
            self.album_arrived(a);
            return self.artists.albums.get(id).cloned();
        }
        if !self.artists.loading.contains(id) && !self.artists.failed.contains_key(id) {
            self.artists.loading.insert(id.to_string());
            self.artists.fetches += 1;
            let sender = self.win.sender();
            let id_ = id.to_string();
            self.pool.run(move || {
                let r = artist::fetch_album(&id_);
                sender.send(move |h, cx| {
                    if let Some(app) = with_app(h) {
                        app.artists.loading.remove(&id_);
                        match r {
                            Ok(a) => app.album_arrived(a),
                            Err(e) => {
                                app.artists.failed.insert(id_, e);
                            }
                        }
                        cx.repaint();
                    }
                });
            });
        }
        None
    }

    fn album_arrived(&mut self, a: AlbumPage) {
        for t in &a.tracks {
            if !self.lib.tracks.contains_key(&t.key) {
                self.lib.tracks.insert(t.key.clone(), Track { added: 0, ..t.clone() });
            }
        }
        self.artists.albums.insert(a.id.clone(), a);
        self.artists.stamp += 1;
        self.rows_for = None;
    }

    /// The songs of the album page shown.
    pub fn release_keys(&mut self, id: &str) -> Vec<String> {
        self.album_page(id).map(|a| a.tracks.iter().map(|t| t.key.clone()).collect()).unwrap_or_default()
    }

    /// The person's own songs by this artist (files too), the most played first.
    pub fn artist_library(&self, name: &str) -> Vec<String> {
        let want = artist::norm(name);
        if want.is_empty() {
            return Vec::new();
        }
        let mut v: Vec<&Track> = self
            .lib
            .tracks
            .values()
            .filter(|t| kept(t) && artist::norm(&t.artist).contains(&want) && artist::names(&t.artist, &t.key).iter().any(|n| artist::norm(n) == want))
            .collect();
        v.sort_by(|a, b| b.plays.cmp(&a.plays).then(a.title.cmp(&b.title)).then(a.key.cmp(&b.key)));
        v.into_iter().map(|t| t.key.clone()).collect()
    }

    /// The rows of an artist's page, as drawn: its most played songs, its videos, the person's songs.
    pub fn artist_rows(&mut self, view: &str) -> Rows {
        let n = self.lib.tracks.len();
        if let Some((v, g, len, rows)) = &self.artists.rows
            && v == view
            && *g == self.artists.stamp
            && *len == n
            && !self.lib.dirty
        {
            return rows.clone();
        }
        let rows = self.artist_rows_now(view);
        self.artists.rows = Some((view.to_string(), self.artists.stamp, self.lib.tracks.len(), rows.clone()));
        rows
    }

    fn artist_rows_now(&mut self, view: &str) -> Rows {
        let (name, id) = target(view);
        let id = self.artist_id(&name, id);
        let page = id.as_deref().and_then(|i| self.artist_page(i));
        let mine = self.artist_library(&name);
        let Some(p) = page else { return Rows { mine, ..Default::default() } };
        let shown = |what: &str, n: usize| if self.artists.open.contains(what) { usize::MAX } else { n };
        let n_top = shown("top", TOP_SHOWN);
        let prefer = self.set.want_explicit();
        let top: Vec<Track> = crate::yt::prefer(p.top.clone(), prefer).into_iter().filter(|t| self.set.explicit || !t.explicit).collect();
        let top: Vec<String> = top.into_iter().take(n_top).map(|t| t.key).collect();
        let some = |list: &[Track], n: usize, before: &[&Vec<String>]| -> Vec<String> {
            let list = list.iter().filter(|t| self.set.explicit || !t.explicit).take(n).map(|t| t.key.clone());
            list.filter(|k| !before.iter().any(|b| b.contains(k))).collect()
        };
        let vids = some(&p.videos, shown("videos", VIDEOS_SHOWN), &[&top]);
        let lives = some(&p.lives, shown("lives", VIDEOS_SHOWN), &[&top, &vids]);
        let loose = some(&p.loose, shown("loose", LOOSE_SHOWN), &[&top, &vids, &lives]);
        // (the person's songs that are already in a list above are there once)
        let mine = mine.into_iter().filter(|k| ![&top, &vids, &lives, &loose].iter().any(|l| l.contains(k))).collect();
        Rows { top, vids, lives, loose, mine }
    }

    /// What Play plays on an artist's page: all its most played songs, then the person's own.
    pub fn artist_play_keys(&mut self, view: &str) -> Vec<String> {
        let (name, id) = target(view);
        let id = self.artist_id(&name, id);
        let mut keys: Vec<String> = id
            .as_deref()
            .and_then(|i| self.artist_page(i))
            .map(|p| p.top.iter().filter(|t| self.set.explicit || !t.explicit).map(|t| t.key.clone()).collect())
            .unwrap_or_default();
        for k in self.artist_library(&name) {
            if !keys.contains(&k) {
                keys.push(k);
            }
        }
        keys
    }

    /// The songs of the section a row of an artist's page belongs to (what plays from it).
    pub fn artist_section_of(&mut self, view: &str, i: usize) -> (Vec<String>, usize) {
        let r = self.artist_rows(view);
        if i < r.top.len() {
            let all = self.artist_play_keys(view);
            let start = all.iter().position(|k| *k == r.top[i]).unwrap_or(0);
            return (all, start);
        }
        let mut i = i - r.top.len();
        for list in [r.vids, r.lives, r.loose] {
            if i < list.len() {
                return (list, i);
            }
            i -= list.len();
        }
        (r.mine, i)
    }

    /// The title of an album page of YouTube Music.
    pub fn release_title(&self, id: &str) -> String {
        self.artists.albums.get(id).map(|a| a.title.clone()).unwrap_or_default()
    }

    // ───────────────────────── the page ─────────────────────────

    /// "Show all (n)" / "Show less" on the right of a section's title.
    fn more_pill(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, what: &'static str, n: usize) {
        let open = self.artists.open.contains(what);
        let label = if open { tr("Show less").to_string() } else { fill(tr("Show all ({n})"), &[&n.to_string()]) };
        let bw = c.btn_w(&Btn::new(&label));
        self.pill(c, rect(x + w - bw, y + 1.0, bw, BTN_H), &label, false, Hit::More(what));
    }

    pub fn paint_artist(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, page: Rect) -> f32 {
        let pal = self.pal.clone();
        self.cards.clear();
        let View::Artist(view) = self.view.clone() else { return y };
        let (name, given) = target(&view);
        let id = self.artist_id(&name, given);
        let art = id.as_deref().and_then(|i| self.artist_page(i));
        let Rows { top, vids, lives, loose, mine } = self.artist_rows(&view);
        let look = self.artists.names.get(&name.to_lowercase()).cloned();
        let mut y = y;
        // the header: the picture, the name, what the library holds
        let big = 172.0;
        let picture = art.as_ref().and_then(|p| p.picture.clone()).or_else(|| mine.first().and_then(|k| self.lib.tracks.get(k)).and_then(art::source));
        self.cover(c, picture.as_deref(), rect(x, y, big, big), big / 2.0, 400);
        let hx = x + big + 28.0;
        let hw = x + w - hx;
        c.text(tr("Artist"), rect(hx, y + 38.0, hw, 20.0), Font::SmallBold, pal.t2, Align::Left);
        let title = art.as_ref().map(|p| p.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| name.clone());
        let size = Self::name_size(c, &title, hw);
        let head = rect(hx, y + 58.0, hw, size * 1.4);
        draw::text(c, &title, head, size, 800, pal.t1, Align::Left);
        c.note(head, plume_ui::Role::Heading, &title, Default::default(), &"page title");
        let n = mine.len();
        let sub = match n {
            0 => String::new(),
            1 => tr("1 song in your library").to_string(),
            _ => fill(tr("{n} songs in your library"), &[&n.to_string()]),
        };
        c.text(&sub, rect(hx, y + 58.0 + size + 14.0, hw, 20.0), Font::Body, pal.t2, Align::Left);
        y += big + 18.0;
        let any = [&top, &mine, &vids, &lives, &loose].iter().any(|l| !l.is_empty());
        if any {
            self.play_btn(c, rect(x, y, 48.0, 48.0));
            self.icon_btn(c, &super::draw::ic::SHUFFLE, rect(x + 60.0, y + 6.0, 36.0, 36.0), Hit::ShuffleAll, self.set.shuffle);
            y += 48.0 + 18.0;
        }
        // where the online part is
        let loading = id.as_ref().is_some_and(|i| self.artists.loading.contains(i)) || matches!(look, Some(Look::Searching));
        let failed = id.as_ref().and_then(|i| self.artists.failed.get(i).cloned()).or(match &look {
            Some(Look::Failed(e)) => Some(e.clone()),
            _ => None,
        });
        let mut base = 0;
        if art.is_none() {
            let note = if loading {
                Some(tr("Loading…").to_string())
            } else if failed.is_some() {
                Some(tr("YouTube Music could not be reached. What your library holds is below.").to_string())
            } else if matches!(look, Some(Look::None)) {
                Some(tr("This artist was not found on YouTube Music.").to_string())
            } else {
                None
            };
            if let Some(note) = note {
                c.text(&note, rect(x, y, w, 24.0), Font::Body, pal.t3, Align::Left);
                y += 34.0;
                if failed.is_some() {
                    let label = tr("Try again");
                    let bw = c.btn_w(&Btn::new(label));
                    self.pill(c, rect(x, y, bw, BTN_H), label, false, Hit::ArtistRetry);
                    y += BTN_H + 18.0;
                }
            }
        }
        // several artists of that name: the person chooses
        if let Some(Look::Choices(list)) = &look
            && art.is_none()
        {
            y = self.section(c, x, y, w, tr("Which artist do you mean?"));
            let cards: Vec<Card> = list
                .iter()
                .map(|s| Card {
                    kind: CardKind::Artist(format!("{}\u{1}{}", s.name, s.id)),
                    title: s.name.clone(),
                    sub: s.sub.clone(),
                    cover: s.picture.clone(),
                })
                .collect();
            y = self.cards_grid(c, x, y, w, page, cards, true, true);
        }
        if let Some(p) = &art {
            if p.name.is_empty() && p.top.is_empty() && p.albums.is_empty() && p.singles.is_empty() {
                c.text(tr("YouTube Music has nothing more by this artist."), rect(x, y, w, 24.0), Font::Body, pal.t3, Align::Left);
                y += 40.0;
            }
            if !top.is_empty() {
                y = self.section(c, x, y, w, tr("Popular"));
                if p.top.len() > TOP_SHOWN {
                    self.more_pill(c, x, y - 44.0, w, "top", p.top.len());
                }
                y = self.track_rows(c, x, y, w, page, &top, base, false) + 12.0;
                base += top.len();
            }
            for (what, title, list) in [("albums", tr("Albums"), &p.albums), ("singles", tr("Singles and EPs"), &p.singles)] {
                if list.is_empty() {
                    continue;
                }
                y = self.section(c, x, y, w, title);
                let per_row = Self::per_row(w, 0);
                if list.len() > per_row {
                    self.more_pill(c, x, y - 44.0, w, what, list.len());
                }
                let cards = list.iter().map(release_card).collect();
                let open = self.artists.open.contains(what);
                y = self.cards_grid(c, x, y, w, page, cards, open, false);
            }
            for (what, title, list, rows, few) in [
                ("videos", tr("Music videos"), &p.videos, &vids, VIDEOS_SHOWN),
                ("lives", tr("Live performances"), &p.lives, &lives, VIDEOS_SHOWN),
                ("loose", tr("Unreleased songs"), &p.loose, &loose, LOOSE_SHOWN),
            ] {
                if rows.is_empty() {
                    continue;
                }
                y = self.section(c, x, y, w, title);
                if list.len() > few {
                    self.more_pill(c, x, y - 44.0, w, what, list.len());
                }
                if what != "loose" {
                    self.artists.films = list.iter().map(|t| (t.key.clone(), film(&t.title, p.official.contains(&t.key), what == "lives"))).collect();
                }
                y = self.track_rows(c, x, y, w, page, rows, base, false) + 12.0;
                self.artists.films.clear();
                base += rows.len();
            }
        }
        if !mine.is_empty() {
            y = self.section(c, x, y, w, tr("In your library"));
            y = self.track_rows(c, x, y, w, page, &mine, base, false) + 12.0;
        } else if art.is_none() && !loading && failed.is_none() && !matches!(look, Some(Look::Choices(_))) && !matches!(look, Some(Look::None)) {
            c.text(tr("No results"), rect(x, y, w, 24.0), Font::Body, pal.t3, Align::Left);
            y += 40.0;
        }
        if let Some(p) = &art {
            let per_row = Self::per_row(w, 0);
            if !p.appears.is_empty() {
                y = self.section(c, x, y, w, tr("Appears on"));
                if p.appears.len() > per_row {
                    self.more_pill(c, x, y - 44.0, w, "appears", p.appears.len());
                }
                let cards = p.appears.iter().map(release_card).collect();
                let open = self.artists.open.contains("appears");
                y = self.cards_grid(c, x, y, w, page, cards, open, false);
            }
            if !p.similar.is_empty() {
                y = self.section(c, x, y, w, tr("Fans also like"));
                if p.similar.len() > per_row {
                    self.more_pill(c, x, y - 44.0, w, "similar", p.similar.len());
                }
                let cards = p
                    .similar
                    .iter()
                    .map(|s| Card {
                        kind: CardKind::Artist(format!("{}\u{1}{}", s.name, s.id)),
                        title: s.name.clone(),
                        sub: tr("Artist").into(),
                        cover: s.picture.clone(),
                    })
                    .collect();
                let open = self.artists.open.contains("similar");
                y = self.cards_grid(c, x, y, w, page, cards, open, true);
            }
        }
        y + self.scroll
    }

    /// The line under an album's title on its page: its artists (links), what it is, its songs.
    pub fn paint_release_line(&mut self, c: &mut Canvas, id: &str, r: Rect) {
        let Some(a) = self.artists.albums.get(id).cloned() else { return };
        let p = self.pal.clone();
        let line = a.artists.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", ");
        // the album's byline: its artists' own pages
        let key = format!("album:{id}");
        artist::learn(&key, a.artists.clone());
        let lw = c.text_width(&line, Font::BodyBold).min(r.w * 0.6);
        self.artist_links(c, &line, &key, rect(r.x, r.y, lw + 2.0, r.h), Font::BodyBold, p.t1, p.t1, Align::Left);
        let total: f64 = a.tracks.iter().map(|t| t.dur).sum();
        let n = a.tracks.len();
        let mut rest = String::new();
        if !a.sub.is_empty() {
            rest.push_str(&format!(" · {}", a.sub));
        }
        rest.push_str(&format!(" · {}", if n == 1 { tr("1 song").to_string() } else { fill(tr("{n} songs"), &[&n.to_string()]) }));
        if total > 0.0 {
            rest.push_str(&format!(" · {}", clock(total)));
        }
        c.text(&rest, rect(r.x + lw + 2.0, r.y, (r.w - lw - 2.0).max(0.0), r.h), Font::Body, p.t2, Align::Left);
    }

    /// A click on "Show all" / "Show less", "Try again".
    pub fn artist_act(&mut self, h: Hit, cx: &mut Cx) {
        match h {
            Hit::More(what) => {
                if !self.artists.open.remove(what) {
                    self.artists.open.insert(what);
                }
                self.artists.stamp += 1;
                self.rows_for = None;
            }
            Hit::ArtistRetry => {
                // asked again: the name (unless it was found) and every page that failed
                if let View::Artist(v) = self.view.clone() {
                    let low = target(&v).0.to_lowercase();
                    if !matches!(self.artists.names.get(&low), Some(Look::One(_))) {
                        self.artists.names.remove(&low);
                    }
                }
                self.artists.failed.clear();
                self.artists.stamp += 1;
            }
            _ => {}
        }
        cx.repaint();
    }

    /// A choice among artists of the same name: remembered for that name, and its page shown here. False: the card
    /// is not such a choice.
    pub fn artist_chosen(&mut self, card: &str) -> bool {
        let View::Artist(v) = &self.view else { return false };
        let (name, None) = target(v) else { return false };
        let (_, Some(id)) = target(card) else { return false };
        if !matches!(self.artists.names.get(&name.to_lowercase()), Some(Look::Choices(_))) {
            return false;
        }
        artist::choose(&name, &id);
        artist::save();
        self.artists.names.insert(name.to_lowercase(), Look::One(id));
        self.artists.stamp += 1;
        self.rows_for = None;
        true
    }
}

fn release_card(r: &artist::Release) -> Card {
    Card { kind: CardKind::Release(r.id.clone()), title: r.title.clone(), sub: r.sub.clone(), cover: r.cover.clone() }
}

impl App {
    /// For the tests: artists' pages, the queue's list, the radio of a search.
    #[cfg(feature = "test-hook")]
    pub fn ma_state(&mut self) -> serde_json::Value {
        let pages: Vec<serde_json::Value> = self
            .artists
            .pages
            .values()
            .map(|p| {
                serde_json::json!({ "id": p.id, "name": p.name, "top": p.top.len(), "albums": p.albums.len(), "singles": p.singles.len(),
                    "videos": p.videos.len(), "lives": p.lives.len(), "loose": p.loose.len(), "loose_at": p.loose_at, "official": p.official.len(), "appears": p.appears.len(), "similar": p.similar.len(), "complete": p.complete })
            })
            .collect();
        let names: Vec<serde_json::Value> = self.artists.names.iter().map(|(n, l)| serde_json::json!({ "name": n, "look": format!("{l:?}") })).collect();
        let rows = match self.view.clone() {
            View::Artist(v) => {
                let r = self.artist_rows(&v);
                serde_json::json!({ "top": r.top, "videos": r.vids, "lives": r.lives, "loose": r.loose, "mine": r.mine })
            }
            _ => serde_json::Value::Null,
        };
        serde_json::json!({
            "view": format!("{:?}", self.view),
            "fetches": self.artists.fetches,
            "loading": self.artists.loading.iter().collect::<Vec<_>>(),
            "failed": self.artists.failed.keys().collect::<Vec<_>>(),
            "pages": pages,
            "names": names,
            "albums": self.artists.albums.values().map(|a| serde_json::json!({ "id": a.id, "title": a.title, "tracks": a.tracks.len() })).collect::<Vec<_>>(),
            "open": self.artists.open.iter().collect::<Vec<_>>(),
            "cards": self.cards.iter().map(|c| format!("{:?}", c.kind)).collect::<Vec<_>>(),
            "rows": rows,
            "scroll": self.scroll, "scroll_to": self.scroll_to, "content_h": self.content_h, "view_h": self.view_h,
            "back": self.back.iter().map(|v| format!("{v:?}")).collect::<Vec<_>>(), "back_y": self.back_y,
            "queue": self.queue, "qpos": self.qpos, "context": self.context, "shuffle": self.set.shuffle,
            "qs": { "scroll": self.qs.scroll, "max": self.qs.max, "sel": self.qs.sel, "rect": [self.qs.rect.x, self.qs.rect.y, self.qs.rect.w, self.qs.rect.h], "first_top": self.qs.first_top },
            "drop": match &self.drag { Some(super::Drag::Queue(_, p, _)) => self.queue_drop_at(*p), _ => None },
            "dragging": format!("{:?}", self.drag),
            "radio_wait": self.radio_wait.as_ref().map(|r| r.1.clone()),
            "menu_sel": self.menu_sel,
            // the control the keyboard is on (Tab)
            "ring": self.win.ring().and_then(|r| self.hits.iter().find(|(_, h)| plume_ui::parts::key_of(h) == r)).map(|(_, h)| format!("{h:?}")),
            "hover": format!("{:?}", self.hover),
            "page": self.page_keys(),
            "cur": self.cur.as_ref().map(|c| c.1.clone()),
            "prepared": self.prepared.as_ref().map(|c| c.1.clone()),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::film;

    #[test]
    fn what_a_video_is() {
        for (title, official, live, what) in [
            ("Alors on danse", true, false, "Official video"),
            ("Lemon", false, false, "Video"),
            ("Hey Jude(Live)", true, false, "Live"),
            ("Dreams", true, true, "Live"),
            ("Show Me How (Garage Session)", true, false, "Live"),
            ("Stairway To Heaven - Remaster (Visualizer)", true, false, "Visualizer"),
            ("Blinding Lights (Official Lyric Video)", true, false, "Lyric video"),
            ("The Chain (Official Audio)", true, false, "Audio"),
            ("Album Trailer", true, false, "Video"),
        ] {
            assert_eq!(film(title, official, live), what, "{title}");
        }
    }
}
