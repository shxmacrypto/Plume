# Plume Notepad

> **No longer updated.** Version 2.0.1, in Plume Suite 2.3.1, is the last one. The app keeps working and can still be installed from Plume Suite (*Apps*, *No longer updated*).

A fast plain-text editor for Windows that can take the place of Windows Notepad, with sticky pads that stay over
every window. Part of Plume Suite. Native (Direct2D + DirectWrite through `plume-ui`), nothing goes online.

## The editor

- Tabs; open, save, save as, save all; the last 12 files beside Open, Ctrl+Shift+T reopens a closed one; drag and drop files on the window; files on the command line.
- Encodings: UTF-8 with or without BOM, UTF-16 LE / BE (with a BOM, or found by its zero bytes), and the ANSI
  code page of the PC (Windows-1252 in western Europe) when the bytes are not valid UTF-8. "Reopen as" reads the
  file again in another encoding; "Save as" another encoding from the status bar. Saving characters ANSI does not
  have asks first (save anyway, or as UTF-8). So does writing over a file read with bytes not valid in its
  encoding (shown as U+FFFD, said when it is opened or read again): saved, they are gone.
- Line endings: CRLF, LF or CR, found when opening (the most used one) and chosen from the status bar.
- Find and replace: match case, whole words, regular expressions (`$1` and `${name}` for groups, `\n` and `\t` in
  the replacement), "3 of 12", F3 / Shift+F3, replace all in one undo step. In every open tab at once with "All tabs"
  (Ctrl+Shift+F): the results are listed under the text. Go to line (`12` or `12:5`).
- Lines (the "Lines" button, Ctrl+Shift+L): duplicate (Ctrl+D), delete (Ctrl+Shift+K), join (Ctrl+J), move, sort, remove
  repeated lines, remove spaces at line ends, upper and lower case (Ctrl+Shift+U, Ctrl+U).
- Spelling in notes, `.txt` and `.md` files, with Windows' own dictionaries, on the PC; right click a word for suggestions.
- Word wrap (Alt+Z), line numbers, zoom (Ctrl+wheel, Ctrl+plus / minus / 0), fixed-width or sans-serif font,
  status bar (line, column, words, characters, selection, zoom, line endings, encoding), F5 inserts the time and date.
- Its own text control: caret, selection with keyboard and mouse (double-click word, triple-click or gutter line),
  undo / redo by words, clipboard, Tab / Shift+Tab on several lines, Alt+Up / Alt+Down move lines, input methods (the composition window
  follows the caret), scroll bars. Only the rows on screen are laid out: a 33 MB, 300 000-line log opens in about
  0.1 s and scrolls and types in a few milliseconds.
- Nothing is lost: the text of tabs that are not saved is written to `tabs\<id>.txt` at most 1.5 s after a change (less
  often, at most 30 s, for a text of many megabytes that takes the disk long to write),
  and the open tabs come back at the next start (closing the window never asks). Closing a single tab with
  changes asks "Save changes?". If the disk is full and a text cannot be kept, Plume Notepad says so and does not close
  before asking. A second Plume Notepad (one as administrator, one not) has its own folder, and what it leaves comes
  back in the first one.
- Printing (Ctrl+P, or "Print…" in the "…" menu): Windows' print dialog (printer, copies, all pages, some pages, or
  the selection), then pages with margins (0.75 inch on the sides, 1 inch at the top and the bottom), the editor's
  font at 10.5 points whatever the zoom, long lines wrapped at the margin as word wrap does (on paper even when it
  is off), tabs at their stops, the file's name at the top of each page and "2 / 7" at the bottom. GDI draws the
  text, so a PDF printer keeps it as text; Windows finds a font for characters the editor's font does not have
  (Chinese, Japanese, Korean, emoji). Printing goes on in the background, and quitting waits for it.

## Replacing Windows Notepad

Settings › Windows Notepad:

- **Open Plume Notepad instead of Windows Notepad**: the administrator's step copies Plume Notepad to
  `%ProgramFiles%\Plume\Notepad\plume-notepad.exe` (a folder ordinary users cannot change; the copy is refreshed
  each time the switch is turned on, and removed when it is turned off) and writes `Debugger = "<that copy>" --ifeo` under
  `HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\notepad.exe` (the method
  Notepad++ documents). Windows asks for an administrator's permission: Plume Notepad starts a copy of itself
  with `--set-default on|off` through the UAC prompt. Windows then starts Plume Notepad with the path of
  notepad.exe and notepad's own arguments after `--ifeo`; that path and the switches `/A /W` are skipped, `/P`
  and `/PT` print (so "Print" in Explorer prints), and a file name with spaces may come unquoted. On Windows 11
  the key also holds filters for the Store Notepad (subkeys with `FilterFullPath`): the ones for notepad.exe get
  the same value. Started by Windows in an ordinary process, the copy hands over to the person's own Plume Notepad
  (so an update is used at once); elevated, or for an account without Plume Notepad, it is the editor itself and
  starts nothing from a folder the person can change. Opened with a file, what Windows started lives until the tab of that
  file (or the window) is closed, so a program that waits for Notepad (git for a commit message, `start /wait`) reads the
  file once it is edited. A replacement written by 1.9.0 and before (pointing at the
  person's own folder) is shown in the settings: turning the switch on moves it to the protected folder. Turning it off removes only Plume Notepad's values, and the key only if nothing else is left in it.
- **Default app for text files**: registers a ProgID (`PlumeNotepad.txt`, with "Print" and "Print to" verbs),
  "Open with" entries for .txt .log .ini .md .csv .json .xml .cfg .conf .nfo and the app's capabilities (HKCU), then
  opens Windows' Default apps page (Windows lets only the user choose the default).

## Sticky pads

Small coloured notes (yellow, green, pink, blue, purple, sand), each its own window: over every window (pin to
turn it off per pad), resizable, minimal bar (new, colour, pin, menu, close), saved as they are typed
(`pads.json`). Closing a pad keeps it in the list near the clock; Ctrl+D or the menu deletes it (asks if it has
text). New pad: the toolbar, Ctrl+Shift+N, the icon near the clock, or **Ctrl+Alt+N anywhere** (another
letter where AltGr+N writes a character, as on a Polish keyboard; the settings say which). "Open my pads
when I sign in" adds `HKCU\...\Run` value `Plume Notepad` = `"<exe>" --background`; while pads are open (or that
is on) closing the main window only hides it.

## Command line

| | |
|---|---|
| `plume-notepad.exe [file…]` | the window; a running Plume Notepad opens the files in tabs (WM_COPYDATA, mark `PlumeNotepadWindow`) |
| `--pad` | a new sticky pad |
| `--background` | the pads and the icon near the clock only (the Run value) |
| `--ifeo <notepad.exe> [args]` | started by Windows in place of notepad.exe; with a file, ends when the file is closed |
| `/p <file>` | prints the file on the default printer, no window (exit code 0 if printed; else a message says why) |
| `/pt <file> <printer> [driver] [port]` | prints the file on the printer named |
| `--set-default on\|off` | (administrator) the notepad.exe redirection on or off; exit code 0 if done |
| `--unregister` | for the uninstaller: removes the Run value, the file types and (through the UAC prompt if it is on) the notepad.exe redirection, and makes the running Plume Notepad quit |

Data: `%LOCALAPPDATA%\Plume\Notepad` (settings.json, session.json, tabs\, pads.json).

## Tests

- `cargo test -p plume-notepad`: editing, undo merging, words, encodings and line endings, find / replace /
  regex, wrapping and tab stops, session and backups, the registry plans on a test root under
  `HKCU\Software\PlumeNotepadUnitTest` (never the real keys), command lines (`/p`, `/pt` included), the page layout
  of printing (margins, rows per page, wrapping with the printer's widths, the pages chosen).
- `python apps/notepad/tests/e2e.py <plume-notepad.exe>`: the window itself (a `--features test-hook` build), on its own data.
- `--features test-hook` build + `PLUME_NOTEPAD_TEST_PORT`: a JSON-lines socket on 127.0.0.1 (see
  `src/test_hook.rs`). In that build the registry roots are always test roots and no UAC prompt is shown, and
  printing never reaches a printer: without `PLUME_NOTEPAD_PRINT_FILE` nothing is printed, with it the job is
  written to that file through `PLUME_NOTEPAD_TEST_PRINTER` ("Microsoft Print to PDF" by default), without the
  print dialog.
- Environment: `PLUME_NOTEPAD_DIR` (data folder), `PLUME_NOTEPAD_TEST_PORT`, `PLUME_NOTEPAD_NOACTIVATE`
  (windows never take the focus), `PLUME_NOTEPAD_HOTKEY=0` (no Ctrl+Alt+N), `PLUME_NOTEPAD_TEST_HKLM` and
  `PLUME_NOTEPAD_TEST_HKCU` (test registry roots under HKCU), `PLUME_NOTEPAD_TEST_PROGRAMFILES` (the folder used in
  place of Program Files; without it a test build makes no protected copy), `PLUME_NOTEPAD_TEST_SLOW_DISK` (ms the look at
  the files of the tabs takes, test build) and `PLUME_NOTEPAD_TEST_USERAPP` (the
  person's program the copy hands over to), `PLUME_NOTEPAD_PRINT_FILE` and
  `PLUME_NOTEPAD_TEST_PRINTER` (test build), `PLUME_SUITE_THEME`, `PLUME_SUITE_LANG`, `PLUME_TEST_SAVE` /
  `PLUME_TEST_FILES` (the file dialogs, from plume-ui).
