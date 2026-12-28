# web: data (files, folders, registry, formats, settings mechanics)

Read this when you need a file Plume Web writes or reads, its format and writer, the registry keys it uses, or how settings defaults, modes, migration and reset work.

All files are in `%LOCALAPPDATA%\Plume` (`setup::data_dir`; `main` uses `LOCALAPPDATA` too, falling back to `%TEMP%\Plume`). The folder is shared with the other Plume apps (their own subfolders); `setup::OWN_FILES` and `setup::OWN_DIRS` list what is the browser's. Writes marked "atomic" go through `store::write` (`<name>.tmp`, flushed to the disk, `rename`; never over a file that could not be read); a damaged JSON file is set aside as `<name>.broken.json`. See [internals-engine-recovery.md](internals-engine-recovery.md).

## Files

| File | Format | Writer (item) | Notes |
|---|---|---|---|
| `plume.json` | JSON `{bookmarks, history, session, windows, groups, active, space, cfg, pwhosts, spaces, lost}` | `App::save` (atomic, own thread) | Written on most changes, 4 s after tabs change, and each minute. `session` = first window with tabs (or the last normal window, closed while InPrivate ones stayed): `[{u, t, f, g group, pin, lv last visit ms, sp space, c container}]`; `windows` = other windows `{session, active, space}`; private tabs and blank tabs never written. `history` ≤ 3000 `{u, t, f, n ms, c count}`, newest first. `bookmarks` `{u, t, f, sp?, d?}` (`d` = folder name, one level; favorites of a folder follow each other). `lost` = tabs offered after a bad end. `cfg.zooms` = `{host: zoom}`. `cfg.contTop` = highest container number given. `pwhosts` = hosts that have a saved login (so the "unlock" bar can show while locked). UTF-8 BOM accepted on read |
| `plume.bak` | copy of `plume.json` | `store.rs`, every 12 h | Used when `plume.json` is damaged or gone |
| `plume.open` | a number | `recover.rs` | There while Plume Web runs; left = bad end |
| `stats.json` | `{days: {"YYYY-MM-DD": {b, f, fb}}}` | `App::save` when `stats_dirty` (`tabs07::write_atomic`) | Local day from `GetLocalTime` |
| `archive.json` | `[{u, t, f, c container, closed}]`, ≤ 2000 | `tabs07::save_json` (atomic) | Auto-closed tabs |
| `sessions.json` | `[{id, n name, t ms, auto, tabs [{u, t, f, g, pin, c container, note?}], groups}]` | `save_json` | Export file: `{"plume": "sessions", "v": 1, sessions}` |
| `notes.json` / `notes.bin` | `{"site:<host>"|"url:<url>": text}` | `App::save_notes` | Plain JSON while no vault exists; encrypted with the vault key (`Vault::seal`: nonce 12 + AES-GCM) once one exists; plain file migrated and deleted at first unlock |
| `todo.json` | `[{t, d}]` ≤ 50 | `look07` `todo_done` (atomic) | |
| `custom.json` | `{host: {css, js, on}}` | `cc_changed` (atomic) | Per-site CSS/JS |
| `reading.json`, `reading\<id>.html`, `reading\<id>\<n>.<ext>` | index `[{id, u, t, ex, site, saved, read, n, f}]` | `tools07::rl_write` | `id` = save time in ms; served as `https://reading.plume/` |
| `ntp-bg.<jpg|jpeg|png|webp|gif>` | image ≤ 25 MB | `App::ntp_pick` | Served as `plume://ui/ntp/image` |
| `ntp-daily.jpg`, `ntp-daily.json` | image ≥ 2000 bytes, `{date, credit, link}` | `look07::daily_image` | `plume://ui/ntp/daily` |
| `vault.bin` | `"PLV1"` + salt 16 + nonce 12 + AES-256-GCM(JSON array of items) | `Vault::save` (atomic) | See [internals-vault.md](internals-vault.md) |
| `vault.bak` | previous `vault.bin` | `Vault::save` | Used when `vault.bin` is damaged or gone; deleted by a reset |
| `hello.bin` | challenge 32 + nonce 12 + encrypted vault key | `hello::enable` (atomic) | |
| `extensions\meta.json` | `{webview2Id: {popup, options, side, icon, dir, store, on?, auto?, tries?}}` | `App::save_ext_meta` (atomic) | Only extensions listed here are shown; a missing or unreadable file is rebuilt from what WebView2 reports (`ext::adopt`) |
| `extensions\<storeId>\` (+ `<storeId>.part` download waiting for confirmation, `<storeId>.old` previous copy during a swap, `<storeId>.next` checked update for the next start) | unpacked CRX | `ext::unpack`, `ext::swap_in` | Leftovers undone at start by `ext::recover` |
| `clear-pending.json` | the clear-on-exit plan `{ck, ca, hi, st, keep, sites, hosts, conts}` | `App::clear_on_exit` (`save_json`) | Exists only when clearing did not finish; run again by `App::clear_pending` at the next start |
| `clear-sites.json` | `[[container, host], …]` | `App::save_visited` | Sites visited and not cleared yet; exists only with "clear on exit" and its storage choice on |
| `media-parts.json` | `[folder, …]` | `media.rs` `parts_edit` | Folders of unfinished video downloads, in Downloads |
| `extensions\ubol-lite\` (+ `.next`, `.old`, `.part`), `extensions\ubol.json` | `{done, auto, id, v, next?, note, why?}` | `ubol.rs` (`store` atomic) | |
| `EBWebView\` | WebView2 user data | WebView2 | Containers: `EBWebView\WV2Profile_plume-c<n>`. `EBWebView\Local State` is edited by `priv07::doh_prefs` (key `dns_over_https`, atomic via `.plume-tmp`) |
| `updates\` | downloaded `PlumeSetup.exe` | `update_install` | Deleted after install and by `setup::cleanup` |
| `tools\yt-dlp.exe`, `ffmpeg.exe`, `ffprobe.exe`, `ffmpeg.pinned`, `yt-dlp.updated` | | `media.rs` | Shared with Music, Convert, Cut |

Program folder: `%LOCALAPPDATA%\Programs\Plume\plume.exe` (`setup::install_dir`); `InterVariable.ttf` next to it is served as `plume://ui/inter.ttf`.

In memory only: open tabs' `info` bars, typed passwords pending save (`Tab.pend_pw`, kept across host changes for 60 s after typing, dropped and wiped by `Tab::forget_pw` once used, on a later host change, "Never", dismissing the bar, or at the next minute tick when the tab no longer shows the `save` bar), closed tabs (≤ 25), downloads list, weather cache (30 min).

The interface also uses `localStorage` of its own origin: `plume.vtn` (vertical tabs narrow), `plume.updLater` (update version dismissed).

## Registry (HKCU only)

| Key | Values | Writer |
|---|---|---|
| `Software\Microsoft\Windows\CurrentVersion\Uninstall\Plume` | `DisplayName` "Plume Web", `DisplayVersion`, `Publisher`, `DisplayIcon`, `InstallLocation`, `UninstallString` (`"…plume.exe" --uninstall`), `QuietUninstallString`, `URLInfoAbout`, `URLUpdateInfo`, `HelpLink`, `EstimatedSize`, `NoModify`=1, `NoRepair`=1 | `setup::register`, only when Plume Suite is not installed next to it (`in_suite`) |
| `Software\Classes\PlumeHTML` | default, `DefaultIcon`, `shell\open\command` = `"exe" --single-argument %1`, `Application\ApplicationName/Icon/Description` | `defbrowser::register` |
| `Software\Clients\StartMenuInternet\Plume` | `Capabilities` (name, description, icon, `StartMenu`, `FileAssociations` .htm .html .shtml .xht .xhtml, `URLAssociations` http https → `PlumeHTML`), `shell\open\command` | same |
| `Software\RegisteredApplications` | `Plume` = capabilities path | same |
| `Software\Classes\<ext>\OpenWithProgids` | `PlumeHTML` | same |
| Read: `…\Shell\Associations\UrlAssociations\https\UserChoiceLatest\ProgId`, `UserChoiceLatest`, `UserChoice` | `ProgId` | `defbrowser::is_default` |
| Read: `Software\Classes\Directory\shell` default verb and `PlumeFEx\command` | | `defbrowser::folder_app` |
| Read: `Explorer\User Shell Folders\Local AppData` | | `setup::real_local_appdata` |

Shortcuts: `Plume Web.lnk` in the Start menu (and desktop at first install or when the old `Plume.lnk` existed).

## Settings mechanics (`src/settings.rs`)

- `settings::items` parses `JSON` (`include_str!("settings.json")`), skipping `btn` rows. An item has `d` or `dm`; `rs` = restart.
- `Item::default_for(ultra)`: `dm[0]` in Ultra-light (`cfg.mode == "ultra"`), `dm[1]` in Full, else `d`.
- `migrate` at start: fills missing keys with the mode's default; for `cfgV < 2` (0.6 profiles) any value different from the default is added to `mod`; for `cfgV == 2` an unmodified `battWhen` is removed (so it becomes `battery`); then `cfgV = SCHEMA` (3). A first start (no `cfg` saved) sets `cfgV = SCHEMA` before migrating.
- `mark(k)`: a registry key changed by hand goes into `mod`. `apply_mode` re-applies `dm` defaults to keys not in `mod`. `reset(section)` restores defaults of the section (or all) and removes them from `mod`; keys outside the registry (`name`, `allow`…) are never touched.
- `App::needs_restart`: a `rs` key differs from `boot` (the cfg at start), ignoring `eco` when `--eco` forced it. The interface shows a restart button (`restart` in state).
- Values are not validated against `o`/`min`/`max` in Rust; each reader clamps or falls back (e.g. `ui_scale` 0.8–2.0, `peek_rect` 40–100 %).
