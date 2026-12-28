//! Reminders: which ones fall due between two checks. The window checks every half minute (and at start, for the
//! last quarter of an hour it may have missed); how they are shown is the window's business.

use crate::{
    date::DAY,
    model::{Occ, Store, data_dir},
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, ops::RangeInclusive};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Due {
    pub cal: usize,
    pub ev: usize,
    pub uid: String,
    pub title: String,
    pub location: String,
    /// The occurrence (PC's instants).
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    /// Seconds before the start.
    pub before: i64,
    /// When it is due.
    pub at: i64,
    pub color: String,
    /// For an occurrence of a series: its original start there (`Occ::rid`).
    pub rid: Option<i64>,
}

impl Due {
    /// Same reminder (to drop duplicates).
    pub fn key(&self) -> (String, i64, i64) {
        (self.uid.clone(), self.start, self.before)
    }
}

fn of(store: &Store, o: &Occ, before: i64) -> Due {
    let e = store.event(o);
    Due {
        cal: o.cal,
        ev: o.ev,
        uid: e.uid.clone(),
        title: e.title.clone(),
        location: e.location.clone(),
        start: o.start,
        end: o.end,
        all_day: o.all_day,
        before,
        at: o.start - before,
        color: store.color(o),
        rid: o.rid,
    }
}

/// The reminders found by one look around the moment: up to 30 days before or after the start.
const NEAR: RangeInclusive<i64> = -30 * DAY..=30 * DAY;
/// Those further away (a file can hold them) are looked for one by one: up to ten years, and so many different ones.
const FAR: RangeInclusive<i64> = -3660 * DAY..=3660 * DAY;
const FAR_MAX: usize = 64;

/// Reminders due in (from, to], in order.
pub fn due(store: &Store, from: i64, to: i64) -> Vec<Due> {
    if to <= from {
        return Vec::new();
    }
    let (mut lo, mut hi) = (0i64, 0i64);
    let mut far: BTreeSet<i64> = BTreeSet::new();
    for (_, evs) in store.cals.iter().zip(&store.events).filter(|(c, _)| c.visible) {
        for &a in evs.iter().flat_map(|e| &e.alarms) {
            if NEAR.contains(&a) {
                lo = lo.min(a);
                hi = hi.max(a);
            } else if FAR.contains(&a) {
                far.insert(a);
            }
        }
    }
    let mut out: Vec<Due> = Vec::new();
    // (one budget for all the looks: a file of long or odd rules costs no more than one view)
    let mut budget = 1_000_000;
    // an occurrence starting at s rings at s - a: s in (from + a, to + a]
    for o in store.occurrences_within(from + lo, to + hi + 1, &mut budget, |e| e.alarms.iter().any(|a| NEAR.contains(a))) {
        for &a in store.event(&o).alarms.iter().filter(|a| NEAR.contains(a)) {
            let at = o.start - a;
            if at > from && at <= to {
                out.push(of(store, &o, a));
            }
        }
    }
    let mut far: Vec<i64> = far.into_iter().collect();
    far.sort_by_key(|a| a.abs());
    for a in far.into_iter().take(FAR_MAX) {
        for o in store.occurrences_within(from + a, to + a + 1, &mut budget, |e| e.alarms.contains(&a)) {
            let at = o.start - a;
            if at > from && at <= to {
                out.push(of(store, &o, a));
            }
        }
    }
    out.sort_by_key(|d| d.at);
    out.dedup_by_key(|d| d.key());
    out
}

/// A reminder put off, once its time has come, as its event is now: its name and place may have changed. None: nothing to
/// say any more, the event is gone, or was moved to a time it will ring for by itself.
pub fn again(store: &Store, d: Due) -> Option<Due> {
    // (a calendar that could not be read: its events are not known)
    if !store.held.is_empty() {
        return Some(d);
    }
    // (a whole day starts at midnight on the PC's clock, which may be in another country since)
    let slack = if d.all_day { DAY / 2 } else { 0 };
    // (its own events alone: the long rules of others must not use up the budget, it would look deleted)
    let mut there = store.occurrences_within(d.start - slack, d.start + slack + 1, &mut 1_000_000, |e| e.uid == d.uid || e.title == d.title);
    there.retain(|o| o.all_day == d.all_day && (o.start - d.start).abs() <= slack);
    there.sort_by_key(|o| (o.start - d.start).abs());
    // (some published calendars give their events another UID at each download)
    let same = there.iter().find(|o| store.event(o).uid == d.uid).or_else(|| there.iter().find(|o| store.event(o).title == d.title));
    if let Some(o) = same {
        return Some(Due { at: d.at, ..of(store, o, d.before) });
    }
    // moved, alone or out of its series: it rings for its new time, unless that reminder was already past then
    let mut shown = store.cals.iter().zip(&store.events).filter(|(c, _)| c.visible).flat_map(|(_, evs)| evs);
    let e = shown.find(|e| e.uid == d.uid && e.recurrence_id == d.rid && !e.repeats())?;
    let o = store.occurrences(e.start - DAY, e.end.max(e.start) + DAY).into_iter().find(|o| std::ptr::eq(store.event(o), e))?;
    (o.start - d.before <= e.stamp && o.end > d.at).then(|| Due { at: d.at, ..of(store, &o, d.before) })
}

/// Is it time to write when the reminders were last checked? `saved`: when it last was; `news`: one rang, or was put off.
pub fn to_write(saved: i64, now: i64, news: bool) -> bool {
    news || (now - saved).abs() >= 300
}

fn file() -> std::path::PathBuf {
    data_dir().join("reminders.json")
}

/// The last moment reminders were checked (to not ring twice after a restart), and the reminders put off until later.
pub fn load_last() -> (Option<i64>, Vec<Due>) {
    let Some(v) = std::fs::read(file()).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) else { return (None, Vec::new()) };
    (v["last"].as_i64(), serde_json::from_value(v["snoozed"].clone()).unwrap_or_default())
}

/// False: it could not be written.
pub fn save_last(t: i64, snoozed: &[Due]) -> bool {
    let _ = std::fs::create_dir_all(data_dir());
    // through a temporary file: a torn file would lose the reminders missed while closed
    let tmp = file().with_extension("tmp");
    std::fs::write(&tmp, serde_json::json!({ "last": t, "snoozed": snoozed }).to_string()).is_ok() && std::fs::rename(&tmp, file()).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        date::{DAY, Date, Wall},
        model::{Calendar, Event},
        recur::RRule,
        tz::Zone,
    };

    /// A reminder put off is still there after a restart; a file of an older version still reads.
    #[test]
    fn reminders_put_off_survive_a_restart() {
        let d = Due { uid: "a".into(), title: "Call".into(), start: 1000, end: 2000, before: 600, at: 1300, color: "#22c55e".into(), ..Default::default() };
        save_last(1200, std::slice::from_ref(&d));
        assert_eq!(load_last(), (Some(1200), vec![d]));
        std::fs::write(file(), r#"{"last":77}"#).unwrap();
        assert_eq!(load_last(), (Some(77), vec![]));
        std::fs::write(file(), "torn{").unwrap();
        assert_eq!(load_last(), (None, vec![]));
    }

    #[test]
    fn rings_once_at_the_right_time() {
        let z = Zone::local();
        let s = z.to_utc(Wall::new(Date::new(2026, 11, 12), 12, 30, 0));
        let day = Date::new(2026, 11, 13).days() * DAY;
        let store = Store {
            cals: vec![Calendar { id: "c".into(), ..Default::default() }],
            events: vec![vec![
                Event { uid: "lunch".into(), title: "Lunch".into(), start: s, end: s + 3600, alarms: vec![600, 0], ..Default::default() },
                Event {
                    uid: "daily".into(),
                    title: "Pills".into(),
                    start: s - 3 * DAY,
                    end: s - 3 * DAY,
                    alarms: vec![300],
                    rrule: RRule::parse("FREQ=DAILY"),
                    ..Default::default()
                },
                Event { uid: "hol".into(), title: "Holiday".into(), all_day: true, start: day, end: day + DAY, alarms: vec![15 * 3600], ..Default::default() },
            ]],
            version: 0,
            ..Default::default()
        };
        // 12:20 is due (lunch 10 min before), with the daily one at 12:25
        let d = due(&store, s - 700, s - 590);
        assert_eq!(d.iter().map(|d| d.title.as_str()).collect::<Vec<_>>(), vec!["Lunch"]);
        assert_eq!(d[0].before, 600);
        let d = due(&store, s - 590, s);
        assert_eq!(d.iter().map(|d| (d.title.as_str(), d.before)).collect::<Vec<_>>(), vec![("Pills", 300), ("Lunch", 0)]);
        // nothing twice
        assert!(due(&store, s, s + 60).is_empty());
        // the all-day event rings at 9:00 the day before (local midnight minus 15 h)
        let nine = z.to_utc(Wall::new(Date::new(2026, 11, 12), 9, 0, 0));
        let d = due(&store, nine - 30, nine + 30);
        assert_eq!(d.iter().map(|d| d.title.as_str()).collect::<Vec<_>>(), vec!["Holiday"]);
    }

    fn store(evs: Vec<Event>) -> Store {
        Store { cals: vec![Calendar { id: "c".into(), ..Default::default() }], events: vec![evs], ..Default::default() }
    }

    /// Reminders set more than thirty days before (a file can hold them) ring once, at their time, beside the others;
    /// a file full of different ones, or of absurd ones, costs nothing much.
    #[test]
    fn reminders_of_long_before_ring_too() {
        crate::tz::set_local_for_test(Zone::find("Europe/Paris").unwrap());
        let s = Zone::local().to_utc(Wall::new(Date::new(2027, 3, 12), 9, 0, 0));
        let one = |uid: &str, alarms: Vec<i64>, rule: Option<&str>| Event {
            uid: uid.into(),
            title: uid.into(),
            start: s,
            end: s + 3600,
            tzid: "Europe/Paris".into(),
            alarms,
            rrule: rule.and_then(RRule::parse),
            ..Default::default()
        };
        let st = store(vec![one("exam", vec![600, 35 * DAY], None), one("birthday", vec![60 * DAY], Some("FREQ=YEARLY")), one("after", vec![-40 * DAY], None)]);
        // every half minute around each time: once
        let rings = |st: &Store, at: i64| -> Vec<(String, i64)> {
            (-4..4).flat_map(|k| due(st, at + k * 30 - 10, at + k * 30 + 20)).map(|d| (d.uid, d.before)).collect()
        };
        assert_eq!(rings(&st, s - 35 * DAY), [("exam".to_string(), 35 * DAY)]);
        assert_eq!(rings(&st, s - 600), [("exam".to_string(), 600)]);
        assert_eq!(rings(&st, s + 40 * DAY), [("after".to_string(), -40 * DAY)]);
        assert_eq!(rings(&st, s - 60 * DAY), [("birthday".to_string(), 60 * DAY)]);
        let next = Zone::local().to_utc(Wall::new(Date::new(2028, 3, 12), 9, 0, 0));
        assert_eq!(rings(&st, next - 60 * DAY), [("birthday".to_string(), 60 * DAY)]);
        // one look over all of it: each of them once
        assert_eq!(due(&st, s - 70 * DAY, s + 50 * DAY).len(), 4);
        let many = (0..20_000).map(|k| one(&format!("e{k}"), vec![31 * DAY + k * 60, i64::MAX, i64::MIN], Some("FREQ=DAILY;COUNT=4000000"))).collect();
        let t0 = std::time::Instant::now();
        let _ = due(&store(many), s, s + 30);
        assert!(t0.elapsed().as_secs() < 5, "{:?}", t0.elapsed());
    }

    /// A reminder put off is looked up again when its time comes: gone with its event, under its new name, at its new
    /// time when that one can no longer ring by itself.
    #[test]
    fn a_reminder_put_off_follows_its_event() {
        crate::tz::set_local_for_test(Zone::find("Europe/Paris").unwrap());
        let s = Zone::local().to_utc(Wall::new(Date::new(2026, 11, 12), 14, 0, 0));
        let call = Event { uid: "a".into(), title: "Call".into(), start: s, end: s + 3600, alarms: vec![600], stamp: s - DAY, ..Default::default() };
        let put_off = |st: &Store| -> Due {
            let mut d = due(st, s - 630, s - 600).pop().unwrap();
            d.at = s + 900;
            d
        };
        let st = store(vec![call.clone()]);
        let d = put_off(&st);
        assert_eq!(again(&st, d.clone()), Some(d.clone()), "unchanged");
        assert_eq!(again(&store(vec![]), d.clone()), None, "deleted");
        let named = again(&store(vec![Event { title: "Call Ann".into(), location: "Phone".into(), ..call.clone() }]), d.clone()).unwrap();
        assert_eq!((named.title.as_str(), named.location.as_str(), named.at), ("Call Ann", "Phone", d.at));
        // moved to tomorrow: that day's reminder does it
        let moved = |by: i64, stamp: i64| store(vec![Event { start: s + by, end: s + by + 3600, stamp, ..call.clone() }]);
        assert_eq!(again(&moved(DAY, s - 300), d.clone()), None);
        // moved by five minutes once its reminder had rung: nothing else would say it
        assert_eq!(again(&moved(300, s - 200), d.clone()).map(|d| d.start), Some(s + 300));
        assert_eq!(again(&moved(-7200, s - 200), d.clone()), None, "over by then");
        // another UID at each download; a calendar that is hidden, or whose file could not be read
        assert!(again(&store(vec![Event { uid: "b".into(), ..call.clone() }]), d.clone()).is_some());
        assert!(again(&store(vec![Event { uid: "b".into(), title: "Other".into(), ..call.clone() }]), d.clone()).is_none());
        let mut hidden = store(vec![call.clone()]);
        hidden.cals[0].visible = false;
        assert_eq!(again(&hidden, d.clone()), None);
        let mut held = store(vec![]);
        held.held.push("c".into());
        assert_eq!(again(&held, d.clone()), Some(d.clone()));
        // beside many rules that are long to walk
        let long = |k: i64| Event {
            uid: format!("l{k}"),
            title: "Long".into(),
            start: k,
            end: k + 60,
            rrule: RRule::parse("FREQ=DAILY;COUNT=4000000"),
            ..call.clone()
        };
        let mut crowd: Vec<Event> = (0..80).map(long).collect();
        crowd.push(Event { rrule: RRule::parse("FREQ=DAILY"), start: s - 3 * DAY, end: s - 3 * DAY + 3600, ..call.clone() });
        assert_eq!(again(&store(crowd), d.clone()).map(|d| d.start), Some(s));
        // one of a series: moved alone, then the series is gone
        let series = Event { rrule: RRule::parse("FREQ=DAILY"), start: s - 3 * DAY, end: s - 3 * DAY + 3600, ..call.clone() };
        let mut st = store(vec![series]);
        let d = put_off(&st);
        assert_eq!(again(&st, d.clone()), Some(d.clone()));
        st.events[0].push(Event { recurrence_id: Some(s), start: s + 300, end: s + 3900, stamp: s - 100, ..call.clone() });
        assert_eq!(again(&st, d.clone()).map(|d| d.start), Some(s + 300));
        assert_eq!(again(&store(vec![]), d), None);
        // a whole day, seen from another country since
        let day = Date::new(2026, 11, 13).days() * DAY;
        let st = store(vec![Event { all_day: true, start: day, end: day + DAY, alarms: vec![15 * 3600], ..call }]);
        let nine = Zone::local().to_utc(Wall::new(Date::new(2026, 11, 12), 9, 0, 0));
        let d = due(&st, nine - 30, nine).pop().unwrap();
        crate::tz::set_local_for_test(Zone::find("America/New_York").unwrap());
        assert_eq!(again(&st, d.clone()).map(|n| n.start), Some(d.start + 6 * 3600));
    }

    /// The moment of the last check: on the disk at once when something rang, else every five minutes.
    #[test]
    fn idle_checks_write_little() {
        let (mut saved, mut n) = (0, 0);
        for k in 0..20 {
            let now = 1_800_000_000 + k * 30;
            if to_write(saved, now, false) {
                (saved, n) = (now, n + 1);
            }
        }
        assert_eq!(n, 2);
        assert!(to_write(saved, saved + 30, true) && to_write(saved, saved - 3600, false) && !to_write(saved, saved + 30, false));
    }
}
