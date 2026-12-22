# launcher: the installer PlumeSetup.exe (card)
Read this when you touch the installer, updates' install step, repair, or what uninstalling an app undoes.

**This folder is the installer `PlumeSetup.exe`, not the app Plume Launcher.** The app Plume Launcher (Alt+Space search box, `plume-launcher.exe`) is in `apps/launcher` and documented in [../apps/launcher/README.md](../apps/launcher/README.md). The two crates are even both named `plume-launcher`; this one builds `[[bin]] PlumeSetup` and is its own cargo workspace.

Per-user installer of the whole suite, no admin, into `%LOCALAPPDATA%\Programs\Plume`. It carries every program in one BCJ+LZMA2 stream (`build.rs`, `src/pack.rs`, `src/payload.rs`), installs or updates Plume Suite and the installed apps, installs/removes one app for Plume Suite, repairs files, lists its content as JSON, and uninstalls the suite. One thread, Windows' own questions and boxes only, no network. Registration (shortcuts, Settings › Apps entry, browser) is delegated to `plume-suite.exe --register` and `plume.exe --register`.

## To change X, open Y

| To change | Open (item) | Read |
|---|---|---|
| a command-line switch, exit codes | `src/main.rs` `main`, header comment | [interfaces.md](interfaces.md) |
| which apps an install/update writes | `writes`, `update_keys`, `ONES` | [architecture.md](architecture.md), [features.md](features.md) |
| how a file replaces a running one, and a cut update is put right | `put`; `write_file`, `recover` in `crates/plume-update/src/place.rs` | [architecture.md](architecture.md) |
| what removing an app undoes | `ONES[i].unregister`, `uninstall`, `cleanups`, `DEFAULTS` | [internals-uninstall.md](internals-uninstall.md) |
| the Notepad rule (exit 6) | `notepad_off`, `notepad_debuggers`, `notepad_needs_folder`, `IFEO` | [internals-uninstall.md](internals-uninstall.md) |
| what is carried, compression | `build.rs`, `pack::pack`, `DICT_MAX` | [internals-payload.md](internals-payload.md) |
| `--list` JSON, program versions | `listing`, `carried_version`, `exever.rs` | [interfaces.md](interfaces.md), [internals-payload.md](internals-payload.md) |
| the questions, closing open apps, the lock | `src/desk.rs`, `close_apps` | [features.md](features.md) |
| the result Plume Suite shows | `src/report.rs`, `write_all` | [data.md](data.md) |
| a message box text, its language | `src/i18n.rs` `Strings`, `Lang::system` | [features.md](features.md), [recipes.md](recipes.md) |
| files and registry touched | | [data.md](data.md) |
| add an app | `build.rs`, `ONES`, startup table | [recipes.md](recipes.md) |

## Other files

- [architecture.md](architecture.md): start, app model, install/update/repair flow, file replacement.
- [features.md](features.md): what it does, which apps a run writes, message boxes, language.
- [interfaces.md](interfaces.md): switches, exit codes, `--list` format, programs it runs, callers, environment.
- [data.md](data.md): files written and deleted, registry read and deleted.
- [internals-payload.md](internals-payload.md): build script, compression, decompression, versions, SHA-256.
- [internals-uninstall.md](internals-uninstall.md): per-app undo table, uninstall steps, clean-ups.
- [recipes.md](recipes.md), [tests.md](tests.md), [traps.md](traps.md).

## Worst traps

1. Installer ≠ Plume Launcher app; same crate name, different folders.
2. `ONES` must match `build.rs`, `crates/plume-update/src/startup.rs` and the hub's keys; `DEFAULTS` must match `crates/plume-defaults`.
3. The installer's version is the workspace's, never `launcher/Cargo.toml`'s `1.4.1`; and `exever` must never be compiled into the installer.
4. `--uninstall-all` deletes only the files `plumes` recognises: a new file Plume writes in the programs folder must be known there.
5. `launcher/` is a separate workspace that needs `PLUME_*_EXE` variables to build or test.
