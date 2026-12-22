# fex-core: card

Read this first when a task touches Plume FEx's folder listing, sort order, file index, change journal or search syntax.

Library crate `fex-core` (`crates/fex-core`), no interface, no network, no settings. Used by `apps/fex` (everything), `apps/launcher` (index and search) and `apps/clean` (fast folder reads). Threads: none of its own; `build`, `compute_rank` and `Index::search` spawn scoped worker threads for the duration of the call.

Modules: `listing` (read a folder in few system calls), `sort` (Explorer's order via Windows sort keys), `index` (every file of the drives in flat arrays; build, update, save, load), `usn` (NTFS change journal without admin rights), `query` (search syntax and multi-threaded search), `wide` (UTF-16 and `\\?\` paths).

## To change X, open Y

| To change | Open (item) | Read |
|---|---|---|
| a search operator or filter | `src/query.rs` (`Parser::function`, `prefix`, `Parser::word`) | [internals-query-syntax.md](internals-query-syntax.md), [recipes.md](recipes.md) |
| speed or order of results | `src/query.rs` (`Index::search`, `prepare`, `CiFinder`) | [internals-query-engine.md](internals-query-engine.md) |
| accent or case folding | `src/query.rs` (`plain_into`, `unaccent`), `src/index.rs` (`fold_into`) | [internals-query-syntax.md](internals-query-syntax.md) |
| what is stored per file | `src/index.rs` (`Index`, `Index::push`) | [internals-index.md](internals-index.md) |
| the first disk walk | `src/index.rs` (`build`) | [internals-index.md](internals-index.md) |
| updates of changed folders | `src/index.rs` (`Index::sync_dirs`, `walk`) | [internals-index.md](internals-index.md) |
| the saved index | `src/index.rs` (`Index::save`, `Index::load`, `MAGIC`) | [data.md](data.md) |
| the change journal | `src/usn.rs` (`read`, `position`) | [internals-usn.md](internals-usn.md) |
| folder reading | `src/listing.rs` (`read_dir_buf`, `read_dir_find`) | [internals-listing-sort.md](internals-listing-sort.md) |
| sort order of names | `src/sort.rs` (`NameKeys`, `sort_by`) | [internals-listing-sort.md](internals-listing-sort.md) |

## Files

- [internals-query-syntax.md](internals-query-syntax.md): every operator, prefix, filter, date and size form, `KINDS`. Read for anything about what a query means.
- [internals-query-engine.md](internals-query-engine.md): how `Index::search` evaluates, splits threads, sorts and limits.
- [internals-index.md](internals-index.md): `Index` layout, flags, build, rank, sync, roots, folder sizes.
- [internals-usn.md](internals-usn.md): unprivileged journal read, record layout, `Lost` cases.
- [internals-listing-sort.md](internals-listing-sort.md): listing API, fallback, attributes, sort rules, long paths.
- [data.md](data.md): byte layout of the saved index and its checks.
- [interfaces.md](interfaces.md): public items, the apps that use them, threading contract, `fexbench`.
- [tests.md](tests.md): every unit test and what is not covered.
- [traps.md](traps.md): invariants, decisions with their source, things that look wrong.
- [recipes.md](recipes.md): add a filter, a prefix, a file type, an index field.

## Worst traps

1. A child's id must stay greater than its parent's: every one-pass algorithm and the file loader depend on it.
2. Deleted items stay in the arrays with `F_DELETED`; any new loop must skip them.
3. Changing the saved layout without changing `MAGIC` (`PFEXIDX5`) loads old files wrongly.
4. `KINDS` is referenced by position from FEx's interface: append only.
5. Regexes run on the raw name: accents always count there, unlike every other text test.
