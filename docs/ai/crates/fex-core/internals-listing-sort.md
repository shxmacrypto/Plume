# fex-core: folder listing, Windows sort order, long paths

Read this when you change how a folder is read (`src/listing.rs`), how names are ordered (`src/sort.rs`) or how paths are passed to Windows (`src/wide.rs`).

## Listing (`src/listing.rs`)

One handle on the folder and large buffers: `GetFileInformationByHandleEx` returns many entries per system call.

- `read_dir(path, cancel, f)` → `read_dir_w(long_path(path), ...)` → `read_dir_buf(path_w, cancel, buf, f)`. `read_dir_w` allocates `BUF_BYTES` = 256 KiB (about 2,000 entries per call); `read_dir_buf` lets the caller reuse its own buffer (the index build uses 64 KiB per thread).
- Handle: `CreateFileW(FILE_LIST_DIRECTORY | SYNCHRONIZE, share read/write/delete, FILE_FLAG_BACKUP_SEMANTICS)`.
- First call with `FileIdBothDirectoryRestartInfo`, then `FileIdBothDirectoryInfo` until `ERROR_NO_MORE_FILES`. Records are walked by `NextEntryOffset`; `.` and `..` are skipped (`is_dot`).
- Fallback `read_dir_find` (`FindFirstFileExW` with `FindExInfoBasic` and `FIND_FIRST_EX_LARGE_FETCH`) when the **first** call fails with `ERROR_INVALID_PARAMETER`, `ERROR_NOT_SUPPORTED` or `ERROR_INVALID_FUNCTION` (some shares, exotic drives). In that mode `file_id` is 0 and the reparse tag comes from `dwReserved0`.
- `cancel` (an `AtomicBool`) is checked before each buffer; set → `io::ErrorKind::Interrupted`.
- Errors: `to_io` turns an HRESULT `0x8007xxxx` into `io::Error::from_raw_os_error` (so `NotFound`, `PermissionDenied` work); other HRESULTs → `io::Error::other`.

`RawEntry` (borrows the UTF-16 name from the buffer, no allocation): `name`, `attrs`, `size` (EndOfFile), `mtime`, `ctime` (FILETIME, UTC), `file_id` (0 when unknown), `reparse_tag` (taken from `EaSize`, which holds the tag for a reparse point). `Entry` is the owned copy (`From<&RawEntry>`, lossy UTF-16 decoding).

`Entry` helpers: `is_dir`, `is_hidden`, `is_system`, `is_link` (the function `listing::is_link(attrs, tag)`: reparse point whose tag has the "name surrogate" bit 0x2000_0000, as a junction 0xA000_0003 and a symbolic link 0xA000_000C; a OneDrive reparse point is not a link), `is_cloud_only` (`ATTR_RECALL_ON_DATA_ACCESS` 0x0040_0000 or `ATTR_OFFLINE` 0x1000), `ext` (after the last `.`, empty for a folder, a leading-dot name like `.gitignore` or a trailing dot).

Constants: `ATTR_READONLY` 0x1, `ATTR_HIDDEN` 0x2, `ATTR_SYSTEM` 0x4, `ATTR_DIRECTORY` 0x10, `ATTR_REPARSE` 0x400, `ATTR_OFFLINE` 0x1000, `ATTR_RECALL_ON_DATA_ACCESS` 0x0040_0000.

`dir_id(path)`: opens the folder with `SYNCHRONIZE` only and `FILE_FLAG_BACKUP_SEMANTICS`, returns `nFileIndexHigh << 32 | nFileIndexLow` from `GetFileInformationByHandle` (the id the change journal uses), or None.

`list_dir(path, cancel) -> io::Result<Vec<Entry>>`: all entries in disk order.

## Sort (`src/sort.rs`)

Explorer's order: user locale, case ignored, digits as numbers, accents beside their letter.

- `NameKeys` builds sort keys with `LCMapStringEx(null locale = user default, LCMAP_SORTKEY | LINGUISTIC_IGNORECASE | SORT_DIGITSASNUMBERS)`. Keys compare byte by byte. Buffers are reused; a too-small output buffer is resized from the size Windows reports and retried once. If Windows fails, the key is the lower-cased UTF-8 (comment: should not happen). An empty name gives an empty key.
- `SortKey`: `Name`, `Size`, `Modified`, `Created`, `Type` (extension key, then name), `Path` (search results; in one folder it equals `Name`).
- `sort_by(items, fields, key, ascending, dirs_first)`: computes the name key (and extension key for `Type`) once per item, then `sort_unstable_by`:
  - `dirs_first`: folders before files.
  - `Modified`/`Created`: folders stay first in both directions; only the date comparison is reversed; ties by name ascending. Comment: newest-first is a starting sort, otherwise all folders would drop to the bottom.
  - Other keys: the whole comparison (group, main, name) is reversed when descending, folders included, as in Explorer.
- `sort_entries` = `sort_by` over `Entry` with `Fields { name, ext, dir, size, mtime, ctime }`.

The index uses the same `NameKeys` for `rank`, so search results and folder lists agree.

## Long paths (`src/wide.rs`)

- `wz(s)`: UTF-16 with a final 0.
- `long_path(p)`: `\\?\` or `\\.\` paths unchanged; `\\server\share` → `\\?\UNC\server\share`; `X:\...` or `X:/...` → `\\?\X:\...`; relative paths unchanged. All `/` become `\` (the `\\?\` form accepts only backslashes). Ends with 0. Removes the 260-character limit for every listing call.
