//! Plume Music's line on the Today page of Plume Suite (`plume_ui::today`): the song playing or paused, with its
//! title and artist. Called where Windows' media overlay is told the song changed (`update_smtc`): the file is
//! written only when the song, play / pause or the expected end (a seek) changes, never on a timer. When the app
//! closes the line becomes "last played"; a crash is judged by the hub (the process is gone).

use crate::{audio::Status, library::Track};
use plume_ui::today::{self, Kind, Line};
use std::sync::Mutex;

/// The song and play / pause, and the expected end (Unix seconds), last written: written again only when one
/// changes (the end: by a seek, not by a second of drift between two ticks).
static LAST: Mutex<Option<(String, Option<i64>)>> = Mutex::new(None);

/// The song now (None: nothing loaded).
pub fn publish(t: Option<&Track>, st: &Status) {
    let dir = crate::library::data_dir();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let Some(t) = t else {
        if last.as_ref().is_none_or(|(id, _)| !id.is_empty()) {
            today::publish(&dir, &[]);
            *last = Some((String::new(), None));
        }
        return;
    };
    // still loading (not started yet): not "paused"; the line comes when it plays
    if !st.playing && st.pos <= 0.0 && st.dur <= 0.0 {
        return;
    }
    let now = today::now();
    let dur = if st.dur > 1.0 { st.dur } else { t.dur };
    let start = now - st.pos.max(0.0) as i64;
    let end = (dur > 1.0).then(|| start + dur.ceil() as i64);
    let id = format!("{}\u{1}{}\u{1}{}", t.title, t.artist, st.playing);
    if let Some((was, was_end)) = last.as_ref()
        && *was == id
        && (!st.playing || same_end(*was_end, end))
    {
        return;
    }
    let line = if st.playing {
        let l = Line::new(Kind::MusicPlaying).title(&t.title).text(&t.artist).at(start);
        match end {
            Some(e) => l.until(e),
            None => l,
        }
    } else {
        Line::new(Kind::MusicPaused).title(&t.title).text(&t.artist).at(now)
    };
    today::publish(&dir, &[line]);
    *last = Some((id, end));
}

/// A few seconds apart is the same end (two ticks), more is a seek.
fn same_end(a: Option<i64>, b: Option<i64>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => (a - b).abs() <= 15,
        (None, None) => true,
        _ => false,
    }
}

/// The app closes: the song becomes the last one played.
pub fn closing(t: Option<&Track>) {
    if let Some(t) = t {
        let line = Line::new(Kind::MusicPlayed).title(&t.title).text(&t.artist).at(today::now());
        today::publish(&crate::library::data_dir(), &[line]);
    }
}
