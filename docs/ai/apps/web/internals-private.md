# web: internals of private windows, clearing data, the privacy report and secure DNS

Read this when you change InPrivate windows, what they must not leave in the normal profile, "clear on exit", the privacy report under the shield, or DNS over HTTPS.

## Private (InPrivate) windows

- Opened by Ctrl+Shift+N (`Cmd::Private` → `WinReq { private: true }`). `Win.private_win` / `App::private_win`.
- Every tab of such a window is private (`new_tab` forces it), except extension pages (`chrome-extension://`), which open in the normal profile. A private tab view is `with_incognito(true)` and never gets a container.
- What stays out of the normal profile (each has a guard in code and a check in `tests/security/private_e2e.py`):
  - history: `record_history` skips private tabs; `Ev::Title` and `Ev::Fav` do not update history/bookmark entries of the same address from a private tab;
  - session and closed tabs: `save` and `close_tab` skip private tabs; "Reopen closed tab" in a private window opens a private tab;
  - the peek uses the incognito profile in a private window; "open as tab" from it is private;
  - favicons of private tabs are never sent to the interface (`f: ""`), since the interface view loads images in the normal profile;
  - downloads started from a private view (tab, popup window, peek; told by `hook_tab`) or from a private window's video panel get `priv: true`: listed only in private windows (`guard::dl_shown`), "Clear" in a normal window keeps them (`guard::dl_kept_on_clear`), and when the last private window closes the finished ones leave the list (`dl_forget_private`, `guard::dl_kept_without_private`); the file stays on disk; the Save-as folder of a private download is not remembered;
  - passwords: no `pw-get`/`pw-save` from private pages or their frames; no generated-password offer; no custom JS;
  - links from other apps (`remote_open`) never open in a private window.
- The start page of a private tab shows `home.priv` and hides the "frequent sites" list.
- Extensions do not run in private windows (they live in the normal profile).

## Clear on exit (`clearExit`, `priv07.rs`)

- `note_visit(cont, url)` records `(container, host)` of http(s) pages (tabs, popup windows, peeks; never private) while `clearExit` and `clrStorage` are on. The host is the exact one, `www.` and port included, as the engine keeps storage by origin. The list is also in `clear-sites.json` (`save_visited`, at each new host, without the kept sites), so a bad end does not lose it: `load_visited` at the start, then `clear_after_fall` clears those sites and the ones of the saved session. No file when nothing is to be cleared.
- `clear_on_exit` (from `on_quit`): hides the window and builds a plan `{ck, ca, hi, st, keep, sites, hosts, conts}` (`hosts: true`: exact hosts; without it, a plan of 2.3 or older, each site is cleared with and without `www.`: `plan_sites`); `conts` = every container of `contList` whose profile folder exists (`priv07::clear_conts`), open or not. `run_clear` then works on each profile: the interface view for the normal profile, a live tab of the container, or else a hidden 1×1 `about:blank` view built with `with_profile_name("plume-c<n>")` and dropped afterwards. In each: `drop_cookies` (all cookies except those whose domain is a kept site, `priv07::kept`: the site or a subdomain, port ignored), `drop_storage` per visited/open site (`Storage.clearDataForOrigin` for `https://` and `http://`, types `local_storage,indexeddb,websql,service_workers,cache_storage,file_systems,shader_cache`), `ClearBrowsingData` for disk cache (`clrCache`) and WebView2 history (`clrHist` with an empty keep list). Plume's own history is filtered to kept sites and closed tabs cleared when `clrHist`. `pump_until` dispatches window messages until all callbacks answered or 2.5 s. If a call could not start or did not answer in time, the plan is saved in `clear-pending.json`; `App::clear_pending` runs it again at the next start (right after `apply_profile`, before any tab page is built), for containers still listed, and deletes the file once it completes.
- `clearWhen = lasttab`: `clear_if_last` clears cookies (for `https://host/` and `http://host/`) and storage of a site, with and without `www.` (`both_hosts`), when its last tab (same container) closes.
- Settings › Privacy "Clear browsing data" (`clear`): `clear_all_browsing_data` of the interface's profile (normal profile), history and closed tabs.

## Privacy report (`privReport`)

Shield click with `privReport` on → `priv-report` → `App::priv_report` asks the active http(s) tab (`asks.ask(tab, "priv")`) → page `report()` lists third-party hosts from `performance.getEntriesByType('resource')` (≤ 300; "site" = last 2 labels, 3 for `co|com|org|net|gov|ac|edu|gouv` second-level) and granted permissions among geolocation, notifications, camera, microphone → `priv-page` (accepted once within 30 s) → `priv_page` adds `blocked`, `bl` sorted by count, https flag, cookie count of the page URL → `privRep(rep)`.

## Tracking prevention

`tracking` → `ICoreWebView2Profile3::SetPreferredTrackingPreventionLevel` on the interface's (normal) profile: `off` NONE, `basic` BASIC, `strict` STRICT, else BALANCED. Applied at start and when `tracking` or `theme` changes (`apply_profile`).

## Secure DNS (`doh`)

WebView2 ignores DoH command-line flags, so `priv07::doh_prefs` writes `dns_over_https: {mode, templates}` into `EBWebView\Local State` before the engine starts (only if it changed; removed when off; untouched if the file is not a JSON object). `doh_config`: `cloudflare` `https://cloudflare-dns.com/dns-query`, `quad9` `https://dns.quad9.net/dns-query`, `nextdns` `https://dns.nextdns.io`, `google` `https://dns.google/dns-query`, `custom` = `dohUrl` (https, > 12 chars, no whitespace, else DoH off). `dohMode` `auto` → `automatic` (the engine upgrades the network's DNS and ignores the provider), else `secure`. All four keys are `rs`.
