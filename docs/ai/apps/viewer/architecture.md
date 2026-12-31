# viewer: architecture

Read this when you need start-up, threads, how relay and session events reach the window, the keep-running rule and shutdown.

## Start-up (`src/main.rs`)

1. Arguments lowercased.
2. `--firewall allow|remove` (run elevated by Plume Viewer itself): `firewall::apply`, exit with its code.
3. `--unregister`: remove the Run value; if any firewall rule names this exe, `firewall::elevate("remove")` (UAC prompt); send `quit` to the window marked `MARK` = `"PlumeViewerWindow"` and wait up to 5 s; exit 0.
4. Single instance (skipped with `PLUME_VIEWER_TEST_PORT`): an existing window gets `open` (unless `--background`).
5. DPI per-monitor v2, `OleInitialize`, `Gfx::new`, `theme()` (system look; accent from Plume Suite else teal `#14b8a6` dark / `#0d9488` light), `i18n::strings(i18n::french())`.
6. Window "Plume Viewer", 900×760, min 700×640, handler `ui::App`; hidden with `--background`; tray icon with tip "Plume Viewer: ID {id}".
7. Window hook; test socket in test-hook builds; `window::run`.

`App::new`: `Store::load` (creates ID and token if missing or malformed; `gate.guard_until` from the file), `start_relay`, unseal the password key, a fresh code (`PLUME_VIEWER_CODE` in test builds), autostart state, `update_keep`, firewall check on a thread.

## Threads

| Thread | Owns |
|---|---|
| UI | `App`: store, code, gate, asks, live session handle, window |
| "relay" | the host WebSocket ([relay](internals-relay.md)); posts `FromRelay` events |
| "session" | one at a time: str0m, UDP socket, injector ([session](internals-session.md)) |
| "capture" | per linked session: DXGI/GDI grab and JPEG encoding |
| "files in" / "files out" | one per transfer: writes or reads the disk for `files::Files`, which lives on the session thread |
| firewall check / elevate | short threads (`firewall::state`, `firewall::elevate`) |
| test socket | test-hook builds |

Events reach the window through `win.sender()`: `App::on_relay(FromRelay)`, `App::on_session(run, SessionEvent)`. Each session has a number (`runs`); events of a replaced session are ignored.

## Flow

1. Relay `Msg` → `Gate::on_message` → `Action`s applied by `App::apply`: `Send` (through `Relay::send`), `Ask` (prompt), `Go` (`Relay::send_ice` with `{t:"go"}`), `Start` (`App::start_session` → `rtc::start`; the answer callback signs and sends the answer from the session thread).
2. `SessionEvent::Linked` → `Live.linked`, `App::signal(true)`: window title "{name} is controlling this PC – Plume Viewer", window shown and brought forward, tray tip updated; with the password a tray balloon (warning) as well.
3. `SessionEvent::Ended` → code renewed if the session used the code, gate freed, toast "The session ended", title and tip restored. When the link was cut (`rtc::LOST`) and nobody ended it, the gate keeps the device's ticket for `BACK_FOR` (3 min) and the window shows the card of a device that is away, with "End" ([pairing](internals-pairing.md)).
4. While linked, the 500 ms `TICK` re-shows the window without activation if it was hidden (`sys::show_quiet`): it may be minimised, not hidden.
5. `SessionEvent::ClipAsked` / `ClipGiven` → `App::clip_wanted`: the person at the PC is asked once per session (sheet `ClipAsk`), unless "Share the clipboard" is on.
6. `SessionEvent::Files` → `App::on_files`: `Ready` (the page opened its channel), `Asked` (sheet, unless all were allowed), `At`, `Over`. The answers go back by `Session::take_files`, `offer_files`, `stop_files`.
7. While a session is linked the PC does not sleep and its screen stays on (`plume_ui::awake::screen`).

## Keep running

`App::update_keep`: `keep` = not quitting and (a password is set, or a session exists, or an ask is pending). While `keep`, the close button hides the window (main hook on `WM_CLOSE`). Also publishes the Today line (`today::publish`).

## Window hook (`main.rs`)

`WM_CLOSE` while `keep` and not quitting → hide. `sys::WM_TRAY` (`WM_APP + 60`): left up/double click show; right → menu "Open Plume Viewer" (`MENU_OPEN` 1) / "Quit" (`MENU_QUIT` 2: quitting, `WM_CLOSE`).

## ID taken

`FromRelay::Taken` (a 403 with the relay's own words, `relay::TAKEN`; any other 403 is only "offline"): new ID and token saved, a new relay link started after a delay (`relay::start(.., after, ..)`), tray tip updated. `Store::held`: the ID is only replaced when `viewer.json` could really be read; a file another program holds is tried again.

## End of the Windows session

`Event::EndSession`: the session says goodbye and the file is saved, inside the event.

## Shutdown (`Event::Close` → `App::shutdown`)

End the live session and wait up to 1 s for the goodbye, clear the Today line, stop the relay link, remove the tray icon. `Event::Opened("quit")` sets quitting and closes for real.
