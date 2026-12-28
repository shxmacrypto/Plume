# web: internals of performance, tab sleep, battery saver, memory and task manager

Read this when you change engine flags, how tabs are hidden, suspended or unloaded, the battery and metered-connection logic, memory measurement, the task manager or the savings statistics.

## Engine flags (`main`)

Always: `--disable-features=msWebOOUI,msPdfOOUI,msEdgeTranslate,Translate,MediaRouter,OptimizationHints,SpareRendererForSitePerProcess,AutofillServerCommunication,InterestFeedContentSuggestions --renderer-process-limit=3 --process-per-site --disable-background-networking --disable-component-update --disable-sync --disable-breakpad --disable-domain-reliability --no-pings --disable-default-apps --allow-insecure-localhost`. SmartScreen is kept on (wry's default disables `msSmartScreenProtection`; Plume's flag list replaces it). With `eco` or `--eco`: `--enable-low-end-device-mode --renderer-process-limit=2 --disable-gpu-compositing`. One `WebContext` (data dir) and one environment for all windows; new windows reuse `App::env`.

## Three levels of rest for a background tab

1. Hidden + suspended (`App::sleep`, on every tab switch): `set_visible(false)`, `MemoryUsageLevel::Low`, `ICoreWebView2_3::TrySuspend`. Protected tabs (`sleepList`, dirty form, call), PiP and downloading tabs are only hidden.
2. Unloaded (`App::discard_idle`, every minute): view dropped (`view = None`, 0 MB; the tab keeps URL, title, favicon and reloads when activated). See the skip list in [internals-tabs.md](internals-tabs.md). `tab-unload` from the task manager does it at once.
3. Archived (`auto_close`, optional): the tab is closed into `archive.json`.

`Ev::Active` (window activation) sets the active view to Normal or Low memory. Restored session tabs start unloaded except the active one. Leaving a space with `spacesUnload` unloads its tabs, except those `App::may_unload` protects (InPrivate, form, call, sound, read aloud, PiP, download).

## Battery and metered connection (`App::update_power`, `src/perf.rs`)

`perf::power()` (`GetSystemPowerStatus`: on battery = AC 0 and a battery present; percent or 255). Saver active = `batt` and on battery and (`battWhen` ≠ `below` or percent ≤ `battPct`). `perf::metered()` (`GetNetworkConnectivityHint`: fixed/variable cost or over limit) counts only when `prefetch` and `prefetchSave`. Re-evaluated on `WM_POWERBROADCAST`, each minute and on `batt*` changes; a change pushes page config (prefetch off) and state. On saver, `battSleep` replaces `sleep`.

## Memory and CPU (`App::poller`, `poll_procs`, `on_procs`)

- Poller thread only while `ram` is on (`ramEvery` s, clamped 1–60) or the task manager is open (2 s); it sleeps first (WebView2 crashes if asked for processes while starting) and ends when `RAM_EVERY` is 0. No reading while every window is minimized and the task manager is closed.
- `ICoreWebView2Environment13::GetProcessExtendedInfos`: pid, kind, and for renderers only (others crash WebView2) the frame ids and sources. Tabs are matched by their main frame id (`main_frame`, `ICoreWebView2_20::FrameId`).
- `perf::stat(pid)`: private bytes (`K32GetProcessMemoryInfo`) and CPU time (`GetProcessTimes`); CPU % = delta / elapsed / cores. Plume's own process is listed first as `plume`.
- Result: `RAM({tabs: {id: [bytes, shared_by_several_tabs]}, procs: [{pid, kind, mem, cpu, tabs, titles, ext, ui}]})` to all windows; `Tab.ram` updated.
- Task manager page `plume://tasks` (Shift+Esc): end process allowed only for `renderer` or `utility` kinds that do not host the interface (`proc-end` → `perf::kill`).

## Statistics (`stats`)

`stat_add(k, n)` per local day in `stats.json`: `b` blocked requests/windows, `f` MB freed by unloading, `fb` focus blocks. Pushed with `STATS` to the new tab card each minute when `statsHome`, and to `plume://stats`.

## Other costs avoided

- UI and page scripts are kept deflated in the exe and unpacked once (`unpacked`).
- The event loop uses `ControlFlow::Wait` (no polling).
- Ad list lookups are suffix walks in a `HashSet`; Lite rules are `None` when off.
- page.js installs listeners only for enabled features.
