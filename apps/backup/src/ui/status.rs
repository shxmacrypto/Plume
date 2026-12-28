//! How a plan is doing, in one word, one sentence and four facts: what the plans' page shows at a glance. No drawing
//! here, so that every case can be tested.

use super::paint::{mode_text, schedule_text};
use crate::{
    engine::{Fail, Held, Mode, Plan, Schedule, Snapshot},
    i18n::{self, fill, tr},
    settings::{PlanState, fail_from, past},
    today,
};

/// A plan that has a schedule and no backup for this many days needs a look.
const OLD_DAYS: u64 = 7;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    Queued,
    Paused,
    /// Made, never run yet.
    Never,
    Fresh,
    /// The last run left files out.
    Skipped(u64),
    /// The person stopped it: it carries on at the next run.
    Stopped,
    Failed(Fail),
    /// The destination is not there, and the schedule needs it.
    Away,
    /// No backup for days although the plan has a schedule.
    Old(u64),
}

impl State {
    /// `here`: the destination was there at the last look (None: not looked yet).
    pub fn of(plan: &Plan, st: &PlanState, here: Option<bool>, running: bool, queued: bool, now: u64) -> State {
        if running {
            return State::Running;
        }
        if queued {
            return State::Queued;
        }
        if plan.paused {
            return State::Paused;
        }
        let waits = here == Some(false) && matches!(plan.schedule, Schedule::Hourly | Schedule::Daily);
        match &st.last {
            Some(l) if !l.ok => match fail_from(&l.fail) {
                Fail::Stopped => return State::Stopped,
                // (the drive is said to be away while it is; back, the next run comes by itself)
                Fail::DestMissing if here != Some(true) => return State::Away,
                Fail::DestMissing => {}
                f => return State::Failed(f),
            },
            _ if waits => return State::Away,
            None => return State::Never,
            Some(l) if !l.report.errors.is_empty() => return State::Skipped(l.report.errors.len() as u64),
            Some(_) => {}
        }
        // (made while the clock was ahead: a schedule does it again at the first moment)
        let last_ok = if plan.schedule == Schedule::Manual { st.last_ok } else { past(st.last_ok, now) };
        if last_ok == 0 {
            return State::Never;
        }
        let days = now.saturating_sub(last_ok) / 86_400;
        if plan.schedule != Schedule::Manual && days >= OLD_DAYS { State::Old(days) } else { State::Fresh }
    }

    /// Something is wrong, and it has a remedy.
    pub fn troubled(&self) -> bool {
        matches!(self, State::Skipped(_) | State::Failed(_) | State::Away | State::Old(_))
    }

    pub fn label(&self) -> String {
        match self {
            State::Running => tr("Backing up").into(),
            State::Queued => tr("Waiting for its turn").into(),
            State::Paused => tr("Paused").into(),
            State::Never => tr("Never backed up").into(),
            State::Fresh => tr("Up to date").into(),
            State::Skipped(_) => tr("Files left out").into(),
            State::Stopped => tr("Stopped").into(),
            State::Failed(_) => tr("Backup failed").into(),
            State::Away => tr("Destination missing").into(),
            State::Old(d) => fill(tr("{} days old"), &[&d.to_string()]),
        }
    }

    /// The problem, and what to do about it.
    pub fn words(&self) -> Option<String> {
        let with = |f: &Fail, remedy: &'static str| Some(format!("{} {}", super::App::fail_text(f), tr(remedy)));
        match self {
            State::Skipped(1) => Some(tr("One file could not be backed up. Close the program that uses it, then back up again.").into()),
            State::Skipped(n) => Some(fill(tr("{} files could not be backed up. Close the programs that use them, then back up again."), &[&i18n::count(*n)])),
            State::Failed(f @ Fail::DestFull) => with(f, "Free some space there, or keep fewer versions."),
            State::Failed(f @ Fail::SourceMissing(_)) => with(f, "Put it back, or take it out of the plan."),
            State::Failed(f) => Some(super::App::fail_text(f)),
            State::Away => Some(super::App::fail_text(&Fail::DestMissing)),
            State::Old(_) => Some(tr("The schedule found no moment to run. Back up now, or choose another moment for this plan.").into()),
            _ => None,
        }
    }
}

/// One of the four facts under a plan.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fact {
    pub label: &'static str,
    pub value: String,
    pub sub: String,
    /// Worth a look (almost no space left).
    pub low: bool,
    /// More, shown when the pointer stays.
    pub tip: String,
}

/// What a plan's folder holds and the space around it.
#[derive(Clone, Debug, Default)]
pub struct Info {
    pub held: Held,
    /// The last ones, newest first (one more than what is shown: the oldest of all has nothing before it).
    pub recent: Vec<Snapshot>,
    /// Free and total bytes there.
    pub space: Option<(u64, u64)>,
}

pub struct Facts;

impl Facts {
    /// Last backup, next backup, size, free space.
    pub fn of(plan: &Plan, st: &PlanState, here: Option<bool>, info: Option<&Info>, now: u64) -> [Fact; 4] {
        let none = || "–".to_string();
        let mut last = Fact { label: tr("Last backup"), value: none(), ..Default::default() };
        if st.last_ok > 0 {
            last.value = i18n::when(st.last_ok, now);
        }
        if let Some(l) = st.last.as_ref().filter(|l| l.ok) {
            last.sub = if l.report.copied == 0 && l.report.removed == 0 {
                tr("Nothing had changed").into()
            } else {
                let mut s = fill(tr("{} copied"), &[&i18n::count(l.report.copied)]);
                if l.report.removed > 0 {
                    s.push_str("  ·  ");
                    s.push_str(&fill(tr("{} removed"), &[&i18n::count(l.report.removed)]));
                }
                s
            };
        }
        let next = Fact { label: tr("Next backup"), value: next_text(plan, st, here, now), sub: schedule_text(plan), ..Default::default() };
        let held = info.map(|i| i.held).unwrap_or_default();
        let mut size = Fact { label: tr("Size"), value: none(), ..Default::default() };
        if held.files > 0 {
            size.value = i18n::size(held.bytes);
            size.sub = i18n::files(held.files);
            if plan.mode == Mode::Versions && held.versions > 1 {
                size.sub = format!("{}  ·  {}", size.sub, fill(tr("{} versions"), &[&i18n::count(held.versions)]));
            }
        }
        // (what is kept: the plan's own rule, and what the last run had to remove)
        size.tip = mode_text(plan);
        if let Some(n) = st.last.as_ref().map(|l| l.report.room).filter(|n| *n > 0) {
            size.tip = format!("{}. {}", size.tip, super::room_text(n));
        }
        let mut free = Fact { label: tr("Free space"), value: none(), ..Default::default() };
        if let Some((f, total)) = info.and_then(|i| i.space) {
            free.value = i18n::size(f);
            free.sub = fill(tr("of {}"), &[&i18n::size(total)]);
            // (the next backup may not fit)
            free.low = f < 2 << 30 || f < held.bytes;
        }
        [last, next, size, free]
    }
}

/// When a plan runs next, in words.
pub fn next_text(plan: &Plan, st: &PlanState, here: Option<bool>, now: u64) -> String {
    if plan.paused {
        return tr("Paused").into();
    }
    match plan.schedule {
        Schedule::Manual => tr("When you ask").into(),
        Schedule::Plug => tr("With the drive").into(),
        _ if here == Some(false) => tr("With the destination").into(),
        _ => match today::next_run(plan, st, now as i64) {
            Some(t) => moment(t as u64, now),
            None => tr("In a moment").into(),
        },
    }
}

/// "Today 18:00", "Tomorrow 12:00".
fn moment(t: u64, now: u64) -> String {
    if t >= crate::sys::clock_at(now, 1, 0) && t < crate::sys::clock_at(now, 2, 0) {
        let l = crate::sys::local(t);
        return fill(tr("Tomorrow {}"), &[&format!("{:02}:{:02}", l.hour, l.minute)]);
    }
    i18n::when(t, now)
}

/// Seconds a run still needs, from what it copied in `secs`. None while it is too early to say.
pub fn seconds_left(done: u64, total: u64, secs: f64) -> Option<u64> {
    if secs < 3.0 || total == 0 || done == 0 || done >= total || (done as f64) < total as f64 * 0.02 {
        return None;
    }
    Some((secs * (total - done) as f64 / done as f64).ceil() as u64)
}

pub fn left_text(secs: u64) -> String {
    match secs.div_ceil(60) {
        0 | 1 => tr("Less than a minute left").into(),
        m if m < 90 => fill(tr("About {} min left"), &[&m.to_string()]),
        m => fill(tr("About {} h left"), &[&((m as f64 / 60.0).round() as u64).to_string()]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{engine::Report, settings::Last, sys};
    use std::path::PathBuf;

    fn ran(time: u64, ok: bool, fail: &str, errors: usize) -> PlanState {
        let report = Report { copied: 12, files: 40, errors: vec![("a".into(), "b".into()); errors], ..Default::default() };
        PlanState { last_ok: if ok { time } else { 0 }, last_try: time, last: Some(Last { time, ok, report, fail: fail.into() }) }
    }

    #[test]
    fn one_state_for_each_case() {
        let now = 1_800_000_000;
        let mut p = Plan { schedule: Schedule::Daily, ..Default::default() };
        let of = |p: &Plan, st: &PlanState, here| State::of(p, st, here, false, false, now);
        let new = PlanState::default();
        assert_eq!(of(&p, &new, Some(true)), State::Never);
        assert_eq!(of(&p, &new, Some(false)), State::Away);
        let good = ran(now - 3600, true, "", 0);
        assert_eq!(of(&p, &good, Some(true)), State::Fresh);
        assert_eq!(of(&p, &good, None), State::Fresh, "not looked yet: nothing is said");
        assert_eq!(of(&p, &good, Some(false)), State::Away);
        assert_eq!(of(&p, &ran(now - 3600, true, "", 3), Some(true)), State::Skipped(3));
        assert_eq!(of(&p, &ran(now - 9 * 86_400, true, "", 0), Some(true)), State::Old(9));
        assert_eq!(of(&p, &ran(now, false, "dest_full", 0), Some(true)), State::Failed(Fail::DestFull));
        assert_eq!(of(&p, &ran(now, false, "stopped", 0), Some(true)), State::Stopped);
        // the drive came back after a failure: the last good backup counts again
        let mut back = ran(now, false, "dest_missing", 0);
        assert_eq!(of(&p, &back, Some(false)), State::Away);
        back.last_ok = now - 3600;
        assert_eq!(of(&p, &back, Some(true)), State::Fresh);
        // a drive that is only plugged in for its backup may be away without a warning
        p.schedule = Schedule::Plug;
        assert_eq!(of(&p, &good, Some(false)), State::Fresh);
        p.schedule = Schedule::Manual;
        assert_eq!(of(&p, &ran(now - 90 * 86_400, true, "", 0), Some(true)), State::Fresh);
        p.paused = true;
        assert_eq!(of(&p, &ran(now, false, "dest_full", 0), Some(true)), State::Paused);
        assert_eq!(State::of(&p, &good, None, true, false, now), State::Running);
        assert_eq!(State::of(&p, &good, None, false, true, now), State::Queued);
    }

    #[test]
    fn every_trouble_has_its_words() {
        i18n::set("en");
        for s in [
            State::Skipped(1),
            State::Skipped(4),
            State::Failed(Fail::SourceMissing(PathBuf::from(r"C:\x"))),
            State::Failed(Fail::DestFull),
            State::Away,
            State::Old(9),
        ] {
            assert!(s.troubled() && s.words().is_some_and(|w| w.ends_with('.') && !w.contains("{}")), "{s:?}");
        }
        for s in [State::Running, State::Queued, State::Paused, State::Never, State::Fresh, State::Stopped] {
            assert!(!s.troubled() && s.words().is_none(), "{s:?}");
        }
        assert_eq!(State::Failed(Fail::DestFull).words().unwrap(), "The destination is full. Free some space there, or keep fewer versions.");
    }

    #[test]
    fn the_four_facts() {
        i18n::set("en");
        let now = sys::clock_at(1_800_000_000, 0, 15);
        let p = Plan { schedule: Schedule::Daily, hour: 12, sources: vec![PathBuf::from(r"C:\x")], ..Default::default() };
        let info = Info { held: Held { versions: 5, files: 40, bytes: 3 << 30 }, space: Some((1 << 30, 100 << 30)), ..Default::default() };
        let f = Facts::of(&p, &ran(now - 3600, true, "", 0), Some(true), Some(&info), now);
        assert_eq!((f[0].value.as_str(), f[0].sub.as_str()), ("Today 14:00", "12 copied"));
        assert_eq!((f[1].value.as_str(), f[1].sub.as_str()), ("Tomorrow 12:00", "Every day from 12:00"));
        assert_eq!((f[2].value.as_str(), f[2].sub.as_str()), ("3.0 GB", "40 files  ·  5 versions"));
        assert_eq!(f[2].tip, "Versions: 30 kept");
        assert_eq!((f[3].value.as_str(), f[3].sub.as_str(), f[3].low), ("1.0 GB", "of 100 GB", true));
        // nothing known yet: dashes, never a wrong number
        let f = Facts::of(&p, &PlanState::default(), None, None, now);
        assert_eq!((f[0].value.as_str(), f[1].value.as_str(), f[2].value.as_str()), ("–", "In a moment", "–"));
        assert_eq!(next_text(&p, &PlanState::default(), Some(false), now), "With the destination");
    }

    #[test]
    fn time_left() {
        i18n::set("en");
        assert_eq!(seconds_left(50, 100, 10.0), Some(10));
        assert_eq!(seconds_left(1, 100, 10.0), None, "too early to say");
        assert_eq!(seconds_left(50, 100, 1.0), None);
        assert_eq!(seconds_left(100, 100, 10.0), None);
        assert_eq!(
            (left_text(20), left_text(130), left_text(3 * 3600)),
            ("Less than a minute left".into(), "About 3 min left".into(), "About 3 h left".into())
        );
    }
}
