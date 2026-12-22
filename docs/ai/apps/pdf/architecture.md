# apps/pdf: architecture

Read this when you need the start-up order, the threads and what each owns, the tab state, or how results come back to the window.

## Start-up (`src/main.rs`)

1. Arguments (skip program name). `plume_defaults::switch(&plume_defaults::PDF, args)` handles `--register-defaults`, `--register-links`, `--unregister-defaults` and exits with 0/1.
2. Single instance: unless `PLUME_PDF_TEST_PORT` is set, `window::find("PlumePdfWindow")` (`MARK`); if found, the arguments, each wrapped in quotes and joined by spaces, are sent with `send_text` and the process exits. The open window receives `Event::Opened(text)`, splits it with `split_args` (quotes keep spaces), keeps existing files, brings itself to front and opens them.
3. `SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2)`, `OleInitialize`, `CoInitializeEx(COINIT_APARTMENTTHREADED)`.
4. `Gfx::new()` (Direct2D/DirectWrite, plume-ui). `system_dark()` = `plume_ui::look::dark("system")` (Plume Suite's choice, else Plume Web's, else Windows').
5. Window: title "Plume PDF", 1180 × 800, minimum 760 × 520, background `0x1b1b1e` dark / `0xf6f6f8` light, activates unless `PLUME_PDF_NOACTIVATE`. `ui::App::new` builds the state; the window is marked `PlumePdfWindow`.
6. Arguments that are existing files are opened (`App::open_paths`), one tab each. No extension check on the command line (drop only accepts `.pdf`).
7. `test_hook::start(win)` in `test-hook` builds; `window::run()`.
8. After the loop, `TerminateProcess` on itself: everything is written by then, and the usual way out can wait minutes for the graphics driver under Windows' PDF engine (seen on Intel graphics).

`App::new`: loads `Settings`, sets the language (`i18n::set`), resolves the theme, starts the `Renderer`, installs the window hook (`install_hook`: `DragAcceptFiles`, `WM_DROPFILES`, and `WM_CLOSE` intercepted while any tab is dirty), starts the `TICK` timer (500 ms), loads `Memory` and `Signature`.

## Threads

| Thread | Owns | Talks back by |
|---|---|---|
| UI (main) | `App`: tabs, lopdf documents, pixel cache, everything painted | – |
| Render (`Renderer::start`, one for the process) | one Windows `PdfDocument`, its WIC factory, the job queue | `win.sender()` closure → `App::on_render(Reply)` |
| Parse (one per `App::parse` call) | a lopdf load of the bytes: text, geometry, outline, fields | sender → `App::parsed(ver, result, text_only)` |
| Print (one per print job) | its own `PdfDocument` and printer DC | sender → toast |

Dialogs (open, save, folder, print) run in `cx.after(…)` so they are outside the event handler, then come back with `w.with(…)`.

## Tab state (`Tab` in `src/ui/mod.rs`)

- `path` (None for a merged document not yet saved), `name`, `ver` (render/cache generation, from `App::next_gen`), `bytes: Arc<Vec<u8>>` (what Windows renders), `render_pw` (password those bytes need), `password` (the file's password, given by the user).
- `doc: Option<lopdf::Document>`, `readonly: Option<String>` (lopdf could not read it), `status: Status::{Loading, Password { wrong }, Ready, Failed(msg)}`.
- `geoms` (lopdf geometry) and `win_sizes` (Windows' sizes): `Tab::sizes` uses `geoms` when present and consistent, else `win_sizes`.
- `texts`, `texts_ready`, `outline`, `fields`.
- Pending edits: `annots`, `values`; `undo` and `redo: Vec<Undo>` (≤ 30); `dirty`.
- View: `zoom`, `fit: Fit::{Width, Page, Free}`, `sx`, `sy`, `rects` (page rectangles in content DIPs), `content`, `sel` (selected thumbnails), `found`, `found_i`, `restore` (page to reopen at).
- `Tab::editable()` = `doc.is_some()` and `status == Ready`.

## Opening a file

`App::open_path`: a path already open just switches tab. Else read the whole file into memory (failure → toast `"Could not open “{name}”."`), new `ver`, fit from settings, `restore` = remembered page if `remember_page`, add to recent files (saved at once), push the tab, `switch_to` (which asks the renderer to load), and `parse(ver, None, false)`.

Two loads race and both must finish:
- Render `Reply::Loaded`: `Ok(sizes)` → `Ready`, restore page; `Password` → `Status::Password { wrong: password already given }` and the password dialog; `Other` → `Failed`.
- Parse result: sets `texts` (always), and unless `text_only`, `doc`, `geoms`, `outline`, `fields`, `readonly = None`. `LoadError::Password` (`password_refused`): when no document was read yet, `readonly` = "it is protected by a password" and `texts_ready` = true (the render side may still ask for the password; once lopdf reads it with the password, the tab becomes editable). `Other(e)` → `readonly = Some(e)`.
- `App::give_password` stores the password in `password` and `render_pw`, reloads the renderer and re-parses with it.

## Edits

- Annotation and form changes only touch `Tab.annots` / `Tab.values` (cheap, no re-render).
- Page changes go through `App::change(closure)`: pending annotations and values are written into the lopdf document, then the closure runs; on success `Undo::Doc` is pushed and `App::reload_tab` runs: new `ver`, bytes re-serialized without protection for Windows' engine, geometry/outline/fields read again on the UI thread, text read again in the background (`parse(ver, None, true)`), old pixels dropped.
- Undo and redo (`Tab::take_back`): `Undo::Annots` and `Undo::Fields` restore lists; `Undo::Doc` restores the document and both lists and reloads; what is restored replaces what was, which goes to the other list. `Tab::step` adds a step and empties `redo`. A save (`Tab::saved`) leaves `Undo::Saved`, the document and the lists as they were before they were written: undo goes through it to the step before, so nothing is ever written twice.

## Painting

`Handler::paint` → `App::paint_all` (rebuilds `Hits<Hit>` every frame) then `App::tidy` (GPU/CPU cache cleanup). Order: title bar with tabs; then settings page, start screen, or toolbar + sidebar (only when the window is wider than 700) + pages + navigation pill + search box; then menu, modal, toast; finally `place_edit` positions the window's single native edit box (search, page box, dialog field, or a form field). See [ui.md](ui.md).

## Timers

`SETTLE` (1): 180 ms after a zoom change, repaint so sharp pages are requested. `TICK` (2): every 500 ms, hides a toast older than 4.5 s and repaints while renders are pending. `TYPED` (3): 250 ms after typing in search, runs it.

## Shutdown

Closing (title-bar X, `Hit::Close`): with dirty tabs → `Modal::ConfirmQuit` ("Quit") which sets `force_close` and closes; `WM_CLOSE` from elsewhere (Alt+F4, taskbar) is swallowed by the hook while dirty and shows the same dialog. On `Event::Close`: the current page of every tab is remembered, `state.json` and `settings.json` are saved. Log-off and shutdown: see below.

Signing out or shutting down with dirty tabs: `WM_QUERYENDSESSION` (in `install_hook`) answers 0 (held back), registers the reason \"Some files have changes that are not saved.\" with `ShutdownBlockReasonCreate` (Windows shows it) and opens `Modal::ConfirmQuit`. When every tab is clean again, `App::sync_dirty` calls `ShutdownBlockReasonDestroy` (`App.blocking`).
