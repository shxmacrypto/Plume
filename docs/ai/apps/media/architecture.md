# media: architecture
Read this when you change Plume Media's start-up, threads, the window's state, how background work reports back, or shutdown.

Paths start at `apps/media/src/`.

## Modules

| Module | Role |
|---|---|
| `main.rs` | arguments, single instance, early decode, window |
| `image.rs` | WIC decode, GIF, thumbnails, rotation in files |
| `video.rs` | Media Engine player, Source Reader frames, audio tracks |
| `srt.rs` | subtitle files |
| `exif_info.rs` | EXIF (kamadak-exif) |
| `library.rs` | scan, `library.tsv`, `Store` |
| `settings.rs` | `settings.json`, pins, default folders, `sound_allowed` |
| `openwith.rs` | "Open with" registry entries |
| `ui/mod.rs` | `App` state, actions, keys, mouse, pool |
| `ui/library_view.rs`, `ui/viewer.rs`, `ui/settings_view.rs`, `ui/pins.rs`, `ui/scrub.rs`, `ui/draw.rs` | painting of each part, pins logic, date rail, bitmaps and icons |
| `i18n.rs` (+ generated `i18n_more.rs`) | texts, `month_year` |

## Start-up (`main`)

1. `plume_defaults::switch(&MEDIA)`; `--register-open-with` / `--unregister-open-with`.
2. `file` = first existing file argument. Single instance via `launch::start` (skipped in tests).
3. DPI per-monitor v2, `OleInitialize`, `CoInitializeEx(APARTMENTTHREADED)`.
4. A photo starts decoding on a thread (`image::read(path, early_size())`, COM multithreaded) while the window is made.
5. `Settings::load`, `i18n::set`, `Gfx::new`, window "Plume Media" 1240 × 800, min 720 × 480, background near-black when a file is given (`0x08090a`), else by theme.
6. `App::new`: loads `library.tsv` and `store.json`, checks "Open with", builds the list.
7. `win.mark(MARK)`, `ui::pins::accept_drops`, then either `open_file(file, early)` or `rescan()`; timer `TICK` every 200 ms; test hook; `window::run`.

## Threads

| Work | Where | Back through |
|---|---|---|
| Early decode | thread in `main` | joined on a thread, `post` → `decoded_arrived` |
| Picture decode (screen / full) | `App::decodes`: 3 workers, newest first, requests passed by taken back (`App::decode`), deduplicated by (path, full) | `decoded_arrived` |
| Library scan, pin scan | one thread each, stoppable (`Progress::stop`) | result joined with what was done meanwhile (`App::merged`), then replaces `lib` / `extra` if still current |
| Thumbnails, info, cache size, audio track list | `App::pool` (`ui/pool.rs` `Pool`, 2..6 workers, COM MTA, newest first) | `post` |
| Rotation in file | thread per request, serialized by a static mutex | `App::rotated` |
| Seek bar preview | one long-lived thread (`preview_thread`), newest request only | `post` |
| Media Engine events | Media Foundation threads | `post` with `vgen` |
| Test socket | thread | `Sender` |

`ui::post(sender, f)` runs `f(app, cx)` on the UI thread. Results are checked against the current state (same path open, same `vgen`, same scan `Progress`) before use.

## State (`ui::App`)

`set`, `store`, `lib` (library items), `page`, `list`/`list_dates`, `extra` (pin items), `pin_cache`, `rows` (laid-out grid), `scroll`/`scroll_to`, `folders`, `scanning`, thumbnails (`thumbs` states, `thumb_px`, `durs`, `bitmaps`, `wanted`), `open: Option<Open>` (`seq`, `pos`, `photo: Option<Photo>`, `video: Option<Video>`), `decoded` cache, `info`, `menu`, `ask` (rotation question), `toast`, `full` (saved style and placement for full screen), `slideshow`, `last_move`, `video_gen`.

## Painting

`paint_all` (`ui/library_view.rs`): when a file is open the viewer is painted with a dark palette whatever the theme; otherwise sidebar + page (settings, folders, or grid) + caption buttons. Then drag ghost, menu, rotation question, toast, rename field. Bitmaps cache trimmed after each frame. `Handler::paint` sets `cx.animate` while scrolling is easing, a GIF has frames, or a video plays / loads (not at its end, nor when it cannot play).

Timer `TICK` (200 ms): hides the toast after 4.5 s, advances the slideshow (not before the end of a film), repaints while a scan runs or a photo loads, when a film in pause has a new frame, and when the bars or the controls must come or go (`App::timed`: what the last image showed); a photo at rest is not drawn again. It stops itself when nothing needs it. While a film or a GIF plays an image always waits and Windows hands out no timer: the window hook (`ui/pins.rs` `accept_drops`) lets one pass before each image.

A photo is placed by the image that shows it: `App::follow_stage` compares the stage and the scale with those of the last image (`App::staged`) and fits the photo again, or keeps the edges of one zoomed by hand on the stage. Nothing else is needed when the window changes size.

## Shutdown (`Event::Close`)

`leave_current` (saves the video's resume point, pauses it), stops a running scan, `Settings::save`. The Media Engine is shut down when `Player` drops.
