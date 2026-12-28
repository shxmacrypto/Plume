# web: internals of popups, frames and the security guards

Read this when you change `window.open` / `target=_blank` handling, popup windows, the anti-hijack guard, frame messages, or any rule in `src/guard.rs` that keeps web pages away from the browser's own powers.

## New windows from a page (`with_new_window_req_handler` in `App::build_view`)

1. `popups::note(tab, url, private, user_initiated)` (before the page's script continues).
2. Not user-initiated → denied, counted as blocked (`Ev::Blocked`), like Chrome's popup blocker (Edge's is off in WebView2; `user_initiated` comes from Plume's wry patch).
3. User-initiated: the wry thread sends `Ev::NewWin {opener, url, private, popup, tx}` and waits up to 10 s for a `ICoreWebView2` (`SendCore`) to return as `NewWindowResponse::Create` (real `window.opener`, `postMessage`, `window.close`).
4. `App::new_win`: a window to a listed ad domain (`adblock::listed`, unless the opener's site is allowed) is blocked. With a size or position (`is_popup`) → `popup_window`. Else a new foreground tab with `adopt_blank` (WebView2 requires a never-navigated view in the opener's profile, so same container), `committed = false` (the bar shows `about:blank` until a document shows). If the page stopped waiting, the empty tab loads the URL itself.

## Popup windows (`App::popup_window`)

Real `tao` window "Plume", size from the page (default 500×600, clamped 200–1600 × 200–1200) plus `POPUP_STRIP` (30 logical px) for a read-only Win32 `EDIT` line (`popup_strip`) that shows `popup_label`: the origin for https, "Not secure — origin" for http, else the raw address (≤ 200 chars), never the page title. Position: the page's, else centred on Plume's window; always kept on the nearest work area (`guard::clamp_rect`, two passes for DPI changes). Same profile as the opener. `hook_tab` is installed with a fresh id (blocker, downloads, focus mode, Lite apply). Inside it, clicked links open Plume tabs (`Src::Page`); script windows are denied. `window.close()` → `Ev::PopClose`.

## Anti-hijack ("tab-under") guard (`src/popups.rs`)

For `GUARD` = 2 s after a tab asked for a window, its own `NavigationStarting` of a new document that is not a redirect is checked by `popups::steer(popup, from, to, user)`: same site (`popups::site`) or non-web → go; destination equal to the popup's URL → cancelled (fallback "load the ad in the tab"); a user click → go; window was blocked → go; else (window opened, script redirect without a click) → cancelled and counted. Typing an address (`App::go`) calls `popups::forget`.

## Frames (`src/frames.rs`)

See [messages-page.md](messages-page.md). Every frame is followed (`FRAMES` thread-local map key → `{tab, ICoreWebView2Frame2, nav}`; dead frames pruned on each new frame). Only `pw-get`/`pw-save` are accepted, for the frame's own origin given by WebView2.

## Guards (`src/guard.rs`, pure functions with unit tests)

| Function | Rule |
|---|---|
| `is_ui_origin(uri)` | Only `http://plume.ui` (exactly, then `/`, `?`, `#` or end) is the interface; used for IPC and for the interface view's navigation handler (any other navigation is cancelled; http/https goes to a tab as `Src::Page`) |
| `may_open(url, Src)` | `Typed` (the person in Plume's UI): anything. `Page` (popups, peek, extension pages, interface navigations): http/https with `://` only. `Drop`: http/https, or `file:///X:` local paths only (never `file://server/…`, `file:////…`, UNC) |
| `origin_parts`, `login_fit`, `login_scheme` | Saved login matching ([internals-vault.md](internals-vault.md)) |
| `store_page_id(url)` | Chrome Web Store bar only on `https://chromewebstore.google.com/detail/…` or `https://chrome.google.com/webstore/detail/…` with a 32-letter `a`–`p` id |
| `clamp_rect` | Popups on screen, never larger than the work area |
| `reader_pref` | Size 12–40 and one of 4 themes |
| `page_cfg_for(full, host)` | What an open page receives: its own booleans and its own CSS, never the lists of sites (`allow`, `dark`, `cc` keys, `ccjs`, `peekSites`) |
| `page_cfg_code(full)` | The same rule as a script for the pages to come, whose address is not known yet: `src/page_cfg.js` with the lists written in as code ([messages-page.md](messages-page.md)) |
| `nearest(host, keys)` | The key of a list that stands closest to `host` (itself, then its parents): custom CSS and JS, here and in `look07::cc_run` |
| `Asks` | Plume-requested answers (`md`, `rl`, `dq`, `priv`) accepted once, within a time limit; entries expire after 60 s |
| `Rate` | Per-tab budget: `open-bg` 4 per 3 s; gesture checks 30 per 10 s (key `tab + 2^31`); frames 30 per 10 s (key `tab + 2^30`) |
| `ext_hosts` | Host permissions shown before adding an extension |
| `dl_shown`, `dl_kept_on_clear`, `dl_kept_without_private` | Private downloads |

## Other guards in code

- `App::on_page` gates `pw-get`, `open-bg`, `peek`, `gesture`, `focus-close`, `focus-more`, and `form`/`call` with `on: true`, by a real user activation (`with_gesture`).
- `look07::css_color` for `tint`; `tools07::public_host` before Plume itself fetches an article image (no private, loopback, link-local, CGNAT 100.64/10, unique-local or link-local IPv6, no `localhost`/`local`/`lan`/`home`/`internal`/`intranet`/`corp`/`localdomain`/`home.arpa`, needs a dot).
- `tools07::block_page` escapes the host and embeds the URL as JSON with `</` escaped.
- `build_ui`: interface view without default context menus, browser accelerator keys or zoom hotkeys; DevTools only in debug builds; SmartScreen reputation check off for the interface only (`ICoreWebView2Settings9::SetIsReputationCheckingRequired(false)`); new windows denied.
- Launch by Windows: `--single-argument` makes the rest of the line the address (a crafted link cannot pass `--uninstall`).
- `ext::inside` keeps manifest-referenced files (icons, locales) inside the extension folder; `unzip_filter` skips non-normal path components.
