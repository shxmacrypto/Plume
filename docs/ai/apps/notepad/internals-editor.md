# apps/notepad: the editor model (text, undo, view, layout, find)

Read this when you change the text model, undo grouping, caret movement, mouse selection, word wrap, drawing of the text, or find and replace.

The same `Editor` serves the main window's tabs and every sticky pad.

## Text model (`src/text.rs`)

- `Doc { lines: Vec<String>, sel: Sel, undo, redo, next_id, saved, chars, version, seal }`. Lines have no endings. `Pos { line, col }` with `col` a byte offset on a char boundary (`Doc::clamp` snaps back to a boundary). `Sel { anchor, caret }`.
- `chars` is kept up to date on every change (line breaks count 1) so the status bar is instant on big files; `version` grows on every change (views compare it).
- `Doc::raw_replace(a, b, text)` is the only mutation; it returns where the inserted text ends.
- History: `Step { id, changes: Vec<Change { start, removed, inserted }>, before, after, kind, at }`. `Kind::{Typing, Delete, Other}`. No size cap.
- Merging (`Doc::push`): a new single change joins the last step when not sealed, same kind (not `Other`), the last step is not the saved one, it starts where the last ended (`top.after == before`), less than `MERGE` = 2000 ms after it, and: typing that continues the inserted text, Backspace removing just before, or Delete removing at the same place.
- Sealing (a new step starts): any caret move by the user (`Doc::seal`), a selection being replaced, typing a non-space after a space (a new word), a line break typed, `Kind::Other` changes, undo/redo, save.
- `replace_many` (Replace all): one change per line touched (its matches together), or one for the whole span beyond 200 lines; one `Other` step, in time that grows with the text only. `set_text` (reload, reopen): one step with only the lines that differ (none when the text is the same), so Ctrl+Z brings back the previous text.
- Saved state: `saved` = id of the step the file matches (0 = as opened). `dirty()` = top step id ≠ `saved`. `mark_unsaved()` sets `saved = u64::MAX` (restored backups, encoding/eol changed on a file).
- Helpers: `prev`/`next` and `snap` (what is read as one character: `unicode-segmentation`; Backspace takes only the last accent, but a whole emoji), `settle` (the selection after a step, kept for redo), `word_left` / `word_right` (Ctrl+arrows; words are alphanumeric or `_`, `is_word`), `word_at` (double-click), `indent_of`, `delete_back(word)` / `delete_fwd(word)`, `indent_lines(out, "\t")`.

## Commands on lines (`src/lines.rs`)

`run(doc, LineCmd)` → how many lines or characters it was about (0: nothing to change, no undo step). The lines of the selection (a selection ending at the start of a line leaves that line out), else the caret's (duplicate, delete, join: with the next), the whole text (sort, repeated lines, spaces at ends) or the word at the caret (case). Sorting uses Windows' order for the person's language, numbers by value (`LCMapStringEx`, `SORT_DIGITSASNUMBERS`); upper and lower case too (Turkish i).

## Spelling (`src/spell.rs`)

`Speller` = Windows' `ISpellChecker` for up to 4 languages; a word is wrong when none knows it. Never words with a digit, a capital inside, accents typed apart, or in a path, address or name of code (`is_word`), nor in letters no dictionary here uses (`Script`: Arabic with French dictionaries only). Checked lines are kept (4000). `Editor::paint` draws a wave under what is known and sets `unchecked`; the window's `SPELL` timer calls `Editor::check_words`. The caret's line is checked at once; the word being typed is not underlined. "Add to the dictionary" writes in the person's Windows dictionary; a test build only ignores the word until it quits.

## View (`src/editor.rs`, `Editor`)

- Geometry: `PAD_L = 10`, `PAD_T = 6`, scroll bar `BAR_W = 12`. Gutter (line numbers) width = digits (≥ 3) × width of `0` + 26. `top: (line, row)` is the first visible row; `sx` horizontal scroll (no wrap only).
- Rows: `Editor::rows(line)` = row start offsets, cached per (doc version, wrap width, font size), cache cleared past 4096 lines; without wrap one row per line. Only rows on screen are laid out and drawn (big files stay fast).
- Drawing (`Editor::paint`): current-line band (when focused and no selection), search matches (`Matcher::in_line`, at most 1000 per line; current match in `found_cur`), selection (line break shown as one space width), text drawn in runs of up to 400 UTF-16 units through DirectWrite with kerning and ligatures off (`Measure.typography`), tabs as gaps to the next stop, control characters as their visible pictures (`layout::shown`: U+2400 + code, DEL → U+2421), caret 2 px wide, then line numbers, then scroll thumbs (min 28 px).
- Keys (`Editor::key`): arrows (Ctrl = by word; Left/Right with a selection collapse it), Up/Down keep a goal x, Ctrl+Up/Down scroll one row, PgUp/PgDn move screen and caret by visible rows − 1, Home goes to the indentation then column 0 (Ctrl+Home: start), End (Ctrl+End: end), Backspace/Delete (Ctrl: word), Shift+Del cut, Ctrl+Ins copy, Shift+Ins paste, Enter inserts `\n` + the current line's indentation (up to the caret), Tab inserts `\t` or indents several lines (Shift+Tab outdents), Ctrl+A, Ctrl+C, Ctrl+X, Ctrl+V, Ctrl+Z, Ctrl+Y and Ctrl+Shift+Z redo.
- Mouse (`mouse_down`/`mouse_move`): click places, Shift+click extends, double-click selects a word and drags by words, a third click within 500 ms on the same line selects the line, a click in the gutter selects lines; dragging past the top/bottom scrolls one row per move, past the sides 20 px. A selection by the mouse ends when the text changes under it (`drag_version`). Scroll bars draggable; clicking the track jumps. Wheel: 3 rows per notch; Shift+wheel or horizontal wheel scrolls sideways (no wrap).
- `caret_rect` is kept for the input method window (`sys::ime_at`, called from the window hook on `WM_IME_STARTCOMPOSITION`/`WM_IME_COMPOSITION`).

## Layout (`src/layout.rs`, `Measure`)

- Font: Cascadia Mono if installed, else Consolas (`model::mono_font`), or the UI font for "Sans serif"; size `14 × zoom` px (pads: UI font 15 px). Row height `max(natural × 1.18, size × 1.3)` rounded up.
- Widths: ASCII measured once; other chars measured on first use and cached; control chars at least a space wide. `TAB = 4` spaces per stop; `Measure::w_at` aligns tabs to stops.
- `Measure::wrap(line, width)`: breaks after the last space, tab, `-` or wide char (`is_wide`: CJK, full-width, emoji ranges) that fits; a long word is cut where it overflows; spaces may hang past the edge. Short ASCII lines that surely fit skip the work.
- `Measure::shaped(row)`: a row for which `complex` is true (Arabic, Hebrew, Indic, Thai, combining accents, joined emoji, flags) is laid out whole by DirectWrite (256 kept); `x_at`, `spans`, `col_at`, `width` and `wrap` then ask it. A selection can be several rectangles in a row that mixes directions.
- `Measure::with_widths` builds the same model from a printer's widths (printing wraps as the screen does).

## Find and replace (`src/search.rs`)

- `Query { text, case, word, regex }` → `Matcher` via the `regex` crate (`RegexBuilder`, case-insensitive unless `case`, `size_limit` 50 MB; plain text is escaped). Errors show the last line of the regex error.
- Matching is per line (no match across line breaks). Whole word: the chars before and after are not word chars. Empty matches only for replace-all with a regex.
- `next(doc, from, wrap)` / `prev(…)` wrap around the document; `count(doc, at)` stops at `COUNT_LIMIT` = 100 000 and is skipped for documents over 40 000 000 chars (`App::match_count`).
- Replacement (`Matcher::replacement`): plain text as typed; with a regex, `$1` / `${name}` groups and `\n`, `\t`, `\\` escapes. `replace_all` = one undo step; `App::replace_one` replaces the selection only if it is exactly a match, then finds the next.
- In every tab (`src/ui/results.rs`, `Find.all`): `Results` holds the matches of each tab with the version of its text, only changed tabs are searched again; `App::step_all`, `App::replace_in_all`, `App::go_to_result`.
- The window (`App::open_find`): a one-line selection under 200 bytes becomes the query; typing in the field searches from where the search started (`Find.origin`, of the tab `Find.origin_tab`; in another tab, from its caret); Enter / Shift+Enter, Up/Down in the field, F3 / Shift+F3 step; Ctrl+Enter in the replace field replaces all; Tab switches fields; Escape closes. Status "3 of 12", "12 results", "No results". Toast `"\"q\" not found"` on a step with no match.
