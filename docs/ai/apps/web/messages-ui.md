# web: messages from the interface to Rust

Read this when you add, change or trace a message the interface (`src/ui/*.js`) sends to Rust, or need the parameters of one.

Channel: `send(c, o)` in `src/ui/app.js` posts `JSON.stringify({c, ...o})` with `window.ipc.postMessage`. `build_ui` accepts it only when `guard::is_ui_origin` says the sender is `http://plume.ui` (the interface document, served by `plume://ui/`); it becomes `Ev::Ui(wid, body)`. `App::on_event` first brings that window forward (`focus_win`), then `App::on_ui` dispatches on `c`. Unknown names fall through `on_ui` → `on_ui07` (`tabs07.rs`) → `on_ui07b` (`feats07.rs`) → `on_ui_site` for `si-*` (`site07.rs`) → `on_ui_look` (`look07.rs`) → `on_ui_tools` (`tools07.rs`) → ignored. `id` is a tab id (`u32`), `g` a group id, `sp` a space id, `cn` a container id.

## Window, layout, start

| `c` | Params | Effect |
|---|---|---|
| `ready` | | Interface loaded: `ui_ready`, relayout, push state, history, extensions, `ubol_tick`, replay `UPDS`, focus bar on a blank tab |
| `ov` | `v` bool, `f` bool | Overlay on/off (`set_overlay`); `f` gives focus back to the page |
| `ovr` | `full` bool, `rects` [[x,y,w,h]…] | Visible shape of the interface over the page (`apply_ui_region`) |
| `h` | `h` header px (30–300), `w` side px (0–600), `dh` DevTools px | Layout sizes, then `relayout` |
| `drag` | `tab` bool | `drag_window`; `tab: true` = the window's only tab is being dragged (`drag_tab`) |
| `max`, `min`, `quit` | | Maximize toggle, minimize, close window (`close_window`) |
| `resize` | `d` = `n` `nw` `ne` | `drag_resize_window` |
| `restart` | | `App::restart` (asks if downloads run) |
| `set` | `k`, `v` | Any cfg key except `onboarded`, `mod`, `cfgV`: `settings::mark`, `set_cfg` (save + push + `cfg_effect`) |
| `onboard` | `name` (≤ 40), `mode` | First-start end: `settings::apply_mode`, `onboarded = true`, `cfg_effect_all`, `ubol_tick` |
| `mode` | `mode` (`ultra`/`full`) | `settings::apply_mode` + `cfg_effect_all` |
| `reset` | `sec` (empty = all) | `settings::reset` + `cfg_effect_all` |

## Tabs and windows

| `c` | Params | Effect |
|---|---|---|
| `new`, `window`, `private` | | `Cmd::NewTab`, `Cmd::NewWindow`, `Cmd::Private` |
| `go` | `u`; `drop: true` | Navigate the active tab (`App::go`). With `drop` the address must pass `guard::may_open(.., Src::Drop)` |
| `search` | `q` | Search with the chosen engine (`search_for`) |
| `open` | `u`; `drop: true`; `how` | New tab via `open_from` (`Src::Typed`, or `Src::Drop`); `how`: `behind` = without leaving the page, `window` = in a new window, else in front (`howOf(e)` in app.js: Ctrl or middle button `behind`, Ctrl+Shift in front, Shift `window`) |
| `bar-in` | `v` bool | The address bar has the keyboard or not, sent only when it changes (`barIs` in app.js; `menus::BAR`: "Paste and go" in its menu) |
| `close`, `act` | `id` | Close / activate |
| `move` | `id`, `to` | Reorder; joins the group of both neighbours, else leaves; pins stay first |
| `pin`, `dup`, `reload-tab` | `id` | Pin toggle (ungroups), duplicate, reload |
| `close-others`, `close-right` | `id` | Drop tabs (pages kept hidden while downloading) |
| `tab-window` | `id`, `tear` | Move tab to a new window; `tear` joins another window's strip under the cursor if any |
| `tab-over` | `id`, `end` | Show the drop marker in the window under the cursor (`tabOver`) |
| `tab-unload` | `id` | Drop a background tab's page (task manager) unless it downloads |
| `back`, `fwd`, `reload`, `stop` | | Active tab |
| `zoom` | `d` = -1, 0, 1 | Next step of Chrome's (25–500 %), 0 = the zoom of all pages; kept for the site (`zoom.rs`) |
| `print` | | `WebView::print` |
| `grp-new` | `id` | New group (colours cycle `blue purple pink red orange yellow green teal`), then `renameGroup` |
| `grp-add` | `id`, `g` | Move to group (`g: 0` ungroups) |
| `grp-set` | `g`, `name` `color` `col` | Change group fields |
| `grp-ungroup`, `grp-close` | `g` | Ungroup all / close all its tabs |
| `star`, `bmbar`, `reopen`, `dev` | | Bookmark toggle, bar toggle, reopen closed, DevTools |
| `tip` | `rects` [[x,y,w,h]…] | Shape of a message shown over the page (`WinX.tip`, `apply_ui_region`), empty when it leaves. Does not touch `overlay` nor the focus |
| `bm-move` | `from`, `to`, `whole` | Reorder bookmarks (`marks::place`): inside its folder it stays in it, elsewhere it leaves it; `whole` moves the whole folder |
| `bm-add` | `u` as typed, `t`, `f`, `sp`, `at`, `d` folder | Add a bookmark (`marks::add`): https:// added to a site name, an address already there is only renamed, default place = end, default space = the current one when they are separate |
| `bm-set` | `u`, `t`, `nu`, `d` | Rename, change folder, or move to the address `nu` (`marks::edit`) |
| `bmdel` | `u` | Remove bookmark |
| `bm-fold` | `d`, `name` | Rename the folder `d`; empty name = its favorites leave it |
| `bm-del`, `bm-put` | `l` (addresses) / `l` (favorites), `at` | Remove a folder's favorites / put them back (Undo) |
| `bm-export`, `bm-import` | | Favorites file (`bookfile.rs`) |
| `open-all` | `l` | Open these addresses, the first in front, 25 at most |
| `bar` | `k`, `a` | Answer to the bar above the page (`App::bar_act`) |
| `hist-find` | `q` (lower case) | Search the whole history → `HFOUND` |
| `histdel`, `histrm` | `u` for `histrm` | Clear all history (the interface asks for a second click, `p.clearConfirm`) / remove one address |
| `clear` | | `App::clear_everything`: all engine data of the normal profile and of every container, history, closed tabs (UI asks twice) |
| `nosleep` | `id` | Toggle the tab's host in `sleepList` |

## Page functions

| `c` | Params | Effect |
|---|---|---|
| `reader`, `speak` | | `__plume.reader(o)`, `__plume.speak(rate)` in the active tab |
| `translate` | | Opens Google Translate for the page (`tl` = Plume language, `zh` → `zh-CN`) |
| `dark-site`, `ab-site` | | Toggle host in `dark` (or `light` with `darkAll`) / in `allow`; `ab-site` also drives uBOL (`ubol_follow`) then reloads |
| `site-search` | | Reads the page's search form (`SITE_SEARCH_JS`) → `siteSearchFound` |
| `info` | `a`, `i` | Info bar button: `save` `never` `unlock` `fill` (`i` = index in the bar's `ids`) `store` `ext-ok` `reload` `gen` `ext-enable`; anything else dismisses (drops pending password, `ext_drop`) |
| `media-probe` | `u` | yt-dlp `-J` (or `MEDIA({state:'need'})` when yt-dlp is missing) |
| `media-install` | `u` | Install yt-dlp + FFmpeg then probe |
| `media-get` | `u`, `kind`, `fmt`, `h`, `title` | `media::start` |
| `lite-set` | `k` = `js` `img` `font` (else autoplay), `on` | Per-site Lite bit, reload |
| `lite-rm` | `host` | Remove a site's Lite rule |

## Vault, import, extensions, downloads

| `c` | Params | Effect |
|---|---|---|
| `vault-create` | `pw` (≥ 8 chars) | New vault, or new master password when unlocked; refused (`exists`) over a locked one; deletes `hello.bin` |
| `vault-unlock` | `pw`, `save` (opened by Save on the bar) | Unlock → `vaultRes` |
| `vault-lock`, `vault-list` | | Lock (all windows) / push `P(list)` |
| `vault-reveal` | `i`, `o`, `u`, `s` | `R(i, password)`; not this login at `i`: `P(list)` again |
| `vault-copy` | `i`, `o`, `u`, `s` | Copy the password, cleared after 30 s; toast `copied` |
| `copy` | `t`, `ok`, `ko`, `secret` | Copy a text (`copyText` in app.js), then `toast(...ok)`, or `toast(...ko)` when Windows refused |
| `copy-qr` | `n`, `k`, `m`, `ok` | Copy a QR code as a picture: `m` = `n`×`n` modules `0`/`1`, `k` pixels each |
| `vault-del` | `i`, `o`, `u`, `s` | Delete this login (nothing if another one is at `i`) |
| `vault-add` | `o`, `u`, `p` | Add a login (scheme from `o`, default https) |
| `vault-reset` | | Delete `vault.bin` and `hello.bin` (UI asks twice) |
| `pw-csv` | | Open-file dialog, `import::parse_csv`, `pwImported(n)` |
| `hello-unlock` | `save` | Windows Hello unlock |
| `pw-gen`, `pw-audit`, `pw-hibp` | | `pwGen`, `pwAuditRes`, `pwBreach` |
| `imp-detect` | | `IMPL(list)` with real browser icons (`bicon`) |
| `imp-run` | `ids`, `h`, `b` | Import thread → `Ev::Imported` → `impDone` |
| `ext-list`, `ext-install` (`id` link or id), `ext-toggle` (`id`, `on`), `ext-remove` (`id`) | | Extensions (see [internals-extensions.md](internals-extensions.md)) |
| `ext-open` | `id`, `page`, `how` = `popup` (`x` anchor) / `side` / tab | Extension page |
| `popup-close` | (`lost` from Rust) | Close the extension popup |
| `side-close`, `side-tab` | | Close side panel / move it into a tab |
| `ubol-seen` | | The uBOL note will not show again |
| `ext-check` | | Ask the store for new versions (`extupd.rs`) |
| `dl-pause`, `dl-go` | `id` | Pause / resume a download |
| `dl-list`, `dl-clear` | | Push `D(list)` / clear finished entries this window shows |
| `dl-cancel`, `dl-open`, `dl-show` | `id` | Cancel (media job or WebView2 operation), open file, show in folder (Plume FEx when it opens folders, else Explorer `/select`) |
| `def-set`, `def-later`, `def-never` | | Default browser: register + open Settings; remember the date; `defAsk = false` |
| `update-check` | `auto` | `update_check` |
| `update-install`, `update-restart` | | Install Plume Web's update / restart when ready |

## 0.7 modules and later

| `c` | Params | Effect |
|---|---|---|
| `tasks` | `open` | Task manager open: poll every 2 s |
| `proc-end` | `pid` | Kill a `renderer`/`utility` process that is not the interface's |
| `stats-get`, `stats-reset` | | `STATS(stats)` / empty |
| `space` (`sp`), `space-new` (`name` ≤ 30, `color`, `icon`), `space-set` (`sp` + `name` `color` `icon` `cont`), `space-del` (`sp`, never 0), `tab-space` (`id`, `sp`) | | Workspaces |
| `archive-get`, `archive-open` (`i`), `archive-del` (`i`), `archive-clear` | | `ARCH(list)` |
| `split-with` (`id`), `split-close`, `split-toggle`, `split-ratio` (`r`), `split-swap` | | Split screen |
| `all-tabs`, `goto-tab` (`id`), `reopen-url` (`u`, `cn` its container) | | Tab search (`ALLTABS`) |
| `peek-close`, `peek-tab` | | Close peek / open it as a tab (same container, private in a private window) |
| `sess-list`, `sess-save` (`name`, `g`), `sess-open` (`sid`), `sess-rename` (`sid`, `name` ≤ 60), `sess-del` (`sid`), `sess-export`, `sess-import` | | Sessions (`SESS`); open restores into a new window |
| `note-get` (`id`/`u`), `note-set` (`u` the address it was opened for, else `id`, `text` ≤ 20,000 chars, empty deletes) | | `NOTE(o)` |
| `cont-add` (`name`, `color`, `open`, `id`), `cont-set` (`cn`, `name`, `color`), `cont-del` (`cn`), `cont-open` (`id`, `cn`), `cont-new` (`cn`), `cont-site` (`id`), `cont-site-del` (`h`) | | Containers |
| `priv-report` | | Ask the page for its report (answer `priv-page` accepted 30 s) |
| `si-open`, `si-close` (`bar`), `si-about`, `si-site` (`o`), `si-all`, `si-set` (`k`, `v`, `o`), `si-reset` (`o`), `si-clear` (`o`), `si-reload` | `id` | Site panel → `siData` |
| `zen-toggle`, `fullscreen`, `ntp-image` | | Zen, F11, background picture |
| `wx` (`u` = `c`/`f`), `todo-get`, `todo-add` (`t` ≤ 200, max 50), `todo-tog`/`todo-del` (`i`), `todo-clear` | | `wxRes`, `todoRes` |
| `cc-get` (`h`), `cc-set` (`h`, `css`, `js`, `on`; each ≤ 100,000 chars), `cc-del` (`h`), `cc-tog` (`h`), `cc-export`, `cc-import` | | Per-site CSS/JS (`ccRes`) |
| `mute` (`id`), `media-act` (`id`, `a` = `toggle` `next` `prev`) | | Media control |
| `focus-start`, `focus-stop`, `focus-skip` | | Focus mode |
| `dq-color`, `dq-ruler` | | Eyedropper, ruler in the active page |
| `export` | `fmt` (else `expFmt`) | `pdf`, `md`, or `png` (the whole page as a picture) |
| `rl-save`, `rl-list`, `rl-open` (`rid`), `rl-read` (`rid`, `read`), `rl-del` (`rid`) | | Read later (`rlRes`) |
| `dt` | `m` CDP method, `p` params, `r` reply number | DevTools bridge (allow list) |
| `dt-close`, `dt-edge` | | Close panel / open Edge DevTools for the tab |

Messages from extension pages and the peek view use the same `Ev::Ui` path but are built by Rust: `side-open`, `popup-close` (`lost`), `side-close`, `popup-measure`, `peek-close`.
