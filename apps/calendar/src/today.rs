//! Plume Calendar's line on the Today page of Plume Suite (`plume_ui::today`): the next events of today and
//! tomorrow (title, start, end, when the first reminder rings), in order; the hub shows the first one that is not
//! over, so the line stays right while Plume Calendar is closed. Called at each check of the reminders (every half
//! minute): the file is written only when the list changed (an event ended, one was added or moved).

use crate::model::{Store, data_dir};
use plume_ui::today::{self, Kind, Line};

/// At most this many events are written.
const MAX: usize = 6;

pub fn publish(store: &Store, now: i64) {
    today::publish(&data_dir(), &lines(store, now));
}

fn lines(store: &Store, now: i64) -> Vec<Line> {
    // from a day before (an event started yesterday may still run) to two days after: the hub keeps today and tomorrow
    let mut out = Vec::new();
    for o in store.occurrences(now - 86_400, now + 2 * 86_400) {
        if o.end <= now {
            continue;
        }
        let e = store.event(&o);
        let mut l = Line::new(Kind::CalendarEvent).title(&e.title).at(o.start).until(o.end).all_day(o.all_day);
        if let Some(first) = e.alarms.iter().copied().max() {
            l = l.due(o.start - first);
        }
        out.push(l);
    }
    // all-day events first in `occurrences`: here by start, the timed ones before the all-day of the same day
    out.sort_by_key(|l| (l.at.unwrap_or(0), l.all_day));
    out.truncate(MAX);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Calendar, Event};

    #[test]
    fn next_events_in_order() {
        let now = 1_796_475_600;
        let store = Store {
            cals: vec![Calendar { id: "c".into(), visible: true, ..Default::default() }],
            events: vec![vec![
                Event { uid: "a".into(), title: "Over".into(), start: now - 7200, end: now - 3600, ..Default::default() },
                Event { uid: "b".into(), title: "Gym".into(), start: now + 7200, end: now + 9000, alarms: vec![600, 900], ..Default::default() },
                Event { uid: "c".into(), title: "Lunch".into(), start: now - 600, end: now + 1200, ..Default::default() },
                Event { uid: "d".into(), title: "Far".into(), start: now + 5 * 86_400, end: now + 5 * 86_400 + 60, ..Default::default() },
            ]],
            version: 0,
            ..Default::default()
        };
        let l = lines(&store, now);
        assert_eq!(l.iter().map(|l| l.title.as_str()).collect::<Vec<_>>(), ["Lunch", "Gym"]);
        assert_eq!((l[1].at, l[1].until, l[1].due), (Some(now + 7200), Some(now + 9000), Some(now + 7200 - 900)));
        assert_eq!(l[0].due, None);
    }
}
