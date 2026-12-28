# web: settings registry, part 1 (general, look, a11y, privacy, passwords, about)

Read this when you need the key, type, default, allowed values, effect or code location of a setting in the sections General, Appearance, Accessibility, Privacy, Passwords or About.

The registry is `src/settings.json` (array `items`). Part 2 (performance, tabs, navigation, tools) is [settings-features.md](settings-features.md). How the registry works (defaults by mode, migration, reset, `mod` list) is in [data.md](data.md).

Legend of the registry fields: `k` key, `s` section, `t` type (`sw` switch, `seg` segmented, `sel` select, `num`, `list`, `key` shortcut, `text`, `color`, `btn` action button, `special` custom editor), `d` default, `dm` = [Ultra-light default, Full default], `p` parent switch (the row is shown and acts only when the parent is on), `o` options, `min`/`max`/`step`, `u` unit, `ui:0` drawn by the older hand-written code of `src/ui/settings.js` (not by the generic registry renderer), `net` makes network calls, `rs` needs a restart, `free` shown without a parent switch, `red` destructive button. Values live in `plume.json` › `cfg`.

"Where" names the place that reads the value; "UI" means only `src/ui/*.js` reads it (through `C()` = `S.cfg` pushed by `U()`).

## General (`s: general`)

| Key | Type | Default | Values | Effect | Where |
|---|---|---|---|---|---|
| `lang` | sel | `auto` | `auto` or a language code | Language of the interface and of Rust texts. `auto` = the language chosen for Plume Suite, else Windows' | `cfg_effect` → `i18n::set`; UI `applyCfg` (`uiLang`) |
| `search` | sel | `google` | `google` `bing` `ddg` `brave` `ecosia` `qwant` `startpage` `mojeek` `plume` `custom` | Search engine. Unknown value or invalid custom → Google | `search::template` |
| `searchName` | text | `""` | any | Display name of the custom engine | `ui/feat_search.js` |
| `searchUrl` | text | `""` | http(s) with exactly one `%s` after the host | Custom engine template; checked by `search::check_custom` (Rust, at every search) and `searchCheck` (`ui/search_pure.js`) | `search::template` |
| `restore` | sw | `true` | | Reopen last session's tabs (asleep, except the active one) and other windows at start | `main` |
| `dlAsk` | sw | `true` | | "Save as" dialog for every download | static `DL_ASK`, `App::dl_ask` |
| `defAsk` | sw | `true` | | Weekly "make Plume the default browser" bar (installed copy only) | UI `defBar`; `def-never` sets false |

## Appearance (`s: look`)

| Key | Type | Default | Values | Effect | Where |
|---|---|---|---|---|---|
| `accent` | color | `#0a84ff` | `#rrggbb` | Accent colour. At the default, Plume Suite's accent (from `hub_look`) is used instead | UI `applyCfg`; `App::search_template` (Plume engine colours) |
| `tabs` | seg | `h` | `h`, `v` | Horizontal tabs or vertical tab column (240 px, 56 px collapsed) | UI `renderTabs`/`renderSide`, `sendH` → `side_w` |
| `bmbar` | sw | `false` | | Favorites bar under the address bar. Ctrl+Shift+B flips it (`Cmd::BmBar`, not saved until the next save, not marked as modified) | UI `render` |
| `theme` | seg | `system` | `system` `light` `dark` | Interface theme; `system` follows Plume Suite's choice, then Windows. Also WebView2 preferred colour scheme and DWM dark title | `theme_of`, `App::apply_profile` |
| `adaptive` | sw | dm `[false,true]` | | Toolbar tinted with the site colour (`theme-color`) | page.js `tint` feature, `App::set_tint`, `U().tint` |
| `glass` | num | `60` | 0–100 step 10 % (`free`) | Opacity/blur of glass surfaces (`--glass-a`, `--glass-b`) | `ui/feat_look.js` |
| `ntpBg` | sel | `gradient` | `gradient` `animated` `color` `image` `daily` | New tab page background. `daily` downloads Bing's picture of the day | `App::daily_check`, `ui/feat_look.js` |
| `ntpColor` | color | `#1c1c1e` | | Colour for `ntpBg = color` | UI |
| `ntpImage` | btn | | action `ntp-image` | Pick a picture (copied to `ntp-bg.<ext>`, max 25 MB) and set `ntpBg = image` | `App::ntp_pick` |
| `ntpBlur` | num | `0` | 0–30 step 2 px | Blur of the background picture | UI |
| `ntpDim` | num | `30` | 0–80 step 10 % | Darkening of the background picture | UI |
| `widgets` | special | dm `[[],["clock","freq"]]` | subset of `clock` `weather` `todo` `freq` | New tab page cards | `ui/feat_look.js` (`WIDGETS`); `App::wx_get` checks `weather` |
| `freqHide` | special | `[]` | host names | Sites never shown under "Frequently visited"; the row shows only when there are some | `ui/feat_home.js` |
| `wCity` | text | `""` | city name (`net`) | City of the weather card (Open-Meteo) | `App::wx_get` |
| `wClock24` | seg | `auto` | `auto` `12` `24` | Clock format | UI |
| `customCss` | sw | `false` | | Per-site CSS (and JS) from `custom.json` | `App::cc_page_cfg`, `App::cc_run` |
| `ccMode` | seg | `css` | `css`, `cssjs` | `cssjs` also runs the per-site JS | same |
| `ccSites` | special | `{}` | | Editor of the per-site list (the data is in `custom.json`, not here) | UI |
| `density` | seg | `normal` | `normal`, `compact` | Compact interface | UI |
| `zen` | seg | `off` | `off` `manual` `fullscreen` | Zen mode (bar hidden, 4 px strip `ZEN_STRIP`); `fullscreen` = on with F11 | `App::toggle_zen`, `App::toggle_fullscreen` |
| `zenDelay` | num | `300` | 0–1000 step 100 ms | Hover delay before the bar comes back | UI |
| `zenKey` | key | `Ctrl+Shift+Z` | combo | Zen shortcut (active when `zen` is not `off`) | `App::sync_keys` |

## Accessibility (`s: a11y`)

| Key | Type | Default | Effect | Where |
|---|---|---|---|---|
| `uiScale` | num | `1` | Interface zoom, clamped 0.8–2.0. At 1.0 Plume Suite's scale is used | `App::ui_scale` |
| `pageZoom` | sel | `1` | Default zoom of every page view | `App::build_view`, `cfg_effect` |
| `zoomSite` | sw | `true` | The zoom chosen on a site comes back there (`cfg.zooms`, `{host: zoom}`); off = the ones kept are forgotten | `src/zoom.rs` |
| `contrast` | sw | `false` | High contrast (body class `hc`, also disables glass) | UI `applyCfg` |
| `bigTargets` | sw | `false` | Bigger targets (class `big`) | UI |
| `focusRings` | sw | `true` | Visible focus rings (class `fr`) | UI |
| `ttsRate` | num | `1` | Speech rate of "Read aloud" and the reader's Listen | `App::reader`, `speak` message |
| `motion` | sw | dm `[true,false]` | Reduce motion (class `rm`) | UI |

## Privacy (`s: privacy`)

| Key | Type | Default | Values | Effect | Where |
|---|---|---|---|---|---|
| `darkAll` | sw | `false` | | Forced dark on every site; then `light` lists exceptions (otherwise `dark` lists sites) | `App::dark_on`, `guard::page_cfg_for`, page.js |
| `ab` | sw | dm `[true,true]` | | Plume's ad blocker (domain list + cosmetic CSS) | `adblock::ON`, page.js |
| `tracking` | seg | dm `["strict","balanced"]` | `off` `basic` `balanced` `strict` | WebView2 tracking prevention level of the profile | `App::apply_profile` |
| `containers` | sw | dm `[false,true]` | | Containers (separate cookie/storage profiles) | `priv07.rs` |
| `contList` | special | `[]` | `[{id,name,color}]`, max 12, name ≤ 24 chars | Container list; a reset leaves it (`settings::KEPT`): a container goes only when the person deletes it | `App::conts`, `cont-*` messages |
| `contSites` | special | `{}` | `{host: containerId}` (`ui:0`) | "Always open this site in container"; a reset leaves it | `App::cont_site` |
| `clearExit` | sw | `false` | | Clear data when Plume closes | `App::clear_on_exit` |
| `clearWhen` | seg | `exit` | `exit`, `lasttab` | `lasttab`: also forget a site when its last tab closes | `App::clear_if_last` |
| `clrCookies` | sw | `true` | | Clear cookies | same |
| `clrCache` | sw | `false` | | Clear disk cache | same |
| `clrHist` | sw | `false` | | Clear history (Plume's list, closed tabs, WebView2's own when `clearKeep` is empty) | same |
| `clrStorage` | sw | `true` | | Clear site storage of visited/open sites | same |
| `clearKeep` | list | `[]` | hosts | Sites kept (and their subdomains) | `priv07::kept` |
| `privReport` | sw | dm `[true,true]` | | Shield opens the privacy report | UI shield click, `App::priv_report` |
| `prCount` | sw | `true` | | Blocked counter on the shield (false hides it) | UI `renderShield` |
| `prDetail` | seg | `simple` | `simple`, `detailed` | Report detail | `ui/feat_priv.js` |
| `pwgen` | sw | `true` | | Password generator | `App::pw_generate`, `App::pw_offer` |
| `pwLen` | num | `20` | 8–64 | Length (passphrase: words = len/4, 4–10) | `pwgen::generate` |
| `pwSym` | sw | `true` | | Symbols | same |
| `pwDigits` | sw | `true` | | Digits | same |
| `pwPhrase` | sw | `false` | | Passphrase of words joined by `-` | same |
| `pwOffer` | sw | `true` | | Offer a strong password on sign-up forms (bar `gen`) | page.js `pwo` |
| `pwAudit` | sw | `true` | | Show the vault audit (weak, reused) | UI |
| `hibp` | sw | `false` | (`net`) | Have I Been Pwned checks | `App::pw_hibp_all`, `App::pw_hibp_one` |
| `hibpAuto` | sw | `false` | | Check each newly saved password | `App::pw_hibp_one` |
| `hibpAudit` | sw | `true` | | Breach column in the audit | UI |
| `hello` | sw | `false` | | Windows Hello unlock of the vault (writes `hello.bin`) | `App::hello_toggle` |
| `helloEach` | seg | `session` | `session`, `each` | `each`: Hello confirmation before every fill | `App::hello_gate` |
| `doh` | sw | `false` | (`net`, `rs`) | Secure DNS, written to WebView2 `Local State` before the engine starts | `priv07::doh_prefs` |
| `dohProv` | sel | `cloudflare` | `cloudflare` `quad9` `nextdns` `google` `custom` (`rs`) | Provider | `priv07::doh_config` |
| `dohUrl` | text | `""` | https only, > 12 chars, no space (`rs`) | Custom DoH template | same |
| `dohMode` | seg | `strict` | `strict` → `secure`, `auto` → `automatic` (`rs`) | Engine DoH mode | same |

## Passwords and About

| Key | Section | Type | Default | Effect | Where |
|---|---|---|---|---|---|
| `autolock` | `pw` | sel | `15` | Minutes without vault use before it locks; 0 = never. Checked by the one-minute `Ev::Tick` | `App::discard_idle` |
| `updates` | `about` | sw | `true` | Automatic update check at start (UI `checkUpdate(false)`, once per run) | `ui/app.js` |

## Keys in `cfg` that are not in the registry

Never reset, never marked, defaults from `defaults()` in `src/main.rs` or absent: `onboarded` (bool), `name` (≤ 40 chars), `mode` (`ultra`/`full`, default `full`), `allow` (hosts where the shield is off), `dark`, `light` (forced dark / light exceptions), `never` (hosts never offered for password saving), `readerSize` (20, 12–40 accepted from a page), `readerTheme` (`auto` `light` `sepia` `dark`), `mod` (keys changed by hand), `cfgV` (schema, `settings::SCHEMA` = 3), `dlLastDir` (last Save-as folder, not kept for private tabs), `defLast` (ms of the last default-browser answer), `pinExt` (extension ids pinned to the toolbar, set by the UI through `set`), `zooms`, `extUpdAt` (ms of the last daily question to the store).
