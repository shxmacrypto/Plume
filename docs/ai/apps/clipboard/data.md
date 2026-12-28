# clipboard: files, registry, settings

Read this when you need a path, a setting with its default, or the registry value.

## Folder

`%LOCALAPPDATA%\Plume\Clipboard` (`store::dir`; `PLUME_CLIPBOARD_DIR` overrides; temp folder if `LOCALAPPDATA` is missing). History, picture and `.bad` files: see [store](internals-store.md).

`history` file, `apps`: where the programs copied from are (file name → path), only those an item still comes from; their name and icon are read there. Absent in files of older versions, ignored by them.

## Registry

`HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (test builds: `PLUME_CLIPBOARD_RUN_KEY`), value `Plume Clipboard` = `"<exe>" --background` (`sys::set_autostart`). The toggle shows `sys::autostart()` (`plume_ui::startup::on`: the value exists and Windows' own list of startup apps has not switched it off), not a setting. It is read again when the Settings page is shown and when the window comes back to the front there. `--unregister` removes it.

## `settings.json` (`Settings`, `#[serde(default)]`)

| Key | Type | Default | Choices in the UI | Effect |
|---|---|---|---|---|
| `theme` | string | `system` | system, dark, light | `model::theme_for`; accent `ACCENT` = `0xc026d3` (fuchsia) unless Plume Suite sets one |
| `lang` | string | `system` | System + `plume_ui::lang::ALL` | `i18n::set` |
| `hotkey` | string | `Ctrl+Shift+V` | captured keys | panel shortcut ([capture and paste](internals-capture-and-paste.md)) |
| `max_items` | u32 | 500 | `MAX_ITEMS` = 100, 500, 1000, 5000 | unpinned items kept |
| `days` | u32 | 30 | `DAYS` = 1, 7, 30, 365, 0 (Always) | age limit, pins aside |
| `max_image_mb` | u32 | 10 | `IMAGE_MB` = 2, 10, 25, 50 | largest PNG kept (what is read is bound by `MAX_RAW_IMAGE`, not by this) |
| `images` | bool | true | | keep pictures |
| `files` | bool | true | | keep copied file lists |
| `encrypt` | bool | true | | `history.dat` and `.dat` pictures sealed with DPAPI |
| `ignored` | string list | `keepass.exe`, `keepassxc.exe`, `1password.exe`, `bitwarden.exe`, `plume-passwords.exe` | add/remove | copies whose clipboard owner exe is listed are not kept |
| `paste` | bool | true | | picking in the panel also presses Ctrl+V |
| `paused` | bool | false | | nothing new kept (tray menu too) |
| `hide_passwords`, `hide_ips`, `hide_keys` | bool | true | | sensitive detection per kind |
| `secret_minutes` | u32 | 60 | `SECRET_MINUTES` = 5, 15, 60, 480, 1440 | life of unpinned sensitive items |
| `never_keep_secrets` | bool | false | | sensitive copies skipped |
| `hold` | — | not serialised | | set when the file could be neither read nor moved aside: settings are not saved this session |

- `settings::clean_app`: an added app name is trimmed, unquoted, reduced to its file name, lowercased, `.exe` appended if missing; names with `* ? < > | :` refused.
- `Settings::load(dir)`: missing file → defaults; unreadable or invalid → renamed to `settings.json.bad` (then `.bad2`…`.bad99`) and defaults; if it cannot be moved, `hold` = true. Uses `store::read_patiently` (a locked file is waited for about 0.75 s).
- `Settings::save`: through `store::write_synced` (`settings.json.tmp`, flushed to the disk, then renamed); skipped when `hold`.
- Saved on every change (`App::settings_changed`) and at close.

## Shared with other Plume apps

- Language and theme "system": Plume Suite's choice, else Plume Web's, else Windows' (`plume_ui::lang`, `plume_ui::look`).
- Plume Passwords' copies carry the exclusion formats and its exe is in `ignored` by default.
- Plume Suite's startup page and the update system list Plume Clipboard as a background app (`crates/plume-update/src/startup.rs`).
