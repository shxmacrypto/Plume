# backup: architecture (start to finish)

Read this when you need the start-up order, the threads and state of Plume Backup, how a run reports back, or how it shuts down.

## Start (`src/main.rs`, `main`)

1. `cli::mark()` (window mark). If `cli::parse` recognises `--ensure-plan` or `--run-plan`: load settings, set the language, `cli::main` (hand to the running window or work here), exit with its code. No window, no COM.
2. `--unregister`: remove the Run value, send `quit` to the running window, wait up to 5 s, exit 0.
3. A running window (unless `PLUME_BACKUP_TEST_PORT` is set): send `run` (with `--run`) or `open` (unless `--background`) and return.
4. Per-monitor DPI v2, `OleInitialize`, COM apartment; `Gfx`; settings and language; theme (accent emerald `ACCENT` = `0x059669`).
5. Window "Plume Backup", 1080 × 760, minimum 860 × 600, no saved placement; not activated with `--background` or `PLUME_BACKUP_NOACTIVATE`. `App::new` loads settings and `plans.json`, reads the autostart value. `win.mark(mark)`.
6. `--background` hides the window. Tray icon added. `App::start` (schedule timer, first check). `--run` queues every non-paused plan.
7. A window hook: `WM_CLOSE` hides instead of closing while `keep` (setting `background` and not quitting); tray messages (`sys::WM_TRAY`) show the window or open the tray menu.
8. Test hook (test-hook builds), then the message loop.

## Threads

| Thread | Work |
|---|---|
| UI thread | `App`: views, editor, queue, schedules, notifications, saving `plans.json` and `settings.json` |
| Presence check (one at a time) | `sys::resolve` of every plan's destination → `on_presence` |
| Run (one at a time) | resolve destination, `engine::run`, progress closures → `on_progress`, end → `on_done` |
| Restore-view loaders (`App::bg`) | `snapshots`, `list`, `restore`, `plan_folders` |
| Command-line process | separate process: hands a request to the window or runs it itself |

Workers post closures with `Sender::send`; `ui::with_app` downcasts the handler. Progress messages are thinned to one per 120 ms plus each phase end (`forward`).

## State (`src/ui/mod.rs`, `App`)

`store: Store` (plans and states), `set: Settings`, `view: View` (`Plans`, `Edit`, `Restore`, `Settings`), editor `draft: Option<Draft>` and open text field `field`, `running: Option<Running { id, stop, prog }>`, `queue`, `present` (destination presence per plan at the last check), `keys` (of the encrypted backups known now), `recovery` (the text shown), restore view (`rplan`, `browse: Browse`, `snaps`, `snap`, `path`, `rows`, `sel`, `restoring`, `others` and `other`, `not_back`), `scheduled` (runs a schedule started), scroll per zone (`Zone`, 6 zones), toast, `autostart`, `keep`, `quitting`, `log` (last 300 events, read by tests), `cli_waits` (plan id, nonce), language list state.

## A scheduled run, end to end

Timer `SCHED` (30 s) or `Event::Devices` → `check_schedules` (thread) → `on_presence` → `is_due` → `enqueue` → `start_next` (thread: `engine::run`) → `on_progress` (status in the plan card, tray tip, Today page) → `on_done` (state, `plans.json`, CLI answers, balloon, next in queue). Details: [internals-scheduling.md](internals-scheduling.md), [internals-engine.md](internals-engine.md).

## Shutdown

`Event::Close` (only reached when quitting, or with `background` off) → `App::shutdown`: stop flag of the running backup set, tray icon removed. The interrupted run leaves a `.partial` version or a mirror marked incomplete; the next run resumes. The `--unregister` path makes the running app quit through the `quit` message.
