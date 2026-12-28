# calendar: files and settings

Read this when you change what Plume Calendar keeps on disk: calendars, events, settings, the reminder clock, the registry value for start with Windows.

## Data folder (`model::data_dir`)

`PLUME_CALENDAR_DIR` if set; in unit tests (`cfg(test)`) a temp folder `plume-calendar-unit-<pid>`; else `%LOCALAPPDATA%\Plume\Calendar` (temp folder if `LOCALAPPDATA` is missing). `Store::dir` can point elsewhere (tests).

| File | Written by | Content |
|---|---|---|
| `calendars.json` | `Store::save_list` | array of `Calendar` |
| `events\<id>.ics` | `Store::save_cal` | all events of one calendar as iCalendar (`ics::write`) |
| `settings.json` | `Settings::save` | `Settings` |
| `reminders.json` | `reminders::save_last` | `{ "last": <unix seconds>, "snoozed": [Due…] }`: the last moment reminders were checked, and those put off |
| `calendars.json.bad`, `<id>.ics.bad`, `.bad2`… | `keep_aside` | unreadable files moved aside at load |
| Today line file | `plume_ui::today::publish` | see plume-ui docs |

Writes of `calendars.json`, the event files, `settings.json` and `reminders.json` go to `<name>.tmp` then rename (`write_atomic`, which also waits for the disk; `Settings::save` and `reminders::save_last` write the same way without that wait). `save_list` and `save_cal` return false when it failed: the calendar is then in `Store::unsaved`, `Store::trouble` is true, and `Store::retry` writes it later.

## `calendars.json` (`Calendar`, serde, every field defaulted)

| Key | Type | Default | Meaning |
|---|---|---|---|
| `id` | string | | hex FNV hash of a fresh UID (`add_calendar`); names `events\<id>.ics` |
| `name` | string | | shown name |
| `color` | `#rrggbb` | first unused of `PALETTE` | `PALETTE` = `#818cf8 #f472b6 #34d399 #fbbf24 #60a5fa #f87171 #a78bfa #2dd4bf #fb923c #94a3b8` |
| `visible` | bool | true | shown in the views (hidden calendars ring no reminders: `occurrences` skips them) |
| `url` | string or null | null | subscription address (makes it read-only) |
| `refreshed` | i64 | 0 | last successful download; 55 minutes ago while one is tried (so that it is tried again in 5 minutes if it fails) |
| `error` | string or null | null | last download error |
| `provider` | string | `local` | `local` or `ics-url` |

No calendar on disk: one named `Personal` (translated) is created. Removing the last calendar creates a new `Personal`.

## Event files

Standard iCalendar as described in [internals-ics.md](internals-ics.md), plus `X-PLUME-COLOR` per event and `X-APPLE-CALENDAR-COLOR` per calendar. In memory an event is `model::Event`:

| Field | Meaning |
|---|---|
| `uid` | `new_uid()` = `<nanos hex>-<pid hex>-<counter hex>@plume-calendar` for events made here |
| `title`, `location`, `notes` | text |
| `color` | `#rrggbb` or `None` (calendar colour) |
| `all_day`, `start`, `end` | floating midnights or UTC instants, end exclusive |
| `tzid` | zone the times were written in |
| `rrule`, `exdates`, `rdates` | series |
| `recurrence_id` | for a changed occurrence: the start it replaces |
| `alarms` | seconds before the start |
| `stamp` | last change (DTSTAMP/LAST-MODIFIED) |
| `extra` | lines of the file this program does not model, written back as they came (see [internals-ics.md](internals-ics.md)) |

The event card does not show `extra`; saving from it keeps the event's lines (`replace_event`, `save_series`; a new changed occurrence takes its series' lines, minus a rule).

## Damaged files at load (`Store::load_in`)

- `calendars.json` missing: empty list. Present but unreadable or not valid JSON: moved aside to `calendars.json.bad` (then `.bad2`…), and the calendars are rebuilt from every `events\*.ics` (name and colour from the file, else `Calendar` and a palette colour; subscription addresses are lost, events are not), then the list is saved. If it cannot even be moved aside, `hold_list` is set and the list is never written during this session.
- An event file that exists but cannot be read is moved aside the same way; if that fails, its id goes to `held` and that calendar is not written before its events could be read or its file moved aside (`Store::release`, tried again by `retry`): what was on disk is then joined to what was added meanwhile.
- A file that is there but holds no `BEGIN:VCALENDAR` (cut short, or full of zeros after a power cut) is moved aside too.
- `read_patiently`: up to 5 retries 150 ms apart (antivirus, sync programs); `NotFound` at once.

## `settings.json` (`Settings`, serde, every field defaulted)

| Key | Type | Default | Values, effect |
|---|---|---|---|
| `theme` | string | `system` | `system` (Plume Suite's look, else Plume Web's, else Windows'), `dark`, `light` |
| `lang` | string | `system` | `system` or a `plume_ui::lang::ALL` code (`en`, `fr`, `es`, `de`, `it`, `pt`, `nl`, `pl`, `tr`, `ja`, `zh`); unknown codes behave as `system` |
| `first_day` | string | `auto` | `auto` (French: Monday; else Windows `LOCALE_IFIRSTDAYOFWEEK`, fallback Sunday), `mon`, `sun`, `sat` |
| `clock` | string | `auto` | `auto` (French: 24 h; else Windows time format has `H`), `24`, `12` |
| `default_reminder` | i64 minutes | 10 | -1 none; the settings page offers None, 0, 5, 10, 30, 60 |
| `week_numbers` | bool | false | ISO week numbers in month and week views |
| `background` | bool | true | closing the window keeps the app near the clock |
| `reminder_style` | string | `popup` | `popup` (Plume window) or `toast` (Windows notification) |
| `view` | string | `month` | last view: `month`, `week`, `day`, `agenda` (saved on every view change) |
| `day_start` | u32 | 7 | first hour shown in week/day views (page offers 0, 6, 7, 8, 9; capped at 23) |

Settings changed in the app are saved at once (`App::change_setting`). Window placement is not saved.

## Registry

`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value `Plume Calendar` = `"<exe>" --background` when start with Windows is on (`sys::set_autostart`). The setting shown is read from the registry at start (`sys::autostart`), not from `settings.json`. Test builds: `PLUME_CALENDAR_RUN_KEY` replaces the key path.

## Nothing else

No account, no cache of the network, no log file (`App::log` is in memory, last 300 lines, for the test hook).
