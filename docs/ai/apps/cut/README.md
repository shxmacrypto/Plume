# cut: card
Read this first for any change to Plume Cut, the video editor.

Plume Cut (`apps/cut`, package and program `plume-cut`, `plume-cut.exe`): import videos, pictures and sounds, arrange them on a frame-accurate timeline (main, overlay, text, sound, music tracks), trims, splits, speed, transitions, texts, colour, music ducking; preview and export through FFmpeg (downloaded once, pinned by SHA-256). Projects `.plumecut` (JSON, saved by themselves). No single-instance mark. Threads: UI thread owns the project; two frame grabbers, probe/asset/export/download threads and the player's frame and sound threads report back through `Sender`.

| To change | Open (item) | Read |
|---|---|---|
| The silences of a clip | `quiet.rs` `silences`, `model.rs` `Project::cut_out` | [features.md](features.md) |
| Clips, tracks, transitions, trim/split/move, undo | `model.rs` `Project`, `History` | [internals-model.md](internals-model.md) |
| What FFmpeg renders (filters, texts, sounds, ducking, encoders) | `render.rs` `plan`, `venc`; `export.rs` `run` | [internals-render.md](internals-render.md) |
| Paused/scrub preview, playback, sound, thumbnails | `preview.rs` `Grabber`, `Cache`, `Player`; `ui/panels.rs` `compose` | [internals-preview.md](internals-preview.md) |
| FFmpeg download, probe, run, cancel | `tools.rs` `install_steps`, `ffmpeg.rs` `probe`, `run`, `Ctl` | [internals-ffmpeg.md](internals-ffmpeg.md) |
| Project file, settings, export names, Today line | `project.rs`, `settings.rs`, `export.rs` `reserve`, `today.rs` | [data.md](data.md) |
| A panel, dialog, slider, shortcut, timeline gesture | `ui/props.rs`, `ui/panels.rs`, `ui/timeline.rs` `press`/`act`, `ui/mod.rs` `key` | [ui.md](ui.md) |
| Start-up, threads, autosave | `main.rs`, `ui::App` | [architecture.md](architecture.md) |
| Command line, env vars, test socket | `main.rs`, `test_hook.rs` | [interfaces.md](interfaces.md) |

Other files: [features.md](features.md) (every feature with ranges and defaults), [recipes.md](recipes.md) (add a property, animation, transition, track kind, export choice), [tests.md](tests.md), [traps.md](traps.md).

Worst traps:
1. Change the project only through `App::edit` / `commit`: otherwise no undo step and no autosave.
2. The paused preview (`compose`) and FFmpeg's graph (`render::plan`) are two implementations of one picture: change both.
3. Never put user text or paths in the filter graph string: texts are pictures in the run folder, paths are arguments.
4. Ids must keep growing (caches are keyed by media id); `History` preserves `next_id`.
5. The FFmpeg URL and SHA-256 are pinned identically in Convert, Cut, Music and Web.
