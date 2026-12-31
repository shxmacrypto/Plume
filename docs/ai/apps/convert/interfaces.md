# apps/convert: command line, network, environment, test socket

Read this when you drive Plume Convert from outside or need what it contacts, its environment variables and its test commands.

## Program

`plume-convert.exe`, crate `plume-convert` (`apps/convert`), window mark `PlumeConvertWindow`, start mutex `PlumeConvertStarting`. Windows subsystem in release. Icon/version from `build.rs`.

## Command line

| Form | Effect |
|---|---|
| `plume-convert.exe [files or folders…]` | window with them in the queue (Ready, not started); or handed to the open window |
| `--install-tools [--check] [--hub]` | anywhere in the arguments: FFmpeg check/fetch without a window, exit code (see [internals-tools.md](internals-tools.md)) |

Explorer's verb runs `"<exe>" "%1"` once per selected file; the mutex + window search (30 × 100 ms) gathers them into one window.

## Network

Only the FFmpeg archive: `https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip` through WinINet (system proxy, no cookies, 30 s timeouts), when FFmpeg is missing. Files are never uploaded.

## Child processes

`ffprobe.exe` and `ffmpeg.exe` from the tools folder, hidden, below-normal priority, stdin null, stdout (progress) and stderr piped. Exact arguments: [internals-ffmpeg.md](internals-ffmpeg.md).

## Environment variables

| Variable | Effect |
|---|---|
| `PLUME_CONVERT_DIR` | settings folder |
| `PLUME_TOOLS_DIR` | FFmpeg folder; also turns on the e2e tests |
| `PLUME_CONVERT_TEST_PORT` | (test-hook) JSON socket port on 127.0.0.1; disables the single-instance hand-off |
| `PLUME_CONVERT_NOACTIVATE` | window opens without focus |
| `PLUME_CONVERT_REG_ROOT` | registry root for the Explorer verb (required in a test build, optional in release) |
| `PLUME_TEST_FFMPEG_URL`, `PLUME_TEST_FFMPEG_SHA256` | (test-hook) download source instead of the pin |
| `PLUME_TEST_FILES`, `PLUME_TEST_FOLDER`, `PLUME_SUITE_LANG`, `PLUME_SUITE_THEME` | read by plume-ui (dialog answers, language, theme) |

## Cargo feature

`test-hook` (`= ["plume-ui/test-hook"]`): compiles `src/test_hook.rs`, allows the test download source, makes the Explorer verb require `PLUME_CONVERT_REG_ROOT`.

## Test socket (`src/test_hook.rs`)

One JSON line in, one out, on `127.0.0.1:<PLUME_CONVERT_TEST_PORT>`; runs on the UI thread; 30 s timeout.

| `cmd` | Fields | Effect |
|---|---|---|
| `state` | – | view, preset key, opts, settings, tools, hw, menu_on, running id, trim_text, edit_for, toast, dark, ask (the close question), awake, preview (film, nothing, long, at: left and width of the line, line and sides: the colour in the middle of each picture as blue green red, of: the times shown in ms, reading, held), items (id, src, sub, state, error, frac, note, out, out_size, preset), log, hwnd |
| `ui_lang` | – | language in use |
| `hits` | – | clickable `{id, rect}` (`Debug` of `Hit`, e.g. `Preset(Gif)`) |
| `click` | `id` | click at the hit's centre |
| `keydown` | `vk` | key event to the window |
| `add` | `paths` | `App::add_paths` |
| `preset` | `name` (`phone`, `discord`, `smaller`, `audio`, `gif`, `images`, `frames`, `trim`, `mute`, `rotate`, `custom`) | chooses it |
| `opt` | `key`, `value` | sets one `Opts` field through serde (also refreshes the trim texts) |
| `set` | `key`, `value` | sets one `Settings` field, then `settings_changed` |
| `start` | – | "Convert" |
| `cancel` | `id` (none = all) | cancel |
| `retry`, `remove` | `id` | – |
| `clear` | – | clear finished |
| `close` | – | asks to close as the cross does: `{"asks": true}` when it stays open |
| `go` | `view` (`settings`/`main`) | switch view |
| `type` | `text` | text into the edit box (`EditChanged`) |
| `scroll` | `y` (queue) or `left` | scroll |
| `mouse` | `do` (`down`, `move`, `up`), `x`, `y` | the mouse, in the window's own units |
| `shot` | `file` | a .bmp of the window, taken where it is drawn (`test_hook::shoot`): also on a desktop that no screen shows |
| `repaint` | – | – |
