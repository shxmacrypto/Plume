# create: architecture
Read this when you change start-up, the window's state, how a change becomes an undo step, or how drawing reaches the screen.

Paths start at `apps/create/src/`.

## Start-up (`main.rs` `main`)

1. `plume_defaults::switch(&plume_defaults::CREATE, args)`: `--register-defaults`, `--register-links`, `--unregister-defaults` run and exit with 0/1.
2. `file` = first argument that is an existing file.
3. Unless `PLUME_CREATE_TEST_PORT` is set, `launch::start` passes the quoted path or an empty string to an existing `PlumeCreateWindow`. It receives `Event::Opened`.
4. `SetProcessDpiAwarenessContext(PER_MONITOR_AWARE_V2)`, `OleInitialize`, `CoInitializeEx(COINIT_APARTMENTTHREADED)`.
5. `Settings::load`, `i18n::set(&set.lang)`, `Gfx::new()` (panics "Direct2D" on failure).
6. `window::create` with title "Plume Create", size 1360 × 860, min 980 × 620, background `0x1c1c1e` (dark) / `0xf2f2f7`, `activate` false when `PLUME_CREATE_NOACTIVATE` is set. Handler: `ui::App::new`.
7. `win.mark(MARK)`, `DragAcceptFiles`, a window hook (`set_hook`):
   - `WM_CLOSE`: `App::ask_close`; true keeps the window (returns `LRESULT(0)`) and shows `Dialog::Unsaved(Then::Close)`.
   - `WM_DROPFILES`: `dropped()` reads paths and the drop point, then `sender.send` calls `App::dropped` with the point divided by `cx.scale` (DIP).
8. A file from the command line: `App::open_path`.
9. `test_hook::start(win)` in `test-hook` builds, then `window::run()`.

## Threads

- UI thread: the document, rendering for the screen, opening files, clipboard, background remover. No worker thread holds state.
- One thread each, on a clone of the document (its pictures are shared): saving a project (`App::save`), an export (`App::export_now`), the recovery copy (`Keeper::keep`), the small pictures of the start page.
- `png::strips`: scoped threads (half of the processor, 1..8) shrink a project's pictures.
- `img::par_rows`: scoped threads (`available_parallelism`, clamped 1..16) split rows in bands of `rows / (threads*2)` for the compositor, blur, shapes; below 32 rows it runs inline.
- Test hook: one listener thread on `127.0.0.1:<PLUME_CREATE_TEST_PORT>`; each command is sent to the UI thread with `Sender::send` and waited for (60 s).

## State (`ui::App`)

| Field | Meaning |
|---|---|
| `editing` | false = start page |
| `doc: Doc`, `ver: u64` | document; `ver` bumps on any change (cache key for canvas, thumbnails, look previews) |
| `hist: History` | undo/redo of whole `Doc` copies |
| `path`, `name`, `dirty` | project file, display name, unsaved flag |
| `sel: Vec<Id>` | selected layers; first = `primary()` |
| `selection: Option<Selection>` | pixel selection (marching ants) |
| `tool`, `sel_mode`, `new_shape`, `heal`, `cut_restore`, `fill_tol` (0.15), `cut_tol` (0.5), `colour` (`#DB2B9A`), `colour2` (white), `clone_src`, `clone_offset` | tool state, not saved |
| `view: View` | `zoom` (DIP per doc pixel), `ox`/`oy` (doc origin in window) |
| `renderer: Renderer` | compositor with picture mip cache and text cache |
| `frame: Option<Frame>` | last canvas bitmap and its key |
| `drag: Option<Drag>` | the gesture in progress (13 kinds) |
| `crop: Option<CropState>` | crop frame while the Crop tool is on |
| `popup`, `dialog`, `field`, `field_before` | overlays; `field_before` = doc before typing/slider/colour edits |
| `thumbs`, `looks`, `tpl_bitmaps`, `recent_bmps`, `font_formats` | Direct2D caches, dropped when the render target changes (`rt_id`) |
| `own_clip: Option<OwnClip>` | last own copy: clipboard sequence number, layers, origin |
| `drag_button` | the button that began `drag`: only it ends it |
| `closing` | set once the user chose to close |

## Change flow and undo

- `App::change(label, f)`: clone doc, run `f`, `hist.push(before, label)`, `touch()` (ver+1, dirty), drop vanished ids from `sel`.
- Multi-move edits keep `before` and call `App::commit(before, label)` at the end: drags (`canvas_up`: "move", "scale", "rotate", "add shape", "paint"), typing (`end_field` → "typing"), sliders and colour picks (`settle` → "change", only if layers or size changed).
- During a drag the doc is changed live and `ver` bumped; `ui::Drag` variants keep `orig` copies so each move restarts from the original (no drift).
- `History` (`engine/history.rs`): `max_steps` 80, `max_bytes` 1,500,000,000 counting each distinct `Arc` picture/mask once across undo and redo; oldest steps dropped (always keeps one).

## Painting a frame (`Handler::paint` in `ui/mod.rs`)

Order: clear → editor (`paint_editor`: stage fill, `paint_canvas`, rulers, options bar, rail, status, panel) or `paint_home` → `paint_dialog` → `paint_popup` → `paint_toast` → `paint_caption` → `place_field` (positions the Win32 edit box over the field's hit rectangle). `hits` is rebuilt each frame; later `hits.add` wins (popups and dialogs on top).

Canvas (`ui/canvas.rs` `paint_canvas`):
1. Visible region in device pixels = stage ∩ document at scale `zoom × dpi`. When straightening, the whole document is drawn and turned.
2. If the region exceeds 12,000,000 pixels the scale is reduced to fit (drawn smaller, stretched).
3. Cache key `(ver, scale bits, region, turned)` + `rt_id`; on miss `Renderer::render` → `Buf::to_bgra` → `draw::bitmap`; `last_render_ms` recorded.
4. Overlays: checkerboard, grid, hovered-layer outline, selected frames, handles (`HANDLE_UV`, turn handle 28 DIP above), smart guides (`0xff2d95`), selection ants, crop shade and thirds, brush circle, clone source cross.

Animation: `cx.animate` while a selection or marquee/lasso exists (ants step 0.4 per frame, period 8) and while a toast shows (4.5 s).

## Results back to the window

`App::save` gives the document to a thread and waits 150 ms: a small project is saved when it returns, a large one says "Saving…" and goes on without the window (`App::saving`). The end comes through `Sender` to `App::written`: name, path, recent list; `dirty` goes only if `ver` is still the one written, name and path only if the document is still that one (`doc_no`). What was asked for with "Save" in the unsaved question waits in `Saving::then`. `App::saved` waits for the end: before another save, before the unsaved question (so Ctrl+S then Alt+F4 closes without asking), at `Event::Close` and `EndSession`. Other long work (background remover, big paste) blocks the window. Messages from other processes arrive as `Event::Opened(line)`; drops via the hook and `Sender`.

## Shutdown

`WM_CLOSE` → `ask_close`; if not dirty (or `closing`), the window closes. `Event::Close` saves settings (`Settings::save`), which keeps brush size changed with `[`/`]`. No temp files are left (exports and saves rename their temp file).
