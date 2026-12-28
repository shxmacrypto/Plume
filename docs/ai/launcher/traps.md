# launcher (installer): traps and invariants
Read this before changing the installer: the rules that must hold, why, and what looks wrong but is right.

## Invariants

- **Same apps as the start table.** Every `ONES` key, name and exe must equal a line of `crates/plume-update/src/startup.rs` (test `the_apps_are_the_ones_of_the_start_table`). `start_cleanup` finds an app's Run value by its name.
- **Same apps as `build.rs`.** The list in `build.rs` (stream order) and `ONES` (install order) must name the same programs (test `the_installer_carries_every_program`). Mail may be absent (`PLUME_WITH_MAIL=0`); it must stay last in both.
- **Same keys as the hub.** `--install <key>` keys are Plume Suite's `App::key`, plume-update's catalogue keys (`crates/plume-update/src/catalog.rs`) and `tools/versions.py`'s list.
- **`DEFAULTS` mirrors `crates/plume-defaults`** (names, Capabilities keys, ProgIDs, `plume-music`). Its array length is fixed: `[(...); 6]`.
- **Stream order = first-install order.** Suite and font first: a first install decompresses only them (`build.rs` comment).
- **No `exever` code in the installer binary** (`#[cfg(test)] mod exever`): the eight `VS_FIXEDFILEINFO` signature bytes must not appear before the installer's own version resource, because published hubs read an installer's version from the first signature (comment in `src/exever.rs`).
- **The installer's version is the suite's** (`[workspace.package]`), never `launcher/Cargo.toml`'s `1.4.1` (test checks `VERSION != "1.4.1"`).
- **Never a folder without the program**: `place::write_file` puts the old file back if the new one cannot take its place; the new file is `sync_all`ed before; `place::recover` runs at each start before anything is written or deleted (tests in `place.rs`).
- **The kept installer is written first** (`write_suite`): it is what finishes an update that was cut, and what offers the apps that could not be written.
- **`last-update.json` is read by Plume Suite** (`apps/suite/src/outcome.rs`): new fields only, never another meaning; a new meaning needs `"format":2`.
- **Quiet means no window at all**, even on failure (winget; header comment).

## Decisions and reasons

| Decision | Reason (source) |
|---|---|
| Per user, `%LOCALAPPDATA%\Programs\Plume`, no admin | header comment of `src/main.rs` |
| A copy of the installer stays in the folder | Plume Suite installs an app later without downloading (header comment) |
| Rename-aside instead of overwrite | a loaded exe/DLL/font cannot be replaced but can be renamed (`put` comment) |
| Notepad kept while it replaces Windows Notepad (exit 6) | removing it would leave `notepad.exe` pointing at a missing file, for every account (`NOTEPAD_STILL_ON` comment) |
| Boost kept when it could not put Windows' settings back (exit 8), unless the person says "Remove it anyway" | only Plume Boost can put them back; "anyway" is needed for a setting that never can be, or an account without administrator (`boost_off`) |
| Boost's program written back if it is missing and its `undo.json` still has entries | so that it can put the settings back |
| `plume-suite.exe` written back at the start of `--uninstall-all` | its `--unregister` undoes the suite's own set-up, and Plume Web's uninstall looks for it to know it is not alone in the folder |
| The replaced installer kept as `PlumeSetup.previous.exe` by the installer itself (`keep_before`) | "Go back" must work whoever started the update: Plume Suite, Plume Web, or a person |
| Notepad's program written back if missing | so its `--unregister` can give Notepad back (`notepad_off` comment) |
| Clean-ups also run when the program is already gone | a program deleted or quarantined must not leave Windows pointing at it (`uninstall` comment) |
| `PLUME_SETUP_SANDBOX` honoured only with a non-real `LOCALAPPDATA` | left set in a person's environment it would skip every clean-up on uninstall (`sandbox` comment) |
| `SetDefaultDllDirectories(System32)` first | run from Downloads, never load a DLL planted next to it (`main` comment) |
| No plume-ui, raw-dylib Win32, own SHA-256 | stay small, no extra dependency (comments in `src/i18n.rs`, `src/sha256.rs`) |
| 32 MiB dictionary | memory peak vs size, measured (comment on `DICT_MAX`) |
| `--uninstall-all` deletes `Plume\Suite\updates` and `Plume\tools` | downloaded installers and tools are not data (comments in `uninstall_all`) |

## Things that look wrong but are right

- `App::parse` looks at the raw command line for `--uninstall`: an app not carried (old Mail) can still be removed, never installed.
- `uninstall_all` calls `uninstall` with `quiet = true` and shows its own boxes; only Plume Boost's question comes from `uninstall` (`ask`), which must do its undo again after "Try again".
- `--repair` writes an app that is not installed if it is named (Plume Suite only names installed ones).
- `register` returns true in the sandbox without doing anything.
- `plume-music.exe --register-links`'s exit code is ignored on purpose (not part of `ok`).
- Web is removed by its own `--uninstall`, which deletes `plume.exe` a moment after it exits (delayed `cmd`). The installer waits for that (`gone_within`, at most 6 s) rather than delete it at once: the command would still be waiting, and would delete a Plume Web installed again meanwhile.

## Traps

- An app's undo switch is waited for at most 180 s (`UNDO_LIMIT`); past it the program keeps running, its file cannot be deleted, and the uninstall says to close it (exit 4).
- `uninstall_all` stops at the first app that fails; later apps stay installed. The command that deletes what is still open is started last, after the last box: started before, it would run while the installer still holds its own file.
- version.dll is not one of the DLLs Windows always takes from System32: `desk::version_of` reads the version from the file itself.
- `--uninstall-all` removes only names `plumes` knows: a new file Plume writes in the programs folder must be added to `program_names` (or follow the `.new`/`.old*`/`.download` pattern), or it stays and keeps the folder.
- Plume Notepad's IFEO value: up to 1.9.0 it starts the program in the person's folder (that program must stay while it is so, exit 6); since 2.0.0 a protected copy elsewhere (the program can go; the person is told Notepad is still replaced). `notepad_needs_folder` tells them apart.
- `--install` errors are silent (no box): read the exit code.
- `--update` from a Plume Suite before 2.0.0 answers 0 once Plume Suite itself is in place (`exit_code`): that version takes any other code for an update that did not happen.
- Arguments are lower-cased before parsing: keys must be lower case.
- `launcher/` is its own cargo workspace; `cargo test` at the root does not run its tests.
