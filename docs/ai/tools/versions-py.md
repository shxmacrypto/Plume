# tools: versions.py internals

Read this when you change `tools/versions.py` or `tools/test_versions.py`, or debug why the guard, the plan, `apps.json` or the store behaves as it does. The rules themselves (what an agent must do) are in `docs/ai/global/versions.md`.

Python standard library only (`tomllib` needs 3.11+), Windows for `file_version` (`ctypes.WinDLL("version")`). Paths come from the file's own place (`ROOT`); run from anywhere. All git calls are read-only (`git -C ROOT ...`).

## Constants

| Name | Value / meaning |
|---|---|
| `ROOT` | the repository (parent of `tools/`) |
| `REPO_NAME` | the GitHub repository, kept equal to `REPO` of `crates/plume-update/src/lib.rs` (comment) |
| `APPS` | key → (folder under `apps/`, package, exe); `web` → (`web`, `plume`, `plume.exe`), others `plume-<key>` |
| `RETIRED` | key → last version of the apps that get no more updates; `judge` refuses another version once it is published |
| `VERSION_RE` | `^\d{1,5}\.\d{1,5}\.\d{1,5}$` |
| `store_dir()` | `PLUME_RELEASED_STORE` or `~\.plume\released` |
| `Fail` | the one exception: printed as `ERROR: ...`, exit 1 |

## Functions by subject

**Cargo.toml texts**: `workspace_version(text)`, `package_version(text, workspace_text)` (resolves `version.workspace = true`), `without_version(text)` (drops the first version line of `[package]`, to ignore a version-only change), `set_version(text, new)` (regex on `^(\s*)version(\.workspace\s*=\s*true|\s*=\s*"[^"]*")(.*?)(\r?\n?)$` inside `[package]`; keeps a `#` comment, else adds `  # this app's own version (see the workspace Cargo.toml)`; keeps the line ending), `bumped(v, part)`, `without_workspace_version(text)` (drops `[workspace.package]` version and every comment line).

**git**: `git(*args, ok_fail)` (UTF-8, errors replaced), `last_tag()` (`git tag --list v* --merged HEAD`, filtered by `VERSION_RE`, max by numeric tuple), `at_tag(tag, path)` (`git show tag:path`, None if absent), `changed_since(tag, prefix)` (`git diff --name-only tag -- prefix` + `git ls-files --others --exclude-standard -- prefix`), `counts_for_exe(path)`.

**dependency graph**: `lock_graph(lock_text)` → (name → set of dependency names, name → set of "version source checksum"), `closure(graph, root)`, `shared_packages()` (`crates/*`, `vendor/*` folders with a `Cargo.toml` → package name).

**guard**: `survey(since)` → (tag, rows, shared). Rows: `{published, now, changed}` per app. Shared entries `(what, files, users)`: changed shared packages (users = apps whose closure contains the package), `tools/icon_res.rs` and root `Cargo.toml` (users = all apps; the root file only when it differs beyond the workspace version and comments), `Cargo.lock (<up to 8 names> ...)` for third-party packages whose version/source/checksum set moved (app packages, `plume-suite` and shared packages excluded), and each changed file of `assets/` (users = apps for which `mentions(folder, basename)` finds the file name in a `.rs`, `.js`, `.html`, `.css` or `.toml` outside `tests`). `judge(rows, shared)` → (errors, notices) as described in the global file.

**store**: `sha256_file`, `first_word` (first token of a `.sha256` file, lower case), `stored(key, version, store)`, `file_version(path)` (`GetFileVersionInfoSizeW` / `GetFileVersionInfoW` / `VerQueryValueW("\\")`, `VS_FIXEDFILEINFO` words 2 and 3 → `a.b.c`), `published_sha256(version)` (GitHub `releases/download/v<version>/PlumeSetup.exe.sha256`, user agent `plume-versions`, 30 s timeout, first 4096 bytes; or `PLUME_RELEASES_BASE` which must match `^http://127\.0\.0\.1:\d{1,5}$`), `store_fill(setup, sha, store, log)`.

`store_fill` in order: SHA-256 of the given installer; its `file_version` (must match `VERSION_RE`); expected SHA from `--sha256` or GitHub; mismatch → `Fail`; temporary folder `plume-store-*` with `local`, `roaming`, `temp`; copy of the installer there; environment without any `PLUME_*` plus sandbox `LOCALAPPDATA`/`APPDATA`/`TEMP`/`TMP`, `PLUME_SETUP_SANDBOX=1`, `PLUME_SUITE_TEST_KEY=1`; `--list` (JSON: `version` must equal, `intact` true, `files[{name, sha256}]`); `--quiet` (exit 0); per app carried: `--install <key>`, file at `<local>\Programs\Plume\<exe>`, SHA must equal the listed one, `file_version` valid; destination `<store>\<key>\<v>\<exe>`: an existing `.sha256` with another hash → `Fail`, same hash and intact → "there"; else copy to `.part`, verify, `os.replace`, write `.sha256` (`<hash>  <exe>\n`) and `from.json`. The temporary folder is always removed. Timeout of each installer run: 600 s.

**build.ps1 helpers**: `with_mail()` (`PLUME_WITH_MAIL != "0"`), `plan(store)`, `apps_json(exes, suite)` → `{"format": 1, "suite", "apps": {key: {version, exe, size, sha256}}}`; refuses an unknown key or a program whose `file_version` differs from its `Cargo.toml`.

**command line**: `main(argv)`, `opt(args, name)` (removes `name value` from the list). Commands `check`, `table`, `bump`, `plan`, `apps-json`, `store-fill`; `-h`/`--help`/`help` prints the docstring. stdout is reconfigured to UTF-8.

## Tests: `tools/test_versions.py`

Run `python -m unittest tools.test_versions` (or `python tools\test_versions.py`). A scratch git repository in a temporary folder (`Repo`: workspace `Cargo.toml` 1.0.0, `apps/<name>/Cargo.toml`, `crates/plume-ui`, a `Cargo.lock`, tag `v1.0.0`); never the project's own repository.

| Class | Tests |
|---|---|
| `Guard` | nothing changed is fine; a changed app must be bumped; committed and new files count; README, tests and a version-only change do not; a version going down is refused; a non-plain version is refused; shared code is a notice naming the apps not bumped; a dependency moved in the lock is a notice; the suite version alone changing is nothing; `--since` another tag |
| `Pieces` | version lines (`set_version`, `without_version`); what counts for a program |
| `Store` | a stored program is used only when intact; the plan packs what is stored and builds the rest; only a published installer fills the store |
| `AppsJson` | it lists each program and checks its version |

## Traps

- `last_tag` needs tags in the local clone (`git fetch --tags`); without any `v*` tag in HEAD's history the guard fails ("give --since").
- `changed_since` compares the **working tree** with the tag: uncommitted edits count.
- `mentions` matches a bare file name: a generic asset name can list unrelated apps.
- `file_version` returns None for a program built without version information (`windres` failure): `apps-json` then fails.
