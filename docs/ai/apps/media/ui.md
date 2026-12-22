# media: ui
Read this when you change a page, control, menu, keyboard shortcut, mouse gesture or hit testing in Plume Media.

Paths start at `apps/media/src/ui/`.

## Controls

Every button, choice, menu, dialog, message and the sidebar are the kit's (`docs/ai/crates/plume-ui/parts.md`), through `App::st`, `button`, `buttons_right`, `choices`, `question` (`library_view.rs`) and `tool` (`viewer.rs`). `Pal::skin` is the `Theme` given to `Canvas::skin` first thing in `paint_all`; the viewer always takes `Pal::new(true)`.

## Layout constants (`mod.rs`)

`TOP_H` = the kit's `TITLE_H` 44 (viewer top bar), `SIDEBAR_W` 216, `INFO_W` 320, `CONTROLS_H` 104 (video controls), `STRIP_H` 76 (thumbnails under a photo), pins `PIN_H` 36 / `PIN_STEP` 40 (`pins.rs`), date rail `scrub::RAIL_W` 58, grid top `GRID_Y` 108 (`GRID_Y_PIN` 152 on a pinned folder page), thumbnails' corners `TILE_R` 8 (`library_view.rs`), gap between pictures `justify::GAP` 6.

Accent: gold `GOLD` = `0xeab308` unless `plume_ui::look::accent` gives one (`Pal::new`).

## Hit kinds (`ui::Hit`)

Window: `Min`, `Max`, `Close`. Library: `Nav(Page)`, `AddFolder`, `Rescan`, `Search`, `SearchClear`, `Tile(i)`, `Pick(i)` (its tick), `TileFav(i)` (its star), `SelAll`, `SelFav`, `SelCopy`, `SelDelete`, `SelClear`, `FolderCard(i)`, `Scrollbar`, `EmptyAdd`, `Rail`. Pins: `Pin(i)`, `PinAdd`, `PinHere`, `Show(key)`, `Sort(key)`, `Subfolders`. Viewer: `Back`, `Prev`, `Next`, `ZoomIn`, `ZoomOut`, `ZoomFit`, `RotL`, `RotR`, `Fav`, `Info`, `InfoFolder`, `Slideshow`, `Strip(i)`, `StripToggle`, `Trash`, `Fullscreen`, `Stage`, `Panel`. Player: `PlayPause`, `Seek`, `Mute`, `Volume`, `Speed`, `Subs`, `Audio`, `Controls`. Overlays: `Menu(i)`, `Ask(i)`, `AskScrim`, `Delete(yes)`. Settings: `Theme(key)`, `Lang(code)`, `LangMenu`, `Zoom(key)`, `SlideSpeed(s)`, `Tiles(n)`, `RemoveFolder(i)`, `OpenWith`, `ClearCache`.

A click acts on release over the element it was pressed on (`act`). Presses start drags (`ui::Drag`: `Pan`, `Seek`, `Volume`, `Scroll`, `Rail`, `Pin`, `Card`). A double click on the stage is handled on the press. While a question (rotation, Recycle Bin) is open, clicks elsewhere are ignored; while a menu is open, a click outside closes it only.

## Menus (`ui::Menu`, `ui::MenuAct`)

Context menus (right button, `context_menu`) and the player's Speed / Subtitles / Audio menus (opened upward over the controls). Actions: `Speed`, `Audio`, `Subs`, `SubShift`, `Open`, `Pick`, `Copy`, `Delete` (these two on the whole selection when the tile is part of it), `Favorite`, `Explorer`, `PinPath`, `Unpin`, `Rename`, `MovePin`, `ExplorerPath`, `OpenFolder`, `Cut`, `Lang`. Esc closes a menu.

## Selection and Recycle Bin (`ui/select.rs`, `files.rs`)

`App::sel` holds paths; `sel_from` is where a Shift+click extends from, `cur` the tile the keyboard is on. While something is selected, a click on a tile picks it, the page title becomes "{n} selected" with its size and the buttons Select all, favorites, copy, Recycle Bin, cancel. `App::ask_delete` → "Move to the Recycle Bin?" (`App::deleting`; Enter yes, Esc no) → `delete_answer` (from the viewer, the next file is shown first so that a video lets go of its file) → `files::recycle` on a thread → `deleted`.

## Rotation question (`App::ask`)

"Rotate the file itself?" with three answers: Cancel (Esc), "Plume Media only" (Enter, the safe answer), "Rewrite anyway". Other keys wait. See [internals-images.md](internals-images.md).

## Keyboard (`App::key`)

Library (nothing open): Page Up/Down (90 % of the view), Home/End, ↑/↓ (120 px), F5 rescan, Ctrl+A select all, Ctrl+C copy, Delete, Ctrl+F search, Esc clears the selection, then the search. Tab reaches the grid as one stop (`Canvas::list_row`); then arrows go from picture to picture (`select::row_step`), Shift+arrows select, Space picks, Enter opens (`App::grid_key`).

Viewer (any file): Esc (stop slideshow → leave full screen → close the viewer), F / F11 full screen, I info, Ctrl+D favorite, Ctrl+C copy the file, Delete to the Recycle Bin (asked), Page Up/Down previous/next file.

| Photos | Videos |
|---|---|
| ← → previous/next (Space: next) | ← → −/+5 s (Shift 30 s) |
| Home / End first / last | Home: start of the video |
| + − (main or keypad) zoom ×1.25/0.8 | ↑ ↓ volume ±5 % |
| 0 fit, 1 actual size (main or keypad) | Space or K play/pause |
| R rotate right, Shift+R or L rotate left | M mute |
| S slideshow, T film strip | C next subtitles (then off), G / H sooner / later |
| | [ ] speed −/+0.25 |

## Mouse

- Wheel over the strip: previous / next photo. Wheel elsewhere: photo zoom at the pointer (×1.2, Ctrl ×1.1); video volume; pins area scroll; grid scroll 140 px with easing.
- Drag: pan a photo; seek bar (approximate seeks while dragging, exact on release, preview frame above); volume bar; scrollbar; date rail; pins (reorder); folder cards (onto the sidebar to pin).
- Mouse back button closes the viewer.
- Cursor and `Handler::area` are in `ui/mod.rs` (`Area::MaxButton` for the Max button for snap layouts).

## Edit box

One Win32 edit box, for the name of a pin (`place_rename`, `end_rename`: Enter keeps, Esc cancels, losing focus keeps) and for the search (`ui/search.rs` `place_search`: found as you type).

## Animations and timers

Grid scroll eases toward `scroll_to`; GIF frames by their delays; video frames while playing; toast 4.5 s; viewer bars and controls slide away after inactivity (`Canvas::ease` `"bars"`, `"controls"`) (controls 2.6 s, bars in full screen 1.5 s in a slideshow). The 200 ms timer (`TICK`) drives these and stops when nothing needs it.
