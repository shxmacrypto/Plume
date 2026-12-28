# global: code style and conventions actually used

Read this before writing code in any app or crate, so it looks and behaves like the rest: formatting, comments, names, errors, unsafe, settings files, features.

## Formatting and lint

- `rustfmt.toml`: `edition = "2024"`, `max_width = 160`, `use_small_heuristics = "Max"` (whatever fits on one line stays on one line). `cargo fmt --all --check` must print nothing.
- `cargo clippy --workspace --all-targets` must be clean. No crate-level `#![allow]` is used in `apps/`, `crates/`, `launcher/`; item-level `#[allow(..)]` appears in about 110 places, each on one item.
- Generated tables: their functions and statics carry `#[rustfmt::skip]` (written by `tools/i18n/generate.py`), and 23 of the 25 `mod i18n_more;` declarations are also under `#[rustfmt::skip]` (not in `apps/web/src/main.rs` and `launcher/src/main.rs`).
- `.ps1` scripts are ASCII only (`AGENTS.md`): French text in `tools/discord-release.ps1` is built from char codes, `tools/winget.ps1` uses `\u` escapes with `[regex]::Unescape`.
- Edition 2024 everywhere: `let ... else`, let chains (`if let Some(x) = a && cond`), `unsafe extern`, `unsafe {}` inside `unsafe fn` bodies are used freely.

## Comments

- Every source file starts with a `//!` (or `//`) paragraph saying what the file is; `tools/ai_docs.py` puts its first sentence in `MAP.md`. Keep it true.
- Doc comments (`///`) on almost every item, written as plain sentences about what it is or does, often with the reason. Parenthesised side remarks explain non-obvious lines: `// (state looked up again: the window may have been closed ...)`.
- Older files are commented in **French**, newer ones and new code in **English**. Both are current. Write new comments in English.
- Tests are named as sentences: `a_busy_application_does_not_make_the_thread_spin`, `ctrl_backspace_stays_on_its_line`.
- Comments that cite a measurement give the numbers and the date (`vendor/rubato/PLUME.md`, `crates/plume-ui/src/glass.rs` `shared_pane`).

## Names and layout of an app

- Package `plume-<key>`, binary `plume-<key>.exe`, folder `apps/<key>`; Plume Web is package `plume`, `plume.exe`.
- `src/main.rs`: a header comment with the command line, `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`, `mod` list (`#[cfg(feature = "test-hook")] mod test_hook;`), `const MARK: &str = "Plume<Name>Window"` for single instance, `LOGO` = `include_bytes!` of `assets/brand/plume-<key>-256.png`, then `main` (headless switches first, `launch::start`, DPI awareness, COM, `Gfx::new().expect("Direct2D")`, `window::create(..).expect("window")`, `win.mark`, test hook, `window::run()`).
- `src/i18n.rs` (+ generated `src/i18n_more.rs`), `src/settings.rs` (`Settings` with `#[serde(default)]` and a hand-written `Default`, `data_dir()`), `src/ui/` (`App` implementing `plume_ui::Handler`, `Hit` enum, `paint.rs`/`draw.rs`), `src/test_hook.rs`.
- Data folder `%LOCALAPPDATA%\Plume\<Name>\`, replaced by `PLUME_<KEY>_DIR` in tests; programs in `%LOCALAPPDATA%\Programs\Plume\`.
- Settings values are strings for choices (`"system"`, `"dark"`, `"light"`; language codes), with the list of allowed values in the doc comment.

## Errors

- No `anyhow`/`thiserror` in the project's own code. Fallible functions return `Result<T, String>` (the most common shape, a message for the person or the log), `Result<T, &'static str>`, an app enum (`VideoFail`, `Why`), or `Option<T>` when the reason does not matter.
- Win32 calls whose failure changes nothing are written `let _ = Call(..);`. Chains use `.ok()?`.
- Panics only for programming errors or impossible start-up states: `Gfx::new().expect("Direct2D")`, `expect("window")`, generated-table lookups. Release builds abort on panic (`panic = "abort"`), so a panic in a worker thread kills the app: return errors instead.
- Poisoned mutexes are recovered, not propagated: `lock().unwrap_or_else(|e| e.into_inner())`.
- Files that matter are written atomically: a temporary file next to the target then `std::fs::rename` (e.g. `apps/boost/src/settings.rs` `save_json` with `.tmp`, `plume_ui::today` with `today.json.<pid>.tmp`, `tools/versions.py` with `.part` + `os.replace`).
- Unreadable or invalid input gives the default, never an error dialog (`look::parse`, `Settings` with `#[serde(default)]`).

## `unsafe`

- Every Win32/COM call is `unsafe` (windows-rs). Keep blocks small; wrap them in safe functions with a clear contract (`Window` methods, `Edit`).
- `// SAFETY:` comments exist where a raw pointer or a `Send`/`Sync` impl is justified (`crates/plume-ui/src/window.rs` `Sender`, `state`); write one for any new raw pointer, `from_raw`, `transmute` or manual `Send`.
- Raw pointers live in `GWLP_USERDATA` or message `LPARAM`s only for the window state and boxed tasks; ownership rules are in comments (`WM_APP_TASK`, `WM_NCDESTROY`).
- `#[deny(unreachable_patterns, unused_variables)]` on window procedures turns a mis-imported message constant into a compile error.

## Features and builds

- Only one feature convention: `test-hook` (never published). Everything a test needs (sockets, fakes, dialogs answered from variables, local servers for downloads) is behind it or behind a `PLUME_*` variable that only a test build honours.
- `cfg!(feature = "test-hook")` short-circuits dangerous actions in test builds (Plume Boost never elevates: `run_elevated` returns `None`).
- Optional dependencies are avoided; `default-features = false` with an explicit feature list is the rule for heavy crates (size of the installer, 12.9 MB at 2.2.0).

## Behaviour rules every app follows (from `AGENTS.md` and the code)

- Nothing goes online unless the person asked; every address an app contacts is named in its README and on the website.
- Tests never touch the real PC: data folders, registry roots (`PLUME_FEX_CLASSES_ROOT`), fakes, `PLUME_<APP>_NOACTIVATE` (no stolen focus), no sound.
- No code from AGPL or other copyleft projects; check licence and weight of a new dependency (`dependencies.md`).
- The interface exists in 11 languages (`i18n.md`).
- Raise the app's version when its folder changes (`versions.md`).

## JavaScript, Python, PowerShell

- Plume Web's interface: plain JS files `apps/web/src/ui/*.js`, one `feat_*.js` per theme; tests with `node --test`.
- Tools and test drivers are Python 3 standard library only (`tools/versions.py`, `tools/ai_docs.py`, `tools/i18n/*.py`, `apps/*/tests/**/*.py`).
- PowerShell scripts set `$ErrorActionPreference = "Stop"`, run cargo and git through `cmd /c "... 2>&1"` (stderr progress would otherwise stop the script), and write files as UTF-8 without BOM.
