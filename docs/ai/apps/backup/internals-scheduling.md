# backup: schedules, queue, drives, notifications

Read this when you change when plans run, how a USB destination is found again, the run queue, the tray icon or the notifications (`src/ui/mod.rs`, `src/sys.rs`, `src/today.rs`).

## Clock

`App::start` sets timer `SCHED` every 30 s and checks at once. `Event::Devices` (a drive plugged or removed) also triggers `check_schedules`. Only one check runs at a time (`checking`).

`check_schedules`: on a thread, for every plan, `sys::resolve(dest, dest_serial)` (a share can be slow), and what the plans' page shows of it (`info`: `engine::held`, `sys::space`). It also runs after each backup. Back on the UI thread, `on_presence`: stores `present[id]` and the previous value `was`, and enqueues each plan for which `is_due` is true.

`look(plan, state, was, read, now)` decides what a check does to each destination: `No` (window hidden and nothing due: the drive is not touched, so an external disk or a NAS can rest), `There` (only whether it is there, for a plan on plug-in), `Read` (its size and versions, when the plans are on screen or the plan is due). A check asked for while another runs is done after it (`look_again`).

## `is_due(plan, state, busy, here, was, now)`

False when the destination is absent, the plan is paused, or it is running or queued. After a failed or stopped attempt (`last_try > last_ok`), false for `RETRY` = 15 min after `last_try`. Then by schedule:

| `Schedule` | Due when |
|---|---|
| `Manual` | never (only "Back up now", `--run`, tray "Back up all now", `--run-plan`) |
| `Hourly` | 3,600 s since `last_ok` |
| `Daily` | `last_ok` is before the latest daily boundary: today at `hour`:00 local if that time has passed, else yesterday's |
| `Plug` | the destination was absent at the previous check and is present now (`was == Some(false)`), or 12 h since `last_ok` |

A first check after start has `was == None`, so a plugged drive counts as newly plugged only after it was seen absent; the 12 h rule covers the rest.

## Queue and run

A run and a restore hold a `plume_ui::awake::pc` guard: the PC does not go to sleep meanwhile.

`enqueue(id)` adds the plan if it is not running or queued; `start_next` starts the first queued plan if none runs: a thread resolves the destination again (`DestMissing` if gone), runs `engine::run` with `sys::stamp(now)`, forwards progress (`on_progress`), then `on_done`. One run at a time. `Id::Stop` removes the plan from the queue and sets the running stop flag (the engine keeps what it did; the next run resumes). Deleting a plan stops its run.

`on_done`: updates `PlanState` (`last_try`, `last_ok` on success, `last: Last { time, ok, report, fail }` with `fail_code`), saves `plans.json`, answers waiting `--run-plan` requests, notifies (unless a waiting request asked for it and it worked), refreshes the restore view of that plan, starts the next.

## Finding the destination (`sys::resolve`)

- Empty dest → None.
- Dest on a drive letter and a stored `dest_serial`: if the volume at that letter has this serial, the dest (must be a folder); else every other letter C..Z with that serial, the same path under that letter (must be a folder).
- Otherwise (no serial, or a UNC share) the dest itself if it is a folder.
- `volume` uses `GetVolumeInformationW` with `SetThreadErrorMode(SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX)` so an empty card reader shows no system dialog.
- `dest_serial` is (re)read when a plan is saved with a new destination or none was stored (`serial_of`; None for a share).

`sys::place` tells the editor what the destination is: UNC or `DRIVE_REMOTE` → network share, 2 → removable, 3 → disk of this PC.

## Tray icon and background (`src/sys.rs`, `src/main.rs`)

- Put back when Explorer restarts (`TaskbarCreated`, `main.rs`).
- Icon id 1, callback `WM_TRAY` = `WM_APP + 61`, tip = `tray_text` ("Plume Backup: backing up <plan>... N %" or "last backup <when>").
- Left click / double click → show the window. Right click → menu "Open Plume Backup" (`MENU_OPEN` 1, default), "Back up all now" (`MENU_RUN` 2, every non-paused plan), "Quit" (`MENU_QUIT` 3).
- The window's close button only hides it while `keep` is true (`background` setting and not quitting); "Quit" closes for real. `--background` starts hidden.
- Start with Windows: value `Plume Backup` = `"<exe>" --background` in `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (`PLUME_BACKUP_RUN_KEY` replaces the key in test-hook builds). The settings switch reads the registry itself (`sys::autostart`), it is not stored in `settings.json`.
- On shutdown the running backup is asked to stop and the icon removed.

## Notifications (`App::notify`)

Balloons of the tray icon (toasts on Windows 10/11), silent (`NIIF_NOSOUND`): "Backup done" (if `notify_ok` and no file errors), "Backup done, with problems" and "Backup failed" (if `notify_fail`, error icon). A stopped run shows nothing. In test runs (`sys::testing`) they go only to the app log.

## Today page of Plume Suite (`src/today.rs`)

`today::publish` writes lines through `plume_ui::today::publish` into the data folder: the running plan with its percent (only when the whole percent changes), then the last backup (time, ok) with the next planned run (`next_run`: Hourly → `last_ok + 1 h`; Daily → next boundary; Manual, Plug, paused, never run hourly or due now → none). The plan `Plume Boost settings` (`BOOST_PLAN`) is left out. Called on every `Store::save`, run start and progress. The file name and format belong to plume-ui (see its docs).
