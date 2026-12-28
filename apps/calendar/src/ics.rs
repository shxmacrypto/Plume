//! iCalendar files (.ics, RFC 5545): read and written by hand. Folded lines, escaped text, dates with and without a
//! zone, all-day dates, durations, RRULE / RDATE / EXDATE / RECURRENCE-ID, VALARM reminders, and VTIMEZONE blocks (used when
//! Windows does not know the zone's name: the zone that changes its clocks at the same moments, else its standard offset).

use crate::{
    date::{DAY, Date, Wall},
    model::Event,
    recur::{RRule, Until},
    tz::{self, Zone, parse_offset},
};
use std::collections::HashMap;

/// What a file holds.
#[derive(Debug, Default)]
pub struct Parsed {
    pub name: Option<String>,
    pub color: Option<String>,
    pub events: Vec<Event>,
    /// Events left out (broken dates, cancelled).
    pub skipped: usize,
}

#[derive(Debug, Clone)]
struct Line {
    /// The line as it was (unfolded): what is kept of properties this program does not model.
    raw: String,
    name: String,
    params: Vec<(String, String)>,
    value: String,
}

impl Line {
    fn param(&self, k: &str) -> Option<&str> {
        self.params.iter().find(|(n, _)| n.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str())
    }
}

/// Joins folded lines (a line starting with a space or a tab continues the previous one).
fn unfold(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for raw in text.trim_start_matches('\u{feff}').split('\n') {
        let l = raw.strip_suffix('\r').unwrap_or(raw);
        if let Some(rest) = l.strip_prefix(' ').or_else(|| l.strip_prefix('\t'))
            && let Some(last) = out.last_mut()
        {
            last.push_str(rest);
            continue;
        }
        if !l.trim().is_empty() {
            out.push(l.to_string());
        }
    }
    out
}

/// "DTSTART;TZID=\"Europe/Paris\";X=1:20261111T090000" → name, parameters, value.
fn parse_line(s: &str) -> Option<Line> {
    let mut name = String::new();
    let mut params = Vec::new();
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && b[i] != b';' && b[i] != b':' {
        i += 1;
    }
    name.push_str(&s[..i]);
    while i < b.len() && b[i] == b';' {
        i += 1;
        let k0 = i;
        while i < b.len() && b[i] != b'=' && b[i] != b':' && b[i] != b';' {
            i += 1;
        }
        let key = s[k0..i].to_string();
        let mut val = String::new();
        if i < b.len() && b[i] == b'=' {
            i += 1;
            loop {
                if i < b.len() && b[i] == b'"' {
                    let q0 = i + 1;
                    i += 1;
                    while i < b.len() && b[i] != b'"' {
                        i += 1;
                    }
                    val.push_str(&s[q0..i.min(b.len())]);
                    i = (i + 1).min(b.len());
                } else {
                    let v0 = i;
                    while i < b.len() && b[i] != b';' && b[i] != b':' && b[i] != b',' {
                        i += 1;
                    }
                    val.push_str(&s[v0..i]);
                }
                if i < b.len() && b[i] == b',' {
                    val.push(',');
                    i += 1;
                    continue;
                }
                break;
            }
        }
        params.push((key, val));
    }
    if i >= b.len() || b[i] != b':' {
        return None;
    }
    Some(Line { raw: s.to_string(), name: name.trim().to_ascii_uppercase(), params, value: s[i + 1..].to_string() })
}

pub fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(o) => out.push(o),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ';' => out.push_str("\\;"),
            ',' => out.push_str("\\,"),
            '\n' => out.push_str("\\n"),
            '\r' => {}
            _ => out.push(c),
        }
    }
    out
}

/// Folds a content line at 75 octets, never inside a character.
pub fn fold(line: &str) -> String {
    let mut out = String::with_capacity(line.len() + 8);
    let mut n = 0;
    for c in line.chars() {
        let len = c.len_utf8();
        if n + len > 75 {
            out.push_str("\r\n ");
            n = 1;
        }
        out.push(c);
        n += len;
    }
    out.push_str("\r\n");
    out
}

/// "P1D", "PT1H30M", "-PT15M", "P2W", "P1DT12H" → seconds.
pub fn parse_duration(s: &str) -> Option<i64> {
    let s = s.trim();
    let (sign, rest) = match s.as_bytes().first()? {
        b'-' => (-1, &s[1..]),
        b'+' => (1, &s[1..]),
        _ => (1, s),
    };
    let rest = rest.strip_prefix('P')?;
    let mut total = 0i64;
    let mut num = String::new();
    let mut time = false;
    let mut any = false;
    for c in rest.chars() {
        match c {
            'T' => time = true,
            '0'..='9' => num.push(c),
            _ => {
                let n: i64 = num.parse().ok()?;
                num.clear();
                any = true;
                total += n * match (c, time) {
                    ('W', false) => 7 * DAY,
                    ('D', false) => DAY,
                    ('H', true) => 3600,
                    ('M', true) => 60,
                    ('S', true) => 1,
                    _ => return None,
                };
            }
        }
    }
    (any && num.is_empty()).then_some(sign * total)
}

pub fn format_duration(secs: i64) -> String {
    let (sign, s) = if secs < 0 { ("-", -secs) } else { ("", secs) };
    if s == 0 {
        return "PT0S".into();
    }
    if s % DAY == 0 {
        return if s % (7 * DAY) == 0 { format!("{sign}P{}W", s / (7 * DAY)) } else { format!("{sign}P{}D", s / DAY) };
    }
    let mut out = format!("{sign}P");
    if s >= DAY {
        out += &format!("{}D", s / DAY);
    }
    out.push('T');
    let r = s % DAY;
    if r >= 3600 {
        out += &format!("{}H", r / 3600);
    }
    if r % 3600 >= 60 {
        out += &format!("{}M", r % 3600 / 60);
    }
    if r % 60 > 0 {
        out += &format!("{}S", r % 60);
    }
    out
}

/// A date or date-time value: (instant, all-day, tzid). All-day dates are floating midnights (days × 86 400);
/// floating times ("20261111T090000", no zone) are read in the PC's zone and keep an empty tzid.
fn parse_dt(value: &str, tzid: Option<&str>, value_type: Option<&str>, zones: &HashMap<String, Zone>) -> Option<(i64, bool, String)> {
    let v = value.trim();
    if value_type.is_some_and(|t| t.eq_ignore_ascii_case("DATE")) || (v.len() == 8 && !v.contains('T')) {
        let d = Date::parse_iso(v.get(..8.min(v.len()))?)?;
        return Some((d.days() * DAY, true, String::new()));
    }
    let (d, t) = v.split_once('T')?;
    let date = Date::parse_iso(d)?;
    let utc = t.ends_with('Z') || t.ends_with('z');
    let t = t.trim_end_matches(['Z', 'z']);
    if t.len() < 4 || !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let h: u32 = t[..2].parse().ok()?;
    let m: u32 = t[2..4].parse().ok()?;
    let s: u32 = if t.len() >= 6 { t[4..6].parse().ok()? } else { 0 };
    if h > 24 || m > 59 || s > 60 {
        return None;
    }
    let wall = Wall { date, secs: (h * 3600 + m * 60 + s.min(59)).min(86_399) };
    if utc {
        return Some((wall.naive(), false, "UTC".into()));
    }
    if let Some(id) = tzid.filter(|i| !i.trim().is_empty()) {
        if let Some(z) = Zone::find(id) {
            return Some((z.to_utc(wall), false, z.tzid()));
        }
        if let Some(z) = zones.get(id) {
            return Some((z.to_utc(wall), false, z.tzid()));
        }
    }
    Some((Zone::local().to_utc(wall), false, String::new()))
}

/// A list of dates (EXDATE and RDATE can hold several; an RDATE period "start/end" counts by its start).
fn parse_dt_list(l: &Line, zones: &HashMap<String, Zone>) -> Vec<(i64, bool, String)> {
    l.value.split(',').filter_map(|v| parse_dt(v.split('/').next().unwrap_or(v), l.param("TZID"), l.param("VALUE"), zones)).collect()
}

/// How EXDATE, RDATE and RECURRENCE-ID values are put in the form of their series, else they never match an occurrence:
/// a date on a timed series names that day's occurrence (at the series' time), a time on an all-day series names its day
/// (a UTC time there stands for the writer's midnight: the nearest one).
fn form_of(series: &Event) -> impl Fn((i64, bool, String)) -> i64 + use<> {
    let (zone, all_day) = (series.zone(), series.all_day);
    let secs = zone.to_wall(series.start).secs;
    move |(t, day, tzid)| match (all_day, day) {
        (false, true) => zone.to_utc(Wall { date: Date::from_days(t.div_euclid(DAY)), secs }),
        (true, false) if tzid == "UTC" => (t + DAY / 2).div_euclid(DAY) * DAY,
        (true, false) => wall_date(t, &tzid).days() * DAY,
        _ => t,
    }
}

/// The date on the wall clock of `tzid` ("" = the PC's zone) at the instant `t`.
fn wall_date(t: i64, tzid: &str) -> Date {
    Zone::find(tzid).unwrap_or_else(Zone::local).to_wall(t).date
}

/// Colors written as "#rrggbb" (or the few CSS names calendars use).
fn color_of(v: &str) -> Option<String> {
    let v = v.trim();
    if v.starts_with('#') && (v.len() == 7 || v.len() == 9) && v[1..].bytes().all(|b| b.is_ascii_hexdigit()) {
        return Some(v[..7].to_ascii_lowercase());
    }
    let named = match v.to_ascii_lowercase().as_str() {
        "red" | "crimson" => "#ef4444",
        "orange" | "darkorange" => "#f97316",
        "gold" | "yellow" => "#eab308",
        "green" | "forestgreen" | "seagreen" => "#22c55e",
        "teal" | "turquoise" => "#14b8a6",
        "blue" | "royalblue" | "dodgerblue" => "#3b82f6",
        "purple" | "violet" | "rebeccapurple" => "#8b5cf6",
        "pink" | "hotpink" | "deeppink" => "#ec4899",
        "brown" | "sienna" => "#a16207",
        "gray" | "grey" | "slategray" => "#64748b",
        _ => return None,
    };
    Some(named.into())
}

/// A reminder as written: (offset, relative to the end?, absolute instant?).
type Alarm = (i64, bool, Option<i64>);

#[derive(Default)]
struct Draft {
    ev: Event,
    start: Option<(i64, bool, String)>,
    end: Option<i64>,
    duration: Option<i64>,
    /// EXDATE and RDATE values as written (instant, a date?, tzid): put in the series' form at the end.
    exdates: Vec<(i64, bool, String)>,
    rdates: Vec<(i64, bool, String)>,
    /// RECURRENCE-ID as written: put in the series' form once the whole file is read (the series may come after).
    replaces: Option<(i64, bool, String)>,
    cancelled: bool,
    alarms: Vec<Alarm>,
    /// Lines kept as they are (see `Event::extra`), and their size.
    extra: Vec<String>,
    extra_len: usize,
}

/// Lines kept from the file per event, in bytes at most: a file cannot make the calendar grow without end.
const EXTRA_MAX: usize = 64 * 1024;

impl Draft {
    /// Keeps lines this program does not model, whole or not at all, while they fit.
    fn keep(&mut self, lines: Vec<String>) {
        let n: usize = lines.iter().map(|l| l.len() + 2).sum();
        if self.extra_len + n <= EXTRA_MAX && lines.iter().all(|l| safe_line(l)) {
            self.extra_len += n;
            self.extra.extend(lines);
        }
    }
}

/// A line that can be written back as it came: a property name (letters, digits, '-') then parameters and a value,
/// and nothing that would end the line or start another (CR, LF, other control characters).
fn safe_line(l: &str) -> bool {
    let name = l.split([';', ':']).next().unwrap_or_default();
    !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') && l.contains(':') && !l.chars().any(|c| c.is_control() && c != '\t')
}

/// A kept line that holds a repeating rule (RRULE, EXRULE): not for a single occurrence, and not twice in a series.
pub fn names_a_rule(l: &str) -> bool {
    let name = l.split([';', ':']).next().unwrap_or_default();
    name.eq_ignore_ascii_case("RRULE") || name.eq_ignore_ascii_case("EXRULE")
}

/// A part of a VTIMEZONE (STANDARD or DAYLIGHT): the offsets before and after, its first change, when it comes back.
#[derive(Default)]
struct Observance {
    standard: bool,
    from: Option<i32>,
    to: Option<i32>,
    start: Option<Wall>,
    rule: Option<RRule>,
    dates: Vec<Wall>,
}

impl Observance {
    /// Its changes in a year: (instant, offset before, offset after).
    fn in_year(&self, y: i32) -> Vec<(i64, i32, i32)> {
        let (Some(from), Some(to), Some(start)) = (self.from, self.to, self.start) else { return Vec::new() };
        if from == to {
            return Vec::new();
        }
        let zone = Zone::Fixed(from);
        let mut starts: Vec<i64> = match &self.rule {
            Some(r) => {
                let span = (Date::new(y, 1, 1).days() * DAY, Date::new(y + 1, 1, 1).days() * DAY);
                r.expand_within(start, &zone, 0, span, 4, &mut 10_000)
            }
            None => vec![zone.to_utc(start)],
        };
        starts.extend(self.dates.iter().map(|w| zone.to_utc(*w)));
        starts.retain(|t| zone.to_wall(*t).date.y == y);
        starts.into_iter().map(|t| (t, from, to)).collect()
    }
}

/// The zones described in a file that Windows does not know by their name.
fn described_zones(lines: &[Line]) -> HashMap<String, Zone> {
    let mut zones = HashMap::new();
    let (mut tzid, mut parts): (Option<String>, Vec<Observance>) = (None, Vec::new());
    let mut inside = false;
    for l in lines {
        match (l.name.as_str(), l.value.trim().to_ascii_uppercase().as_str()) {
            ("BEGIN", "VTIMEZONE") => (tzid, parts, inside) = (None, Vec::new(), true),
            _ if !inside => {}
            ("BEGIN", k @ ("STANDARD" | "DAYLIGHT")) if parts.len() < 400 => parts.push(Observance { standard: k == "STANDARD", ..Default::default() }),
            ("TZID", _) => tzid = Some(l.value.trim().to_string()),
            ("END", "VTIMEZONE") => {
                inside = false;
                let Some(id) = tzid.take().filter(|id| Zone::find(id).is_none()) else { continue };
                let this = tz::date_at(&Zone::Utc, tz::now()).y;
                let last = parts.iter().filter_map(|p| p.start).map(|w| w.date.y).max().unwrap_or(this);
                let changes = |y: i32| parts.iter().flat_map(|p| p.in_year(y)).collect::<Vec<_>>();
                // (a file that lists its changes one by one may stop before this year)
                let same = tz::like(&changes(this)).or_else(|| tz::like(&changes(last)));
                let usual = parts.iter().rev().find(|p| p.standard).or(parts.last()).and_then(|p| p.to);
                if let Some(z) = same.or(usual.map(Zone::Fixed)) {
                    zones.insert(id, z);
                }
            }
            (name, _) => {
                let Some(p) = parts.last_mut() else { continue };
                match name {
                    "TZOFFSETFROM" => p.from = parse_offset(&l.value),
                    "TZOFFSETTO" => p.to = parse_offset(&l.value),
                    "DTSTART" => p.start = plain_wall(&l.value),
                    "RRULE" => p.rule = RRule::parse(&l.value),
                    "RDATE" => p.dates.extend(l.value.split(',').take(400).filter_map(plain_wall)),
                    _ => {}
                }
            }
        }
    }
    zones
}

/// "20260329T020000": the wall clock it says, whatever the zone.
fn plain_wall(v: &str) -> Option<Wall> {
    let (d, t) = v.trim().split_once('T')?;
    let t = t.trim_end_matches('Z');
    let two = |k: usize| t.get(k..k + 2)?.parse::<u32>().ok();
    let secs = two(0)? * 3600 + two(2)? * 60 + two(4).unwrap_or(0);
    Some(Wall { date: Date::parse_iso(d)?, secs: secs.min(86_399) })
}

pub fn parse(text: &str) -> Parsed {
    let mut out = Parsed::default();
    let lines: Vec<Line> = unfold(text).iter().filter_map(|l| parse_line(l)).collect();
    // zones described in the file, for TZIDs Windows does not know
    let zones = described_zones(&lines);
    let mut depth: Vec<String> = Vec::new();
    let mut cur: Option<Draft> = None;
    // the RECURRENCE-ID of the changed occurrences, as written, and their places in `out.events`
    let mut replaces: Vec<(usize, (i64, bool, String))> = Vec::new();
    // a reminder being read: when it rings, how, and its lines as they came
    let mut alarm: Option<(Option<Alarm>, String, Vec<String>)> = None;
    // a part of an event this program does not read (other than a reminder): its depth, and its lines as they came
    let mut block: Option<(usize, Vec<String>)> = None;
    for l in &lines {
        if let Some((at, kept)) = block.as_mut() {
            kept.push(l.raw.clone());
            match l.name.as_str() {
                "BEGIN" => depth.push(l.value.trim().to_ascii_uppercase()),
                "END" => {
                    depth.pop();
                    if depth.len() == *at {
                        let kept = std::mem::take(kept);
                        block = None;
                        if let Some(d) = cur.as_mut() {
                            d.keep(kept);
                        }
                    }
                }
                _ => {}
            }
            continue;
        }
        let top = depth.last().map(String::as_str).unwrap_or("");
        match l.name.as_str() {
            "BEGIN" => {
                let what = l.value.trim().to_ascii_uppercase();
                if what == "VEVENT" && top == "VCALENDAR" {
                    cur = Some(Draft::default());
                } else if top == "VEVENT" && cur.is_some() {
                    if what == "VALARM" {
                        alarm = Some((None, String::new(), vec![l.raw.clone()]));
                    } else {
                        block = Some((depth.len(), vec![l.raw.clone()]));
                    }
                }
                depth.push(what);
                continue;
            }
            "END" => {
                let what = l.value.trim().to_ascii_uppercase();
                if what == "VALARM" {
                    if let Some((a, action, mut raw)) = alarm.take()
                        && let Some(d) = cur.as_mut()
                    {
                        match a {
                            Some(a) if !action.eq_ignore_ascii_case("NONE") => d.alarms.push(a),
                            // a reminder this program does not ring stays in the file as it was
                            _ => {
                                raw.push(l.raw.clone());
                                d.keep(raw);
                            }
                        }
                    }
                } else if what == "VEVENT"
                    && let Some(mut d) = cur.take()
                {
                    let written = d.replaces.take();
                    match finish(d) {
                        Some(ev) => {
                            replaces.extend(written.map(|w| (out.events.len(), w)));
                            out.events.push(ev);
                        }
                        None => out.skipped += 1,
                    }
                }
                depth.pop();
                continue;
            }
            _ => {}
        }
        if top == "VCALENDAR" {
            match l.name.as_str() {
                "X-WR-CALNAME" | "NAME" if out.name.is_none() => out.name = Some(unescape(&l.value)).filter(|n| !n.trim().is_empty()),
                "X-APPLE-CALENDAR-COLOR" | "X-WR-CALCOLOR" | "COLOR" | "X-PLUME-COLOR" if out.color.is_none() => out.color = color_of(&l.value),
                _ => {}
            }
            continue;
        }
        if top == "VALARM" {
            if let Some((a, action, raw)) = alarm.as_mut() {
                raw.push(l.raw.clone());
                match l.name.as_str() {
                    "TRIGGER" => {
                        if l.param("VALUE").is_some_and(|v| v.eq_ignore_ascii_case("DATE-TIME")) {
                            *a = parse_dt(&l.value, None, None, &zones).map(|x| (0, false, Some(x.0)));
                        } else if let Some(d) = parse_duration(&l.value) {
                            *a = Some((d, l.param("RELATED").is_some_and(|r| r.eq_ignore_ascii_case("END")), None));
                        }
                    }
                    "ACTION" => *action = l.value.trim().to_string(),
                    _ => {}
                }
            }
            continue;
        }
        let Some(d) = cur.as_mut().filter(|_| top == "VEVENT") else { continue };
        match l.name.as_str() {
            "UID" => d.ev.uid = l.value.trim().to_string(),
            "SUMMARY" => d.ev.title = unescape(&l.value),
            "LOCATION" => d.ev.location = unescape(&l.value),
            "DESCRIPTION" => d.ev.notes = unescape(&l.value),
            "DTSTART" => d.start = parse_dt(&l.value, l.param("TZID"), l.param("VALUE"), &zones),
            "DTEND" => d.end = parse_dt(&l.value, l.param("TZID"), l.param("VALUE"), &zones).map(|x| x.0),
            "DURATION" => d.duration = parse_duration(&l.value),
            "RRULE" => {
                d.ev.rrule = RRule::parse(&l.value);
                // a rule this program cannot repeat by (HOURLY...): the event shows on its own date, the rule stays
                if d.ev.rrule.is_none() {
                    d.keep(vec![l.raw.clone()]);
                }
            }
            "EXDATE" => d.exdates.extend(parse_dt_list(l, &zones)),
            "RDATE" => d.rdates.extend(parse_dt_list(l, &zones)),
            "RECURRENCE-ID" => {
                d.replaces = parse_dt(&l.value, l.param("TZID"), l.param("VALUE"), &zones);
                d.ev.recurrence_id = d.replaces.as_ref().map(|x| x.0);
            }
            "STATUS" => {
                d.cancelled = l.value.trim().eq_ignore_ascii_case("CANCELLED");
                if !d.cancelled {
                    d.keep(vec![l.raw.clone()]);
                }
            }
            "COLOR" | "X-PLUME-COLOR" => d.ev.color = color_of(&l.value).or(d.ev.color.take()),
            "DTSTAMP" | "LAST-MODIFIED" => {
                if let Some((t, _, _)) = parse_dt(&l.value, None, None, &zones) {
                    d.ev.stamp = d.ev.stamp.max(t);
                }
            }
            // attendees, categories, X- lines...: kept as they came
            _ => d.keep(vec![l.raw.clone()]),
        }
    }
    // a changed occurrence named by a date in a timed series, or by a time in an all-day one: in its series' form
    if !replaces.is_empty() {
        let mut series: HashMap<&str, usize> = HashMap::new();
        for (k, e) in out.events.iter().enumerate().filter(|(_, e)| e.recurrence_id.is_none()) {
            series.entry(&e.uid).or_insert(k);
        }
        let fixed: Vec<(usize, i64)> = replaces
            .into_iter()
            .filter_map(|(k, written)| {
                let m = &out.events[*series.get(out.events[k].uid.as_str())?];
                (written.1 != m.all_day).then(|| (k, form_of(m)(written)))
            })
            .collect();
        for (k, rid) in fixed {
            out.events[k].recurrence_id = Some(rid);
        }
    }
    // cancelled occurrences of a series become exceptions of the series
    let cancelled: Vec<(String, i64)> = std::mem::take(&mut out.events)
        .into_iter()
        .filter_map(|e| {
            if e.title == "\u{0}cancelled" {
                e.recurrence_id.map(|r| (e.uid.clone(), r))
            } else {
                out.events.push(e);
                None
            }
        })
        .collect();
    for (uid, rid) in cancelled {
        if let Some(m) = out.events.iter_mut().find(|e| e.uid == uid && e.recurrence_id.is_none())
            && !m.exdates.contains(&rid)
        {
            m.exdates.push(rid);
        }
    }
    out
}

fn finish(d: Draft) -> Option<Event> {
    let (start, all_day, tzid) = d.start?;
    let mut ev = d.ev;
    if d.cancelled {
        // kept only to cancel an occurrence of a series (see `parse`)
        ev.recurrence_id?;
        ev.title = "\u{0}cancelled".into();
    }
    ev.all_day = all_day;
    ev.tzid = if all_day { String::new() } else { tzid };
    ev.start = start;
    ev.end = match (d.end, d.duration) {
        (Some(e), _) if e >= start => e,
        (_, Some(dur)) if dur >= 0 => start + dur,
        _ if all_day => start + DAY,
        _ => start,
    };
    if all_day && ev.end <= ev.start {
        ev.end = ev.start + DAY;
    }
    let form = form_of(&ev);
    ev.exdates.extend(d.exdates.into_iter().map(&form));
    ev.rdates = d.rdates.into_iter().map(&form).collect();
    // an all-day series ending on a UTC time (some programs write the last day's local midnight, 23:00 the day before
    // east of UTC): its last day is the later of that time's day in UTC and on the PC's clock
    if all_day
        && let Some(r) = ev.rrule.as_mut()
        && let Some(Until::Utc(u)) = r.until
    {
        r.until = Some(Until::Date(Date::from_days(u.div_euclid(DAY)).max(tz::date_at(&Zone::local(), u))));
    }
    if ev.uid.is_empty() {
        ev.uid = format!("{}-{}@plume", start, crate::model::hash(&ev.title));
    }
    for (off, rel_end, abs) in d.alarms {
        let before = match abs {
            Some(t) => ev.start - t,
            None if rel_end => -(ev.end - ev.start + off),
            None => -off,
        };
        if !ev.alarms.contains(&before) {
            ev.alarms.push(before);
        }
    }
    ev.alarms.sort();
    ev.extra = d.extra;
    Some(ev)
}

/// An instant written for a property: all-day dates as VALUE=DATE, zoned times with their TZID, else UTC.
fn dt_prop(name: &str, t: i64, ev: &Event) -> String {
    if ev.all_day {
        return format!("{name};VALUE=DATE:{}", Date::from_days(t.div_euclid(DAY)).compact());
    }
    let z = ev.zone();
    match z {
        Zone::Utc => {
            let w = Wall::from_naive(t);
            format!("{name}:{}T{:02}{:02}{:02}Z", w.date.compact(), w.hour(), w.minute(), w.second())
        }
        _ => {
            let w = z.to_wall(t);
            format!("{name};TZID={}:{}T{:02}{:02}{:02}", z.tzid(), w.date.compact(), w.hour(), w.minute(), w.second())
        }
    }
}

fn stamp(t: i64) -> String {
    let w = Wall::from_naive(t);
    format!("{}T{:02}{:02}{:02}Z", w.date.compact(), w.hour(), w.minute(), w.second())
}

/// A whole calendar as an .ics file.
pub fn write(name: &str, color: Option<&str>, events: &[Event]) -> String {
    let mut s = String::new();
    let mut put = |line: String| s.push_str(&fold(&line));
    put("BEGIN:VCALENDAR".into());
    put("VERSION:2.0".into());
    put("PRODID:-//Plume//Plume Calendar//EN".into());
    put("CALSCALE:GREGORIAN".into());
    put(format!("X-WR-CALNAME:{}", escape(name)));
    if let Some(c) = color {
        put(format!("X-APPLE-CALENDAR-COLOR:{c}"));
    }
    // one VTIMEZONE per zone used
    let mut done: Vec<String> = Vec::new();
    let mut tz_blocks = String::new();
    for ev in events.iter().filter(|e| !e.all_day) {
        let z = ev.zone();
        let id = z.tzid();
        if matches!(z, Zone::Utc) || done.contains(&id) {
            continue;
        }
        if let Some(block) = z.vtimezone(Date::from_days(ev.start.div_euclid(DAY)).y) {
            tz_blocks.push_str(&block);
        }
        done.push(id);
    }
    drop(put);
    s.push_str(&tz_blocks);
    // a changed occurrence names the one it replaces the way its series writes its dates
    let series: HashMap<&str, &Event> = events.iter().filter(|m| m.recurrence_id.is_none()).map(|m| (m.uid.as_str(), m)).collect();
    for ev in events {
        s.push_str(&write_event(ev, ev.recurrence_id.and_then(|_| series.get(ev.uid.as_str()).copied())));
    }
    s.push_str("END:VCALENDAR\r\n");
    s
}

/// One event; `series`: for a changed occurrence, its series (RECURRENCE-ID takes the series' form: RFC 5545 wants
/// the same value type as DTSTART, and an all-day date would no longer match a timed occurrence when read back).
fn write_event(ev: &Event, series: Option<&Event>) -> String {
    let mut s = String::new();
    let mut put = |line: String| s.push_str(&fold(&line));
    put("BEGIN:VEVENT".into());
    put(format!("UID:{}", ev.uid));
    put(format!("DTSTAMP:{}", stamp(if ev.stamp > 0 { ev.stamp } else { crate::tz::now() })));
    put(dt_prop("DTSTART", ev.start, ev));
    put(dt_prop("DTEND", ev.end.max(ev.start), ev));
    if let Some(r) = ev.recurrence_id {
        put(dt_prop("RECURRENCE-ID", r, series.unwrap_or(ev)));
    }
    put(format!("SUMMARY:{}", escape(&ev.title)));
    if !ev.location.is_empty() {
        put(format!("LOCATION:{}", escape(&ev.location)));
    }
    if !ev.notes.is_empty() {
        put(format!("DESCRIPTION:{}", escape(&ev.notes)));
    }
    if let Some(c) = &ev.color {
        put(format!("X-PLUME-COLOR:{c}"));
    }
    if let Some(r) = &ev.rrule {
        put(format!("RRULE:{}", r.to_ics()));
    }
    for x in &ev.rdates {
        put(dt_prop("RDATE", *x, ev));
    }
    for x in &ev.exdates {
        put(dt_prop("EXDATE", *x, ev));
    }
    for a in &ev.alarms {
        put("BEGIN:VALARM".into());
        put("ACTION:DISPLAY".into());
        put(format!("DESCRIPTION:{}", escape(&ev.title)));
        put(format!("TRIGGER:{}", format_duration(-a)));
        put("END:VALARM".into());
    }
    // the lines kept from the file; a rule kept as written only where this program has none (never twice)
    for l in &ev.extra {
        if safe_line(l) && !(names_a_rule(l) && (ev.rrule.is_some() || ev.recurrence_id.is_some())) {
            put(l.clone());
        }
    }
    put("END:VEVENT".into());
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recur::Freq;

    const SAMPLE: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Test//EN\r\nX-WR-CALNAME:Club\\, saison 2026\r\nX-WR-CALCOLOR:#FF8800\r\n\
BEGIN:VTIMEZONE\r\nTZID:Custom/Zone\r\nBEGIN:STANDARD\r\nDTSTART:19700101T000000\r\nTZOFFSETFROM:+0300\r\nTZOFFSETTO:+0300\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n\
BEGIN:VEVENT\r\nUID:a1@test\r\nDTSTAMP:20261101T120000Z\r\nDTSTART;TZID=Europe/Paris:20261112T183000\r\nDTEND;TZID=Europe/Paris:20261112T200000\r\n\
SUMMARY:Entra\u{ee}nement\\; salle 2\r\nLOCATION:Gymnase\\, rue des Lilas\r\nDESCRIPTION:Apporter\\nles ballons\r\nRRULE:FREQ=WEEKLY;BYDAY=TH\r\n\
EXDATE;TZID=Europe/Paris:20261119T183000\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT30M\r\nEND:VALARM\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:a1@test\r\nRECURRENCE-ID;TZID=Europe/Paris:20261126T183000\r\nDTSTART;TZID=Europe/Paris:20261126T190000\r\nDTEND;TZID=Europe/Paris:20261126T203000\r\nSUMMARY:Entra\u{ee}nement (tard)\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:a1@test\r\nRECURRENCE-ID;TZID=Europe/Paris:20261203T183000\r\nDTSTART;TZID=Europe/Paris:20261203T183000\r\nSTATUS:CANCELLED\r\nSUMMARY:x\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:h1\r\nDTSTART;VALUE=DATE:20261111\r\nDTEND;VALUE=DATE:20261112\r\nSUMMARY:Armistice\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:h2\r\nDTSTART:20261224\r\nSUMMARY:No end\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:z1\r\nDTSTART:20261115T100000Z\r\nDURATION:PT1H30M\r\nSUMMARY:Utc call with a long title that will need to be folded on more than one line for sure\r\nBEGIN:VALARM\r\nTRIGGER;RELATED=END:-PT10M\r\nACTION:DISPLAY\r\nEND:VALARM\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:c1\r\nDTSTART;TZID=Custom/Zone:20261116T120000\r\nDTEND;TZID=Custom/Zone:20261116T130000\r\nSUMMARY:Custom\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:bad\r\nDTSTART:garbage\r\nSUMMARY:Broken\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n";

    #[test]
    fn reads_a_calendar() {
        let p = parse(SAMPLE);
        assert_eq!(p.name.as_deref(), Some("Club, saison 2026"));
        assert_eq!(p.color.as_deref(), Some("#ff8800"));
        assert_eq!(p.skipped, 1);
        let ev = |uid: &str| p.events.iter().find(|e| e.uid == uid && e.recurrence_id.is_none()).unwrap();
        let a = ev("a1@test");
        assert_eq!(a.title, "Entra\u{ee}nement; salle 2");
        assert_eq!(a.location, "Gymnase, rue des Lilas");
        assert_eq!(a.notes, "Apporter\nles ballons");
        assert_eq!(a.tzid, "Europe/Paris");
        assert_eq!(Wall::from_naive(a.start), Wall::new(Date::new(2026, 11, 12), 17, 30, 0));
        assert_eq!(a.end - a.start, 5400);
        assert_eq!(a.rrule.as_ref().unwrap().freq, Freq::Weekly);
        assert_eq!(a.alarms, vec![1800]);
        // the explicit exception and the cancelled occurrence
        assert_eq!(a.exdates.len(), 2);
        let late = p.events.iter().find(|e| e.recurrence_id.is_some()).unwrap();
        assert_eq!(late.title, "Entra\u{ee}nement (tard)");
        assert_eq!(p.events.iter().filter(|e| e.uid == "a1@test").count(), 2);
        let h = ev("h1");
        assert!(h.all_day);
        assert_eq!(h.start, Date::new(2026, 11, 11).days() * DAY);
        assert_eq!(h.end - h.start, DAY);
        assert_eq!(ev("h2").end - ev("h2").start, DAY);
        let z = ev("z1");
        assert_eq!(z.end - z.start, 5400);
        // ten minutes before the end = 80 minutes after the start
        assert_eq!(z.alarms, vec![-4800]);
        let c = ev("c1");
        assert_eq!(Wall::from_naive(c.start).hour(), 9);
        assert_eq!(c.tzid, "UTC+0300");
    }

    /// L1: letters outside ASCII where a date or a rule is expected skip that value, never stop the program.
    #[test]
    fn non_ascii_dates_and_rules_are_skipped() {
        let text = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a1\r\nSUMMARY:A\r\nDTSTART;VALUE=DATE:2026123\u{e9}\r\nEND:VEVENT\r\n\
                    BEGIN:VEVENT\r\nUID:a2\r\nSUMMARY:B\r\nDTSTART;VALUE=DATE:\u{e9}\u{e9}\u{e9}\u{e9}\r\nEND:VEVENT\r\n\
                    BEGIN:VEVENT\r\nUID:a3\r\nSUMMARY:C\r\nDTSTART:20261111T090000Z\r\nRRULE:FREQ=DAILY;UNTIL=20261231T1\u{e9}3456\r\nEND:VEVENT\r\n\
                    BEGIN:VEVENT\r\nUID:a4\r\nSUMMARY:D\r\nDTSTART:20261111T090000Z\r\nRRULE:FREQ=WEEKLY;BYDAY=\u{20ac}\r\nEND:VEVENT\r\n\
                    BEGIN:VEVENT\r\nUID:a5\r\nSUMMARY:E\r\nDTSTART:20261111T09\u{e9}0Z\r\nEXDATE;VALUE=DATE:2026\u{20ac}11\r\nEND:VEVENT\r\n\
                    BEGIN:VEVENT\r\nUID:ok\r\nSUMMARY:F\r\nDTSTART;VALUE=DATE:20261111\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let p = parse(text);
        assert!(p.events.iter().any(|e| e.uid == "ok"));
    }

    #[test]
    fn round_trip() {
        let p = parse(SAMPLE);
        let text = write("Club; 2026", Some("#ff8800"), &p.events);
        assert!(text.lines().all(|l| l.len() <= 75), "{text}");
        assert!(text.contains("BEGIN:VTIMEZONE\r\nTZID:Europe/Paris"));
        assert!(text.contains("DTSTART;VALUE=DATE:20261111"));
        assert!(text.contains("TRIGGER:-PT30M"));
        let again = parse(&text);
        assert_eq!(again.name.as_deref(), Some("Club; 2026"));
        assert_eq!(again.events.len(), p.events.len());
        for (a, b) in p.events.iter().zip(again.events.iter()) {
            assert_eq!(a.uid, b.uid);
            assert_eq!(a.title, b.title);
            assert_eq!(a.start, b.start, "{}", a.title);
            assert_eq!(a.end, b.end);
            assert_eq!(a.all_day, b.all_day);
            assert_eq!(a.rrule, b.rrule);
            assert_eq!(a.exdates, b.exdates);
            assert_eq!(a.recurrence_id, b.recurrence_id);
            assert_eq!(a.alarms, b.alarms);
            assert_eq!(a.notes, b.notes);
            assert_eq!(a.location, b.location);
        }
    }

    /// N3: a changed occurrence names the one it replaces the way its series is written (RFC 5545: same value type
    /// as DTSTART), even when it was made all-day or given hours; read back, it still replaces it.
    #[test]
    fn changed_occurrences_keep_the_form_of_their_series() {
        let paris = Zone::find("Europe/Paris").unwrap();
        let start = paris.to_utc(Wall::new(Date::new(2026, 11, 2), 18, 0, 0));
        let yoga = Event {
            uid: "s1".into(),
            title: "Yoga".into(),
            start,
            end: start + 3600,
            tzid: "Europe/Paris".into(),
            rrule: RRule::parse("FREQ=WEEKLY"),
            ..Default::default()
        };
        // the second Monday becomes a whole day
        let rid = start + 7 * DAY;
        let day = Date::new(2026, 11, 9).days() * DAY;
        let whole =
            Event { uid: "s1".into(), title: "Yoga day".into(), all_day: true, start: day, end: day + DAY, recurrence_id: Some(rid), ..Default::default() };
        // an all-day series whose second Tuesday gets hours
        let d0 = Date::new(2026, 11, 3).days() * DAY;
        let bins =
            Event { uid: "s2".into(), title: "Bins".into(), all_day: true, start: d0, end: d0 + DAY, rrule: RRule::parse("FREQ=WEEKLY"), ..Default::default() };
        let t = paris.to_utc(Wall::new(Date::new(2026, 11, 10), 7, 0, 0));
        let early = Event {
            uid: "s2".into(),
            title: "Bins early".into(),
            start: t,
            end: t + 1800,
            tzid: "Europe/Paris".into(),
            recurrence_id: Some(d0 + 7 * DAY),
            ..Default::default()
        };
        let text = write("T", None, &[yoga, whole, bins, early]);
        assert!(text.contains("RECURRENCE-ID;TZID=Europe/Paris:20261109T180000\r\n"), "{text}");
        assert!(text.contains("RECURRENCE-ID;VALUE=DATE:20261110\r\n"), "{text}");
        let back = parse(&text);
        let rid_of = |uid: &str| back.events.iter().find(|e| e.uid == uid && e.recurrence_id.is_some()).and_then(|e| e.recurrence_id);
        assert_eq!(rid_of("s1"), Some(rid));
        assert_eq!(rid_of("s2"), Some(d0 + 7 * DAY));
    }

    /// A changed or cancelled occurrence named in the other form (a time in an all-day series, a date in a timed one)
    /// still replaces its own, wherever the PC is, and once written and read again; the series may come after it.
    #[test]
    fn changed_occurrences_in_the_other_form_find_their_own() {
        let file = |series: &str, start: &str, changed: &str, cancelled: &str, first: bool| {
            let ev = |lines: &str| format!("BEGIN:VEVENT\r\nUID:s\r\n{lines}\r\nEND:VEVENT\r\n");
            let own = ev(&format!("DTSTART{start}\r\nRRULE:{series}\r\nSUMMARY:S"));
            let late = ev(&format!("RECURRENCE-ID{changed}\r\nDTSTART;TZID=Europe/Paris:20261110T120000\r\nDURATION:PT1H\r\nSUMMARY:Changed"));
            let gone = ev(&format!("RECURRENCE-ID{cancelled}\r\nDTSTART;TZID=Europe/Paris:20261112T120000\r\nSTATUS:CANCELLED\r\nSUMMARY:S"));
            let all = if first { format!("{own}{late}{gone}") } else { format!("{gone}{late}{own}") };
            format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{all}END:VCALENDAR\r\n")
        };
        let day = ("FREQ=DAILY;COUNT=6", ";VALUE=DATE:20261108");
        let hour = ("FREQ=DAILY;COUNT=6", ";TZID=Europe/Paris:20261108T180000");
        for pc in ["Europe/Paris", "America/New_York"] {
            crate::tz::set_local_for_test(Zone::find(pc).unwrap());
            for (series, changed, cancelled) in [
                (day, ";TZID=Europe/Paris:20261110T000000", ";TZID=Europe/Paris:20261112T000000"),
                (day, ":20261109T230000Z", ":20261111T230000Z"),
                (day, ":20261110T000000", ":20261112T000000"),
                (day, ";VALUE=DATE:20261110", ";VALUE=DATE:20261112"),
                (hour, ";VALUE=DATE:20261110", ";VALUE=DATE:20261112"),
                (hour, ":20261110T170000Z", ";TZID=Europe/Paris:20261112T180000"),
            ] {
                for first in [true, false] {
                    let one = parse(&file(series.0, series.1, changed, cancelled, first)).events;
                    let two = parse(&write("T", None, &one)).events;
                    for evs in [one, two] {
                        let s = crate::model::Store { cals: vec![Default::default()], events: vec![evs], ..Default::default() };
                        let from = Date::new(2026, 11, 1).days() * DAY;
                        let seen: Vec<(u32, &str)> = s
                            .occurrences(from, from + 30 * DAY)
                            .iter()
                            .map(|o| {
                                // (the day it is in the series, whatever the PC's clock)
                                let rid = o.rid.unwrap() + if series.1.contains("DATE:") { 0 } else { 3600 };
                                (Date::from_days(rid.div_euclid(DAY)).d, s.event(o).title.as_str())
                            })
                            .collect();
                        let mut seen = seen;
                        seen.sort_unstable();
                        assert_eq!(seen, [(8, "S"), (9, "S"), (10, "Changed"), (11, "S"), (13, "S")], "{pc} {series:?} {changed} {first}");
                        assert_eq!(s.events[0].iter().map(|e| e.exdates.len()).sum::<usize>(), 1);
                    }
                }
            }
        }
        // without its series in the file, it keeps what it says
        let alone =
            "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:s\r\nRECURRENCE-ID;VALUE=DATE:20261110\r\nDTSTART:20261110T120000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        assert_eq!(parse(alone).events[0].recurrence_id, Some(Date::new(2026, 11, 10).days() * DAY));
    }

    /// What this program does not model comes back as it was: properties with their parameters, folded lines, X- lines,
    /// reminders it does not ring, parts it does not read, a rule it cannot repeat by; for a changed occurrence too.
    /// Nothing kept can add a line, and the kept lines have a size limit.
    #[test]
    fn unknown_lines_are_written_back() {
        let long = "x".repeat(150);
        let text = format!(
            "BEGIN:VCALENDAR\r\nVERSION:2.0\r\n\
BEGIN:VEVENT\r\nUID:k1\r\nDTSTART:20261115T100000Z\r\nDTEND:20261115T110000Z\r\nSUMMARY:Board\r\n\
ATTENDEE;CN=\"Ann, B\";ROLE=REQ-PARTICIPANT:mailto:ann@example.com\r\nX-NOTE:{}\r\n {}\r\nCATEGORIES:Work,Plan\r\nSTATUS:TENTATIVE\r\n\
BEGIN:VALARM\r\nACTION:NONE\r\nTRIGGER;VALUE=DATE-TIME:19760401T005545Z\r\nEND:VALARM\r\n\
BEGIN:X-THING\r\nX-A:1\r\nEND:X-THING\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:h1\r\nDTSTART:20261116T100000Z\r\nRRULE:FREQ=HOURLY;INTERVAL=2\r\nSUMMARY:Pills\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:s1\r\nDTSTART:20261116T100000Z\r\nRRULE:FREQ=DAILY\r\nSUMMARY:S\r\nX-SERIES:1\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:s1\r\nRECURRENCE-ID:20261117T100000Z\r\nDTSTART:20261117T120000Z\r\nSUMMARY:S late\r\nX-ONE:2\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n",
            &long[..70],
            &long[70..]
        );
        let p = parse(&text);
        let k1 = &p.events[0];
        assert!(k1.extra.contains(&format!("X-NOTE:{long}")), "{:?}", k1.extra);
        assert!(k1.extra.iter().any(|l| l.starts_with("ATTENDEE;CN=\"Ann, B\"")) && k1.extra.contains(&"STATUS:TENTATIVE".into()));
        assert!(k1.alarms.is_empty() && k1.extra.contains(&"ACTION:NONE".into()) && k1.extra.contains(&"END:X-THING".into()));
        assert!(p.events[1].rrule.is_none() && p.events[1].extra == ["RRULE:FREQ=HOURLY;INTERVAL=2"]);
        let again = parse(&write("C", None, &p.events));
        assert_eq!(again.events.iter().map(|e| &e.extra).collect::<Vec<_>>(), p.events.iter().map(|e| &e.extra).collect::<Vec<_>>());
        assert_eq!(again.events[3].extra, ["X-ONE:2"]);
        // nothing kept can start a line of its own
        let mut ev = p.events[0].clone();
        ev.extra.push("X-BAD:a\r\nDTSTART:19700101".into());
        ev.extra.push("X-BAD2:a\rb".into());
        let out = write("C", None, &[ev]);
        assert!(!out.contains("X-BAD") && out.lines().all(|l| !l.starts_with("DTSTART:1970")));
        // a bare CR inside a line of a file is not kept
        let p = parse("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:c\r\nDTSTART:20261115T100000Z\r\nX-CR:a\rDTEND:1\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n");
        assert!(p.events[0].extra.is_empty());
        // a size limit
        let many: String = (0..2000).map(|i| format!("X-L{i}:{}\r\n", "y".repeat(60))).collect();
        let p = parse(&format!("BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:m\r\nDTSTART:20261115T100000Z\r\n{many}END:VEVENT\r\nEND:VCALENDAR\r\n"));
        let size: usize = p.events[0].extra.iter().map(|l| l.len() + 2).sum();
        assert!(size <= EXTRA_MAX && size > EXTRA_MAX - 100, "{size}");
    }

    #[test]
    fn lines_and_values() {
        assert_eq!(unfold("A:1\r\n  2\r\n\tthree\r\nB:x\n"), vec!["A:1 2three", "B:x"]);
        let l = parse_line("ATTENDEE;CN=\"Doe; John\";ROLE=REQ:mailto:j@x").unwrap();
        assert_eq!(l.param("CN"), Some("Doe; John"));
        assert_eq!(l.value, "mailto:j@x");
        assert_eq!(escape("a,b;c\\d\ne"), "a\\,b\\;c\\\\d\\ne");
        assert_eq!(unescape(&escape("a,b;c\\d\ne")), "a,b;c\\d\ne");
        let long = "é".repeat(60);
        let f = fold(&format!("SUMMARY:{long}"));
        assert!(f.split("\r\n").all(|l| l.len() <= 75));
        assert_eq!(unfold(&f)[0], format!("SUMMARY:{long}"));
        assert_eq!(parse_duration("PT1H30M"), Some(5400));
        assert_eq!(parse_duration("-P1DT2H"), Some(-(DAY + 7200)));
        assert_eq!(parse_duration("P2W"), Some(14 * DAY));
        assert_eq!(parse_duration("P"), None);
        assert_eq!(format_duration(-600), "-PT10M");
        assert_eq!(format_duration(DAY), "P1D");
        assert_eq!(format_duration(DAY + 90), "P1DT1M30S");
        for d in [-600, 0, 3600, DAY, 7 * DAY, DAY + 3660] {
            assert_eq!(parse_duration(&format_duration(d)), Some(d));
        }
    }

    /// Zones only described in the file (Exchange, club sites): summer and winter are right, north and south, and still
    /// are once written in the calendar's own file and read again.
    #[test]
    fn zones_described_in_the_file_change_their_clocks() {
        crate::tz::set_local_for_test(Zone::find("Europe/Paris").unwrap());
        let file = |id: &str, std: (&str, &str, &str), day: (&str, &str, &str)| {
            let part = |k: &str, (from, to, rest): (&str, &str, &str)| {
                format!("BEGIN:{k}\r\nDTSTART:16010101T{}\r\nTZOFFSETFROM:{from}\r\nTZOFFSETTO:{to}\r\nRRULE:{}\r\nEND:{k}\r\n", &rest[..6], &rest[7..])
            };
            format!(
                "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VTIMEZONE\r\nTZID:{id}\r\n{}{}END:VTIMEZONE\r\nBEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Call\r\nDTSTART;TZID={id}:20260115T090000\r\nDTEND;TZID={id}:20260115T100000\r\nRRULE:FREQ=MONTHLY\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
                part("STANDARD", std),
                part("DAYLIGHT", day)
            )
        };
        let sofia = file(
            "Customized Time Zone",
            ("+0300", "+0200", "040000 FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10"),
            ("+0200", "+0300", "030000 FREQ=YEARLY;BYDAY=-1SU;BYMONTH=3"),
        );
        let hobart =
            file("Club time", ("+1100", "+1000", "030000 FREQ=YEARLY;BYDAY=1SU;BYMONTH=4"), ("+1000", "+1100", "020000 FREQ=YEARLY;BYDAY=1SU;BYMONTH=10"));
        for (text, jan, jul) in [(sofia, 7, 6), (hobart, 22, 23)] {
            let one = parse(&text).events;
            let two = parse(&write("T", None, &one)).events;
            for evs in [one, two] {
                let e = &evs[0];
                let z = e.zone();
                let at = |m: u32| Wall::from_naive(z.to_utc(Wall::new(Date::new(2026, m, 15), 9, 0, 0))).hour();
                assert_eq!((at(1), at(7)), (jan, jul), "{}", e.tzid);
                assert_eq!(Wall::from_naive(e.start).hour(), jan);
            }
        }
    }
}
