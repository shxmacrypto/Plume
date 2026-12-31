# cut: data
Read this when you touch a file Plume Cut reads or writes: settings, `.plumecut` projects, exports, temporary run folders, the Today line.

Paths start at `apps/cut/src/`.

## Folders

| What | Path | Override |
|---|---|---|
| Settings, Today line | `%LOCALAPPDATA%\Plume\Cut` (`settings::data_dir`) | `PLUME_CUT_DIR` |
| Projects | `Documents\Plume Cut` (`project::projects_dir`), where Windows has Documents (`settings::known_folder`) | `PLUME_CUT_PROJECTS` |
| Exports | `Settings::out_dir` if it is a folder, else `Videos\Plume Cut`, where Windows has Videos (`Settings::out_dir()`) | `PLUME_CUT_OUT` (only when no valid `out_dir`) |
| FFmpeg | `%LOCALAPPDATA%\Plume\tools` (`tools::tools_dir`) | `PLUME_TOOLS_DIR` |
| FFmpeg run folders | `%TEMP%\plume-cut\<tag>-<pid>-<seq>` (`export::prepare`; tags `export`, `play`, `sound`) | |
| Pictures FFmpeg cannot read as they are (`source.rs`) | `Stills` in the data folder: PNGs made by Windows, at most 1 GB, the oldest go first | |
| Recordings | beside the project: `<project> - voice <n>.wav` (48 kHz, mono, 16 bits), never deleted by the app | |

## settings.json (`settings::Settings`, `#[serde(default)]`)

Written pretty through `settings.tmp`, flushed, then renamed (`Settings::save`). Unreadable file → defaults.

| Key | Type | Default | Effect |
|---|---|---|---|
| `theme` | string | `"system"` | `"system"`, `"dark"`, `"light"` |
| `lang` | string | `"system"` | "Like Windows" or a code of `plume_ui::lang::ALL` |
| `hw` | bool | true | use the graphics card's encoder when found |
| `out_dir` | path or null | null | export folder |
| `recent` | array of paths | `[]` | newest first, 12 max, case-insensitive dedup (`Settings::opened`, which also saves) |
| `snap` | bool | true | timeline snapping (N, magnet button) |
| `export_res` | u32 | 1080 | shorter side: 720, 1080, 2160 |
| `export_aspect` | string | `"project"` | `"project"`, `"16:9"`, `"9:16"`, `"1:1"` (`export::ASPECTS`) |
| `export_codec` | string | `"h264"` | `"h264"` or `"hevc"` (`Codec::from_key`; anything else = H.264) |
| `learned` | map | `{}` | encoder ("h264", "hevc card"…) → `{bits, speed}` (`export::Learned`), updated after each export |

Saved at once by the settings dialog, export dialog choices, snap toggle and at `Event::Close`.

## Project file `.plumecut` (`project.rs`)

Pretty JSON of `model::Project` (see [internals-model.md](internals-model.md) for every field and default). Enums are lowercase (`"video"`, `"overlay"`, `"crossfade"`, `"fade"`…). `#[serde(default)]` on `Project`, `Media`, `Track`, `Clip`, `TextStyle`: missing fields take their defaults, so old or partial files open (test `old_or_partial_files_open`).

```json
{"version":1,"name":"Trip","fps":30,"aspect":[16,9],
 "media":[{"id":6,"rel":"clips\\a.mp4","abs":"D:\\Trip\\clips\\a.mp4","kind":"video","duration":12.5,"width":1920,"height":1080,"fps":30.0,"has_audio":true}],
 "tracks":[{"id":1,"kind":"text","muted":false,"hidden":false,"clips":[]}, ...],
 "next_id":7,"duck":false}
```

Media paths (`project::to_json`): `abs` = absolute path (a missing file keeps the one it had); `rel` = path relative to the project's folder (`project::relative`, case-insensitive; empty across drives). Reading (`project::from_json`): `rel` joined to the folder and tidied (`tidy` removes `.` and `a\..`), used if it is a file, else `abs`; a path that is not on a drive letter and not on the very share/device prefix of the project is never probed (`trusted`) and is marked `missing`. Reason (comment): probing `\\server\share\…` would make Windows connect to that server and offer the user's sign-in. `fps` 0 → 30, an aspect with 0 → 16:9, `next_id` raised above every id. `version` is not checked.

Writing (`project::save`): create the folder, write a new temporary file beside it, "~<file name>.<pid>-<n>.plume-tmp", made with `create_new` (a file already there is never written over), flush it to the disk (`sync_all`), rename it over the file; on failure the temp file is removed and the project file stays as it was.

When:
- New project (`App::new_project`): `project::new_file` takes the first free "Project N.plumecut" (localised "Project") by creating it (`create_new`), then saves the empty project into it.
- Autosave: every edit sets `App::dirty` to now; the 250 ms timer saves when the last change is older than 1.5 s (`App::save_now` → `ui::autosave`; during a drag, the project of before the press). Also saved before opening another project, going home, exporting, on Ctrl+S and on close.
- A save that fails keeps `dirty` (tried again 1.5 s later); "Could not save: …" is said once (`save_failed`), "Saved" when it works again; Ctrl+S always says one or the other.
- Leaving the project (close, home, new, open, files from another program) while it cannot be saved asks first (`App::may_leave` → `Dialog::Unsaved`): Save project as… (another place, which becomes the project file), Don't save, Cancel. The window's close is held by the hook on `WM_CLOSE` (`App::ask_close`).

## Exports

A frame saved as a picture goes to the same folder ("Name.png", "Name (2).png"…). `export::reserve` creates "Name.mp4", else "Name (2).mp4"… up to 9999 (never overwrites). FFmpeg then writes it with `-y`. On cancel, error, or window close during the export, the file is deleted. MP4 with H.264 (high profile) or H.265 (`hvc1` tag), AAC 192 kb/s 48 kHz, `+faststart`.

## Temporary files

Each FFmpeg run (export, play, sound) has its own folder with `graph.txt` and `t<k>.png` (the texts, drawn by `title.rs`); an export in parts also keeps its parts (`part<n>.mp4`, `sound.pcm`…) in one. Removed after the run (`export::run`, `Player::stop`). A crash leaves them in `%TEMP%\plume-cut`.

## Today line (`today.rs`)

`today::publish(running, last)` writes `today.json` (`plume_ui::today::FILE`) in the data folder for Plume Suite's Today page: `cut.exporting` (project name, progress; progress-only changes written at most every 15 s by the kit) and `cut.exported` (file name or project name, ok, argument = the project file so a click runs `plume-cut.exe <project>`). Written at export start, on progress, and at the end.

## In memory only

Undo history (200 steps), frame cache (~50 MB), thumbnails, filmstrips, waveforms, hardware detection result.
