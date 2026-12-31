# apps/boost: architecture

Read this when you need the start-up order, which thread owns what, how a change travels from a click to Windows and back, or how the app shuts down.

## Modules

| Module | Role |
|---|---|
| `src/main.rs` | entry: picks the backend, headless modes, single instance (`MARK` = `PlumeBoostWindow`), window 1180×780 (min 980×620), `run_elevated` (UAC `runas`) |
| `src/backend/mod.rs` | trait `Backend` (registry, plans, power settings, services, restore point, snapshot helpers, GPUs, crash-guard sensors), `Hive`, `Val`, `Raw`, `Fail`, `guids`, `choose()` |
| `src/backend/real.rs` | `Real`: the PC through advapi32, powrprof, SCM, `SRSetRestorePointW`, `powercfg.exe` (export/import only), event log; refuses every write in test builds (`may_write`) |
| `src/backend/fake.rs` | `Fake`: an imaginary PC in `<dir>/fake_system.json` (see [tests.md](tests.md)) |
| `src/tweaks.rs` | catalogue (`TWEAKS`, `RETIRED`, `NO_EFFECT`, `Profile`) |
| `src/engine.rs` | `Engine`: apply, status, undo, undo log, allow-list |
| `src/snapshot.rs`, `src/regfile.rs`, `src/backup_link.rs` | snapshots, .reg files, Plume Backup copy |
| `src/gpu/` | graphics drivers, tuning model, profiles, crash guard, stability test |
| `src/checkup.rs`, `src/checkup_read.rs` | "What slows this PC": `Facts` and `judge`; the Windows reads |
| `src/live.rs` | live readings thread, wake-up delay |
| `src/settings.rs` | `Settings`, data folder, `save_json` |
| `src/i18n.rs` | `tr`, `tf`, `each`, `fill`; French table; other languages from `i18n_more` |
| `src/ui/` | the window (`App`), pages, dialogs, `flows` (everything around a change), monitor window |
| `src/test_hook.rs` | TCP test socket (feature `test-hook`) |

## Start-up (`main`)

1. `backend::choose()`: `PLUME_BOOST_FAKE` set, or a `test-hook` build → `Fake` in that folder (default `%TEMP%\plume-boost-fake`); else `Real` (`admin` read once from the token: `TokenElevation`).
2. `--user <SID>` (real PC only): `backend::real::adopt_user` (see "Administrator rights"). Failure → exit 1 (a message box first when a window was asked for).
3. `settings::init_dir(fake_dir.or(other))`: data folder = `PLUME_BOOST_DIR`, else the fake folder, else the other account's folder, else `%LOCALAPPDATA%\Plume\Boost`.
4. `--undo-all` → `undo_all_headless`, exit. `--apply-gpu-profile` → `flows::apply_profile_headless`, exit. Both set the language first.
5. Not `--elevated` and no `PLUME_BOOST_TEST_PORT`: an existing window marked `PlumeBoostWindow` gets an empty string from `launch::start` (it comes forward, `Event::Opened`) and this process ends.
6. Per-monitor DPI v2, `OleInitialize`, COM STA, `Gfx`, window (`activate` false when `PLUME_BOOST_NOACTIVATE`), `App::new`, mark, test hook, message loop.

`App::new`: loads settings and language, theme; starts the live thread; creates `Engine` (loads `undo.json`); restores ticks (unknown ids dropped); `refresh()`, `reload_gpu()`, snapshot list.

## Threads

| Thread | Owns | Talks back by |
|---|---|---|
| UI (window) | `App`: settings, ticks, statuses, copies of the log, modal, draft | - |
| live (`live::start`) | PDH query, NVML read handle; reads every second | `Sender::send` closure → `App::on_live` |
| worker per change (`start_apply`, `run_undo`, `flows::work`) | locks `Arc<Mutex<Engine>>` for the change; takes the snapshot and Plume Backup copy first | `Sender::send` → sets `busy = None`, `on_protected`, `refresh`, modal or toast |
| check (`App::check_now`) | `Backend::facts` (COM MTA, about 3 s) | `Sender::send` → `App.report` |
| wake measure | one `measure_wake(400)` | `Sender::send` |
| Plume Backup install | `backup_link::install` | `Sender::send` |
| stress test | Direct3D 11 device; progress every ≥ 200 ms | `Sender::send` → `on_stress` |
| test hook | TCP listener on 127.0.0.1 | runs commands on the UI thread, waits ≤ 30 s |

`App.busy` (a `&'static str` like "Applying…") blocks new changes. `refresh` uses `try_lock` and skips while a worker holds the engine.

## Flow of a change

Click → `act(Hit)` → for Apply: `ask_apply` (nothing to do → toast; admin needed and not admin → `Modal::Elevate(Why::Apply)`; else `Modal::Confirm { ids, restore }`) → OK → (restore point wanted and not admin → `Modal::Elevate(Why::RestorePoint)`) → `guarded(Pending::Apply)` (Plume Backup question if missing) → `start_apply` on a worker: `protect` (snapshot + copy) → `take_snap` before → optional `Engine::restore_point` (failure → `Modal::RestoreFailed`, which can apply without it) → `Engine::apply` → sleep 600 ms → `take_snap` after → UI: `Modal::Done` (or `Modal::Elevate` when everything failed for admin rights).
Other changes use `Pending::Limit`, `Mode`, `Attrib`, `GpuTry`, `GpuStock`, `Restore` through `flows::work` (same protect step). Undo of one tweak goes straight to `run_undo(Some(id))` (no snapshot); Undo everything goes through `guarded(Pending::UndoAll)`.

## Administrator rights

`Real` never elevates itself. `run_elevated` always adds `--user <own SID>` (`elevated_args`, SID from `own_sid`). The elevated copy calls `adopt_user(sid)`: SID must pass `valid_sid` ("S-1-5-" + 1 to 15 decimal 32-bit numbers); same account as its own token → nothing changes; another account (its password was typed in the UAC prompt) → profile folder from `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList\<SID>` `ProfileImagePath`, data folder `<profile>\AppData\Local\Plume\Boost` (`profile_data_dir`), and every `Hive::User` operation of `Real` goes to `HKEY_USERS\<SID>` (`USER_ROOT`, `root`). If the profile or the loaded hive is missing, nothing is changed and the process exits 1. In that mode (`for_other_user`) the Plume Backup copy is skipped (no question, outcome None). "Restart as administrator" (`App::elevate`) saves settings (ticks included), starts `plume-boost.exe --elevated` with `runas`, then stops the live thread and closes this window; the new one opens on the same page with the same ticks. In test builds `run_elevated` returns None and `Fake::grant_admin_for_test` gives rights instead. `--undo-all` without rights starts `--undo-all` elevated and waits for its exit code.

## Shutdown

`Event::Close`: stop the live thread, stop a running stress test, close the monitor, revert an open try ("window closed"), save settings. A crash guard file stays and is checked at the next start or sign-in.
