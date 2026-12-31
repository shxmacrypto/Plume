# web: features the user can see

Read this when you need the complete list of what Plume Web does for the person, with the code that does it, its default and its limits; details are in the linked internals files.

Defaults depend on the mode chosen at first start: Ultra-light or Full (`dm` in the registry; tables in [settings-core.md](settings-core.md), [settings-features.md](settings-features.md)).

## Browsing

| Feature | Code | Default, limits |
|---|---|---|
| Tabs: new, close, reopen (25 kept), next/previous, Nth, duplicate, pin, reorder by drag, close others/right, reload | `App::new_tab`, `close_tab`, `on_ui` `move` `pin` `dup`; `ui/app.js` drag | Pinned first; new tab after the active one |
| Tab groups (8 colours, name, collapse) | `grp-*` messages, `regroup`, `gc_groups` | Contiguous; deleted when empty |
| Vertical tabs | setting `tabs = v`, `renderSide` | 240 px, 56 px collapsed (`plume.vtn`) |
| Several windows, drag a tab out to a new window or onto another window's strip | `open_window`, `tab_join`, `tear_pos` | Private and normal windows never mix tabs |
| Address bar: URL or search, local hosts in http, inline completion, suggestions, calculations and conversions (Enter copies), site keyword search with Tab | `src/address.rs`, `ui/app.js` `suggest`, `ui/feat_nav.js`, `ui/pure07.js` | Currency rates online (`calcFx`) |
| 8 search engines + "Plume" (DuckDuckGo in Plume colours) + custom engine; "Add this site's search"; right-click "Search for …" | `src/search.rs`, `ui/feat_search.js` | Google by default |
| Back/forward, reload/stop, zoom 25–500 % remembered for each site, print, translate (Google Translate) | `on_ui` | |
| Bookmarks (star with a bubble to name it, Ctrl+D), favorites bar, start-page tiles added, renamed, moved, removed in place with Undo, folders (one level: open all, rename, take out, remove with Undo), HTML file in and out, per-space bookmarks | `toggle_star`, `src/marks.rs`, `ui/feat_home.js` | `bmbar` off |
| Where an address opens: Ctrl+click or middle click behind, Shift+click in a window, on favorites, history and suggestions; Alt+Enter in the address bar = new tab; tabs opened behind keep their order | `howOf`, `go(u, how)` in `ui/app.js`, `App::open_from`, `Tab.from` | |
| Right click in a text field of the interface: cut, copy, paste…, "Paste and go" in the address bar; "Copy clean link" (without tracking codes) there and on the links of pages | `src/menus.rs` | The line shows only when it has something to do |
| History (3000 entries, all searched, remove, clear), start-page "frequent" (one per site, can be hidden) | `record_history`, `renderHist`, `homeFreqList` | Only committed http(s) non-private pages, those a page opens without a new document included |
| Session restore (tabs asleep), other windows with their spaces and groups | `main` | `restore` on |
| After a crash: tabs back or offered, page and engine started again | `src/recover.rs`, `src/engine.rs` | |
| Internal pages `plume://settings` `passwords` `history` `downloads` `tasks` `stats` `archive` `sessions` `sites` `reading-list`, optionally as tabs | `ui/feat_core.js` `openPage`, `pageTabs` | Panels over the page by default |
| Command palette (actions, tabs, bookmarks, history, settings, shortcuts) | `ui/feat_nav.js` | Ctrl+K |
| Tab search across windows, spaces, closed tabs and archive | `all_tabs`, `ui/feat_tabs.js` | Ctrl+Shift+A |
| Workspaces with name, colour, icon and container | `switch_space` | Full mode |
| Split screen, ratio drag, swap, synced scroll | `split_with` | Ctrl+Shift+S |
| Link peek (Shift/Alt/long press, or always on chosen sites) | `open_peek` | Full mode |
| Sessions save/open/rename/export/import, "Last session" | `save_session` | 20 kept |
| Tab notes (per site or tab, encrypted when a vault exists) | `note-*`, `load_notes` | Full mode |
| Mouse gestures, side buttons, touchpad swipe | page.js `gest`, `navOff`, `navSwipe` | Gestures off |
| Reader mode (F9) with sizes, themes, read aloud | page.js `toggleReader`, `speak` | |
| Forced dark mode per site or everywhere | page.js `apply` | Off |
| Popups opened by a click become tabs or popup windows with a read-only address line; script popups blocked and counted | `new_win`, `popup_window` | |
| Links from other apps and `.html` files open in the running Plume | `defbrowser::hand_off`, `remote_open` | |
| Drag and drop of links/local files onto the tab strip or a blank tab | `ui/app.js` drop, `guard::may_open` | http(s), local `file:///` |

## Privacy and security

| Feature | Code | Default |
|---|---|---|
| Ad and tracker blocker (≈3,600 domains + cosmetic CSS), shield per site with counter | `src/adblock.rs`, page.js `ADS` | On |
| uBlock Origin Lite added once per profile, follows the shield | `src/ubol.rs` | When extensions are on (Full) |
| Tracking prevention level | `apply_profile` | strict (Ultra) / balanced (Full) |
| Privacy report (third parties, permissions, blocked, cookies) | `priv_report` | On |
| InPrivate windows | [internals-private.md](internals-private.md) | |
| Containers, "always open this site in" | `priv07.rs` | Full mode |
| Clear on exit or when a site's last tab closes, keep list | `clear_on_exit`, `clear_if_last` | Off |
| Site panel: connection, permissions (12 kinds), cookies and storage, about | `src/site07.rs` | |
| Secure DNS (4 providers or custom) | `priv07::doh_prefs` | Off, restart |
| Password vault (Argon2id + AES-GCM), auto-lock, fill and save bars, frames, CSV import, audit, generator, breach check (k-anonymity), Windows Hello | [internals-vault.md](internals-vault.md) | Auto-lock 15 min |
| SmartScreen for pages, invalid certificates flagged on the tab | engine, `si_cert` | |

## Performance

Tab sleep and unloading, battery saver, prefetch on hover, Lite mode per site (no JS, images, fonts, autoplay), memory badge per tab, task manager (Shift+Esc) with end process, savings statistics, eco flags: [internals-perf-sleep.md](internals-perf-sleep.md).

## Tools

Picture-in-picture when leaving a playing video, media control and mute per tab, auto-mute of background tabs, focus mode with Pomodoro and soft block page, eyedropper and ruler, QR code of the page (interface only), export to PDF or Markdown, the whole page as a picture (cut at 16,384 points, and said), read later offline, video/audio download (yt-dlp + FFmpeg, MP4 WEBM MKV MOV, MP3 M4A WAV FLAC OPUS OGG, every format): [internals-tools-look.md](internals-tools-look.md), [internals-downloads-media.md](internals-downloads-media.md).

## Appearance

Theme (system/light/dark, follows Plume Suite), accent colour, glass, density, adaptive tint, new tab background (gradient, animated, colour, own picture, picture of the day) with blur and dim, widgets (clock, weather, to-do, frequent sites), per-site CSS and JS, zen mode, fullscreen, high contrast, big targets, focus rings, reduced motion, interface scale, default page zoom, 11 languages.

## Extensions, downloads, import, DevTools

- Chrome extensions from the Web Store with a permission summary before adding, popups, side panels, pinning, options, new versions asked on demand or once a day (`extUpd`, off): [internals-extensions.md](internals-extensions.md).
- Downloads panel and bubble (speed, time left, pause and resume, try again after a failure), Save as, show in folder (Plume FEx if it handles folders): [internals-downloads-media.md](internals-downloads-media.md).
- Import of history, favorites (with icons) from Chrome, Edge, Brave, Vivaldi, Chromium, Opera, Opera GX, Firefox: [internals-import-devtools.md](internals-import-devtools.md).
- Built-in DevTools (console, network, elements, storage, performance) and Edge DevTools: same file.

## First start, default browser, updates

Splash, onboarding (language, name, mode, search engine, import, default browser), weekly default-browser bar, update check and one-click install of Plume Web's update: [internals-install-default-updates.md](internals-install-default-updates.md).
