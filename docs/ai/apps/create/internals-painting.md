# create: painting, selections, fill, background remover
Read this when you change the brush, eraser, clone, heal, mask painting, flood fill, selections or the background remover.

Files: `apps/create/src/engine/paint.rs`, `select.rs`, `cutout.rs`; UI side `apps/create/src/ui/canvas.rs` (`start_stroke`, `stroke_to`, `bucket`) and `ui/mod.rs` (`fill_selection`, `selection_to_layer`, `remove_background`).

## Stroke model (`paint::Stroke`)

A stroke keeps `base` (the target as it was when the stroke began) and `cov` (per-pixel coverage so far, u8). Each dab only raises coverage (max), then the touched rectangle is recomputed from `base` and `cov` (`redo`). Result: opacity is never exceeded however often the brush passes, and eraser/clone always read the original pixels (module comment).

- `Target::Image(Arc<Img>)` or `Target::Mask(Arc<Gray>)`.
- `to_px`: document → target pixels = inverse of (picture px → box scale, then `xf.to_doc()`) (`App::target_px`). `ppd` = √|det| (target px per doc px). Brush radius in target px = size/2 × ppd (≥ 0.5).
- `Stroke::to(x, y)`: dabs every `max(r × 0.2, 0.5)` doc px along the segment from the last point; the remainder is carried.
- Dab profile: d = distance / r; t = clamp((d − hardness)/(1 − hardness)) with hardness ≤ 0.98; alpha = 1 − smoothstep(t).
- `dirty` = union of dab rectangles (target px) since it was last taken; `stroke_to` takes it at each move for `Renderer::painted`, which updates the smaller copies over it.

Per-pixel result (k = coverage × opacity × selection coverage at the doc point):

| `Brush` | Result |
|---|---|
| `Paint(c)` | premultiplied lerp base → c by k |
| `Erase` | base × (1 − k) |
| `Clone(dx, dy)` | lerp base → base sampled at (p − (dx,dy)) |
| `Heal(dx, dy)` | source colour + (soft(dest) − soft(source)), lerped by k; alpha lerped. `soft` = base RGB blurred once at radius max(size × ppd × 0.5, 2) when the stroke starts |
| `Hide` / `Show` | mask value lerped to 0 / 255 |

A selection pixel with coverage 0 is reset to the base (painting stays inside the selection).

UI wiring (`start_stroke`):
- Brush → `App::paint_layer`: the primary layer if it is an unlocked image, else a new transparent canvas-size image layer "Painting" above the selection, made as part of the stroke (`paint_layer(false)`: one undo step with the paint).
- Eraser, Clone → primary unlocked image layer, else toast "Select a photo or painting layer first".
- Cutout (mask) → primary unlocked non-group layer; adds a white mask first if none (part of the stroke's undo step); opacity forced to 1.0.
- Clone: Alt+click sets `clone_src` (doc point). Offset = (start − source) converted to target px at stroke start; it stays fixed for the stroke.
- While painting, the layer's `Arc` is replaced by an empty placeholder so the stroke's `out` is the only owner and `Arc::make_mut` edits in place (`stroke_to`); then `out` is put back. One undo step "paint" on mouse up, from the document as it was before the stroke began (new layer or mask included). Esc during the stroke puts that document back (`App::cancel_drag`).

## Flood fill (`paint::flood_fill`)

Scanline fill from the seed pixel; a pixel matches when each of R, G, B, A differs from the seed by ≤ tolerance × 255 (tolerance from `Sl::FillTol`, default 0.15). Pixels are blended toward the colour by the selection coverage (1 without selection). Returns None if nothing changed. `App::bucket` uses the picked layer under the point (`Doc::pick`): image → fill; shape → fill (stroke for line/arrow); text → colour. Locked or hidden layers are not picked.

`paint::fill_selection`: whole picture, lerp to colour (Fill) or toward transparent (Clear) by selection coverage. Fill uses `paint_layer` (may create a layer); Clear needs an image layer.

## Selections (`select.rs`)

`SelShape::Rect`, `Ellipse` (polygon of clamp((w+h)×0.6, 32, 720) points), `Poly` (lasso; a point added every 2 DIP of movement). `Selection::new` rasterises the outline over the whole document into `mask: Arc<Gray>` with `fill_poly`: 4 sub-rows per pixel, exact horizontal span coverage, even-odd crossings. `invert` flips `at()`; bounds of an inverted selection = whole canvas.

Marquee smaller than 2 DIP on either side → no selection. Lasso needs ≥ 3 points. Ctrl+A = rectangle of the canvas.

Using a selection:
- Copy limits the picture to it; masks from it (`mask_from_selection`) sample its coverage over the layer box; To layer (`selection_to_layer`) copies the primary image layer with alpha × coverage, its mask kept, named "<name> (copy)"; Crop to selection = `ops::crop` on its bounds (rotation 0).
- Delete on an image layer with a selection clears inside the selection.

## Background remover (`cutout::remove_background(img, tolerance) -> Gray`)

Not a trained model (module comment). Steps:
1. Work copy with long side ≤ `WORK` = 640 (`Img::resized`).
2. Border ring of max(ceil(min side × 0.02), 1) px; its non-transparent colours → k-means, 4 centres, 8 iterations, seeded evenly along the border samples.
3. Per pixel: distance to the nearest centre (RGB 0..1) and Sobel edge strength on luma (0.299/0.587/0.114).
4. Thresholds: `near` = 0.06 + t × 0.32, `wall` = 0.35 + t × 0.9 (t = tolerance 0..1, UI default 0.5).
5. Seeds: border pixels that are transparent or with distance < near × 1.6. Flood (4-neighbour) into pixels that are transparent or (distance < near and edge < wall).
6. Opening on the subject: erode 2, dilate 2 (removes thin lines where two background colours meet).
7. Subject specks smaller than max(w × h / 400, 4) pixels become background.
8. Mask = subject 1 / background 0, blurred radius 1.2; if downscaled, resampled bilinear to full size and sharpened: (v − 0.5) × 1.6 + 0.5.

`App::remove_background` sets (replaces) the primary layer's mask with the result (undo "remove background"), switches to the Cutout tool and shows a toast. The picture is never changed.
