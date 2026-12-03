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

pub struct ClipBg {
    /// The song (library key) and the height asked.
    pub key: String,
    pub height: u32,
    pub state: ClipState,
}

impl App {
    fn clip_note(&mut self, s: String) {
        crate::clip::log(&s);
        self.note(s);
    }

    fn clip_visible(&self) -> bool {
        self.set.background == "video" && self.now_open && !self.hidden
    }

    /// Where the song is now (seconds), between two reports of the engine.
    fn song_now(&self) -> f64 {
        let extra = match self.st.at {
            Some(at) if self.st.playing => at.elapsed().as_secs_f64().min(0.5),
            _ => 0.0,
        };
        self.st.pos + extra
    }

    /// Every tick and at each new song: the right clip, playing or paused like the song.
    pub fn clip_update(&mut self) {
        if self.set.background != "video" {
            self.clip = None;
            return;
        }
        let Some(t) = self.cur.as_ref().and_then(|(_, k)| self.lib.tracks.get(k)).cloned() else {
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
            if self.clips_none.contains(&t.key) || !yt::have_ytdlp() || (t.yt.is_none() && t.title.is_empty()) {
                self.clip = Some(ClipBg { key: t.key.clone(), height, state: ClipState::Missing });
                return;
            }
            self.clip = Some(ClipBg { key: t.key.clone(), height, state: ClipState::Finding });
            crate::clip::log(format!("clip: looking for {} {:?} by {:?} at {height}p", t.key, t.title, t.artist));
            let sender = self.win.sender();
            std::thread::spawn(move || {
                let r = match yt::find_clip(&t) {
                    Some(v) => yt::fetch_clip(&t, &v, height),
                    None => Ok(None),
                };
                sender.send(move |h, cx| {
                    if let Some(app) = with_app(h) {
                        app.clip_loaded(&t.key, height, r);
                        cx.repaint();
                    }
                });
            });
            return;
        }
        let playing = self.st.playing;
        let pos = self.song_now();
        let Some(bg) = self.clip.as_mut() else { return };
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
        let want = pos + c.offset;
        if !visible || !playing || want < 0.0 {
            if !c.paused() {
                c.pause();
            }
        } else if c.paused() {
            c.play();
        }
        if c.busy() {
            return;
        }
        if let Some(to) = crate::clip::sync(c.position(), c.duration(), want.max(0.0)) {
            crate::clip::log(format!("clip seek {:.2} -> {to:.2} (dur {:.1}, frames {})", c.position(), c.duration(), c.frames));
            c.seek(to);
        }
    }

    fn clip_loaded(&mut self, key: &str, height: u32, r: Result<Option<(std::path::PathBuf, f64)>, String>) {
        if self.clip.as_ref().is_none_or(|c| c.key != key || c.height != height) {
            return;
        }
        let state = match r {
            Ok(Some((path, offset))) => match Clip::open(&path) {
                Ok(mut c) => {
                    c.offset = offset;
                    c.seek((self.song_now() + offset).max(0.0));
                    self.clip_note(format!("clip ready {key} (offset {offset:.2}s)"));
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
        if let Some(bg) = self.clip.as_mut() {
            bg.state = state;
        }
        self.clip_update();
    }

    /// A music video is on screen (its first picture drawn): the big cover steps aside for it.
    fn clip_showing(&self) -> bool {
        self.set.background == "video" && matches!(self.clip.as_ref().map(|b| &b.state), Some(ClipState::Ready(c)) if c.frames > 0)
    }

    /// How far the big cover has faded away for the video (0: shown, 1: gone), moving toward where it should be.
    pub fn clip_cover_hide(&mut self) -> f32 {
        let want = if self.clip_showing() { 1.0 } else { 0.0 };
        let (k, at) = self.clip_hide;
        let step = if self.reduced() { 1.0 } else { at.elapsed().as_secs_f32().min(0.1) / 0.45 };
        let k = if want > k { (k + step).min(want) } else { (k - step).max(want) };
        self.clip_hide = (k, std::time::Instant::now());
        k
    }

    /// The clip, covering `r` (false: nothing to show, the cover is drawn instead).
    pub fn paint_clip(&mut self, c: &mut Canvas, r: Rect, k: f32) -> bool {
        match self.clip.as_mut().map(|b| &mut b.state) {
            Some(ClipState::Ready(clip)) => clip.draw(c, r, k),
            _ => false,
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
                let offset = if let ClipState::Ready(c) = &b.state { c.offset } else { 0.0 };
                serde_json::json!({ "key": b.key, "height": b.height, "state": state, "frames": frames, "pos": pos, "paused": paused, "offset": offset })
            }
        }
    }
}
