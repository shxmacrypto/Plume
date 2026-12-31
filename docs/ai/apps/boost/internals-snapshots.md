# apps/boost: snapshots, .reg files and the Plume Backup copy

Read this when you change what a snapshot holds, how one is restored, the `.reg` writer/reader, or the link with Plume Backup.

Source: `src/snapshot.rs`, `src/regfile.rs`, `src/backup_link.rs`, `src/ui/flows.rs` (`protect`, `guarded`, `restore_now`).

## When a snapshot is taken

`flows::protect(be, why, detail, backup, restoring)` on the worker thread, before: Apply (`Why::Apply`, detail = ids joined by ", "), a Processor choice or visibility switch (`Why::Processor`, detail = setting name), a graphics Try or Stock (`Why::Gpu`, detail = card id), Undo everything (`Why::UndoAll`), a snapshot restore (`Why::Restore`, detail = folder name). Undo of a single tweak takes no snapshot. `--undo-all` takes one with detail "--undo-all" and never asks about Plume Backup. A failed snapshot does not stop the change (the undo log protects it); the message after it says that there is none (`outcome_text`).

## Folder layout

`<data dir>\Snapshots\<yyyy-mm-dd hh-mm-ss>\` (local time, `stamp`; " (2)", " (3)"... when it exists). Written first in `.<name>.partial` then renamed. Only the newest `KEEP` = 60 stay (`prune(root, new, keep)`, sorted by `Manifest.time`; the one just made always stays, even if the clock was set back, and so does the one about to be restored: `take_before_restoring`).

| File | Content |
|---|---|
| `registry.reg` | every value of `managed_values()` (all `registry_values`, grouped by key), regedit format; `"Name"=-` when absent |
| `power-<guid>.pow` | each listed plan, `powercfg /export <file> <guid>` (no window, flag `0x0800_0000`) |
| `power.json` | `PowerSave { active, plans: [PlanSave { guid, name, settings: {setting: (ac, dc)}, file }], attribs, modes: [plugged in, on battery] }` (`modes` absent before 2.4.0: nothing to restore) for `POWER_SETTINGS` and `ATTRIB_SETTINGS` |
| `services.json` | `{ "SysMain": n, "WSearch": n }` (`SERVICES`) |
| `gpu.json` | `[GpuSave { card, name, tuning }]` of tunable cards |
| `undo.json` | copy of the undo log, if it exists |
| `snapshot.json` | `Manifest { time, why, detail, reg_values, plans, services, gpus, export_failures }` |
| `README.txt` | English then French: what it holds, how to restore by hand (double-click the .reg; `powercfg /import`; services.msc) |

`POWER_SETTINGS` = PROC_MIN, PROC_MAX, BOOST_MODE, EPP, PARK_MIN, and those of the faster cores (`PROC_MIN_1`, `PROC_MIN_2`...: 12 in all). `ATTRIB_SETTINGS` = BOOST_MODE, EPP, PARK_MIN.

## Restoring (`plan`, `vet`, `apply`, `restore_now`)

0. The whole snapshot is read first (`flows::read_snapshot`: `plan` and `saved_log`). A file it does not have (older version) counts as nothing to put back; `registry.reg` missing or without a key, or any other file there but unreadable, is an error: "Nothing was restored: this snapshot can no longer be read." (`unreadable_text`), and neither the PC nor the undo log changes.
1. `snapshot::plan(be, dir, made)` lists `Change`s, changing nothing: registry lines that differ (`same_value`: same type and bytes, or same plain value); deleted plans to import (only if the `.pow` file was saved) and their settings; settings that differ; the active plan; attributes; the power mode; services; GPU tunings (clamped to the card's ranges, only cards present); the plan copies Boost made since (`made`) are removed (`Change::Remove`).
2. Each change goes through `vet`: anything Boost never writes becomes `Change::Refused(text)`; a registry value must be managed (`managed_reg`) and of a type Windows defines (≤ 11), like `Before::trusted`. Import only accepts a GUID plan whose file name is exactly `power-<plan>.pow` with no `..`.
3. The dialog `Modal::Restore` lists `Change::describe` lines; admin is needed if any change is HKLM, service, attribute or import (`Change::needs_admin`).
4. Confirm → `guarded(Pending::Restore)` → snapshot of now (`Why::Restore`) → `restore_now`: `restoring.json` is written, the cards are put under the crash guard, then `snapshot::apply` (order: imports, then the rest, then the active plan). If nothing failed, the snapshot's `undo.json` replaces the log (`Engine::replace_log`, untrusted entries refused). If a part failed but something was changed, the two lists are joined (`Engine::merge_log`, see [internals-undo.md](internals-undo.md)); if nothing was changed, the log stays. Refused for want of administrator rights → `Modal::Elevate(Undo)`. An overclock of an Arc card is not restored (reported as failed) while Intel's waiver is not accepted; its stock settings are. Toast: "Snapshot restored: {} settings put back." or the first failure. A restore cut short (`unfinished`) is offered again at the next start, with what is left (`App::restore_again`).
5. After the restore the window calls `sync_signin` (clears the chosen sign-in profile if the Run value is gone).

## `.reg` files (`regfile`)

Writer `text`/`bytes`: header `Windows Registry Editor Version 5.00`, CRLF, `[HKEY_CURRENT_USER\path]`, `"name"=` with `\` and `"` escaped, `@` for the default value. Types: 1 → quoted string; 4 (4 bytes) → `dword:%08x`; 3 → `hex:`; anything else → `hex(<type in hex>):`. Delete → `=-`. Bytes: UTF-16LE with BOM `FF FE`.
Reader `parse_bytes`: UTF-16 with BOM, or UTF-8 (BOM stripped); joins lines ending in `\`; accepts `HKEY_CURRENT_USER`/`HKCU` and `HKEY_LOCAL_MACHINE`/`HKLM`, ignores other roots.

## Plume Backup copy (`backup_link`)

- `exe()`: `PLUME_BOOST_BACKUP_EXE`, else `plume-backup.exe` next to `plume-boost.exe`.
- `sync(limit)`: `plume-backup.exe --ensure-plan "Plume Boost settings" --source <Snapshots> --dest <Documents>\Plume Backups --keep 60` (30 s limit), then `--run-plan "Plume Boost settings"` waiting `BACKUP_WAIT` = 45 s. Outcome: `Copied(stdout)`, `Missing`, `Late` (still running, it finishes alone), `Failed(stderr or exit code)`.
- `default_dest()`: `PLUME_BOOST_BACKUP_DEST`, test builds `<data dir>\Plume Backups`, else the Documents known folder + `Plume Backups`.
- `install()`: `PlumeSetup.exe --install backup` from the same folder (`PLUME_BOOST_SETUP_EXE` overrides), waited; Ok only if `plume-backup.exe` then exists.
- Test builds and unit tests set `PLUME_BACKUP_DIR` = `<data dir>\backup-data` for the child, so the real Plume Backup data is never touched.

`App::guarded`: when `Settings.backup` is on, "Apply without Plume Backup" was not chosen this session (`backup_skip`) and `plume-backup.exe` is missing, the change waits in `Modal::BackupMissing { pending }` (Install Plume Backup / Apply without it). Otherwise `run_pending`.
