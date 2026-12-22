# global: adding a 22nd app (every place to touch)

Read this when you add a new app to the suite. The list was made by searching how the most recent apps (`boost`, `cut`) are wired outside their own folder; follow it in order, then search again for an existing key (e.g. `"boost"`, `App::Boost`, `plume-boost`) to catch anything new.

Below, `<key>` is the short name (`weather`), `<Name>` the display name (`Plume Weather`), `<Dir>` the data folder name (`Weather`).

## 1. The app itself

- `apps/<key>/Cargo.toml`: `name = "plume-<key>"`, `version = "1.0.0"  # this app's own version (see the workspace Cargo.toml)`, `edition = "2024"`, `build = "build.rs"`, `[[bin]] name = "plume-<key>"`, `[features] test-hook = ["plume-ui/test-hook"]`, `plume-ui` and `plume-update` path dependencies (`plume-defaults` if it opens file types).
- `apps/<key>/build.rs`: `include!("../../tools/icon_res.rs");` and `embed_icon(<repo>/assets/brand/plume-<key>.ico, "<Name>", "plume-<key>.exe")` (`build.md`).
- `apps/<key>/src/main.rs` and the usual files (`conventions.md`, `docs/ai/crates/plume-ui/recipes.md`): `MARK`, `LOGO`, `i18n.rs` + `i18n_more.rs`, `settings.rs` with `PLUME_<KEY>_DIR`, `test_hook.rs` with `PLUME_<KEY>_TEST_PORT`, `PLUME_<KEY>_NOACTIVATE`.
- If the installer must undo something at removal (Run value, file types, hooks), give the app a switch (`--unregister`, `--undo-all`...) that does it without a window.
- `apps/<key>/README.md`: what it does, command line, every address it contacts, how it is tested.

## 2. Workspace and build

| File | Change |
|---|---|
| `Cargo.toml` (root) | add `"apps/<key>"` to `members` |
| `tools/versions.py` | add `<key>` to the list inside `APPS` (folder, package and exe follow the `plume-<key>` rule) |
| `launcher/build.rs` | add `"<key>"` to the `apps` list (order = order in the compressed stream; Mail stays last). `build.ps1` then sets `PLUME_<KEY>_EXE` from `versions.py plan` by itself |
| `tools/test_versions.py` | only if a test enumerates apps |

## 3. Installer (`launcher/src/main.rs`)

- `ONES`: a `One { key, name, exe, unregister, needs }` entry and the array length (`[One; 19]` today).
- `DEFAULTS` (length 6 today) if the app can be the default for file types: name in RegisteredApplications, `Software\Plume\<Dir>`, its ProgIDs.
- Nothing more for starting with Windows: the test `the_apps_are_the_ones_of_the_start_table` reads `crates/plume-update/src/startup.rs` and requires one `s("<key>", "<Name>", "plume-<key>.exe",` line per `ONES` entry (plus Plume Suite and Plume Web), and `start_cleanup` removes the app's Run value at removal.
- Translations of any new installer text: `launcher/src/i18n.rs` (`i18n.md`).
- `apps/suite/tests/test_setup.py`: add the key to `NEW`.

## 4. Updates (`crates/plume-update`)

- `src/catalog.rs` `KEYS`: `("<key>", "plume-<key>.exe")` and the length (20 today). Without it, `apps.json` entries for the app are ignored and `newer_release` finds no key for its exe.
- `src/startup.rs` `STARTERS`: `s("<key>", "<Name>", "plume-<key>.exe", None | BG)` and the length (22), in the hub's order.

## 5. Plume Suite (`apps/suite`)

| File | Change |
|---|---|
| `src/apps.rs` | `App` variant (order matters: arrays below are indexed by it), `COUNT` (21 today), `ALL`, `SHOWN` (order of cards), `INFO` (key, name, exe, Start menu shortcut `<Name>.lnk`), `needs` (if it needs another app, as Boost needs Backup), `defaults` (its `plume_defaults::Spec`), `BROKEN` only if it ships broken |
| `src/ui.rs` | `LOGOS`: `include_bytes!` of `plume-<key>-256.png` at the app's index, before the suite logo |
| `src/i18n.rs` | `desc` array of `Strings`, in `EN` and `FR` (length `COUNT`); then `extract.py` / `generate.py` |
| `src/pages/moving_core.rs` | `TABLE` entry: `settings_only("<key>", App::<X>, "<Dir>", "what moves")` or a full `AppData` (what moves to another PC, what is locked by DPAPI) |
| `src/pages/autostart_core.rs` | `TABLE` entry `e(App::<X>, "<Dir>")`, or an `Entry` with its start value and keyboard shortcuts |
| `src/pages/today_core.rs` | `PUBLISHERS` (and its length) only if the app writes `today.json`; also a `Kind` in `crates/plume-ui/src/today.rs` |
| `src/stale.rs` | `NEVER_FORCE` if the app must never be ended by force during an update (long jobs) |
| `src/tools.rs` | `has_tools` if it fetches FFmpeg or yt-dlp with `--install-tools`; then also `TOOLS_USERS` in `apps/web/src/setup.rs` (the shared tools folder is kept while one of them is installed) |
| `src/pages/repair_core.rs` | nothing usually: `Target::App(app).files()` comes from `App::exe_name` (a test asserts Boost's) |

Then search `apps/suite/src` for `COUNT]` and `App::Boost` once more: every array sized by `COUNT` must get the new slot.

## 6. File types (only if the app opens files)

`crates/plume-defaults/src/lib.rs`: a `Spec` (`exe`, `types: &[ProgId { id: "Plume<Name>.<Kind>", name, exts }]`), used by `App::defaults` and the installer's `DEFAULTS`.

## 7. Translations

- `tools/i18n/common.py`: add `("<key>", "apps/<key>/src/i18n.rs")` to **TR_APPS** (or **STRUCT_APPS** for a `Strings` app), `PAIRS` if it writes pairs.
- `python tools/i18n/extract.py`, translations `tools/i18n/<code>/<key>.json` for the 9 languages, `python tools/i18n/generate.py` (`i18n.md`).

## 8. Assets

`assets/brand/plume-<key>.svg`, add it to `LOGOS` in `assets/brand/make-icons.py`, run it: `plume-<key>.ico`, `plume-<key>-256.png` (`assets.md`).

## 9. Documents

- `README.md`: the app list, the privacy paragraph (every address it contacts, or "no network connection"), "Project layout".
- `AGENTS.md`: the "Where things are" table.
- `docs/ai/apps/<key>/` (card and files), then `python tools/ai_docs.py maps` and `check`.
- `CHANGELOG.md` and `CHANGELOG.fr.md`; optionally `docs/whatsnew/<version>/` (`whatsnew.md`).

## 10. Website (the PlumeSite repository)

**tools/apps_data.py** (`APPS`: key, name, group, page, logo, colours; and its page in `PAGES`), **tools/sizes.py** (`KEYS`), **js/config.js** (`released`), then **tools/build_site.py**, **tools/og.py**, **tools/lang_extract.py** and translations, **tools/lang_build.py** (`website.md`).

## 11. Checks

```powershell
cargo build --release -p plume-<key>
cargo test -p plume-<key> ; cargo test -p plume-suite ; cargo test -p plume-update
cargo test --manifest-path launcher\Cargo.toml
python -m unittest tools.test_versions
python tools\versions.py table        # the new app shows "(new)"
.\build.ps1                           # the installer carries it; dist\apps.json lists it
python apps\suite\tests\test_setup.py # (see its header for its arguments)
```

A new app has no published version: the guard accepts any version for it, and it is built (not taken from the store).
