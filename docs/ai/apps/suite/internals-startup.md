# suite: start with Windows (`--startup`, the Run key, Startup and shortcuts page)

Read this when you change Plume Suite's own start at sign-in, what `--startup` waits for, the switches of
Settings › Startup and shortcuts, or the card menu's "Start with Windows".

Code: `src/startup.rs`, `src/state.rs`, `src/pages/autostart_core.rs`, `src/pages/autostart.rs`. Table of values:
`plume_update::startup::STARTERS` ([../../crates/plume-update/internals-own-version.md](../../crates/plume-update/internals-own-version.md)).

## Keys

- `run_key()`: `Software\Microsoft\Windows\CurrentVersion\Run` (HKCU); with `PLUME_SUITE_TEST_KEY`:
  `Software\PlumeSuiteTest\Run`.
- `approved_key()`: `Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run` (test:
  `Software\PlumeSuiteTest\StartupApproved\Run`). Windows' on/off mark of a Run value (Settings › Apps › Startup, Task
  Manager, Plume Task): a binary value (12 bytes) whose first byte is odd means off (`off_mark`).
- `start_on(name)`: the Run value exists and no off mark. `set_start_value(name, Some(cmd) | None)`: writes or deletes
  the value, and always deletes the mark (switched on with no mark = on; switched off leaves no stale mark). True when
  the keys now say so.
- `PLUME_SETUP_SANDBOX` set: no registry at all.

## Plume Suite's own value "Plume Suite"

Data `"<install>\plume-suite.exe" --startup`. Written only by the installed hub or under the test key (`can_register`).
The choice lives in `Suite\whatsnew.json` (`State`): `startup_off` (switched off by the person: never comes back by
itself, not even with an update) and `startup_written` (written once: if it disappears, someone removed it).

- `set(on)`: the switch (the what's new screen, Startup page): state then registry.
- `sync()` (`reconcile`): the registry is the truth: value present → on, written; absent while written → off.
  Called at window creation and when the Startup page shows.
- `registered(before)` (from `--register`): stops a waiting `--startup`; on an update (`before` Some) calls
  `welcome::after_update`; first install sets `seen` = this version, an update with empty `seen` sets it to the old
  version (so what's new shows once); a value that vanished while written → off; then writes the value unless off.
- `unregistered()` (`--unregister`): stops a waiting `--startup`, deletes the value, `startup_written = false` (the
  choice itself stays), deletes `Suite\whatsnew\`.

## What `plume-suite.exe --startup` does (`startup::run`)

1. `sync()`; off → exit `Quiet::SwitchedOff` (2).
2. The feather (`splash::open(Launch::Startup)`) unless the hub window already exists.
3. Not installed and no `PLUME_UPDATE_FEED` → `NothingNew` (0).
4. One at a time: creates the event `Local\PlumeSuiteStartup<test port or test key>`; it exists → `AlreadyThere` (5).
   The installer's `--register`/`--unregister` signal it (`stop_waiting`) → `Stopped` (8).
5. Sleeps `PLUME_SUITE_STARTUP_DELAY` (default 40,000 ms) on that event (no CPU).
6. `good_moment(network)`: loops until: told to stop, even earlier (the event stays set) → `Stopped`; hub window open → AlreadyThere; switched off meanwhile → SwitchedOff; metered →
   `Metered` (3); not `busy()` and connected → go. Gives up after the limit (`PLUME_SUITE_STARTUP_LIMIT`, default 3 h)
   → `Waited` (4); polls every `PLUME_SUITE_STARTUP_POLL` (default 60,000 ms). Test variables only work in a
   test-hook build.
   - `metered()`: `INetworkCostManager::GetCost` has fixed (0x2), variable (0x4), over data limit (0x10000) or roaming
     (0x40000); unknown = not metered. On a thread that is not the window's, `use_com()` first (`fetch_tools`): without
     COM the question fails, which reads as "no". Test: `PLUME_SUITE_FAKE_METERED=1`.
   - `busy()`: `SHQueryUserNotificationState` other than accepts-notifications (full screen, presentation, locked…),
     or the foreground window (not the desktop `Progman`/`WorkerW` or taskbar) covers exactly its monitor. Test:
     `PLUME_SUITE_FAKE_BUSY` = a path that exists.
   - `connected()`: `INetworkListManager::IsConnectedToInternet` (true when unavailable or with a test feed).
   Before the first look, `weekly::run()` makes the weekly copy of the settings when it is time.
7. One request: `plume_update::latest_tag()`. Newer, and "Install updates by itself" is on (`auto_update::wants`: not a skipped version, not one whose installation failed) → `auto_update::install`: waits for a good moment with no window of a Plume app (`Wait::unused`, `stale::app_in_use`), downloads and checks as "Update" does, waits for such a moment again, installs → `Updated` (9), no window; the news and the result show at the next opening. When it cannot, the rest goes on as without it, unless the wait was told to stop (→ `Stopped`: the version may just have been installed from elsewhere). A version is given up (`auto_failed`) only when its installer really worked on it (`tried`): not when the file was gone before it started, nor after code 7. Newer and `State::offers` (not skipped, not postponed) → shows that
   version. Else an installed update whose news were not seen (`unseen`) → shows this version. Else `Offline` (7) on
   error, `NotNow` (6) when newer but skipped/postponed, `NothingNew` (0).
8. Loads the news (`news::load`, up to 45 s); nothing to show for an installed version → Offline.
9. `good_moment(false)` again, then returns `Found { tag, news }`; the window opens at `NEWS_SIZE` 1000×760 centred,
   not activated, placed behind the foreground window (`behind_current`) and its taskbar button flashes
   (`FlashWindowEx`, 3 times). Exit codes are `Quiet as i32`; the feather ends first (`splash::wait`).

A window opened this way closes itself after an answer; closing it without answering postpones the version.

## "Later" (`State::postponed`)

Postponed until the next calendar day (local time) and at least 6 hours later; a clock moved back offers again.

## Startup and shortcuts page

`TABLE` in `autostart_core.rs`: per app, `folder`, `start` (`Start::Run(name)`: Viewer, Launcher, Passwords, Backup,
Clipboard, Calendar, Notepad, Snap, Replay; `Start::Own("Plume FEx Win+E")`: shown with an "Open" button, never switched here),
`start_what`, `shortcuts`, `settings_arg`.
- Each app's own background start: `set_start(app, on)` writes `starter(app).command(install_dir)` (`"<exe>"
  --background`), the same value the app's switch writes (the apps read the Run key back, they keep no copy).
- Every other installed app (and FEx's window): a "starts its window" switch, `set_window` writes `"<exe>"` with no
  argument (the value Plume Task wrote in 1.9.0).
- The card menu's "Start with Windows" (card_menu.rs) uses `switchable` + `set_start` (the nine Run apps only).
- Shortcuts that work everywhere, read from each app's `settings.json` (BOM allowed): Launcher `hotkey` (default
  `Alt+Space`), Clipboard `hotkey` (`Ctrl+Shift+V`), Snap `key_area` (`Win+Alt+S`), its six other keys
  (`key_window`, `key_screen`, `key_again`, `key_text`, `key_color`, `key_record`: no default, listed once they have keys) and Print
  Screen while `print_screen` is true (`Source::WhileOn`, listed only then), Replay `key_save` (`Alt+F8`),
  Passwords `hotkey` index into `PASSWORDS_KEYS` while `autotype` (default true), Music fixed `Ctrl+Shift+L`, Notepad
  `Ctrl+Alt+N`, FEx `Win+E` while its Run value exists. Launcher, Snap and Replay open on
  their settings with `--settings`. An empty setting = no key: the line shows no frame.
- Passwords and Notepad never take a Ctrl+Alt shortcut that writes a letter on one of the person's keyboards (AltGr: "ą"):
  they use another one, and so does the page (`PASSWORDS_INSTEAD`, `NOTEPAD_KEYS`, same orders as in the apps: a test reads
  their code; `Pc::writes` asks `plume_ui::window::altgr_character`).
- `Keys::parse` reads what the apps write. It wants Ctrl, Alt or Win, except for the keys that write nothing: F1 to F24
  (not F12, which Windows keeps for debuggers), the number pad, Pause, PrintScreen, Insert, Home, the buttons of the
  mouse... A sign is saved by the number of its key (`KeyDE`) and shown as it is printed on this keyboard (`printed`).
  An app that offers a key unknown here shows as "no key": add it to `KEY_NAMES`.
- Conflicts: two in-use lines with equal keys (`Conflict::Plume`), a key in `RESERVED` (Windows' own) → `Windows`, or
  `Replaces` for FEx's Win+E.
- Page places: `SWITCH` 100 + app (Plume Suite itself: 100 + `COUNT`), `KEYS` 200 + line, `OPEN` 300 + app,
  `WINDOW` 400 + app. Rescanned on a thread every time the page shows and after each switch.
