# apps/task: architecture

Read this when you need the start-up order, the threads, or how samples reach the window.

## Modules

| Module | Role |
|---|---|
| `src/main.rs` | single instance (`MARK` = `PlumeTaskWindow`), window 1180×760 (min 1000×600), launch arguments (`ui::Start::parse`) |
| `src/sys.rs` | Windows reads (processes, times, memory, network, windows, paths, versions, icons, command lines), ending, elevation |
| `src/pdh.rs` | PDH queries (GPU engines, physical disk) |
| `src/sampler.rs` | the sampling thread |
| `src/model.rs` | plain data and logic (grouping, CPU math, sort, search, battery, summary, formatting), unit-tested |
| `src/startup.rs` | startup entries |
| `src/settings.rs` | `Settings`, `data_dir` |
| `src/i18n.rs` | `tr`, `fill`, `decimal_comma`, `thousands`; French table; other languages from `i18n_more` |
| `src/ui/mod.rs` | `App`, events, actions, dialogs' logic |
| `src/ui/paint.rs`, `apps.rs`, `perf.rs`, `startup_view.rs`, `settings_view.rs`, `draw.rs` | painting |
| `src/test_hook.rs` | test socket (feature `test-hook`) |

## Start-up

1. Unless `PLUME_TASK_TEST_PORT` is set, an open window marked `PlumeTaskWindow` gets an empty string from `launch::start` (comes to front) and this process exits. Launch arguments are not forwarded to it.
2. DPI per-monitor v2, `OleInitialize`, COM STA, `Gfx`, window (`PLUME_TASK_NOACTIVATE` = no focus).
3. `App::new`: settings, language, theme, starts the sampler with the saved interval, page from settings, startup `Source::from_env()`, `admin = sys::elevated()`.
4. `Start::parse(args)`: `--end g|p:<pid>:<create>` → Apps + pending End dialog; `--page <key>` → that page.

## Threads

| Thread | Does | Back by |
|---|---|---|
| UI | `App` | - |
| `sampler` | every interval: one `Sample` ([internals-sampling.md](internals-sampling.md)) | `Sender::send` → `on_sample` |
| startup list | `Source::list` + icons (COM MTA) | sets `startup` |
| startup toggle | `set_enabled` | updates the entry or `Modal::Admin` / toast |
| end | `sys::end` for each target, wakes the sampler | toast |
| test hook | TCP 127.0.0.1 | commands on the UI thread |

The window never reads Windows for the list itself; it sorts and filters what the sampler sent (`rebuild`). Details read the command line on demand (`sys::command_line`: `NtQueryInformationProcess(ProcessCommandLineInformation)`, buffer up to 1 MB).

## Selection

`Sel::Group(key)` or `Sel::Proc(pid, create)`, kept across refreshes (rows are rebuilt each sample). `show_sel` centres a row out of sight; `follow_sel` scrolls just enough after arrow keys.

## Shutdown

`Event::Close` saves settings. The sampler ends when sending to the closed window fails. Restart as administrator saves and closes only after Windows started the new instance.
