# apps/clean: architecture

Read this when you need the start-up order, the threads and what each owns, or how results come back to the window.

## Modules

| Module | Role |
|---|---|
| `src/main.rs` | single instance (`MARK` = `PlumeCleanWindow`), window 1180×780 (min 880×600), `--cleanup` opens on Cleanup |
| `src/scan.rs` | parallel scan into a flat `Tree` ([internals-scan.md](internals-scan.md)) |
| `src/clean.rs` | suggestions, places, removal and its checks ([internals-rules.md](internals-rules.md), [internals-removal.md](internals-removal.md)) |
| `src/dupes.rs` | duplicate groups ([internals-dupes.md](internals-dupes.md)) |
| `src/drives.rs` | drive list and space |
| `src/settings.rs` | `Settings`, `data_dir`, choice arrays `OLD_DAYS`, `LARGE_MB`, `DUP_MB` |
| `src/i18n.rs` | `tr`, `fill`, `count`, `items`, `folders`, `ago`; French table; other languages from `i18n_more` |
| `src/ui/mod.rs` | `App` state, actions, events, menus, threads |
| `src/ui/paint.rs` | frame, top bar, Drives page, widgets, menu, dialogs, toast |
| `src/ui/map.rs`, `src/ui/cleanup.rs`, `src/ui/settings_view.rs` | pages |
| `src/test_hook.rs` | TCP test socket (feature `test-hook`) |

## Start-up

1. Arguments joined into one line. Unless `PLUME_CLEAN_TEST_PORT` is set, an open window marked `PlumeCleanWindow` receives the line (`launch::start`) and this process exits; the open window comes to front and goes to Cleanup if the line contains `--cleanup`.
2. Per-monitor DPI v2, `OleInitialize`, COM STA, `Gfx`, theme from settings, window (`PLUME_CLEAN_NOACTIVATE` = no focus).
3. `App::new`: settings, language, palette (`LIME` 0x84cc16 accent unless Suite's Appearance chose another), `Places::current()` (sandbox if `PLUME_CLEAN_SANDBOX`), `drives::list()`, `clean::elevated()`. Starts on the Drives page.
4. `--cleanup` → `go(View::Cleanup)` (which measures).

## Threads

| Thread | Does | Back to the window |
|---|---|---|
| UI | `App` | - |
| scan (`start_scan`) | `scan::scan(path, threads(), progress)` with its own worker pool | `scan_done` (ignored if another scan started since, via `Arc::ptr_eq`) |
| measure (`measure`) | COM MTA; `clean::suggest` for every `Kind` | `measured`; asked again meanwhile (a setting, a scan: `follow`, also during the very first one, when the list is still empty) → `measure_again`, once more |
| duplicates (`find_dupes`) | candidates, `dupes::find(.., 4, ..)`, `with_duplicates` | sets `Dups::Done` / `NotYet`; ignored if it was given up since (`drop_dupes`: a new scan, another size) |
| cleanup (`start_clean`) | `clean::clean` per job (COM STA inside `remove`) | `result`, `gain`, what is gone leaves the scan (`forget`), untick all, re-measure |
| map removal (`ask_bin`, `start_bin`) | reads the size and id, then `clean::to_bin` | the question; `binned` |
| test hook | TCP 127.0.0.1 | runs commands on the UI thread |

Scan, duplicates, cleanup and map removal hold a `plume_ui::awake::pc` guard: the PC does not go to sleep meanwhile.

Progress is shared through `Arc<scan::Progress>` / `Arc<dupes::Progress>` atomics; a 100 ms timer (`TICK` = 1) repaints while anything is busy (`busy()`: scanning, comparing, cleaning, measuring, or a toast shown).

## Data flow

Scan → `App.tree: Option<Arc<Tree>>` (scan replaces it; duplicates reset; suggestions re-measured if already measured). Suggestions → `App.sugg: Vec<Suggestion>`, ticks live in it. Cleanup works on a clone of the ticked suggestions (`to_clean`), so a measure running meanwhile does not change what is removed.

## Elevation

`App::elevate` (after `Modal::Elevate`): `ShellExecuteW` verb `runas`, the same exe, arguments `--cleanup --for "<profile>"`; on success this window closes. When the rights are another account's (its password was typed, or Administrator protection), that process sees the other account's temp folder, browsers, Downloads and Recycle Bin: `Places::other` then leaves only Windows' own files. Refused in test-hook builds and in the sandbox.

## Shutdown

`Event::Close`: cancels a running scan and duplicate check, saves settings. A cleanup in progress is not waited for.
