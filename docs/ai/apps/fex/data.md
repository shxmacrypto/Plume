# fex: files, registry and settings

Read this when you add or change a setting, or need to know every file and registry value Plume FEx reads or writes.

## Files

| Path | Format | Written by | When |
|---|---|---|---|
| `%LOCALAPPDATA%\Plume\FEx\settings.json` (`Settings::dir`; `PLUME_FEX_PROFILE` replaces the folder) | JSON, pretty-printed | `Settings::save` | on every change of a setting, on close (window placement) |
| `...\FEx\settings.json.tmp` | same | `Settings::save` | written first, then renamed over `settings.json` |
| `...\FEx\index.bin`, `index.tmp` | binary, `PFEXIDX6` ([fex-core data.md](../../crates/fex-core/data.md)) | index service (`search::save`) | after a full build; when changed and 15 min since the last save; before it leaves memory if a drive without a journal brought something; at exit if changed and older than 120 s |
| `%LOCALAPPDATA%\Plume\plume.json` | JSON, read only, key `cfg` | Plume Web | read at start (not with `PLUME_FEX_PROFILE`) for `lang` and `theme` |
| `%TEMP%\PlumeFEx\sftp\<server>\<16 hex>\<name>` | downloaded server files opened from FEx (the number stands for the folder of the server) | `remote_download`, `copies::place` | each open; the previous copy is replaced only if nobody changed it. At start, copies that arrived more than 7 days ago and were not changed are removed (`copies::clean`); anything else there stays |
| `...\FEx\copies.json`, `copies.json.tmp` | JSON: path, size, date and time of arrival of each of those copies | `copies` | each open, each clean-up |
| `<file>:Zone.Identifier` | `[ZoneTransfer]\r\nZoneId=3\r\n` | `ops::mark_from_internet` | every file downloaded from a server |
| `<dir>\.plume-extract-<pid>-<n>` | temporary folder | `archive::extract_here` | during "Extract here", removed after |
| CSV export | UTF-8 with BOM | `search::export` | user's choice |

`LOCALAPPDATA` missing → the temp folder is used instead. A BOM at the start of the JSON is accepted. A `settings.json` that does not parse is renamed `settings.json.bad` (`read_own`) and defaults are used.

## Settings (`src/app/settings.rs`, `Settings`)

Defaults are applied first, then Windows Explorer's own choices, then Plume's `plume.json` (`cfg.lang`, `cfg.theme`; its accent is ignored), then `settings.json`.

| Key | Type | Default | Allowed / clamp | Effect |
|---|---|---|---|---|
| `lang` | string | `auto` | `auto`, `en`, `fr`, any code of `plume_ui::lang::ALL` | UI language; saved only when chosen in FEx (`own_lang`) |
| `theme` | string | `system` | `system`, `dark`, `light` | saved only when chosen in FEx (`own_theme`); `system` follows Plume Suite, then Plume Web, then Windows (`plume_ui::look::dark`) |
| `accent` | `#rrggbb` | none | | saved only when set in FEx; else Plume Suite's accent, else orange `#ff9f0a` (dark) / `#d97a00` (light). No menu sets it |
| `show_hidden` | bool | Explorer `Hidden` == 1 | | hidden items listed |
| `show_system` | bool | Explorer `ShowSuperHidden` == 1 | | items both hidden and system listed (also needs `show_hidden`) |
| `hide_ext` | bool | Explorer `HideFileExt` == 1 | | extensions hidden in names and in the rename field |
| `nav_w` | number | 216 | 140..480 | side bar width |
| `nav_open` | bool | true | | side bar shown (no menu toggles it) |
| `cols` | [3 numbers] | [150, 170, 96] (`COLS`) | each 60..600 at load | widths of Date, Type, Size |
| `col_folder` | number | 0 | 0 = a third of the list; else 60..900 | Folder column of search results |
| `folder_sizes` | bool | false | | folder sizes from the index |
| `preview` | bool | false | | preview pane |
| `sort` | string | `modified` | `name`, `size`, `modified`, `created`, `type` | sort of new tabs; `sort_asc` read only when `sort` is valid |
| `sort_asc` | bool | false | | |
| `thumbs` | bool | false | | icon view (else Details) |
| `icon_size` | int | 1 | 0..3 (0 extra large, 1 large, 2 medium, 3 small) | |
| `search_everywhere` | bool | false | | search the whole PC instead of the open folder |
| `pinned` | [path] | [] | | pinned side bar folders |
| `quick_order` | [path] | [] | | order of the top side bar folders |
| `recent` | [path] | [] | first `RECENT_MAX` = 8 kept | recent folders, newest first; drive roots never added |
| `show_recent`, `recent_open` | bool | true, true | | Recent section shown, expanded |
| `categories` | [{`name`, `color`, `open`, `folders`}] | [] | name trimmed, empty → `?`; `color` 0..7 (0 none, else `CAT_COLORS[color-1]`), out of range → 0; `open` default true | side bar categories |
| `servers` | [`user@host[:port]`] | [] | each re-checked with `Server::parse`; never a password | visited SFTP servers |
| `win` | {`x`, `y`, `w`, `h`, `max`} | none | | window placement |
| `explorer_backup` | {`directory`, `drive`, `win_e`, `win_e_delegate`} strings or null | none | | registry values before FEx became the default explorer ([internals-windows-integration.md](internals-windows-integration.md)) |

Category colours (`CAT_COLORS`): `0xff9f0a` orange, `0xff453a` red, `0x30d158` green, `0x0a84ff` blue, `0xbf5af2` purple, `0xff375f` pink, `0x8e8e93` grey.

Not saved (session only): search options (`search_opts`), date and size filters, tabs and their history, undo stack, mini panels.

## Registry

Read: `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced` values `Hidden`, `ShowSuperHidden`, `HideFileExt` (DWORD), only as defaults.

Written (only when the user asks, or by `--make-default` / `--unregister`), all under `HKCU`:

- `Software\Classes\Directory\shell\PlumeFEx`, `Directory\Background\shell\PlumeFEx`, `Drive\shell\PlumeFEx` (+ `command`, `Icon`);
- default values of `Software\Classes\Directory\shell` and `Drive\shell`;
- `Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow\command` (default and `DelegateExecute`);
- `Software\Microsoft\Windows\CurrentVersion\Run` value `Plume FEx Win+E`.

Details: [internals-windows-integration.md](internals-windows-integration.md).

## Kernel objects

| Name | Kind | Purpose |
|---|---|---|
| `PlumeFEx-<16 hex>` | mutex and window mark | single window per data folder (`instance_name`) |
| `Local\PlumeFExWinE` | mutex | single Win+E watcher |
| `PlumeFExWinE` | window class (message-only) | finding and stopping the watcher |
| `\\.\pipe\plume-fex-ask-<pid>-<16 hex>` | named pipe, current user only, first instance | `ssh` questions ([internals-sftp.md](internals-sftp.md)) |
