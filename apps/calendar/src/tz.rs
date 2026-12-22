//! Time zones through Windows: events are stored as UTC instants with the TZID they were written in, and shown
//! in the PC's zone. Calendars from elsewhere name their zones the IANA way ("Europe/Paris"), Outlook the Windows
//! way ("Romance Standard Time"): both are understood, through the table below for the common IANA names and Windows'
//! own list (`icu.dll`) for all the others. A zone only described in a file (VTIMEZONE) is the Windows zone that
//! changes its clocks at the same moments (`like`).

use crate::date::{DAY, Date, Wall};
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
};
use windows::{
    Win32::{
        Foundation::SYSTEMTIME,
        System::{
            LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
            Time::{
                DYNAMIC_TIME_ZONE_INFORMATION, EnumDynamicTimeZoneInformation, GetDynamicTimeZoneInformation, GetTimeZoneInformationForYear,
                SystemTimeToTzSpecificLocalTimeEx, TIME_ZONE_INFORMATION, TzSpecificLocalTimeToSystemTimeEx,
            },
        },
    },
    core::{s, w},
};

#[derive(Clone)]
pub enum Zone {
    Utc,
    /// A fixed offset east of UTC, in seconds.
    Fixed(i32),
    /// A Windows time zone (with its daylight saving rules, year by year).
    Win(Box<DYNAMIC_TIME_ZONE_INFORMATION>),
}

impl std::fmt::Debug for Zone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Zone::Utc => write!(f, "UTC"),
            Zone::Fixed(o) => write!(f, "Fixed({o})"),
            Zone::Win(d) => write!(f, "Win({})", wide(&d.TimeZoneKeyName)),
        }
    }
}

fn wide(s: &[u16]) -> String {
    let n = s.iter().position(|&c| c == 0).unwrap_or(s.len());
    String::from_utf16_lossy(&s[..n])
}

fn st_of(w: Wall) -> SYSTEMTIME {
    let y = w.date.y.clamp(1601, 30_000);
    SYSTEMTIME {
        wYear: y as u16,
        wMonth: w.date.m as u16,
        wDayOfWeek: 0,
        wDay: w.date.d as u16,
        wHour: w.hour() as u16,
        wMinute: w.minute() as u16,
        wSecond: w.second() as u16,
        wMilliseconds: 0,
    }
}

fn wall_of(st: &SYSTEMTIME) -> Wall {
    Wall::new(Date::new(st.wYear as i32, st.wMonth as u32, st.wDay as u32), st.wHour as u32, st.wMinute as u32, st.wSecond as u32)
}

/// Common IANA names and their Windows zone.
const IANA: &[(&str, &str)] = &[
    ("Europe/Paris", "Romance Standard Time"),
    ("Europe/Brussels", "Romance Standard Time"),
    ("Europe/Madrid", "Romance Standard Time"),
    ("Europe/Copenhagen", "Romance Standard Time"),
    ("Europe/Berlin", "W. Europe Standard Time"),
    ("Europe/Monaco", "W. Europe Standard Time"),
    ("Europe/Luxembourg", "W. Europe Standard Time"),
    ("Europe/Amsterdam", "W. Europe Standard Time"),
    ("Europe/Rome", "W. Europe Standard Time"),
    ("Europe/Vienna", "W. Europe Standard Time"),
    ("Europe/Zurich", "W. Europe Standard Time"),
    ("Europe/Stockholm", "W. Europe Standard Time"),
    ("Europe/Oslo", "W. Europe Standard Time"),
    ("Europe/Prague", "Central Europe Standard Time"),
    ("Europe/Budapest", "Central Europe Standard Time"),
    ("Europe/Belgrade", "Central Europe Standard Time"),
    ("Europe/Bratislava", "Central Europe Standard Time"),
    ("Europe/Ljubljana", "Central Europe Standard Time"),
    ("Europe/Warsaw", "Central European Standard Time"),
    ("Europe/Zagreb", "Central European Standard Time"),
    ("Europe/London", "GMT Standard Time"),
    ("Europe/Dublin", "GMT Standard Time"),
    ("Europe/Lisbon", "GMT Standard Time"),
    ("Atlantic/Canary", "GMT Standard Time"),
    ("Europe/Athens", "GTB Standard Time"),
    ("Europe/Bucharest", "GTB Standard Time"),
    ("Europe/Helsinki", "FLE Standard Time"),
    ("Europe/Kiev", "FLE Standard Time"),
    ("Europe/Kyiv", "FLE Standard Time"),
    ("Europe/Sofia", "FLE Standard Time"),
    ("Europe/Vilnius", "FLE Standard Time"),
    ("Europe/Riga", "FLE Standard Time"),
    ("Europe/Tallinn", "FLE Standard Time"),
    ("Europe/Istanbul", "Turkey Standard Time"),
    ("Europe/Moscow", "Russian Standard Time"),
    ("Africa/Casablanca", "Morocco Standard Time"),
    ("Africa/Algiers", "W. Central Africa Standard Time"),
    ("Africa/Lagos", "W. Central Africa Standard Time"),
    ("Africa/Tunis", "W. Central Africa Standard Time"),
    ("Africa/Abidjan", "Greenwich Standard Time"),
    ("Africa/Dakar", "Greenwich Standard Time"),
    ("Africa/Cairo", "Egypt Standard Time"),
    ("Africa/Johannesburg", "South Africa Standard Time"),
    ("Africa/Nairobi", "E. Africa Standard Time"),
    ("Indian/Reunion", "Mauritius Standard Time"),
    ("Indian/Mauritius", "Mauritius Standard Time"),
    ("Asia/Dubai", "Arabian Standard Time"),
    ("Asia/Jerusalem", "Israel Standard Time"),
    ("Asia/Beirut", "Middle East Standard Time"),
    ("Asia/Riyadh", "Arab Standard Time"),
    ("Asia/Tehran", "Iran Standard Time"),
    ("Asia/Karachi", "Pakistan Standard Time"),
    ("Asia/Kolkata", "India Standard Time"),
    ("Asia/Calcutta", "India Standard Time"),
    ("Asia/Dhaka", "Bangladesh Standard Time"),
    ("Asia/Bangkok", "SE Asia Standard Time"),
    ("Asia/Ho_Chi_Minh", "SE Asia Standard Time"),
    ("Asia/Jakarta", "SE Asia Standard Time"),
    ("Asia/Shanghai", "China Standard Time"),
    ("Asia/Hong_Kong", "China Standard Time"),
    ("Asia/Singapore", "Singapore Standard Time"),
    ("Asia/Manila", "Singapore Standard Time"),
    ("Asia/Kuala_Lumpur", "Singapore Standard Time"),
    ("Asia/Taipei", "Taipei Standard Time"),
    ("Asia/Tokyo", "Tokyo Standard Time"),
    ("Asia/Seoul", "Korea Standard Time"),
    ("Australia/Perth", "W. Australia Standard Time"),
    ("Australia/Adelaide", "Cen. Australia Standard Time"),
    ("Australia/Brisbane", "E. Australia Standard Time"),
    ("Australia/Sydney", "AUS Eastern Standard Time"),
    ("Australia/Melbourne", "AUS Eastern Standard Time"),
    ("Australia/Hobart", "Tasmania Standard Time"),
    ("Australia/Darwin", "AUS Central Standard Time"),
    ("Pacific/Noumea", "Central Pacific Standard Time"),
    ("Pacific/Auckland", "New Zealand Standard Time"),
    ("Pacific/Tahiti", "Hawaiian Standard Time"),
    ("Pacific/Honolulu", "Hawaiian Standard Time"),
    ("America/Anchorage", "Alaskan Standard Time"),
    ("America/Los_Angeles", "Pacific Standard Time"),
    ("America/Vancouver", "Pacific Standard Time"),
    ("America/Phoenix", "US Mountain Standard Time"),
    ("America/Denver", "Mountain Standard Time"),
    ("America/Edmonton", "Mountain Standard Time"),
    ("America/Boise", "Mountain Standard Time"),
    ("America/Chicago", "Central Standard Time"),
    ("America/Winnipeg", "Central Standard Time"),
    ("America/Mexico_City", "Central Standard Time (Mexico)"),
    ("America/New_York", "Eastern Standard Time"),
    ("America/Toronto", "Eastern Standard Time"),
    ("America/Detroit", "Eastern Standard Time"),
    ("America/Halifax", "Atlantic Standard Time"),
    ("America/Martinique", "SA Western Standard Time"),
    ("America/Guadeloupe", "SA Western Standard Time"),
    ("America/Cayenne", "SA Eastern Standard Time"),
    ("America/St_Johns", "Newfoundland Standard Time"),
    ("America/Sao_Paulo", "E. South America Standard Time"),
    ("America/Argentina/Buenos_Aires", "Argentina Standard Time"),
    ("America/Buenos_Aires", "Argentina Standard Time"),
    ("America/Bogota", "SA Pacific Standard Time"),
    ("America/Lima", "SA Pacific Standard Time"),
    ("America/Santiago", "Pacific SA Standard Time"),
    ("Atlantic/Reykjavik", "Greenwich Standard Time"),
];

static CACHE: Mutex<Option<HashMap<String, Option<Zone>>>> = Mutex::new(None);

// SAFETY: a DYNAMIC_TIME_ZONE_INFORMATION is plain data (numbers and fixed arrays).
unsafe impl Send for Zone {}

/// Every zone Windows knows, read once.
fn windows_zones() -> &'static [DYNAMIC_TIME_ZONE_INFORMATION] {
    static ALL: OnceLock<Vec<DYNAMIC_TIME_ZONE_INFORMATION>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut out = Vec::new();
        for i in 0..1000 {
            let mut d = DYNAMIC_TIME_ZONE_INFORMATION::default();
            if unsafe { EnumDynamicTimeZoneInformation(i, &mut d) } != 0 {
                break;
            }
            out.push(d);
        }
        out
    })
}

fn by_windows_name(name: &str) -> Option<Zone> {
    windows_zones().iter().find(|d| wide(&d.TimeZoneKeyName).eq_ignore_ascii_case(name)).map(|d| Zone::Win(Box::new(*d)))
}

/// Windows' own list of zone names (`icu.dll`, Windows 10 1903 and later; looked up at run time so that an older
/// Windows still starts Plume Calendar).
struct Icu {
    to_windows: unsafe extern "C" fn(*const u16, i32, *mut u16, i32, *mut i32) -> i32,
    to_iana: unsafe extern "C" fn(*const u16, i32, *const u8, *mut u16, i32, *mut i32) -> i32,
}

fn icu() -> Option<&'static Icu> {
    static ICU: OnceLock<Option<Icu>> = OnceLock::new();
    ICU.get_or_init(|| unsafe {
        let lib = LoadLibraryExW(w!("icu.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let to_windows = GetProcAddress(lib, s!("ucal_getWindowsTimeZoneID"))?;
        let to_iana = GetProcAddress(lib, s!("ucal_getTimeZoneIDForWindowsID"))?;
        // SAFETY: the signatures of icu.h (UChar = u16, UErrorCode = i32); the library is never unloaded.
        Some(Icu {
            to_windows: std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "C" fn(*const u16, i32, *mut u16, i32, *mut i32) -> i32>(
                to_windows,
            ),
            to_iana: std::mem::transmute::<
                unsafe extern "system" fn() -> isize,
                unsafe extern "C" fn(*const u16, i32, *const u8, *mut u16, i32, *mut i32) -> i32,
            >(to_iana),
        })
    })
    .as_ref()
}

/// The Windows zone of any IANA name Windows knows ("Europe/Sofia" → "FLE Standard Time").
fn windows_of_iana(id: &str) -> Option<String> {
    if id.len() > 100 || !id.is_ascii() {
        return None;
    }
    let id: Vec<u16> = id.encode_utf16().collect();
    let (mut out, mut err) = ([0u16; 128], 0i32);
    let n = unsafe { (icu()?.to_windows)(id.as_ptr(), id.len() as i32, out.as_mut_ptr(), out.len() as i32, &mut err) };
    (err <= 0 && n > 0 && (n as usize) < out.len()).then(|| String::from_utf16_lossy(&out[..n as usize]))
}

/// The IANA name of a Windows zone that the table does not have.
fn iana_of_windows(name: &str) -> Option<String> {
    let id: Vec<u16> = name.encode_utf16().collect();
    let (mut out, mut err) = ([0u16; 128], 0i32);
    let n = unsafe { (icu()?.to_iana)(id.as_ptr(), id.len() as i32, std::ptr::null(), out.as_mut_ptr(), out.len() as i32, &mut err) };
    (err <= 0 && n > 0 && (n as usize) < out.len()).then(|| String::from_utf16_lossy(&out[..n as usize]))
}

/// The Windows zone that changes its clocks like one described in a file: `changes` are its moments of change in a
/// year (UTC instant, seconds east of UTC before, after). The zones of the table first: their name means something
/// to every other program.
pub fn like(changes: &[(i64, i32, i32)]) -> Option<Zone> {
    if changes.is_empty() {
        return None;
    }
    let fits = |z: &Zone| changes.iter().all(|&(t, before, after)| z.offset_at(t - 1) == before as i64 && z.offset_at(t) == after as i64);
    let known = |d: &DYNAMIC_TIME_ZONE_INFORMATION| IANA.iter().any(|(_, w)| *w == wide(&d.TimeZoneKeyName));
    let mut found: Vec<&DYNAMIC_TIME_ZONE_INFORMATION> = windows_zones().iter().collect();
    found.sort_by_key(|d| !known(d));
    found.into_iter().map(|d| Zone::Win(Box::new(*d))).find(fits)
}

/// "+0100", "-0530", "+01:00" → seconds east of UTC.
pub fn parse_offset(s: &str) -> Option<i32> {
    let s = s.trim();
    let (sign, rest) = match s.as_bytes().first()? {
        b'+' => (1, &s[1..]),
        b'-' => (-1, &s[1..]),
        _ => return None,
    };
    let digits: String = rest.chars().filter(|c| c.is_ascii_digit()).collect();
    if digits.len() < 4 {
        return None;
    }
    let h: i32 = digits[..2].parse().ok()?;
    let m: i32 = digits[2..4].parse().ok()?;
    let sec: i32 = if digits.len() >= 6 { digits[4..6].parse().ok()? } else { 0 };
    Some(sign * (h * 3600 + m * 60 + sec))
}

impl Zone {
    /// The zone of a TZID, if Windows knows it (directly, or through an IANA name).
    pub fn find(tzid: &str) -> Option<Zone> {
        let id = tzid.trim().trim_matches('"');
        if id.is_empty() {
            return None;
        }
        let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let map = cache.get_or_insert_with(HashMap::new);
        if let Some(z) = map.get(id) {
            return z.clone();
        }
        let z = Self::lookup(id);
        map.insert(id.to_string(), z.clone());
        z
    }

    fn lookup(id: &str) -> Option<Zone> {
        let lower = id.to_ascii_lowercase();
        if matches!(lower.as_str(), "utc" | "z" | "gmt" | "etc/utc" | "etc/gmt" | "etc/zulu" | "zulu" | "universal") {
            return Some(Zone::Utc);
        }
        // "/mozilla.org/20050126_1/Europe/Paris", "/Europe/Paris": the IANA name is at the end
        let mut tail = id;
        for (k, _) in id.match_indices('/') {
            let rest = &id[k + 1..];
            if IANA.iter().any(|(i, _)| i.eq_ignore_ascii_case(rest)) {
                tail = rest;
                break;
            }
        }
        if let Some((_, win)) = IANA.iter().find(|(i, _)| i.eq_ignore_ascii_case(tail)) {
            return by_windows_name(win);
        }
        if let Some(rest) = lower.strip_prefix("etc/gmt") {
            // POSIX sign: Etc/GMT-2 is two hours east
            return rest.parse::<i32>().ok().filter(|h| h.abs() <= 14).map(|h| Zone::Fixed(-h * 3600));
        }
        if let Some(o) = lower.strip_prefix("utc").or_else(|| lower.strip_prefix("gmt")).and_then(parse_offset) {
            return Some(Zone::Fixed(o));
        }
        by_windows_name(id).or_else(|| {
            // the whole list of Windows; for a path, its last two parts, or three ("America/Indiana/Knox")
            let parts: Vec<&str> = id.split('/').filter(|p| !p.is_empty()).collect();
            let ends = [parts.len(), 3, 2].into_iter().filter(|n| *n <= parts.len()).map(|n| parts[parts.len() - n..].join("/"));
            ends.into_iter().find_map(|name| windows_of_iana(&name)).and_then(|w| by_windows_name(&w))
        })
    }

    /// The PC's zone (PLUME_CALENDAR_TZ, a Windows or IANA name, replaces it for tests).
    pub fn local() -> Zone {
        LOCAL.with(|l| {
            l.borrow_mut()
                .get_or_insert_with(|| {
                    if let Some(z) = std::env::var("PLUME_CALENDAR_TZ").ok().and_then(|n| Zone::find(&n)) {
                        return z;
                    }
                    let mut d = DYNAMIC_TIME_ZONE_INFORMATION::default();
                    unsafe { GetDynamicTimeZoneInformation(&mut d) };
                    Zone::Win(Box::new(d))
                })
                .clone()
        })
    }

    /// The Windows name ("Romance Standard Time"), for Windows zones.
    pub fn windows_name(&self) -> Option<String> {
        match self {
            Zone::Win(d) => Some(wide(&d.TimeZoneKeyName)).filter(|n| !n.is_empty()),
            _ => None,
        }
    }

    /// The name written in .ics files: IANA when the table has one, else the Windows name.
    pub fn tzid(&self) -> String {
        match self {
            Zone::Utc => "UTC".into(),
            Zone::Fixed(o) => format!("UTC{}{:02}{:02}", if *o < 0 { '-' } else { '+' }, o.abs() / 3600, o.abs() / 60 % 60),
            Zone::Win(_) => {
                let win = self.windows_name().unwrap_or_default();
                IANA.iter().find(|(_, w)| *w == win).map(|(i, _)| i.to_string()).or_else(|| iana_of_windows(&win)).unwrap_or(win)
            }
        }
    }

    /// Wall-clock time in this zone at the UTC instant `t` (seconds since 1970).
    pub fn to_wall(&self, t: i64) -> Wall {
        match self {
            Zone::Utc => Wall::from_naive(t),
            Zone::Fixed(o) => Wall::from_naive(t + *o as i64),
            Zone::Win(d) => {
                let utc = st_of(Wall::from_naive(t));
                let mut out = SYSTEMTIME::default();
                if unsafe { SystemTimeToTzSpecificLocalTimeEx(Some(&**d), &utc, &mut out) }.is_ok() {
                    wall_of(&out)
                } else {
                    Wall::from_naive(t - d.Bias as i64 * 60)
                }
            }
        }
    }

    /// The UTC instant of a wall-clock time in this zone.
    pub fn to_utc(&self, w: Wall) -> i64 {
        match self {
            Zone::Utc => w.naive(),
            Zone::Fixed(o) => w.naive() - *o as i64,
            Zone::Win(d) => {
                let local = st_of(w);
                let mut out = SYSTEMTIME::default();
                if unsafe { TzSpecificLocalTimeToSystemTimeEx(Some(&**d), &local, &mut out) }.is_ok() {
                    wall_of(&out).naive()
                } else {
                    w.naive() + d.Bias as i64 * 60
                }
            }
        }
    }

    /// Seconds east of UTC at the instant `t`.
    pub fn offset_at(&self, t: i64) -> i64 {
        self.to_wall(t).naive() - t
    }

    /// A VTIMEZONE block for .ics files (rules of `year`), or None for UTC.
    pub fn vtimezone(&self, year: i32) -> Option<String> {
        let tzid = self.tzid();
        let fmt_off = |sec: i32| format!("{}{:02}{:02}", if sec < 0 { '-' } else { '+' }, sec.abs() / 3600, sec.abs() / 60 % 60);
        match self {
            Zone::Utc => None,
            Zone::Fixed(o) => Some(format!(
                "BEGIN:VTIMEZONE\r\nTZID:{tzid}\r\nBEGIN:STANDARD\r\nDTSTART:19700101T000000\r\nTZOFFSETFROM:{0}\r\nTZOFFSETTO:{0}\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n",
                fmt_off(*o)
            )),
            Zone::Win(d) => {
                let mut tzi = TIME_ZONE_INFORMATION::default();
                if unsafe { GetTimeZoneInformationForYear(year.clamp(1601, 30_000) as u16, Some(&**d), &mut tzi) }.is_err() {
                    return None;
                }
                let std_off = -(tzi.Bias + tzi.StandardBias) * 60;
                let dst_off = -(tzi.Bias + tzi.DaylightBias) * 60;
                let mut s = format!("BEGIN:VTIMEZONE\r\nTZID:{tzid}\r\n");
                if tzi.StandardDate.wMonth == 0 || tzi.DaylightDate.wMonth == 0 {
                    s += &format!(
                        "BEGIN:STANDARD\r\nDTSTART:19700101T000000\r\nTZOFFSETFROM:{0}\r\nTZOFFSETTO:{0}\r\nEND:STANDARD\r\n",
                        fmt_off(-tzi.Bias * 60)
                    );
                } else {
                    let rule = |st: &SYSTEMTIME| {
                        let n = if st.wDay >= 5 { -1 } else { st.wDay as i32 };
                        let day = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"][st.wDayOfWeek as usize % 7];
                        (format!("19700101T{:02}{:02}00", st.wHour, st.wMinute), format!("FREQ=YEARLY;BYMONTH={};BYDAY={n}{day}", st.wMonth))
                    };
                    let (sd, sr) = rule(&tzi.StandardDate);
                    let (dd, dr) = rule(&tzi.DaylightDate);
                    s += &format!(
                        "BEGIN:STANDARD\r\nDTSTART:{sd}\r\nRRULE:{sr}\r\nTZOFFSETFROM:{}\r\nTZOFFSETTO:{}\r\nEND:STANDARD\r\n",
                        fmt_off(dst_off),
                        fmt_off(std_off)
                    );
                    s += &format!(
                        "BEGIN:DAYLIGHT\r\nDTSTART:{dd}\r\nRRULE:{dr}\r\nTZOFFSETFROM:{}\r\nTZOFFSETTO:{}\r\nEND:DAYLIGHT\r\n",
                        fmt_off(std_off),
                        fmt_off(dst_off)
                    );
                }
                s += "END:VTIMEZONE\r\n";
                Some(s)
            }
        }
    }
}

thread_local! { static LOCAL: std::cell::RefCell<Option<Zone>> = const { std::cell::RefCell::new(None) }; }

/// The PC's zone may have changed (a journey, the settings of Windows): it is asked again at the next use.
pub fn forget_local() {
    LOCAL.with(|l| *l.borrow_mut() = None);
}

/// Unit tests: the PC's zone for the calling thread only (east or west of UTC, whatever the test PC's zone).
#[cfg(test)]
pub fn set_local_for_test(z: Zone) {
    LOCAL.with(|l| *l.borrow_mut() = Some(z));
}

/// Seconds since 1970, UTC.
pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Midnight (UTC instant) starting `date` in `zone`.
pub fn day_start(zone: &Zone, date: Date) -> i64 {
    zone.to_utc(Wall { date, secs: 0 })
}

/// The date at instant `t` in `zone`.
pub fn date_at(zone: &Zone, t: i64) -> Date {
    zone.to_wall(t).date
}

/// An all-day date stored as an instant (UTC midnight), back to its date.
pub fn floating_date(t: i64) -> Date {
    Date::from_days(t.div_euclid(DAY))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paris_offsets_and_dst() {
        let z = Zone::find("Europe/Paris").expect("Windows knows Paris");
        assert_eq!(z.tzid(), "Europe/Paris");
        // winter: UTC+1, summer: UTC+2
        let jan = z.to_utc(Wall::new(Date::new(2026, 1, 15), 9, 0, 0));
        assert_eq!(Wall::from_naive(jan), Wall::new(Date::new(2026, 1, 15), 8, 0, 0));
        let jul = z.to_utc(Wall::new(Date::new(2026, 7, 15), 9, 0, 0));
        assert_eq!(Wall::from_naive(jul), Wall::new(Date::new(2026, 7, 15), 7, 0, 0));
        assert_eq!(z.to_wall(jul), Wall::new(Date::new(2026, 7, 15), 9, 0, 0));
        assert_eq!(z.offset_at(jul), 7200);
        // the change on 25 October 2026 at 03:00 local
        let before = z.to_utc(Wall::new(Date::new(2026, 10, 24), 12, 0, 0));
        let after = z.to_utc(Wall::new(Date::new(2026, 10, 26), 12, 0, 0));
        assert_eq!(z.offset_at(before), 7200);
        assert_eq!(z.offset_at(after), 3600);
        let vt = z.vtimezone(2026).unwrap();
        assert!(vt.contains("BYMONTH=10;BYDAY=-1SU"), "{vt}");
        assert!(vt.contains("TZOFFSETTO:+0200"));
    }

    #[test]
    fn names() {
        assert!(matches!(Zone::find("UTC"), Some(Zone::Utc)));
        assert!(matches!(Zone::find("Etc/GMT-2"), Some(Zone::Fixed(7200))));
        assert_eq!(Zone::find("Romance Standard Time").unwrap().tzid(), "Europe/Paris");
        assert_eq!(Zone::find("/mozilla.org/20050126_1/America/New_York").unwrap().windows_name().as_deref(), Some("Eastern Standard Time"));
        assert!(Zone::find("Nowhere/Atlantis").is_none());
        assert_eq!(parse_offset("-0530"), Some(-19_800));
        let ny = Zone::find("America/New_York").unwrap();
        assert_eq!(ny.to_wall(Date::new(2026, 3, 9).days() * DAY + 12 * 3600).hour(), 8); // EDT, UTC-4
    }

    /// Every zone of Windows' own list, not only those of the table; the wall clock is right all year round, north and
    /// south of the equator.
    #[test]
    fn summer_time_in_many_countries() {
        let at = |tz: &str, m: u32| {
            let z = Zone::find(tz).unwrap_or_else(|| panic!("{tz} unknown"));
            Wall::from_naive(z.to_utc(Wall::new(Date::new(2026, m, 1), 9, 0, 0))).hour()
        };
        for tz in ["Europe/Sofia", "Europe/Riga", "Europe/Vilnius", "Europe/Tallinn", "Europe/Chisinau", "Europe/Mariehamn"] {
            assert_eq!((at(tz, 1), at(tz, 7)), (7, 6), "{tz}");
        }
        for tz in ["Europe/Bratislava", "Europe/Ljubljana", "Europe/Sarajevo", "Europe/Skopje", "Europe/Malta", "Europe/Andorra"] {
            assert_eq!((at(tz, 1), at(tz, 7)), (8, 7), "{tz}");
        }
        // summer is in January
        assert_eq!((at("Australia/Hobart", 1), at("Australia/Hobart", 7)), (22, 23));
        assert_eq!((at("Pacific/Auckland", 1), at("Pacific/Auckland", 7)), (20, 21));
        assert_eq!((at("America/Santiago", 1), at("America/Santiago", 7)), (12, 13));
        assert_eq!((at("America/Boise", 1), at("America/Boise", 7)), (16, 15));
        assert_eq!((at("Asia/Manila", 1), at("Asia/Manila", 7)), (1, 1));
        assert_eq!((at("Asia/Kathmandu", 1), at("Asia/Yangon", 7)), (3, 2));
        // a longer path, as some programs write them; what is written back is found again
        assert!(Zone::find("/mozilla.org/20050126_1/Australia/Hobart").is_some());
        for tz in ["Australia/Hobart", "Europe/Sofia", "Asia/Kathmandu"] {
            let z = Zone::find(tz).unwrap();
            assert_eq!(Zone::find(&z.tzid()).unwrap().windows_name(), z.windows_name(), "{tz} -> {}", z.tzid());
        }
        assert_eq!(Zone::find("Australia/Hobart").unwrap().tzid(), "Australia/Hobart");
    }

    /// Hour by hour over two years, in zones of both hemispheres: an instant shown on the wall clock and read back is
    /// the same instant, but for the hour that a clock set back shows twice; a time that a clock set forward skips
    /// falls just after the change, never before the event's own day.
    #[test]
    fn clock_changes_round_trip() {
        for tz in [
            "Europe/Paris",
            "Europe/Sofia",
            "Europe/Riga",
            "America/New_York",
            "Australia/Hobart",
            "Pacific/Auckland",
            "America/Santiago",
            "Australia/Lord_Howe",
        ] {
            let z = Zone::find(tz).unwrap();
            let t0 = Date::new(2026, 1, 1).days() * DAY;
            let (mut twice, mut last) = (0, z.offset_at(t0));
            for k in 0..(2 * 365 * 48) {
                let t = t0 + k * 1800;
                let w = z.to_wall(t);
                let back = z.to_utc(w);
                if back != t {
                    twice += 1;
                    assert_eq!((back - t).abs() % 1800, 0, "{tz} {w:?}");
                    assert_eq!(z.to_wall(back), w, "{tz}: {t} -> {w:?} -> {back}");
                }
                let off = z.offset_at(t);
                if off > last {
                    // the skipped half hour: a wall time that does not exist
                    let gone = Wall::from_naive(z.to_wall(t - 1800).naive() + 1800);
                    let got = z.to_wall(z.to_utc(gone));
                    assert!(got > gone && got.naive() - gone.naive() <= 3600, "{tz}: {gone:?} -> {got:?}");
                }
                last = off;
            }
            assert!((2..=4).contains(&twice), "{tz}: {twice}");
        }
    }

    /// A zone only described by its changes is the Windows zone that has the same ones.
    #[test]
    fn a_described_zone_is_recognised() {
        let hobart = Zone::find("Australia/Hobart").unwrap();
        let spring = hobart.to_utc(Wall::new(Date::new(2026, 10, 4), 3, 0, 0));
        let autumn = hobart.to_utc(Wall::new(Date::new(2026, 4, 5), 12, 0, 0)) - 10 * 3600;
        assert_eq!((hobart.offset_at(autumn - 1), hobart.offset_at(autumn)), (39_600, 36_000));
        let z = like(&[(autumn, 39_600, 36_000), (spring, 36_000, 39_600)]).expect("found");
        let jan = Date::new(2027, 1, 10).days() * DAY;
        assert_eq!(z.offset_at(jan), 39_600);
        assert!(like(&[(autumn, 39_600, 36_001)]).is_none() && like(&[]).is_none());
    }
}
