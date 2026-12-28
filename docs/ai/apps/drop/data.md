# apps/drop: files and settings
Read this when you need a file, setting or stored field of Plume Drop: path, format, defaults, who writes it and when.

## Folder

`settings::data_dir()` = `PLUME_DROP_DIR`, else `%LOCALAPPDATA%\Plume\Drop` (temp folder if `LOCALAPPDATA` is unset). All JSON files are written by `settings::write_json`: pretty JSON to `<name>.tmp`, flushed to the disk (`sync_all`), then renamed over the file (after a crash or power cut: the old file or the whole new one). `load_json` reads them: no file = the default (a first start); a file that cannot be understood is moved aside (`settings.json.bad`, `.bad2`…) and the default takes its place; a file another program holds is asked again for about 1 s, then the default serves for this launch only and nothing is written over the file (`Settings::hold`, `Inner::known_hold`, `App::history_hold`).

| File | Content | Written | Read |
|---|---|---|---|
| `settings.json` | `Settings` | first start (new code), every settings change, New code, Change folder | start |
| `devices.json` | list of `hub::Known` | Allow, Disconnect/Forget, a known device's new name, start (when pre-key entries are dropped) | `Hub::new` |
| `history.json` | list of `settings::Entry` | after each finished transfer, offer, text, Clear, Stop, every tick if a save was counted, window close | start |
| Today line | `plume_ui::today::publish(data_dir, lines)` | with each history save | Plume Suite's Today page |

## Settings (`Settings`, `#[serde(default)]`)

| Key | Type | Default | Effect |
|---|---|---|---|
| `folder` | path | `<Windows Downloads>\Plume Drop` (`FOLDERID_Downloads`, else `%USERPROFILE%\Downloads`) | where received files go (created on first upload) |
| `copy_text` | bool | true | received text goes to the clipboard |
| `open_links` | bool | false | received links open in the default browser |
| `lang` | string | `"system"` | `system` or a code of `plume_ui::lang::ALL` |
| `token` | string | made at load if shorter than 16 chars (`util::new_token`, 22 chars) | the code of the QR link; stays across launches |
| `port` | u16 | `PORT` = 53917 (0 → 53917) | first port tried |

The code is stored in clear text in the user's profile (it must be shown in the QR code anyway).

## Known device (`hub::Known`)

```json
[{"id":"3f9c…32 hex","name":"Pixel 8","added":1765000000,"key":"43 letters and digits"}]
```

`key` empty or not 43 chars (files from before keys) → the entry is dropped at start and the device is asked again.

## History entry (`settings::Entry`)

| Field | Meaning |
|---|---|
| `id` | the server's id (incoming transfer, text, or offer id); the server counts from the clock in ms at each launch (a phone's page left open lives longer than a launch and knows an offer by its id alone), always above the numbers given to the lines read from the file, which start at `OLD_IDS` (2^40) |
| `dir` | `In` (phone → PC) or `Out` |
| `kind` | `File`, `Text`, `Link` |
| `name` | file name, or the text itself |
| `path` | received or offered file/folder; none for text |
| `size` | bytes |
| `done` | not saved (`#[serde(skip)]`): progress |
| `state` | `Running`, `Done`, `Failed`, `Shared` (offered now) |
| `device` | where it came from, or the last device that saved it |
| `at` | Unix seconds |
| `saves` | how many complete saves by phones (default 0 for old files) |

Newest first; `save_history` keeps the first `HISTORY_MAX` = 300 rows that are not `Running`. At the window's close a line still `Running` is saved as `Failed`. `load_history`: `Running` → `Failed` (from older versions), `Shared` → `Done` (offers end with the app). Texts received are kept in clear in `history.json` (the Today line never includes them).

## Received files

In `folder`: the final file plus its `:Zone.Identifier` stream (`ZoneId=3`). During a transfer: `.plumedrop-<id>-<8 chars>.part` (hidden-looking name, kept at most 15 min for a phone that left, removed on failure and when the window closes, even in the middle of a file; cleaned at start after 24 h if left by a crash). See [internals-transfers.md](internals-transfers.md).

## Memory only

Offers, tickets, devices' live state, wrong-code counters, the connection budget, asks. Nothing of these survives a restart.

## Registry

None. No Run value, no file association. The installer removes nothing specific for Drop besides a `Plume Drop` Run value if one exists ([../../launcher/internals-uninstall.md](../../launcher/internals-uninstall.md)).
