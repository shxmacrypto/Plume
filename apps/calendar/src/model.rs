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
    /// Lines of its file this program does not model (attendees, categories, X- lines, alarms it cannot ring...),
    /// unfolded, written back as they came (`ics::write_event`).
    pub extra: Vec<String>,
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
    /// A subscription never downloaded yet: the first download gives it its name and its color.
    pub fresh: bool,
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
            fresh: false,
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

/// What a delete took away from a calendar (named by its id), for Undo: the events removed, and the occurrence it
/// marked as removed from a series (UID, start).
#[derive(Clone, Debug, PartialEq)]
pub struct Removed {
    pub cal: String,
    pub events: Vec<Event>,
    pub exdate: Option<(String, i64)>,
}

/// What any other change did (move, edit, new event, this and the following ones): for each calendar, by its id, the
/// events that were there and are no more, and those that came instead.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Change {
    pub cals: Vec<(String, Vec<Event>, Vec<Event>)>,
}

/// What Undo has to undo.
#[derive(Clone, Debug, PartialEq)]
pub enum Undo {
    Delete(Removed),
    Change(Change),
}

/// The start `t` of an occurrence moved by `by` seconds on the wall clock of `zone` (a day is a day, whatever the
/// clocks do in between). `secs`: the series' time of day, for an occurrence that a clock change had pushed aside.
fn moved(zone: &Zone, t: i64, by: i64, secs: u32) -> i64 {
    let w = zone.to_wall(t);
    let usual = Wall { date: w.date, secs };
    let w = if zone.to_utc(usual) == t { usual } else { w };
    zone.to_utc(Wall::from_naive(w.naive() + by))
}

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
        // cut on the way: what is missing would look deleted (the last download stays, it is tried again later)
        if !text.contains("END:VCALENDAR") {
            return Err("incomplete".into());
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
        return std::env::temp_dir().join("plume-calendar-tests").join(std::process::id().to_string());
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
    /// What could not be written (disk full, file held by another program): the calendars, by id, and their list. Tried
    /// again by [`Store::retry`].
    pub unsaved: Vec<String>,
    pub list_unsaved: bool,
    /// Event files of removed calendars, deleted once the list without them is on disk.
    pub doomed: Vec<PathBuf>,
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
    // on the disk itself before it takes the place of the good one: a power cut must not leave an empty file
    let written = std::fs::File::create(&tmp).and_then(|mut f| {
        std::io::Write::write_all(&mut f, bytes)?;
        f.sync_all()
    });
    if written.is_ok() && std::fs::rename(&tmp, path).is_ok() {
        return true;
    }
    let _ = std::fs::remove_file(&tmp);
    false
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
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                // (event files without their list: the list was lost, not the calendars)
                lost = s.event_files().next().is_some();
                Some(Vec::new())
            }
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
            let mut files: Vec<PathBuf> = s.event_files().collect();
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

    fn event_files(&self) -> impl Iterator<Item = PathBuf> {
        std::fs::read_dir(self.root().join("events")).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "ics"))
    }

    /// The text of a calendar's events ("" when it has none yet). Unreadable, or not a calendar at all: moved aside,
    /// or held.
    fn read_events(&mut self, id: &str) -> String {
        let path = self.events_file(id);
        match read_patiently(&path) {
            Ok(b) if b.is_empty() || holds_calendar(&b) => String::from_utf8_lossy(&b).into_owned(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            _ => {
                if keep_aside(&path).is_none() {
                    self.held.push(id.to_string());
                }
                String::new()
            }
        }
    }

    /// Writes the list of calendars. False: it is not on disk, and is tried again (`retry`).
    pub fn save_list(&mut self) -> bool {
        if self.hold_list {
            let list = self.cals_file();
            self.hold_list = list.exists() && keep_aside(&list).is_none();
        }
        let ok = !self.hold_list && serde_json::to_vec_pretty(&self.cals).is_ok_and(|b| write_atomic(&self.cals_file(), &b));
        self.list_unsaved = !ok;
        if ok {
            for f in std::mem::take(&mut self.doomed) {
                let _ = std::fs::remove_file(f);
            }
        }
        ok
    }

    /// Writes a calendar's events. False: they are not on disk, and are tried again (`retry`).
    pub fn save_cal(&mut self, i: usize) -> bool {
        let Some(id) = self.cals.get(i).map(|c| c.id.clone()) else { return true };
        let ok = self.release(i) && {
            let c = &self.cals[i];
            write_atomic(&self.events_file(&id), ics::write(&c.name, Some(&c.color), &self.events[i]).as_bytes())
        };
        self.unsaved.retain(|x| *x != id);
        if !ok {
            self.unsaved.push(id);
        }
        ok
    }

    /// A calendar whose file could not be read at the start may be written again: once its events are read, or the file
    /// is out of the way.
    fn release(&mut self, i: usize) -> bool {
        let id = self.cals[i].id.clone();
        if !self.held.contains(&id) {
            return true;
        }
        let path = self.events_file(&id);
        let free = match std::fs::read(&path) {
            Ok(b) if holds_calendar(&b) => {
                let here: HashSet<(String, Option<i64>)> = self.events[i].iter().map(|e| (e.uid.clone(), e.recurrence_id)).collect();
                let old = ics::parse(&String::from_utf8_lossy(&b)).events;
                self.events[i].extend(old.into_iter().filter(|e| !here.contains(&(e.uid.clone(), e.recurrence_id))));
                self.touch();
                true
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
            _ => keep_aside(&path).is_some(),
        };
        if free {
            self.held.retain(|x| *x != id);
        }
        free
    }

    /// Something is not on disk.
    pub fn trouble(&self) -> bool {
        self.list_unsaved || !self.unsaved.is_empty()
    }

    /// Tries again to write what could not be. True: everything is on disk.
    pub fn retry(&mut self) -> bool {
        if self.list_unsaved {
            self.save_list();
        }
        for id in self.unsaved.clone() {
            match self.index(&id) {
                Some(i) => {
                    self.save_cal(i);
                }
                None => self.unsaved.retain(|x| *x != id),
            }
        }
        !self.trouble()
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
            fresh: url.is_some(),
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
        self.unsaved.retain(|x| *x != c.id);
        self.doomed.push(self.events_file(&c.id));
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
        // periods the series may walk in all (a few hundred milliseconds at most; real calendars use far less)
        self.occurrences_within(from, to, &mut 1_000_000, |_| true)
    }

    /// The same for the events that `wanted` keeps, for several looks that share one `budget` of periods.
    pub fn occurrences_within(&self, from: i64, to: i64, budget: &mut u32, wanted: impl Fn(&Event) -> bool) -> Vec<Occ> {
        let local = Zone::local();
        let mut out = Vec::new();
        // floating range for all-day dates
        let f_from = tz::date_at(&local, from).days() * DAY;
        let f_to = (tz::date_at(&local, to - 1).days() + 1) * DAY;
        for (ci, cal) in self.cals.iter().enumerate() {
            if !cal.visible {
                continue;
            }
            let evs = &self.events[ci];
            let overridden: HashSet<(&str, i64)> = evs.iter().filter_map(|e| e.recurrence_id.map(|r| (e.uid.as_str(), r))).collect();
            for (ei, e) in evs.iter().enumerate().filter(|(_, e)| wanted(e)) {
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
                            r.expand_within(zone.to_wall(e.start), &zone, dur, (a, b), 2_000, budget)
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

    /// Part of a series: it repeats, or it is a changed occurrence whose series is in this calendar (an invitation to a
    /// single occurrence comes without its series: it is then an event like any other).
    pub fn in_series(&self, cal: usize, ev: usize) -> bool {
        let e = &self.events[cal][ev];
        match e.recurrence_id {
            Some(_) => self.series_of(cal, &e.uid).is_some(),
            None => e.repeats(),
        }
    }

    /// Where the series `uid` is in this calendar (its own event, not a changed occurrence).
    pub fn series_of(&self, cal: usize, uid: &str) -> Option<usize> {
        self.events[cal].iter().position(|e| e.uid == uid && e.recurrence_id.is_none())
    }

    /// Replaces a single event by what the card holds; it may go to another calendar (`to`).
    pub fn replace_event(&mut self, cal: usize, ev: usize, mut new: Event, to: usize) {
        let old = self.events[cal][ev].clone();
        if old.recurrence_id.is_some() && new.rrule.is_some() && new.rrule != old.rrule {
            // an occurrence without its series, now repeating: a series of its own, that the other one never replaces
            (new.uid, new.recurrence_id) = (new_uid(), None);
        } else {
            (new.uid, new.recurrence_id) = (old.uid, old.recurrence_id);
        }
        // the lines of its file that the card does not show stay
        new.extra = old.extra;
        new.exdates = if new.rrule.is_some() { old.exdates } else { Vec::new() };
        // the same moments, written in the zone it was written in
        if new.all_day == old.all_day && new.rrule.is_none() {
            new.tzid = old.tzid;
        }
        if to != cal && !self.cals[to].read_only() {
            // there first: a cut in between leaves it twice, never nowhere
            self.merge(to, vec![new]);
            self.delete_event(cal, ev);
        } else {
            self.events[cal][ev] = new;
            self.save_cal(cal);
            self.touch();
        }
    }

    /// Removes one occurrence of a series (it becomes an exception). Returns what it takes away, for Undo.
    pub fn skip_occurrence(&mut self, cal: usize, ev: usize, rid: i64) -> Removed {
        let uid = self.events[cal][ev].uid.clone();
        let mut gone = Removed { cal: self.cals[cal].id.clone(), events: Vec::new(), exdate: None };
        let list = &mut self.events[cal];
        if list[ev].recurrence_id.is_some() {
            // a changed occurrence: remove it, and the series must not show the original either
            gone.events.push(list.remove(ev));
            if let Some(m) = list.iter_mut().find(|e| e.uid == uid && e.recurrence_id.is_none())
                && !m.exdates.contains(&rid)
            {
                m.exdates.push(rid);
                gone.exdate = Some((uid, rid));
            }
        } else if !list[ev].exdates.contains(&rid) {
            list[ev].exdates.push(rid);
            gone.exdate = Some((uid, rid));
        }
        self.save_cal(cal);
        self.touch();
        gone
    }

    /// Removes an event; a series goes with its changed occurrences. Returns what it takes away, for Undo.
    pub fn delete_event(&mut self, cal: usize, ev: usize) -> Removed {
        let e = self.events[cal].remove(ev);
        let mut events = Vec::new();
        if e.recurrence_id.is_none() && e.repeats() {
            let uid = e.uid.clone();
            let (gone, kept): (Vec<Event>, Vec<Event>) = std::mem::take(&mut self.events[cal]).into_iter().partition(|x| x.uid == uid);
            self.events[cal] = kept;
            events = gone;
        }
        events.insert(0, e);
        self.save_cal(cal);
        self.touch();
        Removed { cal: self.cals[cal].id.clone(), events, exdate: None }
    }

    /// Undo of a delete: puts back what it took away, in the calendar it was taken from (found by its id: a calendar
    /// removed since then gets nothing, and no other calendar is touched). Changes made in between stay. False: nothing
    /// to put back.
    pub fn restore(&mut self, r: Removed) -> bool {
        let Some(i) = self.index(&r.cal) else { return false };
        let mut changed = false;
        if let Some((uid, rid)) = &r.exdate
            && let Some(m) = self.events[i].iter_mut().find(|e| e.uid == *uid && e.recurrence_id.is_none())
            && let Some(k) = m.exdates.iter().position(|x| x == rid)
        {
            m.exdates.remove(k);
            changed = true;
        }
        for e in r.events {
            // an event of the same UID and occurrence made in between wins
            if !self.events[i].iter().any(|x| x.uid == e.uid && x.recurrence_id == e.recurrence_id) {
                self.events[i].push(e);
                changed = true;
            }
        }
        if changed {
            self.save_cal(i);
            self.touch();
        }
        changed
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
        // the card knows nothing of the lines kept from the file: those of this occurrence, else of its series
        if new.extra.is_empty() {
            new.extra = match list.iter().find(|x| x.uid == new.uid && x.recurrence_id == Some(rid)) {
                Some(old) => old.extra.clone(),
                None => list[ev].extra.iter().filter(|l| !crate::ics::names_a_rule(l)).cloned().collect(),
            };
        }
        match list.iter().position(|x| x.uid == new.uid && x.recurrence_id == Some(rid)) {
            Some(k) => list[k] = new,
            None => list.push(new),
        }
        self.save_cal(cal);
        self.touch();
    }

    /// Moves a whole series by `by` seconds on its wall clock, and makes it `longer` seconds longer: the days of its
    /// rule, its exceptions, its end (UNTIL) and its changed occurrences follow.
    pub fn shift_series(&mut self, cal: usize, ev: usize, by: i64, longer: i64) {
        let e = &mut self.events[cal][ev];
        let zone = e.zone();
        let w0 = zone.to_wall(e.start);
        let w1 = Wall::from_naive(w0.naive() + by);
        let least = if e.all_day { DAY } else { 0 };
        let dur = (e.end - e.start + longer).max(least);
        let go = |t: i64| moved(&zone, t, by, w0.secs);
        let mut reformed = false;
        if by != 0 {
            e.start = go(e.start);
            for x in e.exdates.iter_mut().chain(e.rdates.iter_mut()) {
                *x = go(*x);
            }
            if let Some(r) = e.rrule.as_mut() {
                let mut new = r.moved(w0.date, w1.date);
                reformed = new != *r;
                // the last occurrence moves too: the end it was written against moves with it
                new.until = r.until.map(|u| match u {
                    Until::Utc(t) => Until::Utc(zone.to_utc(Wall::from_naive(zone.to_wall(t).naive() + by))),
                    Until::Local(w) => Until::Local(Wall::from_naive(w.naive() + by)),
                    Until::Date(d) => Until::Date(d.add_days(w1.date.days() - w0.date.days())),
                });
                *r = new;
            }
        }
        e.end = e.start + dur;
        e.stamp = tz::now();
        let uid = e.uid.clone();
        self.shift_overrides(cal, &uid, &zone, by, w0.secs);
        if reformed {
            self.drop_unmatched_overrides(cal, &uid);
        }
        self.save_cal(cal);
        self.touch();
    }

    /// "All events" of a series saved from the editor: `ev` was built for the occurrence that started at `occ_start`
    /// (store terms); the series moves by as much, on the wall clock, and takes its new details. `keep_days`: the person
    /// did not touch the days it repeats on, they are the series' own, moved with it. Returns where the series is now:
    /// the changed occurrences that go may have been before it.
    pub fn save_series(&mut self, cal: usize, master: usize, mut ev: Event, occ_start: i64, keep_days: bool) -> usize {
        let m = self.events[cal][master].clone();
        let dur = ev.end - ev.start;
        let local = Zone::local();
        let wall = |t: i64, all_day: bool| if all_day { Wall::from_naive(t) } else { local.to_wall(t) };
        let (was, is) = (wall(occ_start, m.all_day), wall(ev.start, ev.all_day));
        let by = is.naive() - was.naive();
        ev.uid = m.uid.clone();
        ev.recurrence_id = None;
        if ev.extra.is_empty() {
            ev.extra = m.extra.clone();
        }
        let same_form = ev.all_day == m.all_day;
        if same_form {
            // it goes on following the clocks of its own country, unless its days were chosen on this PC's calendar
            if keep_days || ev.rrule.is_none() {
                ev.tzid = m.tzid.clone();
            }
            let zone = ev.zone();
            let w0 = zone.to_wall(m.start);
            let go = |t: i64| moved(&zone, t, by, w0.secs);
            ev.start = go(m.start);
            ev.exdates = m.exdates.iter().map(|&x| go(x)).collect();
            ev.rdates = m.rdates.iter().map(|&x| go(x)).collect();
            if keep_days && let (Some(r), Some(old)) = (ev.rrule.as_mut(), &m.rrule) {
                let days = old.moved(w0.date, Wall::from_naive(w0.naive() + by).date);
                *r = RRule { interval: r.interval, count: r.count, until: r.until, ..days };
            }
        } else {
            // dates where there were times, or the other way round: each day stays that day
            let days = is.date.days() - was.date.days();
            let go = |t: i64| {
                let date = wall(t, m.all_day).date.add_days(days);
                if ev.all_day { date.days() * DAY } else { local.to_utc(Wall { date, secs: is.secs }) }
            };
            (ev.start, ev.exdates, ev.rdates) = (go(m.start), m.exdates.iter().map(|&x| go(x)).collect(), m.rdates.iter().map(|&x| go(x)).collect());
            if keep_days && let (Some(r), Some(old)) = (ev.rrule.as_mut(), &m.rrule) {
                let first = wall(m.start, m.all_day).date;
                *r = RRule { interval: r.interval, count: r.count, until: r.until, ..old.moved(first, first.add_days(days)) };
            }
        }
        ev.end = ev.start + dur;
        // the editor knows nothing of RDATE: the added dates stay, unless the series stops repeating by its rule
        if m.rrule.is_some() && ev.rrule.is_none() {
            ev.rdates.clear();
        }
        if !ev.repeats() {
            ev.exdates.clear();
        }
        // made all-day or timed, or given another rule: the changed occurrences that no longer name one of its
        // occurrences go (as the big calendar services do), instead of staying as events that replace nothing
        let reformed = !same_form || ev.rrule != m.rrule;
        if !ev.repeats() || !same_form {
            // no more repeating, or dates where there were times (or the other way round): none can match
            self.events[cal].retain(|e| e.uid != m.uid || e.recurrence_id.is_none());
        } else {
            // they move with the series and keep replacing their occurrence
            let zone = ev.zone();
            self.shift_overrides(cal, &m.uid, &zone, by, zone.to_wall(m.start).secs);
        }
        match self.series_of(cal, &m.uid) {
            Some(k) => self.events[cal][k] = ev,
            None => self.events[cal].push(ev),
        }
        if reformed {
            self.drop_unmatched_overrides(cal, &m.uid);
        }
        self.save_cal(cal);
        self.touch();
        self.series_of(cal, &m.uid).unwrap_or(master)
    }

    /// "This and the following ones": the series ends before its occurrence `rid`, and a new one like it starts there
    /// (its exceptions and changed occurrences from then on go with it). Returns the new series; None when nothing of
    /// the series comes before `rid`: the following ones are all of them.
    pub fn split_series(&mut self, cal: usize, master: usize, rid: i64) -> Option<usize> {
        let m = self.events[cal][master].clone();
        let zone = m.zone();
        let first = zone.to_wall(m.start);
        let dur = (m.end - m.start).max(0);
        let mut budget: u32 = 1_000_000;
        // the occurrences before the cut (an instant each: they are told apart by their start)
        let before: Vec<i64> = match &m.rrule {
            Some(r) => r.expand_within(first, &zone, 0, (m.start, rid), usize::MAX, &mut budget),
            None => vec![m.start].into_iter().filter(|&s| s < rid).collect(),
        };
        let uid = m.uid.clone();
        let shown = before.iter().chain(m.rdates.iter().filter(|&&s| s < rid)).any(|s| !m.exdates.contains(s))
            || self.events[cal].iter().any(|e| e.uid == uid && e.recurrence_id.is_some_and(|r| r < rid));
        if !shown {
            return None;
        }
        // the first date of the rule from the cut on: the cut itself, unless it is a date added by hand (RDATE)
        let next = m.rrule.as_ref().and_then(|r| {
            let far = rid.saturating_add(200 * 366 * DAY);
            r.expand_within(first, &zone, 0, (rid, far), 1, &mut budget).first().copied()
        });
        let mut new = Event { uid: new_uid(), stamp: tz::now(), ..m.clone() };
        new.start = next.unwrap_or(rid);
        new.end = new.start + dur;
        if next.is_none() {
            new.rrule = None;
        }
        if let Some(r) = new.rrule.as_mut() {
            r.count = r.count.map(|c| c.saturating_sub(before.len() as u32).max(1));
        }
        new.exdates.retain(|&x| x >= rid);
        new.rdates.retain(|&x| x >= rid && x != new.start);
        let old = &mut self.events[cal][master];
        old.exdates.retain(|&x| x < rid);
        old.rdates.retain(|&x| x < rid);
        old.stamp = tz::now();
        if let Some(r) = old.rrule.as_mut() {
            r.count = None;
            r.until = Some(if m.all_day { Until::Date(Date::from_days(rid.div_euclid(DAY) - 1)) } else { Until::Utc(rid - 1) });
        }
        for e in self.events[cal].iter_mut().filter(|e| e.uid == uid && e.recurrence_id.is_some_and(|r| r >= rid)) {
            e.uid = new.uid.clone();
        }
        self.events[cal].push(new);
        self.save_cal(cal);
        self.touch();
        Some(self.events[cal].len() - 1)
    }

    /// Moves an event to another calendar, a series with its changed occurrences. Returns where it is there.
    pub fn send_to(&mut self, cal: usize, ev: usize, to: usize) -> usize {
        let uid = self.events[cal][ev].uid.clone();
        let (gone, kept): (Vec<Event>, Vec<Event>) = std::mem::take(&mut self.events[cal]).into_iter().partition(|x| x.uid == uid);
        self.events[cal] = kept;
        // written there first: a cut in between leaves it twice, never nowhere
        self.merge(to, gone);
        self.save_cal(cal);
        self.touch();
        self.series_of(to, &uid).unwrap_or(0)
    }

    /// What changed in calendars since `before` (their ids and events then), for Undo.
    pub fn changes_since(&self, before: Vec<(String, Vec<Event>)>) -> Change {
        fn group(evs: &[Event]) -> HashMap<(&str, Option<i64>), Vec<&Event>> {
            let mut m: HashMap<(&str, Option<i64>), Vec<&Event>> = HashMap::with_capacity(evs.len());
            for e in evs {
                m.entry((e.uid.as_str(), e.recurrence_id)).or_default().push(e);
            }
            m
        }
        let mut out = Change::default();
        for (id, old) in before {
            let now: &[Event] = self.index(&id).map_or(&[], |i| &self.events[i]);
            let (was, is) = (group(&old), group(now));
            let gone: Vec<Event> = was.iter().filter(|(k, v)| is.get(*k) != Some(*v)).flat_map(|(_, v)| v.iter().map(|e| (*e).clone())).collect();
            let come: Vec<Event> = is.iter().filter(|(k, v)| was.get(*k) != Some(*v)).flat_map(|(_, v)| v.iter().map(|e| (*e).clone())).collect();
            if !gone.is_empty() || !come.is_empty() {
                out.cals.push((id, gone, come));
            }
        }
        out
    }

    /// The events of these calendars as they are, for `changes_since`.
    pub fn picture(&self, cals: &[usize]) -> Vec<(String, Vec<Event>)> {
        let mut out: Vec<(String, Vec<Event>)> = Vec::new();
        for &i in cals {
            if let (Some(c), Some(e)) = (self.cals.get(i), self.events.get(i))
                && !out.iter().any(|x| x.0 == c.id)
            {
                out.push((c.id.clone(), e.clone()));
            }
        }
        out
    }

    /// Where an event is now: calendar and place in it (`guess`: where it was).
    pub fn find(&self, cal: &str, uid: &str, rid: Option<i64>, guess: (usize, usize)) -> Option<(usize, usize)> {
        let is = |e: &Event| e.uid == uid && e.recurrence_id == rid;
        if self.cals.get(guess.0).is_some_and(|c| c.id == cal) && self.events[guess.0].get(guess.1).is_some_and(is) {
            return Some(guess);
        }
        let i = self.index(cal)?;
        self.events[i].iter().position(is).map(|k| (i, k))
    }

    /// The events of the visible calendars that hold every word of `text` in their title, place or notes (capitals and
    /// accents do not matter), one line for a series: its next occurrence, else its last one. Those to come first, from
    /// the nearest, then those that are over, from the latest; and how many are to come.
    pub fn search(&self, text: &str, now: i64) -> (Vec<Occ>, usize) {
        let words: Vec<String> = fold(text).split_whitespace().map(String::from).collect();
        if words.is_empty() {
            return (Vec::new(), 0);
        }
        // the events alone, and the series with their changed occurrences, each with its place in this store
        let part = || Store { cals: self.cals.clone(), events: vec![Vec::new(); self.cals.len()], ..Default::default() };
        let (mut alone, mut series) = (part(), part());
        let (mut at_alone, mut at_series) = (vec![Vec::new(); self.cals.len()], vec![Vec::new(); self.cals.len()]);
        for (ci, evs) in self.events.iter().enumerate().filter(|(ci, _)| self.cals[*ci].visible) {
            let hit: Vec<bool> = evs
                .iter()
                .map(|e| {
                    let all = fold(&format!("{}\n{}\n{}", e.title, e.location, e.notes));
                    words.iter().all(|w| all.contains(w.as_str()))
                })
                .collect();
            let whole: HashSet<&str> =
                evs.iter().zip(&hit).filter(|(e, h)| **h && e.recurrence_id.is_none() && e.repeats()).map(|(e, _)| e.uid.as_str()).collect();
            for (k, e) in evs.iter().enumerate() {
                if whole.contains(e.uid.as_str()) {
                    series.events[ci].push(e.clone());
                    at_series[ci].push(k);
                } else if hit[k] {
                    alone.events[ci].push(e.clone());
                    at_alone[ci].push(k);
                }
            }
        }
        const YEAR: i64 = 366 * DAY;
        let mut ahead: Vec<Occ> = Vec::new();
        let mut over: Vec<Occ> = Vec::new();
        for mut o in alone.occurrences(now - 300 * YEAR, now + 300 * YEAR) {
            o.ev = at_alone[o.cal][o.ev];
            if o.end > now { ahead.push(o) } else { over.push(o) }
        }
        let mut left: HashSet<(usize, String)> = series.events.iter().enumerate().flat_map(|(c, l)| l.iter().map(move |e| (c, e.uid.clone()))).collect();
        let mut look = |from: i64, to: i64, next: bool| {
            if left.is_empty() {
                return;
            }
            let mut list = series.occurrences(from, to);
            list.retain(|o| (o.end > now) == next);
            list.sort_by_key(|o| if next { o.start } else { -o.start });
            for mut o in list {
                if left.remove(&(o.cal, series.events[o.cal][o.ev].uid.clone())) {
                    o.ev = at_series[o.cal][o.ev];
                    if next { ahead.push(o) } else { over.push(o) }
                }
            }
        };
        look(now, now + YEAR, true);
        look(now + YEAR, now + 30 * YEAR, true);
        for (a, b) in [(1, 0), (3, 1), (8, 3), (20, 8), (60, 20)] {
            look(now - a * YEAR, now - b * YEAR, false);
        }
        ahead.sort_by_key(|o| o.start);
        over.sort_by_key(|o| -o.start);
        let n = ahead.len();
        ahead.extend(over);
        ahead.truncate(500);
        let n = n.min(ahead.len());
        (ahead, n)
    }

    /// Undo of a change: the events that came go, those that went come back; everything else stays as it is now.
    pub fn undo_change(&mut self, c: Change) -> bool {
        let mut changed = false;
        for (id, gone, come) in c.cals {
            let Some(i) = self.index(&id) else { continue };
            let names: HashSet<(String, Option<i64>)> = come.iter().chain(&gone).map(|e| (e.uid.clone(), e.recurrence_id)).collect();
            self.events[i].retain(|e| !names.contains(&(e.uid.clone(), e.recurrence_id)));
            self.events[i].extend(gone);
            self.save_cal(i);
            changed = true;
        }
        self.touch();
        changed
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

    /// The changed occurrences of series `uid` move with it (by `by` seconds on the wall clock of `zone`), and keep
    /// naming the occurrence they replace (else the original would show again next to them).
    fn shift_overrides(&mut self, cal: usize, uid: &str, zone: &Zone, by: i64, secs: u32) {
        if by == 0 {
            return;
        }
        for x in self.events[cal].iter_mut().filter(|x| x.uid == uid && x.recurrence_id.is_some()) {
            x.recurrence_id = x.recurrence_id.map(|r| moved(zone, r, by, secs));
            let dur = x.end - x.start;
            // (one made all-day in a timed series, or the reverse, moves on its own clock)
            x.start = moved(&x.zone(), x.start, by, secs);
            if x.all_day {
                x.start = x.start.div_euclid(DAY) * DAY;
            }
            x.end = x.start + dur;
        }
    }
}

/// Lower case and without accents, to compare what is searched.
pub fn fold(s: &str) -> String {
    use windows::Win32::Globalization::{FoldStringW, MAP_COMPOSITE, MAP_FOLDCZONE};
    let low = s.to_lowercase();
    if low.is_ascii() {
        return low;
    }
    let mut out: Vec<u16> = low.encode_utf16().collect();
    for flags in [MAP_FOLDCZONE, MAP_COMPOSITE] {
        let n = unsafe { FoldStringW(flags, &out, None) };
        let mut b = vec![0u16; n.max(0) as usize];
        if n > 0 && unsafe { FoldStringW(flags, &out, Some(&mut b)) } > 0 {
            out = b;
        }
    }
    String::from_utf16_lossy(&out).chars().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).collect()
}

/// The bytes of a calendar file (a file full of zeros, left by a power cut, is not one).
fn holds_calendar(b: &[u8]) -> bool {
    b.windows(15).any(|w| w == b"BEGIN:VCALENDAR")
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

    /// Undo puts back what its delete took, in that calendar only (found by id), and keeps what changed in between.
    #[test]
    fn undo_puts_back_only_what_the_delete_took() {
        let dir = std::env::temp_dir().join(format!("plume-calendar-test-undo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = Store { dir: Some(dir.clone()), ..Default::default() };
        let day = Date::new(2026, 11, 11).days() * DAY;
        let one = |uid: &str| Event { uid: uid.into(), title: uid.into(), all_day: true, start: day, end: day + DAY, ..Default::default() };
        let (a, b, c) = (s.add_calendar("A", None), s.add_calendar("B", None), s.add_calendar("C", None));
        s.merge(a, vec![one("a1")]);
        s.merge(b, vec![one("b1"), one("b2")]);
        s.merge(c, vec![one("c1")]);
        // a delete in B, then B changes, then A goes away: B's indices move
        let gone = s.delete_event(b, 0);
        s.merge(b, vec![one("b3")]);
        s.events[b][0].title = "b2 renamed".into();
        s.remove_calendar(a);
        assert!(s.restore(gone));
        let titles = |s: &Store, i: usize| s.events[i].iter().map(|e| e.title.clone()).collect::<Vec<_>>();
        assert_eq!(titles(&s, s.index(&s.cals[0].id).unwrap()), ["b2 renamed", "b3", "b1"]);
        assert_eq!(titles(&s, 1), ["c1"], "another calendar was touched");
        // the calendar of a delete removed since: nothing anywhere
        let gone = s.delete_event(1, 0);
        let id = s.cals[1].id.clone();
        s.remove_calendar(1);
        assert!(s.index(&id).is_none() && !s.restore(gone));
        assert_eq!(titles(&s, 0), ["b2 renamed", "b3", "b1"]);
        // one occurrence of a series: its EXDATE goes away again, the rest of the series stays as changed
        let mut series = one("s");
        series.rrule = RRule::parse("FREQ=DAILY");
        s.merge(0, vec![series]);
        let k = s.events[0].len() - 1;
        let gone = s.skip_occurrence(0, k, day + DAY);
        s.events[0][k].title = "series renamed".into();
        assert!(s.restore(gone));
        assert!(s.events[0][k].exdates.is_empty() && s.events[0][k].title == "series renamed");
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
        s.shift_series(0, 0, 3600, 0);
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
        s.shift_series(0, 0, 3600, 0);
        assert_eq!(s.occurrences(from, to).len(), 4, "one hour later");
        s.shift_series(0, 0, 2 * DAY, 0);
        assert_eq!(s.occurrences(from, to).len(), 4, "two days later");
        // a wall-clock end: daily at 18:00 until Thursday 5 November 18:00
        let mut s = store_with(vec![ev("Daily", Wall::new(Date::new(2026, 11, 2), 18, 0, 0), 30, Some("FREQ=DAILY;UNTIL=20261105T180000"))]);
        assert_eq!(s.occurrences(from, to).len(), 4);
        s.shift_series(0, 0, 1800, 0);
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
        s.shift_series(0, 0, DAY, 0);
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
        s.save_series(0, mi, edited, m.start, true);
        assert_eq!(shown(&s, from, to), ["Choir 11/02 19h", "Choir (hall) 11/05 21h", "Choir 11/09 19h", "Choir 11/25 19h", "Choir 11/27 19h"]);
    }

    /// W2d: importing a big file merges at once (by UID and occurrence), not one search per event.
    #[test]
    fn a_big_import_is_merged_at_once() {
        let mut s = store_with(Vec::new());
        s.dir = Some(temp("import"));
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
        // (a search of the whole list for each event took more than a minute)
        assert!(took < std::time::Duration::from_secs(15), "two merges of 50 000 events took {took:?}");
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
        s.save_series(0, 0, Event { rrule: RRule::parse("FREQ=WEEKLY;INTERVAL=2"), ..m.clone() }, m.start, false);
        assert_eq!(shown(&s, from, to), ["Yoga 11/02 18h", "Yoga (room 3) 11/16 18h", "Yoga 11/30 18h"]);
        assert_eq!(s.events[0].len(), 2);
        // all-day: no changed hour names a day any more
        let (mut s, m) = base();
        let day = Date::new(2026, 11, 2).days() * DAY;
        s.save_series(0, 0, Event { all_day: true, tzid: String::new(), start: day, end: day + DAY, ..m.clone() }, m.start, true);
        assert_eq!(shown(&s, from, to), ["Yoga 11/02 00h", "Yoga 11/09 00h", "Yoga 11/16 00h", "Yoga 11/23 00h", "Yoga 11/30 00h"]);
        assert_eq!(s.events[0].len(), 1);
        // the same rule one hour later: the changes move with it
        let (mut s, m) = base();
        s.save_series(0, 0, Event { start: m.start + 3600, end: m.end + 3600, ..m.clone() }, m.start, true);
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

    /// One calendar with this series, 09:00 to 10:00 on the clock of `tz`; the PC is in `pc`.
    fn series(pc: &str, tz: &str, first: Date, rule: &str) -> Store {
        tz::set_local_for_test(Zone::find(pc).unwrap());
        let z = Zone::find(tz).unwrap();
        let start = z.to_utc(Wall::new(first, 9, 0, 0));
        let e = Event { uid: "s".into(), title: "S".into(), start, end: start + 3600, tzid: z.tzid(), rrule: RRule::parse(rule), ..Default::default() };
        let mut s = store_with(vec![e]);
        s.dir = Some(temp("series"));
        s
    }

    fn temp(name: &str) -> PathBuf {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let mine = data_dir();
        if n == 0 {
            // what the runs before this one left (one of now may still be going)
            let old = |e: &std::fs::DirEntry| e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|t| t.as_secs() > 3600);
            for e in mine.parent().and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten().filter(old) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
        let _ = std::fs::create_dir_all(&mine);
        mine.join(format!("{name}-{n}"))
    }

    /// The wall-clock times (in `tz`) of a year of occurrences: the hours seen, and the dates.
    fn year(s: &Store, tz: &str, from: Date) -> (Vec<u32>, Vec<Date>) {
        let z = Zone::find(tz).unwrap();
        let occ = s.occurrences(tz::day_start(&Zone::local(), from), tz::day_start(&Zone::local(), from.add_days(370)));
        let mut hours: Vec<u32> = occ.iter().map(|o| z.to_wall(o.start).secs / 60).collect();
        hours.sort_unstable();
        hours.dedup();
        let mut dates: Vec<Date> = occ.iter().map(|o| z.to_wall(o.start).date).collect();
        dates.sort_unstable();
        (hours, dates)
    }

    /// "All events" of a move, in many countries: the series stays at one hour all year, its days move with it, its
    /// exceptions still remove their day, from an occurrence of summer or of winter.
    #[test]
    fn a_moved_series_keeps_its_hour_all_year() {
        let first = Date::new(2026, 1, 5); // a Monday
        for tz in ["Europe/Paris", "Europe/Sofia", "Europe/Riga", "America/New_York", "Australia/Hobart", "Pacific/Auckland", "America/Santiago", "Asia/Tokyo"]
        {
            for (days, hours) in [(1i64, 0i64), (0, 2), (-1, 3), (3, -1), (8, 0)] {
                let mut s = series(tz, tz, first, "FREQ=WEEKLY;BYDAY=MO");
                let z = Zone::find(tz).unwrap();
                for w in [10, 30] {
                    s.events[0][0].exdates.push(z.to_utc(Wall::new(first.add_days(7 * w), 9, 0, 0)));
                }
                let (_, was) = year(&s, tz, first);
                // seen on screen: from Monday 9:00 to another day, another hour
                s.shift_series(0, 0, days * DAY + hours * 3600, 0);
                let to = first.add_days(days);
                let (h, is) = year(&s, tz, first.add_days(days));
                assert_eq!(h, [(9 + hours) as u32 * 60], "{tz} {days} {hours}");
                let want: Vec<Date> = was.iter().map(|d| d.add_days(days)).collect();
                let n = want.len().min(is.len());
                assert!(n >= 49 && is[..n] == want[..n], "{tz} {days} {hours} from {to:?}");
            }
        }
    }

    /// The same for a changed occurrence: it goes on replacing its own, across a change of clocks.
    #[test]
    fn a_changed_occurrence_follows_its_series_across_the_clocks() {
        for (tz, week) in [("Europe/Paris", 20), ("Australia/Hobart", 20), ("America/New_York", 15)] {
            let first = Date::new(2026, 1, 5);
            let mut s = series(tz, tz, first, "FREQ=WEEKLY");
            let z = Zone::find(tz).unwrap();
            let rid = z.to_utc(Wall::new(first.add_days(7 * week), 9, 0, 0));
            let other = Event { title: "Other".into(), start: rid + 7200, end: rid + 9000, ..s.events[0][0].clone() };
            s.change_occurrence(0, 0, rid, other);
            let (_, was) = year(&s, tz, first);
            s.shift_series(0, 0, DAY + 1800, 0);
            let (h, is) = year(&s, tz, first);
            assert_eq!((was.len(), h), (is.len(), vec![9 * 60 + 30, 11 * 60 + 30]), "{tz}");
        }
    }

    /// An event over the night the clocks change keeps its length when its series is moved.
    #[test]
    fn moving_does_not_change_the_length() {
        let mut s = series("Europe/Paris", "Europe/Paris", Date::new(2026, 3, 1), "FREQ=DAILY");
        s.events[0][0].end = s.events[0][0].start + 8 * 3600;
        s.shift_series(0, 0, 14 * 3600, 0);
        assert_eq!(s.events[0][0].end - s.events[0][0].start, 8 * 3600);
        s.shift_series(0, 0, 0, 1800);
        assert_eq!(s.events[0][0].end - s.events[0][0].start, 8 * 3600 + 1800);
    }

    /// A series written in New York and seen in Paris: moved an hour later there, it still follows New York's clocks.
    #[test]
    fn a_series_of_another_country_keeps_its_clocks() {
        let first = Date::new(2026, 1, 6);
        let mut s = series("Europe/Paris", "America/New_York", first, "FREQ=WEEKLY;BYDAY=TU");
        let m = s.events[0][0].clone();
        let ev = Event { title: "New name".into(), start: m.start + 3600, end: m.end + 3600, tzid: "Europe/Paris".into(), ..m.clone() };
        s.save_series(0, 0, ev, m.start, true);
        assert_eq!((s.events[0][0].tzid.as_str(), s.events[0][0].title.as_str()), ("America/New_York", "New name"));
        let (h, d) = year(&s, "America/New_York", first);
        assert!(h == [600] && d.iter().all(|d| d.weekday() == 1), "{h:?}");
    }

    /// A series made all-day, and back: whole days, the same ones.
    #[test]
    fn a_series_made_all_day_keeps_its_days() {
        let first = Date::new(2026, 1, 5);
        let mut s = series("Europe/Paris", "Europe/Paris", first, "FREQ=WEEKLY;BYDAY=MO");
        let m = s.events[0][0].clone();
        // from the card opened on the occurrence of 6 July (summer)
        let summer = Date::new(2026, 7, 6);
        let day = summer.days() * DAY;
        let occ = Zone::local().to_utc(Wall::new(summer, 9, 0, 0));
        s.save_series(0, 0, Event { all_day: true, tzid: String::new(), start: day, end: day + DAY, ..m.clone() }, occ, true);
        let e = s.events[0][0].clone();
        assert_eq!((e.start, e.end), (first.days() * DAY, first.days() * DAY + DAY));
        assert!(year(&s, "Europe/Paris", first).1.iter().all(|d| d.weekday() == 0));
        s.save_series(0, 0, Event { all_day: false, tzid: "Europe/Paris".into(), start: occ, end: occ + 3600, ..e }, day, true);
        assert_eq!((s.events[0][0].start, s.events[0][0].end), (m.start, m.end));
        assert_eq!(year(&s, "Europe/Paris", first).0, [540]);
    }

    /// "This and the following": two series that show exactly what the one showed; its exceptions and changed
    /// occurrences on the right side; the number of times shared out. Undo gives the one series back.
    #[test]
    fn a_series_cut_in_two_shows_the_same() {
        let first = Date::new(2026, 1, 5);
        for (tz, rule) in [
            ("Europe/Paris", "FREQ=WEEKLY;BYDAY=MO"),
            ("Australia/Hobart", "FREQ=WEEKLY;BYDAY=MO;COUNT=40"),
            ("Europe/Riga", "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,TH"),
            ("America/New_York", "FREQ=MONTHLY;BYDAY=1MO;COUNT=11"),
            ("Europe/Paris", "FREQ=DAILY;UNTIL=20261031T080000Z"),
        ] {
            let mut s = series(tz, tz, first, rule);
            let all = s.occurrences(0, i64::from(u32::MAX));
            let at = |k: usize| all[k].rid.unwrap();
            s.events[0][0].exdates = vec![at(2), at(9)];
            for k in [3, 8] {
                let o = Event { title: format!("changed {k}"), start: at(k) + 60, end: at(k) + 120, ..s.events[0][0].clone() };
                s.change_occurrence(0, 0, at(k), o);
            }
            let look = |s: &Store| {
                let from = tz::day_start(&Zone::local(), first);
                let mut v: Vec<(i64, i64, String)> = s.occurrences(from, from + 420 * DAY).iter().map(|o| (o.start, o.end, s.event(o).title.clone())).collect();
                v.sort();
                v
            };
            let was = look(&s);
            let before = s.picture(&[0]);
            let new = s.split_series(0, 0, at(6)).expect("cut");
            assert_eq!(look(&s), was, "{tz} {rule}");
            assert_eq!(s.events[0].iter().filter(|e| e.uid == s.events[0][new].uid).count(), 2, "{rule}");
            assert_eq!(s.events[0][new].exdates, [at(9)]);
            assert_eq!(s.events[0][0].exdates, [at(2)]);
            // written, read again: the same
            let again = store_with(ics::parse(&ics::write("T", None, &s.events[0])).events);
            assert_eq!(look(&again), was, "{tz} {rule}");
            let c = s.changes_since(before);
            assert!(s.undo_change(c));
            assert_eq!(look(&s), was, "{rule}");
            assert_eq!(s.events[0].len(), 3);
            // from its first occurrence on: that is all of it
            assert_eq!(s.split_series(0, 0, at(0)), None);
        }
    }

    /// An all-day series, and one with dates added by hand, are cut at the right day too.
    #[test]
    fn all_day_series_are_cut_too() {
        tz::set_local_for_test(Zone::find("America/New_York").unwrap());
        let day = |d: u32| Date::new(2026, 11, d).days() * DAY;
        let e = |rule: Option<&str>, rdates: Vec<i64>| Event {
            uid: "b".into(),
            all_day: true,
            start: day(2),
            end: day(3),
            rrule: rule.and_then(RRule::parse),
            rdates,
            ..Default::default()
        };
        for ev in [e(Some("FREQ=WEEKLY;COUNT=4"), vec![day(4), day(17)]), e(None, vec![day(9), day(16), day(17), day(23)])] {
            let mut s = store_with(vec![ev]);
            s.dir = Some(temp("cut"));
            let look = |s: &Store| s.occurrences(day(1), day(30) + DAY).iter().map(|o| o.start).collect::<Vec<_>>();
            let was = look(&s);
            let k = s.split_series(0, 0, day(16)).unwrap();
            assert_eq!(look(&s), was);
            s.delete_event(0, k);
            assert_eq!(look(&s).len(), was.iter().filter(|t| **t < day(16)).count());
        }
    }

    /// A series goes to another calendar whole, with its changed occurrences; nothing is lost on the way back.
    #[test]
    fn a_series_changes_calendar_whole() {
        let mut s = series("Europe/Paris", "Europe/Paris", Date::new(2026, 1, 5), "FREQ=WEEKLY");
        let rid = s.occurrences(0, i64::from(u32::MAX))[2].rid.unwrap();
        let o = Event { title: "Other".into(), ..s.events[0][0].clone() };
        s.change_occurrence(0, 0, rid, o);
        let to = s.add_calendar("B", None);
        let before = s.picture(&[0, to]);
        s.send_to(0, 0, to);
        assert_eq!((s.events[0].len(), s.events[to].len()), (0, 2));
        let c = s.changes_since(before);
        s.undo_change(c);
        assert_eq!((s.events[0].len(), s.events[to].len()), (2, 0));
    }

    /// A changed occurrence without its series (an invitation to that one alone) is an event like any other: changed,
    /// moved to another calendar and deleted alone, without a question; no other event is touched.
    #[test]
    fn an_occurrence_without_its_series_is_an_event_of_its_own() {
        tz::set_local_for_test(paris());
        let one = |uid: &str, start: i64, rid: Option<i64>| Event {
            uid: uid.into(),
            title: uid.into(),
            start,
            end: start + 3600,
            tzid: "Europe/Paris".into(),
            recurrence_id: rid,
            extra: vec!["X-NOTE:1".into()],
            ..Default::default()
        };
        let t = Date::new(2026, 11, 10).days() * DAY + 9 * 3600;
        // the card, saved with another title
        let card = |rule: Option<&str>| Event { uid: new_uid(), extra: vec![], rrule: rule.and_then(RRule::parse), title: "New".into(), ..one("", t, None) };
        for others in [vec![], vec![one("dentist", t - DAY, None)]] {
            let n = others.len();
            let fresh = || {
                let mut s = store_with([others.clone(), vec![one("inv", t, Some(t + 7200))]].concat());
                s.dir = Some(temp("orphan"));
                s
            };
            let mut s = fresh();
            assert!(!s.in_series(0, n));
            s.replace_event(0, n, card(None), 0);
            assert_eq!((s.events[0].len(), &s.events[0][..n]), (n + 1, &others[..]));
            let e = &s.events[0][n];
            assert_eq!((e.title.as_str(), e.uid.as_str(), e.recurrence_id, e.extra.len()), ("New", "inv", Some(t + 7200), 1));
            // with a repetition, it repeats
            let mut s = fresh();
            s.replace_event(0, n, card(Some("FREQ=WEEKLY;COUNT=3")), 0);
            assert!(s.in_series(0, n) && s.occurrences(t - 3 * DAY, t + 60 * DAY).len() == n + 3);
            // to another calendar
            let mut s = fresh();
            let to = s.add_calendar("B", None);
            s.replace_event(0, n, card(None), to);
            assert_eq!((&s.events[0][..], s.events[to][0].recurrence_id), (&others[..], Some(t + 7200)));
            // even asked for "all events", nothing else is written over
            let mut s = fresh();
            let k = s.save_series(0, n, card(None), t, true);
            assert_eq!((&s.events[0][..n], s.events[0][k].title.as_str(), s.events[0].len()), (&others[..], "New", n + 1));
            let mut s = fresh();
            s.delete_event(0, n);
            assert_eq!(s.events[0], others);
        }
        // its series is there: part of it; a series of dates alone is one too
        let mut own = one("inv", t + 7200 - 7 * DAY, None);
        own.rdates = vec![t + 7200];
        let s = store_with(vec![one("inv", t, Some(t + 7200)), own]);
        assert!(s.in_series(0, 0) && s.in_series(0, 1));
    }

    /// The card changes a series and its calendar together: the series goes there, wherever its changed occurrences were
    /// in the list; the others stay.
    #[test]
    fn a_series_changed_and_sent_elsewhere_at_once() {
        let first = Date::new(2026, 1, 5);
        let look = |s: &Store, c: usize| s.events[c].iter().map(|e| (e.title.clone(), e.recurrence_id.is_some())).collect::<Vec<_>>();
        let changes: [fn(&Event) -> Event; 4] = [
            |m| Event { rrule: None, title: "New".into(), ..m.clone() },
            |m| Event { rrule: RRule::parse("FREQ=WEEKLY;INTERVAL=2"), title: "New".into(), ..m.clone() },
            |m| {
                let day = m.start.div_euclid(DAY) * DAY;
                Event { all_day: true, tzid: String::new(), start: day, end: day + DAY, title: "New".into(), ..m.clone() }
            },
            |m| Event { title: "New".into(), ..m.clone() },
        ];
        for (k, change) in changes.into_iter().enumerate() {
            // the changed occurrence (of the third week) is before its series, another event after it
            let mut s = series("Europe/Paris", "Europe/Paris", first, "FREQ=WEEKLY");
            let rids: Vec<i64> = s.occurrences(0, i64::from(u32::MAX)).iter().take(6).map(|o| o.rid.unwrap()).collect();
            let m = s.events[0][0].clone();
            s.change_occurrence(0, 0, rids[3], Event { title: "Other".into(), ..m.clone() });
            s.events[0].swap(0, 1);
            s.events[0].push(Event { uid: "x".into(), title: "X".into(), start: 0, end: 60, ..Default::default() });
            let to = s.add_calendar("B", None);
            let now = s.save_series(0, 1, change(&m), m.start, false);
            assert_eq!(s.events[0][now].title, "New", "{k}");
            s.send_to(0, now, to);
            assert_eq!(look(&s, 0), [("X".to_string(), false)], "{k}");
            assert!(look(&s, to).contains(&("New".into(), false)) && s.events[to].iter().all(|e| e.uid == "s"), "{k}");
            assert_eq!(s.events[to].len(), if k == 3 { 2 } else { 1 }, "{k}");
            // cut before that occurrence: the new series is last, its changed occurrence before it
            let mut s = series("Europe/Paris", "Europe/Paris", first, "FREQ=WEEKLY");
            s.change_occurrence(0, 0, rids[3], Event { title: "Other".into(), ..m.clone() });
            let to = s.add_calendar("B", None);
            let new = s.split_series(0, 0, rids[2]).unwrap();
            let own = s.events[0][new].clone();
            let now = s.save_series(0, new, change(&own), own.start, false);
            s.send_to(0, now, to);
            assert_eq!(look(&s, 0), [("S".to_string(), false)], "{k}");
            assert!(look(&s, to).contains(&("New".into(), false)), "{k}");
        }
    }

    /// Undo touches only what the change touched, even with two events of the same UID in a file.
    #[test]
    fn undo_of_a_change_leaves_the_rest() {
        let one = |uid: &str, title: &str| Event { uid: uid.into(), title: title.into(), start: 0, end: 60, ..Default::default() };
        let mut s = store_with(vec![one("a", "a"), one("d", "first"), one("d", "second"), one("b", "b")]);
        s.dir = Some(temp("undo2"));
        let before = s.picture(&[0]);
        s.events[0][0].title = "changed".into();
        s.events[0].push(one("n", "new"));
        let c = s.changes_since(before);
        assert_eq!((c.cals[0].1.len(), c.cals[0].2.len()), (1, 2));
        s.events[0].push(one("later", "later"));
        s.undo_change(c);
        let mut t: Vec<&str> = s.events[0].iter().map(|e| e.title.as_str()).collect();
        t.sort_unstable();
        assert_eq!(t, ["a", "b", "first", "later", "second"]);
    }

    /// A disk that refuses to write: known, kept in mind, written as soon as it can be; the good file stays until then.
    #[test]
    fn what_could_not_be_written_is_written_later() {
        let dir = temp("full");
        let mut s = Store { dir: Some(dir.clone()), ..Default::default() };
        let c = s.add_calendar("A", None);
        let one = |uid: &str| Event { uid: uid.into(), title: uid.into(), start: 0, end: 60, ..Default::default() };
        s.merge(c, vec![one("a")]);
        assert!(!s.trouble());
        // (a folder where the temporary files go: writing them fails)
        let blocks = [dir.join("events").join(format!("{}.tmp", s.cals[c].id)), dir.join("calendars.tmp")];
        for b in &blocks {
            std::fs::create_dir(b).unwrap();
        }
        s.merge(c, vec![one("b")]);
        s.cals[c].name = "Renamed".into();
        assert!(!s.save_list() && s.trouble() && !s.retry());
        assert_eq!(Store::load_in(dir.clone()).events[0].len(), 1, "the good file is still there");
        for b in &blocks {
            std::fs::remove_dir(b).unwrap();
        }
        assert!(s.retry() && !s.trouble());
        let back = Store::load_in(dir.clone());
        assert_eq!((back.cals[0].name.as_str(), back.events[0].len()), ("Renamed", 2));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file of zeros (a power cut) is kept aside, never taken for an empty calendar and written over; a list that
    /// is missing is made again from the calendars.
    #[test]
    fn a_ruined_file_is_kept_aside() {
        let dir = temp("ruined");
        let mut s = Store { dir: Some(dir.clone()), ..Default::default() };
        let c = s.add_calendar("A", None);
        s.merge(c, vec![Event { uid: "a".into(), start: 0, end: 60, ..Default::default() }]);
        let id = s.cals[c].id.clone();
        std::fs::remove_file(dir.join("calendars.json")).unwrap();
        let s = Store::load_in(dir.clone());
        assert_eq!((s.cals[0].id.as_str(), s.cals[0].name.as_str(), s.events[0].len()), (id.as_str(), "A", 1));
        let file = dir.join("events").join(format!("{id}.ics"));
        std::fs::write(&file, [0u8; 4096]).unwrap();
        let s = Store::load_in(dir.clone());
        assert!(s.events[0].is_empty());
        assert_eq!(std::fs::read(file.with_extension("ics.bad")).unwrap().len(), 4096);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A download cut on the way is refused: the last whole one stays.
    #[test]
    fn half_a_download_is_refused() {
        let f = temp("half").with_extension("ics");
        let pull = |text: &str| {
            std::fs::write(&f, text).unwrap();
            IcsUrl { url: format!("file:///{}", f.display()) }.pull().map(|p| p.events.len())
        };
        let ev = "BEGIN:VEVENT\r\nUID:a\r\nDTSTART:20260101T100000Z\r\nEND:VEVENT\r\n";
        assert_eq!(pull(&format!("BEGIN:VCALENDAR\r\n{ev}END:VCALENDAR\r\n")), Ok(1));
        assert!(pull(&format!("BEGIN:VCALENDAR\r\n{ev}BEGIN:VEV")).is_err());
        assert!(pull("<html>Sign in</html>").is_err());
        let _ = std::fs::remove_file(&f);
    }

    /// The search: words in any order, without their accents, in the title, the place or the notes; one line a series.
    #[test]
    fn search_finds_events() {
        tz::set_local_for_test(paris());
        let now = Date::new(2026, 11, 11).days() * DAY + 10 * 3600;
        let one = |uid: &str, title: &str, days: i64| Event {
            uid: uid.into(),
            title: title.into(),
            start: now + days * DAY,
            end: now + days * DAY + 3600,
            tzid: "Europe/Paris".into(),
            ..Default::default()
        };
        let mut s = store_with(vec![
            one("a", "Déjeuner avec Zoé", 5),
            one("b", "DEJEUNER", 2),
            one("c", "Déjeuner d'été", -40),
            Event { rrule: RRule::parse("FREQ=WEEKLY"), ..one("d", "Déjeuner d'équipe", -70) },
            Event { rrule: RRule::parse("FREQ=DAILY;COUNT=3"), ..one("e", "Vieux déjeuner", -900) },
            Event { location: "Café Zoé".into(), notes: "apporter\nle gâteau".into(), ..one("f", "Anniversaire", 900) },
        ]);
        s.cals.push(Calendar { id: "h".into(), visible: false, ..Default::default() });
        s.events.push(vec![one("h", "Déjeuner caché", 1)]);
        let found = |q: &str| {
            let (l, n) = s.search(q, now);
            (l.iter().map(|o| s.event(o).uid.clone()).collect::<Vec<_>>().join(""), n)
        };
        assert_eq!(found("dejeuner"), ("dbace".to_string(), 3));
        assert_eq!(found("ZOÉ"), ("af".into(), 2));
        assert_eq!(found("gateau cafe"), ("f".into(), 1));
        assert_eq!(found("equipe"), ("d".into(), 1));
        assert_eq!((found("  "), found("xyz")), ((String::new(), 0), (String::new(), 0)));
        let (l, _) = s.search("équipe", now);
        assert!(l[0].start >= now - 3600 && l[0].start <= now + 7 * DAY && l[0].rid.is_some());
        let (l, _) = s.search("vieux", now);
        assert_eq!(l[0].start, now - 898 * DAY);
    }
}
