# media: interfaces
Read this when you need Plume Media's command line, single-instance message, file associations, drag and drop, environment variables, cargo features or test socket.

Paths start at `apps/media/src/`.

## Command line (`main.rs`)

```
plume-media.exe [file]                    the window; a photo or video opens (its folder is the ← → sequence)
plume-media.exe --register-defaults | --register-links | --unregister-defaults   default app (plume_defaults::MEDIA), exit 0/1
plume-media.exe --register-open-with      "Open with" entries (openwith::register), exit 0/1
plume-media.exe --unregister-open-with    removes them, exit 0
```

`plume_defaults::switch` and the open-with switches look at the first argument only. `file` = the first argument that is an existing file.

## Single instance

Window mark `"PlumeMediaWindow"` (`MARK`). A second start (unless `PLUME_MEDIA_TEST_PORT` is set) sends every argument quoted and space-joined with `launch::start` and exits. The running window gets `Event::Opened(text)` → `App::open_args`: splits it (`ui::split_args`), opens the first existing file with `open_file`, and comes to the front unless `PLUME_MEDIA_NOACTIVATE`.

## File associations

- `plume_defaults::MEDIA`: ProgIDs `PlumeMedia.Photo` (jpg jpeg jpe jfif png gif bmp dib tif tiff webp heic heif avif ico jxr wdp cr2 cr3 nef nrw arw dng orf rw2 raf pef srw) and `PlumeMedia.Video` (mp4 m4v mov mkv avi wmv webm mpg mpeg ts m2ts mts 3gp 3g2 asf); primary jpg jpeg png gif webp mp4 mov mkv; codec-dependent webp heic heif avif and the RAW types.
- "Open with" only (`openwith.rs`): see [data.md](data.md).

## Drag and drop (`ui/pins.rs` `accept_drops`)

`DragAcceptFiles` + window hook on `WM_DROPFILES`; at most 64 paths; the point converted with `GetDpiForWindow` and `plume_ui::window::zoom()`. `App::dropped`: folders are pinned ("Folder pinned", "{n} folders pinned", "Already pinned"); otherwise the first photo or video opens.

## Processes started

- `plume-cut.exe <video>` ("Open in Plume Cut", only when `plume-cut.exe` is next to the program or `PLUME_MEDIA_CUT_EXE` names a file).
- `explorer.exe <folder>` (Show in File Explorer on a folder card or pin); files are shown with `plume_ui::folder::show`.

## Network

None.

## Environment variables

| Variable | Effect |
|---|---|
| `PLUME_MEDIA_DIR` | data folder; also makes a new library start with no folder |
| `PLUME_MEDIA_LIBRARY` | library folders, `;`-separated (overrides the setting at load) |
| `PLUME_MEDIA_REG_ROOT` | "Open with" keys under `HKCU\<value>`, no shell notification |
| `PLUME_MEDIA_MUTE` | videos silent |
| `PLUME_MEDIA_NOACTIVATE` | window shown without focus; never brought to front |
| `PLUME_MEDIA_TEST_PORT` | test socket port (`test-hook` builds); disables single instance |
| `PLUME_MEDIA_CUT_EXE` | where Plume Cut is (tests) |
| `PLUME_MEDIA_TEST_VIDEO` | a video for the `frames_and_tracks` unit test (README) |

## Cargo

Package and binary `plume-media`. Feature `test-hook` = `plume-ui/test-hook` (and a test build never makes a sound: `settings::sound_allowed`). Logo `assets/brand/plume-media-256.png` (`LOGO`).

## Test socket (`test_hook.rs`)

`127.0.0.1:<PLUME_MEDIA_TEST_PORT>`, one JSON per line each way, run on the UI thread.

| `cmd` | Fields |
|---|---|
| `state`, `hits`, `repaint`, `rescan`, `back` | |
| `click`, `rclick` | `id` (as `hits` names it), `clicks`, `ctrl`, `shift` |
| `move` | `x`, `y` |
| `drag` | `x`, `y`, `x2`, `y2` |
| `key` | `vk`, `ctrl`, `shift` |
| `wheel` | `x`, `y`, `dy`, `ctrl` |
| `open` | `path` |
| `go` | `page`: timeline, videos, folders, favorites, settings, `folder:<path>` |
| `set` | `key`, `value` (a setting) |
| `seek` | `t` |
| `scroll` | `y`, `glide` (true: the page has still to go there) |
| `pin`, `unpin` | `path` |
| `move_pin` | `from`, `to` |
| `pin_opt` | `key` (sort/show/subfolders), `value` |
| `rename_start` | `i`; then `type` (`text`) and `editkey` (`vk`) |
| `drop` | `paths`, `x`, `y` |
