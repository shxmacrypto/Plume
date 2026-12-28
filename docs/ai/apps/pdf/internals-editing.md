# apps/pdf: the editing engine (pages, merge, outline, saving, protection)

Read this when you change how pages are reordered, deleted, rotated, extracted, split or merged, how bookmarks are read or kept, or how a file is written back (including password protection).

All of it is `src/edit.rs`, pure Rust on `lopdf` 0.47 without default features. Errors are `Res<T> = Result<T, String>`.

## Loading (`edit::load`)

- `Document::load_mem`, or `load_mem_with_options(LoadOptions::with_password(pw))`.
- A document still `is_encrypted()` after loading → `LoadError::Password`. A lopdf error whose text contains "password", "decrypt" or "encrypt" (lowercased) → `LoadError::Password`; anything else → `LoadError::Other(text)`.
- `settle_numbers`: object numbers, and those of the objects to come (`max_id`), stay in the range readers accept (`MAX_NUMBER`, 8 388 607); a file beyond it is renumbered, an ordinary one keeps its numbers.
- In the window, lopdf runs on its own thread (`App::parse`), independently of Windows' engine. If lopdf fails with `Other`, the tab becomes read-only (`Tab.readonly = Some(reason)`): pages still show, nothing can be changed.

## Coordinates (`PageGeom`)

- `edit::geometry(doc, page)`: `MediaBox` (inherited up the page tree by `inherited`, at most 64 levels; default `[0 0 612 792]`), `CropBox` (default = media box) cut to the media box; a crop box under 1 point wide or high falls back to the media box. `Rotate` is inherited, normalised to 0/90/180/270 (rounded to the nearest quarter).
- "View points": points from the top-left corner of the page as displayed (rotation applied), y down. `PageGeom::pdf_point` / `view_point` / `pdf_rect` / `view_rect` convert; `PageGeom::size` swaps width and height at 90/270.
- Every annotation and drag in the window is in view points; conversion to PDF space happens only when written.

## Page operations

- `edit::flatten(doc)`: every page becomes a direct child of the root `Pages` node, with inherited `MediaBox`, `CropBox`, `Rotate`, `Resources` copied into it. After this, order = one `Kids` array (`set_kids` also sets `Count`).
- `edit::set_order(doc, order)`: `order` holds indices of current pages to keep, in the new order. Empty → `"A PDF needs at least one page."`; an index out of range or repeated → `"Bad page order."`. Pages left out are handed to `forget_pages`.
- `edit::moved_order(n, moving, to)`: pages `moving` put before page `to` (0..=n; n = end). Used by thumbnail drags (`App::move_pages`, which does nothing when the order is unchanged and re-selects the moved pages).
- `edit::delete_pages(doc, del)` = `set_order` with the rest (deleting every page fails).
- `edit::rotate_pages(doc, pages, delta)`: flatten, then `Rotate = (current + delta).rem_euclid(360)`. The window uses ±90.
- `edit::extract(doc, pages)`: a clone with `set_order(pages)`; if fewer pages than the source, the outline is removed (`/Outlines`) and `prune_objects` runs (comment: bookmarks would keep removed pages alive).
- `edit::parse_ranges(text, n)`: split on `,` or `;`; each part `a`, `a-b`, `-b` (from 1), `a-` (to n). Page 0, `b < a`, `b > n` or a non-number → `Err("“part”")`; nothing → `Err("")`. Returns 0-based `(first, last)`.
- `edit::split(doc, ranges)`: one `extract` per range.

### `forget_pages`: what a removed page leaves behind

Invariant (tested): a deleted page, or one left out of an extracted file, leaves nothing readable in the file (its text, a value filled on it, a note on it), because lopdf writes every object it holds, reachable or not. Steps:

1. The page's annotations go too, unless a kept page lists the same annotation.
2. Bookmarks (`prune_outline`, recursive, depth ≤ 64, each node once): an item leading to a removed page (direct `/Dest`, `GoTo` action `/A`, or a named destination from `/Dests` or the `/Names /Dests` tree, via `named_dests` / `dest_page`, ≤ 4 indirections) is removed; one that still holds children stays as a heading with `/Dest` and `/A` removed. `Prev`/`Next`/`First`/`Last` are relinked and `/Count` recomputed (negative when closed). An empty outline removes `/Outlines` from the catalog.
3. Form fields whose boxes are all on removed pages are removed (`field_gone`, depth ≤ 32).
4. Every other reference to a removed object becomes `null` (`traverse_objects`); nulls are then dropped from `/AcroForm /Fields`, `/CO` and every field's `/Kids` (`drop_nulls`).
5. `prune_objects` drops unreachable objects.

## Merge (`edit::append`, `edit::merge`)

- `append(doc, other)`: both flattened; `other` renumbered from `max(object ids, max_id) + 1`; its objects copied except its catalog, its root `Pages` node and its `/Encrypt` dictionary; its pages re-parented to `doc`'s root and appended to `Kids`.
- Form fields of `other` are appended to `doc`'s `/AcroForm /Fields` (read through a reference when the list is an object of its own, written back direct; created by `acroform_id` if missing); `/DR` is copied only if `doc` has none.
- A top-level field whose name (`/T`) already exists in `doc` is renamed "name_2", "name_3"… (first free). Reason (comment): two fields with one name are one field for other readers.
- `merge(docs)`: the first document receives the others; empty list → `"Nothing to merge."`.
- In the window (`App::merge_paths`): every chosen file is read with `edit::load(bytes, None)`; a protected one stops everything with `"Could not add “{name}”: it is protected by a password"`. With an editable tab open, the files are appended to it (one undo step, toast `"{n} files added at the end."`); otherwise (start screen) a new unsaved tab named `"Merged.pdf"` (translated) is opened.

## Outline (`edit::outline`)

- Walks `/Outlines` with an explicit stack, each item at most once (comment: lopdf's own reader loops forever on a broken file), at most `MAX_OUTLINE = 100_000` items and `MAX_OUTLINE_DEPTH = 64` levels.
- Only items leading to a page of the file are listed (`OutlineItem { level, title, page }`), in document order.
- Titles (`title_text`): UTF-16 BE or LE with BOM, UTF-8 (when it decodes and has no UTF-8 BOM), else `decode_text_string` (PDFDocEncoding); trimmed.
- lopdf's `get_toc` is NOT used: it misses bookmarks whose destination is a name (test `bookmarks_of_deleted_pages_go_the_rest_stay_linked`).

## Writing a file

### `edit::to_bytes(doc, password)`

1. Clone, `prune` (what nothing leads to any more: former appearances of a text box or a field, a deleted attachment; objects are known by their number, whatever the generation written in the reference), `compress()`. The document kept in the tab is not pruned.
2. The document has an `encryption_state` (it was opened protected): `protection_problem` must return `None`, else `Err("the file's protection could not be written again: …")`. The same state is re-applied with `encrypt`: same algorithm, key, permissions, owner and user password values (an owner password never typed here stays the author's).
3. No protection, and a non-empty `password` given: new protection, security handler V5 revision 6 (AES-256, PDF 2.0) with an `Aes256CryptFilter` named `StdCF` for streams and strings, a fresh 256-bit key from Windows (`random_key`), `encrypt_metadata: true`, owner = user = the password, `Permissions::all()`; `ensure_id` adds a trailer `/ID` if missing (16 bytes from a xorshift of the clock and object count). Shown here through `render::open` ([traps.md](traps.md) 3).
4. `save_to` into memory.

`edit::to_bytes_unprotected(doc)`: same without any protection (used for the in-memory copy Windows renders, for printing, and when the person chose "Save without protection").

### `edit::is_signed(doc)`

A dictionary with `/ByteRange` and `/Contents`: another program signed the file, and writing it again makes the signature invalid. `Modal::ConfirmSave { signed }` says so, also when the save comes from the question asked on closing. A signature drawn here is a `/Stamp`, not one of these.

### `edit::protection_problem(doc)`

`Some(reason)` when the protection cannot be written back whole: key length must match the version (V1: 5 bytes; V2: 5..=16; V4: 16 or 5; V5: 32; other versions refused); for V4+ the default stream and string filters must be `Identity` or a known crypt filter; owner and user values must be present; finally a probe document is encrypted with the state to prove it works. The window then shows the `Modal::Unprotected` question (save without protection, or cancel) rather than writing a weaker protection silently.

### Changing the password (`Protect`, `src/ui/mod.rs`)

`Tab.protect`: `Keep` (as the file was), `Remove`, `New(password)`; chosen in `Modal::Protect` (`Step::Owner` when `edit::may_unprotect` says the author kept something back, then `Step::New`, `Step::Again`), undone like any change (`Undo::Protect`), written by the next save (`Tab::save_password`), and kept by the ones after it.

### `edit::save` / `write_file` / `reserve_file`

- `write_file(path, bytes)`: writes `<path with extension "pdf.plume-tmp">`, flushes it to the disk (`sync_all`), then renames over the target; on any failure the temp file is removed. A failure never leaves half a file.
- `reserve_file(folder, stem)`: first free `stem.pdf`, `stem (2).pdf` … up to 999, created at once with `create_new` so two writes never pick the same name; the caller overwrites it or removes it on failure. Used by split only.

### What the window writes (`src/ui/mod.rs`)

- `App::finished_doc`: clone of the tab's document + pending annotations (`edit::add_annots`) + pending form values (`edit::fill`).
- `App::save_to_with(path, plain)`: checks `protection_kept`, saves with the tab's password, then the tab shows the new file: `doc` replaced, pending lists cleared, `dirty = false`, name and path updated, added to recent files, `reload_tab`.
- `App::extract_to_with(pages, path, plain)` and `App::split_to_with(ranges, folder, plain)` do the same check; split names each part `"{base} (pages {label})"` (the word "pages" translated, label `a` or `a-b`, 1-based) through `reserve_file`.

## Undo of document changes

`App::change(what)` writes pending annotations and values into the document first, then runs `what`. On success it pushes `Undo::Doc(before, annots, values, size)` (whole document clone, the pending lists, the size of the file in bytes) with `push_undo`: at most `UNDO_STEPS` = 30 steps, and the oldest steps go while the document copies weigh more than `UNDO_DOC_BYTES` = 384 MB of file bytes together (the newest copy always stays: a big file keeps fewer steps), marks dirty and calls `reload_tab`. On error the document is restored and the error shown as a toast.
