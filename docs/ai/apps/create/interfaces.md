# create: interfaces
Read this when you need Plume Create's command line, single-instance message, file associations, environment variables, cargo features or test socket.

Paths start at `apps/create/src/`.

## Command line (`main.rs`)

```
plume-create.exe [file]                 open a photo or a .plumecreate project
plume-create.exe --register-defaults    register as a default app (plume_defaults::CREATE), exit 0/1
plume-create.exe --register-links       plume_defaults::register_links, exit 0/1
plume-create.exe --unregister-defaults  remove the registration, exit 0/1
```

The switches are matched on the first argument only, case-insensitively (`plume_defaults::switch`). `file` is the first argument that names an existing file; other arguments are ignored.

## Single instance

Window mark `"PlumeCreateWindow"` (`MARK`). A second start finds it, or waits for it when both start at the same moment (`plume_ui::launch::start`), and hands it `"\"<path>\""` (or an empty string), then exits. The receiver (`Event::Opened` in `ui/events.rs` `handle`):
- a picture while editing → placed as a layer;
- a project while the document is dirty → `Dialog::Unsaved(Then::Files)`;
- otherwise `open_path`; then the window comes to the front.

Skipped when `PLUME_CREATE_TEST_PORT` is set (tests run several instances).

## File associations

`plume_defaults::CREATE`: app "Plume Create", key `Create`, exe `plume-create.exe`, ProgID `PlumeCreate.Project` ("Plume Create project") for `.plumecreate`, primary `plumecreate`. Registry details: see the plume-defaults documentation. Photos are not claimed by Create (Plume Media claims them).

## Drag and drop

`DragAcceptFiles` on the main window; `WM_DROPFILES` handled in the window hook (`main.rs`), point converted to DIP and passed to `App::dropped`. Accepted: `.plumecreate` and `wic::OPEN_EXT` extensions.

## Environment variables

| Variable | Effect |
|---|---|
| `PLUME_CREATE_DIR` | data folder instead of `%LOCALAPPDATA%\Plume\Create` |
| `PLUME_CREATE_NOACTIVATE` | window created without activation; `ask_close` does not bring it to front |
| `PLUME_CREATE_TEST_PORT` | test socket port (only with feature `test-hook`); also disables single instance |
| `LOCALAPPDATA` | base of the data folder |

Theme "system" and language "system" follow the suite through `plume_ui::look::dark("system")` and `plume_ui::lang::Lang::system()` (see plume-ui docs).

## Network

None. Nothing is contacted.

## Cargo

Package `plume-create`, binary `plume-create`. Feature `test-hook` = `plume-ui/test-hook` (never in a release). `build.rs` embeds `assets/brand/plume-create.ico`, version info and manifest via `tools/icon_res.rs` `embed_icon`. Logo for the title bar: `assets/brand/plume-create-256.png` (`LOGO`).

## Test socket (`test_hook.rs`, feature `test-hook`)

TCP on `127.0.0.1:<PLUME_CREATE_TEST_PORT>`, one JSON object per line, one JSON answer per line. The clipboard is then one of its own, in memory (`clip::pretend`). Each command runs on the UI thread; answer waits up to 60 s (`{"error":"timeout"}`). Unknown: `{"error":"unknown command"}`; bad JSON: `{"error":"bad json"}`.

| `cmd` | Fields | Does |
|---|---|---|
| `state` | | JSON: `editing`, `doc` [w,h], `name`, `layers` (id, name, visible, locked, opacity, blend, xf, look, adjusted, mask, mask_on, kind), `sel`, `tool`, `mask_paint` (the brush and the eraser are on the mask), `see_mask`, `tab`, `selection`, `crop`, `history` [undo, redo], `ver`, `dirty`, `saving` (a project is being written), `view`, `stage`, `dialog`, `popup` (80 chars), `field`, `toast`, `colour`, `fonts` (count), `render_ms`, `frames`, `log` (last 60 notes), `hwnd`, `pid` |
| `ui_lang` | | `{"ui": code}` of `plume_ui::lang::current()` |
| `hits` | | every hit rectangle: `id` = `format!("{:?}", Hit)` |
| `click` | `id`, `clicks`, `ctrl`/`shift`/`alt` | move + down/up at the centre of that hit |
| `move` | `x`, `y` | mouse move |
| `drag` | `x`,`y`,`x2`,`y2`, `steps` (12), mods, `esc` | left-button drag; `esc`: Esc before letting go (cancels it) |
| `lost` | | the window is told that the button was let go elsewhere (`Handler::drag_lost`) |
| `mouse` | `x`, `y`, `button` (`Left`, `Middle`, `Right`), `down`, mods | one button going down or up, whatever the others do |
| `key` | `vk`, mods | key event |
| `wheel` | `x`,`y`,`dy` | wheel |
| `type` | `text` | sets the open field's text, then Enter (Ctrl+Enter for the multiline text field); `enter`: false leaves it in the field |
| `open` / `place` | `path` | `open_path` / `place_path` |
| `template` / `preset` | `key` | `start_template` / `new_design` with `templates::preset` |
| `slider` | `sl` (name of `Sl`, `Adj(n)`), `value` (as shown) | `slider_set`, one undo step when on the document |
| `export` | `path`, `format` (`Png`/`Jpeg`/`Webp`), `w`, `quality` (90) | `App::export_to`, returns the path written |
| `save` | `path` | `project::save`, waited for (Ctrl+S through `key` goes the real way) |
| `pixel` | `x`, `y` | `Renderer::pick` RGBA |
| `doc_to_win` | `x`, `y` | `App::to_win` |
| `repaint` | | repaint |
| `shot` | `file` (.bmp) | a picture of the window, taken where it is drawn: works on a desktop that is not seen, where PrintWindow gives white |

