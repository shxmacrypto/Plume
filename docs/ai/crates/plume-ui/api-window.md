# plume-ui: window API (Handler, Cx, Window, Options)

Read this when you write or change an app's `Handler`, open a window, use timers, capture, the clipboard, single-instance or window placement.

Everything here is in `src/window.rs`; re-exported at the crate root: `Area`, `Button`, `Cursor`, `Cx`, `Event`, `Handler`, `Mods`, `PaintCx`, `Sender`, `Window`. `Options`, `Placement`, `create`, `create_hidden`, `find`, `run`, `zoom`, `set_zoom`, `Hook` are reached as `plume_ui::window::...`. How messages flow: `architecture.md`.

## `Handler` (the app implements it)

```rust
pub trait Handler: 'static {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx);
    fn event(&mut self, ev: Event, cx: &mut Cx);
    fn area(&self, p: Pt) -> Area;
    fn cursor(&self, _p: Pt) -> Cursor { Cursor::Arrow }
    fn drag_lost(&mut self, _cx: &mut Cx) {}   // the left button went down here, and no MouseUp will come
    fn field_back(&mut self, _cx: &mut Cx) {}  // the open field has the keyboard again
    fn as_any(&mut self) -> &mut dyn Any;   // always `self`: tasks and test hooks downcast with it
}
```

- `paint` draws the **whole** window from the app state each time (DIP, origin top left, size `cx.w` x `cx.h`).
- `area` is called on every `WM_NCHITTEST` with `&self` (no mutation). Return `Area::Caption` for empty title-bar space, `Area::Control` for title-bar buttons and tabs, `Area::MaxButton` for the maximise button, `Area::Client` elsewhere. Usual pattern: look up `self.hits.at(p)`, then `None if p.y < TITLE_H => Area::Caption` (see `apps/boost/src/ui/mod.rs` `impl Handler for App`).
- `drag_lost`: the button was released where the window hears nothing (a question of Windows, the lock screen, another program in front), or another window took the mouse (a menu, a drag and drop). An app that drags puts what it holds back where it was, without an undo step, and forgets the pressed control. It comes at the latest with the first move of the pointer over the window.
- `field_back`: the window is in front again and the text field that had the keyboard has it once more (after `Active(true)`; `EditBlur` came when the window was left). For an app that keeps where the keyboard is. A field closed on `EditBlur` is not concerned.
- `cursor` is asked on `WM_SETCURSOR` over the client area: `Arrow`, `Hand`, `SizeWE`, `SizeNS` only.

## `Event`

| Variant | Fields and meaning |
|---|---|
| `MouseMove` | `p: Pt` (DIP, client), `mods` |
| `MouseDown` | `p`, `button: Button` (`Left`, `Right`, `Middle`, `Back`, `Forward`), `clicks` (2 = double click; class has `CS_DBLCLKS`), `mods` |
| `MouseUp` | `p`, `button`, `mods` |
| `MouseLeave` | pointer left the client area or the max button |
| `Wheel` | `p`, `dx`, `dy` in notches (positive up/right), `mods` |
| `Key` | `vk: u16` (Windows virtual key), `mods`, `repeat` |
| `Char(char)` | typed character, never a control character |
| `Active(bool)` | window activated or deactivated |
| `Resized` | new client size (read it in `paint` from `PaintCx`, or `Canvas::size`) |
| `Scale` | DPI or kit zoom changed |
| `SystemTheme` | `WM_SETTINGCHANGE` (any setting): re-read `look` and rebuild the theme |
| `Timer(usize)` | a timer id set by `Cx::timer` or `Window::timer`. None comes while the window draws without end (`traps.md`) |
| `Devices` | a drive was plugged or removed |
| `Opened(String)` | text from another launch (`Window::send_text`) |
| `EditChanged(String)` | text of the open field changed by the user |
| `EditKey { vk, mods }` | a key the field hands back (see `api-edit.md`) |
| `EditBlur` | the field lost focus |
| `Close` | the window is about to be destroyed (cannot be refused here) |
| `EndSession` | the Windows session ends, or Plume Suite is about to replace the program: save **in the event** (no thread, no `after`), the program is ended when it returns. To ask first, answer `WM_QUERYENDSESSION` in a hook |
| `TaskbarCreated` | Explorer started again: put the icon near the clock back (`Shell_NotifyIconW(NIM_ADD)`) if it should be there |

`Mods { ctrl, shift, alt }` is read when the message arrives. AltGr is not Ctrl: while it is held, or when Ctrl+Alt with this key writes a character, `ctrl` is false and `alt` true. Code that reads keys itself uses `window::mods_for(vk)`.

## `Cx` (what an event may ask)

| Item | Effect (applied after the handler returns, by `finish`) |
|---|---|
| `cx.window: Window` | the window handle |
| `cx.scale: f32` | physical pixels per DIP (DPI / 96 x `zoom()`) |
| `repaint()` | invalidate the whole window |
| `handled()` | for `Key`: Windows does nothing more with it (no `DefWindowProcW`, no Alt beep) |
| `capture(bool)` | `SetCapture` / `ReleaseCapture` (left button already captures on down) |
| `timer(id, Some(ms))` / `timer(id, None)` | repeating timer start / stop |
| `after(f: FnOnce(&Window))` | run after the event, handler released: menus, drag and drop, dialogs |
| `sender()` | a `Sender` for other threads |

## `PaintCx`

`w`, `h` (DIP), `active`, `maximized`, `animate` (set true to get another frame right after the display's next refresh: `DwmFlush` then invalidate).

## `Window` (copyable handle, UI thread only)

| Method | What it does |
|---|---|
| `sender()` | `Sender` (Send + Sync) |
| `with(f)` | run `f(&mut dyn Handler, &mut Cx)` now; `None` if the app is inside an event |
| `repaint()` | `InvalidateRect` |
| `is_maximized()`, `is_minimized()`, `is_active()` | state (`is_active`: foreground window) |
| `minimize()`, `toggle_maximize()`, `close()` | caption buttons; `close` posts `WM_CLOSE` |
| `set_title(&str)` | taskbar and Alt+Tab text (the drawn title is the app's) |
| `set_dark(bool)` | DWM dark frame and shadow |
| `to_screen(Pt) -> (i32, i32)` / `from_screen(x, y) -> Pt` | DIP client point to screen pixels and back (menus, drag) |
| `scale()` | pixels per DIP |
| `rezoom()` | apply a new `set_zoom` to this open window: canvas DPI, grows to its minimum if needed (kept on screen), sends `Scale`, repaints. Call outside an event (`cx.after`) |
| `placement() -> Option<Placement>` | restored rect (workspace pixels) and `maximized` (also true for a window minimised from there), to save on `Close` |
| `timer(id, Option<ms>)` | same as `Cx::timer`, immediate |
| `bring_to_front()` | restore if minimised, `SetForegroundWindow`. It does not show a hidden window |
| `rest()` | for a window that was just hidden, maybe for hours: gives its drawing surface, its pictures and its glass back to Windows. Nothing is drawn until the window is shown; the first image makes them again. The graphics card's driver stays loaded. Call it after `ShowWindow(SW_HIDE)`, not from `paint` |
| `forget_images(&keys)` | pictures the app does without from now on (`Canvas::image` keys), outside `paint`: released, and their memory given back even when the window is minimized or hidden and draws nothing (see `architecture.md`) |
| `glass_rest()` | no pane of glass is shown any more: the glass's copies and effects, and what Direct2D keeps for them (a hundred megabytes and more), are given back. The next pane makes them again |
| `ring() -> Option<u64>` | the control the keyboard is on (`parts::key_of` its id), while its ring shows |
| `ring_off()` | takes that ring away: the app itself moved the keyboard elsewhere (Ctrl+F opened a search field) |
| `edit_show`, `edit_place`, `edit_hide`, `edit_visible`, `edit_text`, `edit_mask`, `edit_focus`, `edit_set_text` | the text field: `api-edit.md` |
| `copy_text(&str) -> bool` | clipboard, `CF_UNICODETEXT` (13); tries for 90 ms when another program holds it. False: say so, never "Copied" |
| `open(&str) -> bool` | `ShellExecuteW("open")`: a file or a URL with its default program; true if the result is > 32 |
| `mark(id)` | window property used by `find` and `launch::start` |
| `unmark(id)` | takes it off, before this copy starts another in its place (as administrator); `mark` again if that fails |
| `send_text(&str) -> bool` | `WM_COPYDATA` to that window (5 s timeout); also grants it the foreground. False: it did not take it (closing, stuck, or run as administrator) |
| `set_hook(Option<Hook>)` | message hook (`architecture.md`) |

## Free functions

| Function | What it does |
|---|---|
| `create(&Rc<Gfx>, Options, make: FnOnce(Window) -> Box<dyn Handler>) -> windows::core::Result<Window>` | opens and shows a window |
| `create_hidden(..)`, same arguments | the same window, neither shown nor drawn: for an app that starts near the clock. What draws (the graphics card's driver takes some 30 MB) is loaded only when the window is shown. The app shows it itself, with `ShowWindow`. `Options::activate` and `Placement::maximized` have no effect here |
| `run()` | message loop; returns when the thread's last kit window is destroyed |
| `find(id) -> Option<Window>` | a window marked `id` by a program of the same folder (`architecture.md`) |
| `mods_for(vk) -> Mods` | the modifiers held now, for the key `vk` (AltGr is not Ctrl) |
| `altgr_character(vk, shift) -> Option<char>` | what Ctrl+Alt+`vk` writes on one of the person's keyboards: a global shortcut on it would take that character from every program |
| `zoom() -> f32` | the interface size chosen in Plume Suite, read once from `look::scale()` and cached in `ZOOM` |
| `set_zoom(f32)` | change it for windows to come (clamped 0.5 to 3.0, non-finite or <= 0 gives 1.0); then `Window::rezoom` on open ones |

## `Options`

| Field | Meaning |
|---|---|
| `title: String` | window text |
| `size: (f32, f32)` | first size in DIP (capped to the work area minus 32 px) |
| `min: (f32, f32)` | minimum size in DIP (capped to the work area) |
| `dark: bool` | DWM dark frame at creation |
| `background: Color` | class brush shown before the first frame (only the first window of the thread sets it) |
| `activate: bool` | false: shown with `SW_SHOWNOACTIVATE` and never maximised (automated tests, so focus is not stolen) |
| `placement: Option<Placement>` | restored position; ignored when `w < 300` or `h < 200` |

`Placement { x, y, w, h, maximized }`: pixels, workspace coordinates (from `GetWindowPlacement`'s `rcNormalPosition`). Apps store it in their settings and pass it back next time.

## Single instance pattern

```rust
let args = launch::args();   // never std::env::args: it ends the program on a file name that is not valid text
// --unregister and the commands without a window: here, before
if launch::start(MARK, Some(&args.join("\n"))) != Start::Open { return; }   // MARK: e.g. "PlumeBoostWindow"
// ... create the window ...
win.mark(MARK);
// in event(): Event::Opened(text) => { parse text; cx.window.bring_to_front(); }
```

`text` is `None` for a start that only wants the program to be running (`--background`). An app without data to lose may open on `Start::Silent` (`== Start::Given` in the condition). Apps skip `start` when their test port variable is set, so a test can run next to a real copy. The rules: `architecture.md`.

## `Hits<T>` (`src/lib.rs`)

The list of clickable rectangles of the frame being drawn: `clear()` at the start of `paint`, `add(rect, id)` for each control drawn, `at(p) -> Option<&T>` (last added wins: it is on top), `iter()`, `rect_of(|id| ...) -> Option<Rect>` (topmost match; test hooks click its centre). `T` is usually an app enum `Hit` deriving `Debug` (tests name targets by `format!("{id:?}")`).
