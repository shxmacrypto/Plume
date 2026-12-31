# fex: invariants, decisions, traps

Read this before changing Plume FEx: rules that are easy to break and decisions that look odd.

## Invariants

0. **Items of several folders are never named by their bare names inside one folder**: `menu::ui_object` gives them only a data object built from absolute ID lists; verbs go through `invoke_mixed`. Keep `menu::mixed` in front of any new use of shell objects.
1. **Never touch `App` from a worker.** Post a closure with `Sender::send` and downcast to `App` there.
2. **Every async result checks `tab.id` and `generation`.** Loads and searches bump the generation and replace the cancel flag; a late result must be dropped. Same for mini panels and the preview (`Preview::generation`).
3. **Anything that may show a dialog or a menu runs in `Cx::after` / `App::later`.** Menus (`TrackPopupMenuEx`), shell verbs and `IFileOperation` block and pump messages.
4. **A test profile must never reach the real registry**: `Classes::user` returns `None` when `PLUME_FEX_PROFILE` is set without `PLUME_FEX_CLASSES_ROOT`; keep using `Classes::user` for any new registry write.
5. **Text sent to `sftp.exe` must go through `Server::parse` and `quote`.** Addresses are restricted to letters, digits and a few signs; paths with `"`, `\` or control characters are refused.
6. **Files from a server are marked with `Zone.Identifier` before opening**, and code-running types ask first (`runs_code`).
7. **Undo records only what an operation really made** (`paste_record`, `transfer`, `rename_record`, `binned`), checked after it ran; never record a planned target.
8. **Nothing half made keeps its final name**: archives, extractions and transfers work under a provisional name and end with a rename that never overwrites (`ops::move_new`).
9. **The window closes through `ask_close`** (hook of `jobs::watch_close`): a menu of Windows replaces the hook while it is open, `menu.rs` puts it back.
10. **Settings are written through `settings.json.tmp` then renamed.** Keep it for new settings.

11. **Search results repeat names**: find a row again by its full path (`Restore::paths`, `Tab::reselect`, `EditKind::Rename::path`), never by its bare name (`row_of`). Folders and servers go by name.
12. **No question to the disk on the window's thread** for a path that may be on a server (`is_dir`, `exists`): one that is switched off takes a long time to say so. Ask on a thread and drop the answer if `Tab::went` moved.
13. **One background read at a time** for a tab or a panel (`Quiet::start`, `Quiet::end`): whoever cancels a silent read or drops its answer must call `end`, or the folder is never looked at again.
14. **NTFS folder ids are unique on their volume only**: always ask the index with the root (`Index::dir_by_id`).
15. **A file opened from a server is a copy a person may have saved into**: replace or remove it only through `copies`, which knows whether it changed.

16. **The field of a rename is a window laid over the list**: `rename_place` puts it back on its item after each paint. Anything that moves rows needs nothing more; never store its place elsewhere.
17. **What documents contain comes from anybody** (`shell/documents.rs`): bounded in size and time. PDF text comes from Windows' own component, asked by its class id, never through the registry entry of `.pdf` (that would load another program's reader into this one).

## Decisions and their source

| Decision | Source |
|---|---|
| The shell does file operations (dialogs, Recycle Bin, Explorer undo) | module comments of `src/shell/ops.rs`, `src/app/actions.rs` |
| No handle kept on the open folder; polling with a listing hash | comment on `App::poll` (you can rename, delete or eject) |
| Poll interval = 100 × listing time, 0.5 s–60 s (2 s minimum when inactive) | code in `App::poll` |
| Over 1,000 items, context menu without third-party entries | comment on `BIG` (40 s freeze for 30,000 items) |
| Same-folder fast path for shell objects | comment in `ui_object` (two minutes for 30,000 items otherwise) |
| Terminal path given as working directory, not argument | comment on `terminal_command` (Windows Terminal splits on `;`) |
| Win+E watcher with a keyboard hook | module comment of `src/shell/hotkey.rs` (Windows 11 25H2 ignores the registry command) |
| Key 0xE8 sent before swallowing E | same comment (Start menu would open on Win release) |
| Empty `DelegateExecute` on the Win+E command | comment in `Classes::make_default` |
| `explorer_backup` kept with `get_or_insert` | comment in `windows_integration` (an earlier backup is the original state) |
| Index service at below-normal priority | comment in `search::service` |
| Index saved at most every 15 min | comment: the journal catches up at the next open |
| Index leaves memory after 90 s idle | module comment of `src/app/search.rs` |
| A search scoped to a folder unknown to the index gives nothing | comment in `search::find` (rather than the whole disk) |
| `sftp.exe` answers pushed out with `help` | module comment of `src/shell/sftp.rs` (4 KiB output blocks on Windows) |
| Downloads always get a free name | comment on `download_targets` (`sftp.exe` overwrites or merges) |
| Extract here goes through a temporary folder and replaces only what the user said | comments on `extract_here`, `merge` |
| Undo of a Recycle Bin delete only takes copies newer than the delete | comment on `shell::undo::restore` |
| New folder undo only if empty | comment in `undo_last` |
| `sort` default newest first and folders kept on top for dates | `Settings::load` default and fex-core `sort_by` comment |

## Windows quirks handled

- Dark native menus need undocumented uxtheme ordinals 135/136 (absent on very old Windows 10: skipped).
- `TrackPopupMenuEx` needs `SetForegroundWindow` before and `WM_NULL` after, or the menu does not close on an outside click.
- "Open with" and "Send to" submenus need `IContextMenu2/3::HandleMenuMsg` forwarded during the menu (`Window::set_hook`).
- Recycle Bin `$I` file versions 1 (Vista–8.1) and 2 (10–11).
- `ssh` without a console asks through `SSH_ASKPASS`; `SSH_ASKPASS_REQUIRE=force` and a `DISPLAY` value are needed.
- Win32 error 535 (pipe already connected) counts as connected in the askpass server.

## Looks wrong but is right

- `Tab::row_of` tries an exact name, then a case-insensitive one.
- `sort_items` drops folders-first when sorting by size with folder sizes shown, so folders take their place among files.
- `on_loaded` ignores a silent result while the user drags or renames; the next poll catches up.
- Search results never include drive roots (`search::search` filters `NO_PARENT`), but `Found::total` still counts them.
- The `nopath:` prefix does not undo the "Match path" option (fex-core treats it as a no-op).
- `--unregister` returns 0 even when the registry is not reachable.

## Disagreements between docs and code

None known.
