# apps/notepad: every feature

Read this when you need to know whether Plume Notepad does something, where it is done, its default and limits.

| Feature | Where | Default, limits |
|---|---|---|
| Tabs, new/open/close, pristine tab replaced by an opened file | `App::new_tab`, `App::open_path`, `App::close_tab` | a file already open switches to its tab (path compared case-insensitively) |
| Open: dialog, drop, command line, second launch, IFEO | `App::open_dialog`, `main` | ≤ 512 MB; missing file opens empty, created on save |
| Save, Save as, Save all | `App::save_tab`, `App::save_as`, `menu_command(2)` | atomic replace keeping attributes; asks on external change, deletion, ANSI loss, invalid bytes |
| Encodings | `src/codec.rs` | detect BOM, BOM-less UTF-16, UTF-8 (also mostly-UTF-8), else ANSI code page; Save as / Reopen as any of 5 |
| Line endings | `codec::normalize_lines`, `LineMap` | most used kept; mixed endings kept per line; choose CRLF/LF/CR |
| Unsaved text never lost | `App::flush`, `store::write_backup`, `App::restore` | backups 1.5 s after a change (30 s at most for a very big text on a slow disk); tabs back at next start; closing the window asks only when a text could not be written on the disk (`App::may_end`) |
| Two at once (administrator and not) | `store::hold`, `store::adopt` | each has its folder; what the second one leaves comes back in the first |
| Files on a drive or server that is not there | `store::there`, `App::restore` | their tabs stay in the list for `AWAY_MAX` (30) starts, a message says it |
| External changes | `App::check_disk`, `App::on_disk` | clean tabs reload when the window is activated; dirty ones ask at save |
| Undo / redo | `text::Doc` | words grouped (2 s), unbounded, Ctrl+Z / Ctrl+Y / Ctrl+Shift+Z |
| Editing | `Editor::key`, `Editor::mouse_down` | auto-indent on Enter, Tab/Shift+Tab on lines, word/line selection, gutter selection |
| Find / replace | `src/search.rs` | case, whole word, regex (`$1`, `${name}`, `\n`, `\t`), per line, counts up to 100 000 |
| Find and replace in every open tab | `src/ui/results.rs` | "All tabs" in the find bar or Ctrl+Shift+F; list of the matches (100 000 per tab), F3 through all tabs, Replace all with one undo step per tab |
| Commands on lines | `src/lines.rs` | "Lines" in the tool bar or Ctrl+Shift+L: duplicate, delete, join, move, sort A to Z / Z to A, remove repeated lines, remove spaces at line ends, UPPER, lower; the selected lines, else the caret's (duplicate, delete, join), all of them (sort, repeated, spaces) or the word at the caret (case) |
| Spell check | `src/spell.rs` | on; tabs without a file, `.txt`, `.text`, `.md`, `.markdown` and files without an extension; Windows' dictionaries of the app's language, Windows' and the keyboards' (4 at most); suggestions, "Add to the dictionary", "Ignore this word" in the right-click menu. Not in pads |
| Right-click menu | `App::text_menu`, `PadView::text_menu` | cut, copy, paste, select all; also the menu key and Shift+F10 |
| Arabic, Hebrew, Indic, joined emoji, accents typed apart | `layout::Shaped` | rows up to 20 000 bytes laid out whole; arrows go in the order of the text |
| Recent files, reopen a closed tab | `App::recent_items`, `App::reopen_closed` | arrow beside Open: the last 12 files, "Clear this list"; Ctrl+Shift+T: files closed since the start |
| Words and characters | `Doc::words`, `App::count_words` | status bar; words up to 5 000 000 characters |
| Move lines | `Doc::move_lines` | Alt+Up, Alt+Down; one undo step |
| Go to line | `App::goto` | `12` or `12:5` |
| Word wrap, line numbers, status bar, zoom, font | `store::Settings` | wrap on, numbers off, status on, 100 % (50–400 %), fixed width |
| Insert time and date | `App::insert_date` | region format |
| Print | `src/print.rs` | dialog; 0.75"/1" margins, 10.5 pt, header and page numbers; selection or pages; `/p`, `/pt` |
| Replace Windows Notepad | `src/registry.rs` IFEO | off; HKLM, UAC prompt; the process a program started waits for the file to be closed (`src/wait.rs`) |
| Default app registration | `registry::assoc_plan` | 10 extensions; user picks in Windows Settings |
| Sticky pads | `src/pads.rs` | 6 colours, on top by default, resizable, saved as typed, delete asks when not empty |
| Tray icon, Ctrl+Alt+N, sign-in | `src/sys.rs`, `registry::set_run` | tray while pads exist or Run is on; Run off by default; another letter (P, J, K, H, T) when AltGr+N writes a character on one of the person's keyboards (Polish) |
| Input methods | `sys::ime_at` | composition window at the caret |
| Control characters visible | `layout::shown` | ␀… pictures |
| Languages | `src/i18n.rs` + generated tables | 11 |
| Today page line | `App::flush` | count of unsaved tabs |

Not offered (no code for it): syntax highlighting, multiple carets, column selection, find in files that are not open, find matches spanning lines, autosave into the user's own file, saving as administrator from an ordinary window, encodings other than the 5 listed (no ISO-8859-x or UTF-32 choice beyond the ANSI code page), persistent undo.
