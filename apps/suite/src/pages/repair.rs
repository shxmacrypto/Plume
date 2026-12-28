//! Repair: checks each app's files against the installer Plume keeps, repairs them with it, and goes back to the
//! version before. The work itself (no drawing) is in `repair_core.rs`, with what is compared and why.

use super::{
    Page, later,
    repair_core::{self as core, BackError, Kept, LineState, RepairError, Report, Target},
    rows::{self, GROUP},
    tr,
};
use crate::{
    apps,
    frame::ic,
    i18n::fill,
    ui::{Hub, Id},
};
use plume_ui::{Align, Btn, Canvas, Color, Cx, Font, icons, parts, rect};
use serde_json::{Value, json};
use std::{
    any::Any,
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
/// Gone back, except for the apps just named: Plume Suite restarts once it was read.
const BACK_READ: u16 = 8;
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
                    Ok(()) => (fill(tr("The installer of version {v} was downloaded and checked."), &[("v", plume_update::SUITE_VERSION)]), true),
                    Err(e) => (fill(tr("Could not download the installer: {e}"), &[("e", &e)]), false),
                });
                page.start_check(hub);
            });
        });
    }

    /// The version before that can be gone back to (kept, unchanged, older than this one).
    fn previous(&self) -> Option<&core::Previous> {
        self.report.as_ref()?.previous.as_ref().filter(|p| plume_update::newer(plume_update::SUITE_VERSION, &p.version))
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
                    Ok((v, left)) => {
                        let mut said = fill(tr("Back to version {v}."), &[("v", &v)]);
                        if !left.is_empty() {
                            said.push_str("\n\n");
                            said.push_str(&fill(tr("Not updated: {apps}."), &[("apps", &left)]));
                            said.push(' ');
                            said.push_str(tr("They keep the version they had, and still work."));
                        }
                        page.note = Some((said.replace("\n\n", " "), left.is_empty()));
                        hub.refresh();
                        // the older Plume Suite takes the place of this one (no what's new screen: nothing is new)
                        if apps::running_installed() && !left.is_empty() {
                            // (the answer goes to the page that shows)
                            hub.show_tab(crate::ui::Tab::Settings, 3, cx);
                            hub.ask(said, hub.s.continue_, false, BACK_READ);
                        } else if apps::running_installed() {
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
            (_, LineState::Older(_)) => (tr("Update available: see the Apps tab").to_string(), Tone::Quiet),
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
            Kept::OtherVersion(v) => (fill(tr("Version {v}, but Plume Suite is version {w}"), &[("v", v), ("w", plume_update::SUITE_VERSION)]), Tone::Bad),
        }
    }

    /// The line `i` of the report can be repaired from here.
    fn repairable(&self, s: &LineState) -> bool {
        self.work.is_none()
            && self.report.as_ref().is_some_and(|r| r.kept.usable())
            && !matches!(s, LineState::Ok | LineState::Older(_) | LineState::Skipped | LineState::Unknown)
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
struct Line {
    name: String,
    text: String,
    tone: Tone,
    button: Option<(u16, &'static str)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Tone {
    Good,
    Bad,
    Quiet,
}

/// Starts this Plume Suite again once its window is closed (after going back: the older one).
fn restart(cx: &mut Cx) {
    apps::relaunch_after_close(&[]);
    cx.after(|w| w.close());
}

impl Page for Repair {
    fn shown(&mut self, hub: &mut Hub, _cx: &mut Cx) {
        // by itself, quietly, when the page opens (never at Windows start-up: only this page starts it)
        if self.checked_at.is_none_or(|at| at.elapsed() > STALE) {
            self.start_check(hub);
        }
    }

    fn intro(&self) -> &'static str {
        tr(
            "Plume compares the files of each app with the installer it keeps on this PC. Nothing changes until you click Repair, and your data is never touched.",
        )
    }

    fn paint(&mut self, hub: &mut Hub, c: &mut Canvas, x: f32, y: f32, w: f32) -> f32 {
        let t = hub.theme.clone();
        let y0 = y;
        let bg = if t.dark { Color::hex(0x242426) } else { Color::hex(0xffffff) };
        let ink = |k: Tone| match k {
            Tone::Good => parts::readable(t.green, bg),
            Tone::Bad => parts::readable(t.red, bg),
            Tone::Quiet => t.t3,
        };
        let busy = self.work.is_some();
        let report = self.report.clone();

        // how it is, in one line, and what to do about it
        let sub = match (&self.note, &report) {
            (Some((n, _)), _) => n.clone(),
            (None, Some(r)) if !self.checking => {
                let s = plume_ui::lang::decimal(plume_ui::lang::current(), &format!("{:.1}", r.took.as_secs_f32()));
                fill(tr("Checked in {s} s"), &[("s", &s)])
            }
            _ => String::new(),
        };
        let sub_ink = match &self.note {
            Some((_, true)) => ink(Tone::Good),
            Some((_, false)) => ink(Tone::Bad),
            None => t.t3,
        };
        let status = self.status();
        let can_all = !busy && report.as_ref().is_some_and(|r| r.kept.usable() && r.lines.iter().any(|l| l.1.problem()));
        let (check, all) = (Btn::new(tr("Check again")).icon(&icons::RELOAD), Btn::new(tr("Repair everything")).primary());
        let (w1, w2) = (c.btn_w(&check), c.btn_w(&all));
        let buttons = w1 + if can_all { w2 + 8.0 } else { 0.0 };
        let (tx, room) = (x + 18.0 + 28.0 + 14.0, w - 2.0 * 18.0 - 28.0 - 14.0);
        let under = room - buttons - 16.0 < 190.0;
        let words = if under { room } else { room - buttons - 16.0 };
        let sh = if sub.is_empty() { 0.0 } else { c.text_height(&sub, words, Font::Small) + 2.0 };
        let top_h = (16.0 + 24.0 + sh + 16.0).max(68.0);
        let h = top_h + if under { 44.0 } else { 0.0 };
        c.card(rect(x, y, w, h));
        let good = report.as_ref().is_some_and(|r| r.problems() == 0) && !busy && !self.checking;
        let (sign, col) = match (busy || self.checking || report.is_none(), good) {
            (true, _) => (&icons::SEARCH, t.t2),
            (_, true) => (&ic::DONE, ink(Tone::Good)),
            _ => (&ic::WARN, ink(Tone::Bad)),
        };
        c.icon(sign, rect(x + 18.0, y + (top_h - 28.0) / 2.0, 28.0, 28.0), col);
        let ty = y + (top_h - 24.0 - sh) / 2.0;
        c.text(&status, rect(tx, ty, words, 24.0), Font::Title, t.t1, Align::Left);
        if sh > 0.0 {
            c.text_block(&sub, rect(tx, ty + 26.0, words, sh), Font::Small, sub_ink);
        }
        let (mut bx, by) = if under { (tx, y + top_h - 8.0) } else { (x + w - 18.0 - buttons, y + (h - 32.0) / 2.0) };
        let can_check = !busy && !self.checking;
        hub.btn(c, rect(bx, by, w1, 32.0), &check, can_check.then_some(Id::Page(CHECK)));
        bx += w1 + 8.0;
        if can_all {
            hub.btn(c, rect(bx, by, w2, 32.0), &all, Some(Id::Page(REPAIR_ALL)));
        }
        let mut y = y + h + GROUP;

        // the kept installer, each part that has something to say, then the others together, by what they have in common
        if let Some(r) = &report {
            let (text, k) = Self::kept_text(&r.kept);
            let button = (!r.kept.usable() && !busy).then_some((DOWNLOAD, tr("Download it again")));
            let mut lines = vec![Line { name: tr("Kept installer").to_string(), text, tone: k, button }];
            let mut same: Vec<(String, Tone, Vec<&str>)> = Vec::new();
            for (i, (target, s)) in r.lines.iter().enumerate() {
                let (text, k) = Self::line_text(*target, s);
                let name = Self::line_name(*target);
                if matches!(s, LineState::Ok | LineState::Skipped | LineState::Unknown) {
                    match same.iter_mut().find(|g| g.0 == text) {
                        Some(g) => g.2.push(name),
                        None => same.push((text, k, vec![name])),
                    }
                } else {
                    let button = self.repairable(s).then_some((LINE + i as u16, tr("Repair")));
                    lines.push(Line { name: name.to_string(), text, tone: k, button });
                }
            }
            for (text, _, names) in same {
                lines.push(Line { name: text, text: names.join(", "), tone: Tone::Quiet, button: None });
            }
            let widths: Vec<f32> = lines.iter().map(|l| l.button.map_or(0.0, |b| c.btn_w(&Btn::new(b.1)))).collect();
            let list: Vec<rows::Row> = lines
                .iter()
                .zip(&widths)
                .map(|(l, bw)| rows::Row { label: &l.name, sub: &l.text, ink: Some(ink(l.tone)), keep: *bw, ..Default::default() })
                .collect();
            let (at, bottom) = rows::card(hub, c, x, y, w, &list);
            for ((l, bw), (r, _)) in lines.iter().zip(&widths).zip(at) {
                if let Some((n, label)) = l.button {
                    hub.btn(c, r.centered(*bw, 32.0), &Btn::new(label), Some(Id::Page(n)));
                }
            }
            y = bottom + GROUP;
        }

        // the version before, and what goes to the Plume team (the dialog shows all of it; it is sent only when the
        // person presses Send)
        let prev = report.as_ref().and_then(|r| r.previous.clone());
        let usable = self.previous().filter(|p| p.intact).cloned();
        let (line, line_tone, more) = match (&usable, &prev) {
            (Some(p), _) => (
                fill(tr("Version before: {v}"), &[("v", &p.version)]),
                Tone::Quiet,
                tr("If something stopped working after the last update, go back to it. The apps go back, your data stays.").to_string(),
            ),
            (None, Some(p)) if !p.intact && plume_update::newer(plume_update::SUITE_VERSION, &p.version) => (
                tr("Version before").to_string(),
                Tone::Bad,
                fill(tr("The copy of version {v} changed since it was kept, so it will not be used."), &[("v", &p.version)]),
            ),
            _ => (
                tr("No version before is kept on this PC.").to_string(),
                Tone::Quiet,
                tr("When Plume installs an update, it keeps the installer of the version before, so you can go back to it.").to_string(),
            ),
        };
        let back = usable.as_ref().map(|p| fill(tr("Go back to {v}"), &[("v", &p.version)])).unwrap_or_default();
        let back_w = if back.is_empty() { 0.0 } else { c.btn_w(&Btn::new(&back)) };
        let report_b = Btn::new(tr("Prepare a report"));
        let report_w = c.btn_w(&report_b);
        let explain = tr(
            "Prepares a report about this PC and your Plume apps, or a suggestion, for the Plume team's Discord. You see all of it first; it is sent only when you press Send.",
        );
        let list = [
            rows::Row { label: &line, sub: &more, ink: Some(ink(line_tone)), keep: back_w, ..Default::default() },
            rows::Row { label: tr("Report a problem"), sub: explain, keep: report_w, ..Default::default() },
        ];
        let (at, bottom) = rows::card(hub, c, x, y, w, &list);
        if !back.is_empty() {
            hub.btn(c, at[0].0.centered(back_w, 32.0), &Btn::new(&back), (!busy).then_some(Id::Page(GO_BACK)));
        }
        hub.btn(c, at[1].0.centered(report_w, 32.0), &report_b, Some(Id::Page(REPORT)));
        bottom - y0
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
                    let (v, w) = (p.version.clone(), plume_update::SUITE_VERSION);
                    let text = fill(
                        tr(
                            "Go back to version {v}?\n\nEvery Plume app goes back to the version it had in Plume Suite {v}, and Plume Suite restarts. Your data stays on this PC. What version {w} wrote is normally still read by version {v}, but this is not guaranteed.\n\nVersion {w} is then skipped, as with \"Skip this version\": it does not open by itself again, but the update button still offers it, and any newer version is offered as usual.",
                        ),
                        &[("v", &v), ("w", w)],
                    );
                    hub.ask(text, &fill(tr("Go back to {v}"), &[("v", &v)]), true, GO_BACK_SURE);
                }
            }
            GO_BACK_SURE => self.go_back(hub, cx),
            BACK_READ => restart(cx),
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
