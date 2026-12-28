# apps/drop: architecture
Read this when you need Plume Drop's start-up, its threads, how server events reach the window, and shutdown.

Paths start at `apps/drop/src/`. Program `plume-drop.exe`, crate `plume-drop`, window mark `PlumeDropWindow` (`MARK` in `main.rs`).

## Start (`main.rs` `main`, then `ui::App::new`)

1. Arguments kept as given (paths). Without `PLUME_DROP_TEST_PORT`: `plume_ui::launch::start(MARK, …)`; if a copy is open or starting, it receives `"a" "b"…` and this one exits.
2. Per-monitor DPI v2, `OleInitialize`, COM STA.
3. Theme: Plume's light/dark choice (`plume_ui::look::dark("system")`), accent from Plume Suite else green `#22c55e` (dark) / `#16a34a` (light).
4. Window 1060 × 720, min 480 × 520; activates unless `PLUME_DROP_NOACTIVATE`.
5. `App::new`: `Settings::load()` (creates a code if missing or shorter than 16), test overrides (`PLUME_DROP_TOKEN`, `PLUME_DROP_PORT`, test-hook only), `i18n::set(lang)`.
6. `Hub::new(token, folder, devices.json, notify)`: cleans crash leftovers in the inbox on a thread of its own (the folder may be slow to answer), loads known devices (drops pre-key ones), `rev` and the ids start at the clock in ms, PC name = `COMPUTERNAME`. `notify` sends each `HubEvent` to the window through its `Sender` → `App::on_hub`.
7. `Hub::start(bind_ip(), port)` → listening thread; `port` = None if no port could be bound (card says "Can't start").
8. `net::lan_ip()`; `settings::load_history()`; timer `TICK` every 1 s.
9. `win.mark(MARK)`; `DragAcceptFiles`; window hook for `WM_DROPFILES` → `App::share`. Command-line paths are offered at once.
10. Test socket (test-hook), `window::run()`.

## Threads

| Thread | Owns | Reports by |
|---|---|---|
| UI | `ui::App` (settings, history, devices view, asks, view state) | — |
| listener (`Hub::start`) | `TcpListener::incoming`; admits each socket into `Doors` | spawns one thread per connection |
| one per connection (`Hub::serve`) | one request: head, route, body, answer | `HubEvent` through `notify` (→ `Sender::send` → UI) |
| folder walker (per share with folders) | `zip::walk` of each folder | `sender.send` → `App::share_folders` |
| test socket (test-hook) | TCP 127.0.0.1 | runs closures on the UI thread |

Shared server state: `Hub { inner: Mutex<Inner>, cv: Condvar, doors: Mutex<Doors>, notify, next_conn }`. A panicked thread's lock is recovered (`unwrap_or_else(into_inner)`). `Hub::changed` = `cv.notify_all` wakes long polls after any change of `rev`.

## Events (`hub::HubEvent` → `App::on_hub`)

| Event | Window does |
|---|---|
| `Ask {device, name}` | queue the question (once per device), bring the window to the front (unless `PLUME_DROP_NOACTIVATE`), refresh devices |
| `Devices` | refresh the device list; drop questions whose device no longer waits |
| `Incoming {id, name, size, device}` | history row `In`/`File`/`Running` |
| `Progress {id, done}` | update `done` (not saved) |
| `Received {id, path}` | row `Done`, final name and path; toast "Received {}"; save history |
| `Waiting {id}` | the row says "Waiting for {} to come back" (`App::waiting`); the next `Progress` ends it |
| `Failed {id}` | row `Failed`; save |
| `NoSpace {name, size}`, `NoFolder {name}` | toast |
| `Text {id, text, device}` | row `Text` or `Link`; clipboard / browser / toast; save |
| `Saved {offer, device, done}` | row's device = last saver; `saves` + 1 when done; history marked dirty (saved on the next tick) |

## Every second (`App::tick`)

`Hub::prune` (forget pending devices gone 90 s, others 1 h, files whose phone left 15 min ago), refresh devices (and their "connected" = seen < 45 s, `CONNECTED_FOR`), re-read the LAN address every 10 s (the QR code follows Wi-Fi changes), hide the toast after 4 s, save history if dirty, repaint.

## History saving

`App::save_history` → `settings::save_history` (rows not `Running`, first 300) → then `today::publish` (Plume Suite's Today page line: the last received file, name and device; texts and links never). Called on each finished event, Clear, Stop, share, and `Event::Close`.

## Shutdown

Closing the window ends `window::run`; `Event::Close` and `Event::EndSession` call `Hub::close`: nothing new comes in, the uploads on their way are cut and their beginnings removed with those that wait for their phone, a file whose last byte is here takes its name (`CLOSE_WAIT`, 3 s at most; its line is returned, since events reach the window no more); then the history is saved, lines still `Running` as `Failed`. Connection threads die with the process; offers are not kept (at the next start `Shared` rows become `Done`). No tray icon, no background mode, no start with Windows.
