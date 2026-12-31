//! The restore page: the backups by date with what each one changed, the files of the one chosen (or only what changed
//! in it), a search by name over all that is kept, and the different versions of one file.

use super::{
    App, Browse, Field, Id, MenuKind, Zone,
    paint::{I_HISTORY, fit_middle},
    with_app,
};
use crate::{
    engine::{self, Change, Found, Kind, Snapshot},
    i18n::{self, fill, tr},
    sys,
};
use plume_ui::{
    Align, Btn, Canvas, Color, Font, PaintCx, Rect, Role, St, icons,
    parts::{self, Word, word},
    rect,
};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

/// Results shown at most.
const LIMIT: usize = 2000;
const SNAP_H: f32 = 50.0;
/// Rows of the files: a folder's, and those of a list (the folder of each file under its name).
const ROW_H: f32 = 36.0;
const FOUND_H: f32 = 46.0;

/// A list of files that takes the place of the folder: the results of a search, or what a backup changed.
pub struct List {
    /// What was typed (None: what changed in the backup `of`).
    pub query: Option<String>,
    /// The snapshot whose changes are listed.
    pub of: PathBuf,
    pub items: Vec<Found>,
    /// Still being made.
    pub busy: bool,
    stop: Arc<AtomicBool>,
}

impl Drop for List {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl App {
    /// The snapshot the selection comes from: the one a found file is in, otherwise the one chosen by its date.
    pub fn from(&self) -> Option<&Snapshot> {
        match (&self.list, self.sel) {
            (Some(l), Some(i)) => {
                let f = l.items.get(i)?;
                self.snaps.iter().find(|s| s.path == f.snap)
            }
            _ => self.snaps.get(self.snap),
        }
    }

    /// The version before `i`, which its changes are measured from.
    fn before(&self, i: usize) -> Option<&Snapshot> {
        self.snaps.get(i + 1..)?.iter().find(|s| s.kind == Kind::Version)
    }

    /// `work` gives the files; what it says before its end is shown at once.
    fn list_with(
        &mut self,
        query: Option<String>,
        of: PathBuf,
        work: impl FnOnce(&AtomicBool, &mut dyn FnMut(Vec<Found>)) -> Option<Vec<Found>> + Send + 'static,
    ) {
        let stop = Arc::new(AtomicBool::new(false));
        self.sel = None;
        self.history.clear();
        self.scroll[Zone::Rows as usize] = 0.0;
        self.list = Some(List { query, of, items: Vec::new(), busy: true, stop: stop.clone() });
        let (mine, first) = (stop.clone(), stop.clone());
        let sender = self.win.sender();
        self.bg(
            move || {
                work(&stop, &mut |found| {
                    let first = first.clone();
                    sender.send(move |h, cx| {
                        if let Some(app) = with_app(h) {
                            app.fill_list(&first, found, true);
                            cx.repaint();
                        }
                    });
                })
            },
            move |app, found, _| {
                if let Some(found) = found {
                    app.fill_list(&mine, found, false);
                }
            },
        );
    }

    /// The files of the list made by the work `of` (its stop flag). The row chosen meanwhile stays chosen.
    fn fill_list(&mut self, of: &Arc<AtomicBool>, found: Vec<Found>, busy: bool) {
        // (another search, or the folder again: this answer is not wanted any more)
        let Some(l) = self.list.as_mut().filter(|l| Arc::ptr_eq(&l.stop, of)) else { return };
        let chosen = self.sel.and_then(|i| l.items.get(i)).cloned();
        l.items = found;
        l.busy = busy;
        self.sel = chosen.and_then(|f| {
            let i = l.items.iter().position(|x| x.rel == f.rel)?;
            // (with the version of it that was chosen)
            l.items[i] = f;
            Some(i)
        });
        if self.sel.is_none() {
            self.history.clear();
        }
    }

    /// The text of the search field changed.
    pub fn search(&mut self, text: String) {
        self.query = text;
        let q = self.query.trim().to_string();
        if q.is_empty() {
            self.close_list();
            return;
        }
        let snaps = self.snaps.clone();
        let words = q.clone();
        self.list_with(Some(q), PathBuf::new(), move |stop, said| engine::find(&words, &snaps, LIMIT, stop, said));
    }

    /// "Only what changed": the files of the chosen backup that differ from the one before; again: its folders.
    pub fn toggle_changes(&mut self) {
        let Some(s) = self.snaps.get(self.snap) else { return };
        if self.list.as_ref().is_some_and(|l| l.query.is_none()) {
            return self.close_list();
        }
        self.query.clear();
        let (path, prev) = (s.path.clone(), self.before(self.snap).map(|p| p.path.clone()));
        self.list_with(None, path.clone(), move |stop, _| engine::changes(&path, prev.as_deref(), stop));
    }

    /// Back to the folders of the chosen backup.
    pub fn close_list(&mut self) {
        self.query.clear();
        if self.list.take().is_some() {
            self.list_dir();
        }
    }

    /// The rows on the screen are still those of the folder before: they cannot be chosen under the new one's name.
    fn late(&self) -> bool {
        self.list.is_none() && self.dir_now().as_ref() != Some(&self.rows_of)
    }

    pub fn row_count(&self) -> usize {
        self.list.as_ref().map_or(self.rows.len(), |l| l.items.len())
    }

    /// A row takes the selection: where it goes back to, and the other versions of it, are looked up.
    pub fn select_row(&mut self, i: usize) {
        if i >= self.row_count() || self.late() {
            return;
        }
        self.sel = Some(i);
        self.look_up();
        // the row stays in sight
        let k = Zone::Rows as usize;
        let h = if self.list.is_some() { FOUND_H } else { ROW_H };
        let (top, view) = (i as f32 * h, self.areas[k].h);
        if top < self.scroll[k] {
            self.scroll[k] = top;
        } else if view > 0.0 && top + h > self.scroll[k] + view {
            self.scroll[k] = top + h - view;
        }
    }

    fn look_up(&mut self) {
        self.history.clear();
        let (Some(snap), Some(rel)) = (self.from().map(|s| s.path.clone()), self.restore_rel()) else { return };
        let sources = self.shown_sources();
        let (snaps, wanted) = (self.snaps.clone(), rel.clone());
        self.bg(
            move || (engine::origins(&snap, &sources), engine::history(&snaps, &rel), snap),
            move |app, (origins, history, snap), _| {
                if app.restore_rel().as_ref() == Some(&wanted) && app.from().is_some_and(|s| s.path == snap) {
                    app.origins = (snap, origins);
                    app.history = history;
                }
            },
        );
    }

    /// Another version of the selected file: from now on the buttons put that one back.
    pub fn take_version(&mut self, k: usize) {
        let (Some(&(snap, size, modified)), Some(rel)) = (self.history.get(k), self.restore_rel()) else { return };
        let Some(path) = self.snaps.get(snap).map(|s| s.path.clone()) else { return };
        match (&mut self.list, self.sel) {
            (Some(l), Some(i)) => {
                if let Some(f) = l.items.get_mut(i) {
                    (f.snap, f.size, f.modified) = (path, size, modified);
                }
                self.look_up();
            }
            _ => {
                // the folder of that backup, the same file chosen in it
                self.snap = snap;
                self.want = rel.file_name().map(|n| n.to_string_lossy().into_owned());
                self.list_dir();
            }
        }
    }

    /// Enter or a double click: into a folder; from a list, to the folder that holds the file.
    pub fn open_row(&mut self, i: usize) {
        if let Some(l) = &self.list {
            let Some(f) = l.items.get(i) else { return };
            let Some(snap) = self.snaps.iter().position(|s| s.path == f.snap) else { return };
            let mut parts: Vec<String> = f.rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
            self.want = parts.pop();
            self.path = parts;
            self.snap = snap;
            self.query.clear();
            self.list = None;
            return self.list_dir();
        }
        if let Some(e) = self.rows.get(i)
            && e.dir
            && !self.late()
        {
            self.path.push(e.name.clone());
            self.list_dir();
        }
    }

    // ───────────────────────── drawing ─────────────────────────

    pub(super) fn snap_title(&self, s: &Snapshot) -> String {
        let now = engine::now();
        let label = i18n::when(s.time, now);
        // two backups in the same minute: the seconds tell them apart
        if self.snaps.iter().any(|o| o.path != s.path && o.kind == s.kind && i18n::when(o.time, now) == label) {
            return format!("{label}:{:02}", sys::local(s.time).second);
        }
        label
    }

    /// What the restore page can show: the plans, then the other backups opened.
    pub(super) fn shown_names(&self) -> Vec<String> {
        // (a folder's name comes from the drive)
        self.store.plans.iter().map(|p| p.name.clone()).chain(self.others.iter().map(|o| engine::shown(&o.0))).collect()
    }

    pub(super) fn paint_restore(&mut self, c: &mut Canvas, cx: &PaintCx, x0: f32, cw: f32) {
        let t = self.theme.clone();
        let sub = tr("Pick a backup by its date, then a file or a folder to put back.");
        let mut top = c.page_title(x0, parts::TITLE_H, cw - 140.0, tr("Restore"), sub);
        if self.store.plans.is_empty() && self.others.is_empty() {
            let area = rect(x0, top, cw, (cx.h - top) * 0.8);
            let y = c.empty(area, &I_HISTORY, tr("No backup plan yet"), tr("Create a plan first: its backups will show here."));
            // (a new PC, its backups of the old one on a drive: the way to them is here)
            let (b, o) = (Btn::new(tr("Create a plan")).primary(), Btn::new(tr("Open other backups…")));
            let (w, ow) = (c.btn_w(&b), c.btn_w(&o));
            let x = x0 + (cw - w - 10.0 - ow) / 2.0;
            self.button(c, rect(x, y, w, parts::BTN_H), &b, Id::NewPlan);
            self.button(c, rect(x + w + 10.0, y, ow, parts::BTN_H), &o, Id::ROpen);
            return;
        }
        // which plan, and the search over all its backups
        let fw = 300.0f32.min(cw * 0.42);
        let room = cw - fw - 16.0 - parts::BTN_H - 8.0;
        let names = self.shown_names();
        let end = if names.len() > 1 {
            let labels: Vec<&str> = names.iter().map(String::as_str).collect();
            let w = c.choices_w(&labels);
            let chosen = self.other.map_or(self.rplan, |k| self.store.plans.len() + k);
            if w <= room {
                let ids: Vec<Id> = (0..labels.len()).map(|k| self.shown_id(k)).collect();
                self.choices(c, rect(x0, top, w, parts::BTN_H), &labels, chosen, &ids);
                w
            } else {
                let name = labels.get(chosen).copied().unwrap_or("");
                let r = rect(x0, top, c.drop_w(name).min(room), parts::BTN_H);
                c.drop(r, tr("Backups"), name, self.st(Id::RPlans), &Id::RPlans);
                self.hit(r, Id::RPlans);
                r.w
            }
        } else {
            let name = names.first().map(String::as_str).unwrap_or("");
            let w = c.text_width(name, Font::Title).ceil().min(room);
            c.text(name, rect(x0, top, w + 2.0, parts::BTN_H), Font::Title, t.t1, Align::Left);
            w
        };
        let r = rect(x0 + end + 8.0, top, parts::BTN_H, parts::BTN_H);
        self.button(c, r, &Btn::round(&icons::FOLDER, tr("Open other backups…")), Id::ROpen);
        let fr = rect(x0 + cw - fw, top - 1.0, fw, parts::FIELD_H);
        self.field(c, fr, Field::Find, tr("Find a file in every backup"), t.bg);
        if !self.query.is_empty() {
            let r = rect(fr.right() - 30.0, fr.y + 5.0, 24.0, 24.0);
            self.button(c, r, &Btn::round(&icons::CLOSE, word(Word::Clear)), Id::FindClear);
        }
        top += parts::BTN_H + 16.0;
        let h = cx.h - top - 20.0;
        let lw = 236.0;
        self.paint_dates(c, rect(x0, top, lw, h));
        self.paint_files(c, rect(x0 + lw + 14.0, top, cw - lw - 14.0, h));
    }

    /// The backups, newest first: when, and what each one changed.
    fn paint_dates(&mut self, c: &mut Canvas, left: Rect) {
        let t = self.theme.clone();
        c.card(left);
        let la = left.inset_xy(8.0, 8.0);
        let msg = match self.browse {
            Browse::Loading if self.snaps.is_empty() => Some(tr("Looking for the backups…")),
            Browse::Missing => Some(tr("The destination is not available: plug in the drive or check the network share.")),
            Browse::Ready if self.snaps.is_empty() => Some(tr("No backup yet.")),
            _ => None,
        };
        if let Some(msg) = msg {
            let mh = c.text_height(msg, la.w - 20.0, Font::Body);
            c.text_block(msg, rect(la.x + 10.0, la.y + 10.0, la.w - 20.0, mh), Font::Body, t.t2);
            return;
        }
        // while a found file is selected, the backup it comes from is the one shown
        let here = self.from().map(|s| s.path.clone());
        let mut y = self.begin_zone(c, Zone::Snaps, la);
        let first = self.snaps.iter().position(|s| Some(&s.path) == here.as_ref()).unwrap_or(0);
        for i in 0..self.snaps.len() {
            let r = rect(la.x, y, la.w - 6.0, SNAP_H - 2.0);
            y += SNAP_H;
            if r.bottom() < la.y || r.y > la.bottom() {
                continue;
            }
            let s = self.snaps[i].clone();
            let id = Id::Snap(i);
            let title = self.snap_title(&s);
            c.list_row(r, &title, self.st(id).on(i == first && here.is_some()), i == first, &id);
            c.text(&title, rect(r.x + 12.0, r.y + 5.0, r.w - 24.0, 20.0), Font::BodyBold, t.t1, Align::Left);
            let oldest = self.before(i).is_none();
            let words = snap_words(&s, oldest);
            let warn = s.kind == Kind::Deleted || !s.complete;
            let ink = if warn { parts::readable(t.orange, if t.dark { Color::hex(0x242426) } else { Color::hex(0xffffff) }) } else { t.t3 };
            c.text(&words, rect(r.x + 12.0, r.y + 24.0, r.w - 24.0, 18.0), Font::Small, ink, Align::Left);
            self.hit(r, id);
        }
        self.end_zone(c, Zone::Snaps, y);
    }

    fn paint_files(&mut self, c: &mut Canvas, right: Rect) {
        let t = self.theme.clone();
        c.card(right);
        if self.snaps.get(self.snap).is_none() {
            return;
        }
        let (rx, rw) = (right.x + 14.0, right.w - 28.0);
        let hy = right.y + 10.0;
        let foot = 100.0;
        // ── above: where one is, and "only what changed"
        let mut end = right.right() - 14.0;
        let version = self.snaps[self.snap].kind == Kind::Version && self.before(self.snap).is_some();
        let changes = self.list.as_ref().is_some_and(|l| l.query.is_none());
        if (version && self.list.is_none()) || changes {
            let b = Btn::new(tr("Only what changed"));
            let w = c.btn_w(&b);
            end -= w;
            let st = self.st(Id::Changes).on(changes);
            self.button_st(c, rect(end, hy, w, parts::BTN_H), &b, st, Id::Changes);
            end -= 10.0;
        }
        if let Some(l) = &self.list {
            let n = l.items.len() as u64;
            let title = match &l.query {
                _ if l.busy => tr("Looking at the files…").to_string(),
                Some(q) => format!("{q}  ·  {}", i18n::files(n)),
                None => {
                    let when = self.snaps.iter().find(|s| s.path == l.of).map(|s| self.snap_title(s)).unwrap_or_default();
                    format!("{when}  ·  {}", i18n::files(n))
                }
            };
            c.text(&title, rect(rx + 6.0, hy, end - rx - 6.0, parts::BTN_H), Font::BodyBold, t.t1, Align::Left);
        } else {
            self.paint_crumbs(c, rx, hy, end);
        }
        // ── the files
        let (size_w, date_w) = (84.0, 132.0);
        let name_w = rw - size_w - date_w - 62.0;
        let cy = hy + parts::BTN_H + 8.0;
        let nx = rx + 36.0;
        c.text(tr("Name"), rect(nx, cy, name_w, 22.0), Font::Small, t.t3, Align::Left);
        c.text(tr("Size"), rect(nx + name_w, cy, size_w, 22.0), Font::Small, t.t3, Align::Right);
        c.text(tr("Modified"), rect(nx + name_w + size_w + 16.0, cy, date_w, 22.0), Font::Small, t.t3, Align::Left);
        c.hline(rx, cy + 24.0, rw, t.sep);
        let ra = rect(right.x + 6.0, cy + 28.0, right.w - 12.0, right.bottom() - foot - cy - 32.0);
        let now = engine::now();
        let busy = self.list.as_ref().is_some_and(|l| l.busy);
        let n = self.row_count();
        if n == 0 && !busy {
            let (title, words) = match self.list.as_ref().map(|l| l.query.is_some()) {
                Some(true) => (tr("Nothing found"), tr("No file kept in these backups has this name.")),
                Some(false) => (tr("Nothing had changed"), tr("This backup holds the same files as the one before.")),
                None => (tr("This folder is empty."), ""),
            };
            c.clip(ra);
            c.empty(ra, if self.list.is_some() { &icons::SEARCH } else { &icons::FOLDER }, title.trim_end_matches('.'), words);
            c.unclip();
        }
        let rh = if self.list.is_some() { FOUND_H } else { ROW_H };
        let y0 = self.begin_zone(c, Zone::Rows, ra);
        let first = (((ra.y - y0) / rh).floor().max(0.0) as usize).min(n);
        let last = (((ra.bottom() - y0) / rh).ceil().max(0.0) as usize).min(n);
        let stop = self.sel.filter(|s| (first..last).contains(s)).unwrap_or(first);
        for i in first..last {
            let r = rect(ra.x, y0 + i as f32 * rh, ra.w - 8.0, rh - 2.0);
            let (name, folder, dir, size, modified, change) = match &self.list {
                Some(l) => {
                    let f = &l.items[i];
                    let s = |p: Option<&std::path::Path>| p.map(|p| engine::shown(&p.display().to_string())).unwrap_or_default();
                    (s(f.rel.file_name().map(std::path::Path::new)), s(f.rel.parent()), false, f.size, f.modified, f.change)
                }
                None => {
                    let e = &self.rows[i];
                    (engine::shown(&e.name), String::new(), e.dir, e.size, e.modified, None)
                }
            };
            let id = Id::Row(i);
            c.list_row(r, &name, self.st(id).on(self.sel == Some(i)), i == stop, &id);
            let ink = if dir { self.accent_ink() } else { t.t2 };
            c.icon(if dir { &icons::FOLDER } else { &icons::FILE }, rect(rx + 10.0, r.y + (r.h - 16.0) / 2.0, 16.0, 16.0), ink);
            // what became of it, at the end of its name
            let mut room = name_w - 10.0;
            if let Some(ch) = change {
                let (word, col) = match ch {
                    Change::New => (tr("New"), t.green),
                    Change::Changed => (tr("Changed"), t.accent),
                    Change::Removed => (tr("Removed"), t.orange),
                };
                let w = c.text_width(word, Font::SmallBold).ceil() + 16.0;
                room -= w + 8.0;
                c.badge(nx + name_w - 10.0 - w, r.y + r.h / 2.0, word, col);
            }
            if self.list.is_some() {
                c.text(&name, rect(nx, r.y + 4.0, room, 20.0), Font::Body, t.t1, Align::Left);
                let folder = fit_middle(c, &folder, Font::Small, room);
                c.text(&folder, rect(nx, r.y + 22.0, room, 18.0), Font::Small, t.t3, Align::Left);
            } else {
                c.text(&name, rect(nx, r.y, room, r.h), Font::Body, t.t1, Align::Left);
            }
            if !dir {
                c.text(&i18n::size(size), rect(nx + name_w, r.y, size_w, r.h), Font::Small, t.t2, Align::Right);
            }
            c.text(&i18n::when(modified, now), rect(nx + name_w + size_w + 16.0, r.y, date_w, r.h), Font::Small, t.t2, Align::Left);
            self.hit(r, id);
        }
        self.end_zone(c, Zone::Rows, y0 + n as f32 * rh);
        self.paint_answer(c, rect(rx, right.bottom() - foot, rw, foot));
    }

    /// Up, the date, then the folders.
    fn paint_crumbs(&mut self, c: &mut Canvas, x: f32, y: f32, end: f32) {
        let t = self.theme.clone();
        let st = self.st(Id::Up).off(self.path.is_empty());
        self.button_st(c, rect(x, y, parts::BTN_H, parts::BTN_H), &Btn::round(&icons::UP, tr("Parent folder")), st, Id::Up);
        let mut crumbs = vec![self.snap_title(&self.snaps[self.snap])];
        // names from the destination: shown as they are (no reordering controls)
        crumbs.extend(self.path.iter().map(|n| engine::shown(n)));
        let count = crumbs.len();
        let widths: Vec<f32> = crumbs.iter().map(|n| (c.text_width(n, Font::BodyBold).ceil() + 16.0).min(200.0)).collect();
        let mut x = x + parts::BTN_H + 6.0;
        // too long: the first folders give way, the one open always shows
        let mut start = 0;
        while start + 1 < count && widths[start..].iter().sum::<f32>() + 14.0 * (count - start) as f32 > end - x - if start > 0 { 26.0 } else { 0.0 } {
            start += 1;
        }
        if start > 0 {
            c.text("…", rect(x, y, 20.0, parts::BTN_H), Font::Body, t.t3, Align::Center);
            x += 24.0;
        }
        for (k, name) in crumbs.into_iter().enumerate().skip(start) {
            let last = k + 1 == count;
            let r = rect(x, y, widths[k].min((end - x).max(20.0)), parts::BTN_H);
            let id = Id::Crumb(k);
            if self.hover == Some(id) && !last {
                c.fill_round(r, 10.0, t.hover);
            }
            c.text(&name, r.inset_xy(8.0, 0.0), Font::BodyBold, if last { t.t1 } else { t.t2 }, Align::Left);
            if !last {
                c.note(r, Role::Button, &name, St::default(), &id);
                self.hit(r, id);
                c.icon(&icons::CHEVRON_RIGHT, rect(r.right() + 1.0, r.y + 11.0, 10.0, 10.0), t.t3);
            }
            x += r.w + 12.0;
        }
    }

    /// What will be put back, from which version, where it goes, and the two buttons.
    fn paint_answer(&mut self, c: &mut Canvas, r: Rect) {
        let t = self.theme.clone();
        c.hline(r.x, r.y, r.w, t.sep);
        if let Some(run) = &self.restoring {
            let (p, asked) = (run.prog.clone(), run.stop.load(Ordering::Relaxed));
            return self.paint_restoring(c, r, &p, asked);
        }
        if self.closed().is_some() {
            return self.paint_unlock(c, r);
        }
        let rel = self.restore_rel();
        let place = self.restore_place();
        let (here, to) = (Btn::new(tr("Restore to its place")), Btn::new(tr("Restore to…")));
        let (hw, ow) = (c.btn_w(&here), c.btn_w(&to));
        // the other contents of the same file: left of the buttons, or above them when their words are long
        let version = (self.history.len() > 1).then(|| {
            let when = self.selected_version().map(|h| i18n::when(h.2, engine::now())).unwrap_or_default();
            let label = fill(tr("Version: {}"), &[&when]);
            let w = c.drop_w(&label);
            (label, w, w > r.w - hw - ow - 24.0)
        });
        let tw = r.w - 12.0 - version.as_ref().filter(|v| v.2).map_or(0.0, |v| v.1 + 8.0);
        let (one, two) = (rect(r.x + 6.0, r.y + 8.0, tw, 20.0), rect(r.x + 6.0, r.y + 27.0, tw, 20.0));
        match &rel {
            None => c.text(tr("Choose a file or a folder."), one, Font::Body, t.t2, Align::Left),
            // what, then where "Restore to its place" puts it: seen before the click, the end of the path always visible
            Some(rel) => {
                let what = fit_middle(c, &engine::shown(&rel.display().to_string()), Font::BodyBold, tw);
                c.text(&what, one, Font::BodyBold, t.t1, Align::Left);
                let (line, ink) = match &place {
                    Some(p) => (fit_middle(c, &fill(tr("Its place: {}"), &[&engine::shown(&p.display().to_string())]), Font::Small, tw), t.t2),
                    None if self.other.is_some() => {
                        (tr("These backups belong to no plan of this PC: “Restore to…” puts the selection back where you choose.").to_string(), t.t2)
                    }
                    None => (
                        tr("Not one of this plan's folders: only “Restore to…” can put it back.").to_string(),
                        parts::readable(t.orange, if t.dark { Color::hex(0x242426) } else { Color::hex(0xffffff) }),
                    ),
                };
                c.text(&line, two, Font::Small, ink, Align::Left);
            }
        }
        let by = r.y + 54.0;
        let off = rel.is_none();
        let (first, to) = if self.other.is_some() {
            (here, to.primary())
        } else if place.is_some() || rel.is_none() {
            (here.primary(), to)
        } else {
            (here, to)
        };
        let st = self.st(Id::RestoreTo).off(off);
        self.button_st(c, rect(r.right() - hw - 8.0 - ow, by, ow, parts::BTN_H), &to, st, Id::RestoreTo);
        let st = self.st(Id::RestoreHere).off(off || place.is_none());
        self.button_st(c, rect(r.right() - hw, by, hw, parts::BTN_H), &first, st, Id::RestoreHere);
        if let Some((label, w, above)) = version {
            let q = if above { rect(r.right() - w, r.y + 12.0, w, parts::BTN_H) } else { rect(r.x, by, w, parts::BTN_H) };
            let name = fill(tr("{} versions"), &[&self.history.len().to_string()]);
            let open = self.menu.as_ref().is_some_and(|m| m.kind == MenuKind::History);
            c.drop(q, &name, &label, self.st(Id::HistOpen).on(open), &Id::HistOpen);
            self.hit(q, Id::HistOpen);
        }
    }

    /// The restore in progress, in the place of its buttons: how far, the file being written, Stop.
    fn paint_restoring(&mut self, c: &mut Canvas, r: Rect, p: &engine::Progress, asked: bool) {
        let t = self.theme.clone();
        let stop = Btn::new(tr("Stop"));
        let bw = c.btn_w(&stop);
        let st = self.st(Id::RestoreStop).off(asked);
        self.button_st(c, rect(r.right() - bw, r.y + 14.0, bw, parts::BTN_H), &stop, st, Id::RestoreStop);
        let (x, w) = (r.x + 6.0, r.w - bw - 26.0);
        let mut line = tr("Restoring…").to_string();
        if p.total > 0 {
            let files = fill(tr("{} of {} files"), &[&i18n::count(p.done), &i18n::count(p.total)]);
            let bytes = fill(tr("{} of {}"), &[&i18n::size(p.bytes_done), &i18n::size(p.bytes_total)]);
            // (a long language, a narrow window: what says the most stays whole)
            let whole = format!("{line}  {files}  ·  {bytes}");
            let short = if p.total > 1 { files } else { bytes };
            line = if c.text_width(&whole, Font::BodyBold) <= w { whole } else { format!("{line}  {short}") };
        }
        c.text(&line, rect(x, r.y + 12.0, w, 20.0), Font::BodyBold, t.t1, Align::Left);
        c.progress(rect(x, r.y + 40.0, w, 6.0), super::percent(p) as f32 / 100.0, &"restore");
        let file = fit_middle(c, &engine::shown(&p.current), Font::Small, r.w - 12.0);
        c.text(&file, rect(x, r.y + 56.0, r.w - 12.0, 18.0), Font::Small, t.t3, Align::Left);
    }

    /// The content of the selected file among its versions, by size and date (the snapshot shown may share it with a
    /// newer one, which is the one `history` names).
    pub(super) fn selected_version(&self) -> Option<&(usize, u64, u64)> {
        let (size, modified) = match (&self.list, self.sel?) {
            (Some(l), i) => l.items.get(i).map(|f| (f.size, f.modified))?,
            (None, i) => self.rows.get(i).map(|e| (e.size, e.modified))?,
        };
        self.history.iter().find(|h| h.1 == size && h.2.abs_diff(modified) <= 2)
    }
}

/// What a backup is, in a few words: what it changed, otherwise how many files it holds. `oldest`: no version before it.
pub(super) fn snap_words(s: &Snapshot, oldest: bool) -> String {
    match (s.kind, s.changed) {
        (Kind::Mirror, _) if !s.complete => tr("Mirror (interrupted: partly updated)").to_string(),
        (Kind::Mirror, _) => format!("{}  ·  {}", tr("Mirror"), i18n::files(s.files)),
        (Kind::Deleted, _) => format!("{}  ·  {}", tr("Removed files"), i18n::files(s.files)),
        // (the first version: everything in it is new)
        (Kind::Version, Some(n)) if !oldest => {
            let gone = s.removed.unwrap_or(0);
            match (n, gone) {
                (0, 0) => tr("Nothing had changed").to_string(),
                (_, 0) => fill(tr("{} changed"), &[&i18n::count(n)]),
                (0, _) => fill(tr("{} removed"), &[&i18n::count(gone)]),
                _ => format!("{}  ·  {}", fill(tr("{} changed"), &[&i18n::count(n)]), fill(tr("{} removed"), &[&i18n::count(gone)])),
            }
        }
        _ => i18n::files(s.files),
    }
}
