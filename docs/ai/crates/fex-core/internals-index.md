# fex-core: the index in memory (layout, build, rank, update)

Read this when you change `Index` (`src/index.rs`): its arrays, the first full walk, the alphabetical rank, or the updates from changed folders. File format: [data.md](data.md). Change journal: [internals-usn.md](internals-usn.md).

## Layout (`Index`)

One item = one id `u32` (position in every array). Struct-of-arrays:

| Field | Type | Meaning |
|---|---|---|
| `names` | `Vec<u8>` | every name in UTF-8, each followed by `\n`; a `\n` inside a name is replaced by a space in `Index::push` |
| `off` | `Vec<u32>` | start of each name in `names`; `len + 1` entries (`off[0] = 0`) |
| `parent` | `Vec<u32>` | parent id, `NO_PARENT` (`u32::MAX`) for a root |
| `size` | `Vec<u32>` (private) | bytes; `u32::MAX` means "see `big`" |
| `big` | `HashMap<u32, u64>` (private) | sizes >= 4 GiB |
| `mtime` | `Vec<u32>` (private) | modification time in seconds since 1970 (`seconds`: FILETIME / 10^7 − `EPOCH_GAP` 11,644,473,600, clamped to `u32`); 0 = unknown |
| `flags` | `Vec<u8>` | bits below |
| `rank` | `Vec<u32>` | place of the item in the alphabetical order of all names |
| `sample`, `step` | private | one id every `step` in alphabetical order, used to rank later additions |
| `dir_ids` | `HashMap<u32, HashMap<u64, u32>>` (private) | per root: NTFS file id of a folder → item id (the change journal names folders this way). An id is unique on its volume only: the root of every NTFS volume has the same one. Read with `roots_with_ids` and `dir_by_id(root, id)` (deleted folders left out) |

Flags: `F_DIR` 1, `F_HIDDEN` 2, `F_SYSTEM` 4, `F_LINK` 8 (symlink or junction, or a cloud folder whose own list is not all on the disk: indexed, never descended), `F_DELETED` 16, `F_DENIED` 32 (contents could not be read), `F_READONLY` 64, `F_OFFLINE` 128 (cloud-only: `ATTR_OFFLINE`, `ATTR_RECALL_ON_DATA_ACCESS` or `ATTR_RECALL_ON_OPEN`). `flags_of` maps Windows attributes and the reparse tag: a folder that OneDrive keeps in step is a reparse point too, but `listing::is_link` says no, so it is read like the others, unless it has one of the two `RECALL` attributes (listing it would ask a server). A folder with any other tag (not `listing::is_cloud`: a DFS folder of a network, no tag given) is never entered.

Invariant used everywhere: **a child's id is always greater than its parent's id**. One forward pass therefore propagates anything from parents to children (`drop_root`, `subtree`, depth, `path_bits`, `folder_sizes`). `Index::load` rejects a file that breaks it.

Memory: about 55 bytes per file with its name (module comment and crate README). `Index::bytes` counts capacities (hash maps at 17 bytes per entry). `Index::shrink` releases spare capacity.

Accessors: `name` (no copy; unsafe `from_utf8_unchecked`, names come from `String`), `folded` (lower-case into a buffer), `name_is`, `size_of`, `mtime_of` (back to FILETIME, second precision), `is_dir`, `path`, `parent_path`, `len`, `is_empty`, `deleted` (count of `F_DELETED`).

- `Index::path`: walks parents to the root and joins with `\`. A root is named without its backslash (`C:`); a name ending with `:` always gets a `\` after it, so the root alone gives `C:\`.
- `Index::find(path)`: case-insensitive (`fold`). For each root whose name prefixes the path, each component is searched by a **linear scan** of ids after the current folder (`parent == cur`, not deleted, `name_is`). Cost O(items) per component; callers use it once per search, not per item.

## First build (`build(roots, threads, progress, cancel)`)

1. Each root is pushed with its display name minus trailing `\`, `F_DIR`, and its NTFS id from `listing::dir_id`.
2. Shared state: `Mutex<Index>`, `Mutex<Queue { work, pending }>`, `Condvar`. `work` is a stack (`pop`), so the walk goes deep first. `pending` = folders queued or being read.
3. `threads.clamp(1, 64)` scoped threads. Each owns a `Batch` and a 64 KiB read buffer reused for every folder (`listing::read_dir_buf`, cancel passed through).
4. Per folder: entries go into the batch (names decoded from UTF-16, unpaired surrogates → U+FFFD). Then one lock of the index: set `F_DENIED` on the folder if the read failed with `PermissionDenied` (other errors leave it unmarked and empty), push every entry with `parent = folder`, record `dir_ids` of subfolders. `progress.entries` and `progress.folders` are incremented.
5. Subfolders that are not links are queued with their `\\?\` path built from the parent's UTF-16 path; `pending` adjusted. Wake-up: `notify_all` when everything is done, else up to 7 `notify_one` (`1..added.min(8)`). A thread leaving its loop also calls `notify_all`.
6. Returns a shrunk index without `rank`; the caller must call `Index::compute_rank`.

Cancel: readers return `Interrupted`, workers stop taking work; the partial index is returned (the app checks its own cancel flag and discards it).

## Alphabetical rank (`Index::compute_rank(threads)`)

Same order as the file list: Windows sort keys from `NameKeys` (`LCMapStringEx` with `LCMAP_SORTKEY | LINGUISTIC_IGNORECASE | SORT_DIGITSASNUMBERS`): case ignored, accents next to their letter, `photo2` before `photo10`.

1. `threads.clamp(1, 32)` contiguous chunks; each thread builds the sort key of every name into one byte arena (`Part.keys` + `Part.off`) and sorts its ids by `(key, id)`.
2. K-way merge with a `BinaryHeap` of `Reverse((key, id, part))`; position = rank.
3. Every `step`-th id (`step = max(1, n / SAMPLES)`, `SAMPLES` = 32,768) is kept in `sample`. Small index: every item is a sample.
4. `shrink`.

Results come out of a search already sorted by name because the key includes `rank`.

## Updates

`Index::add` (private) pushes one item into a built index. Arrays grow by fixed steps (`room`: `names` 1 MiB, other arrays 16,384 entries) instead of doubling, because a built index is sized exactly. If the index was ranked, the new item gets an **approximate** rank: `partition_point` of its sort key over `sample`, times `step`. Ranks are then no longer unique; ties are broken by id. Only a full rebuild restores exact ranks.

`Index::sync_dirs(&[DirSync]) -> (new_dirs, changed)`: makes some folders match their real content (`DirSync { dir, listing, fresh }`, listing from `list_for_sync`).

1. For the non-`fresh` folders of the batch, one pass over ids after the smallest folder id collects their live children into a map folded name → id.
2. Per folder (skipped if gone or deleted): clear `F_DENIED`. For each listed entry, take the known item with the same folded name:
   - same dir-ness, same `F_LINK` and same exact name → update size, mtime and flags if they differ (keeping `F_DENIED`); refresh `dir_ids` for folders.
   - otherwise (new name, case-only rename, file became folder, link became folder or the reverse) → mark the old one `F_DELETED` and `add` a new item; a new non-link folder is returned in `new_dirs` so the caller lists it (as `fresh`).
3. Known children not listed any more → `F_DELETED`.
4. If a folder was deleted, one forward pass from the smallest deleted folder id marks all its descendants deleted.

Deleted items stay in the arrays (search skips them). Nothing in the crate compacts the index: the app rebuilds it from disk when deleted items reach 1/5 of the index at load time (see the FEx docs).

`walk(dirs, with, stop) -> bool`: loop over chunks of 256 folders: read paths under a short borrow (`with`, type `Lend`), list them on disk with no borrow, then apply `sync_dirs` (and `deny` for `PermissionDenied`) under a second borrow; new folders are appended as `fresh`. Searches can run between two borrows.

Other operations:

| Function | Effect |
|---|---|
| `Index::add_root(path)` | adds a drive after the build (USB key, network drive): the root only; its content comes from `walk(dirs_under(root))` |
| `Index::drop_root(id)` | marks the root and every descendant `F_DELETED`, forgets its folder ids |
| `Index::root_of(id)` | the root an item is under |
| `Index::roots` | live roots with their names (`E:`) |
| `Index::dirs_under(root)` | live, non-link folders under `root`, root included, in id order |
| `Index::deny(dir)` | sets `F_DENIED` |
| `Index::folder_sizes(dir)` | for each direct subfolder: sum of all live file sizes at any depth below it; one pass from `dir + 1`; a subfolder with no files gives 0 |

## Case folding of names

`fold_into` lower-cases without changing the byte length: ASCII fast path; a character whose lower case is several characters or has another UTF-8 length is kept (`İ`, `ǅ`). Comment: the query goes through the same function, so positions stay aligned. `fold` returns a new vector. Accent removal is a separate function in `query` (`plain_into`).
