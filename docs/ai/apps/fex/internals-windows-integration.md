# fex: Windows integration (right-click entry, default explorer, Win+E)

Read this when you change what Plume FEx writes in the registry, the Win+E watcher, or the install / uninstall commands (`src/shell/integration.rs`, `src/shell/hotkey.rs`, `src/main.rs`).

## Where it writes

Everything under `HKCU\Software\Classes` (no admin rights) through `Classes`. `Classes::user`:

- `PLUME_FEX_CLASSES_ROOT` set and not blank → that key instead (tests);
- else `PLUME_FEX_PROFILE` set → `None`: a test profile never touches the registry and the menu entries are hidden;
- else the real `Software\Classes`.

`Classes::real` is true only for the real base: only then are the Run key, the watcher process and `SHChangeNotify(SHCNE_ASSOCCHANGED)` used. With a scratch base, the Run value goes to `<base>\Run`.

## Right-click entry ("Open in Plume FEx")

Verb `PlumeFEx` (`VERB`) under `Directory\shell`, `Directory\Background\shell`, `Drive\shell` (`PLACES`):

| Value | Data |
|---|---|
| `<place>\shell\PlumeFEx` (default) | label in the UI language (`open_in_fex`) |
| `<place>\shell\PlumeFEx` `Icon` | `"<exe>",0` |
| `<place>\shell\PlumeFEx\command` (default) | `"<exe>" "%1"` (`%V` for the folder background) |

`has_entry` compares the `Directory` command with this exe's command (case-insensitive): another copy elsewhere is not "registered". Removing deletes the three verb trees.

## Default explorer

`make_default(exe, label)`:

1. Backup (`Backup`): default verb of `Directory\shell` and `Drive\shell` (ignored if already `PlumeFEx`), Win+E command `CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow\command` (default value, ignored if it is already ours) and its `DelegateExecute` (ignored if empty).
2. Write: right-click entry; `Directory\shell` and `Drive\shell` default = `PlumeFEx`; Win+E command = `"<exe>"`; `DelegateExecute` = empty string (an empty value overrides Windows' own delegate); Run value `Plume FEx Win+E` = `"<exe>" --hotkey` and start the watcher.
3. Any failure → `restore(backup)` and `None`.

The backup is stored in settings (`explorer_backup`) with `get_or_insert`: a backup kept from an earlier activation is never replaced (it is the original state).

`restore(backup)`: stop the watcher and delete the Run value first; put back or delete the two default verbs; Win+E: put back the old command and delegate, or delete the command tree and then the empty parent keys up to the CLSID (`remove_if_empty`). The right-click entry stays.

`is_default` = entry registered for this exe and both default verbs equal `PlumeFEx`.

`heal(exe, label)` (every start, in `App::new`): if the registered command points to another exe path (program moved), rewrite the entry; if default, also the Win+E command and the Run value.

The `…` menu toggles (`App::windows_integration`): "Add Open in Plume FEx to the right-click menu of folders" (`cmd::CONTEXT_ENTRY`) and "Open folders and Win+E with Plume FEx" (`cmd::DEFAULT_EXPLORER`). Turning off the entry while default also leaves the default role. Toasts: `default_on`, `default_off`, `registry_failed`.

## Win+E watcher (`plume-fex.exe --hotkey`)

Reason (module comment): from Windows 11 25H2, Explorer keeps Win+E and no longer reads the registered command.

- One instance: mutex `Local\PlumeFExWinE`. Message-only window of class `PlumeFExWinE`.
- Low-level keyboard hook (`WH_KEYBOARD_LL`) unless `PLUME_FEX_NO_HOOK`. On a non-injected E key-down with a Windows key held and no Ctrl, Alt or Shift: send key 0xE8 (`MASK`, no function; it stops the Start menu opening when Win is released), swallow the E, post `WM_APP + 1` (`WM_OPEN`) to the window, which spawns `plume-fex.exe` with no argument. Repeats and the E key-up are swallowed while held.
- Timer every 30 s: if Plume FEx is no longer the default explorer (`still_default`), the watcher closes itself.
- `hotkey::start` spawns it if no window of its class exists; `hotkey::stop` posts `WM_CLOSE` and waits up to 3 s plus 300 ms so its exe can be deleted.

## Command-line roles used by the installer

| Command | Effect | Exit code |
|---|---|---|
| `plume-fex.exe --make-default` | as the menu option; stores the backup in settings | 0 (also when `Classes::user` is `None` or already default), 1 on failure |
| `plume-fex.exe --unregister` | if default or a backup exists: `restore(backup or empty)`; then removes the right-click entry. Settings and index are kept | 0 |

The comments say `PlumeSetup.exe` runs `--make-default` when Plume FEx is installed from Plume Suite and `--unregister` before deleting the program.

## Tests

`src/shell/integration.rs`: `right_click_entry`, `default_explorer_and_back`, `tests_never_get_the_real_registry` (scratch keys under `Software\PlumeFEx-Test\...`). UI: `tests/ui/test_windows_integration.py`.
