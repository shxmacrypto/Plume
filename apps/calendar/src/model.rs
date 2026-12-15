//! The calendars and their events, on disk in the data folder: `calendars.json` lists the calendars, each one's
//! events are an .ics file in `events\`. Subscribed calendars (an ICS address) keep their last download the same way
//! and are read-only. Occurrences of repeating events are computed only for the range on screen.

use crate::{
    date::{DAY, Date, Wall},
    ics,
    recur::{RRule, Until},
    tz::{self, Zone},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet, hash_map::Entry},
    path::PathBuf,
};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Event {
    pub uid: String,
    pub title: String,
    pub location: String,
    pub notes: String,
    /// "#rrggbb", or None for the calendar's color.
    pub color: Option<String>,
    pub all_day: bool,
    /// UTC instants; for all-day events, floating midnights (days × 86 400). The end is exclusive.
    pub start: i64,
    pub end: i64,
    /// The zone the event was written in ("" = floating: the PC's zone; "UTC").
    pub tzid: String,
    pub rrule: Option<RRule>,
    /// Occurrences removed from the series (their start instants).
    pub exdates: Vec<i64>,
    /// Occurrences added to the series (RDATE: their start instants, in the same form as `start`).
    pub rdates: Vec<i64>,
    /// For a changed occurrence of a series: the start it replaces (same UID as the series).
    pub recurrence_id: Option<i64>,
    /// Reminders, in seconds before the start (negative: after).
    pub alarms: Vec<i64>,
    pub stamp: i64,
}

impl Event {
    /// The zone repeating times follow: UTC for all-day events (floating dates).
    pub fn zone(&self) -> Zone {
        if self.all_day {
            return Zone::Utc;
        }
        Zone::find(&self.tzid).unwrap_or_else(Zone::local)
    }

    /// A series: a rule, or dates added to the start (RDATE).
    pub fn repeats(&self) -> bool {
        self.rrule.is_some() || !self.rdates.is_empty()
    }
}

pub fn hash(s: &str) -> u64 {
    // FNV-1a: stable between runs (file names, generated UIDs)
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

pub fn new_uid() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{:x}-{:x}-{:x}@plume-calendar", t, std::process::id(), n)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Calendar {
    pub id: String,
    pub name: String,
    pub color: String,
    pub visible: bool,
    /// Subscribed calendars: the address (read-only).
    pub url: Option<String>,
    /// Last successful download (UTC seconds).
    pub refreshed: i64,
    pub error: Option<String>,
    /// "local", "ics-url" (later: an account).
    pub provider: String,
}

impl Default for Calendar {
    fn default() -> Self {
        Calendar {
            id: String::new(),
            name: String::new(),
            color: PALETTE[0].into(),
            visible: true,
            url: None,
            refreshed: 0,
            error: None,
            provider: "local".into(),
        }
    }
}

impl Calendar {
    pub fn read_only(&self) -> bool {
        provider_for(self).is_some_and(|p| p.read_only())
    }
}

/// Calendar and event colors: soft enough for dark and light, distinct from each other.
pub const PALETTE: [&str; 10] = ["#818cf8", "#f472b6", "#34d399", "#fbbf24", "#60a5fa", "#f87171", "#a78bfa", "#2dd4bf", "#fb923c", "#94a3b8"];

/// An occurrence on screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Occ {
    /// Index of the calendar and of the event in it.
    pub cal: usize,
    pub ev: usize,
    /// Instants on the PC's clock (all-day: local midnights).
    pub start: i64,
    pub end: i64,
    pub all_day: bool,
    /// Original start in the series (a repeating event's occurrence), to edit or skip just this one.
    pub rid: Option<i64>,
}

/// Something that fills a calendar from elsewhere. Today: an ICS address; later, accounts (they will add
/// `push` / `remove` and stop being read-only).
pub trait Provider: Send {
    fn kind(&self) -> &'static str;
    fn read_only(&self) -> bool {
        true
    }
    fn pull(&self) -> Result<ics::Parsed, String>;
    // for account providers (not used by ICS addresses)
    #[allow(dead_code)]
    fn push(&self, _ev: &Event) -> Result<(), String> {
        Err("read-only".into())
    }
    #[allow(dead_code)]
    fn remove(&self, _uid: &str) -> Result<(), String> {
        Err("read-only".into())
    }
}

/// A calendar published as an .ics address (webcal:// too).
pub struct IcsUrl {
    pub url: String,
}

pub fn normalize_url(url: &str) -> String {
    let u = url.trim();
    if let Some(rest) = u.strip_prefix("webcal://").or_else(|| u.strip_prefix("webcals://")) {
        return format!("https://{rest}");
    }
    if !u.contains("://") {
        return format!("https://{u}");
    }
    u.to_string()
}

impl Provider for IcsUrl {
    fn kind(&self) -> &'static str {
        "ics-url"
    }
    fn pull(&self) -> Result<ics::Parsed, String> {
        let url = normalize_url(&self.url);
        let text = if let Some(path) = url.strip_prefix("file:///") {
            // local files: tests, and calendars synced by another program
            std::fs::read_to_string(path.replace("%20", " ")).map_err(|e| e.to_string())?
        } else {
            crate::net::get_text(&url)?
        };
        if !text.contains("BEGIN:VCALENDAR") {
            return Err("not a calendar".into());
        }
        Ok(ics::parse(&text))
    }
}

pub fn provider_for(cal: &Calendar) -> Option<Box<dyn Provider>> {
    cal.url.as_ref().map(|u| Box::new(IcsUrl { url: u.clone() }) as Box<dyn Provider>)
}

pub fn data_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("PLUME_CALENDAR_DIR") {
        return PathBuf::from(d);
    }
    // unit tests never write into the real profile
    if cfg!(test) {
        return std::env::temp_dir().join(format!("plume-calendar-unit-{}", std::process::id()));
    }
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("Plume").join("Calendar")
}

#[derive(Default)]
pub struct Store {
    pub cals: Vec<Calendar>,
    pub events: Vec<Vec<Event>>,
    /// Changes at every edit: cached occurrences are recomputed.
    pub version: u64,
    /// Where the files are (None: [`data_dir`]).
    pub dir: Option<PathBuf>,
    /// calendars.json could not be read nor moved aside: it is not written over.
    pub hold_list: bool,
    /// Calendars whose event file could not be read nor moved aside: not written over.
    pub held: Vec<String>,
}

/// Reads a file an antivirus or a sync program may hold for a moment: a few tries. NotFound at once.
fn read_patiently(path: &std::path::Path) -> std::io::Result<Vec<u8>> {
    let mut tries = 0;
    loop {
        match std::fs::read(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound && tries < 5 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
            r => return r,
        }
    }
}

/// Moves a file that could not be read out of the way (`x.bad`, `x.bad2`…). None if it could not be moved.
fn keep_aside(path: &std::path::Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_string_lossy().to_string();
    for n in 1..100 {
        let aside = path.with_file_name(if n == 1 { format!("{name}.bad") } else { format!("{name}.bad{n}") });
        if !aside.exists() {
            return std::fs::rename(path, &aside).ok().map(|_| aside);
        }
    }
    None
}

fn write_atomic(path: &std::path::Path, bytes: &[u8]) -> bool {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(&tmp, path).is_ok()
}

impl Store {
    fn root(&self) -> PathBuf {
        self.dir.clone().unwrap_or_else(data_dir)
    }
    fn cals_file(&self) -> PathBuf {
        self.root().join("calendars.json")
    }
    fn events_file(&self, id: &str) -> PathBuf {
        self.root().join("events").join(format!("{id}.ics"))
    }

    pub fn load() -> Store {
        Self::load_in(data_dir())
    }

    /// The calendars on disk. A calendars.json that is there but cannot be read or understood is moved aside
    /// (`calendars.json.bad`) and the calendars are rebuilt from their event files (subscription addresses are
    /// lost, the events are not); if it cannot even be moved, the list is never written this session. An event
    /// file that cannot be read is moved aside the same way, or never written over.
    pub fn load_in(dir: PathBuf) -> Store {
        let mut s = Store { dir: Some(dir), ..Default::default() };
        let list = s.cals_file();
        let mut lost = false;
        let read = match read_patiently(&list) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(Vec::new()),
            Ok(b) => serde_json::from_slice::<Vec<Calendar>>(&b).ok(),
            Err(_) => None,
        };
        match read {
            Some(cals) => s.cals = cals,
            None => {
                lost = true;
                s.hold_list = keep_aside(&list).is_none();
            }
        }
        let mut texts = Vec::new();
        if lost {
            // every events\<id>.ics becomes a calendar again
            let mut files: Vec<PathBuf> = std::fs::read_dir(s.root().join("events"))
                .map(|l| l.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "ics")).collect())
                .unwrap_or_default();
            files.sort();
            for f in files {
                let Some(id) = f.file_stem().map(|n| n.to_string_lossy().to_string()) else { continue };
                let text = s.read_events(&id);
                let p = ics::parse(&text);
                let color = p.color.clone().unwrap_or_else(|| PALETTE[s.cals.len() % PALETTE.len()].to_string());
                let name = p.name.clone().unwrap_or_else(|| crate::i18n::tr("Calendar").to_string());
                s.cals.push(Calendar { id, name, color, ..Default::default() });
                texts.push(text);
            }
        } else {
            let ids: Vec<String> = s.cals.iter().map(|c| c.id.clone()).collect();
            texts = ids.iter().map(|id| s.read_events(id)).collect();
        }
        s.events = texts.iter().map(|t| ics::parse(t).events).collect();
        if s.cals.is_empty() {
            s.add_calendar(crate::i18n::tr("Personal"), None);
        } else if lost {
            s.save_list();
        }
        s
    }

    /// The text of a calendar's events ("" when it has none yet). Unreadable: moved aside, or held.
    fn read_events(&mut self, id: &str) -> String {
        let path = self.events_file(id);
        match read_patiently(&path) {
            Ok(b) => String::from_utf8_lossy(&b).into_owned(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(_) => {
                if keep_aside(&path).is_none() {
                    self.held.push(id.to_string());
                }
                String::new()
            }
        }
    }

    pub fn save_list(&self) {
        if self.hold_list {
            return;
        }
        if let Ok(b) = serde_json::to_vec_pretty(&self.cals) {
            write_atomic(&self.cals_file(), &b);
        }
    }

    pub fn save_cal(&self, i: usize) {
        if let Some(c) = self.cals.get(i)
            && self.held.contains(&c.id)
        {
            return;
        }
        if let (Some(c), Some(evs)) = (self.cals.get(i), self.events.get(i)) {
            write_atomic(&self.events_file(&c.id), ics::write(&c.name, Some(&c.color), evs).as_bytes());
        }
    }

    pub fn touch(&mut self) {
        self.version += 1;
    }

    pub fn index(&self, id: &str) -> Option<usize> {
        self.cals.iter().position(|c| c.id == id)
    }

    /// The first calendar new events can go to.
    pub fn default_cal(&self) -> Option<usize> {
        self.cals.iter().position(|c| !c.read_only() && c.visible).or_else(|| self.cals.iter().position(|c| !c.read_only()))
    }

    pub fn add_calendar(&mut self, name: &str, url: Option<String>) -> usize {
        let used: HashSet<&str> = self.cals.iter().map(|c| c.color.as_str()).collect();
        let color = PALETTE.iter().find(|p| !used.contains(*p)).unwrap_or(&PALETTE[self.cals.len() % PALETTE.len()]).to_string();
        let id = format!("{:x}", hash(&new_uid()));
        self.cals.push(Calendar {
            id,
            name: name.to_string(),
            color,
            provider: if url.is_some() { "ics-url".into() } else { "local".into() },
            url,
            ..Default::default()
        });
        self.events.push(Vec::new());
        self.save_list();
        self.save_cal(self.cals.len() - 1);
        self.touch();
        self.cals.len() - 1
    }

    pub fn remove_calendar(&mut self, i: usize) {
        if i >= self.cals.len() {
            return;
        }
        let c = self.cals.remove(i);
        self.events.remove(i);
        let _ = std::fs::remove_file(self.events_file(&c.id));
        self.save_list();
        self.touch();
    }

    /// Adds or replaces (same UID and occurrence) events in calendar `i`; returns how many.
    pub fn merge(&mut self, i: usize, evs: Vec<Event>) -> usize {
        let n = evs.len();
        let list = &mut self.events[i];
        // one look-up per event (an import of 50 000 events must not search the whole list each time)
        let mut at: HashMap<(String, Option<i64>), usize> = HashMap::with_capacity(list.len() + n);
        for (k, x) in list.iter().enumerate() {
            at.entry((x.uid.clone(), x.recurrence_id)).or_insert(k);
        }
        for e in evs {
            match at.entry((e.uid.clone(), e.recurrence_id)) {
                Entry::Occupied(k) => list[*k.get()] = e,
                Entry::Vacant(v) => {
                    v.insert(list.len());
                    list.push(e);
                }
            }
        }
        self.save_cal(i);
        self.touch();
        n
    }

    /// A subscription's new content replaces the old.
    pub fn replace(&mut self, i: usize, evs: Vec<Event>) {
        self.events[i] = evs;
        self.save_cal(i);
        self.touch();
    }

    /// Occurrences of the visible calendars touching [from, to) (UTC instants), sorted by start.
    pub fn occurrences(&self, from: i64, to: i64) -> Vec<Occ> {
        let local = Zone::local();
        let mut out = Vec::new();
        // floating range for all-day dates
        let f_from = tz::date_at(&local, from).days() * DAY;
        let f_to = (tz::date_at(&local, to - 1).days() + 1) * DAY;
        // periods the series may walk in all (a few hundred milliseconds at most; real calendars use far less)
        let mut budget: u32 = 1_000_000;
        for (ci, cal) in self.cals.iter().enumerate() {
            if !cal.visible {
                continue;
            }
            let evs = &self.events[ci];
            let overridden: HashSet<(&str, i64)> = evs.iter().filter_map(|e| e.recurrence_id.map(|r| (e.uid.as_str(), r))).collect();
            for (ei, e) in evs.iter().enumerate() {
                let dur = (e.end - e.start).max(0);
                let to_local = |s: i64| -> (i64, i64) {
                    if e.all_day {
                        let d0 = Date::from_days(s.div_euclid(DAY));
                        let d1 = Date::from_days((s + dur.max(DAY)).div_euclid(DAY));
                        (tz::day_start(&local, d0), tz::day_start(&local, d1))
                    } else {
                        (s, s + dur)
                    }
                };
                let (a, b) = if e.all_day { (f_from, f_to) } else { (from, to) };
                let touches = |s: i64| s < b && (s + dur.max(1)) > a;
                if e.recurrence_id.is_none() && e.repeats() {
                    let mut starts = match &e.rrule {
                        Some(r) => {
                            let zone = e.zone();
                            r.expand_within(zone.to_wall(e.start), &zone, dur, (a, b), 2_000, &mut budget)
                        }
                        // dates alone (RDATE): the start is the first occurrence
                        None => [e.start].into_iter().filter(|&s| touches(s)).collect(),
                    };
                    if !e.rdates.is_empty() {
                        starts.extend(e.rdates.iter().copied().filter(|&s| touches(s)));
                        starts.sort_unstable();
                        starts.dedup();
                    }
                    for s in starts {
                        if e.exdates.contains(&s) || overridden.contains(&(e.uid.as_str(), s)) {
                            continue;
                        }
                        let (ls, le) = to_local(s);
                        out.push(Occ { cal: ci, ev: ei, start: ls, end: le, all_day: e.all_day, rid: Some(s) });
                    }
                } else if touches(e.start) {
                    let (ls, le) = to_local(e.start);
                    out.push(Occ { cal: ci, ev: ei, start: ls, end: le, all_day: e.all_day, rid: e.recurrence_id });
                }
            }
        }
        out.sort_by_key(|x| (!x.all_day, x.start, -(x.end - x.start)));
        out
    }

    pub fn event(&self, o: &Occ) -> &Event {
        &self.events[o.cal][o.ev]
    }

    pub fn color(&self, o: &Occ) -> String {
        self.event(o).color.clone().unwrap_or_else(|| self.cals[o.cal].color.clone())
    }

    /// Removes one occurrence of a series (it becomes an exception).
    pub fn skip_occurrence(&mut self, cal: usize, ev: usize, rid: i64) {
        let uid = self.events[cal][ev].uid.clone();
        let list = &mut self.events[cal];
        if list[ev].recurrence_id.is_some() {
            // a changed occurrence: remove it, and the series must not show the original either
            list.remove(ev);
            if let Some(m) = list.iter_mut().find(|e| e.uid == uid && e.recurrence_id.is_none())
                && !m.exdates.contains(&rid)
            {
                m.exdates.push(rid);
            }
        } else if !list[ev].exdates.contains(&rid) {
            list[ev].exdates.push(rid);
        }
        self.save_cal(cal);
        self.touch();
    }

    /// Removes an event; a series goes with its changed occurrences.
    pub fn delete_event(&mut self, cal: usize, ev: usize) {
        let e = self.events[cal].remove(ev);
        if e.recurrence_id.is_none() && e.repeats() {
            self.events[cal].retain(|x| x.uid != e.uid);
        }
        self.save_cal(cal);
        self.touch();
    }

    /// Changes one occurrence of a series: a new event with the same UID replaces it.
    pub fn change_occurrence(&mut self, cal: usize, ev: usize, rid: i64, mut new: Event) {
        let master = &self.events[cal][ev];
        new.uid = master.uid.clone();
        new.rrule = None;
        new.exdates.clear();
        new.rdates.clear();
        new.recurrence_id = Some(rid);
        new.stamp = tz::now();
        let list = &mut self.events[cal];
        match list.iter().position(|x| x.uid == new.uid && x.recurrence_id == Some(rid)) {
            Some(k) => list[k] = new,
            None => list.push(new),
        }
        self.save_cal(cal);
        self.touch();
    }

    /// Moves a whole series by `delta` seconds: its exceptions, its end (UNTIL) and its changed occurrences follow.
    pub fn shift_series(&mut self, cal: usize, ev: usize, delta: i64) {
        let e = &mut self.events[cal][ev];
        let zone = e.zone();
        let (w0, w1) = (zone.to_wall(e.start), zone.to_wall(e.start + delta));
        e.start += delta;
        e.end += delta;
        for x in e.exdates.iter_mut().chain(e.rdates.iter_mut()) {
            *x += delta;
        }
        // the last occurrence moves too: the end it was written against moves with it
        if let Some(r) = e.rrule.as_mut() {
            r.until = r.until.map(|u| match u {
                Until::Utc(t) => Until::Utc(t + delta),
                Until::Local(w) => Until::Local(Wall::from_naive(w.naive() + w1.naive() - w0.naive())),
                Until::Date(d) => Until::Date(d.add_days(w1.date.days() - w0.date.days())),
            });
        }
        e.stamp = tz::now();
        let uid = e.uid.clone();
        self.shift_overrides(cal, &uid, delta);
        self.save_cal(cal);
        self.touch();
    }

    /// "All events" of a series saved from the editor: `ev` was built for the occurrence that started at `occ_start`
    /// (store terms); the series moves by as much and takes its new details.
    pub fn save_series(&mut self, cal: usize, master: usize, mut ev: Event, occ_start: i64) {
        let m = self.events[cal][master].clone();
        let delta = ev.start - occ_start;
        let dur = ev.end - ev.start;
        ev.uid = m.uid.clone();
        ev.start = m.start + delta;
        ev.end = ev.start + dur;
        ev.exdates = m.exdates.iter().map(|x| x + delta).collect();
        // the editor knows nothing of RDATE: the added dates stay, unless the series stops repeating by its rule
        ev.rdates = if m.rrule.is_some() && ev.rrule.is_none() { Vec::new() } else { m.rdates.iter().map(|x| x + delta).collect() };
        ev.recurrence_id = None;
        // made all-day or timed, or given another rule: the changed occurrences that no longer name one of its
        // occurrences go (as the big calendar services do), instead of staying as events that replace nothing
        let reformed = ev.all_day != m.all_day || ev.rrule != m.rrule;
        if !ev.repeats() || ev.all_day != m.all_day {
            // no more repeating, or dates where there were times (or the other way round): none can match
            self.events[cal].retain(|e| e.uid != m.uid || e.recurrence_id.is_none());
        } else {
            // they move with the series and keep replacing their occurrence
            self.shift_overrides(cal, &m.uid, delta);
        }
        let master = self.events[cal].iter().position(|e| e.uid == m.uid && e.recurrence_id.is_none()).unwrap_or(0);
        self.events[cal][master] = ev;
        if reformed {
            self.drop_unmatched_overrides(cal, &m.uid);
        }
        self.save_cal(cal);
        self.touch();
    }

    /// Keeps only the changed occurrences of series `uid` that still name one of its occurrences.
    fn drop_unmatched_overrides(&mut self, cal: usize, uid: &str) {
        let Some(m) = self.events[cal].iter().find(|e| e.uid == uid && e.recurrence_id.is_none()).cloned() else { return };
        let zone = m.zone();
        let start = zone.to_wall(m.start);
        let mut budget: u32 = 1_000_000;
        self.events[cal].retain(|x| {
            let Some(rid) = x.recurrence_id.filter(|_| x.uid == uid) else { return true };
            if rid == m.start || m.rdates.contains(&rid) {
                return true;
            }
            let Some(r) = &m.rrule else { return false };
            // an occurrence starting exactly at `rid`; kept when the walk ran out of budget (cannot tell)
            !r.expand_within(start, &zone, 0, (rid, rid + 1), 1, &mut budget).is_empty() || budget == 0
        });
    }

    /// The changed occurrences of series `uid` move by `delta` with it, and keep naming the occurrence they replace
    /// (else the original would show again next to them).
    pub fn shift_overrides(&mut self, cal: usize, uid: &str, delta: i64) {
        for x in self.events[cal].iter_mut().filter(|x| x.uid == uid && x.recurrence_id.is_some()) {
            x.recurrence_id = x.recurrence_id.map(|r| r + delta);
            x.start += delta;
            x.end += delta;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(title: &str, start: Wall, mins: i64, rule: Option<&str>) -> Event {
        let z = Zone::find("Europe/Paris").unwrap();
        let s = z.to_utc(start);
        Event {
            uid: new_uid(),
            title: title.into(),
            start: s,
            end: s + mins * 60,
            tzid: "Europe/Paris".into(),
            rrule: rule.and_then(RRule::parse),
            ..Default::default()
        }
    }

    fn store_with(evs: Vec<Event>) -> Store {
        Store { cals: vec![Calendar { id: "t".into(), name: "T".into(), ..Default::default() }], events: vec![evs], version: 0, ..Default::default() }
    }

    /// X1/L2: a calendars.json that is there but cannot be read is kept, and the calendars whose events are on
    /// disk come back; nothing is written over it with a single new calendar.
    #[test]
    fn unreadable_calendar_list_is_kept() {
        let dir = std::env::temp_dir().join(format!("plume-calendar-test-list-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = Store { dir: Some(dir.clone()), ..Default::default() };
        let work = s.add_calendar("Work", None);
        let day = Date::new(2026, 11, 11).days() * DAY;
        s.merge(work, vec![Event { uid: "w1".into(), title: "Review".into(), all_day: true, start: day, end: day + DAY, ..Default::default() }]);
        s.add_calendar("Family", None);
        std::fs::write(dir.join("calendars.json"), b"[{\"id\": \"ab").unwrap();
        let back = Store::load_in(dir.clone());
        let mut names: Vec<&str> = back.cals.iter().map(|c| c.name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["Family", "Work"], "the calendars were lost");
        assert_eq!(back.events.iter().map(Vec::len).sum::<usize>(), 1);
        assert_eq!(std::fs::read(dir.join("calendars.json.bad")).unwrap(), b"[{\"id\": \"ab");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn series_exceptions_and_overrides() {
        let mut s = store_with(vec![ev("Yoga", Wall::new(Date::new(2026, 11, 2), 18, 0, 0), 60, Some("FREQ=WEEKLY"))]);
        let from = Date::new(2026, 11, 1).days() * DAY;
        let to = Date::new(2026, 12, 1).days() * DAY;
        let occ = s.occurrences(from, to);
        assert_eq!(occ.len(), 5);
        // skip the second one, move the third one an hour later
        let second = occ[1].rid.unwrap();
        let third = occ[2].clone();
        s.events[0][0].exdates.push(second);
        let mut moved = s.events[0][0].clone();
        moved.start = third.start + 3600;
        moved.end = third.end + 3600;
        let uid = s.events[0][0].uid.clone();
        s.events[0].push(Event { recurrence_id: third.rid, rrule: None, uid, ..moved });
        let occ = s.occurrences(from, to);
        assert_eq!(occ.len(), 4);
        assert!(occ.iter().any(|o| o.start == third.start + 3600 && o.rid == third.rid));
        assert!(!occ.iter().any(|o| o.start == third.start));
        // deleting the series removes the moved occurrence too
        s.delete_event(0, 0);
        assert!(s.events[0].is_empty());
    }

    /// N1: moving a whole series moves its changed occurrences with it; no slot shows twice.
    #[test]
    fn moving_a_series_moves_its_changed_occurrences() {
        let paris = Zone::find("Europe/Paris").unwrap();
        let mut s = store_with(vec![ev("Yoga", Wall::new(Date::new(2026, 11, 2), 18, 0, 0), 60, Some("FREQ=WEEKLY"))]);
        let from = Date::new(2026, 11, 1).days() * DAY;
        let to = Date::new(2026, 12, 1).days() * DAY;
        let occ = s.occurrences(from, to);
        assert_eq!(occ.len(), 5);
        // the third one gets another room (same time)
        let third = occ[2].clone();
        let renamed = Event { title: "Yoga (room 2)".into(), start: third.start, end: third.end, ..s.events[0][0].clone() };
        s.change_occurrence(0, 0, third.rid.unwrap(), renamed);
        assert_eq!(s.occurrences(from, to).len(), 5);
        // every Monday one hour later
        s.shift_series(0, 0, 3600);
        let occ = s.occurrences(from, to);
        let shown: Vec<(String, u32)> = occ.iter().map(|o| (s.event(o).title.clone(), paris.to_wall(o.start).hour())).collect();
        assert_eq!(occ.len(), 5, "{shown:?}");
        assert!(shown.iter().all(|(_, h)| *h == 19), "{shown:?}");
        assert_eq!(shown.iter().filter(|(t, _)| t == "Yoga (room 2)").count(), 1, "{shown:?}");
        assert_eq!(occ.iter().filter(|o| o.start == third.start + 3600).count(), 1, "{shown:?}");
    }

    /// N2: a series that ends (UNTIL) keeps its last occurrence when it is moved later.
    #[test]
    fn moving_a_series_keeps_its_last_occurrence() {
        let from = Date::new(2026, 10, 1).days() * DAY;
        let to = Date::new(2027, 1, 1).days() * DAY;
        // the way Google writes it: the last start, in UTC (Monday 23 November, 18:00 in Paris)
        let mut s = store_with(vec![ev("Course", Wall::new(Date::new(2026, 11, 2), 18, 0, 0), 60, Some("FREQ=WEEKLY;UNTIL=20261123T170000Z"))]);
        assert_eq!(s.occurrences(from, to).len(), 4);
        s.shift_series(0, 0, 3600);
        assert_eq!(s.occurrences(from, to).len(), 4, "one hour later");
        s.shift_series(0, 0, 2 * DAY);
        assert_eq!(s.occurrences(from, to).len(), 4, "two days later");
        // a wall-clock end: daily at 18:00 until Thursday 5 November 18:00
        let mut s = store_with(vec![ev("Daily", Wall::new(Date::new(2026, 11, 2), 18, 0, 0), 30, Some("FREQ=DAILY;UNTIL=20261105T180000"))]);
        assert_eq!(s.occurrences(from, to).len(), 4);
        s.shift_series(0, 0, 1800);
        assert_eq!(s.occurrences(from, to).len(), 4, "half an hour later");
        // an all-day series ending on a date, moved one day later
        let day = Date::new(2026, 11, 2).days() * DAY;
        let bins = Event {
            uid: "b".into(),
            title: "Bins".into(),
            all_day: true,
            start: day,
            end: day + DAY,
            rrule: RRule::parse("FREQ=WEEKLY;UNTIL=20261123"),
            ..Default::default()
        };
        let mut s = store_with(vec![bins]);
        assert_eq!(s.occurrences(from, to).len(), 4);
        s.shift_series(0, 0, DAY);
        assert_eq!(s.occurrences(from, to).len(), 4, "one day later");
    }

    /// N4: a calendar full of rules counted from centuries ago (a hostile or broken subscription) cannot freeze
    /// the window: the view, the reminders and the tray all compute occurrences on the window's thread.
    #[test]
    fn counted_rules_from_long_ago_cannot_freeze_the_view() {
        let start = Date::new(1700, 1, 1).days() * DAY + 9 * 3600;
        let evs = (0..300)
            .map(|i| Event {
                uid: format!("h{i}"),
                title: "x".into(),
                start,
                end: start + 3600,
                tzid: "UTC".into(),
                rrule: RRule::parse("FREQ=DAILY;COUNT=4000000"),
                ..Default::default()
            })
            .collect();
        let s = store_with(evs);
        let from = Date::new(2026, 11, 1).days() * DAY;
        let t0 = std::time::Instant::now();
        let _ = s.occurrences(from, from + 42 * DAY);
        let took = t0.elapsed();
        assert!(took < std::time::Duration::from_secs(3), "one view took {took:?}");
    }

    fn paris() -> Zone {
        Zone::find("Europe/Paris").unwrap()
    }

    /// A calendar file made of these VEVENT blocks (each one: its lines).
    fn cal_text(events: &[&[&str]]) -> String {
        let mut s = String::from("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Test//EN\r\n");
        for lines in events {
            s += "BEGIN:VEVENT\r\n";
            for l in *lines {
                s += l;
                s += "\r\n";
            }
            s += "END:VEVENT\r\n";
        }
        s + "END:VCALENDAR\r\n"
    }

    /// What shows from one date to another, on the clock of the PC's zone (set by the test): "title mm/dd hh".
    fn shown(s: &Store, from: Date, to: Date) -> Vec<String> {
        let local = Zone::local();
        let mut occ = s.occurrences(tz::day_start(&local, from), tz::day_start(&local, to));
        occ.sort_by_key(|o| o.start);
        occ.iter()
            .map(|o| {
                let w = local.to_wall(o.start);
                format!("{} {:02}/{:02} {:02}h", s.event(o).title, w.date.m, w.date.d, w.hour())
            })
            .collect()
    }

    /// W2a: an EXDATE written as a date (VALUE=DATE) on a timed series removes that day's occurrence; a timed EXDATE
    /// on an all-day series removes that day (other programs write both forms).
    #[test]
    fn exdates_in_the_other_form_still_remove_their_occurrence() {
        tz::set_local_for_test(paris());
        let text = cal_text(&[
            &[
                "UID:w1",
                "SUMMARY:Yoga",
                "DTSTART;TZID=Europe/Paris:20261102T180000",
                "DTEND;TZID=Europe/Paris:20261102T190000",
                "RRULE:FREQ=WEEKLY;COUNT=5",
                "EXDATE;VALUE=DATE:20261109,20261123",
            ],
            &[
                "UID:b1",
                "SUMMARY:Bins",
                "DTSTART;VALUE=DATE:20261103",
                "RRULE:FREQ=WEEKLY;COUNT=4",
                "EXDATE;TZID=Europe/Paris:20261110T000000",
                // Paris midnight of the 17th, in UTC
                "EXDATE:20261116T230000Z",
            ],
        ]);
        let want = ["Yoga 11/02 18h", "Bins 11/03 00h", "Yoga 11/16 18h", "Bins 11/24 00h", "Yoga 11/30 18h"];
        let s = store_with(ics::parse(&text).events);
        assert_eq!(shown(&s, Date::new(2026, 11, 1), Date::new(2026, 12, 15)), want);
        // written back and read again: the same
        let again = store_with(ics::parse(&ics::write("T", None, &s.events[0])).events);
        assert_eq!(shown(&again, Date::new(2026, 11, 1), Date::new(2026, 12, 15)), want);
    }

    /// W2b: an all-day series whose end (UNTIL) is written as a UTC time keeps its last day east of UTC (some programs
    /// write Paris midnight as 23:00 the day before), and gains no day anywhere.
    #[test]
    fn all_day_series_ending_on_a_utc_time_keep_their_last_day() {
        let weekly = |until: &str| {
            let rule = format!("RRULE:FREQ=WEEKLY;UNTIL={until}");
            cal_text(&[&["UID:d1", "SUMMARY:Bins", "DTSTART;VALUE=DATE:20261102", &rule]])
        };
        let days = |text: String| shown(&store_with(ics::parse(&text).events), Date::new(2026, 11, 1), Date::new(2026, 12, 31));
        let four = ["Bins 11/02 00h", "Bins 11/09 00h", "Bins 11/16 00h", "Bins 11/23 00h"];
        tz::set_local_for_test(paris());
        assert_eq!(days(weekly("20261122T230000Z")), four, "Paris midnight in UTC");
        assert_eq!(days(weekly("20261123T225959Z")), four, "the end of the day in Paris");
        assert_eq!(days(weekly("20261123T000000Z")), four, "UTC midnight");
        let daily = cal_text(&[&["UID:d2", "SUMMARY:Pills", "DTSTART;VALUE=DATE:20261120", "RRULE:FREQ=DAILY;UNTIL=20261122T230000Z"]]);
        assert_eq!(days(daily), ["Pills 11/20 00h", "Pills 11/21 00h", "Pills 11/22 00h", "Pills 11/23 00h"]);
        // west of UTC
        tz::set_local_for_test(Zone::find("America/New_York").unwrap());
        assert_eq!(days(weekly("20261123T050000Z")), four, "New York midnight in UTC");
        assert_eq!(days(weekly("20261123T000000Z")), four, "UTC midnight");
        assert_eq!(days(weekly("20261124T045959Z")), four, "the end of the day in New York");
    }

    /// W2c: RDATE adds occurrences (dates, times, periods; with or without a rule); EXDATE and changed occurrences
    /// apply to them; they survive saving, moving the series and deleting it.
    #[test]
    fn rdates_add_occurrences() {
        tz::set_local_for_test(paris());
        let text = cal_text(&[
            &[
                "UID:r1",
                "SUMMARY:Choir",
                "DTSTART;TZID=Europe/Paris:20261102T180000",
                "DTEND;TZID=Europe/Paris:20261102T190000",
                "RRULE:FREQ=WEEKLY;COUNT=2",
                "RDATE;TZID=Europe/Paris:20261105T180000,20261120T090000",
                "RDATE;VALUE=DATE:20261125",
                "RDATE;VALUE=PERIOD:20261127T170000Z/PT2H",
                "RDATE;TZID=Europe/Paris:20261109T180000",
                "EXDATE;TZID=Europe/Paris:20261120T090000",
            ],
            &[
                "UID:r1",
                "SUMMARY:Choir (hall)",
                "RECURRENCE-ID;TZID=Europe/Paris:20261105T180000",
                "DTSTART;TZID=Europe/Paris:20261105T200000",
                "DTEND;TZID=Europe/Paris:20261105T210000",
            ],
            &["UID:r2", "SUMMARY:Market", "DTSTART;VALUE=DATE:20261201", "RDATE;VALUE=DATE:20261208,20261215"],
            &["UID:r2", "SUMMARY:Market (square)", "RECURRENCE-ID;VALUE=DATE:20261208", "DTSTART;VALUE=DATE:20261208"],
        ]);
        let (from, to) = (Date::new(2026, 11, 1), Date::new(2027, 1, 1));
        let want = [
            "Choir 11/02 18h",
            "Choir (hall) 11/05 20h",
            "Choir 11/09 18h",
            "Choir 11/25 18h",
            "Choir 11/27 18h",
            "Market 12/01 00h",
            "Market (square) 12/08 00h",
            "Market 12/15 00h",
        ];
        let mut s = store_with(ics::parse(&text).events);
        assert_eq!(shown(&s, from, to), want);
        let again = store_with(ics::parse(&ics::write("T", None, &s.events[0])).events);
        assert_eq!(shown(&again, from, to), want, "written back and read again");
        // the series without a rule goes with its changed occurrence
        let market = s.events[0].iter().position(|e| e.uid == "r2" && e.recurrence_id.is_none()).unwrap();
        s.delete_event(0, market);
        assert!(s.events[0].iter().all(|e| e.uid != "r2"));
        // "all events" one hour later, from the editor (which knows nothing of RDATE)
        let m = s.events[0].iter().find(|e| e.uid == "r1" && e.recurrence_id.is_none()).unwrap().clone();
        let edited = Event {
            uid: new_uid(),
            start: m.start + 3600,
            end: m.end + 3600,
            tzid: m.tzid.clone(),
            rrule: m.rrule.clone(),
            title: m.title.clone(),
            ..Default::default()
        };
        let mi = s.events[0].iter().position(|e| e.uid == "r1" && e.recurrence_id.is_none()).unwrap();
        s.save_series(0, mi, edited, m.start);
        assert_eq!(shown(&s, from, to), ["Choir 11/02 19h", "Choir (hall) 11/05 21h", "Choir 11/09 19h", "Choir 11/25 19h", "Choir 11/27 19h"]);
    }

    /// W2d: importing a big file merges at once (by UID and occurrence), not one search per event.
    #[test]
    fn a_big_import_is_merged_at_once() {
        let mut s = store_with(Vec::new());
        // nothing written: only the merge is timed
        s.held.push("t".into());
        let evs: Vec<Event> = (0..50_000i64)
            .map(|i| Event { uid: format!("import-{i:06}@example"), title: format!("E{i}"), start: i * 3600, end: i * 3600 + 60, ..Default::default() })
            .collect();
        let t0 = std::time::Instant::now();
        assert_eq!(s.merge(0, evs.clone()), 50_000);
        // the same file again (changed titles) replaces, in place
        let again: Vec<Event> = evs.into_iter().map(|e| Event { title: format!("{} bis", e.title), ..e }).collect();
        assert_eq!(s.merge(0, again), 50_000);
        let took = t0.elapsed();
        assert_eq!(s.events[0].len(), 50_000);
        assert_eq!(s.events[0][123].title, "E123 bis");
        // inside one file, the last copy wins
        let dup = |t: &str| Event { uid: "same".into(), title: t.into(), ..Default::default() };
        s.merge(0, vec![dup("first"), dup("second")]);
        assert_eq!(s.events[0].len(), 50_001);
        assert_eq!(s.events[0][50_000].title, "second");
        assert!(took < std::time::Duration::from_millis(1500), "two merges of 50 000 events took {took:?}");
    }

    /// W2e: "all events" saved as all-day (or timed), or with another rule, drops the changed occurrences that no
    /// longer name one of the series' occurrences (as the big calendar services do); the same rule moved keeps them.
    #[test]
    fn a_series_given_another_form_drops_the_changes_that_no_longer_match() {
        tz::set_local_for_test(paris());
        let (from, to) = (Date::new(2026, 11, 1), Date::new(2026, 12, 1));
        let base = || {
            let mut s = store_with(vec![ev("Yoga", Wall::new(Date::new(2026, 11, 2), 18, 0, 0), 60, Some("FREQ=WEEKLY"))]);
            let occ = s.occurrences(tz::day_start(&paris(), from), tz::day_start(&paris(), to));
            for (k, name) in [(1, "Yoga (room 2)"), (2, "Yoga (room 3)")] {
                let o = occ[k].clone();
                let changed = Event { title: name.into(), start: o.start, end: o.end, ..s.events[0][0].clone() };
                s.change_occurrence(0, 0, o.rid.unwrap(), changed);
            }
            let m = s.events[0][0].clone();
            (s, m)
        };
        // every other week: the 9th is no longer one of them, the 16th still is
        let (mut s, m) = base();
        s.save_series(0, 0, Event { rrule: RRule::parse("FREQ=WEEKLY;INTERVAL=2"), ..m.clone() }, m.start);
        assert_eq!(shown(&s, from, to), ["Yoga 11/02 18h", "Yoga (room 3) 11/16 18h", "Yoga 11/30 18h"]);
        assert_eq!(s.events[0].len(), 2);
        // all-day: no changed hour names a day any more
        let (mut s, m) = base();
        let day = Date::new(2026, 11, 2).days() * DAY;
        s.save_series(0, 0, Event { all_day: true, tzid: String::new(), start: day, end: day + DAY, ..m.clone() }, m.start);
        assert_eq!(shown(&s, from, to), ["Yoga 11/02 00h", "Yoga 11/09 00h", "Yoga 11/16 00h", "Yoga 11/23 00h", "Yoga 11/30 00h"]);
        assert_eq!(s.events[0].len(), 1);
        // the same rule one hour later: the changes move with it
        let (mut s, m) = base();
        s.save_series(0, 0, Event { start: m.start + 3600, end: m.end + 3600, ..m.clone() }, m.start);
        assert_eq!(shown(&s, from, to), ["Yoga 11/02 19h", "Yoga (room 2) 11/09 19h", "Yoga (room 3) 11/16 19h", "Yoga 11/23 19h", "Yoga 11/30 19h"]);
    }

    #[test]
    fn all_day_and_hidden() {
        let day = Date::new(2026, 11, 11).days() * DAY;
        let mut s = store_with(vec![Event { uid: "h".into(), title: "Holiday".into(), all_day: true, start: day, end: day + DAY, ..Default::default() }]);
        let local = Zone::local();
        let from = tz::day_start(&local, Date::new(2026, 11, 11));
        let occ = s.occurrences(from, from + DAY);
        assert_eq!(occ.len(), 1);
        assert_eq!(occ[0].start, from);
        assert!(s.occurrences(from + DAY, from + 2 * DAY).is_empty());
        s.cals[0].visible = false;
        assert!(s.occurrences(from, from + DAY).is_empty());
    }

    #[test]
    fn urls() {
        assert_eq!(normalize_url("webcal://example.com/a.ics"), "https://example.com/a.ics");
        assert_eq!(normalize_url("example.com/a.ics"), "https://example.com/a.ics");
        assert_eq!(normalize_url(" http://x/y "), "http://x/y");
    }
}
