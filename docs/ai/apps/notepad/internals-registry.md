# apps/notepad: replacing Windows Notepad (IFEO), file types, sign-in, and their undo

Read this when you change anything Plume Notepad writes in the registry: the Image File Execution Options redirection of notepad.exe, the "Open with"/Default apps registration, the Run value for pads, or `--unregister`.

Code: `src/registry.rs` (plans), `src/protect.rs` (the protected copy), `src/main.rs` (`--set-default`, `--unregister`, `set_default_elevated`), `src/sys.rs` (`run_elevated`), `src/model.rs` (roots), settings switches in `src/ui/mod.rs` (`App::set_default`, `App::default_apps`, `App::set_autostart`).

## Plans

Every change is a list of `Op` (`Set { key, name, value }`, `Delete { key, name }`, `DropIfEmpty { key }`, `DropTree { key }`) applied by `registry::apply(root, ops)` on a `Root { machine, prefix }`. `Root::machine()` = HKLM, `Root::user()` = HKCU, `Root::test(prefix)` = `HKCU\<prefix>`. A missing value or key counts as success when deleting. Values are REG_SZ.

Roots (`src/model.rs`): `model::machine_root()` and `model::user_root()` are the real hives in a release build; in a `test-hook` build always test roots: `PLUME_NOTEPAD_TEST_HKLM` (default `Software\PlumeNotepadTest\HKLM`) and `PLUME_NOTEPAD_TEST_HKCU` (default `Software\PlumeNotepadTest\HKCU`), both under HKCU. Unit tests use `Software\PlumeNotepadUnitTest\<name>-<pid>`.

## The notepad.exe redirection (IFEO)

- Key `registry::IFEO` = `SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\notepad.exe` (HKLM: applies to every account of the PC).
- Value `Debugger` = `registry::debugger_cmd(<protected copy>)` = `"%ProgramFiles%\Plume\Notepad\plume-notepad.exe" --ifeo` (see "The protected copy" below). `own_name` maps a running file set aside by an update (`plume-notepad.old`, `.oldN` with one digit) back to `plume-notepad.exe`, so the value never points at a file that will be deleted (test `the_replacement_never_points_at_the_program_an_update_set_aside`).
- `registry::read_ifeo(root)` → `IfeoNow { exists, debugger, filters: [(subkey, FilterFullPath, Debugger)] }`. Windows 11 keeps filter subkeys there (the Store Notepad, `UseFilter`).
- `registry::ifeo_plan(on, now, cmd)`:
  - on: set `Debugger` on the key, and on every filter subkey whose `FilterFullPath` ends with `notepad.exe` (case-insensitive);
  - off: delete `Debugger` from filter subkeys whose value `is_ours` (contains `plume-notepad`, case-insensitive), delete the key's own `Debugger` if ours, then `DropIfEmpty` the key. Another program's Debugger is never removed (test `someone_elses_debugger_is_not_removed`); Windows' own values stay (test `ifeo_keeps_what_windows_put_there`).
- `registry::replacement(now, protected)` → `Replacement::{Off, On, Unprotected}`: `On` when the key's `Debugger` is ours (`is_ours`) and its program (`registry::debugger_exe`, first word without quotes) is the protected copy; `Unprotected` when ours but another path (what 1.9.0 and before wrote: the person's own folder); else `Off`. `App::read_default` sets `App.default_on` and `App.default_unprotected` when the window opens, when the settings page opens and after a change. `registry::ifeo_on` (ours, any path) remains for the test socket.
- `Unprotected`: the switch shows off, with the text "Windows starts Plume Notepad from a folder your account can change. Turn this on to move it to a protected folder (an administrator's permission is asked).", also shown once as a toast when the window first comes to the front. Turning the switch on repairs it. Nothing is elevated without that click.

### The protected copy (`src/protect.rs`)

- Path: `protect::protected_exe()` = Program Files from `SHGetKnownFolderPath(FOLDERID_ProgramFiles)` + `Plume\Notepad\plume-notepad.exe`. A test build uses only `PLUME_NOTEPAD_TEST_PROGRAMFILES` (no variable: no protected path at all).
- `protect::install(src)` (the administrator's step, `set_default_here(true)`): each folder (`Plume`, `Plume\Notepad`) is made with `create_dir` (permissions inherited from Program Files) and given the Administrators group as owner (`own_by_administrators`); an existing one must be a plain folder (no reparse point) that ordinary users cannot change (`path_writable_by_users`). The program is written to `plume-notepad.exe.new-<pid>-<n>`, flushed, owned by Administrators, checked, then put in place; an older copy is renamed `….old-<pid>-<n>` (a running program can be renamed) and deleted now or at the next restart (`MoveFileExW` with `MOVEFILE_DELAY_UNTIL_REBOOT`). The same bytes already there: nothing written. Run by the copy itself: nothing to copy. Any failure: no registry change, exit code 1, "Couldn't change it".
- `protect::path_writable_by_users(path)`: reads owner and DACL (`GetNamedSecurityInfoW`); writable when there is no DACL, when the owner is an ordinary account, or when an "allowed" entry that applies to the object itself (not inherit-only) grants write, append, delete, delete-child, change permissions, change owner, generic write or generic all to Everyone (`S-1-1-0`), Authenticated Users (`S-1-5-11`), Users (`S-1-5-32-545`), Guests (`S-1-5-32-546`), Interactive (`S-1-5-4`) or the person's own account. Unreadable = writable.
- `protect::uninstall()` (turning off, `--unregister`): removes `plume-notepad.exe` and its `.new-`/`.old-` files from `Plume\Notepad` (in use: at the next restart), then the folder (at the next restart if files wait), then `Plume` if empty. Other files in the folder stay.
- Who works when Windows starts the copy with `--ifeo` (`protect::handoff_target`): in an ordinary process (not elevated, not SYSTEM, LOCAL SERVICE or NETWORK SERVICE: `protect::privileged`, unknown counts as privileged) and when the person's own `%LOCALAPPDATA%\Programs\Plume\plume-notepad.exe` exists (`protect::user_exe`, `FOLDERID_LocalAppData`; test build: `PLUME_NOTEPAD_TEST_USERAPP`) and is not this program, that program is started with the same raw arguments; otherwise the copy is the editor itself. A privileged process never starts a program from a folder the person can change; its settings and session files are only data.

### Turning it on or off from the window

Settings › Windows Notepad › "Open Plume Notepad instead of Windows Notepad" → `App::set_default(on)`:
- release build: a thread runs `set_default_elevated(on)`: done in place (`set_default_here`) only when this process is privileged and is the protected copy itself; else `sys::run_elevated("--set-default on|off")` = `ShellExecuteExW` verb `runas` on its own exe, hidden, waits for it. Result: `Some(true)` done, `Some(false)` ran but failed, `None` refused at the UAC prompt (toast "Windows did not allow it"). While waiting the switch shows "Waiting for Windows…" (`default_busy`).
- test build: `set_default_here` directly, on the test HKLM root and the test Program Files, no prompt.
- Toasts: "Windows now opens Plume Notepad instead of Notepad", "Windows Notepad is back", "Couldn't change it".

`plume-notepad.exe --set-default on|off` (first argument, run elevated) = `set_default_here(on)`: on: `protect::install(current exe)` then the plan with the protected copy's command; off: the plan, then `protect::uninstall()`. Exit 0 on success, 1 otherwise.

### How Windows starts it

Windows runs `"<exe>" --ifeo <path of notepad.exe> [notepad arguments]`. `parse_args` takes `--ifeo` only as the first argument (case-insensitive; the raw command line from `sys::raw_args`, i.e. `GetCommandLineW` minus the exe, must start with it), sets `Args.ifeo`, then `registry::ifeo_args`: skips the notepad path (quoted or not), then `registry::notepad_args`: switches `/A`, `/W`, `/.setup` skipped, `/P` = print on the default printer, `/PT <file> <printer> <driver> <port>` = print on that printer; the rest is the file name, quotes trimmed, spaces allowed unquoted. A file name starting like a switch but longer (`/photos.txt`) is a file. Printing runs without a window and exits (see [internals-print.md](internals-print.md)).

### Until the file is closed (`src/wait.rs`)

Windows gives the caller the process of the `Debugger`, and callers such as git wait for its end. So with a file, the process started with `--ifeo` never is the window: it starts another one (the person's program, else itself; not itself for a print, done here) with the same arguments and `PLUME_NOTEPAD_WAIT` = the name of a semaphore, and waits (`wait::start`; its exit code is the other one's when that one ended, as a print does). That second process, when a window is there, hands the file over, then sends `wait\n<semaphore of its own>\n<file>` and waits too (`wait::until_closed`); else it becomes the window. The window keeps `App.waits` (`wait::Waited`: a tab and its semaphore): one added when the request is taken, one more when it is dropped: tab closed (`App::remove_tab`), window closed or hidden (`WM_CLOSE`), file that could not be opened. The one that waits also stops when the window's process ends, or after 5 s when nobody takes the request (a running Plume Notepad of an older version). Without a file, and without `--ifeo`, nothing waits.

The protected copy is only refreshed when the switch is turned on: one made before 2.3.1 starts the person's program and ends at once.

## "Open with" and Default apps (HKCU)

`App::default_apps` ("Choose…" in settings) applies `registry::assoc_plan(true, exe)` to the user root, calls `sys::assoc_changed` (`SHChangeNotify(SHCNE_ASSOCCHANGED)`), then opens `ms-settings:defaultapps?registeredAppUser=Plume%20Notepad` (falls back to `ms-settings:defaultapps`). Windows lets only the user pick the default; the app never writes UserChoice.

Keys written (`Software\Classes` = `CLASSES`):
- `PlumeNotepad.txt` (`PROGID`): default "Text document"; `DefaultIcon` = `"<exe>",0`; `shell\open\command` = `"<exe>" "%1"`; `shell\print\command` = `"<exe>" /p "%1"`; `shell\printto\command` = `"<exe>" /pt "%1" "%2" "%3" "%4"`.
- `Applications\plume-notepad.exe`: `FriendlyAppName` = `Plume Notepad`, `shell\open\command`, `SupportedTypes\<ext>`.
- `<ext>\OpenWithProgids` value `PlumeNotepad.txt` for each of `TYPES`: `.txt .log .ini .md .csv .json .xml .cfg .conf .nfo`.
- `Software\Plume\Notepad\Capabilities` (`CAPS`): `ApplicationName`, `ApplicationDescription` "A fast plain-text editor, with sticky pads.", `FileAssociations\<ext>` = `PlumeNotepad.txt`.
- `Software\RegisteredApplications` value `Plume Notepad` = the capabilities path.
Off (`assoc_plan(false)`): drops the ProgID and Applications trees, the RegisteredApplications value, `Software\Plume\Notepad` (and `Software\Plume` if empty), and each `OpenWithProgids` value (keys removed only if empty; an existing `.txt` default stays, test `run_key_and_associations`).

The same ProgID and extensions are declared in `plume_defaults::NOTEPAD` (Plume Suite and the installer call `--register-defaults` / `--unregister-defaults`, handled first in `main` by `plume_defaults::switch`).

## Pads at sign-in (HKCU Run)

`registry::RUN` = `Software\Microsoft\Windows\CurrentVersion\Run`, value `RUN_VALUE` = `Plume Notepad`, data `"<exe>" --background` (`set_run`, `plume_ui::startup`: off too when Windows' own list of startup apps says off). Switch "Open my pads when I sign in" → `App::set_autostart`. `registry::run_on` is also what keeps the process alive (tray icon) when the main window is closed (`Shared::keep_alive`).

## `--unregister` (the uninstaller's call, `main::unregister`)

1. Run value removed, association plan off, `assoc_changed`.
2. HKLM IFEO plan off, then `protect::uninstall()`; if writing HKLM fails (not elevated), `run_elevated("--set-default off")` instead (a UAC prompt; release build only).
3. A running Plume Notepad is told `quit` (window message to the window marked `PlumeNotepadWindow`) and waited for up to 5 s (50 × 100 ms).
Exit code always 0.
