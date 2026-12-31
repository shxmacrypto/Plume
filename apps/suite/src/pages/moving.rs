//! Move to another PC: every setting and data of the Plume apps in one file, and back. What each app keeps, the file
//! and the restore itself are in `moving_core.rs`; this file draws the page and runs the work on threads.

use super::{
    MOVING, Page, later,
    moving_core::{self as core, Class, Error, Pack, Plan, Record, Saved, Scan, TABLE},
    rows::{GROUP, PAD},
    tr,
};
use crate::{
    apps::{self, App},
    i18n::fill,
    ui::{Hub, Id},
    weekly,
};
use plume_ui::{Align, Btn, Canvas, Color, Cx, EditStyle, Event, Font, Rect, lang, rect};
use serde_json::{Value, json};
use std::{
    any::Any,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

// the places of the page (`act`)
const SAVE: u16 = 1;
const CANCEL: u16 = 2;
const PROTECT: u16 = 3;
const SHOW_PW: u16 = 4;
const PICK_FILE: u16 = 5;
const OPEN: u16 = 6;
const RESTORE: u16 = 7;
const CLOSE_FILE: u16 = 8;
const WAIT: u16 = 9;
const STOP_WAIT: u16 = 10;
const UNDO: u16 = 12;
const UNDO_OK: u16 = 13;
const FORGET: u16 = 14;
const FORGET_OK: u16 = 15;
const SAVE_FIELD: u16 = 16;
const OPEN_FIELD: u16 = 17;
/// The weekly copy of the settings (weekly.rs): its switch, and "Open" for the copy `n - COPY`.
const WEEKLY: u16 = 18;
const COPY: u16 = 30;
/// + the line of the table: its checkbox on the saving side.
const ROW: u16 = 100;
/// + line × 4 + extra: an extra of an app.
const EXTRA: u16 = 200;
/// + the place in the opened file: its checkbox on the restoring side.
const PACK_ROW: u16 = 400;

/// The work that runs now (one at a time).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Job {
    Idle,
    Saving,
    Opening,
    Restoring,
    Undoing,
    /// Deleting the kept copy.
    Forgetting,
    /// Waiting for apps to close before going on.
    Waiting(Then),
}

/// What waits for the apps it touches to be closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Then {
    Save,
    Restore,
    Undo,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Save,
    Open,
}

/// One app of the saving side.
struct Row {
    entry: usize,
    scan: Scan,
}

/// The file opened on the restoring side.
struct Opened {
    pack: Pack,
    pick: Vec<bool>,
}

pub struct Moving {
    rows: Option<Vec<Row>>,
    scanning: bool,
    pick: Vec<bool>,
    extras: Vec<Vec<bool>>,
    protect: bool,
    save_pw: String,
    open_pw: String,
    show_pw: bool,
    job: Job,
    cancel: Arc<AtomicBool>,
    done: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
    /// The last word of the saving side: (good news, text).
    save_note: Option<(bool, String)>,
    /// A protected file waiting for its password.
    pending: Option<PathBuf>,
    opened: Option<Opened>,
    /// The last word of the restoring side, and what to tell per app.
    restore_note: Option<(bool, String)>,
    restore_lines: Vec<String>,
    /// Apps that must be closed first, and what waits for them.
    blocked: Vec<App>,
    blocked_for: Then,
    /// The save that waits for its apps to close: what to save, where, and its password.
    save_next: Option<(Vec<Plan>, PathBuf, Option<String>)>,
    /// What the last restore left: its record, the kept folders and their size (None: being added up).
    record: Option<(Record, Vec<String>, Option<u64>)>,
    /// The weekly copies there are, newest first (day, file).
    copies: Vec<(String, PathBuf)>,
    field: Option<Field>,
    field_rects: [Option<Rect>; 2],
    /// The height of each block at the last image.
    heights: [f32; 4],
}

impl Default for Moving {
    fn default() -> Moving {
        Moving {
            rows: None,
            scanning: false,
            pick: vec![true; TABLE.len()],
            extras: TABLE.iter().map(|e| vec![false; e.extras.len()]).collect(),
            protect: false,
            save_pw: String::new(),
            open_pw: String::new(),
            show_pw: false,
            job: Job::Idle,
            cancel: Arc::new(AtomicBool::new(false)),
            done: Arc::new(AtomicU64::new(0)),
            total: Arc::new(AtomicU64::new(0)),
            save_note: None,
            pending: None,
            opened: None,
            restore_note: None,
            restore_lines: vec![],
            blocked: vec![],
            blocked_for: Then::Restore,
            save_next: None,
            record: None,
            copies: vec![],
            field: None,
            field_rects: [None, None],
            heights: [0.0; 4],
        }
    }
}

/// A size in words: "2.1 GB".
fn size(b: u64) -> String {
    let (n, unit) = match b {
        0..1_000_000 => ((b as f64 / 1000.0).max(if b > 0 { 1.0 } else { 0.0 }), tr("{n} KB")),
        1_000_000..1_000_000_000 => (b as f64 / 1e6, tr("{n} MB")),
        _ => (b as f64 / 1e9, tr("{n} GB")),
    };
    let s = if n >= 100.0 || n == n.trunc() { format!("{n:.0}") } else { format!("{n:.1}") };
    // (the unit is a text of the page, already in the language)
    fill(unit, &[("n", &lang::decimal(lang::current(), &s))])
}

/// A sentence for what went wrong.
fn says(e: &Error) -> String {
    match e {
        Error::Io(why) => fill(tr("Something went wrong: {e}"), &[("e", why)]),
        Error::Cancelled => tr("Cancelled.").into(),
        Error::Foreign => tr("This is not a Plume file.").into(),
        Error::Damaged => tr("This file is damaged: it cannot be restored.").into(),
        Error::Newer => tr("This file was made by a newer Plume. Update Plume first, then open it again.").into(),
        Error::NeedPassword => tr("This file is protected by a password.").into(),
        Error::WrongPassword => tr("Wrong password, or the file is damaged.").into(),
        Error::NoRoom(need) => fill(tr("Not enough free space on this disk: restoring needs {size}. Nothing was changed."), &[("size", &size(*need))]),
        Error::Open(apps) => fill(tr("Close {apps} first: their data cannot be replaced while they are open."), &[("apps", &names(apps))]),
    }
}

/// What a file would install in Plume Web besides its data: the browser extensions it carries (their folders).
fn extensions_in(pack: &Pack, i: usize) -> usize {
    let Some(a) = pack.apps.get(i).filter(|a| TABLE[a.entry].key == "web") else { return 0 };
    let mut ids: Vec<String> = a
        .files
        .iter()
        .filter_map(|f| {
            let rest = f.path.get(..11).filter(|p| p.eq_ignore_ascii_case("extensions/")).map(|_| &f.path[11..])?;
            rest.split_once('/').map(|(id, _)| id.to_ascii_lowercase())
        })
        .collect();
    ids.sort();
    ids.dedup();
    ids.len()
}

/// Said under Plume Web in an opened file that carries extensions: what restoring it will install.
fn extensions_note(n: usize) -> String {
    fill(
        tr(
            "Also installs browser extensions in Plume Web ({n}) and its settings (search engine, proxy, secure DNS). An extension can read every website you visit: restore Plume Web only from a file you made yourself.",
        ),
        &[("n", &n.to_string())],
    )
}

/// "Plume Music, Plume Mail".
fn names(apps: &[App]) -> String {
    apps.iter().map(|a| a.name()).collect::<Vec<_>>().join(", ")
}

/// Today's date for a file name: 2026-12-05.
fn stamp_day() -> String {
    let (y, m, d, ..) = core::now();
    format!("{y:04}-{m:02}-{d:02}")
}

/// Now, for a kept folder: 2026-12-05 14-30-05.
fn stamp_now() -> String {
    let (y, m, d, h, mi, s) = core::now();
    format!("{y:04}-{m:02}-{d:02} {h:02}-{mi:02}-{s:02}")
}

#[cfg(feature = "test-hook")]
fn test_password() -> Option<String> {
    std::env::var("PLUME_SUITE_TEST_PASSWORD").ok().filter(|p| !p.is_empty())
}
#[cfg(not(feature = "test-hook"))]
fn test_password() -> Option<String> {
    None
}

impl Moving {
    pub fn new() -> Moving {
        Moving::default()
    }

    fn busy(&self) -> bool {
        self.job != Job::Idle
    }

    /// A save waits for apps to close (its choices stay as they are until it runs or is cancelled).
    fn save_held(&self) -> bool {
        self.blocked_for == Then::Save && !self.blocked.is_empty()
    }

    /// Reads again what each app keeps (on a thread), and what the last restore left.
    fn rescan(&mut self, hub: &mut Hub) {
        let root = core::root();
        self.copies = weekly::list(&weekly::folder());
        self.record = Record::load(&root).map(|r| {
            let kept = r.kept(&root);
            // (the size of the same folders stays shown while it is added up again, on the thread)
            let bytes = self.record.take().filter(|(_, was, _)| *was == kept).and_then(|x| x.2);
            (r, kept, bytes)
        });
        // (nor that of a restore still moving its files, in this window or for a closed one: there is nothing to undo yet)
        let moving = |r: &Record| r.unfinished && core::at_work(&root);
        if self.record.as_ref().is_some_and(|(r, kept, _)| r.apps.is_empty() && kept.is_empty() || moving(r)) {
            self.record = None;
        }
        if self.scanning {
            return;
        }
        self.scanning = true;
        let sender = hub.win.sender();
        let folders = self.record.as_ref().map(|(_, kept, _)| kept.clone()).unwrap_or_default();
        std::thread::spawn(move || {
            let bytes = folders.iter().map(|k| core::folder_size(&root.join(k))).sum();
            let rows: Vec<Row> =
                TABLE.iter().enumerate().map(|(entry, e)| Row { entry, scan: e.scan(&root) }).filter(|r| r.scan.has_data() || r.scan.locked).collect();
            later::<Moving>(&sender, MOVING, move |p, hub, _| {
                p.scanning = false;
                p.rows = Some(rows);
                match &mut p.record {
                    Some((_, kept, size)) if *kept == folders => *size = Some(bytes),
                    // (a restore or an undo ended meanwhile: its folders are not those that were added up)
                    Some((_, _, None)) => p.rescan(hub),
                    _ => {}
                }
            });
        });
    }

    fn chosen_bytes(&self, row: &Row) -> u64 {
        row.scan.taken(&self.extras[row.entry]).map(|f| f.size).sum()
    }

    fn total(&self) -> u64 {
        self.rows.iter().flatten().filter(|r| self.pick[r.entry]).map(|r| self.chosen_bytes(r)).sum()
    }

    fn password(&self, f: Field) -> Option<String> {
        let typed = if f == Field::Save { &self.save_pw } else { &self.open_pw };
        if typed.is_empty() { test_password() } else { Some(typed.clone()) }
    }

    /// Starts a background job with fresh progress, and returns what the thread needs.
    fn start(&mut self, job: Job, cx: &mut Cx) -> (Arc<AtomicBool>, Arc<AtomicU64>, Arc<AtomicU64>) {
        self.job = job;
        self.cancel = Arc::new(AtomicBool::new(false));
        self.done = Arc::new(AtomicU64::new(0));
        self.total = Arc::new(AtomicU64::new(0));
        cx.repaint();
        (self.cancel.clone(), self.done.clone(), self.total.clone())
    }

    fn hide_field(&mut self, hub: &mut Hub) {
        if self.field.take().is_some() {
            hub.win.edit_hide();
        }
    }

    fn show_field(&mut self, f: Field, hub: &mut Hub) {
        let i = f as usize;
        let Some(r) = self.field_rects[i] else { return };
        let t = &hub.theme;
        let style = EditStyle {
            fg: t.t1,
            bg: t.fill.over(t.card),
            size: 13.0,
            select: None,
            placeholder: tr("Password").into(),
            password: !self.show_pw,
            multiline: false,
        };
        let text = if f == Field::Save { self.save_pw.clone() } else { self.open_pw.clone() };
        hub.win.edit_show(r.inset_xy(12.0, 6.0), &text, &style);
        hub.win.edit_focus();
        self.field = Some(f);
    }

    // ───────────────────────── saving ─────────────────────────

    fn save(&mut self, hub: &mut Hub, cx: &mut Cx) {
        let Some(rows) = &self.rows else { return };
        let plans: Vec<Plan> = rows.iter().filter(|r| self.pick[r.entry]).map(|r| Plan { entry: r.entry, extras: self.extras[r.entry].clone() }).collect();
        if plans.is_empty() || self.busy() || self.save_held() {
            return;
        }
        let password = if self.protect {
            match self.password(Field::Save) {
                Some(p) if p.chars().count() >= core::MIN_PASSWORD => Some(p),
                _ => {
                    self.save_note = Some((false, fill(tr("Choose a password of at least {n} characters."), &[("n", &core::MIN_PASSWORD.to_string())])));
                    cx.repaint();
                    return;
                }
            }
        } else {
            None
        };
        let name = format!("Plume-{}.{}", stamp_day(), core::EXT);
        let Some(dest) = plume_ui::dialogs::save_as(hub.win.hwnd, tr("Save the Plume file"), &name, core::EXT, &[(tr("Plume file"), "*.plumepack")]) else {
            return;
        };
        self.hide_field(hub);
        self.save_note = None;
        // an open app may be writing its files (or hold them): it is closed first, as for a restore
        self.save_next = Some((plans, dest, password));
        self.go(Then::Save, hub, cx);
    }

    fn run_save(&mut self, plans: Vec<Plan>, dest: PathBuf, password: Option<String>, hub: &mut Hub, cx: &mut Cx) {
        let (cancel, done, total) = self.start(Job::Saving, cx);
        let sender = hub.win.sender();
        let info = core::Info {
            pc: core::pc_name(),
            date: {
                let (y, m, d, h, mi, _) = core::now();
                format!("{y:04}-{m:02}-{d:02} {h:02}:{mi:02}")
            },
            created: core::unix_now(),
            part: false,
        };
        std::thread::spawn(move || {
            // closing the window cancels it: nothing half written is left behind
            let Some(_hold) = apps::finish_or_stop(&cancel) else { return };
            let mut last = Instant::now();
            let r = core::save(&core::root(), &plans, &dest, password.as_deref(), &info, &cancel, &mut |d, t| {
                done.store(d, Ordering::Relaxed);
                total.store(t, Ordering::Relaxed);
                if last.elapsed() > Duration::from_millis(150) {
                    last = Instant::now();
                    later::<Moving>(&sender, MOVING, |_, _, _| {});
                }
            });
            later::<Moving>(&sender, MOVING, move |p, hub, cx| p.saved(r, dest, hub, cx));
        });
    }

    fn saved(&mut self, r: Result<Saved, Error>, dest: PathBuf, hub: &mut Hub, cx: &mut Cx) {
        self.job = Job::Idle;
        self.save_note = Some(match r {
            Ok(s) => {
                hub.say(tr("Saved.").into(), cx);
                let (n, path) = (s.apps.len(), dest.display().to_string());
                let said = match n {
                    1 => format!("{} {path} ({})", tr("Saved."), size(s.bytes)),
                    _ => fill(tr("Saved {n} apps ({size}) to {path}."), &[("n", &n.to_string()), ("size", &size(s.bytes)), ("path", &path)]),
                };
                (true, said)
            }
            Err(e) => (false, says(&e)),
        });
    }

    // ───────────────────────── restoring ─────────────────────────

    fn pick_file(&mut self, hub: &mut Hub, cx: &mut Cx) {
        if self.busy() {
            return;
        }
        let Some(path) = plume_ui::dialogs::pick_files(hub.win.hwnd, tr("Choose a Plume file")).into_iter().next() else { return };
        self.opened = None;
        self.restore_note = None;
        self.restore_lines.clear();
        self.open_pw.clear();
        self.hide_field(hub);
        match core::sealed(&path) {
            Ok(true) if test_password().is_none() => {
                self.pending = Some(path);
                cx.repaint();
            }
            Ok(_) => {
                self.pending = None;
                self.open(path, hub, cx);
            }
            Err(e) => {
                self.pending = None;
                self.restore_note = Some((false, says(&e)));
                cx.repaint();
            }
        }
    }

    fn open(&mut self, path: PathBuf, hub: &mut Hub, cx: &mut Cx) {
        let pw = self.password(Field::Open);
        self.start(Job::Opening, cx);
        let sender = hub.win.sender();
        std::thread::spawn(move || {
            let r = Pack::open(&path, pw.as_deref());
            later::<Moving>(&sender, MOVING, move |p, hub, _| {
                p.job = Job::Idle;
                match r {
                    Ok(pack) => {
                        p.hide_field(hub);
                        p.pending = None;
                        p.open_pw.clear();
                        p.restore_note = None;
                        p.opened = Some(Opened { pick: pack.apps.iter().map(|a| !a.files.is_empty() || !a.dirs.is_empty()).collect(), pack });
                    }
                    Err(e) => p.restore_note = Some((false, says(&e))),
                }
            });
        });
    }

    /// The apps of the opened file that are chosen.
    fn chosen(&self) -> Vec<usize> {
        self.opened.as_ref().map(|o| (0..o.pack.apps.len()).filter(|&i| o.pick[i]).collect()).unwrap_or_default()
    }

    fn chosen_apps(&self) -> Vec<App> {
        let Some(o) = &self.opened else { return vec![] };
        self.chosen().iter().filter_map(|&i| TABLE[o.pack.apps[i].entry].app).collect()
    }

    fn record_apps(&self) -> Vec<App> {
        self.record.iter().flat_map(|(r, ..)| r.apps.iter()).filter_map(|a| core::entry(&a.key).and_then(|e| TABLE[e].app)).collect()
    }

    /// The apps a save, a restore or an undo touches.
    fn apps_for(&self, then: Then) -> Vec<App> {
        match then {
            Then::Save => self.save_next.iter().flat_map(|(plans, ..)| plans).filter_map(|p| TABLE[p.entry].app).collect(),
            // (a restore that was cut is undone first)
            Then::Restore if self.record.as_ref().is_some_and(|(r, ..)| r.unfinished) => {
                let mut v = self.chosen_apps();
                v.extend(self.record_apps().into_iter().filter(|a| !v.contains(a)).collect::<Vec<_>>());
                v
            }
            Then::Restore => self.chosen_apps(),
            Then::Undo => self.record_apps(),
        }
    }

    /// Save, restore or undo now if the apps it touches are closed; otherwise say which.
    fn go(&mut self, then: Then, hub: &mut Hub, cx: &mut Cx) {
        if then != Then::Save {
            self.save_next = None;
        }
        let open = core::open_apps(&self.apps_for(then));
        if !open.is_empty() {
            self.blocked = open;
            self.blocked_for = then;
            cx.repaint();
            return;
        }
        self.blocked.clear();
        match then {
            Then::Save => {
                if let Some((plans, dest, password)) = self.save_next.take() {
                    self.run_save(plans, dest, password, hub, cx);
                }
            }
            Then::Restore => self.restore(hub, cx),
            Then::Undo => self.undo(hub, cx),
        }
    }

    /// Waits on a thread for the blocking apps to close, then goes on.
    fn wait(&mut self, hub: &mut Hub, cx: &mut Cx) {
        let then = self.blocked_for;
        let apps = self.apps_for(then);
        let (cancel, ..) = self.start(Job::Waiting(then), cx);
        let sender = hub.win.sender();
        std::thread::spawn(move || {
            loop {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                let open = core::open_apps(&apps);
                if open.is_empty() {
                    break;
                }
                later::<Moving>(&sender, MOVING, move |p, _, _| p.blocked = open);
                std::thread::sleep(Duration::from_millis(700));
            }
            later::<Moving>(&sender, MOVING, move |p, hub, cx| {
                if p.job == Job::Waiting(then) {
                    p.job = Job::Idle;
                    p.go(then, hub, cx);
                }
            });
        });
    }

    fn restore(&mut self, hub: &mut Hub, cx: &mut Cx) {
        let chosen = self.chosen();
        let Some(o) = &self.opened else { return };
        if chosen.is_empty() {
            return;
        }
        let pack = o.pack.clone();
        let apps = self.apps_for(Then::Restore);
        self.restore_note = None;
        self.restore_lines.clear();
        let (cancel, done, total) = self.start(Job::Restoring, cx);
        let sender = hub.win.sender();
        std::thread::spawn(move || {
            // closing the window cancels it, unless the files are already being moved: nothing half done is left behind
            let Some(_hold) = apps::finish_or_stop(&cancel) else { return };
            let mut last = Instant::now();
            // asked again right before anything moves: an app may have been opened during the unpacking
            let open_now = || core::open_apps(&apps);
            let r = core::restore_closed(&pack, &chosen, &core::root(), &stamp_now(), &cancel, &open_now, &mut |d, t| {
                done.store(d, Ordering::Relaxed);
                total.store(t, Ordering::Relaxed);
                if last.elapsed() > Duration::from_millis(150) {
                    last = Instant::now();
                    later::<Moving>(&sender, MOVING, |_, _, _| {});
                }
            });
            let left: Vec<bool> = chosen.iter().map(|&i| pack.apps[i].left).collect();
            later::<Moving>(&sender, MOVING, move |p, hub, cx| p.restored(r, left, pack.part, hub, cx));
        });
    }

    fn restored(&mut self, r: Result<core::Restored, Error>, left: Vec<bool>, part: bool, hub: &mut Hub, cx: &mut Cx) {
        self.job = Job::Idle;
        // first: what follows is said in the language that came back
        hub.take_settings(cx);
        match r {
            Ok(done) => {
                self.restore_lines = done
                    .apps
                    .iter()
                    .zip(left)
                    .flat_map(|(&entry, left)| {
                        let e = &TABLE[entry];
                        let mut v = vec![];
                        if e.app.is_some_and(|a| !a.installed()) {
                            v.push(fill(tr("{app}: not installed on this PC. Install it to use it."), &[("app", e.name())]));
                        }
                        if left && !e.locked_note.is_empty() {
                            v.push(format!("{}: {}", e.name(), tr(e.locked_note)));
                        }
                        if !e.always_note.is_empty() && !part {
                            v.push(format!("{}: {}", e.name(), tr(e.always_note)));
                        }
                        v
                    })
                    .collect();
                let n = done.apps.len();
                self.restore_note = Some((true, if n == 1 { tr("Restored.").into() } else { fill(tr("Restored {n} apps."), &[("n", &n.to_string())]) }));
                self.opened = None;
                hub.say(tr("Restored.").into(), cx);
            }
            // opened meanwhile: the file stays open and the page waits for them, as before a restore
            Err(Error::Open(open)) => {
                self.blocked = open;
                self.blocked_for = Then::Restore;
            }
            Err(e) => self.restore_note = Some((false, says(&e))),
        }
        self.rescan(hub);
    }

    fn undo(&mut self, hub: &mut Hub, cx: &mut Cx) {
        let apps = self.record_apps();
        self.start(Job::Undoing, cx);
        let sender = hub.win.sender();
        std::thread::spawn(move || {
            // asked again right before anything moves
            let open = core::open_apps(&apps);
            let r = if open.is_empty() { core::undo(&core::root()) } else { Err(Error::Open(open)) };
            later::<Moving>(&sender, MOVING, move |p, hub, cx| {
                p.job = Job::Idle;
                hub.take_settings(cx);
                p.restore_lines.clear();
                p.restore_note = Some(match r {
                    Ok(()) => {
                        hub.say(tr("The last restore was undone.").into(), cx);
                        (true, tr("The last restore was undone: your earlier data is back.").into())
                    }
                    Err(e) => (false, says(&e)),
                });
                p.rescan(hub);
            });
        });
    }

    /// On a thread: thousands of files take seconds.
    fn forget(&mut self, hub: &mut Hub, cx: &mut Cx) {
        self.start(Job::Forgetting, cx);
        let sender = hub.win.sender();
        std::thread::spawn(move || {
            let r = core::forget_kept(&core::root());
            later::<Moving>(&sender, MOVING, move |p, hub, cx| {
                p.job = Job::Idle;
                match r {
                    Ok(()) => hub.say(tr("The kept copy was deleted.").into(), cx),
                    Err(e) => hub.say(says(&e), cx),
                }
                p.rescan(hub);
            });
        });
    }

    // ───────────────────────── drawing ─────────────────────────

    /// A paragraph, wrapped; returns its height.
    fn para(c: &mut Canvas, s: &str, x: f32, y: f32, w: f32, font: Font, col: Color) -> f32 {
        let h = c.text_height(s, w, font);
        c.text_block(s, rect(x, y, w, h), font, col);
        h
    }

    /// The tick box of a line, at the place `n` of the page.
    fn check(hub: &Hub, c: &mut Canvas, (x, y): (f32, f32), name: &str, on: bool, idle: bool, n: u16) {
        c.tick(rect(x, y, 20.0, 20.0), name, hub.page_st(n).on(on).off(!idle), &Id::Page(n));
    }

    /// A progress bar and its words, then Cancel; returns the height.
    fn progress(&self, hub: &mut Hub, c: &mut Canvas, x: f32, y: f32, w: f32, what: &str) -> f32 {
        let t = hub.theme.clone();
        let (d, tot) = (self.done.load(Ordering::Relaxed), self.total.load(Ordering::Relaxed).max(1));
        let k = (d as f32 / tot as f32).clamp(0.0, 1.0);
        let line = format!("{what} {}%", (k * 100.0).round() as u32);
        c.text(&line, rect(x, y, w, 20.0), Font::Body, t.t1, Align::Left);
        c.progress(rect(x, y + 26.0, w, 6.0), k, &"moving");
        let cw = c.btn_w(&Btn::new(tr("Cancel")));
        hub.page_button(c, rect(x, y + 44.0, cw, 32.0), tr("Cancel"), false, Some(CANCEL));
        76.0
    }

    /// Which apps to close first (`why` names them as {apps}), then Wait and Cancel, or the wait itself.
    fn paint_blocked(&mut self, hub: &mut Hub, c: &mut Canvas, ix: f32, y: f32, iw: f32, why: &str) -> f32 {
        let t = hub.theme.clone();
        let mut cy = y;
        let s = fill(why, &[("apps", &names(&self.blocked))]);
        cy += Self::para(c, &s, ix, cy, iw, Font::Body, t.orange) + 10.0;
        if matches!(self.job, Job::Waiting(_)) {
            cy += Self::para(c, tr("Waiting for them to close… it goes on by itself."), ix, cy, iw, Font::Small, t.t2) + 10.0;
            cy += Self::buttons(hub, c, ix, cy, iw, &[(tr("Cancel"), false, Some(STOP_WAIT))]);
        } else {
            cy += Self::buttons(hub, c, ix, cy, iw, &[(tr("Wait for them to close"), true, Some(WAIT)), (tr("Cancel"), false, Some(STOP_WAIT))]);
        }
        cy - y
    }

    /// A row of buttons (label, primary, place or None when it cannot be clicked); wraps when narrow.
    fn buttons(hub: &mut Hub, c: &mut Canvas, x: f32, y: f32, w: f32, list: &[(&str, bool, Option<u16>)]) -> f32 {
        let (mut bx, mut by) = (x, y);
        for (label, primary, n) in list {
            let bw = c.btn_w(&Btn::new(label));
            if bx + bw > x + w && bx > x {
                bx = x;
                by += 40.0;
            }
            hub.page_button(c, rect(bx, by, bw.min(w), 32.0), label, *primary, *n);
            bx += bw + 8.0;
        }
        by + 32.0 - y
    }

    /// The password field (its box; the native field is placed on it when it has the keyboard).
    fn field(&mut self, hub: &mut Hub, c: &mut Canvas, f: Field, x: f32, y: f32, w: f32) -> f32 {
        let t = hub.theme.clone();
        let r = rect(x, y, w.min(320.0), 34.0);
        let n = if f == Field::Save { SAVE_FIELD } else { OPEN_FIELD };
        c.field(r, tr("Password"), self.field == Some(f), hub.page_st(n), &Id::Page(n));
        if self.field != Some(f) {
            let typed = if f == Field::Save { &self.save_pw } else { &self.open_pw };
            let shown = if typed.is_empty() {
                tr("Password").to_string()
            } else if self.show_pw {
                typed.clone()
            } else {
                "•".repeat(typed.chars().count())
            };
            let ink = if typed.is_empty() { t.t3 } else { t.t1 };
            c.secret(|c| c.text(&shown, r.inset_xy(12.0, 0.0), Font::Body, ink, Align::Left));
        }
        hub.page_hit(r, n);
        self.field_rects[f as usize] = Some(r);
        let sw = hub.toggle(c, r.right() + 14.0, y + 5.0, tr("Show"), self.show_pw, SHOW_PW);
        let _ = sw;
        34.0
    }

    fn paint_save(&mut self, hub: &mut Hub, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let t = hub.theme.clone();
        let (ix, iw) = (x + PAD, w - 2.0 * PAD);
        let mut cy = y + PAD;
        c.text(tr("Save everything to one file"), rect(ix, cy, iw, 24.0), Font::Title, t.t1, Align::Left);
        cy += 30.0;
        cy += Self::para(
            c,
            tr("The settings and data of your Plume apps, in one file you can take to another PC or keep for after reinstalling Windows."),
            ix,
            cy,
            iw,
            Font::Small,
            t.t2,
        ) + 14.0;
        let Some(rows) = self.rows.take() else {
            c.text(tr("Looking at what each app keeps…"), rect(ix, cy, iw, 20.0), Font::Body, t.t2, Align::Left);
            return cy + 20.0 + PAD - y;
        };
        if rows.is_empty() {
            c.text(tr("No Plume app has data to save on this PC yet."), rect(ix, cy, iw, 20.0), Font::Body, t.t2, Align::Left);
            self.rows = Some(rows);
            return cy + 20.0 + PAD - y;
        }
        let idle = !self.busy() && !self.save_held();
        for row in &rows {
            let e = &TABLE[row.entry];
            let on = self.pick[row.entry];
            let n = ROW + row.entry as u16;
            let top = cy;
            let tx = ix + 30.0;
            let tw = iw - 30.0;
            let sz = size(self.chosen_bytes(row));
            let szw = c.text_width(&sz, Font::Body) + 4.0;
            c.text(e.name(), rect(tx, cy, tw - szw - 8.0, 20.0), Font::BodyBold, if on { t.t1 } else { t.t3 }, Align::Left);
            c.text(&sz, rect(tx + tw - szw, cy, szw, 20.0), Font::Body, t.t2, Align::Right);
            cy += 22.0;
            cy += Self::para(c, tr(e.what), tx, cy, tw, Font::Small, t.t2);
            let out: u64 =
                row.scan.size(Class::Out) + (0..e.extras.len()).filter(|&k| !self.extras[row.entry][k]).map(|k| row.scan.size(Class::Extra(k))).sum::<u64>();
            if !e.not.is_empty() {
                let s = if out > 0 { format!("{} ({})", tr(e.not), size(out)) } else { format!("{}.", tr(e.not)) };
                cy += Self::para(c, &s, tx, cy, tw, Font::Small, t.t3);
            }
            if row.scan.locked && !e.locked_note.is_empty() {
                cy += Self::para(c, tr(e.locked_note), tx, cy, tw, Font::Small, t.orange);
            }
            if !e.always_note.is_empty() {
                cy += Self::para(c, tr(e.always_note), tx, cy, tw, Font::Small, t.orange);
            }
            Self::check(hub, c, (ix, top), e.name(), on, idle, n);
            if idle {
                hub.page_hit(rect(ix - 4.0, top - 4.0, iw + 8.0, cy - top + 8.0), n);
            }
            for (k, x) in e.extras.iter().enumerate() {
                let extra = row.scan.size(Class::Extra(k));
                if extra == 0 || !on {
                    continue;
                }
                cy += 6.0;
                let label = format!("{} ({})", tr(x.label), size(extra));
                hub.toggle(c, tx, cy, &label, self.extras[row.entry][k], EXTRA + row.entry as u16 * 4 + k as u16);
                cy += 24.0;
            }
            cy += 12.0;
        }
        self.rows = Some(rows);
        c.hline(ix, cy, iw, t.sep);
        cy += 12.0;
        let total = fill(tr("Total: {size}"), &[("size", &size(self.total()))]);
        c.text(&total, rect(ix, cy, iw, 20.0), Font::BodyBold, t.t1, Align::Left);
        cy += 32.0;
        if idle {
            hub.toggle(c, ix, cy, tr("Protect with a password"), self.protect, PROTECT);
        } else {
            c.text(tr("Protect with a password"), rect(ix + 52.0, cy, iw - 52.0, 24.0), Font::Body, t.t3, Align::Left);
        }
        cy += 32.0;
        if self.protect {
            cy += Self::para(
                c,
                tr("The file is encrypted (AES-256). Without this password nobody can open it, not even you: write it down."),
                ix,
                cy,
                iw,
                Font::Small,
                t.t2,
            ) + 8.0;
            if idle {
                cy += self.field(hub, c, Field::Save, ix, cy, iw - 120.0) + 14.0;
            }
        } else {
            self.field_rects[Field::Save as usize] = None;
            cy += Self::para(
                c,
                tr("The file is not encrypted: keep it somewhere safe. The passwords vault inside stays locked by its own master password."),
                ix,
                cy,
                iw,
                Font::Small,
                t.t2,
            ) + 14.0;
        }
        if self.job == Job::Saving {
            cy += self.progress(hub, c, ix, cy, iw, tr("Saving…"));
        } else if self.save_held() {
            cy += self.paint_blocked(hub, c, ix, cy, iw, tr("Close {apps} first: their data cannot be saved while they are open."));
        } else {
            let can = idle && self.total() > 0 && self.pick.iter().any(|p| *p);
            cy += Self::buttons(hub, c, ix, cy, iw, &[(tr("Save to a file…"), true, can.then_some(SAVE))]);
        }
        if let Some((ok, s)) = self.save_note.clone() {
            cy += 12.0;
            cy += Self::para(c, &s, ix, cy, iw, Font::Small, if ok { t.green } else { t.red });
        }
        cy + PAD - y
    }

    /// The copy of the settings made every week: its switch, and the copies there are.
    fn paint_weekly(&mut self, hub: &mut Hub, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let t = hub.theme.clone();
        let (ix, iw) = (x + PAD, w - 2.0 * PAD);
        let mut cy = y + PAD;
        c.text(tr("A copy of your settings every week"), rect(ix, cy, iw, 24.0), Font::Title, t.t1, Align::Left);
        cy += 30.0;
        let words = tr(
            "Kept on this PC only, the last 4. It holds the settings of your apps (not Plume Web's nor Plume Viewer's), without passwords, messages or files.",
        );
        cy += Self::para(c, words, ix, cy, iw, Font::Small, t.t2) + 12.0;
        hub.toggle(c, ix, cy, tr("Save my settings every week"), weekly::on(), WEEKLY);
        cy += 24.0;
        if !self.copies.is_empty() {
            cy += 16.0;
            cy += Self::para(c, tr("Open a copy to bring its settings back:"), ix, cy, iw, Font::Small, t.t2) + 8.0;
            let idle = !self.busy();
            let copies = self.copies.clone();
            let list: Vec<(&str, bool, Option<u16>)> =
                copies.iter().enumerate().map(|(k, (day, _))| (day.as_str(), false, idle.then_some(COPY + k as u16))).collect();
            cy += Self::buttons(hub, c, ix, cy, iw, &list);
        }
        cy + PAD - y
    }

    fn paint_restore(&mut self, hub: &mut Hub, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let t = hub.theme.clone();
        let (ix, iw) = (x + PAD, w - 2.0 * PAD);
        let mut cy = y + PAD;
        c.text(tr("Bring it back"), rect(ix, cy, iw, 24.0), Font::Title, t.t1, Align::Left);
        cy += 30.0;
        cy += Self::para(
            c,
            tr("Open a file saved here or on another PC, choose the apps, and their data comes back. What it replaces is kept aside, so you can undo it."),
            ix,
            cy,
            iw,
            Font::Small,
            t.t2,
        ) + 14.0;
        let idle = !self.busy();
        if let Some(path) = self.pending.clone() {
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            c.text(&name, rect(ix, cy, iw, 20.0), Font::BodyBold, t.t1, Align::Left);
            cy += 24.0;
            cy += Self::para(c, tr("This file is protected by a password."), ix, cy, iw, Font::Small, t.t2) + 8.0;
            if idle {
                cy += self.field(hub, c, Field::Open, ix, cy, iw - 120.0) + 14.0;
            }
            if self.job == Job::Opening {
                c.text(tr("Opening…"), rect(ix, cy, iw, 20.0), Font::Body, t.t2, Align::Left);
                cy += 24.0;
            } else {
                cy += Self::buttons(hub, c, ix, cy, iw, &[(tr("Open"), true, Some(OPEN)), (tr("Close"), false, Some(CLOSE_FILE))]);
            }
        } else {
            self.field_rects[Field::Open as usize] = None;
        }
        if self.pending.is_none()
            && let Some(o) = self.opened.take()
        {
            let mut from = fill(tr("From {pc}, {date}, Plume {version}."), &[("pc", &o.pack.pc), ("date", &o.pack.date), ("version", &o.pack.plume)]);
            if o.pack.sealed {
                from = format!("{from} {}", tr("Protected by a password."));
            }
            cy += Self::para(c, &from, ix, cy, iw, Font::Body, t.t1) + 10.0;
            for (i, a) in o.pack.apps.iter().enumerate() {
                if a.files.is_empty() && a.dirs.is_empty() {
                    continue;
                }
                let e = &TABLE[a.entry];
                let (on, n) = (o.pick[i], PACK_ROW + i as u16);
                let top = cy;
                let (tx, tw) = (ix + 30.0, iw - 30.0);
                let sz = size(a.size());
                let szw = c.text_width(&sz, Font::Body) + 4.0;
                c.text(e.name(), rect(tx, cy, tw - szw - 8.0, 20.0), Font::BodyBold, if on { t.t1 } else { t.t3 }, Align::Left);
                c.text(&sz, rect(tx + tw - szw, cy, szw, 20.0), Font::Body, t.t2, Align::Right);
                cy += 22.0;
                // (a weekly copy: the settings file alone, nothing of what the notes speak of)
                let part = o.pack.part;
                cy += Self::para(c, if part { tr("Its settings only") } else { tr(e.what) }, tx, cy, tw, Font::Small, t.t2);
                let ext = extensions_in(&o.pack, i);
                if ext > 0 {
                    cy += Self::para(c, &extensions_note(ext), tx, cy, tw, Font::Small, t.orange);
                }
                if e.app.is_some_and(|a| !a.installed()) {
                    cy += Self::para(c, tr("Not installed on this PC: its data is restored anyway. Install it to use it."), tx, cy, tw, Font::Small, t.orange);
                }
                if a.left && !e.locked_note.is_empty() {
                    cy += Self::para(c, tr(e.locked_note), tx, cy, tw, Font::Small, t.orange);
                }
                if !e.always_note.is_empty() && !part {
                    cy += Self::para(c, tr(e.always_note), tx, cy, tw, Font::Small, t.orange);
                }
                Self::check(hub, c, (ix, top), e.name(), on, idle, n);
                if idle {
                    hub.page_hit(rect(ix - 4.0, top - 4.0, iw + 8.0, cy - top + 8.0), n);
                }
                cy += 12.0;
            }
            let any = o.pick.iter().any(|p| *p);
            self.opened = Some(o);
            cy += 4.0;
            cy += self.paint_go(hub, c, ix, cy, iw, any);
        } else if self.pending.is_none() {
            if self.job == Job::Opening {
                c.text(tr("Opening…"), rect(ix, cy, iw, 20.0), Font::Body, t.t2, Align::Left);
                cy += 24.0;
            } else if self.job == Job::Undoing {
                c.text(tr("Undoing…"), rect(ix, cy, iw, 20.0), Font::Body, t.t2, Align::Left);
                cy += 24.0;
            } else if self.job == Job::Waiting(Then::Undo) || (!self.blocked.is_empty() && self.blocked_for == Then::Undo) {
                cy += self.paint_go(hub, c, ix, cy, iw, true);
            } else {
                cy += Self::buttons(hub, c, ix, cy, iw, &[(tr("Restore from a file…"), true, idle.then_some(PICK_FILE))]);
            }
        }
        if let Some((ok, s)) = self.restore_note.clone() {
            cy += 12.0;
            cy += Self::para(c, &s, ix, cy, iw, Font::Body, if ok { t.green } else { t.red });
        }
        for line in self.restore_lines.clone() {
            cy += 4.0;
            cy += Self::para(c, &line, ix, cy, iw, Font::Small, t.orange);
        }
        cy + PAD - y
    }

    /// Restore (or the wait for apps to close, or its progress).
    fn paint_go(&mut self, hub: &mut Hub, c: &mut Canvas, ix: f32, mut cy: f32, iw: f32, any: bool) -> f32 {
        let y = cy;
        if self.job == Job::Restoring {
            return self.progress(hub, c, ix, cy, iw, tr("Restoring…"));
        }
        if !self.blocked.is_empty() && self.blocked_for != Then::Save {
            return self.paint_blocked(hub, c, ix, cy, iw, tr("Close {apps} first: their data cannot be replaced while they are open."));
        }
        let idle = !self.busy();
        cy += Self::buttons(hub, c, ix, cy, iw, &[(tr("Restore"), true, (idle && any).then_some(RESTORE)), (tr("Close"), false, idle.then_some(CLOSE_FILE))]);
        cy - y
    }

    fn paint_kept(&mut self, hub: &mut Hub, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let t = hub.theme.clone();
        let Some((rec, kept, bytes)) = self.record.clone() else { return 0.0 };
        let (ix, iw) = (x + PAD, w - 2.0 * PAD);
        let mut cy = y + PAD;
        c.text(tr("Undo the last restore"), rect(ix, cy, iw, 24.0), Font::Title, t.t1, Align::Left);
        cy += 30.0;
        let root = core::root();
        let mut s = if kept.is_empty() {
            tr("The last restore replaced nothing: undoing it removes the data it brought.").to_string()
        } else if !rec.apps.is_empty() {
            fill(tr("What the last restore replaced is kept next to the apps' folders, in {path}."), &[("path", &root.display().to_string())])
        } else {
            fill(tr("Copies kept by earlier restores are in {path}."), &[("path", &root.display().to_string())])
        };
        if !kept.is_empty() {
            s.push(' ');
            s.push_str(&fill(tr("Folders: {list} ({size})."), &[("list", &kept.join(", ")), ("size", &bytes.map_or("…".into(), size))]));
        }
        cy += Self::para(c, &s, ix, cy, iw, Font::Small, t.t2) + 12.0;
        if rec.unfinished {
            let s = tr("The last restore was interrupted. Undo it to get your earlier data back, or restore the file again.");
            cy += Self::para(c, s, ix, cy, iw, Font::Small, t.orange) + 12.0;
        }
        let idle = !self.busy();
        let mut list = vec![];
        if !rec.apps.is_empty() {
            list.push((tr("Undo the last restore"), true, idle.then_some(UNDO)));
        }
        // (the kept copy of a restore that was cut is this PC's data)
        if !kept.is_empty() && !rec.unfinished {
            list.push((tr("Delete the kept copy"), false, idle.then_some(FORGET)));
        }
        cy += Self::buttons(hub, c, ix, cy, iw, &list);
        cy + PAD - y
    }
}

impl Page for Moving {
    fn shown(&mut self, hub: &mut Hub, _cx: &mut Cx) {
        if !self.busy() {
            self.rescan(hub);
        }
    }

    fn intro(&self) -> &'static str {
        tr("Changing PC or reinstalling Windows? Save the settings and data of every Plume app in one file, then bring them back on the new PC.")
    }

    fn paint(&mut self, hub: &mut Hub, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        if self.rows.is_none() && !self.scanning {
            self.rescan(hub);
        }
        let mut cy = y;
        for k in 0..4 {
            // each block on its card, which goes under it with the height it had in the image before (when it
            // changed, another image follows at once)
            let was = self.heights[k];
            if was > 0.0 {
                c.card(rect(x, cy, w, was));
            }
            let h = match k {
                0 => self.paint_save(hub, c, x, cy, w),
                1 => self.paint_weekly(hub, c, x, cy, w),
                2 => self.paint_restore(hub, c, x, cy, w),
                _ => self.paint_kept(hub, c, x, cy, w),
            };
            if (h - was).abs() > 0.5 {
                self.heights[k] = h;
                hub.again = true;
            }
            if h > 0.0 {
                cy += h + GROUP;
            }
        }
        // the native password field follows its box (and hides when its box is gone or out of view)
        if let Some(f) = self.field {
            match self.field_rects[f as usize] {
                Some(r) if r.y >= hub.view.y && r.bottom() <= hub.view.bottom() => hub.win.edit_place(r.inset_xy(12.0, 6.0)),
                _ => self.hide_field(hub),
            }
        }
        (cy - y - GROUP).max(0.0)
    }

    fn act(&mut self, n: u16, hub: &mut Hub, cx: &mut Cx) {
        match n {
            SAVE => self.save(hub, cx),
            CANCEL => self.cancel.store(true, Ordering::Relaxed),
            PROTECT if !self.busy() && !self.save_held() => {
                self.protect = !self.protect;
                if !self.protect {
                    self.save_pw.clear();
                    if self.field == Some(Field::Save) {
                        self.hide_field(hub);
                    }
                }
            }
            SHOW_PW => {
                self.show_pw = !self.show_pw;
                hub.win.edit_mask(!self.show_pw);
            }
            SAVE_FIELD => self.show_field(Field::Save, hub),
            OPEN_FIELD => self.show_field(Field::Open, hub),
            PICK_FILE => self.pick_file(hub, cx),
            OPEN => {
                if let Some(p) = self.pending.clone()
                    && !self.busy()
                {
                    self.open(p, hub, cx);
                }
            }
            RESTORE if !self.busy() => self.go(Then::Restore, hub, cx),
            WEEKLY => super::set_setting(weekly::SETTING, (!weekly::on()).into()),
            n if (COPY..COPY + weekly::KEPT as u16).contains(&n) && !self.busy() => {
                if let Some((_, path)) = self.copies.get((n - COPY) as usize).cloned() {
                    (self.opened, self.pending, self.restore_note) = (None, None, None);
                    self.restore_lines.clear();
                    self.hide_field(hub);
                    self.open(path, hub, cx);
                }
            }
            CLOSE_FILE if !self.busy() => {
                self.hide_field(hub);
                self.pending = None;
                self.opened = None;
                self.open_pw.clear();
                if self.blocked_for != Then::Save {
                    self.blocked.clear();
                }
            }
            WAIT if !self.busy() && !self.blocked.is_empty() => self.wait(hub, cx),
            STOP_WAIT => {
                if matches!(self.job, Job::Waiting(_)) {
                    self.cancel.store(true, Ordering::Relaxed);
                    self.job = Job::Idle;
                }
                self.blocked.clear();
                self.save_next = None;
            }
            UNDO if !self.busy() => {
                let text = format!(
                    "{}\n\n{}",
                    tr("Undo the last restore?"),
                    tr("The data it brought is removed and your earlier data is put back. The apps concerned must be closed.")
                );
                hub.ask(text, tr("Undo"), false, UNDO_OK);
            }
            UNDO_OK if !self.busy() && self.record.as_ref().is_some_and(|(r, ..)| !r.apps.is_empty()) => self.go(Then::Undo, hub, cx),
            FORGET if !self.busy() => {
                let text = format!("{}\n\n{}", tr("Delete the kept copy?"), tr("The last restore can no longer be undone. This cannot be undone."));
                hub.ask(text, tr("Delete"), true, FORGET_OK);
            }
            FORGET_OK if !self.busy() => self.forget(hub, cx),
            n if (ROW..EXTRA).contains(&n) && !self.busy() && !self.save_held() => {
                if let Some(p) = self.pick.get_mut((n - ROW) as usize) {
                    *p = !*p;
                }
            }
            n if (EXTRA..PACK_ROW).contains(&n) && !self.busy() && !self.save_held() => {
                let (e, k) = (((n - EXTRA) / 4) as usize, ((n - EXTRA) % 4) as usize);
                if let Some(x) = self.extras.get_mut(e).and_then(|v| v.get_mut(k)) {
                    *x = !*x;
                }
            }
            n if n >= PACK_ROW && !self.busy() => {
                if let Some(p) = self.opened.as_mut().and_then(|o| o.pick.get_mut((n - PACK_ROW) as usize)) {
                    *p = !*p;
                }
            }
            _ => {}
        }
        cx.repaint();
    }

    fn event(&mut self, ev: &Event, hub: &mut Hub, cx: &mut Cx) -> bool {
        match ev {
            Event::EditChanged(s) if self.field.is_some() => {
                if self.field == Some(Field::Save) {
                    self.save_pw = s.clone();
                } else {
                    self.open_pw = s.clone();
                }
                true
            }
            Event::EditKey { vk: 13, .. } if self.field.is_some() => {
                let f = self.field;
                self.hide_field(hub);
                self.act(if f == Some(Field::Save) { SAVE } else { OPEN }, hub, cx);
                true
            }
            Event::EditKey { vk: 27, .. } if self.field.is_some() => {
                self.hide_field(hub);
                cx.repaint();
                true
            }
            // a click on a tab or anything that is not this page takes the field away
            Event::MouseDown { p, .. } if self.field.is_some() => {
                if !matches!(hub.hits.at(*p), Some(Id::Page(SAVE_FIELD | OPEN_FIELD | SHOW_PW | SAVE | OPEN))) {
                    self.hide_field(hub);
                    cx.repaint();
                }
                false
            }
            _ => false,
        }
    }

    fn state(&self) -> Value {
        let phase = match self.job {
            Job::Idle => "idle",
            Job::Saving => "saving",
            Job::Opening => "opening",
            Job::Restoring => "restoring",
            Job::Undoing => "undoing",
            Job::Forgetting => "forgetting",
            Job::Waiting(_) => "waiting",
        };
        let rows: Vec<Value> = self
            .rows
            .iter()
            .flatten()
            .map(|r| {
                let e = &TABLE[r.entry];
                json!({
                    "key": e.key, "n": ROW + r.entry as u16, "picked": self.pick[r.entry], "bytes": self.chosen_bytes(r),
                    "out_bytes": r.scan.size(Class::Out), "files": r.scan.taken(&self.extras[r.entry]).map(|f| f.rel.clone()).collect::<Vec<_>>(),
                    "locked": r.scan.locked, "locked_note": if r.scan.locked { e.locked_note } else { "" }, "note": e.always_note,
                    "extras": e.extras.iter().enumerate().map(|(k, x)| json!({ "id": x.id, "on": self.extras[r.entry][k], "bytes": r.scan.size(Class::Extra(k)),
                        "n": EXTRA + r.entry as u16 * 4 + k as u16 })).collect::<Vec<_>>(),
                })
            })
            .collect();
        json!({
            "phase": phase,
            "scanning": self.scanning || self.rows.is_none(),
            "progress": [self.done.load(Ordering::Relaxed), self.total.load(Ordering::Relaxed)],
            "rows": rows,
            "total": self.total(),
            "weekly": { "on": weekly::on(), "n": WEEKLY, "copies": self.copies.iter().map(|x| x.0.clone()).collect::<Vec<_>>(), "first": COPY },
            "protect": self.protect,
            "save_note": self.save_note.as_ref().map(|(ok, s)| json!({ "ok": ok, "text": s })),
            "pending": self.pending.as_ref().map(|p| p.display().to_string()),
            "opened": self.opened.as_ref().map(|o| json!({
                "pc": o.pack.pc, "date": o.pack.date, "plume": o.pack.plume, "sealed": o.pack.sealed,
                "apps": o.pack.apps.iter().enumerate().map(|(i, a)| json!({
                    "key": TABLE[a.entry].key, "n": PACK_ROW + i as u16, "picked": o.pick[i], "bytes": a.size(), "files": a.files.len(),
                    "left": a.left, "installed": TABLE[a.entry].app.is_none_or(|x| x.installed()),
                    "extensions": extensions_in(&o.pack, i),
                    "warning": (extensions_in(&o.pack, i) > 0).then(|| extensions_note(extensions_in(&o.pack, i))),
                })).collect::<Vec<_>>(),
            })),
            "blocked": self.blocked.iter().map(|a| a.key()).collect::<Vec<_>>(),
            "blocked_for": (!self.blocked.is_empty()).then_some(match self.blocked_for {
                Then::Save => "save",
                Then::Restore => "restore",
                Then::Undo => "undo",
            }),
            "restore_note": self.restore_note.as_ref().map(|(ok, s)| json!({ "ok": ok, "text": s })),
            "restore_lines": self.restore_lines,
            "record": self.record.as_ref().map(|(r, kept, bytes)| json!({ "stamp": r.stamp, "apps": r.apps.iter().map(|a| &a.key).collect::<Vec<_>>(),
                "kept": kept, "bytes": bytes })),
            "field": self.field.map(|f| if f == Field::Save { "save" } else { "open" }),
        })
    }

    /// Another tab is chosen: the password field does not stay floating over it.
    fn hidden(&mut self, hub: &mut Hub, _cx: &mut Cx) {
        self.hide_field(hub);
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}
