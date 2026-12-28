# launcher (installer): command line, exit codes, environment
Read this when you run `PlumeSetup.exe` from another program (Plume Suite, Plume Web, plume-update, winget, a test) or add a switch.

Program `PlumeSetup.exe` (crate `plume-launcher` in `launcher/`, `[[bin]] name = "PlumeSetup"`), Windows subsystem (no console; only its test program has one, [why](tests.md)). This is the **installer**, not the Plume Launcher app (`apps/launcher`, `plume-launcher.exe`).

## Switches (`main` in `src/main.rs`)

Arguments are lower-cased first. Checked in this order; the first match wins.

| Command line | Does | Window |
|---|---|---|
| `--uninstall-all [--quiet\|/s]` | removes every app, then the suite, then the programs folder ([internals-uninstall.md](internals-uninstall.md)) | Yes/No question unless quiet; message boxes on failure and at the end unless quiet |
| `--uninstall <app>` | removes one app (`uninstall`); data stays | only a "close it" or Notepad box, unless quiet |
| `--list` | prints JSON to stdout (see below); writes nothing | none |
| `--repair <what>…` | rewrites only these files, then `register` (`repair`) | none |
| `--install <app>` | writes the suite, the apps already installed, the app and its `needs`; registers; FEx gets `--make-default` | none (errors silent) |
| `--update` | writes the suite and every installed app; registers | none |
| `--update <app>…` | the suite and these apps only, if installed (`update_keys`) | none |
| (nothing), `--quiet`, `/s`, `--no-desktop` | first install or update of everything installed, then opens Plume Suite | the questions and the result ([features.md](features.md)); nothing at all when silent |

`<app>` is a key of `ONES` or `web`: `fex viewer music drop launcher passwords media task clean backup clipboard pdf calendar convert notepad cut create boost snap replay mail`, plus `web`. Names after `--update` or `--repair` are read until the next argument starting with `-` or `/`. `--repair` also accepts `suite` and `font`.

An app this build does not carry (Plume Mail with `PLUME_WITH_MAIL=0`) is refused by `--install` and `--repair` (`App::parse` returns None unless the raw command line contains `--uninstall`), skipped silently by `--update <app>`, but can still be uninstalled.

## Exit codes

| Code | Meaning (header comment of `src/main.rs` and code) |
|---|---|
| 0 | done (also `--update` from a Plume Suite before 2.0.0 once Plume Suite itself is in place) |
| 1 | refused by the person (uninstalling, installing an older version, the question closed) |
| 2 | unknown app, unknown `--update` name, `--uninstall` without a known app, files impossible to write (Plume Suite, or one app: the others are written all the same; `last-update.json` tells which), `--repair` of something not carried |
| 3 | files written, but `plume.exe --register` or `plume-suite.exe --register` failed (shortcuts / Settings › Apps entry) |
| 4 | an app's program could not be deleted (still open) |
| 5 | this installer is damaged (`--list` not intact, `--repair` hit `InvalidData`) |
| 6 | `NOTEPAD_STILL_ON`: Plume Notepad kept because Windows Notepad is still replaced by it |
| 7 | another installer is still running for this folder: nothing done |
| 8 | `BOOST_STILL_ON`: Plume Boost kept because it could not put back the Windows settings it had changed |
| other | an app's own uninstall code passed through (Plume Web `--uninstall`) |

## `--list` output (`listing`)

One line of JSON on stdout, then exit 0 (intact) or 5:

```json
{"version":"2.0.0","intact":true,"files":[{"name":"plume-suite.exe","size":123,"sha256":"…","version":"2.0.0"},{"name":"InterVariable.ttf","size":456,"sha256":"…"}]}
```

`version` (top) = `VERSION` (the suite's, from `PLUME_SETUP_VERSION`). Per file: `name` (`"` and `\` replaced by `_`), uncompressed `size`, lower-case hex SHA-256 of the decompressed and CRC-checked bytes or `null` when damaged, and for `.exe` files `version` from `VERSIONS` (written by `build.rs`). Every file is decompressed. Readers: `apps/suite/src/versions.rs` (installed app versions) and `apps/suite/src/pages/repair_core.rs` (Settings › Repair).

## Programs it runs (each waited for: `run`; an app's undo switch at most `UNDO_LIMIT` = 180 s: `run_within`)

| Program and arguments | When |
|---|---|
| `plume.exe --register` | every install/update/repair, if Plume Web is installed |
| `plume-music.exe --register-links` | same, if Plume Music is installed (exit code ignored) |
| `plume-suite.exe --register [--desktop]` | same, always; `--desktop` only on a first plain install without `--no-desktop` |
| `plume-fex.exe --make-default` | after `--install fex` |
| `<app> --unregister-defaults` | before removing media, music, pdf, notepad, cut, create |
| `<app> <ONES.unregister>` | before removing it, when not empty (table in [internals-uninstall.md](internals-uninstall.md)) |
| `plume-notepad.exe --unregister` | removing Notepad while it still replaces Windows Notepad |
| `plume.exe --uninstall [--quiet]` | removing Plume Web |
| `plume-suite.exe --register` | after each successful `--uninstall` |
| `plume-suite.exe --unregister` | end of `--uninstall-all` |
| `cmd /c ping -n 3 127.0.0.1 >nul & del /f /q "Plume\<name>"… & rmdir "Plume"` (no window, from the folder above `dir`; `leftover_command`) | end of `--uninstall-all`, only for Plume's files still open |
| `plume-suite.exe` (spawned, not waited) | end of a plain install, unless quiet |

Every program runs with its own folder as current directory.

## Who runs the installer

| Caller | Command |
|---|---|
| Plume Suite, app cards | `--install <key>`, `--uninstall <key>` (`apps/suite/src/ui.rs`, `apps::run_setup`, the kept copy `%LOCALAPPDATA%\Programs\Plume\PlumeSetup.exe`) |
| Plume Suite Settings › Repair | `--list`, `--repair <what>…` |
| plume-update (Suite, Web updates) | downloaded `PlumeSetup-<v>.exe --update [keys]` (`crates/plume-update/src/lib.rs`) |
| Plume Boost | `--install backup` (`apps/boost/src/backup_link.rs`) |
| Settings › Apps › Plume Suite › Uninstall | `UninstallString` = `"<dir>\PlumeSetup.exe" --uninstall-all`, `QuietUninstallString` adds `--quiet` (written by `plume-suite.exe --register`, `apps/suite/src/apps.rs` `register`) |
| winget | `--quiet` / `/s` |

## Environment variables

| Variable | Read by | Effect |
|---|---|---|
| `LOCALAPPDATA` | `local_appdata` | install folder `%LOCALAPPDATA%\Programs\Plume`; falls back to the temp folder if unset |
| `PLUME_SETUP_SANDBOX` | `sandbox` | tests: skip everything beyond files (registry, shortcuts, unregister runs). Honoured only when `LOCALAPPDATA` differs from the real one in `HKCU\…\User Shell Folders\Local AppData` (`sandbox_for`) |
| `PLUME_SUITE_LANG` | `i18n::Lang::system` | forces the message-box language |
| `PLUME_WITH_MAIL` | `build.rs` (build time) | `0`: Plume Mail not carried |
| `PLUME_TEST_VERSION` | `build.rs` | overrides the suite version |
| `PLUME_SUITE_EXE`, `PLUME_CORE_EXE`, `PLUME_LOADER_DLL`, `PLUME_<APP>_EXE` | `build.rs` | paths of the programs to carry; missing one panics "… manquant (utiliser build.ps1)" |

No network access. The installer never downloads anything; updates download it.
