# web: traps, invariants and decisions

Read this when you are about to change Plume Web and want to know what looks wrong but is right, which rules must hold, and the WebView2/wry/Windows quirks the code works around.

Source of each reason in brackets: (comment) = a comment in the code, (code) = what the code does, (README) = `apps/web/README.md`, (PLUME.md) = `vendor/wry/PLUME.md`.

## Invariants

- Every handler that touches window state must first make the right window current (`focus_win` / `focus_tab`); `on_event` does it for typed events, `Ev::Do` closures do it themselves. Fields of the current window live in `App`, others in `Win`; a new per-window field must be added to `Win`, `App`, `open_window` and `swap_fields`. (code)
- A message from a page never acts beyond that page without either a real user activation checked by Plume (`with_gesture`) or an answer Plume asked for (`guard::Asks`). A frame may only ask for its own passwords. (comment)
- Scheme rules for opening tabs live in one place: `guard::may_open`. (comment)
- A fill always goes to the document that asked (same origin and same `nav`, or same frame document), and page.js re-checks `location.origin`. (comment)
- Never write a private tab to `plume.json`, history, closed tabs or the normal profile. (comment, tests)
- A page with a running download must not lose its view (sleep, unload, close, space switch, container change). (comment)
- `push` must not index `tabs[active]` when `tabs` is empty (start on battery crashed). (comment)
- Strings from pages go to the interface as JSON arguments and are shown escaped. (comment, `ui_inject.test.js`)
- `ubol::FOLDER` must never change: WebView2 derives an unpacked extension's id from its path. (comment)
- Settings keys are shared by Rust and the interface through `settings.json`; a key with `dm` changes when the mode changes unless it is in `mod`. (code)
- Files are read and written through `store.rs`: flushed `.tmp` + rename, never over a file that could not be read. A new file name goes in `setup::OWN_FILES`. (code)
- No wait for WebView2 without a limit: `wry::wait_for_answer`, never `wait_with_pump`; a completed handler sends its error too. (comment)
- `App::build_view` may leave the tab without a view for a few seconds (WebView2 refused, `no_view` asks again): test `view` after it, never unwrap it. (comment)
- A new view that belongs to a tab or a window calls `engine::watch`. (code)

## WebView2 and wry quirks handled

- A download cut by the network comes back as a new `DownloadStarting`, and the operation of a download from a new-window link stays silent for ever: see [internals-downloads-media.md](internals-downloads-media.md), 6 and 7. (comment)
- wry adds init scripts to every frame on Windows even when asked for the main frame only; WebView2 delivers a frame's messages only to a handler on that frame. Hence page.js guards and `frames.rs`. (comment)
- `window.open` needs a never-navigated view in the opener's profile: `adopt_blank` and container inheritance. The wry thread waits on a channel (10 s). Plume's wry patch attaches the main-thread dispatcher so `NewWindowResponse::Create` works. (comment, PLUME.md)
- `http://plume.ui` is not a secure context: `navigator.clipboard` and the other APIs reserved to secure pages do not exist in the interface; copies go through Rust (`copy`, `vault-copy`, `copy-qr`). (code)
- A script added at document creation shares the page's objects: what a page must not know is only written in it as code, see the rules of `page_cfg.js` in [messages-page.md](messages-page.md). (comment)
- Edge's popup blocker is off in WebView2; `user_initiated` (patched in wry) is the only signal. (PLUME.md)
- wry panicked on IPC from `file:///`, `about:`, `data:` documents (patched). (PLUME.md)
- WebView2 views do not clip each other: `clip_siblings` adds `WS_CLIPSIBLINGS`. (comment)
- Asking for process infos during WebView2 start crashes it: the poller sleeps first; asking frames of non-renderer processes crashes it too. (comment)
- A tab can be in a space that is not shown, with its page alive: look a tab up by id with `App::tab_mut` when it is only about the tab, `idx` only finds those of the bar. (code)
- WebView2 ignores DoH flags: write `Local State` before start. (comment)
- The system EyeDropper is cancelled in WebView2: capture + overlay instead. (comment)
- A user gesture for PiP is given by CDP `Runtime.evaluate` with `userGesture`, without a debug port. (comment)
- The extension popup loses focus right after creation: ignore `lost` in the first 900 ms. (comment)
- WebView2's unpacked extensions never update by themselves (component updates off): uBOL updates are staged and swapped before WebView2 starts. (comment)
- A folder just unpacked is given its name by `ext::settle`, never by `fs::rename` alone: Windows refuses while an antivirus still reads one of its new files. (test)
- `SelectionText` of a WebView2 menu request is an error when nothing is selected: a `?` there leaves the handler before its end. (test)
- Defender trap: tests copy `WebView2Loader.dll` next to the copied exe. (test docstrings)
- The zoom made by the person in a page (keys, wheel) lasts one navigation: `zoom.rs` sets it again as the view's own. (comment)
- `chrome-search://` and `edge://newtab` addresses are shown as a blank tab. (code)
- `https://localhost` failing is retried in http, like Chrome. (comment)

## Decisions that look odd

- The interface is a web page over the page views, with a window region instead of resizing views: menus without flicker and a frozen page under panels. (comment)
- Colours mixed from theme variables (`--acct`, `--redt` in `ui/style.css`) are set on `body`, not `:root`: on `:root` they would keep the dark theme's values. (comment)
- `Cmd::BmBar` toggles `bmbar` without saving or marking it (saved by the next save). (code)
- `Ctrl+K` is both "focus address bar" and the default palette key; the custom table wins. (code)
- `peekSize` allows 50–95 in the UI but Rust clamps 40–100. (code)
- `ui_scale` at exactly 1.0 means "follow Plume Suite". `accent` at `#0a84ff` and `theme` at `system` also defer to Plume Suite. (comment)
- Extensions are never in private windows; extension option pages from a private window open in a normal tab. (comment)
- Plume Web's version (`Cargo.toml`, e.g. 1.10.0) differs from the suite's tag (v2.0.0); updates compare with `apps.json`, never the tag. (comment)
- SmartScreen stays on for pages but is off for the interface view (served by Plume). (comment)
- The interface's `ENGINES` const in `app.js` lists only six engines; `engineName` in `feat_search.js` replaces it. (code)
- Media downloads go to the Downloads folder by yt-dlp, not through WebView2; unfinished files wait in a `.plume-<hex>` folder there, and only folders listed in `media-parts.json` are ever deleted. (code)
- History keeps only committed http(s) pages, and also the addresses a page takes without a new document; WebView2 raises only `add_SourceChanged` for those, never `add_NavigationCompleted`; a `window.open` tab shows `about:blank` until its first document so a page cannot fake the bar with the requested address. (comment)

## Windows quirks

- Single instance per data folder (`PlumeProfile` window property, `WM_COPYDATA` "PLUM"), start mutex so several links clicked at once do not start several Plumes. (comment)
- `AllowSetForegroundWindow` from the launching process so the running window can come forward. (comment)
- Popup windows on another-DPI screen are clamped twice because Windows resizes them on arrival. (comment)
- Tear-off target search skips transparent (`WS_EX_TRANSPARENT`), cloaked and minimised windows (game overlays). (comment)
- An exe cannot delete itself: uninstall uses a delayed `cmd` (`ping -n 3`). (comment)
- `is_default` reads `UserChoiceLatest` first (recent Windows 11 may leave `UserChoice` stale). (comment)
