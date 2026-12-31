# web: internals of tabs, windows, groups, spaces, split, peek, sessions and containers

Read this when you change how tabs are created, placed, activated, closed, moved between windows or spaces, grouped, split, peeked, archived, saved as sessions, or put in containers.

## `Tab` (in `src/main.rs`)

Key fields: `id` (global counter `App::next`, shared by all windows and by popup windows), `view: Option<WebView>` (None = asleep or blank), `url` (`""` = blank tab), `committed` (false for a `window.open` tab until its first document; `shown()` then returns `about:blank`), `nav` (document counter, +1 on each `Loading(true)`, `Tab::new_document`, which also forgets the form, the call and the blocked list of the document before), `private`, `cont` (container, 0 none), `group`, `pinned`, `last` (Instant, for sleep), `lv` (ms, when it was last on screen: set when it is shown and when it leaves, `Tab::left`; for auto-close and split choice), `opener` (tab that opened it by a link, 0 once a document shows), `info` (info bar), `pend_pw`, `focus_url`, `asked`/`bad_cert` (site panel), `audio` (0/1 playing/2 paused after playing), `muted`, `auto_muted`, `pip`, `dirty`, `call`, `ram`, `bl` (blocked hosts, ≤ 300), `tint`.

## Creating (`App::new_tab(url, fg, private)`)

- A private window only makes private tabs, except `chrome-extension://` pages (extensions live in the normal profile).
- Position: after the active tab, never among pinned tabs. Tabs opened behind keep the order they were opened in: `Tab.from` is the tab that was in front, and the next one goes after those with the same `from`.
- Container: `cont_for(url)` = asked (`open_cont`, consumed) › site rule `contSites` › the space's container; never for private tabs.
- Group: a tab opened with a web URL joins the active tab's group.
- Background (`fg` false): the view is built at once, muted if `autoMuteBg`, then `sleep` (hidden; suspended once loaded). Foreground: `activate`.
- `build_view(i)`: `WebViewBuilder` with the shared environment, `with_incognito(private)`, `with_profile_name("plume-c<n>")` for containers, no URL at build time, back/forward swipe, hidden, devtools, page.js as init script, title/load/new-window/ipc handlers, then `hook_tab`, `hook_audio`, `search::hook_menu`, for `https://reading.plume/` the folder mapping and `tools07::hook_reading`, page zoom, container extensions (`cont_exts`), then the configuration script (`add_doc_script`, its id kept in `Tab.cfg_js`), and only then `load_url` (not for `adopt_blank` views). WebView2 may refuse: `no_view` asks again ([internals-engine-recovery.md](internals-engine-recovery.md)), so after `build_view` the tab may have no view yet.

## Activating (`App::activate(i)`)

Closes the extension popup, leaves page fullscreen, ends a split that does not contain the tab, auto-PiP and `sleep` for the previous tab (not in split), `pip_back`, unmute an `auto_muted` tab, builds the view if needed (not for `plume://` pages), memory level Normal, relayout, focus (the address bar for a blank tab), window title, DevTools retarget, push state and history.

`sleep(i)` hides a tab; unless protected (`App::protected`: `sleepList` host, dirty form, call), in PiP or downloading, it sets memory level Low and `TrySuspend` (`suspend`). A page still on its way (`Tab.way`: the number of its navigation, from its start to its end, `Ev::Way`) is only hidden: suspended then, it stayed without a title until its tab was chosen; `loaded_behind` suspends it 2 s after its end. `discard_idle` (every minute) drops the view of tabs idle longer than `sleep` (or `battSleep` on battery saver) minutes; skipped: active, private, DevTools target, protected, PiP, split pair, downloading, playing audio (unless `sleepWl` on and `sleepAudio` off). Freed memory counts in stats (`ram` or 60 MiB estimate).

`activate` hides `tabs[active]`: code that changes `active` first must leave it right, or hide the page itself (`dup` puts the page in front away before it points `active` at the original).

## Address and history

`Ev::Url(id, address, same)` (`add_SourceChanged`, and `add_NavigationCompleted` for a stopped or refused navigation) goes to `App::moved`; `same` = `IsNewDocument` was false. `record_history(id, same)` is called when a document has loaded, and by `moved` for an address changed without a new document (`history.pushState`; not for what follows `#`). Such addresses that follow each other within `STEP_MS` (3 s) are one visit, the last one (`visit`).

## Closing

`close_tab`: unsplit if needed, `clear_if_last`, adds non-private tabs to `closed` (≤ 25), closes DevTools on it, `release_view` (a page with a running download stays hidden and muted in `dl_keep` until the download ends), garbage-collects empty groups, opens a blank tab if it was the last tab of the last window, else closes the window. An entry of `closed` (`Tab::to_reopen`: `{u, t, f, c}`) opens again in its container (`App::open_kept`). `close_window` on the last normal window while InPrivate ones stay keeps its session in `App::kept`: `save` writes it as the first window, `on_quit` puts it in "Last session", until a normal window has a page again. `drop_tabs` does the same for several. A tab opened by a link that only produced a download is closed again and its opener re-activated (`dl_tab_cleanup`).

## Order, pins, groups

`move` reorders and sets the group from the neighbours (both same → that group; else keep if it matches one; else none), then `order_pins` (pinned first, stable). `pin` toggles, ungroups, and puts it at the end of pinned tabs (or just after them). Groups `{id, name, color, col collapsed}`; `regroup` keeps a group contiguous; `gc_groups` deletes groups with no tab in any window.

## Windows and tear-off

`tab-window` removes the tab from this window and queues a `WinReq` with the `Tab` (its view is `reparent`ed, so the page does not reload). Tear-off (`tear`): if another window of the same kind (private or not) has its tab strip under the cursor (`tabs_under_cursor`, top-level window at the cursor skipping transparent, cloaked, minimised ones), `tab_join` moves it there and the interface places it (`tabDropped`); else the new window opens at `tear_pos` (cursor minus `TEAR_GRAB` (70, 18) logical px, kept on the work area). Dragging a window that has only one tab (`drag` with `tab: true`) follows `WM_MOVING`; released over another strip it joins it.

## Spaces (`tabs07.rs`, `WinX`)

Per window: `space` (0 = Main, always present in `spaces_json`), `stash: Vec<(space, tabs, active)>`. `switch_space` hides current tabs (with `spacesUnload` it drops the pages `App::may_unload` allows: not InPrivate, protected, downloading, playing, read aloud or in PiP; `tab-space` too), stashes them, restores the target's. Spaces `{id, name ≤ 30, color, icon, cont}` are global (`plume.json` › `spaces`). Deleting a space moves its tabs and favorites to Main (`marks::to_main`: an address Main already has stays once). Switching spaces off (`spaces_off`, also by the Ultra-light mode or a reset: `cfg_effect_all`) puts every tab of each window back in its bar. Ctrl+Alt+1…9 = `space_nth`.

## Split screen

`Split {a, b, ratio}` in `WinX`. `split_with(other)` (not for `plume://` pages) resumes the other view; `split_toggle` picks the most recently visited other tab or a new blank one. `split_rects` divides `content_rect` with an 8 px gap, ratio clamped 0.15–0.85, vertical unless `splitDir = h`. Clicking into the other page (`Cmd::PageFocus` from that tab) makes it the active tab without unsplitting.

## Peek

`open_peek(url)`: a child view centred over the page (`peek_rect`: `peekSize` % of the content, 48 px bar), same profile as the active tab (private in private windows, else its container). Links clicked inside open real tabs (`Src::Page`, http/https only); script windows are denied. The peek gets `hook_tab` under its own id (like a popup window): ad blocker, Lite, focus mode and Plume's downloads apply; its shortcuts stay the window's. Address changes are pushed with `peekUrl`. `peek-tab` reopens it as a tab.

## Archive, sessions, notes

- `auto_close` (each minute): purges archive entries older than `archiveKeep` days; with `autoClose`, closes non-active tabs (and stashed ones) idle longer than `autoCloseAfter`, except private, split, downloading and, with `autoCloseSkip`, pinned/grouped/protected; entries (`Tab::to_reopen` + `closed`) go to the archive (≤ 2000).
- Sessions: `session_tabs` (never an InPrivate or empty tab, with the container `c`; an import drops `c`: the numbers of another PC mean nothing here), `save_session` (nothing for an empty list; auto ones replace the previous auto), ≤ `sessMax`; `sess-open` restores into a new window and writes back saved notes. Imported sessions and every session opened keep only tabs `tabs07::session_tabs_ok` accepts (http/https, local `file:///X:`, `plume://`, `chrome-extension://`, `about:blank`; never a network share or another scheme).
- Notes: see [data.md](data.md); `note-set` writes to the address the note was opened for (`u`), even when the tab has gone elsewhere; `notes` is `None` while the vault exists and is locked.

## Containers (`priv07.rs`)

Each container is a WebView2 profile `plume-c<n>` (cookies, storage, cache apart, same process). `cont_ok(id)` needs `containers` on and the id in `contList`. A number is never given twice: `priv07::cont_number` starts after `cfg.contTop` (the highest given, raised by `cont-add` and `cont-del`) and skips numbers that still have a profile folder; `cont-del` also frees the spaces tied to it. Extensions are added to a container profile the first time one of its tabs opens in a session (`cont_exts`). `reopen_in` moves a tab to another container by opening a new tab at the same place and closing the old one. `cont-del` returns its tabs to the normal profile (pages rebuilt), and at next start `App::cont_gc` deletes `EBWebView\WV2Profile_plume-c<n>` folders whose id is no longer listed. A `window.open` tab or popup inherits the opener's profile (WebView2 requires it).
