# cut: ui
Read this when you change a control, dialog, menu, shortcut, hit testing or the layout of Plume Cut's window.

Paths start at `apps/cut/src/ui/`. Window on `plume-ui`; every control is the kit's (`docs/ai/crates/plume-ui/parts.md`) through `App::st`, `button`, `tool`, `segmented`, `switch`, `choice_row` (`panels.rs`) and `slider` (`props.rs`). Only the texts of the video use `draw::video_text` (DirectWrite formats cached in `draw::format`).

## Layout

`TOP_H` 44 (the kit's title bar). Editor (`panels.rs` `paint_all`): padding `PAD` 12, gap `GAP` 10, bin `BIN_W` 300, properties `PROPS_W` 320, timeline height 45 % of the body clamped 260..480, preview fills the rest. Timeline (`timeline.rs`): tools row 44 (`TOOL_H`), ruler 26 (`RULER_H`), headers `HEAD_W` 140, rows `row_h` (main 70, overlay 52, sounds 42, texts 34), 6 px between rows. A clip: the band of its name (`NAME_H` 17) in its track's colour, the filmstrip, the strip of its sound (12).

Title bar (`paint_top`): logo, "Plume Cut"; editor: Home, project name, Undo/Redo centred, Export; always gear (settings) and keyboard (help).

## Hit kinds (`ui::Hit`)

Caption: `Min`, `Max`, `Close`, `Home`, `Project` (the name: its menu), `ProjectMenu(what)`, `Help`, `Gear`, `Export`, `Undo`, `Redo`. Start: `NewProject`, `OpenProject`, `Recent(i)`. Bin: `Import`, `Media(id)`, `MediaAdd(id)`, `MediaMusic(id)`, `MediaFind(id)` (a missing file), `MediaMenu(what, id)`, `TextPreset(i)`, `TransPreset(i)`, `InstallTools`. Preview: `PreviewArea`, `Handle(Handle)`, `Play`, `StepBack`, `StepFwd`, `Aspect`. Properties: `Slider(Prop)`, `Value(Prop)` (its number: a click types another), `Reset(Prop)` (the arrow back to the usual value), `Chip(key, i)`, `Toggle(name)`, `Swatch(key, i)`, `Field(name)`, `Action(name)`. Timeline: `Tool(name)`, `ZoomBar`, `Ruler`, `TrackArea`, `TrackMute(t)`, `TrackHide(t)`, `TrackMenu(Option<Id>)`, `TrackAdd(kind)`, `TrackRemove(id)`, `Clip(id)`, `TrimL(id)`, `TrimR(id)`, `TransMark(id)`, `ClipMenu(name)`. Overlays: `DialogBg`, `DialogCard`, `Toast`.

Clicks: `press` (on mouse down: starts drags, selects) and `act` (on release over the same hit, if it was not a drag). Strings used as keys:
- `Chip` keys: `bin`, `tab`, `speed`, `font0`, `font1`, `anim_in`, `anim_out`, `trans`, `move0`, `move1` (a photo's movement, two rows), `p_aspect`, `v_aspect` (the menu under the preview), `fps`, `res`, `aspect`, `codec`, `theme`, `lang` (`App::chip` in `props.rs`).
- `Toggle`: `hw`, `duck`, `bold`. `Swatch`: `color`, `bg`. `Field`: `text`, `name`.
- `Action`: `fit`, `fill`, `reset_pos`, `reset_color`, `export_go`, `export_cancel`, `export_close`, `export_show`, `dialog_close`, `out_dir`, `unsaved_save_as`, `unsaved_discard`, `lang_open`, `menu_shut`, `import`, `sel_delete`, `sel_ripple`, `track_remove`, `exporting_stop`, `exporting_stay`, `toast_show`.
- `Tool`: `split`, `delete`, `ripple`, `text`, `voice`, `picture` (under the preview), `snap`, `zoom_in` (×1.4), `zoom_out`, `fit`.

Cursor: trim handles `SizeWE`; plain areas `Arrow`; other hits `Hand`.

## Dialogs (`paint_dialog`)

| Dialog | Size | Notes |
|---|---|---|
| `Dialog::Export` | 560 × 432 (choices) / 184 (running, done) / 496 (failed) | with what the file will weigh and how long it may take (`export::guess`) |
| `Dialog::Help` | 720 × 588 | 29 shortcut rows in two columns |
| `Dialog::Settings` | 580 × 456 | a card of rows: language, appearance, graphics card, export folder, FFmpeg; the version |
| `Dialog::RemoveTrack(id)` | 460 × 200 | "Clips on this track: N…", Remove / Cancel |
| `Dialog::Unsaved` | 520 × 200 | the project could not be saved: "Save the changes?", Save project as… / Don't save / Cancel; what was asked waits in `App::then` |
| `Dialog::Exporting` | 520 × 180 | closing during an export: Stop and close / Keep exporting (also the backdrop and Esc) |

A click on the backdrop closes a dialog, except the Export dialog while exporting; Esc the same.

Menus (`App::menu`: `Menu::Lang(line)`, `Aspect(rect)`, `Track(track, rect)`, `Clip(point)`, `Project(rect)`, `Media(id, point)`; drawn by `paint_menus` with `Canvas::menu`): a click outside or Esc closes them. The language list has its own keys (`lang_key`); in the others Tab and Enter work as everywhere. A right click on a clip or an empty place of the timeline opens `Menu::Clip`, on a file of the bin `Menu::Media` (`timeline.rs` `clip_menu`).

## Keyboard (`ui/mod.rs` `key`)

Ignored while a field is being typed in. Start screen: Ctrl+N, Ctrl+O, F1. Editor:

| Key | Action |
|---|---|
| Space | play / pause |
| J / K / L | back / stop / forward (again: faster) |
| ← → (Shift) | one frame (one second) |
| ↑ ↓ | previous / next clip edge (`jump_cut`) |
| Home / End | start / end |
| S | split; Ctrl+S save now ("Saved"); Ctrl+Shift+S save project as… |
| P | save the frame shown as a picture (one at a time; held down, P, T and R act once) |
| R | record a voice at the playhead; again (or Space, Enter, Esc, K): stop |
| Delete, Backspace (Shift) | delete (ripple) |
| Ctrl+Z, Ctrl+Shift+Z, Ctrl+Y | undo, redo, redo |
| Ctrl+A | select all clips |
| Ctrl+C / Ctrl+X / Ctrl+V | copy / cut the selected clips; paste at the playhead, which goes to their end |
| Ctrl+D | a second copy right after |
| Ctrl+E | export dialog |
| Ctrl+I | import |
| Ctrl+N / Ctrl+O | new / open project |
| T | add "Your text" at the playhead |
| N | snapping on/off (toast) |
| + − (main or keypad) | timeline zoom ×1.25 / ×0.8 around the playhead (the middle when it is out of sight) |
| Z | fit the timeline |
| Esc | cancels the drag under way; else clear selection (or close dialog/menu). Other keys do nothing during a drag |
| F1 | shortcuts |

## Text fields

One Win32 edit box (`place_edit`) shown over the active field: `text` (multi-line, the selected text clip) `name` (the project name) and `value` (the number of the slider `App::value_prop`: read by `Prop::read`, taken when the field is left, not with Esc). Opened by a click on the field or a double-click on a text clip; Enter/Esc/Tab or focus loss closes it. Each change goes straight into the project.

## Animation

`advance_play`, called by `paint_all`, moves the playhead and says whether it goes on (`cx.animate`) while playing or shuttling. plume-ui paints nothing while the window is minimised: the timer `AWAY` (33 ms, started by `Event::Resized`, gone when the window is back or nothing plays) calls it then, else a long edit would stop at the end of its part. The 250 ms timer repaints during shuttle and export, hides the toast after 4.5 s, autosaves, and follows the FFmpeg state.
