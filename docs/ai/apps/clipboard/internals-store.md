# clipboard: the history store, saving, search

Read this when you change `src/store.rs`: the item format, dedupe, limits, pins, snippets, search, the panel's list, loading, the saver thread, picture files.

## Types

`Item` (`#[serde(default)]`):

| Field | Meaning |
|---|---|
| `id` u64 | from `Store::new_id` (max of `next_id` and every id, plus 1) |
| `kind` | `Kind`: `text`, `link`, `image`, `files` |
| `text` | text or link; files: paths joined by `\n`; empty for a picture |
| `html`, `rtf` | formatting as given, optional |
| `files` | the paths |
| `w`, `h`, `bytes` | picture size and PNG size |
| `hash` | FNV-1a (`store::hash`), seed `0xcbf29ce484222325 ^ kind`, prime `0x100000001b3`; stable across versions (saved) |
| `at` | last copied, Unix seconds |
| `app` | exe name it came from |
| `pin` | `Some(order)` when pinned |
| `count` | times copied |
| `secret` | `Option<Secret>` |
| `marked` | when an item copied before was found sensitive (0: at the copy): its short life counts from there |
| `sealed` | disk only: hex of the DPAPI-sealed text of a sensitive item (`skip_serializing_if` empty) |

`Snippet { id, name, trigger, text }`; triggers have no whitespace (`clean_trigger`). `Store { items, snippets, next_id, hold }` (`hold` not serialised). `Filter`: `All`, `Text`, `Links`, `Images`, `Files`, `Pinned`. Panel line `Entry`: `Snippet(id)` or `Item(id)`.

## Operations

- `Store::add(item, now)`: same `hash` and `kind` → moved to the top, `at` = now, `count + 1`, app updated if known, HTML/RTF replaced when the new copy has any. Else inserted at index 0. Returns `(id, fresh)`.
- `Store::touch`: move to top (picked). `Store::unpin`: no pin any more and moved to the top with a new `at`, or the limits would delete an old item within the minute.
- `Store::prune(&Limits { items, days, room, secret_secs }, now)`: pins always kept; others, from the newest, while fewer than `items`, not older than `days` (0 = no limit), within `room` bytes (0 = no limit; the newest one always stays; once it is full everything older goes) and, if sensitive, not older than `secret_secs`. Returns removed items (their pictures are deleted by the caller). `Store::over` counts what it would remove (the question before a limit is lowered), `Store::used` what counts now (`Item::room`: text, formatting, picture and thumbnail, near enough).
- `Store::clear`: everything but pins. `Store::clear_secrets`: every sensitive item, pins included.
- Pins: `set_pin` gives the next order number; `pins()` sorted by order; `move_pin(id, ±1)` swaps and renumbers 0..n.
- `Store::search(q, filter)`: words = whitespace split, lowercased; every word in the text (or label) or the app. Pinned filter returns pin order, else newest first.
- `Store::panel(q)`: snippets matching (`Snippet::matches`: trigger starts with the query, name contains it, or text contains it for 3+ chars), exact trigger first; if the query starts with `;` and equals a trigger, only snippets; then pins in order; then the other items.
- `Store::together(lines)`: several lines as one paste, a snippet's lines ended by CRLF ([capture and paste](internals-capture-and-paste.md)).
- `contains_lower`: case-insensitive search that lowercases large texts in slices (4 KB growing to 64 KB), cutting after a space near the slice end, keeping a tail for matches across cuts, and stopping at the first hit.
- `Item::preview(max)`: whitespace folded, at most `max` chars plus `…`, reading only the start (`fold_start`, `join_start`); files show their names joined by `, `; pictures `w × h`; sensitive items the mask.

## Folder and files

`store::dir()`: `PLUME_CLIPBOARD_DIR`, else `%LOCALAPPDATA%\Plume\Clipboard`.

| File | Content |
|---|---|
| `history.dat` | DPAPI-sealed JSON of `Store` (setting `encrypt` on, the default); description "Plume Clipboard", no entropy |
| `history.json` | plain JSON (encrypt off) |
| `history.dat.tmp` / `history.json.tmp` | written then renamed over |
| `history.dat.bad`, `.bad2`…`.bad99` | a history that could not be read, unsealed or parsed |
| `images\{id}.png` / `{id}.dat` | full picture, PNG or DPAPI-sealed PNG |
| `images\{id}-t.png` / `{id}-t.dat` | thumbnail |
| `settings.json` (+ `.tmp`, `.bad…`) | see [data](data.md) |

## Loading (`Store::load_from`)

1. Try `history.dat` (unsealed), then `history.json`. Read with `read_patiently` (5 retries, 150 ms; `NotFound` at once).
2. A file that exists but cannot be read, unsealed or parsed is renamed aside with `keep_aside`; if that fails `hold` = true and nothing will be saved this session.
3. `next_id` raised to the highest number in `images\` (`last_image_id`, ignoring absurd values ≥ 2^48) so new pictures never overwrite files of a set-aside history.
4. Sensitive items unsealed (see [sensitive](internals-sensitive.md)).
5. Orphan pictures, and files left half written (`.new`, `.tmp`), are deleted (`clean_images`) only if a history was read, nothing is held and no `history.*.bad*` file exists.
6. `Model::load` then prunes with the current limits and deletes removed pictures.

## Saving

- `Model::changed`: `dirty`, `version + 1`, restart timer `SAVE` (1200 ms), repaint both windows.
- `SAVE` fires `Model::save`: if dirty (or the last write failed) → `Saver::save`, which builds `for_disk` (sensitive items sealed; returns `None` if DPAPI fails, then nothing is saved) and hands it to the saver thread "history saver". A newer request replaces a waiting one. Without a thread, written inline. `CHECK` then asks whether it reached the disk (`Model::check_saved`): if not, `Model.unsaved` is shown in the window and by the icon and the save is tried again.
- `store::write_synced(path, bytes)`: the full name plus `.tmp`, `sync_all`, then rename over the file; used for the history, `settings.json` and every picture file.
- `Store::write_to`: JSON → DPAPI if `encrypt` → `write_synced`; on success deletes the other format's file.
- `Saver::flush` waits for the history, then at most 3 s for the pictures (`PICTURES_PATIENCE`); `Model::save_and_wait` used at `Event::Close` and on `WM_ENDSESSION`.
- Switching `encrypt` (`Model::reseal`): the history is saved now, then `Saver::pictures` gives every picture of the history the wanted form on the saver's thread, one file at a time (`Pictures::step`, `reseal_image`: written beside as `.new`, flushed, renamed, then the other form removed; a picture deleted meanwhile does not come back: the `FILES` lock). A history to save goes first, and the last form asked counts. A file held by another program or a full disk: `Saver::pictures_failed`, said like a failed save and tried again with it. `main` asks the same at each start (`Model::seal_pictures`): what a stop left is finished then. `read_image` looks twice, since a file can change form between its two looks.
- Pictures are written at capture time (`write_image`, through `write_synced`); the other format's file of the same id is removed.
