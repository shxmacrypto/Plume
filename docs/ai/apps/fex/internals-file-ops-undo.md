# fex: file operations, clipboard, drag and drop, undo

Read this when you change rename, delete, copy, cut, paste, new folder, moves by drag and drop, or Ctrl+Z (`src/app/actions.rs`, `src/app/transfer.rs`, `src/app/undo.rs`, `src/shell/ops.rs`, `src/shell/undo.rs`, `src/shell/menu.rs`, `src/shell/dnd.rs`).

## Principle

The Windows shell does the work, so dialogs (conflicts, elevation, progress), the Recycle Bin and Explorer's own undo behave as in Explorer:

- verbs `copy`, `cut`, `delete`, `paste`, `properties` → `menu::invoke` (`IContextMenu::InvokeCommand` with the verb; `CMIC_MASK_SHIFT_DOWN` when Shift is held, which makes `delete` permanent);
- rename, move, copy, recycle → `IFileOperation` with `FOF_ALLOWUNDO | FOFX_SHOWELEVATIONPROMPT` (`ops::rename`, `shell::undo::move_items`, `shell::undo::recycle`, `transfer::copy_items`); `GetAnyOperationsAborted` counts as failure.

Anything that can open a dialog runs after the current event (`App::later` / `Cx::after`), then comes back with `with_app`.

`menu::ui_object` builds the shell object for a list of paths: fast path when all share one folder (bind the folder once, parse each name; comment: full-path parsing took over two minutes for 30,000 items); if that fails, each path is parsed from the desktop (`SHParseDisplayName`, then `SHBindToParent`). Items of several folders (`menu::mixed`: parents compared case-insensitively, final separator ignored; a selection of search results) get only an `IDataObject`, from an `IShellItemArray` of their absolute ID lists (`BHID_DataObject`); Windows has no context menu for them, so `ui_object` returns None for any other interface. `menu::invoke` then works through `invoke_mixed`: `delete` → `shell::undo::delete` (`IFileOperation`: Recycle Bin, or for good with Shift and Windows' confirmation), `copy`/`cut` → the data object with "Preferred DropEffect" (1 or 2) put on the clipboard (`OleSetClipboard`, `OleFlushClipboard`), `properties` → `SHMultiFileProperties`. Dragging such items out of the window uses the same data object. Above `BIG` = 1,000 items, menus ask only Windows' own verbs (`CMF_DEFAULTONLY`; comment: shell extensions made a 30,000-item menu take over 40 s).

## Operations

| Action | Code | Notes |
|---|---|---|
| Rename (F2, menu) | `start_rename` → field over the name, stem selected (extension hidden when `hide_ext`) → `commit_rename` | `EditKind::Rename` holds the full path of the item (search results repeat names) and the hidden extension. `ops::valid_name`: not empty, not `.`/`..`, none of `\ / : * ? " < > \|` nor control chars, no trailing dot or space. Toast `invalid_name` otherwise. On success, Undo `Rename`, except when another item had that name just before (`undo::name_taken`, `rename_record`): Windows then merged, replaced or numbered, and the new name may not be this item |
| Rename several (F2 on a selection) | `ask_names` → `names::Batch` (plan of new names, problems `Taken` / `Bad`) → `names_go` | `names::run` on a thread: `MoveFileExW` without the replace flag, a temporary name when items take each other's names, everything put back at the first refusal. Undo `Names` |
| Paste a picture (Ctrl+V, no file in the clipboard) | `paste_picture` | `clip_image::read` (format PNG, else CF_DIB as a BMP), `clip_image::save` (new file only, PNG by WIC); undone like a pasted copy |
| New folder (Ctrl+Shift+N) | `new_folder` → `ops::new_folder` | `std::fs::create_dir` at `ops::free_name` (`New folder`, `New folder (2)`...), then rename field opens. Undo `NewFolder` |
| Delete / Shift+Delete | `verb("delete", shift)` | recycle / permanent by the shell. After it returns, the paths that no longer exist and have a new record in the Recycle Bin (`remember_binned`, `shell::undo::binned`) become Undo `Recycled { paths, since }` (not for Shift). What went for good (USB stick, network folder, too big for the bin) is neither announced nor recorded |
| Shell menu "Delete" | `row_menu`, `Picked::Done("delete")` | same Undo record unless the extended menu (Shift+right-click) was used. For items of several folders the menu holds only our entries plus Delete (`cmd::DELETE`) and Properties, handled through `verb` |
| Copy, Cut (Ctrl+C, Ctrl+X) | `verb("copy" / "cut")` | shell puts files and "Preferred DropEffect" on the clipboard |
| Copy as path (Ctrl+Shift+C) | `copy_paths` → `ops::paths_text` | each path in quotes, CRLF-separated, `CF_UNICODETEXT` |
| Paste (Ctrl+V) | `paste` | before: `clipboard_files` (CF_HDROP) and `clipboard_cut` (DropEffect & 2); planned targets = names not yet in the folder and not from the same folder. After the shell paste: `paste_record` keeps only targets that now exist → Undo `Pasted { moved, items }` |
| Properties (Alt+Enter) | `verb("properties")`, or of the open folder when nothing is selected | |
| Open terminal here | `shell::open_terminal` | `wt.exe -d .` with the folder as working directory (the path never goes on the command line: Windows Terminal splits on `;`), else `powershell.exe` in that folder |
| Open | `open_row` | folder: navigate; `.lnk` to a folder: navigate to its target; file: `ShellExecuteW("open")` with its folder as working directory |

Several selected items with Enter: folders open in new tabs, files with their application, at most 20 (`open_selection`).

## Drag and drop

Inside the window (`src/app/transfer.rs`): pressing on a name and moving more than 4 px starts `Drag::Files`. Targets (`target_at`): a folder row, the list background (the open folder), a side bar folder, a category header (`Target::Category`: folders added to it, nothing moves), a tab, a breadcrumb, a mini panel or its rows and breadcrumbs, a server tab (`Target::Remote`: upload). Refused: dropping into the items' own folder, or a folder into itself. Copy or move (`wants_copy`): Ctrl copies, Shift moves, else move on the same drive (path prefix compared case-insensitively) and copy across drives. The label under the pointer says which. Drop → `transfer`: move with `move_items`, copy with `copy_items`; afterwards the targets that did not exist before and exist now (and, for a move, whose source is gone) become Undo `Pasted`.

Leaving the window hands the drag to Windows: `dnd::drag` → `SHDoDragDrop` with copy, move and link allowed (with `test-hook` it is only recorded in `LAST_DRAG`).

From other programs (`dnd::Target`, an `IDropTarget` on the window): for each pointer position the app says which folder is under it (`App::drop_at`; categories excluded); the shell's own drop target of that folder decides copy/move/link and does the work, so the right-button drop menu is Explorer's. If the current tab shows a server, the files are uploaded instead (`App::remote_drop`) with a copy effect. After a drop, `check_now` refreshes.

## Undo (Ctrl+Z, background menu "Undo")

Stack `App::undo`, newest last, at most `KEEP` = 50. `undo_last` pops one and runs it after the event:

| Record | Undo | Condition |
|---|---|---|
| `Rename { now, old_name }` | shell rename back | `now` still exists |
| `Names(items)` | `names::run` back to the old names | all or nothing |
| `NewFolder(dir)` | `std::fs::remove_dir` | only if still empty (nothing put in it since is lost) |
| `Pasted { moved: false, items }` | send the pasted copies that still exist to the Recycle Bin | |
| `Pasted { moved: true, items }` | move each back to its old folder and name | target exists and source does not |
| `Recycled { paths, since }` | `shell::undo::restore` | all must come back |

Toast `undone` or `undo_failed`; empty stack → `nothing_to_undo`. Permanent deletes are never recorded.

Restoring from the Recycle Bin (`shell::undo::restore`): for each original path that does not exist and whose parent folder exists, read every `$I...` file of the readable folders under `<drive>\$Recycle.Bin` (or `PLUME_FEX_RECYCLE_ROOT`), `read_info` (version 2: u64 version, u64 size, u64 deletion FILETIME at offset 16, u32 length at 24, UTF-16 path at 28; version 1: 260-char path at 24), choose the newest record for that path with time >= `since`, rename its `$R...` twin to the original path and delete the `$I` file. `since` = the time just before the delete minus 2 s (`filetime_now`), so an older copy of the same path, deleted earlier, is never brought back in place of today's.
