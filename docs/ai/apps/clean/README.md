# apps/clean: the card

Read this first for Plume Clean: what it is, where each thing lives, which file of this folder to open next.

Plume Clean (`plume-clean.exe`, crate `plume-clean`, folder `apps/clean`): drives with their space, a fast parallel scan of a drive or folder drawn as a treemap with a list, and cleanup suggestions (temp files, Recycle Bin, four browser caches, thumbnails, crash reports, Windows temp/dumps/update leftovers, old downloads, large files, duplicates, empty folders), never ticked for the user, removed to the Recycle Bin by default. Window mark `PlumeCleanWindow`. Threads: UI, scan pool, measure, duplicates, cleanup, test socket. Nothing goes online; only `settings.json` is saved.

## To change X, open Y

| To change | Open | Read |
|---|---|---|
| what a suggestion takes, when it is blocked | `src/clean.rs` `Places::folders`, `suggest` | [internals-rules.md](internals-rules.md) |
| how files are removed, safety checks, confirmation | `src/clean.rs` `remove`, `allowed`, `confirm_lines` | [internals-removal.md](internals-removal.md) |
| duplicates | `src/dupes.rs`, `src/clean.rs` `duplicates_to_remove` | [internals-dupes.md](internals-dupes.md) |
| the scan, sizes, treemap | `src/scan.rs`, `src/ui/map.rs` | [internals-scan.md](internals-scan.md) |
| a page or control | `src/ui/*.rs` | [ui.md](ui.md), [features.md](features.md) |
| a setting | `src/settings.rs`, `src/ui/settings_view.rs` | [data.md](data.md) |
| command line, env vars, test socket | `src/main.rs`, `src/test_hook.rs` | [interfaces.md](interfaces.md) |

## Files of this folder

- [features.md](features.md): pages and what they do. [architecture.md](architecture.md): start-up, threads, data flow.
- [ui.md](ui.md): hits, mouse, keys, menus, dialogs. [data.md](data.md): settings keys. [interfaces.md](interfaces.md).
- [internals-rules.md](internals-rules.md), [internals-removal.md](internals-removal.md), [internals-dupes.md](internals-dupes.md), [internals-scan.md](internals-scan.md).
- [recipes.md](recipes.md), [tests.md](tests.md), [traps.md](traps.md).

## Five worst traps

1. Never delete except through `remove`, `remove_empty` or `empty_bin`: they hold every safety check.
2. Build every place from `Places`, so the sandbox covers it and tests never touch real files.
3. An item must carry its `file_id` from when it was listed; without it nothing is removed.
4. Never follow links or junctions (scan, size, empty-tree check, removal).
5. Never remove the last copy of a duplicate group, nor a large file changed since the scan.
