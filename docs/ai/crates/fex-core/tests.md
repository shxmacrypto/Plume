# fex-core: tests

Read this when you add or run tests of the crate.

Run: `cargo test -p fex-core` (set the PATH of the repository first, see `AGENTS.md`). All tests are unit tests inside the source files. Several touch the real disk: they create a folder `fex-core-<tag>-<pid>` in the system temp folder (`listing::tests::TempDir`, removed on drop). The journal test needs the temp folder on an NTFS volume with a journal; elsewhere it returns early and proves nothing.

| File | Test | Covers |
|---|---|---|
| `src/wide.rs` | `long_paths` | drive, forward slashes, UNC, already prefixed, relative |
| `src/listing.rs` | `lists_files_and_folders` | names with accents, sizes, dates, file ids, `ext` of `.gitignore` |
| | `big_folder_spans_several_buffers` | 3,000 long names over several 256 KiB buffers, no loss or duplicate |
| | `errors_and_cancel` | `NotFound`, `Interrupted` |
| | `find_fallback_gives_the_same_entries` | `read_dir_find` |
| `src/sort.rs` | `natural_order_like_explorer`, `accents_sort_next_to_their_letter`, `folders_first_then_reversed`, `by_size_date_and_type` | sort rules (results depend on the user locale of the machine) |
| `src/usn.rs` | `follows_changes_without_admin_rights` | create, write, rename seen as the parent id; unknown journal id and negative position give `Read::Lost` |
| | `no_journal_is_an_error_not_a_crash` | UNC and empty roots |
| `src/index.rs` | `folding_keeps_byte_length` | `fold` |
| | `builds_an_index_of_a_tree` | counts, paths, sizes, dates, `find`, rank order and permutation |
| | `drives_come_and_go` | `add_root`, `walk`, `dirs_under`, `drop_root` |
| | `sync_follows_the_disk` | create, modify, delete, new tree, rename of a folder; result equals a fresh build |
| | `saves_and_loads` | round trip; truncated, foreign and corrupted files refused without panic |
| | `what_a_cloud_keeps_is_read_and_links_are_not` | `flags_of` on the attributes and tags of OneDrive; a real junction in the walk, replaced by a folder and back in the updates |
| | `the_same_id_on_two_drives_names_two_folders` | folder ids per root through a sync, a save, a load, `drop_root`; an index of the version before is refused |
| | `folder_sizes_add_up_every_level` | sizes over 4 GiB, deleted items ignored |
| | `drive_root_paths` | `C:` root paths, big sizes, second-precision dates |
| `src/query.rs` | `inside_files` | `content:` with UTF-8 and UTF-16 files, `case:`, ordering with other tests |
| | `words_phrases_and_case`, `accents` | words, phrases, `!`, `case:`, `diacritics:`, accent folding, combining marks, `œ` |
| | `or_wildcards_and_filters`, `groups_and_precedence` | `\|`, `< >`, globs, `ext:`, `file:`/`folder:`, `startwith:`, `ww:`, `wfn:`, `count:`, malformed groups |
| | `interface_options` | every `Options` field and `Kind` |
| | `regular_expressions` | `regex:` with prefixes, quotes, groups, invalid pattern |
| | `kinds_attributes_and_shapes` | type prefixes, `attrib:`, `size:`, `len:`, child filters, `root:`, `depth:` |
| | `duplicates` | the four duplicate filters |
| | `sizes_and_dates` | size words and ranges, every date form against a fixed `Clock` (2026-11-10 12:00 UTC, local UTC−5) |
| | `a_day_has_its_own_offset` | bounds of a summer day asked in winter and the reverse, days of 23 h and 25 h |
| | `filters_apart_from_the_typed_text`, `contents_and_filters` | `Query::and`: filters joined to a regular expression, a text inside files, a quote left open; `reads_content` |
| | `paths_and_scope` | path tests, `parent:`, search inside a folder |
| | `orders` | `Order::Size`, `Modified`, `Name`, `Path` both ways |
| | `calendar`, `globs`, `token_rules` | helpers |

Every query test goes through `find_in`, which also asserts that 1 thread and 5 threads give the same ids and that a limit of 2 returns the same first ids with the same total.

## Not covered

- Real drives with millions of items (use `examples/fexbench.rs`).
- Version 3 journal records (ReFS) and the 1178..=1181 error path.
- Cancel during `build` and during a search.
- Concurrent use under a lock (done by the app).
- Approximate rank quality after many additions beyond one assertion.
