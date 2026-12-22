# apps/pdf: text extraction and search

Read this when you change how page text is read (for search and highlight snapping), how matches are found, or the limits against hostile fonts.

Code: `src/text.rs`. Positions are in PDF space. Text is read by lopdf in the background thread of `App::parse` (`text::all`), never by Windows' engine.

## Output

`PageText { chars: Vec<char>, boxes: Vec<[x0, y0, x1, y1]> }`, one box per char. Spaces and line breaks inserted between pieces of text get a zero-width box at the end of the previous character.

## Reading a page (`page_text`)

- Content: `get_page_content_with_limit(page, 64 << 20)` (64 MB), decoded with `Content::decode`. Failure → empty text.
- A minimal text-state machine: `q`/`Q` (graphics state stack), `cm`, `BT`, `Tf`, `Tc`, `Tw`, `Tz`, `TL`, `Ts`, `Td`/`TD`, `Tm`, `T*`, `Tj`, `'`, `"`, `TJ` (numbers in `TJ` move by `-n/1000 × size × Tz`). Matrices use PDF's row-vector convention (`mul`, `apply`). XObjects (forms) are NOT entered: text inside form XObjects is not found. Type 3 font matrices are not applied.
- Each code (1 byte, or 2 bytes for `Type0` fonts) is decoded by lopdf's `Encoding` (`bytes_to_string`, which uses ToUnicode when present); without an encoding the code itself is the char. Control characters are skipped.
- Advance = `(w/1000 × size + Tc + (Tw if single-byte code 32)) × Tz`. The glyph box spans from `rise - 0.22 × size` to `rise + 0.78 × size` vertically, transformed by text matrix × CTM; when one code gives several chars the width is split evenly.

### Fonts (`font`)

- Widths: `Type0` → `/DescendantFonts[0]` `/DW` (default 1000) and `/W` (`[c [w…]]` and `[c_first c_last w]` forms); simple fonts → `/Widths` from `/FirstChar`. Default width 600 for names containing "courier" or "mono", else 520.
- A font with no width table whose base name contains "helvetica" or "arial" uses Helvetica's metrics (`helv_width`, bold variant `helv_bold_width` when the name has "bold" or "black").
- Limits (test `hostile_fonts_stay_bounded`, `width_tables_stay_bounded`): codes above `0xFFFF` ignored, at most `MAX_WIDTHS = 65_536` widths; the encoding (ToUnicode) is read with `get_font_encoding_with_limit(doc, MAX_ENCODING)` where `MAX_ENCODING = 8 << 20` bytes inflated; over the limit, the font has no encoding.
- `text::all` reads each font dictionary once per document (keyed by the dictionary's address) and drops it after the last page using it (test `a_font_shared_by_every_page_is_read_once`: 500 pages, 2 fonts read).

## Arranging (`arrange`)

Characters stay in drawing order. Between two characters: if their vertical centres differ by more than `0.5 × max(em)`, a `\n` is inserted (once); else if the horizontal gap is more than `0.2 × em` and neither side is whitespace, a space is inserted. `em` is the font size as drawn (CTM applied).

## Search (`text::find`)

- The query is trimmed, then both sides are folded char by char (`fold`): `\n`, tab, no-break space → space; curly single quotes → `'`; lowercase (first char of `to_lowercase`). Accents are kept (no accent folding).
- Naive scan, non-overlapping matches, page after page → `Found { page, start, len }`. A space in the query matches a line break.
- In the window: typing restarts a 250 ms `TYPED` timer, then `App::run_search(jump = true)`; the current match index starts at the first match on or after the current page. Enter / F3 next, Shift+Enter / Shift+F3 previous (wraps). `App::show_found` scrolls so the match is at 35 % of the view height when out of view.
- Label under the box: `"Reading…"` until text is ready, `"No text"` when every page is empty (a scanned file), `"No results"`, else `"{i} of {n}"`.
- Matches are painted as one box per line (`text::line_boxes`: consecutive glyph boxes merged while their centres stay within half a line height), the current one orange `0xff9f0a`, others yellow `0xffd60a`.

## Highlight snapping

`text::chars_in(page, area)`: first and last character whose centre lies inside the area (in PDF space) and whose box has width; everything between them is taken, then `line_boxes` gives one box per line. See [internals-annotations.md](internals-annotations.md).

## Copying text

Not established: no copy-to-clipboard of page text exists in `apps/pdf` (no clipboard code in the app).
