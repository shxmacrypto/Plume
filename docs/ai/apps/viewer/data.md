# viewer: files, registry, firewall rule, settings

Read this when you need what Plume Viewer stores and where, or the firewall rule it manages.

## `viewer.json` (`src/store.rs`)

Folder `store::dir()`: `PLUME_VIEWER_DIR`, else `%LOCALAPPDATA%\Plume\Viewer` (temp folder if `LOCALAPPDATA` is missing). Written to `viewer.tmp`, flushed to the disk (`sync_all`), then renamed (`Store::save`).

| Key | Type | Meaning |
|---|---|---|
| `id` | string | 9-digit PC ID |
| `token` | string | 48 hex chars proving the ID to the relay (never shown) |
| `pw_salt` | string | hex salt of the permanent password, empty if none |
| `pw_sealed` | string | hex DPAPI blob of the PBKDF2 key, empty if none |
| `autostart` | bool | written but the UI reads the Run value instead (`sys::autostart`) |
| `relay` | string | relay base URL; empty = `store::RELAY` |
| `guard_until` | number | Unix seconds until which the password needs the Accept prompt (0: off); missing in older files = 0 |
| `used` | bool | a device connected once: the three steps no longer show by themselves; missing in older files = false |
| `history` | array | the 20 last sessions (`Past`: `name`, `at` Unix seconds, `secs`, `password`), only those that linked |
| `clipboard` | bool | "Share the clipboard": the connected device may read and replace the copied text without asking; missing in older files = false |

- `Store::load`: unreadable file = defaults; an `id` that is not 9 digits or a `token` shorter than 32 chars → a new ID and token, saved at once. A file that is there but cannot be read now is never replaced: `Store::unsaved` is true, the window says so and it is tried again.
- `Store::save` answers whether the file was written; the window says when it was not.
- `Store::has_password` needs both `pw_salt` and `pw_sealed`. `Store::set_password(None)` clears both.
- The one-time code and the ticket of a session are never stored (in memory only). The password itself is never stored.
- Plume Suite's "Move to another PC" keeps this file with the PC (changelog: settings stay with this PC's Viewer ID).

## Today line (`src/today.rs`)

`plume_ui::today::publish_keyed(store::dir(), key, …)`: while a session is linked, one line `Kind::ViewerConnected` titled with the device name and the link time; key = session number or `none`. Written only when it changes. Never holds the code, password or relay.

## Registry

`HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (test builds: `PLUME_VIEWER_RUN_KEY`), value `Plume Viewer` = `"<exe>" --background` (`sys::set_autostart`, through `plume_ui::startup`: the switch is also off when Windows' own list turned the app off, and turning it on takes that away). Read again each time the window becomes active. Removed by `--unregister`.

## Windows Firewall rule (`src/firewall.rs`)

- `firewall::state()` (no rights needed): `Open` if the firewall is off for every current profile, or an enabled inbound Allow rule for this exe covers all current profiles and no enabled inbound Block rule for it touches them; else `Blocked`; `None` if unreadable.
- "Allow" in the window runs `plume-viewer.exe --firewall allow` with the `runas` verb (UAC), hidden, and waits. `firewall::apply(true)`: removes every rule whose application is this exe (by name, a refused UAC prompt may have left a Block), then adds rule `RULE` = "Plume Viewer": inbound, allow, UDP only (`PROTOCOL_UDP` = 17: the session socket is the only thing that listens), all profiles, enabled, application = current exe path, description "Lets phones on your network reach Plume Viewer directly (added by Plume Viewer, removed with it)."
- A rule added by an older version (any protocol) still counts as open, so nobody is asked again; it is replaced by the UDP rule the next time "Allow" is used, and removed on uninstall.
- `--firewall remove` removes them; `--unregister` asks for it when `firewall::has_rules()`.
- Path comparison `same_path`: quotes trimmed, `/` → `\`, case-insensitive.
- Test builds: `PLUME_VIEWER_FAKE_FIREWALL=<file>` stands for the firewall (content `allow` = open; absent = blocked).

## Files received

In Windows' Downloads folder (`files::downloads`): written as `<16 hex>.part`, given `:Zone.Identifier` (ZoneId=3), then their name by `MoveFileExW` without replacing (`files::settle`: "name (2).ext" when taken). A transfer that stops removes its `.part`; only a crash or a power cut in the middle can leave one.

## No other files

No log file. Settings (theme, language) come from Plume Suite through `plume_ui::look` and `plume_ui::lang`; Plume Viewer has no settings file of its own beyond `viewer.json`.
