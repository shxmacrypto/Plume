# Plume Web

The browser of Plume Suite: Rust (wry + tao) on the WebView2 engine that Windows already has. The interface is a
web page of its own (`src/ui/*.js`, English and French in the code, the other languages in `i18n_more.js`).

## Ad blocking

Two blockers work together.

- **Plume's own blocker** (`src/adblock.rs`): about 3,600 domains (`assets/adlist.txt`, from Peter Lowe's list) checked
  on every request of a page, plus cosmetic filters. The shield in the address bar switches it off for one site, and
  its counter shows what this blocker stopped. *Settings › Privacy* switches it off everywhere.
- **uBlock Origin Lite**, by default (`src/ubol.rs`). Plume Web adds it once per profile, in the background after the
  first window shows: for a new profile right after the first-start screen, for people who already use Plume Web at
  the first start after the update. It says so once, in a bar under the address bar.
  - **Where it comes from:** the project's own release on GitHub,
    [uBlockOrigin/uBOL-home](https://github.com/uBlockOrigin/uBOL-home/releases), one version pinned in `ubol.rs`
    with the SHA-256 of its file. Any other file is refused before anything is unpacked. The Chrome Web Store is not
    asked; Plume already talks to github.com for its own updates. Offline, or with a damaged download, it tries again
    later without a word (after 1, 5, 15 minutes, then every hour, and at the next start).
  - **Updates:** WebView2 never updates an extension by itself. When a Plume Web update moves the pin, the copy
    Plume added (only that one, while it is installed, on or off) gets the new version: downloaded and checked in the
    background, swapped in at the next start before WebView2 loads it, with the same id, settings and on/off state.
  - **How to remove it:** *Settings › Extensions*: the switch turns it off, the bin removes it. It never comes back by
    itself, and neither does it for a profile that already had an ad blocker extension or has extensions off
    (Ultra-light mode). The decision is kept in `%LOCALAPPDATA%\Plume\extensions\ubol.json`.
  - **What it does in WebView2:** its default lists (uBlock filters, EasyList, EasyPrivacy, Peter Lowe's list,
    badware and malware lists) block requests through declarativeNetRequest rules. WebView2 asks nobody about an
    extension's permissions: uBlock Origin Lite gets the access to all sites its manifest asks for (in Chrome the
    store asks once), so it starts in its "Optimal" mode, which also hides page elements and runs its fixes in pages.
    Its own settings (*Options* in *Settings › Extensions*) can lower that to "Basic" (requests only).
  - **With the shield:** switching the shield off for a site also pauses uBlock Origin Lite on that site (Plume sends
    it the same message its own window would), and switching it back on gives it its default level again. Sites
    already allowed in the shield when it arrives are paused in it too. uBlock Origin Lite's own window does not know
    which site Plume shows (WebView2 gives extensions no tab for Plume's pages): use the shield. When both blockers know
    an address, uBlock Origin Lite stops it first, so the shield's counter (Plume's blocker only) shows less: the
    privacy report under the shield says so.
  - **InPrivate windows and containers:** as every extension in Plume Web. Extensions live in the normal profile:
    uBlock Origin Lite does not run in InPrivate windows (Plume's own blocker does). A container gets the extensions
    the first time one of its tabs opens in a session, so a container opened before uBlock Origin Lite arrived gets it
    at its next opening; the shield's per-site pause reaches the copy of the normal profile only.
  - **Licence:** uBlock Origin Lite is GPL-3.0, by Raymond Hill and contributors. It is not part of Plume (MIT) or of
    PlumeSetup.exe: it is downloaded from its own release, where its source and licence are.

## New versions of the other extensions

*Settings › Extensions › Check now*, or once a day when *Check every day* is on (off by default): Plume Web
asks the Chrome Web Store (`clients2.google.com`, the address extensions are installed from) with the ids and versions
of the extensions you installed from it, and nothing else. A new version is checked against the hash the store gives,
then takes its place at the next start, with the same id, settings and on/off state. One that asks for more than the
installed one is never put in place without you (`src/extupd.rs`).

## When something stops

A page, the interface or the whole WebView2 engine that stops is started again, with the tabs. After a crash or a power
cut the tabs come back, or are offered when *Restore tabs on startup* is off. A `plume.json` that cannot be read is never written
over: a damaged one is set aside and the copy (`plume.bak`) is used (`src/engine.rs`, `recover.rs`, `store.rs`).

## Data and test switches

Everything is in `%LOCALAPPDATA%\Plume` (`plume.json`, `extensions\`, `EBWebView\`). Tests run Plume on a throwaway
`LOCALAPPDATA` and `APPDATA`, with `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS` for the debug port (127.0.0.1) and
`--host-resolver-rules` so that no name resolves outside the PC, and `PLUME_UPDATE_FEED` for a local update server.

Test builds only (`cargo build -p plume --release --features test-hook`): `PLUME_UBOL_URL` (a `http://127.0.0.1:<port>/`
address), `PLUME_UBOL_SHA`, `PLUME_UBOL_VER` and `PLUME_UBOL_RETRY_S` replace the pinned uBlock Origin Lite release, `PLUME_EXT_STORE_URL`
(same kind of address) the Chrome Web Store asked for new versions.

## Tests

- `tests/health_e2e.py <test plume.exe> [letters]`: processes of its own engine ended, damaged and held files, an engine
  that refuses to start, zoom per site, paused downloads, folders of favorites, extension updates from a fake store.
- `cargo test -p plume`, and `node --test apps/web/tests` for the interface.
- `tests/security/*.py`: the security checks in a real window (`python e2e.py <plume.exe> <label>`, and the frames and
  private ones).
- `tests/ubol_e2e.py <test plume.exe> [scenarios] [--real <uBOLite.chromium.zip>] [--base <1.9.0 plume.exe>]`:
  uBlock Origin Lite by default, end to end, with a fake release on 127.0.0.1 (new and existing profiles, removed,
  switched off, already there, extensions off, offline, damaged file, two windows, update, data brought from another PC, start
  time, screenshots), and with the real file on local pages (what it blocks, the shield, InPrivate).
