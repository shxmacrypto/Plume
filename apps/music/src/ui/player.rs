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
        let rows = self.page_keys();
        if rows.is_empty() {
            return;
        }
        let ctx = self.page_title();
        self.play_list(rows, i, ctx, cx);
        self.queue_is_page();
    }

    /// The queue just started is the playlist of the page: it follows its order.
    pub fn queue_is_page(&mut self) {
        if let super::View::Playlist(id) = &self.view {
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
        if self.in_jam() {
            self.jam_go(i, cx);
            return;
        }
        let Some(key) = self.queue.get(i).cloned() else { return };
        self.qpos = i;
        let Some(t) = self.lib.tracks.get(&key).cloned() else { return };
        if !t.playable() {
            // a file that is not there any more (a drive unplugged, a file moved) and nothing to stream it from: said,
            // and the next song that can play (never yt-dlp asked for, never one call per missing song)
            self.say(fill(tr("File not found: {s}"), &[&t.title]), cx);
            let next = (i + 1..self.queue.len()).find(|j| self.lib.tracks.get(&self.queue[*j]).is_some_and(|t| t.playable()));
            if let Some(j) = next {
                self.play_at(j, cx);
            }
            return;
        }
        self.load_gen += 1;
        let g = self.load_gen;
        // (a crossfade on screen stops here: the song asked for comes at once, its words and video if they were ready)
        self.cross_cancel();
        self.loading = Some(key.clone());
        self.prepared = None;
        self.engine.send(Cmd::Next(None));
        self.on_track_change(&t, cx);
        if t.local() {
            let id = self.new_id();
            let spec = Spec { id, path: t.path.clone().unwrap(), growth: None, gain_db: self.gain(&t), start_at: 0.0 };
            self.cur = Some((id, key));
            self.loading = None;
            self.engine.send(Cmd::Load(spec, true));
            self.after_start(cx);
            return;
        }
        if !yt::have_ytdlp() {
            self.loading = None;
            // (it is on its way, or the person installs it from here: this song starts when it is there)
            self.tools_then = Some(i);
            self.modal = Some(super::Modal::Tools);
            cx.repaint();
            return;
        }
        let sender = self.win.sender();
        let gain = self.gain(&t);
        std::thread::spawn(move || {
            let asked = std::time::Instant::now();
            let r = yt::fetch(&t);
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
                        let spec = Spec { id, path, growth: (!done).then_some(growth), gain_db: gain, start_at: 0.0 };
                        app.cur = Some((id, key));
                        app.loading = None;
                        app.engine.send(Cmd::Load(spec, true));
                        app.after_start(cx);
                    }
                    Err(e) => {
                        app.loading = None;
                        app.note(format!("play failed {key}: {e}"));
                        app.say(fill(tr("Could not play this song: {s}"), &[&e]), cx);
                        // the next one, unless every song fails
                        if app.qpos + 1 < app.queue.len() {
                            let n = app.qpos + 1;
                            app.play_at(n, cx);
                        }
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

    pub(super) fn gain(&self, t: &Track) -> f32 {
        if self.set.normalize { t.gain.unwrap_or(0.0).clamp(-12.0, 6.0) } else { 0.0 }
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
        let gain = self.gain(&t);
        if t.local() {
            let id = self.new_id();
            self.prepared = Some((id, key));
            self.engine.send(Cmd::Next(Some(Spec { id, path: t.path.clone().unwrap(), growth: None, gain_db: gain, start_at: 0.0 })));
            return;
        }
        if !yt::have_ytdlp() || self.resolving.contains(&key) {
            return;
        }
        self.resolving.insert(key.clone());
        let sender = self.win.sender();
        let g = self.load_gen;
        std::thread::spawn(move || {
            // fetched now: the next song starts at once, without the few seconds of yt-dlp
            let r = yt::fetch(&t);
            sender.send(move |h, _cx| {
                let Some(app) = with_app(h) else { return };
                app.resolving.remove(&key);
                if app.load_gen != g || app.next_index().and_then(|i| app.queue.get(i)) != Some(&key) {
                    return;
                }
                if let Ok((path, growth)) = r {
                    let id = app.new_id();
                    let done = growth.done.load(std::sync::atomic::Ordering::Acquire);
                    app.prepared = Some((id, key));
                    app.engine.send(Cmd::Next(Some(Spec { id, path, growth: (!done).then_some(growth), gain_db: gain, start_at: 0.0 })));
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
        let ended = self.queue.len() == self.qpos + 1 && self.cur.is_some() && !self.st.playing && self.st.dur > 0.0 && self.st.pos >= self.st.dur - 0.5;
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
            let r = yt::radio(&seed).unwrap_or_default();
            sender.send(move |h, _cx| {
                let Some(app) = with_app(h) else { return };
                app.resolving.remove("radio");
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
                    app.prepare_next();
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
            Note::Ready(_) | Note::OutputLost(_) => return,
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
                if self.cur.as_ref().is_some_and(|(c, _)| *c == id) && self.prepared.is_none() {
                    // nothing was ready to take over
                    if self.sleep_end_of_song {
                        self.sleep_end_of_song = false;
                    } else if let Some(i) = self.next_index() {
                        self.play_at(i, cx);
                    }
                }
            }
            Note::Failed(id, e) => {
                if self.cur.as_ref().is_some_and(|(c, _)| *c == id) {
                    self.note(format!("engine failed: {e}"));
                    // a damaged cache file: forget it (the network next time)
                    if let Some(t) = self.current().cloned()
                        && let Some(p) = yt::cached(&t)
                    {
                        let _ = std::fs::remove_file(p);
                    }
                    self.say(fill(tr("Could not play this song: {s}"), &[&e]), cx);
                    self.cur = None;
                    if self.qpos + 1 < self.queue.len() {
                        let n = self.qpos + 1;
                        self.play_at(n, cx);
                    }
                }
            }
        }
        cx.repaint();
    }

    /// A new song is heard: its lyrics, its colors, its animated cover.
    pub(super) fn on_track_change(&mut self, t: &Track, cx: &mut Cx) {
        if let Some(src) = art::source(t) {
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
        if self.cur.is_none() {
            if !self.queue.is_empty() {
                let i = self.qpos;
                self.play_at(i, cx);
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
        self.engine.send(Cmd::Seek(t.max(0.0)));
        self.st.pos = t.max(0.0);
    }

    /// Next (1) or previous (-1). Previous restarts the song after its first 3 seconds.
    pub fn skip(&mut self, dir: i32, cx: &mut Cx) {
        if self.queue.is_empty() {
            return;
        }
        if dir < 0 && self.st.pos > 3.0 {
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
        // (a song still streaming may not say its length yet: the library's, as the seek bar shows it)
        let dur = if self.st.dur > 0.0 { self.st.dur } else { self.current().map_or(0.0, |t| t.dur) };
        let t = if dur > 0.0 { (self.st.pos + d).clamp(0.0, (dur - 1.0).max(0.0)) } else { (self.st.pos + d).max(0.0) };
        self.seek_to(t);
    }

    pub fn change_volume(&mut self, d: f32) {
        self.set.volume = (self.set.volume + d).clamp(0.0, 1.0);
        self.muted_volume = None;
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
                for t in r {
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
                json!({ "queue": self.queue, "pos": self.qpos, "context": self.context, "from": self.queue_from, "at": self.st.pos, "unshuffled": self.unshuffled })
            }
        };
        let _ = std::fs::create_dir_all(data_dir());
        let _ = std::fs::write(data_dir().join("queue.json"), v.to_string());
    }

    pub fn restore_queue(&mut self) {
        let Ok(b) = std::fs::read(data_dir().join("queue.json")) else { return };
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&b) else { return };
        let keys = |v: &serde_json::Value| -> Option<Vec<String>> {
            v.as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).filter(|k| self.lib.tracks.contains_key(k)).collect())
        };
        self.queue = keys(&v["queue"]).unwrap_or_default();
        self.unshuffled = keys(&v["unshuffled"]).filter(|_| self.set.shuffle);
        self.qpos = (v["pos"].as_u64().unwrap_or(0) as usize).min(self.queue.len().saturating_sub(1));
        self.context = v["context"].as_str().unwrap_or("").to_string();
        self.queue_from = v["from"].as_str().map(String::from);
        if let Some(t) = self.queue.get(self.qpos).and_then(|k| self.lib.tracks.get(k)).cloned() {
            // shown in the player bar, ready to play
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
