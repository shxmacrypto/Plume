# passwords: files, registry, settings

Read this when you need a path, a file format, a registry value or a setting key with its default.

## Folder

`settings::data_dir()`: `PLUME_PASSWORDS_DIR` if set (tests), else `%LOCALAPPDATA%\Plume\Passwords` (falls back to the temp folder if `LOCALAPPDATA` is missing).

| File | Function | Format | Written by | When |
|---|---|---|---|---|
| `vault.ppw` | `settings::vault_path` | `PPW1` sealed file, see [vault format](internals-vault-crypto.md) | `Vault::save` via `write_atomic` | create, every change (`App::changed`), import, restore, folder changes, favorite toggle, master password change |
| `vault-unsaved.ppw` | `vault::unsaved_path` | the same sealed file | `Vault::put` | when the vault's own file cannot be written; removed at the next good save; read at start if newer than the vault |
| `copies\vault-{yyyymmdd}-{hhmmss}.ppw` | `copies::dir` | the same sealed file, as it was before the change | `copies::before_write`, `copies::keep` | first change of a day, and before going back to a copy; the last 10 are kept |
| `vault-damaged-{n}.ppw` | `copies::put_back` | what could not be opened | "Use this copy" on the lock screen | never removed by the app |
| `vault-other-{n}.ppw` | `Vault::keep_other` | another vault found in place of this one | `Vault::write` | never removed by the app |
| `vault.ppw.tmp` | — | the same bytes | `write_atomic` | for a moment before the rename |
| `form.bin` | `settings::form_path` | a form being filled, sealed with the data key (`Vault::set_aside`) | `Event::EndSession` | when Windows closes the session (or Plume Suite replaces the program) with something typed and not saved; read and removed at the next unlock |
| `hello.bin` | `settings::hello_path` | DPAPI blob of the 32-byte data key | `hello::enable` | Hello turned on; master password changed while on |
| `settings.json` | `Settings::file` | pretty JSON of `Settings` | `Settings::save` via `write_atomic` | every settings change, generator option change, slider release |
| CSV files `*.csv` | user's choice, never in the data folder | **in clear**, `csv::write` | `App::export_csv` | Settings, "Move to another password manager", after the master password |
| backups `*.ppw` | user's choice | same as the vault | `App::export_backup` | Settings, "Export…" |

Default backup name: `Plume Passwords backup {yyyy-mm-dd}.ppw` (UTC date, `paint::date`), filter `*.ppw`.

Nothing else is written: no log file, no cache, no network. `hello.bin` is removed by `hello::disable` (overwritten with zeros first).

## Registry

| Key | Value | Data | Who |
|---|---|---|---|
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (or `PLUME_PASSWORDS_RUN_KEY` in test builds) | `Plume Passwords` | `"<exe path>" --background` (REG_SZ) | `sys::set_autostart` from Settings, "Start with Windows"; removed by `--unregister` |

`sys::autostart` (`plume_ui::startup::on`): the value exists and Windows' own list of startup apps has not switched it off; the toggle reflects that, not a setting. Turning it on also turns Windows' switch on.

## Settings (`Settings`, `#[serde(default)]`)

Nothing secret. `Settings::load_in(dir)`: a missing file gives the defaults; a file that cannot be read or parsed is renamed to `settings.json.bad` (then `.bad2`…`.bad99`) and the defaults are used; if it cannot be moved, `hold` (not serialised) stops every save this session. `Settings::save_in` uses `write_atomic`.

| Key | Type | Default | Allowed | Effect |
|---|---|---|---|---|
| `theme` | string | `"system"` | `system`, `dark`, `light` | colours (`crate::theme`) |
| `lang` | string | `"system"` | `system` or a code of `plume_ui::lang::ALL` | `i18n::set` |
| `autolock_min` | u32 | 10 | UI: `AUTOLOCK` = 1, 5, 10, 30, 60, 0 (0 = never) | idle lock in `App::tick` |
| `lock_on_windows_lock` | bool | true | | lock on `WTS_SESSION_LOCK` |
| `clear_clipboard_s` | u32 | 30 | UI: `CLEAR` = 15, 30, 60, 120; code uses `max(5)` | clipboard clear delay |
| `autotype` | bool | true | | register the global shortcut |
| `hotkey` | usize | 0 | index in `HOTKEYS` | Ctrl+Alt+A, Ctrl+Shift+L, Ctrl+Alt+P, Ctrl+Alt+G (never reordered); one that writes a letter on the keyboard in use (AltGr) gives way to another (`settings::free_hotkey`, `App.hotkey_used`), and the settings page says so |
| `autotype_enter` | bool | false | | Enter after the password |
| `keep_running` | bool | true | | close hides the window, tray icon stays |
| `generator` | object | see [generator](internals-generator.md) | | `GenOptions` |

A stored value outside the UI lists still works in code; the segmented control then highlights its fallback index (autolock: 10 min, clear: 30 s).

Example:

```json
{"theme":"system","lang":"system","autolock_min":10,"lock_on_windows_lock":true,"clear_clipboard_s":30,
 "autotype":true,"hotkey":0,"autotype_enter":false,"keep_running":true,
 "generator":{"passphrase":false,"length":20,"upper":true,"lower":true,"digits":true,"symbols":true,
 "no_lookalikes":false,"words":5,"separator":"-","capitalize":true,"number":true}}
```

## Read by other Plume apps

- Plume Suite "Move to another PC" carries `Passwords\vault.ppw` (`apps/suite/src/pages/moving_core.rs`); Plume Suite's startup page reads/writes the Run value and shows the `hotkey`/`autotype` keys (`apps/suite/src/pages/autostart_core.rs`).
- Plume Suite's "Today" never reads this folder (`apps/suite/src/pages/today_core.rs`).
- Language and theme "system" come from Plume Suite's settings through `plume_ui::lang` and `plume_ui::look`.
