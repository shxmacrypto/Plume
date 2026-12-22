# apps/clean: the scan, the flat tree and the treemap

Read this when you change how a drive or folder is read, how sizes add up, or how the map is laid out.

Source: `src/scan.rs` (`scan`, `worker`, `Tree`, `Node`, flags, `size_of`, `threads`), `src/ui/map.rs` (`squarify`, `paint_treemap`, `paint_list`).

## Reading

- `scan(root, threads, progress)`: `normalize` turns `C:` into `C:\`. A shared LIFO queue of folders (`Mutex<Vec<(node id, UTF-16 path)>>` + `Condvar`, 50 ms waits) and `pending` count; `threads()` = available parallelism clamped to 4..=16.
- Each worker lists one folder in a single pass with fex-core's `read_dir_buf` (128 KB buffer, one handle, long-path form via `long_path`), outside the lock; then under one short lock appends all entries as consecutive nodes after their parent and records `first`/`count`; queues subfolders that are not links.
- Per entry: `HIDDEN`, `SYSTEM` from attributes; `LINK` when reparse tag is `TAG_MOUNT_POINT` (0xA0000003) or `TAG_SYMLINK` (0xA000000C) — shown, never followed; `CLOUD` for files with the `ATTR_RECALL_ON_DATA_ACCESS` or `ATTR_OFFLINE` attribute — size 0; a folder that could not be listed gets `DENIED`.
- After all threads end: one pass from the last node to node 1 adds size, file count and newest mtime into the parent; a folder `DENIED`, `LINK` or `UNSURE` marks its parent `UNSURE`.
- Cancel: `Progress.cancel` stops the workers; the tree returned has `cancelled = true` and is thrown away by the window ("Scan stopped.").
- `Progress` counters (`files`, `bytes`, `dirs`) feed "{n} files so far".
- Sizes are file sizes (not size on disk); hard links count once per name (README).

## Tree (`Tree`)

Node 0 = the scanned folder (name = full root path). Names in one `String` (`name_off`, `name_len`). Helpers: `path(i)`, `chain(i)` (ancestors for the breadcrumb), `find(path)`, `sorted_children(i, Order, desc)`, `biggest_files(under, n)` (`select_nth_unstable_by`), `empty_dirs(keep)`, `files_at_least(min)`, `files_under`. `Order`: `Name`, `Size`, `Date`.

`forget(id)`: what was removed after the scan gets `GONE` (its whole subtree), is skipped by every helper, and its size leaves its parents. `Arc::make_mut` in the window: a copy is made only if a worker still holds the tree.

## `size_of(path)`

Direct recursive read (64 KB buffer, stack), links not followed, cloud-only files count 0; used to measure cleanup folders and the sandbox Recycle Bin.

## Treemap (`squarify`)

Squarified layout: values biggest first fill the area row by row, choosing the side and adding to a row while the worst aspect ratio (`worst`) does not get worse; a zero value gets an empty rectangle. `paint_treemap` lays out the current folder's children, opens big folders one level deeper, colours blocks from `paint::HUES` (8 hues, the first is the lime accent); the list uses the same colours. Unit test `treemap_fills_the_area`.

## List

Mode `Contents` (children of the current folder, `sorted_children`) or `Files` (`biggest_files(cur, 500)`, resorted if not size-descending). Columns Name / Size / Changed (click sorts; same column flips direction; a new column starts descending except Name), a bar of the share of the folder.
