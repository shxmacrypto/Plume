# apps/boost: the engine and the undo log

Read this when you change how tweaks are applied or undone, the format of `undo.json`, or the allow-list that protects Undo.

Source: `src/engine.rs` (`Engine`, `Before`, `Whole`, `Entry`, `UndoLog`, `Report`, `Status`).

## The log

`undo.json` in the data folder (`settings::data_dir`), JSON of `UndoLog { entries: Vec<Entry>, restore_points: Vec<(u64, String)> }`. `Entry { tweak, when, before }`: `tweak` is a tweak id, or `"cpu"` (Processor page choices and power attributes), `"gpu"` (graphics card), `"gpu_signin"` (the Run value). `when` = Unix seconds.

`Before` variants (serde enum, externally tagged): `Reg { hive, path, name, old: Option<Val>, made: Option<String> }`, `DxFlag { name, old: Option<String>, whole: Whole }`, `Plan { old, created }`, `Power { plan, setting, ac, old }`, `Mode { ac, old }` (Windows 11's power mode), `Service { name, old }`, `Gpu { card, old: Tuning }`, `Attrib { setting, old }`. `made` is skipped when None; `whole` defaults to `Whole::Unknown` (logs written before 1.9 era; test `an_undo_log_from_1_8_0_still_undoes`).

`Before::key()` identifies the setting: `reg|HKCU|path|name` (lowercase), `dx|name`, `plan` (one key for all plans), `power|plan|setting|ac`, `mode|ac`, `svc|name`, `gpu|card`, `attrib|setting`.

## Saving before changing

`Engine::record`: if the newest entry with the same key belongs to the same tweak, nothing is added (a second click on the Processor page keeps the first value), except for a plan copy about to be made (`Plan { created: Some }`), always written down: only its entry knows it. Otherwise push, then `save()` (flushed to the disk: the change that follows may freeze the PC); if saving fails the entry is popped and the change is refused with "Plume Boost could not save its undo list, so nothing was changed." (`save_failed()`).
`change_logged(tweak, before, change)`: record, then run the change. A change that fails may have done part of its work: the old value is put back, and the entry is popped only once the setting is as it was (`is_still`); otherwise it stays in the log and the error says so.
`save()`: JSON pretty to `undo.tmp`, then rename. When the engine is `locked` (unreadable log that could not be moved) every save fails, so nothing can be changed.

Reading the old value: `old_reg` uses `reg_get_raw` (`RegQueryValueExW`, unexpanded) and `Val::exact`: a plain `Dword`/`Sz`/`Bin` only if writing it back gives the same type and bytes, otherwise `Val::Raw { ty, data }`. A read error (not "absent") stops the change. `missing_key` walks `path` from the top and returns the first key that does not exist (`reg_key_exists`; unknown counts as existing).

## Applying a batch (`Engine::apply`)

1. Keep the `TWEAKS` whose id is in `ids` (catalogue order).
2. Several plan tweaks: only the last one (in catalogue order) stays.
3. Sort plans first (so `Op::Power` goes to the new plan).
4. Per tweak: `On` → `already`; `Unavailable` → `failed` with `Fail::Missing`; else run each op; the first error stops that tweak, and what it had already changed is put back (`put_back_from`): a tweak is in place whole or not at all.
5. `Report.after` = max `After` of applied tweaks, None when `Now`.

`Op::Plan`: if already active, nothing. Else old = active plan; target = `find_plan(src)` or a new copy whose GUID is chosen and logged (`created`) before Windows makes it, so a stop in between leaves nothing unknown; if activation fails the copy is deleted.

## Undo one tweak (`Engine::undo`)

Walks the log newest first, for entries of that tweak:
- If a later entry has the same key, this entry is not restored: its old value is handed to the later entry (for two `Plan` entries, `old` from the older and `created` from the later or the older). If both made plan copies, the older copy is deleted first; failure keeps the entry.
- Otherwise `restore(before)`; success removes the entry (`take_entry`), failure keeps it.
- `take_entry` passes `whole` of the oldest DxFlag entry to the next DxFlag entry, so the original DirectX value survives.
Returns the failures; notices (plan fallback) go to `Engine::notices`.

## Undo everything (`Engine::undo_all`)

Restores every entry newest first. When an older entry of the same key succeeds after a newer one failed, the newer one is "settled" (`settle`): the setting is already back to the original, so the newer entry is dropped, after deleting its plan copy if it made one. Entries that still fail stay in the log. Used by the window ("Undo everything") and by `--undo-all`.

## `restore` per variant

- `Reg`: `old` Some → `reg_set` (any type); None → `reg_del` then `remove_made_keys` (deletes `path`, then each parent, while empty, never above `made`).
- `DxFlag`: recompute the string with the pair restored/removed; if the value did not exist before (`Whole::Absent`) and the string is empty → delete value and made keys; if pairs equal those of `Whole::Was(v)` → write `v` exactly; empty → delete; else write the string.
- `Plan`: activate `old`; if that fails and `old` is no longer listed, activate Balanced or any listed plan other than `created`, and add the notice "The power plan used before no longer exists: {} is active instead."; then `delete_plan(created)`.
- `Power`: skipped (Ok) if the plan is gone; else `power_set`.
- `Service`: `set_service_start`.
- `Gpu`: card must exist; writes `caps.clamp(old)`.
- `Attrib`: `set_power_attrib(SUB_PROCESSOR, setting, old)`.
- `Mode`: `set_power_mode(ac, old)`.

## The allow-list (why Undo refuses some entries)

Comment in `engine.rs`: `undo.json` and snapshots live in the user's folder, writable by any program of that user, and Undo may run as administrator. So `Before::trusted` accepts only what Boost itself could have written:
- `Reg`: `managed_reg` (in `tweaks::registry_values`), raw type ≤ 11, `made` at or above the value's own key (`key_at_or_above`).
- `DxFlag`: `managed_dx(name)`, `old` without `;` or `=`, `whole` raw type ≤ 11, `made` at or above `DX_PATH`.
- `Plan`: `old` is a GUID (`is_guid`); `created` a GUID and not one of Balanced, High, Power saver, Ultimate.
- `Power`: plan is a GUID and setting in `snapshot::POWER_SETTINGS`.
- `Service`: `managed_service` (`snapshot::SERVICES` = SysMain, WSearch, or a service op) and start 2..=4.
- `Gpu`: always (values are clamped to the driver's ranges on restore).
- `Attrib`: setting in `snapshot::ATTRIB_SETTINGS` and `old` ≤ 2.
- `Mode`: `old` is one of `guids::MODES`.

`Engine::new` removes untrusted entries at load (`take_untrusted`) into `Engine::refused`, copies the file as `undo.refused.json`, and the window toasts "{} entries of the undo list were left out...". `restore` refuses an untrusted entry again with `refused_text()`.

## Unreadable log

`Engine::new`: a missing file is an empty log. A file that cannot be read or parsed is renamed to `undo.bad.json` (or `undo.bad (2).json` ... up to 99, `keep_aside`) and a new log starts (`bad_log`, toast on first live tick). A run without a window (sign-in, `--undo-all`) may be the one that moves it: the next window finds it with `untold_log` and says it; `Settings.told_logs` holds the names already told (a window's start drops those of deleted files: the next damaged list may take the name). If it cannot be renamed, `locked = true`: nothing can be changed.

## What something else undid (`Engine::drifted`)

The tweaks with an entry in the log that are no longer in place, though no later change of Boost took their setting: Windows (an update) or another program changed them. The window shows them on Overview and Changes (`changes_view::drift_card`) with "Apply again" (`Hit::ApplyAgain`: the usual Apply dialog with these tweaks). Nothing is put back by itself. The first original value stays in the log, so Undo still gives the PC as it was before Boost.

## Other engine entry points

`made_plans()` (the plan copies in the log), `set_power` (logged "cpu"), `set_mode` and `set_attrib` (logged "cpu"), `set_reg` (logged under any id; used for "gpu_signin"), `set_gpu` / `reset_gpu` / `revert_gpu` (see [internals-gpu.md](internals-gpu.md)), `replace_log` (after a full snapshot restore), `merge_log` (after a partial one; both first remove, while empty, the keys Boost had made for values the snapshot took away, `clear_made_keys`: only the forgotten list knew them; the snapshot's entries first, then those of this log about other settings and the plan copies still there; what is as before Boost goes), `restore_point` (System Restore point named "Plume Boost", appended to `restore_points` when Windows really made one; `Ok(false)` when it kept the one of the last 24 hours), `admin_needed(ids)` (ticked tweaks needing admin and not On), `undo_needs_admin`.
