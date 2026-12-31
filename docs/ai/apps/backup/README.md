# backup: card

Read this first for any task on Plume Backup, the backup app.

Plume Backup: scheduled backups of folders to a drive, folder or network share, as dated versions (unchanged files hard-linked) or a mirror, with a restore view. Package `plume-backup` (`apps/backup`), program `plume-backup.exe`, plume-ui window marked `PlumeBackupWindow`, tray icon, Run value `Plume Backup`. Data: `%LOCALAPPDATA%\Plume\Backup` (`settings.json`, `plans.json`). Threads: UI thread owns `App`; one presence-check thread, one run thread at a time, short threads for the restore view. No network of its own.

## To change X, open Y

| To change | Open (item) | Read |
|---|---|---|
| how files are compared, copied, resumed | `src/engine.rs` (`run`, `same`, `copy_file`, `run_versions`, `run_mirror`) | [internals-engine.md](internals-engine.md) |
| retention | `src/engine.rs` (`prune`) | [internals-engine.md](internals-engine.md) |
| snapshot layout or meta | `src/engine.rs` (`ROOT`, `Meta`, `snapshots`) | [internals-engine.md](internals-engine.md) |
| restore and browsing | `src/engine.rs` (`restore`, `origins`, `list`), `src/ui/mod.rs` (`do_restore`) | [internals-restore.md](internals-restore.md) |
| when plans run, queue, notifications, tray | `src/ui/mod.rs` (`is_due`, `start_next`, `on_done`), `src/sys.rs` | [internals-scheduling.md](internals-scheduling.md) |
| USB drive found again | `src/sys.rs` (`resolve`, `serial_of`) | [internals-scheduling.md](internals-scheduling.md) |
| command line for other apps | `src/cli.rs` | [interfaces.md](interfaces.md) |
| a plan field or setting | `src/engine.rs` (`Plan`), `src/settings.rs` | [data.md](data.md), [recipes.md](recipes.md) |
| the state and facts of a plan | `src/ui/status.rs` | [ui.md](ui.md) |
| the restore page | `src/ui/restore_view.rs` | [ui.md](ui.md), [internals-restore.md](internals-restore.md) |
| the backups of another PC or a deleted plan | `src/engine.rs` (`plan_folders`), `src/ui/mod.rs` (`open_others`, `show_backups`) | [internals-restore.md](internals-restore.md) |
| encrypted plans | `src/lock.rs`, `src/ui/locked.rs`, `src/engine.rs` (`of_lock`, `Way`) | [internals-encryption.md](internals-encryption.md) |
| files that are only in the cloud | `src/engine.rs` (`CLOUD`, `Ctx::left`), `Plan::cloud` | [internals-engine.md](internals-engine.md) |
| a view or control | `src/ui/paint.rs`, `src/ui/mod.rs` (`act`) | [ui.md](ui.md) |
| the Today page line | `src/today.rs` | [internals-scheduling.md](internals-scheduling.md) |

## Files

- [features.md](features.md): everything the user can do, with code and limits.
- [architecture.md](architecture.md): start order, threads, state, a run end to end, shutdown.
- [ui.md](ui.md): views, editor, restore view, settings, tray, toasts.
- [data.md](data.md): data folder, every setting and plan field with defaults, state, registry.
- [interfaces.md](interfaces.md): command line, `--ensure-plan` and `--run-plan`, window messages, environment variables, test hook.
- [internals-engine.md](internals-engine.md): destination layout, meta file, run algorithm for both modes, excludes, retention.
- [internals-restore.md](internals-restore.md): snapshots, browsing, where files go back, restore rules.
- [internals-encryption.md](internals-encryption.md): keys, password, recovery text, the encrypted files, their rules.
- [internals-scheduling.md](internals-scheduling.md): schedule rules, queue, destination resolution, tray, notifications, Today page.
- [recipes.md](recipes.md): add a plan option, setting, text, schedule, failure, CLI option; change the layout.
- [tests.md](tests.md): every unit test, driving the window, gaps.
- [traps.md](traps.md): safety invariants, decisions with sources, odd-looking code.

## Worst traps

1. Never write, move or delete in a source; a missing source must stop the run.
2. Never delete or overwrite at the destination without checking unreadable folders and links first.
3. Write through `copy_file` (temporary name, then rename); only `temp` holds leftovers.
4. `Plan::folder` is set once: renaming a plan must keep it.
5. `plans.json` belongs to the running window: command-line requests must be handed to it.
6. The list of a folder gives stale sizes and dates: compare with `Ctx::now`, never with what `scan` read.
