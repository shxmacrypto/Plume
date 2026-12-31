# create: card
Read this first for any change to Plume Create, the photo editor and design app.

Plume Create (`apps/create`, package and program `plume-create`, `plume-create.exe`): photo editing and graphic design with layers (picture, text, shape, group), masks, 16 blend modes, adjustments, looks, a background remover, templates. Window mark `PlumeCreateWindow` (single instance). Project files `.plumecreate` (JSON + PNG in base64). Offline. Threads: the UI thread, one each for saving, exporting and the recovery copy; `img::par_rows` fans pixel work out to scoped threads; a test-socket thread in `test-hook` builds.

| To change | Open (item) | Read |
|---|---|---|
| How layers look (compositing, blend, adjustments, looks, shapes) | `engine/render.rs` `Renderer::layer`, `engine/blend.rs`, `engine/adjust.rs`, `engine/shape.rs` | [internals-compositor.md](internals-compositor.md) |
| Text drawing, outline, shadow | `text.rs` `DwText`, `engine/textfx.rs` `compose` | [internals-text.md](internals-text.md) |
| Brush, eraser, clone, heal, fill, selections, background remover | `engine/paint.rs` `Stroke`, `engine/select.rs`, `engine/cutout.rs` | [internals-painting.md](internals-painting.md) |
| Move, scale, rotate, crop, snap, groups, undo | `ui/canvas.rs` `scale_drag`, `engine/ops.rs`, `engine/history.rs` | [internals-geometry.md](internals-geometry.md) |
| Project file, settings, exports, clipboard formats | `engine/project.rs`, `settings.rs`, `wic.rs`, `clip.rs` | [data.md](data.md) |
| A panel, dialog, menu, shortcut | `ui/panel.rs`, `ui/popups.rs`, `ui/bars.rs`, `ui/events.rs` `key` | [ui.md](ui.md) |
| A command or tool | `ui/mod.rs` `App::act`, `ui::Tool`, `ui/canvas.rs` `canvas_down` | [recipes.md](recipes.md) |
| Start-up, state, undo flow, frame painting | `main.rs` `main`, `ui::App` | [architecture.md](architecture.md) |
| Command line, env vars, test socket | `main.rs`, `test_hook.rs` | [interfaces.md](interfaces.md) |

Other files: [features.md](features.md) (every user-visible feature with defaults), [tests.md](tests.md) (unit tests, Python UI tests), [traps.md](traps.md) (invariants, reasons, quirks).

Worst traps:
1. Edit the document only through `App::change` / `App::commit`: otherwise no undo step and `dirty` stays false, so closing does not ask.
2. Bump `ver` on any visible change, or the cached canvas bitmap is shown unchanged.
3. Pictures and masks are shared `Arc`s compared by pointer; never mutate one that another undo step holds.
4. Anything drawn past a layer's box must be in `Layer::pad` or `own_spread`, or tiles and export bands cut it.
5. Interface text goes through `i18n::tr` in English; do not edit `i18n_more.rs`.
