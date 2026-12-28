# calendar: iCalendar files, import, export, subscriptions

Read this when you change how .ics text is read or written (`src/ics.rs`), how files are imported or exported, or how subscribed calendars are downloaded (`src/net.rs`, `IcsUrl` in `src/model.rs`, `App::subscribe` / `App::refresh_cal`).

## Reading (`ics::parse`)

Hand-written, tolerant, never fails: it returns `Parsed { name, color, events, skipped }`.

1. `unfold`: strips a BOM, splits on `\n` (CR optional), joins lines starting with a space or tab, drops blank lines.
2. `parse_line`: `NAME;PARAM=v;PARAM="q,v":value`. Names upper-cased; parameter values may be quoted or comma lists. Lines without `:` are ignored.
3. First pass over `VTIMEZONE` blocks: for a TZID Windows does not know (`Zone::find` fails), `described_zones` reads its `STANDARD` and `DAYLIGHT` blocks (`Observance`: offsets, start, rule, dates), gives the changes of this year to `tz::like`, and keeps the Windows zone that changes its clocks the same way; none: `Zone::Fixed` with its last standard offset.
4. Second pass, tracking `BEGIN`/`END` depth:
   - Calendar level: name from `X-WR-CALNAME` or `NAME`; colour from `X-APPLE-CALENDAR-COLOR`, `X-WR-CALCOLOR`, `COLOR` or `X-PLUME-COLOR` (first one).
   - `VEVENT` directly under `VCALENDAR`: `UID`, `SUMMARY`, `LOCATION`, `DESCRIPTION` (unescaped: `\n`/`\N` newline, `\x` → x), `DTSTART`, `DTEND`, `DURATION`, `RRULE`, `EXDATE`, `RDATE` (comma lists; an RDATE period `start/end` counts by its start), `RECURRENCE-ID`, `STATUS:CANCELLED`, `COLOR`/`X-PLUME-COLOR`, `DTSTAMP`/`LAST-MODIFIED` (the later becomes `stamp`).
   - `VALARM` inside an event: `TRIGGER` as a duration (`-PT15M`, optional `RELATED=END`) or `VALUE=DATE-TIME` (absolute) becomes an alarm. The other lines of such an alarm are not kept.
   - **Kept lines** (`Event::extra`, `Draft::keep`): every other property line of the event, as it came (unfolded, with its parameters: attendees, categories, `STATUS` other than cancelled, X- lines...), an `RRULE` this program cannot parse (HOURLY...), a `VALARM` without a usable trigger or with `ACTION:NONE` (whole block), and any other component inside the event (whole block, `BEGIN` to `END`). Limit `EXTRA_MAX` = 64 KiB per event (a line or block that does not fit is dropped whole). A line is kept only if `safe_line` accepts it: a property name of letters, digits and `-`, a `:`, and no control character except tab (no CR, no LF). Changed occurrences keep their own lines.
5. `RECURRENCE-ID` is put in the form of its series once the whole file is read (`form_of`, the same conversion as EXDATE and RDATE; the series may come after it). Without its series in the file it keeps its value.
6. Cancelled changed occurrences (`STATUS:CANCELLED` with `RECURRENCE-ID`) become EXDATEs of their series; a cancelled event that is not an occurrence is skipped.

### Dates (`parse_dt`)

- `VALUE=DATE` or 8 characters without `T`: all-day; stored as a floating midnight (days × 86,400) with empty `tzid`.
- `...Z`: UTC; `tzid = "UTC"`.
- With `TZID`: Windows zone through `Zone::find` (IANA or Windows names), else a VTIMEZONE of the file; the stored `tzid` is `Zone::tzid()` (IANA name when the table has one).
- Floating times (no zone): read in the PC's zone, `tzid` empty.
- Hours up to 24, minutes up to 59, seconds clamped to 59; time part must be ASCII digits (non-ASCII values are refused).

### Finishing an event (`finish`)

- No `DTSTART`: skipped (`skipped += 1`).
- End: `DTEND` if not before the start, else start + `DURATION`, else start + 1 day (all-day) or the start itself. An all-day event always lasts at least one day.
- EXDATE/RDATE are put in the series' form: a date on a timed series names that day's occurrence at the series' time of day; a time on an all-day series names its day (a UTC time is rounded to the nearest midnight; other zones use their local date).
- An all-day series whose `UNTIL` is a UTC time gets `Until::Date` = the later of its UTC day and its day on the PC's clock (some programs write the last day's local midnight).
- Missing UID: `<start>-<FNV hash of title>@plume`.
- Alarms become seconds before the start (`before = -trigger`; relative to end: `-(duration + trigger)`; absolute: `start - instant`), deduplicated and sorted.

## Writing (`ics::write`, `write_event`)

```
BEGIN:VCALENDAR / VERSION:2.0 / PRODID:-//Plume//Plume Calendar//EN / CALSCALE:GREGORIAN
X-WR-CALNAME:<name> / X-APPLE-CALENDAR-COLOR:<#rrggbb>
one VTIMEZONE per zone used by timed events (Zone::vtimezone of the event's start year)
VEVENT: UID, DTSTAMP, DTSTART, DTEND, [RECURRENCE-ID], SUMMARY, [LOCATION], [DESCRIPTION],
        [X-PLUME-COLOR], [RRULE], RDATE*, EXDATE*, VALARM* (ACTION:DISPLAY, DESCRIPTION, TRIGGER:-P...)
```

- Kept lines (`Event::extra`) are written before `END:VEVENT`, folded, each checked again by `safe_line`; a kept `RRULE`/`EXRULE` (`names_a_rule`) is skipped when the event has a rule of this program or is a changed occurrence (never two rules).
- `dt_prop`: all-day → `;VALUE=DATE:YYYYMMDD`; UTC zone → `...Z`; otherwise `;TZID=<tzid>:` + wall time in that zone. A floating event (empty tzid) is written in the PC's zone with its TZID.
- RECURRENCE-ID is written in its series' form (RFC 5545 wants the same value type as DTSTART).
- `escape`: `\\`, `\;`, `\,`, `\n`; CR removed. `fold`: 75 octets, never inside a character, continuation lines start with a space, CRLF endings.
- `format_duration`: `PT0S`, `P2W`, `P1D`, `P1DT2H30M`, with `-` for before.

The same writer saves every calendar on disk (`events\<id>.ics`) and exports.

## Import (`App::import_file`, `App::pick_import`, `App::open_args`)

- Sources: the "+" menu (Open dialog, several files), the command line, or a second launch (`WM_COPYDATA`): every argument ending in `.ics` that is a file (`ArgAction::Import`).
- Read as UTF-8 (lossy). No event: toast "Nothing to import in this file".
- **3 events or fewer** go to the default calendar (`Store::default_cal`: first writable visible, else first writable). More, or no writable calendar: a **new calendar** named from the file's calendar name or the file stem, with the file's colour.
- `Store::merge`: same `(UID, RECURRENCE-ID)` replaces, others are appended (one hash map pass; 50,000 events merge at once).
- The view jumps to the first imported event's date; toast "N events imported into <calendar>".

## Export (`App::export_cal`)

Calendar menu → Export .ics: Save As dialog with `<name>.ics` (characters `\/:*?"<>|` replaced by `_`), content `ics::write(name, colour, events)`. Read-only (subscribed) calendars can be exported too.

## Subscriptions

- Added from "+" → Subscribe (dialog with a URL). An address given on the command line or by a second launch (`webcal://…`, or `http…` ending in `.ics`, see `arg_action`) only opens that dialog filled in (`ArgAction::AskSubscribe`): the person confirms with OK.
- `normalize_url`: `webcal://` and `webcals://` become `https://`; no scheme gets `https://`.
- `App::subscribe`: new calendar named after the host, `url` set, provider `ics-url`, then `refresh_cal(i, first = true)`.
- `IcsUrl::pull` (on a thread): `file:///` URLs are read from disk (spaces as `%20`; used by tests and by calendars synced by other programs); others with `net::get_text`. Text without `BEGIN:VCALENDAR` → error `not a calendar`.
- `App::refreshed`: success replaces all events of that calendar (`Store::replace`), sets `refreshed`, clears `error`, and on the first download takes the file's name and colour; failure stores `error` (shown in the sidebar) and toasts only on the first try. A refresh already running for that calendar is not started twice (`refreshing`).
- `App::refresh_due` (every tick): calendars with a URL whose `refreshed` is older than `REFRESH_EVERY` (3,600 s), or still to come (written while the PC's clock was ahead): `refresh_is_due`. Before downloading, `refreshed` becomes `now - 3600 + 300`: a download that fails is due again about 5 minutes later (a success sets `refreshed = now`, so the next one is an hour later); and the list is saved first so a crash during the download does not loop at the next start.
- Subscribed calendars are read-only (`Calendar::read_only` through `Provider::read_only`); their file in `events\` is the last download. "Refresh" in their menu downloads now; "Remove" unsubscribes.

## HTTP (`src/net.rs`)

WinINet, `INTERNET_OPEN_TYPE_PRECONFIG` (Windows proxy settings), flags `INTERNET_FLAG_RELOAD`, `INTERNET_FLAG_NO_CACHE_WRITE`, `INTERNET_FLAG_NO_UI`, `INTERNET_FLAG_NO_COOKIES` (+ `INTERNET_FLAG_SECURE` for https). User agent `UA` is a desktop Chrome string. Timeouts 15 s for connect, send and receive; whole answer `TOTAL` 120 s (3 s in unit tests); at most `MAX` 24 MiB. Only status 200 is accepted (`HTTP <status>` otherwise). Header sent: `Accept: text/calendar, */*`. Redirects follow WinINet's default behaviour.

## Tests

`src/ics.rs`: `unknown_lines_are_written_back`, `reads_a_calendar`, `non_ascii_dates_and_rules_are_skipped`, `round_trip`, `changed_occurrences_keep_the_form_of_their_series`, `changed_occurrences_in_the_other_form_find_their_own`, `lines_and_values`. `src/net.rs`: `a_trickling_answer_ends_at_the_deadline`, `a_whole_answer_is_read`. `src/model.rs`: `a_big_import_is_merged_at_once`, `urls`.
