# fex: architecture (start to finish)

Read this when you need to know which thread does what in Plume FEx, how results come back to the window, or how the program starts and stops.

## Process start (`src/main.rs`, `main`)

Checked in this order, each one exits the process:

1. Environment variable `PLUME_FEX_ASKPASS` set → `shell::sftp::askpass` (the program was launched by `ssh` as its question helper; see [internals-sftp.md](internals-sftp.md)).
2. Argument `--unregister` (any case) → `unregister`: undo "default explorer" from the saved `explorer_backup`, remove the right-click entry. Settings and index stay.
3. Argument `--make-default` → `make_default`: register as default explorer, keep the previous values in `explorer_backup` (only if none is kept yet).
4. Argument `--hotkey` → `shell::hotkey::run`: the Win+E watcher, no window.

Then the window process:

1. `SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2)`, `OleInitialize` (clipboard, drag and drop, shell menus).
2. `Settings::load` ([data.md](data.md)).
3. `start_folders`: every argument not starting with `--`, parsed with `parse_address` (relative to the current directory), kept if `open_target` accepts it (an existing folder, or an existing file whose folder exists).
4. Single instance: `instance_name` = `PlumeFEx-` + 16 hex digits of a `DefaultHasher` of the lower-cased data folder path (so test profiles never meet the user's window). `hand_off` creates a mutex of that name; if it already exists, it looks for the window marked with that name for up to 3 s (30 × 100 ms) and sends the folders joined by `\n` with `send_text`, then the process ends.
5. First folder → `Location::Path` (a file: its folder, and the file selected later with `select_when_loaded`); none → `Location::ThisPc`.
6. `Gfx`, `Theme`, dark native menus (`shell::menu::set_dark_menus`), window 1100 × 720 (min 480 × 320), title `Plume FEx`, saved placement, activation unless `PLUME_FEX_NOACTIVATE`.
7. `App::new`: icon worker thread, index service (`search::start`), places, side bar rows, first tab, update check, `Classes::heal` (re-points registry commands if the exe moved), poll timer `TIMER_POLL` every 500 ms.
8. Other start folders open as extra tabs (`open_path_tab`). `win.mark(name)` marks the window for the next launches.
9. Drop target registration (`shell::dnd::register`). With feature `test-hook`, `test_hook::start`.
10. `ui::window::run()` (message loop). After it returns, `SearchIndex::shutdown` joins the index service so it can save.

## Threads

| Thread | Created by | Owns / does |
|---|---|---|
| UI thread | `main` | `App` (all state), painting, input, menus (blocking `TrackPopupMenuEx` inside `Cx::after`), shell dialogs |
| Folder listing (one per request) | `load::spawn_list` | reads a folder or This PC; result through `Sender` to `App::on_loaded` |
| Icon worker (one, long-lived) | `load::icon_worker` | COM STA; exact icons for visible rows; keeps only the newest pending job; result to `App::on_icons` |
| Places (one per request) | `load::spawn_places` | known folders, pinned folders, drives, which remembered folders are gone → `App::on_places` |
| Index service (one) | `search::start` | below-normal priority; loads, builds, follows the journal, saves, sleeps the index ([internals-index-service.md](internals-index-service.md)) |
| Search (one per request) | `search::spawn` | wakes the index, reads it under a read lock, builds rows → `App::on_search` |
| Folder sizes (one per request) | `App::ask_folder_sizes` | `search::folder_sizes` → `on_folder_sizes` |
| Export | `export_results` | CSV of all results, then a toast |
| Background jobs | `App::job` | archive extract / compress → `job_done` |
| Thumbnails (one, created on first need) | `thumbs` (`ask_thumb`) | shell thumbnails at the view size |
| Preview readers (two, created on first need) | `App::start_readers` | COM STA; decode the focused picture or read text. `Desk` holds one request, the last: what the focus passed over is not read |
| Questions to the disk | `commit_address`, `leave_missing`, `open_given`, `drop_gone` | a path that may not answer (a server switched off) is never asked for on the UI thread → `on_address`, `on_missing`, `open_found`, `on_gone` |
| Mini panels listing | `load_panel` | same `load::list` as tabs |
| One per SFTP server | `remote_job` | keeps a `sftp.exe` session; runs jobs one after another |
| Askpass pipe server (one per session) | `Asker::start` | answers `ssh` questions by asking the window |
| Transfer watcher | `watch_local` | sums bytes arrived every 250 ms during a download |

Workers never touch `App`. They post closures with `Sender::send(move |h, cx| ...)`; the closure runs on the UI thread, downcasts the handler to `App` and calls an `on_*` method.

## State

- `App` (`src/app/mod.rs`): window, theme, strings `s`, `Settings` `set`, `tabs: Vec<Tab>` and `cur`, side bar rows `nav_rows`, `places`, `drives`, hit zones `hits`, current gesture `drag` (`Drag`), open text field `edit` (`EditKind`), `undo` stack, `sheet` (in-window dialog), `panels`, `ix: Arc<SearchIndex>`, search options `search_opts`, `search_date`, `search_size`, `remotes`, `jobs` (`Jobs`: the work under way, `src/app/jobs.rs`), `toast`.
- `Tab` (`src/app/model.rs`): `id`, `loc: Location` (`ThisPc`, `Path`, `Search { query, from }`, `Remote { server, path }`), history `back`/`fwd` of `Hist` (max 200 back), `items: Vec<Item>`, filtered view `shown`, `filter`, sort, `load: Load` (`Ready`, `Loading`, `Failed`), `stale`, `generation`, `cancel`, scroll `scroll`/`target`, selection `focus`/`anchor`/counts, `restore: Option<Restore>`, `quiet: Quiet` (the background read under way), `went` (counts where the person went: an answer about an older place is dropped), `rerun`, `in_contents`, `sig` (hash of the listing), `checked`, `took_ms`, `total`, `search_sort`, `index_version`.

## Request / result pattern

Each request carries the tab `id` and `generation`. Starting a new load sets the old `cancel` flag, makes a new one and increments `generation`. A result whose generation differs is dropped. This is why fast navigation never shows an old folder.

## Live refresh of the open folder

`App::poll` on every `TIMER_POLL` (500 ms):

- keeps the index awake while a search is shown or the search field is open (`SearchIndex::touch`);
- search tab: if `index_version` differs from the index's version, re-run the search keeping selection and scroll, at the same pace as a folder below; never for a search inside files ([internals-index-service.md](internals-index-service.md));
- folder sizes on: ask again when the index version changed (without waking it);
- otherwise re-list the folder silently every `took_ms × 100` ms, clamped to 500 ms (window active) or 2,000 ms (inactive) up to 60,000 ms.

One background read at a time for a tab or a mini panel (`Quiet`): while one is under way, `poll` starts no other, and `check_now` asks for one more after it.

A silent listing passes the previous `sig`; `load::list` returns `unchanged` if the hash of names, sizes, dates and attributes is the same, and nothing is repainted. No handle stays on the folder. `NotFound` during a silent check → `leave_missing` climbs to the first existing parent (`model::first_parent`, on a thread; This PC when the drive or share itself does not answer). Each listing also brings the size and free space of its drive (`Loaded::space`) for the status bar. Results are not applied while the user drags or renames in that tab. Also checked at once: window re-activated (`Event::Active`), device change (`Event::Devices`), after file operations (`check_now`).

## Shutdown

`Event::Close` → `App::on_close`: end edit, cancel every tab's work, revoke drop target, save window placement and settings. After the loop, `SearchIndex::shutdown` sets the cancel flag and joins the service, which saves the index if it changed and the last save is older than 120 s.
