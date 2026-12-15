//! "For you" on the Search page, when nothing is typed: rows of songs the person does not have yet, from the genres
//! of the songs they keep, and mixes made for them (opened like a playlist, saved as one on request). The genres are
//! learned in the background, one song every few seconds; the rows and mixes are made once a day from YouTube
//! Music's radios of the person's own songs. Never while a song is being fetched, and nothing at all when the
//! setting is off.

use super::{App, Card, CardKind, Hit, View, draw, with_app};
use crate::{
    art,
    i18n::{fill, tr},
    library::{Track, clock},
    taste::{self, Genres, Lookup, Plan, Source},
    yt,
};
use plume_ui::{Align, Canvas, Color, Cx, Font, Rect, rect};
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// Time between two questions to Apple (its limit is about 20 a minute; this stays far under it).
fn gap() -> Duration {
    #[cfg(feature = "test-hook")]
    if let Some(ms) = std::env::var("PLUME_MUSIC_TASTE_MS").ok().and_then(|v| v.parse().ok()) {
        return Duration::from_millis(ms);
    }
    Duration::from_secs(12)
}

pub struct ForYou {
    pub genres: Genres,
    pub plan: Plan,
    loaded: bool,
    /// A question to Apple on its way, and when the next one may go.
    pub looking: bool,
    next_look: Instant,
    /// The rows and mixes being made: set to stop them.
    pub building: Option<Arc<AtomicBool>>,
    /// A song is being fetched for playback: the maker waits.
    busy: Arc<AtomicBool>,
    /// Not before (after a failure, or between two checks).
    retry_at: Instant,
    check_at: Instant,
    /// Asked by "Refresh".
    refresh: bool,
    /// Questions sent (Apple, YouTube Music), for the tests.
    pub asked: (u32, u32),
    pub failed: bool,
    /// Songs worth learning, and those learned (shown while the first mixes are made).
    pub progress: (usize, usize),
}

impl ForYou {
    pub fn new() -> ForYou {
        let now = Instant::now();
        ForYou {
            genres: Genres::default(),
            plan: Plan::default(),
            loaded: false,
            looking: false,
            // (a few seconds after launch: the window and the first song come first)
            next_look: now + Duration::from_secs(3).min(gap()),
            building: None,
            busy: Arc::new(AtomicBool::new(false)),
            retry_at: now,
            check_at: now,
            refresh: false,
            asked: (0, 0),
            failed: false,
            progress: (0, 0),
        }
    }
}

/// What the library says about the person's taste right now.
struct Taste {
    top: Vec<String>,
    /// The person's songs of each genre, the most loved first.
    loved: HashMap<String, Vec<Track>>,
    /// The next song to learn (the most loved of those not known yet).
    next: Option<Track>,
    owned: HashSet<String>,
    wanted: usize,
    learned: usize,
}

impl App {
    /// The songs the person keeps (not those only seen in a search or a radio).
    fn kept(&self) -> (HashSet<&str>, Vec<(&Track, bool)>) {
        let in_pl: HashSet<&str> = self.lib.playlists.iter().flat_map(|p| p.tracks.iter().map(|k| k.as_str())).collect();
        let kept = self
            .lib
            .tracks
            .values()
            .filter(|t| t.added != 0 || t.plays > 0 || t.liked || t.local() || in_pl.contains(t.key.as_str()))
            .map(|t| (t, in_pl.contains(t.key.as_str())))
            .collect();
        (in_pl, kept)
    }

    fn taste(&self) -> Taste {
        let (_, kept) = self.kept();
        // what was really listened to lately counts too (nothing: as before the listening history)
        let none = taste::Heard::default();
        let heard = self.recap.heard().unwrap_or(&none);
        let mut owned = HashSet::new();
        let mut items = Vec::new();
        let mut loved: HashMap<String, Vec<(f32, Track)>> = HashMap::new();
        let mut next: Option<(f32, &Track)> = None;
        let (mut wanted, mut learned) = (0, 0);
        for (t, in_pl) in kept {
            owned.insert(t.key.clone());
            owned.insert(taste::ident(t));
            if !taste::wanted_heard(t, in_pl, heard) {
                continue;
            }
            wanted += 1;
            let w = taste::weight_heard(t, in_pl, heard);
            match self.foryou.genres.songs.get(&taste::ident(t)) {
                Some(g) => {
                    learned += 1;
                    items.push((g.clone(), w));
                    loved.entry(g.clone()).or_default().push((w, t.clone()));
                }
                None => {
                    if next.is_none_or(|(nw, nt)| w > nw || (w == nw && t.key < nt.key)) {
                        next = Some((w, t));
                    }
                }
            }
        }
        let loved = loved
            .into_iter()
            .map(|(g, mut v)| {
                v.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.key.cmp(&b.1.key)));
                (g, v.into_iter().map(|x| x.1).collect())
            })
            .collect();
        Taste { top: taste::top_genres(&items, 4), loved, next: next.map(|n| n.1.clone()), owned, wanted, learned }
    }

    /// The songs of the rows and mixes become known to the window (for display; kept only if the person keeps them).
    fn foryou_show(&mut self) {
        let plan = &self.foryou.plan;
        for t in plan.rows.iter().flat_map(|r| &r.tracks).chain(plan.mixes.iter().flat_map(|m| &m.tracks)) {
            if !self.lib.tracks.contains_key(&t.key) {
                self.lib.tracks.insert(t.key.clone(), Track { added: 0, ..t.clone() });
            }
        }
        self.rows_for = None;
    }

    /// Every tick: one genre to learn now and then, the rows and mixes once a day.
    pub fn foryou_tick(&mut self, cx: &mut Cx) {
        // (a window driven by a test asks the real Apple and YouTube Music nothing: only the servers the test gives)
        #[cfg(feature = "test-hook")]
        if std::env::var_os("PLUME_MUSIC_TEST_PORT").is_some() && std::env::var_os("PLUME_MUSIC_ITUNES").is_none() {
            return;
        }
        if !self.set.foryou {
            if let Some(stop) = self.foryou.building.take() {
                stop.store(true, Ordering::SeqCst);
            }
            return;
        }
        if !self.foryou.loaded {
            self.foryou.loaded = true;
            self.foryou.genres = Genres::load();
            self.foryou.plan = Plan::load();
            self.foryou_show();
        }
        let fetching = self.loading.is_some();
        self.foryou.busy.store(fetching, Ordering::SeqCst);
        let now = Instant::now();
        // (the library can be big: looked at only now and then, and never while a song is being fetched)
        let look = !self.foryou.looking && now >= self.foryou.next_look;
        let check = self.foryou.building.is_none() && now >= self.foryou.retry_at && (now >= self.foryou.check_at || self.foryou.refresh);
        if fetching || !(look || check) {
            return;
        }
        self.recap_heard_update();
        let taste = self.taste();
        self.foryou.progress = (taste.wanted, taste.learned);
        if look && let Some(t) = taste.next.clone() {
            self.foryou_learn(t);
        }
        if check {
            self.foryou.check_at = now + Duration::from_secs(5);
            let p = &self.foryou.plan;
            let secs = crate::library::now();
            // the first time: once most songs are known (or enough of them), so the mixes are not made from three
            let ready = taste.next.is_none() || taste.learned >= 20 || !p.empty();
            let stale = p.empty() || p.day != taste::today() || self.foryou.refresh || (p.top != taste.top && p.made + 600 < secs);
            if ready && stale && !taste.top.is_empty() {
                self.foryou_build(taste);
            }
        }
        if self.foryou_shown() {
            cx.repaint();
        }
    }

    /// The page shows "For you" or a mix (other pages are not repainted for it).
    fn foryou_shown(&self) -> bool {
        matches!(self.view, View::Search | View::Made(_))
    }

    fn foryou_learn(&mut self, t: Track) {
        self.foryou.looking = true;
        self.foryou.asked.0 += 1;
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let r = taste::lookup(&t);
            sender.send(move |h, cx| {
                let Some(app) = with_app(h) else { return };
                let f = &mut app.foryou;
                f.looking = false;
                f.next_look = Instant::now() + gap();
                let g = match r {
                    Lookup::Found(g) => g,
                    Lookup::Unknown => "",
                    Lookup::Failed => {
                        // no network: later, quietly
                        f.next_look = Instant::now() + gap().max(Duration::from_secs(300));
                        return;
                    }
                };
                f.genres.songs.insert(taste::ident(&t), g.to_string());
                f.genres.save();
                if app.foryou_shown() {
                    cx.repaint();
                }
            });
        });
    }

    /// Makes the rows and mixes on another thread: the radios of a few of the person's songs of each top genre.
    fn foryou_build(&mut self, taste: Taste) {
        let stop = Arc::new(AtomicBool::new(false));
        self.foryou.building = Some(stop.clone());
        let refresh = std::mem::take(&mut self.foryou.refresh);
        let day = taste::today();
        // a refresh gives other songs the same day
        let seed = if refresh || self.foryou.plan.day == day { self.foryou.plan.seed.wrapping_add(1) } else { day.wrapping_mul(7919) };
        let busy = self.foryou.busy.clone();
        let sender = self.win.sender();
        let Taste { top, loved, owned, .. } = taste;
        let sources: Vec<Source> =
            top.iter().map(|g| Source { genre: g.clone(), loved: loved.get(g).cloned().unwrap_or_default(), found: Vec::new() }).collect();
        std::thread::spawn(move || {
            // waits while a song is being fetched; false: stopped
            let wait = |ms: u64| {
                std::thread::sleep(Duration::from_millis(ms));
                while busy.load(Ordering::SeqCst) && !stop.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(300));
                }
                !stop.load(Ordering::SeqCst)
            };
            let mut sources = sources;
            let (mut calls, mut ok) = (0u32, 0u32);
            for s in sources.iter_mut() {
                // three of the person's songs, not always the same three
                let with_id: Vec<&Track> = s.loved.iter().take(9).filter(|t| t.yt.is_some()).collect();
                let mut seeds: Vec<String> = Vec::new();
                if !with_id.is_empty() {
                    let start = (seed as usize) % with_id.len();
                    seeds = (0..with_id.len().min(3)).filter_map(|i| with_id[(start + i) % with_id.len()].yt.clone()).collect();
                } else if let Some(t) = s.loved.first() {
                    // only files: their song on YouTube Music
                    if !wait(0) {
                        return;
                    }
                    calls += 1;
                    if let Ok(v) = yt::search(&format!("{} {}", t.artist, t.title))
                        && let Some(id) = v.into_iter().find(|f| yt::score(t, f) >= 0.6).and_then(|f| f.yt)
                    {
                        ok += 1;
                        seeds.push(id);
                    }
                }
                for id in seeds {
                    if !wait(if calls == 0 { 0 } else { 800 }) {
                        return;
                    }
                    calls += 1;
                    if let Ok(v) = yt::radio(&id) {
                        ok += 1;
                        s.found.extend(v);
                    }
                }
            }
            let built = (ok > 0).then(|| taste::build(&sources, &owned, seed));
            sender.send(move |h, cx| {
                let Some(app) = with_app(h) else { return };
                app.foryou.asked.1 += calls;
                app.foryou.building = None;
                if stop.load(Ordering::SeqCst) {
                    return;
                }
                match built {
                    Some((rows, mixes)) if !(rows.is_empty() && mixes.is_empty()) => {
                        app.foryou.failed = false;
                        app.foryou.plan = Plan { day, seed, top, rows, mixes, made: crate::library::now(), saved: Default::default() };
                        app.foryou.plan.save();
                        app.foryou_show();
                    }
                    // offline, or too little found: what was there stays; tried again later
                    _ => {
                        app.foryou.failed = true;
                        app.foryou.retry_at = Instant::now() + Duration::from_secs(1800);
                    }
                }
                cx.repaint();
            });
        });
    }

    /// The songs of the rows, in the order shown (what a click on a row plays).
    pub fn foryou_keys(&self) -> Vec<String> {
        if !self.set.foryou {
            return Vec::new();
        }
        self.foryou.plan.rows.iter().flat_map(|r| r.tracks.iter().map(|t| t.key.clone())).collect()
    }

    fn mix(&self, id: &str) -> Option<&taste::Mix> {
        self.foryou.plan.mixes.iter().find(|m| m.id == id)
    }

    pub fn made_title(&self, id: &str) -> String {
        self.made_view(id).map(|v| v.title).unwrap_or_default()
    }

    pub fn made_keys(&self, id: &str) -> Vec<String> {
        self.made_view(id).map(|v| v.tracks.iter().map(|t| t.key.clone()).collect()).unwrap_or_default()
    }

    /// A mix of "For you" as a page.
    pub fn foryou_view(&self, id: &str) -> Option<super::homemix::MadeView> {
        let m = self.mix(id)?;
        Some(super::homemix::MadeView {
            label: tr("Mix for you").into(),
            title: if m.genre.is_empty() { tr("Discoveries").into() } else { fill(tr("{g} mix"), &[&taste::title(&m.genre)]) },
            line: String::new(),
            note: None,
            tracks: m.tracks.clone(),
            saved: self.foryou.plan.saved.get(id).cloned(),
        })
    }

    pub fn open_made(&mut self, id: &str, play: bool, cx: &mut Cx) {
        if play {
            let keys = self.made_keys(id);
            let title = self.made_title(id);
            self.play_list(keys, 0, title, cx);
        } else {
            self.go(View::Made(id.to_string()), cx);
        }
    }

    pub fn foryou_act(&mut self, a: &str, cx: &mut Cx) {
        match a {
            "refresh" => {
                self.foryou.refresh = true;
                self.foryou.retry_at = Instant::now();
            }
            "switch" => {
                self.set.foryou = !self.set.foryou;
                self.settings_changed(cx);
            }
            "save" => {
                let View::Made(id) = self.view.clone() else { return };
                self.save_made(&id, cx);
            }
            _ => {}
        }
        cx.repaint();
    }

    /// The "For you" part of the Search page; returns the bottom.
    pub fn paint_foryou(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, page: Rect) -> f32 {
        if !self.set.foryou {
            return y;
        }
        let p = self.pal.clone();
        let plan_empty = self.foryou.plan.empty();
        let (wanted, learned) = self.foryou.progress;
        let mut y = y;
        // nothing to go on yet: one line; a failure with nothing kept: nothing at all
        let line = if wanted == 0 && plan_empty && self.foryou.loaded {
            Some(tr("Like songs or add them to a playlist: songs and mixes chosen for you will show here.").to_string())
        } else if plan_empty && (self.foryou.failed || !self.foryou.loaded) {
            return y;
        } else if plan_empty {
            Some(fill(tr("Getting to know your music… {a} of {b} songs"), &[&learned.to_string(), &wanted.to_string()]))
        } else {
            None
        };
        y = self.section(c, x, y, w, tr("For you"));
        if !plan_empty {
            // renewing (a small word), or the button to renew
            let r = rect(x + w - 150.0, y - 40.0, 150.0, 30.0);
            if self.foryou.building.is_some() {
                c.text(tr("Updating…"), r, Font::Small, p.t3, Align::Right);
            } else {
                let label = tr("Refresh");
                let bw = c.text_width(label, Font::BodyBold) + 28.0;
                self.pill(c, rect(r.right() - bw, r.y, bw, 32.0), label, false, Hit::ForYou("refresh"));
            }
        }
        if let Some(l) = line {
            c.text_block(&l, rect(x, y - 6.0, w.min(720.0), 44.0), Font::Body, p.t3);
            return y + 50.0;
        }
        // the mixes
        let cards: Vec<Card> = self
            .foryou
            .plan
            .mixes
            .iter()
            .map(|m| Card {
                kind: CardKind::Made(m.id.clone()),
                title: self.made_title(&m.id),
                sub: if m.loved > 0 { tr("Some you love, some new").into() } else { tr("New songs for you").into() },
                cover: m.tracks.iter().find_map(art::source),
            })
            .collect();
        if !cards.is_empty() {
            draw::text(c, tr("Your mixes"), rect(x, y, w, 26.0), 17.0, 700, p.t2, Align::Left);
            y = self.cards_grid(c, x, y + 34.0, w, page, cards, false, false);
        }
        // the rows
        let rows = self.foryou.plan.rows.clone();
        let mut base = 0;
        for r in rows {
            let head = fill(tr("Because you listen to {g}"), &[&taste::inline(&r.genre)]);
            draw::text(c, &head, rect(x, y, w, 26.0), 17.0, 700, p.t2, Align::Left);
            let keys: Vec<String> = r.tracks.iter().map(|t| t.key.clone()).collect();
            y = self.track_rows(c, x, y + 34.0, w, page, &keys, base, false) + 12.0;
            base += keys.len();
        }
        y + 10.0
    }

    /// A made playlist's own page (a mix, a community playlist): like a playlist's, with "Save to my playlists".
    pub fn paint_made(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, page: Rect) -> f32 {
        let p = self.pal.clone();
        let View::Made(id) = self.view.clone() else { return y };
        let Some(m) = self.made_view(&id) else {
            c.text(tr("This mix has been renewed."), rect(x, y, w, 24.0), Font::Body, p.t3, Align::Left);
            return y + 60.0 + self.scroll;
        };
        if id.starts_with("comm:") {
            self.community_match(&id);
        }
        let keys: Vec<String> = m.tracks.iter().map(|t| t.key.clone()).collect();
        let big = 196.0;
        self.made_cover(c, &id, rect(x, y, big, big), 12.0, 400);
        let hx = x + big + 28.0;
        let hw = x + w - hx;
        c.text(&m.label, rect(hx, y + 40.0, hw, 20.0), Font::SmallBold, p.t2, Align::Left);
        let title = m.title.clone();
        let size = [56.0, 46.0, 38.0, 30.0, 24.0].into_iter().find(|s| draw::text_width(c, &title, *s, 800) <= hw).unwrap_or(24.0);
        draw::text(c, &title, rect(hx, y + 60.0, hw, size * 1.4), size, 800, p.t1, Align::Left);
        let total: f64 = m.tracks.iter().map(|t| t.dur).sum();
        let mut sub = fill(tr("{n} songs"), &[&keys.len().to_string()]);
        if total > 0.0 {
            sub.push_str(&format!(" · {}", clock(total)));
        }
        let mut ly = y + 60.0 + size + 14.0;
        if !m.line.is_empty() {
            c.text(&m.line, rect(hx, ly, hw, 20.0), Font::Body, p.t2, Align::Left);
            ly += 24.0;
        }
        c.text(&sub, rect(hx, ly, hw, 20.0), Font::Body, p.t3, Align::Left);
        let mut y = y + big + 24.0;
        if !keys.is_empty() {
            let pb = rect(x, y, 56.0, 56.0);
            let hot = self.hovered(&Hit::PlayAll);
            c.fill_round(if hot { pb.inset(-2.0) } else { pb }, 28.0, p.accent);
            c.icon_fill(&super::draw::ic::PLAY, rect(pb.x + 17.0, pb.y + 16.0, 24.0, 24.0), p.on_accent);
            self.hits.add(pb, Hit::PlayAll);
            self.icon_btn(c, &super::draw::ic::SHUFFLE, rect(x + 72.0, y + 10.0, 36.0, 36.0), Hit::ShuffleAll, if self.set.shuffle { p.accent } else { p.t2 });
            let saved = m.saved.as_ref().is_some_and(|pid| self.lib.playlist(pid).is_some());
            let label = if saved { tr("Open the playlist") } else { tr("Save to my playlists") };
            let bw = c.text_width(label, Font::BodyBold) + 32.0;
            self.pill(c, rect(x + 124.0, y + 10.0, bw, 36.0), label, false, Hit::ForYou("save"));
            self.icon_btn(c, &plume_ui::icons::MORE, rect(x + 136.0 + bw, y + 10.0, 36.0, 36.0), Hit::HeaderMore, p.t2);
            y += 76.0;
        }
        if let Some(n) = &m.note {
            c.text(n, rect(x, y, w, 24.0), Font::Body, p.t3, Align::Left);
            y += 36.0;
        }
        y = self.track_rows(c, x, y, w, page, &keys, 0, true);
        y + self.scroll
    }

    /// The switch in the settings, with what it sends out.
    pub fn foryou_setting(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let p = self.pal.clone();
        let text = tr(
            "Songs and mixes chosen from the genres of your playlists, on the Search page. The titles and artists of the songs of your playlists go to Apple's search to learn their genre, and YouTube Music gives the songs.",
        );
        let h = 92.0;
        let r = rect(x, y, w, h);
        c.text(tr("Suggestions for you"), rect(x, y + 8.0, w * 0.6, 22.0), Font::Body, p.t1, Align::Left);
        c.text_block(text, rect(x, y + 32.0, w - 90.0, 54.0), Font::Small, p.t3);
        if cfg!(feature = "test-hook") {
            // (tests: its height in this language, against its row)
            let text_h = c.text_height(text, w - 90.0, Font::Small);
            self.lay("setting_block", text, rect(x, y + 32.0, w - 90.0, 54.0), text_h);
            self.lay("setting_row", "", r, h);
        }
        let on = self.set.foryou;
        let sw = rect(r.right() - 48.0, r.y + (r.h - 26.0) / 2.0, 48.0, 26.0);
        c.fill_round(sw, 13.0, if on { p.accent } else { p.fill2 });
        let k = if on { sw.right() - 23.0 } else { sw.x + 3.0 };
        c.fill_round(rect(k, sw.y + 3.0, 20.0, 20.0), 10.0, Color::hex(0xffffff));
        self.hits.add(r, Hit::ForYou("switch"));
        c.hline(x, y + h, w, p.line);
        y + h + 1.0
    }
}

/// For the tests: what was learned and made.
#[cfg(feature = "test-hook")]
pub fn state(app: &App) -> serde_json::Value {
    let f = &app.foryou;
    serde_json::json!({
        "on": app.set.foryou,
        "genres": f.genres.songs,
        "asked_apple": f.asked.0,
        "asked_ytm": f.asked.1,
        "looking": f.looking,
        "building": f.building.is_some(),
        "failed": f.failed,
        "progress": [f.progress.0, f.progress.1],
        "day": f.plan.day,
        "top": f.plan.top,
        "rows": f.plan.rows.iter().map(|r| serde_json::json!({ "genre": r.genre, "keys": r.tracks.iter().map(|t| t.key.clone()).collect::<Vec<_>>() })).collect::<Vec<_>>(),
        "mixes": f.plan.mixes.iter().map(|m| serde_json::json!({ "id": m.id, "genre": m.genre, "loved": m.loved, "keys": m.tracks.iter().map(|t| t.key.clone()).collect::<Vec<_>>() })).collect::<Vec<_>>(),
        "saved": f.plan.saved,
    })
}
