//! What the window tells the cache (the plays of the songs, the songs it must not touch, the room it has), and the
//! replacement of songs by their other version (explicit or clean) in the playlists, in the background.

use super::{App, Dl, with_app};
use crate::{
    cache::{self, Info, Job, Snapshot},
    i18n::{fill, tr},
    library::{Track, now},
    yt,
};
use plume_ui::Cx;
use std::{
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

/// The other version of a song is looked for again after this long (it may have come out since).
const CHECK_AGAIN: u64 = 30 * 86_400;

/// The replacement running: songs looked at, songs to look at, songs replaced; and how to stop it.
pub struct Versions {
    pub done: usize,
    pub total: usize,
    pub replaced: usize,
    pub stop: Arc<AtomicBool>,
}

/// The replacement stopped by `stop` ends by itself: it is over, and this many songs were replaced. None: it was stopped
/// before, and the one running now (if any) is another, left alone.
fn run_over(running: &mut Option<Versions>, stop: &Arc<AtomicBool>) -> Option<usize> {
    running.take_if(|v| Arc::ptr_eq(&v.stop, stop)).map(|v| v.replaced)
}

impl App {
    /// Songs the cache must leave alone now (library keys): the one playing or loading, the next, the previous ones,
    /// those being downloaded for good (copied from the cache).
    fn cache_protected(&self) -> HashSet<String> {
        let mut keys: HashSet<String> = HashSet::new();
        keys.extend(self.cur.as_ref().map(|c| c.1.clone()));
        keys.extend(self.prepared.as_ref().map(|c| c.1.clone()));
        keys.extend(self.loading.clone());
        keys.extend(self.cache_offs.current.clone());
        keys.extend(self.cache_offs.before.clone());
        for i in [self.qpos.checked_sub(1), Some(self.qpos), Some(self.qpos + 1), self.next_index()].into_iter().flatten() {
            keys.extend(self.queue.get(i).cloned());
        }
        keys.extend(self.downloads.iter().filter(|(_, d)| matches!(d, Dl::Queued | Dl::Running)).map(|(k, _)| k.clone()));
        keys
    }

    /// What the cache must know now.
    pub fn cache_snapshot(&self) -> Snapshot {
        let dir = cache::dir();
        let mut infos = HashMap::new();
        let mut protect = HashSet::new();
        for t in self.lib.tracks.values() {
            let Some(name) = yt::cache_name(t) else { continue };
            // (a file of the library inside the cache folder is never deleted)
            if t.path.as_ref().is_some_and(|p| p.starts_with(&dir)) {
                protect.insert(name.clone());
            }
            infos.insert(name, Info { plays: t.plays, last: t.last, liked: t.liked, saved: t.local() });
        }
        for k in self.cache_protected() {
            if let Some(name) = self.lib.tracks.get(&k).and_then(yt::cache_name) {
                protect.insert(name);
            }
        }
        Snapshot { infos, protect, limit: self.set.cache_mb * 1024 * 1024, keep_plays: self.set.cache_keep_plays.max(1) }
    }

    /// Tells the cache what changed, and gives it some work.
    pub fn cache_refresh(&mut self, job: Option<Job>) {
        cache::update(self.cache_snapshot());
        if let Some(j) = job {
            cache::request(j);
        }
    }

    /// A song starts: the one heard before may be a one-off; those heard once long enough ago go.
    pub fn cache_started(&mut self) {
        let Some(key) = self.cur.as_ref().map(|c| c.1.clone()) else { return };
        if self.in_jam() {
            self.cache_refresh(Some(Job::Trim));
            return;
        }
        let keep = self.set.cache_keep_plays.max(1);
        let lib = &self.lib;
        let once = |k: &str| lib.tracks.get(k).is_some_and(|t| !t.local() && (t.yt.is_some() || t.url.is_some()) && !t.liked && t.plays < keep);
        self.cache_offs.started(&key, once);
        let protect = self.cache_protected();
        let due = self.cache_offs.due(self.set.cache_drop_after, |k| protect.contains(k), once);
        let names: Vec<String> = due.iter().filter_map(|k| lib.tracks.get(k)).filter_map(yt::cache_name).collect();
        if !names.is_empty() {
            self.note(format!("cache: heard once {}", due.join(" ")));
        }
        self.cache_refresh(Some(if names.is_empty() { Job::Trim } else { Job::Drop(names) }));
    }

    /// The other folders that grow with use, back under their limits (once a launch): the covers, animated covers and
    /// lyrics of the library's songs stay (they are what plays offline).
    pub fn folders_trim(&mut self) {
        // the library could not be read: its songs are not known, so nothing is trimmed
        if self.lib.frozen {
            return;
        }
        let mut keep = cache::Keep::default();
        for t in self.lib.tracks.values() {
            keep.covers.extend(crate::art::stems(t));
            keep.motion.insert(crate::art::motion_stem(t));
            keep.lyrics.insert(crate::lyrics::record_stem(&t.key));
        }
        cache::request(Job::Folders(Box::new(keep)));
    }

    pub fn cache_clear(&mut self, cx: &mut Cx) {
        self.cache_cleared = true;
        self.cache_refresh(Some(Job::Clear));
        cx.repaint();
    }

    // ───────────────────────── explicit and clean versions ─────────────────────────

    /// Replaces, in the background, the songs of the playlists and the liked songs by the version the person prefers.
    pub fn versions_start(&mut self, cx: &mut Cx) {
        let Some(want) = self.set.want_explicit() else {
            self.say(tr("Choose a version to prefer first."), cx);
            return;
        };
        if self.versions.is_some() {
            return;
        }
        if !yt::can_ask() && std::env::var_os("PLUME_MUSIC_TEST_PORT").is_none() {
            // (the search needs no yt-dlp, but playing the new songs does)
            self.modal = Some(super::Modal::Tools);
            cx.repaint();
            return;
        }
        let t0 = now();
        let mut seen = HashSet::new();
        let keys: Vec<String> =
            self.lib.playlists.iter().flat_map(|p| p.tracks.iter().cloned()).chain(self.lib.liked()).filter(|k| seen.insert(k.clone())).collect();
        let todo: Vec<Track> = keys
            .iter()
            .filter_map(|k| self.lib.tracks.get(k))
            // a clean wish trusts "not explicit"; an explicit one checks the songs whose badge may be unknown
            // (a song that never came out has no other version: what is found under its name is another song)
            .filter(|t| t.upload.is_none() && t.yt.is_some() && !t.local() && t.explicit != want && t0.saturating_sub(t.checked) > CHECK_AGAIN)
            .cloned()
            .collect();
        if todo.is_empty() {
            self.say(tr("Nothing to replace"), cx);
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.versions = Some(Versions { done: 0, total: todo.len(), replaced: 0, stop: stop.clone() });
        let sender = self.win.sender();
        std::thread::spawn(move || {
            for t in todo {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let r = yt::find_version(&t, want);
                let st = stop.clone();
                sender.send(move |h, cx| {
                    if let Some(app) = with_app(h)
                        && !st.load(Ordering::Relaxed)
                    {
                        app.versions_step(&t.key, r, want, cx);
                    }
                });
                // gently: one search at a time
                std::thread::sleep(Duration::from_millis(if cfg!(feature = "test-hook") { 30 } else { 350 }));
            }
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h)
                    && let Some(n) = run_over(&mut app.versions, &stop)
                {
                    app.say(fill(tr("Songs replaced: {n}"), &[&n.to_string()]), cx);
                    cx.repaint();
                }
            });
        });
        cx.repaint();
    }

    fn versions_step(&mut self, key: &str, r: Result<yt::Version, String>, want: bool, cx: &mut Cx) {
        let Some(v) = self.versions.as_mut() else { return };
        v.done += 1;
        // the network failed: looked at again next time
        let Ok(found) = r else { return };
        if let Some(t) = self.lib.tracks.get_mut(key) {
            t.checked = now();
            if let Some(e) = found.itself {
                t.explicit = e;
            }
            self.lib.dirty = true;
        }
        if found.itself != Some(want)
            && let Some(other) = found.other
        {
            let new = other.key.clone();
            if self.lib.swap(key, other) {
                self.note(format!("version {key} -> {new}"));
                if let Some(v) = self.versions.as_mut() {
                    v.replaced += 1;
                }
                self.rows_for = None;
            }
        }
        cx.repaint();
    }

    pub fn versions_stop(&mut self) {
        if let Some(v) = self.versions.take() {
            v.stop.store(true, Ordering::Relaxed);
        }
    }

    pub fn versions_undo(&mut self, cx: &mut Cx) {
        self.versions_stop();
        let n = self.lib.undo_swaps();
        self.rows_for = None;
        let n = n.to_string();
        self.say(fill(tr("Songs put back: {n}"), &[&n]), cx);
    }

    /// Search results and radios: the wanted version of each song when both are there (and the badge learnt).
    pub fn versions_in(&mut self, list: Vec<Track>) -> Vec<Track> {
        for t in &list {
            if let Some(known) = self.lib.tracks.get_mut(&t.key)
                && t.yt.is_some()
                && known.explicit != t.explicit
            {
                known.explicit = t.explicit;
            }
        }
        self.set.versions(list)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Stop, then the button again at once: the end of the first replacement (it was in a search) neither ends the
    /// second nor says its count.
    #[test]
    fn a_replacement_stopped_leaves_the_next_one_alone() {
        let run = |replaced| Versions { done: 3, total: 9, replaced, stop: Arc::new(AtomicBool::new(false)) };
        let first = run(1);
        let second = run(2);
        let (one, two) = (first.stop.clone(), second.stop.clone());
        let mut running = Some(second);
        assert_eq!(run_over(&mut running, &one), None);
        assert!(running.is_some());
        assert_eq!(run_over(&mut running, &two), Some(2));
        assert!(running.is_none());
        assert_eq!(run_over(&mut running, &two), None);
    }
}
