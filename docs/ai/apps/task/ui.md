# apps/task: window, controls, keys

Read this when you add a control, page, menu or dialog, or change mouse and keyboard handling.

## Frame

Sidebar `SIDEBAR_W` = 224, list rows `ROW_H` = 40. No hit and y < 44 = caption unless a dialog is open. Accent `ACCENT` 0xa855f7 (purple) unless Plume Suite's Appearance picked another; graph hues blue (theme's base accent) and teal (0x40c8e0 dark / 0x0e8fa8 light); `heat` = orange tint. Paint order: page, sidebar, caption, menu, dialog, toast, then the one text field (`place_edit`: the search box or the line of "Run new task", a native edit placed over the drawn box while `edit_for` says so).

## Hits (`enum Hit`)

`Nav(Page)`, `SummaryShow`, `SearchBox`, `SearchClear`, `Resume`, `EndTask`, `Details`, `RunTask`, `RunField`, `RunBrowse`, `RunAdmin`, `Header(Col)`, `Row(i)`, `Chevron(i)`, `MenuItem(i)`, `ModalOk`, `ModalCancel`, `ModalAlt` (Open file location in Details), `Elevate`, `Toast`, `StartToggle(i)`, `StartRow(i)`, `StartRefresh`, `Choice(key, i)` (`lang` opens the language menu, `theme`, `speed`), `Toggle("sections")`, `Scrollbar`, `Inert` (under a dialog), caption `Min`/`Max`/`Close`. Rows react on mouse down (selection, double-click); other hits on release over the same hit.

## Mouse

Left on a row: select (double: expand or details). Right on a row: select + row menu. Wheel: 3 rows per notch (not while a dialog is open; closes a menu). Scrollbar drag. A click outside an open menu only closes it.

## Keyboard (`App::key`)

| Key | Does |
|---|---|
| Esc | closes the dialog, else the menu; in the search box: clears it and leaves it |
| Enter | dialog OK; Apps: Details; in the search box (or Down): go to the list, select the first row |
| Delete | Apps: End task dialog |
| Up / Down | Apps: previous / next row (sections skipped) |
| Left / Right | Apps: collapse / expand the selected program |
| Ctrl+F | Apps page, focus the search |
| Ctrl+N | Run new task |
| Ctrl+1..4 | Apps, Performance, Startup apps, Settings |
| F5 | read again now (wakes the sampler) |

## Dialogs (`enum Modal`)

`End { name, targets }` (see [internals-end-task.md](internals-end-task.md)), `Explorer(list)` (restart the desktop), `Run { admin }` (Run new task), `Details { title, fields, path }` (Open file location when `path`), `Admin` (a startup entry refused: restart as administrator). Enter = OK, Esc = close.

## Menus

`Menu { x, y, items: Vec<(label, MenuAct)> }`; `MenuAct`: `End`, `Location`, `Details`, `Expand`, `Lang(code)`. End task is drawn red; in the language list the current one is checked.

## Toast

Bottom message, 4.5 s (`TOAST` timer id 2), click hides it.

## Graphs (`src/ui/draw.rs`)

`graph(c, rect, values, slots, max, color, fill)`: Direct2D path of the last values, newest on the right, filled underneath; a shorter history starts further right. `text` draws any size/weight; `pixels` draws icons from BGRA kept by the canvas under their key.
