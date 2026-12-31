# cut: interfaces
Read this when you need Plume Cut's command line, file associations, environment variables, network use, cargo features or test socket.

Paths start at `apps/cut/src/`.

## Command line (`main.rs`)

```
plume-cut.exe                              start screen
plume-cut.exe project.plumecut             opens the project
plume-cut.exe --add <files…>               a new project holding these files on the timeline (Plume Media's "Open in Plume Cut")
plume-cut.exe <files…>                     the same as --add
plume-cut.exe --register-defaults | --register-links | --unregister-defaults   default-app registration (plume_defaults::CUT), exit 0/1
plume-cut.exe --install-tools [--check] [--hub]                                FFmpeg without a window (tools::command)
```

Order in `main`: `plume_defaults::switch` (first argument only), then `tools::command` (any argument `--install-tools`), then the window. The other arguments are re-quoted into one line and given to `App::open_args`, which splits it (`split_args`, quotes group words), ignores anything starting with `--` except `--add`, opens the first `.plumecut` if any, else makes a new project and imports the files (appended to the timeline). Single instance: window mark `"PlumeCutWindow"` (`MARK`); a second start (unless `PLUME_CUT_TEST_PORT` is set) sends its quoted arguments with `launch::start` and exits; the window gets `Event::Opened` → brought to front, `App::open_args` (the open project is saved first, or asked about). One window, so two never write the same project.

## File associations

`plume_defaults::CUT`: app "Plume Cut", key `Cut`, exe `plume-cut.exe`, ProgID `PlumeCut.Project` ("Plume Cut project") for `.plumecut`.

## Drag and drop

`DragAcceptFiles`; the window hook reads `WM_DROPFILES` and calls `App::dropped(files, point in DIP)`. Start screen: like the command line. Editor: imported; dropped on the timeline area they are also appended to their home tracks. A `.srt` among them comes in as captions.

## Network

Only the FFmpeg archive, once, from `tools::FFMPEG_URL` (see [internals-ffmpeg.md](internals-ffmpeg.md)), when the user clicks Install, or imports/exports without FFmpeg, or Plume Suite runs `--install-tools`.

## Processes started

`ffmpeg.exe` and `ffprobe.exe` from the tools folder, hidden, below-normal priority (`ffmpeg::SPAWN_FLAGS`). "Show in folder" uses `plume_ui::folder::show`.

## Environment variables

| Variable | Effect |
|---|---|
| `PLUME_CUT_DIR` | settings folder |
| `PLUME_CUT_PROJECTS` | projects folder |
| `PLUME_CUT_OUT` | export folder when no valid `out_dir` |
| `PLUME_CUT_NOACTIVATE` | window shown without activation |
| `PLUME_CUT_MUTE` | preview plays without sound |
| `PLUME_CUT_TEST_PORT` | test socket port (`test-hook` builds) |
| `PLUME_CUT_TEST_SLOW` | a `test-hook` build reads a project that lies in a folder named "slow disk" after that many ms |
| `PLUME_CUT_TEST_NO_MIC` | a `test-hook` build answers as if there were no microphone (it never opens the real one: it writes a made-up voice) |
| `PLUME_TEST_SAVE`, `PLUME_TEST_FILES`, `PLUME_TEST_FOLDER` | answers of the file dialogs in a `test-hook` build |
| `PLUME_TOOLS_DIR` | FFmpeg folder (also enables FFmpeg-running unit tests) |
| `PLUME_TEST_FFMPEG_URL`, `PLUME_TEST_FFMPEG_SHA256` | other FFmpeg archive (`test-hook` builds, both needed) |
| `WINDIR`, `USERPROFILE`, `LOCALAPPDATA`, `TEMP` | fonts, documents/videos, data, run folders |

## Cargo

Package and binary `plume-cut`. Feature `test-hook` = `plume-ui/test-hook`. Dependencies: `plume-defaults`, `plume-ui`, `plume-update` (SHA-256 and tool helpers), `serde`, `serde_json`, `miniz_oxide`, `windows`. Logo `assets/brand/plume-cut-256.png` (`LOGO`, scaled to 64 px by `crate::logo`).

## Test socket (`test_hook.rs`)

`127.0.0.1:<PLUME_CUT_TEST_PORT>`, one JSON object per line, one answer per line, run on the UI thread.

| `cmd` | Fields |
|---|---|
| `state` | screen, project as saved, selection, playhead, export state… |
| `ui_lang`, `hits`, `repaint` | |
| `shot` | `file`: a picture of the window (.bmp), taken where it is drawn: works on a hidden desktop |
| `click` | `id` (as `hits` names it) |
| `drag` | `id`, `fx`, `fy` (where on it, 0.5), `dx`, `dy`, `steps` (6), mods, `esc` (Esc before the button is released), `hold` (it is not released) |
| `mouse` | `what`: `move`, `up` or `lost` (let go where the window hears nothing), `x`, `y`: what follows a drag held |
| `wheel` | `id`, `dx`, `dy` |
| `rclick` | `id`: a right click |
| `type` | `text`, `vk` (13 Enter, 27 Esc): types in the open field and ends it |
| `new`, `open` (`path`), `home` | |
| `args` | `line`: a command line, as a second start sends it |
| `import` | `paths`, `append` |
| `srt` | `path`: its captions |
| `close` | asks to close as the cross does: `{"asks": true}` when it stays open |
| `add` | `media`, `track`, `at` |
| `music` | `media` |
| `text` | `at`, `text`, other `TextStyle` fields |
| `select` (`ids`), `seek` (`frame`), `split`, `delete` (`ripple`) | |
| `trim` | `id`, `start` or `end` |
| `move` | `ids`, `delta`, `shift` |
| `set` | `id`, `clip` (JSON merged into the clip) |
| `project` | `set` (JSON merged into the project) |
| `transition` | `id`, `kind`, `len` |
| `undo`, `redo`, `save`, `play`, `stop`, `cancel_export` | |
| `key` | `vk`, `ctrl`, `shift`, `repeat` (the key is held down) |
| `export` | `res`, `aspect`, `codec`, `hw` |
| `dialog` | `name`: export / help / settings / null |
| `tab` (`bin`), `prop_tab` (`i`), `setting` (`key`, `value`), `zoom` (`fit`) | |

