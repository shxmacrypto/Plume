# fex: the index service and instant search

Read this when you change how Plume FEx builds, keeps, saves, sleeps or queries the index of all drives (`src/app/search.rs`). The index data structure, journal reader and query language are in the fex-core docs: [index](../../crates/fex-core/internals-index.md), [journal](../../crates/fex-core/internals-usn.md), [syntax](../../crates/fex-core/internals-query-syntax.md).

## Constants (`src/app/search.rs`)

| Name | Value | Meaning |
|---|---|---|
| `LIMIT` | 10,000 | rows shown in a result list (the total is always counted) |
| `WATCH_EVERY` | 1.5 s | journal read interval |
| `SYNC_BATCH` | 256 | folders re-listed per write lock |
| `IDLE` (`PLUME_FEX_INDEX_IDLE_MS`) | 90 s | without a search for this long, the index leaves memory |
| `SAVE_EVERY` | 900 s | minimum interval between two saves when the index changed (sooner when it leaves memory with files of a drive without a journal) |
| extra drives check | 10 s (`PLUME_FEX_EXTRA_CHECK_MS`) | look for USB keys, cards, network drives |
| extra drives full re-read | 15 min (`PLUME_FEX_EXTRA_EVERY_MS`) | re-walk each such drive |
| threads | available parallelism clamped 2..12 (build), 1..16 (search) | |

## Shared object `SearchIndex`

`index: RwLock<Index>`, `ready`, `progress` (`Progress`, shown in the status bar while building), `cancel`, `version` (incremented on every change: displayed results may be stale), `service` (join handle), `used` (last time a search needed it), `asleep`, `wanted`, `bell` (wakes the service while asleep), `bare` (drives without a journal), `look` (their folders to read again). Methods: `is_ready`, `sleeping`, `touch` (marks use; if asleep, sets `wanted` and rings), `is_bare`, `look_again`, `shutdown`.

## Which drives

`roots`: every letter of `GetLogicalDrives` whose `GetDriveTypeW` is 3 (fixed). `PLUME_FEX_INDEX_ROOTS` replaces them by a `;`-separated list of folders (tests); empty → no index at all (the service returns at once, search stays a folder filter).

`extra_roots`: drive types 2 (removable) and 4 (remote) that answer `is_dir`. Replaced by `PLUME_FEX_EXTRA_ROOTS`; none when only `PLUME_FEX_INDEX_ROOTS` is set.

`Plan::new` splits the fixed drives: those with a change journal are `Plan::roots`; the others (exFAT, FAT32, a journal never activated) are `Plan::unfollowed` and are looked after like the extra drives (`Disks::unfollowed` gives both), or each of them would have every drive read again at each opening. The split is made again at each opening. `Disks` holds what the service works on (drives, journal test, delays); the unit tests give it folders.

Extra drives and `unfollowed` ones: added with `Index::add_root` when they appear, re-walked with `index::walk` every 15 min, dropped with `Index::drop_root` when they disappear (`follow_extras`). Those found in a loaded index are adopted by name (`adopt_extras`), with the time of their last read kept across a sleep: they are not read again before their 15 min.

## Service loop (`service`)

1. No fixed drive → return. Thread priority `THREAD_PRIORITY_BELOW_NORMAL`.
2. `Plan`: file `<data dir>\index.bin`, followed roots, their volumes (`volume_of`: `X:\`), names, `unfollowed`, threads.
3. `open`:
   - Load `index.bin`. Accepted only if its saved volume names equal the current followed roots, in order, and deleted items are less than 1/5 of the items. Then publish it at once (`publish` → `App::on_index_ready`), and catch each volume up from its saved journal position (`catch_up`). A volume with no position, or `usn::Read::Lost`, makes the index "not current".
   - Not current (or no file): note each volume's journal position, `index::build` all fixed drives (`unfollowed` included), `compute_rank`, publish, catch up from the noted positions (what changed during the walk), save.
4. Main loop, every 100 ms, until cancel (asleep, it waits for the bell: no wake at all):
   - asleep: once `wanted`, plan and `open` again (about half a second from the saved file), re-adopt extras, wake up;
   - every 10 s: `follow_extras`;
   - `look`: the folders given to `look_again` are listed again at once (drives without a journal only): after a rename made here, and when `App::drop_gone` finds that a result is no longer there (asked after every search and after every return to the window);
   - every 1.5 s: `catch_up` each volume that has a position. `Ok(None)` (journal recreated) drops that volume's position: it is not followed until the next `open`;
   - save when changed and `SAVE_EVERY` elapsed;
   - unused for `IDLE`: save first if an extra drive brought something since the last save (no journal would give it back; if the save fails, those drives are read again at the next opening), clear `wanted`, `ready = false`, `asleep = true`, replace the index by an empty one (memory freed).
5. On exit: save if changed, awake, and the last save is older than 120 s.

`catch_up(volume, from)`: `usn::read` collects parent ids; keeps those known (`Index::dir_by_id`, asked for each root of this volume: an id says something on its own volume only); then loops in batches of `SYNC_BATCH`: paths read under a read lock, folders listed with no lock, `Index::deny` + `Index::sync_dirs` under a write lock; new folders are appended as fresh (`sync`, shared with `look`). Increments `version` if anything changed.

`save`: writes volumes as `(root, journal or 0, next or -1)`, creates the folder, `Index::save` under a read lock. Errors ignored (the journal catches up next time).

## A search (`App::set_filter` → `run_search` → `search::spawn`)

- Typing in the search field calls `set_filter`. Empty text in a search tab → `leave_search` (back to the folder, popping the history step added on entry). Non-empty and the index ready and not a server tab → the tab becomes `Location::Search { query, from }` (history step pushed, sort reset to name ascending) and `run_search`. Index not ready, or server tab → plain filter of the loaded folder (`Tab::apply_filter`: every space-separated word must be contained in the name, case- and accent-insensitive through `fex_core::query::plain`).
- When the index becomes ready, a filter already typed becomes a real search (`on_index_ready`).
- `search::Request`: query; `extra`: the date and size filter texts (`search_extra`), read apart and joined with `Query::and` (`query_of`), so that the options "Regular expression" and "Search inside files" apply to the typed text only; scope = `from` unless `search_everywhere`, `Order` from the sort column, `descending`, a fresh cancel flag, `search_opts`.
- `spawn`: `wake` (touch and wait for `ready`, up to 120 s, polling every 15 ms), read lock, `find` (parse with `Clock::system`; a scope folder unknown to the index gives no result rather than the whole PC), `Index::search` with `LIMIT`, then rows: items whose parent is `NO_PARENT` (drive roots) are dropped; each row keeps its folder as a shared `Arc<Path>`; attributes rebuilt from flags (hidden, system; `0x20` for files); `ctime` 0. Cancelled → no answer. Result → `on_search` (stale generations dropped; a pending `restore` selects the same files again).
- Results on screen follow the index: `App::poll` runs the search again (`start_search(i, true)`) when the version changed, at most every `took_ms × 100` ms (0.5 s to 60 s). The selection and the scroll are taken when the answer arrives, not when the search starts, and the answer is refused during a drag or a rename.
- `Results::in_contents` (`Query::reads_content`): a search that read the inside of files is never run again by itself, it would read the disk without end. F5, the text and the filters run it again; files that are gone leave the list at `check_now` (`App::drop_gone`).
- Sorting a result list re-runs the search (`search_sort`), so the order covers all results, not only the 10,000 shown. Name and folder start ascending; date and size start descending.

## Folder sizes (setting `folder_sizes`)

`search::folder_sizes(dir, wake)`: optionally wakes the index; returns `Index::folder_sizes` of the folder found with `Index::find` as `(name, bytes)`. The UI fills `Item::size` and sets `sized`; when sorted by size, folders are then mixed with files (`sort_items` turns off folders-first once any item is `sized`). Re-asked when the index version changes, without waking it.

## Export (`search::export`)

All results (no limit) in the current order, to a CSV chosen with a Save dialog (default name `Plume FEx.csv`): UTF-8 with BOM, header `Name,Path,Size,Date Modified`, CRLF lines, every name and folder quoted with doubled quotes, size empty for folders, date from `format::iso` (local time, `YYYY-MM-DD HH:MM:SS`). A toast gives the number of rows.

## Index file location

`<data dir>\index.bin` with `index.tmp` during a save (see [data.md](data.md)). Format: [fex-core data.md](../../crates/fex-core/data.md).
