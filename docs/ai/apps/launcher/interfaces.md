# apps/launcher (Plume Launcher app): interfaces
Read this when you call plume-launcher.exe from another program, drive it in a test, or need its messages, environment variables and cargo features.

## Command line (`main.rs`)

| Command | Does |
|---|---|
| `plume-launcher.exe` | starts if needed and shows the box |
| `--background` | starts with only the tray icon (the Run value uses this) |
| `--settings` | opens the settings window |
| `--unregister` | removes the Run value; asks a running launcher to quit and waits up to 5 s. Run by the installer before deleting the program (`ONES` row `launcher` in `launcher/src/main.rs`) |

Arguments are lower-cased; any other argument is ignored.

## Between two launches

The running instance's window carries the mark `PlumeLauncherWindow`. A second launch goes through `plume_ui::launch::start`, which also settles two launches at the same moment, and hands a text (`WM_COPYDATA`), received as `Event::Opened(text)`:

| Text | Effect in `ui::App::event` |
|---|---|
| `show` | show the box (or bring it to the front if visible) |
| `settings` | open the settings window |
| `background` | nothing (`--background` sends no text; an earlier version did) |
| `quit` | `App::quit` |
| anything else | like `show` |

## Window messages

| Message | Meaning |
|---|---|
| `WM_HOTKEY`, id `HOTKEY_ID` = 1 | toggle the box |
| `sys::WM_TRAY` = `WM_APP + 60` | tray icon events (`WM_LBUTTONUP`/`WM_LBUTTONDBLCLK` show; `WM_RBUTTONUP`/`WM_CONTEXTMENU` menu) |
| `WM_CLOSE` | hides the box unless quitting |

## What it opens (`sys::open`, `ShellExecuteExW "open"`)

Shortcut paths (`.lnk`), `shell:AppsFolder\<AUMID or parsing name>`, files and folders, `ms-settings:<page>` URIs, and web search addresses of Google, Bing, DuckDuckGo or Ecosia in the default browser (only when the person picks the web row); those of the web shortcuts, the same way. `sys::reveal`: Plume FEx (`plume_ui::folder::show`) when it is the folder opener, else `SHOpenFolderAndSelectItems`. `sys::copy`: the clipboard through the window. `sys::run_as_admin` ("runas"), `sys::open_with` ("openas"). An address typed whole opens in the default browser, only when the person picks it.

No network request of its own.

## Environment variables

| Variable | Effect |
|---|---|
| `PLUME_LAUNCHER_DIR` | data folder instead of `%LOCALAPPDATA%\Plume\Launcher` |
| `PLUME_LAUNCHER_TEST_PORT` | in every build: skips the single-instance hand-over and the first show; in test-hook builds also the socket port and `sys` test mode |
| `PLUME_LAUNCHER_HOTKEY` | in test mode, the only shortcut registered (never the real one) |
| `PLUME_LAUNCHER_RUN_KEY` | Run key path under HKCU used instead of the real one |
| `PLUME_LAUNCHER_FILE_ROOTS` | folders to index, `;`-separated (empty: none) |
| `PLUME_LAUNCHER_APPS_DIR` | one shortcut folder instead of the Start menu, and no Apps folder |
| `PLUME_LAUNCHER_WINDOWS` | `title\|app;title\|app`: these open windows instead of the real ones (test mode without it: none) |
| `PLUME_LAUNCHER_PAGES_CHILD` | internal to the unit test `every_interface_language` |
| `PLUME_SUITE_LANG`, `PLUME_SUITE_THEME` | read by plume-ui: language and theme of the suite (README) |
| `OneDrive`, `USERPROFILE`, `LOCALAPPDATA` | index root, short folder names, data folder |

In test mode (`sys::set_test_mode`) nothing is opened, copied or registered for real, but the disk is still looked at (a result that is gone is said and forgotten): `open`, `reveal`, `copy` append `"open <target>"`, `"runas <target>"`, `"openas <target>"`, `"reveal <path>"`, `"copy <text>"`, `"switch <number of the window in the list>"`, `"close <number>"`, `"command <name>"` to `sys::actions()` (a target that contains `plume-test-refused` is refused, as Windows would), and `test_note` adds `"hide: WM_CLOSE"`, `"hide: lost focus"`.

## Test socket (`test_hook.rs`, feature `test-hook`)

TCP on `127.0.0.1:<PLUME_LAUNCHER_TEST_PORT>`, one JSON command per line, one JSON answer per line; each command runs on the UI thread (30 s timeout, `{"error":"timeout"}`).

| `cmd` | Does / answers |
|---|---|
| `state` | `visible`, `on_screen`, `query`, `rows` (kind, title, sub, target), `sel`, `top` (first row seen), `actions_open` (label, keys), `action`, `notice`, `naming` (the short name being typed, or null), `show_ms`, `shows`, `height`, `apps`, `apps_ready`, `file_hits`, `files` {count, building, built}, `history`, `hotkey`, `hotkey_ok`, `settings`, `settings_open`, `actions`, `dark`, `accent`, `scale`, `lang`, `text` ("Settings" in the language in use), `icons` (how many are kept), `hwnd` |
| `show` (`activate`: bool, default false) / `hide` / `unhover` | |
| `type` (`text`) | sets the field and sends `EditChanged` |
| `key` (`vk`, `ctrl`, `shift`) | an `EditKey`, or `on_key` for the keys that come through `watch_field` (caret at the end) |
| `rclick` (`id`) | a right click on an element |
| `hits` / `click` (`id` like `Row(1)`, `Gear`) | element rectangles / a synthetic click |
| `set` (`key`, `value`) | changes one settings field, saves, applies language and theme |
| `settings` | opens the settings window without activating it |
| `shot` (`file`) | a picture of the box (.bmp), taken where it is drawn: it works on a desktop that is not seen; the file is there once it is whole |
| `rebuild`, `quit` | |
| `swin` + `sub` | settings window: `state` (capturing, note, draft: short name, address, field, what is wrong, hwnd, autostart, lang_open, lang_list, lang, text, accent, scale), `shot` (`file`), `hits`, `click` (`id`), `key` (`vk`, `ctrl`, `shift`, `alt`), `type` (`text`, the field of the sheet) and `ekey` (`vk`, a key of that field), `front` (`on`), `scroll` (`dy`), `close` |

## Cargo

Package `plume-launcher` (apps/launcher), binary `plume-launcher`, own version in `Cargo.toml`. Feature `test-hook` (enables `plume-ui/test-hook`): never in a release. Dependencies: `plume-ui`, `plume-update` (only `VERSION` shown in settings), `fex-core` (index and folding), serde, serde_json, windows 0.61. `build.rs` embeds `assets/brand/plume-launcher.ico`, version info and manifest via `tools/icon_res.rs`.
