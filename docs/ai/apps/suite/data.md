# suite: files, folders, registry

Read this when you need where the hub keeps something, its format, who writes it and when.

## Install folder `%LOCALAPPDATA%\Programs\Plume` (`apps::install_dir`)

| File | Written by | Read by the hub |
|---|---|---|
| `plume-suite.exe`, `plume.exe`, `plume-<key>.exe`, `WebView2Loader.dll`, `InterVariable.ttf`, `InterVariable-OFL.txt` | the installer | `installed()`, `file_version`, Repair |
| `PlumeSetup.exe` (the kept installer) | the installer; Repair's download (`PlumeSetup.download` then rename) | install/remove/update one app, `--list`, `--repair` |
| `PlumeSetup.previous.exe` | `repair_core::keep_previous` after an update | Go back |
| `<name>.old`, `.old1`…`.old9` | the installer when a program runs during an update | `stale::scan`; deleted by `apps::tidy` / `tidy_old`, never while an installer runs nor when it is the only copy of its program (`place::needed`) |

## Hub data `%LOCALAPPDATA%\Plume\Suite` (`apps::data_dir`)

| Path | Format | Written | Notes |
|---|---|---|---|
| `settings.json` | flat JSON object, compact: `lang`, `theme`, `accent`, `scale`, `glass`, `splash`, `welcome`, `auto_update` (false), `weekly_backup` (true) | `pages::set_setting` (read-modify-write, tmp + rename; unreadable file left alone, damaged one kept as `settings.damaged.json`) | read by every Plume app; see [internals-settings.md](internals-settings.md) |
| `whatsnew.json` | `{"startup_off":bool,"startup_written":bool,"skipped":"v","later":{"version","at"},"seen":"v","auto_failed":"v"}` (`later` may be null) | `State::change` (tmp + rename, only when changed) | read again when another program holds it, and never written over when it cannot be read; damaged file → `startup_off` true (nothing starts); `auto_failed`: the version whose automatic installation did not work; `at` = local seconds since 1970 |
| `whatsnew\<version>\whatsnew.json`, `p-<picture>`, `notes.txt`, `v-<video>.mp4` (`.part` while downloading) | raw files | `news::load`, `fetch_video_in` | only the shown version and `SUITE_VERSION` kept; whole folder deleted by `--unregister` |
| `last-update.json` | [launcher data](../../launcher/data.md) | the installer | what the last run did to each app; read by `outcome.rs`, deleted once said |
| `backups\Settings YYYY-MM-DD.plumepack` | a Plume file marked `part` ([internals-moving.md](internals-moving.md)) | `weekly::make` | the last 4, once a week; no password, token or API key in it (keyboard shortcuts stay); `.work-<pid>\` while it is made |
| `updates\PlumeSetup-<v>.exe` | installer downloads, go-back copy | `plume_update::download`, `verified_previous` | every file deleted at the next start |
| `previous.json` | `{"version","sha256"}` of `PlumeSetup.previous.exe` | `keep_previous` | deleted first, written last; removed after going back |
| `tools-pending` | one app key per line | `tools::set_pending` | apps whose tools were asked for and did not all come |
| `defaults-explained` | `1` | first "Set as default" | the explanation dialog is not shown again |
| `moving\last-restore.json` | `{"stamp","apps":[{"key","aside","moved","written","dirs","made"}],"older":[]}` | `moving_core` (tmp + rename) | "Undo the last restore" |

## Plume folder `%LOCALAPPDATA%\Plume` (`apps::plume_data`, `moving_core::root`)

- Each app's folder (`FEx`, `Music`, `PDF`…; Plume Web's files sit in the root). Read by Move (scan), Today
  (`today.json` of `PUBLISHERS`), Startup page (`settings.json` of Launcher, Clipboard, Passwords, Snap, Replay for shortcuts), card
  menu (opens the folder).
- `.restoring\` during a restore (one left by a power cut goes when Plume Suite opens); `<Dir> (before restore YYYY-MM-DD HH-MM-SS)\` kept copies.
- `tools\` (FFmpeg, yt-dlp, `<tool>.lock`): not written by the hub itself.

## Registry (HKCU)

| Key / value | Written by | Notes |
|---|---|---|
| `Software\Microsoft\Windows\CurrentVersion\Uninstall\Plume` (DisplayName…NoRepair) | `--register`; deleted by `--unregister` | test: `…\Uninstall\PlumeSuiteTest` |
| `Software\Microsoft\Windows\CurrentVersion\Run` value `Plume Suite` = `"<install>\plume-suite.exe" --startup` | `startup::write` | test: `Software\PlumeSuiteTest\Run` |
| same Run key, values `Plume <App>` | Startup page, card menu (`set_start_value`) | `--background` for 9 apps, no argument for "opens its window" |
| `Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run` | read; the hub's value deleted when it switches | odd first byte = off |
| `Software\Microsoft\Windows\CurrentVersion\Themes\Personalize` `EnableTransparency` | read | feather blur |
| file associations | not written by the hub: the app's `--register-defaults` (plume-defaults crate) | `plume_defaults::state` read |

## Shortcuts

Start menu `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Plume Suite.lnk` and `Plume <App>.lnk` (not Web's, which
Web writes). Desktop `Plume Suite.lnk` (`--register --desktop`), and per app from the card menu. Test:
`PLUME_SUITE_DESKTOP`.

## Outside

`.plumepack` files wherever the person saves them (format: [internals-moving.md](internals-moving.md)); report files
`plume-report-<date>.txt` in Downloads (`PLUME_SUITE_REPORT_DIR` in tests).

Not established: whether the installer itself writes `whatsnew.json` before the first launch (the comment in
`welcome::first_launch` says so; it happens through `--register` → `startup::registered`, which sets `seen`).
