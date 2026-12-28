# web: internals of ad blocking, Lite mode and uBlock Origin Lite

Read this when you change Plume's own blocker, the shield, the per-site Lite rules, or the automatic install, update and shield sync of uBlock Origin Lite.

## Plume's blocker (`src/adblock.rs`)

- List: `assets/adlist.txt`, one domain per line (3569 lines, `#` comments allowed), packed deflated by `build.rs` (`adlist.z`), unpacked on first use, loaded into a `HashSet<&'static str>` (`SET`).
- `listed(host)`: false when `ON` is off; else the host or any parent with at least one dot left is in the set (suffix walk: `a.b.ads.com` → `b.ads.com` → `ads.com`; never a bare TLD).
- `allowed(page_host)`: the page's host is in `ALLOW` (`cfg.allow`, the shield's "off on this site" list). Hosts are `import::host_of` keys (lower case, without `www.`, with port).
- `count()` for the settings page.
- Request filter (`hook_tab`): `AddWebResourceRequestedFilterWithRequestSourceKinds("*", ALL, ALL)` (fallback `AddWebResourceRequestedFilter`). In the handler: documents are never blocked; images/fonts blocked with a 403 "Lite" response when the page's Lite bits say so; then the request host (without port) is checked with `listed`, the page's host (the view's `Source`) with `allowed`; a match answers 403 "Blocked" and sends `Ev::Blocked(tab, host)`.
- `count_blocked`: stats key `b`, `Tab.blocked`, `Tab.bl` per host (≤ 300 hosts), `blk(n)` to the interface. Reset on each new document.
- Windows to known ad domains are blocked the same way (`App::new_win`, `open-bg`).
- Cosmetic part: page.js hides `ADS` selectors when the page config says `ab` (on and host not allowed).

## Lite mode (`adblock::LITE`)

`LITE: RwLock<Option<(default_bits, HashMap<host, bits>)>>`, `None` when `lite` is off (no cost). Bits `LITE_JS` 1, `LITE_IMG` 2, `LITE_FONT` 4, `LITE_AUTO` 8. `lite(host)` = site bits or defaults. Effects: JS → `NavigationStarting` sets `IsScriptEnabled` per navigation (and `lite_set` sets it on the active view then reloads); images/fonts → 403 in the request filter; autoplay → `noAuto` list in the page config (`*` and `-host` exceptions when the default bit is set), page.js pauses `play` events without user activation. `sync_lite` rebuilds from `liteJs`… and `liteSites`.

## uBlock Origin Lite by default (`src/ubol.rs`)

Pin: `VERSION` `2026.1214.1444`, `SHA256` `44d797ceb216896ee5bc61534f04fea7c147ab64b6fc216883499e92000c8fda`, URL `https://github.com/uBlockOrigin/uBOL-home/releases/download/<VERSION>/uBOLite_<VERSION>.chromium.zip`. Folder `extensions\ubol-lite` (`FOLDER`; WebView2 derives an unpacked extension's id from its path, so it must not change). Store id `STORE_ID` `ddkjiahejlhfcafbddmgiahcphecmpfh`.

### Decision: `ubol::plan(state, ext_on_at_start, cfg, installed, pin_ver)`

| Condition | Plan |
|---|---|
| `ubol.json` `done` true | `Update` if Plume added it (`auto`), it is still installed, extensions are on and `v` and `next` differ from the pin; else `Skip("done")` |
| `cfg.ext == false` | `Skip("extensions-off")` (written, never retried) |
| extensions switched on but not restarted | `Wait` |
| not `onboarded` | `Wait` (first start: mode not chosen yet) |
| an ad blocker already installed (`is_blocker`: store ids of uBO, uBOL, AdGuard, Adblock Plus, AdBlock, Ghostery in `BLOCKER_IDS`, folder `ubol-lite`, or a name containing ublock/adblock/ad block/adguard/ghostery/ad blocker) | `Skip("has-blocker")` |
| otherwise | `Install` |

`ubol_tick` runs the plan when a window is ready, after onboarding and after a retry; one try at a time (`Run.busy`, `Run.waiting`). Skips are written to `ubol.json` (`{done: true, auto: false, why}`).

### Install / update steps

1. Worker thread waits 3 s (the first page comes first), then `fetch(pin, root, into)`: `plume_update::http_get`, `check` (SHA-256, case-insensitive), unzip into `<into>.part` (`ext::unzip`), manifest must be MV3 with `version == pin.ver`, then replace `<into>`. `into` = `ubol-lite` (install) or `ubol-lite.next` (update).
2. `ubol_fetched`: update → write `next` in `ubol.json`, done until next start. Install → re-run `plan` (things may have changed); then `ICoreWebView2Profile7::AddBrowserExtension(dir)`.
3. `ubol_added`: `meta.json` entry with `store = STORE_ID`, `auto = true`; sites already in `allow` are paused in uBOL; `ubol.json` = `{done, auto: true, id, v, note: true}`; one-time bar (`ubol.note`, `ubol-seen`).
4. Failures (network, hash, manifest, WebView2) → `ubol_retry`: `retry_after(fails)` = 60, 300, 900 s, then 3600 s; silent.
5. Next start, before WebView2 opens the profile: `apply_staged` swaps `ubol-lite.next` in (via `ubol-lite.old`, rolled back if the second rename fails) only if `meta.json` still maps `ubol.json`'s id to that folder; always removes `next` and the staged folder.

### On another PC

When the data of Plume Web is brought back in an empty profile (`ext::missing`, [internals-extensions.md](internals-extensions.md)), the copy in `extensions\ubol-lite` is added again; `ubol_renamed` writes its new id in `ubol.json` and tells it the paused sites. Its folder is not there: `ubol.json` is emptied and `ubol_tick` downloads it as for a new profile.

### Shield sync

Whatever changes the list `allow` (`ab-site`, `plume://sites`, Settings, a reset) goes through `App::cfg_effect`, which calls `ubol_follow(was, now)`: if uBOL (store id `STORE_ID`, enabled) is present, the hosts added and removed (`ubol::changes`) are passed on: `ubol_sites` creates a hidden 1×1 view of `chrome-extension://<id>/popup.html` with `sync_js(off, on)`: it sends uBOL's own messages (`getDefaultFilteringMode`, `setFilteringMode` level 0 for paused hosts, the default level for restored ones), then sets the title `plume-ubol-done`; the view is dropped and the tab reloaded on that title or after 5 s. Hosts pass `site_host` (port removed, only `[A-Za-z0-9.-[]:]`, so nothing can break out of the script). `ab-site` puts the tab to reload in `ubol_run.reload`; without uBOL it reloads at once.

Limits (from the README and the code): extensions live in the normal profile, so uBOL does not run in private windows; containers get it at their next opening; the shield's per-site pause reaches only the normal profile's copy; the shield counter counts Plume's blocker only.
