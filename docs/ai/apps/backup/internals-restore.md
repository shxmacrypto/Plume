# backup: browsing and restoring

Read this when you change the restore view or `engine::restore` (`src/engine.rs`, section "browsing and restoring"; `src/ui/mod.rs` `load_snaps`, `list_dir`, `do_restore`; `src/ui/restore_view.rs`).

## What can be restored (`snapshots(root)`)

From the plan's folder at the destination, newest first (by meta time, then name):

- every complete version (`Kind::Version`, its folder name as stamp);
- the mirror `current` if it is a real folder (`Kind::Mirror`; `complete` from its meta: false = interrupted, shown "Mirror (interrupted: partly updated)");
- every folder of `deleted` (`Kind::Deleted`, "Removed from the sources").

Time and file count come from each meta; without a meta, the folder's modification time and 0.

The restore view resolves the destination first (`sys::resolve`, on a thread); unreachable → `Browse::Missing` and a message; re-tried on the schedule timer and on device changes while the view shows it.

## Backups that are no plan's (`plan_folders`, `App::others`)

"Open other backups…" (`Id::ROpen`) asks for a folder. `plan_folders(at)` finds the plan folders there: the one `at` is in, else those of `at`, of `at\Plume Backup` and of `<folder of at>\Plume Backup`; only real folders with at least one copy whose meta reads. `open_others` (on a thread) shows one that belongs to a plan of this PC as that plan; the others are added to `App::others` (name, folder), kept until the app closes. `App::other = Some(k)` = the page shows `others[k]` instead of the plan `rplan`; `shown_plan` is then None, `shown_sources` empty, so `origins` is empty and only "Restore to…" works. Nothing is written there: no owner file, no lock.

## What changed, search, versions of a file

- `changes(snap, prev, stop)`: every file of a version whose size or date differs from the version before (two seconds of tolerance for FAT), and those gone, which are still in `prev` (`Found::snap`). Both trees are read, on a thread, when "Only what changed" is pressed; the counts of the list of dates come from the meta (`changed`, `removed`), absent before 2.0 and after a resumed run.
- `find(query, snaps, limit, stop, said)`: every word in the file name (no case). Reads the newest copy and the `deleted` folders: nearly every name the backups know. Then, given to `said` first when something was found: the versions made just before one that saw files go (`Snapshot::removed`) and whose `deleted` folder has expired (no `deleted` folder with its time). Still nothing (versions made before 2.0 say no count): the other copies, newest first, until one has a match.
- `history(snaps, rel)`: one look per snapshot at the same path, one entry per different size or date. Links on the way are skipped.

Answers read on a thread carry the page they were asked for: a late one is dropped. `list_with` shows what the work says before its end (`fill_list`, the row chosen meanwhile stays chosen).

In the window a list (`App::list`) takes the place of the folder; its `stop` flag ends the reading when it is dropped (another search, another page). `App::from` is the snapshot the selection comes from: the buttons, `origins` and the label of a restore use it.

## Browsing (`list(dir, locked)`)

Entries of one folder of a snapshot, folders first then files, by lower-cased name; `.plume-backup.json` hidden; links and junctions are not listed (never opened or restored). Double-click or Enter enters a folder; Backspace or the Up button goes up; breadcrumbs jump. Names from the destination are displayed through `shown`, which turns control characters and the bidirectional controls (U+061C, U+200E, U+200F, U+202A–U+202E, U+2066–U+2069) into `�`.

## Where things go back

- `origins(snapshot, plan_sources)`: for each `[key, path]` of the snapshot's meta, keep it only if `key` is a single plain name, not a duplicate, and `path` equals (lower case, `\`, no trailing separator) one of the plan's **current** sources on this PC; the place used is the plan's own path, never the text of the meta. A folder whose source is not one of them can only be restored with "Restore to...".
- `place(origins, rel)`: first component of `rel` → the source path, the rest appended.
- `restore_target(rel, Target::Folder(d))` = `d\<last name of rel>`; `Target::Original` → `place`.
- `plain(rel)`: non-empty and only normal components (no drive, root, `.` or `..`).

The view shows "Its place: <path>" or explains that only "Restore to..." can put it back.

## `restore(snapshot, rel, target, label, key, stop, progress)`

`key`: of an encrypted snapshot ([internals-encryption.md](internals-encryption.md)); without the right one, `Fail::Locked`.

The snapshot is held in `IN_USE` meanwhile: no run removes it.

1. `rel` must be `plain`; target must resolve.
2. No link anywhere on the way from the snapshot root to the item (`no_link` for each component); the item must exist.
3. Folder: every folder under it (and itself) is created at the target if missing, hidden if the saved one is (empty folders come back too).
4. Each file (`walk`: links skipped, the root meta skipped; a folder that cannot be read is one entry of `errors`): if a file exists at the destination: identical (`same`, attribute not compared) → counted `same`, left alone; different → the new copy is first written whole next to it, then the file there is renamed to `aside_name` = `<stem> (before restore <label>)<.ext>` (then ` (before restore <label> 2)`..., the stem shortened so the name fits 255 units); and the new one takes its name (`put_in_place`; if that fails the old one gets its name back). A folder in the way or a failed rename → error, file skipped, the file there untouched. Date and hidden attribute are kept.
5. Returns `Restored { files, same, kept, to, errors }`. The backup itself is only read.

In the window, `label` = `sys::stamp(snapshot time)`, so the kept file is named after the date of the backup being restored. The restore runs on a thread; the window shows its progress and a Stop button. What could not be put back is kept in `App::not_back` and shown in the dialog of the files left out, until it is closed. Stopped, what is already restored stays, the file under way leaves nothing.

## Previous versions of a file of the PC

`plan_of(plans, path)` finds the plan that copies `path`, `locate(snaps, sources, path)` the newest snapshot that holds it and its place there. `--versions "<path>"` (Plume FEx) opens the restore view on it with its other versions: `App::show_versions`, answered through `want_path` once the destination is read.

## Tests

`the_backups_of_another_pc_are_found_and_restored`, `a_version_being_restored_is_not_removed_by_a_run`, `a_restore_that_fails_leaves_the_file_in_place`, `a_restore_says_how_far_it_is_and_stops_when_asked`, `a_file_of_the_pc_is_found_in_the_backups`, `restore_to_its_place_keeps_what_is_there`, `restore_elsewhere`, `browsing_a_snapshot`, `what_changed_and_where_a_file_is`, `an_older_version_has_no_counts`, `a_tampered_store_cannot_choose_where_a_restore_writes`, `a_junction_planted_in_a_snapshot_is_neither_read_nor_followed`, `a_store_made_by_1_7_0_restores_as_before`, `a_long_name_is_backed_up_and_restored`, `a_restored_folder_has_its_empty_folders`, `a_restore_never_writes_to_the_backup`, `hidden_files_and_folders_stay_hidden` (all in `src/engine.rs`).
