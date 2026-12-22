# apps/task: files, settings, registry

Read this when you need where Plume Task stores anything, a settings key and its default, or the registry values it writes.

## Files

`settings.json` in `settings::data_dir()` = `PLUME_TASK_DIR`, else `%LOCALAPPDATA%\Plume\Task` (fallback `%TEMP%\Plume\Task`); written through `settings.tmp` + rename on every settings change, sort change and close. Also written when the Windows session ends. Test builds only, in the same folder: `elevate.txt` (what a restart as administrator asked for), `run.txt` (a task asked for as administrator), `explorer.txt` (the Explorer it would restart).

## Settings (`Settings`, `#[serde(default)]`)

| Key | Type | Default | Allowed | Effect |
|---|---|---|---|---|
| `theme` | string | `system` | `system`, `dark`, `light` | |
| `lang` | string | `system` | `system` or a code of `plume_ui::lang::ALL` | other codes show as "Same as Windows" |
| `interval` | u32 ms | 1000 | 500, 1000, 2000, 0 (paused) | sampler period |
| `sort` | `Col` | `Cpu` | `Name`, `Cpu`, `Mem`, `Disk`, `Gpu`, `Impact` (serialised as these names) | sort column |
| `desc` | bool | true | | descending |
| `page` | string | `apps` | `apps`, `perf`, `startup`, `settings` | page at start |
| `sections` | bool | true | | apps with a window apart from background processes |

## Registry written

Only when the user flips a startup switch: a 12-byte REG_BINARY named after the entry under `...\Explorer\StartupApproved\Run`, `Run32` or `StartupFolder` (HKCU or HKLM), or a scheduled task's Enabled flag. See [internals-startup.md](internals-startup.md). Nothing is deleted.

## Read

Registry: the Run keys and `StartupApproved` keys; `HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0` `ProcessorNameString`. Everything else comes from APIs (see [internals-sampling.md](internals-sampling.md)).
