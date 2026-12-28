# passwords: secrets in memory, copying, clipboard clearing

Read this when you add a buffer that holds a secret, change copying (`src/clip.rs`), the clearing timer, or the wiping allocator (`src/alloc.rs`).

## The wiping allocator (`src/alloc.rs`)

- `#[global_allocator] static ALLOC: Plume`. `Plume` forwards to `std::alloc::System`.
- `dealloc`: `give_back` = `wipe` (zero `size` bytes with `ptr::write_bytes`, then `compiler_fence(SeqCst)` and `black_box` so the zeros are not optimised away) then `System.dealloc`.
- `realloc` is replaced: a new block from `System.alloc`, copy `min(old, new)` bytes, wipe and free the old one. Reason (comment): Windows' own realloc may move the bytes and free the old block unwiped.
- `alloc` and `alloc_zeroed` are plain.
- Why (module comment): JSON writing grows a `Vec` step by step, the JSON reader's scratch buffer holds strings with quotes, backslashes or line breaks, CSV cells, edited fields; `zeroize` reaches none of these copies. Without the allocator they stay in freed memory for a crash dump, the page file or a memory read.
- `hello::unprotect` zeroes DPAPI's output buffer by hand before `LocalFree` (that buffer is not a Rust heap block).
- Tests: `alloc::freed_with(mark, f)` sets a thread-local marker; `checked` counts freed blocks on that thread that still contain it after the wipe. Used by `vault::tests::no_secret_left_in_freed_memory`, `csv::tests::no_password_left_in_freed_memory` and `alloc::tests::the_check_sees_a_marker_and_giving_back_wipes_it`.

## Explicit wiping (`zeroize`)

| What | Where wiped |
|---|---|
| `Entry` text fields and tags | `Entry::wipe`; called on delete, on replace in `save_form`, on form cancel, on lock, on clones used for painting (`paint_list`, `report_card`) and copying |
| `Data` | `Data::wipe` (each entry, then clear); `Vault::lock`, `Drop for Vault`, failed `decrypt` |
| master password fields | `App.pw1`, `App.pw2`: `Zeroizing<String>`; zeroed after unlock and on lock |
| dialog fields | `modal_a`, `modal_b`, `modal_c`: `Zeroizing<String>`; zeroed on open, close, success and lock |
| field edits | `App::set_value` zeroes the old string before putting the new one |
| generated password | `App.generated`: `Zeroizing<String>`; zeroed before each regenerate |
| keys | `Zeroizing<[u8; 32]>` everywhere |
| auto-type text | `Step::Text(Zeroizing<String>)`; the `INPUT` array's `wScan` fields are overwritten after `SendInput` |
| CSV text | file and text in `Zeroizing` buffers (`App::import_csv`, `csv::text_of`) |
| clipboard copy | the UTF-16 buffer is zeroized after `SetClipboardData` |
| values handed to the edit control | `paint::Zeroizing` (a private wrapper struct in `src/ui/paint.rs`, wiped on drop) in `place_edit`; the edit control is set to `""` when hidden, both controls by `field::empty` on lock and unlock (also in a hidden window) |
| a form being filled when the vault is locked | sealed with the data key (`Vault::set_aside`, own AAD, new nonce), in memory only; the clear one wiped |

## Copying a secret (`clip::copy_secret`)

1. `open`: `OpenClipboard(hwnd)` up to 10 tries, 15 ms apart.
2. `EmptyClipboard`.
3. `CF_UNICODETEXT` (13) with the text as UTF-16 LE plus a NUL.
4. Three registered formats, each with a 4-byte zero DWORD:
   - `ExcludeClipboardContentFromMonitorProcessing` (clipboard monitors leave it alone)
   - `CanIncludeInClipboardHistory` = 0 (not in Win+V history)
   - `CanUploadToCloudClipboard` = 0 (not synced)
5. `CloseClipboard`, zeroize the buffer, return `GetClipboardSequenceNumber()` (or `None` if the text format was refused).

`put` allocates with `GlobalAlloc(GMEM_MOVEABLE, len.max(1))`; after `SetClipboardData` the clipboard owns the memory. A block the clipboard refuses is zeroed and freed (`clip::give_back`).

Plume Clipboard honours these formats and also ignores `plume-passwords.exe` by default (see [clipboard data](../clipboard/data.md)).

## Clearing (`App::copy`, `App::tick`, `App::clear_clipboard`)

- `App::copy(text, what, cx)`: skips empty text; delay = `set.clear_clipboard_s.max(5)` seconds; stores `App.clip = Some((seq, deadline))`; toast "Copied. The clipboard clears in {n} s."; failure toast "Windows did not let us copy. Try again."
- The 1-second `TICK` timer calls `tick`: when the deadline is reached, `clear_clipboard`.
- `clip::clear_if_ours(hwnd, seq)`: only if `GetClipboardSequenceNumber()` still equals `seq` (nothing else was copied since), `EmptyClipboard`. Otherwise the clipboard is left alone. Answers `Clear::{Done, NotOurs, Held}`; `Held` (another program has it open) keeps `App.clip`, and the tick tries again each second, also once locked.
- Also cleared at once by `App::lock` (any reason) and by `App::shutdown` (real quit).
- The timer stays on while `clip.is_some()` even outside the main screen.
- Setting choices: `settings::CLEAR` = `[15, 30, 60, 120]` seconds; default 30.

## Copies made in a text field (`src/field.rs`)

`watch(parent, secret)` puts a window procedure on the native fields. In a field that holds a secret (`App::secret`: master password, password, 2FA key, notes, card number and code) and shows it, `WM_COPY` and `WM_CUT` (Ctrl+C, Ctrl+X, Ctrl+Insert, Shift+Delete and the field's menu all send them) read the selection and post it to `App::copy`, noted as "field"; Windows' field never copies it itself. A masked field refuses to copy, as Windows does. The other fields copy as in any program.

## What gets copied (`Hit::Copy(what)`)

| `what` | Value |
|---|---|
| `username`, `password`, `url`, `notes`, `cvv`, `expiry`, `holder` | the field as stored |
| `code` | `Totp::parse(totp).now()` (current 2FA code, no space) |
| `number` | card number with whitespace removed |
| `generated` (via `Hit::Gen("copy")`) | the generator's result |

Enter in the search field copies the selected entry's password (`App::submit`).

## Test switches

- `PLUME_PASSWORDS_FAKE_CLIPBOARD` (test-hook builds): copying only logs `copy {what} ({n} chars)` and sets a pending clear with `seq` 0; clearing logs "clipboard cleared".
- `PLUME_PASSWORDS_CLIPBOARD_TEST=1`: enables `clip::tests::copy_marks_and_clears`, which snapshots the real clipboard (`clip::snapshot`, memory formats only, skipping GDI formats in `NOT_MEMORY`), tests, then `clip::restore`.
