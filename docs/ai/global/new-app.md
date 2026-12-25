# global: adding an app (every place to touch)

Read this when you add a new app to the suite. The list was checked on everything that changed outside its own folder when the 22nd app, Plume Replay (`replay`), was added. Follow it in order, then search the repository for the key of the last app (`"replay"`, `App::Replay`, `plume-replay`) to catch anything new.

Below, `<key>` is the short name (`weather`), `<Name>` the display name (`Plume Weather`), `<Dir>` the data folder name (`Weather`). An array with a length is a compile error until the length is raised too. The lists that nothing checks are marked **silent**.

## 1. The app itself

- `apps/<key>/Cargo.toml`: `name = "plume-<key>"`, `version = "1.0.0"  # this app's own version (see the workspace Cargo.toml)`, `edition = "2024"`, `build = "build.rs"`, `[[bin]] name = "plume-<key>"`, `[features] test-hook = ["plume-ui/test-hook"]`, `plume-ui` and `plume-update` path dependencies (`plume-defaults` if it opens file types).
- `apps/<key>/build.rs`: `include!("../../tools/icon_res.rs");` and `embed_icon(<repo>/assets/brand/plume-<key>.ico, "<Name>", "plume-<key>.exe")` (`build.md`).
- `apps/<key>/src/main.rs` and the usual files (`conventions.md`, `docs/ai/crates/plume-ui/recipes.md`): `MARK`, `LOGO`, `i18n.rs` + `i18n_more.rs`, `settings.rs` with `PLUME_<KEY>_DIR`, `test_hook.rs` with `PLUME_<KEY>_TEST_PORT`, `PLUME_<KEY>_NOACTIVATE`.
- If it waits near the clock: `--background`, its Run value through `plume_ui::startup`, and a window that costs nothing while it is hidden ("An app that waits near the clock" in [../crates/plume-ui/recipes.md](../crates/plume-ui/recipes.md)).
- If the installer must undo something at removal (Run value, file types, hooks), give the app a switch (`--unregister`, `--undo-all`...) that does it without a window. An app that waits near the clock also ends its running copy there.
- `apps/<key>/README.md`: what it does, command line, every address it contacts, how it is tested.

## 2. Workspace and build

| File | Change |
|---|---|
| `Cargo.toml` (root) | add `"apps/<key>"` to `members`; `Cargo.lock` follows at the next build |
| `tools/versions.py` | add `<key>` to the list inside `APPS` (folder, package and exe follow the `plume-<key>` rule) |
| `launcher/build.rs` | add `"<key>"` to the `apps` list (order = order in the compressed stream; Mail stays last). `build.ps1` then sets `PLUME_<KEY>_EXE` from `versions.py plan` by itself |

`release.ps1` stops while a file is not known to git: `git add` the new ones (app, icons, translations, documents).

## 3. Installer (`launcher/src/main.rs`)

- `ONES`: a `One { key, name, exe, unregister, needs }` entry.
- `DEFAULTS` if the app can be the default for file types: name in RegisteredApplications, `Software\Plume\<Dir>`, its ProgIDs.
- Nothing more for starting with Windows: the test `the_apps_are_the_ones_of_the_start_table` reads `crates/plume-update/src/startup.rs` and requires one `s("<key>", "<Name>", "plume-<key>.exe",` line per `ONES` entry (plus Plume Suite and Plume Web), and `start_cleanup` removes the app's Run value at removal.
- Translations of any new installer text: `launcher/src/i18n.rs` (`i18n.md`).
- `apps/suite/tests/test_setup.py`: the key in `NEW`, and `COUNT` (**silent**: it runs by hand).

## 4. Updates (`crates/plume-update`)

- `src/catalog.rs` `KEYS`: `("<key>", "plume-<key>.exe")` (**silent**). Without it, `apps.json` entries for the app are ignored and `newer_release` finds no key for its exe.
- `src/startup.rs` `STARTERS`: `s("<key>", "<Name>", "plume-<key>.exe", None | BG)`, in the hub's order. With `BG`: also the list in the test `one_value_per_program` and the comment at the top of the file.

## 5. Plume Suite (`apps/suite`)

Every array of `COUNT` items is indexed by the place of the app in `App`: put the new app last in `App` and at the same place everywhere.

| File | Change |
|---|---|
| `src/apps.rs` | `App`, `COUNT`, `ALL`, `SHOWN` (order of the cards), `INFO` (key, name, exe, Start menu shortcut `<Name>.lnk`), `needs` (if it needs another app, as Boost needs Backup; the same in `ONES`), `defaults` (its `plume_defaults::Spec`), `BROKEN` only if it ships broken |
| `src/list.rs` | `GROUPS`: its index in a group, in the order of `SHOWN` (a test compares them); `what`: a few words |
| `src/ui.rs` | `LOGOS`: `include_bytes!` of `plume-<key>-256.png` at the app's index, before the suite logo |
| `src/i18n.rs` | `desc` of `Strings`, in `EN` and `FR` |
| `src/pages/moving_core.rs` | `TABLE` entry: `settings_only("<key>", App::<X>, "<Dir>", "what moves")` or a full `AppData` (what moves to another PC, what is locked by DPAPI, what stays) |
| `src/pages/autostart_core.rs` | `TABLE` entry `e(App::<X>, "<Dir>")`, or an `Entry` with its start value and its keyboard shortcuts. With a start value: also the list in the test `table` and the comment at the top. With shortcuts: `KEY_NAMES` and `Keys::parse` must read every key the app can save (**silent**: the page then shows no key) |
| `src/pages/i18n.rs` | the French of every new text of `what`, `TABLE` (`start_what`, a shortcut's `what`) and `moving_core.rs` |
| `src/pages/today_core.rs` | `PUBLISHERS` only if the app writes `today.json`; also a `Kind` in `crates/plume-ui/src/today.rs` |
| `src/stale.rs` | `NEVER_FORCE` if the app must never be ended by force during an update (long jobs); if not, the lists of its tests. A window the app lays over the screen for a moment (a word, a toast) must not count as the person's: `seen` (**silent**: the app then stays on its old version) |
| `src/weekly.rs` | nothing, but choose the names of the settings with care (**silent**): `without_secrets` leaves out of the weekly copy a text or a list whose name has a word like `password`, `token`, `auth`, `pin`, or `key` when its value is not a keyboard shortcut |
| `src/tools.rs` | `has_tools` if it fetches FFmpeg or yt-dlp with `--install-tools`; then also `TOOLS_USERS` in `apps/web/src/setup.rs` (the shared tools folder is kept while one of them is installed) |

## 6. File types (only if the app opens files)

`crates/plume-defaults/src/lib.rs`: a `Spec` (`exe`, `types: &[ProgId { id: "Plume<Name>.<Kind>", name, exts }]`), used by `App::defaults` and the installer's `DEFAULTS`.

## 7. Translations

- `tools/i18n/common.py`: add `("<key>", "apps/<key>/src/i18n.rs")` to **TR_APPS** (or **STRUCT_APPS** for a `Strings` app), `PAIRS` if it writes pairs (**silent**).
- `python tools/i18n/extract.py`, then the 9 languages: `tools/i18n/<code>/<key>.json`, and the new numbers of `suite.json` and `suite-pages.json` (the hub's texts of part 5), then `python tools/i18n/generate.py` (`i18n.md`).

## 8. Assets

`assets/brand/plume-<key>.svg`, add it to `LOGOS` in `assets/brand/make-icons.py`, run it: it writes `plume-<key>.ico`, `plume-<key>-256.png` and `family.png` (`assets.md`).

## 9. Documents

- `README.md`: the number of apps at the top, the table of apps, the privacy paragraph (every address it contacts, or that it has none), "Project layout".
- `AGENTS.md`: the number of programs at the top, the "Where things are" table.
- `docs/ai/apps/<key>/` (card and files); `crates/plume-ui/README.md` and the files of `docs/ai/` that count the apps or name them one by one: search `docs/ai` for the key of the last app and for the old number. Then `python tools/ai_docs.py maps` and `check`.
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
