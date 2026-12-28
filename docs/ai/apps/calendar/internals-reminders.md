# calendar: reminders, popup, tray icon, start with Windows

Read this when you change when a reminder rings, how it is shown (in the window, Plume popup, Windows notification), snooze, the icon near the clock, running in the background, or start with Windows: `src/reminders.rs`, `src/popup.rs`, `src/sys.rs`, `App::check_reminders` / `App::deliver` in `src/ui/mod.rs`, and the window hook in `src/main.rs`.

## Storage of reminders

`Event.alarms: Vec<i64>`: seconds **before** the start (0 = at the start, negative = after). Read from `VALARM` (see [internals-ics.md](internals-ics.md)) and written back as `TRIGGER:-P...`. The event card edits them all (`Editor.reminders`, sorted; `toggle_reminder` adds or removes one of `REMINDERS` = 0, 5 min, 10 min, 15 min, 30 min, 1 h, 2 h, 1 day, 2 days, or empties the list); an alarm that is not in that list is offered too. New events get `Settings::default_reminder` minutes (default 10; -1 none); new all-day events from the card start with none; quick-add gives the default only to timed events.

## When they are checked

- Timer `TICK` every 30 s (every 1 s when `quiet`: tests), and once at start (`main`).
- `App::check_reminders`: publishes the Today line, then `reminders::due(store, last_check, now)` plus snoozed reminders whose time came; sets `last_check = now`; saves it (`reminders::save_last`) at once when something rang, else every five minutes (`reminders::to_write`), at the next check when it could not be written, never when the clock is overridden by a test.
- A reminder that was put off is looked up again when its time comes (`reminders::again`): shown with its event's present name, place and times; silent when the event was deleted, hidden, or moved to a time it will ring for by itself. The same title at the same start counts as the same event (published calendars that change their UIDs); with a calendar that could not be read (`held`), it is shown as it was.
- At start, `last_check` = the saved `last` (from `reminders.json`) but never more than 15 minutes in the past, and never in the future: reminders missed while Plume Calendar was not running ring if they fell due less than 15 minutes ago; older ones are dropped.
- `reminders::due(from, to]`: looks for occurrences in a window widened by the largest and smallest alarm within ±30 days (`NEAR`), then once for each different alarm further away (`FAR`, up to ten years, 64 of them at most), all within one budget (`Store::occurrences_within`); keeps each `(occurrence, alarm)` whose `start - alarm` is in `(from, to]`, sorted by time, deduplicated by `Due::key` = `(uid, start, before)`.
- `Due` carries `cal`, `ev`, `uid`, `title`, `location`, `start`, `end`, `all_day`, `before`, `at`, `color`, `rid`.

## How they are shown (`App::deliver`, all those of a check together)

1. **In the window** when `quiet` or when the window is visible, not minimised and active: added to `App::alerts` (once per key), painted as cards (`paint_alerts`) with Snooze (`Id::AlertSnooze`), Dismiss (`Id::AlertDismiss`) and Open (`Id::AlertOpen`).
2. Otherwise, setting `reminder_style == "toast"`: `App::notify_toast` → `sys::notify` (a balloon notification `NIIF_USER` from the tray icon; the icon is added if missing and then removed at quit). One notification for the whole check (`popup::notice`: the first reminder, the names of the next two events, how many more), because Windows does not say which one was clicked. The first reminder is kept in `toast_due`; a click comes back as `WM_TRAY` + `NIN_BALLOONUSERCLICK` → `App::toast_clicked` → `open_due`.
3. Otherwise (`"popup"`, default): the Plume popup (`show_popup`, once the event is over: `Popup::add` to the one that is open, else `popup::open`). A window of 360 px wide, `TITLE_H + 8 + 112` px per reminder (up to 4 shown, `SHOWN`, with "N more" under them), placed at the bottom right of the work area, always on top, not in the taskbar, opened without activation. Each card: colour bar, title, `popup::when` text ("In 10 min · 12:30", "Starting now", "Started 5 min ago", "Today · All day", a long date when 2 h or more away) and location; buttons 5 min / 30 min / 1 h (`SNOOZES`) and Dismiss; clicking the card opens the event's day. Its close button takes away the reminders that are shown; those that waited come up. A timer of 30 s writes "In 10 min" again. A popup that closes tells the app (`app.popup = None`, only if it is still that one).

Snooze (`App::snooze`): `at = now + minutes`; kept in `snoozed`, and in `reminders.json` (`save_last`): it rings after a restart too. Open (`App::open_due`): day view (unless week view is current), scrolled to an hour before, window shown.

Test builds with `PLUME_CALENDAR_TEST_PORT`, or `PLUME_CALENDAR_QUIET_REMINDERS`: `quiet` = reminders only in the window and the log (`App::log`), never popups or notifications.

## Running near the clock

- Setting `background` (default on): closing the window hides it (`WM_CLOSE` intercepted by the hook in `main` while `keep` is true); reminders keep ringing.
- Tray icon (`sys::tray_add`, message `WM_TRAY` = `WM_APP + 61`): left click or double click shows the window; right click opens a menu Open / Quit (`MENU_OPEN` 1, `MENU_QUIT` 2). Quit clears `keep` and posts `WM_CLOSE`.
- The icon is added at start when `background` is on or the window starts hidden (`--background`): `wants_icon` in `main` (not in quiet test runs unless `PLUME_CALENDAR_TEST_TRAY`), or when the setting is turned on.
- `App::shutdown` (window really closing): saves `last_check`, removes the icon, closes the popup.

## Start with Windows

`sys::set_autostart(on)`: value `Plume Calendar` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` = `"<exe path>" --background` (test builds: the key named by `PLUME_CALENDAR_RUN_KEY`). Off deletes the value. `sys::autostart()` reads whether it exists. `--background` starts with the window hidden and the tray icon only. `--unregister` (used by the uninstaller) removes the value and tells a running instance `quit`.

## Today page line (`src/today.rs`)

At each check: occurrences from one day ago to two days ahead that are not over, as `Kind::CalendarEvent` lines with title, start, end, all-day flag and `due` = start minus the largest alarm; sorted by start (timed before all-day on the same start), at most `MAX` = 6. Written with `plume_ui::today::publish` in the data folder. Unlike Plume Mail's line, it contains event titles.

## Tests

`src/reminders.rs`: `rings_once_at_the_right_time`, `reminders_of_long_before_ring_too`, `a_reminder_put_off_follows_its_event`, `idle_checks_write_little`. `src/popup.rs`: `several_reminders_make_one_notification`. `src/main.rs`: `a_hidden_start_has_its_icon`. `src/today.rs`: `next_events_in_order`. The test hook commands `now`, `tick`, `notify`, `popups`, `popup` drive reminders from scripts (see [interfaces.md](interfaces.md)).
