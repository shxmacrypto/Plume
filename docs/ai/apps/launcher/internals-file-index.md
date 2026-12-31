# apps/launcher (Plume Launcher app): the file index
Read this when you change which folders are searched for files, how the index is built, stored, refreshed or searched.

Code: `src/files.rs`. It reuses Plume FEx's index and search (`crates/fex-core`: `index::Index`, `listing::read_dir`, `query::Query`) but keeps **its own, smaller index** of the user's folders, built by reading folders (no admin, no service). Plume FEx's index covers whole disks and needs its service to stay current (module comment).

## Roots (`roots`)

- Test: `PLUME_LAUNCHER_FILE_ROOTS` (folders separated by `;`, `std::env::split_paths`; empty = none; only existing folders).
- Otherwise the known folders Desktop, Documents, Downloads, Pictures, Music, Videos (`SHGetKnownFolderPath`), plus `%OneDrive%`, existing only, then `nest`: only the outermost folders stay (Documents inside OneDrive is indexed once). Comparison is case-insensitive, with a trailing `\`.

## Build (`build(roots, cancelled)`)

Breadth first (a folder always comes before its content). For each folder (`read_dir` of fex-core):

- skip entries with the hidden or system attribute;
- skip folders (`skip_dir`) whose name starts with `.` or `$`, or is `node_modules`, `__pycache__`, `AppData`, or `target` when the same folder holds a `Cargo.toml` (a Rust project);
- links and junctions (`Entry::is_link`, told by the reparse tag) are indexed with `F_LINK` but never entered; the folders that OneDrive keeps in step are read like any other (`entered`), but for one whose own list is not on the disk (`ATTR_RECALL_ON_OPEN`: opening it would ask the server);
- depth limit 24 below a root;
- stops at `MAX_ENTRIES` = 1,500,000 entries (about 55 bytes each, comment) or when `cancelled()` says so (quitting, or "Files and folders" turned off).

What is kept of a folder is `kids`, its flags `flags`: the same for a build and for `catch_up`.

Roots are stored as entries with `NO_PARENT`. Then `compute_rank` with 1–4 threads.

## Service (`start`, `service`)

`start(dir, on, deliver)` returns `Arc<Files>` and spawns `service`:

The folders are watched from before the first reading (`watch.rs`, below). `missed`: something happened while nobody watched.

0. Off (`on` false): `forget` (index emptied, `files.bin` and its `.tmp` deleted), nothing is read until `set_on(true)`.
1. Load `<dir>\files.bin` (`Index::load`). Used only if its saved volume list equals the current root names (in order). `built` = now − file age; it is "fresh" if younger than 10 minutes, and `missed` is then true.
2. Not fresh (or missing): `rebuild`.
3. Loop on `recv_timeout`, asleep between requests. The whole is read again after `REBUILD_CALM` (6 h, for the dates and sizes) when everything is told, after `REBUILD_EVERY` (30 min) when not: a folder that is not watched, something lost, `missed`, or the folders to index are no longer the same.
4. On requests: drain the queue; keep only the **latest** `Req::Search`; when the box opens (`Req::Shown`) or a search comes, the folders that changed are put right first (`catch_up`); something lost, and `REBUILD_REST` (20) times what the last reading took is past: rebuild; `Req::Built` (a reading ended): what changed during the reading is put right in the new index at the next search, and `deliver(0, [])` tells the box to ask again; any `Req::Rebuild` triggers a rebuild; `Req::Switched` rebuilds when on, forgets when off (a build under way stops; off and on again during a build starts another). Then `search_index(index, q, 60)` and `deliver(generation, hits)`.
5. Ends when `stop` is called (it wakes the service) or the channel closes.

`rebuild` does nothing if one is running (`building` swap). On its own thread at `THREAD_PRIORITY_BELOW_NORMAL`: `build`, then (unless stopped) `Index::save(files.bin, volumes)` where volumes = (root path, 0, 0), update `count`, swap the index under the write lock, set `built`. Searches keep using the old index during the build.

`catch_up(ix, dirs, until)`: each changed folder is listed again and given to fex-core's `Index::sync_dirs`; the folders it did not know are read with all they hold. At most `CATCH_UP` (400 ms), else the whole is read again in the background.

Rebuild triggers: start (not fresh), the delays above, settings "Rebuild" button, turning "Files and folders" on (`set_on`), test command `rebuild`.

## Watch (`watch.rs`)

`Watch::start(roots)`: one thread, `ReadDirectoryChangesW` (overlapped, subfolders included, 32 KB a folder) on each root, asleep in `WaitForMultipleObjects` without a time limit. It is told of names only (files and folders that come, go or are renamed): a file written over wakes nobody, its date is as old as the last reading. It reads nothing: it notes the folder in `Changes::dirs`, but for those that are not indexed (`skip_dir`; every `target`). Past `MANY` = 1000 folders, or when Windows says that its buffer was too small, or a folder watched is deleted: `lost`. Each reading of the whole starts a new `Watch` just before.

Not watched (`stays`): a network folder, a removable drive, a disk plugged by USB, FireWire or as a card (asked with `IOCTL_STORAGE_QUERY_PROPERTY`): a folder held open would keep Windows from ejecting it. `Watch::whole` is then false. The folders themselves can still be renamed, moved or deleted (all sharing allowed).

## Search (`search_index(ix, q, limit)`)

1. `sanitize`: `" | ! < > * ? : ( ) \ /` become spaces: FEx's search syntax (`ext:`, `|`, `!`, quotes, wildcards) is not what a launcher user means (comment).
2. Fewer than 2 characters left → nothing.
3. `Query::parse(s, Clock::system())`, `ix.search` by name, hidden, system, deleted entries and the roots dropped, `limit` kept.
4. When that is full, as many again by date, last changed first: of hundreds of files named alike, today's is among them.
5. `Hit { path, name, dir, mtime }`, mtime converted from FILETIME to Unix seconds.

The box then scores each hit name with `rank::score` (a hit that does not match the query by name is dropped) and gives +25 to files changed in the last 7 days ([internals-ranking.md](internals-ranking.md)).

## State shown

`Files.building`, `count`, `built` (atomics) feed the settings line ("N items, updated N min ago") and the box's "Indexing files…" note.

## Tests

`files.rs`: `outermost_roots` (`nest`), `the_newest_of_a_common_name`, `turned_off_nothing_is_kept`, `what_happens_on_the_disk_is_known` (the real service on a temp folder: a file that comes, is renamed, a folder unpacked, renamed, deleted), `too_much_at_once_is_left_for_later`, `folders_of_a_cloud_are_read_and_links_are_not` (with a real junction in the temp folder), `index_and_search` (Rust `target` and `node_modules` and `.git` skipped, folders found, one letter finds nothing, `!` ignored).
