# apps/pdf: annotations and the signature

Read this when you change highlights, notes, ink, text boxes or the signature: how they are made in the window, kept before saving, and written into the PDF as `/Annot` objects.

## Model (`src/edit.rs`)

`Annot { kind: Kind, page, rect: [x, y, w, h], boxes, strokes, text, color: [r, g, b], width }`, all in view points of its page (top-left origin, rotation applied).

| `Kind` | `rect` | `boxes` | `strokes` | `text` | `width` |
|---|---|---|---|---|---|
| `Highlight` | union of boxes | one box per text line | – | the words covered | 1.0 (unused) |
| `Underline`, `StrikeOut` | as `Highlight` | as `Highlight` (`Kind::mark_box` gives the line drawn) | – | the words covered | 1.0 (unused) |
| `Note` | 22 × 20 icon | – | – | the note | 1.0 |
| `Ink` | stroke bounds (≥ 0.5 each way) | – | one stroke, points as fractions of `rect` (0..1, y down) | – | line width (`Settings.ink_width`) |
| `Text` | the box | – | – | the text | font size (`Settings.text_size`) |
| `Signature` | 150 wide, height `150 / aspect` clamped 20..150 | – | the saved signature's strokes (fractions) | – | 1.6 |

Strokes as fractions mean moving or resizing keeps the drawing.

## Life in the window (`src/ui/mod.rs`)

Annotations being made live in `Tab.annots` (not in the lopdf document) and are drawn by `App::paint_overlays`. They are written into the document only when a page change happens (`App::change`), on save/extract/split/print (`App::finished_doc`).

- Highlight (`App::make_highlight`): a drag smaller than 3 × 3 points is ignored. The drag area is converted to PDF space; `text::chars_in` finds characters whose centre is inside; `text::line_boxes` gives one box per line, converted back to view space. No text under it: the dragged rectangle itself. Kind and colour: `App::marker` (`Kind::MARKS[set.mark]`; `HL_COLORS[set.hl_color]`, or `INK_COLORS[set.ink_color]` for the two lines). A moved highlight snaps back (it stays on its text).
- Ink (`App::make_ink`): needs ≥ 2 points; a point is added during the drag only when it is more than 0.6 point (Manhattan) from the last. Colour `INK_COLORS[set.ink_color]`, width `set.ink_width`.
- Note (`App::place_note`): click; icon centred on the click; colour `NOTE_COLOR`; opens the `Modal::NoteText` editor.
- Text (`App::place_text`): drag a box; smaller than 24 × 12 points → a box 180 wide (14 times the text size when that is more) and 40 high at the click. Colour `INK_COLORS[set.ink_color]`, size `set.text_size`; opens `Modal::TextBox`.
- A new note or text box closed with empty text is removed with its undo step (`App::close_modal`). The text editors accept Enter for new lines; Ctrl+Enter finishes (`EditKey` 0x0D handler). Trailing whitespace is trimmed.
- Signature (`App::place_signature`): needs a saved signature, otherwise opens the pad. Placed centred on the click, colour `[0.06, 0.12, 0.42]`, then the tool goes back to the hand and the new annotation is selected.
- Select/move/resize with the hand or sign tool: click selects (double-click opens the text editor for notes and text boxes), drag moves (`Drag::Move`). Ink, signature and text boxes show a resize handle at the bottom-right (`Hit::Handle`): width ≥ 16; ink and signature keep proportions; others height ≥ 12. A move or resize that changed nothing pops its undo step.
- Delete key or context menu "Delete" removes the selected annotation (`App::remove_annot`). Each add/remove/move pushes `Undo::Annots(snapshot)`; at most 30 steps.

## Signature pad and storage

- `Modal::Signature { strokes, pad }`: drawing in the white pad (180 high, modal 540 wide); points clamped to the pad, added when > 0.8 px (Manhattan) from the last. "Clear" (`modal_alt`) empties it.
- `Signature::from_pad(strokes)` (`src/settings.rs`): needs ≥ 2 points; crops to the drawing with a 4-unit margin; strokes become fractions of that box; `aspect = w / h`. Saved to `signature.json` (`Signature::save`), then the tool becomes `Tool::Sign`.
- `Signature::load` returns `None` when strokes are empty or `aspect <= 0`. Settings "Forget" deletes the file (`Signature::forget`).
- It is a drawn picture written as a stamp annotation, not a cryptographic digital signature. Not established: any certificate-based signing (no code for it exists in `apps/pdf`).

## Writing (`edit::add_annots`)

Every annotation dictionary gets: `/Type /Annot`, `/P` (page), `/F 4` (Print), `/C` (colour), `/M` and `/NM` (`pdf_date()`, e.g. `D:20261111093000Z`, UTC; `NM` = `plume-<yyyymmddhhmmss>-<pid>-<n>` from `next_nm`, a counter of the process, so every annotation written has its own name), `/Rect` in PDF space and `/AP << /N appearance >>`. Numbers are rounded to 3 decimals (`real`). Annotations on a page index that no longer exists are skipped.

| Kind | Subtype and keys | Appearance stream (form XObject) |
|---|---|---|
| Highlight | `/Highlight`, `/QuadPoints` (per box: x0 y1 x1 y1 x0 y0 x1 y0), `/CA 0.45`, `/Contents` = words if any | ExtGState `GS0` (`/BM /Multiply`, `ca`/`CA` 0.45), filled rectangles, in page space, `BBox` = union |
| Underline, StrikeOut | `/Underline`, `/StrikeOut`, `/QuadPoints` as above, `/Contents` = words if any | a filled line per box, opaque |
| Note | `/Text`, `/Name /Comment`, `/Open false`, `/Contents` | filled and stroked rectangle (stroke = colour × 0.55) with three lines; `BBox` = 0,0,w,h; `/Matrix` from `upright(rotate)` |
| Ink | `/Ink`, `/InkList` (one array per stroke), `/BS << /W width >>` | strokes `RG w J1 j1 m l… S`; a one-point stroke gets a 0.01 segment; `Rect` = bounds padded by the width |
| Signature | `/Stamp`, `/Name /PlumeSignature`, `/Contents (Signature)` | same strokes as ink |
| Text | `/FreeText`, `/Contents`, `/DA (/Helv <size> Tf r g b rg)`, `/BS << /W 0 >>` | `text_box_look`: size clamped 4..96, leading 1.2 × size, written by `fonts::Pen` (below) |

- `upright(rotate)` gives the matrix that turns a drawing made upright on a rotated page back into page space (90, 180, 270), so notes and text boxes read upright on turned pages.
- `fonts::Pen` writes the text of text boxes and form fields. Text made only of Windows-1252 characters (`edit::latin`): Helvetica (`helv()`, WinAnsiEncoding), wrapped by `edit::wrap`, each line a hex string of `edit::winansi`. Any other text: laid out by DirectWrite (`fonts::layout`, with its fallback fonts), and each font it used is embedded as a subset (`Face`: TrueType tables of the glyphs used, `/Type0` + `/CIDFontType2`, `Identity-H`, `/W`, `/ToUnicode`), so it shows, prints, is found and copied everywhere. A font that forbids embedding (`OS/2 fsType`) or has no TrueType outlines gives drawings of its letters instead (`fonts::draw`).
- `edit::winansi` maps text to Windows-1252 bytes; it is only given text `edit::latin` accepts. The window shows text boxes in Arial (same widths as Helvetica, `draw::text_wrap`) so the wrap on screen matches the file.
- `edit::wrap` cuts at spaces with `edit::text_width_pt` (Helvetica widths `helv_width`, `latin_width` for common non-ASCII; 556 otherwise); a single word longer than the line is not cut.
- The appearance is added with `add_to_page`: appended to the page's `/Annots` whether it is a direct array or a reference to one.

## Annotations already in the file (`src/annots.rs`)

`annots::list` gives `Tab.old`: every visible annotation of the kinds a person puts on a page (`KINDS`: not links, not form fields), with its page, its place in the page's `/Annots`, its box in view points, its words, its author and what may be done with it (`can_delete`, `can_move`, `can_edit`: the flags ReadOnly, Locked, LockedContents of ISO 32000-1 12.5.3; marks on the text never move). `reload_tab` reads the list again after every change.

- `delete`: the annotation, its pop-up window, the answers to it (`/IRT`, at any depth), and the drawings nothing else uses; every reference to them goes, so their words leave the file.
- `shift`: `/Rect` and every list of points (`/QuadPoints`, `/Vertices`, `/L`, `/CL`, `/InkList`) move by the same amount; the appearance is kept.
- `set_text`: `/Contents` of a comment; a `/FreeText` is drawn again with its size, colour, ground and border, higher when the words need it. Only text boxes this code can draw as they were (`plain_box`: no arrow, not turned, text on the left).

In the window: a click selects (`App::selected_old`), a double click or the menu opens the words (`Modal::OldText`), a drag moves (`Drag::MoveOld`, kept on the page by `old_shift`), Del deletes. Each is one `App::change` (undo step of the whole document).

## Reading annotations back

In tests and test builds too: `edit::read_annots` → `FileAnnot { page, subtype, rect, contents, has_appearance }` (`state` command of the test socket, field `file_annots`).
