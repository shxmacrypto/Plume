# create: traps
Read this when something in Plume Create looks wrong or odd before you "fix" it, or before a change that might break an invariant.

Paths start at `apps/create/src/`.

## Invariants

- **Every document edit is an undo step and sets `dirty`.** Use `App::change` or keep `before` and call `App::commit`. Close, Home, Open and project drops only ask about unsaved changes when `dirty` is true (`ask_unsaved`).
- **`ver` must move on any visible change.** The canvas bitmap, layer thumbnails and look previews are keyed on it (`Frame.key`, `thumbs`, `looks`).
- **Pictures are shared `Arc`s.** Undo steps, duplicates and project saving rely on pointer identity: `ImageL`/`Mask` `PartialEq` compare pointers; `project::to_string` stores each pointer once; `History` counts bytes per pointer. Edit pixels through a new `Arc` or `Arc::make_mut` on a sole owner, never through a shared one.
- **A stroke must be the sole owner of the picture it paints.** `stroke_to` swaps the layer's `Arc` for an empty placeholder before `Stroke::to`, so `Arc::make_mut` does not copy the whole picture on every mouse move (`before` holds the other reference). Then `Renderer::refresh` updates mip levels of that same allocation.
- **Layer reach.** Anything drawn beyond the layer box must be counted in `Layer::pad` (bounds) or `own_spread`/`spread` (blur, sharpen); otherwise screen tiles and export bands cut it. Tests `parts_match_the_whole_when_sharpened` and `blur_inside_a_group_is_not_cut` guard this.
- **Esc during a drag is a true cancel.** Move, scale, rotate, new shape and stroke drags keep `before`; `App::cancel_drag` puts it back with `dirty` as it was when the drag began (`drag_dirty`). Anything a drag creates at its start (a painting layer, a mask) is made without an undo step of its own, so the cancel leaves nothing behind.
- **A refused change leaves no trace.** Grouping is tried on a copy (`Act::Group`); refused, nothing changes and no step is kept.
- **Temporary files have names of their own** (`project::temp_beside`, `create_new`): nothing beside a saved or exported file is ever written over.
- **A recovery copy is only deleted when its document is safe**: saved, exported does not count, or left by an answer of the user. `Keeper::forget` also stops a write still going on (`wanted`), so a copy never comes back after it.
- **Ids stay unique.** Pasted or duplicated layers go through `ops::renumber`; `project::read` raises `next_id` above any id in the file.
- **Number fields accept only finite numbers** (`typed_number`): a NaN in the document becomes `null` in JSON and the project would not open (comment; `project::mend` repairs such files from before 1.9.0).

## Decisions and their reason

| Decision | Reason (source) |
|---|---|
| PNG encoder/decoder written in `engine/png.rs` for projects | a project opens the same on any PC (module comment) |
| PNG decode limits 16384 side, 2²⁸ pixels, inflate capped | a hostile project cannot blow up memory (`bad_pictures_are_refused`, comment R1) |
| `MAX_CANVAS` 16000; projects above refused | the size fields stop at 16000 (comment) |
| Photos opened at most 8192 on the long side | memory and speed (`wic::MAX_SIDE` comment) |
| Export in bands (`BAND_PX`) | never hold the whole picture in f32 (comment) |
| WebP lossless with colour rounding below quality 95 | the pure-Rust encoder only writes lossless; rounding makes files smaller (wic module comment) |
| JPEG flattened on white, straight pixels to encoders | JPEG has no alpha; faint pixels keep their colour (comments, `faint_pixels_keep_their_colour`) |
| Exports never overwrite, name checked twice | a file that appeared meanwhile is not replaced (comment in `export_bands`) |
| Copy puts PNG and DIB; paste tries PNG, then DIB, then files | PNG keeps alpha; some apps know only DIB; a DIB with zero alpha everywhere is opaque (clip module comment) |
| `OwnClip.seq` compared with `GetClipboardSequenceNumber` | own layers come back editable only while the clipboard still holds our copy |
| Test builds mark their clipboard copies excluded from history | keep tests out of clipboard histories (comment in `clip::copy`) |
| Background remover is not AI | no small pure-Rust model good enough on CPU (README); works from border colours |
| Text box height follows the words | `refit_text` after every text-shaping change, top edge kept |

## Windows quirks handled

- `WM_CLOSE` intercepted in the window hook so unsaved changes can be asked about; a minimized window is brought to front first unless `PLUME_CREATE_NOACTIVATE`.
- Drop point from `DragQueryPoint` is in physical pixels: divided by `cx.scale`.
- `OpenClipboard` retried 10 × 20 ms (another app may hold it); decoding happens after closing it.
- WIC error `0x88982F50` (component not found) mapped to "no codec".
- The render target can be recreated (device lost, DPI): every Direct2D bitmap cache is dropped when `draw::target_id` changes.
- Space-to-pan reads `GetKeyState(0x20)` directly at mouse down.

## Looks wrong, is right

- A group's own `xf` is `Xf::new(0,0,0,0)`: groups are drawn and framed from their children (`Layer::frame`). Its `xf.rot` only remembers the rotation slider value.
- `Doc::pick` ignores pixel transparency: clicking an empty corner of a photo's box picks it.
- Undo keeps whole `Doc` copies; it is cheap because pictures are shared.
- `Act::Delete` with a pixel selection on an image layer clears pixels instead of deleting the layer.
- Brush on a text or shape layer creates a new "Painting" layer instead of refusing.
- The Shape tool calls `hist.forget_last` right after `add_shape`: the drag's `before` (taken before the add) becomes the single undo step.
- `File.version` is written but never read.
