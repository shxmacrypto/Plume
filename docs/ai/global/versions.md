# global: versions (one per app, apps.json, the store of published programs)

Read this when you change an app and must raise its version, when `build.ps1` stops on the version check, or when you touch `apps.json`, the store, or how an app knows its own version.

## Two kinds of version (since 2.0.0)

| Version | Where it is written | Who uses it |
|---|---|---|
| Plume Suite's (the release tag `v<x.y.z>`) | `version` in `[workspace.package]` of the root `Cargo.toml` (set by `release.ps1`) | Plume Suite (`apps/suite` uses `version.workspace = true`), the installer (`launcher/build.rs` `workspace_version`), the crates, `plume_update::SUITE_VERSION` |
| Each app's own | `version = "x.y.z"  # this app's own version (see the workspace Cargo.toml)` in `apps/<key>/Cargo.toml` | what the app shows, its exe's version information (`tools/icon_res.rs` from `CARGO_PKG_VERSION`), what the hub compares to offer that app's update |

At run time an app reads its own version from its exe's version information: `plume_update::VERSION.as_str()` (`crates/plume-update/src/lib.rs` `OwnVersion`), `"0.0.0"` when the exe has none (unit tests, or a build where `windres` failed). No app carries the suite's number.

## The guard: `python tools\versions.py check [--since vX.Y.Z]`

Run by `build.ps1` (stops on exit 1) and, as `table`, by `release.ps1`. Since the last release tag (the newest `v*` tag merged into HEAD whose rest is `x.y.z`, or `--since`):

- **ERROR** when an app's folder `apps/<folder>/` has a changed or new file that counts (`counts_for_exe`: not `*.md`, not `README*`, not `.gitignore`/`.gitattributes`, not under a `tests`, `test` or `testdata` folder; a `Cargo.toml` whose only change is its `[package]` version line does not count) and its version is unchanged.
- **ERROR** when a version went down, or is not `^\d{1,5}\.\d{1,5}\.\d{1,5}$`.
- A new app (no `Cargo.toml` at the tag) may have any version.
- An app of `RETIRED` (pdf, media, calendar, notepad, task: last version 2.0.1, in 2.3.1) gets no more updates: once that version is published, raising it is an **ERROR**, a change in its folder is only a notice, and shared changes no longer name it. Every release packs its published program from the store. Do not work on these apps.
- **notice** (no failure) when shared code changed: a folder of `crates/*` or `vendor/*` (users found through the `Cargo.lock` dependency graph), `tools/icon_res.rs` (all apps), the root `Cargo.toml` beyond its workspace version and comments, a third-party package whose version, source or checksum moved in `Cargo.lock`, or a file of `assets/` (users: apps whose `.rs`, `.js`, `.html`, `.css` or `.toml` files name that file). The listed apps that were not bumped keep their published program: the change does **not** reach users until they are bumped.

"Changed" = `git diff --name-only <tag> -- <folder>` (committed or not) plus untracked, not ignored files.

## The commands

| Command | Does |
|---|---|
| `table [--since]` | per app: version at the tag, now, in the store, number of changed files; then notices and errors |
| `bump <key> major|minor|patch` | rewrites the `[package]` version line of `apps/<key>/Cargo.toml` (keeps a trailing comment, replaces `version.workspace = true`, adds the standard comment otherwise). `minor` of `1.9.0` gives `1.10.0` |
| `plan` | (build.ps1) JSON list: `key`, `package`, `exe`, `version`, `stored` (path or null); Mail left out when `PLUME_WITH_MAIL=0` |
| `apps-json <out> --exe key=path ... [--suite x.y.z]` | (build.ps1) writes `apps.json`; refuses a program whose version information differs from its `Cargo.toml` |
| `store-fill <PlumeSetup.exe> [--sha256 HEX]` | puts a **published** installer's programs into the store |

The app list is `APPS` in `tools/versions.py`: key → (folder, package, exe). `web` → (`web`, `plume`, `plume.exe`); every other key `k` → (`k`, `plume-k`, `plume-k.exe`).

## `apps.json` (a file of each GitHub release)

```json
{"apps": {"boost": {"exe": "plume-boost.exe", "sha256": "<64 hex>", "size": 1363456, "version": "1.9.0"}, "...": {}}, "format": 1, "suite": "2.0.0"}
```

Written with `indent=1`, sorted keys, LF. One entry per program packed (Plume Suite itself is not an entry: its version is `suite`). Read by `crates/plume-update/src/catalog.rs`: downloaded only from the tag's `releases/download` address (or the local test server), at most `MAX_BYTES` = 64 KiB, `format` must be `FORMAT` = 1, `suite` must equal the tag; an unknown app key or unknown field is ignored; anything wrong in a known entry refuses the whole file, which is then treated as missing. Missing (release before 2.0.0, failed upload): the hub works by the tag alone (module comment of `catalog.rs`), but an app's own "Update" offers **nothing** (`plume_update::app_release`: comparing the suite's tag with an app's version would offer the same update for ever). Users: Plume Suite (`apps/suite/src/versions.rs`: which apps a release brings, one app's update; `apps/suite/src/pages/repair_core.rs`), Plume Web (`catalog::fetch(..).newer_for("web", VERSION)` in `apps/web/src/main.rs`), and every other app through `plume_update::newer_release`, which finds its key from its **exe file name** (`catalog::key_of_exe`): a renamed exe gets no update offer. The known keys are `KEYS` in `catalog.rs` (22 apps).

## The store of published programs

Builds are not byte-for-byte reproducible, so an app whose version did not change must be shipped as **the very file published before** (an update then leaves it alone, does not ask to restart it, and Repair does not call it modified).

- Place: `%USERPROFILE%\.plume\released` or `PLUME_RELEASED_STORE`; layout `<store>\<key>\<version>\<exe>`, `<exe>.sha256` (`<hex>  <exe>`), `from.json` (`{"installer": <suite version>, "installer_sha256": ...}`). Outside git.
- `stored(key, version)`: the path when the file exists and its SHA-256 matches its `.sha256`, else None (the app is then built, and counts as an update).
- `store_fill`: reads the installer's own version information (`file_version`); compares its SHA-256 with the `PlumeSetup.exe.sha256` of release `v<version>` on GitHub (`published_sha256`; `PLUME_RELEASES_BASE` may point to `http://127.0.0.1:<port>` only) or `--sha256`; copies it to a temporary folder, runs it with an environment cleaned of every `PLUME_*` variable and `LOCALAPPDATA`, `APPDATA`, `TEMP`, `TMP` inside the sandbox plus `PLUME_SETUP_SANDBOX=1` and `PLUME_SUITE_TEST_KEY=1`: `--list` (must say this version and `intact`), `--quiet`, then `--install <key>` for each app it carries; each installed exe must match the SHA-256 the installer lists and have version information. A stored file with another SHA-256 for the same key and version stops everything ("never replaced"). Copies through `<dest>.part` then `os.replace`.

## Rules for agents

1. Changed anything under `apps/<key>/` that ends up in the program: `python tools\versions.py bump <key> patch` (minor for features).
2. Changed `crates/*`, `vendor/*`, `assets/*` or dependencies and want users to get it: bump every app the notice lists.
3. Never edit `[workspace.package] version` by hand for an app change: that is the suite's release number (`release.ps1` sets it).
4. A new app: add it to `APPS` in `tools/versions.py` and `KEYS` in `crates/plume-update/src/catalog.rs` (`new-app.md`).

Tests: `python -m unittest tools.test_versions` (scratch git repository in a temporary folder; `docs/ai/tools/versions-py.md`).
