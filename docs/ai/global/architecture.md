# global: how the parts fit together

Read this when you do not know yet which part of the project a question belongs to, or when a change crosses several programs.

## The parts

```
PlumeSetup.exe (launcher/)  carries every program, compressed; installs, updates, repairs, uninstalls
      |  puts them in %LOCALAPPDATA%\Programs\Plume  (no administrator rights)
      v
plume-suite.exe (apps/suite)  the hub: cards of the apps, updates, shared settings, start-up, move to another PC
      |  runs PlumeSetup.exe for each change, and each app with a switch (--register-defaults, --install-tools...)
      v
22 apps (apps/*)  independent programs: each works alone, none needs the hub to be running (5 of them get no more
                  updates since 2.3.1: pdf, media, calendar, notepad, task)
      |
      v
crates/  plume-ui (interface kit), plume-update (updates, downloads, tools lock), plume-defaults (file types),
         fex-core (index and search: FEx, Launcher, Clean), mail-core (IMAP, SMTP, sign-in: Mail), plume-account (the Plume account: Music)
```

Outside the PC, written in this repository: `apps/music/jam-server` (listening together and the phone page) and `apps/viewer/relay`
(remote control), two Cloudflare Workers that only carry messages; `apps/snap/share-server` (the pictures and videos people share, 7 days); `services/account` (the Plume account: a Supabase project, its database and one function); GitHub Releases (downloads); the website is another repository ([website.md](website.md)).

## Which library each program uses

`plume-ui`: all 23 programs. `plume-update`: all but Create. `plume-defaults`: Suite, Media, Music, PDF, Notepad, Cut, Create.
`fex-core`: FEx, Launcher, Clean. `mail-core`: Mail. `apps/web` draws its interface in HTML inside WebView2 (`vendor/wry`) and uses
plume-ui only for language, look and small helpers. Every other app paints its whole window itself, from its state.

## One app, from start to window (the native pattern)

1. `main.rs`: switches that need no window first (`--register-defaults`, `--install-tools`, `--unregister`...), each ends the process.
2. Single instance. Most apps use `plume_ui::launch::start` before opening their data. It waits for a concurrent start and passes the request to the open window. See [shared state](shared-state.md). Skipped when the app's `PLUME_<APP>_TEST_PORT` is set.
3. DPI awareness, COM and OLE, `Gfx::new()`, language and look, `window::create(...)` with the app as `Handler`, `win.mark(MARK)`. An app that starts near the clock can use `window::create_hidden` ([why](../crates/plume-ui/recipes.md)).
4. `test_hook::start` in test builds only, then `window::run()`, the message loop.

State lives on the window's thread. Slow work runs on threads that give back a closure through `Sender`. Details: [plume-ui architecture](../crates/plume-ui/architecture.md).
Data goes to `%LOCALAPPDATA%\Plume\<App>\` (the browser: `%LOCALAPPDATA%\Plume` itself), replaced by `PLUME_<APP>_DIR` in tests.

## The main journeys, and where each step is written

| Journey | Steps |
|---|---|
| Install an app | hub card (`apps/suite/src/ui.rs`) → `PlumeSetup.exe --install <key>` ([installer](../launcher/interfaces.md)) → `<app>.exe --install-tools --hub` for Music, Convert, Cut ([tools](../apps/suite/internals-tools.md)) |
| Update | `plume_update::latest_tag` → `apps.json` gives each app's version → `PlumeSetup-<v>.exe --update [keys]`, SHA-256 checked first ([updates](../apps/suite/internals-install-and-update.md), [download](../crates/plume-update/internals-download-and-hash.md)) |
| "What's new" | `docs/whatsnew/<version>/whatsnew.json` read from GitHub → cleaned and shown ([format](whatsnew.md), [hub side](../apps/suite/internals-whatsnew.md)) |
| A file is double-clicked | `plume-defaults` registered the type → `<app>.exe <file>` → handed to the open window ([plume-defaults](../crates/plume-defaults/README.md)) |
| A folder is opened | `plume_ui::folder::show` → FEx when it replaced Explorer, else Explorer ([FEx in Windows](../apps/fex/internals-windows-integration.md)) |
| Windows starts | Run values listed in `STARTERS` (`crates/plume-update/src/startup.rs`) → hub `--startup`, apps `--background` ([start-up](../apps/suite/internals-startup.md)) |
| Today page | each app writes `today.json` in its folder → the hub reads them ([format](../crates/plume-ui/data.md), `apps/suite/src/pages/today_core.rs`) |
| Uninstall | the installer runs each app's own undo switch, then removes the programs; data stays ([uninstall](../launcher/internals-uninstall.md)) |
| A release | versions → `build.ps1` → checks → `release.ps1` → website ([release.md](release.md)) |

## Who starts whom

| Program | Starts |
|---|---|
| Suite | the installer, every app |
| Any app's Update button | `plume-suite.exe --update-now` |
| Media | `plume-cut.exe <video>` ("Open in Plume Cut") |
| Clean, and "show in folder" of Clipboard, Convert, Cut, Drop, Launcher, Media, Music, Replay, Snap, Task | `plume-fex.exe` when present or default |
| Snap | `plume-create.exe`, `plume-convert.exe`, `plume-drop.exe` with a file, when installed |
| Replay | `plume-cut.exe` with a clip, when installed |
| Boost | `plume-backup.exe --ensure-plan`, `--run-plan` (copies of its snapshots), and the installer to add Backup |
| Boost, Clean, Task, Viewer, Notepad | themselves as administrator (`runas`), only after a click |
| Music, Web | `yt-dlp.exe`; Music, Web, Convert, Cut: `ffmpeg.exe`; FEx: Windows' `tar.exe`, `ssh`, `sftp`, WinRAR when installed |

## What to remember before a change that crosses programs

- A program can meet an older version of any other: apps are updated one by one, and people go back a version. Never remove a switch, a file field or a message
  that a published version uses; add, and treat the missing one as "not supported".
- A change in a shared crate reaches people only through the apps rebuilt with a higher version ([versions.md](versions.md)).
- The list of apps is written in several tables that tests compare: [new-app.md](new-app.md) names them all.
