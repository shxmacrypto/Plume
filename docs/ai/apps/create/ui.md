# create: ui
Read this when you change a control, a dialog, a menu, a shortcut, hit testing or the layout of Plume Create's window.

Paths start at `apps/create/src/ui/`. Every control is the kit's (`docs/ai/crates/plume-ui/parts.md`), tied to this app's hits in `widgets.rs` (`button`, `icon_btn` with its name, `slider`, `mini_slider`, `segmented`, `segmented_icons`, `switch`, `swatch`, `field_box`).

## Layout constants (`mod.rs`)

`RAIL_W` 60, `PANEL_W` 312, `OPTS_H` 48, `STATUS_H` 34, `RULER` 20, title bar `plume_ui::parts::TITLE_H` (44). Stage = window minus rail (left), panel (right), title + options bar (top), status bar (bottom), minus rulers when on (`App::stage`).

| Part | File, item | Contents |
|---|---|---|
| Title bar | `bars.rs` `paint_caption` | logo, "Plume Create"; editing: Home, doc name (+ " •" when dirty), Undo and Redo in the middle, "more" menu (`Hit::AppMenu`), Export; the window's buttons |
| Tool rail | `bars.rs` `paint_rail` | 12 tool buttons (`Tool::ALL`, their name and key as tooltip, a line between families), the two colours (`Ct::Brush`) and the arrow that swaps them |
| Options bar | `bars.rs` `paint_options` | the tool's name, its key, then its options (see below); a hint only in the room left (`bar_hint`: one or two lines) |
| Status bar | `bars.rs` `paint_status` | zoom −, % (click = 100 %), +, Fit; Grid, Rulers, Snapping; "{w} × {h} px", pointer position; keyboard button |
| Rulers | `bars.rs` `paint_rulers` | label step ≈ 80 DIP rounded to 1/2/5/10 × 10ⁿ, 5 sub-ticks; vertical labels written one digit per line (max 5); pointer marked in accent |
| Right panel | `panel.rs` `paint_panel` | tabs Layer / Adjust / Looks (`Sg::Tab`), scrolling properties; the layers below, 46 % of the client height clamped 230..460 (`App::layers_h`) |
| Start page | `home.rs` `paint_home` | `paint_ways` ("Edit a photo" card, "Start a design" grid: 7 presets + Custom), `paint_templates` (all in one row), `paint_recent` (cards; photos read small on a thread, `App::recent_pics`); scrolls (`home_scroll`) |
| Toast | `bars.rs` `paint_toast` | 4.5 s, bottom centre |

## Options bar per tool

- Brush/Eraser/Clone/Cutout: Clone has Clone/Heal (`Sg::CloneMode`); Cutout has "Remove background" and Erase/Restore (`Sg::CutMode`); Brush has the colour; Brush and Eraser on a layer with a mask choose Layer or Mask (`Sg::PaintOn`, `App::mask_paint`; no colour on a mask; in a small window two icons, and no colour); then sliders on one line, their value typed with a click: Size, Hardness, Opacity (Cutout: Tolerance).
- Fill: colour, Tolerance. Select: shapes (`Sg::SelMode`); with a selection, Deselect, Invert, Fill, Clear, To layer, To mask, Crop (left out when no room).
- Crop: ratios Free/Original/1:1/4:5/9:16/16:9 (`Sg::CropRatio`), Turn left / Turn right (left out when no room), Straighten, Cancel, Apply. In a small window the tool's name goes first, then the words of the two buttons (icons), so that the ratios stay readable (`crop_w`).
- Shape: kinds (`Sg::NewShape`), colour. Text, Picker: colour (Picker also shows hex). Hand: Fit, 100 %.
- Move, with something selected (`paint_place`): X, Y, W, H typed (`Field::Geo(0..3)`, `App::geo_get` / `geo_set`: the top left corner seen stays; photos, groups and several layers keep their proportions, a shape takes the side given, a text the width of its lines), then the buttons that line layers up (`align_items`).

## Panel, Layer tab (`panel.rs` `paint_props`)

- Nothing selected: "Canvas", size, "Change the canvas size…", Turn left / Turn right.
- Several: count, align row (8 buttons when 3+ selected), Group, Flip (horizontal).
- One: name field; what its kind has (Text: text box 72 high, font list, colour, weight, alignment, italic; Size, Letter spacing, Line height, Outline and Shadow with their colours and sliders. Shape: kind, Fill/Gradient/angle (not for lines), Outline or Colour, Thickness, Corner radius (rect). Photo: Remove background + note. Group: Ungroup); then Rotation, Flip H/V, To front/back, align row (not with the Move tool, whose bar has it); Mask section (not groups): Add a mask; with one: Paint the mask (a line of help in its place while the brush or the eraser is on the mask), See the mask, Mask on, Invert, Delete.
- Adjust tab: 4 sections of sliders, "Reset adjustments". Looks tab: Strength slider, 12 tiles in 2 columns.

Layers: header buttons Add text, Add shape, Place, Duplicate, Delete; then the blend mode and the opacity of the selected layer (`Hit::BlendMenu`, `Sl::Opacity`); then the list: row height 46 (`ROW`), top layer first, indent 14 per depth; eye, group chevron, 34 px thumbnail (max 8 made per frame, not during drags; `make_thumb` renders the layer alone framed on its bounds), name, under it what it is or its blend mode and opacity when they are not the usual ones, mask, lock (offered under the pointer). Drag a row 4 DIP vertically to reorder; the accent line shows the drop place (`App::drop_place`). The list is one Tab stop.

## Popups (`popups.rs` `paint_popup`)

| Popup | Opened by | Notes |
|---|---|---|
| `Popup::Menu` | app menu, Language setting | `Canvas::menu`; arrow keys move the hover, Enter picks |
| `Popup::Blend` | blend button | 16 modes, `Canvas::menu`, current ticked |
| `Popup::Fonts` | font button | opens `Field::FontSearch` at once; row 32 (`FONT_ROW`); wheel scrolls 96 per notch; Enter takes the first match; each name drawn in its own font (`font_text`, cache ≤ 400 formats) |
| `Popup::Colour` | any swatch | 276 wide, `Canvas::popover`: SV square and hue / alpha bars (`draw::shade`), hex field (`Field::Hex`), alpha %, the pipette (`Act::Pipette`: the next click on the canvas gives its colour, the picker stays open), Recent (12 from `Settings::colours`), `PALETTES` rows as space allows |

Closing a colour popup adds the colour to `Settings::colours` and commits the change (`settle`). A click outside any popup closes it and does nothing else.

App menu (`open_app_menu`): editing adds "New design or photo…", Copy, Save project, Save project as…, Export…, Place a photo…, Canvas size…, Turn left, Turn right; always Open…, Paste, Keyboard shortcuts, Settings….

## Dialogs (`popups.rs` `paint_dialog`)

Scrim covers the window below the title bar; a dialog takes all clicks except caption buttons. Enter: Export → `ExportNow`, Custom/Canvas → `StartCustom`, Unsaved → `SaveAndGo`, others close. Esc closes.

| Dialog | Size | Contents |
|---|---|---|
| `Dialog::Export` | 480 × 282 (PNG) / 346 | a card of rows: format, W × H fields and 50/100/200 %, Quality (not PNG); format note, Cancel / Export… |
| `Dialog::Custom` / `Dialog::Canvas` | 420 × 206 | W × H fields; Create / Apply |
| `Dialog::Shortcuts` | 720 × ≤600 | 32 rows in two columns |
| `Dialog::Settings` | 520 × 248 | language menu, theme; the version |
| `Dialog::Unsaved(Then)` | 480 × 176 | Cancel, Don't save, Save |

## Fields (Win32 edit box)

`Field` variants open the window's single edit box over their hit rectangle (`place_field`), text pre-selected. `Field::LayerText` is multiline (Enter = newline, Ctrl+Enter or Esc closes). Number fields go through `typed_number` (accepts "12,5", "40 %", "15°", "1080 px"; rejects NaN/inf). Width/height fields clamp 1..16000. Leaving a number field (blur, click elsewhere) applies it if it was changed (`take_field`); other fields just close. A click on the value of a panel slider opens `Field::Value(Sl)` (those of the options bar too).

## Keyboard (`events.rs` `key`)

Esc order: cancel the drag (`App::cancel_drag`: the document exactly as before it, no undo step, `dirty` as before) → close popup → close dialog → cancel crop → drop selection → clear layer selection.

| Key | Action |
|---|---|
| Ctrl+Z / Ctrl+Shift+Z or Ctrl+Y (editing) | undo / redo |
| Ctrl+S / Ctrl+Shift+S (editing) / Ctrl+O / Ctrl+N | save / save as / open / home |
| Ctrl+E, C, X, J, G, Shift+G, A, D, Shift+I, R, 0, 1 (editing) | export, copy, cut, duplicate, group, ungroup, select all, deselect, invert selection, rulers, fit, 100 % |
| Ctrl+V | paste (also on the start page) |
| Ctrl+= / Ctrl+- | zoom in / out |
| Ctrl+] / Ctrl+[ | layer up / down |
| Ctrl+' / Ctrl+; | grid / snapping |
| Delete, Backspace | delete |
| Enter (crop on) | apply crop |
| Arrows / Shift+arrows | nudge 1 / 10 doc px (unlocked layers); held down or pressed again within 700 ms: one undo step (`App::nudge`) |
| [ / ] | brush size ÷ / × 1.2 (1..500) |
| F1 or / | shortcuts dialog (F1 also on the start page) |
| V M L C B E G I T U S K H | tools (L = Select in lasso mode) |
| X | swap colours |
| R / Shift+R | turn the whole picture to the right / left |

## Mouse

- Wheel on canvas: pan 60 per notch (Shift: horizontal); Ctrl: zoom ×1.15^dy at the pointer. Wheel over the layers list or panel scrolls it (60).
- Middle button on the stage pans; Space held makes any tool pan. During a drag the other buttons do nothing (`App::drag_button`).
- Cursor: slider `SizeWE`, handles and other controls `Hand`, canvas `Arrow`.
- `Handler::area`: title bar row is `Area::Caption` except its controls; Max button `Area::MaxButton` (snap layouts).
