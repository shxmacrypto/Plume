# web: tests (unit, interface, real-window end to end, ports)

Read this when you run or add tests for Plume Web, need the environment a real-window test sets up, or the ports each script uses.

## Rust unit tests (`cargo test -p plume`)

| Module | Covers |
|---|---|
| `settings.rs` | Registry valid (unique keys, known parents, a default), 0.6 migration, mode switch keeps manual changes, reset by section/all (the containers stay), schema 3 battery default |
| `dlwatch.rs` | What the size and the lock of a file say about a silent download |
| `main.rs` | What a window keeps for the next start, what another document forgets, count of visits |
| `address.rs` | What is typed: address, file, words (the same cases run on the interface, `search.test.js`) |
| `menus.rs` | Links without their tracking codes, lines left out of a field's menu, text put on one line |
| `marks.rs` | Favorites separate for each space, typed addresses, a bookmark added, put back at its place, renamed, moved to another address; folders stay together and move whole |
| `bookfile.rs` | A favorites file written then read again, files of other browsers, hostile addresses |
| `store.rs` | Damaged, held and absent files, the copy, whole writes, what is erased leaves the copy too |
| `engine.rs`, `recover.rs`, `zoom.rs` | Waits that end, a refused page asked for again, series of falls, count of bad ends, zoom steps |
| `extupd.rs` | Answer of the store, versions, wider permissions, an update put in place |
| `guard.rs` | UI origin, `may_open` per source, login matching, store page id, popup clamping, reader prefs, page config per host (no list leaks), `Asks`/`Rate`, extension host permissions, private download lists |
| `clip.rs` | Picture of a QR code; copy marked, cleared, left alone when something else was copied (on the clipboard of a window station of its own, never the person's) |
| `tabs07.rs` | What a recorded shortcut names, sessions kept by hand |
| `popups.rs` | `site`, `host`, `steer`, guard window |
| `frames.rs` | Only `pw-get`/`pw-save` accepted; `FrameAt` round trip; unknown frame never alive |
| `ubol.rs` | Plan for new/existing/removed/disabled profiles, other blockers, extensions off, update of only Plume's copy, SHA check, URL, shield script, what changed in the list of paused sites, retry delays, staged swap, the copy brought from another PC |
| `search.rs` | Old engine URLs unchanged, new engines, encoding, fill, custom engine, validation of hostile templates, 1.9.0 profile, menu selection, Plume engine parameters |
| `vault.rs` | A typed login against the vault, what is written when it opens, create/unlock round trip, nothing in clear on disk, http and https logins separate, a locked vault never overwritten |
| `pwgen.rs` | Generator options, audit, HIBP split/count |
| `media.rs` | A job stops the whole program, unfinished files, yt-dlp's daily update, checked downloads, which other ways are tried after a refusal |
| `priv07.rs` | Number of a new container, keep list, exact hosts to clear, state of extensions in containers, leaks after a change of the vault, deleted container profiles removed, DoH config and `Local State` edit |
| `site07.rs` | Origins, cookie domains, permission kinds |
| `tools07.rs` | Focus list and snooze, export names, size of the picture of a page, block page escaping |
| `look07.rs` | Theme colour sanitising, URL encoding, Bing market per language |
| `ext.rs` | Store id, malformed ZIPs fail without panic, icon stays inside the extension, the extensions of another PC (which are added, known, given up; ids), a folder that somebody still reads gets its name later, `fetch_ubol` (ignored: network) |
| `import.rs` | Chrome and Firefox CSV; `detect_runs` (reads the real browser profiles of the machine and prints counts) |
| `setup.rs` | Sandbox switch, sandbox downloads and free names, folders, uninstall deletes only the browser's own data and programs (the real command in test folders) and only its own entry (a registry loaded from a test file), every written file is on the uninstall list, which replaced files `cleanup` removes |
| `defbrowser.rs` | Plume FEx command parsing, profile key, `is_default` read-only |
| `perf.rs` | Measures its own process, battery, metered |

## Interface tests (`node --test apps/web/tests`)

- `ui07.test.js`: `ui/pure07.js` (fuzzy score, calculator, unit and currency conversion, formatting, recorded shortcuts).
- `search.test.js`: `ui/search_pure.js` (same cases as `search.rs`), and `isAddress` with the cases read from `address.rs`.
- `page_pw.test.js`: page.js proposes to save what was typed, not what Plume filled.
- `page_cfg.test.js`: `page_cfg.js` gives a page only its own settings, those of the nearest domain; page.js takes nothing else.
- `page_read.test.js`: page.js alone on a small document: the article found twice, sites already dark, Markdown of linked pictures.
- `ui_lists.test.js` (with `ui_cdp.js`): saved passwords, unlock window emptied, every Copy button, history search and late answers, shortcut recorder, address bar over a `plume://` tab, developer tools.
- `ui_inject.test.js`: page-controlled strings (title, URL, favicon, file names, console output…) render as text.
- `ui_home.test.js` (with `ui_cdp.js`: a headless Edge driven through its debug port with real keys, clicks and drags): one column at 1000 to 2560 px with 0, 3 and 20 favorites, tiles with keyboard and mouse, folders of favorites, pause of a download, star bubble, message place, menus, focus kept, settings search, no movement with `prefers-reduced-motion`, and in every panel, dark and light, a name for each control and a contrast of at least 4.5 for each text.
- `search_ui.test.js`: the assembled interface (same order as `build.rs`) in a headless Edge with a throwaway profile, `file://` only; engines, custom engine messages, hostile names, palette, onboarding step, site search. Skips without Edge.

## Real-window end-to-end (Python, standard library only)

All copy the given `plume.exe` (with `WebView2Loader.dll` next to it), run it on a throwaway `LOCALAPPDATA`/`APPDATA` (and `PLUME_SETUP_SANDBOX`), with `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=<CDP> --remote-debugging-address=127.0.0.1 "--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE localhost, EXCLUDE 127.0.0.1"'`, serve test pages on 127.0.0.1, drive the window through CDP (`tests/security/cdpws.py`), open it without activation, and close it by `WM_CLOSE` to its own process id (kill by id only if hung). Some set `PLUME_UPDATE_FEED` to a local URL and `PLUME_SUITE_LANG=en`.

| Script | Usage | Ports | Covers |
|---|---|---|---|
| `tests/security/e2e.py` | `python e2e.py <plume.exe> <label> [checks]` → `%TEMP%\plume-sec-e2e\<label>\result.txt` | CDP 49000, pages 49001–49003 | 1.7.0 audit: UI channel, schemes, password origins, popups, store bar… (PASS = attack blocked); `realdrop` moves the real mouse, so it only runs when named |
| `tests/security/frames_e2e.py` | `<plume.exe> <label>` | CDP 48210, 48211 top page, 48212 frame (localhost), 48213 nested frame (127.0.0.2) | F0–F7 passwords in frames |
| `tests/security/private_e2e.py` | `<plume.exe> <label>` | CDP 48200, page 48201, update feed 48239 | P1–P5 private window leaves nothing; D0–D4 private downloads (sandbox Downloads, `dlAsk` off) |
| `tests/security/peek_e2e.py` | `<plume.exe> [label]` → `%TEMP%\plume-peek-e2e\<label>\result.txt` | CDP 48220, pages 48221 | K1–K3: the peek blocks ad domains, obeys focus mode, uses Plume's downloads |
| `tests/security/clear_e2e.py` | `<plume.exe> [label]` (two runs on one sandbox) → `%TEMP%\plume-clear-e2e\<label>\result.txt` | CDP 48230, pages 48231 | C1–C2: clear on exit empties a container with no tab open, and the normal profile; C3–C4: the button "Clear browsing data" does too |
| `tests/security/guard_e2e.py` | `<plume.exe> [letters]` → `%TEMP%\plume-guard-e2e\<time>\result.txt` | CDP 48270, pages 48271 | W: storage of `www.` sites cleared, also after a bad end; V: what the save bar writes and when; E: extensions switched off or removed in containers (`test-hook` build); S: video in split screen; D: download from a private peek |
| `tests/tabs_e2e.py` | `<plume.exe> [letters]` → `%TEMP%\plume-tabs-e2e\<time>\result.txt` | CDP 48280, pages 48281 | K: the last normal window closed before an InPrivate one; S: pages kept or unloaded when a space is left; V: one page on screen after Duplicate, Close others; U: Ultra-light mode and spaces; C: containers; P: sessions from an InPrivate window; N: notes; H: history without a new document; X: opened again while it clears; B: favorites of each space; `M=<seconds>`: memory readings, thousands of them |
| `tests/ui_e2e.py` | `<plume.exe> [letters]` → `%TEMP%\plume-tabs-e2e\<time>\result.txt` (tools of `tabs_e2e.py`) | the same | G: a page is told about its own site only; V: passwords in two windows, saved, copied, cleared (`test-hook` build: `PLUME_TEST_CLIPBOARD` = the file where copies are written instead of the clipboard); D: dark mode on every site; F: the whole history searched; M: right-click menus of the fields and links (`test-hook`), Enter of an input method (Japanese…) left to it; O: where addresses open and in which order, pages opened behind load then sleep; I: the picture of a whole page (needs Pillow to look at its colours); N: a page the engine refuses (`test-hook`) |
| `tests/home_e2e.py` | `<plume.exe> [label]` → `%TEMP%\plume-home-e2e\<label>-<time>\result.txt` and pictures of the window (`PrintWindow`) | CDP 48240, pages 48241 | H1–H6: favorites edited in place and saved, hidden frequent site, star bubble, message over a page (window shape), downloads cut once, every time or for good, tried again, or from a link that opens a new tab; H6: DevTools in view behind a menu |
| `tests/health_e2e.py` | `<plume.exe> [letters]` → `%TEMP%\plume-health-e2e\<time>\` | CDP 48260, pages 48261 | C: page, interface and engine processes ended (own processes only, by PID), recovery after a bad end; D: `plume.json` damaged or held; E: engine missing or refused, then Retry; Z: zoom of a site; P: pause and resume; F: folders and favorites file, pictures; X: extension updates with a fake store (`test-hook` build) |
| `tests/search_e2e.py` | `<plume.exe> <out-dir>` (`WV2_LOADER` env if the DLL is elsewhere) | CDP 9540, fake engine 9541, site 9542, feed 9549 | Query arrives intact from each search place; nothing sent while typing |
| `tests/ubol_e2e.py` | `<test plume.exe> [scenarios] [--real <zip>] [--base <1.9.0 plume.exe>]` → `%TEMP%\plume-ubol-e2e\result.txt` | CDP 9470, extension 9471, page 9472, offline 9473 | Scenarios `new sites existing removed disabled already other extoff offline damaged twowin update moved startup shots real` (`moved`: the data of another PC in an empty profile); needs a `test-hook` build (`PLUME_UBOL_URL/_SHA/_VER/_RETRY_S`) |

Notes: `ui_e2e.py` and `tabs_e2e.py` share their ports and folder, never at the same time; the others can run side by side. `security/e2e.py` writes its results in `%TEMP%\plume-sec-e2e-<label>.txt`, not on the screen. A script that asks Windows where windows are must say it knows the scale of the screen (`SetProcessDpiAwarenessContext`, `home_e2e.py`).

## Not covered by automated tests

Windows Hello prompts, real default-browser switching in Windows Settings, the real update install, yt-dlp/FFmpeg downloads and media jobs, extension download and update from the real Chrome Web Store (test ignored; a fake store covers updates), Bing/Open-Meteo/HIBP network calls, multi-monitor tear-off and popup placement on mixed DPI, clear-on-exit timing, battery transitions.
