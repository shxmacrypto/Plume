# calendar: card

Read this first for anything about Plume Calendar: views, events, quick add, repeating events, time zones, .ics import/export, subscriptions, reminders.

Program `plume-calendar.exe`, package `plume-calendar` (`apps/calendar`). Win32 + Direct2D through `plume-ui`; offline except subscribed calendars (WinINet). Window mark `PlumeCalendarWindow` (single instance, arguments handed over by `WM_COPYDATA`). Data in `%LOCALAPPDATA%\Plume\Calendar` (`calendars.json`, `events\<id>.ics`, `settings.json`, `reminders.json`). Threads: the UI thread owns everything; one thread per subscription download; test socket thread in test builds. Stays near the clock (tray) to ring reminders when the window is closed.

## To change X, open Y and read Z

| To change | Open (item) | Read |
|---|---|---|
| Sentences typed in the quick-add box, date/time fields | `src/quickadd.rs` (`parse_in`, word tables) | [internals-quickadd.md](internals-quickadd.md) |
| Repeating events, "this / all events" | `src/recur.rs` (`RRule::expand_within`), `src/model.rs` (`Store::occurrences`, `save_series`) | [internals-recurrence.md](internals-recurrence.md) |
| Time zones, all-day dates, formats | `src/tz.rs` (`Zone`), `src/date.rs`, `src/i18n.rs` | [internals-timezones.md](internals-timezones.md) |
| .ics reading/writing, import, export, subscriptions | `src/ics.rs`, `src/net.rs`, `App::import_file`, `App::refresh_cal` | [internals-ics.md](internals-ics.md) |
| Reminders, popup, notifications, tray, Run key | `src/reminders.rs`, `src/popup.rs`, `src/sys.rs`, `App::deliver` | [internals-reminders.md](internals-reminders.md) |
| Files and settings | `src/model.rs` (`Store::load_in`), `src/settings.rs` | [data.md](data.md) |
| Window state, clicks, drags, keys | `src/ui/mod.rs` (`App::act`, `mouse_down`, `key`) | [ui.md](ui.md), [architecture.md](architecture.md) |
| Drawing of views and overlays | `src/ui/views.rs`, `src/ui/paint.rs`, `src/ui/editor.rs` (`paint_editor`) | [ui.md](ui.md) |
| Arguments, test socket, env variables | `src/main.rs`, `src/test_hook.rs` | [interfaces.md](interfaces.md) |

## Other files

- [features.md](features.md): every user-visible behaviour with limits and defaults.
- [architecture.md](architecture.md): start-up, threads, frame, timers, shutdown.
- [recipes.md](recipes.md): add a quick-add word, a setting, an event field, a provider.
- [tests.md](tests.md): unit tests by subject, driving the window.
- [traps.md](traps.md): invariants (floating all-day dates, series forms, version bump) and Windows quirks.
- `MAP.md`, `SYMBOLS.md` (generated): files and items with their lines.

## Worst traps

1. All-day `start`/`end` are floating midnights (days × 86,400), not instants; convert only for display.
2. EXDATE / RDATE / RECURRENCE-ID must use the series' form (date versus time) or they match nothing.
3. Every store change must go through `Store` methods (save + `touch`), or the cached occurrences go stale and nothing is saved.
4. A quick-add word that means something else in another Plume language belongs in a `*_OWN` table.
5. `cals` and `events` are parallel vectors addressed by index: removing a calendar shifts every index held elsewhere (`OccRef`, peek); keep calendar ids for anything that outlives a click (as Undo does).
