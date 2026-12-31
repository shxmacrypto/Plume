//! When a song cannot be had: the network is away (the same song waits for it, and goes on where it was), or the song
//! itself fails (the next one, but never the whole queue one after the other). And the song of last time, ready to go
//! on at its place.

use super::{App, with_app};
use crate::{
    audio::Cmd,
    i18n::{fill, tr},
    yt,
};
use plume_ui::Cx;
use std::time::{Duration, Instant};

/// The network is asked again this often.
const AGAIN: Duration = Duration::from_secs(5);
/// Songs from the network that fail in a row before it stops (each costs seconds), and files (at once: more of them).
const IN_A_ROW: u32 = 3;
const FILES_IN_A_ROW: u32 = 25;
/// The next song could not be fetched ahead: tried again a few times while this one plays.
const AHEAD_TRIES: u32 = 4;
const AHEAD_AGAIN: Duration = Duration::from_secs(15);
/// This close to its end, the song of last time starts over.
const NEARLY_OVER: f64 = 10.0;
/// Without any output for this long while a song should be heard, it is paused (a change of output takes a moment too).
const NO_OUTPUT: Duration = Duration::from_secs(3);
/// The place in the song is written this often while it plays.
const KEEP_EVERY: Duration = Duration::from_secs(30);

/// Playback trouble, and what is remembered to get over it.
#[derive(Default)]
pub struct Trouble {
    /// The network is away: this song goes on at this place when it is back.
    pub wait: Option<Waiting>,
    /// The person was told, since the last song that played.
    told: bool,
    /// Songs that failed since the last one that played.
    pub failures: u32,
    /// Where a song last broke off (the same place twice: it is the song).
    broke: Option<(String, f64)>,
    /// What could not be fetched ahead (a song, a radio), how many times, and when to try again.
    ahead: Option<(String, u32, Option<Instant>)>,
    /// When the place in the song was last written.
    kept: Option<Instant>,
    /// Since when the song has no output to be heard on, and whether the person was told.
    mute: Option<(Instant, bool)>,
}

pub struct Waiting {
    pub key: String,
    at: Instant,
    asking: bool,
}

impl Trouble {
    /// Songs whose files were moved have another key.
    pub fn rename(&mut self, one: &impl Fn(&mut String)) {
        self.wait.iter_mut().for_each(|w| one(&mut w.key));
        self.broke.iter_mut().for_each(|b| one(&mut b.0));
        self.ahead.iter_mut().for_each(|a| one(&mut a.0));
    }
}

/// Where a song kept from last time starts: its place, or its beginning when it was hardly begun or nearly over.
pub fn place_to_resume(at: f64, dur: f64) -> f64 {
    if !at.is_finite() || at < 3.0 || dur > 0.0 && at > dur - NEARLY_OVER { 0.0 } else { at }
}

/// Another try at the song that broke off at `pos`: not when it broke off there already.
fn worth_a_retry(last: Option<&(String, f64)>, key: &str, pos: f64) -> bool {
    last.is_none_or(|(k, p)| k != key || pos > p + 5.0)
}

impl App {
    /// The song asked (or the one playing) could not be had: what now. `online`: its service answers. `pos`: where it
    /// was, when it `broke` off while playing.
    pub(super) fn song_failed(&mut self, key: String, pos: f64, e: &str, online: bool, broke: bool, cx: &mut Cx) {
        self.note(format!("play failed {key}: {e}{}", if online { "" } else { " (offline)" }));
        // (just after a cut, a first refusal is still the cut)
        let settling = online && std::mem::take(&mut self.trouble.told);
        if !online || settling {
            if !online && !self.trouble.told {
                self.trouble.told = true;
                self.say(tr("No connection: this song goes on as soon as it is back."), cx);
            }
            if broke {
                self.cur = None;
            }
            self.loading = Some(key.clone());
            self.start_pos = pos;
            self.trouble.wait = Some(Waiting { key, at: Instant::now() + AGAIN, asking: false });
            cx.repaint();
            return;
        }
        self.trouble.wait = None;
        self.loading = None;
        if broke {
            self.cur = None;
            if worth_a_retry(self.trouble.broke.as_ref(), &key, pos) {
                self.trouble.broke = Some((key, pos));
                self.play_from(self.qpos, pos, cx);
                return;
            }
        }
        // YouTube refuses everything: the next songs would only be skipped. This one stays, at its place, for Play
        if e == tr(yt::REFUSED) {
            self.trouble.failures = 0;
            self.say(e.to_string(), cx);
            self.wait_for_play(key, pos);
            cx.repaint();
            return;
        }
        self.trouble.failures += 1;
        let file = self.lib.tracks.get(&key).is_some_and(|t| t.local());
        let most = if file { FILES_IN_A_ROW } else { IN_A_ROW };
        if self.trouble.failures >= most {
            self.trouble.failures = 0;
            self.say(fill(tr("Several songs in a row could not be played: {s}"), &[e]), cx);
            self.wait_for_play(key, pos);
            cx.repaint();
            return;
        }
        self.say(fill(tr("Could not play this song: {s}"), &[e]), cx);
        if self.qpos + 1 < self.queue.len() {
            self.play_at(self.qpos + 1, cx);
        } else {
            self.wait_for_play(key, pos);
        }
        cx.repaint();
    }

    /// A song that failed, with nothing after it: Play tries it again, where it was (its file was in use, or away: it can
    /// be there by then). Another song still heard meanwhile (this one was asked for, and never came) goes on.
    fn wait_for_play(&mut self, key: String, pos: f64) {
        if self.cur.as_ref().is_none_or(|c| c.1 == key) || self.st.id.is_none() {
            self.engine.send(Cmd::Pause);
            self.st.playing = false;
            self.cur = None;
            self.resume = Some((key, pos));
            self.queue_dirty = true;
        }
        self.update_smtc();
    }

    /// The song playing broke off (its download stopped, its file is damaged).
    pub(super) fn song_broke(&mut self, key: String, e: String, cx: &mut Cx) {
        let pos = self.st.pos;
        let Some(t) = self.lib.tracks.get(&key).cloned() else { return };
        self.engine.send(Cmd::Pause);
        self.st.playing = false;
        if t.local() {
            self.song_failed(key, pos, &e, true, false, cx);
            return;
        }
        // is it the network? Asked on a thread; the song stays on screen meanwhile
        self.cur = None;
        self.loading = Some(key.clone());
        self.start_pos = pos;
        let g = self.load_gen;
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let online = yt::reachable(&t);
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h).filter(|a| a.load_gen == g && a.loading.as_deref() == Some(&key)) {
                    app.song_failed(key, pos, &e, online, true, cx);
                }
            });
        });
        cx.repaint();
    }

    /// A song is heard: whatever was wrong is over.
    pub(super) fn song_sounds(&mut self) {
        self.trouble.failures = 0;
        self.trouble.told = false;
    }

    /// Something could not be fetched ahead: when to try again. While the network is away (`online` false) no try is
    /// counted: the next song is ready soon after it is back, however long that took.
    pub(super) fn ahead_failed(&mut self, what: &str, online: bool) {
        let n = self.trouble.ahead.as_ref().filter(|a| a.0 == what).map_or(0, |a| a.1) + u32::from(online);
        self.trouble.ahead = Some((what.to_string(), n, (n <= AHEAD_TRIES).then(|| Instant::now() + AHEAD_AGAIN * n.max(1))));
    }

    /// Every tick: no output is left while a song plays (headphones unplugged on a PC that has nothing else). Said once,
    /// and the song waits for the next Play: Windows, Discord and the history must not go on saying it is heard. In a
    /// Jam the others go on: only said, the sound is back with the output.
    pub(super) fn output_tick(&mut self, cx: &mut Cx) {
        if !self.st.playing || self.st.device_ok {
            self.trouble.mute = None;
            return;
        }
        let (since, told) = *self.trouble.mute.get_or_insert((Instant::now(), false));
        // (a Bluetooth device asked for in "Play on" may be on its way)
        if told || since.elapsed() < NO_OUTPUT || self.outs.connecting.is_some() {
            return;
        }
        self.trouble.mute = Some((since, true));
        self.note("no output".into());
        self.say(tr("The sound cannot be played: no output is available."), cx);
        if !self.in_jam() {
            self.set_playing(false, cx);
        }
    }

    /// Every tick.
    pub(super) fn wait_tick(&mut self, cx: &mut Cx) {
        if self.in_jam() {
            self.trouble.wait = None;
            return;
        }
        let now = Instant::now();
        if let Some(a) = &mut self.trouble.ahead
            && a.2.is_some_and(|at| now >= at)
        {
            a.2 = None;
            self.prepare_next();
        }
        if self.st.playing && self.trouble.kept.is_none_or(|t| t.elapsed() > KEEP_EVERY) {
            self.trouble.kept = Some(now);
            self.queue_dirty = true;
        }
        let Some(w) = &mut self.trouble.wait else { return };
        if w.asking || now < w.at {
            return;
        }
        let Some(t) = self.lib.tracks.get(&w.key).cloned() else {
            self.stop_waiting(cx);
            return;
        };
        w.asking = true;
        let g = self.load_gen;
        let sender = self.win.sender();
        std::thread::spawn(move || {
            let online = yt::reachable(&t);
            sender.send(move |h, cx| {
                let Some(app) = with_app(h).filter(|a| a.load_gen == g) else { return };
                if !online {
                    if let Some(w) = &mut app.trouble.wait {
                        (w.asking, w.at) = (false, Instant::now() + AGAIN);
                    }
                    return;
                }
                if app.trouble.wait.take().is_some() {
                    app.note("network back".into());
                    let pos = app.start_pos;
                    app.play_from(app.qpos, pos, cx);
                }
            });
        });
    }

    /// The person does not want to wait: the song stays there, at its place, for the next Play. False: nothing waited.
    pub(super) fn stop_waiting(&mut self, cx: &mut Cx) -> bool {
        self.trouble.wait.is_some() && self.leave_loading(cx)
    }

    /// The song on its way is not started any more; it stays in the bar, at its place. False: there was none.
    pub(super) fn leave_loading(&mut self, cx: &mut Cx) -> bool {
        let Some(key) = self.loading.take() else { return false };
        self.trouble.wait = None;
        self.load_gen += 1;
        // (the song before it may still be heard)
        self.engine.send(Cmd::Pause);
        self.st.playing = false;
        self.cur = None;
        self.resume = Some((key, self.start_pos));
        self.queue_dirty = true;
        self.update_smtc();
        cx.repaint();
        true
    }

    /// The song ready to go on (from last time, or after a stop), if it is still the queue's.
    pub fn resuming(&self) -> Option<&(String, f64)> {
        self.resume.as_ref().filter(|(k, _)| self.cur.is_none() && self.loading.is_none() && self.queue.get(self.qpos) == Some(k))
    }

    /// The place in the song of the queue, as kept for next time.
    pub(super) fn song_place(&self) -> f64 {
        if self.queue_over {
            0.0
        } else if self.loading.is_some() {
            self.start_pos
        } else if self.cur.is_some() {
            self.st.pos
        } else {
            self.resuming().map_or(0.0, |r| r.1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn where_last_times_song_starts() {
        assert_eq!(place_to_resume(83.4, 200.0), 83.4);
        assert_eq!(place_to_resume(83.4, 0.0), 83.4, "a length not known");
        assert_eq!(place_to_resume(1.9, 200.0), 0.0, "hardly begun");
        assert_eq!(place_to_resume(195.0, 200.0), 0.0, "nearly over");
        assert_eq!(place_to_resume(f64::NAN, 200.0), 0.0);
        assert_eq!(place_to_resume(-4.0, 200.0), 0.0);
    }

    #[test]
    fn a_song_is_not_tried_for_ever_at_the_same_place() {
        let last = ("a".to_string(), 40.0);
        assert!(worth_a_retry(None, "a", 0.0));
        assert!(!worth_a_retry(Some(&last), "a", 41.0));
        assert!(worth_a_retry(Some(&last), "a", 90.0), "it went on, and was cut again");
        assert!(worth_a_retry(Some(&last), "b", 0.0));
    }
}
