# calendar: time, dates and time zones

Read this when you change how instants, wall-clock times, all-day dates or time zones are handled: `src/date.rs`, `src/tz.rs`, and the conversions in `src/model.rs` and `src/ui/mod.rs`.

## Representations

| Kind | Type | Meaning |
|---|---|---|
| Instant | `i64` | seconds since 1970-01-01 UTC (`tz::now()`) |
| Date | `Date { y, m, d }` | calendar date without zone; `days()` = days since 1970-01-01, `Date::from_days` back |
| Wall time | `Wall { date, secs }` | date + seconds into the day; `naive()` = `date.days() * DAY + secs` (an instant as if the zone were UTC) |
| All-day value | `i64` | **floating midnight**: `date.days() * DAY` (`DAY` = 86,400). Not an instant: it means that date everywhere |

`Event.start`/`end` are instants for timed events and floating midnights for all-day ones (end exclusive). `Event.tzid` is the zone the event was written in: `""` floating (PC's zone), `"UTC"`, an IANA name, a Windows name, or `UTC±hhmm`.

## `src/date.rs`

Pure arithmetic: `Date::new`, `valid`, `weekday` (0 = Monday), `add_days`, `add_months` (day clamped to the month's length), `add_months_raw` (no clamp, for rule walking), `first_of_month`, `week_start(first)` (first: 0 = Monday … 6 = Sunday), `iso_week`, `iso` (`YYYY-MM-DD`), `compact` (`YYYYMMDD`), `Date::parse_iso` (both forms), `is_leap`, `days_in_month`, `weekday_of(days)`; `Wall::new`, `Wall::from_naive`, `hour`, `minute`, `second`.

## Zones (`Zone`, `src/tz.rs`)

`Zone::Utc`, `Zone::Fixed(seconds east)`, `Zone::Win(DYNAMIC_TIME_ZONE_INFORMATION)` (Windows' own rules, year by year).

`Zone::find(tzid)` (cached in a global `HashMap` behind a `Mutex`):
1. `utc`, `z`, `gmt`, `etc/utc`, `etc/gmt`, `etc/zulu`, `zulu`, `universal` → `Utc`.
2. A path like `/mozilla.org/20050126_1/Europe/Paris` → its IANA tail when the tail is in the table.
3. IANA name in the `IANA` table (about 100 common names: Europe, Africa, Asia, Australia, Pacific, Americas, Atlantic) → the Windows zone of that name (`by_windows_name` over `windows_zones`, read once with `EnumDynamicTimeZoneInformation`).
4. `Etc/GMT±N` → `Fixed` with the POSIX sign inverted (`Etc/GMT-2` is two hours east).
5. `UTC+hh:mm`, `GMT-0530` → `Fixed` (`parse_offset` accepts `+hhmm`, `+hh:mm`, `+hhmmss`).
6. A Windows key name (`Romance Standard Time`), case-insensitive.
7. Any other IANA name through Windows' own list (`icu.dll`, looked up at run time: absent before Windows 10 1903; `windows_of_iana`).
8. Otherwise `None`: the caller uses a VTIMEZONE of the file (`ics::described_zones` gives its changes of the year to `tz::like`, which finds the Windows zone with the same ones; else its standard offset) or the PC's zone.

`Zone::local()`: `PLUME_CALENDAR_TZ` (Windows or IANA name) if set, else `GetDynamicTimeZoneInformation`. Cached per thread until `tz::forget_local` (called on `WM_TIMECHANGE`: the PC moved to another zone). Unit tests use `set_local_for_test`.

Conversions: `to_wall(t)` via `SystemTimeToTzSpecificLocalTimeEx`, `to_utc(wall)` via `TzSpecificLocalTimeToSystemTimeEx` (years clamped to 1601..30000; on failure the bias alone is used). Not established: which instant a wall time inside a spring-forward gap or a fall-back overlap gets (the code leaves it to the Windows function).

`Zone::tzid()`: `UTC`, `UTC±hhmm` for fixed, else the IANA name mapped to that Windows zone when the table has one (first match), else the one Windows gives (`iana_of_windows`), else the Windows name. This is what new events store and what .ics files carry.

`Zone::vtimezone(year)`: `BEGIN:VTIMEZONE` with `STANDARD` and `DAYLIGHT` built from `GetTimeZoneInformationForYear` (`RRULE:FREQ=YEARLY;BYMONTH=m;BYDAY=nDD`, week 5 written as `-1`), or a single `STANDARD` for zones without daylight saving and for fixed offsets; `None` for UTC.

Helpers: `day_start(zone, date)` (UTC instant of local midnight), `date_at(zone, t)`, `floating_date(t)`.

## Where conversions happen

| Place | Conversion |
|---|---|
| Repeating events (`RRule::expand_within`) | wall clock of the event's zone (`Event::zone`: `Utc` for all-day, `Zone::find(tzid)`, else the PC's) |
| `Store::occurrences` | all-day floating dates → local midnights of the PC (`Occ.start/end`); timed instants unchanged |
| Views | instants shown with `Zone::local()` (`App::zone`) |
| Quick add, event card, drag | the PC's zone; new timed events get `tzid = Zone::local().tzid()`, all-day events `""` |
| Saving from the card (`Editor::build`) | timed events are re-written in the PC's zone (their old `tzid` is replaced) |
| Moving by whole days (`Drag::MoveDays`) | same wall-clock times on other days, converted again (DST-safe) |
| `App::to_store` | screen instants → floating midnights for all-day events |
| .ics reading | see [internals-ics.md](internals-ics.md) |

## Display formats (`src/i18n.rs`)

`i18n::time(secs, h24)`, `hour_label`, `long_date`, `long_date_year`, `short_date`, `month_year`, `span`, `first_of_month`, `day`, `day_short`, `day_letter`, `month_short`, `reminder(before)` ("10 minutes before", "At the start", "1 day before", "… after"). Month and weekday names come from `plume_ui::dates` for every language. 24-hour clock: `Settings::h24` (setting `clock` `24`/`12`, else French interface → 24 h, else Windows `LOCALE_STIMEFORMAT` contains `H`). First day of the week: `Settings::week_start` (`mon`/`sun`/`sat`, else French → Monday, else `LOCALE_IFIRSTDAYOFWEEK`, default Sunday).

## Tests

`src/date.rs`: `round_trip`, `weekdays_and_weeks`, `months`. `src/tz.rs`: `paris_offsets_and_dst`, `names`, `summer_time_in_many_countries` (Sofia, Riga, Hobart and others, both hemispheres), `clock_changes_round_trip`, `a_described_zone_is_recognised`. `src/recur.rs`: `dst_keeps_the_wall_clock`, `until_in_utc_against_local_times`. `src/model.rs`: `all_day_and_hidden`, `all_day_series_ending_on_a_utc_time_keep_their_last_day`.
