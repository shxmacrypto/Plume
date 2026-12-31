# apps/boost: files, registry and settings

Read this when you need a file Boost writes, a settings key and its default, or the registry/power state it touches outside the tweaks.

Data folder (`settings::data_dir`): `PLUME_BOOST_DIR`, else the fake PC's folder (`PLUME_BOOST_FAKE`, or `%TEMP%\plume-boost-fake` in a test build), else (run as administrator for another account, `--user`) `<that profile>\AppData\Local\Plume\Boost`, else `%LOCALAPPDATA%\Plume\Boost`. Fallback if never initialised: `%TEMP%\plume-boost`.

## Files

`settings::put(file, bytes, flush)` writes them: a temporary file, renamed over the old one. `flush` (`undo.json`, `gpu_guard.json`, `restoring.json`, `gpu_profiles.json`): on the disk, under its name, when it returns, because a graphics card change that follows may freeze the PC. `settings.json` is not flushed (saved on the window's thread, and nothing in it is needed to put the PC back).

| File | Format | Written by | Notes |
|---|---|---|---|
| `settings.json` | `Settings` JSON | `Settings::save` on every settings change, page change, tick, close, end of the Windows session | tmp + rename; unreadable → defaults |
| `undo.json` | `UndoLog` | `Engine::save` after every logged change and every undo | flushed; see [internals-undo.md](internals-undo.md) |
| `undo.bad.json`, `undo.bad (n).json` | the unreadable log, kept aside | `keep_aside` at start | n up to 99; the window names the last one it has not told yet (`told_logs`) |
| `undo.refused.json` | copy of a log that had untrusted entries | `Engine::new` | |
| `gpu_profiles.json` | `Profiles { list, signin }` | `Profiles::save` (`save_json`, flushed) | not written over when it can't be read |
| `gpu_profiles.bad.json`, `gpu_profiles.bad (n).json` | the damaged profiles, kept aside | `Profiles::to_change`, before the next change of a profile | |
| `gpu_guard.json` | `Guard { card, changed_at, previous, boot, also, boot_id, uptime, asking, resets_from }` | `under_guard`, before every change of a card (Try, Stock, sign-in, snapshot restore); without it nothing is changed | deleted when stable, reverted, damaged, or after an undo that put the card back |
| `restoring.json` | the folder of the snapshot being restored | `restore_now`, before its first change | deleted after the last one; found at start: the rest is offered again |
| `Snapshots\<stamp>\...` | see [internals-snapshots.md](internals-snapshots.md) | `snapshot::take`, `take_before_restoring` | 60 kept |
| `Plume Backups\`, `backup-data\` | test builds only | `backup_link` | real builds use Documents\Plume Backups and Plume Backup's own folder |
| `fake_system.json` | `fake::State` | the imaginary PC, after every change | tests only |

## Settings (`src/settings.rs`, `#[serde(default)]`)

| Key | Type | Default | Values / effect |
|---|---|---|---|
| `theme` | string | `system` | `system`, `dark`, `light` (`settings_view` `THEMES`); `system` follows `plume_ui::look::dark` (Suite, then Web, then Windows) |
| `lang` | string | `system` | `system` or a code of `plume_ui::lang::ALL`; anything unknown shows as "Same as Windows" |
| `page` | string | `overview` | `overview`, `tweaks`, `cpu`, `gpu`, `changes`, `settings` (unknown → overview) |
| `profile` | string | "" | `gaming`, `balanced`, `battery`, or "" when ticks were changed by hand |
| `ticked` | [string] | [] | ticked tweak ids, kept across the restart as administrator |
| `offs` | [string] | [] | tweaks switched off again, undone at the next Apply (ignored once they have nothing to undo) |
| `restore_point` | bool | true | the Apply dialog's "System Restore point" switch starts on; toggling the switch in the dialog also saves it |
| `backup` | bool | true | keep a copy of each snapshot with Plume Backup |
| `gpu_card` | string | "" | selected card id; replaced by the first tunable card (else the first) when absent |
| `monitor` | bool | false | the always-on-top monitor is open (reopened at the first live tick) |
| `gpu_signin_blocked` | bool | false | the sign-in profile is paused after a crash-guard revert |
| `gpu_notice` | string | "" | reason code `driver_reset` / `unclean_restart` / `not_kept` / `needs_admin` (older files: the sentence) |
| `intel_waiver` | bool | false | Intel's overclocking waiver accepted |
| `told_logs` | [string] | [] | the unreadable undo lists kept aside (`undo.bad*.json`) the person was told about |

## Registry and system state touched outside the tweaks

| What | Where | When |
|---|---|---|
| Sign-in profile | `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` `PlumeBoostGpu` = `"<exe path>" --apply-gpu-profile` | "At sign-in" on a profile; logged as `gpu_signin` |
| Processor settings | active plan, `SUB_PROCESSOR`: PROC_MIN `893dee8e-2bef-41e0-89c6-b55d0929964c`, PROC_MAX `bc5038f7-23e0-4960-96da-33abaf5935ec`, BOOST_MODE `be337238-...`, EPP `36687f9e-e3a5-4dbf-b1dc-15eb381c6863`, PARK_MIN `0cc5b647-c1df-4637-891a-dec35c318583`; plugged in and on battery | Processor page; logged as `cpu` |
| Windows 11's power mode, plugged in and on battery | `PowerSetUserConfiguredACPowerMode` / `...DCPowerMode` (powrprof.dll, found at run time: Windows 10 has none), no admin; one of `guids::MODES` | Processor page; logged as `cpu` |
| Visibility of BOOST_MODE, EPP, PARK_MIN in Windows' advanced power options | `PowerWriteSettingAttributes` (0 shown, 1 hidden), machine-wide, admin | Processor page "Show them"/"Hide them"; the three together; logged as `cpu` |
| System Restore point "Plume Boost" | `SRSetRestorePointW` (BEGIN/END_SYSTEM_CHANGE, MODIFY_SETTINGS) | Apply with the switch on; admin; status 1058 = "System Restore is turned off on this PC." Windows also says yes when it makes none, having one of the last 24 hours: the highest `SequenceNumber` of `SystemRestore` (WMI, `root\default`) before and after tells, with the number the call gives |
| Power plan copies | `PowerDuplicateScheme` of a template (Ultimate) | `Op::Plan` when the plan is not listed; deleted on undo |
| Graphics card settings | driver libraries | Graphics page; logged as `gpu` |

## Read only

`HKLM\SYSTEM\CurrentControlSet\Control\Power` `HibernateEnabled` (Fast Startup availability), `HKLM\SYSTEM\CurrentControlSet\Services\<name>` `Start` (service state), `HKLM\SYSTEM\CurrentControlSet\Control\Windows` `ShutdownTime`, the number of Windows' start (`boot_id`) and the last event of the System log before it (crash guard), `HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0` `ProcessorNameString`, System event log (Display 4101).

## Not established

Whether any other Plume program reads Boost's `settings.json` or `undo.json` (the uninstaller only runs `--undo-all`, per the comment in `main.rs`; the uninstaller's code was not read here).
