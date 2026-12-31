# Plume Launcher

Press **Alt+Space** anywhere: a search box comes up over everything. Type, and the results come as you type.

- **Apps**: the Start menu's shortcuts (for everyone and for you) and the apps of Windows' Apps folder, Store apps included.
- **Open windows**: typing the title or the program of an open window brings it forward instead of starting the app again;
  Tab offers to close it.
- **Commands**: lock, sleep, hibernate, turn off the screen, sign out, restart, shut down, empty the Recycle Bin, in the words
  of the eleven languages. Sign out, restart and shut down ask first.
- **Files and folders**: in your own folders (Desktop, Documents, Downloads, Pictures, Music, Videos, OneDrive). The index
  is Plume FEx's (`crates/fex-core`), built for these folders only, without admin rights: what you save, rename or delete is known
  the next time the box opens; folders full of generated files
  (`node_modules`, Rust's `target`, folders starting with a dot) are left out. It is kept on disk and read again in the
  background a few times a day (every half hour for a folder on a network or on a drive that can be unplugged), or with
  **Rebuild** in the settings. Turned off, no name is read and the index is deleted.
- **Windows settings**: 67 pages (Wi-Fi, Bluetooth, display, dark mode, default apps…), found by their name (in the
  launcher's language, in English and in French) or by the words people type, in the suite's eleven languages whatever
  the launcher's language: `wallpaper`, `fond d'écran`, `fondo de pantalla`, `Hintergrundbild`, `tapeta`, `壁紙`, `壁纸`…
- **Calculator**: `12*3+15%`, `20% of 150`, `2^10`, `sqrt(2)`, `5!`, and units: `5 km in mi`, `70 f to c`, `1.5 GB in MB`,
  `2 h in min`, `10 kg en lb`. Enter copies the result. It knows the words of the suite's eleven languages, whatever the
  launcher's language: `20% von 150`, `5 kilómetros en millas`, `2 ore in minuti`, `150'nin %20'si`, `150の20%`,
  `5公里是多少英里`; full-width digits are read too. Numbers are read and written as in your language (`1.500,25` in French or German,
  `1,500.25` in English).
- **Web**: when nothing else fits, the last line searches the web with the default browser (Google, Bing, DuckDuckGo or Ecosia).
- **Web shortcuts**: a short name first, then the words: `yt cats` searches YouTube, `w paris` Wikipedia (in your language),
  `maps` Google Maps, `gh` GitHub. Change them or add your own in the settings, with `{q}` where the words go in the address.
- **Short names of your own**: Tab, then *Give it a short name*: `vs` typed whole then always brings Visual Studio Code first.

- **A path or an address typed whole** (`D:\Photos`, `%APPDATA%`, `example.com`) opens as it is.

The best result comes first, the others are grouped by kind, with the letters that match in colour. What you open comes first the next time: results picked often and lately go up, and a query remembers what you picked for it.
The empty box shows what you pinned, then your recent picks.

| Key | Does |
| --- | --- |
| Enter | opens the selected result (copies a calculation) |
| Ctrl+Enter | opens the result's folder, with it selected |
| Tab, right arrow, right click | the actions of the result: open its folder, run as administrator (Ctrl+Shift+Enter), open with, copy its path (Ctrl+Shift+C), pin it to the top, give it a short name, remove it from the recent items, search with another engine |
| Up, Down, Page Up, Page Down | move |
| Ctrl+, | settings |
| Esc | closes the box (so does clicking elsewhere, or the shortcut again) |

The launcher runs in the background with an icon near the clock (click: the box; right click: Open, Settings, Quit) and starts
with Windows (turned on at the first start; a setting). The settings window: the shortcut (click it, press the new one),
the sources on or off, the search engine, the web shortcuts, the theme, the language, the start with Windows, the history.

```
plume-launcher.exe                 starts (if needed) and opens the box
plume-launcher.exe --background    starts with only the icon near the clock (start with Windows)
plume-launcher.exe --settings      opens the settings window
plume-launcher.exe --unregister    no more start with Windows; the running launcher quits (uninstall)
```

## What goes online

Nothing, unless you pick a web search or a web shortcut (your default browser then opens that site's page with what you typed) or
an address you typed (your browser opens it).
Apps, windows, files, settings and calculations stay on the PC. No update check of its own (the Plume Suite hub does that).

## Where things are

`%LOCALAPPDATA%\Plume\Launcher`: `settings.json`, `history.json` (your picks and your short names; never an open window or a command), `files.bin` (the file index). Start with
Windows: the `Plume Launcher` value of `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.

## How it stays fast

The box's window is created once, hidden, and drawn once out of sight at start (`sys::warm_up`), so the shortcut only
places it, shows it and paints it: 2 to 35 ms from the shortcut to the first image on this PC. Apps are read on a worker
thread at start (and again when the box opens if the list is more than 3 minutes old); their icons are fetched ahead of time,
on another thread, the icons of what is on screen first. File searches run on the index's own thread; what you typed
before is dropped when you type more. Windows tells which folders changed; they are read when the box opens, not before.
Opening something never holds the box: a disk asleep or a server that does not answer is waited for apart.

## Building and testing

```
cargo build --profile fast -p plume-launcher [--features test-hook]
cargo test -p plume-launcher
python apps/launcher/tests/e2e.py     (LAUNCHER_EXE: the test-hook build)
```

The unit tests cover the calculator (in each of the eleven languages), the matching and the ranking (frecency, remembered queries, sources on and off), the
settings pages (everyday words of each of the eleven languages find their page, with the launcher in each language, and
no word of one language sends an everyday word of another to a page), the shortcut names, the file index (generated folders left out) and the French strings.

The `test-hook` build opens a test socket when `PLUME_LAUNCHER_TEST_PORT` is set (commands in `src/test_hook.rs`). In that
mode nothing is opened, copied or registered for real: what would have been opened is listed in `state.actions`, and the
global shortcut is only taken if `PLUME_LAUNCHER_HOTKEY` names one (never Alt+Space in tests).

| Variable | Use |
| --- | --- |
| `PLUME_LAUNCHER_TEST_PORT` | test socket port (test-hook builds only) |
| `PLUME_LAUNCHER_DIR` | data folder instead of `%LOCALAPPDATA%\Plume\Launcher` |
| `PLUME_LAUNCHER_FILE_ROOTS` | folders to index, separated by `;` (empty: none) |
| `PLUME_LAUNCHER_APPS_DIR` | one folder of shortcuts instead of the Start menu, and no Apps folder |
| `PLUME_LAUNCHER_WINDOWS` | `title\|app;title\|app`: these open windows instead of the real ones |
| `PLUME_LAUNCHER_HOTKEY` | the shortcut to take in tests, like `Ctrl+Alt+Shift+F11` |
| `PLUME_LAUNCHER_RUN_KEY` | registry key (under HKCU) used instead of the Run key; tests without it use `Software\Plume\LauncherTestRun` |
| `PLUME_SUITE_THEME`, `PLUME_SUITE_LANG` | theme (`dark`, `light`) and language (`en`, `fr`, `es`, `de`, `it`, `pt`, `nl`, `pl`, `tr`, `ja`, `zh`) of the Plume Suite |
