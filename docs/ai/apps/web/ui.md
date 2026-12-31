# web: interface (document, panels, menus, shortcuts, drag and drop, layout over pages)

Read this when you change the interface page (`src/ui/*`), a panel, menu, info bar, keyboard shortcut or drag and drop, or how the interface is layered over web pages.

## One document

`build.rs` concatenates, in order: `style.css`, `style07.css`, `search.css`, `body.html`, `const SCHEMA=` + `settings.json`, `i18n.js`, `i18n07.js`, `i18n_more.js`, `app.js`, `settings.js`, `pure07.js`, `feat_core.js`, `feat_perf.js`, `feat_tabs.js`, `feat_nav.js`, `feat_priv.js`, `feat_site.js`, `feat_look.js`, `feat_tools.js`, `feat_home.js`, `search_pure.js`, `feat_search.js`, `devtools.js`, `boot.js`. One global scope: names must be unique across files; later files wrap earlier functions (`setMode`, `suggest`, `pageClicked`, `panelHook`, `openPop`). Texts: `TXT.en`/`TXT.fr` objects, `t(key, values)`; other languages generated in `i18n_more.js`.

`body.html`: `#hdr` (resize grips `.rz`, `#top` with `#brand`, `#tabs`, `#new`, `#spacer`, caption buttons min/max/close drawn with Segoe MDL2 glyphs; `#bar` with `#back` `#fwd` `#reload`, `#omni` containing `#shield` (+ `#blk` counter), `#siteBtn`, `#q`, `#mediaBtn`, `#readerBtn`, `#star`, `#prog`; `#pinx` pinned extensions, `#extBtn`, `#dlBtn`, `#menuBtn`; `#info` bar; `#bmb` favorites bar), `#side` (vertical tabs `#vlist`, `#vnew`, `#vcol`), `#sidep` (side panel header), `#ov` (panels), `#sug` (suggestions), `#dt` (DevTools), `#toast`, `#onb` (onboarding), `#splash`.

## State and modes

`S` = last `U()` state; `C()` = `S.cfg`. `mode` ∈ `null`, `omni` (typing), `menu`, `ext`, `ctx` (tab/group context menu), `unlock`, `media`, `hist`, `dl`, `set`, `pg` (internal page), `pop` (small anchored panel: Lite, QR, timer, downloads bubble, site panel, privacy report), `modal` (palette, tab search). `setMode` sends `ov` when a panel opens or closes; `sendOvr` sends `ovr` with `full` (big panels, blank tab, splash/onboarding) or the rectangles of `#ov .card` and `#sug .card`, so Rust shows the interface only there (no flicker of the page). `ovSet(html, key)` does not replace a panel's HTML while a mouse button is held on it (1.5 s), nor when only the start page under a menu or dialog changed (`key` = the HTML of the card alone); when it does replace it, it keeps the keyboard focus (`focOf`, `focBack`: same data attributes), the text typed in a field with an `id`, and slides switches and choices from their old place (`ctlShot`, `ctlMove`). `setHtml` does the same for the bars.

Messages: `toast(key, values, {label, run})` shows a line at the bottom, 3.2 s, or 7 s with a button (also Ctrl+Z). Over a web page the interface is behind the page, so `tipSend` sends the message's rectangle (`tip`) and Rust brings only that shape in front.

## Panels and menus

- Start page (blank tab, `feat_home.js`): one column (`.hcol`; its width and the tiles per row are computed again by `homeCols`, keep both the same). Header with logo, greeting (`name`), date, clock and weather; search field (mirrors what is typed in the address bar); to-do list; favorites tiles with "Add a site"; one row of frequent sites (not in private tabs, not those already favorites or in `freqHide`); `FX.home` cards (stats). A tile's menu (⋯, right click, Menu key; also right click on the favorites bar): new tab, edit, move, remove, or for a frequent site add to favorites, hide. Drag reorders favorites; a frequent site dropped on them joins them. Removing and hiding show a message with Undo.
- Main menu (⋯): update row, new tab/window/private, reopen; bookmark, module rows near it (`FX.menuTop`: read later), reader, translate, media download, ad blocker on site, dark on site; history, downloads, passwords, extensions; zoom −/%/+ and full screen, print, "More tools" (opens in place, remembered in `plume.menuMore`: read aloud, module rows `FX.menu`, favorites bar, DevTools); settings; footer "N tabs asleep · Eco".
- Tab context menu: new tab to the right, pin, reload, duplicate, move to new window, new group, move to group, remove from group, module rows (`FX.ctx`: container, space, split, note…), close others/right, close. Group menu: name, colour, ungroup, close group.
- Extensions menu: open popup, open in side panel, pin.
- Info bar `#info` (one at a time): tab bars from Rust (`save`, `unlock`, `choose`, `gen`, `site`, `ext-ok`, `store`) or, when none, the update bar, the uBOL note, the default-browser bar.
- Star: a click adds the page and opens a bubble to name it or remove it (`favBubble`); Ctrl+D and the menu toggle, with a message and Undo when removed (`starDone`).
- Settings (`settings.js`): side navigation `SECS` = general, look, a11y, privacy, perf, tabs, nav, pw, ext, import, tools, about; search box across all rows (every word must match, any case or accent, matches in `<mark>`, a section title opens the section); options of a feature that is off, or that need another choice (`REG_WHEN`), are not shown on the page but the search finds them; hand-written rows (`ui:0`) plus registry rows (`reg(section)`); per-section and global reset with a second-click confirmation; vault (create, unlock, list with reveal/copy/delete, add, CSV import, reset), extensions (list, store link, recommended), import.
- History, Downloads: full pages ("Clear history" needs a second click, label `p.clearConfirm`, like the settings' clear and reset buttons); a download row has speed and time left while it runs, "Try again" when a link's download failed, × to remove it from the list; downloads bubble under `#dlBtn` (last 4) opens by itself when a download starts and closes after 3.5 s (8 s while running) unless hovered.
- Media panel, unlock dialog (Windows Hello button, asked automatically when set up), onboarding (steps: language + name, mode, search engine, import with animation, default browser), welcome splash.

## Keyboard (Rust, `accel` and `tabs07::custom_accel`, on the interface and on every page)

Handled in `add_AcceleratorKeyPressed` before the page: Ctrl+T new tab, Ctrl+N new window, Ctrl+Shift+N private window, Ctrl+W / Ctrl+F4 close, Ctrl+Shift+T reopen, Ctrl+Tab / Ctrl+PgDn next, Ctrl+Shift+Tab / Ctrl+PgUp previous, Ctrl+1…8 tab N, Ctrl+9 last, Ctrl+L / Ctrl+K / Ctrl+E / F6 / Alt+D address bar, Ctrl+D bookmark, Ctrl+Shift+B favorites bar, Ctrl+H history, Ctrl+J downloads, F9 reader, F11 fullscreen, Shift+Esc task manager, F12 / Ctrl+Shift+I DevTools, Ctrl+Alt+1…9 space N, Ctrl+Shift+J interface DevTools (debug builds). Custom combos from `palKey`, `tsKey`, `splitKey`, `zenKey` (parsed by `parse_combo`: Ctrl/Control, Shift/Maj, Alt, a letter, F1–F24, Escape, Space, Enter, Tab, arrows) are checked first, so Ctrl+K opens the palette when it is on.

In the interface: Escape closes the open panel and, when it was opened with the keyboard, gives the focus back to its button (`closeBack`); Tab stays inside menus and dialogs (`CARDS`); arrows, Home, End and first letters move in menus, arrows change a choice (`role=radio`, one Tab stop per group); tab lists: arrows, Enter/Space activates, Delete closes; start page tiles: one Tab stop per grid, arrows, Ctrl+←/→ moves, F2 edits, Delete removes or hides; in the address bar Up/Down choose a suggestion, Enter goes, Escape leaves; Tab enters a site keyword search.

## Mouse and drag

- Drag the empty header, tab strip gap, bar, favorites bar, brand or info bar: `drag` (double click: maximize). Grips on top edges: `resize`.
- Tabs: click activates; drag reorders (others slide), dragging 32 px (`TEAR`) out of the strip tears it off (`tab-window` with `tear`), over another window's strip shows an insertion marker (`tab-over`, `tabOver`), alone in its window the whole window moves; middle click closes; right click menu. Group chip click collapses.
- Links or files dropped from outside: on the tab strip → new tab (`open` with `drop`), on a blank tab's start page → that tab (`go` with `drop`). Only `http(s)://` or `file:///` text is taken; Rust checks again.
- Favorites, history rows, suggestions: `howOf(e)` = Ctrl or middle click behind, Ctrl+Shift in front, Shift in a new window; Alt+Enter in the address bar opens a tab in front.

## Layering over pages

The interface is a separate WebView2 child above or below the page views (`apply_ui_region`, `relayout` in [architecture.md](architecture.md)). Heights sent to Rust by `sendH` (`h`: header height via `ResizeObserver`, side width, DevTools height). When a panel opens over a page, the interface host window is raised and clipped to a region; clicks on the page while a small menu is open arrive as `Cmd::PageFocus` → `pageClicked()` closes it.

## Animations

Splash fade (≥ 850 ms after the first state, 3 s safety), welcome splash (3.8 s), tab pop-in, drop settle, panel entry (not replayed on updates: class `again`), import flow animation (≥ 2.4 s), counters (`countUp`, 900 ms), progress ring on the download button. Reduced with `motion` (class `rm`) and on battery with `battAnim`.
