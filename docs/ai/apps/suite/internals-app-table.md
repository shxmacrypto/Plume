# suite: the app table, folders and Windows registration

Read this when you add an app to the hub, change the order of the cards, a "Broken" or "Coming soon" app, the Start
menu shortcuts, the desktop shortcut or the "Plume Suite" entry in Settings › Apps.

Code: `src/apps.rs`.

## The table

- `App` enum, 22 variants, `COUNT` = 22. `ALL` is the order of logos and texts (`LOGOS` in `src/ui.rs`, `Strings::desc`
  in `src/i18n.rs`, and every per-app array of the hub are indexed by `app as usize`).
- `RETIRED: [App; 5]` = PDF, Media, Calendar, Notepad, Task: no more updates since 2.3.1 (`App::retired`). The Apps page
  keeps them in a closed section at its end, "Install all" leaves them out; everything else (open, menu, repair, move,
  start with Windows, `apps.json`, the installer) treats them like the others: whoever has one keeps it.
  `tools/versions.py` `RETIRED` holds their last version.
- `SHOWN: [usize; COUNT]` = `[0, 2, 6, 7, 12, 1, 5, 15, 11, 4, 20, 21, 17, 18, 3, 10, 19, 13, 8, 14, 16, 9]`: the order
  of the page, group after group (`list::GROUPS`: Every day, Files, Sound and pictures, The PC), then `RETIRED`, and of the sentences
  that name apps. Tests check it is a permutation, that Mail is in the first 8, and that the groups then `RETIRED` hold it exactly.
- `INFO`: per app (key, name, program, Start menu shortcut): key = installer command-line name (`web`, `fex`…),
  name `Plume X`, program `plume.exe` for Web, else `plume-<key>.exe`, shortcut `<name>.lnk`.
- Methods: `key`, `name`, `exe_name`, `exe()` (in `install_dir()`), `installed()` (= program file exists),
  `shortcut`, `needs()` (only `Boost` → `[Backup]`: the installer installs Backup with it), `needed_by()` (installed
  apps that need this one; used in the removal dialog), `defaults()` (the `plume_defaults::Spec` of Media, Music,
  PDF, Notepad, Cut, Create; others None).
- `mail_ready()`: false only when built with `PLUME_WITH_MAIL=0`. `available()`: Mail needs it, every other app true.
  Not available: card shows "Coming soon", no button.
- `BROKEN: &[(App, Why)]` = `[(App::Viewer, |s| s.broken_viewer)]`. A broken app keeps install/open/remove; its card
  shows the red "Broken" pill and the reason line (translated through `Strings`). Remove the line once fixed.

Other tables keyed by the same apps: `list.rs` `what` (the two or three words of a tile), `pages/autostart_core.rs` `TABLE` (start and shortcuts), `pages/moving_core.rs`
`TABLE` (data to move), `pages/today_core.rs` `PUBLISHERS`, `src/stale.rs` `NEVER_FORCE`, `src/tools.rs`
`has_tools`, and `plume_update::catalog::KEYS` / `plume_update::startup::STARTERS`.

## Folders

| Function | Path |
|---|---|
| `install_dir()` | `%LOCALAPPDATA%\Programs\Plume` (programs, `PlumeSetup.exe`, `PlumeSetup.previous.exe`, font) |
| `plume_data()` | `%LOCALAPPDATA%\Plume` (each app has a folder in it; Plume Web uses the folder itself) |
| `data_dir()` | `%LOCALAPPDATA%\Plume\Suite` (the hub's own data) |
| `setup()` | `install_dir()\PlumeSetup.exe`, the kept installer |
| `suite_exe()` | `install_dir()\plume-suite.exe` |

`running_installed()`: the running exe's folder equals `install_dir()` (lower case, trailing `\` ignored). Only the
installed hub checks updates, tidies, writes the Run entry, scans stale apps.

## Running programs

- `run_setup(args)`: runs the kept installer with `CREATE_NO_WINDOW` (`0x0800_0000`), cwd = install folder, waits,
  returns its exit code. Missing installer: `Err("missing-setup")`.
- `run_app(app, args)`: same for an installed app (`--register-defaults`).
- `open(app)`: starts the app, does not wait.
- `installer_turn()` / `InstallerTurn` / `installer_running()`: one static `AtomicBool INSTALLER`. Every installer run
  (install, remove, update, app update, repair, download of the installer, go back, `--register-defaults`) takes the
  turn first and drops it at the end of its thread; two installers would write the same programs and `.new` files.

## Tidying (`tidy`, `tidy_old`, `tidy_in`)

At start of the installed hub (or the stale test sandbox), before any download: deletes in `install_dir()` every file
whose extension is `old` or `old0`…`old9` (`set_aside`), and every file (not folder) in `data_dir()\updates`
(downloaded installers, `PlumeSetup-<v>.exe`). A file still in use fails to delete and stays for next time.
`tidy_old` (after "Restart them") does only the `.old` part, because a download may be in `updates` then.

## Windows registration (`register`, `unregister`)

`plume-suite.exe --register [--desktop]` is run by the installer after each install or update (COM initialised first):
1. `Plume Suite.lnk` in the Start menu (`%APPDATA%\Microsoft\Windows\Start Menu\Programs`), and a shortcut per
   installed app except Web (Web makes its own with `plume.exe --register`); shortcuts of apps not installed are
   deleted. `--desktop`: also `Plume Suite.lnk` on the desktop.
2. `clean_desktop(false)`: desktop shortcuts of apps no longer installed are removed, only if they point to the app's
   program in the install folder (`link_target` resolves the `.lnk`).
3. Reads `DisplayVersion` of the uninstall key before overwriting it, passes it to `startup::registered` (None = first
   install).
4. Writes `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Plume` (`uninstall_key()`; the name Plume Web used
   since its first versions, so there is one entry): `DisplayName` "Plume Suite", `DisplayVersion` = `SUITE_VERSION`,
   `Publisher` = the owner part of `REPO`, `DisplayIcon` `<plume-suite.exe>,0`, `InstallLocation`, `UninstallString`
   `"<PlumeSetup.exe>" --uninstall-all`, `QuietUninstallString` (+ ` --quiet`), `URLInfoAbout`, `URLUpdateInfo`,
   `HelpLink` (GitHub repo, releases, issues), `EstimatedSize` (KB of the top-level files only), `NoModify` 1,
   `NoRepair` 1. Exit 0 when all succeeded, else 1.

`--unregister` (uninstall of the whole suite): deletes the Start menu shortcuts, the desktop `Plume Suite.lnk`, every
desktop app shortcut pointing into the install folder (`clean_desktop(true)`), runs `startup::unregistered()` and
deletes the uninstall key tree. Exit 0.

Desktop shortcut of one app (card menu): `desktop_link(app)`, `on_desktop`, `set_on_desktop` (same `IShellLinkW`
shortcut as the Start menu's: target, working folder, icon, description).

Test variables: `PLUME_SUITE_TEST_KEY` (uninstall key `...\Uninstall\PlumeSuiteTest`), `PLUME_SUITE_DESKTOP` (another
desktop folder).
