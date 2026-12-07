//! Repair: checks each app's files against the installer Plume keeps, repairs them with it, and goes back to the
//! version before. The work itself (no drawing) is in `repair_core.rs`, with what is compared and why.

use super::{
    Page, later,
    repair_core::{self as core, BackError, Kept, LineState, RepairError, Report, Target},
    tr,
};
use crate::{apps, i18n::fill, ui::Hub};
use plume_ui::{Align, Canvas, Cx, Font, rect};
use serde_json::{Value, json};
use std::{
    any::Any,
    os::windows::process::CommandExt,
    time::{Duration, Instant},
};

/// The page's places.
const CHECK: u16 = 1;
const REPAIR_ALL: u16 = 2;
const DOWNLOAD: u16 = 3;
const GO_BACK: u16 = 4;
const GO_BACK_SURE: u16 = 5;
/// "Try again" after closing an open app: everything, or the line `n - RETRY`.
const RETRY_ALL: u16 = 6;
/// "Prepare a report" (the "Report a problem" dialog, report.rs).
const REPORT: u16 = 7;
/// The Repair button of the line `n - LINE`.
const LINE: u16 = 100;
const RETRY: u16 = 300;
/// The page checks again by itself when it comes back on screen after this long.
const STALE: Duration = Duration::from_secs(10);

/// Long work of the page.
#[derive(Clone, Debug, PartialEq)]
enum Work {
    Repairing,
    Downloading,
    GoingBack,
}

#[derive(Default)]
pub struct Repair {
    report: Option<Report>,
    checking: bool,
    checked_at: Option<Instant>,
    work: Option<Work>,
    /// What the last action did (true: it worked).
    note: Option<(String, bool)>,
    progress: Option<u32>,
}

impl Repair {
    pub fn new() -> Repair {
        Repair::default()
    }

    /// Something else is installing (an app's card, an update): the page waits for it.
    fn installer_busy(hub: &Hub) -> bool {
        hub.installing()
    }

    /// Checks on a thread, quietly; the result comes back with `later`.
    fn start_check(&mut self, hub: &mut Hub) {
        if self.checking || self.work.is_some() || Self::installer_busy(hub) {
            return;
        }
        self.checking = true;
        let sender = hub.win.sender();
        std::thread::spawn(move || {
            let report = core::check();
            later::<Repair>(&sender, super::REPAIR, move |page, _hub, _cx| {
                page.checking = false;
                page.checked_at = Some(Instant::now());
                page.report = Some(report);
            });
        });
    }

    /// Repairs these lines with the kept installer (an open app is asked to close first).
    fn repair(&mut self, targets: Vec<Target>, retry: u16, hub: &mut Hub, cx: &mut Cx) {
        if self.work.is_some() || Self::installer_busy(hub) {
            hub.say(tr("Wait until the current installation is over.").to_string(), cx);
            return;
        }
        if targets.is_empty() {
            return;
        }
        if let Some(app) = targets.iter().find_map(|t| match t {
            Target::App(a) if core::in_use(*a) => Some(*a),
            _ => None,
        }) {
            hub.ask(fill(tr("{app} is open\n\nClose it, then repair it."), &[("app", app.name())]), tr("Repair now"), false, retry);
            return;
        }
        let mut keys: Vec<&'static str> = targets.iter().filter_map(|t| t.key()).collect();
        keys.dedup();
        let suite = keys.contains(&"suite");
        let Some(turn) = apps::installer_turn() else { return };
        self.work = Some(Work::Repairing);
        self.note = None;
        let sender = hub.win.sender();
        std::thread::spawn(move || {
            let r = core::repair(&keys);
            drop(turn);
            later::<Repair>(&sender, super::REPAIR, move |page, hub, _cx| {
                page.work = None;
                page.note = Some(match r {
                    Ok(()) if suite => (tr("Repaired. Plume Suite uses its repaired program the next time it opens.").to_string(), true),
                    Ok(()) => (tr("Repaired.").to_string(), true),
                    Err(RepairError::Setup) => (tr("The kept installer cannot repair anything: download it again.").to_string(), false),
                    Err(RepairError::Failed(e)) => (fill(tr("The repair did not work ({e})."), &[("e", &e)]), false),
                });
                hub.refresh();
                page.start_check(hub);
            });
        });
    }

    /// Downloads the installer of this version again, in place of the missing or damaged copy.
    fn download(&mut self, hub: &mut Hub, cx: &mut Cx) {
        if self.work.is_some() || Self::installer_busy(hub) {
            hub.say(tr("Wait until the current installation is over.").to_string(), cx);
            return;
        }
        let Some(turn) = apps::installer_turn() else { return };
        self.work = Some(Work::Downloading);
        self.progress = None;
        self.note = None;
        let sender = hub.win.sender();
        std::thread::spawn(move || {
            let r = core::download_setup(&mut |p| later::<Repair>(&sender, super::REPAIR, move |page, _, _| page.progress = Some(p)));
            drop(turn);
            later::<Repair>(&sender, super::REPAIR, move |page, hub, _cx| {
                page.work = None;
                page.progress = None;
                page.note = Some(match r {
                    Ok(()) => (fill(tr("The installer of version {v} was downloaded and checked."), &[("v", plume_update::VERSION)]), true),
                    Err(e) => (fill(tr("Could not download the installer: {e}"), &[("e", &e)]), false),
                });
                page.start_check(hub);
            });
        });
    }

    /// The version before that can be gone back to (kept, unchanged, older than this one).
    fn previous(&self) -> Option<&core::Previous> {
        self.report.as_ref()?.previous.as_ref().filter(|p| plume_update::newer(plume_update::VERSION, &p.version))
    }

    fn go_back(&mut self, hub: &mut Hub, cx: &mut Cx) {
        if self.work.is_some() || Self::installer_busy(hub) {
            hub.say(tr("Wait until the current installation is over.").to_string(), cx);
            return;
        }
        let Some(turn) = apps::installer_turn() else { return };
        self.work = Some(Work::GoingBack);
        self.note = None;
        let sender = hub.win.sender();
        std::thread::spawn(move || {
            let r = core::go_back();
            drop(turn);
            later::<Repair>(&sender, super::REPAIR, move |page, hub, cx| {
                page.work = None;
                match r {
                    Ok(v) => {
                        page.note = Some((fill(tr("Back to version {v}."), &[("v", &v)]), true));
                        hub.refresh();
                        // the older Plume Suite takes the place of this one (no what's new screen: nothing is new)
                        if apps::running_installed() {
                            restart(cx);
                        } else {
                            page.start_check(hub);
                        }
                    }
                    Err(e) => {
                        let v = page.previous().map(|p| p.version.clone()).unwrap_or_default();
                        page.note = Some((
                            match e {
                                BackError::None => tr("No version before is kept on this PC.").to_string(),
                                BackError::Tampered => fill(tr("The copy of version {v} changed since it was kept, so it was not run."), &[("v", &v)]),
                                BackError::Failed(e) => fill(tr("Could not go back: {e}"), &[("e", &e)]),
                            },
                            false,
                        ));
                        page.start_check(hub);
                    }
                }
            });
        });
    }

    fn line_name(t: Target) -> &'static str {
        match t {
            Target::App(a) => a.name(),
            Target::Suite => "Plume Suite",
            Target::Font => tr("Shared font"),
            Target::Entry => tr("Entry in Settings › Apps"),
            Target::Shortcuts => tr("Start menu shortcuts"),
        }
    }

    /// What a line says, and whether it is bad news.
    fn line_text(t: Target, s: &LineState) -> (String, Tone) {
        let file = s.file().unwrap_or("");
        match (t, s) {
            (_, LineState::Ok) => (tr("OK").to_string(), Tone::Good),
            (_, LineState::Skipped) => (tr("Not checked in a test setup").to_string(), Tone::Quiet),
            (_, LineState::Unknown) => (tr("Cannot be checked without the kept installer").to_string(), Tone::Quiet),
            (_, LineState::Replaced(_)) => (fill(tr("Replaced by another build, not damaged: {file}"), &[("file", file)]), Tone::Quiet),
            (Target::Entry, LineState::Missing(_)) => (tr("Missing from this PC").to_string(), Tone::Bad),
            (Target::Entry, _) => (tr("Not up to date").to_string(), Tone::Bad),
            (Target::Shortcuts, _) => (fill(tr("A shortcut is missing: {file}"), &[("file", file)]), Tone::Bad),
            (_, LineState::Missing(_)) => (fill(tr("A file is missing: {file}"), &[("file", file)]), Tone::Bad),
            (_, LineState::Different(_)) => (fill(tr("A file is different: {file}"), &[("file", file)]), Tone::Bad),
        }
    }

    fn kept_text(k: &Kept) -> (String, Tone) {
        match k {
            Kept::Ok(v) => (fill(tr("Version {v}, intact"), &[("v", v)]), Tone::Good),
            Kept::Missing => (tr("Missing from this PC").to_string(), Tone::Bad),
            Kept::Damaged => (tr("Damaged: it cannot be used").to_string(), Tone::Bad),
            Kept::Old(v) => (fill(tr("Version {v}: too old to check the apps"), &[("v", v)]), Tone::Bad),
            Kept::OtherVersion(v) => (fill(tr("Version {v}, but Plume Suite is version {w}"), &[("v", v), ("w", plume_update::VERSION)]), Tone::Bad),
        }
    }

    /// The line `i` of the report can be repaired from here.
    fn repairable(&self, s: &LineState) -> bool {
        self.work.is_none() && self.report.as_ref().is_some_and(|r| r.kept.usable()) && !matches!(s, LineState::Ok | LineState::Skipped | LineState::Unknown)
    }

    fn status(&self) -> String {
        match (&self.work, &self.report) {
            (Some(Work::Repairing), _) => tr("Repairing…").into(),
            (Some(Work::Downloading), _) => match self.progress {
                Some(p) => fill(tr("Downloading the installer… {p} %"), &[("p", &p.to_string())]),
                None => tr("Downloading the installer…").into(),
            },
            (Some(Work::GoingBack), _) => tr("Going back…").into(),
            (None, _) if self.checking => tr("Checking…").into(),
            (None, None) => String::new(),
            (None, Some(r)) => match r.problems() {
                0 => tr("Everything is fine").into(),
                1 => tr("1 problem found").into(),
                n => fill(tr("{n} problems found"), &[("n", &n.to_string())]),
            },
        }
    }
}

/// A line of the list: its name, what it says, its tone, and its button (place, label).
type Row = (String, String, Tone, Option<(u16, &'static str)>);

#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Good,
    Bad,
    Quiet,
}

/// Starts this Plume Suite again once its window is closed (after going back: the older one).
fn restart(cx: &mut Cx) {
    let exe = apps::suite_exe();
    let _ = std::process::Command::new("cmd")
        .raw_arg(format!("/c ping -n 2 127.0.0.1 >nul & start \"\" \"{}\"", exe.display()))
        .current_dir(apps::install_dir())
        .creation_flags(0x0800_0000)
        .spawn();
    cx.after(|w| w.close());
}

impl Page for Repair {
    fn shown(&mut self, hub: &mut Hub, _cx: &mut Cx) {
        // by itself, quietly, when the page opens (never at Windows start-up: only this page starts it)
        if self.checked_at.is_none_or(|at| at.elapsed() > STALE) {
            self.start_check(hub);
        }
    }

    fn paint(&mut self, hub: &mut Hub, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let t = hub.theme.clone();
        let inner = w - 40.0;
        let tone = |k: Tone| match k {
            Tone::Good => t.green,
            Tone::Bad => t.red,
            Tone::Quiet => t.t3,
        };
        let busy = self.work.is_some();

        // ── Check and repair
        let explain = tr(
            "Plume compares the files of each app with the installer it keeps on this PC. Nothing changes until you click Repair, and your data is never touched.",
        );
        let eh = c.text_height(explain, inner, Font::Small);
        let status = self.status();
        let sub = match (&self.note, &self.report) {
            (Some((n, _)), _) => n.clone(),
            (None, Some(r)) if !self.checking => fill(tr("Checked in {s} s"), &[("s", &format!("{:.1}", r.took.as_secs_f32()))]),
            _ => String::new(),
        };
        let sub_h = if sub.is_empty() { 0.0 } else { c.text_height(&sub, inner, Font::Small) + 4.0 };
        // the buttons: Check again, and Repair everything when there is something to repair
        let report = self.report.clone();
        let can_all = !busy && report.as_ref().is_some_and(|r| r.kept.usable() && r.lines.iter().any(|l| l.1.problem()));
        let (check_l, all_l) = (tr("Check again"), tr("Repair everything"));
        let bw1 = c.text_width(check_l, Font::BodyBold) + 40.0;
        let bw2 = c.text_width(all_l, Font::BodyBold) + 40.0;
        let two_rows = can_all && bw1 + 10.0 + bw2 > inner;
        let buttons_h = if two_rows { 32.0 + 8.0 + 32.0 } else { 32.0 };
        // the lines: the kept installer, then each part
        let mut rows: Vec<Row> = Vec::new();
        if let Some(r) = &report {
            let (text, k) = Self::kept_text(&r.kept);
            let button = (!r.kept.usable() && !busy).then_some((DOWNLOAD, tr("Download it again")));
            rows.push((tr("Kept installer").to_string(), text, k, button));
            for (i, (target, s)) in r.lines.iter().enumerate() {
                let (text, k) = Self::line_text(*target, s);
                let button = self.repairable(s).then_some((LINE + i as u16, tr("Repair")));
                rows.push((Self::line_name(*target).to_string(), text, k, button));
            }
        }
        let row_h: Vec<f32> = rows
            .iter()
            .map(|(_, text, _, b)| {
                let bw = b.map_or(0.0, |(_, l)| c.text_width(l, Font::BodyBold) + 32.0 + 12.0);
                (20.0 + 2.0 + c.text_height(text, (inner - bw).max(80.0), Font::Small)).max(32.0) + 16.0
            })
            .collect();
        let lines_h: f32 = row_h.iter().sum::<f32>() + if rows.is_empty() { 0.0 } else { 8.0 };
        let h = 20.0 + 24.0 + 6.0 + eh + 16.0 + 24.0 + sub_h + 12.0 + buttons_h + 12.0 + lines_h + 12.0;
        let card = rect(x, y, w, h);
        hub.card(c, card);
        let (cx0, mut cy) = (x + 20.0, y + 20.0);
        c.text(tr("Check and repair"), rect(cx0, cy, inner, 24.0), Font::Large, t.t1, Align::Left);
        cy += 30.0;
        c.text_block(explain, rect(cx0, cy, inner, eh), Font::Small, t.t2);
        cy += eh + 16.0;
        let good = report.as_ref().is_some_and(|r| r.problems() == 0) && !busy && !self.checking;
        c.text(&status, rect(cx0, cy, inner, 24.0), Font::Title, if good { t.green } else { t.t1 }, Align::Left);
        cy += 24.0;
        if !sub.is_empty() {
            let ink = match &self.note {
                Some((_, true)) => t.green,
                Some((_, false)) => t.red,
                None => t.t3,
            };
            c.text_block(&sub, rect(cx0, cy + 4.0, inner, sub_h - 4.0), Font::Small, ink);
            cy += sub_h;
        }
        cy += 12.0;
        let can_check = !busy && !self.checking;
        hub.page_button(c, rect(cx0, cy, bw1, 32.0), check_l, false, can_check.then_some(CHECK));
        if can_all {
            let (ax, ay) = if two_rows { (cx0, cy + 40.0) } else { (cx0 + bw1 + 10.0, cy) };
            hub.page_button(c, rect(ax, ay, bw2, 32.0), all_l, true, Some(REPAIR_ALL));
        }
        cy += buttons_h + 12.0;
        if !rows.is_empty() {
            cy += 8.0;
        }
        for ((name, text, k, button), rh) in rows.iter().zip(&row_h) {
            c.hline(cx0, cy, inner, t.sep);
            let bw = button.map_or(0.0, |(_, l)| c.text_width(l, Font::BodyBold) + 32.0);
            let tw = (inner - if bw > 0.0 { bw + 12.0 } else { 0.0 }).max(80.0);
            c.text(name, rect(cx0, cy + 8.0, tw, 20.0), Font::BodyBold, t.t1, Align::Left);
            let th = c.text_height(text, tw, Font::Small);
            c.text_block(text, rect(cx0, cy + 30.0, tw, th), Font::Small, tone(*k));
            if let Some((n, label)) = button {
                hub.page_button(c, rect(cx0 + inner - bw, cy + (rh - 32.0) / 2.0, bw, 32.0), label, false, Some(*n));
            }
            cy += rh;
        }
        let mut total = h + 14.0;

        // ── Version before
        let y2 = y + total;
        let prev = self.report.as_ref().and_then(|r| r.previous.clone());
        let usable = self.previous().filter(|p| p.intact).cloned();
        let (line, line_tone, more) = match (&usable, &prev) {
            (Some(p), _) => (
                fill(tr("Version before: {v}"), &[("v", &p.version)]),
                Tone::Good,
                tr("If something stopped working after the last update, go back to it. The apps go back, your data stays."),
            ),
            (None, Some(p)) if !p.intact && plume_update::newer(plume_update::VERSION, &p.version) => {
                (fill(tr("The copy of version {v} changed since it was kept, so it will not be used."), &[("v", &p.version)]), Tone::Bad, "")
            }
            _ => (
                tr("No version before is kept on this PC.").to_string(),
                Tone::Quiet,
                tr("When Plume installs an update, it keeps the installer of the version before, so you can go back to it."),
            ),
        };
        let lh = c.text_height(&line, inner, Font::Body);
        let mh = if more.is_empty() { 0.0 } else { c.text_height(more, inner, Font::Small) + 6.0 };
        let back_label = usable.as_ref().map(|p| fill(tr("Go back to {v}"), &[("v", &p.version)]));
        let h2 = 20.0 + 24.0 + 10.0 + lh + mh + if back_label.is_some() { 16.0 + 32.0 } else { 0.0 } + 20.0;
        hub.card(c, rect(x, y2, w, h2));
        let mut cy = y2 + 20.0;
        c.text(tr("Version before"), rect(cx0, cy, inner, 24.0), Font::Large, t.t1, Align::Left);
        cy += 34.0;
        c.text_block(&line, rect(cx0, cy, inner, lh), Font::Body, if line_tone == Tone::Bad { t.red } else { t.t1 });
        cy += lh;
        if !more.is_empty() {
            c.text_block(more, rect(cx0, cy + 6.0, inner, mh - 6.0), Font::Small, t.t2);
            cy += mh;
        }
        if let Some(label) = back_label {
            let bw = c.text_width(&label, Font::BodyBold) + 40.0;
            hub.page_button(c, rect(cx0, cy + 16.0, bw, 32.0), &label, false, (!busy).then_some(GO_BACK));
        }
        total += h2 + 14.0;

        // ── Report a problem: a problem or a suggestion for the Plume Discord (the dialog shows all of it; it is sent only
        //    when the person presses Send)
        let y3 = y + total;
        let explain = tr(
            "Prepares a report about this PC and your Plume apps, or a suggestion, for the Plume team's Discord. You see all of it first; it is sent only when you press Send.",
        );
        let eh = c.text_height(explain, inner, Font::Small);
        let label = tr("Prepare a report");
        let bw = (c.text_width(label, Font::BodyBold) + 40.0).min(inner);
        let h3 = 20.0 + 24.0 + 6.0 + eh + 16.0 + 32.0 + 20.0;
        hub.card(c, rect(x, y3, w, h3));
        let mut cy = y3 + 20.0;
        c.text(tr("Report a problem"), rect(cx0, cy, inner, 24.0), Font::Large, t.t1, Align::Left);
        cy += 30.0;
        c.text_block(explain, rect(cx0, cy, inner, eh), Font::Small, t.t2);
        cy += eh + 16.0;
        hub.page_button(c, rect(cx0, cy, bw, 32.0), label, false, Some(REPORT));
        total += h3;
        total
    }

    fn act(&mut self, n: u16, hub: &mut Hub, cx: &mut Cx) {
        let lines: Vec<(Target, LineState)> = self.report.as_ref().map(|r| r.lines.clone()).unwrap_or_default();
        match n {
            CHECK => {
                self.note = None;
                self.start_check(hub);
            }
            REPAIR_ALL | RETRY_ALL => {
                let targets = lines.iter().filter(|l| l.1.problem()).map(|l| l.0).collect();
                self.repair(targets, RETRY_ALL, hub, cx);
            }
            DOWNLOAD => self.download(hub, cx),
            GO_BACK => {
                if let Some(p) = self.previous().filter(|p| p.intact) {
                    let (v, w) = (p.version.clone(), plume_update::VERSION);
                    let text = fill(
                        tr(
                            "Go back to version {v}?\n\nEvery Plume app goes back to version {v}, and Plume Suite restarts. Your data stays on this PC. What version {w} wrote is normally still read by version {v}, but this is not guaranteed.\n\nVersion {w} is then skipped, as with \"Skip this version\": it does not open by itself again, but the update button still offers it, and any newer version is offered as usual.",
                        ),
                        &[("v", &v), ("w", w)],
                    );
                    hub.ask(text, &fill(tr("Go back to {v}"), &[("v", &v)]), true, GO_BACK_SURE);
                }
            }
            GO_BACK_SURE => self.go_back(hub, cx),
            REPORT => hub.open_report(cx),
            n if (LINE..RETRY).contains(&n) || n >= RETRY => {
                let i = (if n >= RETRY { n - RETRY } else { n - LINE }) as usize;
                if let Some((target, s)) = lines.get(i)
                    && self.repairable(s)
                {
                    self.repair(vec![*target], RETRY + i as u16, hub, cx);
                }
            }
            _ => {}
        }
        cx.repaint();
    }

    fn state(&self) -> Value {
        json!({
            "checking": self.checking,
            "work": self.work.as_ref().map(|w| format!("{w:?}")),
            "note": self.note.as_ref().map(|(n, ok)| json!({ "text": n, "ok": ok })),
            "status": self.status(),
            "report": self.report.as_ref().map(|r| r.json()),
            "can_go_back": self.previous().is_some_and(|p| p.intact),
            "places": {
                "check": CHECK, "repair_all": REPAIR_ALL, "download": DOWNLOAD, "go_back": GO_BACK, "go_back_sure": GO_BACK_SURE, "line": LINE, "report": REPORT,
            },
        })
    }

    fn as_any(&mut self) -> &mut dyn Any {
        self
    }
}
