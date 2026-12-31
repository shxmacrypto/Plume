# create: layer geometry, transforms, crop, snapping, layer tree, undo
Read this when you change how layers are placed, moved, scaled, turned, cropped, aligned, snapped, grouped, or how undo stores steps.

Files: `apps/create/src/engine/doc.rs`, `ops.rs`, `history.rs`; UI side `apps/create/src/ui/canvas.rs` (`canvas_move`, `scale_drag`, `crop_drag`), `ui/mod.rs` (`flip`, `to_doc`).

## Coordinates

- Document pixels, origin top left, y down. `Doc { w, h, layers (bottom first), next_id }`; ids from `Doc::id` (monotonic).
- `Xf { cx, cy, w, h, rot (degrees, clockwise), flip_x, flip_y }`: a w × h box centred on (cx, cy). `Xf::to_doc()` = local box (0..w, 0..h) → document: centre the box, mirror, rotate, translate. `Affine` is 2 × 3 (`apply`, `invert` (singular → zero matrix), `then` = self then other).
- `Layer::bounds()` = axis-aligned bounds of the box grown by `Layer::pad()` (text: effects reach; line/arrow: stroke_w × 2 + 2; others 1). Groups: union of children; `Layer::frame()` of a group = box around its children's boxes without `pad` (so a group lined up on an edge touches it; its own `xf` is not used for drawing; it is created as `Xf::new(0,0,0,0)`).
- `norm_deg` keeps angles in (−180, 180].
- Window ↔ document: `App::to_doc` (and through the crop angle while straightening), `App::to_win`.

## Hit testing

`Doc::pick(x, y)`: top-most visible, unlocked, non-group layer whose box contains the point (inverse transform, box only, no pixel alpha). Inside groups it returns the child; the Move tool lifts it to the outermost group (`App::top_of`) unless Ctrl is held.

## Move (`Drag::Move`)

Starts after 3 DIP. Shift locks to the main axis. With snapping (setting on, Alt not held) the union of moving frames is passed to `ops::snap` with `within` = 6 DIP / zoom and the grid step if the grid is shown. Each move restarts from `orig` copies, so no drift. Children of a selected group are not moved twice (`moving_layers`); locked layers are not moved. Last, `ops::sharp(layers, dx, dy)` rounds the shift so that the first photo at its own size and at a quarter turn lands on whole pixels (else it would be softened); placing and lining up go through it too.

`ops::snap`: candidate lines = canvas 0, centre, edge on each axis, plus left/centre/right (top/middle/bottom) of every other visible non-group layer not being moved (nor inside a moving group). The smallest shift of any of the box's three lines to a candidate line or to the nearest grid line wins if |shift| ≤ within. Returned `Snap { dx, dy, xs, ys }` lists the lines met (drawn as guides).

## Scale (`scale_drag`, handles 0..7)

- Handle numbering (`HANDLE_UV`): 0 TL, 1 T, 2 TR, 3 R, 4 BR, 5 B, 6 BL, 7 L; 8 = turn handle.
- One non-group layer: works in the layer's own turned axes; others: in the axis-aligned union frame. There a turned layer's own sides take their share of the stretch (`Layer::scale_about`: w × hypot(kx cos, ky sin), h × hypot(kx sin, ky cos)): exact at quarter turns, the nearest box in between (no skew).
- Minimum 2 doc px. Corners keep proportions when the selection holds an image, text or group, or several layers; Shift inverts that.
- Single text: corners scale letters (`Layer::scale_about` with √(kx·ky)); left/right sides change width and refit the height; top/bottom ignored. Single shape or image: box width/height changed directly. Several: `scale_about` from the opposite side or corner.
- Lines and arrows show only handles 3 and 7.

Esc during a move, scale, rotate or new-shape drag: `App::cancel_drag` restores the document and `dirty` from the drag's start (no undo step).

## Rotate (`Drag::Rotate`)

Angle from the frame centre to the pointer. One non-group layer: `xf.rot` = original + delta (Shift: snapped to 15° steps of the absolute angle). Several or a group: `rotate_about` the frame centre by delta (Shift: delta snapped to 15°). Rotation slider on a group turns its children around the frame centre and stores the value in the group's `xf.rot`.

## Flip (`ui::flip`)

Non-group: toggles `flip_x`/`flip_y` and negates `rot`. Group: each child is mirrored across the group's frame centre, then flipped itself (recursive).

## Crop and straighten (`ops::crop`, `CropState`)

`CropState { cx, cy, w, h, angle, ratio, base }` in document pixels; ratio index 0 free, 1 original, 2 1:1, 3 4:5, 4 9:16, 5 16:9. Handles 0..7 resize in the frame's axes (`crop_pulled`: min 8 doc px; ratio forced from the dragged side; at most `MAX_CANVAS`, both sides scaled down when a ratio is on), 9 (inside the frame) moves it. `base` = the frame as last made by hand (or the whole picture). A ratio or the Straighten slider (−45..45) goes through `CropState::settle`: the largest frame of the ratio in `base`, same middle, then shrunk so that none of its turned corners leaves the picture (a frame that already goes past the picture on purpose is left so). Back to 0° or to Free, `base` comes back. `App::resized` (from `commit`, `undo`, `redo`) drops the selection and starts the frame again when the canvas size changes. While the angle ≠ 0 the canvas draws the whole picture turned under a still frame.

`ops::crop(doc, cx, cy, w, h, angle)`: every top-level layer `rotate_about(cx, cy, −angle)` then `translate` so the frame's top left becomes (0, 0); canvas becomes round(w) × round(h). Not turned, both ends of each side are rounded instead, so layers move by whole pixels and photos stay sharp. At most `MAX_CANVAS` (`crop_size` gives the size beforehand). Layer pixels are kept (nothing outside is lost). `ops::resize_canvas` translates layers by whole pixels to stay centred.

`ops::quarter_turn(doc, right)`: canvas sides swapped, `ops::turned` on every layer's centre and ±90° on its `rot`, children of groups included. Nothing is drawn again: a photo at its own size stays exact.

## Layer tree (`ops.rs`)

- `step(id, up)`: swap with the neighbour in the same list.
- `move_to(id, parent, index)`: remove then insert (index adjusted when moving down in the same list); refused into itself or its own descendant. If the target list vanished it falls back to pushing on top and returns false.
- `group(ids, name)`: all ids must share a parent; the group takes the place of the top-most member.
- `ungroup(id)`: children in the group's place; child opacity × group opacity, visibility ANDed. Blend mode, mask and adjustments of the group are dropped.
- `duplicate(id, offset)`: deep clone, `renumber` (new ids for it and its children), placed just above.
- `onto_canvas(layers, w, h)`: layers about to be pasted whose union does not touch the canvas are brought to its middle together.
- `align(ids, to)`: 1 layer → to canvas; several → to the union of their frames. `distribute(ids, horizontal)`: 3+, equal gaps between first and last extents. In both a locked layer counts in the boxes but does not move.
- `ui::insert_above`: new layers go just above the selected one in its list, else on top.

## Undo (`history.rs`)

`History { undo, redo: Vec<(Doc, String)>, max_steps: 80, max_bytes: 1_500_000_000 }`. `push(before, label)` clears redo and trims: drop the oldest past 80 steps, then while the distinct pictures and masks of all stored docs (counted once per `Arc`) exceed `max_bytes`, drop the oldest (keeps at least one). `undo`/`redo` swap the current doc with the stored one. `forget_last` drops the last step (the Shape tool keeps one step for add + drag). Pictures are `Arc`, so a step costs only the pictures it changed.
