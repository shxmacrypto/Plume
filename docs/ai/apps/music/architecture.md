# music: architecture (start, threads, state, message flow, shutdown)

Read this when you need how Plume Music fits together: what starts in which order, which thread owns what, how results come back to the window, and what happens at close.

## Start-up (`main.rs` → `ui::App::new`)

1. Arguments: `plume_defaults::switch` (register/unregister defaults, exit), `yt::command` (`--install-tools`, exit).
2. Single instance: an existing `PlumeMusicWindow` gets the arguments (`send_text`) and this process exits (not in tests).
3. DPI awareness per monitor v2, `OleInitialize`, COM STA on the window thread. `plume_ui::look::own_glass()` (the app draws its own Liquid glass).
4. `Gfx` (Direct2D), window 1240 × 760, minimum 860 × 600, dark per `plume_ui::look::dark("system")`, activation unless `PLUME_MUSIC_NOACTIVATE`. `win.mark(MARK)`.
5. `App::new`: `Library::load`, `Settings::load` (glass settled from Plume Suite), `i18n::set(lang)`; sweep of old page-reader folders (thread); `Engine::start` (audio thread) and initial commands (volume, EQ, crossfade, output restored if present); WIC factory; `Viz::start` (spectrum thread, asleep); `App` struct; side panel restored; `restore_queue`; `homemix_load` and `community_load` (threads); cache report callback and `Trim`; `rescan` (thread); `yt::update_tools_weekly`; yt-dlp auto-fetch armed (`tools_auto`, not in tests unless `PLUME_MUSIC_AUTO_TOOLS`); window timer `TICK` 250 ms; `Smtc` if `notify`; taskbar `Thumb`.
6. Back in `main`: window hook (tray, taskbar created/settings/DPI, thumbnail clicks), files from the command line opened (`open_args`), test hook started (test builds), `window::run()`.

First tick: overlay window created (for the global hotkey), phone link started if `link.json` says on.

## Threads

| Thread | Lifetime | Owns / does |
|---|---|---|
| window (UI) | process | `App`: library, settings, queue, all UI state. Everything mutable lives here. |
| `audio` | process | engine loop, WASAPI output, mixing ([internals-audio.md](internals-audio.md)) |
| `decode` | one per song being played or prepared | Symphonia + Rubato |
| `spectrum` | process, sleeps when unused | FFT of the tap ([internals-visualizer.md](internals-visualizer.md)) |
| `cache` | first cache job → process | trims and deletes ([internals-cache.md](internals-cache.md)) |
| `jam` | one per Jam session | WebSocket ([internals-jam.md](internals-jam.md)) |
| `discord` | while Discord presence is on | IPC pipe |
| `link` + relay + session threads | while Settings > Phone is on | phone link |
| `Pool` (≤ 6 threads, COM MTA) | on demand | lyrics loading, cover preparation, palettes (`App::pool.run`) |
| short-lived `std::thread::spawn` | per task | fetching sounds (`yt::fetch`), searches, radios, imports (+4 matcher threads), downloads (2 at a time), artist pages, clips, word timing, translations, For-you/home-mix builders (home mixes at below-normal priority), community fetch/share, tool installs, direct-address worker |
| WebView2 page reader | during a long Spotify import | hidden window and message pump on its own STA thread |

## How results come back

Every background thread holds a `plume_ui::Sender` (`win.sender()`) and posts a closure: `sender.send(move |h, cx| { if let Some(app) = with_app(h) { … } })`. The closure runs on the window thread with `&mut App` and a `Cx` (repaint, timers). Generation counters drop stale answers: `load_gen` (song loading), `search_gen`, `lyr_gen` (lyrics layout), `turn` (phone sessions), `Play::rev` (Jam). Long-running background work checks a shared `Arc<AtomicBool>` stop flag (imports, For-you, home mixes, versions, page reader).

Engine notes (`audio::Note`) are posted the same way (`App::on_note`). Status is polled: `Engine::status()` each tick into `App::st`.

## The tick (`App::tick`, every 250 ms; 2 s in the tray)

`check_hidden` (minimised, cloaked, or fully covered by the foreground window), `phone_tick`, overlay init once, engine status, `cross_frame`, `words_ahead`, `clip_update`, taskbar buttons, `tools_tick`, `ahead_tick` (direct addresses), `words_tick`, `foryou_tick`, `homemix_tick`, `community_tick`, `recap_tick`; repaint and SMTC when the status changed; sleep timer; toast expiry (4 s); `queue.json` and `library.json` written when dirty and nothing animates (library at most every 5 s); `kick` (animation timer and spectrum on/off).

Animations: `App::kick` chooses the animation interval: 15 ms on the stage, 16 ms otherwise, 66 ms when only the Liquid glass background drifts, none when idle; the visualizer drives its own repaints (`InvalidateRect` from the spectrum thread). A hidden window does not repaint for status changes.

## Painting

`Handler::paint` → `paint_all` (`ui/paint.rs`): background (GIF everywhere, Liquid ambient), sidebar, top bar, page (`ui/views.rs` `paint_page`), player bar, side panel (lyrics, queue, Jam), "Now playing" (`ui/now.rs`) over everything when open, stage, menus, dialogs, toast. Hit areas are rebuilt each paint (`Hits`); clicks match the `Hit` under the pointer at mouse-down and mouse-up (`act`). Covers are decoded off-thread and uploaded one per image; bitmaps not drawn for a while are dropped (`forget_old_bitmaps`, 260 kept).

## Events

`App::handle`: mouse (press/drag/release, right-click menus, back/forward buttons), wheel (volume over the volume control, sidebar, side panels, page with smooth scroll), keys (`App::key`, [ui.md](ui.md)), text-field changes (`edit_for`: `search`, `modal`, `share_desc`, `share_by`), timers, `Opened(text)` (second instance), `SystemTheme`, activation/resize, `Close`.

## Shutdown (`Event::Close`)

`today::closing` (last played line), `recap_finish` (the song heard so far goes into history), `save_queue`, a Jam is left (`Session::leave`), `lib.save()`, `set.save()`. With "Keep serving my phone" on and the link running, the close button hides to the tray instead (`phone_tray`), pausing the music. Background threads are not joined: the process ends with the window.
