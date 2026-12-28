# clipboard: capture, formats, exclusions, pictures, paste

Read this when you change how copies are read (`src/clip.rs`, `App::on_clipboard`, `App::ingest`), what is refused, picture handling (`src/image.rs`), or how an item goes back and is pasted (`Model::put_item`, `src/input.rs`).

## Being told of a copy

- `main` calls `AddClipboardFormatListener(main hwnd)` unless `PLUME_CLIPBOARD_LISTEN=0`. No polling.
- The main window hook turns `WM_CLIPBOARDUPDATE` (0x031D) into `App::on_clipboard` through the sender.
- `RemoveClipboardFormatListener` on `Event::Close`.

## Decision order (`App::on_clipboard`)

1. `clip::sequence()` equals `Model.own_seq`: this is Plume's own write; ignored.
2. `clip::owner_app()`: `GetClipboardOwner` → `exe_of` (`GetWindowThreadProcessId`, `OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION)`, `QueryFullProcessImageNameW`, file name lowercased). Empty if unknown.
3. `Model::refuse(app)`: `"paused"` if `set.paused`; `"ignored app"` if `Settings::ignores(app)` (case-insensitive exe name). Logged as `skipped: …`.
4. `clip::read(hwnd, set.images, set.files)`:
   - `Read::Busy` (`OpenClipboard` failed): retry with timer `RETRY` (80 ms), at most 6 times for one copy (counted again for the next).
   - `Read::Skip(why)`: logged.
   - `Read::Got(Captured)`: `App::ingest` (re-checks `refuse`).

## `clip::read_open`, in order

1. Private check (`is_private`): refused as `"private"` if `ExcludeClipboardContentFromMonitorProcessing` is present, `Clipboard Viewer Ignore` is present, `CanIncludeInClipboardHistory` is present with DWORD 0, or `CanUploadToCloudClipboard` is present with DWORD 0. A present but unreadable DWORD counts as 0. The content itself is never read.
2. `CF_HDROP` (15): if files are off, skip; else read up to 16 MiB and `parse_dropfiles` (DROPFILES header: offset at byte 0, `fWide` at byte 16; UTF-16 or ANSI list, double-NUL end). Empty list skipped.
3. `CF_UNICODETEXT` (13): read up to `MAX_TEXT * 2 + 2` bytes (`MAX_TEXT` = 4 MiB of UTF-16 units → "text too large"); whitespace-only skipped. Also `HTML Format` and `Rich Text Format` up to `MAX_FORMAT` (1 MiB), kept only if valid UTF-8 up to the first NUL.
4. Pictures, first present of: registered `PNG`, `CF_DIBV5` (17), `CF_DIB` (8) (bound `MAX_RAW_IMAGE`: 64 Mi pixels whatever the setting; the size of the PNG made from it decides). If pictures are off: skip.
5. Otherwise `"nothing kept"`.

Registered names are cached once in `clip::formats()` (`Formats`: exclude, include, upload, viewer_ignore, html, rtf, png, drop_effect = `Preferred DropEffect`).

## Keeping what was read (`App::ingest`, `Model`)

- Text: `Model::add_text` → sensitive detection ([sensitive](internals-sensitive.md)); `never_keep_secrets` drops it; kind `Link` if `clip::is_link` (one token up to 4096 bytes starting with `http://`, `https://`, `ftp://`, `mailto:`, `file://` with something after, or `www.x.y`), else `Text`; a sensitive text loses its HTML/RTF.
- Files: `Model::add_files`; the item text is the paths joined by `\n`; hash over the lowercased text.
- Picture: a new thread (`image::init_thread`, COM MTA) decodes (`image::decode` for PNG, `image::decode_dib` for DIB), hashes `w`,`h` and the BGRA pixels with `store::hash(Kind::Image, …)`, encodes a PNG (`encode_png`) and a thumbnail (`thumb_png`, longest side `THUMB` = 320, Fant scaling), then posts `Model::add_image`. `add_image` refuses a PNG larger than `max_image_mb`; a fresh item writes `images\{id}.png|dat` and `images\{id}-t.png|dat`.
- Every add goes through `Store::add` (dedupe by `hash` + `kind`: moved to the top, `count + 1`, newest app and formatting kept), then `Model::prune_now`, then `Model::changed` (redraw, save in 1.2 s).

## Pictures (`src/image.rs`)

- WIC factory per thread (`thread_local` `WIC`).
- `decode`: any picture in memory → `Bgra` (32bpp BGRA, top-down). Refused before its pixels are made unless `image::fits`: both sides > 0 and `w*h <= MAX_PIXELS` (64 Mi pixels, e.g. 8192 × 8192). `fix_alpha`: all-zero alpha becomes opaque.
- `dib_to_bmp`: prepends a 14-byte BMP file header; header sizes 12..=124; pixel offset accounts for `BI_BITFIELDS` (12 bytes after a 40-byte header), `BI_ALPHABITFIELDS` (16), and the colour table.
- `to_dib`: `BITMAPINFOHEADER` 40 bytes, 32 bpp, `BI_RGB`, bottom-up rows (used to paste).
- `drawable`: PNG → premultiplied `IWICBitmapSource` for Direct2D; canvases cache it under `thumb_key(id)` = `id | 1 << 62`.

## Putting an item back (`Model::put`, `Model::put_item`)

| Kind | Formats written (`clip::write_ex`) |
|---|---|
| Text, Link | `CF_UNICODETEXT`; plus HTML and RTF unless `plain` |
| Files | `CF_HDROP` (`make_dropfiles`, wide) and `Preferred DropEffect` = 1 (copy); `plain`: the paths as text joined by CRLF |
| Image | `PNG` and `CF_DIB` (from the stored PNG; fails if the file is gone) |
| Snippet (`put_snippet`) | `CF_UNICODETEXT` only, its lines ended by CRLF |

- Texts Plume makes itself (a snippet, tidy JSON, the text of a picture) go through `clip::crlf`: classic text fields show a lone LF on one line. A text copied elsewhere is given back as it came, and a snippet is kept as it was written.
- `write_ex` opens the clipboard with up to 10 retries 15 ms apart, empties it, writes, and when `private` adds the three `clip::private_marks` with value 0: `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory`, `CanUploadToCloudClipboard`. A sensitive item is always written private. Memory refused by `SetClipboardData` is freed.
- The new sequence number goes to `Model.own_seq`, so the listener ignores this change. `put` also moves the item to the top (`Store::touch`).
- Test builds with `PLUME_CLIPBOARD_FAKE_INPUT`: no clipboard write; a line `clipboard <- #{id} {kind}[ plain] {preview}[ fnv …]` is logged (sensitive text shows as the mask plus a hash fingerprint).

## The text of a picture (`src/ocr.rs`)

1. "Copy its text" (window) or Ctrl+T (panel) → `Model::read_picture(id)`: one at a time (`Model.reading`), on a thread with COM.
2. `ocr::read`: `OcrEngine::TryCreateFromUserProfileLanguages`, else the first language Windows can read, else `Failure::NoLanguage` (said: add one in Windows' language settings). Small pictures are enlarged twice, large ones brought to `MaxImageDimension`.
3. Lines as read, words glued in Chinese and Japanese, a gap taller than 1.4 lines makes a paragraph.
4. `App::text_read` → `Model::take_text`: on the clipboard, and in the history as any copied text (sensitive detection; nothing kept while paused).

Nothing leaves the PC: the reader is Windows' own.

## Several lines together (`Store::together`, `Model::put_together`)

`Panel::marks` keeps the lines in the order they were chosen (Ctrl+Space, Ctrl+click). Files alone: one `CF_HDROP` of all of them. Otherwise the texts, one under the other (CRLF), files as their paths. A picture cannot be marked. One sensitive item makes the whole write private.

## Opening a link or a folder (`Model::open_item`)

On a thread (`sys::Open::go`): a server can be long to answer, and Windows reads the window's messages while it opens something, which must not happen with the `Model` borrowed. Links by `ShellExecuteExW` without Windows' own message, files by `plume_ui::folder::show` if they are there. The window that asked is told: the panel then closes, or "Could not open it". The same item is not opened twice while it is being opened. An answer that comes back into a panel opened again since then is dropped (`Panel::turn`).

## The chosen line of the panel

`Panel::refresh` makes the list again when the history, the search or the kind changed. When only the history did, `sel` follows its item to its new place; if the item is gone, the line that took its place is chosen. `open` and `typed` choose the first line. `pick` pastes the line as it was last drawn: it does not refresh first.

A key that did its work and also writes a sign (Ctrl+Space, a digit in the menu of Ctrl+E) sets `skip_char`: the `Event::Char` that follows is not typed. Nothing is typed in a closed panel.

## Paste (`Panel::pick`, `input::paste`)

1. Item or snippet put on the clipboard; panel hidden.
2. If `set.paste` and the panel has a target window (not Plume's own windows): `SetForegroundWindow(target)`, then 60 ms later (panel timer `PASTE`) `input::paste`, only if the target is still the window in front; otherwise nothing is pasted (the item stays on the clipboard; log `paste skipped: …`).
3. `input::paste`: releases Shift, Alt and Win keys still held (from the shortcut), then Ctrl down, V down, V up, Ctrl up via `SendInput`.
4. The shortcut pressed again closes the panel and gives the keyboard back to the window it was opened over: that window stays the target.
5. Opened from Plume's own window or icon, the target is 0: the item only goes on the clipboard.
6. Fake mode logs `paste ctrl+v -> hwnd {n} ({what})` instead.

## The panel shortcut (`src/hotkey.rs`)

- `Hotkey { ctrl, shift, alt, win, vk }`, `ID` = 1, `RegisterHotKey` with `MOD_NOREPEAT` on the main window. No keyboard hook.
- `Hotkey::parse("Ctrl+Shift+V")`: modifiers `ctrl`/`control`, `shift`, `alt`, `win`/`windows`; key names from `key_name` (A-Z, 0-9, F1-F24, Space, Insert, Home, End, PageUp, PageDown, `` ` ``, `;`, `,`, `.`, `/`, `\`). Valid only with Ctrl, Alt or Win.
- `Hotkey::label` order: Ctrl+, Alt+, Shift+, Win+, key.
- `hotkey::wanted(setting)`: `PLUME_CLIPBOARD_HOTKEY` overrides the setting (`none` = no shortcut); read in every build.
- Capture in Settings (`Hit::Hotkey`): the old shortcut is unregistered while waiting; Esc gives up; modifier-only keys ignored; a combination with Ctrl or Alt is saved (`Win` cannot be captured from the keyboard) unless it writes a sign on the keyboard in use (`plume_ui::window::altgr_character`: Ctrl+Alt is AltGr) or is Ctrl+V itself, which Plume presses to paste (`Hotkey::pastes`; one already in a settings file is not registered); failure to register shows "Another app uses it: try other keys."
- `WM_HOTKEY` with `ID` → `open_panel`: `panel::anchor()` = foreground window and its caret position (`GetGUIThreadInfo`, `rcCaret` bottom-left to screen) or else the mouse position.
