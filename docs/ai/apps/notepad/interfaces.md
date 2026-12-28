# apps/notepad: command line, messages, environment, test socket

Read this when you start Plume Notepad from outside, send it a message, or drive it in tests.

## Program

`plume-notepad.exe`, crate `plume-notepad` (`apps/notepad`), window mark `PlumeNotepadWindow`. Windows subsystem in release. Depends on `plume-ui`, `plume-update`, `plume-defaults`, `regex` (no default features), `unicode-segmentation`. No network use.

## Command line

| Form | Effect |
|---|---|
| `[file…]` | window; a running copy opens the files in tabs (`open` message) |
| `--pad` (or `--new-pad`) | a new sticky pad |
| `--background` | hidden main window, pads, tray icon (the Run value) |
| `--ifeo <notepad.exe> [/A] [/W] [/P] [file]`, `--ifeo <notepad.exe> /PT <file> <printer> <driver> <port>` | started by Windows instead of notepad.exe (IFEO); with a file, ends when it is closed (`src/wait.rs`) |
| `/p <file>`, `/pt <file> <printer> <driver> <port>` | print without a window (ProgID print verbs); exit 0 printed, 1 not |
| `--set-default on\|off` | (administrator) protected copy + IFEO redirection, or both removed; exit 0 done, 1 failed |
| `--unregister` | removes Run, file types, IFEO (UAC if needed), tells the running copy to quit; exit 0 |
| `--register-defaults`, `--register-links`, `--unregister-defaults` | `plume_defaults::switch` with `plume_defaults::NOTEPAD` |

## Messages between launches

`Window::send_text` to the window marked `PlumeNotepadWindow` (plume-ui; arrives as `Event::Opened`): `open\n<abs path>\n…`, `wait\n<semaphore>\n<abs path>` ([internals-registry.md](internals-registry.md)), `new`, `show`, `pad`, `pads`, `quit`. See [architecture.md](architecture.md).

## Outside actions

`ms-settings:defaultapps?registeredAppUser=Plume%20Notepad` (fallback `ms-settings:defaultapps`), `ShellExecuteExW` `runas` on itself, `SHChangeNotify(SHCNE_ASSOCCHANGED)`, global hotkey Ctrl+Alt+N (or `sys::hotkey_name`), Windows' spell checker (`ISpellChecker`, on this PC), a tray icon, the clipboard (`CF_UNICODETEXT`).

## Environment variables

| Variable | Effect |
|---|---|
| `PLUME_NOTEPAD_DIR` | data folder |
| `PLUME_NOTEPAD_TEST_PORT` | (test-hook) socket port on 127.0.0.1; also: no hand-off to a running copy, a private clipboard (`clip.rs`) |
| `PLUME_NOTEPAD_NOACTIVATE` | no window ever takes the focus |
| `PLUME_NOTEPAD_HOTKEY` | `0`: the global shortcut is not registered |
| `PLUME_NOTEPAD_TEST_HKLM`, `PLUME_NOTEPAD_TEST_HKCU` | (test-hook) registry roots under HKCU |
| `PLUME_NOTEPAD_PRINT_FILE`, `PLUME_NOTEPAD_TEST_PRINTER` | (test-hook) print to a file through that printer |
| `PLUME_NOTEPAD_TEST_PROGRAMFILES`, `PLUME_NOTEPAD_TEST_USERAPP` | (test-hook) folder used in place of Program Files for the protected copy (none: no copy), the person's program the copy hands over to |
| `PLUME_NOTEPAD_WAIT` | set by the app for the process it starts in place of notepad.exe: the semaphore it is waited with (used with `--ifeo` only, and taken out at the start: `wait::asked`) |
| `PLUME_NOTEPAD_TEST_SLOW_DISK` | (test-hook) ms the look at the tabs' files takes (`App::check_disk`) |
| `PLUME_NOTEPAD_REGION` | (test-hook) region used for F5's date and time format |
| `PLUME_SUITE_THEME`, `PLUME_SUITE_LANG`, `PLUME_TEST_SAVE`, `PLUME_TEST_FILES` | read by plume-ui |

## Cargo feature

`test-hook` (`= ["plume-ui/test-hook"]`): compiles `src/test_hook.rs`; registry roots always test roots; no UAC prompt (`set_default` applies directly); no print dialog nor paper; private clipboard when the socket is on.

## Test socket (`src/test_hook.rs`)

One JSON line per command on `127.0.0.1:<PLUME_NOTEPAD_TEST_PORT>`, run on the UI thread. Commands (header of the file):

- Window: `state`, `text`, `hits`, `log`, `click {id}`, `right {a}` (right click on a position of the text), `mouse {do: down|move|up, a, clicks}` (the left button at a position of the text), `wrong` (the wrong words on screen), `menu_items`, `type {text}` (into the text or the field being typed in), `key {vk, ctrl, shift}`, `scroll {y}`, `active`, `show`, `repaint`, `flush`, `quit`.
- Tabs and files: `open {path}`, `new_tab`, `tab {i}`, `close_tab {i}`, `save`, `save_as {path, enc, eol}`, `reopen {enc, no_text}`, `set_enc {enc}`, `set_eol {eol}` (keys `utf8`, `utf8bom`, `utf16le`, `utf16be`, `ansi`; `crlf`, `lf`, `cr`).
- Find: `find {text, case, word, regex, replace}`, `with {text}`, `find_next {back}`, `replace_one`, `replace_all`, `goto {line}`, `select {a, b}`.
- Dialogs and menus: `dialog {i}`, `menu {id}` (the ids of the menus, [ui.md](ui.md)), `setting {key, value}`, `settings {open}`, `toggle {name}` (`wrap`, `numbers`, `status`, `spell`, `default`, `autostart`), `button {name}` (`lang`, `default_apps`, `new_pad`, `show_pads`), `lang_menu`, `lang {id}`.
- Pads: `pad_new`, `pads`, `pad {id, do: type|key|open|delete|state|hits|click, hit…}`, `tray_menu`, `tray {id}`.
- `print {selection, pages}`.
