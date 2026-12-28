# apps/pdf: the window (layout, controls, shortcuts, dialogs)

Read this when you add or move a control, a menu item, a shortcut or a dialog, or change how hits and painting work.

Everything is drawn by hand with plume-ui (`Canvas`, Direct2D). Hit testing: `App.hits: Hits<Hit>` is rebuilt on every paint; `mouse_down` stores the hit in `pressed`, `mouse_up` runs `App::act` if the same hit is under the pointer. Buttons are `Hit::Btn("id")` dispatched by `App::button(id)`; menu items carry the same ids.

## Layout constants (`src/ui/mod.rs`)

`TITLE_H = 44`, `BAR_H = 60`, `SIDE_W = 216`, `THUMB_W = 112`, `GAP = 14` (between pages), `MARGIN = 24`, `PT = 96/72` (points → DIPs at zoom 1). Accent `ACCENT = 0xe5383b`; `Pal.skin` is the `plume_ui::Theme` given to `c.skin`; dark paper `0x1e1e1e`. Buttons, choices, menus, dialogs, fields, scroll bars and toasts are plume-ui's ([parts.md](../../crates/plume-ui/parts.md)); what the app draws itself (tools, swatches, tabs, thumbnails, form fields) is declared with `c.note` / `c.note_tip`.

## Title bar (`paint_title`)

Logo, "Plume PDF", tabs (width `(available / n)` clamped 110..220; when they do not all fit, the ones around the tab in use), each with a document icon, name, close button (a dot in accent replaces the X while dirty and not hovered), a "+" (`Hit::NewTab` → open dialog), window buttons. Empty title-bar area is the caption (drag window) unless a modal is open (`Handler::area`).

## Toolbar (`paint_bar`)

Three groups. File: sidebar toggle, open, save (dot when dirty), print, undo, redo; tooltips give the keys. Tools (`Tool::ALL`), a sign over its name (`paint_tool`; signs alone in a window too narrow for the names): Move `H`, Select `V`, Highlight `M`, Note `N`, Draw `D`, Text `T`, Sign `S`; the tooltip says what one does with it. The ones that change the file (`Tool::edits`) are off when it is not editable. `App::take_tool` takes one; clicking the active one goes back to Move; Sign without a saved signature opens the pad. View, on the right: search, dark pages (moon), more, settings.

Beside the tools, the choices of the one taken (`options_w`, `paint_options`): Select: Copy; Highlight: 4 colours (`HL_COLORS`); Draw: 4 colours (`INK_COLORS`) and 3 widths (`INK_WIDTHS`: 1, 2, 5 pt, `Hit::Width`); Text: colours and 4 sizes (`TEXT_SIZES`: 9, 12, 16, 24 pt, `Hit::TextSize`); Sign: New signature…. When the bar has no room they float over the top right of the pages (`paint_options_over`). They are kept in the settings.

"More" menu: Merge PDFs…, Split into files…, Save pages as a new file… | Rotate left, Rotate right, Delete pages | Save a copy…, Print… | New signature…. With no tab: only Merge PDFs… and New signature….

## Sidebar (`paint_side`, shown when `Settings.sidebar` and window width > 700)

"Pages | Outline". Pages: thumbnails (≤ 112 wide, ≤ 150 high) with page numbers; the page being read has a frame and its number in a pill, and the column follows it (`App.side_page`); chosen thumbnails have a grey ground and a tick. Click selects (Ctrl toggles, Shift selects a range from the last selected) and goes to the page. Drag a thumbnail more than 6 px to move it (and the selection if it belongs to it); an accent bar shows the drop place (`App::thumb_target`: before the thumbnail whose middle is below the pointer). Footer when pages are selected: "N pages" and rotate left / rotate right / save as a new file / delete buttons. Outline: one 34-px row per bookmark, indented 14 px per level (up to 5), page number on the right, the part being read marked; "No bookmarks in this file." when empty. Wheel over the sidebar scrolls it (80 px per notch); its scroll bar can be held (`Hit::SideScroll`).

## Page area (`paint_pages`, `paint_overlays`)

Pages centred horizontally, stacked with `GAP`, on the `area` colour, soft shadow, white (or dark) paper. Status screens: "Opening…", the lock screen ("This file is protected", button "Enter the password"), "This file could not be opened" with the error. Over pages: search matches, form fields, pending annotations with selection frame and resize handle, drag previews. A vertical scrollbar (draggable, `Hit::VScroll`) when content is taller than the view.

Mouse on a page, by tool: Move → pan; Select → a drag selects text from character to character (`App::caret`, `text::caret`), a double click a word; both click the form fields; highlight → drag; ink → draw; text → drag a box; note and sign → click. On a read-only or still-loading file the editing tools only show a toast. Right-click: on an annotation "Edit text" (notes and text boxes) and "Delete"; on a thumbnail rotate left/right, save pages as a new file, delete pages (selecting it first if not selected); on a page the same plus "Print…", done to that page (`Menu.page`) unless it is one of the selected ones, or only "Copy" when text is selected.

## Navigation pill (`paint_nav`, bottom centre, 420 wide, hidden if the area is narrower)

Previous page, page box "n / N" (click to type a number, Enter goes), next page, zoom out, zoom % (click = 100 %), zoom in, fit width, fit page (active state shown).

Zoom: steps 25, 33, 50, 67, 75, 90, 100, 110, 125, 150, 200, 250, 300, 400, 600 %; beyond them 800 % and 10 %; range clamped 0.1..8. Ctrl+wheel multiplies by `1.1^dy` around the pointer, keeping the point under it fixed (`App::zoom_to`). Fit width = `(view width - 2 × MARGIN - 12) / widest page`; fit page also fits the tallest page height. A fitting zoom that changes with the window or the sidebar keeps the same place of the same page at the top (`lay_out`). The "current page" is the first page whose bottom (+ GAP/2) is below 35 % of the view height.

## Search box (`paint_search`, top right of the page area)

Field (placeholder "Find in the document"), result label, previous, next, close. See [internals-text.md](internals-text.md).

## Start screen (`paint_start`, no tab)

Logo, "Plume PDF", tagline, "Open a PDF" and "Merge PDFs…", "Or drop PDF files on this window.", then as many recent files as the window holds, at most 8 (name, folder, "Page n" where it was left; click opens, the X forgets the entry); the settings at the bottom right.

## Settings page (`src/ui/settings_view.rs`, replaces the body)

Back arrow, "Settings". Appearance: Theme (System / Dark / Light), Language (drop-down: "System" then every `plume_ui::lang::ALL` language in its own name, current one checked), Dark pages switch. Reading: "Zoom when a file opens" (Fit width / Whole page / 100 %), "Reopen files where I left them" switch. Signature and files: "Your signature" (Draw… / Forget), "Open PDF files with Plume PDF" → "Default apps…" opens `ms-settings:defaultapps`. Footer: `Plume PDF <plume_update::VERSION> · Nothing leaves your computer.` The page scrolls (`settings_scroll`). Every change saves `settings.json` at once (`App::settings_changed`). The sidebar setting is not on this page (toolbar button only).

## Dialogs (`Modal`, `paint_modal`)

Dimmed window behind (`Hit::Shade`), sheet at least 460 wide (540 for the signature), wider when its buttons need it. Cancel then the main button on the right; an optional one apart on the left.

| Modal | Title | `ModalOk` | `ModalAlt` |
|---|---|---|---|
| `Password { wrong }` | Password needed (red text when wrong) | Open | – |
| `ConfirmSave { changed, signed }` | Replace the original file? (`changed`: another program wrote it since it was opened; `signed`: it has a digital signature that will no longer be valid) | Replace | Save a copy… |
| `ConfirmClose(i)` | Save the changes? | Close without saving (apart, on the left) | Save (main button: written in the file, then the tab closes; a document without a file: Save a copy…) |
| `ConfirmQuit` | Quit without saving? | Quit | – |
| `Split` | Split into files (field prefilled `1-h, h+1-n`) | Choose a folder… | – |
| `Protect { step, wrong, first }` | Password of the file, or the author's one first | Continue, then Set the password | Remove the password |
| `NoteText`, `TextBox`, `OldText { i }` | Note / Text (120-high multi-line field, Ctrl+Enter to finish) | Done | – |
| `Unprotected { then }` | The protection can't be kept | Save without protection | – |
| `Signature { strokes, pad }` | Draw your signature (pad 180 high) | Save signature | Clear |

The modal's text field is the window's single edit box (`EditFor::Modal`; password style for the password dialog). Enter = OK except in the note/text editors (Ctrl+Enter). Escape closes. While a dialog other than the password's is open, no other shortcut works (`App::asking`).

## Keyboard (`App::key`)

| Key | Action |
|---|---|
| Ctrl+O | open | 
| Ctrl+S / Ctrl+Shift+S | save (asks before replacing; never-saved → save a copy) / save a copy |
| Ctrl+P | print |
| Ctrl+F | search; F3 / Shift+F3 next / previous |
| Ctrl+Z / Ctrl+Y, Ctrl+Shift+Z | undo / redo |
| Ctrl+C / Ctrl+A | copy the text selected / select the text of the page |
| arrows, Home, End, Enter in a menu | `App::menu_key` |
| Tab, Shift+Tab in a form's text field | the next or previous field one types in opens (`next_text_field`); else the keyboard's ring goes on |
| Ctrl+W, Ctrl+F4 | close tab |
| Ctrl+Tab / Ctrl+Shift+Tab | next / previous tab |
| Ctrl+= or numpad +, Ctrl+- or numpad -, Ctrl+0 | zoom in, out, 100 % |
| Ctrl+1 / Ctrl+2 | fit page / fit width |
| Page Down, Space / Page Up, Shift+Space | 90 % of the view height |
| arrows | 60 px |
| Home / End | first / last page |
| Delete | selected annotation, else selected pages |
| Escape | closes, in order: menu, modal, annotation selection, text selection, tool (back to Move), search, settings |
| H V M N D T S | the tools |

Wheel: 90 px per notch; Shift+wheel horizontal; over an open menu, scrolls the menu.

## Toasts

`App::say` shows one message above the page buttons for 4.5 s; also logged in `App.log` (last ~300 lines, visible to the test socket).
