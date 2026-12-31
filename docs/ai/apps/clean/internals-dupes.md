# apps/clean: duplicate files

Read this when you change how duplicates are found, grouped, ticked or removed.

Source: `src/dupes.rs` (`find`, `split`, `hash`, `identity`, `Group`, `Progress`), `src/clean.rs` (`duplicate_candidates`, `with_duplicates`, `keep_oldest`, `duplicates_to_remove`), `src/ui/mod.rs` (`find_dupes`).

## Finding (`dupes::find(files, threads, progress)`)

1. Candidates (`duplicate_candidates`): files of the last scan ≥ max(`dup_mb` MB, 1 byte), not `SYSTEM`/`LINK`/`CLOUD`, not protected, scan root not protected, not in another user's profile, not left alone (`Alone`). Choices of `dup_mb`: 1, 10 (default), 100, 1000 MB.
2. Group by size (size 0 dropped), keep groups of 2+.
3. Each size group, on one of 4 threads (`find_dupes` passes 4): keep one name per real file (`identity` = volume serial + file index from `GetFileInformationByHandle`); files that cannot be opened are dropped. Hard links are therefore not duplicates.
4. Split by SHA-256 of the first 64 KB; for files > 64 KB, split again by SHA-256 of the whole file (`sha2` crate, 1 MB reads). Bytes read go to `Progress.read` ("Comparing files… {size} read"); `Progress.cancel` stops it (then nothing is kept: status back to "not yet").
5. Each group sorted oldest first (mtime, then path); groups sorted by wasted bytes (size × (n − 1)) descending.

## Showing

`with_duplicates(groups)`: one `Item` per copy, `group` index, none ticked, `id` = `file_id`. Suggestion size = wasted bytes. In the review list, the first copy of each group has a thin line above it. "Tick all copies but the oldest" = `keep_oldest` (the first item of each group, which is the oldest, stays unticked).

State `Dups`: `NotYet` (button "Find duplicates"), `Running` ("Stop"), `Done`. A new scan, a change of `dup_mb`, or a finished cleanup resets it to `NotYet`. While `Done`, re-measuring keeps the found groups.

## Removing

See `duplicates_to_remove` in [internals-removal.md](internals-removal.md): a copy changed since the comparison (size, date or file id) is never deleted, and the last copy of a group always stays.
