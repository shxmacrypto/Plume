# apps/convert: the queue, one job start to finish, output names, cancel

Read this when you change how files wait and run, how a job reports progress, retries in software or smaller, how outputs are named, or what is cleaned after a cancel or a failure.

## Queue in the window (`src/ui/mod.rs`)

- `Item { id, src, size, state, frac, started, note, out, out_size, spec }`; `State::{Ready, Waiting, Running, Done, Failed(msg), Cancelled}`.
- `App::add_paths(paths)`: a folder is walked on a thread (`naming::walk`: sub-folders too, in name order, only what `opts::known` recognises, at most `MOST` = 5,000, links not followed), each file with its place in the folder (`Item.sub`); then `App::add_files` adds a file unless the same path is already Ready, Waiting or Running. A file given by itself is accepted whatever its type; unsupported ones fail when run.
- `App::start` ("Convert" button, Enter): nothing Ready and the queue empty → opens the file picker. Ready files the preset makes nothing of (`App::misfit`, from their name) stay Ready; when none fits, a toast says why and nothing starts. The same with "Trim" when one of its two fields holds something that is not a time (`trim_wrong`; the line under the fields says it too). Else `group_photos`, then every Ready item that fits gets `Spec` from the current preset and options (`App::spec_for`, including the trim fields) and becomes Waiting; settings saved; `pump`.
- `group_photos`: GIF preset with "One animated GIF" (`gif_together`) and at least 2 Ready pictures (`ffmpeg::is_picture`): the first carries the others in `Spec.extra`, the others leave the list, its size is the sum.
- `App::pump`: when a Waiting item needs FFmpeg (`waits_for_ffmpeg`: every preset except Images, Images to WebP, and a photo already tried that Windows cannot read, `Item.needs_ffmpeg`) and `tools::ready()` is false, start `install_tools`. Then, if nothing runs, take the first Waiting item, or while FFmpeg is missing the first that does without it (`next_file`; the others show "Waiting for FFmpeg"): mark Running, create `Arc<Ctl>`, publish to Today, spawn a worker thread (COM MTA) running `queue::run`; progress and notes come back through `win.sender()` into `App::on_msg`; the result into `App::finished`, which records the state, writes the Today line, and calls `pump` again. One job at a time.
- Cancel one (`App::cancel`): if running, `Ctl::cancel`; if Waiting or Ready, becomes Cancelled. "Cancel all": every Waiting item Cancelled and the running job cancelled. Retry: an item with a `spec` (any state) becomes Waiting again (its previous output is forgotten, not deleted). Remove: not allowed for the running item. "Clear finished": removes Done, Cancelled and Failed items.
- FFmpeg download failure: every Waiting item that needs it becomes `Failed("FFmpeg could not be downloaded: <reason>")`; the others go on.
- The file and folder dialogs open after the event (`Cx::after`): the queue goes on behind them.

## `queue::run(spec, ctl, report)` (`src/queue.rs`)

1. `Preset::Images` → `run_picture`.
2. Source is a picture (`ffmpeg::is_picture`, by extension): GIF preset → `run_photo_gif`; any other preset → `"This is a picture: use the Images or GIF preset"`.
3. `ffmpeg::probe` with `tools::ffprobe()`; check cancel. A film whose file does not say its length is measured by a quick copy to nowhere (`ffmpeg::length_args`).
4. Output folder `naming::out_dir(src, out_dir, sub)` (the sub-folders it makes are removed by `unmake` when the job fails); reserve the output: `naming::reserve_file` with `ffmpeg::out_ext`, or `naming::reserve_folder(…, "frames")` for frames.
5. Temp two-pass log path `passlog_path()` = `%TEMP%\plume-convert-<pid>-<n>`.
6. `encode` (below), then `clean_passlog` removes `<log>-*.log*` files (x264 writes `<log>-0.log` and `.mbtree`), and the palette of a GIF (`ffmpeg::palette`) goes too.
7. Success: size of the file, or sum of the folder's files; with `keep_date`, `same_dates` gives the file the dates of the source. Failure (including cancel, and a frames folder left without a picture): `remove_made(output)` removes only what this job reserved/created, then returns the error.

### `encode`

- If `spec.hw` and `ffmpeg::uses_hw`, `hw_cached` detects the encoder (note = its label, e.g. "NVIDIA NVENC").
- Loop: build `Ctx`, `ffmpeg::plan`, `run_passes` (note "Pass i of n" when several).
  - Failure while cancelled → `CANCELLED` (`"cancelled"`).
  - Failure with hardware → note `"Graphics card encoder failed: using the processor"`, progress 0, rerun in software.
  - Other failure → error.
- Discord: file over `target_bytes` → note `"A little too big: trying again smaller"`, squeeze, rerun; after 3 attempts error `"Still too big after 3 tries"`.
- "Smaller file" made by the graphics card and not lighter than the source: the same note, then the processor, which has a ceiling (`lighter`).
- Done: progress 1.

### `run_ffmpeg(args, ctl, at)`

Spawns FFmpeg (stdout and stderr piped). A thread reads all of stderr. The `Child` is stored in `Ctl` so `Ctl::cancel` can kill it; if cancel was asked between the check and the store, it kills at once. Stdout lines go through `progress_line`; at each block end `at(time)`. Exit 0 → Ok; cancelled → `CANCELLED`; else `last_error(stderr)` = last non-empty stderr line, cut to 200 chars, or `"FFmpeg stopped with an error"`.

### Pictures (`run_picture`)

WebP needs FFmpeg (`"FFmpeg is needed for WebP"`). Reserve output, progress 0.3, `image::convert` (WebP via `ffmpeg::webp_args` run by `run_ffmpeg`), progress 1. Failure, or a result of 0 bytes → remove output. The WIC part cannot be interrupted midway: a cancel takes effect when it returns.

### Photos → GIF (`run_photo_gif`)

Sources (`src` + `extra`) sorted by `naming::by_name`; output reserved next to the first photo; frames folder `<passlog>.frames` in `%TEMP%`; `image::gif_frames` (progress 0..0.5, a cancel stops between photos), then FFmpeg with `photo_gif_args` (progress 0.5..1 over `n × gif_secs`). The frames folder is always removed.

## `Ctl`

`cancel` (flag + kill the child), `cancelled`, `set_done` (said by the worker after `run` returned), `wait_done(limit)` (polls every 15 ms). On window close (`Event::Close`) the running job is cancelled and the window waits up to 10 s so the half-written file is removed before the process ends. While something runs or waits, the window's `WM_CLOSE` is held and `App::ask_close` asks first (`Hit::Ask(bool)`).

## `remove_made`

Up to 20 tries, 100 ms apart (2 s): an antivirus or the indexer may hold a just-written file. `NotFound` counts as done. Folder → `remove_dir_all`.

## Output names (`src/naming.rs`)

- `out_dir(src, chosen, sub)`: the chosen folder if it exists, with `sub` (the place of the file in the folder that was dropped) under it; else the source's folder. Also gives the folders it made.
- `candidate(src, dir, label, ext, n)`: `"<stem> (<label>).<ext>"`, then `"<stem> (<label> 2).<ext>"`… (`label` = `converted` for files, `frames` for frame folders).
- `reserve_file`: n = 1..9999, skips a name equal to the source (case-insensitive), takes the first that `create_new` succeeds on; FFmpeg then writes into that empty file (it runs with `-y`). `reserve_folder`: `create_dir` the same way. Nothing is ever overwritten.
- `by_name`: natural order (digit runs compared as numbers, case-insensitive): "photo 2" before "photo 10".
- `size_text`: `B`, `KB` (0 decimals), `MB` (1), `GB` (2), decimal units.

## Today page (`src/today.rs`)

`today::publish(items, running)` writes Plume Convert's lines for Plume Suite's Today page through `plume_ui::today::publish(data_dir, lines)`: the running file (`Kind::ConvertRunning`, name, progress, number waiting) and the last ended one (`Kind::ConvertDone`, output name when done or source name when failed, `ok` flag; a cancel writes nothing). Called when a job starts, on every progress message, and when it ends.
