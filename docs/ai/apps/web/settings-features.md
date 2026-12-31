# web: settings registry, part 2 (performance, tabs, navigation, tools)

Read this when you need the key, type, default, effect or code location of a setting in the sections Performance, Tabs, Navigation or Tools.

Same legend as [settings-core.md](settings-core.md). `dm` = [Ultra-light, Full]. Child rows (`p`) only act while their parent switch is on, unless the code reads them alone (noted).

## Performance (`s: perf`)

| Key | Type | Default | Values | Effect | Where |
|---|---|---|---|---|---|
| `sleep` | sel | dm `[3,10]` | minutes, 0 = never | Idle background tabs lose their page (view dropped) after this time | `App::discard_idle` |
| `eco` | sw | dm `[true,false]` (`rs`) | | Chromium flags `--enable-low-end-device-mode --renderer-process-limit=2 --disable-gpu-compositing`; also forced by `--eco` | `main` |
| `ext` | sw | dm `[false,true]` (`rs`) | | Browser extensions enabled in WebView2 (`with_browser_extensions_enabled`) | `main`, `App::refresh_exts`, `ubol::plan` |
| `extUpd` | sw | `false` | | Ask the Chrome Web Store once a day for new versions of the extensions installed from it (marked `net`) | `App::extupd_tick` |
| `ram` | sw | dm `[false,true]` | | Memory badge on tabs; starts the poller thread | `App::poller` |
| `ramShow` | seg | `hover` | `hover`, `always` | When the badge shows | `ui/feat_perf.js` |
| `ramUnit` | seg | `auto` | `auto`, `mb` | Unit (`fmtMem`) | `ui/feat_core.js` |
| `ramEvery` | seg | `5` | 2, 5, 10 s | Poll interval (clamped 1–60, thread sleeps at least 2 s); 2 s while the task manager is open | `App::poller` |
| `taskmgr` | btn | | action `taskmgr` (`free`) | Opens `plume://tasks` | UI |
| `batt` | sw | dm `[true,true]` | | Battery saver | `App::update_power` |
| `battWhen` | seg | `battery` | `battery`, `below` | On battery, or only under `battPct` | same |
| `battPct` | num | `20` | 5–50 step 5 % | Threshold for `below` | same |
| `battSleep` | seg | `2` | 1, 2, 5 min | Replaces `sleep` while the saver is active | `App::discard_idle` |
| `battAnim` | sw | `true` | | Fewer animations on battery | `ui/feat_perf.js` |
| `battIcon` | sw | `true` | | Battery icon in the bar | `ui/feat_perf.js` |
| `sleepWl` | sw | `true` | | Enables the protections below | `App::protected` |
| `sleepList` | list | `[]` | hosts | Never put to sleep (hidden, never suspended); toggled by message `nosleep` | same |
| `sleepAudio` | sw | `true` | | A tab playing audio is not unloaded (read even when `sleepWl` is off: audio protection is on unless `sleepWl` is on and this is false) | `App::discard_idle` |
| `sleepForms` | sw | `true` | | A started, unsent form protects the tab | page.js `form`, `Tab.dirty` |
| `sleepCalls` | sw | `true` | | An open camera/microphone protects the tab | page.js `call`, `Tab.call` |
| `prefetch` | sw | dm `[false,true]` | | Hovered links are preconnected | page.js `pf` |
| `prefetchMode` | seg | `connect` | `connect`, `full` | `full` also adds a speculation-rules prerender | page.js |
| `prefetchDelay` | num | `250` | 150–600 step 50 ms | Hover delay | page.js `pfd` |
| `prefetchSave` | sw | `true` | | Off on battery saver or metered connection | `App::cfg_script`, `perf::metered` |
| `lite` | sw | `true` | | Lite mode per site (rules in `adblock::LITE`) | `App::sync_lite` |
| `liteJs` / `liteImg` / `liteFont` / `liteAutoplay` | sw | `false` each | | Default bits for every site: `LITE_JS`=1, `LITE_IMG`=2, `LITE_FONT`=4, `LITE_AUTO`=8 | `App::sync_lite`, `hook_tab` |
| `liteBadge` | sw | `true` | | Badge in the bar when a site has Lite rules | `ui/feat_perf.js` |
| `liteSites` | special | `{}` | `{host: bits}` | Per-site rules (`lite-set`, `lite-rm`) | `App::lite_set` |
| `stats` | sw | dm `[true,true]` | | Savings statistics in `stats.json` (keys per day: `b` blocked, `f` MB freed, `fb` focus blocks) | `App::stat_add` |
| `statsHome` | sw | `true` | | Card on the new tab page (pushed each minute) | `App::discard_idle`, UI |
| `statsPeriod` | seg | `week` | `today` `week` `all` | Period shown | UI |
| `statsOpen` | btn | | `page:stats` | Opens `plume://stats` | UI |
| `statsReset` | btn | | `stats-reset` (`red`) | Empties `stats.json` | `on_ui` |

## Tabs (`s: tabs`)

| Key | Type | Default | Values | Effect | Where |
|---|---|---|---|---|---|
| `spaces` | sw | dm `[false,true]` | | Workspaces; Ctrl+Alt+1…9 | `tabs07.rs` |
| `spacesBm` | seg | `shared` | `shared`, `separate` | `separate`: a new bookmark gets `sp` and shows only in its space: the star, its bubble, renaming and removing act on that one | `App::bm_space`, `marks::here`, UI `bmShow` |
| `spacesPos` | seg | `top` | `top`, `side` | Where the space switcher is | `ui/feat_tabs.js` |
| `spacesUnload` | sw | `true` | | Leaving a space drops its pages (not one with something to lose: form, call, sound, download…) | `App::switch_space`, `App::may_unload` |
| `pageTabs` | sw | `false` | | Settings, History, Downloads and `plume://` pages open as real tabs | UI `setMode`, `openPage` |
| `autoClose` | sw | `false` | | Close idle tabs into the archive | `App::auto_close` |
| `autoCloseAfter` | seg | `7d` | `12h` `1d` `3d` `7d` `30d` | Idle time (from `lv`: since the tab left the screen) | `ms_of` |
| `autoCloseSkip` | sw | `true` | | Skip pinned, grouped, protected tabs | `App::auto_close` |
| `archiveKeep` | seg | `30` | 7, 30, 90, 0 days | Archive purge (0 = keep). Applied every minute even with `autoClose` off | `App::auto_close` |
| `archiveOpen` | btn | | `page:archive` (`free`) | Opens `plume://archive` | UI |
| `split` | sw | `true` | | Split screen | `App::split_with` |
| `splitDir` | seg | `v` | `v`, `h` | Side by side or stacked; 8 px gap | `App::split_rects` |
| `splitRatio` | num | `50` | 30–70 step 5 % | Initial ratio (dragging clamps 0.15–0.85) | `App::split_with` |
| `splitSync` | sw | `false` | | Synchronised scrolling (`__plume.sync`) | `App::sync_scroll` |
| `splitKey` | key | `Ctrl+Shift+S` | | Toggle shortcut | `App::sync_keys` |
| `tabSearch` | sw | `true` | | Tab search (`ALLTABS`) | `App::sync_keys`, UI |
| `tsClosed` / `tsArchive` / `tsWindows` | sw | `true` | | Include closed tabs, archive, other windows | `App::all_tabs` |
| `tsKey` | key | `Ctrl+Shift+A` | | Shortcut | `App::sync_keys` |
| `peek` | sw | dm `[false,true]` | | Link peek (floating view) | page.js `peek`, `App::open_peek` |
| `peekTrigger` | seg | `shift` | `shift` `alt` `long` (500 ms press) | Trigger | page.js |
| `peekSize` | num | `80` | 50–95 step 5 % (Rust clamps 40–100) | Size of the peek | `App::peek_rect` |
| `peekSites` | list | `[]` | hosts | On these sites every external link opens in the peek | page.js `peekSite` |
| `sessions` | sw | `true` | | Saved sessions | `tabs07.rs` |
| `sessAuto` | sw | `true` | | "Last session" saved at quit (replaces the previous auto one) | `App::on_quit` |
| `sessMax` | num | `20` | 5–50 step 5 | Sessions kept (oldest dropped) | `App::save_session` |
| `sessOpen` | btn | | `page:sessions` | Opens `plume://sessions` | UI |
| `notes` | sw | dm `[false,true]` | | Tab notes | `App::has_note` |
| `notesScope` | seg | `site` | `tab`, `site` | Key `url:<url without #>` or `site:<host>` | `App::note_key` |
| `notesIcon` | sw | `true` | | Note badge on tabs (`nt` in tab state) | `App::has_note` |
| `notesInSess` | sw | `true` | | Notes saved inside sessions and restored | `App::session_tabs` |

## Navigation (`s: nav`)

| Key | Type | Default | Values | Effect | Where |
|---|---|---|---|---|---|
| `palette` | sw | `true` | | Command palette | `App::sync_keys`, `openPalette` |
| `palKey` | key | `Ctrl+K` | | Shortcut (Ctrl+K is also a fixed "focus address bar" key; the custom table is checked first) | `tabs07::custom_accel` |
| `palActions` `palTabs` `palBm` `palHist` `palSet` `palKeys` | sw | `true` each | | Groups shown in the palette | `ui/feat_nav.js` |
| `calc` | sw | `true` | | Calculations in the address bar (Enter copies) | `calcItem` |
| `calcMath` / `calcUnits` | sw | `true` | | Maths, unit conversions | `ui/pure07.js` |
| `calcFx` | sw | `true` (`net`) | | Currency conversion, rates fetched by the interface from api.frankfurter.app (ECB) | `ui/feat_nav.js` |
| `calcFmt` | seg | `auto` | `auto` `fr` `en` | Number format | UI |
| `gestures` | sw | `false` | | Mouse gestures (right button held) | page.js `gest`, `on_page07b` |
| `gestTrail` | sw | `true` | | Draw the trail | page.js |
| `gestSens` | num | `50` | 20–120 step 10 px | Segment length | page.js |
| `gestMap` | special | `{"L":"back","R":"fwd","DR":"close","U":"new","DU":"reload"}` | gesture → `back` `fwd` `close` `new` `reload` `reopen` `top` `bottom` `next` `prev` `none` | Actions; path is at most 4 letters of L R U D | `App::on_page07b` |
| `siteSearch` | sw | `true` | | Tab-to-search keywords for known sites in the address bar | `ui/feat_nav.js` |
| `navBtns` | sw | `true` | | Enables the two below | |
| `navSide` | sw | `true` | | Mouse side buttons; off → page.js blocks buttons 3/4 | page.js `navOff` |
| `navSwipe` | sw | `true` | | Touchpad swipe back/forward (`with_back_forward_navigation_gestures`, for new views) | `App::build_view` |

## Tools (`s: tools`)

| Key | Type | Default | Values | Effect | Where |
|---|---|---|---|---|---|
| `autoPip` | sw | dm `[false,true]` | | Leaving a tab playing video puts it in picture-in-picture | `App::auto_pip` |
| `pipSound` | sw | `true` | | Only when sound plays (`audio == 1`) | same |
| `pipExclude` | list | `[]` | hosts | Never auto-PiP | same |
| `mediaCtl` | sw | `true` | | Media control (audio state pushed, play/pause/next) | `App::on_audio` |
| `mediaBtn` | sw | `true` | | Media button in the bar | UI |
| `muteIcon` | sw | `true` | | Speaker icon on tabs | UI |
| `autoMuteBg` | sw | `false` | | Background tabs open muted, unmuted at first visit | `App::bg_mute` |
| `focus` | sw | `false` | | Focus mode + Pomodoro; off stops a session | `App::focus_start` |
| `focusMin` | num | `25` | 5–120 step 5 min (Rust clamps 1–180) | Focus phase | same |
| `breakMin` | num | `5` | 1–30 min | Break phase | same |
| `focusSites` | list | `youtube.com tiktok.com reddit.com instagram.com x.com` | hosts | Blocked during focus (subdomains too) | `tools07::focus_blocked` |
| `focusSnooze` | sw | `true` | | "5 more minutes" button | `tools07::block_page` |
| `focusSound` | sw | `true` | | Sound at the end of a phase | `ui/feat_tools.js` |
| `focusStart` | btn | | `focus-start` | Starts a session | `App::focus_start` |
| `devQuick` | sw | `true` | | Eyedropper and ruler | UI |
| `dqFmt` | seg | `hex` | `hex` `rgb` `hsl` | Colour format | `App::dq_color` |
| `dqButtons` | sw | `false` | | Buttons in the bar | `ui/feat_tools.js` |
| `qr` | sw | dm `[true,true]` | | QR code of the page (drawn by the interface) | `ui/feat_tools.js` |
| `qrShow` | seg | `hover` | `hover`, `always` | Button visibility | UI |
| `qrSize` | num | `256` | 128–512 step 32 px | QR size | UI |
| `export` | sw | `true` | | Export page as PDF, Markdown or picture (a picture only from the menu, never the default format) | `App::export` |
| `expFmt` | seg | `pdf` | `pdf`, `md` | Default format | same |
| `expImg` | sw | `true` | | Images in Markdown | page.js `mdExport` |
| `expAsk` | sw | `true` | | Save dialog; off → `expDir` or the Downloads folder, free name `title (2).pdf` | `App::export_target` |
| `expDir` | text | `""` | folder | Export folder | same |
| `readLater` | sw | `true` | | Read later (offline copy) | `App::rl_save` |
| `rlImages` | sw | `true` | | Download up to 40 images (< 8 MB each, public hosts only) | `tools07::rl_write` |
| `rlPurge` | seg | `0` | 0, 7, 30, 90 days | Delete articles read longer ago (on list) | `App::rl_list` |
| `rlReader` | sw | `true` | | Open the offline copy (`https://reading.plume/<id>.html`) instead of the original | `App::rl_open` |
| `rlOpen` | btn | | `page:reading-list` | Opens `plume://reading-list` | UI |
