# apps/clean: window, controls, keys

Read this when you add a control, a page, a menu or a dialog, or change keyboard and mouse handling.

## Frame

Sidebar with the pages (Drives, Map, Cleanup, Settings) and the drives' free space; caption buttons. Controls are drawn by plume-ui's `parts` ([parts.md](../../crates/plume-ui/parts.md)); `App::button`, `hit` (cut to the list being drawn, `App.sight`) and `bar` register the clicks. No hit and y < `TITLE_H` = caption (drag) unless a dialog is open. Rows of the map's list `ROW_H` = 40, of the review `REVIEW_ROW` = 46. Palette `Pal` (lime accent `LIME`; `skin`: the `Theme` it comes from).

## Hits (`enum Hit`, `src/ui/mod.rs`)

Navigation `Tab(View)`; Drives `ScanDrive(i)`, `ScanFolder`, `OpenMap`; Map `Up`, `Crumb(id)`, `Block(id)`, `Row(i)`, `Mode(ListMode)`, `Sort(Order)`, `Explorer`, `Fex`, `Rescan`, `CancelScan`; Cleanup `Tick(i)`, `Review(i)`, `FindDupes`, `CancelDupes`, `Elevate`, `Refresh`, `Clean`, `GoScan`, `DismissResult`, `TickSafe`, `EmptyBin`; review `ReviewRow(k)`, `ReviewAll(bool)`, `KeepOldest`, `ReviewDone`; settings `Choice(key, i)` (`theme`, `lang`, `old_days`, `large_mb`, `dup_mb`), `Toggle("recycle")`, `LangMenu`, `Again(i)` (never suggested); shared `MenuItem(i)`, `ModalOk`, `ModalCancel`, `Toast`, `Bar(which)` (scroll bars). A click = press and release on the same hit (`act`).

## Mouse

- Double-click: `Row` of a folder enters it, of a file shows it in Explorer; `Block` of a file shows it in Explorer.
- Right-click: `Row`/`Block` → `node_menu` (Open here / Open, Show in Explorer, Open in Plume FEx, Copy path, Never suggest it or Suggest again, Send to the Recycle Bin…); `ReviewRow` → `item_menu` (Open, Show in Explorer, Copy path, Never suggest it, Never suggest its folder); elsewhere closes the menu.
- Mouse back button: up one folder.
- Wheel: 3 rows (120 px) per notch in the list under the mouse (review list, map list, cleanup cards).
- A click outside an open menu only closes it.

## Keyboard (`App::key`)

| Key | Does |
|---|---|
| Esc | closes the dialog, else the menu, else the review page |
| Backspace, Alt+Left | Map: up one folder |
| F5 | Map: rescan; Cleanup: measure again; Drives: reread drives |
| Enter | dialog OK (with a dialog open, only Enter and Esc do something); in a menu, choose the highlighted item |
| Up, Down, Home, End | move in an open menu |
| Up, Down, Page Up, Page Down, Home, End | Map: move in the list; review: move the current row (`list_step`) |
| Enter | Map: enters the folder chosen, shows a file in Explorer |
| Del | Map: sends the row chosen to the Recycle Bin (asks first) |
| Space, Enter | review: tick the current row |
| Menu key | Map, review: the menu of the row chosen |
| Ctrl+1 / 2 / 3 | Drives / Map / Cleanup |
| Ctrl+, | Settings |

## Menus and dialogs

`Menu { x, y, items: Vec<(label, MenuAct)>, checked, hi }`; `MenuAct`: `Enter`, `Open`, `Explorer`, `Fex`, `Copy`, `Never(path)`, `Again(path)`, `Bin(node)`, `Lang(code)`. Language menu opens under its button with the current choice ticked.
`Modal::Confirm` ("Clean now?", `confirm_lines`, button "Clean") `Modal::Elevate` ("Restart as administrator?", button "Restart") and `Modal::Bin(Chosen)` ("Send to the Recycle Bin?", button "Send"); lines wrap rather than being cut. Under a dialog, the page does not answer.

## Toast

Bottom message, hidden after 4 s (checked by the 100 ms timer) or on click.

## Outside programs

Open = `Window::open` (file with its app, folder in Explorer); Show in Explorer = `plume_ui::folder::show`; Plume FEx = `plume-fex.exe` from `plume_update::install_dir()` or next to this exe, with the folder (a file's parent) as argument. In test-hook builds none of these run; the action is written to the `log` of `state`.
