# backup: files, settings, registry

Read this when you add a setting or a plan field, or need every file Plume Backup reads or writes on this PC. The files written at the destination are in [internals-engine.md](internals-engine.md).

## Data folder

`%LOCALAPPDATA%\Plume\Backup` (`sys::data_dir`; `PLUME_BACKUP_DIR` replaces it; no `LOCALAPPDATA` → temp folder).

| File | Content | Written |
|---|---|---|
| `settings.json` | `Settings` | when a setting changes |
| `plans.json` | `Store { plans, states }` | after every plan change and every run (`Store::save`) |
| `*.tmp` | `save_json` writes `<name>.tmp`, flushes it (`sync_all`), then renames it over the file; an error leaves the file as it was and removes the `.tmp` | |
| `cli\<nonce>.json` | `Answer { ok, message }` for a waiting command line | by the window; deleted by the reader |
| Today page file | written by `plume_ui::today::publish` | on every `Store::save` and run progress |

Both JSON files use `serde(default)`: missing fields take their defaults (a `plans.json` of an older version still loads). A missing file gives the defaults at once. The other cases (`settings::load_from`, `Loaded`):

- A file that does not parse is renamed `<name>.bad`, or `<name>.2.bad`... when that name is taken (`set_aside`), and the defaults are used.
- A file that is there but cannot be read (another program holds it) is asked for again for 2 s (`PATIENCE`), then `held` is set (`Store::held`, `Settings::held`, not saved): an empty list, said in a toast, over which nothing is written. `Store::take_back` reads it again on the schedule timer, on `Event::Devices`, before a request of the command line and before a save: the plans come back, with those made meanwhile. `Store::save` gives false when nothing could be kept: the editor stays open, `--ensure-plan` answers an error.

## `settings.json` (`Settings`)

| Key | Type | Default | Effect |
|---|---|---|---|
| `lang` | string | `system` | `system` or a code of `plume_ui::lang::ALL` |
| `theme` | string | `system` | `system`, `dark`, `light`; `system` = Plume Suite's, else Plume Web's, else Windows' (`plume_ui::look::dark`) |
| `background` | bool | true | closing the window keeps the app near the clock |
| `notify_ok` | bool | true | balloon when a backup is done |
| `notify_fail` | bool | true | balloon when a backup fails or skips files |

"Start with Windows" is not in this file: it is the Run value itself.

## `plans.json` (`Store`)

`plans`: list of `Plan`:

| Field | Type | Default | Meaning |
|---|---|---|---|
| `id` | u64 | | unique; new ids are time-based (`new_id`) |
| `name` | string | | shown; empty → "Backup" when saved |
| `folder` | string | set on first save (`free_folder`) | the plan's folder name at the destination; changed only when a run finds that folder is another PC's or a deleted plan's (`engine::own_folder`) |
| `sources` | [path] | [] | folders backed up |
| `dest` | path | | destination folder (drive, folder or `\\PC\share`) |
| `dest_serial` | u32 or null | null | volume serial of the destination drive; read again each time a destination is chosen, the same one included (`Draft::set_dest`) |
| `schedule` | `manual` `hourly` `daily` `plug` | `daily` | |
| `hour` | u8 | 12 | daily start hour (0–23, steppers wrap 0..23) |
| `mode` | `versions` `mirror` | `versions` | |
| `keep_versions` | u32 | 30 | 0 = all |
| `keep_days` | u32 | 0 | 0 = no limit |
| `make_room` | bool | false | when the destination is full, the oldest versions go one at a time (3 stay) |
| `deleted_days` | u32 | 90 | 0 = forever |
| `excludes` | [string] | [] | patterns |
| `skip_temp` | bool | true | |
| `verify` | bool | false | |
| `cloud` | bool or null | null | files only in the cloud: true = downloaded and backed up, false = left out, null = left out and asked |
| `paused` | bool | false | |
| `lock` | `Lock`, absent | absent | an encrypted plan: its key sealed by the password, as the backup holds it |
| `key` | hex, absent | absent | the same key sealed for this Windows account (DPAPI) |

`states`: map plan id → `PlanState { last_ok, last_try, last: Option<Last>, changed, told }`, written by `PlanState::record`; `changed` = the plan got another destination, another drive or one more folder since its last good backup (`PlanState::edited`, called by `keep_plan` and `cli::ensure_known`; a run that works clears it); `told` = time of the last message about a trouble that lasts; `last_ok` = start of the last run that worked, `last_try` = the same after a run that worked, the **end** of the run after one that failed or was stopped (before 2.3.1: its start). `Last { time, ok, report: Report, fail }`, `time` = start of the run. `fail` codes (`fail_code` / `fail_from`): `stopped`, `no_sources`, `no_dest`, `dest_missing`, `source_missing:<path>`, `overlap`, `dest_full`, `link:<path>`, `other_pc`, `locked`, `io:<message>`. `Report`: `stamp`, `files`, `copied`, `linked`, `unchanged`, `removed`, `bytes`, `verified`, `pruned`, `resumed`, `cloud` (files left out because they are only in the cloud), `errors` (list of `[path, reason]`; the reasons of `engine::REASONS` are kept in English and translated where they are shown). `files` counts what the copy holds, not what the sources hold.

## Registry

`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value `Plume Backup` = `"<exe>" --background` (REG_SZ), written or deleted by the "Start with Windows" switch and deleted by `--unregister`.

## Never written

The source folders (only read). Nothing is sent anywhere.
