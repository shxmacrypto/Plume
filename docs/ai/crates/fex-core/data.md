# fex-core: index file format

Read this when you read, write or change the saved index (`Index::save`, `Index::load` in `src/index.rs`). The crate writes no other file and reads no setting.

## Where

The crate takes any path. Plume FEx saves it as `index.bin` in its data folder (see the FEx `data.md`). `Index::save` writes `path.with_extension("tmp")` first, then `std::fs::rename` over the real file: a reader never sees a half-written index. No `fsync` is done; a damaged file is detected at load and the caller rebuilds.

## Layout (version `PFEXIDX6`)

All integers little-endian. An "array" is a `u64` element count followed by the raw elements (`put` / `get`).

| # | Content | Element |
|---|---|---|
| 1 | `MAGIC` = the 8 bytes `PFEXIDX6` | |
| 2 | `names` | `u8` |
| 3 | `off` | `u32` |
| 4 | `parent` | `u32` |
| 5 | `size` | `u32` (`u32::MAX` = see big sizes) |
| 6 | `mtime` | `u32` seconds since 1970 |
| 7 | `flags` | `u8` |
| 8 | `rank` | `u32` |
| 9 | `sample` | `u32` |
| 10 | `step` | one bare `u64` |
| 11 | big size ids | `u32` |
| 12 | big sizes | `u64` |
| 13 | roots whose folders have NTFS ids | `u32` |
| 14 | per such root, two arrays: folder NTFS ids (`u64`), their item ids (`u32`) | |
| 15 | volume count | one bare `u64` |
| 16 | per volume: root (array of `u8`, UTF-8), journal id (`u64`), next USN (`i64`) | |

`Volume` = `(String, u64, i64)`. FEx writes journal 0 and next −1 for a volume with no journal position.

## Checks at load (`Index::load`)

Any failure → `io::ErrorKind::InvalidData` (or the I/O error):

- magic must be `PFEXIDX6`;
- an array larger than 4 GiB in bytes is refused before allocation;
- at most 64 volumes are read (a larger count is clamped, the rest of the file is ignored);
- `off.len() == n + 1`, `size`, `mtime`, `flags`, `rank` all of length `n`; pairs of id arrays of equal length;
- `off[0] == 0`, `off[n] == names.len()`, `names` valid UTF-8, every name non-empty and ending with `\n`;
- every parent is `NO_PARENT` or smaller than the child's id;
- every sample id, folder item id and big size id `< n`; the roots of the folder ids are roots;
- `step` clamped to `1..=u32::MAX`.

Not checked: that `rank` values are a permutation, that `off` is increasing beyond the per-item check `a < b`, that flags are coherent. A file that passes is trusted for search.

## Changing the format

1. Change `MAGIC` (for example `PFEXIDX7`). Old files are then refused and FEx rebuilds from disk; there is no migration code.
2. Keep `save` and `load` in the same order; add the new check to the `sizes_ok` / per-item checks.
3. Extend the test `saves_and_loads` (round trip, truncated file, foreign file, corrupted bytes).
