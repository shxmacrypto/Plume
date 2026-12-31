//! What happens around a change: a snapshot first, a copy with Plume Backup (or the question when it isn't
//! installed), then the change on another thread. Also the graphics card's try / keep / revert, the stability test,
//! the crash guard, profiles, the sign-in value, snapshots restored, and the monitor window.

use super::{App, Modal, monitor, with_app};
use crate::{
    backend::{Fail, Hive, RUN_KEY, RUN_NAME, Shared, Val},
    backup_link::{self, Outcome},
    engine::{Engine, NO_WAIVER},
    gpu::{Fan, Guard, Knob, NoGuard, Profile, Profiles, Reason, Sight, StressResult, Telemetry, Tuning, Verdict},
    i18n::{fill, tf},
    snapshot::{self, Change, Why},
};
use plume_ui::Cx;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// How long the "Keep these settings?" question waits before going back.
pub const KEEP_SECS: u64 = 15;
/// How long the stability test lasts.
pub const STRESS_SECS: f64 = 60.0;
/// How long Plume Boost waits for Plume Backup's copy before going on (the copy finishes by itself).
const BACKUP_WAIT: Duration = Duration::from_secs(45);
pub const KEEP_TIMER: usize = 3;
/// A driver reset may be written to Windows' log a moment after the card went back to its settings.
const LATE_RESET: u64 = 5;

/// A change waiting for its snapshot (and, when Plume Backup is missing, for the user's answer).
#[derive(Clone, Debug, PartialEq)]
pub enum Pending {
    Apply { ids: Vec<&'static str>, offs: Vec<&'static str>, restore: bool },
    Limit { setting: &'static str, ac: bool, val: u32 },
    Mode { ac: bool, mode: &'static str },
    Attrib { setting: &'static str, val: u32 },
    GpuTry { card: String, tuning: Tuning },
    GpuStock { card: String },
    UndoAll,
    Restore { dir: PathBuf },
}

impl Pending {
    fn why(&self) -> (Why, String) {
        match self {
            Pending::Apply { ids, offs, .. } => (Why::Apply, [ids.as_slice(), offs.as_slice()].concat().join(", ")),
            Pending::Limit { setting, .. } | Pending::Attrib { setting, .. } => (Why::Processor, crate::engine::setting_name(setting).to_string()),
            Pending::Mode { .. } => (Why::Processor, crate::engine::mode_title().to_string()),
            Pending::GpuTry { card, .. } | Pending::GpuStock { card } => (Why::Gpu, card.clone()),
            Pending::UndoAll => (Why::UndoAll, String::new()),
            Pending::Restore { dir } => (Why::Restore, dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
        }
    }
}

/// The guard of an earlier change, and what it said when the next change was made.
pub type Older = (Guard, Verdict);

/// A graphics card setting being tried: what to go back to.
#[derive(Clone, Debug)]
pub struct Trying {
    pub card: String,
    pub prev: Tuning,
    pub logged: bool,
    /// The guard of an earlier change, still in its minutes: it watches again when this try is undone.
    pub older: Option<Older>,
    /// None while the stability test runs.
    pub deadline: Option<Instant>,
    pub result: Option<StressResult>,
}

#[derive(Clone, Debug, Default)]
pub struct Stress {
    pub done: f64,
    pub total: f64,
    pub tel: Option<Telemetry>,
    pub stop: Arc<AtomicBool>,
}

/// What the snapshot and Plume Backup's copy gave, for the message after a change.
#[derive(Clone, Debug)]
pub struct Protected {
    pub snap: Result<PathBuf, String>,
    pub backup: Option<Outcome>,
}

/// Takes the snapshot, then asks Plume Backup for its copy (on the worker thread).
/// `restoring`: the snapshot that is restored next.
pub fn protect(be: &Shared, why: Why, detail: &str, backup: bool, restoring: Option<&std::path::Path>) -> Protected {
    let snap = match restoring {
        Some(dir) => snapshot::take_before_restoring(be, detail, dir),
        None => snapshot::take(be, why, detail),
    }
    .map_err(|e| e.to_string());
    let backup = (backup && snap.is_ok()).then(|| backup_link::sync(BACKUP_WAIT));
    Protected { snap, backup }
}

pub fn outcome_text(pr: &Protected) -> String {
    if let Err(e) = &pr.snap {
        return fill(
            tf(
                "The snapshot could not be written ({}). Undo still works: the undo list was saved.",
                "L'instantané n'a pas pu être écrit ({}). L'annulation fonctionne quand même : la liste d'annulation a été enregistrée.",
            ),
            &[e],
        );
    }
    match &pr.backup {
        None => tf(
            "Snapshot kept on this PC (Plume Backup copies are off in Settings).",
            "Instantané gardé sur ce PC (copies Plume Backup coupées dans Paramètres).",
        )
        .into(),
        Some(Outcome::Copied(_)) => tf("Snapshot saved and copied by Plume Backup.", "Instantané enregistré et copié par Plume Backup.").into(),
        Some(Outcome::Late) => tf("Snapshot saved; Plume Backup is still copying it.", "Instantané enregistré ; Plume Backup le copie encore.").into(),
        Some(Outcome::Missing) => {
            tf("Snapshot kept on this PC only: Plume Backup isn't installed.", "Instantané gardé sur ce PC seulement : Plume Backup n'est pas installé.").into()
        }
        Some(Outcome::Failed(e)) => {
            fill(tf("Snapshot saved, but Plume Backup's copy failed: {}", "Instantané enregistré, mais la copie Plume Backup a échoué : {}"), &[e])
        }
    }
}

impl App {
    // ── the gate: Plume Backup there, or the question ────────────────────────────────────────────────────────────

    /// Runs a change after its snapshot. When the copy with Plume Backup is on but Plume Backup is missing, asks
    /// first (install it, or go on without it for this session).
    pub fn guarded(&mut self, p: Pending, cx: &mut Cx) {
        if self.busy.is_some() {
            return;
        }
        if self.set.backup && !self.backup_skip && !crate::backend::real::for_other_user() && backup_link::exe().is_none() {
            self.note("backup missing: asking".to_string());
            self.modal = Some(Modal::BackupMissing { pending: p });
            cx.repaint();
            return;
        }
        self.run_pending(p, cx);
    }

    /// Plume Backup is used, except for another account than this run's own (its Plume Backup data belongs to it).
    fn use_backup(&self) -> bool {
        self.set.backup && !self.backup_skip && !crate::backend::real::for_other_user() && backup_link::exe().is_some()
    }

    pub fn backup_without(&mut self, cx: &mut Cx) {
        let Some(Modal::BackupMissing { pending }) = self.modal.take() else { return };
        self.backup_skip = true;
        self.note("backup: going on without Plume Backup".to_string());
        self.run_pending(pending, cx);
    }

    /// `PlumeSetup.exe --install backup`, then the waiting change.
    pub fn backup_install(&mut self, cx: &mut Cx) {
        let pending = match self.modal.take() {
            Some(Modal::BackupMissing { pending }) => Some(pending),
            _ => None,
        };
        self.busy = Some("Installing Plume Backup…");
        self.note("backup: installing".to_string());
        cx.repaint();
        let sender = cx.sender();
        std::thread::spawn(move || {
            let r = backup_link::install();
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.busy = None;
                    app.note(format!("backup install: {r:?}"));
                    match r {
                        Ok(()) => {
                            app.say(tf("Plume Backup is installed.", "Plume Backup est installé."), cx);
                            if let Some(p) = pending {
                                app.run_pending(p, cx);
                            }
                        }
                        Err(e) => {
                            app.say(e, cx);
                            if let Some(p) = pending {
                                app.modal = Some(Modal::BackupMissing { pending: p });
                            }
                        }
                    }
                    cx.repaint();
                }
            });
        });
    }

    pub fn run_pending(&mut self, p: Pending, cx: &mut Cx) {
        match p {
            Pending::Apply { ids, offs, restore } => self.start_apply(ids, offs, restore, cx),
            Pending::UndoAll => self.run_undo(None, cx),
            other => self.work(other, cx),
        }
    }

    /// The snapshot (and copy) a worker takes before its change.
    pub fn protect_args(&self, p: &Pending) -> (Shared, Why, String, bool) {
        let (why, detail) = p.why();
        (self.be.clone(), why, detail, self.use_backup())
    }

    pub fn on_protected(&mut self, pr: &Protected) {
        self.note(format!("snapshot {:?} backup {:?}", pr.snap.as_ref().map(|p| p.display().to_string()), pr.backup));
        self.backup_line = outcome_text(pr);
        self.backup_bad = pr.snap.is_err();
        self.snaps_list = snapshot::list();
    }

    /// The other changes: processor settings, graphics cards, restoring a snapshot.
    fn work(&mut self, p: Pending, cx: &mut Cx) {
        self.busy = Some(match p {
            Pending::Restore { .. } => "Restoring…",
            _ => "Applying…",
        });
        cx.repaint();
        let (be, why, detail, backup) = self.protect_args(&p);
        let (engine, sender, waiver) = (self.engine.clone(), cx.sender(), self.set.intel_waiver);
        std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            }
            let pr = protect(&be, why, &detail, backup, if let Pending::Restore { dir } = &p { Some(dir) } else { None });
            let mut e = engine.lock().unwrap_or_else(|e| e.into_inner());
            e.waiver_ok = waiver;
            let out: Result<Done, Fail> =
                match &p {
                    Pending::Limit { setting, ac, val } => e.set_power(setting, *ac, *val).map(|_| Done::Plain),
                    Pending::Mode { ac, mode } => e.set_mode(*ac, mode).map(|_| Done::Plain),
                    // the processor settings Plume Boost manages are shown or hidden together
                    Pending::Attrib { val, .. } => snapshot::ATTRIB_SETTINGS.iter().try_for_each(|s| e.set_attrib(s, *val)).map(|_| Done::Plain),
                    Pending::GpuTry { card, tuning } => under_guard(&be, &[card], true, || e.set_gpu(card, tuning))
                        .map(|((prev, logged), older)| Done::Tried { card: card.clone(), prev, logged, older }),
                    Pending::GpuStock { card } => under_guard(&be, &[card], false, || e.reset_gpu(card)).map(|_| Done::Plain),
                    // (what the PC is now is only in the snapshot just taken: without it, nothing is restored)
                    Pending::Restore { dir } => match &pr.snap {
                        Ok(_) => restore_now(&be, &mut e, dir),
                        Err(why) => Err(Fail::Other(fill(
                            tf(
                                "Nothing was restored: a snapshot of the PC as it is now could not be written first ({}).",
                                "Rien n'a été restauré : un instantané du PC tel qu'il est n'a pas pu être écrit d'abord ({}).",
                            ),
                            &[why],
                        ))),
                    },
                    Pending::Apply { .. } | Pending::UndoAll => Ok(Done::Plain),
                };
            drop(e);
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.busy = None;
                    app.on_protected(&pr);
                    app.note(format!("work {p:?}: {out:?}"));
                    app.refresh();
                    app.reload_gpu();
                    match out {
                        Ok(Done::Tried { card, prev, logged, older }) => {
                            app.trying =
                                Some(Trying { card, prev, logged, older, deadline: Some(Instant::now() + Duration::from_secs(KEEP_SECS)), result: None });
                            app.modal = Some(Modal::Keep);
                            cx.timer(KEEP_TIMER, Some(250));
                        }
                        Ok(Done::Restored { changed, fails, rights }) => {
                            app.sync_signin();
                            let msg = if fails.is_empty() {
                                fill(tf("Snapshot restored: {} settings put back.", "Instantané restauré : {} réglages remis."), &[&changed.to_string()])
                            } else {
                                fill(
                                    tf("{} settings could not be put back: {}", "{} réglages n'ont pas pu être remis : {}"),
                                    &[&fails.len().to_string(), &fails[0]],
                                )
                            };
                            app.say(msg, cx);
                            if rights && !app.admin {
                                app.modal = Some(Modal::Elevate(super::Why::Undo));
                            }
                        }
                        Ok(Done::Plain) => {
                            app.say(tf("Changed. Undo it from Changes whenever you like.", "Changé. Annulez-le depuis Changements quand vous voulez."), cx)
                        }
                        // (refused with those rights already: asking for them again would lead nowhere)
                        Err(Fail::NeedsAdmin) if app.admin => {
                            app.say(tf("Windows or the driver refused this setting.", "Windows ou le pilote a refusé ce réglage."), cx)
                        }
                        Err(Fail::NeedsAdmin) => {
                            app.modal = Some(Modal::Elevate(super::Why::Power));
                        }
                        Err(Fail::Other(w)) if w == NO_WAIVER => app.modal = Some(Modal::Waiver { stock: false }),
                        Err(f) => app.say(f.text(), cx),
                    }
                    cx.repaint();
                }
            });
        });
    }

    // ── graphics cards ───────────────────────────────────────────────────────────────────────────────────────────

    /// Reads the cards, the selected one's settings, the profiles (not while a change runs).
    pub fn reload_gpu(&mut self) {
        self.cards = self.be.gpus();
        if !self.cards.iter().any(|c| c.id == self.set.gpu_card) {
            // the first card that can be tuned, otherwise the first
            self.set.gpu_card = self.cards.iter().find(|c| c.caps.tunable()).or(self.cards.first()).map(|c| c.id.clone()).unwrap_or_default();
        }
        if let Ok(mut c) = self.live_ctl.card.lock() {
            c.clone_from(&self.set.gpu_card);
        }
        let card = self.set.gpu_card.clone();
        let cur = self.be.gpu_get(&card);
        if self.gpu_now != cur || self.draft.is_none() {
            self.draft = cur.clone();
        }
        self.gpu_now = cur;
        self.profiles = Profiles::load();
    }

    pub fn gpu_card(&self) -> Option<&crate::gpu::Card> {
        self.cards.iter().find(|c| c.id == self.set.gpu_card)
    }

    pub fn select_card(&mut self, i: usize, cx: &mut Cx) {
        if let Some(c) = self.cards.get(i) {
            self.set.gpu_card = c.id.clone();
            self.draft = None;
            self.set.save();
            self.reload_gpu();
            cx.repaint();
        }
    }

    pub fn draft_changed(&self) -> bool {
        self.draft.is_some() && self.draft != self.gpu_now
    }

    /// One step of a knob (the − and + buttons).
    pub fn knob_step(&mut self, k: Knob, dir: i8, cx: &mut Cx) {
        let Some(r) = self.gpu_card().and_then(|c| c.caps.range(k)) else { return };
        let step = match k {
            Knob::CoreOffset | Knob::MemOffset | Knob::CoreMax | Knob::MemMax | Knob::Voltage | Knob::VoltOffset => r.step.max(5.0),
            _ => r.step.max(1.0),
        };
        if let Some(d) = &mut self.draft {
            let v = d.get(k).unwrap_or(r.default);
            d.knobs.insert(k, r.clamp(v + step * dir as f64));
        }
        cx.repaint();
    }

    pub fn knob_set(&mut self, k: Knob, v: f64) {
        let Some(r) = self.gpu_card().and_then(|c| c.caps.range(k)) else { return };
        if let Some(d) = &mut self.draft {
            d.knobs.insert(k, r.clamp(v));
        }
    }

    pub fn fan_mode(&mut self, i: usize, cx: &mut Cx) {
        let Some(c) = self.gpu_card().cloned() else { return };
        let Some(d) = &mut self.draft else { return };
        d.fan = match i {
            0 if c.vendor != crate::gpu::Vendor::Amd => Fan::Auto,
            1 => match c.caps.fan_fixed {
                Some(r) => Fan::Fixed(r.clamp(50.0) as u32),
                None => return,
            },
            _ => match &c.caps.fan_curve {
                Some(fc) => {
                    let n = fc.points.max(2);
                    let pts = match &self.gpu_now.as_ref().map(|t| t.fan.clone()) {
                        Some(Fan::Curve(p)) if p.len() == n => p.clone(),
                        _ => (0..n).map(|k| (40 + (k as u32) * 50 / (n as u32 - 1), 30 + (k as u32) * 60 / (n as u32 - 1))).collect(),
                    };
                    Fan::Curve(pts)
                }
                None => return,
            },
        };
        cx.repaint();
    }

    pub fn fan_fixed_step(&mut self, dir: i8, cx: &mut Cx) {
        let Some(r) = self.gpu_card().and_then(|c| c.caps.fan_fixed) else { return };
        if let Some(Tuning { fan: Fan::Fixed(p), .. }) = &mut self.draft {
            *p = r.clamp(*p as f64 + 5.0 * dir as f64) as u32;
        }
        cx.repaint();
    }

    pub fn fan_point(&mut self, i: usize, temp: bool, dir: i8, cx: &mut Cx) {
        let Some(fc) = self.gpu_card().and_then(|c| c.caps.fan_curve.clone()) else { return };
        if let Some(Tuning { fan: Fan::Curve(pts), .. }) = &mut self.draft
            && let Some(p) = pts.get_mut(i)
        {
            if temp {
                p.0 = fc.temp.clamp(p.0 as f64 + 5.0 * dir as f64) as u32;
            } else {
                p.1 = fc.speed.clamp(p.1 as f64 + 5.0 * dir as f64) as u32;
            }
        }
        cx.repaint();
    }

    pub fn gpu_try(&mut self, cx: &mut Cx) {
        let (Some(card), Some(t)) = (self.gpu_card().cloned(), self.draft.clone()) else { return };
        if card.needs_waiver && !self.set.intel_waiver {
            self.modal = Some(Modal::Waiver { stock: false });
            cx.repaint();
            return;
        }
        let tuning = card.caps.clamp(&t);
        self.note(format!("gpu try {}: {}", card.id, tuning.describe()));
        self.guarded(Pending::GpuTry { card: card.id, tuning }, cx);
    }

    pub fn gpu_stock(&mut self, cx: &mut Cx) {
        let Some(card) = self.gpu_card().cloned() else { return };
        if card.needs_waiver && !self.set.intel_waiver {
            self.modal = Some(Modal::Waiver { stock: true });
            cx.repaint();
            return;
        }
        self.guarded(Pending::GpuStock { card: card.id }, cx);
    }

    /// The waiver is accepted: what was asked for goes on.
    pub fn accept_waiver(&mut self, cx: &mut Cx) {
        let stock = matches!(self.modal.take(), Some(Modal::Waiver { stock: true }));
        self.set.intel_waiver = true;
        self.set.save();
        self.note("intel waiver accepted".to_string());
        if stock { self.gpu_stock(cx) } else { self.gpu_try(cx) }
    }

    /// "Keep": the settings stay; the crash guard keeps watching for its minutes.
    pub fn keep(&mut self, cx: &mut Cx) {
        if self.trying.take().is_some() {
            if let Some(g) = Guard::load() {
                let _ = Guard { asking: false, ..g }.save();
            }
            self.note("gpu kept".to_string());
            self.modal = None;
            cx.timer(KEEP_TIMER, None);
            self.say(
                tf(
                    "Kept. For the next 10 minutes, a crash or driver reset puts the previous settings back.",
                    "Gardé. Pendant 10 minutes, un plantage ou une réinitialisation du pilote remet les réglages précédents.",
                ),
                cx,
            );
        }
    }

    /// Back to the settings before the try (the countdown ran out, or "Revert").
    pub fn revert(&mut self, why: &str, cx: &mut Cx) {
        let Some(t) = self.trying.take() else { return };
        cx.timer(KEEP_TIMER, None);
        let r = self.engine.lock().map(|mut e| e.revert_gpu(&t.card, &t.prev, t.logged)).unwrap_or(Err(Fail::Missing));
        // (refused: the guard stays and tries again)
        if r.is_ok() {
            back_to(t.older);
        }
        self.note(format!("gpu reverted ({why}): {r:?}"));
        if !matches!(self.modal, Some(Modal::StressDone { .. })) {
            self.modal = None;
        }
        self.refresh();
        self.draft = None;
        self.reload_gpu();
        match r {
            Ok(()) => self.say(tf("Back to the previous settings.", "Retour aux réglages précédents."), cx),
            Err(f) => self.say(f.text(), cx),
        }
    }

    pub fn keep_tick(&mut self, cx: &mut Cx) {
        let Some(t) = &self.trying else {
            cx.timer(KEEP_TIMER, None);
            return;
        };
        if t.deadline.is_some_and(|d| Instant::now() >= d) {
            self.revert("no answer", cx);
        }
        cx.repaint();
    }

    pub fn keep_secs_left(&self) -> Option<u64> {
        let d = self.trying.as_ref()?.deadline?;
        Some(d.saturating_duration_since(Instant::now()).as_secs_f64().ceil() as u64)
    }

    /// The stability test, from the "Keep these settings?" question (the countdown waits) or from the page.
    pub fn stress_start(&mut self, cx: &mut Cx) {
        if self.stress.is_some() {
            return;
        }
        let Some(card) = self.gpu_card().cloned() else { return };
        if let Some(t) = &mut self.trying {
            t.deadline = None;
        }
        let st = Stress { total: STRESS_SECS, ..Default::default() };
        let stop = st.stop.clone();
        self.stress = Some(st);
        self.modal = Some(Modal::Stress);
        self.note(format!("stress start {}", card.id));
        cx.repaint();
        let (be, sender) = (self.be.clone(), cx.sender());
        std::thread::spawn(move || {
            let s2 = sender;
            let mut last = Instant::now() - Duration::from_secs(1);
            let r = be.gpu_stress(&card.id, STRESS_SECS, &stop, &mut |done, total, tel| {
                if last.elapsed() >= Duration::from_millis(200) {
                    last = Instant::now();
                    s2.send(move |h, cx| {
                        if let Some(app) = with_app(h)
                            && let Some(s) = &mut app.stress
                        {
                            (s.done, s.total, s.tel) = (done, total, tel);
                            cx.repaint();
                        }
                    });
                }
            });
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.on_stress(r, cx);
                }
            });
        });
    }

    fn on_stress(&mut self, r: StressResult, cx: &mut Cx) {
        self.stress = None;
        self.note(format!("stress done: {r:?}"));
        let trying = self.trying.is_some();
        if r.unstable() && trying {
            // what the test is for: an unstable setting goes back by itself
            self.modal = Some(Modal::StressDone { result: r.clone(), reverted: true });
            self.revert("stability test failed", cx);
            self.modal = Some(Modal::StressDone { result: r, reverted: true });
        } else if trying {
            if let Some(t) = &mut self.trying {
                t.deadline = Some(Instant::now() + Duration::from_secs(KEEP_SECS));
                t.result = Some(r);
            }
            self.modal = Some(Modal::Keep);
            cx.timer(KEEP_TIMER, Some(250));
        } else {
            self.modal = Some(Modal::StressDone { result: r, reverted: false });
        }
        cx.repaint();
    }

    pub fn stress_stop(&mut self) {
        if let Some(s) = &self.stress {
            s.stop.store(true, Ordering::Relaxed);
        }
    }

    /// The crash guard: a driver reset, or a restart without a clean shutdown, soon after a change puts the previous
    /// settings back and pauses "apply at sign-in".
    pub fn check_guard(&mut self, cx: &mut Cx) {
        if self.card_changing() || self.guard_looking {
            return;
        }
        let g = match Guard::read() {
            Ok(Some(g)) => g,
            Ok(None) => {
                self.guard_again = None;
                return;
            }
            Err(NoGuard::Unread) => return,
            Err(NoGuard::Damaged) => return self.guard_lost(cx),
        };
        // (a driver that refused is asked again once a minute)
        if self.guard_again.is_some_and(|t| Instant::now() < t) {
            return;
        }
        // (on another thread: Windows searches its whole log, which takes a moment)
        self.guard_looking = true;
        let (be, sender) = (self.be.clone(), cx.sender());
        std::thread::spawn(move || {
            let v = guard_verdict(&be, &g);
            sender.send(move |h, cx| {
                if let Some(app) = with_app(h) {
                    app.guard_looking = false;
                    app.on_verdict(g, v, cx);
                }
            });
        });
    }

    /// A card is being changed, tried or tested: the guard waits.
    fn card_changing(&self) -> bool {
        self.stress.is_some() || self.trying.is_some() || self.busy.is_some()
    }

    /// The guard is there but damaged: the PC stopped just as a card was changed. What the card had is not known, so only
    /// the profile of sign-in is stopped.
    fn guard_lost(&mut self, cx: &mut Cx) {
        self.note("guard: damaged".to_string());
        self.set.gpu_signin_blocked = true;
        self.set.gpu_notice = Reason::UncleanRestart.code().to_string();
        self.set.save();
        Guard::clear();
        if self.toast.is_none() {
            self.say(Reason::UncleanRestart.text(), cx);
        }
        cx.repaint();
    }

    /// What to do with the guard `g`, unless something changed since it was looked at.
    fn on_verdict(&mut self, g: Guard, verdict: Verdict, cx: &mut Cx) {
        if self.card_changing() || Guard::load().as_ref() != Some(&g) {
            return;
        }
        match verdict {
            Verdict::Wait => {}
            Verdict::Stable => {
                self.note("guard: stable".to_string());
                Guard::clear();
            }
            Verdict::Revert(reason) => {
                // (the person is told once)
                let first = self.guard_again.is_none();
                let r = revert_guard(&self.be, &g);
                self.note(format!("guard: reverted {} ({reason:?}): {r:?}", g.card));
                // (the card is gone: nothing is left to put back)
                if matches!(r, Ok(()) | Err(Fail::Missing)) {
                    Guard::clear();
                    self.guard_again = None;
                    if let Ok(mut e) = self.engine.lock() {
                        e.forget_cards_put_back();
                    }
                    self.refresh();
                } else {
                    self.guard_again = Some(Instant::now() + Duration::from_secs(60));
                }
                if first && reason != Reason::NotKept {
                    self.set.gpu_signin_blocked = true;
                    self.set.gpu_notice = reason.code().to_string();
                    self.set.save();
                }
                self.draft = None;
                self.reload_gpu();
                match r {
                    Ok(()) if reason == Reason::NotKept => {
                        self.say(format!("{} {}", reason.text(), tf("Back to the previous settings.", "Retour aux réglages précédents.")), cx)
                    }
                    Ok(()) => self.modal = Some(Modal::GpuReverted { reason }),
                    Err(f) if first => self.say(format!("{} {}", reason.text(), f.text()), cx),
                    Err(_) => {}
                }
                cx.repaint();
            }
        }
    }

    // ── profiles and sign-in ─────────────────────────────────────────────────────────────────────────────────────

    pub fn profile_save(&mut self, cx: &mut Cx) {
        let cards = self.cards.iter().filter(|c| c.caps.tunable()).filter_map(|c| self.be.gpu_get(&c.id).map(|t| (c.id.clone(), t))).collect();
        let r = add_profile(cards);
        self.profiles = Profiles::load();
        self.note(format!("profile saved {r:?}"));
        match r {
            Ok(name) => self.say(fill(tf("Saved as \"{}\".", "Enregistré sous « {} »."), &[&name]), cx),
            Err(why) => self.say(why, cx),
        }
    }

    /// A profile's values for this card go into the controls; Try applies them.
    pub fn profile_load(&mut self, i: usize, cx: &mut Cx) {
        let card = self.set.gpu_card.clone();
        if let Some(t) = self.profiles.list.get(i).and_then(|p| p.cards.get(&card)).cloned() {
            self.draft = Some(t);
            self.say(tf("Loaded. Press Try to use it.", "Chargé. Appuyez sur Essayer pour l'utiliser."), cx);
        } else {
            self.say(tf("This profile has nothing for this card.", "Ce profil n'a rien pour cette carte."), cx);
        }
    }

    pub fn profile_delete(&mut self, i: usize, cx: &mut Cx) {
        if self.busy.is_some() {
            return;
        }
        let r = remove_profile(i);
        self.profiles = Profiles::load();
        match r {
            Ok(true) => self.set_signin(None, cx),
            Ok(false) => {}
            Err(why) => self.say(why, cx),
        }
        cx.repaint();
    }

    /// Chooses the profile applied when Windows starts (None: none). The Run value is logged, so Undo removes it.
    pub fn set_signin(&mut self, name: Option<String>, cx: &mut Cx) {
        // (the change under way holds the engine, maybe for a minute: the window does not wait for it)
        if self.busy.is_some() {
            return;
        }
        let r = self.engine.lock().map(|mut e| choose_signin(&self.be, &mut e, name.as_deref())).unwrap_or(Err(Fail::Missing));
        self.profiles = Profiles::load();
        self.note(format!("signin {name:?}: {r:?}"));
        if name.is_some() && r.is_ok() {
            self.set.gpu_signin_blocked = false;
            self.set.gpu_notice.clear();
            self.set.save();
        }
        self.refresh();
        match r {
            Ok(()) if name.is_some() => {
                self.say(tf("Applied each time you sign in to Windows.", "Appliqué à chaque connexion à Windows."), cx);
            }
            Ok(()) => self.say(tf("No longer applied at sign-in.", "N'est plus appliqué à la connexion."), cx),
            Err(f) => self.say(f.text(), cx),
        }
    }

    /// After an undo or a restored snapshot: when the Run value is gone, no profile is applied at sign-in any more,
    /// so none is shown as chosen.
    pub fn sync_signin(&mut self) {
        if self.profiles.signin.is_some() && signin_headless(&self.be) {
            self.profiles = Profiles::load();
            self.note("signin: Run value gone, cleared".to_string());
        }
    }

    // ── snapshots ────────────────────────────────────────────────────────────────────────────────────────────────

    pub fn ask_restore(&mut self, i: usize, cx: &mut Cx) {
        let Some((dir, _)) = self.snaps_list.get(i).cloned() else { return };
        let made = self.engine.lock().map(|e| e.made_plans()).unwrap_or_default();
        match read_snapshot(&self.be, &dir, &made) {
            Ok((changes, _)) => {
                let admin = changes.iter().any(Change::needs_admin);
                self.modal = Some(Modal::Restore { dir, lines: changes.iter().map(Change::describe).collect(), admin });
            }
            Err(e) => {
                self.note(format!("snapshot unreadable: {} ({e})", dir.display()));
                self.say(snapshot::unreadable_text(), cx);
            }
        }
        cx.repaint();
    }

    /// A restore was cut short (the PC or Plume Boost stopped): it is offered again.
    pub fn restore_again(&mut self, cx: &mut Cx) {
        let Some(dir) = unfinished() else { return };
        self.note(format!("restore unfinished: {}", dir.display()));
        match self.snaps_list.iter().position(|(d, _)| *d == dir) {
            Some(i) => {
                self.ask_restore(i, cx);
                if !matches!(self.modal, Some(Modal::Restore { .. })) {
                    // (it can no longer be read, which was said)
                    finished();
                    return;
                }
                self.say(
                    tf(
                        "Restoring this snapshot was cut short: what is left to put back is listed here.",
                        "La restauration de cet instantané a été interrompue : ce qu'il reste à remettre est dans cette liste.",
                    ),
                    cx,
                );
            }
            None => finished(),
        }
    }

    pub fn restore_ok(&mut self, cx: &mut Cx) {
        let Some(Modal::Restore { dir, lines, admin }) = self.modal.clone() else { return };
        if lines.is_empty() {
            finished();
            self.modal = None;
            self.say(tf("Nothing to change: the PC is already as in this snapshot.", "Rien à changer : le PC est déjà comme dans cet instantané."), cx);
            return;
        }
        if admin && !self.admin {
            self.modal = Some(Modal::Elevate(super::Why::Undo));
            cx.repaint();
            return;
        }
        self.modal = None;
        self.guarded(Pending::Restore { dir }, cx);
    }

    // ── the monitor ──────────────────────────────────────────────────────────────────────────────────────────────

    pub fn toggle_monitor(&mut self, cx: &mut Cx) {
        if let Some(w) = self.monitor.take() {
            w.close();
            self.set.monitor = false;
        } else {
            self.monitor = monitor::open(&self.gfx, self.pal.clone(), self.live.clone());
            self.set.monitor = self.monitor.is_some();
        }
        self.watch();
        self.set.save();
        cx.repaint();
    }
}

/// What a worker did, for the window.
#[derive(Debug)]
enum Done {
    Plain,
    Tried {
        card: String,
        prev: Tuning,
        logged: bool,
        older: Option<Older>,
    },
    /// `rights`: something was refused for want of administrator rights.
    Restored {
        changed: usize,
        fails: Vec<String>,
        rights: bool,
    },
}

/// What to do with a guard now. Takes a moment: Windows' log is searched.
pub fn guard_verdict(be: &Shared, g: &Guard) -> Verdict {
    let (from, to) = g.blamed();
    let mut s = Sight {
        now: crate::engine::now(),
        boot: be.boot_time(),
        boot_id: be.boot_id(),
        uptime: be.uptime(),
        clean_shutdown: be.clean_shutdown_time(),
        last_alive: 0,
        resets: be.driver_resets(from, to),
    };
    if g.restarted(&s) {
        s.last_alive = be.last_alive(s.boot.saturating_sub(5));
    }
    g.verdict(&s)
}

/// Changes graphics cards with the crash guard set first: if the PC stops in the middle, what they had is on the disk
/// and the next start puts it back. Nothing is changed when that can't be written. When the change fails and the cards
/// are as they were, the guard goes too; if a card kept a part of it, the guard stays. `asking`: the person has yet to
/// say "Keep". Also gives the guard of an earlier change that was still in its minutes.
fn under_guard<T>(be: &Shared, cards: &[&String], asking: bool, change: impl FnOnce() -> Result<T, Fail>) -> Result<(T, Option<Older>), Fail> {
    let was: Vec<(&String, Tuning)> = cards.iter().filter_map(|c| Some((*c, be.gpu_get(c)?))).collect();
    if was.is_empty() {
        return Err(Fail::Missing);
    }
    // an earlier change that has not proved itself yet: what the cards had before that one is what counts
    let older: Option<Older> = Guard::load().map(|g| (guard_verdict(be, &g), g)).filter(|o| o.0 != Verdict::Stable).map(|(v, g)| (g, v));
    let mut all: std::collections::BTreeMap<String, Tuning> = was.iter().map(|(c, t)| (c.to_string(), t.clone())).collect();
    if let Some((g, _)) = &older {
        all.extend(g.cards().map(|(c, t)| (c.clone(), t.clone())));
    }
    let first = was[0].0.clone();
    let previous = all.remove(&first).unwrap_or_default();
    let g = Guard {
        card: first,
        changed_at: crate::engine::now(),
        previous,
        boot: be.boot_time(),
        also: all,
        boot_id: be.boot_id(),
        uptime: be.uptime(),
        asking,
        resets_from: 0,
    };
    if !g.save() {
        return Err(Fail::Other(
            tf(
                "The previous settings could not be written to the disk, so the card was not changed.",
                "Les réglages précédents n'ont pas pu être écrits sur le disque, donc la carte n'a pas été changée.",
            )
            .into(),
        ));
    }
    match change() {
        Ok(t) => Ok((t, older)),
        Err(e) => {
            if was.iter().all(|(c, t)| be.gpu_get(c).as_ref() == Some(t)) {
                back_to(older);
            }
            Err(e)
        }
    }
}

/// The cards are as they were before a change: its guard goes, the one of the change before comes back. That one is not
/// blamed for the driver resets of the change that was undone, only for one it had seen before it.
fn back_to(older: Option<Older>) {
    match older {
        Some((mut g, said)) => {
            if said != Verdict::Revert(Reason::DriverReset) {
                g.resets_from = crate::engine::now() + LATE_RESET;
            }
            let _ = g.save();
        }
        None => Guard::clear(),
    }
}

/// Which snapshot is being restored: written before the first change, gone after the last one.
fn restoring() -> PathBuf {
    crate::settings::data_dir().join("restoring.json")
}

fn unfinished() -> Option<PathBuf> {
    std::fs::read(restoring()).ok().and_then(|b| serde_json::from_slice(&b).ok())
}

fn finished() {
    let _ = std::fs::remove_file(restoring());
}

/// What restoring a snapshot changes, and the undo list it goes with. An error when any of it can't be read.
fn read_snapshot(be: &Shared, dir: &std::path::Path, made: &[String]) -> Result<(Vec<Change>, crate::engine::UndoLog), String> {
    Ok((snapshot::plan(be, dir, made)?, snapshot::saved_log(dir)?))
}

/// Restores a snapshot. An error when it can't be read: nothing was changed then, the undo list neither.
fn restore_now(be: &Shared, e: &mut Engine, dir: &std::path::Path) -> Result<Done, Fail> {
    let Ok((all, log)) = read_snapshot(be, dir, &e.made_plans()) else {
        if unfinished().as_deref() == Some(dir) {
            finished();
        }
        return Err(Fail::Other(snapshot::unreadable_text().into()));
    };
    if !crate::settings::save_json(&restoring(), &dir) {
        let why = crate::settings::disk_refused().into();
        return Ok(Done::Restored { changed: 0, fails: vec![why], rights: false });
    }
    // (an overclock on an Arc card, on a PC where Intel's waiver was not accepted: that card stays as it is)
    let intel = be.gpus();
    let held = |c: &Change| match c {
        Change::Gpu { card, tuning, .. } => !e.waiver_ok && intel.iter().any(|g| g.id == *card && g.needs_waiver && *tuning != g.caps.stock()),
        _ => false,
    };
    let (held, changes): (Vec<Change>, Vec<Change>) = all.into_iter().partition(held);
    let cards: Vec<&String> = changes.iter().filter_map(|c| if let Change::Gpu { card, .. } = c { Some(card) } else { None }).collect();
    let mut fails = if cards.is_empty() {
        snapshot::apply(be, &changes)
    } else {
        let mut fails = Vec::new();
        let r = under_guard(be, &cards, false, || {
            fails = snapshot::apply(be, &changes);
            // (a card that refused: the guard goes if they all are as they were)
            fails.iter().find(|(c, _)| matches!(c, Change::Gpu { .. })).map_or(Ok(()), |(_, f)| Err(f.clone()))
        });
        if let (Err(f), true) = (r, fails.is_empty()) {
            // the guard could not be written: the cards stay as they are, the rest is restored
            let (gpu, rest): (Vec<Change>, Vec<Change>) = changes.iter().cloned().partition(|c| matches!(c, Change::Gpu { .. }));
            fails = snapshot::apply(be, &rest);
            fails.extend(gpu.into_iter().map(|c| (c, f.clone())));
        }
        fails
    };
    finished();
    let changed = changes.len() - fails.len();
    fails.extend(held.into_iter().map(|c| (c, Fail::Other(tf("Intel's overclocking waiver", "Décharge d'overclocking d'Intel").into()))));
    let rights = fails.iter().any(|(_, f)| *f == Fail::NeedsAdmin);
    let before = e.refused.len();
    if fails.is_empty() {
        // the PC is as it was then: the undo log of then is the right one (minus what Plume Boost never writes)
        e.replace_log(log);
    } else if changed > 0 {
        // a part of it is as it was then: what the list of then can undo joins the one of now
        e.merge_log(log);
    }
    let refused: Vec<String> = e.refused[before..].iter().map(|x| format!("{}: {}", x.before.describe(), crate::engine::refused_text())).collect();
    let mut fails: Vec<String> = fails
        .iter()
        .map(|(c, f)| match c {
            Change::Refused(_) => c.describe(),
            _ => format!("{} ({})", c.describe(), f.text()),
        })
        .collect();
    fails.extend(refused);
    Ok(Done::Restored { changed, fails, rights })
}

/// Puts back the settings a crash guard saved. gpu_guard.json is in the user's own folder, where any program of
/// the user can edit it, and this may run in a window started as administrator: only a card that is there, and
/// only values inside what its driver reports (what Plume Boost itself read there), are ever set.
pub fn revert_guard(be: &Shared, g: &Guard) -> crate::backend::Res {
    let (cards, mut done, mut bad) = (be.gpus(), 0, None);
    for (id, before) in g.cards() {
        // (a card that is no longer there has nothing to get back)
        let Some(c) = cards.iter().find(|c| c.id == *id) else { continue };
        crate::engine::going_back(be, id);
        match be.gpu_set(id, &c.caps.clamp(before)) {
            Ok(()) => done += 1,
            Err(e) => bad = Some(e),
        }
    }
    match bad {
        Some(e) => Err(e),
        None if done == 0 => Err(Fail::Missing),
        None => Ok(()),
    }
}

/// For the headless `--apply-gpu-profile`: the crash guard's check without a window. True when a profile may be
/// applied now.
pub fn guard_headless(be: &Shared) -> bool {
    let g = match Guard::read() {
        Ok(Some(g)) => g,
        Ok(None) => return true,
        // (nothing is applied when it is not known how the last change went)
        Err(NoGuard::Unread) => return false,
        Err(NoGuard::Damaged) => {
            block_signin(Reason::UncleanRestart.code());
            Guard::clear();
            return false;
        }
    };
    match guard_verdict(be, &g) {
        Verdict::Wait => true,
        Verdict::Stable => {
            Guard::clear();
            true
        }
        Verdict::Revert(r) => {
            // refused: the guard stays, for the window or the next start
            if matches!(revert_guard(be, &g), Ok(()) | Err(Fail::Missing)) {
                Guard::clear();
            }
            if r != Reason::NotKept {
                block_signin(r.code());
            }
            false
        }
    }
}

/// No profile is applied at sign-in any more, and the Graphics card page says why.
fn block_signin(why: &str) {
    let mut s = crate::settings::Settings::load();
    s.gpu_signin_blocked = true;
    s.gpu_notice = why.into();
    s.save();
}

/// When the Run value is gone, no profile is kept as chosen for sign-in (also used by the headless `--undo-all`). True
/// when one was, and no longer is. A file that can't be read is left as it is.
pub fn signin_headless(be: &Shared) -> bool {
    let Some(mut ps) = Profiles::read() else { return false };
    if ps.signin.is_none() || be.reg_get(Hive::User, RUN_KEY, RUN_NAME).is_some() {
        return false;
    }
    ps.signin = None;
    ps.save()
}

/// Saves the settings of the cards as a new profile, and gives its name. An error, and the file as it was, when it can't
/// be written.
fn add_profile(cards: std::collections::BTreeMap<String, Tuning>) -> Result<String, String> {
    let mut ps = Profiles::to_change()?;
    let name = ps.next_name();
    ps.list.push(Profile { name: name.clone(), cards });
    if ps.save() { Ok(name) } else { Err(crate::settings::disk_refused().into()) }
}

/// Deletes the `i`-th profile. True when it was the one of sign-in.
fn remove_profile(i: usize) -> Result<bool, String> {
    let mut ps = Profiles::to_change()?;
    if i >= ps.list.len() {
        return Ok(false);
    }
    let was_signin = ps.signin.as_deref() == Some(ps.list.remove(i).name.as_str());
    if was_signin {
        ps.signin = None;
    }
    if ps.save() { Ok(was_signin) } else { Err(crate::settings::disk_refused().into()) }
}

/// The profile applied at sign-in: the choice in gpu_profiles.json, and the Run value that makes Windows apply it.
/// Switched on, the Run value comes first: refused, nothing is chosen. Switched off, it goes whatever the file says.
fn choose_signin(be: &Shared, e: &mut Engine, name: Option<&str>) -> crate::backend::Res {
    let choose = || {
        let mut ps = Profiles::to_change().map_err(Fail::Other)?;
        if name.is_some_and(|n| ps.get(n).is_none()) {
            return Err(Fail::Missing);
        }
        ps.signin = name.map(Into::into);
        if ps.save() { Ok(()) } else { Err(Fail::Other(crate::settings::disk_refused().into())) }
    };
    let mut run = |v: Option<Val>| e.set_reg("gpu_signin", Hive::User, RUN_KEY, RUN_NAME, v);
    if name.is_none() {
        let chosen = choose();
        run(None)?;
        return chosen;
    }
    let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    let none_before = be.reg_get(Hive::User, RUN_KEY, RUN_NAME).is_none();
    run(Some(Val::Sz(format!("\"{exe}\" --apply-gpu-profile"))))?;
    choose().inspect_err(|_| {
        if none_before {
            e.undo("gpu_signin");
        }
    })
}

/// `--apply-gpu-profile` (the Run value at sign-in): the crash guard first, then the chosen profile, through the
/// engine (logged, undoable), with a new guard. Exit code 0 when applied or nothing to do.
pub fn apply_profile_headless(be: Shared) -> i32 {
    if !guard_headless(&be) {
        return 0;
    }
    let set = crate::settings::Settings::load();
    if set.gpu_signin_blocked {
        return 0;
    }
    let ps = Profiles::load();
    let Some(p) = ps.signin.as_ref().and_then(|n| ps.get(n)).cloned() else { return 0 };
    let mut e = Engine::new(be.clone(), Some(crate::settings::data_dir()));
    e.waiver_ok = set.intel_waiver;
    let mut code = 0;
    for (card, t) in &p.cards {
        if let Err(f) = under_guard(&be, &[card], false, || e.set_gpu(card, t)) {
            code = 1;
            if f == Fail::NeedsAdmin {
                block_signin(crate::gpu::NOTICE_ADMIN);
            }
        }
    }
    code
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::backend::Backend;
    use crate::backend::fake::{Fake, State, fake_gpu};
    use crate::gpu::Fan;
    use std::sync::{Mutex, MutexGuard};

    /// The files of the guard, the settings and the profiles are in one folder: these tests go one after the other, each
    /// in an empty one.
    pub(crate) fn folder() -> MutexGuard<'static, ()> {
        static ONE: Mutex<()> = Mutex::new(());
        let g = ONE.lock().unwrap_or_else(|e| e.into_inner());
        crate::settings::init_dir(Some(std::env::temp_dir().join(format!("plume-boost-flows-{}", std::process::id()))));
        let d = crate::settings::data_dir();
        assert!(d.starts_with(std::env::temp_dir()), "{}", d.display());
        let _ = std::fs::remove_dir_all(&d);
        g
    }

    const NV: &str = "nvidia-1-rtx4070";

    fn pc() -> (std::sync::Arc<Fake>, Shared) {
        let fake = std::sync::Arc::new(Fake::memory(State { gpus: vec![fake_gpu("nvidia").unwrap(), fake_gpu("amd").unwrap()], ..State::default() }));
        (fake.clone(), fake)
    }

    /// An overclock and a lower power limit, which this driver only gives to an administrator.
    fn overclock(be: &Shared) -> Tuning {
        let mut t = be.gpu_get(NV).unwrap();
        t.knobs.insert(Knob::CoreOffset, 150.0);
        t.knobs.insert(Knob::Power, 150.0);
        t
    }

    /// B1: the driver takes the clocks, then refuses the power limit.
    #[test]
    fn a_setting_refused_half_way_is_put_back() {
        let _one = folder();
        let (fake, be) = pc();
        fake.poke(|s| s.gpu_refuses = "power".into());
        let (stock, want) = (be.gpu_get(NV).unwrap(), overclock(&be));
        let mut e = Engine::new(be.clone(), None);
        let card = NV.to_string();
        let r = under_guard(&be, &[&card], true, || e.set_gpu(NV, &want));
        assert_eq!(r.map(|_| ()), Err(Fail::NeedsAdmin));
        assert_eq!(be.gpu_get(NV), Some(stock.clone()), "the clocks are back");
        assert!(e.log.entries.is_empty() && Guard::load().is_none(), "nothing changed: nothing to undo, nothing to watch");

        // and when the driver refuses to put them back too: the undo entry and the guard stay
        fake.poke(|s| s.gpu_stuck = true);
        assert!(matches!(under_guard(&be, &[&card], true, || e.set_gpu(NV, &want)), Err(Fail::Other(_))));
        assert_ne!(be.gpu_get(NV), Some(stock.clone()));
        assert_eq!(e.log.entries.len(), 1);
        assert_eq!(Guard::load().map(|g| (g.card, g.previous)), Some((NV.to_string(), stock.clone())));
        fake.poke(|s| (s.gpu_stuck, s.gpu_refuses, s.fail) = (false, String::new(), Vec::new()));
        assert_eq!(e.undo("gpu"), []);
        assert_eq!(be.gpu_get(NV), Some(stock));
    }

    /// B2: the PC stops while the profile of sign-in is being applied. The next start puts the card back and applies
    /// nothing.
    #[test]
    fn a_crash_inside_the_change_is_undone_at_the_next_start() {
        let _one = folder();
        let (fake, be) = pc();
        let stock = be.gpu_get(NV).unwrap();
        let cards = [(NV.to_string(), overclock(&be))].into_iter().collect();
        assert!(Profiles { list: vec![Profile { name: "P".into(), cards }], signin: Some("P".into()) }.save());
        fake.poke(|s| s.gpu_stops = true);
        let b2 = be.clone();
        assert!(std::thread::spawn(move || apply_profile_headless(b2)).join().is_err(), "the PC stops");
        let g = Guard::load().expect("written before the change");
        assert_eq!(g.previous, stock);
        // Windows starts again
        let fake = std::sync::Arc::new(Fake::memory(State { gpus: vec![fake_gpu("nvidia").unwrap()], ..State::default() }));
        let be: Shared = fake.clone();
        fake.test_event("crash");
        let mut t = stock.clone();
        t.knobs.insert(Knob::CoreOffset, 150.0);
        be.gpu_set(NV, &t).unwrap();
        assert_eq!(apply_profile_headless(be.clone()), 0);
        assert_eq!(be.gpu_get(NV), Some(stock.clone()));
        let set = crate::settings::Settings::load();
        assert!(set.gpu_signin_blocked && set.gpu_notice == "unclean_restart" && Guard::load().is_none());
        // and the one after that applies nothing either
        assert_eq!(apply_profile_headless(be.clone()), 0);
        assert_eq!(be.gpu_get(NV), Some(stock));
    }

    /// A profile that needs administrator rights: the card stays as it was, and the page can say why.
    #[test]
    fn a_profile_that_needs_rights_says_so() {
        let _one = folder();
        let (fake, be) = pc();
        let stock = be.gpu_get(NV).unwrap();
        let cards = [(NV.to_string(), overclock(&be))].into_iter().collect();
        assert!(Profiles { list: vec![Profile { name: "P".into(), cards }], signin: Some("P".into()) }.save());
        fake.poke(|s| s.gpu_refuses = "power".into());
        assert_eq!(apply_profile_headless(be.clone()), 1);
        assert_eq!(be.gpu_get(NV), Some(stock));
        assert_eq!(crate::settings::Settings::load().gpu_notice, crate::gpu::NOTICE_ADMIN);
        assert!(Reason::notice_text(crate::gpu::NOTICE_ADMIN).contains("administrator"));
    }

    /// Two cards changed one after the other: both get back what they had, and a second try on the same card goes back to
    /// what it had before the first one, which had not proved itself.
    #[test]
    fn the_guard_keeps_the_oldest_settings_of_every_card() {
        let _one = folder();
        let (_, be) = pc();
        let amd = "amd-3-rx7800xt".to_string();
        let (nv, stock) = (NV.to_string(), [be.gpu_get(NV).unwrap(), be.gpu_get(&amd).unwrap()]);
        let mut e = Engine::new(be.clone(), None);
        let mut t = overclock(&be);
        under_guard(&be, &[&nv], false, || e.set_gpu(NV, &t)).unwrap();
        let mut a = stock[1].clone();
        a.knobs.insert(Knob::CoreMax, 2300.0);
        under_guard(&be, &[&amd], false, || e.set_gpu(&amd, &a)).unwrap();
        t.knobs.insert(Knob::CoreOffset, 200.0);
        let (_, older) = under_guard(&be, &[&nv], true, || e.set_gpu(NV, &t)).unwrap();
        assert_eq!(older.map(|(g, _)| g.card), Some(amd.clone()));
        let g = Guard::load().unwrap();
        assert!(g.asking && g.cards().count() == 2);
        assert_eq!(revert_guard(&be, &g), Ok(()));
        assert_eq!([be.gpu_get(NV).unwrap(), be.gpu_get(&amd).unwrap()], stock);
    }

    /// A second try is undone after the driver was reset: the settings kept before it are not to blame. A reset that came
    /// before the try, or after it was undone, is theirs.
    #[test]
    fn a_reset_during_a_try_is_not_blamed_on_the_settings_before_it() {
        let nv = NV.to_string();
        // (the reset of the first settings, seen or not when the try began)
        for before in [false, true] {
            let _one = folder();
            let (fake, be) = pc();
            let stock = be.gpu_get(NV).unwrap();
            let mut e = Engine::new(be.clone(), None);
            let with =
                |mhz: f64| Tuning { knobs: stock.knobs.iter().map(|(k, v)| (*k, if *k == Knob::CoreOffset { mhz } else { *v })).collect(), ..stock.clone() };
            under_guard(&be, &[&nv], false, || e.set_gpu(NV, &with(100.0))).unwrap();
            if before {
                assert!(fake.test_event("reset"));
            }
            let ((prev, logged), older) = under_guard(&be, &[&nv], true, || e.set_gpu(NV, &with(200.0))).unwrap();
            fake.test_event("reset");
            // what "Revert" and a failed stability test do
            e.revert_gpu(NV, &prev, logged).unwrap();
            back_to(older);
            let g = Guard::load().unwrap();
            assert_eq!((be.gpu_get(NV), &g.previous), (Some(with(100.0)), &stock));
            if before {
                assert_eq!(guard_verdict(&be, &g), Verdict::Revert(Reason::DriverReset));
                continue;
            }
            assert_eq!(guard_verdict(&be, &g), Verdict::Wait);
            assert_eq!(g.changed_at + crate::gpu::GUARD_SECS, g.blamed().1, "the minutes still run from the first change");
            fake.poke(|s| s.resets.push(crate::engine::now() + 60));
            assert_eq!(guard_verdict(&be, &g), Verdict::Revert(Reason::DriverReset));
            assert_eq!((revert_guard(&be, &g), be.gpu_get(NV)), (Ok(()), Some(stock)));
        }
        // a file of an older version counts them all
        let old: Guard = serde_json::from_str(r#"{"card":"c","changed_at":100,"previous":{"knobs":{},"fan":"Auto"},"boot":1}"#).unwrap();
        assert_eq!(old.blamed(), (100, 100 + crate::gpu::GUARD_SECS));
    }

    /// The PC stopped while the guard was being written: how the last change went is not known, so the profile of sign-in
    /// is not applied, now or at the next start.
    #[test]
    fn a_damaged_guard_applies_nothing_at_sign_in() {
        let file = || crate::settings::data_dir().join("gpu_guard.json");
        let whole = serde_json::to_vec_pretty(&Guard { card: NV.into(), changed_at: 1, ..Default::default() }).unwrap();
        for (what, bytes) in [("empty", vec![]), ("zeros", vec![0; whole.len()]), ("cut", whole[..whole.len() / 2].to_vec())] {
            let _one = folder();
            let (_, be) = pc();
            let stock = be.gpu_get(NV).unwrap();
            let mut t = stock.clone();
            t.knobs.insert(Knob::CoreOffset, 150.0);
            let ps = Profiles { list: vec![Profile { name: "P".into(), cards: [(NV.to_string(), t.clone())].into() }], signin: Some("P".into()) };
            assert!(ps.save());
            std::fs::write(file(), bytes).unwrap();
            assert_eq!(Guard::read(), Err(NoGuard::Damaged), "{what}");
            for _ in 0..2 {
                assert_eq!(apply_profile_headless(be.clone()), 0);
                assert_eq!(be.gpu_get(NV), Some(stock.clone()), "{what}");
                let set = crate::settings::Settings::load();
                assert!(set.gpu_signin_blocked && set.gpu_notice == "unclean_restart" && !file().exists(), "{what}");
            }
            // no guard at all, and nothing against it: the profile is applied
            crate::settings::Settings::default().save();
            assert_eq!(apply_profile_headless(be.clone()), 0);
            assert_eq!(be.gpu_get(NV), Some(t));
        }
        // a guard Windows does not let read for now: nothing is applied, and nothing is decided
        let _one = folder();
        let (_, be) = pc();
        std::fs::create_dir_all(file()).unwrap();
        assert!(!guard_headless(&be) && !crate::settings::Settings::load().gpu_signin_blocked);
    }

    /// A profile is "saved" only when it is, and a file that can't be read is not taken for an empty one.
    #[test]
    fn graphics_profiles_are_never_written_over() {
        let _one = folder();
        let dir = crate::settings::data_dir();
        let file = dir.join("gpu_profiles.json");
        let (_, be) = pc();
        let cards = || [(NV.to_string(), overclock(&be))].into_iter().collect();
        assert_eq!(add_profile(cards()).as_deref(), Ok("Profile 1"));
        assert_eq!(add_profile(cards()).as_deref(), Ok("Profile 2"));
        let good = std::fs::read(&file).unwrap();

        // the disk refuses (another program holds the file: it can be read, not replaced)
        use std::os::windows::fs::OpenOptionsExt;
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&file).unwrap();
        assert_eq!(add_profile(cards()), Err(crate::settings::disk_refused().into()));
        assert_eq!(remove_profile(0), Err(crate::settings::disk_refused().into()));
        drop(held);
        // it can't even be read
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();
        assert!(add_profile(cards()).is_err() && remove_profile(0).is_err() && Profiles::read().is_none());
        drop(held);
        assert_eq!(std::fs::read(&file).unwrap(), good);
        assert_eq!(Profiles::load().list.len(), 2);

        // damaged: looking at it changes nothing; the next one saved keeps the old bytes aside
        std::fs::write(&file, &good[..good.len() / 2]).unwrap();
        assert!(Profiles::load().list.is_empty() && !signin_headless(&be));
        assert_eq!(std::fs::read(&file).unwrap(), good[..good.len() / 2]);
        assert_eq!(add_profile(cards()).as_deref(), Ok("Profile 1"));
        assert_eq!(std::fs::read(dir.join("gpu_profiles.bad.json")).unwrap(), good[..good.len() / 2]);
        assert_eq!(Profiles::load().list.len(), 1);
        assert_eq!((remove_profile(0), remove_profile(0)), (Ok(false), Ok(false)));
    }

    /// "At sign-in" says on only when Windows will apply the profile.
    #[test]
    fn the_profile_of_sign_in_and_its_run_value_go_together() {
        let _one = folder();
        let (fake, be) = pc();
        let dir = crate::settings::data_dir();
        let file = dir.join("gpu_profiles.json");
        let mut e = Engine::new(be.clone(), Some(dir.clone()));
        let run = || be.reg_get(Hive::User, RUN_KEY, RUN_NAME).is_some();
        let chosen = || Profiles::read().and_then(|p| p.signin);
        let hold = || {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::OpenOptions::new().read(true).share_mode(1).open(&file).unwrap()
        };
        add_profile([(NV.to_string(), overclock(&be))].into_iter().collect()).unwrap();

        // Windows refuses the Run value
        fake.poke(|s| s.fail = vec!["plumeboostgpu".into()]);
        assert!(choose_signin(&be, &mut e, Some("Profile 1")).is_err());
        assert_eq!((run(), chosen(), e.log.entries.len()), (false, None, 0));
        fake.poke(|s| s.fail.clear());
        // the disk refuses the choice
        let held = hold();
        assert!(choose_signin(&be, &mut e, Some("Profile 1")).is_err());
        drop(held);
        assert_eq!((run(), chosen(), e.log.entries.len()), (false, None, 0));
        // a profile that is no longer there
        assert_eq!(choose_signin(&be, &mut e, Some("Profile 9")), Err(Fail::Missing));
        assert_eq!((run(), e.log.entries.len()), (false, 0));

        assert_eq!(choose_signin(&be, &mut e, Some("Profile 1")), Ok(()));
        assert_eq!((run(), chosen().as_deref()), (true, Some("Profile 1")));
        assert_eq!(choose_signin(&be, &mut e, None), Ok(()));
        assert_eq!((run(), chosen()), (false, None));
        // switched off while the disk refuses: Windows applies nothing any more all the same
        choose_signin(&be, &mut e, Some("Profile 1")).unwrap();
        let held = hold();
        assert!(choose_signin(&be, &mut e, None).is_err() && !run());
        drop(held);
        assert!(signin_headless(&be) && chosen().is_none());
    }

    /// How each end of a stability test is called.
    #[test]
    fn a_stopped_test_is_not_called_unstable() {
        crate::i18n::set("en");
        let title = |r: StressResult| crate::ui::paint::stress_title(&r);
        let ok = StressResult { secs: 60.0, ..Default::default() };
        assert_eq!(title(ok.clone()), "Stable for the whole test");
        assert_eq!(title(StressResult { stopped: true, ..ok.clone() }), "Stability test");
        assert_eq!(title(StressResult { failed_to_start: Some("x".into()), ..Default::default() }), "Stability test");
        for r in
            [StressResult { stopped: true, errors: 2, ..ok.clone() }, StressResult { errors: 2, ..ok.clone() }, StressResult { device_removed: true, ..ok }]
        {
            assert_eq!(title(r), "Not stable");
        }
    }

    /// Restoring a snapshot: written down first, gone when it is done; the cards it changes are under the guard.
    #[test]
    fn a_restore_is_under_the_guard_too() {
        let _one = folder();
        let (_, be) = pc();
        let mut e = Engine::new(be.clone(), None);
        let stock = be.gpu_get(NV).unwrap();
        let mut t = stock.clone();
        t.knobs.insert(Knob::CoreOffset, 150.0);
        e.set_gpu(NV, &t).unwrap();
        let snap = snapshot::take(&be, Why::Gpu, "").unwrap();
        assert_eq!(e.undo("gpu"), []);
        assert!(matches!(restore_now(&be, &mut e, &snap), Ok(Done::Restored { changed: 1, fails, rights: false }) if fails.is_empty()));
        assert_eq!(be.gpu_get(NV), Some(t));
        assert_eq!(Guard::load().map(|g| g.previous), Some(stock));
        assert!(unfinished().is_none());
    }

    /// The card refuses its power limit in the middle of a restore: what the restore did change can still be undone, and
    /// what the list held before it too.
    #[test]
    fn a_restore_refused_in_part_can_still_be_undone() {
        let two = ["gamedvr_off", "transparency_off"];
        for (listed, plan) in [(false, false), (true, false), (false, true), (true, true)] {
            let _one = folder();
            let (fake, be) = pc();
            let first = fake.snapshot();
            let mut e = Engine::new(be.clone(), Some(crate::settings::data_dir()));
            assert!(e.apply(&two).failed.is_empty());
            if plan {
                assert!(e.apply(&["plan_ultimate"]).failed.is_empty());
            }
            e.set_gpu(NV, &overclock(&be)).unwrap();
            let snap = snapshot::take(&be, Why::Gpu, "").unwrap();
            let then = fake.snapshot();
            assert_eq!(e.undo_all(), []);
            assert!(e.log.entries.is_empty());
            if listed {
                assert!(e.apply(&["startup_delay_off"]).failed.is_empty());
            }
            fake.poke(|s| s.gpu_refuses = "power".into());
            let r = restore_now(&be, &mut e, &snap);
            assert!(matches!(&r, Ok(Done::Restored { changed, fails, rights: true }) if *changed > 0 && fails.len() == 1), "{r:?}");
            for id in two {
                assert!(e.log.entries.iter().any(|x| x.tweak == id), "{id} is in the list ({listed}, {plan})");
            }
            assert!(!e.log.entries.iter().any(|x| x.tweak == "gpu"), "the card is as before Plume Boost: nothing to undo there");
            assert_eq!(fake.snapshot().active, then.active);
            // the list on the disk says the same, and everything goes back
            let mut e = Engine::new(be.clone(), Some(crate::settings::data_dir()));
            fake.poke(|s| s.gpu_refuses = String::new());
            assert_eq!(e.undo_all(), []);
            let now = fake.snapshot();
            assert_eq!((now.reg, now.active, now.gpus[0].now.clone()), (first.reg, first.active, first.gpus[0].now.clone()), "({listed}, {plan})");
            assert_eq!(now.plans.len(), first.plans.len());
        }
    }

    /// The first change of a restore is refused already: the undo list stays as it was.
    #[test]
    fn a_restore_that_changed_nothing_leaves_the_undo_list() {
        let _one = folder();
        let (fake, be) = pc();
        let mut e = Engine::new(be.clone(), Some(crate::settings::data_dir()));
        let mut t = be.gpu_get(NV).unwrap();
        t.knobs.insert(Knob::Power, 150.0);
        e.set_gpu(NV, &t).unwrap();
        let snap = snapshot::take(&be, Why::Gpu, "").unwrap();
        t.knobs.insert(Knob::Power, 160.0);
        e.set_gpu(NV, &t).unwrap();
        fake.poke(|s| s.gpu_refuses = "power".into());
        let (memory, disk) = (e.log.clone(), std::fs::read(crate::settings::data_dir().join("undo.json")).unwrap());
        assert!(matches!(restore_now(&be, &mut e, &snap), Ok(Done::Restored { changed: 0, fails, rights: true }) if fails.len() == 1));
        assert_eq!(e.log, memory);
        assert_eq!(std::fs::read(crate::settings::data_dir().join("undo.json")).unwrap(), disk);
    }

    /// A snapshot that is gone or damaged is not "0 settings put back": nothing is changed, and it is said.
    #[test]
    fn an_unreadable_snapshot_leaves_the_undo_list() {
        let _one = folder();
        let (fake, be) = pc();
        let mut e = Engine::new(be.clone(), Some(crate::settings::data_dir()));
        assert!(e.apply(&["gamedvr_off"]).failed.is_empty());
        e.set_gpu(NV, &overclock(&be)).unwrap();
        let snap = snapshot::take(&be, Why::Gpu, "").unwrap();
        assert_eq!(e.undo("gpu"), []);
        let (memory, disk, pc) = (e.log.clone(), std::fs::read(crate::settings::data_dir().join("undo.json")).unwrap(), fake.snapshot());
        assert!(!memory.entries.is_empty());
        let refused = |e: &mut Engine, what: &str| {
            assert_eq!(restore_now(&be, e, &snap).map(|_| ()), Err(Fail::Other(snapshot::unreadable_text().into())), "{what}");
            assert_eq!(e.log, memory, "{what}");
            assert_eq!(std::fs::read(crate::settings::data_dir().join("undo.json")).unwrap(), disk, "{what}");
            assert_eq!((fake.snapshot().reg, fake.snapshot().gpus), (pc.reg.clone(), pc.gpus.clone()), "{what}");
            assert!(unfinished().is_none(), "{what}");
        };
        for name in ["registry.reg", "power.json", "services.json", "gpu.json", "undo.json"] {
            let f = snap.join(name);
            let good = std::fs::read(&f).unwrap();
            std::fs::write(&f, &good[..good.len().min(20)]).unwrap();
            refused(&mut e, name);
            std::fs::write(&f, good).unwrap();
        }
        let away = snap.with_file_name("away");
        std::fs::rename(&snap, &away).unwrap();
        refused(&mut e, "the folder is gone");
        std::fs::rename(&away, &snap).unwrap();
        // one of an older version, without an undo list: it had none, and is restored
        std::fs::remove_file(snap.join("undo.json")).unwrap();
        assert!(matches!(restore_now(&be, &mut e, &snap), Ok(Done::Restored { changed, fails, .. }) if changed > 0 && fails.is_empty()));
        assert!(e.log.entries.is_empty());
    }

    /// The driver of an Arc card forgets the waiver with each program: the crash guard and a restored snapshot still put
    /// the card back, but an overclock is only restored when the person accepted the waiver.
    #[test]
    fn an_arc_card_is_put_back_by_a_new_program() {
        let _one = folder();
        let arc = "intel-3-arca770";
        let card = || std::sync::Arc::new(Fake::memory(State { gpus: vec![fake_gpu("arc").unwrap()], ..State::default() }));
        let (fake, stock) = (card(), card().gpu_get(arc).unwrap());
        let be: Shared = fake.clone();
        let mut t = stock.clone();
        t.knobs.insert(Knob::CoreOffset, 100.0);
        let calm = snapshot::take(&be, Why::Gpu, "").unwrap();
        let mut e = Engine::new(be.clone(), None);
        e.waiver_ok = true;
        e.set_gpu(arc, &t).unwrap();
        let fast = snapshot::take(&be, Why::Gpu, "").unwrap();
        let again = |s: State| -> Shared { std::sync::Arc::new(Fake::memory(s)) };

        let be = again(fake.snapshot());
        let g = Guard { card: arc.into(), changed_at: 1, previous: stock.clone(), boot: 1, ..Default::default() };
        assert_eq!((revert_guard(&be, &g), be.gpu_get(arc)), (Ok(()), Some(stock.clone())));

        let be = again(fake.snapshot());
        let r = restore_now(&be, &mut Engine::new(be.clone(), None), &calm);
        assert!(matches!(r, Ok(Done::Restored { changed: 1, fails, .. }) if fails.is_empty()));
        assert_eq!(be.gpu_get(arc), Some(stock.clone()));

        for yes in [false, true] {
            let be = again(card().snapshot());
            let mut e = Engine::new(be.clone(), None);
            e.waiver_ok = yes;
            let Ok(Done::Restored { changed, fails, .. }) = restore_now(&be, &mut e, &fast) else { panic!() };
            assert_eq!((changed, fails.len()), if yes { (1, 0) } else { (0, 1) });
            assert_eq!(be.gpu_get(arc), Some(if yes { t.clone() } else { stock.clone() }));
        }
    }

    /// B5: a snapshot that could not be written is not called "kept".
    #[test]
    fn a_failed_snapshot_is_said() {
        crate::i18n::set("en");
        let pr = Protected { snap: Err("disk full".into()), backup: None };
        assert_eq!(outcome_text(&pr), "The snapshot could not be written (disk full). Undo still works: the undo list was saved.");
        assert!(outcome_text(&Protected { snap: Ok(PathBuf::new()), backup: None }).starts_with("Snapshot kept"));
    }

    /// gpu_guard.json lives in the user's own folder: whatever another program plants there, putting the
    /// "previous" settings back never goes beyond what the card's driver reports.
    #[test]
    fn a_planted_guard_stays_inside_the_card_limits() {
        let fake = std::sync::Arc::new(Fake::memory(State { gpus: vec![fake_gpu("nvidia").unwrap(), fake_gpu("amd").unwrap()], ..State::default() }));
        let be: Shared = fake.clone();
        // NVIDIA: the fan may not go under 30 %; AMD: a curve of 5 points, 20 % at least
        let nv = Guard {
            card: "nvidia-1-rtx4070".into(),
            changed_at: 1,
            previous: Tuning { fan: Fan::Fixed(5), ..Default::default() },
            boot: 1,
            ..Default::default()
        };
        let amd = Guard {
            card: "amd-3-rx7800xt".into(),
            changed_at: 1,
            previous: Tuning { fan: Fan::Curve(vec![(100, 0); 40]), ..Default::default() },
            boot: 1,
            ..Default::default()
        };
        let _ = revert_guard(&be, &nv);
        let _ = revert_guard(&be, &amd);
        let s = fake.snapshot();
        let fan = |id: &str| s.gpus.iter().find(|g| g.card.id == id).map(|g| g.now.fan.clone());
        match fan("nvidia-1-rtx4070") {
            Some(Fan::Fixed(p)) => assert!(p >= 30, "NVIDIA fan at {p} %"),
            other => panic!("{other:?}"),
        }
        match fan("amd-3-rx7800xt") {
            Some(Fan::Curve(pts)) => assert!(pts.len() <= 5 && pts.iter().all(|(t, p)| *p >= 20 && (25..=100).contains(t)), "AMD curve {pts:?}"),
            other => panic!("{other:?}"),
        }
        // a card that isn't there: nothing happens
        let none = Guard { card: "nvidia-9-ghost".into(), ..nv };
        assert!(revert_guard(&be, &none).is_err());
    }
}
