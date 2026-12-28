# passwords: architecture

Read this when you need the start-up order, the threads, the state types, how slow work comes back to the window, and how quitting works.

## Start-up (`src/main.rs` `main`)

1. Arguments lowercased. `--unregister`: `sys::set_autostart(false)`, then if a window marked `MARK` = `"PlumePasswordsWindow"` exists, `send_text("quit")`; exit 0.
2. Single instance (skipped when `PLUME_PASSWORDS_TEST_PORT` is set): `plume_ui::launch::start(MARK, …)`. A copy that is open, or still opening, gets "open" (nothing with `--background`), and this process returns.
3. `SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2)`, `OleInitialize`.
4. `Settings::load`, `i18n::set(&set.lang)`, `Gfx::new` (Direct2D), `theme(&set)`.
5. `window::create` with title "Plume Passwords", size 1180×760, min 900×600, `activate` false with `--background` or `PLUME_PASSWORDS_NOACTIVATE`. Handler: `ui::App::new`.
6. `win.mark(MARK)`; `--background` hides it (`sys::show(hwnd, false)`).
7. `App::apply_hotkey` (global shortcut), `sys::watch_session(hwnd, true)` (WTS lock notices), `autotype::watch_foreground`, `sys::tray_add`.
8. Window hook installed (below); test-hook builds start `test_hook::start`; `window::run()`.

`App::new`: vault path from `settings::vault_path`; `Screen::Create` if no file, else `Screen::Unlock`; a generated password; `hello_on` = `hello.bin` exists; `autostart` read from the Run key (again each time the settings are opened, or come to the front); a thread asks `hello::available` and posts `hello_ok`.

## Theme

`theme(set)`: `plume_ui::look::dark(&set.theme)`; accent `plume_ui::look::accent(Some(slate))` with slate `0x94a3b8` (dark) or `0x64748b` (light). "system" follows Plume Suite's Appearance, else Plume Web's, else Windows'.

## Threads

| Thread | Owns | Started by |
|---|---|---|
| UI (main) | `App`, the window, timers, the vault in memory | `main` |
| Hello availability | nothing; posts `hello_ok` | `App::new` |
| create / unlock | a fresh `Vault`, moved back in the result | `App::create`, `App::unlock` |
| Hello unlock / Hello enable | blocks on `UserConsentVerifier` | `App::hello_unlock`, `App::set_hello` |
| restore | `Vault::read_other` of a backup | `App::restore` |
| auto-type | the `Step` list; sends keys | `autotype::type_into` |
| test socket | TCP listener on 127.0.0.1 | `test_hook::start` (feature `test-hook`) |

Every result returns through `win.sender().send(|h, cx| …)`, then `ui::with_app(h)` downcasts the handler to `App`. `App.busy` (a label such as "Unlocking…") blocks a second create/unlock/Hello unlock; `App.restoring` blocks a second restore.

Argon2 never runs on the UI thread. Changing the master password (`App::change_password`) checks the current one and makes the new key (`vault::new_key`) on a thread; `App::password_changed` applies it with `Vault::set_key` only if the vault is still open, the dialog still shows and no lock happened meanwhile. `App.changing` makes a second click do nothing while it runs.

## State (`src/ui/mod.rs`)

- `Screen`: `Create`, `Unlock`, `Main`.
- `View`: `All`, `Favorites`, `Kind(Kind)`, `Folder(String)`, `Bin`, `Generator`, `Report`, `Settings`.
- `Form { e: Entry, new, tags, error, reveal, touched, warned }`: the entry being edited (a copy; written back by `save_form`). `touched` (`Form::touch`): something was typed or chosen, so it is never left without a word; `App.aside` keeps it while the shortcut's list is shown, `App.sealed` while the vault is locked.
- `Modal`: `Delete(id)` (to the bin), `Purge(id)` and `EmptyBin` (for good), `NewFolder`, `DeleteFolder(name)`, `ChangePassword`, `Restore(PathBuf)`, `Copies(chosen)`.
- `F`: every text field (master fields, search, form fields, `ModalA..C`). One native edit control at a time is placed over `App.edit_for` (see [ui](ui.md)).
- `Hit`: every clickable thing; `Hits<Hit>` rebuilt at each paint.
- `pick: Option<(String, Vec<String>)>`: the shortcut's list (window title, entry ids).
- `clip: Option<(u32, Instant)>`: sequence number and clear deadline.
- `last_use`: reset by mouse down, key, wheel, edit change, edit key.
- `keep: Rc<Cell<bool>>` shared with the window hook = `set.keep_running && !quitting`.
- `log: Vec<String>` (max ~300 lines, test socket only; never secrets).

## Window hook (`main.rs`, `win.set_hook`)

| Message | Action |
|---|---|
| `WM_CLOSE` while `keep` and not quitting | hide instead of closing; `App::hidden` forgets the window auto-type was going to |
| `WM_CLOSE` while quitting and `App::must_stay` | changes that are nowhere on the disk, or a touched form (open, set aside or sealed): said, the window stays; quitting again leaves without them |
| `WM_QUERYENDSESSION` with `ENDSESSION_CLOSEAPP` and `App::must_stay` | answers no: Plume Suite's "Restart them" leaves a login being filled alone; Windows signing out is not held back |
| `sys::WM_HOTKEY_MSG` (0x0312) | read foreground window and title now, post `App::on_hotkey` |
| `sys::WM_SESSION_CHANGE` (0x02B1) with `WTS_SESSION_LOCK` (7) | post `App::lock("windows")` if `lock_on_windows_lock` |
| `sys::WM_TRAY` (`WM_APP + 61`) | left up / double click: show; right up / context menu: `sys::tray_menu` |

Tray menu: "Open Plume Passwords" (`MENU_OPEN` 1, default), "Lock" (`MENU_LOCK` 2, only while unlocked), separator, "Quit" (`MENU_QUIT` 3: sets the quitting flag and posts `WM_CLOSE`).

## Timer

`TICK` = 1, period 1000 ms, started on unlock and by every toast. `App::tick`: drop a toast older than 5 s; clear the clipboard at its deadline (again each second while another program holds it); write again every 5 s what could not be saved, also once locked; on `Main`, lock when `autolock_min > 0` and idle that long; stop the timer when not on `Main` and no toast, no pending clear and nothing unsaved. File boxes are opened outside the handler (`cx.after`), so the timer, and so the lock, goes on while one is open.

## Locking (`App::lock(why)`)

`App.locks` counts every lock request, even on the lock screen. Create, unlock and Hello unlock remember the count when they start; `App::unlocked` drops a result that arrives after a newer lock (the vault stays shut, "unlock dropped (locked meanwhile)" in the log). The rest only from `Main`: a touched form sealed with the data key (`Vault::set_aside` → `App.sealed`; `App::unlocked` opens it again, `read_aside`, and shows it; another vault cannot, and it is dropped), `Vault::lock`, clipboard cleared now, form wiped, Windows' text fields emptied (`field::empty`), modal closed, dialog and master fields zeroed, search, `shown`, `pick`, report and menus reset, view `All`, focus to the master field, edit control hidden. Reasons logged: `button`, `keyboard` (Ctrl+L), `tray`, `windows`, `idle`, `test`.

## End of the Windows session, Explorer

`Event::EndSession` (kit): `App::last_minute` (what is unsaved written, clipboard cleared if still ours). `Event::TaskbarCreated`: `sys::tray_add` again.

## Messages from other processes

`Event::Opened("quit")` (`--unregister`): quitting = true, close for real, without asking about a form being filled. Any other `Event::Opened` (e.g. "open"): show the window.

## Shutdown

`Event::Close` calls `App::shutdown`: `last_minute` (what is unsaved written; clipboard cleared if still ours, up to 8 tries), unregister the shortcut, stop WTS notices, remove the tray icon, lock the vault. The window closes only when `keep` is false (setting off, tray Quit, `--unregister`, test `quit`).
