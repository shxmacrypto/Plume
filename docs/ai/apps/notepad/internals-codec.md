# apps/notepad: encodings and line endings

Read this when you change how bytes of a file become text and back: encoding detection, BOMs, ANSI code pages, line endings (including files that mix them), or the "lossy" warnings.

Code: `src/codec.rs`. Text inside the app always has `\n` only between lines.

## Types

- `Encoding::{Utf8 (default), Utf8Bom, Utf16Le, Utf16Be, Ansi}`; `ENCODINGS` in that order. `label()`: `UTF-8`, `UTF-8 BOM`, `UTF-16 LE`, `UTF-16 BE`, `ANSI (<name>)` with the name from `GetACP()` (`Windows-1250`…`Windows-1258`, `Shift-JIS` 932, `GBK` 936, `EUC-KR` 949, `Big5` 950, else `CP<n>`). `key()`: `utf8`, `utf8bom`, `utf16le`, `utf16be`, `ansi` (session file and test socket).
- `Eol::{Crlf (default), Lf, Cr}`; `EOLS`; labels `Windows (CRLF)`, `Unix (LF)`, `Macintosh (CR)`; keys `crlf`, `lf`, `cr`.
- `Decoded { text, enc, eol, lossy, bom, lines: Option<LineMap> }`.

## Detection (`codec::decode` = `decode_page(bytes, GetACP())`)

In order:
1. BOM `EF BB BF` → `Utf8Bom`; `FF FE` → `Utf16Le`; `FE FF` → `Utf16Be`.
2. `looks_utf16`: even length ≥ 4; in the first 8192 bytes, if ≥ 40 % of the odd bytes are 0 and < 10 % of the even bytes are → UTF-16 LE without BOM; the mirror → BE.
3. Valid UTF-8, or `mostly_utf8` (valid multi-byte sequences ≥ 1 and ≥ 2 × invalid spots: a UTF-8 file with a stray byte; ANSI text almost never forms valid multi-byte UTF-8) → `Utf8`.
4. Else `Ansi` (the PC's code page).

`decode_as(bytes, enc)` ("Reopen as") forces an encoding; a matching BOM is skipped. A UTF-8 file read as UTF-8 that has a BOM becomes `Utf8Bom` and vice versa.

Decoding details:
- UTF-8 invalid bytes → U+FFFD (`from_utf8_lossy`), `lossy = true`.
- UTF-16: unpaired surrogates → U+FFFD; an odd trailing byte → `lossy`.
- ANSI (`from_page`): `MultiByteToWideChar` first with `MB_ERR_INVALID_CHARS` to know whether the bytes are valid (`ERROR_NO_UNICODE_TRANSLATION` → `lossy`; code pages that refuse the flag cannot tell), then without flags. Conversion failure → UTF-8 lossy, `lossy = true`.

## Line endings (`normalize_lines`)

`\r\n` and lone `\r` become `\n`. The most used kind wins (ties: CRLF, then LF); a text with no line break is CRLF. When more than one kind appears, the ending after each line is kept in a `LineMap { hashes, ends }` (a hash per line, one ending per line break).

On save, `LineMap::ends_for(text, default)` gives each current line's ending: lines matched to the original by common prefix, common suffix, then lines found again in order within the next 64 original lines; a run of changed lines between two matches with the same count keeps the original endings in place; new or moved lines get `default` (the tab's `eol`). Choosing an ending in the status bar drops the map (one kind for the whole file). Tests: `n4_unchanged_file_is_byte_identical`, `n4_lines_added_and_removed_keep_the_others_endings`.

## Encoding (`encode_with(text, enc, eol, bom, lines)`)

- Endings: from the `LineMap` if any, else `\n` replaced by the `eol` string.
- `Utf8`: bytes as is; `Utf8Bom`: `EF BB BF` + bytes; UTF-16: BOM only when `bom` (a UTF-16 file read without one is written back without one; choosing UTF-16 in the menu sets `bom = true`), code units LE or BE.
- `Ansi`: `WideCharToMultiByte(GetACP(), WC_NO_BEST_FIT_CHARS)` with the "default char used" flag; characters that do not fit become `?` and the returned flag is true (code pages 65000/65001 refuse the flag: never reported). The window then asks (`DialogKind::Ansi`: "Save anyway", "Cancel", "Save as UTF-8").
- `encode` = `encode_with(…, bom = true, lines = None)` (tests).

## The lossy rule

A tab read with `lossy` remembers it (`Tab.lossy`). Saving over the same file asks first (`DialogKind::Lossy`: "Some bytes would be lost", "Save anyway" / "Cancel"), because the U+FFFD replacements would overwrite the original bytes. "Save as" to another path clears the flag (the original stays untouched). A toast says `"Some bytes are not valid <enc>: they show as \u{FFFD}"` when such a file is opened or reloaded.

## Pasted text

`Editor::paste` passes clipboard text through `codec::normalize` (CRLF/CR → LF). Copy writes CRLF (`clip::set`).
