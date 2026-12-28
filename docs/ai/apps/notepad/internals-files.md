# apps/notepad: saving files, session, backups of unsaved text, changes on disk

Read this when you change how a document is written, how open tabs and unsaved text survive a close or a crash, or how changes made by other programs are detected.

Code: `src/store.rs`, file handling in `src/ui/mod.rs` (`App::save_tab`, `App::restore`, `App::flush`, `App::check_disk`).

## Writing a user's document (`store::save_file`)

1. A temp file beside the target: `~<name>.<pid>-<n>.plume-tmp` (`n` 0..99, `create_new`).
2. Bytes written, `sync_all` (on disk before anything else). Failure → temp removed, error, original untouched.
3. The temp takes the original's place with `ReplaceFileW` (keeps attributes, permissions, creation date; the old file goes to `~<name>.<pid>-<n>.plume-old`, then deleted). If Windows moved the original away but could not put the new one in place (ERROR_UNABLE_TO_MOVE_REPLACEMENT_2), the original is renamed back. A new file: plain rename.
4. Last resort when no temp can be made beside it or the replace failed (file held open without delete sharing, folder without create rights): write in place (`truncate(false)`, write, `set_len`, `sync_all`). Also the way for a file with several names (hard links) or reached through a symbolic link: replacing it would leave the other names with the old text. The temp file is still made first: it proves there is room.
Tests: `failed_save_keeps_the_original`, `save_replaces_and_falls_back`, `a_file_with_two_names_stays_one_file`.

## `App::save_tab(i, force_ansi, then_close)`

- No path → "Save as" dialog (`plume_ui::dialogs::save_as`, filters "Text files" `*.txt`, "All files" `*.*`, default name the current one or `Untitled.txt`).
- `App::on_disk` compares the file's `Stamp { len, time }` (size, modification time in 100 ns since 1970, `store::stamp`) with the one recorded when the tab read or wrote it: `Changed` → `DialogKind::Changed` ("Save mine" red, "Cancel", "Reload" = the file's text comes back and the person's goes to a new unsaved tab, `App::reload_keep_mine`); `Gone` → `DialogKind::Gone` ("Cancel", "Save" makes it again). A tab opened on a file that was not there (`Tab.fresh`) → `Changed` if one is there now. No stamp known (old session) → no question.
- ANSI characters that do not fit → `DialogKind::Ansi`; file read with invalid bytes → `DialogKind::Lossy` (see [internals-codec.md](internals-codec.md)).
- Success: `mark_saved`, new stamp, `lossy = false`, backup removed, session refresh; `then_close` removes the tab.
- "Save all" (… menu, `App::go_on_saving_all`) saves every dirty tab that has a path, one after the other; when one asks a question, the next ones wait for the answer (any button or Escape) and then go on. `App.save_all` holds the ids already done.
- `App::save_to(i, path)` (after Save as): new path, `number = 0`, `disk = None` (Windows already asked before replacing), `lossy` cleared when the path differs. What the tab was before is kept in `App.renamed` (`App::remember`) and put back when nothing was written in the end (error, "Cancel", Escape: `App::settle_name`; the program ending on a question: `App::leave_question`). The answers "Save mine", "Save" (file gone) and "Save anyway" (invalid bytes) go the same way; a tab read again from its file (`App::reload`) has nothing to put back.

## Data folder

`store::dir()` = `PLUME_NOTEPAD_DIR`, else `%LOCALAPPDATA%\Plume\Notepad`. One process has it at a time (`store::hold`); a second one (elevated beside ordinary, see [architecture.md](architecture.md)) uses `<dir>\second` for its session, tabs and pads (settings are read from the main folder at start; later setting writes go to `second`). At the next start alone, `store::adopt` brings its unsaved tabs and pads into the main folder, under new numbers, and a toast says so. Tests: `two_at_once_have_each_their_folder`, `nothing_is_taken_from_the_second_folder_when_the_disk_is_full`.

`store::write_atomic(path, bytes)`: `<path with extension tmp>` written, `sync_all`, renamed over (for settings.json, session.json, pads.json, tab backups). A failed flush leaves the old file and removes the temp (test `write_atomic_flushes_before_the_rename`).

## Session (`session.json`, `Session { tabs: Vec<TabInfo>, active }`)

`TabInfo { id, path, enc, eol, caret: (line, byte col), top: (line, row), unsaved, number, no_bom, disk: Option<Stamp>, fresh, lossy, away }`. Written by `App::flush` when it changed: tabs that have a path, or text, or changes, plus `held` ones. `unsaved` = dirty or no path. `lossy` (dirty tabs only) = `Tab.lossy`, so that saving still asks after a restart.

### Unsaved text: `tabs\<id>.txt`

UTF-8 text of a tab that is dirty, or has no path and is not empty. Written by `App::flush` when the doc version changed since the last backup (`Tab.backed`); removed when the tab is clean, saved or closed (`store::drop_backup`). `App::flush` runs on the `SAVE` timer (armed 1.5 s after the first change, not pushed back by further typing: `Shared::arm_save`; later for a text over 1 MB slow to write, `App.slow`, `model::save_delay`, `model::save_in`), when the window loses focus, on close, at the end of the session, and before hiding the window.

`flush` answers false when such a text, the list that names it, or the pads could not be written. Then: a toast once and a new try every 5 s (`App::keep_texts`); closing, quitting and Windows shutting down stop at a question (`App::may_end`, `DialogKind::Unkept`).

### Restore at start (`App::restore`)

- `store::open_session`: missing file → empty, or, when there are backups, `lost` as below; unreadable or unparsable → moved aside to `session.json.bad` (`.bad2`…, `keep_aside`), `lost = true`, every backup id becomes an orphan tab. Reads retry 5 × 150 ms (`read_patiently`) for files held by an antivirus or sync program.
- For each `TabInfo`: the file is read again; a saved tab whose encoding was chosen by "Reopen as" is decoded that way if the file's stamp is unchanged; saved tabs take the encoding/eol/BOM found now; unsaved tabs keep the remembered ones and their backup text (else the file's text). An unsaved tab whose backup exists but cannot be read is kept in `App.held` (listed in the next session as is, its id reserved, its backup never swept). A saved tab whose file is gone (`store::there` = `No`) is dropped; one that cannot be read now (`Unknown`: drive or server not there; each asked once, 3 s at most) is kept in `App.held` with `away` one more, up to `AWAY_MAX`, and a toast says so.
- Orphan backups (session lost) come back as `Untitled n` unsaved tabs (one that cannot be read goes to `App.held`), and a new `session.json` is written 1.5 s later; a toast says `"Your list of open tabs couldn't be read. Unsaved texts were reopened."`.
- `store::end_restore` deletes backups no tab uses, except when the session was lost.
- No tab → one new tab.

## Changes made by other programs

`App::check_disk` runs whenever the window becomes active: the files of the clean tabs are looked at on a thread, one per drive or server (`App.looking`: those not answered yet), and every tab whose file stamp changed, if it is still clean, is reloaded (`App::reload_changed`, `App::reload`; only the lines that differ go in the undo history, `Doc::set_text`). Dirty tabs are left alone (saving will ask). Lossy reloads show the toast.

## Size limit

`MAX_FILE = 512 << 20`: bigger files are refused (`"The file is too big (more than 512 MB)"`); a folder → `"This is a folder"`. A path that does not exist (`store::there` = `No`; a drive or server not there is an error) opens an empty tab and is created on save (`"{name} will be created when you save"`).

## Today page

After a session write, `plume_ui::today::publish(dir, …)` with `Kind::NotepadUnsaved` and the number of unsaved tabs (a count only, never text).
