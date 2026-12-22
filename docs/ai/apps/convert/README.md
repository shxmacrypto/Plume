# apps/convert: card

Read this when you start any work on Plume Convert; it tells you which file to open next.

Plume Convert: drop files, pick a preset, get converted copies. Program `plume-convert.exe`, crate `plume-convert` (`apps/convert`), window mark `PlumeConvertWindow`, settings in `%LOCALAPPDATA%\Plume\Convert` (`PLUME_CONVERT_DIR`). Videos and sounds through FFmpeg/ffprobe child processes (pinned download into the shared `%LOCALAPPDATA%\Plume\tools`); pictures through WIC. Only network use: the FFmpeg download.

Threads: UI; one worker per job (one job at a time) with an FFmpeg child; a download thread; a hardware-check thread.

## To change X, open Y

| To change | Open (item) | Read |
|---|---|---|
| FFmpeg arguments of a preset | `src/ffmpeg.rs` (`plan`, `venc`, `aenc`, `out_ext`) | [internals-ffmpeg.md](internals-ffmpeg.md) |
| Size target, hardware encoders, progress | `ffmpeg::budget`, `detect_hw`, `progress_line` | [internals-ffmpeg.md](internals-ffmpeg.md) |
| Job flow, retries, cancel, cleanup | `src/queue.rs` (`run`, `encode`, `run_ffmpeg`, `Ctl`) | [internals-queue.md](internals-queue.md) |
| Output names | `src/naming.rs` | [internals-queue.md](internals-queue.md) |
| Queue in the window | `App::add_paths`, `App::start`, `App::pump` | [internals-queue.md](internals-queue.md) |
| Pictures, ICO, photo GIF frames | `src/image.rs` | [internals-images.md](internals-images.md) |
| FFmpeg download, pin, ZIP | `src/tools.rs` | [internals-tools.md](internals-tools.md) |
| Presets list and options | `src/opts.rs`, `src/ui/choices.rs` | [data.md](data.md) |
| Window, tiles, queue rows, settings page | `src/ui/paint.rs`, `src/ui/settings_view.rs`, `App::act` | [ui.md](ui.md) |
| Explorer menu | `src/shell.rs` | [data.md](data.md) |
| Start-up, threads | `src/main.rs`, `App::new` | [architecture.md](architecture.md) |
| Command line, socket, env | `src/test_hook.rs` | [interfaces.md](interfaces.md) |

## Other files

- [features.md](features.md): every feature with code, defaults, limits.
- [recipes.md](recipes.md): add a preset, a chip, a setting, a picture format; move FFmpeg.
- [tests.md](tests.md): unit and e2e tests, how to run them.
- [traps.md](traps.md): invariants and their reasons.

## Worst traps

1. Outputs are reserved by creating the file first; never let FFmpeg pick or overwrite a name.
2. Change the FFmpeg pin in Convert, Cut, Music and Web together.
3. Size targets (Discord) stay in software; a hardware failure elsewhere reruns in software.
4. Specs are frozen at "Convert"; Retry reuses them.
5. `%` in frame-folder paths must be doubled for FFmpeg patterns (`numbered`).
