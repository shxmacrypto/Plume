# web: internals of the site panel (connection, permissions, cookies and data, about)

Read this when you change the panel opened by the icon left of the address (`siteBtn`), permission handling, certificate errors, per-site cookies and storage, or the "about this page" data.

Code: `src/site07.rs` (Rust, `on_ui_site` for every `si-*` message) and `src/ui/feat_site.js` (panel, `siData`, page `plume://sites`). Durable choices live in the WebView2 profile of the tab (normal, container or private); Plume keeps no copy. WebView2 asks the person itself the first time a site requests a permission.

## Origins

`site07::origin(url)`: `scheme://host[:port]` for http and https only, lower case, credentials removed, default port (443/80) removed; `None` for everything else (file, `plume://`, `chrome-extension://`, `about:`, `data:`, `https://reading.plume/…`, empty host, whitespace or control chars). `bare_host` drops the port (keeps `[v6]`). `cookie_for(domain, host)`: `.d` matches d and its subdomains, `d` only d.

## Which profile (`App::si_core`)

The tab's view; for an asleep tab, a live view of the same container (`profile_views`); a private tab without a view → none; an unknown tab id → the interface view (normal profile) unless the window is private.

## Hooks on every tab (`site07::hook_site`, from `hook_tab`)

- `add_PermissionRequested`: state left untouched (the engine asks); `si_asked` records `(origin, kind)` in `Tab.asked` (≤ 40) and refreshes the panel if the tab is active.
- `add_ServerCertificateErrorDetected` (`ICoreWebView2_14`): default action (engine's warning page); `si_cert` sets `Tab.bad_cert` (pushed as `bc`).
- `si_moved` on each address change: drops `asked` entries and `bad_cert` of other origins.

## Permissions

`KINDS` = `mic` `cam` `geo` `notif` `sensors` `clip` `multidl` `files` `autoplay` `fonts` `midi` `windows` (COREWEBVIEW2_PERMISSION_KIND 1–12; `kind_name`, `kind_id`).

| Message | Rust | Result |
|---|---|---|
| `si-open` | `si_perms`, `si_data`, `si_sec` | Panel data |
| `si-site` (`o`) | perms, data, `si_all` for another origin | |
| `si-all` | `GetNonDefaultPermissionSettings` → `[origin, kind, allow/deny]` | Page `plume://sites` |
| `si-set` (`k`, `v` = `allow`/`deny`/else default, `o`) | `SetPermissionState` | Toast `si-err` on failure, then perms and all |
| `si-reset` (`o`) | Every non-default kind of the origin back to default | |
| `si-close` (`bar`) | Stops security tracking; with `bar` and a live page and no other bar, sets info bar `site` ("reload to apply") | |
| `si-reload` | Reload the tab | |

## Cookies and data

- `si_data`: cookie names and domains (never values, ≤ 120) of all profile cookies sent to the host (`GetCookies("")` then `cookie_for`), and bytes used: CDP `Storage.getUsageAndQuota` plus local storage counted from `DOMStorage.getDOMStorageItems` (2 bytes per UTF-16 unit).
- `si-clear`: `sessionStorage.clear()` in the page when it shows that origin, deletes those cookies, CDP `Storage.clearDataForOrigin` with `STORES` (`local_storage,indexeddb,websql,service_workers,cache_storage,file_systems,shader_cache,interest_groups,shared_storage,storage_buckets`), toast `si-cleared` `{n}`.

## Connection

`si_sec` subscribes to CDP `Security.visibleSecurityStateChanged` (one subscription at a time, thread-local `SEC`) and enables `Security`; each event sends `{sec: state, issues, subject, issuer, from, to, protocol, cipher, kx, error, weak, obsolete}` with the origin shown at that moment. Closing the panel calls `sec_stop` (`Security.disable`).

## About this page

`si_about`: visits of this page and of the whole origin from Plume's history (counts `c`), or `{priv: true}` for private tabs; plus `document.contentType`, `characterSet`, `lang` (≤ 40) and `lastModified` (only when older than a minute) read by `ExecuteScript`. Nothing leaves the PC.

## Answers

All asynchronous results go through `si_later(tab)` → `Ev::Do` → `focus_tab` or the original window → `siData(v)`.

## Gesture check

`site07::user_active(core, done)` (used by `App::with_gesture`): CDP `Page.getFrameTree`, `Page.createIsolatedWorld` (`plume-gesture`), `Runtime.evaluate("navigator.userActivation.isActive")` in that world. Missing answer → false.
