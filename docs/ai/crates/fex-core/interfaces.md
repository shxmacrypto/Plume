# fex-core: public API, users, build options

Read this when you call fex-core from an app, or change a public item and need to know who breaks.

## Crate

Package `fex-core` (`crates/fex-core/Cargo.toml`), version from the workspace, edition 2024, MIT. Dependencies: `memchr`, `regex-automata` (no default features; `std`, `syntax`, `meta`, `hybrid`, `perf-inline`, `perf-literal-substring`, `unicode-case`, `unicode-perl`, `unicode-word-boundary`), `windows` 0.61. No interface, no thread of its own outside the calls, no network, no registry, no environment variable (except the example below). Release profile of the workspace builds it with `opt-level = 3` (root `Cargo.toml`, comment: speed of list, sort and search before exe size).

Re-exported at the root (`src/lib.rs`): `Entry`, `list_dir`, `SortKey`, `sort_by`, `sort_entries`. Modules: `index`, `listing`, `query`, `sort`, `usn`, `wide`.

## Public items by module

| Module | Items |
|---|---|
| `listing` | `RawEntry`, `Entry` (+ `is_dir`, `is_hidden`, `is_system`, `is_link`, `is_cloud_only`, `ext`), `read_dir`, `read_dir_w`, `read_dir_buf`, `list_dir`, `dir_id`, `to_io`, `is_link`, `is_cloud`, `ATTR_*` constants |
| `sort` | `SortKey`, `NameKeys` (`new`, `key`, `key_into`), `Fields`, `sort_by`, `sort_entries` |
| `index` | `Index` (pub fields `names`, `off`, `parent`, `flags`, `rank`; methods listed in [internals-index.md](internals-index.md)), `build`, `walk`, `Lend`, `list_for_sync`, `Listed`, `DirSync`, `Progress { entries, folders }`, `Volume`, `fold`, `fold_into`, `F_*` flags, `NO_PARENT` |
| `query` | `Query` (`parse`, `parse_with`, `and`, `reads_content`, `is_empty`), `Options`, `Kind`, `Order` (`Name`, `Size`, `Modified`, `Path`), `Found { ids, total }`, `Clock { now_utc, bias }` (+ `Clock::system`; a day asked for is turned into UTC with the offset of that very day), `KINDS`, `plain`, `plain_into`, `subtree`, and `Index::search` |
| `usn` | `Position`, `Read` (`UpTo`, `Lost`), `position`, `read` |
| `wide` | `wz`, `long_path` |

## Who uses it

| App | What |
|---|---|
| `apps/fex` | everything: listing and sort of folders, the index service, search, folder sizes |
| `apps/clean` (`src/scan.rs`) | `read_dir_buf`, `long_path`, `ATTR_*` constants for its disk scan |
| `apps/launcher` (`src/files.rs`, `src/rank.rs`) | `Index`, `F_*` flags, `NO_PARENT`, `read_dir`, `Query`, `Clock`, `Order`; `query::plain` to fold typed text |

A change to a public signature or to `KINDS` order must be checked in these three apps. Version rule of the repository: a change that should reach users needs a version bump of each app that uses the crate.

## Threads and locking contract

- `Index` has no interior locking. Callers wrap it (FEx: `RwLock<Index>`). `Index::search` takes `&self` and spawns scoped threads; `build`, `compute_rank`, `sync_dirs` need exclusive access or ownership.
- `walk` expects a `Lend` closure that lends `&mut Index` briefly, so the caller can release its lock between the two halves of each 256-folder chunk.
- Cancel: every long call takes an `&AtomicBool` (`build`, `Index::search`, listing calls). A cancelled search returns a partial `Found`.

## Example program

`examples/fexbench.rs` (not shipped):

- `fexbench list <folder>...`: best of 5 listings, plus the time to sort by name.
- `fexbench index <root>... [-- <query>...]`: builds, ranks, prints items, folders, memory, then times each query (best of 5, limit 10,000) and prints the first 3 paths.
- Environment variable `FEX_THREADS`: thread count (default: available parallelism, else 4).

Run: `cargo run --release -p fex-core --example fexbench -- index C:\ -- "ext:mp4 size:>100mb"`.
