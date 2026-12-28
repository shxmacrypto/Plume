# calendar: command line, messages, environment, test socket

Read this when you start Plume Calendar from elsewhere (installer, Plume Suite, Run key), pass it files or addresses, drive it in tests, or need its build feature and variables.

## Program

`plume-calendar.exe`, package `plume-calendar` (`apps/calendar/Cargo.toml`). Resources by `build.rs` (`tools/icon_res.rs`, icon `assets/brand/plume-calendar.ico`). Windows subsystem in release builds.

## Command line (`main`)

| Arguments | Effect |
|---|---|
| none | open the window (or bring the running one forward) |
| `file.ics` … | import each existing `.ics` file (`App::open_args`) |
| `webcal://…`, `http(s)://….ics` | open the Subscribe dialog filled in (`ArgAction::AskSubscribe`); nothing is downloaded before OK |
| `--background` | start hidden, icon near the clock only (Run key uses this) |
| `--unregister` | remove the Run value and make a running instance quit; exits at once (used by the uninstaller, `launcher` lists it as the calendar's `unregister` argument) |

Arguments are split with quotes kept together (`split_args`).

## Single instance and messages

- Window mark `PlumeCalendarWindow` (`MARK`). A second launch uses `launch::start` to pass the request through `WM_COPYDATA`.
- Texts understood by the running window (`UiEvent::Opened`): `quit`; `--background` (nothing shown); `open`; otherwise a quoted argument line (imports, subscription dialog; window shown).
- Window messages handled by the hook: `WM_CLOSE` (hide while running near the clock), `sys::WM_TRAY` = `WM_APP + 61` with `WM_LBUTTONUP`, `WM_LBUTTONDBLCLK`, `WM_RBUTTONUP`, `WM_CONTEXTMENU`, `NIN_BALLOONUSERCLICK` (`BALLOON_CLICK`).
- No `mailto:`-like protocol or file association is registered by this program's code.

## Hosts contacted

Only the addresses of subscribed calendars (when subscribing, every hour while running, and on Refresh), through WinINet with Windows' proxy settings and no cookies. `file:///` subscription addresses are read from disk. No update check: the only use of `plume-update` in `apps/calendar/src` is `plume_update::VERSION`, shown on the settings page.

## Cargo feature

`test-hook`: enables `plume-ui/test-hook`, compiles `src/test_hook.rs`, honours `PLUME_CALENDAR_RUN_KEY`. Never in a release.

## Environment variables

| Variable | Builds | Effect |
|---|---|---|
| `PLUME_CALENDAR_DIR` | all | data folder |
| `PLUME_CALENDAR_TZ` | all | zone shown (Windows or IANA name) instead of the PC's |
| `PLUME_CALENDAR_NOACTIVATE` | all | window opens without focus, `sys::show` never activates, the native edit control is hidden while inactive |
| `PLUME_CALENDAR_QUIET_REMINDERS` | all | reminders only in the window and the log |
| `PLUME_CALENDAR_TEST_PORT` | test | opens the test socket; also quiet reminders, 1 s tick, no single-instance hand-off |
| `PLUME_CALENDAR_TEST_TRAY` | all (meaningful in quiet runs) | add the tray icon even when quiet |
| `PLUME_CALENDAR_RUN_KEY` | test | registry key path used instead of the real Run key |
| `PLUME_TEST_FILES`, `PLUME_TEST_SAVE` | test (`plume-ui`) | answers of the Open and Save As dialogs |
| `PLUME_SUITE_THEME`, `PLUME_SUITE_LANG` | `plume-ui` | theme and language when the settings say `system` (see plume-ui docs) |

## Test socket (`src/test_hook.rs`)

One JSON object per line on `127.0.0.1:<PLUME_CALENDAR_TEST_PORT>`, one JSON line back; each command runs on the UI thread.

| `cmd` | Arguments | Effect |
|---|---|---|
| `state` | | view, dates, occurrences, overlays, editor, alerts, `popup`, `tray`, `keep` (closing hides), settings, `next` (event in the sidebar), `understood` (quick-add box: title, start, whole day), `weeks`, `log` |
| `ui_lang` | | current `plume_ui` language code |
| `hits` | | clickable elements with their `Id` as text and rectangles |
| `click`, `dclick`, `rclick` | `id` (e.g. `"Tab(Week)"`) | click, double click, right click on an element |
| `point` | `x`, `y`, `clicks` | click at a point |
| `drag` | `from` (id or point), `to` (id or `[x, y]`) | a drag |
| `type` | `text` | text in the open field |
| `key` | `vk` | a key (to the field when one is open) |
| `go` | `date` (`YYYY-MM-DD`), `view` | show a date in a view |
| `add` | `title`, `start`, `end` (`YYYY-MM-DDTHH:MM`), `all_day`, `rrule`, `alarms` | add an event directly |
| `quick` | `text` | quick add |
| `import` | `path` | import a file |
| `subscribe` | `url` | subscribe (download in the background) |
| `now` | `t` (local `YYYY-MM-DDTHH:MM`) | move the clock (`now_override`) |
| `tick` | | check reminders now |
| `notify` | `title` | show that event's reminder as a Windows notification (in tests only remembered) |
| `popups` | `on` | reminders open the popup window although the run is quiet: only on a desktop of its own |
| `popup` | `click` (e.g. `"Close"`, `"Dismiss(0)"`) | clicks an element of the popup, then its `items` and `hits` (null: no popup) |
| `hover`, `leave`, `place`, `dismiss_toast`, `scroll` (`y`), `repaint` | | helpers |
| `set` | `key`, `value` | a setting (`App::change_setting`) |
| `quit` | | really quit |

The Python driver is in `apps/calendar/tests/ui/test_calendar.py` (class `Cal`).
