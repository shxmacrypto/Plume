# apps/launcher (Plume Launcher app): architecture
Read this when you need the start-up order, the threads, the shared state and how results reach the box.

Paths start at `apps/launcher/src/`. Program `plume-launcher.exe`, crate `plume-launcher` (the app, not the installer in `launcher/`). Window mark `PlumeLauncherWindow` (`MARK` in `main.rs`).

## Start (`main.rs` `main`)

1. Arguments lower-cased. `--unregister`: `sys::set_autostart(false)`; if a launcher runs (`window::find(MARK)`), send it `"quit"` and wait up to 5 s (50 × 100 ms) for its window to go; exit.
2. Command = `"settings"` (`--settings`), `"background"` (`--background`) or `"show"`.
3. Unless `PLUME_LAUNCHER_TEST_PORT` is set: `plume_ui::launch::start(MARK, command)` (no text for `--background`). Another copy open, or starting at the same moment, gets the command and this one exits; the copy that stays receives it as `Event::Opened(text)` in `ui::App::event`.
4. Test hook build with `PLUME_LAUNCHER_TEST_PORT`: `sys::set_test_mode()`.
5. Per-monitor DPI v2, `OleInitialize`.
6. `ui::suite_file()` (Plume Suite's settings as they are now, for `follow_suite`), then `Settings::load()` → (settings, existed). `i18n::set(&set.lang)`. A damaged file is moved aside ([data.md](data.md)). First start (no file): save it, and turn on start with Windows (`sys::set_autostart(true)`) unless test mode. Comment: "a launcher that is not running does nothing".
7. `Gfx::new()` (Direct2D), theme `ui::theme_for`.
8. `files::start(data_dir, on, deliver)`: the file index service thread (`on`: the "Files and folders" setting; off, it reads and keeps nothing); its answers are sent to the window through a `plume_ui::Sender` stored in a mutex slot once the window exists.
9. `ui::Shared` (settings, history from `history.json`, files, `hotkey_ok`, popup and settings window handles).
10. `window::create` with size (`ui::W` = 660, 94), `activate: false`; in the constructor `sys::make_popup` restyles it; `ui::App::new` starts the icon worker and the first apps load.
11. `win.mark(MARK)`, `sys::hide`, `sys::warm_up` (draws once off screen, cloaked, so the first show is as fast as later ones), `sys::tray_add`.
12. Hot key: `sys::take_hotkey` (tests: only `PLUME_LAUNCHER_HOTKEY`), result in `hotkey_ok`; when it is false, tried again at each show (`App::no_shortcut`).
13. Window hook: `WM_HOTKEY` (`HOTKEY_ID` = 1) → `App::toggle`; `WM_CLOSE` → hide instead of closing unless quitting; `sys::WM_TRAY` (`WM_APP + 60`) → left click shows, right click opens the tray menu.
14. Command `settings` opens the settings window; `show` shows the box (not with a test port).
15. Test hook server (`test_hook::start`), `window::run()`, then `std::process::exit(0)` (does not release COM objects one by one: that can stall the exit for seconds; comment).

## Threads

| Thread | Owns | Talks back by |
|---|---|---|
| UI (main) | the box `ui::App`, the settings window `settings_ui::SettingsApp`, `Shared` (`Rc`, `RefCell`) | — |
| apps loader (one per load, `App::load_apps`) | COM STA; `apps::load()` | `sender.send` → `App::on_apps` |
| open windows (one per show, `App::load_windows`) | COM STA; `open_windows::list` | `sender.send` → `App::open`, refresh |
| icon worker (`icons::start`) | COM STA, two queues (urgent, later) | `sender.send` → stores pixels in `App::icons`, repaint |
| file index service (`files::service`) | `mpsc` requests, the `RwLock<Index>` | `Deliver` closure → `App::on_files(generation, hits)` |
| one per thing opened (`App::start`, `sys::apart`) | COM STA; `apps::whereabouts`, then `ShellExecuteExW` or the folder's window | `sender.send` → `App::leave_for`, then waits until the box is away; `fail("Windows refused")` |
| watch (`watch::run`, with files on) | `ReadDirectoryChangesW` on each folder indexed; asleep until Windows wakes it | `Changes` behind a mutex, taken by the service |
| index rebuild (one at a time, `files::rebuild`) | below-normal priority; builds a new `Index`, saves `files.bin`, swaps it in | atomics `building`, `count`, `built` |
| test socket (test-hook only) | TCP 127.0.0.1 | `ask` → runs a closure on the UI thread and waits up to 30 s |

## Typing to results

1. `Event::EditChanged(text)` (the plume-ui text field) → `App::refresh(false)` (synchronous: calculator, apps, settings pages, history) → `App::search_files()`.
2. `search_files` (only with files on and ≥ 2 characters) bumps `file_gen` and sends `Req::Search(gen, q)`.
3. The service keeps only the latest search among pending requests, runs `search_index(index, q, 60)`, calls `deliver(gen, hits)`.
4. `on_files`: generation 0 says that the folders have been read, what is typed is searched again; it drops answers whose generation is old; otherwise stores `file_hits` and refreshes (`keep = true`: the selection stays on its result only if the person moved it).
5. `refresh` asks the icon worker for every row's icon (urgent), resizes the window to `wanted_height` (`sys::set_height` after the event), repaints.

## Showing and hiding

`App::show(activate)`: `Shared::found_again` (settings or history that another program held at the start), `Shared::follow_suite` (look, size and language again if they were changed in Plume Suite; an open settings window is told), `Files::shown` (the index is put right), reset query and file hits, theme again, reload apps if the list is older than `APPS_FRESH` (180 s), read the open windows, compute rows (recent picks), then after the event: `rezoom` if the size of the interface changed, `sys::place` (centre of the work area of the screen under the mouse, a fifth down or higher when the screen is small: `ui::fit`, `HWND_TOPMOST`, size × DPI × `plume_ui::window::zoom()`), show the text field, `UpdateWindow`. `show_ms` measures call → first paint.

`App::hide`: clears query, rows and hits; hides the field and the window; with more than 500 icons besides those of the apps, only these are kept (`keep_icons`, then `Window::rest` for the graphics card's copies). Hidden on Esc, after opening a result, on focus loss (`Event::Active(false)` after it was seen active, unless shown quietly by tests), on `WM_CLOSE` (Alt+F4), on the hot key when visible.

`sys::popup_proc` (window subclass): while `MAY_SHOW` is false, strips `SWP_SHOWWINDOW` from `WM_WINDOWPOSCHANGING` (the window kit's first show is refused); `WM_NCHITTEST` → client everywhere.

## Opening (`App::open_selected`)

`App::start` does all that asks the disk or Windows on a thread of its own, so that the box always answers: `apps::whereabouts`, then back on the UI thread `leave_for` (records the pick if `remembered`, saves `history.json`, hides the box), and once the box is away the opening itself. `App::opening` numbers it: Esc, or another opening, drops the one that waits. If Windows refuses, the box comes back and says so (`ERROR_CANCELLED`, "No" to Windows' question, is no refusal). By kind: Calc → the kit's `copy_text` (the box hides once it is copied; if another program holds the clipboard, the box stays and says so); Window → `open_windows::switch_to`, before the box hides (only the program in front may hand the keyboard over); Command → at once, or a list "Restart now / Cancel" for those that close the session (`actions::confirm`, the keyboard on Cancel); Web/Setting → `sys::open` (`ShellExecuteExW "open"`); App → open, or with Ctrl `sys::reveal` of its shortcut (`can_reveal` false for `shell:` targets: Ctrl+Enter does nothing, the box stays); File/Folder → open if it exists, Ctrl → reveal (Plume FEx when it opens folders, `plume_ui::folder::show`; else `SHOpenFolderAndSelectItems`). Before anything is recorded: a file, folder or shortcut that no longer exists (`Gone`) is said ("It is no longer there") in the foot, the box stays, and history forgets it; when it is its disk that is not there (`Away`: a USB key, a network drive), the same is said and nothing is forgotten.

## Explorer restarts

`Event::TaskbarCreated` (kit) → `sys::tray_add` again.

## Quit

Tray menu Quit or `"quit"` message → `App::quit`: `quitting = true`, hide, stop the index service, unregister the hot key, remove the tray icon, close the settings window, close the box window → `window::run` returns → `process::exit(0)`.
