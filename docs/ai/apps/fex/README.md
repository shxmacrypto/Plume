# fex: card

Read this first for any task on Plume FEx, the file explorer.

Plume FEx: native file explorer for Windows 10 and 11 with instant search of all drives. Package `plume-fex` (`apps/fex`), program `plume-fex.exe`, hand-drawn UI with plume-ui (Win32, Direct2D, DirectWrite). Window mark and mutex `PlumeFEx-<hash of data folder>` (one window per profile). Index, search syntax, listing and sort live in the crate `fex-core` ([its card](../../crates/fex-core/README.md)). Threads: UI thread owns `App`; one thread per folder listing, search, folder-size request, archive job; long-lived icon worker, thumbnail worker, index service, one thread per SFTP server.

## To change X, open Y

| To change | Open (item) | Read |
|---|---|---|
| start-up, single window, command line | `src/main.rs` (`main`, `hand_off`) | [architecture.md](architecture.md), [interfaces.md](interfaces.md) |
| a setting | `src/app/settings.rs` (`Settings`) | [data.md](data.md), [recipes.md](recipes.md) |
| keys, mouse, tabs, navigation | `src/app/mod.rs` (`App::key`, `mouse_down`, `go`) | [ui.md](ui.md) |
| menus, rename, delete, paste, archives actions | `src/app/actions.rs` (`row_menu`, `command`, `verb`) | [ui.md](ui.md), [internals-file-ops-undo.md](internals-file-ops-undo.md) |
| drawing, layout, columns | `src/app/view.rs` (`paint_all`, `layout`, `columns`) | [ui.md](ui.md) |
| index lifetime, search requests, export, folder sizes | `src/app/search.rs` (`service`, `spawn`) | [internals-index-service.md](internals-index-service.md) |
| search syntax | `crates/fex-core/src/query.rs` | [fex-core syntax](../../crates/fex-core/internals-query-syntax.md) |
| drag and drop, undo | `src/app/transfer.rs`, `src/app/undo.rs`, `src/shell/dnd.rs` | [internals-file-ops-undo.md](internals-file-ops-undo.md) |
| text of documents (search inside files) | `src/shell/documents.rs` | [features.md](features.md) |
| archives | `src/shell/archive.rs` | [internals-archives.md](internals-archives.md) |
| SFTP | `src/shell/sftp.rs`, `src/app/remote.rs` | [internals-sftp.md](internals-sftp.md) |
| registry, default explorer, Win+E | `src/shell/integration.rs`, `src/shell/hotkey.rs` | [internals-windows-integration.md](internals-windows-integration.md) |
| side bar, categories, mini panels | `src/app/side.rs`, `src/app/panel.rs` | [ui.md](ui.md) |
| rename of several items, words marked in names | `src/app/names.rs`, `src/app/mark.rs` | [internals-file-ops-undo.md](internals-file-ops-undo.md) |
| preview, quick look, icon views | `src/app/preview.rs`, `src/app/thumbs.rs` | [ui.md](ui.md) |
| texts | `src/app/i18n.rs` | [recipes.md](recipes.md) |

## Files

- [features.md](features.md): everything the user can do, with code location and limits.
- [architecture.md](architecture.md): start order, threads, state, result flow, live refresh, shutdown.
- [ui.md](ui.md): layout, views, every key and gesture, side bar, mini panels, menus, dialogs.
- [data.md](data.md): files, every setting with default, registry, kernel object names.
- [interfaces.md](interfaces.md): command line, single window, processes started, environment variables, test hook.
- [internals-index-service.md](internals-index-service.md): loading, building, journal following, sleeping, saving; search requests, export, folder sizes.
- [internals-file-ops-undo.md](internals-file-ops-undo.md): shell operations, clipboard, drag and drop, undo and Recycle Bin restore.
- [internals-archives.md](internals-archives.md): extraction and compression, passwords, size guards.
- [internals-sftp.md](internals-sftp.md): `sftp.exe` driver, askpass pipe, host keys, transfers.
- [internals-windows-integration.md](internals-windows-integration.md): registry entries, default explorer, Win+E watcher, installer commands.
- [recipes.md](recipes.md): add a setting, text, key, menu entry, column, filter, job, file operation, SFTP command.
- [tests.md](tests.md): unit tests and UI scenarios.
- [traps.md](traps.md): invariants, decisions with sources, quirks, doc/code disagreements.

## Worst traps

1. Async results must check tab `id` and `generation`; workers never touch `App` directly.
2. Menus, shell verbs and file operations block: run them in `Cx::after` / `App::later`.
3. Tests must set `PLUME_FEX_PROFILE` (and `PLUME_FEX_CLASSES_ROOT` for registry tests) or they hit the real profile and registry.
4. Anything sent to `sftp.exe` goes through `Server::parse` and `quote`; server files get the Internet mark before opening.
5. Undo records must be computed after the operation ran, from what exists on disk.
