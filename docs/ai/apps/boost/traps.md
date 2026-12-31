# apps/boost: traps and invariants

Read this when a change touches the engine, the undo log, snapshots, GPU writes or elevation, before you commit it.

## Invariants

- **Log before change.** Every change goes through `Engine::change_logged`: the old value is saved to `undo.json` before the write; if saving fails nothing changes (`engine::save_failed()`). The same for `gpu_guard.json` (`under_guard`) and `restoring.json`. A direct `be.reg_set` from new code breaks Undo and the uninstaller's `--undo-all`.
- **The undo list only shrinks when the PC did go back.** After a snapshot restored in part, `merge_log`, never `replace_log`; a snapshot that can't be read changes nothing.
- **Whole or not at all.** A tweak, a card's settings or a try that fails half way is put back; an entry leaves the log only when the setting really is as it was (`is_still`).
- **Undo everything walks backwards.** Order matters: it restores the original state whatever happened in between (module comment of `engine.rs`).
- **Single undo hands its value forward** to a later entry of the same key; never "just restore" an entry that has a newer sibling.
- **Allow-list.** Undo and snapshot restore only write what Boost can write (`Before::trusted`, `snapshot::vet`). Reason (comment in `engine.rs`): those files are in the user's folder, writable by any program, and Undo may run as administrator. Anything new Boost writes must be added to these lists or its own undo will be refused.
- **The window never waits for the engine while `busy`.** The worker holds it, maybe for a minute: a button that needs `engine.lock()` checks `self.busy` first and is drawn off (`set_signin`, `profile_delete`).
- **Never write over a file that could not be read.** A damaged one is kept aside first (`engine::keep_aside`: the undo log, the graphics profiles).
- **Never delete from `RETIRED`.** Old logs need its ids.
- **GPU values are always clamped** to what the driver reported (`Caps::clamp`), when trying, undoing, restoring snapshots, reverting the guard and applying at sign-in. Reason (comment on `revert_guard`): `gpu_guard.json` and profiles are user-writable.
- **Libraries only from System32 by full path** (`system_dll`), never the current folder.
- **Test builds never write to the PC** (`may_write`); keep that check in every new `Real` writer.
- **HKCU is the launching account's.** Elevated copies get `--user <SID>`; with another account's rights `Real` writes `HKEY_USERS\<SID>` and uses that profile's data folder. Never read HKCU or `%LOCALAPPDATA%` directly in new code: go through `Backend` and `settings::data_dir`.
- **Every kind of core.** On hybrid Intel processors `PROC_MIN`, `PROC_MAX`, `EPP` and `PARK_MIN` reach only the slow cores; the fast ones have their own GUIDs (`PROC_MAX_1`, `PROC_MAX_2`...). Write through `Engine::set_power` (all or none), read through `live::limits`, both on `guids::for_classes`.
- **One plan only** per batch: plans exclude each other and run first.

## Things that look wrong but are right

- `game_mode` and `fast_startup_on` are usually already "On" and Apply logs nothing: their `absent` (or default) value already matches.
- `Op::Plan` and `Op::Power` never need admin, while HKLM and services do (`Op::needs_admin`).
- A plan tweak counts as "On" when the active plan merely has the same name as the template (`plan_is_active`): Boost's copy of a hidden plan has a new GUID.
- **Power mode and power plan are two things.** The mode (Windows 11, `guids::MODES`, formerly "overlays") only counts with a Balanced plan, and brings its own EPP and core parking over the plan's. `NO_SUBGROUP`/`PERSONALITY` tells the kind of a plan. In French the plan is "mode d'alimentation", so the other is always "Mode d'alimentation de Windows 11".
- `Before::Plan` uses the single key `plan`: all plan changes share it.
- `Whole` keeps the full DirectX value so Undo writes back exactly the old string (even an empty one or another type), not a rebuilt one.
- `reg_key_exists` answers "exists" when it cannot tell: a key is never wrongly taken as one Boost made (then deleted).
- AMD has no "Auto" fan: the driver keeps a curve; Stock settings uses AMD's own reset.
- `revert_gpu` removes the try's log entry only when the try added it (`logged`): a second try of the same card logs nothing (`record` dedupe).
- `refresh` uses `try_lock` and silently skips while a worker runs.
- The snapshot of Undo everything is taken, but a single Undo takes none.

## Windows quirks handled

- `RegGetValueW` expands REG_EXPAND_SZ and can need a bigger buffer: read in a loop up to 4 times; the undo log uses `RegQueryValueExW` raw.
- Power settings: Windows rereads a plan's values only when it is (re)activated, so `power_set` re-activates the active plan.
- System Restore status 1058 = turned off; 5 = admin.
- `powercfg` failures are classified as admin if the text mentions access/administrat.
- The PC's clock can jump: the guard compares Windows' start number and uptime; the computed boot time (60 s of tolerance) serves only files of older versions.
- A window run as administrator gets no `WM_COPYDATA` from a normal launch by default: `ChangeWindowMessageFilterEx` lets it in (`main.rs`).

## Known limits (from comments)

- NVIDIA and AMD bindings were never run on real cards (module comments); every value read is range-checked.
- NVIDIA offsets and power limit reset at Windows restart; "At sign-in" exists for that.
