# web: architecture (start, threads, state, event flow, shutdown)

Read this when you need to know how Plume Web starts, which thread owns what, how a WebView2 event or a message reaches `App`, and how windows and views are laid out.

Program `plume.exe`, package `plume` (`apps/web`), version in `apps/web/Cargo.toml`. Built on `tao` (windows, event loop), `wry` 0.53 (patched copy in `vendor/wry`, see [interfaces.md](interfaces.md)) and `webview2-com` for the raw WebView2 COM interfaces. Release builds use the `windows` subsystem.

## Start-up order (`main` in `src/main.rs`)

1. `defbrowser::single_argument`: a launch by Windows (`--single-argument <url>`) takes everything after it as the address and reads no option.
2. `--register [--desktop]` → `setup::register`, exit. `--uninstall [--quiet]` → `setup::uninstall`, exit.
3. `defbrowser::start_lock`: named mutex `Local\PlumeStart-<hash of data dir>`, waits up to 15 s for another starting Plume.
4. `defbrowser::hand_off(url)` unless `--restarted`: if a visible window of this profile exists (window property `PlumeProfile`), the URL goes to it by `WM_COPYDATA` and this process exits.
5. After `--restarted=<pid>`: wait for the end of that process (15 s at most). An ordinary start waits as long for a Plume Web that is still closing (`setup::wait_for_the_one_closing`: clearing at exit, last save), so that it reads its final files. `setup::mark_running` (mutex `Local\PlumeBrowser`), a thread for `import::sweep` (and `setup::cleanup` when installed), `recover::opened` (was the last end a good one?).
6. Data folder `%LOCALAPPDATA%\Plume` (`setup::data_dir`), read `plume.json` (`store::state`, a question when another program holds it), merge `cfg` over `defaults()`, `settings::migrate`, `i18n::set`, `adblock::ON`/`ALLOW`, `DL_ASK`.
7. Event loop (`EventLoopBuilder::<Ev>`), first window `make_window` (1280×820 logical, min 480×320, no decorations, DWM round corners and dark mode, subclass `parent_proc`, `defbrowser::mark_window`).
8. `WebContext::new(data dir)`; Chromium flags (see [internals-perf-sleep.md](internals-perf-sleep.md)); `priv07::doh_prefs`; `App::cont_gc` (deleted containers' profiles, only when `plume.json` was really read); `ubol::apply_staged`, `extupd::apply_staged`.
9. `engine::start(build_ui)`: the interface view (`plume://ui/`, see [internals-engine-recovery.md](internals-engine-recovery.md)), then `App` is built (lists from `plume.json`, `archive.json`, `sessions.json`, `stats.json`, `ntp-daily.json`, `extensions/meta.json`).
10. `apply_profile`, UI zoom, `sync_lite`, `update_power`, `poller`, `load_notes`, `sync_keys`, `cc_load`, `daily_check`.
11. Session restore (when `restore`): tabs of the current space into `tabs` (no page yet), other spaces into `x.stash`; the command-line URL opens a new tab, else the saved active tab is activated, else a blank tab. Other saved windows go to `want_window`.
12. `refresh_exts`, a thread sending `Ev::Tick` every 60 s, drop the start lock, `event_loop.run`.

## Threads

| Thread | Owns / does |
|---|---|
| UI thread (event loop) | `App`, all `WebView`s, COM objects (`DLS`, `DL_WAIT`, `frames::FRAMES` are `thread_local!`), every state change |
| Tick thread | `Ev::Tick` each minute (sleep, vault lock, archive, picture of the day) |
| Poller (`App::poller`) | One thread, only while `ram` is on or the task manager is open; `Ev::RamTick` every `RAM_EVERY` s (≥ 2) |
| WebView2 callbacks | Run on the UI thread; they only `send_event` |
| wry new-window thread | `with_new_window_req_handler` blocks up to 10 s on an `mpsc` channel waiting for the view the loop creates (`Ev::NewWin`) |
| Short workers | update check/install, import, extension download, uBOL fetch, media (yt-dlp), HIBP, Windows Hello, weather, picture of the day, read-later write, timers (focus phases, uBOL retry, `ubol_sites` 5 s) — all report with `Ev::Do(closure)` or a typed `Ev` |

## Events (`enum Ev`)

`Ui(wid, json)`, `Page(tab, uri, body)`, `FramePage(tab, FrameAt, uri, body)`, `Title`, `Url`, `Loading`, `Fav`, `Nav(back, fwd)`, `Blocked(tab, host)`, `NewWin`, `PopTitle`/`PopClose`/`PopUrl` (popup windows), `Open(wid, url, Src)`, `Cmd(Who, Cmd)`, `Active`, `Tick`, `Media`, `PopupSize`, `Dl`, `Fall(who, what, age)`, `Imported`, `ExtFetched`, `ExtList`, `ExtAdded`, `Dev`, `Upd`, `RamTick`, `Procs`, `Power`, `Do(Box<dyn FnOnce(&mut App)>)`, `PageFs`, `Audio`, `FocusBlock`, `DlAsk`, `Remote(wid, url)`, `Moving(wid, end)`.

`App::on_event` first makes the right window current: events carrying a window id call `focus_win`, events carrying a tab id call `focus_tab`, `Dl`/`DlAsk` follow their tab. If the window or tab no longer exists the event is dropped (except downloads). A tab of a space that is not shown is not found by `focus_tab`, and its space never comes to the front by itself: `Title`, `Url`, `Loading`, `Fav`, `Nav`, `Blocked` and `Audio` then change the tab alone (`App::tab_mut`), `Page` is only heard for what is over (`App::hidden_page`: form, call, video, reading). `NewWin` and popup-window events are handled in the loop closure because they need `EventLoopWindowTarget`.

## Windows: one current, others parked

`App` holds the current window's fields (`ui`, `tabs`, `window`, `wid`, `active`, `ui_h`, `side_w`, `overlay`, `dev`, `private_win`, `popup`, `sidep`, `x: WinX` …). Every other window is a `Win` in `others`. `App::swap_fields` swaps the two; `bring(i)` makes `others[i]` current. Code always works on "the current window", so handlers must call `focus_win`/`focus_tab` before touching it. New windows are queued in `want_window` (`WinReq`: url, private, a moved `Tab`, a session to restore, position) and created after each event by `open_window`. Shared across windows: bookmarks, history, groups, downloads, cfg, vault, archive, sessions, extensions.

## Views in a window

- Interface view: covers the top strip (`top_h` = header height, 4 px in zen, 0 in page fullscreen) or the whole window while a panel, the start page, vertical tabs, DevTools, a side panel or split screen needs it (`App::relayout`). Its host window gets a region (`App::apply_ui_region`): the strip, the vertical tab column and rounded rectangles of open menus (`ovr` rects); it is moved above the page (`HWND_TOP`) while `overlay`, below otherwise. Every view gets `WS_CLIPSIBLINGS` (`clip_siblings`).
- Page views: one per tab that has a page, sized to `content_rect` (below the header, right of vertical tabs, above DevTools, left of an extension side panel). Only the active one (or the split pair) is visible.
- Optional: peek view, extension popup (360×520, then measured, clamp 200–800 × 120–600), extension side panel (380 px), hidden uBOL views.
- Popup windows (`popwins`): separate `tao` windows for `window.open` with a size, see [internals-popups-frames-guards.md](internals-popups-frames-guards.md).

## Data flow of a typical change

UI click → `send('star')` → `Ev::Ui` → `on_ui` → `toggle_star` → `save` (`store::save_state`: `plume.json` written by its own thread) → `push` → `U(state)` → `render()`. WebView2 event → handler in `hook_tab` → `Ev::Url` etc. → `on_event` → state change → `push`.

## Shutdown

`close_window` on the last window asks first if downloads run (`confirm_quit`), then sets `quit`. In the loop: `on_quit` (closes peek, saves "Last session", `clear_on_exit` which pumps messages up to 2.5 s for WebView2 callbacks), `vault.lock`, `save`, `store::flush`, `recover::closed`, `ControlFlow::Exit`. Closing a non-last window moves its tabs to "closed tabs", keeps pages of running downloads hidden in the next window (`dl_keep`), and forgets private downloads when no private window is left.
