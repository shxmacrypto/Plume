# fex: interface (layout, input, menus, painting)

Read this when you change what is drawn, a key, a mouse gesture, a menu entry or a dialog of Plume FEx (`src/app/view.rs`, `src/app/mod.rs`, `src/app/actions.rs`, `src/app/side.rs`, `src/app/panel.rs`, `src/app/sheet.rs`, `src/app/thumbs.rs`, `src/app/preview.rs`).

## Painting and hits

Hand-drawn with plume-ui (Direct2D, DirectWrite); buttons, fields, choices, sidebar entries, rows, dialogs, messages and scroll bars are the shared controls ([parts](../../crates/plume-ui/parts.md)), what FEx draws itself (tabs, breadcrumbs, column headers, categories) is declared with `c.note`. The order of painting is the order of Tab: toolbar, side bar, list, preview, status bar. Measures: `app::m` (title 44, toolbar 46, status bar 32, side bar rows 30). `App::paint_all` redraws everything from state every frame and registers clickable rectangles in `App::hits` (`Hits<Id>`); input is resolved with `App::hit` (a hit on `Id::List` becomes `Id::Row(r)` via `row_at`). Layout (`App::layout`) is recomputed each frame into `Lay`. Window chrome: `Handler::area` reports `Id::Max` as the maximise button (Windows 11 snap layouts), tabs and window buttons as controls, the rest of the title band as caption.

Layout from top: title band with tabs (`Id::Tab`, `Id::TabClose`, `Id::NewTab`, update button `Id::Update` when a newer suite exists, `Id::Min`/`Max`/`Close`); toolbar: Back, Forward, Up, Refresh, address field with breadcrumbs (`Id::Crumb`, `Id::Address`), search field (26 % of the width, 170..340 px, hidden below 560 px), preview pane button (`Id::PaneBtn`), View button (`Id::ViewMenu`), `…` (`Id::More`); body: side bar (hidden below 520 px; `nav_w`), list with column header (`m::HEADER_H`; none in icon view), "Search in" band (48 px) above search results, preview pane on the right (34 % of the rest, 272..480 px, only if at least 640 px remain); status bar.

Tabs get narrower down to `m::TAB_MIN_W`, then their row scrolls (`tab_scroll`, `tab_max`, `tab_row`): the wheel over it moves it, and it follows the active tab when that one or the room changes. `Id::Tab` answers only where the row shows it.

Columns (`App::columns`): Folder: Date, Type, Size; This PC: Used (210, a bar and a percent, orange from 90 %, red from 95 %), Free space (110), Total size (110), Type (150); search results: Folder (`col_folder` or 34 % clamped 120..460), Date, Size. When space is short (name under 190 px) columns drop in this order: Type, Used, Free, Date, Total, Folder, Size. Dragging a column's left edge resizes it (60..900); double-click on the edge restores the default.

Row height `ROW_H` = 28, top margin `LIST_TOP` = 4, padding `PAD` = 8.

Status bar (`paint_status`): on the left the item count (searches: "First N of M results" and the time taken), the selection in a pill (count, and size when every selected folder has a known one); on the right the background job with its progress and a Cancel button (an animated line under the toolbar shows a job, or a load slower than 150 ms), else the index progress ("Preparing instant search..."), else the free space of the drive.

Messages (`App::toast`, 4.5 s, `TIMER_TOAST`): `toast_undo` adds an Undo button (`Id::ToastUndo`); `App::remember` shows it by itself for what goes to the Recycle Bin.

Searched words are marked in the names (`mark.rs`: `terms` reads the query, `ranges` finds the pieces, as names are compared). With folder sizes on and measured (`Tab::biggest`, computed once per listing), the Size column shows each item's part of the biggest one as a bar.

An empty list says why and offers what helps (`paint_empty`): New folder and Paste, Search everywhere, Clear filters, Refresh after an error.

## Views

- Details: rows with icon (generic by extension at once, exact icon from the shell for `has_own_icon` types: exe, lnk, ico, cur, ani, scr, url, appref-ms, msc, cpl, and read-only or system folders, asked for visible rows only), name, columns. Shortcut overlay on `.lnk`/`.url`. Hidden items dimmed. Smooth scrolling of `Tab::scroll` towards `Tab::target` (exponential, rate 22 per second).
- Icons (`thumbs.rs`, `SIZES`): extra large 280 × 304 tiles (thumbnail box 256, shell size 512), large 136 × 152 (104, 208), medium 100 × 102 (56, 112), small 220 × 28 rows with 16 px icons. Thumbnails come from the shell on a thread, cached up to `KEEP_BYTES` = 128 MiB of pixels, newest kept, each with the date (seconds) and size of its file (`Stamp`): when they change it is asked for again, a failed one too, and the old picture stays until the new one is there.
- Preview pane (`preview.rs`): content on top, then the name, Open / quick look / copy path, and the facts (`preview_facts`: dimensions, dates, folder of a search result); nothing or several items selected: a summary. For the focused item of a folder or search (not This PC, not servers). Pictures (jpg jpeg jfif png gif bmp ico tif tiff webp heic dds) decoded with WIC, longest side at most 1,400 px; text: first 48 KiB, at most 160 lines of 220 characters, tabs as 4 spaces; refused as binary if a zero byte is in the first 8 KiB or more than 40 replacement characters in the first 4,000; folders: item count (at most 100,000 counted); else icon and details.
- Quick look (`paint_quick`, `App::quick`): the same content in a sheet over the window; Space opens and closes, arrows change item, Enter opens it, a click outside or Esc closes. Not on This PC nor servers.

## Keyboard (`App::key`, `App::key_more`, `App::edit_key`)

| Keys | Action |
|---|---|
| Alt+Left, Alt+Right, Alt+Up, Backspace | back, forward, parent (the folder left is selected), back |
| F5, Ctrl+R | refresh (also re-reads places and mini panels) |
| Ctrl+T, Ctrl+Shift+T | new tab on This PC, new tab on the same place |
| Ctrl+W, Ctrl+F4 | close tab (the last tab closes the window) |
| Ctrl+Tab, Ctrl+Shift+Tab | next, previous tab |
| Ctrl+Shift+Page Up / Page Down | move the tab left / right |
| Ctrl+1..8, Ctrl+9 | tab n, last tab |
| Ctrl+L, Alt+D, F4 | edit the address (F4 again closes it) |
| Ctrl+F, Ctrl+E, F3 | search field |
| Ctrl+A | select all |
| Ctrl+H | show/hide hidden items |
| Enter, Ctrl+Enter | open selection (Ctrl: folders in new tabs) |
| Esc | close the top mini panel; else clear the search text; else clear the selection |
| Up, Down, Home, End, Page Up/Down (+Shift extends, +Ctrl moves focus only); Left/Right in icon view | focus |
| Space | quick look of the focused item (a letter while a name is being typed) |
| Ctrl+Space | toggle the focused item |
| letters | type-ahead: jump to the next name starting with the typed text (1 s reset; a repeated letter cycles) |
| F2, Delete, Shift+Delete | rename (several items: the batch dialog), recycle, delete for good |
| Tab, Shift+Tab | next, previous control; the list is one stop |
| Ctrl+C, Ctrl+X, Ctrl+V, Ctrl+Shift+C | copy, cut, paste, copy as path |
| Ctrl+Shift+N | new folder |
| Ctrl+Z | undo |
| Alt+P | preview pane |
| Ctrl+Shift+1, 2, 3, 4, 6 | extra large, large, medium, small icons, details |
| Alt+Enter | properties |
| Menu key, Shift+F10 | context menu of the focused selected row, else of the background |

In text fields: address Enter → go (folder, file → its folder with it selected, `sftp://...`, a URL or `mailto:` → opened by Windows, `This PC`/`Ce PC` → This PC, else toast "not found"); search Enter or Down → select the first or focused result; Esc → clear the search; rename and category name: Enter or Tab commits, Esc cancels; clicking elsewhere or losing focus commits a rename.

## Mouse

| Gesture | Action |
|---|---|
| Click / Ctrl+click / Shift+click on a row | select / toggle / range |
| Double-click a row | open |
| Press on empty space or right of a name, move | lasso (Ctrl or Shift adds); auto-scroll when outside the list (`TIMER_LASSO`, 30 ms) |
| Press on a name, move > 4 px | drag files ([internals-file-ops-undo.md](internals-file-ops-undo.md)) |
| Middle click | tab: close; folder row, side bar row, breadcrumb: open in a new background tab |
| Mouse back / forward buttons | back / forward |
| Wheel | scroll 3 lines; Ctrl+wheel in the list: icon size up/down, past small → details |
| Drag a tab | reorder |
| Drag the side bar edge | width 140..min(480, window − 320) |
| Right-click | context menu (rows: Explorer's menu with ours on top) |
| Ctrl+right-click a folder (row, side bar, breadcrumb, mini panel row) | open a mini panel |
| Click a breadcrumb of the current folder | edit the address |

## Side bar (`src/app/side.rs`)

Rows (`NavKind`): top folders (Desktop, Downloads, Documents, Pictures, Music, Videos from known folders, then pinned folders) in `quick_order`; This PC and its drives (indented); Recent section (up to 8, gone folders hidden, collapsible); Categories section with each category (colour dot, collapsible) and its folders (gone ones dimmed, click shows a toast); visited servers. Dragging a row reorders top folders (dropping another folder there pins it), categories, and folders inside or into categories (`NavAction`). Menus: folder rows (open, new tab, mini panel, copy path, pin/unpin, properties, new category with it, add to category, remove from category or from recents), Recent title (clear, hide), category title (rename, colour, move up/down, delete), background (new category), servers (`remote_nav_menu`).

## Mini panels (`src/app/panel.rs`)

Floating cards over the side bar (width of the bar minus 14, 196..300 px; height 180 to 340, as its content needs), each with header, close button, own breadcrumb and list. Several can be open; offset 8 px (or 22 px without side bar) per panel; dragged by the header; clicked one comes to front. Files drag between panels, the list and the side bar. Re-listed on poll and on window activation. A click outside closes them (except on a list row); Esc closes the top one.

## Menus (`src/app/actions.rs`, `src/shell/menu.rs`)

Native Win32 menus, dark or light through uxtheme ordinals 135/136 (`set_dark_menus`). Command ids in `actions::cmd` (0x7001..0x702F, 0x7040+ kinds, 0x7050..0x7058, 0x7060..0x7064 views, 0x7070+ date filters, 0x7080+ size filters, 0x7600+ languages), side bar ids 0x7201..0x7300+ (`nav_cmd`), server ids 0x7101..0x710B (`remote::cmd`). Shell commands use 1..0x6FFF.

- Row menu (items of several folders: only our entries, plus Delete and Properties): Explorer's context menu (`shell_menu`, with Open with, Send to, other programs' entries; Shift = extended verbs) with ours inserted on top unless Windows already has the same label: Open in new tab, Open in a mini panel, Pin/Unpin (single folder), Add to category..., Open file location (search, one item), Extract here / Extract to "name\" (one archive), Compress to ZIP file, Compress with a password..., Copy as path.
- Background: Refresh, Sort by, Paste, New folder, Undo (when available), Select all, Show hidden items, Open in Terminal, Properties.
- Tab: New tab, Duplicate, Close, Close others.
- `…`: New tab, Connect to a server, hidden items, extensions, folder sizes, preview pane, recent folders, View, Theme, Language (System + every Plume language in its own name), right-click entry, default explorer (only when `Classes::user` is available), About (toast with the version).
- View: four icon sizes, Details, Sort by.
- Search band filter button (`Id::Filter`): All, audio, compressed, document, executable, Folders, pictures, video (`KINDS` order, Folders inserted before `pic`); Date modified (any, today, yesterday, this week, last week, this month, this year → `DATE_FILTERS`); Size (any, empty, < 1 MB, 1–100 MB, 100 MB–1 GB, > 1 GB → `SIZE_FILTERS`, files only); Match case, Whole words, Match path, Regular expression, Search inside files; Clear filters (when any); Export results.
- Search band: the choice "<folder> / Everywhere" (`Id::ScopeHere`, `Id::ScopeAll`).

## In-window dialogs (sheets, `src/app/sheet.rs`)

`SheetKind`: `Lock` (new archive password + format ZIP / 7z / RAR), `Unlock` (archive password), `Connect` (server address), `Secret` (ssh question), `Delete` (server items), `Upload` (name clashes: Replace, Keep both, Skip), `Risky` (server file that runs code), `HostKey` (trust a new server key), `Names` (rename several items: name and number, or replace text, with the list of new names; the button waits until every name is free), `Taken` ("Extract here" on names already there: Replace, Keep both, Skip), `Closing` (the window closes during a job). While a sheet is open only its buttons and the window buttons react; Enter confirms, Esc cancels, Tab goes through the fields and buttons (`App::tabbed`: the field does not take the keyboard back); the password field uses the Win32 edit control with a reveal button.
