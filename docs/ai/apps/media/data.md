# media: data
Read this when you touch a file or registry key Plume Media reads or writes: settings, library list, store, thumbnails, "Open with" keys, rotated pictures.

Paths start at `apps/media/src/`.

## Data folder

`settings::data_dir()` = `PLUME_MEDIA_DIR`, else `%LOCALAPPDATA%\Plume\Media` (temp dir if `LOCALAPPDATA` is missing).

| File | Format | Writer | Details |
|---|---|---|---|
| `settings.json` | pretty JSON | `Settings::save` via `settings.tmp` | below; damaged → `settings.json.bad[N]` |
| `library.tsv` | text, one item per line | `library::save_index` via `library.tmp` | see [internals-library.md](internals-library.md) |
| `store.json` | JSON | `Store::save` via `store.tmp` | favorites, resume points, view-only rotations; damaged → `store.json.bad[N]` |
| `thumbs2\<key>.jpg` | JPEG ≤ 360 px | `image::thumbnail` | key = 16 hex digits of FNV-1a("lowercase path\|mtime\|size") |
| `thumbs2\<key>.len` | text seconds ("12.34") | `image::thumbnail` | videos only |

The thumbnail cache is never pruned by itself: Settings → Thumbnails shows its size and "Clear" deletes every file in `thumbs2`. The folder `thumbs` of versions 1 is deleted at start.

## settings.json (`settings::Settings`, `#[serde(default)]`)

| Key | Type | Default | Notes |
|---|---|---|---|
| `theme` | string | `"system"` | `"system"`, `"dark"`, `"light"` (the viewer is always dark) |
| `lang` | string | `"system"` | "System" or a code of `plume_ui::lang::ALL` |
| `folders` | array of paths | Pictures and Videos (`default_folders`) | library folders, with subfolders; `PLUME_MEDIA_LIBRARY` overrides at load |
| `zoom` | string | `"fit"` | opening zoom: `"fit"` (never enlarged), `"fill"` (enlarged to the window), `"actual"` (100 %) |
| `slideshow` | u32 | 5 | seconds per photo; must be one of `settings::SPEEDS` = 3, 5, 8, 12, 20 (else 5) |
| `tiles` | u8 | 1 | 0 small, 1 medium, 2 large (clamped to 2) |
| `volume` | f32 | 0.8 | 0..1 (clamped) |
| `muted` | bool | false | |
| `info_open` | bool | false | info panel shown in the viewer |
| `strip` | bool | true | strip of thumbnails under a photo |
| `subtitles` | bool | true | subtitles found next to a video are shown |
| `pins` | array of `Pin` | `[]` | `path`, `name`, `sort` ("taken"), `show` ("all"), `subfolders` (true) |

Load (`Settings::load`): no file → the defaults; held by another program → tried again 10 × 100 ms, then the defaults for this session and nothing saved (`Settings::hold`, not in the file); damaged → moved aside (`library::keep_aside`), then the defaults. Saved through `write_whole` (on the disk before the rename).

Saved when changed in Settings, on pin changes, info toggle, mute, end of a volume drag, subtitle choice, and at `Event::Close`.

## Files of the user that Plume Media writes

Only when a picture is rotated (R, L, the rotate buttons), see [internals-images.md](internals-images.md):
- JPEG: the EXIF orientation is changed (pixels untouched), via a new temporary file beside it, "~<file name>.<pid>-<n>.plume-tmp", made with `create_new` (a file already there is never written over), which must decode before it replaces the file.
- PNG, BMP, TIFF: rewritten turned with everything kept, checked pixel by pixel before it replaces the file; if something would be lost, the user is asked first.
- The modification date is put back after writing.
Nothing else of the user's files is changed; no file is deleted (only the app's thumbnails).

## Registry ("Open with", `openwith.rs`)

Root `openwith::root()` = `HKCU\Software\Classes`, or `HKCU\<PLUME_MEDIA_REG_ROOT>` for tests. `register(exe)` writes:
- `PlumeMedia.Photo` / `PlumeMedia.Video`: default value and `FriendlyTypeName` "Photo (Plume Media)" / "Video (Plume Media)", `DefaultIcon` = `"<exe>",0`, `shell\open` `FriendlyAppName` = "Plume Media", `shell\open\command` = `"<exe>" "%1"`.
- For every photo and video extension: `.<ext>\OpenWithProgids` value `PlumeMedia.Photo`/`PlumeMedia.Video` (empty string), and `Applications\plume-media.exe\SupportedTypes` value `.<ext>`.
- `Applications\plume-media.exe`: `FriendlyAppName`, `shell\open\command`.
- Then `SHChangeNotify(SHCNE_ASSOCCHANGED)` (only for the real root).
`unregister()` deletes both ProgID trees, the `OpenWithProgids` values and `Applications\plume-media.exe`. `is_registered()` = the photo ProgID's command key exists. The user's default app is not changed.

Default-app registration (`--register-defaults`) is separate: `plume_defaults::MEDIA` (see the plume-defaults docs).

## In memory only

Decoded pictures (5, 400 MiB), thumbnail pixels and Direct2D bitmaps, the open video, the menu, the scan progress.
