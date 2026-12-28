# apps/notepad: architecture

Read this when you need the start-up order, the windows and what they share, the messages between launches, or how the app stays alive and quits.

## Start-up (`src/main.rs`)

1. `plume_defaults::switch(&plume_defaults::NOTEPAD, args)`: `--register-defaults`, `--register-links`, `--unregister-defaults` → exit.
2. First argument `--set-default on|off` (elevated) → HKLM plan, exit 0/1; `--unregister` → `unregister()`, exit 0. See [internals-registry.md](internals-registry.md).
3. `parse_args(raw, args)` (`raw` = `sys::raw_args`, the untouched command line): `--ifeo` as the first argument → file and print switch from Windows' notepad arguments (then, in an ordinary process, the protected copy hands over to the person's own program: `protect::handoff_target`; with a file it waits until it is closed: `src/wait.rs`); first argument `/p` or `/pt` → print; else `--background`, `--pad` / `--new-pad`, other `--x` ignored, the rest are files. Files are made absolute in this process (the running copy has another current folder).
4. Print request with files → `print_files`, exit with its code (no window).
5. Unless `PLUME_NOTEPAD_TEST_PORT` is set: a window marked `PlumeNotepadWindow` exists → send `pad`, or nothing for `--background`, or `open\n<file>\n<file>…`, with `send_text`, and exit. This launch goes on with its own window when the message cannot be delivered (the running copy is elevated and this one is not: Windows drops the message), or when it is elevated and the running one is not (`sys::window_elevated`; not for `--pad` and `--background`): files opened "as administrator" must be in a window that may write them. While another process has the data folder (it is starting, or quitting), the window is looked for again every 0.1 s, 5 s at most (0.5 s once it refused).
6. DPI per-monitor v2, `OleInitialize`, `Gfx::new()`, settings from `store::dir()`, language, theme (`model::theme_for`: `system` follows `plume_ui::look::dark`; accent sand `ACCENT_DARK` `0xc8894e` / `ACCENT_LIGHT` `0xa0652e`).
   The data folder: `store::hold` keeps `<dir>\in-use` open, not shared, as long as the process lives; taken by another Plume Notepad → `<dir>\second`, then `second-3`…. The one that has the main folder first brings back what a second one left (`store::adopt`).
7. `Shared` built (see below); `pads.json` loaded.
8. Main window "Plume Notepad", 980 × 680, min 520 × 360, saved placement, not activated for `--background` or `PLUME_NOTEPAD_NOACTIVATE`. `ui::App::new` restores the session and reads whether the IFEO redirection is on.
9. Hidden at once for `--background`; `sys::accept_files`; the hotkey (`sys::hotkey_name`, Ctrl+Alt+N) unless `PLUME_NOTEPAD_HOTKEY=0`; files opened; pads reopened; `--pad` → new pad; tray refreshed.
10. Window hook (below), `test_hook::start` in test builds, `window::run()`. After the loop: tray icon removed, data folder released, `print::wait(120 s)`, `std::process::exit(0)` (graphics objects are not dropped one by one).

## Shared state (`model::Shared`, `Rc<RefCell<…>>`)

`dir` (data folder), `gfx`, `set: store::Settings`, `theme`, `pads: store::Pads`, `pads_dirty`, `pad_wins: id → Window`, `main: Option<Window>`, `pad_measure` (pads' font), `quitting`, `save_due`, `noactivate`, `log` (≤ 60 lines, test socket). `Shared::arm_save` starts the main window's `SAVE` timer (1500 ms) unless it rings sooner; `Shared::keep_alive` = a pad open or the Run value set.

## Windows and threads

- Main window: `ui::App` (tabs, toolbar, find bar, status bar, dialogs, settings page). One UI thread for everything (pads are windows of the same thread).
- Pad windows: `pads::PadView`, one per open pad.
- Threads: print jobs (`print::spawn`), the elevated `--set-default` wait (`App::set_default`), the look at the tabs' files (`App::check_disk`), the ones `store::there_within` gives up on at start. Nothing else.

## Main window hook (`main.rs`)

| Message | Handling |
|---|---|
| `WM_CLOSE` | if not quitting and `keep_alive`: `App::keep_texts`, `App.waits` released, hide the window, refresh tray, swallow; else `App::may_end`: false (a text could not be kept) → the window stays with the question `DialogKind::Unkept`; true → close |
| `WM_QUERYENDSESSION` | `App::may_end`: false → Windows is asked to wait (`sys::block_shutdown`), the window is shown with the question |
| `WM_TRAY` | left up: show all pads; double click: show main window; right up / context menu: tray menu → `pads::tray_command` |
| `WM_HOTKEY` (`HOTKEY_ID`) | new pad |
| `WM_DROPFILES` | open each file in a tab, leave settings |
| `WM_IME_STARTCOMPOSITION`, `WM_IME_COMPOSITION` | place the input method window at the caret (`sys::ime_at`) |
| `WM_SETCURSOR` in client | I-beam over the text (`App::ibeam_at`) |
| `WM_ENDSESSION` (not ending after all) | the shutdown is no longer held back |

From the kit, as events of `App`: `Event::EndSession` → `App::flush`; `Event::TaskbarCreated` → tray icon added again.

## Messages from other launches (`App::opened`)

Text sent with `send_text`, first line the verb: `open` (files on the next lines; no file → a new tab unless the current one is pristine), `wait` (a semaphore and a file: `src/wait.rs`), `new`, `show`, `pad`, `pads` (show all), `quit`. The window comes forward unless `noactivate`.

## Timers (main window)

`BLINK` (1, 530 ms caret), `SAVE` (2, 1500 ms after a change → `App::flush`), `TOAST` (3, polls every 50 ms, hides after `TOAST_SECS` = 4.5 s), `SPELL` (4, 400 ms after a line not checked yet was drawn, then every 60 ms until all on screen are: `Editor::check_words`, 20 ms at most each time). `SAVE` comes back every 5 s while a text cannot be written (`App::keep_texts`). Pads: their own `BLINK`.

## Saving cycle

Edits → `App::touch` → `arm_save` → after 1.5 s `App::flush`: tab backups, `session.json`, window placement in `settings.json` (only when visible and not minimised), Today line, `pads::flush`. Also flushed on deactivation, before hiding, on close and on session end. See [internals-files.md](internals-files.md).

## Quitting

`crate::quit(sh)`: `quitting = true`, tray removed, main window closed → `Event::Close`: `App::flush`, `pads::close_all_windows` (pads closed but kept marked open, `pads.json` written). Closing the window without quitting never asks about unsaved tabs: they come back next start (unless they could not be written: `App::may_end`).
