# apps/task: the card

Read this first for Plume Task: what it is, where each thing lives, which file of this folder to open next.

Plume Task (`plume-task.exe`, crate `plume-task`, folder `apps/task`): a task manager. Programs grouped by executable with processor, memory, disk, graphics and battery impact; a "what's slowing my PC" card; End task with clear reasons; Details; live graphs of the last minute; startup apps with a switch each. Window mark `PlumeTaskWindow`. Threads: UI, `sampler` (every 0.5/1/2 s), short workers for startup list, startup switch and ending, test socket. Nothing goes online; only `settings.json` is saved.

## To change X, open Y

| To change | Open | Read |
|---|---|---|
| a number, a rate, grouping, battery impact, the summary | `src/sampler.rs`, `src/model.rs`, `src/sys.rs`, `src/pdh.rs` | [internals-sampling.md](internals-sampling.md) |
| End task, reasons, restart as administrator | `src/ui/mod.rs` `open_end`, `confirm_end`; `src/sys.rs` `can_end`, `end` | [internals-end-task.md](internals-end-task.md) |
| Run new task, the restart of Explorer | `src/shell.rs` | [internals-end-task.md](internals-end-task.md) |
| services under their host | `src/services.rs` | [internals-sampling.md](internals-sampling.md) |
| startup entries | `src/startup.rs` | [internals-startup.md](internals-startup.md) |
| a page, column, control, key | `src/ui/*.rs` | [ui.md](ui.md), [features.md](features.md) |
| a setting | `src/settings.rs`, `src/ui/settings_view.rs` | [data.md](data.md) |
| command line, env vars, test socket | `src/ui/mod.rs` `Start`, `src/test_hook.rs` | [interfaces.md](interfaces.md) |

## Files of this folder

- [features.md](features.md), [architecture.md](architecture.md), [ui.md](ui.md), [data.md](data.md), [interfaces.md](interfaces.md).
- [internals-sampling.md](internals-sampling.md), [internals-end-task.md](internals-end-task.md), [internals-startup.md](internals-startup.md).
- [recipes.md](recipes.md), [tests.md](tests.md), [traps.md](traps.md).

## Five worst traps

1. Identify a process by (PID, create time), never by PID alone.
2. Do not read Windows from the window per refresh: add it to the sampler.
3. Never delete a startup entry; turn it off with `StartupApproved` or the task flag.
4. Honour `PLUME_TASK_STARTUP_KEY` in any new startup source, or tests change the real startup list.
5. Before elevating, unmark the window (`sys::unmark`), and re-mark it if Windows refuses.
