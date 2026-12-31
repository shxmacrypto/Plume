# fex-core: how a search runs

Read this when you change the speed, the order or the evaluation of searches (`Index::search` in `src/query.rs`). The syntax itself: [internals-query-syntax.md](internals-query-syntax.md).

## Parsed form

`Query` = `root: Option<Node>` (tree of `Node::Test`, `Node::Not`, `Node::And`, `Node::Or`), `fold`, `count`, `regexes` (compiled `meta::Regex`, referenced by index from `Test::Regex`). `Query` is `Clone` and holds no reference to the index: parse once, search many indexes.

`Test` variants: `Contains`, `Glob`, `Starts`, `Ends`, `Word`, `Whole`, `Regex`, `Path`, `Ext`, `Size`, `Modified`, `Dir`, `Attr`, `Len`, `Depth`, `Root`, `Parent`, `Children`, `Child`, `Dupe`, `Bits`, `Content`, `Nothing`. Text payloads are already folded with the query's `Fold`.

## `Index::search(q, scope, order, descending, limit, threads, cancel) -> Found`

1. Empty query or empty index → `Found::default()`. `limit` is lowered to `count:` when present.
2. `prepare` copies the tree and replaces the tests that need the whole index by `Test::Bits(k)`; `whole_index` computes one `Vec<bool>` per such test, before the threads start:
   - `Path` → `path_bits` (one pass in index order; a child inherits its parent's bit).
   - `Parent` → `Index::find` of the folder, then compare `parent`.
   - `Depth` → depth array built in one pass (`u16`, saturating).
   - `Children` → count live children per parent; true only for folders that are neither `F_LINK` nor `F_DENIED`.
   - `Child` → mark the parent of every live item whose name contains the text.
   - `Dupe` → `repeated`: sort `(key, id)` pairs, mark every run longer than 1.
   Inside `Node::And`, `prepare` sorts items so a subtree that reads file content (`reads_content`) is last: `all()` short-circuits, so only items that passed every cheap test reach the disk.
3. `scope` (folder id) becomes `subtree` bits: true for every descendant of the folder, not the folder itself.
4. Driver: among `required` tests (those not under `Or` or `Not`), the longest `Contains`/`Starts`/`Ends`/`Word`/`Whole` text. `sweep` = the driver if `Fold::Exact` or the driver is ASCII. `wide` (test non-ASCII names one by one) = `Plain` with any driver; `Marks` when there is a driver but no sweep; never for `Exact`. Reason (comment): a non-ASCII word cannot be found byte-wise case-insensitively, and an unaccented word must also find accented names.
5. Work split: ids `0..n` in `threads.clamp(1, 64)` contiguous chunks, one scoped thread each.
   - Sweep: search the needle in the names arena slice `names[off[a]..off[b]]` (`memmem::Finder` when exact, `CiFinder` otherwise). Each hit is mapped to its item by galloping from the previous item then `partition_point` on `off`; the item gets the full test; the search resumes at the next name. Under `wide`, non-ASCII names are skipped here. Cancel is checked every 4,096 hits.
   - Block pass (no driver, or `wide`): blocks of `BLOCK` = 256 names. When only non-ASCII names are wanted, a block whose whole arena slice is ASCII is skipped in one check. Cancel checked per block.
   - `Eval::matches`: skip `F_DELETED` and out-of-scope items; fold the name only if some test reads it (`reads_name`); evaluate the tree.
6. Sort key per hit, `u128`: `main << 64 | rank << 32 | id`. `main`: `Order::Name` → 0 if the name starts with the lead word (`Query::lead`: first required `Contains`/`Starts`), else 1 (0 for all when there is no lead word); `Order::Size` → size; `Order::Modified` → mtime; `Order::Path` → `dir_places[parent] + 1` (roots 0). Ties: alphabetical `rank`, then id.
7. `total` = number of hits (capped by `count:`). If `limit` < hits, `select_nth_unstable_by` then truncate, then sort only those. `descending` reverses the whole key, so in `Order::Name` the "starts with" group goes last.
8. `Found { ids, total }`; ids decoded from the low 32 bits.

## Name comparison helpers

- `CiFinder`: ASCII case-insensitive substring search. Picks the rarest byte of the needle by the table `COMMON` (`e.aitonrs_-lc0d1mup2hg3bf456789ywkvxzjq `, most to least common; bytes not in it count as rarest), scans with `memchr2` for its lower and upper form, then compares around.
- `Names` (used by `path_bits`, `Child`): compares without copying when the name is pure ASCII; a non-ASCII needle can never match an ASCII name.
- `Fold::name`: `Exact` → raw bytes; `Plain` with non-ASCII → `plain_into` into a buffer; otherwise `Index::folded`.
- `glob`: iterative backtracking on bytes, `?` eats a whole UTF-8 character.
- `has_word`: word byte = ASCII alnum or any byte >= 0x80.

## Thread-local scratch

`Scratch { buf, caches }`: one name buffer and one `meta::Cache` per regex, each cache wrapped in `Apart` (`#[repr(align(128))]`). Comment: two threads writing the same cache line slowed the search more than tenfold.

## `dir_places` (for `Order::Path`)

Live folders sorted by `(parent + 1, rank)` (roots first, wrapping `NO_PARENT` to 0), then a depth-first walk with an explicit stack gives each folder its place. Sorting hits by the place of their parent = sorting by path, folder by folder, alphabetically.

## Content search (`Test::Content`, `Eval::content`)

Returns false without reading for: folders, `F_OFFLINE` (reading would download a cloud file), size > `CONTENT_MAX` (64 MiB), a set cancel flag, and binary extensions (`binary_ext`: `BINARY` = dll sys bin dat pdb lib obj o a pak db sqlite class pyc, plus every `KINDS` list except `doc`). `read_content` reads at most `CONTENT_READ` (16 MiB); `FF FE` start → UTF-16LE, else UTF-8 lossy with the `EF BB BF` mark removed; then folded like the query. Plain substring test (`memmem::find`). Files are read on the search threads, synchronously.

`query::DOCUMENTS` (a `OnceLock`) lets an app read formats this crate knows nothing of: a list of extensions and a function that gives the text. Looked at before `binary_ext`. Plume FEx sets it (`src/shell/documents.rs`); without it, those files are read as bytes, like any other.

## Costs to keep in mind

- `parent:` and `Index::find` scan the index linearly once per path part (see [internals-index.md](internals-index.md)).
- Every `Bits` test allocates one `bool` per item (~1 byte × items) per test per search.
- `Order::Path` sorts every live folder on each search.
- `Dupe` hashes and sorts all live items.
