# plume-ui: window and event model

Read this when you need to know how a kit window starts, how messages become `Event`s, when the app's `paint` runs, how other threads hand work back, or why something is not delivered.

Source: `src/window.rs` (all items below unless named otherwise).

## Start-up order (what every app's `main` does)

1. `SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)`, `OleInitialize`, `CoInitializeEx(COINIT_APARTMENTTHREADED)`: done by the app, not the kit (see `apps/boost/src/main.rs` `main`). `Gfx::new` needs COM initialised (it creates the WIC factory with `CoCreateInstance`).
2. `Rc::new(Gfx::new()?)`: one per UI thread (`src/gfx.rs`). Factories are single-threaded (`D2D1_FACTORY_TYPE_SINGLE_THREADED`).
3. `window::create(&gfx, Options, make)`:
   - registers the class `PlumeWindow` once per thread (thread-local `CLASS`): style `CS_DBLCLKS`, icon = resource 1 of the exe (`LoadIconW(.., 1)`, the icon embedded by `tools/icon_res.rs`), background brush = `Options::background` (only the first window's colour counts, the class is registered once);
   - `CreateWindowExW` with `WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN` (`WS_CLIPCHILDREN`: painting never covers the EDIT child);
   - builds the private `State` (handler from `make(win)`, a `Canvas` at `GetDpiForWindow * zoom()`), stores it in `GWLP_USERDATA`, increments the thread-local window count `WINDOWS`;
   - `set_dark(o.dark)` (DWM `DWMWA_USE_IMMERSIVE_DARK_MODE`);
   - sizes the window: `Options::size` in DIP times `scale_of`; if larger than the work area minus 32 px it is shrunk (at least 200 x 150 px) and centred; `SWP_FRAMECHANGED` makes Windows recompute the frame now that the state exists;
   - restores `Options::placement` only if `w >= 300 && h >= 200` (`SetWindowPlacement` with `SW_HIDE`, Windows brings an off-screen rect back). Called twice: on a screen of another scale, the first call makes the window follow that scale, which changes the size asked for. Maximised only when `activate` is true;
   - `ShowWindow(SW_SHOWNORMAL)` or `SW_SHOWNOACTIVATE` when `Options::activate` is false (tests), then `UpdateWindow`. `create_hidden` leaves this step out and marks the window `asleep`.
4. `win.mark("<App>Window")` so a second launch finds it (`launch::start`, called at the top of `main`), test hook start.
5. `window::run()`: `GetMessageW` / `TranslateMessage` / `DispatchMessageW` until the quit message posted by `PostQuitMessage`.

`make` receives the `Window` handle before the first message; the handler must not call `Window::with` from inside `make`.

## Threads

Everything of the kit lives on the UI thread: `Gfx` and `Canvas` are `Rc`/COM single-threaded, `State` is reached through `GWLP_USERDATA`. Only `Sender` is `Send + Sync` (it holds the HWND as `isize`). Other threads (`std::thread::spawn` in apps) give results back with `Sender::send(closure)`.

## The private State

`State` holds: `handler: RefCell<Box<dyn Handler>>`, `canvas: RefCell<Canvas>`, `min` (DIP), mouse tracking flags `tracking` and `tracking_nc`, `active`, `high` (first half of a UTF-16 surrogate pair from `WM_CHAR`), `mute_syschar`, two lazily created EDIT controls `edit` and `edit_multi` (`OnceCell<Option<Edit>>`), `multi` (which one is in use), `font` (GDI name, from `Gfx::edit_font`), `hook`, `waiting` (queue of tasks), `ring` (the control the keyboard is on), `asleep` (hidden for long: no surface, nothing drawn until it is shown), `left` (the left button went down here and has not come up), `shrunk` (minimised), `closing` (`Event::Close` was sent).

The `RefCell` on the handler is the re-entrancy guard: `dispatch` does `try_borrow_mut`; if the app is already inside an event (a modal loop it opened), the new event is **dropped** (`dispatch` returns false). Hit tests (`WM_NCHITTEST`) and cursor queries use `try_borrow` and fall back to `Area::Client` / `Cursor::Arrow`.

## Message to event table

| Windows message | Event or effect |
|---|---|
| `WM_MOUSEMOVE` | `MouseMove { p, mods }`; starts `TrackMouseEvent(TME_LEAVE)` once. With `left` set and no left button in the message: `Handler::drag_lost` first |
| `WM_CAPTURECHANGED` to another window, `left` set | `Handler::drag_lost`, once; after the event if the app is inside one |
| `WM_MOUSELEAVE` / `WM_NCMOUSELEAVE` | `MouseLeave` |
| `WM_[LRMX]BUTTONDOWN`, `..DBLCLK` | `MouseDown { p, button, clicks: 1 or 2, mods }`; focus taken back from the EDIT; left button captures the mouse; X buttons return 1 |
| `WM_[LRMX]BUTTONUP` | `MouseUp`; left releases capture |
| `WM_MOUSEWHEEL` / `WM_MOUSEHWHEEL` | `Wheel { p, dx, dy, mods }` in notches (`delta / WHEEL_DELTA`), positive = up or right; `p` converted from screen coords |
| `WM_KEYDOWN` / `WM_SYSKEYDOWN` | `Key { vk, mods, repeat }` (`repeat` = bit 30); if the app calls `cx.handled()` the message is not passed to `DefWindowProcW`, and after a handled `WM_SYSKEYDOWN` the next `WM_SYSCHAR` is swallowed (no beep) |
| `WM_CHAR` | `Char(ch)`; surrogate pairs joined; control characters never sent |
| `WM_ACTIVATE` | `Active(bool)` + repaint. Active again: the text field that had the keyboard when the window was left has it once more (`Edit::away`), then `Handler::field_back`; Windows alone would give it to the window |
| `WM_SIZE` | `Canvas::resize`, `Resized`, then an immediate `paint` (not when minimised nor `asleep`) so a live resize has no empty bands |
| `WM_SHOWWINDOW` (wp != 0) of an `asleep` window | awake again, and `paint` before it is on the screen: it never appears empty |
| `WM_DPICHANGED` | `Canvas::set_dpi_f(new dpi * zoom())`, window moved to the suggested rect, `Scale` |
| `WM_SETTINGCHANGE` | `SystemTheme` (any setting change, not only the theme) |
| `WM_TIMER` | `Timer(id)`; Windows gives it only when nothing else waits, an image included (`traps.md`) |
| `WM_DEVICECHANGE` with `0x8000` / `0x8004` | `Devices` |
| `WM_COPYDATA` with `dwData == COPY_TEXT` (`0x504C_464D`), at most 1 MiB | `Opened(String)` (UTF-8, lossy). Refused (0) while a `WM_CLOSE` waits in the queue, and from `Event::Close` on: the sender asks again. It can come in the middle of an image or of a dialog: then it joins the tasks that wait (`State::waiting`) and runs right after |
| `WM_COMMAND` / `EN_CHANGE` from the EDIT, unless `Edit::quiet` | `EditChanged(text)` |
| `WM_APP_EDIT_KEY` (`WM_APP + 2`) | `EditKey { vk, mods }` |
| `WM_APP_EDIT_BLUR` (`WM_APP + 3`) | `EditBlur`, only if the EDIT is visible and lost focus |
| `WM_APP_TASK` (`WM_APP + 1`) | runs `Sender` tasks (below) |
| `WM_ENDSESSION` (wp != 0) | `EndSession` |
| `TaskbarCreated` (registered message) | `TaskbarCreated` |
| `WM_CLOSE` | `Close`, then `DestroyWindow` (the app cannot cancel a close here) |
| `WM_NCDESTROY` | state cleared, waiting tasks dropped, state freed, `PostQuitMessage(0)` when the thread's last kit window goes |

## Frameless frame

- `WM_NCCALCSIZE` (wp != 0): `DefWindowProcW` computes the frame, then the top is put back: the client area covers the old title bar; left, right and bottom borders stay Windows' (shadow, resize, Windows 11 corners). Maximised, the top is pushed down by `SM_CYSIZEFRAME + SM_CXPADDEDBORDER` (the window overflows the screen by that much), and 2 pixels stay free on each edge where a taskbar hides by itself (`hidden_bars`, `zoomed`), or the pointer could not call it. Not for a window without `WS_THICKFRAME` (full screen).
- `WM_NCHITTEST`: if Windows says `HTCLIENT`, the app's `Handler::area(p)` decides: `Area::Caption` gives `HTCAPTION` (drag, double-click maximise, snap), `Area::MaxButton` gives `HTMAXBUTTON` (Windows 11 snap layouts on hover), anything else `HTCLIENT`. When not maximised, the top 5 DIP resize (`HTTOP`, corners within 10 DIP), except over `Control` and `MaxButton`.
- Over the max button the mouse arrives as non-client messages: `WM_NCMOUSEMOVE`, `WM_NCLBUTTONDOWN`/`DBLCLK`, `WM_NCLBUTTONUP` with `HTMAXBUTTON` are turned into `MouseMove`/`MouseDown`/`MouseUp` (with capture) so the app draws and handles its own button. `WM_NCACTIVATE` is answered with `lParam = -1` (no old title bar repainted). `WM_ERASEBKGND` returns 1.
- `WM_GETMINMAXINFO`: minimum track size = `Options::min` x scale, capped to the work area (`min_px`).

## Painting

`paint` (on `WM_PAINT`, and directly after `WM_SIZE`): `ValidateRect`, nothing more if the window is minimised (`IsIconic`), borrow handler and canvas (skip if either is busy), build `PaintCx { w, h, active, maximized, animate: false }`, `Canvas::begin`, `Canvas::shared_begin` (shared glass background, see `internals-glass.md`), `Handler::paint`, then if an EDIT is shown and shared glass is on, `Edit::adopt` with the colours under it (`Canvas::shared_under`), `Canvas::end`. If the app set `cx.animate = true`, the kit calls `DwmFlush` (waits for the next display frame) and invalidates again: animation at the display rate without a busy timer. While it lasts, an image always waits, and timers may never come (`traps.md`). The app always paints the whole window; there is no dirty-rect API. A drawing surface that Windows refuses (memory full, screen driver starting again) or loses is never a fault: the frame is left out and asked for again by a timer of the kit (`RETRY_TIMER`) until one is drawn.

The surface is made by the first image (`Canvas::ready`), not with the window. `Window::rest` gives it back while the window is hidden (`Canvas::rest`: surface, brush, pictures, glass), and the next image makes it again. **A released picture is given back to Windows by the graphics driver only when the window draws an image after the release**, a few seconds later (measured; compacting the heaps, `ClearResources` or a drawing beside the window do not do it): a window that draws nothing keeps it for ever. `Canvas::empty_image` is that image for a window nobody sees; `Window::let_go` chooses between it and a repaint.

## After an event: `finish`

Each `dispatch` builds a fresh `Cx` and, after the handler returns, `finish` applies in this order: mouse capture (`Cx::capture`), timers (`Cx::timer`), repaint (`InvalidateRect`), then every `Cx::after` closure, in order, with the handler **released**. Use `after` for anything that runs a modal loop (menus, drag and drop, dialogs, `TrackPopupMenu`): inside it the window can still paint and receive events.

## Tasks from other threads (`Sender`)

1. `Sender::send(f)` boxes `f` and `PostMessageW(WM_APP_TASK, lParam = box)`; returns false (and frees the box) if the window is gone.
2. On `WM_APP_TASK` the task is pushed to `State::waiting`, then `run_waiting` pops and runs tasks one by one while the handler can be borrowed. A task runs with `(&mut dyn Handler, &mut Cx)`; downcast with `Handler::as_any().downcast_mut::<App>()`.
3. If the app is busy (a dialog opened inside its event), tasks wait; nothing is posted again (that would starve timer and input messages). When the app becomes free (`dispatch`, `paint`, `Window::with` end), `wake` posts one empty `WM_APP_TASK` (lParam 0) if tasks wait.
4. Tasks still waiting at `WM_NCDESTROY` are dropped, not run.

`Window::with(f)` runs `f` on the handler immediately from outside any event (returns `None` if busy); used from `after` closures and hooks.

## Single instance and "open in the running app"

Start of a program: `launch::start(id, text)` (`src/launch.rs`), before anything is read or opened. It takes a mutex of the session (`Local\<id>Starting-<hash of the folder and of the account>`), kept by the main thread until the program ends, then looks for the window of another copy.

| Found | Answer |
|---|---|
| no window, the mutex is free | `Start::Open`: open the window, then `mark` it |
| a window that takes the text (or `text` is `None`: nothing to hand) | `Start::Given`: end |
| another copy has the mutex, no window yet; or a window that is closing | asked again every 50 ms, for 10 s at most, until one of the two above is true. Still no window after that: `Start::Open` |
| a window that never takes it (stuck for 10 s, or run as administrator) | `Start::Silent`: an app that keeps its data in memory ends, another one may open |

Several starts at the same moment therefore make one window, which receives the text of the others. A copy about to start another in its place takes its name off first (`Window::unmark`), so that the new one waits for its end.

`Window::mark(id)` sets a window property `id`. `find(id)` enumerates top-level windows for that property and accepts only a window of class `PlumeWindow` whose process image is in the **same folder** as the current exe (`ours`, `same_folder`: case-insensitive, canonicalised; a `*.old` exe left by an update still counts). `Window::send_text(text)` calls `AllowSetForegroundWindow(pid)` then `SendMessageTimeoutW(WM_COPYDATA, SMTO_ABORTIFHUNG, 5000 ms)`; true only if the receiver took it (it returned 1, or it is still busy with it: `PlumeTook`). The receiver gets `Event::Opened(text)` and usually calls `bring_to_front`.

## Shutdown

`Window::close` posts `WM_CLOSE` → `Event::Close` (save state here: `Window::placement`) → `DestroyWindow` → `WM_NCDESTROY`: `GWLP_USERDATA` set to 0 first (later messages go to `DefWindowProcW`), waiting tasks dropped, the `State` freed only if neither handler nor canvas is borrowed (otherwise it leaks a few bytes on purpose), `PostQuitMessage(0)` when the thread's window count reaches 0, which ends `run()`.

## Hooks

`Window::set_hook(Some(Rc<dyn Fn(msg, wp, lp) -> Option<LRESULT>>))` sees every message before the kit; `Some(r)` short-circuits, `None` lets the kit handle it. One hook per window (a new one replaces the old). It is the only way to receive messages the kit does not turn into events. Real uses:

- messages the kit ignores: `WM_DROPFILES` after `DragAcceptFiles` (`apps/convert/src/main.rs` `main`), a tray icon's private message (`apps/backup/src/main.rs` `main`);
- cancelling a close: answer `WM_CLOSE` with `Some(LRESULT(0))` and hide the window instead (Plume Backup keeps running in the tray);
- letting a timer pass before each image (`WM_PAINT`, `apps/replay/src/main.rs`; the reason: `traps.md`);
- a shell context menu: `IContextMenu2/3` fill and draw some submenus themselves and need `WM_INITMENUPOPUP`, `WM_DRAWITEM`, `WM_MEASUREITEM`, `WM_MENUCHAR` (`apps/fex/src/shell/menu.rs`).

Inside a hook the handler may be borrowed; reach the app through `Sender::send` (as `apps/convert/src/main.rs` does), not by touching state captured by reference.
