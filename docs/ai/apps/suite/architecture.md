# suite: architecture

Read this when you need the start-up order, which thread does what, how background results reach the window, and the
state the hub keeps.

Program `plume-suite.exe`, crate `plume-suite` (`apps/suite`), one native window drawn with Direct2D/DirectWrite
through `plume-ui` (`Window`, `Canvas`, `Handler`). Window mark `PlumeSuiteWindow` (`MARK`; tests:
`PlumeSuiteWindow-<PLUME_SUITE_TEST_PORT>`). `#![windows_subsystem = "windows"]` in release builds.

## Start (`src/main.rs` `main`)

1. Arguments lower-cased. `--register [--desktop]` / `--unregister`: COM initialised, `apps::register` /
   `apps::unregister`, exit (0, or 1 when registration failed). No window.
2. `Start { updated: --updated, update_now: --update-now, found: None }`; `theme()`.
3. `--startup`: COM, `startup::run(theme.dark)` (may wait minutes, see [internals-startup.md](internals-startup.md)).
   `Err(Quiet)`: `splash::wait()`, exit with the code. `Ok(found)`: `start.found`.
4. Unless a test port is set, `launch::start` checks for another copy. At startup it leaves that copy alone. An ordinary launch passes its arguments joined by spaces to the running window
   (it comes to the front; `--update-now` starts its update).
5. Not at start-up: `splash::open(Open | AfterUpdate)` (the feather thread).
6. `apps::tidy()` (old programs, downloaded installers).
7. Per-monitor DPI v2, `OleInitialize`, `Gfx::new()` (Direct2D; panics "Direct2D" on failure), strings
   (`i18n::strings(i18n::french())`).
8. `window::create`: title "Plume Suite", size 1160×800 (at start-up `NEWS_SIZE` 1000×760 centred on the work area,
   never larger than it), min 560×560, not activated at start-up or with `PLUME_SUITE_NOACTIVATE`. Inside creation:
   `splash::hold(hwnd)` (cloaked while the feather plays), `startup::behind_current` at start-up, then
   `ui::Hub::new`.
9. `splash::ready()`, `win.mark(mark())`, at start-up `startup::flash`, test hook start (feature `test-hook`),
   `window::run()` (message loop), then `apps::relaunch()` (only when an update or a go-back asked for it).

## `Hub::new` (`src/ui.rs`)

Reads `welcome::traces()` first (before `startup::sync` can change state), builds the state (`upd` = Checking or Dev,
`lang_choice` from `Suite\settings.json`, `startup_on = startup::sync()`, `can_startup`, `pages::all()`), then
`refresh()` (installed apps, default-app states, versions), `resume_tools()`, `stale_check()`, the welcome screen if
first launch, then: found at start-up → `show_found`; `--updated` → `Upd::Done` + what's new now; otherwise
`after_update(false)` and `check()`.

## State (`struct Hub`)

Window and drawing: `win`, `gfx`, `theme`, `s` (`&'static Strings`), `hits: Hits<Id>`, `hover`, `pressed`, `scroll`,
`content_h`, `view`, `cards` (top/bottom of each app for `reveal`), `toast`; search: `query`,
`finding`, `find_shown`, `find_rect`.
Apps: `installed[COUNT]`, `busy: Option<(index, install)>`, `defaults[COUNT]`, `defaulting`, `explain`, `confirm`,
`fetches[COUNT]` (tools), `versions` (`versions::State`), `stale` (`stale::Status`), `queue` (installs waiting),
`updates`, `fresh` (just installed: still shown where Install was), `menu`, `menu_anchor`, `menu_at`,
`menu_lines_now`, `opened`, `settings_link`.
Updates: `upd: Upd`, `update_when_found`.
What's new: `screen: Option<Screen>`, `news: Option<News>`, `news_gen`, `news_wanted`, `offered`, `from_startup`,
`slide_rect`, `video`, `video_sound`, `video_number`.
Tabs and pages: `tab: Tab` (Apps, Today, Settings), `sub` (0..3), `pages: [Option<Box<dyn Page>>; 5]`, `scrolls[3]`,
`asking: Option<Ask>`, `lang_open`, `lang_choice`, `startup_on`, `can_startup`, `welcome`, `report`, `report_log`.

## Threads

| Thread | Started by | Owns / does |
|---|---|---|
| window (main) | `main` | all state, painting, events |
| feather | `splash::open` | its own windows and Direct2D; talks through the `SHARED` mutex; plus a watchdog thread |
| check | `Hub::check` | `latest_tag`, `apps.json` |
| installer runs | `run`, `update_apps`, `update_app`, `set_default`, Repair actions | holds `apps::InstallerTurn` until done |
| tools | `fetch_tools`, `resume_tools` | the app's `--install-tools` child, reads its stdout |
| news | `load_news`, video download | `news::load` (COM multithreaded), `news::fetch_video` |
| pages | Autostart, Repair, Moving, Today | scans, checks, save/restore/undo, Today polling |
| stale restart, kept-installer listing, report send | `stale_restart`, `versions_refresh`, report.rs | |

Results come back with `win.sender().send(move |h, cx| …)`: the closure runs on the window thread, downcasts
`h.as_any()` to `Hub`, changes state and calls `cx.repaint()`. Pages use `pages::later::<T>(sender, k, f)`, which
takes the page out of its slot (`with_page`) for the call. A stale answer is ignored by generation numbers
(`news_gen`, `video_number`, report `SEND_GEN`).

Mutual exclusion of installers: `apps::installer_turn()` (atomic) plus `Hub::installing()`; UI buttons are disabled
while any runs.

## Events (`Handler::event`)

Order: the what's new screen (`screen_event`, which first gives the video its mouse and keys), the welcome screen
(Enter/Esc), the report dialog (Esc, text edits, wheel), the page of the tab (`Page::event`, unless a dialog or the
language list is open), then the window's own: mouse hit-testing (`hits.at`), click = press and release on the same
`Id` → `act(id)`, wheel (72 px per notch), keys, timers (`TOAST_TIMER` 1, `NEWS_TIMER` 2, `VIDEO_TIMER` 3,
`report::SEND_TIMER` 9), `Opened(text)` (second launch), `Close` (at start-up with an unanswered new version:
postpone), `SystemTheme`.

## Shutdown

Closing the window ends `window::run`; there is no saved window state. Threads are detached; a tools child started with
`--hub` stops when its stdin closes. After a successful update or a go-back, the window closes itself and, once its loop
has ended, `main` starts the installed `plume-suite.exe` again (`apps::relaunch`).
