# apps/pdf: command line, messages, environment, features, test socket

Read this when you drive the app from outside: command line, second launch, file drops, environment variables, the cargo feature, or the JSON test socket.

## Program

`plume-pdf.exe` (crate `plume-pdf`, `apps/pdf`), version in `apps/pdf/Cargo.toml`. Window mark `PlumePdfWindow`. Release builds use the Windows subsystem (no console). Icon and version resources from `build.rs` (`assets/brand/plume-pdf.ico`).

## Command line

| Form | Effect |
|---|---|
| `plume-pdf.exe [files…]` | opens each existing file in its own tab (no extension check) |
| `--register-defaults` | registers as a PDF handler for the current user, exits 0/1 |
| `--register-links` | `plume_defaults::register_links`, exits 0/1 |
| `--unregister-defaults` | removes that registration, exits 0/1 |

Only the first argument is checked for the three switches (case-insensitive).

## Second launch

If a window marked `PlumePdfWindow` exists (and `PLUME_PDF_TEST_PORT` is not set), the new process sends its arguments, each wrapped in `"…"` and joined by spaces, with `Window::send_text`, and exits. The running window gets `Event::Opened(text)`, splits with `split_args`, keeps the paths that are files, comes to front and opens them.

## Drag and drop

`DragAcceptFiles` + `WM_DROPFILES` in the window hook (`install_hook`). Only paths ending in `.pdf` (case-insensitive) are opened.

## Network

None. The app makes no network request (no HTTP code in `apps/pdf`). The only outside action is `win.open("ms-settings:defaultapps")`.

## Environment variables

| Variable | Effect |
|---|---|
| `PLUME_PDF_DIR` | data folder instead of `%LOCALAPPDATA%\Plume\PDF` |
| `PLUME_PDF_TEST_PORT` | (test-hook builds) port of the JSON socket on 127.0.0.1; also disables the single-instance hand-off |
| `PLUME_PDF_NOACTIVATE` | the window opens without taking focus |
| `PLUME_PDF_FUZZ`, `PLUME_PDF_FUZZ_SEED` | unit test `damaged_files_never_panic_nor_hang`: number of damaged files (default 300) and seed (default `0x5EED_CAFE_F00D`) |
| `PLUME_DEFAULTS_ROOT` | (plume-defaults) moves registration keys under another HKCU key, for tests |
| `PLUME_SUITE_LANG`, `PLUME_SUITE_THEME`, `PLUME_TEST_FILES`, `PLUME_TEST_SAVE`, `PLUME_TEST_FOLDER` | read by plume-ui (language and theme override; answers of the open, save and folder dialogs). Documented in the plume-ui crate. |

## Cargo feature

`test-hook` (`= ["plume-ui/test-hook"]`): compiles `src/test_hook.rs` and `src/samples.rs`, makes `print::run` a no-op that reports how many pages would print. Never in a published build.

## Test socket (`src/test_hook.rs`)

Started only when the feature is on and `PLUME_PDF_TEST_PORT` parses as a port. TCP on `127.0.0.1:<port>`, one JSON object per line in, one JSON line out; each command runs on the UI thread (timeout 60 s → `{"error":"timeout"}`). Unknown → `{"error":"unknown command"}`.

| `cmd` | Fields | Does / answers |
|---|---|---|
| `state` | – | `selected_text`, `selected_old`, tabs (`old`: the annotations of the file; `protect`; name, path, status, pages, editable, readonly, dirty, zoom, fit, sx, sy, ver, texts_ready, chars, outline, fields with pending values, annots, file_annots, rotations, first line of each page's text, sel, found, found_i, undo), cur, page, tool, selected, modal, menu items, toast, search, settings, lang, a translated text, signature, edit_for, inflight, render_pending, view, dark, log, hwnd |
| `hits` | – | every clickable `{id, rect}` (`id` is the `Debug` of `Hit`, e.g. `Btn("open")`, `Thumb(2)`) |
| `click`, `rclick` | `id` | move + press (+ release) at the centre of that hit |
| `type` | `text` | sets the edit box text and sends `EditChanged` |
| `key` | `vk`, `ctrl`, `shift` | Enter/Escape go to the edit box when one is visible or focused, else a normal key |
| `make_samples` | `dir` | writes `report.pdf` (8 pages + outline), `appendix.pdf`, `form.pdf`, `protected.pdf` (password `plume`) |
| `make_showcase` | `dir` | writes `Annual report 2026.pdf` and `Frequent traveller card.pdf` (`samples::report`, `samples::form`) |
| `open` | `path` | opens it |
| `password` | `pw` | types it in the password dialog and confirms |
| `zoom` | `z` or `fit` (`width`/`page`) | answers `zoom` |
| `page` | `n` | go to page n (0-based) |
| `scroll` | `y` | scroll to that content y |
| `search` | `q` | opens search, runs it; answers `found` |
| `next` | `back` | next/previous match |
| `tool` | `name` (`Select`, `Highlight`, `Note`, `Ink`, `Text`, `Sign`, else hand) | sets the tool |
| `drag`, `place` | `page`, `from`/`to` or `at` (page points), optional `wave` | mouse drag (8 steps) or click on a page; error `point not on screen` |
| `mdrag` | `from`, `to` (window coordinates), `ctrl` | mouse drag in 10 steps |
| `wheel` | `at`, `dy`, `ctrl`, `shift` | wheel event; answers zoom and `page_at` |
| `page_at` | `at` | page and page point under a window point |
| `set_signature` | `strokes` | saves a signature |
| `merge` | `paths` | `App::merge_paths` |
| `save_as` | `path` | `App::save_to` |
| `extract` | `pages`, `path` | `App::extract_to` |
| `split` | `ranges`, `dir` | `App::split_to`; answers `files` |
| `rotate` | `delta` (default 90) | rotates target pages |
| `delete` | – | deletes target pages |
| `select` | `pages` | sets the thumbnail selection |
| `move` | `pages`, `to` | `App::move_pages` |
| `fill` | `name`, `value` (bool, string, array of option texts; radio: state name or `Off`) | `App::set_field` |
| `set` | `key`, `value` | sets one settings key through serde, then `settings_changed` |
| `print` | – | `App::print` (test build: toast "print skipped") |
| `close_tab` | `i`, `force` | `App::close_tab` |
| `switch` | `i` | `App::switch_to` |
| `repaint` | – | repaint |
| `break_protection` | – | sets a default (unwritable) `EncryptionState` on the tab's document, to show the "protection can't be kept" question |
| `protection` | `path`, `pw` | how a file on disk is protected: version, revision, permission bits |
