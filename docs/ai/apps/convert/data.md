# apps/convert: settings, files and registry

Read this when you add or change a setting or an option of a preset, or need to know what Plume Convert writes on disk or in the registry.

## `settings.json` (`Settings`, `src/settings.rs`)

Path: `settings::data_dir()` = `PLUME_CONVERT_DIR`, else `%LOCALAPPDATA%\Plume\Convert` (temp folder if `LOCALAPPDATA` is missing), file `settings.json`. Written pretty to `settings.tmp` then renamed. A missing or unreadable file gives defaults; the structs are `#[serde(default)]` (test `old_or_partial_files_still_load`). Saved on nearly every click (preset, chip, toggle, folder), on "Convert" and on close.

| Key | Type | Default | Values, effect |
|---|---|---|---|
| `theme` | string | `"system"` | `system`, `dark`, `light` |
| `lang` | string | `"system"` | `system` or a code of `plume_ui::lang::ALL`; unknown = system |
| `out_dir` | path or null | null | results folder; null (or a folder that no longer exists) = next to the original |
| `keep_meta` | bool | `true` | videos and sounds keep title/date/GPS/chapters (`-map_metadata 0`), else stripped |
| `keep_date` | bool | `false` | the file made gets the dates (made, last written) of the original, or of the first photo of a slideshow; not a folder of frames |
| `hw` | bool | `true` | use NVENC/QSV/AMF when found |
| `context_menu` | bool | `false` | mirror of the Explorer menu; the real state is read from the registry (`shell::installed`) |
| `preset` | string | `"Phone"` | serde names of `Preset`: `Phone`, `Discord`, `Smaller`, `Audio`, `Gif`, `Images`, `Frames`, `Trim`, `Mute`, `Rotate`, `Custom` |
| `opts` | object | below | the preset options (`Opts`) |

### `opts` (`Opts`, `src/opts.rs`) and the chips offered (`src/ui/choices.rs`)

| Key | Default | Chips (window) |
|---|---|---|
| `discord_mb` | 20 | 10, 20, 50 MB (25, offered up to 2.3.0, is read as 20) |
| `audio_fmt` | `"mp3"` | mp3, m4a, wav, flac, ogg |
| `gif_fps` | 15 | 10, 15, 24 |
| `gif_width` | 480 | 320, 480, 640, 800 px (longer side) |
| `gif_secs` | 1.0 | 0.5, 1, 2, 3, 5 s per photo |
| `gif_together` | true | One animated GIF / One GIF each |
| `gif_loop` | true | In a loop / Once |
| `img_fmt` | `"webp"` | webp, jpeg, png, bmp, tiff, ico |
| `img_quality` | 85 | 60, 75, 85, 95, 100 |
| `img_max` | 0 | Same, 3840, 2560, 1920, 1280, 640 |
| `frames_every` | 1.0 | every frame (0), 10 a second (0.1), 1 a second, every 5 s, every 10 s |
| `frames_fmt` | `"png"` | png, jpeg |
| `trim_start` | 0.0 | typed field (seconds, `m:ss`, `h:mm:ss`, comma accepted) |
| `trim_end` | 0.0 | typed field; 0 = to the end |
| `trim_exact` | true | Exact / Fast, no re-encode |
| `rotate` | 90 | 90° right, 180°, 90° left (270) |
| `container` | `"mp4"` | mp4, mkv, webm, mov (choosing webm switches the codecs to vp9 and opus when needed, choosing mov leaves vp9, av1, opus and flac for h264 and aac) |
| `vcodec` | `"h264"` | h264, hevc, vp9, av1, copy |
| `acodec` | `"aac"` | aac, mp3, opus, flac, copy, none |
| `height` | 0 | Same, 2160 (4K), 1440, 1080, 720, 480, 360 (shorter side) |
| `fps` | 0 | Same, 60, 30, 24, 15 |
| `crf` | 23 | High 18, Good 23, Smaller 28, Smallest 32 |
| `vbitrate` | 0 | 0 = quality mode; bitrate mode chips 1000, 2500, 5000, 8000, 16000 kbps (switching to bitrate sets 5000) |
| `abitrate` | 160 | 96, 128, 160, 192, 256, 320 |
| `sample_rate` | 0 | Same, 44100, 48000 (nothing for Opus, always 48000) |

A value written in the file that is not among the chips is still used by the command lines; the chip row then highlights its first (or default) chip. `opts::parse_time` accepts `75`, `1:15`, `1:02:03.5`, `0:07,5`; parts after the first must be < 60; at most 3 parts. `opts::typed_time`: an empty field is 0, a text that is not a time is None (not kept).

## Output files

Next to the original or in `out_dir`: `"<stem> (converted).<ext>"`, `"<stem> (converted 2).<ext>"`…; frames: folder `"<stem> (frames)"`… (`src/naming.rs`). Never overwritten.

## Temporary files (`%TEMP%`)

- `plume-convert-<pid>-<n>-0.log`, `…-0.log.mbtree`: x264 two-pass logs, removed after the job (`clean_passlog`).
- `plume-convert-<pid>-<n>.frames\frame_0001.png…`: photo-GIF frames, removed after the job.
- `plume-convert-<pid>-<n>.png`: the palette of a GIF between its two passes, removed after the job.
- `plume-convert-<pid>-webp-<n>.png`, `…-ico-<n>.png`, `…-read-<n>.png`: picture intermediates, removed after use.

## Tools folder

`%LOCALAPPDATA%\Plume\tools` (`PLUME_TOOLS_DIR`): `ffmpeg.exe`, `ffprobe.exe`, `ffmpeg.pinned`, the shared lock, `*.part` during extraction. See [internals-tools.md](internals-tools.md).

## Today page

`plume_ui::today::publish(data_dir, lines)` writes this app's lines for Plume Suite's Today page into the data folder (format owned by plume-ui; see its documents).

## Registry (`src/shell.rs`)

Explorer menu "Convert with Plume", only when turned on in the settings, current user only:
- `HKCU\Software\Classes\*\shell\PlumeConvert`: `MUIVerb` = the translated label `"Convert with Plume"` (in the language at the time it was turned on), `Icon` = `"<exe>",0`;
- `…\PlumeConvert\command` (default value) = `"<exe>" "%1"` (`shell::command_line`).
Turned off with `RegDeleteTreeW`. In a test build the root comes only from `PLUME_CONVERT_REG_ROOT` (no variable: nothing is written, error `"no test key set"`); a release build uses that variable when set, else `Software\Classes`. The installer (`launcher`) deletes the key when the app is uninstalled. The exe path is the one at the time the menu was turned on.
