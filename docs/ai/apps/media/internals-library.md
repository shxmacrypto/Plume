# media: library scan, index, store, thumbnails grid, pinned folders
Read this when you change how Plume Media finds photos and videos, dates and sorts them, keeps the list, favorites, resume points, view-only rotations, or the pinned folders.

Files: `apps/media/src/library.rs`, `apps/media/src/settings.rs` (`Pin`), `apps/media/src/ui/pins.rs`, `ui/mod.rs` (`rescan`, `refresh_list`, `layout`, `request_thumb`), `ui/library_view.rs`, `ui/scrub.rs`.

## Items

`library::Item { path, video, taken, mtime, size, ratio, camera, place, read, away }`. `camera`, `place` (`exif_info::facts`) serve the search; `read` = they were read (false for an item of a list written by an older version: read again, once, by the next scan); `away` = its folder could not be read by the last scan. `ratio` = width / height as shown (photo: header and orientation, `image::ratio`; video: 0 until its first thumbnail; in `library.tsv` a sixth column, absent in files written before 2.0 and then read at the next scan). `taken` = EXIF date taken for photos (`exif_info::facts`), else the file's modification time converted to local wall-clock time (`library::local`, with that date's daylight saving time). `mtime` = UTC seconds, `size` bytes: together they tell a changed file. `Item::key` = thumbnail key.

Sorting (`library::sort`): newest `taken` first, then `natural_cmp` on the path (Explorer's order: digit runs compared as numbers, case-insensitive).

## Scan (`library::scan` / `scan_depth`)

- Stack walk of the folders, up to 32 levels (`scan`), skipping hidden or system folders and names starting with `.` or `$` and `node_modules` (`skip_dir`).
- Only `image::is_media` files; the same path (lowercase) once.
- A file whose `mtime` and `size` match the previous list keeps its old item (EXIF not read again).
- A folder that cannot be read (`out_of_reach`: any error but "not found", or not found on a drive or share that is not there) keeps the items the previous list had under it, marked `away`. A folder really deleted does not. A list cut short by an error counts as out of reach.
- `Progress { files, stop, deleted }`: a new scan stops the previous one; a stopped scan's result is dropped. `deleted` = the files sent to the Recycle Bin from the app while it ran.
- The result is joined with what was done meanwhile (`App::merged` → `library::merge`): the files of `deleted` stay out, and a file that has the same date and size as in the lists shown keeps their `ratio` (a photo turned, a video whose thumbnail came).
- Runs on its own thread (`App::rescan`): at start when no file was given, when closing the viewer if no scan ran yet, on "Rescan", F5 on the library, after adding or removing a library folder. Result shown, then saved on a thread (`App::save_list`).

Default library folders (`settings::default_folders`): `PLUME_MEDIA_LIBRARY` (`;`-separated) if set; none when `PLUME_MEDIA_DIR` is set (tests never read real folders); else the known folders Pictures and Videos.

## Index file `library.tsv`

One line per item: `path<TAB>v|p<TAB>taken<TAB>mtime<TAB>size<TAB>ratio<TAB>camera<TAB>place` (the last two absent = not read yet; older versions wrote five or six columns). Paths holding a tab or new line are not written. Written through `library.tmp` then renamed; each list to save takes a number (`save_number`), and one overtaken by a later one is not written. Loaded at start (`load_index`) so the window shows the last list at once; bad lines skipped.

## Store `store.json` (`library::Store`)

| Field | Content |
|---|---|
| `favorites` | set of lowercase paths |
| `resume` | lowercase path → seconds where the video stopped |
| `resume_order` | the same paths, the one stopped last at the end |
| `rotations` | lowercase path → quarter turns kept in Plume Media only |
| `heif_checked` | the turns that only corrected what versions 1 did to some HEIC were removed (once, `forget_corrections`) |

Rules:
- `set_resume(p, pos, dur)`: kept only if pos > 10 s, dur > 60 s and pos < dur − 15 s; otherwise forgotten. At most `RESUME_MAX` = 500 (points saved before the order existed go first, then the oldest).
- At load, points of videos missing from a fixed drive that is present are forgotten (`forget_gone`); other drives (USB, network) are left alone.
- Load: a file held by another program is retried 10 × 100 ms; still unreadable → the store is "held" and never written over until it can be read (then what it held is merged in: `take_missing`). A file that is not valid JSON is renamed `store.json.bad`, `.bad1`… (100 names); if that rename fails the store stays held.
- Save (`Store::save`): JSON through `store.tmp`, on the disk before it is renamed (`settings::write_whole`). Called after each favorite toggle, rotation kept in the app, resume point.

## Pages and lists (`App::refresh_list`)

`Page::Timeline` (all), `Videos`, `Favorites`, `Folder(path)` (items whose parent folder matches), `Folders` (cards of every folder holding items, natural order), `Pin(path)`, `Settings`. `App::list` holds indexes into `lib` (and, for a pin, into `extra` after `lib`), `list_dates` their dates.

Search: `App::query` filters the page's list last (`filter_list`). `App::words` holds the folded text of every item (`search::words_of`: path, camera, place, dates, month names; `search::fold`: lowercase, no accents), made at the first search and thrown away when the items change.

Grid layout (`App::layout`): rows grouped by month (`Row::Head`, 48 px), then `justify::rows` puts the pictures in rows about 118 / 164 / 232 px high (setting `tiles`) that fill the width exactly; the last row of a month is not stretched; proportions are bounded to 0.56..2.6. `Row::Tiles` has its height, `App::places` the x and width of each item. `App::cols` / `tile` only size the bitmap cache.

Date rail (`ui/scrub.rs`, `RAIL_W` 52): the whole timeline maps onto the rail's height; years labelled where their first month lands (22 px apart at least); hovering shows the month there; pressing or dragging scrolls there.

Thumbnails (`App::request_thumb`): a pool (`ui::Pool`, 2..6 threads, COM multithreaded) makes them; a job whose tile scrolled out of view (`App::wanted`) is dropped and asked again later. Bitmaps are kept by key (`draw::Bitmaps`) and trimmed each frame to max(columns × 30, 180), never one drawn in that frame; all dropped when the render target changes.

## Pinned folders (`ui/pins.rs`, `settings::Pin`)

`Pin { path, name ("" = folder's name), sort ("taken"/"modified"), show ("all"/"photos"/"videos"/"favorites"), subfolders (true) }`, kept in `settings.json` `pins`, in sidebar order.
- Add: "Pin a folder" (folder picker), drag a folder card onto the sidebar, a folder dropped from Explorer, the context menus of tiles ("Pin its folder to the sidebar") and folder cards, the pin button on a folder page (`Hit::PinHere`). A folder already pinned says "Already pinned".
- Reorder by dragging (`settings::move_pin`) or Move up/down; rename inline (Enter keeps, Esc cancels, empty or the folder's own name = no custom name); unpin.
- Page: scanned on open (`App::scan_pin`, depth 32 or 0 without subfolders), reusing items already known; the last result per (path, subfolders) is cached in `pin_cache`; `pin_order` filters and sorts by date taken or by local modification time.
- The sidebar shows as many pins as fit above the library entries; the rest scroll (42 px per notch).

## "Open in Plume Cut"

On a video tile's context menu when `plume-cut.exe` is next to `plume-media.exe` (or `PLUME_MEDIA_CUT_EXE`): runs `plume-cut.exe <video path>` (`pins::open_in_cut`).
