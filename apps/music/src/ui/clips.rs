//! The "Music video" background of "Now playing": the official clip of the song (YouTube Music's video side of it),
//! fetched into the cache at the chosen height, played without sound in time with the song. Only while it can be seen:
//! paused when "Now playing" is closed or the window hidden, dropped with another background. No clip: the cover.

use super::{App, with_app};
use crate::{clip::Clip, yt};
use plume_ui::{Canvas, Rect};

pub enum ClipState {
    /// Looking for it, or downloading it.
    Finding,
    Ready(Clip),
    /// None for this song (or it could not be read): the cover instead.
    Missing,
}

/// The clip fetched ahead (song, height) and whether that fetch is still running: at most one at a time.
static AHEAD: std::sync::Mutex<(Option<(String, u32)>, bool)> = std::sync::Mutex::new((None, false));

pub struct ClipBg {
    /// The song (library key) and the height asked.
    pub key: String,
    pub height: u32,
    pub state: ClipState,
    /// It was not ready when a crossfade moved to its song: it fades in over the cover when it comes, never cuts in.
    pub soft: bool,
    /// When its first picture was drawn.
    pub seen: Option<std::time::Instant>,
    /// It is shorter than its song and over: since when (the cover comes back).
    pub over: Option<std::time::Instant>,
    /// Since when nobody sees it.
    away: Option<std::time::Instant>,
}

/// A video nobody sees is closed after this long (Windows keeps 200 MB of pictures for one, even paused); opened again
/// from the cache when it is wanted.
const CLOSE_AFTER: std::time::Duration = std::time::Duration::from_secs(20);

impl ClipBg {
    fn new(key: String, height: u32, state: ClipState) -> ClipBg {
        ClipBg { key, height, state, soft: false, seen: None, away: None, over: None }
    }

    /// How much of it is shown now (a late one fades in from its first picture, one that is over fades out), fewer
    /// animations: quickly.
    pub fn alpha(&self, reduced: bool) -> f32 {
        if let Some(t) = self.over {
            return 1.0 - super::anim::ramp(t.elapsed().as_secs_f32(), 0.0, if reduced { 0.16 } else { 0.8 });
        }
        if !self.soft {
            return 1.0;
        }
        let long = if reduced { 0.16 } else { 0.6 };
        self.seen.map_or(0.0, |t| super::anim::ramp(t.elapsed().as_secs_f32(), 0.0, long))
    }

    /// Draws its newest picture covering `r` (false: nothing to show yet).
    pub fn draw(&mut self, c: &mut Canvas, r: Rect, k: f32) -> bool {
        let ClipState::Ready(clip) = &mut self.state else { return false };
        let drawn = clip.draw(c, r, k);
        if drawn && self.seen.is_none() {
            self.seen = Some(std::time::Instant::now());
        }
        drawn
    }
}

impl App {
    fn clip_note(&mut self, s: String) {
        crate::clip::log(&s);
        self.note(s);
    }

    fn clip_visible(&self) -> bool {
        self.wants_clip() && self.now_open && !self.hidden
    }

    /// Where the song is now (seconds), between two reports of the engine.
    fn song_now(&self) -> f64 {
        let extra = match self.st.at {
            Some(at) if self.st.playing => at.elapsed().as_secs_f64().min(0.5),
            _ => 0.0,
        };
        self.st.pos + extra
    }

    /// Where the song `key` is and whether it plays: still on its way (its sound being fetched), at its start, waiting.
    fn clip_clock(&self, key: &str) -> (f64, bool) {
        if self.cur.as_ref().is_some_and(|(_, k)| k == key) {
            (self.song_now(), self.st.playing)
        } else if self.xf.as_ref().is_some_and(|x| !x.landed && x.to == key) {
            // the coming song of a crossfade, heard under the current one
            (self.cross_to_now(), self.st.playing)
        } else {
            (0.0, false)
        }
    }

    /// Every tick and at each new song: the right clip, playing or paused like the song (and the next song's, ready
    /// before it is heard, then played under the current one during a crossfade).
    pub fn clip_update(&mut self) {
        if !self.wants_clip() {
            self.clip = None;
            self.clip_other = None;
            return;
        }
        self.clip_main();
        self.clip_beside();
    }

    fn clip_main(&mut self) {
        // the song asked for, as soon as it is asked: its clip is looked for while its sound is still being fetched
        let song = self.loading.as_ref().or(self.cur.as_ref().map(|(_, k)| k));
        let Some(t) = song.and_then(|k| self.lib.tracks.get(k)).cloned() else {
            self.clip = None;
            return;
        };
        let height = self.set.clip_height(self.view_h.max(600.0));
        let visible = self.clip_visible();
        if self.clip.as_ref().is_none_or(|c| c.key != t.key || c.height != height) {
            // nothing fetched for a background nobody sees
            if !visible {
                if self.clip.as_ref().is_some_and(|c| c.key != t.key) {
                    self.clip = None;
                }
                return;
            }
            // opened ahead (the next song, near the end of this one): there at once
            if self.xf.is_none() && self.clip_other.as_ref().is_some_and(|c| c.key == t.key && c.height == height) {
                self.clip = self.clip_other.take();
                self.clip_main();
                return;
            }
            if self.clips_none.contains(&t.key) || !yt::can_ask() || (t.yt.is_none() && t.title.is_empty()) {
                self.clip = Some(ClipBg::new(t.key.clone(), height, ClipState::Missing));
                return;
            }
            self.clip = Some(ClipBg::new(t.key.clone(), height, ClipState::Finding));
            crate::clip::log(format!("clip: looking for {} {:?} by {:?} at {height}p", t.key, t.title, t.artist));
            let sender = self.win.sender();
            std::thread::spawn(move || {
                let r = yt::clip_for(&t, height);
                sender.send(move |h, cx| {
                    if let Some(app) = with_app(h) {
                        app.clip_loaded(&t.key, height, r);
                        cx.repaint();
                    }
                });
            });
            return;
        }
        self.clip_ahead(height);
        let (pos, playing) = self.clip_clock(&t.key);
        let Some(bg) = self.clip.as_mut() else { return };
        if visible {
            bg.away = None;
        } else if bg.away.get_or_insert_with(std::time::Instant::now).elapsed() > CLOSE_AFTER {
            self.clip = None;
            return;
        }
        let ClipState::Ready(c) = &mut bg.state else { return };
        if c.failed() {
            self.clip_note(format!("clip unreadable {}", t.key));
            self.clips_none.insert(t.key.clone());
            if let Some(bg) = self.clip.as_mut() {
                bg.state = ClipState::Missing;
            }
            return;
        }
        // where the song is in the video (before its music starts there: its first picture waits)
        let want = c.wanted(pos);
        // (a clip cut shorter than its song: its last picture is not left there for the rest of it)
        let end = c.duration();
        let over = end > 0.0 && want > end + 0.5 && t.dur - pos > 8.0;
        if over != bg.over.is_some() {
            bg.over = over.then(std::time::Instant::now);
        }
        if !visible || !playing || want < 0.0 {
            if !c.paused() {
                c.pause();
            }
            return;
        }
        // (starting again after a pause or a hidden window: put back in place at once rather than caught up slowly)
        let resumed = c.paused();
        if resumed {
            c.play();
        }
        c.follow(want, resumed);
    }

    /// The other song's clip: the next song's, opened a few seconds before its sound (paused at its start, its first
    /// picture ready), then played under the current one during a crossfade; after the hand-over, the song going's,
    /// left as it is for its last moment.
    fn clip_beside(&mut self) {
        let height = self.set.clip_height(self.view_h.max(600.0));
        let (want, coming) = match &self.xf {
            Some(x) if x.landed => (Some(x.from.clone()), false),
            Some(x) => (Some(x.to.clone()), true),
            None => (self.prepared.as_ref().map(|p| p.1.clone()).filter(|_| self.near_end(4.0) && !self.in_jam()), false),
        };
        let Some(key) = want.filter(|_| self.clip_visible()) else {
            self.clip_other = None;
            return;
        };
        if self.clip_other.as_ref().is_none_or(|c| c.key != key || c.height != height) {
            let going = self.xf.as_ref().is_some_and(|x| x.landed);
            // (the song going is not opened again; the same song again shares its clip)
            if going || self.clip.as_ref().is_some_and(|c| c.key == key) {
                self.clip_other = None;
                return;
            }
            let Some(t) = self.lib.tracks.get(&key).cloned() else { return };
            let state = if self.clips_none.contains(&t.key) || !yt::can_ask() || (t.yt.is_none() && t.title.is_empty()) {
                ClipState::Missing
            } else {
                crate::clip::log(format!("clip: the next one ready ahead {} at {height}p", t.key));
                let sender = self.win.sender();
                std::thread::spawn(move || {
                    let r = yt::clip_for(&t, height);
                    sender.send(move |h, cx| {
                        if let Some(app) = with_app(h) {
                            app.clip_loaded(&t.key, height, r);
                            cx.repaint();
                        }
                    });
                });
                ClipState::Finding
            };
            let mut bg = ClipBg::new(key, height, state);
            // (asked only once the crossfade began: it comes late)
            bg.soft = self.xf.is_some();
            self.clip_other = Some(bg);
            return;
        }
        let (pos, playing) = if coming { (self.cross_to_now(), self.st.playing) } else { (0.0, false) };
        let going = self.xf.as_ref().is_some_and(|x| x.landed);
        let Some(bg) = self.clip_other.as_mut() else { return };
        let ClipState::Ready(c) = &mut bg.state else { return };
        if c.failed() {
            let k = bg.key.clone();
            bg.state = ClipState::Missing;
            self.clips_none.insert(k);
            return;
        }
        if going {
            if !c.paused() {
                c.pause();
            }
            return;
        }
        let want = c.wanted(pos);
        if !coming || !playing || want < 0.0 {
            if !c.paused() {
                c.pause();
            }
            // (waiting for its song: at its start, its first picture ready)
            let start = c.wanted(0.0).max(0.0);
            if !coming && !c.busy() && (c.position() - start).abs() > 0.3 {
                c.seek(start);
            }
            return;
        }
        let resumed = c.paused();
        if resumed {
            c.play();
        }
        c.follow(want, resumed);
    }

    fn clip_loaded(&mut self, key: &str, height: u32, r: Result<Option<(std::path::PathBuf, yt::ClipMap)>, String>) {
        let mine = |b: &Option<ClipBg>| b.as_ref().is_some_and(|c| c.key == key && c.height == height && matches!(c.state, ClipState::Finding));
        let other = !mine(&self.clip) && mine(&self.clip_other);
        if !other && self.clip.as_ref().is_none_or(|c| c.key != key || c.height != height) {
            return;
        }
        let state = match r {
            Ok(Some((path, map))) => match Clip::open(&path) {
                Ok(mut c) => {
                    c.map = map;
                    let (pos, playing) = self.clip_clock(key);
                    let want = c.wanted(pos).max(0.0);
                    if playing {
                        c.seek_ahead(want)
                    } else {
                        c.seek(want)
                    }
                    self.clip_note(format!("clip ready {key} (offsets {:?})", c.map));
                    ClipState::Ready(c)
                }
                Err(e) => {
                    self.clip_note(format!("clip open failed {key}: {e}"));
                    ClipState::Missing
                }
            },
            Ok(None) => {
                self.clip_note(format!("no clip {key}"));
                self.clips_none.insert(key.to_string());
                ClipState::Missing
            }
            Err(e) => {
                // (the network: tried again with the next song)
                self.clip_note(format!("clip failed {key}: {e}"));
                ClipState::Missing
            }
        };
        if other {
            if let Some(bg) = self.clip_other.as_mut() {
                bg.state = state;
            }
        } else if let Some(bg) = self.clip.as_mut() {
            bg.state = state;
        }
        self.clip_update();
    }

    /// The next song's clip fetched while this one plays, so that it shows at once when that song starts: only while the
    /// video can be seen, once this song's own clip is settled, one song ahead and one fetch at a time.
    fn clip_ahead(&mut self, height: u32) {
        if !self.clip_visible() || self.loading.is_some() || self.in_jam() || !yt::can_ask() {
            return;
        }
        if self.clip.as_ref().is_none_or(|b| matches!(b.state, ClipState::Finding)) {
            return;
        }
        let Some(t) = self.next_index().and_then(|i| self.queue.get(i)).and_then(|k| self.lib.tracks.get(k)).cloned() else { return };
        if self.clip.as_ref().is_some_and(|b| b.key == t.key) || self.clips_none.contains(&t.key) || (t.yt.is_none() && t.title.is_empty()) {
            return;
        }
        let want = (t.key.clone(), height);
        {
            let mut ahead = AHEAD.lock().unwrap_or_else(|e| e.into_inner());
            if ahead.1 || ahead.0.as_ref() == Some(&want) {
                return;
            }
            *ahead = (Some(want), true);
        }
        crate::clip::log(format!("clip: ahead for {} {:?} at {height}p", t.key, t.title));
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let r = yt::clip_for(&t, height);
            AHEAD.lock().unwrap_or_else(|e| e.into_inner()).1 = false;
            crate::clip::log(format!("clip: ahead done {}: {:?}", t.key, r.as_ref().map(|o| o.as_ref().map(|(_, m)| m))));
            if let Ok(None) = r {
                sender.send(move |h, _cx| {
                    if let Some(app) = with_app(h) {
                        app.clips_none.insert(t.key.clone());
                    }
                });
            }
        });
    }

    /// A music video is on screen (its first picture drawn): the big cover steps aside for it.
    fn clip_showing(&self) -> bool {
        self.wants_clip() && matches!(self.clip.as_ref().map(|b| &b.state), Some(ClipState::Ready(c)) if c.frames > 0)
    }

    /// How far the big cover has faded away for the video (0: shown, 1: gone), moving toward where it should be.
    pub fn clip_cover_hide(&mut self) -> f32 {
        // a crossfade: as much as each song's video is on screen, with the sound
        if let Some((kx, main_going)) = self.cross_picture().filter(|_| self.wants_clip()) {
            let shows =
                |b: &Option<ClipBg>| b.as_ref().filter(|b| matches!(&b.state, ClipState::Ready(c) if c.frames > 0)).map_or(0.0, |b| b.alpha(self.reduced()));
            let (m, o) = (shows(&self.clip), shows(&self.clip_other));
            let (a, b) = if main_going { (m, o) } else { (o, m) };
            let k = a + (b - a) * kx;
            self.clip_hide = (k, std::time::Instant::now());
            return k;
        }
        let a = self.clip.as_ref().map_or(1.0, |b| b.alpha(self.reduced()));
        let want = if self.clip_showing() { a } else { 0.0 };
        let (k, at) = self.clip_hide;
        let step = if self.reduced() { 1.0 } else { at.elapsed().as_secs_f32().min(0.1) / 0.45 };
        let k = if want > k { (k + step).min(want) } else { (k - step).max(want) };
        self.clip_hide = (k, std::time::Instant::now());
        k
    }

    /// The current song's clip, or the other one of a crossfade (`main`: the current one's), and how much of it shows
    /// (a late one fading in). None: no clip to draw for that song.
    pub fn side_clip(&self, main: bool) -> Option<f32> {
        let b = if main { &self.clip } else { &self.clip_other };
        b.as_ref().filter(|b| matches!(b.state, ClipState::Ready(_))).map(|b| b.alpha(self.reduced()))
    }

    /// Draws that clip (false: no picture of it yet).
    pub fn paint_side_clip(&mut self, c: &mut Canvas, r: Rect, k: f32, main: bool) -> bool {
        let b = if main { &mut self.clip } else { &mut self.clip_other };
        b.as_mut().is_some_and(|b| b.draw(c, r, k))
    }

    /// The next song's clip, opened ahead: its first picture taken now (drawn unseen), so that it is there at once.
    pub fn warm_clip_other(&mut self, c: &mut Canvas) {
        if self.xf.is_none()
            && let Some(b) = self.clip_other.as_mut()
            && b.seen.is_none()
        {
            b.draw(c, plume_ui::rect(0.0, 0.0, 4.0, 4.0), 0.0);
        }
    }

    /// For the tests: the clip's state.
    #[cfg(feature = "test-hook")]
    pub fn clip_state(&self) -> serde_json::Value {
        match &self.clip {
            None => serde_json::Value::Null,
            Some(b) => {
                let (state, frames, pos, paused) = match &b.state {
                    ClipState::Finding => ("finding", 0, 0.0, true),
                    ClipState::Missing => ("missing", 0, 0.0, true),
                    ClipState::Ready(c) => ("ready", c.frames, c.position(), c.paused()),
                };
                let (song, _) = self.clip_clock(&b.key);
                // (the gap: where the video is against where it should be now, both read at once)
                let (offset, gap) = match &b.state {
                    ClipState::Ready(c) => (c.offset_at(song), c.position() - c.wanted(song)),
                    _ => (0.0, 0.0),
                };
                serde_json::json!({ "key": b.key, "height": b.height, "state": state, "frames": frames, "pos": pos, "paused": paused, "offset": offset, "gap": gap, "song": song,
                                    "soft": b.soft, "alpha": b.alpha(self.reduced()) })
            }
        }
    }

    /// For the tests: the other song's clip (the next one's, or the one going away).
    #[cfg(feature = "test-hook")]
    pub fn clip_other_state(&self) -> serde_json::Value {
        match &self.clip_other {
            None => serde_json::Value::Null,
            Some(b) => {
                let (state, frames, pos, paused) = match &b.state {
                    ClipState::Finding => ("finding", 0, 0.0, true),
                    ClipState::Missing => ("missing", 0, 0.0, true),
                    ClipState::Ready(c) => ("ready", c.frames, c.position(), c.paused()),
                };
                serde_json::json!({ "key": b.key, "state": state, "frames": frames, "pos": pos, "paused": paused, "soft": b.soft, "alpha": b.alpha(self.reduced()) })
            }
        }
    }
}
