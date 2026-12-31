//! The home's mixes made for the person (homemix.rs makes them): shown at once from homemix.json, made again once a
//! day and when the history has grown a lot, on a thread below normal priority that waits while a song is being
//! fetched. Also what the pages of made playlists share: the home's mixes, the community playlists and the mixes of
//! "For you" open as one kind of page (`made_view`).

use super::{App, Card, CardKind, View, with_app};
use crate::{
    art,
    homemix::{self, HomeMix, Input, Kind, Saved},
    i18n::{fill, tr},
    library::Track,
    taste,
};
use plume_ui::{Canvas, Cx, Font, Rect, rect};
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub struct HomeMixes {
    pub saved: Saved,
    pub loaded: bool,
    /// The mixes being made: set to stop them.
    pub building: Option<Arc<AtomicBool>>,
    /// A song is being fetched for playback: the maker waits.
    busy: Arc<AtomicBool>,
    check_at: Instant,
    /// Songs listened to (written into the history) since the mixes were made.
    pub added: usize,
    /// For the tests: seconds added to the clock, mixes made, and how long the last one took.
    pub shift: i64,
    pub builds: u32,
    pub took_ms: u64,
    /// For the tests: radios asked by the last making.
    pub asked: usize,
    /// For the tests: when the kept mixes were read, and first drawn on the home.
    pub loaded_at: Option<Instant>,
    pub shown_at: Option<Instant>,
}

impl HomeMixes {
    pub fn new() -> HomeMixes {
        HomeMixes {
            saved: Saved::default(),
            loaded: false,
            building: None,
            busy: Arc::new(AtomicBool::new(false)),
            check_at: Instant::now() + Duration::from_secs(3),
            added: 0,
            shift: 0,
            builds: 0,
            took_ms: 0,
            asked: 0,
            loaded_at: None,
            shown_at: None,
        }
    }
}

/// The page of a made playlist: what its header says and its songs.
pub struct MadeView {
    /// "Mix for you", "Community playlist".
    pub label: String,
    pub title: String,
    /// The line under the title (a description, a signature), and a note (songs still being looked for).
    pub line: String,
    pub note: Option<String>,
    pub tracks: Vec<Track>,
    /// Already saved as this playlist of the person.
    pub saved: Option<String>,
}

/// Now, as the mixes see it (a test may move the clock).
fn clock(shift: i64) -> u64 {
    (crate::library::now() as i64 + shift).max(0) as u64
}

/// The local day of a moment.
fn local_day(at: u64) -> i64 {
    (at as i64 + crate::history::local_offset(at)).div_euclid(86_400)
}

/// Radios may be asked (a test window asks only the fake YouTube Music it is given).
fn radios_allowed() -> bool {
    #[cfg(feature = "test-hook")]
    if std::env::var_os("PLUME_MUSIC_TEST_PORT").is_some() && std::env::var_os("PLUME_MUSIC_YTM").is_none() {
        return false;
    }
    true
}

impl App {
    /// At launch: the mixes kept from last time, read on another thread.
    pub fn homemix_load(&mut self) {
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let saved = Saved::load();
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.homemix.saved = saved;
                    app.homemix.loaded = true;
                    app.homemix.loaded_at = Some(Instant::now());
                    app.homemix_show();
                    if app.view == View::Home {
                        cx.repaint();
                    }
                }
            });
        });
    }

    /// The songs of the mixes become known to the window (for display; kept only if the person keeps them).
    fn homemix_show(&mut self) {
        for t in self.homemix.saved.mixes.iter().flat_map(|m| &m.tracks) {
            if !self.lib.tracks.contains_key(&t.key) {
                self.lib.tracks.insert(t.key.clone(), Track { added: 0, ..t.clone() });
            }
        }
        self.rows_for = None;
    }

    /// Every tick: new mixes when they are due (never while a song is being fetched).
    pub fn homemix_tick(&mut self) {
        let fetching = self.loading.is_some();
        self.homemix.busy.store(fetching, Ordering::SeqCst);
        let now = Instant::now();
        if !self.homemix.loaded || self.homemix.building.is_some() || fetching || now < self.homemix.check_at {
            return;
        }
        self.homemix.check_at = now + Duration::from_secs(5);
        let at = clock(self.homemix.shift);
        let s = &self.homemix.saved;
        if homemix::due(s, local_day(at), s.heard + self.homemix.added, at) {
            self.homemix_build(at);
        }
    }

    fn homemix_build(&mut self, now: u64) {
        let stop = Arc::new(AtomicBool::new(false));
        self.homemix.building = Some(stop.clone());
        let in_pl: std::collections::HashSet<&str> =
            self.lib.playlists.iter().filter(|p| p.smart.is_none()).flat_map(|p| p.tracks.iter().map(|k| k.as_str())).collect();
        let tracks: HashMap<String, Track> = self
            .lib
            .tracks
            .iter()
            .filter(|(k, t)| t.added != 0 || t.plays > 0 || t.liked || in_pl.contains(k.as_str()))
            .map(|(k, t)| (k.clone(), t.clone()))
            .collect();
        let mut input = Input {
            now,
            listens: Vec::new(),
            tracks,
            playlists: self.lib.playlists.iter().filter(|p| p.smart.is_none()).map(|p| p.tracks.clone()).collect(),
            genres: self.foryou.genres.songs.clone(),
            clean: self.set.want_explicit() == Some(false),
        };
        let history = self.set.history;
        let before = self.homemix.saved.clone();
        let day = local_day(now);
        let busy = self.homemix.busy.clone();
        let net = radios_allowed();
        let sender = self.win.sender();
        std::thread::spawn(move || {
            crate::viz::quietly();
            let t0 = Instant::now();
            let wait = |ms: u64| {
                std::thread::sleep(Duration::from_millis(ms));
                while busy.load(Ordering::SeqCst) && !stop.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(300));
                }
                !stop.load(Ordering::SeqCst)
            };
            let mut heard = 0;
            let mut asked = 0;
            if history {
                let h = crate::history::History::load();
                heard = h.plays.len();
                input.listens = h
                    .plays
                    .iter()
                    .map(|p| {
                        let s = h.song(p);
                        (p.at, p.heard, s.key.clone(), s.title.clone(), s.artist.clone())
                    })
                    .collect();
            }
            if input.genres.is_empty() {
                input.genres = taste::Genres::load().songs;
            }
            let seed = (day as u64).wrapping_mul(7919);
            let mut made = Saved { day, made: now, heard, seed, ..Default::default() };
            if homemix::enough(&input) {
                let plan = homemix::plan(&input);
                let mut found = HashMap::new();
                asked = if net { plan.seeds.len() } else { 0 };
                if net {
                    for (i, id) in plan.seeds.iter().enumerate() {
                        if !wait(if i == 0 { 0 } else { 800 }) {
                            return;
                        }
                        if let Ok(v) = crate::yt::radio(id) {
                            found.insert(id.clone(), v);
                        }
                    }
                }
                made.mixes = homemix::build(&input, &plan, &found, seed);
                // offline: yesterday's new songs stay rather than none
                if found.is_empty()
                    && !made.mixes.iter().any(|m| m.kind == Kind::New)
                    && let Some(old) = before.mixes.iter().find(|m| m.kind == Kind::New)
                {
                    made.mixes.push(old.clone());
                }
            }
            if !wait(0) {
                return;
            }
            made.save();
            let took = t0.elapsed().as_millis() as u64;
            sender.send(move |h, cx| {
                let Some(app) = with_app(h) else { return };
                app.homemix.building = None;
                app.homemix.added = 0;
                app.homemix.builds += 1;
                app.homemix.took_ms = took;
                app.homemix.asked = asked;
                app.homemix.saved = made;
                app.homemix_show();
                if matches!(app.view, View::Home | View::Made(_)) {
                    cx.repaint();
                }
            });
        });
    }

    fn home_mix(&self, id: &str) -> Option<&HomeMix> {
        self.homemix.saved.mixes.iter().find(|m| m.id == id)
    }

    pub fn home_mix_title(m: &HomeMix) -> String {
        match &m.kind {
            Kind::Around(a) => fill(tr("Around {a}"), &[a]),
            Kind::Lately => tr("Played a lot lately").into(),
            Kind::Lost => tr("Not heard in a while").into(),
            Kind::New => tr("New to you").into(),
            Kind::Genre(g) => fill(tr("{g} you love"), &[&taste::title(g)]),
        }
    }

    fn home_mix_line(m: &HomeMix) -> String {
        match &m.kind {
            Kind::Around(lead) => {
                // (the others: the lead is in the title)
                let others: Vec<&str> = m.artists.iter().filter(|x| !x.eq_ignore_ascii_case(lead)).map(|x| x.as_str()).take(2).collect();
                if others.is_empty() { tr("Their songs, and songs like them").into() } else { fill(tr("With {a}"), &[&others.join(", ")]) }
            }
            Kind::Lately => tr("The songs you come back to these days").into(),
            Kind::Lost => tr("Songs you loved, not played for a while").into(),
            Kind::New => tr("Songs you have never played, close to your taste").into(),
            Kind::Genre(_) => tr("Your favourites of this genre").into(),
        }
    }

    /// The covers of a made playlist's card: up to four different ones (a mosaic), else one.
    pub fn made_covers(&self, id: &str) -> Vec<String> {
        // (drawn at every image: a home mix's songs are not copied)
        let made;
        let tracks: &[Track] = match self.home_mix(id) {
            Some(m) => &m.tracks,
            None => {
                made = self.made_view(id).map(|v| v.tracks).unwrap_or_default();
                &made
            }
        };
        let mut out: Vec<String> = Vec::new();
        for t in tracks.iter().filter(|t| self.set.allows(t)) {
            if let Some(s) = art::source(t)
                && !out.contains(&s)
            {
                out.push(s);
                if out.len() == 4 {
                    break;
                }
            }
        }
        if out.len() < 4 {
            out.truncate(1);
        }
        out
    }

    /// A made playlist's cover: four of its songs' covers, or one.
    pub fn made_cover(&mut self, c: &mut Canvas, id: &str, r: Rect, radius: f32, px: u32) {
        let covers = self.made_covers(id);
        if covers.len() == 4 {
            let (hw, hh) = (r.w / 2.0, r.h / 2.0);
            super::draw::rounded(c, r, radius, |c| {
                for (i, s) in covers.iter().enumerate() {
                    let q = rect(r.x + (i % 2) as f32 * hw, r.y + (i / 2) as f32 * hh, hw, hh);
                    self.cover(c, Some(s), q, 0.0, px / 2);
                }
            });
        } else {
            self.cover(c, covers.first().map(|s| s.as_str()), r, radius, px);
        }
    }

    /// The home's row of mixes; returns the bottom.
    pub fn paint_home_mixes(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, page: Rect, first_run: bool) -> f32 {
        let mixes = self.homemix.saved.mixes.clone();
        if mixes.is_empty() {
            // a new person: an honest line, not empty boxes (nothing at all on the very first launch: the welcome box)
            if self.homemix.saved.made > 0 && !first_run {
                let y = self.section(c, x, y, w, tr("Your mixes"));
                let p = self.pal.clone();
                c.text_block(tr("Mixes made for you come after a few days of listening."), rect(x, y - 6.0, w.min(720.0), 44.0), Font::Body, p.t3);
                return y + 44.0;
            }
            return y;
        }
        if self.homemix.shown_at.is_none() {
            self.homemix.shown_at = Some(Instant::now());
        }
        // (made before "Allow explicit songs" was switched off: they follow it too)
        let cards: Vec<Card> = mixes
            .iter()
            .filter(|m| m.tracks.iter().any(|t| self.set.allows(t)))
            .map(|m| Card {
                kind: CardKind::Made(m.id.clone()),
                title: Self::home_mix_title(m),
                sub: Self::home_mix_line(m),
                cover: m.tracks.iter().filter(|t| self.set.allows(t)).find_map(art::source),
            })
            .collect();
        if cards.is_empty() {
            return y;
        }
        let y = self.section(c, x, y, w, tr("Your mixes"));
        self.cards_grid(c, x, y, w, page, cards, true, false)
    }

    /// The page of a made playlist (a home mix, a community playlist, a mix of "For you").
    pub fn made_view(&self, id: &str) -> Option<MadeView> {
        if id.starts_with("home:") {
            let m = self.home_mix(id)?;
            return Some(MadeView {
                label: tr("Mix for you").into(),
                title: Self::home_mix_title(m),
                line: Self::home_mix_line(m),
                note: None,
                tracks: m.tracks.iter().filter(|t| self.set.allows(t)).cloned().collect(),
                saved: self.homemix.saved.saved.get(id).cloned(),
            });
        }
        if let Some(cid) = id.strip_prefix("comm:") {
            return self.community_view(cid);
        }
        self.foryou_view(id)
    }

    /// "Save to my playlists" on a made playlist's page (again: opens the copy).
    pub fn save_made(&mut self, id: &str, cx: &mut Cx) {
        let Some(v) = self.made_view(id) else { return };
        if let Some(pid) = v.saved.filter(|p| self.lib.playlist(p).is_some()) {
            self.go(View::Playlist(pid), cx);
            return;
        }
        let pid = self.lib.new_playlist(&v.title);
        let keys: Vec<String> = v.tracks.into_iter().map(|t| self.lib.upsert(t)).collect();
        if let Some(p) = self.lib.playlist_mut(&pid) {
            p.tracks = keys;
        }
        self.lib.save();
        if id.starts_with("home:") {
            self.homemix.saved.saved.insert(id.to_string(), pid);
            self.homemix.saved.save();
        } else if let Some(cid) = id.strip_prefix("comm:") {
            self.community.cache.saved.insert(cid.to_string(), pid);
            self.community.cache.save();
        } else {
            self.foryou.plan.saved.insert(id.to_string(), pid);
            self.foryou.plan.save();
        }
        self.rows_for = None;
        self.say(tr("Saved to your playlists"), cx);
    }
}

/// For the tests: the mixes, and moving the clock ({"shift": seconds}) or asking for new ones ({"check": true}).
#[cfg(feature = "test-hook")]
pub fn hook(app: &mut App, cmd: &serde_json::Value) -> serde_json::Value {
    use serde_json::json;
    if let Some(s) = cmd["shift"].as_i64() {
        app.homemix.shift = s;
    }
    if cmd["check"].as_bool() == Some(true) {
        app.homemix.check_at = Instant::now();
    }
    let s = &app.homemix.saved;
    json!({
        "loaded": app.homemix.loaded,
        "building": app.homemix.building.is_some(),
        "builds": app.homemix.builds,
        "took_ms": app.homemix.took_ms,
        // (ms since the window was made)
        "loaded_ms": app.homemix.loaded_at.map(|t| t.duration_since(app.t0).as_millis() as u64),
        "shown_ms": app.homemix.shown_at.map(|t| t.duration_since(app.t0).as_millis() as u64),
        "added": app.homemix.added,
        "asked": app.homemix.asked,
        "day": s.day,
        "made": s.made,
        "heard": s.heard,
        "today": local_day(clock(app.homemix.shift)),
        "mixes": s.mixes.iter().map(|m| json!({
            "id": m.id, "title": App::home_mix_title(m), "line": App::home_mix_line(m),
            "keys": m.tracks.iter().map(|t| t.key.clone()).collect::<Vec<_>>(),
            "explicit": m.tracks.iter().filter(|t| t.explicit).count(),
            "covers": app.made_covers(&m.id).len(),
        })).collect::<Vec<_>>(),
    })
}
