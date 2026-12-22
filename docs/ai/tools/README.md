# tools: card

Read this first for the scripts of `tools/` (versions, translations, release helpers, icon resources, docs maps) and to find the file that documents each one.

Folder `tools/`: no Rust program, nothing shipped. Python 3.11+ standard library, PowerShell (ASCII only), one Node script, one Rust file included by every `build.rs`. Root scripts `build.ps1` and `release.ps1` are documented in `docs/ai/global/build.md` and `docs/ai/global/release.md`.

| File | What | Run by | Read |
|---|---|---|---|
| `versions.py` | each app's version: guard `check`, `table`, `bump`, `plan`, `apps-json`, `store-fill` | `build.ps1`, `release.ps1`, you | `versions-py.md`, `docs/ai/global/versions.md` |
| `test_versions.py` | its tests (scratch git repository) | `python -m unittest tools.test_versions` | `versions-py.md` |
| `icon_res.rs` | `embed_icon`: icon, version information, manifest of every exe | every `build.rs` (22) | `release-helpers.md`, `docs/ai/global/build.md` |
| `i18n/common.py`, `extract.py`, `check.py`, `generate.py`, `web_extract.js` | translations of every app into 9 languages | you, after a text changes | `i18n-scripts.md`, `docs/ai/global/i18n.md` |
| `i18n/en/*.json`, `i18n/<code>/*.json` | texts with ids, translations (huge: never read whole) | the scripts | `i18n-scripts.md` |
| `site-notes.ps1` | changelogs → the website's release-notes data | `release.ps1` | `release-helpers.md` |
| `discord-release.ps1` | announcement in Discord, English then French | you, after publishing | `release-helpers.md` |
| `winget.ps1` | winget manifests into `target\winget\<version>\` | you, after publishing | `release-helpers.md` |
| `ai_docs.py` | `maps`, `check`, `stale` of `docs/ai` | you, after code or doc changes | `ai-docs.md` |

## To change X, open Y

| To change | Open | Read |
|---|---|---|
| what counts as an app change, the store, `apps.json` | `tools/versions.py` (`counts_for_exe`, `survey`, `judge`, `store_fill`, `apps_json`) | `versions-py.md` |
| the list of apps known to the tools | `APPS` in `tools/versions.py`, **TR_APPS**/**STRUCT_APPS** in `tools/i18n/common.py` | `docs/ai/global/new-app.md` |
| which translations are accepted | `good` in `tools/i18n/generate.py` and `check.py` (keep both equal; the website's build script copies them too) | `i18n-scripts.md` |
| the generated Rust of translations | `tools/i18n/generate.py` | `i18n-scripts.md` |
| exe resources | `tools/icon_res.rs` | `docs/ai/global/build.md` |
| the Discord post, winget manifests | `tools/discord-release.ps1`, `tools/winget.ps1` | `release-helpers.md` |
| docs checks | `tools/ai_docs.py` (`FORBIDDEN`, `LIMIT`, `check`) | `ai-docs.md` |

## Files of this folder

`versions-py.md`, `i18n-scripts.md`, `release-helpers.md`, `ai-docs.md`, and the generated `MAP.md`, `SYMBOLS.md`.

## The 5 worst traps

1. `build.ps1` stops when an app changed without a version bump: run `python tools\versions.py bump <key> patch`, never lower a version.
2. `store-fill` only accepts an installer that matches the published `PlumeSetup.exe.sha256`: run it after the release is online.
3. Changing an English text gives it a new id: its 9 translations are lost until redone; run `extract.py` before `generate.py`.
4. A `windres` failure stops a `build.ps1` build (`PLUME_RELEASE`) but is only a warning elsewhere: that exe has no version information and the app thinks it is `0.0.0`; a `CARGO_TARGET_DIR` written with `/` causes it.
5. `.ps1` files must stay ASCII; the webhook address of `discord-release.ps1` lives outside the repository and must never be committed.
