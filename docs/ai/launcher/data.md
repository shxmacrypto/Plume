# launcher (installer): files and registry
Read this when you need every file the installer writes or deletes and every registry key it reads or removes.

The installer keeps no settings: what is installed is simply which programs exist in the folder.

## Files written

`dir` = `%LOCALAPPDATA%\Programs\Plume` (`local_appdata().join("Programs\\Plume")`).

| File | Written by | Note |
|---|---|---|
| `plume-suite.exe` | `write_suite` (always), `--repair suite` | the hub |
| `InterVariable.ttf`, `InterVariable-OFL.txt` | `write_suite`, `--repair font` | the shared font (SIL OFL) and its licence |
| `PlumeSetup.exe` | `write_suite` | copy of the running installer, unless it already runs from there |
| `PlumeSetup.previous.exe`, and `%LOCALAPPDATA%\Plume\Suite\previous.json` (`{"version","sha256"}`) | `keep_before` | the `PlumeSetup.exe` that was there, when it is older than this one; for "Go back" in Plume Suite |
| `plume.exe`, `WebView2Loader.dll` | `App::Web.write` | Plume Web |
| `plume-<app>.exe` | `App::One.write` | one per app of `ONES`; `music` also writes `WebView2Loader.dll` |
| `%LOCALAPPDATA%\Plume\Suite\last-update.json` | `report::write` | what a run did (not `--install`, `--repair`): `{"format":1,"version","finished":bool,"time":unix,"plan":[keys],"apps":[{"key","state":"same\|updated\|open\|failed","was","now","why":"in_use\|disk_full\|damaged\|other","error"}]}`; written before the work (`finished` false, `plan`) and after it; read by Plume Suite (`outcome.rs`) |
| `<stem>.new` | `write_file` | transient; removed on failure |
| `<stem>.old`, `<stem>.old1`…`.old9` | `write_file` | the previous program, when still running; deleted by Plume Suite's `tidy` later, or by the next write |

## Files and folders deleted

| What | When |
|---|---|
| `plume-<app>.exe` (20 tries, 150 ms apart) | `--uninstall <app>` |
| `WebView2Loader.dll` | removing Music while Web is absent (`shared_loader`); sandbox Web removal while Music is absent |
| `%LOCALAPPDATA%\Plume\Suite\updates` (whole folder) | `--uninstall-all` |
| `%LOCALAPPDATA%\Plume\tools` (yt-dlp, FFmpeg) | `--uninstall-all` |
| Plume's files in `dir` (programs, font, kept installers, `.new`/`.old*`/`.download` leftovers), then `dir` if empty | `--uninstall-all` (`remove_programs`; files still open by a delayed `cmd` run from the parent folder) |

Data folders `%LOCALAPPDATA%\Plume\<App>` are never touched, nor files of `dir` that are not Plume's. Removing Plume Web when `plume.exe` is already gone also deletes its `Plume Web.lnk`/`Plume.lnk` shortcuts (Start menu, desktop).

## Registry read

| Key (HKCU unless said) | Value | Why |
|---|---|---|
| `Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders` | `Local AppData` (expanded) | `real_local_appdata`: is `LOCALAPPDATA` the real one? (sandbox guard) |
| HKLM `SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\notepad.exe` and its subkeys | `Debugger` | is Windows Notepad replaced by Plume Notepad? |
| `Software\Microsoft\Windows\CurrentVersion\Run` | `<app name>` | does it start this app's exe? |
| `Software\Classes\Directory\shell`, `Drive\shell` | default | `PlumeFEx`? |
| `Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow\command` | default | contains `plume-fex.exe`? |

## Registry deleted (only on uninstall, never in the sandbox)

All under HKCU. Details and conditions in [internals-uninstall.md](internals-uninstall.md).

| Key / value | Condition |
|---|---|
| `Software\Microsoft\Windows\CurrentVersion\Run` value `<app name>` | its command contains the app's exe name |
| `Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run` value `<app name>` | no Run value of that name is left |
| `Run` value `Plume FEx Win+E` | removing FEx |
| `Software\Classes\Directory\shell` and `Drive\shell` default value | removing FEx, value is `PlumeFEx` |
| trees `Software\Classes\{Directory, Directory\Background, Drive}\shell\PlumeFEx` | removing FEx |
| `Software\Classes\CLSID\{52205fd8-…}\shell\opennewwindow` (and empty parents) | removing FEx, command is FEx's |
| tree `Software\Classes\*\shell\PlumeConvert` | removing Convert |
| Plume Web's browser registration (`Software\Classes\PlumeHTML`, `Software\Clients\StartMenuInternet\Plume`, `RegisteredApplications\Plume`, `PlumeHTML` in `OpenWithProgids`, its own Uninstall entry) | removing Web when `plume.exe` is already gone (`web_cleanup`) |
| the Uninstall entry named `Plume Suite`, the Run value `Plume Suite` | `--uninstall-all` when `plume-suite.exe --unregister` could not run (`suite_cleanup`; the shortcuts go too) |
| `Software\RegisteredApplications` value `<app>`; tree `Software\Plume\<Key>\Capabilities`; trees `Software\Classes\<ProgID>` | removing media, music, pdf, notepad, cut, create (`DEFAULTS`) |

## Registry written

None directly. Writes happen through the programs it runs: `plume-suite.exe --register` (shortcuts, `Software\Microsoft\Windows\CurrentVersion\Uninstall\Plume` with `UninstallString` = `"<dir>\PlumeSetup.exe" --uninstall-all`, `QuietUninstallString`, `DisplayVersion`, `NoModify` = 1, `NoRepair` = 1, `EstimatedSize`…), `plume.exe --register` (browser), `plume-music.exe --register-links` ([../crates/plume-defaults/data.md](../crates/plume-defaults/data.md)), `plume-fex.exe --make-default`.

Plume's programs have no console, so none shows. `cmd` has one: it is started with `NO_WINDOW` (`src/main.rs`), or a terminal window would open on the screen. The tests: [tests.md](tests.md).

## Build inputs

`payload.bin` and `payload.rs` in cargo's `OUT_DIR` (generated, see [internals-payload.md](internals-payload.md)); `assets/brand/plume-suite.ico`; `assets/fonts/InterVariable.ttf`, `assets/fonts/OFL.txt`.
