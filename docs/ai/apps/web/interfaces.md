# web: interfaces (command line, other programs, network, environment, features, wry patch)

Read this when you need the command line, how another launch or another app talks to Plume Web, which web addresses it contacts and why, the environment variables and cargo features, or what Plume changed in wry.

## Command line (`main`)

| Argument | Effect |
|---|---|
| `--single-argument <rest>` | Written by Windows from `PlumeHTML\shell\open\command`. Everything after it (read raw from `GetCommandLineW`, outer quotes removed) is the address; no other option is read |
| `<url or path>` | First argument not starting with `--`. An absolute path to an existing file becomes `file:///…` (`App::open_arg`), anything else goes through `to_url` |
| `--register [--desktop]` | `setup::register` (run by PlumeSetup.exe), exit code 0/1 |
| `--uninstall [--quiet]` | `setup::uninstall` (Settings › Apps); exit 0, 1 refused, 2 Plume running |
| `--restarted=<pid>` | Skip the hand-off and wait for the end of that process, 15 s at most (written by `App::restart`) |
| `--eco` | Eco flags whatever the setting |

## Between launches and with other programs

- Single instance per profile: `defbrowser::start_lock` (`Local\PlumeStart-<FNV hash of the data dir>`, 15 s) and `defbrowser::hand_off`: finds a visible window with property `PlumeProfile` = profile key in another process, `AllowSetForegroundWindow`, sends `WM_COPYDATA` with tag `REMOTE_TAG` (0x504C554D, "PLUM"), UTF-8 address, `SendMessageTimeoutW` 5 s. The receiver (`parent_proc` → `defbrowser::received`, max 64 KiB, empty = just come forward) posts `Ev::Remote` → `App::remote_open` (never into a private window; opens a normal window if needed; applies `contSites`).
- `Local\PlumeBrowser` mutex while running (`setup::mark_running`), checked by PlumeSetup.exe and by uninstall (`setup::running`). In the installer sandbox the name gets a hash suffix.
- `parent_proc` (window subclass): `WM_ERASEBKGND` (fills `#1c1c1e`), `WM_POWERBROADCAST` → `Ev::Power`, `WM_ACTIVATE` → `Ev::Active` (memory level of the active view), `WM_COPYDATA`, `WM_NCDESTROY`, `WM_MOVING`/`WM_EXITSIZEMOVE` → `Ev::Moving` (dragging a one-tab window onto another window's tab strip).
- Default browser: `defbrowser::register`, `is_default`, `open_settings` (`ms-settings:defaultapps?registeredAppUser=Plume`). Checked again on every window focus (`check_default`, toast `def.done`).
- Plume FEx: "Show in folder" of a download runs Plume FEx with the file path when it is the folder handler (`defbrowser::folder_app`), else `explorer.exe /select,`.
- Plume Suite: `plume_ui::look::hub` gives theme, accent, glass and scale; `plume_ui::lang` the language. Updates go through the shared installer (`update::install_apps(file, &["web"])`).

## Web addresses contacted

| Address | When | Code |
|---|---|---|
| GitHub releases of Plume (latest redirect, API, `apps.json` catalog, PlumeSetup.exe) | Update check at start if `updates`, on demand, install | `update::app_release`, `latest_cached`, `catalog::fetch`, `download` (crate plume-update) |
| `github.com/uBlockOrigin/uBOL-home/releases/download/<VERSION>/uBOLite_<VERSION>.chromium.zip` | Once per profile, and when the pin moves | `ubol::pin`, `ubol::fetch` |
| `clients2.google.com/service/update2/crx?…` | Installing an extension from the Chrome Web Store | `ext::fetch` (`URLDownloadToFileW`) |
| `clients2.google.com/service/update2/crx?response=updatecheck…` (ids and versions of the extensions installed from the store; then the same `crx` address) | "Check now" in Settings › Extensions, or once a day with `extUpd` | `extupd::check` |
| `github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe` and `SHA2-256SUMS` | First media download | `media::install_ytdlp_from` |
| `github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip` | First media download, and once in place of an older FFmpeg | `media::install_ffmpeg_from`, `media::renew` |
| `github.com/quickjs-ng/quickjs/releases/download/v0.19.0/qjs-windows-x86_64.exe` | After a video was looked at, once, when the video tools are there | `media::renew` |
| yt-dlp's own update (`yt-dlp -U`), at most daily | After a media probe | `media::self_update` |
| `api.pwnedpasswords.com/range/<5 hex>` | `hibp` on | `pwgen::hibp_check` |
| `geocoding-api.open-meteo.com`, `api.open-meteo.com` | Weather widget with a city | `look07::weather` |
| `www.bing.com/HPImageArchive.aspx` + image | `ntpBg = daily`, once a day | `look07::daily_image` |
| `api.frankfurter.app/latest?from=EUR` | Currency conversion in the address bar (`calcFx`) | `ui/feat_nav.js` |
| Image hosts of an article | Read later with `rlImages` (public hosts only) | `tools07::rl_write` |
| DoH provider | `doh` on (by the engine) | `priv07::doh_config` |
| `translate.google.com/translate?...` | "Translate page" (navigates the tab) | `on_ui` `translate` |

Chromium flags disable background networking, component updates, sync, translate, autofill server, domain reliability and pings (see [internals-perf-sleep.md](internals-perf-sleep.md)).

## Custom schemes and virtual hosts

- `plume://ui/` (wry custom protocol, seen by pages as `http://plume.ui/`): the interface document; `/inter.ttf`; `/ntp/image`, `/ntp/daily`. `Cache-Control: no-store`.
- `plume://<page>` in a tab address: an internal page drawn by the interface (`internal`), no web view.
- `https://reading.plume/` : `SetVirtualHostNameToFolderMapping` to `reading\` with `COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_DENY_CORS`, set only on views created for such a URL; their article pages are served by Plume (`tools07::hook_reading`) with a `Content-Security-Policy` header.

## Environment variables

| Variable | Read by | Effect |
|---|---|---|
| `LOCALAPPDATA`, `APPDATA`, `USERPROFILE`, `ProgramFiles*` | many | Data, Start menu, Downloads for exports and media, browser detection |
| `PLUME_SETUP_SANDBOX` | `setup::sandbox` | Installer/test sandbox: honoured only when `LOCALAPPDATA` is not this user's real one. No registry, no real desktop; downloads to `<LOCALAPPDATA>\Downloads` (`sandbox_downloads`, `free_file`) |
| `PLUME_FEX_CLASSES_ROOT` | `defbrowser::folder_app` | Test registry root for Plume FEx's folder verb |
| `PLUME_UBOL_URL`, `PLUME_UBOL_SHA`, `PLUME_UBOL_VER`, `PLUME_UBOL_RETRY_S` | `ubol::pin`, `ubol::retry_after` | Only with feature `test-hook`; URL must start `http://127.0.0.1:` or `http://localhost:` |
| `PLUME_EXT_STORE_URL` | `extupd::store` | Only with feature `test-hook`; must start `http://127.0.0.1:` |
| `PLUME_TEST_CLIPBOARD`, `PLUME_TEST_PASTE` | `clip.rs` | Only with feature `test-hook`: file where copies are written; file that plays the clipboard |
| `PLUME_TEST_MENU` | `menus::test_menu` | Only with feature `test-hook`: file where the lines of a right-click menu are written; the line named in `<file without extension>.pick` is chosen, no menu shows |
| `PLUME_TEST_NOVIEW`, `PLUME_TEST_VIEWS` | `engine::refuse` | Only with feature `test-hook`: how many pages are refused first; file where each refusal of the engine, true or not, is written |
| `PLUME_UPDATE_FEED`, `PLUME_SUITE_LANG` | crates plume-update / plume-ui | Used by the e2e tests (local update feed, language) |
| `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` | WebView2 | Tests: `--remote-debugging-port=<p> --remote-debugging-address=127.0.0.1 --host-resolver-rules=…` |
| `PLUME_RELEASE` (build time) | `inter_font` | Release builds never embed the repository font path |

## Cargo

Package `plume`. Feature `test-hook` (test builds only: fake uBOL release, fake extension store, no real clipboard nor menu). `build.rs` embeds the icon (`tools/icon_res.rs`, `assets/brand/plume-web.ico`) and writes deflated `ui.z` (the interface document assembled from `UI`), `page.z` and `adlist.z` into `OUT_DIR`.

## wry: what Plume changed (`vendor/wry`, `vendor/wry/PLUME.md`)

wry 0.53.5 copy, patched via `[patch.crates-io]`:
1. `WebViewBuilderExtWindows::with_profile_name` sets `ProfileName`: containers (`plume-c<n>`) in the same WebView2 process.
2. IPC from `file:///`, `about:` or `data:` documents no longer panics (address rewritten `file://localhost/…` or `<scheme>://unparsed/`).
3. `NewWindowFeatures::user_initiated` (`IsUserInitiated`): Plume blocks windows opened without a click (Edge's popup blocker is off in WebView2).
4. The main-thread dispatcher is attached when a new-window handler exists, so `NewWindowResponse::Create` works (the page was stuck in `window.open`).
5. Every wait for WebView2 ends (`src/webview2/wait.rs`, exported as `wry::wait_for_answer`): the answer or its error, a handler let go, or a limit.
To update wry: copy the new version and reapply the blocks commented "Plume" in `src/lib.rs` and `src/webview2/mod.rs`.
