# create: features
Read this when you need to know what Plume Create does for the user, which code does it, and its limits and defaults.

Paths start at `apps/create/src/`. `App` is `ui/mod.rs`.

## Start page (`ui/home.rs`, `App::paint_home`)

| Feature | Code | Limits / defaults |
|---|---|---|
| Open a photo or project | `Act::Open` → `plume_ui::dialogs::pick_files` → `App::open_path` | several picked: the first is the document, the others are placed in it (`App::place_files`) |
| Presets (new blank design) | `templates::PRESETS` (7) → `App::new_design` → `templates::blank` | blank = one locked white `ShapeKind::Rect` layer named "Background" |
| Custom size | `Hit::Act(Act::StartCustom)` on home opens `Dialog::Custom` with `Settings::custom_w`/`custom_h` (default 1600 × 1200) | fields clamp 1..16000; saved back to settings on Create |
| Templates | `templates::TEMPLATES` (5) → `App::start_template` → `templates::template` | words in English or French (or another language through `i18n_more::tr`), previews rendered once at 180 DIP high (`ensure_template_previews`) |
| Recent files | `Settings::recent` (8 max), only those that still exist | cards with a small picture (photos) |

Presets: `post` 1080×1080, `portrait` 1080×1350, `story` 1080×1920, `tiktok` 1080×1920, `thumb` 1280×720, `a4` 2480×3508, `banner` 1500×500.
Templates: `story-sale` 1080×1920, `quote` 1080×1080, `thumb-bold` 1280×720, `poster-event` 2480×3508, `banner-clean` 1500×500. All fonts are "Segoe UI"; the background layer of each is locked. A title (`B::title`) that would wrap in a longer language gets smaller instead, so it never covers what is under it.

## Opening pictures (`wic.rs`)

- `wic::open`: first frame only, what is left of the EXIF orientation applied (`plume_ui::colour::turn`: nothing for HEIC and AVIF, which Windows already turned; `transform_of`), long side brought down to `wic::MAX_SIDE` = 8192 with the Fant scaler. Colours of another space (Display P3, Adobe RGB, CMYK: an embedded profile or EXIF) are brought to sRGB (`plume_ui::colour::to_srgb`).
- Extensions accepted (`wic::OPEN_EXT`): png jpg jpeg jpe jfif webp bmp dib gif tif tiff heic heif avif ico jxr. A missing codec (HRESULT `0x88982F50`) is reported as "Windows has no codec for this format".
- A photo opens as a new document its size, one image layer named after the file stem (`App::start_picture`).

## Layers (`engine/doc.rs`)

Kinds: `Kind::Image`, `Kind::Text`, `Kind::Shape`, `Kind::Group`. Every layer has `visible`, `locked`, `opacity`, `blend` (16 `Blend` modes), `xf` (box, rotation, mirror), `adj` (adjustments + look), optional `mask`.

| Feature | Code | Notes |
|---|---|---|
| Add text | `Act::AddText` (at 15 % / 40 % of the canvas) or Text tool click → `App::add_text_at` | size = min side / 12 (≥ 12), weight 700, box width 70 % of canvas (≥ 4 × size), height measured; name = first line, 24 chars |
| Add shape | `Act::AddShape` (square 40 % of min side, centred; line/arrow become rect) or Shape tool drag → `App::add_shape` | fill = current colour; stroke width min side / 160 (lines: / 120), ≥ 2 |
| Place photo(s) | `Act::Place`, drop, paste of files → `App::place_paths` → `App::place_images` | fitted to 80 % of canvas, never enlarged, one at its own size on whole pixels (`ops::sharp`); several (picked, dropped or pasted): one undo step, each offset by min side / 40 |
| Duplicate | `Act::Duplicate` (Ctrl+J) → `ops::duplicate` | offset min side / 40, new ids (`ops::renumber`) |
| Delete | `Act::Delete` (Del, Backspace) | locked layers skipped; with a selection on an image layer it clears the selection instead |
| Group / ungroup | `ops::group`, `ops::ungroup` | group needs layers of one list; ungroup multiplies child opacity by the group's and ANDs visibility |
| Reorder | `Ctrl+[`/`Ctrl+]` → `ops::step`; to top/bottom `Act::ToTop`/`ToBottom` → `ops::move_to`; drag in the list → `App::drop_place` | a group cannot go into itself |
| Visibility, lock | `Hit::LayerEye`, `Hit::LayerLock` | each an undo step; lock icon shows on hover |
| Rename | double-click a row → `Field::LayerName` | |
| Flip | `Act::FlipH`, `Act::FlipV` → `ui::flip` | groups mirror children across the group's centre; rotation is negated; locked layers stay |
| Place and size typed | Move tool's bar, `App::geo_set` | X, Y (the corner seen, of a turned layer too), W, H in pixels, one undo step each |
| Turn the whole picture | `Act::Turn(right)` (R, Shift+R, the menu, the crop bar, the panel's Canvas section) → `ops::quarter_turn` | canvas sides swapped, every layer turned with it (locked and hidden ones too), no pixel drawn again: four turns give the same document; the selection goes, a crop frame turns along (`CropState::quarter_turn`) |
| Align / distribute | `ops::align`, `ops::distribute` | one layer: to the canvas; several: to their union; distribute needs 3+; locked layers count but stay |
| Blend mode | `Hit::BlendMenu` → `Popup::Blend` | applies to all selected |
| Opacity, rotation | sliders `Sl::Opacity` (0-100 %), `Sl::Rotation` (-180..180) | rotation of a group turns children around its frame centre |
| Masks | `Act::MaskAdd` (white, or from the selection), `Act::SelToMask` (takes the place of the mask there is, one undo step), `Act::MaskInvert`, `Act::MaskDelete`, `Act::MaskPaint` ("Paint the mask": the eraser, on the mask), switches `Tg::MaskOn` and `Tg::SeeMask` (`mask_veil`: red where it hides, on the screen only) | not on groups; mask size = picture pixels, else box size clamped 1..4096 (`mask_size`) |

## Tools (`ui::Tool`, rail order, key)

| Tool | Key | What it does | Code |
|---|---|---|---|
| Move and transform | V | pick (top-most visible unlocked; a group child selects the group, Ctrl: the child), Shift toggles; drag moves with snapping; 8 scale handles + turn handle; double-click a text edits it | `canvas_down`, `canvas_move`, `scale_drag` |
| Select | M (L: lasso) | rectangle, ellipse, lasso; Shift: square/circle; then Deselect, Invert, Fill, Clear, To layer, To mask, Crop | `Drag::Marquee`, `Drag::Lasso`, `Selection::new` |
| Crop and straighten | C | ratio Free / Original / 1:1 / 4:5 / 9:16 / 16:9; straighten ±45° (frame shrinks to avoid empty corners, the ratio kept; less of a turn or another ratio starts from the frame before it: `CropState::settle`); Enter applies, Esc cancels | `CropState`, `crop_drag`, `App::apply_crop`, `ops::crop` |
| Brush | B | paints on the selected image layer, else a new canvas-size "Painting" layer above the selection | `App::paint_layer`, `paint::Brush::Paint`; on a mask (`App::on_mask`): `Brush::Show` |
| Eraser | E | needs a selected unlocked image layer; on a mask, any unlocked layer that is not a group | `Brush::Erase`; on a mask (`App::on_mask`): `Brush::Hide` |
| Fill | G | image: flood fill with tolerance (default 15 %); shape/text: recolour (fill, or stroke for line/arrow); where nothing free is under the pointer, a locked shape (the background of a new design) | `App::bucket`, `paint::flood_fill` |
| Eyedropper | I | colour of the composited document; transparent ignored; stored opaque | `Renderer::pick` |
| Text | T | click empty: new text; click a text: edit it | `canvas_down` |
| Shapes | U | drag draws; click without drag makes a shape 25 % of min side; Shift keeps proportions (lines: 45° steps); tool returns to Move | `Drag::NewShape` |
| Clone and heal | S | Alt+click sets the source; segmented Clone / Heal | `Brush::Clone`, `Brush::Heal` |
| Remove background | K | button runs the remover on the selected photo; brush Erase (hide) / Restore (show) paints the mask; Tolerance slider (default 50 %) | `App::remove_background`, `cutout::remove_background`, `Brush::Hide`/`Show` |
| Hand | H, or hold Space, or middle button | pans | `Drag::Pan` |

Brush options (shared by Brush, Eraser, Clone, Cutout): size 1..500 (default 40), hardness 0..100 % (default 70), opacity 1..100 % (default 100; Cutout always paints at 1.0). `[` / `]` divide / multiply the size by 1.2.

## Text layers (`TextL`)

Font from the installed families (`DwText::families`, names starting with `@` dropped), searchable list drawn in each font. Size 4..800, weights Thin 300 / Regular 400 / Semi 600 / Bold 700 / Black 900, italic, align left/centre/right, colour, letter spacing -20..100, line height 0.6..3.0, outline (default black, width size/16), shadow (default alpha 150 black, offset y size/14, blur size/8). Side handles change wrap width (height follows, `App::refit_text`); corner handles scale letters.

## Shape layers (`ShapeL`)

Rect (corner radius 0..500), ellipse, line, arrow. Fill on/off, solid or linear gradient (second colour default `#FF8A3D`, angle 0..360, default 90), outline on/off (default black, width 6 when it was 0), thickness 0..100.

## Adjustments and looks (Adjust / Looks tabs)

13 sliders in 4 groups (`ui/panel.rs` `ADJ`): Tone (Exposure, Brightness, Contrast), Colour (Saturation, Vibrance, Temperature, Tint), Levels (Black point, White point, Midtones = gamma 0.2..3.0), Details (Sharpen, Blur, Vignette). "Reset adjustments" keeps the look. 12 look tiles (Original + `Look::ALL`), previewed on the whole document at 150 px, Strength 0..100 %. Choosing a look with strength 0 sets it to 100 %.

## Copy, cut, paste, drop (`ui/mod.rs` "the clipboard")

- Ctrl+C: picture of the selected layers alone (or the whole document), cut to the selection if any, else to the layers' opaque pixels; never beyond the canvas. Also remembers the layers in `OwnClip` (not when a selection limited the copy).
- Ctrl+X: copy then `Act::Delete`. With a selection: the part copied is cleared in the photos selected; a text, a shape, a group or a locked layer among them: refused, nothing copied ("Select a photo layer first").
- Ctrl+V: own layers come back as editable layers (offset when the originals are still there, centred when their place is not on this canvas); a picture becomes a layer (back at its origin if on canvas, else fitted and centred) or a new document, not saved yet, on the start page; Explorer files act as a drop.
- Drop: a `.plumecreate` replaces the document (asks about unsaved changes); pictures become layers centred where they fell; on the start page the first picture that opens is the document.

## Save, export, close

- Save (Ctrl+S) / Save as (Ctrl+Shift+S): `.plumecreate`, extension forced; title shows `name •` when dirty. Written on a thread: one can go on working ("Saving…", then "Project saved"); what is changed meanwhile stays to be saved.
- Export (Ctrl+E): `Dialog::Export` PNG / JPEG / WebP, width/height kept proportional (`project::export_size`, max 16000 a side), 50 / 100 / 200 %, quality 1..100 (default 90). Never overwrites ("name (2).png"). It is made on a thread (one can go on working, the PC stays awake).
- Unsaved changes: closing, Home, Open, dropping a project ask Save / Don't save / Cancel (`Dialog::Unsaved`); a name or a number still being typed counts (`App::take_field`). "Don't save" then nothing opened: the document stays, still not saved.
- After a crash, a power cut or a restart of Windows, the next start offers the copy kept of a design that was not saved (at most a minute old): see [data.md](data.md), "Recovery copies". "Later" leaves it on the start page, marked "Not saved".

## View

Zoom 2 %..3200 % (`App::zoom_to`), Ctrl+wheel ×1.15 per notch, buttons ×1.25, Fit (64 DIP margin), 100 %. Rulers (default on), grid (default off, 50 px, drawn only when cells ≥ 6 DIP), snapping (default on, 6 DIP; Alt disables while dragging). Status bar: size, zoom, toggles, pointer position, shortcuts button.

## Settings dialog

Theme System / Dark / Light; Language: System or any `plume_ui::lang::ALL` entry. Accent: `ACCENT_DARK` `0xee5fb5` / `ACCENT_LIGHT` `0xc0267f` unless `plume_ui::look::accent` gives one.
