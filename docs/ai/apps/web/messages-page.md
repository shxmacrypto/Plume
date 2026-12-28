# web: page.js and the messages between web pages and Rust

Read this when you change `src/page.js`, add a message a page may send, or a `window.__plume` function Rust calls in a page.

## How page.js gets into pages

`App::build_view` adds two document-created scripts to every tab view before its first navigation: `page_js()` (`src/page.js`, packed by `build.rs`, unpacked once, through wry) and `App::cfg_script` (`guard::page_cfg_code`: sets `window.__plumeCfg` for the document it runs in, then calls `window.__plume.apply()`; added by `add_doc_script`, which waits for WebView2's id). wry calls them "main frame only", but on Windows wry adds them to every frame too (see [traps.md](traps.md)). page.js does nothing in `chrome-extension:` documents and runs once per document (`window.__plume` guard). It posts with `window.ipc.postMessage(JSON.stringify(o))`.

Configuration: the script is `src/page_cfg.js`, whose marks `guard::page_cfg_code` fills. It works out what concerns the document's own host (the same rule as `guard::page_cfg_for`, form `v: 2`) and only that goes in `__plumeCfg`; page.js `takeCfg` reads it and deletes the variable. Rules of that file: strict mode, the lists written as code (`case` labels) and never as a value, the language alone (no method, no function of the page's objects). `tests/ui_e2e.py` part G checks it. Later changes: `App::push_page_cfg` adds the new configuration script, then removes the previous one by its id (`Tab.cfg_js`, `RemoveScriptToExecuteOnDocumentCreated`): one per view, and no document is ever created without one; then, for open pages, evaluates `App::page_cfg_js(url)` = `__plume.apply(<own host's v:2 config>)`. Fields: `ab`, `dark`, `auto` (no autoplay), `css` (custom CSS of this host, else of its nearest parent domain), `ccjs`, `peekSite`, `tint`, `pf` (`off`/`connect`/`full`), `pfd`, `pwo`, `form`, `call`, `peek` (trigger or ""), `gest` (`{trail, sens}` or null), `navSide`.

## Messages a page sends (`Ev::Page` → `App::on_page`)

The sender's address `uri` comes from WebView2, never from the body. Messages that act beyond the page go through `App::with_gesture`: Rust checks `navigator.userActivation.isActive` in an isolated world it creates by CDP (`site07::user_active`, worlds named `plume-gesture`), rate-limited to 30 per 10 s per tab, and drops the answer if the tab changed document (`nav`). Answers Plume asked for are accepted once through `guard::Asks`.

| `c` | Body | Gate | Effect |
|---|---|---|---|
| `pw-get` | `g: 1` after a real click/key | gesture (`trusted` = active); web page, not private | `App::pw_request` (fill alone only if trusted and exactly one exact login) |
| `pw-save` | `u`, `p` (≤ 512 each) | web, not private, host not in `never` | `App::pw_offer_save` → bar `save` |
| `pw-new` | | | Bar `gen` with a generated password (`pwgen`, `pwOffer`, not private) |
| `reader-pref` | `size`, `theme` | `guard::reader_pref` (12–40; `light` `sepia` `dark` `auto`) | `readerSize`, `readerTheme` |
| `speak` | `on` | | `Tab.speaking` |
| `form` | `on` | gesture when `on: true` | `Tab.dirty` (protects from sleep) |
| `call` | `on` | gesture when `on: true` | `Tab.call` |
| `peek` | `u` http(s) | gesture | `open_peek` when `peek` is on |
| `scroll` | `f` 0–1 | | Mirror scroll to the other split tab |
| `tint` | `v` colour | `look07::css_color` (≤ 40 chars, safe chars) | `Tab.tint` |
| `cc-js` | | `customCss`, `ccMode = cssjs`, not private | Plume runs the host's custom JS (`cc_run`) |
| `priv-page` | `third` (≤ 300 hosts), `perms` (≤ 10) | asked `priv`, 30 s | `privRep` |
| `gesture` | `g` (≤ 4 of L R U D) | gesture, `gestures` on | Action from `gestMap` |
| `pip` | `on: false` | | Tab leaves PiP; sleeps if hidden and silent |
| `focus-more`, `focus-close` | | gesture, tab shows the focus block page | Snooze 5 min / close tab |
| `open-bg` | `u` | gesture; `guard::may_open(.., Src::Page)`; ad domains counted as blocked; `guard::Rate` 4 per 3 s | Background tab, same container (or the site's), same privacy |
| `md-out` | `t`, `md` | asked `md`, 60 s | Write Markdown export |
| `dq-picked` | `v` (≤ 40), `copied` | asked `dq`, 600 s | `dqColor` |
| `rl-data` | `t`, `html` (≤ 4 MiB), `imgs`, `ex`, `n`, `lang` | asked `rl`, 60 s | `rl_save` (address taken from the tab, not the body) |

## Messages from frames (`Ev::FramePage` → `App::on_frame`)

`frames::hook` follows every frame of every tab (`FrameCreated`, nested frames with `ICoreWebView2Frame7`), counts its navigations, and forwards bodies ≤ 4096 bytes with the frame's own document address. `frames::accepted` lets only `pw-get` and `pw-save` through; only for http(s) frames, never in private tabs, rate 30 per 10 s per tab. Filling in a frame needs the person to pick the login in the bar; it runs only in that frame (`FrameAt::run`) and only while it shows the same document (`FrameAt::alive_in`).

## Functions Rust calls in a page (`window.__plume`, frozen object)

| Function | Called by | Does |
|---|---|---|
| `apply(o)` | `push_page_cfg` | Take config, reapply styles and features |
| `sync(on)`, `scrollTo(f)` | split screen | Synchronised scroll |
| `reader(o)` | `App::reader` | Reader overlay in a closed shadow root; posts `reader-pref` |
| `speak(rate)` | `speak` | Windows voices, chunks of ≤ 220 chars |
| `fill(u, p, origin)` | `App::fill_now` | Fills only if `location.origin === origin` |
| `fillNew(p)` | info `gen` | Fills every visible empty password field of the form |
| `pipAuto(sound)` | `auto_pip` via CDP `Runtime.evaluate` with `userGesture` | Largest playing video to PiP; returns `on`/`no` |
| `mediaCtl(a)` | `media-act` | Play/pause or click a next/previous button |
| `ruler(tx)`, `pickColor(b64, fmt, tx)` | tools | Overlays in closed shadow roots |
| `mdExport(img)`, `rlExtract()`, `report()` | tools, privacy report | Post `md-out`, `rl-data`, `priv-page` |

## Features page.js switches on from the config

`feat(k, want, add)` installs listeners only while wanted: `tint`, `pwo`, `pf` (preconnect; `full` adds speculation rules), `form`, `call` (wraps `getUserMedia`), `auto` (pauses `play` without user activation), `gest`, `navOff` (blocks mouse buttons 3/4), `peek`. Always on: cosmetic ad CSS (`ADS` selectors) when `ab`, forced dark filter when `dark` and the site is not already dark (`nativeDark`), password capture (submit, Enter, button click), Ctrl+click / middle click → `open-bg` (top document only), custom CSS as a constructed stylesheet (`adoptedStyleSheets`, not blocked by the site's CSP).

## Other senders

- Extension pages (`App::ext_view`): only `side-open` (`chrome.sidePanel.open` shim `SIDE_PANEL_JS`) is turned into `Ev::Ui`; `window.close()` → `popup-close`/`side-close`.
- Peek view (`App::open_peek`): its own Escape script sends `peek-close`; the view has no page.js; it has `hook_tab` (blocker, focus mode, downloads) under its own id.
- Focus block page (`tools07::block_page`, loaded with `NavigateToString`): posts `focus-more` (`u`) or `focus-close`.
- uBOL sync view (`ubol::sync_js`): signals the end through its document title `plume-ubol-done`.
