# apps/pdf: form filling (AcroForm)

Read this when you change how form fields are found, shown, clicked, or how their values and appearances are written into the file.

Code: `src/edit.rs` (section "forms"), window side `App::click_field`, `App::set_field`, `App::field_value`, `App::open_choice_menu`, `App::pick_choice` in `src/ui/mod.rs`, drawing in `App::paint_overlays` (`src/ui/paint.rs`). XFA forms are not read (only `/AcroForm /Fields`); a form that has both loses its XFA part when values are written here (below).

## Flags (ISO 32000-1, 12.7.3.1 and 12.7.4; bit n = `1 << (n - 1)`)

| Constant | Value | Meaning |
|---|---|---|
| `FF_READ_ONLY` | `1` | field locked |
| `FF_MULTILINE` | `1 << 12` | multi-line text |
| `FF_PASSWORD` | `1 << 13` | password text field |
| `FF_NO_TOGGLE_TO_OFF` | `1 << 14` | a radio group must keep one chosen |
| `FF_RADIO` | `1 << 15` | button is a radio |
| `FF_PUSHBUTTON` | `1 << 16` | push button (ignored: holds no value) |
| `FF_COMBO` | `1 << 17` | choice is a drop-down list |
| `FF_EDIT` | `1 << 18` | drop-down list accepts a typed value |
| `FF_MULTI_SELECT` | `1 << 21` | list box with several choices |
| `F_HIDDEN`, `F_NO_VIEW` | `1 << 1`, `1 << 5` | annotation flags: box not shown |

## Reading (`edit::fields`)

- Widget → page map from every page's `/Annots`; a widget's own `/P` wins.
- Depth-first walk from `/AcroForm /Fields` with an explicit stack (`(id, parent name, inherited FT, inherited Ff, depth)`), depth ≤ 32, every field and every widget at most once (a file whose fields hold themselves ends).
- Full name = `parent.T`. `FT` and `Ff` are inherited from parents.
- A node with kids that have `/T` is a parent: its kids are walked. Otherwise the node is a terminal field and its widgets are its kids (or itself when it has none).
- Kind: `Tx` → `FieldKind::Text`; `Btn` with `FF_PUSHBUTTON` → skipped; `Btn` with `FF_RADIO` → `Radio`; other `Btn` → `Check`; `Ch` with `FF_COMBO` → `Combo`; other `Ch` → `List`; anything else skipped.
- One `Field` per widget: `{ id (field), widget, name, kind, page, rect (PDF space), value, on, state, apart, options, chosen, top, flags, hidden }`. A widget without a readable `/Rect` or a page is skipped.
- `state` (the "on" appearance name): from `/AP /N` keys other than `Off`; default `Yes` for a checkbox, the widget's index among its siblings (`"0"`, `"1"`…) for a radio button.
- `apart`: the boxes of a checkbox field have different states ("Yes", "No"): they exclude each other, and the field is handled as a radio group that can be cleared.
- `on`: checkbox = `/V` (else `/AS`) is a name other than `Off` (`apart`: equals this box's state); radio = `/V` equals this widget's state (else `/AS` does).
- Choice fields: `choice_options` reads `/Opt` (a text, or a pair [export value, shown text]; an unreadable entry stays empty so indices match `/I`). `choice_chosen`: `/V` values; if `/I` indices agree exactly with `/V` they are used (several options may share a value); otherwise each value is matched by export value, then by shown text; a value matching nothing becomes the typed text (`value`). `top` = `/TI`.
- `Field::locked()` = read-only flag or hidden box. Locked fields are not drawn as interactive and `App::set_field` / `App::click_field` refuse them.

## Values in the window

- `FieldValue::{Text(String), Check(bool), Radio(Option<Vec<u8>>), Choice(Vec<usize>)}`.
- Pending values: `Tab.values: HashMap<field ObjectId, FieldValue>`; the file's value comes from `edit::current(all, i)` (a radio group's value is the state of whichever of its widgets is on; a choice with nothing chosen but a typed text is `Text`).
- Click (`App::click_field`, `edit::click_box`): checkbox toggles; radio, or checkboxes told apart (`apart`: their value is a `Radio`) → `edit::radio_click` (choose this one; clicking the chosen one clears the group unless `FF_NO_TOGGLE_TO_OFF`); combo/list → options menu under the field (plus `"Other value…"` when `Field::typed`); text → the window's single edit box placed over the field (`EditFor::Field`), multi-line and password styles from the flags.
- Options menu: `edit::choice_pick` (multi-select list toggles the option and the menu stays open; otherwise the option replaces the choice). The menu scrolls with the wheel when longer than the window.
- Every typed character updates `Tab.values` (`Event::EditChanged` → `Tab::typed`); the first one since the field was opened adds the undo step (`Tab.typing`). Clicks on checkboxes/radios/options go through `App::set_field`, which pushes `Undo::Fields(snapshot)`.
- With the hand tool a click on a field does not pan.
- Drawing (`App::paint_overlays`): every unlocked field gets a light blue box (`0x3b82f6`); a field with a pending value is painted over in white with the value (Arial, stars for a password field, a dot for a chosen radio, a check mark, list rows as `edit::list_look` will write them). Fields without a pending value show what Windows' engine drew from the file.

## Writing (`edit::fill(doc, values)`)

For each `(field id, value)`, across all widgets of that field:

- `Text`: `/V` set (text string), except a password field: `/V` removed and the appearance shows one `*` per character (12.7.4.3: a typed password is never written). For a combo, `/I` is removed. Each widget gets a new appearance from `text_look`: font size `min(10, h × 0.8)` multi-line, else `h × 0.62` clamped 4..12; marked content `/Tx BMC … EMC`; clip to the box inset by 1; Helvetica `Helv`; multi-line wrapped by `edit::wrap`, leading 1.15 × size.
- `Check`: widgets without an `/AP /N` get one (a check-mark stroke for the state name, an empty `Off`). `/AS` = state or `Off` per widget; `/V` = first widget's state (default `Yes`) or `Off`.
- `Radio(chosen)`: widgets without an appearance get a filled disc (four Bézier curves, radius `min(w, h) × 0.25`; a check mark for a checkbox) and an empty `Off`. Each widget's `/AS` is its state when it equals `chosen` (widgets sharing a state turn on together), else `Off`; `/V` = chosen state or `Off`.
- `Choice(list)`: indices filtered to the options, sorted, deduplicated, cut to one unless multi-select. `/V` = export value (one) or array (several), removed when empty. List box: `/I` = indices (removed when none), `/TI` = `edit::list_top` (removed when 0). Combo: `/I` removed. Appearance: list box → `list_look` (rows from `top`, chosen rows filled `[0.6, 0.75, 0.85]`, the colour other readers use, `edit::list_rows`: size `(h - 2) / 1.2` clamped 4..10, row = 1.2 × size); combo → `text_look` of the shown text of the first chosen option.
- When at least one value was written: `/AcroForm /NeedAppearances true`, and `/DR << /Font << /Helv … >> >>` if the form had no `/DR`; `/XFA` and the catalog's `/NeedsRendering` are removed (the same form described a second time, with the former values).
- `acroform_id`: an inline `/AcroForm` dictionary is moved into its own object; a missing one is created with `/Fields []` and `/DA (/Helv 0 Tf 0 g)`.

Text outside Windows-1252 is written as `?` in appearances (`edit::winansi`), while `/V` keeps the full Unicode text.
