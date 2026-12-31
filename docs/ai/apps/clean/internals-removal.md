# apps/clean: the removal and its safety rules

Read this when you touch anything that deletes: `remove`, `clean`, `remove_empty`, `empty_bin`, `allowed`, `named_exactly`, `file_id`, the confirmation text.

Source: `src/clean.rs`.

## Order of a cleanup

1. Cleanup page "Clean selected" (`Hit::Clean`) → only if `ready(sugg)` → `Modal::Confirm` showing `confirm_lines`.
2. OK → `App::start_clean`: `jobs = to_clean(sugg)` (ticked, not blocked; review kinds with at least one ticked item; others with a selected size > 0), the Recycle Bin first whatever the order of the page, so that what the other jobs send there is still there afterwards. The Recycle Bin counts as ready even when Windows reports it empty, but `to_clean` drops it when its size is 0.
3. Worker thread: for each job `clean(s, recycle, places)`; outcomes summed (`Outcome { freed, removed, failed, refused }`).
4. Back in the window: result card, every suggestion unticked, duplicates marked "not yet", everything measured again.

## `clean` by kind

- `RecycleBin` → `empty_bin`: `SHEmptyRecycleBinW(SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND)`; freed/removed from the before/after `SHQueryRecycleBinW`. Sandbox: deletes the content of `RecycleBin` permanently instead; the real bin is never touched.
- `EmptyFolders` → `remove_empty`.
- `Duplicates` → `remove(duplicates_to_remove(items))`.
- `OldDownloads` → each ticked item is measured again just before (`download_unchanged`: same kind, same size, same newest date via `last_touched`, the function the listing uses); one that changed (something saved in it, written again) is counted failed and kept; the rest go to `remove`.
- `Large` → ticked items split: a file changed since the scan (`unchanged` false: not a file, other size or other modified time) is counted failed and kept; the rest go to `remove`.
- `Temp`, `SystemTemp` → each item is measured again (`last_touched`: size, newest date); one written in since is counted failed and kept.
- `Browser` → nothing when the browser runs now (`running()` is read again: it may have been opened since the measure): all counted failed. Otherwise as below.
- every other kind → `remove(to_remove())` (non-review kinds: every item listed at measure time). These are caches, thumbnails, crash reports and Windows update/dump folders: what an app writes into them meanwhile is disposable too, so their items are not measured again.

## `remove(paths, recycle, places)`

Per target `(path, size, id)`:
1. `allowed(path, places)` false or `named_exactly(path)` false → `refused`.
2. Already gone (`symlink_metadata` fails) → nothing.
3. `still(path, id)` false (no id recorded, or the path now names another file) → `failed`. A folder something works in (`in_use`) → `failed`, whole.
4. Else queued.
Then one `IFileOperation` (COM STA on the worker): flags `FOF_NO_UI`, plus `FOF_ALLOWUNDO | FOFX_RECYCLEONDELETE` when recycling, `FOFX_EARLYFAILURE` cleared (keeps going past a file in use); `SHCreateItemFromParsingName` + `DeleteItem` per path; `PerformOperations`. Afterwards a path that is gone counts `removed` and its listed size `freed`; one still there counts `failed` and frees `size − what is left`.
Recycling is forced off in the sandbox (removals there are permanent).

## The checks

- `allowed`: absolute, has a parent, at least 3 path components (prefix, root, one name): `C:\` (2) fails, `C:\name` passes. Sandbox: must be strictly inside the sandbox folder. Real: never exactly `windows`, `program_data`, `local`, `downloads`, `USERPROFILE\AppData`, `ProgramFiles`, `ProgramFiles(x86)`, `APPDATA`, `USERPROFILE` (case-insensitive, trailing `\` ignored). Children of these are allowed (the rules choose them).
- `named_exactly`: the path is valid Unicode and `GetFullPathNameW` returns it unchanged. Refuses names ending in a dot or space, device names, `..`: Windows would rewrite them and could reach a neighbour (`big.bin.` → `big.bin`).
- `file_id(path)`: opens with `FILE_READ_ATTRIBUTES`, share all, `FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS` and returns (volume serial, file index) via `dupes::identity`. Recorded when an item is listed; compared again just before removal (`still`). A folder on the way swapped for a junction leads to another file → nothing removed.
- `in_use(folder)`: each file inside is opened for writing and deleting without sharing, each folder for deleting; a sharing violation means a program has it (open file, running program, current folder). Nothing is written. Without it Windows removes everything around the open file.
- Links and junctions are removed themselves (opened as reparse points), never what they lead to (comment on `remove`; test `links_inside_places_are_removed_not_followed`).

## One thing of the map (`removable`, `to_bin`)

`App::ask_bin` (menu "Send to the Recycle Bin…", Del): `removable(path)` first, then a worker reads its size and id as they are now, then `Modal::Bin(Chosen)`. OK → `start_bin` → `to_bin(path, id, places)` on a worker → `binned`.
- `removable` refuses what `allowed`/`named_exactly` refuse, every folder of `Places::guarded()` and any folder holding one, everything inside Windows, ProgramData and the program folders, everything inside the profiles of other users (`Users::other`), and on any drive the root folders of a Windows (`$recycle.bin`, `system volume information`, `recovery`, `boot`…). The window also refuses nodes flagged `SYSTEM` or `CLOUD`.
- `to_bin` never deletes for good: `recycle_bin::only` refuses what the bin cannot take → `Binned::NoBin`, nothing touched. Others: `Done`, `Stays` (in use), `Changed` (another file has the name), `Never`. Sandbox: removed for good, inside the sandbox only.
- `Done` → `Tree::forget(node)` (flag `GONE`, sizes of the folders above corrected, ids unchanged), duplicates reset, suggestions measured again.
- The question adds a line when the place holds programs' data (`programs_data`) or is in a OneDrive folder (`synced`).

## `duplicates_to_remove(items)`

Per group: ticked copies that are still the same file (same size, same modified time, same `id`); if no unticked copy of the group is still the same, the oldest ticked one (smallest mtime, then first) is dropped from the list. The last copy of a group is never deleted, whatever was ticked.

## `remove_empty(paths)`

Per path: `allowed` and `named_exactly` (else refused); gone → nothing; `still(path, id)` and `empty_tree(path)` (every entry below is a directory without the reparse attribute `0x400`, no file) → `remove_dir` bottom-up. `RemoveDirectoryW` refuses a non-empty folder, so a file saved meanwhile stays. Empty folders never go to the Recycle Bin.

## The confirmation (`confirm_lines`)

One line per ticked, unblocked suggestion: `•  <title> — <size>, <n items>` (empty folders: `<n folders>`); then as applicable (`Goes`: to the bin, for good, another account's bin, test folder; nothing about files when only the bin or empty folders are ticked): "The Recycle Bin is emptied: what is in it is gone for good."; "Empty folders are removed directly: there is nothing in them to get back." (recycle on, not sandbox); one of "Test mode: files in the test folder are removed for good." / "Everything else goes to the Recycle Bin: you can still get it back." / "Files are removed for good (the Recycle Bin is off in the settings)."; and with recycle on (not sandbox): "What the Recycle Bin cannot take (too big for it, or on a drive without one, like a network folder) is deleted for good."; and "OneDrive also removes its files from your other devices." when something picked is in a OneDrive folder.

## Result card

"{size} freed." + "Empty the Recycle Bin to get the space back." (recycle on and not sandbox) + "{n} in use, left in place." (failed > 0; this count also holds items changed or swapped since they were listed) + "{n} not touched: Plume Clean never removes them there." (refused > 0).
