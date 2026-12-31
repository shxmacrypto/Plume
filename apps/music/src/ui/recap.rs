//! The Recap page (in the sidebar): what the person listened to this month, this year or since the history began,
//! from the listening history kept on this PC (`crate::history`). Also what feeds that history: the seconds really
//! heard of each song, counted here at each tick and written when the song changes or the window closes. The card
//! to share is drawn in recap_card.rs.

use super::{
    App, Card, CardKind, Hit, draw, recap_card,
    settings_view::{Ctl, SetBtn, SetRow},
};
use crate::{
    art,
    history::{self, History},
    i18n::{fill, filled, tr},
    library::{Track, now},
    recap::{self, Period, Recap},
    taste::{self, Genres, Heard},
};
use plume_ui::{
    Align, Btn, Canvas, Color, Cx, Font, Rect,
    parts::{self, BTN_H},
    rect,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// The song being heard: its id in the player, its key, when it started, the seconds heard so far.
struct Listening {
    id: u64,
    key: String,
    title: String,
    artist: String,
    at: u64,
    heard: f64,
    last: Instant,
}

pub struct RecapState {
    /// Read from its file the first time it is needed.
    pub(super) history: Option<History>,
    pub period: Period,
    listening: Option<Listening>,
    /// The Recap shown: for which period, history length and hour.
    pub(super) made: Option<(Period, usize, u64, Recap)>,
    /// What "For you" learns from the history: for which length and day.
    pub(super) heard: Option<(usize, u64, Heard)>,
    /// The genres learned for "For you", when "For you" has not read them itself.
    pub(super) genres: Option<Genres>,
    /// The last picture saved (for "Show in folder").
    pub saved: Option<PathBuf>,
    /// "Erase" asks a second click within a few seconds.
    erase_armed: Option<Instant>,
}

impl RecapState {
    pub fn new() -> RecapState {
        RecapState { history: None, period: Period::Month, listening: None, made: None, heard: None, genres: None, saved: None, erase_armed: None }
    }

    /// What "For you" learns from the history (None: nothing, as before the history existed).
    pub fn heard(&self) -> Option<&Heard> {
        self.heard.as_ref().map(|h| &h.2)
    }
}

/// The name of a locale Windows knows, for dates in the interface's language.
fn locale() -> &'static str {
    match plume_ui::lang::current().code() {
        "fr" => "fr-FR",
        "es" => "es-ES",
        "de" => "de-DE",
        "it" => "it-IT",
        "pt" => "pt-BR",
        "nl" => "nl-NL",
        "pl" => "pl-PL",
        "tr" => "tr-TR",
        "ja" => "ja-JP",
        "zh" => "zh-CN",
        _ => "en-US",
    }
}

/// A local date written by Windows with a picture like "MMMM yyyy" or "dddd", first letter up.
pub(super) fn date_text(days: i64, picture: &str) -> String {
    use windows::{Win32::Foundation::SYSTEMTIME, Win32::Globalization::GetDateFormatEx, core::HSTRING};
    let (y, m, d) = recap::civil_from_days(days);
    let st = SYSTEMTIME { wYear: y as u16, wMonth: m as u16, wDay: d as u16, wDayOfWeek: ((recap::weekday(days) + 1) % 7) as u16, ..Default::default() };
    let mut buf = [0u16; 128];
    let n = unsafe { GetDateFormatEx(&HSTRING::from(locale()), Default::default(), Some(&st), &HSTRING::from(picture), Some(&mut buf), None) };
    let s = String::from_utf16_lossy(&buf[..(n.max(1) as usize - 1).min(buf.len())]);
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => format!("{y}-{m:02}-{d:02}"),
    }
}

/// "Monday"… in the interface's language (0 Monday).
pub fn day_name(d: u8) -> String {
    // 2026-11-30 was a Monday
    date_text(recap::days_from_civil(2026, 11, 30) + d as i64, "dddd")
}

/// "9 pm" in English, "21 h" in French, "21:00" in the other languages.
pub fn hour_name(h: u8) -> String {
    match plume_ui::lang::current().code() {
        "en" => format!("{} {}", if h.is_multiple_of(12) { 12 } else { h % 12 }, if h < 12 { "am" } else { "pm" }),
        "fr" => format!("{h} h"),
        _ => format!("{h}:00"),
    }
}

/// "12 h 34 min", "25 min".
pub fn duration_text(secs: u64) -> String {
    let (h, m) = (secs / 3600, secs / 60 % 60);
    if h > 0 { filled("{h} h {m} min", &[&h.to_string(), &m.to_string()]) } else { fill(tr("{m} min"), &[&m.to_string()]) }
}

pub(super) fn plays_text(n: usize) -> String {
    if n == 1 { tr("1 play").to_string() } else { fill(tr("{n} plays"), &[&n.to_string()]) }
}

/// Today, as local days since 1970.
pub(super) fn local_today() -> i64 {
    let n = now();
    (n as i64 + history::local_offset(n)).div_euclid(86_400)
}

/// The Pictures folder (Windows' known folder).
fn pictures() -> PathBuf {
    use windows::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_Pictures, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
    };
    unsafe {
        if let Ok(p) = SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None) {
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0 as _));
            if let Some(s) = s {
                return PathBuf::from(s);
            }
        }
    }
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default().join("Pictures")
}

impl App {
    pub(super) fn history(&mut self) -> &mut History {
        let known = self.lib.tracks.keys();
        self.recap.history.get_or_insert_with(|| {
            let mut h = History::load();
            h.complete(known);
            h
        })
    }

    /// Every tick: the seconds of the song playing are counted (not while paused or waiting for the network); a new
    /// song writes the one before into the history.
    pub fn recap_tick(&mut self) {
        let cur = if self.loading.is_none() { self.cur.clone() } else { None };
        let same = matches!((&self.recap.listening, &cur), (Some(l), Some((id, k))) if l.id == *id && l.key == *k);
        if !same {
            self.recap_finish();
            if let Some((id, key)) = cur
                && (self.set.history || self.acc_sends())
            {
                let t = self.lib.tracks.get(&key);
                self.recap.listening = Some(Listening {
                    id,
                    title: t.map(|t| t.title.clone()).unwrap_or_default(),
                    artist: t.map(|t| t.artist.clone()).unwrap_or_default(),
                    key,
                    at: now(),
                    heard: 0.0,
                    last: Instant::now(),
                });
            }
            return;
        }
        let playing = self.st.playing && !self.st.buffering;
        if let Some(l) = &mut self.recap.listening {
            let dt = l.last.elapsed();
            l.last = Instant::now();
            // (a PC asleep for an hour is not an hour heard)
            if playing {
                l.heard += dt.min(Duration::from_secs(1)).as_secs_f64();
            }
        }
    }

    /// The song heard so far goes into the history (from a second heard; nothing when the history is off).
    pub fn recap_finish(&mut self) {
        let Some(l) = self.recap.listening.take() else { return };
        self.acc_heard(l.at, l.heard, &l.key, &l.title, &l.artist);
        if !self.set.history || l.heard < 1.0 {
            return;
        }
        if l.heard >= recap::LISTENED as f64 {
            // (the home's mixes are made again when many songs were listened to)
            self.homemix.added += 1;
        }
        self.history().add(l.at, l.heard.round() as u32, &l.key, &l.title, &l.artist);
    }

    /// Songs whose files were moved have another key (old to new).
    pub(super) fn recap_moved(&mut self, to: &HashMap<String, String>) {
        if let Some(l) = &mut self.recap.listening
            && let Some(n) = to.get(&l.key)
        {
            l.key.clone_from(n);
        }
        self.history().rekey(to);
        self.recap.made = None;
    }

    /// Keeps what "For you" learns from the history up to date (once a day, or when the history grows).
    pub fn recap_heard_update(&mut self) {
        if !self.set.history {
            self.recap.heard = None;
            return;
        }
        let day = now() / 86_400;
        let h = self.history();
        let len = h.plays.len();
        if matches!(&self.recap.heard, Some((l, d, _)) if *l == len && *d == day) {
            return;
        }
        let h = self.recap.history.as_ref().expect("loaded");
        let heard = Heard::from_plays(
            h.plays.iter().map(|p| {
                let s = h.song(p);
                (p.at, p.heard, s.title.as_str(), s.artist.as_str())
            }),
            now(),
        );
        self.recap.heard = Some((len, day, heard));
    }

    /// The Recap of the period chosen (made again when the history grows, and every hour).
    pub fn recap_now(&mut self) -> Recap {
        let period = self.recap.period;
        let len = self.history().plays.len();
        let hour = now() / 3600;
        if let Some((p, l, hh, r)) = &self.recap.made
            && *p == period
            && *l == len
            && *hh == hour
        {
            return r.clone();
        }
        if self.foryou.genres.songs.is_empty() && self.recap.genres.is_none() {
            self.recap.genres = Some(Genres::load());
        }
        let genres = if self.foryou.genres.songs.is_empty() { self.recap.genres.as_ref().expect("loaded") } else { &self.foryou.genres };
        let h = self.recap.history.as_ref().expect("loaded");
        let off = history::local_offset;
        let from = recap::period_start(period, now(), &off);
        let genre = |s: &history::Song| {
            let t = Track { title: s.title.clone(), artist: s.artist.clone(), ..Default::default() };
            genres.songs.get(&taste::ident(&t)).cloned()
        };
        let r = recap::compute(h, from, u64::MAX, &off, &genre);
        self.recap.made = Some((period, len, hour, r.clone()));
        self.rows_for = None;
        r
    }

    /// The top songs of the Recap (what its rows play).
    pub fn recap_keys(&mut self) -> Vec<String> {
        if !self.set.history {
            return Vec::new();
        }
        let r = self.recap_now();
        for s in &r.top_songs {
            self.recap_known(&s.key, &s.title, &s.artist);
        }
        // (then those of the day chosen in the calendar)
        r.top_songs.iter().map(|s| s.key.clone()).chain(self.calendar_keys()).collect()
    }

    /// A song of the history that the library forgot comes back for display.
    pub(super) fn recap_known(&mut self, key: &str, title: &str, artist: &str) {
        if !self.lib.tracks.contains_key(key) {
            let yt = key.strip_prefix("yt:").map(String::from);
            self.lib.tracks.insert(key.into(), Track { key: key.into(), title: title.into(), artist: artist.into(), yt, added: 0, ..Default::default() });
        }
    }

    fn cover_of(&self, key: &str) -> Option<String> {
        self.lib.tracks.get(key).and_then(art::source)
    }

    /// The color of the Recap: the cover of the song listened to most, else the accent.
    fn recap_tint(&mut self, r: &Recap) -> Color {
        let src = r.top_songs.first().and_then(|s| self.cover_of(&s.key));
        if let Some(src) = src {
            self.ensure_palette(&src);
            if let Some(c) = self.palette_of(&src).and_then(|p| p.first().copied()) {
                let c = art::vivid(c);
                return if self.pal.dark { c } else { c.mix(Color::hex(0), 0.25) };
            }
        }
        self.pal.accent
    }

    /// "December 2026", "2026", "All time".
    fn period_label(&self) -> String {
        let today = local_today();
        match self.recap.period {
            Period::Month => date_text(today, "MMMM yyyy"),
            Period::Year => recap::civil_from_days(today).0.to_string(),
            Period::All => tr("All time").to_string(),
        }
    }

    pub fn recap_act(&mut self, a: &str, cx: &mut Cx) {
        match a {
            "month" | "year" | "all" => {
                self.recap.period = Period::parse(a).unwrap_or(Period::Month);
                self.rows_for = None;
            }
            "save" => self.recap_save(cx),
            "before" | "after" | "play_day" => self.calendar_act(a, cx),
            "show" => {
                if let Some(p) = &self.recap.saved {
                    plume_ui::folder::show(p);
                }
            }
            "on" | "history" => {
                self.set.history = a == "on" || !self.set.history;
                if !self.set.history {
                    // (switched off: the song playing is not kept either)
                    self.recap.listening = None;
                }
                self.rows_for = None;
                self.settings_changed(cx);
            }
            "erase" => {
                if self.recap.erase_armed.is_some_and(|t| t.elapsed() < Duration::from_secs(6)) {
                    self.recap.erase_armed = None;
                    if !self.history().erase() {
                        self.say(tr("The listening history could not be erased: another program is using it."), cx);
                        return;
                    }
                    // (the account forgets what this PC had sent; what the others sent does not come back here)
                    self.me_erased();
                    self.recap.listening = None;
                    self.recap.made = None;
                    self.recap.heard = None;
                    self.calendar = Default::default();
                    self.rows_for = None;
                    self.say(tr("Listening history erased"), cx);
                } else {
                    self.recap.erase_armed = Some(Instant::now());
                }
            }
            _ => {}
        }
        cx.repaint();
    }

    /// "Save as picture": where, through Windows' Save dialog (the Pictures folder first), then the picture.
    fn recap_save(&mut self, cx: &mut Cx) {
        let name = crate::library::safe_name(&format!("Plume Music Recap {}.png", self.period_label()));
        let folder = self.recap.saved.as_ref().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_else(pictures);
        let Some(path) = plume_ui::dialogs::save_as_in(self.win.hwnd, tr("Save as picture"), &name, "png", &[(tr("PNG picture"), "*.png")], Some(&folder))
        else {
            return;
        };
        if self.recap_card_to(&path) {
            self.recap.saved = Some(path);
            self.say(tr("Picture saved"), cx);
        } else {
            self.say(tr("Could not save the picture."), cx);
        }
    }

    /// The card (1080 × 1920) written as a PNG file.
    pub fn recap_card_to(&mut self, path: &Path) -> bool {
        let r = self.recap_now();
        if !r.enough() {
            return false;
        }
        let tint = self.recap_tint(&r);
        let songs = r
            .top_songs
            .iter()
            .map(|s| {
                let src = self.cover_of(&s.key);
                // a file's own cover is read now if the page has not shown it yet (nothing goes online for the card:
                // a cover from the network is on it only when it is already in the cache)
                if let Some(src) = src.as_deref().filter(|s| s.starts_with("file:")) {
                    art::fetch(src);
                }
                recap_card::Line { title: s.title.clone(), sub: s.artist.clone(), cover: src.and_then(|src| art::cached(&src)) }
            })
            .collect();
        let data = recap_card::Data {
            heading: tr("My Recap").to_string(),
            period: self.period_label(),
            time: duration_text(r.secs),
            time_label: tr("Time listened").to_string(),
            stats: format!(
                "{}  ·  {}  ·  {}",
                fill(tr("{n} songs"), &[&r.songs.to_string()]),
                fill(tr("{n} artists"), &[&r.artists.to_string()]),
                streak_text(r.streak)
            ),
            artists_label: tr("Top artists").to_string(),
            artists: r.top_artists.iter().map(|a| a.name.clone()).collect(),
            songs_label: tr("Top songs").to_string(),
            songs,
            genre_label: tr("Top genre").to_string(),
            genre: r.genres.first().map(|g| taste::title(&g.0)),
            tint,
        };
        let Some(px) = recap_card::render(&self.gfx, &self.wic, &data) else { return false };
        recap_card::save_png(&self.wic, &px, path)
    }

    // ───────────────────────── the page ─────────────────────────

    /// A tile of the page: glass with the glass, else a card.
    fn recap_tile(&mut self, c: &mut Canvas, r: Rect) {
        self.panel_card(c, r);
    }

    pub fn paint_recap(&mut self, c: &mut Canvas, x: f32, y: f32, w: f32, page: Rect) -> f32 {
        let p = self.pal.clone();
        self.cards.clear();
        let mut y = y;
        self.big_title(c, rect(x, y, w, 44.0), tr("Recap"));
        let title_w = draw::text_width(c, tr("Recap"), 32.0, 800);
        self.lay("recap_title", tr("Recap"), rect(x, y, w, 44.0), title_w);
        // the periods, at the right of the title; under it when the words of both do not fit side by side (measured)
        let periods = [(Period::Month, tr("This month")), (Period::Year, tr("This year")), (Period::All, tr("All time"))];
        let labels = periods.map(|p| p.1);
        let ids = periods.map(|p| Hit::Recap(p.0.id()));
        let all_w = c.choices_w(&labels).min(w);
        let below = x + title_w + 16.0 > x + w - all_w;
        let r = rect(x + w - all_w, if below { y + 52.0 } else { y + 6.0 }, all_w, BTN_H);
        let chosen = periods.iter().position(|p| p.0 == self.recap.period).unwrap_or(0);
        let hot = ids.iter().position(|h| self.hovered(h));
        for ((q, id), label) in c.choices(r, &labels, chosen, hot, &ids).into_iter().zip(ids).zip(labels) {
            self.lay("recap_period", label, q, q.w);
            self.hits.add(q, id);
        }
        y += if below { 60.0 + 46.0 } else { 64.0 };
        if !self.set.history {
            let b = rect(x, y, w.min(720.0), 156.0);
            self.recap_tile(c, b);
            draw::text(c, tr("Listening history is off"), rect(b.x + 28.0, b.y + 22.0, b.w - 56.0, 32.0), 20.0, 700, p.t1, Align::Left);
            c.text_block(
                tr("Your Recap is made from the songs you listen to, kept on this PC only. Turn the history on to start it."),
                rect(b.x + 28.0, b.y + 60.0, b.w - 56.0, 40.0),
                Font::Body,
                p.t2,
            );
            let label = tr("Turn it on");
            let bw = c.btn_w(&Btn::new(label));
            self.pill(c, rect(b.x + 28.0, b.bottom() - 24.0 - BTN_H, bw, BTN_H), label, true, Hit::Recap("on"));
            return y + 180.0 + self.scroll;
        }
        let r = self.recap_now();
        if !r.enough() {
            let b = rect(x, y, w.min(720.0), 170.0);
            self.recap_tile(c, b);
            draw::text(c, tr("Your Recap fills in as you listen"), rect(b.x + 28.0, b.y + 22.0, b.w - 56.0, 32.0), 20.0, 700, p.t1, Align::Left);
            let text = match r.first {
                Some(first) if self.recap.period != Period::All => fill(
                    tr("Not enough songs for this period yet. Your history goes back to {d}: try a longer period, or listen a little."),
                    &[&date_text((first as i64 + history::local_offset(first)).div_euclid(86_400), "d MMMM yyyy")],
                ),
                _ => tr("From now on, each song you listen to counts, on this PC only. After a few songs, your time listened, top artists, songs and genres, the day and hour you listen most and your best streak will show here.")
                    .to_string(),
            };
            c.text_block(&text, rect(b.x + 28.0, b.y + 62.0, b.w - 56.0, 90.0), Font::Body, p.t2);
            return y + 190.0 + self.scroll;
        }
        let tint = self.recap_tint(&r);
        // the time listened, big, with the button to share
        let hero = rect(x, y, w, 168.0);
        self.recap_tile(c, hero);
        draw::rounded(c, hero, parts::CARD_R, |c| draw::gradient_h(c, hero, tint.fade(if p.dark { 0.34 } else { 0.22 }), tint.fade(0.0)));
        let label = format!("{} · {}", tr("Time listened"), self.period_label());
        let save = tr("Save as picture");
        let sw = c.btn_w(&Btn::new(save));
        let show = tr("Show in folder");
        let shw = if self.recap.saved.is_some() { c.btn_w(&Btn::new(show)) } else { 0.0 };
        // what is left of the buttons; in a narrow window or with a long unit the big number gets smaller, never cut
        let room = (hero.w - 26.0 - sw.max(shw) - 24.0 - 16.0).max(120.0);
        let time = duration_text(r.secs);
        let mut size = 54.0;
        while size > 28.0 && draw::text_width(c, &time, size, 800) > room {
            size -= 2.0;
        }
        c.text(&label, rect(hero.x + 28.0, hero.y + 22.0, room, 22.0), Font::SmallBold, p.t2, Align::Left);
        draw::text(c, &time, rect(hero.x + 26.0, hero.y + 48.0, room, 72.0), size, 800, p.t1, Align::Left);
        c.text(&plays_text(r.listens), rect(hero.x + 28.0, hero.y + 122.0, room, 22.0), Font::Body, p.t2, Align::Left);
        let sr = rect(hero.right() - 24.0 - sw, hero.y + 24.0, sw, BTN_H);
        self.pill(c, sr, save, true, Hit::Recap("save"));
        if self.recap.saved.is_some() {
            self.pill(c, rect(hero.right() - 24.0 - shw, sr.bottom() + 10.0, shw, BTN_H), show, false, Hit::Recap("show"));
        }
        y += hero.h + 18.0;
        // the tiles: songs, artists, best streak, when
        let tiles: [(String, String, String); 4] = [
            (tr("Different songs").into(), r.songs.to_string(), String::new()),
            (tr("Different artists").into(), r.artists.to_string(), String::new()),
            (tr("Best streak").into(), streak_text(r.streak), String::new()),
            (
                tr("You listen most").into(),
                r.day.map(day_name).unwrap_or_default(),
                r.hour.map(|h| fill(tr("around {h}"), &[&hour_name(h)])).unwrap_or_default(),
            ),
        ];
        let cols = if w > 760.0 { 4 } else { 2 };
        let gap = 14.0;
        let tw = (w - gap * (cols as f32 - 1.0)) / cols as f32;
        for (i, (label, value, sub)) in tiles.iter().enumerate() {
            let t = rect(x + (i % cols) as f32 * (tw + gap), y + (i / cols) as f32 * (110.0 + gap), tw, 110.0);
            self.recap_tile(c, t);
            c.text(label, rect(t.x + 18.0, t.y + 14.0, t.w - 36.0, 20.0), Font::Small, p.t3, Align::Left);
            draw::text(c, value, rect(t.x + 18.0, t.y + 38.0, t.w - 36.0, 40.0), 28.0, 800, if i == 2 { tint } else { p.t1 }, Align::Left);
            if !sub.is_empty() {
                c.text(sub, rect(t.x + 18.0, t.y + 80.0, t.w - 36.0, 20.0), Font::Small, p.t2, Align::Left);
            }
        }
        y += tiles.len().div_ceil(cols) as f32 * (110.0 + gap) + 14.0;
        // the top artists (a click opens the artist)
        let artists: Vec<Card> = r
            .top_artists
            .iter()
            .map(|a| Card { kind: CardKind::Artist(a.name.clone()), title: a.name.clone(), sub: plays_text(a.plays), cover: self.cover_of(&a.song) })
            .collect();
        y = self.section(c, x, y, w, tr("Top artists"));
        y = self.cards_grid(c, x, y, w, page, artists, true, true);
        // the top songs (a click plays them)
        y = self.section(c, x, y, w, tr("Top songs"));
        self.refresh_rows();
        let top = r.top_songs.len().min(self.rows.len());
        let keys = self.rows[..top].to_vec();
        y = self.track_rows(c, x, y, w, page, &keys, 0, true) + 16.0;
        y = self.paint_calendar(c, x, y, w, page, tint, top) + 6.0;
        // the genres
        y = self.section(c, x, y, w, tr("Top genres"));
        if r.genres.is_empty() {
            c.text_block(tr("Genres show once For you has learned the genres of your songs."), rect(x, y - 6.0, w.min(720.0), 44.0), Font::Body, p.t3);
            y += 50.0;
        } else {
            let bw = w.min(720.0);
            for (g, share) in &r.genres {
                c.text(&taste::title(g), rect(x, y, 220.0, 30.0), Font::BodyBold, p.t1, Align::Left);
                let bar = rect(x + 230.0, y + 10.0, bw - 300.0, 10.0);
                c.fill_round(bar, 5.0, p.fill2);
                let k = c.ease_from(&("genre", g), 0, 0.0, *share, 0.5);
                c.fill_round(rect(bar.x, bar.y, (bar.w * k).max(10.0), bar.h), 5.0, tint);
                c.text(&format!("{:.0} %", share * 100.0), rect(bar.right() + 10.0, y, 60.0, 30.0), Font::Small, p.t2, Align::Right);
                y += 40.0;
            }
        }
        y + 20.0 + self.scroll
    }

    /// The settings, under "Suggestions for you": the switch, the sentence saying where it stays, and Erase.
    pub fn history_settings(&mut self) -> [SetRow; 2] {
        let n = self.history().plays.len();
        let sub = if n == 1 { tr("1 song kept").to_string() } else { fill(tr("{n} songs kept"), &[&n.to_string()]) };
        let armed = self.recap.erase_armed.is_some_and(|t| t.elapsed() < Duration::from_secs(6));
        let erase = SetBtn { danger: armed, ..SetBtn::new(if armed { tr("Erase for good?") } else { tr("Erase") }, Hit::Recap("erase")) };
        [
            SetRow::new(
                tr("Listening history"),
                if self.me_shares() && self.acc_sends() {
                    tr("The songs you listen to, for your Recap and For you. Your Plume account and ListenBrainz have them too: you switched that on.")
                } else if self.me_shares() {
                    tr("The songs you listen to, for your Recap and For you. Your Plume account has them too: you switched that on there.")
                } else if self.acc_sends() {
                    tr(
                        "The songs you listen to, for your Recap and For you. It stays on this PC. ListenBrainz gets each song too: you switched that on in Accounts.",
                    )
                } else {
                    tr("The songs you listen to, for your Recap and For you. It stays on this PC and is never sent anywhere.")
                },
                Ctl::Toggle(Hit::Recap("history"), self.set.history),
            ),
            SetRow::new(tr("Erase the listening history"), sub, Ctl::Buttons(vec![erase])),
        ]
    }
}

fn streak_text(days: u32) -> String {
    if days == 1 { tr("1 day").to_string() } else { fill(tr("{n} days"), &[&days.to_string()]) }
}

/// For the tests: the history and the Recap of a period, or the card saved where the test says.
#[cfg(feature = "test-hook")]
pub fn hook(app: &mut App, cmd: &serde_json::Value, cx: &mut Cx) -> serde_json::Value {
    use serde_json::json;
    if cmd["reload"].as_bool() == Some(true) {
        app.recap.history = None;
        app.recap.made = None;
        app.recap.heard = None;
        app.recap.genres = None;
        app.calendar = Default::default();
    }
    if let Some(p) = cmd["period"].as_str().and_then(Period::parse) {
        app.recap.period = p;
        app.rows_for = None;
    }
    cx.repaint();
    if !cmd["calendar"].is_null() {
        return super::calendar::hook(app, &cmd["calendar"], cx);
    }
    if let Some(path) = cmd["card"].as_str() {
        let t0 = Instant::now();
        let ok = app.recap_card_to(Path::new(path));
        return json!({ "saved": ok, "ms": t0.elapsed().as_millis() as u64 });
    }
    let r = app.recap_now();
    app.recap_heard_update();
    let n = app.history().plays.len();
    let off = history::local_offset(now());
    json!({
        "on": app.set.history,
        "count": n,
        "period": app.recap.period.id(),
        "from": recap::period_start(app.recap.period, now(), &history::local_offset),
        "offset": off,
        "secs": r.secs,
        "listens": r.listens,
        "songs": r.songs,
        "artists": r.artists,
        "top_artists": r.top_artists.iter().map(|a| json!({ "name": a.name, "plays": a.plays, "secs": a.secs })).collect::<Vec<_>>(),
        "top_songs": r.top_songs.iter().map(|s| json!({ "key": s.key, "title": s.title, "plays": s.plays })).collect::<Vec<_>>(),
        "genres": r.genres,
        "day": r.day,
        "hour": r.hour,
        "streak": r.streak,
        "enough": r.enough(),
        "time_text": duration_text(r.secs),
        "listening": app.recap.listening.as_ref().map(|l| json!({ "key": l.key, "heard": l.heard })),
        "heard_songs": app.recap.heard().map(|h| h.songs.len()),
        "saved": app.recap.saved,
    })
}
