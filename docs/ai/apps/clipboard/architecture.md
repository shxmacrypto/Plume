# clipboard: architecture

Read this when you need the start-up order, the two windows and their shared model, threads, timers and shutdown.

## Start-up (`src/main.rs`)

1. Arguments lowercased. `--unregister`: remove the Run value, send `quit` to a window marked `MARK` = `"PlumeClipboardWindow"`, wait up to 5 s (50 × 100 ms) for it to disappear, exit.
2. Single instance (skipped with `PLUME_CLIPBOARD_TEST_PORT`), `plume_ui::launch::start`: a copy that is open, or starting at the same moment, gets `panel` (`--panel`) or `open` (nothing with `--background`) and this process returns; one that is closing is waited for.
3. DPI awareness per-monitor v2, `OleInitialize`, `Gfx::new`.
4. `Model::load` (settings, history, prune), `i18n::set`.
5. Main window: "Plume Clipboard", 1000×700, min 800×540, handler `ui::App`; marked; hidden with `--background`.
6. Panel window: `PANEL_W` 680 × `PANEL_H` 470, never activated at creation, handler `ui::panel::Panel`; `make_popup` turns it into `WS_POPUP` + `WS_EX_TOOLWINDOW | WS_EX_TOPMOST`, rounded corners (`DWMWA_WINDOW_CORNER_PREFERENCE` = 2), DWM transitions off, hidden.
7. Both `Window`s stored in the `Model`; `Model::register_hotkey`; `Model::seal_pictures` (pictures left in the other form, [store](internals-store.md)).
8. `AddClipboardFormatListener(main)` unless `PLUME_CLIPBOARD_LISTEN=0`.
9. Timer `PRUNE` every 60 s on the main window; tray icon with `App::tray_tip`.
10. Hooks (below), test socket (feature `test-hook`), `window::run`.

## Shared model (`src/model.rs`)

`Model` in `Rc<RefCell<…>>`, shared by both handlers: `dir`, `store`, `set`, `theme`, `dirty`, `saver` (history thread), `version` (bumped on each change; both windows rebuild their lists when it changes), `seen` (the clipboard's number when it was last read), `autostart`, `hotkey`/`hotkey_ok`, `main`/`panel` windows, `log` (≤ 200 lines, test socket only).

Timers of the main window (`model.rs`): `SAVE` 1 (1200 ms after a change), `PRUNE` 2 (60 s), `RETRY` 3 (80 ms, then longer: clipboard busy or data late), `TOAST` 4 (50 ms ticks while a toast is up, `TOAST_SECS` 4.5), `REVEAL` 5 (200 ms while an item is revealed), `CHECK` 6 (after a save: did it reach the disk?). Panel timers (`src/ui/panel.rs`): `BLINK` 10 (caret, 530 ms), `PASTE` 11 (60 ms), `REVEAL` 12.

## Threads

| Thread | Work |
|---|---|
| UI | both windows, model, clipboard reads and writes, sensitive detection |
| "history saver" | JSON, DPAPI and file write of the history; pictures sealed or unsealed ([store](internals-store.md)) |
| opening (one per link or folder) | `sys::Open::go`, then the window that asked is told |
| picture workers (one per copied picture) | decode, hash, PNG and thumbnail encoding, then post to the UI |
| picture reader (one at a time) | `ocr::read`, then `App::text_read` on the UI thread |
| test socket | feature `test-hook` only |

## Hooks

Main window (`win.set_hook`):

| Message | Action |
|---|---|
| `WM_CLIPBOARDUPDATE` | `App::on_clipboard` |
| `WM_HOTKEY` with `hotkey::ID` | `open_panel` (anchor at caret or mouse) |
| `WM_CLOSE` while not quitting | hide the window |
| `WM_ENDSESSION` (wParam ≠ 0) | mark dirty, `save_and_wait` |
| `sys::WM_TRAY` (`WM_APP + 60`) | left up / double click: show; right: menu |
| `TaskbarCreated` (registered) | re-add the tray icon (Explorer restarted) |

Tray menu (`sys::tray_menu`): Open Plume Clipboard (`MENU_OPEN` 1, default), Open the panel (`MENU_PANEL` 2), Pause (`MENU_PAUSE` 3, checked when paused), Clear sensitive items (`MENU_CLEAR_SECRETS` 5), separator, Quit (`MENU_QUIT` 4: sets quitting, posts `WM_CLOSE` to the panel and the main window).

Panel window hook: `WM_CLOSE` while not quitting → `Panel::hide`.

## Messages from other processes

`Event::Opened`: `quit` → `App::quit`; `panel` → open the panel; anything else → show the main window.

## Shutdown (`Event::Close` of the main window)

`save_and_wait` (history on disk), `save_settings`, unregister the hotkey, `RemoveClipboardFormatListener`, remove the tray icon. The close button only hides; the real close comes from the tray Quit, `--unregister`, or the test `quit`.
