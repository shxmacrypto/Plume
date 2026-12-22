# apps/notepad: the main window

Read this when you add or move a toolbar button, menu item, shortcut, status-bar item, dialog or settings row.

Drawn with plume-ui; `App.hits: Hits<Hit>` rebuilt each paint (`App::paint_all`), the editor area added first so bars above take their clicks. Editor, fields and tabs react on mouse down; other hits on release over the same hit (`App::click`). Middle click on a tab closes it. Window title: `"• "` when dirty + tab name + `" - Plume Notepad"`.

## Layout (`src/ui/mod.rs` constants)

`TITLE_H` = the kit's 44 (logo, name, tabs, "+", caption buttons), `TOOL_H = 44` (tool bar), find bar `FIND_H = 44` (twice with replace), editor, the list of results when "All tabs" is on (`paint_results`, 42 % of the height at most, 8 rows), `STATUS_H = 32` status bar (optional). Controls, menus, dialogs, messages and tooltips are the kit's (`plume_ui::parts`).

- Tabs: width `available / n` clamped 110..210; only those that fit are drawn, scrolled so the active one shows. A dirty tab shows a dot (accent on the active/hovered tab) in place of its X. Names: file name, or "Untitled", "Untitled n"; the tooltip is the path.
- Tool bar (`paint_tools`): New, Open, Recent (arrow), Save | Undo, Redo | Find, Replace, Lines | Wrap, Pad; right side: "…" (More) and gear (Settings). Each tool has its word while there is room, in the order Open, Save, Find, New, Wrap, Replace, Lines, Pad; else its icon. Tooltips with the shortcut. Widths of the words are kept in `App::widths` (the bars are drawn at each letter typed).
- Menus (`Menu`, `open_menu`, `menu_key`, `command`): drawn in the window; ids 1–13 "…", 40–48 lines (`LINE_CMDS`), 60/61 move up/down, 80–84 suggested words, 90/91 dictionary, 92–95 cut, copy, paste, select all, 100/200 encodings, 300 line endings, 400 languages, 500 recent files (598 reopen the closed tab, 599 clear the list). Only the pads and the tray icon use Windows' menus (`sys::popup`): a pad is too small for one of its own.
- "…" menu (`App::more_menu`, ids for `menu_command`): 1 Save as… (Ctrl+Shift+S), 2 Save all, 13 Print… (Ctrl+P), 3 Go to line… (Ctrl+G), 4 Insert time and date (F5), 5 Word wrap (Alt+Z), 6 Line numbers, 7 Status bar, 8 Zoom in, 9 Zoom out, 10 Reset zoom, 11 New sticky pad (`sys::hotkey_name`), 12 Settings.
- Find bar (`paint_find`): Find field with "i of n", "No results" or what is wrong with the expression at its end (red frame), previous, next, Match case, Whole word, Regular expression, All tabs (in words when there is room, else signs with a tooltip), Replace (find ↔ replace; a sign in a narrow window), close; replace row: Replace with field, "Replace", "Replace all".
- Status bar (`paint_status`): "Ln l, Col c" (click: Go to line), "n words · n characters (s selected)" (selection not counted above 20 000 000 chars; words up to `WORDS_MAX` characters, at once up to `WORDS_NOW`, else when typing rests: `count_words`), right side zoom % (click: 100 %), line endings (menu: CRLF/LF/CR), encoding (menu: "Save as <enc>" ×5, "Reopen as <enc>" ×5, the latter only for a tab with a file). Numbers with thousands separators (`thousands`).
- Toast near the bottom, 4.5 s, click to hide.

## Dialogs (`DialogKind`, `App::dialog_choose(i)`)

Buttons listed left to right; Enter = the last (primary), Escape = close without choosing.

| Kind | Title | Buttons (index) |
|---|---|---|
| `SaveChanges(id)` | "Save changes to {name}?" | Don't save (0), Cancel (1), Save (2) |
| `Ansi(id, close)` | "Some characters can't be saved in ANSI" | Save anyway (0), Cancel (1), Save as UTF-8 (2) |
| `Changed(id, close)` | "The file was changed" | Save mine (0, red), Cancel (1), Reload (2) |
| `Gone(id, close)` | "The file is gone" | Cancel (0), Save (1) |
| `Lossy(id, close)` | "Some bytes would be lost" | Save anyway (0, red), Cancel (1) |
| `Unkept` | "Your unsaved texts couldn't be kept" | Close anyway (0, red), Cancel (1) |
| `Goto` | "Go to line" (`12` or `12:5`, also `12,5`) | Cancel (0), Go (1) |

Closing a tab asks when it is dirty, unless it is empty and has no file (a file whose text was all deleted asks).

## Settings page (`src/ui/settings_view.rs`, replaces the editor; Ctrl+, or gear; Escape or back closes)

- Appearance: Theme (System/Dark/Light), Language (menu: System + every language in its own name), Font (Fixed width / Sans serif).
- Editor: Word wrap, Line numbers, Status bar, Check spelling.
- Windows Notepad: "Open Plume Notepad instead of Windows Notepad" (switch; "Waiting for Windows…" during the UAC prompt), "Default app for text files" → "Choose…".
- Sticky pads: "Open my pads when I sign in", "New pad" (its shortcut anywhere), "n pads" → "Show all".
- Footer `Plume Notepad <plume_update::VERSION>`.

## Shortcuts (`App::key`, then `Editor::key`)

| Key | Action |
|---|---|
| Ctrl+N / Ctrl+Shift+N | new tab / new sticky pad |
| Ctrl+O, Ctrl+S, Ctrl+Shift+S | open, save, save as |
| Ctrl+W | close tab |
| Ctrl+Shift+T | reopen the file of the tab closed last (`reopen_closed`) |
| Ctrl+Shift+L | the menu of the commands on lines (`lines_menu`) |
| Ctrl+D, Ctrl+Shift+K, Ctrl+J | duplicate, delete, join lines |
| Ctrl+U / Ctrl+Shift+U | lower case / UPPER CASE |
| Menu key, Shift+F10 | the right-click menu at the caret (spelling, cut, copy, paste) |
| Alt+Up / Alt+Down | move the line or the selected lines (`Doc::move_lines`) |
| F6 | keyboard to the controls: Tab and Shift+Tab go over them, Esc back to the text (`App::on_controls`) |
| Ctrl+P | print |
| Ctrl+F / Ctrl+H | find / replace |
| Ctrl+Shift+F | find in every open tab (again: in this one) |
| F3 / Shift+F3 | next / previous match (opens find when empty) |
| Ctrl+G | go to line |
| F5 | time and date (French: `HH:MM DD/MM/YYYY`; else the region's format via `GetTimeFormatEx`/`GetDateFormatEx`, fallback `h:MM AM M/D/YYYY`) |
| Alt+Z | word wrap |
| Ctrl+Tab / Ctrl+Shift+Tab | next / previous tab |
| Ctrl+= or numpad +, Ctrl+- or numpad -, Ctrl+0, Ctrl+wheel | zoom ±0.1, reset |
| Ctrl+, | settings |
| Escape | close settings, else the find bar |
| Ctrl+Alt+N (global) | new sticky pad (another letter on a keyboard where AltGr+N writes one: `sys::hotkey_name`) |

With the settings open, no key changes the text behind them.

Editing keys: [internals-editor.md](internals-editor.md).

## Native field

One native edit box (`App::place_field`) is placed over the field being typed in (Find, Replace, Go to); Tab goes from Find to Replace, then over the controls of the window (Esc goes back to the text); the editor loses focus while a field has it.

## Drag and drop

Files dropped on the main window or on a pad open in tabs of the main window.
