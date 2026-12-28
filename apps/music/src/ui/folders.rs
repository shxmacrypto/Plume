//! The music folders followed as they change, and playlist files (M3U8) read and written.

use super::{App, ImportStage, Modal, order::Undo, with_app};
use crate::{
    art, files,
    i18n::{fill, tr},
    library::{self, Seen, Track},
    lyrics, m3u,
    watch::{Change, Watcher},
};
use plume_ui::Cx;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{LazyLock, atomic::Ordering, mpsc},
    time::{Duration, Instant},
};

/// A file gone is forgotten after this long: moved to another music folder, that one tells it up to 20 s later when
/// many files are moved (watch.rs).
const HOLD: Duration = Duration::from_secs(30);

/// What a folder told, read.
#[derive(Default)]
struct Told {
    seen: Seen,
    /// Files or folders that are not there any more, or a whole folder read again.
    gone: Vec<PathBuf>,
    /// Folders whose picture (cover.jpg…) changed.
    pictures: HashSet<PathBuf>,
}

impl Told {
    fn read(c: Change, folders: &[PathBuf]) -> Told {
        let mut t = Told::default();
        match c {
            Change::Whole(f) => {
                library::scan(std::slice::from_ref(&f), Some(&art::Kept::read()), &mut t.seen);
                t.gone.push(f);
            }
            Change::Paths(paths) => {
                let (mut done, mut dirs): (HashSet<PathBuf>, Vec<PathBuf>) = Default::default();
                for p in paths {
                    if art::is_beside(&p) {
                        t.pictures.extend(p.parent().map(|d| library::spelled(d, folders)));
                        continue;
                    }
                    let p = library::spelled(&p, folders);
                    // (told twice when only its capitals changed; a new folder is told with each file in it)
                    if !done.insert(p.clone()) || dirs.iter().any(|d| library::under(&p, d)) {
                        continue;
                    }
                    match std::fs::metadata(&p) {
                        Ok(m) if m.is_dir() => {
                            library::scan(std::slice::from_ref(&p), None, &mut t.seen);
                            // (read whole: the songs known in it that were not found are looked for too. Another folder
                            // may have taken the name of the one that held them)
                            t.gone.push(p.clone());
                            dirs.push(p);
                        }
                        Ok(_) => t.seen.file(&p),
                        Err(_) => t.gone.push(p),
                    }
                }
                // (the pictures of these files may be others)
                t.seen.covers.extend(t.seen.found.iter().filter_map(|t| t.path.as_deref()).map(art::file_source));
            }
        }
        t
    }

    fn nothing(&self) -> bool {
        self.seen.found.is_empty() && self.seen.named.is_empty() && self.gone.is_empty() && self.pictures.is_empty()
    }
}

/// Each old key with the last one its song has (moved twice in one look).
fn followed(moved: &[(String, String)]) -> HashMap<String, String> {
    let next: HashMap<&String, &String> = moved.iter().map(|(a, b)| (a, b)).collect();
    let mut out = HashMap::new();
    for (a, b) in moved {
        let mut last = b;
        // (never longer than the list, whatever it says)
        for _ in 0..moved.len() {
            let Some(n) = next.get(last) else { break };
            last = n;
        }
        if a != last {
            out.insert(a.clone(), last.clone());
        }
    }
    out
}

/// Songs kept whole in a list follow their files too. True: one did.
fn songs_moved<'a>(songs: impl Iterator<Item = &'a mut Track>, to: &HashMap<String, String>, lib: &HashMap<String, Track>) -> bool {
    let mut any = false;
    for t in songs {
        if let Some(new) = to.get(&t.key) {
            t.key.clone_from(new);
            if let Some(l) = lib.get(new) {
                t.path.clone_from(&l.path);
            }
            any = true;
        }
    }
    any
}

/// The words of the songs moved, one move after the other: a song moved twice is followed in order.
static WORDS: LazyLock<mpsc::Sender<Vec<(String, String)>>> = LazyLock::new(|| {
    let (tx, rx) = mpsc::channel::<Vec<(String, String)>>();
    std::thread::spawn(move || rx.iter().flatten().for_each(|(old, new)| lyrics::rekey(&old, &new)));
    tx
});

/// A file name offered for a playlist.
fn file_name(name: &str) -> String {
    let n = library::safe_name(name);
    if n.is_empty() { "Playlist".into() } else { n }
}

impl App {
    /// The folders of Settings are watched (again, when their list changed).
    pub(super) fn watch_folders(&mut self) {
        if self.watcher.as_ref().is_some_and(|w| w.folders == self.lib.folders) {
            return;
        }
        let (sender, folders, reads) = (self.win.sender(), self.lib.folders.clone(), self.folder_reads.clone());
        let on = move |c: Change| {
            // (on the watching thread: the files are read here, never in the window)
            reads.fetch_add(1, Ordering::SeqCst);
            let told = Told::read(c, &folders);
            if !told.nothing() {
                sender.send(move |h, cx| {
                    if let Some(app) = with_app(h) {
                        app.folder_changed(told, cx);
                    }
                });
            }
            reads.fetch_sub(1, Ordering::SeqCst);
        };
        self.watcher = None;
        self.watcher = Some(Watcher::start(&self.lib.folders, on));
    }

    fn folder_changed(&mut self, told: Told, cx: &mut Cx) {
        let Told { mut seen, gone, pictures } = told;
        self.note(format!("folder changed: {} found, {} gone", seen.found.len() + seen.named.len(), gone.len()));
        if !pictures.is_empty() {
            let beside = |p: &&PathBuf| p.parent().is_some_and(|d| pictures.contains(d));
            seen.covers.extend(self.lib.tracks.values().filter_map(|t| t.path.as_ref()).filter(beside).map(|p| art::file_source(p)));
        }
        let read: HashSet<PathBuf> = seen.found.iter().chain(&seen.named).filter_map(|t| t.path.clone()).collect();
        self.disk_told(seen, cx);
        let lost: Vec<PathBuf> = self.lib.files().into_iter().filter(|p| !read.contains(p) && gone.iter().any(|g| library::under(p, g))).collect();
        if lost.is_empty() {
            return;
        }
        let (sender, folders, reads) = (self.win.sender(), self.lib.folders.clone(), self.folder_reads.clone());
        std::thread::spawn(move || {
            let tell = |missing: HashSet<PathBuf>, wait: bool| {
                sender.send(move |h, cx| {
                    if let Some(app) = with_app(h) {
                        app.disk_told(Seen { missing, wait, ..Default::default() }, cx);
                    }
                });
            };
            let missing = library::missing(lost, &folders);
            if missing.is_empty() {
                return;
            }
            // moved to a place read already: at once. Else its new place may be told in a moment, by another folder
            tell(missing.clone(), true);
            let start = Instant::now();
            while start.elapsed() < HOLD || reads.load(Ordering::SeqCst) > 0 && start.elapsed() < HOLD * 20 {
                std::thread::sleep(Duration::from_secs(1));
            }
            tell(library::missing(missing.into_iter().collect(), &folders), false);
        });
    }

    /// What a look at the music folders told goes into the library, and everywhere the songs are.
    pub(super) fn disk_told(&mut self, mut seen: Seen, cx: &mut Cx) {
        seen.only_in(&self.lib.folders);
        let covers = std::mem::take(&mut seen.covers);
        // (a song without its file is out of sight at once, even while it waits for its new place)
        let lost = !seen.missing.is_empty();
        for s in &covers {
            self.forget_cover(s);
        }
        let moved = self.lib.changed(seen);
        self.keys_moved(&moved);
        if self.lib.dirty {
            self.lib.save();
            self.rows_for = None;
        } else if lost {
            self.rows_for = None;
        } else if covers.is_empty() {
            return;
        }
        cx.repaint();
    }

    /// Songs whose files were moved have another key (old, new): the player, the pages and what is kept of them follow.
    pub(super) fn keys_moved(&mut self, moved: &[(String, String)]) {
        if moved.is_empty() {
            return;
        }
        let to = followed(moved);
        let one = |k: &mut String| {
            if let Some(n) = to.get(k.as_str()) {
                k.clone_from(n);
            }
        };
        let list = |v: &mut Vec<String>| v.iter_mut().for_each(one);
        list(&mut self.queue);
        self.unshuffled.iter_mut().for_each(list);
        [&mut self.cur, &mut self.prepared].into_iter().flatten().for_each(|c| one(&mut c.1));
        self.loading.iter_mut().for_each(one);
        self.resume.iter_mut().for_each(|r| one(&mut r.0));
        self.radio_wait.iter_mut().for_each(|r| one(&mut r.1));
        self.trouble.rename(&one);
        for u in &mut self.undos {
            let (Undo::List { before, after, .. } | Undo::Queue { before, after }) = u;
            list(before);
            list(after);
        }
        list(&mut self.drag_list);
        list(&mut self.local_results);
        if let Some(j) = &mut self.jam {
            j.rename(&one);
        }
        // its words, its video: those on screen stay
        let mut loading = false;
        for w in [&mut self.lyrics, &mut self.lyr_other.lyrics].into_iter().flatten() {
            one(&mut w.0);
        }
        for w in [&mut self.lyrics_loading, &mut self.lyr_other.loading] {
            // (being looked for under the old key: asked again)
            loading |= w.take_if(|k| to.contains_key(k.as_str())).is_some();
        }
        self.words_asked.iter_mut().for_each(one);
        self.words_for.iter_mut().for_each(|w| one(&mut w.0));
        self.translated.iter_mut().for_each(|t| one(&mut t.key));
        self.others.iter_mut().for_each(|t| one(&mut t.key));
        [&mut self.clip, &mut self.clip_other].into_iter().flatten().for_each(|c| one(&mut c.key));
        self.clips_none = std::mem::take(&mut self.clips_none).into_iter().map(|k| to.get(&k).cloned().unwrap_or(k)).collect();
        self.xf.iter_mut().for_each(|x| {
            one(&mut x.from);
            one(&mut x.to);
        });
        self.recap_moved(&to);
        // the lists made for the person hold whole songs
        let lib = &self.lib.tracks;
        let mixes = self.homemix.saved.mixes.iter_mut().flat_map(|m| &mut m.tracks);
        if songs_moved(mixes, &to, lib) {
            self.homemix.saved.save();
        }
        let plan = &mut self.foryou.plan;
        if songs_moved(plan.rows.iter_mut().flat_map(|r| &mut r.tracks).chain(plan.mixes.iter_mut().flat_map(|m| &mut m.tracks)), &to, lib) {
            plan.save();
        }
        // (at once for the songs playing and next, so that their words are found under the new key; the others behind the
        // window: each is written to the disk for good)
        let near = |new: &String| [&self.cur, &self.prepared].into_iter().flatten().any(|c| c.1 == *new);
        let (now, later): (Vec<_>, Vec<_>) = to.into_iter().partition(|(_, new)| near(new));
        now.iter().for_each(|(old, new)| lyrics::rekey(old, new));
        if !later.is_empty() {
            let _ = WORDS.send(later);
        }
        if loading && let Some(t) = self.current().cloned() {
            self.load_lyrics(&t, false);
        }
        self.queue_dirty = true;
        self.rows_for = None;
    }

    /// "Remove" on a music folder: its songs go with it (`Library::drop_folder`), the queue goes on.
    pub(super) fn folder_dropped(&mut self, i: usize) {
        let mut used: HashSet<String> = self.queue.iter().chain(self.unshuffled.iter().flatten()).cloned().collect();
        used.extend([&self.cur, &self.prepared].into_iter().flatten().map(|c| c.1.clone()));
        used.extend(self.loading.clone());
        used.extend(self.resume.as_ref().map(|r| r.0.clone()));
        let folder = self.lib.folders[i].clone();
        self.lib.drop_folder(&folder, &used);
        self.lib.save();
        self.rows_for = None;
    }

    /// The picture of this source changed: read again when it is next drawn.
    pub(super) fn forget_cover(&mut self, src: &str) {
        self.covers_missing.forget(src);
        if let Some(o) = &mut self.overlay {
            o.forget_cover(src);
        }
        let k = art::key(src);
        let low = |x: &u64| (x ^ k) << 16 == 0;
        if !art::forget(src) && !self.drawn.iter().any(low) && !self.arts.contains_key(src) {
            return;
        }
        self.palettes.remove(&k);
        self.darks.remove(&k);
        // (the one made ready for "Now playing" too)
        self.arts_order.retain(|s| s != src);
        if let Some(a) = self.arts.remove(src) {
            self.stale_images.extend([a.big_key, a.blur_key]);
        }
        let old: Vec<u64> = self.drawn.iter().copied().filter(low).collect();
        self.drawn.retain(|x| !low(x));
        self.stale_images.extend(old);
    }

    // ───────────────────────── playlist files ─────────────────────────

    /// "Open a playlist file…", in the import dialog.
    pub(super) fn pick_list(&mut self, cx: &mut Cx) {
        let f = plume_ui::dialogs::pick_files(self.win.hwnd, tr("Open a playlist file (M3U8)…"));
        if let Some(f) = f.into_iter().next() {
            self.import_list(&f, cx);
        }
    }

    /// A playlist file becomes a playlist here (its songs are read on a thread).
    pub(super) fn import_list(&mut self, path: &Path, cx: &mut Cx) {
        if self.edit_for.take().is_some() {
            cx.after(|w| w.edit_hide());
        }
        self.modal = Some(Modal::Import { stage: ImportStage::Reading });
        self.list_import += 1;
        let (n, path, known, sender) = (self.list_import, path.to_path_buf(), self.lib.folders.clone(), self.win.sender());
        std::thread::spawn(move || {
            let r = if m3u::is_list(&path) { m3u::read(&path, &known).map_err(|e| e.to_string()) } else { Err("not a list".into()) };
            sender.send(move |h, cx| {
                let Some(app) = with_app(h) else { return };
                // (cancelled, or another one was opened since)
                if app.list_import != n || !matches!(app.modal, Some(Modal::Import { stage: ImportStage::Reading })) {
                    return;
                }
                app.list_read(r, cx);
                cx.repaint();
            });
        });
        cx.repaint();
    }

    fn list_read(&mut self, r: Result<m3u::Read, String>, cx: &mut Cx) {
        let r = match r {
            Ok(r) if !r.tracks.is_empty() || !r.missing.is_empty() => r,
            other => {
                self.note(format!("playlist file: {:?}", other.err()));
                self.modal = Some(Modal::Import { stage: ImportStage::Failed(tr("There is no playlist to read in this file.").into()) });
                return;
            }
        };
        let keys = self.lib.take_in(r.tracks);
        let listed = keys.len() + r.missing.len();
        if keys.is_empty() {
            self.modal = Some(Modal::Import { stage: ImportStage::Failed(tr("None of the songs of this playlist file were found on this PC.").into()) });
            return;
        }
        let (id, found) = (self.lib.new_playlist(&r.name), keys.len());
        if let Some(p) = self.lib.playlist_mut(&id) {
            p.tracks = keys;
        }
        self.lib.save();
        self.rows_for = None;
        self.modal =
            Some(Modal::Import { stage: ImportStage::Done { playlist: id, found, missing: r.missing, capped: false, again: None, listed, declared: None } });
        cx.repaint();
    }

    /// "Save as a playlist file…" in a playlist's menu.
    pub(super) fn export_list(&mut self, id: &str, cx: &mut Cx) {
        let Some((name, keys)) = self.lib.playlist(id).map(|p| (p.name.clone(), p.tracks.clone())) else { return };
        let kinds = [("M3U8", "*.m3u8")];
        let Some(dest) = plume_ui::dialogs::save_as(self.win.hwnd, tr("Save as a playlist file (M3U8)…"), &file_name(&name), "m3u8", &kinds) else { return };
        let (text, left) = m3u::write(&name, &keys, &self.lib, dest.parent().unwrap_or(Path::new("")));
        match files::save(&dest, text.as_bytes()) {
            Ok(()) if left == 0 => self.say(tr("Playlist file saved"), cx),
            Ok(()) => self.say(fill(tr("Playlist file saved, without {n} songs that are not on this PC any more"), &[&left.to_string()]), cx),
            Err(e) => {
                self.note(format!("export: {e}"));
                self.say(tr("The file could not be written there."), cx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_moved_twice_is_followed_to_its_end() {
        let m = |a: &str, b: &str| (a.to_string(), b.to_string());
        let f = followed(&[m("a", "b"), m("b", "c"), m("x", "y"), m("p", "q"), m("q", "p")]);
        assert_eq!((f["a"].as_str(), f["b"].as_str(), f["x"].as_str()), ("c", "c", "y"));
    }

    #[test]
    fn the_lists_made_for_the_person_follow_a_song_moved() {
        let t = |key: &str, path: &str| Track { key: key.into(), path: Some(path.into()), ..Default::default() };
        let mut kept = [t("f:a", "a"), t("f:other", "other")];
        let to = HashMap::from([("f:a".to_string(), "f:b".to_string())]);
        let lib = HashMap::from([("f:b".to_string(), t("f:b", "B"))]);
        assert!(songs_moved(kept.iter_mut(), &to, &lib));
        assert_eq!((kept[0].key.as_str(), kept[0].path.clone()), ("f:b", Some("B".into())));
        assert_eq!(kept[1].key, "f:other");
        assert!(!songs_moved(kept.iter_mut(), &to, &lib));
    }

    /// What Windows tells of a folder, read once: a folder with its files, a picture for its songs, a file renamed.
    #[test]
    fn what_a_folder_tells_is_read_once() {
        let d = crate::files::tests::scratch("told");
        let album = d.join("Album");
        std::fs::create_dir_all(&album).unwrap();
        for n in ["a.wav", "B.wav"] {
            std::fs::write(album.join(n), include_bytes!("../testdata/tone.wav")).unwrap();
        }
        let folders = [d.clone()];
        let t =
            Told::read(Change::Paths(vec![album.clone(), album.join("B.wav"), album.join("a.wav"), album.join("cover.jpg"), album.join("gone.wav")]), &folders);
        // (the folder told and read: what the library knew in it, and is not there, is looked for)
        assert_eq!((t.seen.found.len(), t.seen.covers.len(), t.gone.clone()), (2, 2, vec![album.clone()]));
        assert_eq!(t.pictures, HashSet::from([album.clone()]));
        // its capitals alone changed: told under both names
        let t = Told::read(Change::Paths(vec![album.join("B.wav"), album.join("b.wav"), album.join("gone.wav")]), &folders);
        assert_eq!(t.seen.found.iter().map(|t| t.path.clone().unwrap()).collect::<Vec<_>>(), [album.join("B.wav")]);
        assert_eq!(t.gone, [album.join("gone.wav")]);
        assert!(!t.nothing() && Told::read(Change::Paths(vec![]), &folders).nothing());
        let _ = std::fs::remove_dir_all(&d);
    }
}
