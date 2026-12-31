# apps/convert: architecture

Read this when you need the start-up order, the threads, the state of the window, or how a job's results come back.

## Start-up (`src/main.rs`)

1. Arguments. `tools::command(args)`: `--install-tools` anywhere → FFmpeg fetch without a window, exit code (see [internals-tools.md](internals-tools.md)).
2. Arguments joined as `"a" "b"…` (each quoted).
3. Unless `PLUME_CONVERT_TEST_PORT` is set: Explorer starts one process per selected file, so a named mutex `PlumeConvertStarting` is created (initially owned). If it already existed, this copy looks for the window marked `PlumeConvertWindow` up to 30 times, 100 ms apart; the first copy looks once. Found → `send_text(line)` and exit. The first copy keeps the mutex until its window exists.
4. DPI awareness per-monitor v2, `OleInitialize`, COM STA, `Gfx::new()`, theme from `plume_ui::look::dark("system")`.
5. Window "Plume Convert", 1120 × 760, minimum 900 × 620, background `0x141416` dark / `0xf6f6f8` light, no activation with `PLUME_CONVERT_NOACTIVATE`. `ui::App::new`: settings, language, WIC factory, tools state (`tools::ready()`), Explorer menu state (`shell::installed()`), `TICK` timer 500 ms.
6. Mark `PlumeConvertWindow`; `DragAcceptFiles` + a hook on `WM_DROPFILES` that sends the paths to `App::add_paths`.
7. Arguments given → `App::open_args(line)` (split with `ui::split_args`, quotes group words).
8. `test_hook::start` (test-hook builds), `window::run()`.

A second launch's text arrives as `Event::Opened(text)`: window to front, files added to the queue (Ready, not started).

## Threads

| Thread | What | Back to the window |
|---|---|---|
| UI | `App`: queue, settings, painting | – |
| Worker (one per job, one job at a time) | `queue::run`: ffprobe, FFmpeg children, WIC | `win.sender()` → `App::on_msg(id, Msg)` and `App::finished(id, result)` |
| stderr reader (per FFmpeg run) | collects FFmpeg's stderr | joined by the worker |
| Download (when needed) | `tools::install` | sender → `Tools::Installing(f)`, then `Ready` (and `pump`) or `Failed` |
| Hardware check (settings) | `ffmpeg::hw_cached` | sender → `hw_label` |

`Msg::Progress(0..1)` and `Msg::Note(text)` (English; shown translated by `tr_dyn` when known).

## State (`App`, `src/ui/mod.rs`)

`set: Settings`, `view: View::{Main, Settings}`, `items: Vec<Item>`, `next_id`, `running: Option<(id, Arc<Ctl>)>`, `tools: Tools::{Ready, Missing, Installing(f32), Failed(msg)}`, hits/hover/pressed, `left_scroll`/`queue_scroll` and their content heights, `edit_for`/`edit_shown` (trim fields), `trim_text` (the two typed strings), `toast`, `hw_label`, `hw_checking`, `menu_on`, `log` (≤ ~300 lines, for tests), `menu` (the open list), `drag` (a scroll bar held), `panel_x`, `preview` and `grip` (the film of "Trim" and the handle held, `src/ui/preview.rs`), `next_pic` and `stale` (names of the pictures given to the canvas, those to forget).

## Flow of a conversion

`add_paths` → Ready → "Convert" (`App::start`: specs fixed now, Waiting) → `App::pump` (FFmpeg fetched first if missing) → worker `queue::run` → `App::finished` → next. Details: [internals-queue.md](internals-queue.md). Changing a preset after "Convert" does not change items already Waiting (their `Spec` is fixed); Retry reuses the item's own `Spec`.

## Painting

`App::paint_all`: Main view = right side (drop zone, queue, bottom bar) then left column (preset tiles and options); Settings view = settings page; then top bar, caption buttons, language list, toast, and `place_edit` (the single native edit box over the trim field being typed in). See [ui.md](ui.md).

## Shutdown

`Event::Close`: settings saved; a running job is cancelled and the window waits up to 10 s (`Ctl::wait_done`) so its half-written output is removed. No confirmation, even with files waiting. Not established: handling of Windows log-off (`WM_QUERYENDSESSION`).
