# plume-ui: recipes (a minimal app, usual changes)

Read this when you write a new kit app from scratch, or add a button, a timer, a background job, a dialog, a menu, an icon or a theme-following colour.

A whole new app in the suite also needs the installer, the hub, versions and i18n: see `docs/ai/global/new-app.md`. This file covers only the window side.

## A minimal app from scratch

`Cargo.toml` of the app: `plume-ui = { path = "../../crates/plume-ui" }`, `windows` 0.61 with at least `Win32_Foundation`, `Win32_System_Com`, `Win32_UI_HiDpi`, `Win32_UI_WindowsAndMessaging`; `[features] test-hook = ["plume-ui/test-hook"]`.

```rust
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use plume_ui::{Align, Area, Canvas, Cursor, Cx, Event, Font, Gfx, Handler, Hits, PaintCx, Pt, Theme, launch::{self, Start}, m, rect, window};
use std::{any::Any, rc::Rc};
use windows::Win32::{System::Com::*, UI::HiDpi::*};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit { Min, Max, Close }

struct App { win: plume_ui::Window, theme: Theme, hits: Hits<Hit> }

impl Handler for App {
    fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
        self.hits.clear();
        let t = &self.theme;
        c.clear(t.bg);
        let mut r = rect(0.0, 0.0, cx.w, cx.h);
        let mut title = r.cut_top(m::TITLE_H);
        for (hit, glyph) in [(Hit::Close, '\u{E8BB}'), (Hit::Max, if cx.maximized { '\u{E923}' } else { '\u{E922}' }), (Hit::Min, '\u{E921}')] {
            let b = title.cut_right(m::CAPTION_W);
            c.glyph(glyph, b, t.t1);
            self.hits.add(b, hit);
        }
        c.text("Plume Example", title.inset_xy(14.0, 0.0), Font::BodyBold, t.t1, Align::Left);
    }
    fn event(&mut self, ev: Event, cx: &mut Cx) {
        match ev {
            Event::MouseUp { p, .. } => match self.hits.at(p) {
                Some(Hit::Close) => cx.window.close(),
                Some(Hit::Max) => cx.window.toggle_maximize(),
                Some(Hit::Min) => cx.window.minimize(),
                None => {}
            },
            Event::SystemTheme => { plume_ui::look::reload(); self.theme = plume_ui::look::theme("system", None);
                                    cx.window.set_dark(self.theme.dark); cx.repaint(); }
            _ => {}
        }
    }
    fn area(&self, p: Pt) -> Area {
        match self.hits.at(p) {
            Some(Hit::Max) => Area::MaxButton,
            Some(_) => Area::Control,
            None if p.y < m::TITLE_H => Area::Caption,
            None => Area::Client,
        }
    }
    fn cursor(&self, _p: Pt) -> Cursor { Cursor::Arrow }
    fn as_any(&mut self) -> &mut dyn Any { self }
}

fn main() {
    const MARK: &str = "PlumeExampleWindow";
    if launch::start(MARK, Some("")) == Start::Given { return; }
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    plume_ui::lang::choose("system");
    let gfx = Rc::new(Gfx::new().expect("Direct2D"));
    let theme = plume_ui::look::theme("system", None);
    let o = window::Options { title: "Plume Example".into(), size: (900.0, 600.0), min: (500.0, 360.0), dark: theme.dark,
        background: theme.bg, activate: std::env::var_os("PLUME_EXAMPLE_NOACTIVATE").is_none(), placement: None };
    let win = window::create(&gfx, o, move |win| Box::new(App { win, theme, hits: Hits::default() })).expect("window");
    win.mark(MARK);
    window::run();
}
```

The glyph code points are the Segoe Fluent Icons / MDL2 ones Plume Boost uses (`apps/boost/src/ui/paint.rs`): minimise `E921`, maximise `E922`, restore `E923`, close `E8BB`; the close button's hover is `Theme::close_hover` with white glyph. Handle `Event::Opened` to bring the window forward. `OleInitialize` is needed instead of (or before) `CoInitializeEx` when the app uses drag and drop or the clipboard through OLE (Plume Boost calls both).

## Add a clickable control

1. Add a variant to the app's `Hit` enum.
2. In `paint`, draw it and `self.hits.add(rect, Hit::X)` (later = on top).
3. In `event`, on `MouseUp` (or `MouseDown`) match `self.hits.at(p)`.
4. Hover: keep the hovered `Hit` from `MouseMove`, `cx.repaint()` when it changes, clear it on `MouseLeave`.
5. If it sits in the title bar, return `Area::Control` for it in `area`, or it will drag the window.
6. `cursor`: `Cursor::Hand` over it if the app shows hands on buttons.

## A timer or animation

- Periodic: `cx.timer(ID, Some(ms))`, handle `Event::Timer(ID)`, stop with `cx.timer(ID, None)`. Ids are per window; pick constants.
- Animation: keep a start `Instant`, in `paint` compute progress and set `cx.animate = true` until it ends. No timer needed; do not count on one meanwhile (`traps.md`).

## An app that waits near the clock

Its window is hidden for hours: it should cost next to nothing. Measured on Plume Replay, on one PC: about 50 MB of private memory with its window open, 4 MB when it was started with `--background` and its window was never shown.

- **Started with Windows** (`--background`): `window::create_hidden` instead of `window::create`, then `mark`, the hook and the icon as usual. The graphics card's driver is not loaded.
- **Put away** (`WM_CLOSE` answered in a hook, see `architecture.md`): in `cx.after`, `ShowWindow(w.hwnd, SW_HIDE)`, then `w.rest()`. The surface and the pictures go, and nothing is drawn while it is hidden. The driver stays loaded: in the same measure the private memory stayed above 50 MB. The large saving is `create_hidden`'s alone.
- **Shown again**: `ShowWindow(hwnd, SW_SHOW)` then `SetForegroundWindow`. The kit draws the window before it appears.
- Also stop what the page started (timers, sounds, pictures in memory): the kit only gives back its own.

Example: `apps/replay/src/main.rs`, `App::show` and `App::put_away` in `apps/replay/src/ui/mod.rs`, `apps/replay/src/sys.rs` `show`. Plume Replay is the only one that uses this. Plume Snap draws its window once, out of sight, on purpose: the graphics card is then ready for the first capture.

## Work on another thread

```rust
let tx = cx.sender();
std::thread::spawn(move || {
    let result = slow_job();
    tx.send(move |h, cx| {
        if let Some(app) = h.as_any().downcast_mut::<App>() { app.result = Some(result); cx.repaint(); }
    });
});
```

`send` returns false if the window is gone; the closure is then dropped.

## Keep the PC awake during long work

`let _awake = plume_ui::awake::pc("Plume Backup");` at the top of the work (any thread): the PC does not go to sleep by itself until the value is dropped, so an early `return` is covered. `awake::screen("Plume Media")` also keeps the screen on: only while a film or a slideshow is being watched, dropped on pause. Several guards add up. `awake::held()` gives (all, screen) for a test hook's `state`; `powercfg /requests` (administrator) shows them by the name given.

## A dialog, a menu, drag and drop

Never inside `event` directly: `cx.after(move |w| { let p = plume_ui::dialogs::save_as(w.hwnd, ..); w.with(|h, cx| ...); })`. `Window::with` returns `None` if the app is busy; `Sender::send` from inside the closure is the safe alternative. Native menus: `TrackPopupMenu` at `w.to_screen(p)`.

## Follow Plume Suite's look

Build the theme with `look::theme(app_setting, app_accent)`; on `Event::SystemTheme` call `look::reload()`, rebuild the theme, `cx.window.set_dark(theme.dark)`, repaint. Draw surfaces with the theme's colours unchanged so shared glass can replace them (`api-look.md`).

## A new icon

In the app, `pub const NAME: Icon = Icon { name: "APP_NAME", vb: 16.0, parts: &[Part::P("M..."), Part::C(8.0, 8.0, 3.0)] };`. Use a `name` unique across the kit and the app (geometries are cached by name). No `T` command in paths. To share it, add it to `icons!` in `src/icons.rs`.

## A new text in the interface

Kit code has almost no visible text (dates: `src/dates.rs`, one table per language in `Lang` order; add every language). App texts follow `docs/ai/global/i18n.md`.

## A new language

`Lang` enum, `lang::ALL` (keep the index = discriminant, tested), `Lang::of_windows_id`, every table of `src/dates.rs` (`MONTHS`, `MONTHS_SHORT`, `DAYS`, `DAYS_SHORT`, letters, today, yesterday, `ago`), plus `LANGS` in `tools/i18n/common.py` and the translation files: see `docs/ai/global/i18n.md`.
