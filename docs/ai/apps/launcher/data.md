# apps/launcher (Plume Launcher app): files, registry, settings
Read this when you need a file, key or setting of Plume Launcher: path, format, defaults, who writes it and when.

## Folder

`settings::data_dir()` = `PLUME_LAUNCHER_DIR` if set, else `%LOCALAPPDATA%\Plume\Launcher` (temp folder if `LOCALAPPDATA` is unset).

| File | Format | Written | Read |
|---|---|---|---|
| `settings.json` | pretty JSON of `Settings` | first start; every change in the settings window; test `set` | start (`Settings::load`) |
| `history.json` | compact JSON of `rank::History`, short names included ([internals-ranking.md](internals-ranking.md)) | each opened result, a pin, a short name, Clear, a forgotten file | start (`ui::load_history`) |
| `files.bin` | Plume FEx index format (`fex_core::index::Index::save`), with the root paths as "volumes" | each rebuild; deleted when "Files and folders" is turned off | service start, only if roots unchanged |

`settings.json` and `history.json` are written by `settings::write_atomic`: `<name>.tmp`, flushed to the disk (`sync_all`), then renamed (after a crash or power cut: the old file or the whole new one). A missing `settings.json` gives defaults and means "first start" (start with Windows turned on).

Both are read by `settings::read_saved`. A file that another program holds is tried again (5 times, 120 ms apart). One that is damaged is moved aside (`settings.json.bad`, `.bad2`…), the launcher starts with defaults or an empty history, and the default settings are saved at once: it is not a first start. When it is still held (nothing is wrong with it), or cannot be moved, `Settings::hold` or `Shared::history_hold` is set and nothing is written over it until it can be read: `Shared::found_again` tries each time the box or the settings open; the settings of the file then replace those in use, and what was picked meanwhile joins the history of the file (`History::join`).

## Settings (`settings.rs`, `Settings`, `#[serde(default)]`)

| Key | Type | Default | Values | Effect |
|---|---|---|---|---|
| `hotkey` | string | `"Alt+Space"` | `Ctrl`/`Control`, `Alt`, `Shift`/`Maj`, `Win`/`Windows` + one key: Space, Tab, Enter, 0–9, A–Z, F1–F24, the punctuation keys ; = , - . / ' and the grave accent (`key_name`: the names of a United States keyboard, whatever the one in use; the settings window shows the sign of the one in use, `Hotkey::shown`) | global shortcut (`sys::Hotkey::parse`; needs Ctrl, Alt or Win) |
| `apps` | bool | true | | app results |
| `files` | bool | true | | file results; off: nothing is read, and the index in memory and `files.bin` are deleted (`Files::set_on`) |
| `settings` | bool | true | | Windows settings pages |
| `windows` | bool | true | | the open windows |
| `commands` | bool | true | | Windows' commands |
| `calc` | bool | true | | calculator |
| `web` | bool | true | | web search row |
| `engine` | string | `"google"` | `google`, `bing`, `duckduckgo`, `ecosia` (unknown → Google) | `ENGINES` |
| `searches` | list of `{key, name, url}` | yt, w, maps, gh | `url`: `http(s)://` with `{q}` after the host, and `{lang}` for the language in use; anything else in a file written by hand is not opened (`Search::new`) | sites searched by a short name |
| `theme` | string | `"system"` | `system`, `dark`, `light` | `plume_ui::look::theme` |
| `lang` | string | `"system"` | `system` or a code of `plume_ui::lang::ALL` | `i18n::set` |

Missing keys in an older file take their default (test `old_files_keep_working`).

Engines (`ENGINES`): `https://www.google.com/search?q=`, `https://www.bing.com/search?q=`, `https://duckduckgo.com/?q=`, `https://www.ecosia.org/search?q=`. The query is trimmed and percent-encoded, space → `+` (`settings::encode`); in a web shortcut, space → `%20` (right in a path too).

## Registry

| Key | Value | Written by |
|---|---|---|
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` | `Plume Launcher` = `"<exe>" --background` (`REG_SZ`) | `sys::set_autostart(true)` at first start and from the settings toggle; deleted by the toggle and by `--unregister` |
| tests: `PLUME_LAUNCHER_RUN_KEY` (under HKCU), else in test mode `Software\Plume\LauncherTestRun` | same value | `sys::run_key` |

The installer also deletes the `Plume Launcher` Run value and its `StartupApproved` mark on removal ([../../launcher/internals-uninstall.md](../../launcher/internals-uninstall.md)).

"Start with Windows" goes through `plume_ui::startup`, which also reads and sets the switch of Windows' own list of startup apps (`…\Explorer\StartupApproved\Run`; tests: `<test key>Approved`).

## Read from elsewhere

- Start menu folders (`FOLDERID_Programs`, `FOLDERID_CommonPrograms`) and `shell:AppsFolder` (`apps.rs`).
- The titles of the open windows and the names of their programs, each time the box comes up; kept in memory only, never in `history.json`.
- Known folders and `%OneDrive%` for the index (`files.rs`).
- Plume Suite's look, accent, language and zoom through plume-ui (`plume_ui::look`, `plume_ui::lang`, `plume_ui::window::zoom`), at the start, then each time the box, the tray menu or the settings window opens if the date or the length of Plume Suite's `settings.json` changed (`ui::suite_file`, `Shared::follow_suite`; held by another program: the next time). Plume Web's own file is read again only with it.
- `%USERPROFILE%` to shorten file folders in the sub line (`ui::short_folder`).

No credentials, no cache besides `files.bin`; icons are kept in memory only.
