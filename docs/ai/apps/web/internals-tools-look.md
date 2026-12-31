# web: internals of the tools (PiP, media, focus, eyedropper, export, read later) and appearance features

Read this when you change auto picture-in-picture, media control, focus mode, the eyedropper and ruler, PDF/Markdown/picture export, read later, the reader, the new tab page (background, widgets), per-site CSS/JS, zen mode or fullscreen.

## Picture-in-picture and media (`tools07.rs`)

- `auto_pip(i)` on leaving a tab (not for the other half of a split screen, still shown): needs `autoPip`, http(s), host not in `pipExclude` (subdomains too), and with `pipSound` the tab must be playing (`audio == 1`). Sets `pip = true` (never suspended), then `eval_gesture` (CDP `Runtime.evaluate` with `userGesture: true`, no debug port) of `__plume.pipAuto(sound)`; `pip` reset if it answers anything but `on`. `pip_back` exits PiP when the tab is shown again. The page reports `pip {on: false}`.
- `hook_audio`: `add_IsDocumentPlayingAudioChanged` → `Ev::Audio` → `on_audio`: `audio` 1 playing, 2 paused after playing (cleared on host change), 0 none. `mute` → `ICoreWebView2_8::SetIsMuted`. `media-act` → `__plume.mediaCtl`.

## Focus mode (`tools07.rs`)

`focus_start(phase)`: minutes from `focusMin`/`breakMin` (clamped 1–180); `FOCUS` (global `RwLock`, read by `NavigationStarting` outside `App`) holds the blocked `sites` during a focus phase and snoozes; a timer thread fires `focus_next` (generation `focus_gen` ignores old timers), which alternates focus/break and calls `focusEnd(next)`. Open tabs on blocked sites get the block page at once. `focus_blocked(host)`: host or subdomain of a listed site (www and port ignored) unless snoozed. Navigation to a blocked http(s) site is cancelled → `focus_block`: `NavigateToString(block_page(...))`, `focus_url` keeps the site address for the bar, stats `fb`. Block page buttons: "5 more minutes" (`focusSnooze`, 5 min per host, reloads the site), "Go back" (history back or `focus-close`). The page itself reloads the site when the end time passes.

## Eyedropper and ruler

WebView2 cancels the system `EyeDropper`, so `dq_color` takes `CapturePreview` (PNG, via `SHCreateMemStream`) of the active http(s) page, asks the page (`asks.ask(tab, "dq")`) and calls `__plume.pickColor(base64, dqFmt, tips)`: the capture is drawn over the page in a closed shadow root with a 15×15 magnifier; a click copies the colour (`hex`/`rgb`/`hsl`) and posts `dq-picked` → `dqColor(v, copied)`. `dq-ruler` → `__plume.ruler(tips)`: drag to measure in CSS px, Esc or right click quits.

## Export (`export`)

PDF: `ICoreWebView2_7::PrintToPdf` to `export_target` (Save dialog with `expAsk`, else `expDir` or the Downloads folder of Windows (`media::downloads_dir`), free name via `free_path`; name from the title by `file_name`: forbidden chars to spaces, ≤ 80 chars, default `page`) → `expDone({ok, path})`. Markdown: `asks.ask(tab, "md")`, page `mdExport(expImg)` builds Markdown from `safeArticle()` (allowed tags only, http(s) links and images) with `# title` and `<url>` → `md-out` → written.

Picture (`png`, `export_png`): the whole page, not only what is on screen. The late pictures are asked for first (`LAZY_JS`), then `Page.getLayoutMetrics` and `Page.captureScreenshot` with `captureBeyondViewport`; the file is decoded and written on a thread → `expDone({ok, path, cut})`. Chromium draws nothing larger than 16,384 points of the screen on a side (`PICTURE_MAX`, `picture_size`): a longer page is cut there and `cut` makes the message say so.

## Read later

`rl-save` → `asks.ask(tab, "rl")` → page `rlExtract()` (sanitised article HTML with image placeholders `__PLUME_IMG_<n>__`, image URLs, excerpt 240 chars, word count, lang) → `rl-data` → `rl_save`: `readLater` on, HTML ≤ 4 MiB, the tab's own http(s) URL, not already saved; index entry inserted in `reading.json`, then a thread `rl_write`: every placeholder gets its address (`rl_images`), the first 40 images downloaded when `rlImages` (public hosts only, < 8 MiB, type sniffed png/gif/webp/svg/jpg) into `reading\<id>\`, the article HTML cleaned by `tools07::rl_clean` (a tag-by-tag pass that reads tag names and quoted attributes as the browser does: `form` `meta` `base` `iframe` `object` `embed` `link` `script` removed, script content too, comments and declarations removed, every `<` that does not open a kept tag escaped), page `reading\<id>.html` with `RL_CSP` (`default-src 'none'; img-src 'self' data: https: http:; style-src 'unsafe-inline'; form-action 'none'; base-uri 'none'`) and `READER_CSS`. Article pages are served by Plume (`tools07::hook_reading`: `add_WebResourceRequested` on `https://reading.plume/<digits>.html` documents, `rl_page`), cleaned again and with `RL_CSP` as a header, so pages saved by older versions get the same rules; images still come from the folder mapping. Opening uses `https://reading.plume/<id>.html` (virtual host) when `rlReader` and the file exists, else the original URL. A save that failed leaves the list (it can be tried again). `rl-read` marks read time; `rlPurge` deletes read articles older than N days when the list loads.

## Reader and read aloud (page.js)

`App::reader` sends size, theme, language, rate and translated button labels; page.js finds the article (`article`: `article`, `[itemprop=articleBody]`, `main`, `[role=main]`, else the parent with most paragraph text), cleans it (`clean`: removes scripts, media, forms, nav, junk classes, attributes except `src` `href` `alt` `srcset`) and shows it in a closed shadow root; A−/A+ (14–34), theme light/sepia/dark, Listen, Escape closes. `speak(rate)` uses `speechSynthesis` (stop if speaking).

## New tab page (`look07.rs`, `ui/feat_look.js`)

- Background `ntpBg`: `image` served by `plume://ui/ntp/image` (`ntp_file`, mime from extension); `daily` = Bing picture of the day (`daily_image`: market from `bing_market` for the language, else `en-US`; image ≥ 2000 bytes; credit and https link kept), checked at start and each minute (`daily_check`: once per local day, retry after 30 min on failure). `ntp_v` changes to bust the cache.
- Layout, favorites and frequent sites: [ui.md](ui.md). Clock, date and weather are in the greeting, `todo` comes before the favorites unless it is after `freq` in the setting.
- Widgets: `clock`, `weather` (`wx_get`: Open-Meteo geocoding then forecast, Celsius or `&temperature_unit=fahrenheit`, cached 30 min per city|unit|language, errors `city`/`net`), `todo` (`todo.json`, ≤ 50 items of ≤ 200 chars), `freq` (most visited hosts).

## Per-site CSS and JS (`customCss`)

`custom.json` `{host: {css, js, on}}` (host keys apply to subdomains; the nearest one wins, entries switched off are skipped). CSS reaches pages through the page config (one host's at a time, applied as an adopted stylesheet). JS (`ccMode = cssjs`): page.js posts `cc-js` when ready (once per page), Rust runs the host's JS wrapped in `try{…}catch` with `eval_tab` (not subject to the site's CSP); never in private tabs. Export/import as JSON (`cc-export`, `cc-import`, host keys normalised by `host_of`, 100,000 chars per field).

## Zen and fullscreen (`look07.rs`)

`top_h`: 0 in page fullscreen, `ZEN_STRIP` (4 px) in zen, else the header height. `toggle_zen` (needs `zen` ≠ `off`), F11 `toggle_fullscreen` (borderless; with `zen = fullscreen` zen follows). A page entering fullscreen (`add_ContainsFullScreenElementChanged`) makes the window fullscreen too, restored on exit or tab switch (`leave_page_fs`, `fs_before` remembers F11).

## Adaptive tint

page.js picks `meta[name=theme-color]` (matching `media`), else the background at the top centre, else the body's; re-checked when theme-color tags change and at load; `tint` → `css_color` → `Tab.tint` → `U().tint`.
