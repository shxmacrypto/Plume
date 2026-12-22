# fex-core: recipes

Read this when you make one of the usual changes to the crate.

## Add a search filter (`name:value`)

1. `src/query.rs`: add a `Test` variant if no existing one fits.
2. `Parser::function`: add a branch `strip(w, "name:")` (or `strip_any` for aliases). The first branch whose name matches wins, so a new name must not be a prefix of an existing one. Return `Test::Nothing` for an unreadable value, never panic.
3. Per-item test: add the arm in `Eval::test`. Whole-index test (needs parents, children or other items): compute it in `whole_index` and add the variant to the "replaced by `Bits`" arm of `Eval::test`.
4. If it reads the name, add it to `reads_name`; if it reads files, to `reads_content`.
5. Document it in the module comment and in [internals-query-syntax.md](internals-query-syntax.md). If the FEx filter button should offer it, see `filter_menu` in `apps/fex/src/app/actions.rs` and the FEx recipes.
6. Test in the `tests` module of `src/query.rs` with `find` (it checks 1 vs 5 threads and limits).

Mistake: forgetting that `Parser::word` does not call `function` when a comparison prefix (`ww:`, `regex:`...) is present.

## Add a prefix (comparison mode)

Add a row to `TABLE` in `prefix` and grow its array length; add a `Mode` and its arm in `Parser::word`. A prefix whose rest must stay raw (like `regex:`) must stop `prefixes` and be recognised by `in_regex`, or `|` and `<` will be split.

## Add a file type (`pic:`-like)

Append `("name", "ext;ext")` to `KINDS` and raise its array length. Never insert in the middle: FEx refers to kinds by position. Remember `binary_ext` treats every kind except `doc` as binary for `content:`.

## Add a field to the index

1. Add the array to `Index`, fill it in `push`, keep it in `shrink`, `bytes`, `room` calls of `Index::add`, and in `sync_dirs` updates.
2. File: add it to `save` and `load` in the same place, add its length check, change `MAGIC` (old files will be rebuilt by FEx).
3. Fill it in `build` (`Batch`) and `Listed`/`list_for_sync` if it comes from the disk.
4. Extend `saves_and_loads`.

Mistake: changing the layout without changing `MAGIC`; old files may then load with shifted arrays until a check fails.

## Change the sort order

`NameKeys::key_into` (flags of `LCMapStringEx`) changes both folder lists and index `rank`. Saved indexes keep the old rank until rebuilt: change `MAGIC` if the order must be exact.

## Speed work

Measure first with `examples/fexbench.rs` on a real drive (`index C:\ -- <queries>`), set `FEX_THREADS` to compare. Keep the 1-thread vs many-thread equality of `find_in`.
