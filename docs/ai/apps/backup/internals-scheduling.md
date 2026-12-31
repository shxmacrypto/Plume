# backup: schedules, queue, drives, notifications

Read this when you change when plans run, how a USB destination is found again, the run queue, the tray icon or the notifications (`src/ui/mod.rs`, `src/sys.rs`, `src/today.rs`).

## Clock

`App::start` sets timer `SCHED` every 30 s and checks at once. `Event::Devices` (a drive plugged or removed) also triggers `check_schedules`. Only one check runs at a time (`checking`).

`check_schedules`: on a thread, for every plan, `sys::resolve(dest, dest_serial)` (a share can be slow), and what the plans' page shows of it (`info`: `engine::held`, `sys::space`). It also runs after each backup. Back on the UI thread, `on_presence`: stores `present[id]` and the previous value `was`, and enqueues each plan for which `is_due` is true.

`look(plan, state, was, read, now)` decides what a check does to each destination: `No` (window hidden and nothing due: the drive is not touched, so an external disk or a NAS can rest), `There` (only whether it is there, for a plan on plug-in), `Read` (its size and versions, when the plans are on screen or the plan is due). A check asked for while another runs is done after it (`look_again`).

## `is_due(plan, state, busy, here, was, now)`

False when the destination is absent, the plan is paused, or it is running or queued. After a failed or stopped attempt (`last_try > last_ok`), false for `RETRY` = 15 min after `last_try`, which is the end of that attempt. `last_ok` and `last_try` go through `settings::past`: a date more than 5 minutes in the future (a backup made while the PC's clock was ahead) counts as 0; `State::of` and `today::next_run` do the same. `PlanState::changed` (another destination or one more folder since the last good backup) counts as never backed up: due at once. Then by schedule:

| `Schedule` | Due when |
|---|---|
| `Manual` | never (only "Back up now", `--run`, tray "Back up all now", `--run-plan`) |
| `Hourly` | 3,600 s since `last_ok` |
| `Daily` | `last_ok` is before the latest daily boundary: today at `hour`:00 local if that time has passed, else yesterday's (`sys::day_from`, asked of Windows with `clock_at`: the days when the clock changes have 23 and 25 hours) |
| `Plug` | the destination was absent at the previous check and is present now (`was == Some(false)`), or the last attempt failed and was not stopped by the person, or 12 h since `last_ok` |

A first check after start has `was == None`, so a plugged drive counts as newly plugged only after it was seen absent; the 12 h rule covers the rest.

## Queue and run

A run and a restore hold a `plume_ui::awake::pc` guard: the PC does not go to sleep meanwhile.

`enqueue(id)` adds the plan if it is not running or queued; `start_next` starts the first queued plan if none runs: a thread resolves the destination again (`DestMissing` if gone), runs `engine::run` with `sys::stamp(now)`, forwards progress (`on_progress`), then `on_done`. One run at a time. `Id::Stop` removes the plan from the queue and sets the running stop flag (the engine keeps what it did; the next run resumes). Deleting a plan stops its run.

`on_done`: updates `PlanState` (`PlanState::record`, with the start and the end of the run: see [data.md](data.md)), saves `plans.json`, answers waiting `--run-plan` requests, notifies (unless a waiting request asked for it and it worked), refreshes the restore view of that plan, starts the next.

## Saving a plan (`save_draft`)

The paths are checked at once (`engine::check_paths`, no disk). When the plan has no folder name or no serial yet, `free_folder` and `serial_of` run on a thread (a share that is off takes Windows many seconds); `App::saving` holds the number of that save and the plan meanwhile: Save is greyed, the page takes no change, Cancel gives up (the answer of an earlier save is dropped). The app closed before the answer: `shutdown` keeps the plan with a free name and the serial already known; its folder is looked at before its first run. `store_plan` (`keep_plan`) puts the plan in the list and in `plans.json`, with the folder a run gave it since the editor was opened; if nothing could be written the list is as before and the editor stays open. `--ensure-plan` handed to the window does the same for a new plan (`cli::ensure_known`, then `cli::new_plan` on a thread).

## Finding the destination (`sys::resolve`)

- Empty dest → None.
- Dest on a drive letter and a stored `dest_serial`: if the volume at that letter has this serial, the dest (must be a folder); else every other letter C..Z with that serial, the same path under that letter (must be a folder).
- Otherwise (no serial, or a UNC share) the dest itself if it is a folder.
- `volume` uses `GetVolumeInformationW` with `SetThreadErrorMode(SEM_FAILCRITICALERRORS | SEM_NOOPENFILEERRORBOX)` so an empty card reader shows no system dialog.
- `dest_serial` is (re)read when a plan is saved after its destination was chosen again, the same path included, or when none was stored (`serial_of`; None for a share). The same path with the drive away keeps the serial it had.

`sys::place` tells the editor what the destination is: UNC or `DRIVE_REMOTE` → network share, 2 → removable, 3 → disk of this PC.

## Tray icon and background (`src/sys.rs`, `src/main.rs`)

- Put back when Explorer restarts (`TaskbarCreated`, `main.rs`).
- Icon id 1, callback `WM_TRAY` = `WM_APP + 61`, tip = `tray_text` ("Plume Backup: backing up <plan>... N %" or "last backup <when>").
- Left click / double click → show the window. Right click → menu "Open Plume Backup" (`MENU_OPEN` 1, default), "Back up all now" (`MENU_RUN` 2, every non-paused plan), "Quit" (`MENU_QUIT` 3).
- The window's close button only hides it while `keep` is true (`background` setting and not quitting); "Quit" closes for real. `--background` starts hidden.
- Start with Windows: value `Plume Backup` = `"<exe>" --background` in `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (`PLUME_BACKUP_RUN_KEY` replaces the key in test-hook builds). The settings switch reads the registry itself (`sys::autostart`: at the start, when the settings open and when the window comes back in front, since Plume Suite and Windows switch it too), it is not stored in `settings.json`.
- On shutdown the running backup is asked to stop and the icon removed.

## Notifications (`App::notify`)

Balloons of the tray icon (toasts on Windows 10/11), silent (`NIIF_NOSOUND`): "Backup done" (if `notify_ok` and no file errors), "Backup done, with problems" and "Backup failed" (if `notify_fail`, error icon). A stopped run shows nothing, nor does a plan deleted meanwhile. The same trouble of a run that a schedule started (same failure, or the same files left out) is said once a day (`status::to_tell`, `PlanState::told`); asked for by hand, always. Files only in the cloud are said once, while the person has not chosen. `tell_away`: a plan with a schedule whose destination is away says "No backup for N days" after 7 days without a good backup, then once a week (`status::days_to_tell`), never in the first ten minutes of the app (`settled`: a drive or a share takes its time after a start). In test runs (`sys::testing`) they go only to the app log.

## Today page of Plume Suite (`src/today.rs`)

`today::publish` writes lines through `plume_ui::today::publish` into the data folder: the running plan with its percent (only when the whole percent changes), then the last backup (time, ok) with the next planned run (`next_run`: Hourly → `last_ok + 1 h`; Daily → next boundary; Manual, Plug, paused, never run hourly or due now → none). The plan `Plume Boost settings` (`BOOST_PLAN`) is left out. Called on every `Store::save`, run start and progress. The file name and format belong to plume-ui (see its docs).
