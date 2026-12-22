# web: internals of profile import and the built-in DevTools

Read this when you change the import of history and favorites from other browsers, or the DevTools panel (F12) and its CDP bridge.

## Import (`src/import.rs`, `src/sqlite.rs`, `src/bicon.rs`)

Detection (`import::detect`, message `imp-detect`):
- Chromium browsers in `CHROMIUMS`: Google Chrome, Microsoft Edge, Brave, Vivaldi, Chromium (under `%LOCALAPPDATA%`, profiles `Default` and `Profile *` with a `History` or `Bookmarks` file, display names from `Local State` › `profile.info_cache`), Opera and Opera GX (under `%APPDATA%`, the folder is the profile).
- Firefox: `%APPDATA%\Mozilla\Firefox\profiles.ini` (`Name`, `Path`, `IsRelative`), profiles with `places.sqlite`.
- Each entry `{browser, profile, kind: chromium|firefox, path, id}`; `bicon::exe_for` finds the browser's exe in usual places and `bicon::data_uri` extracts its icon (64 px) as a 32-bit `.ico` data URI.

Run (`imp-run {ids, h, b}`, worker thread → `Ev::Imported`):
- Databases are copied to `%TEMP%\plume-import-<tag>-<pid>` with `-wal`/`-journal` (the browser may be open), read, then deleted (`cleanup` also removes `-shm`).
- `sqlite::query` loads `winsqlite3.dll` (part of Windows; nothing embedded) at call time, opens the copy read-write with a `file:///` URI (so the WAL is merged), returns rows as text.
- Chromium: bookmarks from `Bookmarks` JSON roots `bookmark_bar`, `other`, `synced` (http/https only); favicons from the `Favicons` database (largest bitmap ≤ 64 px, < 20,000 bytes) as PNG data URIs; history `SELECT url, title, visit_count, last_visit_time FROM urls WHERE hidden = 0 ORDER BY last_visit_time DESC LIMIT 2000`, time converted from µs since 1601.
- Firefox: history from `moz_places` (≤ 2000, `last_visit_date` µs), bookmarks from `moz_bookmarks` type 1.
- Errors per profile: `{browser}: {error}` (translated).
- Merge (`Ev::Imported`): bookmarks added if the URL is new; history: new URLs appended, existing ones keep the higher count; sorted by time, truncated to 3000; save, `impDone({b, h, errors})`. The interface keeps its import animation at least 2.4 s during onboarding.

Folders: `Work / Mail` for a Chromium folder in a folder, the folder's title for Firefox; only a name shared by favorites (`d`), kept next to each other by `marks::gather`. `import::sweep` deletes at start the copies a cut import left in `%TEMP%`.

Favorites file (`src/bookfile.rs`, Settings › Import): `bm-export` writes the "Netscape" HTML every browser reads (folders, icons), `bm-import` reads one (http and https only, addresses already there are skipped).

Passwords are imported from CSV only (see [internals-vault.md](internals-vault.md)).

## DevTools panel (`src/devtools.rs`, `src/ui/devtools.js`)

- F12 or Ctrl+Shift+I (`Cmd::Dev`) or menu → `dev_toggle`: needs a tab with a page. `DevTools::open(tab, core, proxy)` subscribes to the CDP events in `EVENTS` (`Runtime.consoleAPICalled`, `Runtime.exceptionThrown`, `Runtime.executionContextsCleared`, `Log.entryAdded`, `Network.requestWillBeSent`, `Network.responseReceived`, `Network.loadingFinished`, `Network.loadingFailed`, `DOM.setChildNodes`, `DOM.documentUpdated`, `Overlay.inspectNodeRequested`, `Page.frameNavigated`) and enables Runtime, Log, Network, DOM, CSS, Overlay, Performance. Nothing is active while closed; `close` removes the subscriptions, turns off inspect mode and disables the domains.
- Interface → Rust: `{c: "dt", m, p, r}`; `DevTools::on_ui` accepts methods starting with an `ALLOWED` prefix (`HeapProfiler.collectGarbage`, `Runtime.`, `DOM.`, `CSS.`, `Overlay.`, `Network.`, `Log.`, `Page.reload`, `Performance.`, `DOMStorage.`, `Emulation.`), else answers `DT.res(r, {error: "not allowed"})`. Results come back as `Ev::Dev(Msg::Res)` → `DT.res(r, json)`; events as `DT.ev(name, json)`, only for the current target tab.
- Height: default 300 px CSS, set by the interface in `h` (`dh`), clamped 0–2000; the page area shrinks (`content_rect`).
- It follows the active tab (`dev_retarget`, `devReset()`); closing the inspected tab closes it. `dt-edge` opens WebView2's own DevTools window for the tab. The interface view's own DevTools exist only in debug builds (Ctrl+Shift+J, `Cmd::UiDev`).
- Uses `CallDevToolsProtocolMethod` on the tab: no remote debugging port is opened.
