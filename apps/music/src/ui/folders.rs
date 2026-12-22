//! The music folders followed as they change, and playlist files (M3U8) read and written.

use super::{App, ImportStage, Modal, with_app};
use crate::{
    art, files,
    i18n::{fill, tr},
    library::{self, Track},
    m3u,
    watch::{Change, Watcher},
};
use plume_ui::Cx;
use std::path::{Path, PathBuf};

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
        let sender = self.win.sender();
        let on = move |c: Change| {
            // (on the watching thread: the files are read here, never in the window)
            let (mut found, mut gone) = (Vec::new(), Vec::new());
            match c {
                Change::Whole(f) => {
                    library::scan(std::slice::from_ref(&f), |t| found.push(t));
                    gone.push(f);
                }
                Change::Paths(paths) => {
                    for p in paths {
                        if p.is_dir() {
                            library::scan(&[p], |t| found.push(t));
                        } else if p.is_file() {
                            found.extend(library::read_file(&p));
                        } else {
                            gone.push(p);
                        }
                    }
                }
            }
            if found.is_empty() && gone.is_empty() {
                return;
            }
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.folder_changed(found, &gone, cx);
                }
            });
        };
        self.watcher = None;
        self.watcher = Some(Watcher::start(&self.lib.folders, on));
    }

    fn folder_changed(&mut self, found: Vec<Track>, gone: &[PathBuf], cx: &mut Cx) {
        self.note(format!("folder changed: {} found, {} gone", found.len(), gone.len()));
        for t in &found {
            if let Some(s) = art::source(t) {
                self.forget_cover(&s);
            }
        }
        let moved = self.lib.changed(found, gone);
        for (from, to) in moved {
            for k in self.queue.iter_mut().chain(self.unshuffled.iter_mut().flatten()).filter(|k| **k == from) {
                k.clone_from(&to);
            }
            for c in [&mut self.cur, &mut self.prepared].into_iter().flatten().filter(|c| c.1 == from) {
                c.1.clone_from(&to);
            }
            if let Some(r) = self.resume.as_mut().filter(|r| r.0 == from) {
                r.0.clone_from(&to);
            }
            self.queue_dirty = true;
        }
        if self.lib.dirty {
            self.lib.save();
            self.rows_for = None;
            cx.repaint();
        }
    }

    /// The picture of this source changed: read again when it is next drawn.
    pub(super) fn forget_cover(&mut self, src: &str) {
        self.covers_none.remove(src);
        let k = art::key(src);
        let low = |x: &u64| (x ^ k) << 16 == 0;
        if !art::forget(src) && !self.drawn.iter().any(low) {
            return;
        }
        self.palettes.remove(&k);
        self.darks.remove(&k);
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
