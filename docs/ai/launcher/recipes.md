# launcher (installer): recipes
Read this when you add an app to the installer, add an undo step, a message, a switch, or a file to carry.

## Add a new app (one program)

1. `build.rs`: add its key to `apps` (before `mail`). It reads `PLUME_<KEY>_EXE`.
2. `build.ps1`: make sure the app is built and the variable set (it loops over the app list; see `docs/ai/tools`).
3. `src/main.rs` `ONES`: add `One { key, name, exe, unregister, needs }` before `mail`, and raise the array length.
4. `unregister`: the switch the app offers to undo what it did in Windows (`--unregister`, `--undo-all`…), or `""`.
5. If it can be a default app: a row in `DEFAULTS` (and change `[...; 6]`), plus the `crates/plume-defaults` spec ([../crates/plume-defaults/recipes.md](../crates/plume-defaults/recipes.md)).
6. If it leaves something in Windows that its program cannot be trusted to undo (shell menu, CLSID), add a clean-up in `cleanups` and in the `App::One` branch of `uninstall`, like Convert's `*\shell\PlumeConvert`.
7. Add the line to `crates/plume-update/src/startup.rs` (`s("key", "Name", "exe", …)`), or `the_apps_are_the_ones_of_the_start_table` fails.
8. Plume Suite: `apps/suite/src/apps.rs` (`App`, `INFO`), plume-update catalogue, `tools/versions.py`. Follow `docs/ai/global` for a new app.
9. Run the installer tests ([tests.md](tests.md)).

## Add something a removal must undo

Prefer the app's own switch (it knows its keys), then a guarded clean-up here that runs even without the program. Guard every deletion: delete a value only if it is Plume's (compare its data, like `start_cleanup` and `fex_cleanup` do). Never delete a whole shared key.

## Add a message box text

1. Add a field to `Strings` in `src/i18n.rs` with a doc comment; fill it in `EN` and `FR` (one string per field, no comment inside: `tools/i18n/extract.py` reads them).
2. Add it to `all()` in the i18n test so its `{holes}` are checked.
3. Regenerate the other languages with the project's i18n tools (`docs/ai/global` translations page); never edit `src/i18n_more.rs` by hand.
4. Show it with `alert(text, flags)`, never when `quiet`.

## Add a switch

Parse it in `main` in the right place (uninstall and `--list`/`--repair` are handled before install). Document the exit codes in the header comment of `src/main.rs`. Keep `--quiet` silent. If Plume Suite calls it, see `apps/suite/src/apps.rs` `run_setup`.

## Carry a new non-program file

Add it to the `files` vector in `build.rs` (position = when it is needed), write it from `write_suite` or `App::write`, and add it to the five-file list in `the_installer_carries_every_program` and the `FILES.len()` formula.

## Mistakes people make

- Taking the console away from the test program (`cfg_attr(not(test), windows_subsystem = "windows")`): each console program a test starts would open a terminal window on the person's screen.
- Bumping `launcher/Cargo.toml`'s version to change the installer's version: it is ignored; the suite's workspace version is used.
- Running `cargo test` at the repository root and thinking the installer was tested.
- Calling `exever` from installer code (breaks the hubs' version reading).
- Deleting a registry value by name only: a person's own Run value of the same name would go.
