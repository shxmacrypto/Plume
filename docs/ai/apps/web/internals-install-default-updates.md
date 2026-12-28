# web: internals of install, uninstall, default browser and updates

Read this when you change `--register`/`--uninstall`, the uninstall's data deletion, registration as a browser, the default-browser prompt, the single-instance hand-off, or Plume Web's own update flow.

## Install and register (`src/setup.rs`)

PlumeSetup.exe copies files into `%LOCALAPPDATA%\Programs\Plume` and runs `plume.exe --register [--desktop]`. `setup::register`: COM init, language from `plume.json` (`choose_lang` → `i18n::set_from_file`), Start menu shortcut `Plume Web.lnk` (old `Plume.lnk` removed; a desktop shortcut made with `--desktop` or when an old desktop `Plume.lnk` existed, which is renamed). In the sandbox (`setup::sandbox`) only the Start menu shortcut is made. Then the Uninstall key (skipped when `in_suite()`: `PlumeSetup.exe` or a `plume-*.exe` next to it, Plume Suite owns the Apps entry) and `defbrowser::register`. `installed()` = the running exe's folder is `install_dir()`.

`setup::cleanup` (thread at each installed start, after 5 s): deletes in the program folder the browser's own replaced files (`plume.old*`, `WebView2Loader.old*`) unless an update cut half way still needs them (`plume_update::place::needed`) or an installer is at work there (mutex `place::lock_name`); the files of the other apps are Plume Suite's to tidy. Then `app`, `updates` in the data folder.

## Uninstall (`setup::uninstall`)

1. Unless `--quiet`: confirm (Yes/No). Refused with code 2 while `running()` (mutex).
2. Unless `--quiet`: "Also delete Plume Web's data?" (No by default).
3. Shortcuts removed (desktop only outside the sandbox); Uninstall key removed only when its display name is `Plume Web` (`remove_entry`; the suite's entry has the same key); `defbrowser::unregister`.
4. `remove_own(data, programs, wipe)`: always `app`, `updates`; `tools` only if none of `plume-music.exe`, `plume-convert.exe`, `plume-cut.exe` is installed; with `wipe` the browser's `OWN_FILES` and `OWN_DIRS` (`EBWebView`, `extensions`, `reading`). Never another app's folder. The data folder itself is removed only if empty. A unit test checks every file name the browser writes is on the list.
5. `clean_programs`: a hidden `cmd /c ping -n 3 127.0.0.1 >nul & …` (the folder is given in the environment variable `PLUME_PROGRAMS`, never in the command) deletes the exe after exit: only `plume.exe` (and `WebView2Loader.dll` unless Plume Music is installed, which uses it), then the folder if empty. The matching update files go by name.

## Default browser (`src/defbrowser.rs`)

- Registration (`register`, also on `def-set` for installed copies): ProgId `PlumeHTML` with command `"exe" --single-argument %1`, `StartMenuInternet\Plume` capabilities (http, https; .htm .html .shtml .xht .xhtml), `RegisteredApplications`, `OpenWithProgids` values; `SHChangeNotify(SHCNE_ASSOCCHANGED)`. Windows changes nothing until the person chooses.
- `is_default`: ProgId of the https association under `UserChoiceLatest\ProgId`, `UserChoiceLatest`, then `UserChoice` equals `PlumeHTML`.
- Prompt: bar `defBar` in the interface when installed, not default, `defAsk` on, onboarded, not private, and `defLast` older than 7 days; also the last onboarding step. `def-set` registers, opens `ms-settings:defaultapps?registeredAppUser=Plume` and stores `defLast`; `def-later` stores `defLast`; `def-never` sets `defAsk = false`. When a window regains focus, `check_default` toasts `def.done` once Plume became default.
- Single instance: see [interfaces.md](interfaces.md) (`start_lock`, `hand_off`, `received`, profile key = FNV-1a of the lower-cased data dir, `| 1`).

## Updates (`App::update_check`, `update_install`, crate plume-update)

Since 2.0.0 each app has its own version. Plume Web compares its `VERSION` (`CARGO_PKG_VERSION`) with its entry `web` in the release's `apps.json`, never with the suite tag.

- Check: interface `checkUpdate(false)` 8 s after load (once per run, all windows share the result through `upd_auto` and `UPDS` replay) when `updates` is on, or on demand. Thread: `update::app_release("web", VERSION)` → `{state: "available", tag, page}` | `{state: "latest", tag: VERSION, page}` | `{state: "error", err}`.
- Install (installed copy only; otherwise the button opens the release page): `update::latest_cached()` (API answer reused by "Retry"), `catalog::fetch(tag)` › `newer_for("web", VERSION)` (none → error "Plume is already up to date"), asset required, `downloading` with `pct` (and `recv` once data flows), `update::download` (into `data_dir\updates`, SHA-256 checked by the crate), `installing`, `update::install_apps(file, &["web"])` (only Plume Web; Plume Suite later offers the others from the same installer), file deleted, `ready`; errors → `failed`.
- `Ev::Upd`: a late `available`/`latest`/`error` never overwrites an install in progress or `ready`. The interface keeps an announced version when an automatic check later fails, watches for 10 s without news ("GitHub is slow", link to the page), hides a version dismissed with "Later" (`localStorage` `plume.updLater`).
- `update-restart` when `ready` → `App::restart`: saves, starts the installed `plume.exe` (or the current exe) with the original arguments minus `--single-argument…`, `--restarted`, `--eco`, plus `--restarted`, then quits.
