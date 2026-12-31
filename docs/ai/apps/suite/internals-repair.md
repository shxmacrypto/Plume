# suite: Repair, the kept installer and going back a version

Read this when you change Settings › Repair: how installed files are compared, what "Repair" runs, downloading the
installer again, or "Go back to {v}".

Code: `src/pages/repair_core.rs` (no drawing), `src/pages/repair.rs` (page). The installer's `--list` and `--repair`
themselves are in the launcher area.

## The reference: the kept installer

`list(setup)`: reads `install_dir()\PlumeSetup.exe` → `Kept`:
- missing → `Kept::Missing`; no version information → `Kept::Damaged`;
- version older than `FLAGS_SINCE` = `1.6.0` → `Kept::Old(v)` (it does not know `--list` and would install itself);
- else runs `PlumeSetup.exe --list` (no window) and parses stdout as `Listing`: `{"version", "intact", "files":
  [{"name","size","sha256","version"?}]}`. Not parsable, not intact, a file without hash, or a version different
  from its version information → `Kept::Damaged`; else `Kept::Ok(v)`.
- `check()`: when the hub runs installed and the kept installer is `Ok` but not of `SUITE_VERSION` →
  `Kept::OtherVersion(v)` and nothing is compared (every file would differ).

## Comparing (`check`, `compare`, `classify`)

Lines (`Target`): `Suite` (`plume-suite.exe`), `Font` (`InterVariable.ttf`, `InterVariable-OFL.txt`), every app
installed or whose Start menu shortcut still exists (`expected`, Plume Web like the others; Web and Music: their program
and `WebView2Loader.dll`), `Entry`
(Settings › Apps), `Shortcuts`. An app the installer does not carry (Mail left out of a build) is `Unknown`.

`classify(expected, bytes, later)` per file, in order:
1. Missing file → `Missing`.
2. Same size and SHA-256 as listed → `Ok`.
3. `.exe`/`.dll`, `whole_program` (MZ, PE header, every section inside the file), listing has a hash, and its version
   information is older than the carried `version` → `Older` (an app update waiting since 2.0.0, not damage).
4. Program, `later` (written more than `LATER` = 120 s after the kept installer), whole → `Replaced` (another build
   put there on purpose).
5. Anything else → `Different`.

A line takes its worst file (`FileState` order Ok < Older < Replaced < Different < Missing). Only Different and Missing
are problems; `Report::problems()` also counts a kept installer that is not usable. Files of the folder the installer
does not carry are never reported.

`entry_state()`: `DisplayVersion` and `UninstallString` must exist (else Missing), version = `SUITE_VERSION` and the
uninstall string contains the kept installer's path (else Different). `shortcuts_state()`: `Plume Suite.lnk` and each
installed app's shortcut except Web must exist. Both `Skipped` under `PLUME_SETUP_SANDBOX`.

The check runs on a thread when the page shows (again if the last check is older than `STALE` = 10 s), on "Check
again", after any repair; never while an installer runs. It changes nothing.

## Repairing

`repair(keys)`: the kept installer's version must be ≥ 1.6.0, then `PlumeSetup.exe --repair <keys…>` (keys:
`Target::key()`: app keys, `suite`, `font`; Entry and Shortcuts have none, they are rewritten by the registration that
ends every repair). Exit 0 ok; exit 5 or missing installer → `RepairError::Setup` ("download it again"); other →
`Failed(code)`. Page side (`Repair::repair`): refused while an installer runs; an app whose program cannot be opened for
writing (`in_use`) makes the page ask "{app} is open — Close it, then repair it." with "Repair now" retrying
(`RETRY_ALL` or `RETRY + line`). "Repair everything" takes every problem line. Repairing `suite` says the hub uses its
repaired program next time it opens.

## Downloading the installer again (`download_setup`)

`plume_update::release_asset(SUITE_VERSION)` + `download` (checked against the published `PlumeSetup.exe.sha256`)
into `Suite\updates`, read, deleted, its version information must be `SUITE_VERSION`, then written over
`PlumeSetup.exe` through `PlumeSetup.download` + rename (`write_atomic`). Offered when the kept installer is not
usable.

## The version before

- Kept after every successful update (`keep_previous(bytes, new_tag)` called by `run_update` with the installer bytes
  read before the update): only when the new tag is newer than those bytes' version. Steps: delete the record
  `Suite\previous.json`, write `install_dir()\PlumeSetup.previous.exe` atomically, write the record
  `{"version", "sha256"}`. One version back only: the next update replaces it. The installer does the same when it
  replaces an older `PlumeSetup.exe` (`keep_before`, launcher), whoever started it.
- `previous()` → `Previous { version, intact }` (SHA-256 of the file equals the record). The page offers "Go back to
  {v}" only when intact and older than `SUITE_VERSION`; a changed copy is reported and never run.
- `go_back()` (after a confirm dialog with `danger`): `verified_previous` re-reads the file, checks hash and version
  information against the record (`Tampered` otherwise), copies those exact bytes to
  `Suite\updates\PlumeSetup-<v>.exe`, runs it with `--update` (all installed apps) through `outcome::after` (it worked
  when Plume Suite itself is back, even if an app is not), deletes the copy, then (`gone_back`) deletes the
  record and `PlumeSetup.previous.exe`, and marks the version left as skipped (`mark_gone_back`: `skipped = from`,
  a postponed `later` of that version cleared). The installed hub then restarts (`Hub::reopen(&[])`,
  no `--updated`, so no what's new screen; the older program is started once this window is destroyed). When an app could
  not go back, a dialog names it first ("Not updated: …", on the Repair page, which gets its answer) and "Continue" restarts; cancelled, the window stays and the page checks again (nothing is kept to go back to any more). Plume Suite itself not written: an
  error, and the record, the copy and the skipped version stay as they were.

## "Report a problem"

The last row of the page opens the report dialog (`src/report.rs`): see [features.md](features.md).
