# fex-core: invariants, decisions, traps

Read this before changing anything in the crate: these are the rules that silently break search or the saved index.

## Invariants

1. **Child id > parent id** in `Index`. `build` pushes children after their folder; `add` appends at the end. Every one-pass algorithm relies on it (`drop_root`, `sync_dirs` cascade, `folder_sizes`, `dirs_under`, `subtree`, `path_bits`, depth). `Index::load` refuses a file that breaks it. Never reorder or compact without renumbering parents in the same pass.
2. **Each name in `names` ends with `\n`** and contains none (`Index::push` replaces `\n` by a space). A text sweep over the whole arena then cannot match across two names. Source: module comment of `src/index.rs`.
3. **`fold_into` keeps the byte length.** Case-insensitive comparisons and the sweep assume folded and raw names line up. Source: comment on `fold_into`.
4. **`off` has `len + 1` entries.** `Index::name` uses `off[i + 1] - 1`.
5. **Deleted items stay** (`F_DELETED`) until the app rebuilds the index. Every new loop over ids must skip them (`live`), as search does in `Eval::matches`.
6. **`KINDS` order is used by position** in FEx (`Kind::Files(k)`, menu ids). Append, never insert.

## Decisions (with their source)

| Decision | Reason (source) |
|---|---|
| Struct of arrays, names in one arena, parent ids instead of paths | about 55 bytes per file, and a text search over the arena takes milliseconds (module comment, `src/index.rs`) |
| Sizes in `u32` with a side map for >= 4 GiB, dates in `u32` seconds | memory (code: `size`/`big`, `seconds`) |
| Unprivileged journal read, parent ids only | no admin rights needed; names are not given, the parent id is enough (module comment, `src/usn.rs`) |
| Volume opened per read only | no handle left on the disk (module comment, `src/usn.rs`) |
| `rank` precomputed with Windows sort keys | results come out sorted like the file list, accents in place, numbers as numbers (comment on `compute_rank`) |
| New items get an approximate rank from `sample` | exact ranking would need a full re-sort (comment on `Index::add`) |
| Arrays of a built index grow by fixed steps | doubling would double reserved memory (comment in `Index::add`) |
| One `meta::Cache` per thread aligned to 128 bytes | false sharing made searches over ten times slower (comment on `Scratch`) |
| Content tests sorted last inside AND | only items that passed the cheap tests reach the disk (comment in `prepare`) |
| Content never read for cloud-only files | reading would download them (comment on `Eval::content`) |
| `case:` and `diacritics:` apply to the whole query wherever written | stated as a rule, no reason given (comment in `Query::parse_with`) |
| Regex runs on the raw name, case-insensitive by syntax flag | code only, no comment; consequence: accents count in regexes |
| Mod/created date sort keeps folders on top in both directions | newest-first is the starting sort; otherwise folders would drop to the bottom (comment in `sort_by`) |
| Index file written to `.tmp` then renamed | never a half-written index (comment on `Index::save`) |

## Things that look wrong but are right

- `Test::Path`, `Parent`, `Depth`, `Children`, `Child`, `Dupe` return false in `Eval::test`: they are always replaced by `Test::Bits` in `prepare` before evaluation.
- `Index::search` returns `total` larger than `ids.len()`: only `limit` ids are sorted and returned.
- `size:10mb` is ±5 %, not exact; `size:` never matches folders; `dm:` does.
- `root:` means "directly inside a drive root", not "is a root".
- `lastweek` is the previous calendar week, `last1week` the last 7 days.
- `ext:` in `Test::Ext` compares with `eq_ignore_ascii_case` on an already folded name: non-ASCII extensions follow the query fold.
- In `build`, a folder that fails with an error other than access denied stays in the index, empty and without `F_DENIED`.
- `nopath:` and `nocase:` do nothing (`Prefix::Usual`), even when the interface option is on.
