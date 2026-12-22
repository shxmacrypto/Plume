# media: card
Read this first for any change to Plume Media, the photo viewer, library and video player.

Plume Media (`apps/media`, package and program `plume-media`, `plume-media.exe`): instant photo viewer (WIC), library of photos and videos by month with pinned folders, video player (Media Foundation Media Engine) with subtitles, audio tracks and resume. Window mark `PlumeMediaWindow` (single instance). Data in `%LOCALAPPDATA%\Plume\Media`. Offline. Threads: UI thread owns the state; 3 decode workers, a 2..6 worker pool (thumbnails, info), scan threads, a seek-preview thread, rotation threads and Media Foundation callbacks all post back to it.

| To change | Open (item) | Read |
|---|---|---|
| Decoding, zoom quality, GIF, thumbnails, rotation in files, EXIF | `image.rs` `decode`, `gif_frames`, `rotate_file_with`; `exif_info.rs` | [internals-images.md](internals-images.md) |
| Video playback, frames, seek preview, audio tracks, subtitles, resume | `video.rs` `Player`, `Frames`; `srt.rs`; `ui/mod.rs` `open_video` | [internals-video.md](internals-video.md) |
| Library scan, dates, list file, favorites store, pins, grid | `library.rs` `scan`, `Store`; `ui/pins.rs`; `ui/mod.rs` `layout` | [internals-library.md](internals-library.md) |
| Search | `ui/search.rs` `words_of`, `found`, `App::filter_list` | [internals-library.md](internals-library.md) |
| Selection, copy, Recycle Bin, keyboard in the grid | `ui/select.rs`, `files.rs` | [ui.md](ui.md) |
| Settings, files written, "Open with" registry | `settings.rs`, `openwith.rs` | [data.md](data.md) |
| A button, menu, page, shortcut | `ui/viewer.rs`, `ui/library_view.rs`, `ui/settings_view.rs`, `ui/mod.rs` `act`/`key` | [ui.md](ui.md) |
| Start-up, threads, shutdown | `main.rs`, `ui::App` | [architecture.md](architecture.md) |
| Command line, drops, env vars, test socket | `main.rs`, `ui/pins.rs` `accept_drops`, `test_hook.rs` | [interfaces.md](interfaces.md) |

Other files: [features.md](features.md), [recipes.md](recipes.md), [tests.md](tests.md), [traps.md](traps.md).

Worst traps:
1. Never replace a user's picture without the temp file, the check and the rename of `rotate_file_with`; a possible loss must be asked about.
2. A rotated file keeps its date, so its thumbnail key does not change: drop the cached thumbnail by hand.
3. Check that a worker's result still belongs to what is shown (`vgen`, path, scan `Progress`) before using it.
4. `store.json` that could not be read must not be written over (`Store::held`).
5. Tests: no sound (`sound_allowed`), moved data folder and registry root, never the real Pictures/Videos.
