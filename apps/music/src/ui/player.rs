//! Playing: the queue, shuffle and repeat, the next song prepared ahead (gapless and crossfade, and no wait between
//! two YouTube songs), autoplay of similar songs when the queue ends, lyrics and animated cover of the song playing.

use super::{App, Panel, with_app};
use crate::{
    art,
    audio::{Cmd, Note, Spec},
    i18n::{fill, tr},
    library::{Track, data_dir},
    yt,
};
use plume_ui::Cx;
use serde_json::json;

/// Gapless playback switched off: the silence between two songs (seconds), as between the tracks of a CD. Not with a
/// crossfade (the songs then overlap).
pub const PAUSE: f32 = 2.0;

/// The file of a song once it is whole: a song of the web is still coming in when it starts to play.
pub(super) fn whole_file(t: &Track) -> Option<std::path::PathBuf> {
    if t.local() {
        return t.path.clone();
    }
    for _ in 0..60 {
        if let Some(p) = yt::cached(t) {
            return Some(p);
        }
        // (skipped meanwhile: nobody waits for it)
        if !crate::wave::wanted(&t.key) {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
    None
}

impl App {
    /// Plays `keys` from `start` (the page's songs, an album, a playlist…).
    pub fn play_list(&mut self, keys: Vec<String>, start: usize, context: String, cx: &mut Cx) {
        if keys.is_empty() {
            return;
        }
        if self.in_jam() {
            self.jam_play_list(&keys, start, cx);
            return;
        }
        self.queue = keys;
        // (songs taken out of the queue before belong to that one)
        self.undos.retain(|u| !matches!(u, super::order::Undo::Queue { .. }));
        self.qpos = start.min(self.queue.len() - 1);
        self.unshuffled = None;
        self.context = context;
        self.queue_from = None;
        if self.set.shuffle {
            // the song asked for first, then every other one mixed after it (none left before it, never heard)
            self.unshuffled = Some(self.queue.clone());
            self.queue.swap(0, self.qpos);
            self.qpos = 0;
            self.shuffle_rest(false);
        }
        self.play_at(self.qpos, cx);
    }

    /// More files of the selection that was just opened: they join the queue in the order of their names, the one that
    /// came first goes on playing.
    pub(super) fn open_more(&mut self, keys: Vec<String>, cx: &mut Cx) {
        let new: Vec<String> = keys.into_iter().filter(|k| !self.queue.contains(k)).collect();
        if let Some(u) = &mut self.unshuffled {
            u.extend(new.iter().cloned());
        }
        self.queue.extend(new);
        if self.set.shuffle {
            self.shuffle_rest(false);
        } else {
            let path = |k: &String| self.lib.tracks.get(k).and_then(|t| t.path.clone()).unwrap_or_default();
            self.queue[self.qpos + 1..].sort_by_cached_key(|k| Named(path(k)));
        }
        self.queue_dirty = true;
        self.prepare_next();
        cx.repaint();
    }

    /// Double-click (or play button) on a row of the current page.
    pub fn play_rows(&mut self, i: usize, cx: &mut Cx) {
        match self.view.clone() {
            // a song asked for in a search: it, then songs like it
            super::View::Search if !self.query.trim().is_empty() => return self.play_search(i, cx),
            // an artist's page: the list the row is in
            super::View::Artist(v) => {
                let (keys, start) = self.artist_section_of(&v, i);
                let ctx = self.page_title();
                return self.play_list(keys, start, ctx, cx);
            }
            _ => {}
        }
        let (rows, i) = match self.page_keys() {
            _ if self.view == super::View::Recap => self.recap_playing(i),
            _ if self.list_name().is_some() => self.rows_playing(i),
            rows => (rows, i),
        };
        if rows.is_empty() {
            return;
        }
        let ctx = self.page_title();
        self.play_list(rows, i, ctx, cx);
        self.queue_is_page();
    }

    /// The queue just started is the playlist of the page: it follows its order.
    pub fn queue_is_page(&mut self) {
        if let super::View::Playlist(id) = &self.view
            && self.sorting() == crate::order::Sort::Own
        {
            self.queue_from = Some(id.clone());
        }
    }

    /// Mixes what comes after the current song (Fisher–Yates on the indexes, with Windows' random numbers).
    fn shuffle_rest(&mut self, all: bool) {
        if self.unshuffled.is_none() {
            self.unshuffled = Some(self.queue.clone());
        }
        let from = if all { 0 } else { self.qpos + 1 };
        let n = self.queue.len();
        if n <= from + 1 {
            return;
        }
        let mut seed = [0u8; 8];
        let _ = getrandom_fill(&mut seed);
        let mut x = u64::from_le_bytes(seed) | 1;
        for i in (from + 1..n).rev() {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let j = from + (x % (i - from + 1) as u64) as usize;
            self.queue.swap(i, j);
        }
    }

    pub fn toggle_shuffle(&mut self, cx: &mut Cx) {
        if self.in_jam() {
            self.say(tr("Shuffle and repeat are off in a Jam."), cx);
            return;
        }
        self.set.shuffle = !self.set.shuffle;
        let cur = self.queue.get(self.qpos).cloned();
        if self.set.shuffle {
            // (the order to go back to: the queue as it is now, before the current song is moved to the front)
            self.unshuffled = Some(self.queue.clone());
            // the current song stays first, the rest is mixed
            if cur.is_some() {
                let i = self.qpos;
                self.queue.swap(0, i);
                self.qpos = 0;
            }
            self.shuffle_rest(false);
        } else if let Some(orig) = self.unshuffled.take() {
            // the order before, without the songs taken out meanwhile; those queued meanwhile (by hand, by autoplay)
            // stay, after the others
            self.queue = crate::order::in_order_of(&self.queue, &orig);
            self.qpos = cur.and_then(|c| self.queue.iter().position(|k| *k == c)).unwrap_or(0);
        }
        self.set.save();
        self.prepare_next();
        cx.repaint();
    }

    pub fn cycle_repeat(&mut self, cx: &mut Cx) {
        if self.in_jam() {
            self.say(tr("Shuffle and repeat are off in a Jam."), cx);
            return;
        }
        self.set.repeat = (self.set.repeat + 1) % 3;
        self.set.save();
        self.prepare_next();
        cx.repaint();
    }

    /// Starts the song at `i` of the queue (fetching its sound first if it comes from YouTube or SoundCloud).
    pub fn play_at(&mut self, i: usize, cx: &mut Cx) {
        self.play_from(i, 0.0, cx);
    }

    /// The same, from this place of the song (seconds).
    pub(super) fn play_from(&mut self, i: usize, at: f64, cx: &mut Cx) {
        if self.in_jam() {
            self.jam_go(i, cx);
            return;
        }
        let Some(key) = self.queue.get(i).cloned() else { return };
        self.qpos = i;
        // (brought from another service, its sound not found yet)
        if self.acc_play(i, at, cx) {
            return;
        }
        let Some(t) = self.lib.tracks.get(&key).cloned().filter(|t| t.playable()) else {
            // a file that is not there any more (a drive unplugged, a file moved) and nothing to stream it from: said,
            // and the next song that can play (never yt-dlp asked for, never one call per missing song). A song the
            // library does not know any more: the same, nothing to say of it
            if let Some(t) = self.lib.tracks.get(&key) {
                self.say(fill(tr("File not found: {s}"), &[&t.title]), cx);
            }
            let next = (i + 1..self.queue.len()).find(|j| self.startable(&self.queue[*j]));
            if let Some(j) = next {
                self.play_at(j, cx);
            } else if self.cur.is_none() && self.loading.is_none() {
                // (its place is kept for the next Play: the drive may be back)
                self.resume = Some((key, at));
                self.update_smtc();
            }
            return;
        };
        self.load_gen += 1;
        let g = self.load_gen;
        self.trouble.wait = None;
        self.resume = None;
        self.queue_over = false;
        self.start_pos = at;
        self.st.pos = at;
        // (a crossfade on screen stops here: the song asked for comes at once, its words and video if they were ready)
        self.cross_cancel();
        self.loading = Some(key.clone());
        self.prepared = None;
        self.engine.send(Cmd::Next(None));
        self.on_track_change(&t, cx);
        if t.local() {
            let id = self.new_id();
            let spec = Spec { id, path: t.path.clone().unwrap(), growth: None, gain_db: self.gain(&t), start_at: at };
            self.cur = Some((id, key));
            self.loading = None;
            self.engine.send(Cmd::Load(spec, true));
            self.after_start(cx);
            return;
        }
        if !yt::can_fetch(&t) {
            self.loading = None;
            // (it is on its way, or the person installs it from here: this song starts when it is there)
            self.tools_then = Some(i);
            self.resume = Some((key, at));
            self.modal = Some(super::Modal::Tools);
            cx.repaint();
            return;
        }
        let sender = self.win.sender();
        // how loud it is, asked at the same time as its sound (usually there before it)
        self.level_early(&t);
        std::thread::spawn(move || {
            let asked = std::time::Instant::now();
            let r = yt::fetch_now(&t);
            // (no sound: is it this song, or the network?)
            let online = r.is_ok() || yt::reachable(&t);
            crate::clip::log(format!("play {}: sound fetched in {:.2}s", t.key, asked.elapsed().as_secs_f64()));
            sender.send(move |h, cx| {
                let Some(app) = with_app(h) else { return };
                if app.load_gen != g {
                    return; // another song was asked in the meantime
                }
                match r {
                    Ok((path, growth)) => {
                        let id = app.new_id();
                        let done = growth.done.load(std::sync::atomic::Ordering::Acquire);
                        let gain_db = app.gain(&t);
                        let spec = Spec { id, path, growth: (!done).then_some(growth), gain_db, start_at: app.start_pos };
                        app.cur = Some((id, key));
                        app.loading = None;
                        app.engine.send(Cmd::Load(spec, true));
                        app.after_start(cx);
                    }
                    // YouTube itself could not be asked, and yt-dlp is not there: this song starts when it is
                    Err(e) if e == yt::NO_YTDLP && online => {
                        app.loading = None;
                        app.tools_then = Some(i);
                        app.resume = Some((key, app.start_pos));
                        app.modal = Some(super::Modal::Tools);
                    }
                    // the next one, unless the network is away or every song fails
                    Err(e) => {
                        let at = app.start_pos;
                        app.song_failed(key, at, &e, online, false, cx);
                    }
                }
                cx.repaint();
            });
        });
        cx.repaint();
    }

    pub(super) fn new_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    pub fn gain(&self, t: &Track) -> f32 {
        if !self.set.normalize {
            return 0.0;
        }
        let youtube = || crate::direct::known_loudness(t.yt.as_deref()?).and_then(crate::loud::from_youtube);
        t.level.or_else(youtube).or_else(|| t.gain.map(crate::loud::from_replaygain)).unwrap_or(0.0)
    }

    /// Asks YouTube how loud this song is, when nothing says it yet.
    pub(super) fn level_early(&self, t: &Track) {
        if let Some(yt) = t.yt.clone().filter(|_| self.set.normalize && t.level.is_none() && t.gain.is_none()) {
            std::thread::spawn(move || crate::direct::loudness(&yt));
        }
    }

    /// Finds how loud a song that plays (or is prepared to play next) is, when nothing says it yet: YouTube's own
    /// figure, else measured once its whole sound is here. The engine then corrects it; when the song has been heard
    /// for a while already, only the next time.
    pub(super) fn level_find(&self, t: &Track) {
        if !self.set.normalize || t.level.is_some() || t.gain.is_some() {
            return;
        }
        // (one song at a time; a file that cannot be measured stays here, not read again and again)
        static ASKED: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<String>>> = std::sync::LazyLock::new(Default::default);
        if !ASKED.lock().unwrap_or_else(|e| e.into_inner()).insert(t.key.clone()) {
            return;
        }
        crate::wave::want_too(&t.key);
        let (t, sender) = (t.clone(), self.win.sender());
        std::thread::spawn(move || {
            let said = t.yt.as_deref().and_then(crate::direct::loudness).and_then(crate::loud::from_youtube);
            let (mut unreadable, mut tempo) = (false, None);
            let level = said.or_else(|| {
                let file = whole_file(&t)?;
                // (the same reading gives the shape of the song)
                let found = crate::wave::of(&t, &file, || crate::wave::wanted(&t.key)).and_then(|s| {
                    tempo = Some((s.bpm, s.key));
                    s.loud.ok_or_else(|| "nothing to hear".into())
                });
                if let Err(e) = &found {
                    crate::clip::log(format!("loudness of {}: {e}", t.key));
                    unreadable = e != crate::loud::GIVEN_UP;
                }
                found.ok().map(|l| l.correction())
            });
            if !unreadable {
                ASKED.lock().unwrap_or_else(|e| e.into_inner()).remove(&t.key);
            }
            let Some(level) = level else { return };
            sender.send(move |h, _cx| {
                let Some(app) = with_app(h) else { return };
                if let Some(x) = app.lib.tracks.get_mut(&t.key) {
                    x.level = Some(level);
                    app.lib.dirty = true;
                }
                if let Some((bpm, tone)) = tempo {
                    app.tempo_learned(&t.key, bpm, tone);
                }
                app.note(format!("level {} {level:.1}", t.key));
                // (whatever the engine calls it by now: it may have been started again meanwhile)
                for (id, _) in app.cur.iter().chain(&app.prepared).filter(|c| app.set.normalize && c.1 == t.key) {
                    app.engine.send(Cmd::Gain { id: *id, db: level, always: false });
                }
            });
        });
    }

    /// "Normalize volume" was turned on or off: heard on the song that plays.
    pub fn level_changed(&self) {
        for (id, key) in self.cur.iter().chain(&self.prepared) {
            if let Some(t) = self.lib.tracks.get(key) {
                self.engine.send(Cmd::Gain { id: *id, db: self.gain(t), always: true });
                self.level_find(t);
            }
        }
    }

    /// Gapless playback (Settings), as the engine must play it: no silence between two songs, or `PAUSE` seconds of it.
    /// Sent at each song and when the switch changes.
    pub fn send_gap(&self) {
        // (in a Jam everyone hears the same thing at the same moment: no silence added on one side only)
        self.engine.send(Cmd::Gap(if self.set.gapless || self.in_jam() { 0.0 } else { PAUSE }));
    }

    pub(super) fn after_start(&mut self, cx: &mut Cx) {
        if let Some((_, k)) = self.cur.clone() {
            self.lib.played(&k);
            if let Some(t) = self.lib.tracks.get(&k) {
                self.level_find(t);
            }
        }
        // (before the next song is prepared: it follows with or without a pause)
        self.send_gap();
        self.prepare_next();
        self.cache_started();
        self.clip_update();
        self.queue_dirty = true;
        self.update_smtc();
        cx.repaint();
    }

    /// The song after this one, by the queue and repeat (None: the end).
    pub(super) fn next_index(&self) -> Option<usize> {
        if self.set.repeat == 2 {
            return Some(self.qpos);
        }
        if self.qpos + 1 < self.queue.len() {
            Some(self.qpos + 1)
        } else if self.set.repeat == 1 && !self.queue.is_empty() {
            Some(0)
        } else {
            None
        }
    }

    /// Prepares the next song in the engine (its sound fetched ahead when it comes from the network).
    pub fn prepare_next(&mut self) {
        // in a Jam, the Jam says what comes next
        if self.in_jam() {
            return;
        }
        let Some(i) = self.next_index() else {
            self.prepared = None;
            self.engine.send(Cmd::Next(None));
            // the end of the queue is near: similar songs, if wanted
            self.autoplay_more();
            return;
        };
        let Some(key) = self.queue.get(i).cloned() else { return };
        if self.prepared.as_ref().is_some_and(|(_, k)| *k == key) {
            return;
        }
        // another song was prepared: it must not start by itself
        if self.prepared.take().is_some() {
            self.engine.send(Cmd::Next(None));
        }
        let Some(t) = self.lib.tracks.get(&key).cloned() else { return };
        // its cover too
        if let Some(src) = art::source(&t) {
            self.prepare_art(&src);
        }
        if t.local() {
            let id = self.new_id();
            let gain = self.gain(&t);
            self.level_find(&t);
            self.prepared = Some((id, key));
            self.engine.send(Cmd::Next(Some(Spec { id, path: t.path.clone().unwrap(), growth: None, gain_db: gain, start_at: 0.0 })));
            return;
        }
        if self.acc_ahead(&key) || !yt::can_fetch(&t) || self.resolving.contains(&key) {
            return;
        }
        self.resolving.insert(key.clone());
        let sender = self.win.sender();
        std::thread::spawn(move || {
            // fetched now: the next song starts at once, without the few seconds of yt-dlp
            let r = yt::fetch(&t);
            let online = r.is_ok() || yt::reachable(&t);
            sender.send(move |h, _cx| {
                let Some(app) = with_app(h) else { return };
                app.resolving.remove(&key);
                // (a song being started prepares its own next one, once it is there)
                if app.in_jam() || app.loading.is_some() || app.prepared.as_ref().is_some_and(|p| p.1 == key) {
                    return;
                }
                if app.next_index().and_then(|i| app.queue.get(i)) != Some(&key) {
                    return;
                }
                match r {
                    Ok((path, growth)) => {
                        let id = app.new_id();
                        let done = growth.done.load(std::sync::atomic::Ordering::Acquire);
                        app.prepared = Some((id, key));
                        let gain_db = app.gain(&t);
                        app.engine.send(Cmd::Next(Some(Spec { id, path, growth: (!done).then_some(growth), gain_db, start_at: 0.0 })));
                        app.level_find(&t);
                    }
                    Err(e) => {
                        app.note(format!("next not ready {key}: {e}"));
                        app.ahead_failed(&key, online);
                    }
                }
            });
        });
    }

    /// Every tick: the audio addresses of the songs likely to be played next are asked for ahead, so that Play only
    /// has to download (see yt::resolve_ahead): the row under the pointer for a moment, then the page's first rows.
    /// Only when that wish changes.
    pub fn ahead_tick(&mut self) {
        // (the row under the pointer, since when; the last wish)
        static LAST: std::sync::Mutex<(Option<usize>, Option<std::time::Instant>, Vec<String>)> = std::sync::Mutex::new((None, None, Vec::new()));
        use super::{Hit, View};
        let under = match self.hover {
            Some(Hit::Row(i) | Hit::RowPlay(i)) => Some(i),
            _ => None,
        };
        // (only the rows needed: a library page can hold thousands)
        let (first, pointed): (Vec<String>, Option<String>) = match &self.view {
            View::Search => {
                let k = self.page_keys();
                (k.iter().take(3).cloned().collect(), under.and_then(|i| k.get(i).cloned()))
            }
            View::Songs | View::Liked | View::Playlist(_) | View::Album(_) | View::Artist(_) => {
                // (not recomputed while a row is pressed or dragged: the drag reorders them)
                if self.pressed.is_none() && self.drag.is_none() {
                    self.refresh_rows();
                }
                (self.rows.iter().take(3).cloned().collect(), under.and_then(|i| self.rows.get(i).cloned()))
            }
            _ => (Vec::new(), None),
        };
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if under != last.0 {
            *last = (under, Some(std::time::Instant::now()), std::mem::take(&mut last.2));
        }
        let dwelt = last.1.is_some_and(|t| t.elapsed() > std::time::Duration::from_millis(250));
        let mut wish: Vec<String> = pointed.filter(|_| dwelt).into_iter().collect();
        for k in &first {
            if !wish.contains(k) {
                wish.push(k.clone());
            }
        }
        if wish == last.2 {
            return;
        }
        let tracks: Vec<Track> = wish.iter().filter_map(|k| self.lib.tracks.get(k).cloned()).collect();
        last.2 = wish;
        drop(last);
        yt::resolve_ahead(&tracks);
    }

    /// A song of a search played: it alone at first, then its radio (the same artist and similar ones) instead of the
    /// other results. Its radio is YouTube Music's; a song from a file is looked for there first. Offline, or when
    /// there is no radio, the other results follow as before (better than silence). With Autoplay off (no songs chosen
    /// by the app), and in a Jam, the other results follow as before.
    pub fn play_search(&mut self, i: usize, cx: &mut Cx) {
        let rows = self.page_keys();
        let Some(key) = rows.get(i).cloned() else { return };
        let ctx = self.page_title();
        if self.in_jam() || !self.set.autoplay {
            self.play_list(rows, i, ctx, cx);
            return;
        }
        let Some(t) = self.lib.tracks.get(&key).cloned() else { return };
        self.play_list(vec![key.clone()], 0, ctx, cx);
        let g = self.load_gen;
        let rest: Vec<String> = rows[i + 1..].iter().filter(|k| **k != key).cloned().collect();
        self.radio_wait = Some((g, key.clone(), rest));
        let prefer = self.set.want_explicit();
        let sender = self.win.sender();
        std::thread::spawn(move || {
            // (a file: its twin on YouTube Music gives the radio)
            let seed = t.yt.clone().or_else(|| yt::find_match(&t, prefer).and_then(|m| m.yt));
            let r = match seed {
                // (the radio begins with its seed: the song itself, or the file's twin)
                Some(id) => yt::radio(&id).map(|v| v.into_iter().filter(|x| x.yt.as_deref() != Some(id.as_str())).collect()),
                None => Err("no seed".into()),
            };
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.search_radio(g, &key, r, cx);
                }
            });
        });
    }

    /// The radio of a song asked for in a search is here: it follows the song (after what was queued by hand meanwhile).
    fn search_radio(&mut self, g: u64, key: &str, r: Result<Vec<Track>, String>, cx: &mut Cx) {
        let Some((wg, wk, rest)) = self.radio_wait.clone() else { return };
        if wg != g || wk != key {
            return;
        }
        self.radio_wait = None;
        // another list was played meanwhile: it stays
        if self.in_jam() || !self.queue.first().is_some_and(|k| k == key) {
            return;
        }
        let asked = self.lib.tracks.get(key).cloned().unwrap_or_default();
        let found = match r {
            Ok(v) => v,
            Err(e) => {
                self.note(format!("search radio {key}: {e}"));
                Vec::new()
            }
        };
        let mut added: Vec<String> = Vec::new();
        let mut last = asked.clone();
        for t in self.versions_in(found) {
            // never the song asked for again (nor another version of it), never the same song twice in a row
            if t.key == key || again(&asked, &t) || again(&last, &t) || self.queue.contains(&t.key) || added.contains(&t.key) {
                continue;
            }
            if added.len() >= 30 {
                break;
            }
            if !self.lib.tracks.contains_key(&t.key) {
                self.lib.tracks.insert(t.key.clone(), Track { added: 0, ..t.clone() });
            }
            added.push(t.key.clone());
            last = t;
        }
        let radio = !added.is_empty();
        if !radio {
            // no radio (offline, nothing found): the other results, as before
            added = rest.into_iter().filter(|k| !self.queue.contains(k)).collect();
        }
        self.note(format!("search radio {key}: {} {}", if radio { "radio" } else { "results" }, added.len()));
        let ended = self.queue_over;
        if radio {
            self.context = format!("{} · {}", tr("Radio"), asked.title);
        }
        self.queue.extend(added);
        self.queue_dirty = true;
        if ended && self.qpos + 1 < self.queue.len() {
            let n = self.qpos + 1;
            self.play_at(n, cx);
        } else {
            self.prepare_next();
        }
        cx.repaint();
    }

    /// The queue is ending: similar songs from YouTube Music's radio of the last one.
    fn autoplay_more(&mut self) {
        // (a song from a search waits for its own radio)
        if self.in_jam() || !self.set.autoplay || self.set.repeat != 0 || self.queue.is_empty() || self.radio_wait.is_some() {
            return;
        }
        let Some(seed) = self.queue.last().and_then(|k| self.lib.tracks.get(k)).and_then(|t| t.yt.clone()) else { return };
        if self.resolving.contains("radio") {
            return;
        }
        self.resolving.insert("radio".into());
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let r = yt::radio(&seed);
            let online = r.is_ok() || yt::youtube_answers();
            sender.send(move |h, cx| {
                let Some(app) = with_app(h) else { return };
                app.resolving.remove("radio");
                let r = match r {
                    Ok(v) => v,
                    Err(e) => {
                        app.note(format!("autoplay: {e}"));
                        app.ahead_failed(&format!("radio {seed}"), online);
                        return;
                    }
                };
                // (asked at the end of a queue; another one plays now)
                if app.in_jam() || app.next_index().is_some() {
                    return;
                }
                let mut added = 0;
                let r = app.versions_in(r.into_iter().skip(1).collect());
                for t in r {
                    if app.queue.contains(&t.key) || added >= 15 {
                        continue;
                    }
                    let k = t.key.clone();
                    if !app.lib.tracks.contains_key(&k) {
                        app.lib.tracks.insert(k.clone(), Track { added: 0, ..t });
                    }
                    app.queue.push(k);
                    added += 1;
                }
                if added > 0 {
                    app.note(format!("autoplay +{added}"));
                    app.queue_dirty = true;
                    if app.queue_over {
                        // (the last song ended meanwhile)
                        app.play_at(app.qpos + 1, cx);
                    } else {
                        app.prepare_next();
                    }
                }
            });
        });
    }

    /// News from the engine.
    pub fn on_note(&mut self, n: Note, cx: &mut Cx) {
        // (the output, Jam or not)
        if let Note::OutputLost(id) = n {
            self.output_lost(id, cx);
            return;
        }
        if self.in_jam() {
            self.jam_note(n, cx);
            return;
        }
        match n {
            Note::Ready(id) => {
                if self.cur.as_ref().is_some_and(|(c, _)| *c == id) {
                    self.song_sounds();
                }
                return;
            }
            Note::OutputLost(_) => return,
            Note::Crossing(id) => {
                // the prepared song begins under the end of this one: the picture and the words go over with it
                if let Some((pid, key)) = self.prepared.clone()
                    && pid == id
                {
                    self.cross_start(id, key);
                }
            }
            Note::Started(id) => {
                // the prepared song took over (gapless, crossfade)
                if let Some((pid, key)) = self.prepared.clone()
                    && pid == id
                {
                    self.cross_land(id);
                    if let Some(i) = self.next_index() {
                        self.qpos = i;
                    }
                    self.cur = Some((id, key.clone()));
                    self.prepared = None;
                    if let Some(t) = self.lib.tracks.get(&key).cloned() {
                        self.on_track_change(&t, cx);
                    }
                    self.after_start(cx);
                    if self.sleep_end_of_song {
                        self.sleep_end_of_song = false;
                        self.set_playing(false, cx);
                    }
                }
            }
            Note::Ended(id) => {
                if self.cur.as_ref().is_none_or(|(c, _)| *c != id) {
                    return;
                }
                if self.prepared.is_some() {
                    // (it takes over by itself; when it was told to the engine a moment too late, now)
                    self.engine.send(Cmd::TakeNext);
                } else if self.loading.is_some() {
                    // another song was asked for and is on its way: it starts when it is there
                    self.cur = None;
                } else if let Some(i) = self.next_index() {
                    // nothing was ready to take over
                    if std::mem::take(&mut self.sleep_end_of_song) {
                        // (the next song waits for the next Play)
                        self.qpos = i;
                        self.cur = None;
                        self.resume = self.queue.get(i).map(|k| (k.clone(), 0.0));
                        self.queue_dirty = true;
                        self.update_smtc();
                    } else {
                        self.play_at(i, cx);
                    }
                } else {
                    self.sleep_end_of_song = false;
                    self.queue_over = true;
                    self.st.playing = false;
                    self.update_smtc();
                    self.queue_dirty = true;
                }
            }
            Note::Failed(id, e) => {
                if let Some((_, key)) = self.cur.clone().filter(|(c, _)| *c == id) {
                    self.note(format!("engine failed: {e}"));
                    // a damaged cache file: forget it (the network next time)
                    if let Some(t) = self.current().cloned()
                        && let Some(p) = yt::cached(&t)
                    {
                        let _ = std::fs::remove_file(p);
                    }
                    if self.loading.is_some() {
                        // (another song is on its way already)
                        self.cur = None;
                    } else {
                        self.song_broke(key, e, cx);
                    }
                }
            }
        }
        cx.repaint();
    }

    /// A new song is heard: its lyrics, its colors, its animated cover.
    pub(super) fn on_track_change(&mut self, t: &Track, cx: &mut Cx) {
        if let Some(src) = art::source(t) {
            // (its file may be here since: a share was away, OneDrive has fetched it)
            if src.starts_with("file:") {
                self.covers_missing.forget(&src);
            }
            self.prepare_art(&src);
        }
        self.refresh_accent();
        // (after a crossfade its words are already on screen, where they are)
        if !self.xf.as_ref().is_some_and(|x| x.landed && x.to == t.key) {
            self.lyric_y = 0.0;
        }
        self.lyr_manual = None;
        self.load_lyrics(t, false);
        self.load_motion(t);
        cx.repaint();
    }

    fn load_motion(&mut self, t: &Track) {
        let akey = format!("{}\u{1}{}", t.artist, t.album);
        if self.motion.as_ref().is_some_and(|(k, _)| *k == akey) {
            return;
        }
        self.motion = None;
        if !self.set.animated_covers || !yt::have_ffmpeg() || self.motion_loading.as_deref() == Some(akey.as_str()) {
            return;
        }
        self.motion_loading = Some(akey.clone());
        let t = t.clone();
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let m = art::motion(&t);
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h)
                    && app.motion_loading.as_deref() == Some(akey.as_str())
                {
                    app.motion_loading = None;
                    if let Some(m) = m {
                        app.note(format!("motion {} frames", m.frames.len()));
                        app.motion = Some((akey, m));
                    }
                    cx.repaint();
                }
            });
        });
    }

    pub fn toggle_play(&mut self, cx: &mut Cx) {
        if self.in_jam() {
            self.jam_toggle(cx);
            return;
        }
        // (waiting for the network: no more; the song stays at its place)
        if self.stop_waiting(cx) {
            return;
        }
        if self.cur.is_none() && self.loading.is_some() {
            return; // it starts as soon as it is there
        }
        if self.queue_over && !self.queue.is_empty() {
            // the queue was heard to its end: what was added since, or its last song again
            self.play_at(self.next_index().unwrap_or(self.qpos), cx);
            return;
        }
        if self.cur.is_none() {
            if !self.queue.is_empty() {
                let at = self.resuming().map_or(0.0, |r| r.1);
                self.play_from(self.qpos, at, cx);
            } else {
                let rows = self.page_keys();
                if !rows.is_empty() {
                    let ctx = self.page_title();
                    self.play_list(rows, 0, ctx, cx);
                }
            }
            return;
        }
        self.set_playing(!self.st.playing, cx);
    }

    /// Plays or pauses the song that is loaded.
    pub fn set_playing(&mut self, on: bool, cx: &mut Cx) {
        if self.in_jam() {
            self.jam_cmd(if on { crate::jam::proto::Cmd::Play } else { crate::jam::proto::Cmd::Pause }, cx);
            return;
        }
        if on && self.loading.is_none() && (self.cur.is_none() || self.queue_over) {
            // (nothing in the engine: last time's song, or the queue again)
            self.toggle_play(cx);
            return;
        }
        if !on && self.leave_loading(cx) {
            return;
        }
        self.engine.send(if on { Cmd::Play } else { Cmd::Pause });
        self.st.playing = on && self.cur.is_some();
        self.update_smtc();
        cx.repaint();
    }

    /// Goes to `t` seconds of the song.
    pub fn seek_to(&mut self, t: f64) {
        if self.in_jam() {
            self.jam_seek(t);
            return;
        }
        let t = t.max(0.0);
        if self.cur.is_none() || self.queue_over {
            // nothing to move yet: it starts from there
            if self.loading.is_some() {
                self.start_pos = t;
            } else if let Some(k) = self.queue.get(self.qpos).cloned() {
                (self.cur, self.queue_over) = (None, false);
                self.resume = Some((k, t));
            }
            self.queue_dirty = true;
            return;
        }
        self.engine.send(Cmd::Seek(t));
        self.st.pos = t;
    }

    /// Next (1) or previous (-1). Previous restarts the song after its first 3 seconds.
    pub fn skip(&mut self, dir: i32, cx: &mut Cx) {
        if self.queue.is_empty() {
            return;
        }
        if dir < 0 && (if self.cur.is_some() { self.st.pos } else { self.song_place() }) > 3.0 {
            self.seek_to(0.0);
            return;
        }
        if self.in_jam() {
            self.jam_cmd(if dir > 0 { crate::jam::proto::Cmd::Next } else { crate::jam::proto::Cmd::Prev }, cx);
            return;
        }
        let n = self.queue.len() as i32;
        let mut i = self.qpos as i32 + dir;
        if i >= n {
            if self.set.repeat == 1 {
                i = 0;
            } else {
                return;
            }
        }
        if i < 0 {
            i = if self.set.repeat == 1 { n - 1 } else { 0 };
        }
        self.play_at(i as usize, cx);
    }

    pub fn seek_by(&mut self, d: f64) {
        let pos = if self.cur.is_some() { self.st.pos } else { self.song_place() };
        // (a song still streaming may not say its length yet: the library's, as the seek bar shows it)
        let dur = if self.st.dur > 0.0 { self.st.dur } else { self.current().map_or(0.0, |t| t.dur) };
        let t = if dur > 0.0 { (pos + d).clamp(0.0, (dur - 1.0).max(0.0)) } else { (pos + d).max(0.0) };
        self.seek_to(t);
    }

    pub fn change_volume(&mut self, d: f32) {
        self.set.keep_volume();
        self.set.move_volume(self.set.volume + d);
        self.engine.send(Cmd::Volume(self.set.volume));
    }

    pub fn toggle_panel(&mut self, p: Panel, cx: &mut Cx) {
        self.panel = if self.panel == Some(p) { None } else { Some(p) };
        self.set.show_lyrics_panel = self.panel == Some(Panel::Lyrics);
        self.set.save();
        cx.repaint();
    }

    pub fn play_next(&mut self, key: &str) {
        if self.in_jam() {
            self.jam_add(&[key.to_string()], true);
            return;
        }
        if self.queue.is_empty() {
            self.queue.push(key.to_string());
            return;
        }
        let at = (self.qpos + 1).min(self.queue.len());
        self.queue.insert(at, key.to_string());
        self.prepare_next();
    }

    pub fn add_queue(&mut self, key: &str) {
        if self.in_jam() {
            self.jam_add(&[key.to_string()], false);
            return;
        }
        self.queue.push(key.to_string());
        self.prepare_next();
    }

    pub fn start_radio(&mut self, key: &str, cx: &mut Cx) {
        let Some(id) = self.lib.tracks.get(key).and_then(|t| t.yt.clone()) else { return };
        let sender = self.win.sender();
        let k = key.to_string();
        std::thread::spawn(move || {
            let r = yt::radio(&id).unwrap_or_default();
            sender.send(move |h, cx| {
                let Some(app) = with_app(h) else { return };
                let mut keys = vec![k.clone()];
                // (the song asked for stays, whatever its version)
                for t in app.versions_in(r.into_iter().filter(|t| t.key != k).collect()) {
                    if keys.contains(&t.key) {
                        continue;
                    }
                    let tk = t.key.clone();
                    if !app.lib.tracks.contains_key(&tk) {
                        app.lib.tracks.insert(tk.clone(), Track { added: 0, ..t });
                    }
                    keys.push(tk);
                }
                let name = app.lib.tracks.get(&k).map(|t| t.title.clone()).unwrap_or_default();
                app.play_list(keys, 0, format!("{} · {}", tr("Radio"), name), cx);
            });
        });
        cx.repaint();
    }

    // ───────────────────────── remembered between launches ─────────────────────────

    pub fn save_queue(&self) {
        // a Jam's queue is not this person's: theirs is kept
        let v = match self.jam_saved() {
            Some(v) => v,
            // (shuffled: the order before too, for Shuffle switched off after a restart)
            None => {
                json!({ "queue": self.queue, "pos": self.qpos, "context": self.context, "from": self.queue_from, "at": self.song_place(), "unshuffled": self.unshuffled })
            }
        };
        let _ = crate::library::write_atomic(&data_dir().join("queue.json"), v.to_string().as_bytes());
    }

    pub fn restore_queue(&mut self) {
        let Ok(b) = std::fs::read(data_dir().join("queue.json")) else { return };
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&b) else { return };
        let keys = |v: &serde_json::Value| -> Option<Vec<String>> { v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()) };
        let known = |k: &String| self.lib.tracks.contains_key(k);
        let (queue, qpos, same) = still_known(keys(&v["queue"]).unwrap_or_default(), v["pos"].as_u64().unwrap_or(0) as usize, known);
        self.unshuffled = keys(&v["unshuffled"]).filter(|_| self.set.shuffle).map(|u| u.into_iter().filter(known).collect());
        (self.queue, self.qpos) = (queue, qpos);
        self.context = v["context"].as_str().unwrap_or("").to_string();
        self.queue_from = v["from"].as_str().map(String::from);
        if let Some(t) = self.queue.get(self.qpos).and_then(|k| self.lib.tracks.get(k)).cloned() {
            // shown in the player bar, ready to go on where it was
            let at = if same { super::wait::place_to_resume(v["at"].as_f64().unwrap_or(0.0), t.dur) } else { 0.0 };
            self.resume = Some((t.key.clone(), at));
            if let Some(src) = art::source(&t) {
                self.prepare_art(&src);
            }
            self.refresh_accent();
            self.load_lyrics(&t, false);
        }
    }

    // ───────────────────────── Windows' media overlay ─────────────────────────

    pub fn update_smtc(&mut self) {
        self.update_presence();
        crate::today::publish(self.current(), &self.st);
        let Some(t) = self.current().cloned() else { return };
        let cover = art::source(&t).and_then(|s| art::cached(&s));
        if let Some(s) = &mut self.smtc {
            s.update(&t.title, &t.artist, &t.album, self.st.playing, cover.as_deref());
        }
    }
}

/// The songs of a queue that are still `known`, where its song is among them, and whether it is that song (gone: the next
/// one, or the last).
fn still_known(queue: Vec<String>, pos: usize, known: impl Fn(&String) -> bool) -> (Vec<String>, usize, bool) {
    let same = queue.get(pos).is_some_and(&known);
    let before = queue.iter().take(pos).filter(|k| known(k)).count();
    let kept: Vec<String> = queue.into_iter().filter(known).collect();
    let at = before.min(kept.len().saturating_sub(1));
    (kept, at, same)
}

/// A file, in the order Explorer shows names.
#[derive(PartialEq, Eq)]
struct Named(std::path::PathBuf);
impl Ord for Named {
    fn cmp(&self, o: &Named) -> std::cmp::Ordering {
        crate::files::by_name(&self.0, &o.0)
    }
}
impl PartialOrd for Named {
    fn partial_cmp(&self, o: &Named) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

/// The same song (another version, the music video, a live one of the same title): same title, same main artist,
/// whatever its length.
fn again(a: &Track, b: &Track) -> bool {
    let title = |t: &Track| crate::artist::norm(&yt::bare_title(&yt::plain_title(&t.title)));
    let main = |t: &Track| crate::artist::norm(t.artist.split([',', '&']).next().unwrap_or(""));
    yt::same_song(a, b) || (!title(a).is_empty() && title(a) == title(b) && main(a) == main(b))
}

fn getrandom_fill(b: &mut [u8]) -> bool {
    use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
    unsafe { BCryptGenRandom(None, b, BCRYPT_USE_SYSTEM_PREFERRED_RNG).is_ok() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_times_song_is_found_among_those_still_known() {
        let q = |s: &str| s.split_whitespace().map(String::from).collect::<Vec<_>>();
        let at = |queue: &str, pos: usize, known: &str| {
            let known = q(known);
            let (kept, i, same) = still_known(q(queue), pos, |k| known.contains(k));
            (kept.get(i).cloned().unwrap_or_default(), kept.join(" "), same)
        };
        let said = |song: &str, kept: &str, same: bool| (song.to_string(), kept.to_string(), same);
        assert_eq!(at("a b c d", 2, "a b c d"), said("c", "a b c d", true));
        assert_eq!(at("a b c d e", 2, "b c e"), said("c", "b c e", true), "unknown songs before and after it");
        assert_eq!(at("a b c d", 1, "a c d"), said("c", "a c d", false), "it is gone: the next one");
        assert_eq!(at("a b c", 2, "a b"), said("b", "a b", false), "nothing after it: the last one");
        assert_eq!(at("a b c", 1, ""), said("", "", false));
        assert_eq!(at("", 3, "a"), said("", "", false));
        assert_eq!(at("a b", 9, "a b"), said("b", "a b", false), "a place past the end");
    }
}
