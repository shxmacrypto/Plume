//! A crossfade on screen: while the end of one song is heard under the start of the next (Settings › Crossfade), the
//! picture goes over with the sound. The music video of the song going dissolves into the next one's, the lyrics of
//! one fade into the other's, the covers, the titles and the colors follow, all from how far the sound itself has moved
//! to the next song (the audio engine says it as it is heard), not from a clock of their own.
//!
//! The current song stays the one the engine plays first until it hands over (`Note::Started`): before that, the next
//! song's clip and words are "the other" side (`clip_other`, `lyr_other`); at the hand-over the two sides swap, and
//! the song going away is "the other" until its last moment is heard.

use super::{App, anim::ramp};
use crate::art;
use std::time::{Duration, Instant};

/// How long the words of the coming song take to fade in when they arrive after the crossfade began.
const WORDS_IN: f32 = 0.4;
/// The words of the song going wait this long after the sound for the coming ones (late from the network), then go.
const WORDS_WAIT: Duration = Duration::from_millis(2500);

pub struct Crossing {
    /// The song going (library key, engine id) and the one coming.
    pub from: String,
    pub from_id: u64,
    pub to: String,
    pub to_id: u64,
    /// The engine handed over to the coming song (it is now the current one).
    pub landed: bool,
    /// The mix as last heard (below 0: not heard yet), when it was heard, and the crossfade's length; the mix shown
    /// last (the picture never goes back for a report a little behind the one before).
    t: f32,
    shown: f32,
    at: Instant,
    secs: f32,
    /// Where the coming song was heard then (seconds).
    to_pos: f64,
    /// The engine reported it at least once, and since when it began on screen.
    seen: bool,
    pub since: Instant,
    /// The song going: where it was last heard and when (its words go on with it after the hand-over).
    from_pos: f64,
    from_at: Instant,
    /// The coming song's words are there since (None: not yet), and when the whole sound was over.
    words_in: Option<Instant>,
    done_at: Option<Instant>,
    /// This image's mix of the picture and of the words (0: the song going, 1: the one coming).
    pub kx: f32,
    pub kl: f32,
}

impl Crossing {
    /// The mix now, between two reports of the engine (0 to 1).
    fn t_now(&self, playing: bool) -> f32 {
        let extra = if playing { self.at.elapsed().as_secs_f32().min(0.25) / self.secs.max(0.1) } else { 0.0 };
        (self.t + extra).clamp(0.0, 1.0)
    }

    /// Where the coming song is now (seconds).
    pub fn to_now(&self, playing: bool) -> f64 {
        let extra = if playing { self.at.elapsed().as_secs_f64().min(0.25) } else { 0.0 };
        if self.t < 0.0 { 0.0 } else { self.to_pos + extra }
    }
}

impl App {
    /// The engine began a crossfade into the prepared song `to_id`: the picture and the words begin theirs.
    pub fn cross_start(&mut self, to_id: u64, to: String) {
        let Some((from_id, from)) = self.cur.clone() else { return };
        // (the same song again: nothing to show going over)
        if from == to || self.in_jam() {
            return;
        }
        let now = Instant::now();
        let secs = self.set.crossfade.max(0.5);
        self.xf = Some(Crossing {
            from,
            from_id,
            to: to.clone(),
            to_id,
            landed: false,
            t: -0.05,
            shown: 0.0,
            at: now,
            secs,
            to_pos: 0.0,
            seen: false,
            since: now,
            from_pos: self.st.pos,
            from_at: now,
            words_in: None,
            done_at: None,
            kx: 0.0,
            kl: 0.0,
        });
        #[cfg(feature = "test-hook")]
        self.xf_event("start");
        // its words: fetched ahead, or now
        if !self.lyr_other.holds(&to)
            && let Some(t) = self.lib.tracks.get(&to).cloned()
        {
            self.fetch_other_words(&t);
        }
        if self.lyr_other.lyrics.as_ref().is_some_and(|(k, _)| *k == to)
            && let Some(x) = self.xf.as_mut()
        {
            // (there before the crossfade: no fade of their own)
            x.words_in = now.checked_sub(Duration::from_secs(1));
        }
        // its music video: opened ahead, or now (it then fades in when it comes, never cuts in)
        if let Some(bg) = self.clip_other.as_mut().filter(|b| b.key == to)
            && !matches!(bg.state, super::clips::ClipState::Ready(_))
        {
            bg.soft = true;
        }
        self.clip_update();
    }

    /// The engine handed over to the coming song: the two sides swap (it is now the current one).
    pub fn cross_land(&mut self, id: u64) {
        let Some(x) = self.xf.as_mut().filter(|x| x.to_id == id && !x.landed) else { return };
        x.landed = true;
        x.from_pos = self.st.pos;
        x.from_at = Instant::now();
        let to = x.to.clone();
        // (the song's clock is now the coming one's, at once: the engine's next report may be a moment away, and its
        // words must not look for their line at the end of the song going)
        self.st.pos = x.to_now(self.st.playing);
        self.st.at = Some(Instant::now());
        // (its title is already on screen: no new fade of it)
        self.now_art.song_to(Some(to));
        std::mem::swap(&mut self.clip, &mut self.clip_other);
        self.swap_words();
        #[cfg(feature = "test-hook")]
        self.xf_event("landed");
    }

    /// The crossfade went away before its end (another song asked for, a seek back, the next song changed).
    pub fn cross_cancel(&mut self) {
        if self.xf.take().is_none() {
            return;
        }
        #[cfg(feature = "test-hook")]
        self.xf_event("cancel");
        let src = self.current().and_then(art::source);
        self.now_art.settle(src);
        self.refresh_accent();
    }

    /// Its whole sound was heard, and the coming words are on screen: what was left of the song going goes.
    fn cross_end(&mut self) {
        #[cfg(feature = "test-hook")]
        if let Some(since) = self.xf.as_ref().map(|x| x.since.saturating_duration_since(self.t0).as_secs_f64() * 1000.0)
            && !self.xf_events.iter().any(|e| e.0 == "picture done" && e.1 >= since)
        {
            // (the image of this moment is the first one wholly of the coming song)
            self.xf_event("picture done");
        }
        self.xf = None;
        #[cfg(feature = "test-hook")]
        self.xf_event("end");
        self.clip_other = None;
        self.lyr_other = Default::default();
        let src = self.current().and_then(art::source);
        self.now_art.settle(src);
        self.refresh_accent();
    }

    /// At each image (and each tick): how far the sound is, hence the picture and the words.
    pub fn cross_frame(&mut self) {
        let Some(x) = self.xf.as_mut() else { return };
        // (another song took the place of the one going: no crossfade any more)
        if !x.landed && self.cur.as_ref().is_none_or(|c| c.0 != x.from_id) {
            self.cross_cancel();
            return;
        }
        let s = self.engine.status();
        let playing = s.playing && !s.buffering;
        match s.fade.filter(|f| f.to == x.to_id) {
            Some(f) => {
                x.t = f.t;
                x.secs = f.secs.max(0.1);
                x.at = s.at.unwrap_or_else(Instant::now);
                x.to_pos = f.to_pos;
                if !x.seen {
                    x.seen = true;
                    #[cfg(feature = "test-hook")]
                    {
                        // (when the crossfade began to be heard: that report's time, less what was heard of it)
                        let back = f.t as f64 * f.secs as f64;
                        let start =
                            if back >= 0.0 { x.at.checked_sub(Duration::from_secs_f64(back)) } else { x.at.checked_add(Duration::from_secs_f64(-back)) };
                        self.xf_audio_start = start;
                    }
                }
            }
            // its last part heard after the hand-over
            None if x.landed => x.t = 1.0,
            // the engine is not mixing them (any more): a seek back, the next song changed, a song asked for
            None if x.seen || x.since.elapsed() > Duration::from_secs(2) => {
                self.cross_cancel();
                return;
            }
            None => {}
        }
        if !x.landed {
            x.from_pos = s.pos;
            x.from_at = s.at.unwrap_or_else(Instant::now);
        }
        // (a real step back, a seek in the song going, is followed; a report a hair behind is not)
        let heard = x.t_now(playing);
        let t = if heard < x.shown - 0.05 { heard } else { heard.max(x.shown) };
        x.shown = t;
        let reduced = self.set.reduce_motion || self.win_reduce;
        x.kx = if reduced {
            // fewer animations: a short crossfade in the middle of the sound's
            let h = (0.1 / x.secs).min(0.5);
            ramp(t, 0.5 - h, 0.5 + h)
        } else {
            ramp(t, 0.0, 1.0)
        };
        // the coming song's words, once they are there
        let to = x.to.clone();
        let words = if x.landed { self.lyrics.as_ref().is_some_and(|(k, _)| *k == to) } else { self.lyr_other.lyrics.as_ref().is_some_and(|(k, _)| *k == to) };
        let Some(x) = self.xf.as_mut() else { return };
        if words && x.words_in.is_none() {
            x.words_in = Some(Instant::now());
        }
        let arrived = x.words_in.map_or(0.0, |at| if reduced { 1.0 } else { (at.elapsed().as_secs_f32() / WORDS_IN).min(1.0) });
        x.kl = x.kx * arrived;
        if x.landed && t >= 1.0 && x.done_at.is_none() {
            x.done_at = Some(Instant::now());
        }
        let over = x.landed && t >= 1.0 && (x.kl >= 0.999 || x.done_at.is_some_and(|d| d.elapsed() > WORDS_WAIT));
        if over {
            self.cross_end();
            return;
        }
        let (from, to, kx) = (x.from.clone(), x.to.clone(), x.kx);
        // the colors go over with them
        if self.set.accent == "cover" {
            let a = self.accent_of(&from);
            let b = self.accent_of(&to);
            self.pal.accent = a.mix(b, kx);
        }
        let src = |k: &str| self.lib.tracks.get(k).and_then(art::source);
        let (a, b) = (src(&from), src(&to));
        for s in [&a, &b].into_iter().flatten() {
            self.prepare_art(s);
        }
        self.now_art.cross(a, b, kx, to);
    }

    /// The picture's mix this image, and whether the current song is the one going: None without a crossfade.
    pub fn cross_picture(&self) -> Option<(f32, bool)> {
        self.xf.as_ref().map(|x| (x.kx, !x.landed))
    }

    /// The words beside the current song's this image: (opacity of the current song's, of the other's, the other
    /// song and where it is). None without a crossfade, or when the other song's words are not kept.
    pub fn cross_words(&self) -> Option<(f32, f32, String, f64)> {
        let x = self.xf.as_ref()?;
        let other = if x.landed { &x.from } else { &x.to };
        if !self.lyr_other.holds(other) {
            return None;
        }
        let clock = if x.landed { x.from_pos + x.from_at.elapsed().as_secs_f64() } else { x.to_now(self.st.playing) };
        let (main, side) = if x.landed { (x.kl, 1.0 - x.kl) } else { (1.0 - x.kl, x.kl) };
        Some((main, side, other.clone(), clock))
    }

    /// Where the coming song is now (seconds), during a crossfade.
    pub fn cross_to_now(&self) -> f64 {
        self.xf.as_ref().map_or(0.0, |x| x.to_now(self.st.playing))
    }

    /// The titles during a crossfade: the song going, the one coming, and the mix.
    pub fn cross_titles(&self) -> Option<(crate::library::Track, crate::library::Track, f32)> {
        let x = self.xf.as_ref()?;
        Some((self.lib.tracks.get(&x.from)?.clone(), self.lib.tracks.get(&x.to)?.clone(), x.kx))
    }

    /// The accent a song gives (its cover's color when chosen, else the fixed one).
    pub fn accent_of(&self, key: &str) -> plume_ui::Color {
        let mut a = super::accent_named(&self.set.accent, self.pal.dark);
        if self.set.accent == "cover"
            && let Some(p) = self.lib.tracks.get(key).and_then(art::source).and_then(|s| self.palette_of(&s)).and_then(|p| p.first().copied())
        {
            a = art::vivid(p);
            if !self.pal.dark {
                a = a.mix(plume_ui::Color::hex(0), 0.25);
            }
        }
        a
    }

    /// The next song's words and music video are made ready a few seconds before its sound (and before a crossfade):
    /// is the current song that near its end?
    pub fn near_end(&self, ahead: f64) -> bool {
        self.st.dur > 0.0 && self.st.dur - self.st.pos < self.set.crossfade.max(0.0) as f64 + ahead
    }

    /// For the tests: the crossfade on screen.
    #[cfg(feature = "test-hook")]
    pub fn cross_state(&self) -> serde_json::Value {
        let s = self.engine.status();
        let ms = |i: Option<Instant>| i.map(|i| (i.saturating_duration_since(self.t0).as_secs_f64() * 1000.0 * 10.0).round() / 10.0);
        let x = self.xf.as_ref();
        serde_json::json!({
            "on": x.is_some(),
            "from": x.map(|x| x.from.clone()),
            "to": x.map(|x| x.to.clone()),
            "landed": x.map(|x| x.landed),
            "t": x.map(|x| x.shown),
            "kx": x.map(|x| x.kx),
            "kl": x.map(|x| x.kl),
            "fade": s.fade.map(|f| serde_json::json!({ "from": f.from, "to": f.to, "t": f.t, "secs": f.secs, "to_pos": f.to_pos })),
            "now_ms": ms(Some(Instant::now())),
            "lyric_y": self.lyric_y,
            "accent": format!("{:?}", self.pal.accent),
            "audio_start_ms": ms(self.xf_audio_start),
            "other_clip": self.clip_other_state(),
            "other_words": { "key": self.lyr_other.lyrics.as_ref().map(|(k, _)| k.clone()), "loading": self.lyr_other.loading.clone(),
                             "lines": self.lyr_other.lyrics.as_ref().and_then(|(_, a)| a.lyrics.as_ref()).map(|l| l.lines.len()) },
            "events": self.xf_events.iter().map(|(n, t)| serde_json::json!([n, t])).collect::<Vec<_>>(),
        })
    }

    /// For the tests: an image begins while a crossfade is on screen (or a late video fades in): its numbers are kept.
    #[cfg(feature = "test-hook")]
    pub fn xf_frame_begin(&mut self) {
        let late = self.clip.as_ref().is_some_and(|b| b.soft && b.alpha(self.reduced()) < 1.0);
        self.xf_frame = None;
        if self.xf.is_none() && !late {
            return;
        }
        let s = self.engine.status();
        let x = self.xf.as_ref();
        let t = x.map_or(1.0, |x| x.shown as f64);
        let f = [0.0f64, s.fade.map_or(-2.0, |f| f.t as f64), t, x.map_or(1.0, |x| x.kx as f64), x.map_or(1.0, |x| x.kl as f64), -1.0, -1.0, -1.0];
        // (when the picture first moved, and when it was wholly the coming song's)
        let marks = x.map(|x| (x.since.saturating_duration_since(self.t0).as_secs_f64() * 1000.0, x.kx > 0.0, x.kx >= 1.0));
        if let Some((since, moved, whole)) = marks {
            for (name, now) in [("picture", moved), ("picture done", whole)] {
                if now && !self.xf_events.iter().any(|e| e.0 == name && e.1 >= since) {
                    self.xf_event(name);
                }
            }
        }
        self.xf_frame = Some(f);
    }

    /// For the tests: a number of this image (see `xf_frame_begin`).
    #[cfg(feature = "test-hook")]
    pub fn xf_note(&mut self, i: usize, v: f64) {
        if let Some(f) = self.xf_frame.as_mut() {
            f[i] = v;
        }
    }

    /// For the tests: something that happened to the crossfade, and when (ms since the window started).
    #[cfg(feature = "test-hook")]
    pub fn xf_event(&mut self, what: &str) {
        let t = (self.t0.elapsed().as_secs_f64() * 10_000.0).round() / 10.0;
        if self.xf_events.len() < 400 {
            self.xf_events.push((what.to_string(), t));
        }
    }
}
