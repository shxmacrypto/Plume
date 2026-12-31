# web: Plume Web, the browser (card)

Read this first for anything about the browser: what it is, where each part lives, which file of this folder to open, and the worst traps.

Plume Web: a light browser on the system WebView2 engine. Program `plume.exe`, package `plume` (`apps/web`), own version in `apps/web/Cargo.toml`. Rust with `tao` windows, a patched `wry` 0.53 (`vendor/wry`) and `webview2-com`. The interface is a web page (`src/ui/*`, served as `plume://ui/`) laid over the page views; `src/page.js` runs in every page. Windows have no class of their own (tao); each Plume window carries the property `PlumeProfile`. Threads: one UI thread owns everything (`App`), a one-minute tick thread, an optional memory poller, short workers that answer with `Ev::Do`.

## To change X, open Y

| To change | Open (item) | Read |
|---|---|---|
| A setting, its default or effect | `src/settings.json`, `App::cfg_effect` | [settings-core.md](settings-core.md), [settings-features.md](settings-features.md), [data.md](data.md) |
| A message interface ↔ Rust | `App::on_ui` and its chain | [messages-ui.md](messages-ui.md), [messages-rust.md](messages-rust.md) |
| What a web page may ask | `App::on_page`, `src/page.js`, `src/guard.rs` | [messages-page.md](messages-page.md), [internals-popups-frames-guards.md](internals-popups-frames-guards.md) |
| Tabs, windows, groups, spaces, split, peek, sessions, containers | `App::new_tab`, `activate`, `src/tabs07.rs`, `src/priv07.rs` | [internals-tabs.md](internals-tabs.md) |
| Ad blocking, Lite mode, uBlock Origin Lite | `src/adblock.rs`, `hook_tab`, `src/ubol.rs` | [internals-adblock-ubol.md](internals-adblock-ubol.md) |
| Extensions, their updates | `src/ext.rs`, `App::install_ext`, `src/extupd.rs` | [internals-extensions.md](internals-extensions.md) |
| Search engines, address bar, right-click menus, links without tracking codes | `src/search.rs`, `src/address.rs`, `src/menus.rs` | [internals-search.md](internals-search.md) |
| Private windows, clear on exit, DoH | `src/priv07.rs` | [internals-private.md](internals-private.md) |
| Site panel, permissions | `src/site07.rs`, `ui/feat_site.js` | [internals-site-panel.md](internals-site-panel.md) |
| Passwords, Hello, generator | `src/vault.rs`, `App::pw_request`, `src/hello.rs`, `src/pwgen.rs` | [internals-vault.md](internals-vault.md) |
| Import, DevTools | `src/import.rs`, `src/devtools.rs` | [internals-import-devtools.md](internals-import-devtools.md) |
| Downloads, video download | `track_dl`, `App::dl_ask`, `src/dlwatch.rs`, `src/media.rs` | [internals-downloads-media.md](internals-downloads-media.md) |
| Sleep, battery, memory, task manager | `App::discard_idle`, `App::poller` | [internals-perf-sleep.md](internals-perf-sleep.md) |
| Engine that does not start or stops, bars after a crash, how files are written | `src/engine.rs`, `src/recover.rs`, `src/store.rs` | [internals-engine-recovery.md](internals-engine-recovery.md) |
| Zoom of each site | `src/zoom.rs` | [settings-core.md](settings-core.md) |
| Install, uninstall, default browser, updates | `src/setup.rs`, `src/defbrowser.rs`, `App::update_install` | [internals-install-default-updates.md](internals-install-default-updates.md) |
| Focus, PiP, export, read later, new tab page, custom CSS, zen | `src/tools07.rs`, `src/look07.rs` | [internals-tools-look.md](internals-tools-look.md) |
| New tab page, favorites edited in place, folders, star bubble; favorites file | `ui/feat_home.js`, `src/marks.rs`, `src/bookfile.rs` | [ui.md](ui.md), [internals-import-devtools.md](internals-import-devtools.md) |
| A panel, menu, shortcut, drag | `src/ui/app.js`, `accel` | [ui.md](ui.md) |
| A Rust text / interface text | `src/i18n.rs` (`tr`), `TXT` in `src/ui/*.js` | project i18n guide |

## Other files of this folder

[features.md](features.md) everything the user sees · [architecture.md](architecture.md) start-up, threads, events, windows, shutdown · [interfaces.md](interfaces.md) command line, hand-off, web addresses, environment, wry patch · [recipes.md](recipes.md) step-by-step changes · [tests.md](tests.md) unit, node and real-window tests with ports · [traps.md](traps.md) invariants and quirks · `MAP.md` and `SYMBOLS.md` (generated) to find a file or an item's line.

## Worst traps

1. Call `focus_win`/`focus_tab` before touching window state: `App` holds only the current window; others are swapped in from `others`.
2. A page message that acts beyond its page needs `with_gesture` or a Plume-asked answer (`guard::Asks`); frames may only send `pw-get`/`pw-save`.
3. wry injects page.js and the config into every frame; a page's config must stay limited to its own host (`guard::page_cfg_for` and `src/page_cfg.js` must agree).
4. Never drop the view of a tab with a running download, and never let a private tab reach `plume.json`, history or the normal profile.
5. Never wait for WebView2 without a limit (`wry::wait_for_answer`), never write over a file that could not be read (`store.rs`).
6. `ubol::FOLDER`, `PROG_ID` `PlumeHTML` and the container profile names `plume-c<n>` are identities stored outside Plume: do not rename them.
