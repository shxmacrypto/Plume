# plume-ui: card

Read this first for anything about the native interface kit shared by every Plume app: what it is, where each thing is, which file of this folder to open.

Crate `plume-ui` (`crates/plume-ui`), library, MIT, version of the workspace. Used by all 23 app packages. Win32 + Direct2D + DirectWrite + WIC, no other UI framework. Window class `PlumeWindow`. Everything runs on the app's UI thread; other threads give work back through `Sender` (`WM_APP + 1`). The app implements `Handler` (paint the whole window from its state, receive `Event`s, say what is under the pointer with `area`). Optional feature `test-hook`.

## To change X, open Y

| To change | Open (item) | Read |
|---|---|---|
| how messages become events, frame, hit testing, single instance, tasks | `src/window.rs` (`wndproc`, `dispatch`, `finish`, `run_waiting`, `find`) | `architecture.md` |
| the `Handler`/`Cx`/`Window` API, window options | `src/window.rs` (`Handler`, `Cx`, `Window`, `Options`) | `api-window.md` |
| drawing, text, fonts, icons, geometry, metrics | `src/canvas.rs` (`Canvas`), `src/gfx.rs` (`Gfx`, `Font`), `src/icons.rs`, `src/geom.rs`, `src/theme.rs` (`m`) | `api-drawing.md` |
| the text field | `src/edit.rs` (`Edit`, `EditStyle`, `edit_proc`) | `api-edit.md` |
| colours, dark/light, accent, size, language, dates | `src/theme.rs` (`Theme`), `src/look.rs`, `src/lang.rs`, `src/dates.rs` | `api-look.md` |
| liquid glass, shared glass | `src/glass.rs`, `src/glass/shape.rs` | `internals-glass.md` |
| what happens when the program is started twice; its arguments | `src/launch.rs` (`start`, `args`) | `architecture.md` |
| `today.json`, files and registry read, dialogs, show in folder | `src/today.rs`, `src/dialogs.rs`, `src/folder.rs` | `data.md` |
| "Start with Windows" of an app, the name of a program | `src/startup.rs` (`on`, `set`), `src/program.rs` (`description`) | `data.md` |
| the line kept when a fault closes an app | `src/crash.rs` (`watch`) | `data.md` |
| keeping the PC (or the screen) awake during long work | `src/awake.rs` (`pc`, `screen`) | `recipes.md` |
| bringing a decoded picture to sRGB (Display P3, Adobe RGB, CMYK); how much is left to turn a photo | `src/colour.rs` (`to_srgb`, `turn`) | its comments; used by Create, Convert and Cut |
| features, environment variables, window messages | `Cargo.toml`, the modules above | `interfaces.md` |
| a window that waits hidden near the clock, and its memory | `src/window.rs` (`create_hidden`, `Window::rest`), `src/canvas.rs` (`Canvas::rest`) | `recipes.md` |
| a new app window, a button, a timer, a thread, a dialog | | `recipes.md` |
| what is tested | | `tests.md` |
| invariants, quirks, mistakes | | `traps.md` |

## Files of this folder

- `architecture.md`: start-up order, message to event table, painting, `Cx::after`, tasks, single instance, shutdown, hooks.
- `api-window.md`: `Handler`, `Event`, `Cx`, `PaintCx`, `Window` methods, `Options`, `Hits`.
- `api-drawing.md`: `Canvas` methods, fonts and their sizes, `Gfx`, geometry, icon list, metrics.
- `api-edit.md`: the EDIT field, keys handed back, line ends, glass colours.
- `api-look.md`: `Theme` colours, precedence of theme, accent and language, zoom, shared glass marks, dates.
- `internals-glass.md`: frost chain, displacement maps, glass shapes, shared glass background and panes.
- `data.md`: files and registry read, the `today.json` contract, dialogs, show in folder.
- `interfaces.md`: Cargo feature, environment variables, message numbers, marks.
- `recipes.md`: a minimal app from scratch and the usual changes.
- `tests.md`, `traps.md`.
- `MAP.md`, `SYMBOLS.md` (generated): files and items with line numbers.

## The 5 worst traps

1. A menu or dialog opened inside `event` drops every event meanwhile: open it in `Cx::after`.
2. `Event::Close` cannot be cancelled; hide-to-tray needs a `set_hook` on `WM_CLOSE`.
3. Shared glass replaces only the exact theme colours: a faded or mixed surface colour stays a plain colour.
4. After anything that can run a modal loop, the window may be gone: look `state(hwnd)` up again before writing.
5. `look` values are cached for the process: `look::reload()` after Plume Suite changes them, and set test variables before start.
