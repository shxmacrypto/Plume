# web: internals of browser extensions

Read this when you change how Chrome extensions are downloaded, confirmed, installed, listed, opened (popup, side panel, options) or removed.

Extensions work only when `ext` was on at start (`with_browser_extensions_enabled(ext_on)`; `ext` needs a restart). The store bar offers `ext-enable` (sets `ext`, restarts) when they are off.

## Install from the Chrome Web Store

1. Entry points: the info bar `store` (Plume sets it on `Ev::Url` when `guard::store_page_id` recognises `https://chromewebstore.google.com/detail/…/<id>` or `https://chrome.google.com/webstore/detail/…/<id>`), Settings › Extensions (`ext-install` with a link or id, parsed by `ext::store_id`: first 32-letter run of `a`–`p`), the "Recommended" list `ext::RECOMMENDED` (uBlock Origin Lite, Dark Reader, Bitwarden, SponsorBlock).
2. `App::install_ext`: toast `ext-dl`, worker `ext::fetch(id, extensions_dir)`: `URLDownloadToFileW` of `https://clients2.google.com/service/update2/crx?response=redirect&prodversion=<engine>&acceptformat=crx2,crx3&x=id%3D<id>%26installsource%3Dondemand%26uc` into `%TEMP%\plume-<id>.crx`, read, delete; `ext::unpack`: `crx_zip` skips the CRX2/CRX3 header (or accepts a bare ZIP), unzips into `extensions\<id>.part` beside any installed copy, needs `manifest.json`; `<engine>` is `extupd::engine()`, the major version of the WebView2 of this PC (`<major>.0.9999.0`): the store gives nothing to a version older than what the extension asks for; on error the `.part` folder is removed. An installed copy is never touched before confirmation.
3. `Ev::ExtFetched` → confirmation bar `ext-ok` with the name (`ext::manifest_name`, __MSG_name__ resolved from `_locales/<default_locale>/messages.json`, ≤ 80 chars) and the hosts it will access (`guard::ext_hosts`: `host_permissions`, `permissions` URL patterns, content script `matches`; `<all_urls>` or a `*` host = all sites). The `.part` folder waits in `App::ext_pending` (asking the same extension again reuses it).
4. "Add" (`info` `ext-ok`) → `App::ext_confirm` → `ext::swap_in`: `<id>` (the installed copy, if any) is renamed `<id>.old`, `<id>.part` becomes `<id>` (WebView2 names an unpacked extension after its folder path, so the final path stays `extensions\<id>`), kept in `App::ext_swap` → `AddBrowserExtension(dir)` → `Ev::ExtAdded`: success → `ext::swap_done` (deletes `.old`), failure → `ext::swap_back` (the installed copy comes back as it was) → `meta.json` entry from `ext::manifest_info` (popup, options, side panel path, icon as data URI of the largest icon ≤ 64 px read only inside the extension folder) plus `dir` and `store` (folder name) → toast `extAdded`, `refresh_exts`. Dismissing → `App::ext_drop` deletes the `.part` folder. At start, before WebView2, `ext::recover` deletes `<id>.part` folders and undoes a swap cut short (`<id>.old` back to `<id>`), for store-id folder names only.

## New versions (`src/extupd.rs`)

- WebView2 never updates an unpacked extension. "Check now" (`ext-check`) or, with `extUpd`, once a day (`extupd_tick`, date in `cfg.extUpdAt`): the store is asked with the ids and versions of the extensions whose `store` is a store id (uBOL has its own way).
- A new version is downloaded, its SHA-256 compared with the store's answer, unpacked to `<id>.upd.part`, checked (same extension, newer) then renamed `<id>.next`. `apply_staged` puts it in place at the next start, before WebView2 opens the profile: same path, so same id and settings.
- It asks for more sites or permissions (`wider`): nothing is prepared, Settings shows a button that goes through the usual confirmation (`ext-install`).

## Unzip (`ext::unzip_filter`)

Minimal reader of the central directory (stored and deflate only, `miniz_oxide`). Every read is bounds-checked (error, never a panic). Entries whose path has a component that is not `Normal` (`..`, root, prefix) are skipped. `unzip_only` extracts named files flat (used for FFmpeg). No limit on the inflated size.

## Listing and actions

- `refresh_exts`: `ICoreWebView2Profile7::GetBrowserExtensions` of the interface's profile → `Ev::ExtList` → `ext::adopt` first gives a `meta.json` entry to any reported extension whose name matches the manifest of an unused folder in `extensions\` (lost or unreadable `meta.json`, `ext::load_meta` returns `{}`; `ubol-lite` gets `store = STORE_ID` and `auto` when `ubol.json`'s id matches) → kept only if `meta.json` has the id (WebView2's own built-in components are hidden) and enriched with `icon` `popup` `options` `store` `side` `auto` → `X(...)` and `U().exts` (enabled only).
- An extension of `meta.json` that WebView2 does not have (its own list is in `EBWebView`, which Plume Suite's move file leaves on the old PC): at the first list of a session, `App::exts_missing`. `ext::missing` looks for the last name of its `dir` in this PC's `extensions\` (a plain name, with a `manifest.json`): `Add` → `AddBrowserExtension`, one after the other, switched off if `on` is false; `Known` → WebView2 has that folder already, under another id; `Gone` → no folder, or refused at 3 starts (`tries` in its entry). `App::ext_renamed` then puts the id of this PC in `meta.json`, `ubol.json` and `cfg.pinExt`, or takes the old one out. An extension that is switched off is in WebView2's list: it is not touched. `ext-remove` takes the entry out of `meta.json` first, so a removed one does not come back. `ext::at_home` corrects the `dir` of those WebView2 has. The settings an extension keeps itself (its storage) do not move.
- `ext-toggle` / `ext-remove` → `with_ext` (`Enable` / `Remove` on the matching extension), then `ext-list`. Remove also deletes the folder 2 s later and the `meta.json` entry.
- Pinned toolbar buttons: `cfg.pinExt` (list of ids, set by the interface).

## Extension pages

- Popup: `ext-open` `how: popup` → `open_ext_popup(url, anchor_right)` → `ext_view` 360×520 at the button, then `popup-measure` reads the document's scroll size and resizes (200–800 × 120–600). It closes on `window.close()`, on lost focus (ignored during the first 900 ms), on a second click of its button, on a click in the interface, and when a tab is activated or a panel opens.
- Side panel: `how: side` or the page calling `chrome.sidePanel.open` (shim `SIDE_PANEL_JS`, message `side-open`; page = asked path, else manifest `side_panel.default_path`, else the popup) → `open_side_panel`: 380 px column at the right under the header (`side_r`), hidden while a full overlay is open. `side-tab` moves its page to a tab; `side-close`.
- Options or other pages: opened as a tab (`chrome-extension://<id>/<page>`), always in the normal profile even from a private window.
- `ext_view`: new windows with a size or position are allowed as real WebView2 windows (sign-in, approval); other links open Plume tabs (`Src::Page`).
- Containers: each has its own profile with its own copy of every extension. `cont_exts`, at the first opening of a container in a session, adds those whose `on` in `meta.json` is not false, switches off the others and takes out those removed since the start (`App::ext_gone`). The switch: `Ev::ExtList` keeps the state of the normal profile as `on` in `meta.json`, and `conts_follow` gives a change or a removal to the open containers; the others get it at their next opening. Only ids of Plume's extensions are touched.

## uBlock Origin Lite

Added automatically, with its own folder and rules: [internals-adblock-ubol.md](internals-adblock-ubol.md).
