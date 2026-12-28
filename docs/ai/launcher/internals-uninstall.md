# launcher (installer): uninstall, and what each app is asked to undo
Read this when you change how an app is removed, add an app that changes Windows (startup, file types, shell menus), or debug something left behind after removal.

Code: `launcher/src/main.rs`, functions `uninstall`, `uninstall_all`, `cleanups`, `start_cleanup`, `fex_cleanup`, `defaults_cleanup`, `notepad_off`, `notepad_replaced`, `shared_loader`. Data stays (everything under `%LOCALAPPDATA%\Plume\<App>`), except the two folders named below and what Plume Replay's own switch deletes (its row).

## What each app is asked to undo (`ONES[i].unregister`, `DEFAULTS`)

| Key | Program | Own switch run before deletion | Also `--unregister-defaults` | Installer's own clean-up afterwards |
|---|---|---|---|---|
| `web` | `plume.exe` | `--uninstall` (`--quiet` when quiet): its own full uninstall | no | Run value |
| `fex` | `plume-fex.exe` | `--unregister` | no | `fex_cleanup` + Run value |
| `viewer` | `plume-viewer.exe` | `--unregister` | no | Run value |
| `music` | `plume-music.exe` | none | yes | `defaults_cleanup` (incl. `Software\Classes\plume-music`) + Run value; `WebView2Loader.dll` deleted if Plume Web is absent |
| `drop` | `plume-drop.exe` | none | no | Run value |
| `launcher` | `plume-launcher.exe` | `--unregister` | no | Run value |
| `passwords` | `plume-passwords.exe` | `--unregister` | no | Run value |
| `media` | `plume-media.exe` | `--unregister-open-with` | yes | `defaults_cleanup` + Run value |
| `task`, `clean`, `convert`, `cut`, `create`, `pdf`, `mail` | `plume-<key>.exe` | none | cut, create, pdf: yes | Run value; convert: `HKCU\Software\Classes\*\shell\PlumeConvert` tree deleted; cut/create/pdf: `defaults_cleanup` |
| `backup`, `clipboard`, `calendar` | `plume-<key>.exe` | `--unregister` | no | Run value |
| `notepad` | `plume-notepad.exe` | `--unregister` | yes | `defaults_cleanup` + Run value; guarded by the Notepad rule below |
| `snap` | `plume-snap.exe` | `--unregister`: gives Print Screen back to Windows as it was, removes the Run value, quits the one that runs | no | Run value |
| `replay` | `plume-replay.exe` | `--unregister`: removes the Run value, asks the one that runs to quit and waits up to 5 s for it, then deletes `thumbs` and `copies` in its data folder (small pictures, copies made to be pasted) | no | Run value |
| `boost` | `plume-boost.exe` | `--undo-all` (puts back every Windows setting it changed; 0: all of it) | no | Run value; guarded by the Boost rule below |

What each app's own switch does is in that app's `interfaces.md`.

## `uninstall(app, dir, quiet, ask, t)` step by step

`ask`: the person can answer Plume Boost's question even when the rest is quiet (`uninstall_all` passes `quiet = true` and says the rest itself).

1. **Notepad rule** (key `notepad`, not sandboxed): `notepad_off(present, still_on, rewrite, unregister)` with `still_on` = `notepad_on_in(dir)`: Windows Notepad is replaced by **the program in the person's folder**:
   - not so → go on (also when the replacement starts Plume Notepad's protected copy elsewhere, which works without this program);
   - so, and program missing → rewrite it from the payload (`App::write`); if that fails → keep;
   - run `plume-notepad.exe --unregister` (asks Windows for admin permission; waited for at most `UNDO_LIMIT`), then read again;
   - still so → message `notepad_still_on` (unless quiet), return 6.
   `notepad_debuggers(HKLM, IFEO)` reads `SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\notepad.exe` value `Debugger`, and the same value in every subkey (Windows 11 filters); values containing `plume-notepad` (any case) are Plume Notepad's (`notepad_on`: one or more). `notepad_needs_folder` reads the program of each value (quoted, or up to ` --`): up to 1.9.0 it is `<dir>\plume-notepad.exe`; since 2.0.0 Plume Notepad points at a protected copy `%ProgramFiles%\Plume\Notepad\plume-notepad.exe`. A value whose program cannot be read counts as the person's. Read only.
   After the program is removed (or found already gone), if Windows Notepad is still replaced (the protected copy, permission refused) and not quiet: box `i18n::notepad_protected` (English, French for French; the other languages show English until they are added).
2. **Program already gone** (`!installed`; Plume Boost whose `%LOCALAPPDATA%\Plume\Boost\undo.json` still has entries is written back first, and goes on to step 4; it cannot be written back → the question of the Boost rule, or on with this step when nobody can answer): for `One` apps `shared_loader`; then `cleanups(app)` (not sandboxed), and for Plume Web `web_cleanup` below; return 0. The app's own switch cannot run then: only the installer's clean-ups happen.
3. **Plume Web**: sandbox → delete `plume.exe` (and `WebView2Loader.dll` if `plume-music.exe` is absent), return 0. Otherwise run `plume.exe --uninstall [--quiet]`; a non-zero code is returned as is; then wait until `plume.exe` is gone (`gone_within`, 6 s; it deletes itself about 2 s after it exits), delete it if it is still there, then `cleanups`.
4. **Other apps**: run `--unregister-defaults` if in `DEFAULTS`; run `ONES[i].unregister` if not empty (both through `run_within`, at most `UNDO_LIMIT` = 180 s each, long enough to answer an administrator's prompt; past it the installer goes on and leaves the program running, whose file then cannot be deleted: exit 4); **Boost rule**: anything but 0 from `--undo-all` (administrator's permission refused, a setting that would not go back; -1, it could not run or ran too long, counts only while `undo.json` has entries) → the question `Strings::boost_text` "Try again / Remove it anyway / Cancel" (`boost_off`); Cancel, or nobody to ask → the program stays, return 8; FEx: `fex_cleanup`; Convert: delete `*\shell\PlumeConvert`. Then try to delete the program 20 times, 150 ms apart (an app that just quit may still hold its file). Failure → message `close_app` with `{app}` (unless quiet), return 4. Then `shared_loader`, `cleanups`.
5. If `plume-suite.exe` exists (not sandboxed): `plume-suite.exe --register` (shortcuts of removed apps disappear). Return 0.

## `cleanups(app)`

- `start_cleanup(RUN, RUN_APPROVED, app.name(), exe)`: deletes `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value named after the app (`Plume Music`…) **only if its command contains the app's exe name**; then, once no such value is left, deletes the same name under `…\Explorer\StartupApproved\Run` (Windows' on/off mark). A value of that name that starts another program stays (test `a_removed_app_leaves_no_start_with_windows`).
- `fex` → `fex_cleanup`; `convert` → delete `Software\Classes\*\shell\PlumeConvert`; apps of `DEFAULTS` → `defaults_cleanup`.

## `fex_cleanup`

Runs even if FEx's own `--unregister` could not. Only Plume FEx's own entries:

1. Finds the message-only window of class `PlumeFExWinE` (the Win+E watcher), posts `WM_CLOSE`, waits up to 3 s (30 × 100 ms).
2. Deletes Run value `Plume FEx Win+E`.
3. `Software\Classes\Directory\shell` and `Drive\shell`: default value deleted only if it is `PlumeFEx`.
4. Trees `Directory\shell\PlumeFEx`, `Directory\Background\shell\PlumeFEx`, `Drive\shell\PlumeFEx` deleted.
5. `Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow` (Win+E): deleted only if its `command` contains `plume-fex.exe`; then its parents `shell` and the CLSID key, which Windows refuses if not empty.

## `defaults_cleanup(name, key, progids)`

From the `DEFAULTS` row: delete `RegisteredApplications\<name>`, the tree `<key>\Capabilities`, and each `Software\Classes\<progid>` tree. Parent keys are left (`--unregister-defaults` removes them when empty). Rows:

| Key | Name | Capabilities parent | ProgIDs / schemes |
|---|---|---|---|
| media | Plume Media | `Software\Plume\Media` | `PlumeMedia.Photo`, `PlumeMedia.Video` |
| music | Plume Music | `Software\Plume\Music` | `PlumeMusic.Audio`, `plume-music` |
| pdf | Plume PDF | `Software\Plume\PDF` | `PlumePDF.Document` |
| notepad | Plume Notepad | `Software\Plume\Notepad` | `PlumeNotepad.txt` |
| cut | Plume Cut | `Software\Plume\Cut` | `PlumeCut.Project` |
| create | Plume Create | `Software\Plume\Create` | `PlumeCreate.Project` |

Must match `crates/plume-defaults` (see [../crates/plume-defaults/data.md](../crates/plume-defaults/data.md)).

## `uninstall_all(dir, quiet, t)`

1. Unless quiet: Yes/No box `uninstall_ask` (`MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2`); No → 1.
2. `plume-suite.exe` missing → written back from the payload (`write_back`). For every app in order (`removal_order`: Web, then `ONES`; Web last when `plume-suite.exe` could not be written back): `uninstall(app, dir, quiet = true, ask = !quiet, t)`. First non-zero code: box `notepad_still_on` or `close_then_uninstall` (unless quiet, or 8: the person has just chosen it) and return that code. The remaining apps stay installed.
3. Not sandboxed: `plume-suite.exe --unregister` (Start menu shortcuts and the `Software\Microsoft\Windows\CurrentVersion\Uninstall\Plume` entry; `apps/suite/src/apps.rs` `unregister`). It could not run → `suite_cleanup`: the shortcuts, the Run value and the entry named `Plume Suite` go anyway.
4. Deletes `%LOCALAPPDATA%\Plume\Suite\updates` (downloaded installers) and `%LOCALAPPDATA%\Plume\tools` (yt-dlp, FFmpeg shared by Web, Music, Convert, Cut).
5. `remove_programs(dir)`: deletes only Plume's files (`plumes`, 10 tries 100 ms apart each), then removes the folder only if it is empty. Plume's files (`program_names`): `plume-suite.exe`, `plume.exe`, `WebView2Loader.dll`, `InterVariable.ttf`, `InterVariable-OFL.txt`, `PlumeSetup.exe`, `PlumeSetup.previous.exe`, every `ONES` exe (Mail included), and for each the leftovers `<stem>.new`, `<stem>.old`, `<stem>.old0`…`.old9` (`write_file`) and `<stem>.download` (Plume Suite's `write_atomic`). Anything else (the person's files, sub-folders) stays, and so does the folder.
6. Plume's files still open (this installer, when it runs from the folder) → hidden `cmd` started in the folder **above** (`dir.parent()`) with `leftover_command`: `/c ping -n 3 127.0.0.1 >nul & del /f /q "Plume\<name>"… & rmdir "Plume"`. No path is in the command line (cmd would expand `%`); names come from `plumes` only. `rmdir` without `/s` fails if anything else is left.
7. Unless quiet: box `notepad_protected` if Windows Notepad is still replaced, then `uninstalled`. Return 0.

## `web_cleanup(root, start_menu, desktop, suite)`

Plume Web removed while `plume.exe` is already gone: what its own `--uninstall` undoes (`apps/web/src/setup.rs` `uninstall`, `apps/web/src/defbrowser.rs` `unregister`) goes anyway:

- shortcuts `Plume Web.lnk` and `Plume.lnk` (name before 1.3.2) in the Start menu (`%APPDATA%\Microsoft\Windows\Start Menu\Programs`) and on the desktop (`User Shell Folders` value `Desktop`);
- trees `Software\Classes\PlumeHTML` and `Software\Clients\StartMenuInternet\Plume`;
- `RegisteredApplications` value `Plume`, only if it points at `Software\Clients\StartMenuInternet\Plume\Capabilities`;
- value `PlumeHTML` of `Software\Classes\<ext>\OpenWithProgids` for `.htm .html .shtml .xht .xhtml` (`WEB_FILES`);
- `Software\Microsoft\Windows\CurrentVersion\Uninstall\Plume` only without Plume Suite and only if its `DisplayName` is `Plume Web` (with the suite that key is the suite's entry).

`root` prefixes the keys (tests).

## `shared_loader`

`WebView2Loader.dll` is shared by Plume Web and Plume Music (Music reads long playlists in a hidden WebView2 page; comment in `App::write`). Removing Music deletes it only if `plume.exe` is absent; removing Web (sandbox path) deletes it only if `plume-music.exe` is absent. Outside the sandbox, Web's own `--uninstall` (`apps/web/src/setup.rs`) deletes `plume.exe` (and the DLL unless `plume-music.exe` is there) through a delayed `cmd` about 2 s after it exits; the installer waits for it before it returns.
