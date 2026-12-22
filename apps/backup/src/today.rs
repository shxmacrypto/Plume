//! Plume Backup's line on the Today page of Plume Suite (`plume_ui::today`): the backup running (its plan, its
//! progress), then the last backup (when, ok or failed) with the next one planned. Written each time plans.json is
//! saved (a plan changed, a run ended) and when a run starts; the progress only by whole percents, and the file
//! itself at most every few seconds for the progress alone. Plume Boost's own plan is left out (not the person's
//! backups).

use crate::{
    engine::{Plan, Schedule},
    settings::{PlanState, Store},
};
use plume_ui::today::{self, Kind, Line};
use std::sync::Mutex;

/// Plume Boost's plan (see `apps/boost/src/backup_link.rs`).
const BOOST_PLAN: &str = "Plume Boost settings";

/// The plan running and its percent (None: nothing runs).
static RUNNING: Mutex<Option<(String, u32)>> = Mutex::new(None);

/// A run starts (its plan's name) or ends (None).
pub fn running(store: &Store, plan: Option<&str>) {
    *RUNNING.lock().unwrap_or_else(|e| e.into_inner()) = plan.map(|p| (p.to_string(), 0));
    if plan.is_some() {
        publish(store);
    }
}

/// The run went on: written again when the whole percent changed (and the kit spaces the writes).
pub fn progress(store: &Store, percent: u32) {
    {
        let mut r = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
        match r.as_mut() {
            Some((_, p)) if *p != percent => *p = percent,
            _ => return,
        }
    }
    publish(store);
}

/// From plans.json as it is now.
pub fn publish(store: &Store) {
    let run = RUNNING.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let now = today::now();
    today::publish(&crate::sys::data_dir(), &lines(store, run, now));
}

fn lines(store: &Store, run: Option<(String, u32)>, now: i64) -> Vec<Line> {
    let mut out = Vec::new();
    if let Some((name, p)) = run.filter(|(n, _)| n != BOOST_PLAN) {
        out.push(Line::new(Kind::BackupRunning).title(&name).progress(p as f64 / 100.0));
    }
    let mine = || store.plans.iter().filter(|p| p.name != BOOST_PLAN);
    let next = mine().filter_map(|p| next_run(p, &store.state(p.id), now)).min();
    let last = mine().filter_map(|p| store.state(p.id).last.map(|l| (l, p.name.clone()))).max_by_key(|(l, _)| l.time);
    // (never ran yet: nothing to say)
    if let Some((l, name)) = last {
        let mut line = Line::new(Kind::BackupDone).title(&name).at(l.time as i64).ok(l.ok);
        if let Some(n) = next {
            line = line.next(n);
        }
        out.push(line);
    }
    out
}

/// When a plan will run next by its schedule (None: only when asked, when the drive is plugged in, paused, or due now).
pub(crate) fn next_run(plan: &Plan, st: &PlanState, now: i64) -> Option<i64> {
    if plan.paused || plan.sources.is_empty() {
        return None;
    }
    let now_u = now.max(0) as u64;
    let next = match plan.schedule {
        Schedule::Manual | Schedule::Plug => return None,
        Schedule::Hourly if st.last_ok > 0 => st.last_ok + 3600,
        Schedule::Hourly => return None,
        Schedule::Daily => {
            let start = crate::sys::day_start(now_u) + plan.hour as u64 * 3600;
            let boundary = if now_u >= start { start } else { start.saturating_sub(86_400) };
            if st.last_ok < boundary {
                return None;
            }
            boundary + 86_400
        }
    };
    Some(next as i64).filter(|n| *n > now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::Last;
    use std::path::PathBuf;

    #[test]
    fn last_backup_and_next() {
        let now = 1_796_475_600i64;
        let mut s = Store::default();
        let plan = |id, name: &str, schedule| Plan { id, name: name.into(), sources: vec![PathBuf::from(r"C:\x")], schedule, ..Default::default() };
        s.plans.push(plan(1, "Documents", Schedule::Hourly));
        s.plans.push(plan(2, BOOST_PLAN, Schedule::Manual));
        let done = |t: i64, ok| PlanState {
            last_ok: if ok { t as u64 } else { 0 },
            last_try: t as u64,
            last: Some(Last { time: t as u64, ok, ..Default::default() }),
        };
        s.states.insert(1, done(now - 600, true));
        s.states.insert(2, done(now - 60, false));
        let l = lines(&s, None, now);
        assert_eq!(l.len(), 1);
        // Plume Boost's newer run is not the person's backup
        assert_eq!(
            (l[0].kind, l[0].title.as_str(), l[0].at, l[0].ok, l[0].next),
            (Kind::BackupDone, "Documents", Some(now - 600), Some(true), Some(now + 3000))
        );
        let l = lines(&s, Some(("Documents".into(), 40)), now);
        assert_eq!((l[0].kind, l[0].progress), (Kind::BackupRunning, Some(0.4)));
        assert_eq!(l[1].kind, Kind::BackupDone);
        assert!(lines(&Store::default(), None, now).is_empty());
    }
}
