# backup: files, settings, registry

Read this when you add a setting or a plan field, or need every file Plume Backup reads or writes on this PC. The files written at the destination are in [internals-engine.md](internals-engine.md).

## Data folder

`%LOCALAPPDATA%\Plume\Backup` (`sys::data_dir`; `PLUME_BACKUP_DIR` replaces it; no `LOCALAPPDATA` → temp folder).

| File | Content | Written |
|---|---|---|
| `settings.json` | `Settings` | when a setting changes |
| `plans.json` | `Store { plans, states }` | after every plan change and every run (`Store::save`) |
| `*.tmp` | `save_json` writes `<name>.tmp` then renames over the file | |
| `cli\<nonce>.json` | `Answer { ok, message }` for a waiting command line | by the window; deleted by the reader |
| Today page file | written by `plume_ui::today::publish` | on every `Store::save` and run progress |

Both JSON files use `serde(default)`: missing fields take their defaults (a `plans.json` of an older version still loads). A file that does not parse is renamed `<name>.bad` (`load_from`) and the defaults are used; a missing file gives the defaults.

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
| `folder` | string | set on first save (`free_folder`) | the plan's folder name at the destination; changed only when a run finds that folder belongs to another PC (`engine::own_folder`) |
| `sources` | [path] | [] | folders backed up |
| `dest` | path | | destination folder (drive, folder or `\\PC\share`) |
| `dest_serial` | u32 or null | null | volume serial of the destination drive |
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
| `paused` | bool | false | |

`states`: map plan id → `PlanState { last_ok, last_try, last: Option<Last> }`; `Last { time, ok, report: Report, fail }`. `fail` codes (`fail_code` / `fail_from`): `stopped`, `no_sources`, `no_dest`, `dest_missing`, `source_missing:<path>`, `overlap`, `dest_full`, `link:<path>`, `other_pc`, `io:<message>`. `Report`: `stamp`, `files`, `copied`, `linked`, `unchanged`, `removed`, `bytes`, `verified`, `pruned`, `resumed`, `errors` (list of `[path, reason]`).

## Registry

`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value `Plume Backup` = `"<exe>" --background` (REG_SZ), written or deleted by the "Start with Windows" switch and deleted by `--unregister`.

## Never written

The source folders (only read). Nothing is sent anywhere.
