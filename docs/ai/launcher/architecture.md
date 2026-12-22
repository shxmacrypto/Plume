# launcher (installer): architecture, install and update flow
Read this when you change what an install, update or repair writes, in which order, and what it registers.

One thread, no window of its own (Windows' own questions, `desk::ask`, and `MessageBoxW` boxes, `alert`), no async. Entry: `main` in `src/main.rs`. No dependency except `lzma-rust2`; Win32 calls are declared by hand with `#[link(..., kind = "raw-dylib")]` (user32, advapi32, kernel32), to stay small. `src/desk.rs`: what runs from the folder, closing it, the questions, versions of programs, the lock. `src/report.rs`: the result left for Plume Suite. `src/place.rs` is `crates/plume-update/src/place.rs`, shared by path.

## Start

1. `SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32)` (`0x800`): run from Downloads, DLLs Windows loads later come from System32 only, never from the folder of the installer (comment in `main`).
2. Arguments lower-cased; `quiet` = `--quiet` or `/s`.
3. Language: `i18n::strings(i18n::Lang::system())` ([features.md](features.md)).
4. `dir` = `%LOCALAPPDATA%\Programs\Plume`.
5. `--list` is answered at once. Everything else takes the lock (`desk::lock`, a mutex named after the folder, `place::lock_name`): one installer at a time; another one running → waited for 120 s (silent) or 10 s (then the box `already_running`), exit 7. Then `place::recover`: what a power cut left half done is put back.
6. Dispatch: `--uninstall-all`, `--uninstall`, `--list`, `--repair`, else install/update ([interfaces.md](interfaces.md)).

## The apps model

- `ONES: [One; 20]` = apps that are one program: `key`, `name`, `exe`, `unregister` (switch run before removal), `needs` (apps installed with it; only `boost` needs `backup`). Order = Plume Suite's order and the update order; Mail last (may be absent).
- `App` = `Web` (`plume.exe`, has its own setup) or `One(i)`. `apps()` iterates Web then `ONES`.
- `App::installed(dir)` = its exe exists. There is no other record of what is installed.
- `App::write`: Web writes `WebView2Loader.dll` then `plume.exe`; Music writes `WebView2Loader.dll` then its exe; an app not carried writes nothing; others write their exe.
- `carried(name)`: the file is in `FILES`.

## Install / update (`main`, no `--list`/`--repair`/uninstall)

1. `--install X` with unknown X → exit 2. `update_keys` error → exit 2 (nothing written).
2. `first` = `plume-suite.exe` absent.
3. A person started it (`person`: no silent switch) and Plume is there already: an older installer asks first (`newer_installed`, default Cancel → exit 1); the same version offers Repair or Open Plume Suite (`same_installed`; Repair writes every app of `to_repair`: installed, or its program gone while its Start menu shortcut is there). Then `close_apps`: the open apps that have something to write can be closed (`WM_CLOSE`, never by force) or left open.
4. `report::write` with the plan (`"finished":false`), except for `--install`.
5. `write_all`: `write_suite` first: `dir`, the running installer copied to `dir\PlumeSetup.exe` (before everything else, so that an update that is cut can be finished from it without a download), `plume-suite.exe`, `InterVariable.ttf`, `InterVariable-OFL.txt`. If that fails nothing else is touched: box `install_failed`, exit 2. Then each app (`apps()` order; `writes(app, installed, only, install)` decides, [features.md](features.md)): one that cannot be written keeps its version and does not stop the others.
   `report::write` again with each app's result ([data.md](data.md)).
6. `desktop` = first && not update && no `--install` && no `--no-desktop`.
7. `register(dir, desktop)` (skipped in sandbox, returns true): `plume.exe --register` if Web installed; `plume-music.exe --register-links` if Music installed (result ignored); `plume-suite.exe --register [--desktop]`. Ok only if both `--register` returned 0. Plume Suite's `--register` writes Start menu shortcuts of the suite and installed apps, removes those of absent apps, the desktop shortcut, and the `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Plume` entry (`apps/suite/src/apps.rs`, `register`). Plume Web registers itself as a browser.
8. `--install fex` (not sandboxed): `plume-fex.exe --make-default` (FEx then opens folders and Win+E).
9. Silent: `exit_code` ([interfaces.md](interfaces.md)).
10. A person: box `partly` (apps not written, and why), or `repaired` / `repaired_none`, or `installed` when an old program still runs; then spawn `plume-suite.exe`.

## Writing one file (`put`, `place::write_file`)

1. Identical size and bytes → nothing written, `Put::Same`.
2. Write `<name>.new` (same stem, extension `new`), `sync_all` (flushed before it replaces anything: after a power cut the program is the old one or the whole new one). A failed write removes the `.new`.
3. Rename `.new` over the target: one step, there is no moment without the program (`Put::New`).
4. Windows refuses that while the program runs: rename it aside to `.old`, else `.old1` … `.old9` (each first deleted if possible), then `.new` to the target (`Put::Open`). Failure → the aside file is renamed back.
5. A failure is tried again 12 times, 250 ms apart (an antivirus holds a program that was just written). Still failing → `.new` removed, the error returned (`ResourceBusy` "file in use" when it is held), the old program in place.

`place::recover(dir, names)` at each start of the installer (and of Plume Suite, `apps::tidy`): a program that is missing with a `.new` and `.old*` next to it is put back, the new one if it is whole (`place::whole`: header, every section, no zeroed end), else the newest one set aside. A lone `.new` is deleted. A missing program without a `.new` was uninstalled: it never comes back.

A running exe or a loaded DLL or font cannot be overwritten but can be renamed: that is why updates work while apps are open. Plume Suite deletes `*.old`, `*.old0-9` at its next start (`apps/suite/src/apps.rs`, `tidy`, `set_aside`).

## Repair (`repair`)

`--repair suite font fex…`: every name checked first with `repairable` (`suite`, `font`, or `App::parse`), unknown → `NotFound`, exit 2, nothing written. Then only those files are rewritten with `put` (identical files untouched; other files of the folder, even different ones such as a test build placed there, stay). Then `register(dir, false)`: exit 0, 3, or 5 on `InvalidData`.

## Update by name (`update_keys`, `writes`)

`--update music cut`: Plume Suite always, then only those apps, and only if installed. A name that is an app of the suite but not carried is skipped; a name that is no app → error before writing. Plain `--update` or a plain run: every installed app. An update never installs a new app. `--install X` writes X and `X.needs()` even if absent.

## Who calls it for updates

plume-update downloads `PlumeSetup-<version>.exe` to `%LOCALAPPDATA%\Plume\Suite\updates`, checks its SHA-256 and runs it with `--update [keys]` (`crates/plume-update/src/lib.rs`). That copy then also replaces `dir\PlumeSetup.exe` (step 5). Details of the download and its check: `docs/ai/crates/plume-update`.
