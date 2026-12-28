# calendar: architecture

Read this when you change start-up, the single instance, threads, timers, how state flows from the store to the screen, or shutdown of Plume Calendar.

## Modules

| Module | Role |
|---|---|
| `src/main.rs` | arguments, single instance, window creation, tray hook, timers start |
| `src/ui/mod.rs` | `App`: all state and input; event creation/edit/move/delete; calendars; reminders delivery |
| `src/ui/paint.rs`, `src/ui/views.rs`, `src/ui/editor.rs`, `src/ui/settings_view.rs` | drawing and the event card |
| `src/model.rs` | `Store` (calendars + events, files), `Event`, `Calendar`, `Occ`, `Provider`/`IcsUrl` |
| `src/ics.rs`, `src/recur.rs`, `src/tz.rs`, `src/date.rs` | formats and time |
| `src/quickadd.rs` | sentences to events |
| `src/reminders.rs`, `src/popup.rs`, `src/sys.rs`, `src/today.rs` | reminders and Windows shell parts |
| `src/net.rs` | WinINet GET for subscriptions |
| `src/i18n.rs` (+ generated `i18n_more.rs`) | texts and date formats |
| `src/settings.rs` | `Settings` |
| `src/test_hook.rs` | test socket (feature `test-hook`) |

## Start-up (`main`)

1. `--unregister`: `sys::set_autostart(false)`, send `quit` to a running window (`window::find(MARK)`, `MARK` = `PlumeCalendarWindow`), exit.
2. Other arguments not starting with `--` are quoted and joined into one line.
3. Unless a test port is set, `launch::start` passes `open` or the command line to the running window. A background start leaves it in place.
4. DPI awareness per monitor v2, `OleInitialize`.
5. `Settings::load`, `i18n::set(lang)`, theme (`ui::theme_for`: accent sky `#0ea5e9` dark / `#0284c7` light unless Plume Suite's look sets one).
6. `quiet` = test port set or `PLUME_CALENDAR_QUIET_REMINDERS`.
7. Window: title `Plume Calendar`, 1240×800, minimum 900×640, no saved placement, `activate` false with `--background` or `PLUME_CALENDAR_NOACTIVATE`. Handler `App::new` (loads the `Store`, `last_check` from `reminders.json`, view from settings, `autostart` from the registry).
8. `win.mark(MARK)`; `--background` hides the window (`sys::show(false)`).
9. Tray icon when `background` is on or the window starts hidden (`wants_icon`; not when quiet unless `PLUME_CALENDAR_TEST_TRAY`).
10. Timer `TICK` (30 s, 1 s when quiet), first `check_reminders`, `open_args(line)` (imports; addresses open the Subscribe dialog). Subscriptions are refreshed by the first tick.
11. Window hook (`set_hook`): `WM_CLOSE` hides instead of closing while `keep` is set; `WM_TRAY` handles the icon (show, notification click, Open/Quit menu).
12. Test builds: `test_hook::start(win)`. Then `window::run()`.

## Threads

Only the UI thread owns state. Background threads:
- Subscription download per calendar (`App::refresh_cal` → `Provider::pull`), result back with `cx.sender()` → `App::refreshed`.
- Test hook listener (test builds).
The reminder popup is a second `plume_ui` window on the same UI thread; it talks to `App` through the main window's sender (`Popup::to_main`).

## State and the frame

- `Store` holds `cals: Vec<Calendar>` and `events: Vec<Vec<Event>>` (same index), `version` bumped by every change (`touch`).
- `App::refresh_occs` recomputes `occs` only when `(range start, range end, store.version)` changed (`occ_key`).
- `paint_all` draws title bar (quick-add box), toolbar, sidebar, the current view or the settings page, then overlays (peek, editor, menu, dialog, scope, confirm, toast, alerts) and registers hits. After painting, `sync_edit` moves, shows or hides the single native edit control for the wanted `Field` (`edit_for` vs `edit_shown`).
- Mouse: `mouse_down` (starts a `Drag`), `mouse_move` (drag preview, 5 px threshold before a press becomes a move), `mouse_up` (finishes the drag or clicks `act` when press and release hit the same `Id`). Double clicks on events, cells and the all-day row go straight to `act(id, 2)`.
- Every change of events goes through `Store` methods that save the calendar file at once (`save_cal`) and bump `version`.

## Timers

| Id | Constant | Period | Work |
|---|---|---|---|
| 1 | `TICK` | 30,000 ms (1,000 when quiet) | `look_after` (tries again to write what could not be), `check_reminders` (also writes the Today line), `refresh_due` (subscriptions older than an hour, or dated in the future), repaint (now line) |
| 2 | `TOAST` | 500 ms while a toast shows | hides it after 4 s (6 s with Undo) |

## Messages from other launches (`UiEvent::Opened`)

`quit` → quitting, `keep` off, close. `--background` → arguments only. Anything else → show and bring to front, then `open_args` (`.ics` files imported, `webcal://` or `http…ics` offered in the Subscribe dialog).

## Shutdown

A real close (`UiEvent::Close`, when not hidden by the hook): `App::shutdown` saves `last_check` and what was put off, removes the tray icon, closes the popup. Quitting from the tray clears the shared `keep` flag and posts `WM_CLOSE`. The pending Undo (`App::undo`) is not saved. When something could not be written, `WM_CLOSE` goes to `App::quit_unsaved` instead: a last try, then a question (Cancel puts `keep` back; "Quit" sets `lose_changes`, and nothing asks again). `Event::EndSession` (Windows ends) writes at once; `Event::TaskbarCreated` puts the icon back; `WM_TIMECHANGE` drops the cached zone (`tz::forget_local`) and reads the reminders again.
