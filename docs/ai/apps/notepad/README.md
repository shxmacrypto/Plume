# apps/notepad: card

Read this when you start any work on Plume Notepad; it tells you which file to open next.

Plume Notepad: plain-text editor with tabs that can replace Windows Notepad, plus sticky pads. Program `plume-notepad.exe`, crate `plume-notepad` (`apps/notepad`), window mark `PlumeNotepadWindow`, data in `%LOCALAPPDATA%\Plume\Notepad` (`PLUME_NOTEPAD_DIR`). Own text control on plume-ui (Direct2D/DirectWrite). No network.

Threads: one UI thread for the main window and every pad window; a thread per print job; one waiting for the elevated `--set-default`; one per drive looking at the tabs' files.

## To change X, open Y

| To change | Open (item) | Read |
|---|---|---|
| Text model, undo grouping | `src/text.rs` (`Doc`) | [internals-editor.md](internals-editor.md) |
| Caret, selection, drawing, scrolling | `src/editor.rs` (`Editor`), `src/layout.rs` (`Measure`) | [internals-editor.md](internals-editor.md) |
| Find and replace, in every tab too | `src/search.rs`, `App::open_find`, `src/ui/results.rs` | [internals-editor.md](internals-editor.md) |
| Commands on lines (sort, join, case…) | `src/lines.rs` (`LineCmd`, `run`), `App::line_cmd` | [internals-editor.md](internals-editor.md) |
| Spelling | `src/spell.rs` (`Speller`), `Editor::check_words`, `App::text_menu` | [internals-editor.md](internals-editor.md) |
| Encodings, BOM, line endings | `src/codec.rs` | [internals-codec.md](internals-codec.md) |
| Saving, session, unsaved backups, external changes | `src/store.rs`, `App::save_tab`, `App::restore`, `App::flush` | [internals-files.md](internals-files.md) |
| Replacing Windows Notepad (protected copy), file types, Run, uninstall | `src/registry.rs`, `src/protect.rs`, `main::unregister` | [internals-registry.md](internals-registry.md) |
| Sticky pads, tray, hotkey | `src/pads.rs`, `src/sys.rs` | [internals-pads.md](internals-pads.md) |
| Printing, `/p`, `/pt` | `src/print.rs` | [internals-print.md](internals-print.md) |
| Started in place of notepad.exe: waiting until the file is closed | `src/wait.rs`, `App::wait_for` | [internals-registry.md](internals-registry.md) |
| Start-up, launches, hook, quit | `src/main.rs`, `src/model.rs` | [architecture.md](architecture.md) |
| Toolbar, menus, dialogs, status bar, settings page | `src/ui/mod.rs`, `src/ui/paint.rs`, `src/ui/settings_view.rs` | [ui.md](ui.md) |
| Settings and files on disk | `store::Settings` | [data.md](data.md) |
| Command line, socket, env | `src/test_hook.rs` | [interfaces.md](interfaces.md) |

## Other files

- [features.md](features.md): every feature with its code, defaults and limits.
- [recipes.md](recipes.md): add a setting, button, shortcut, encoding, dialog, registry change.
- [tests.md](tests.md): unit tests by subject, driving the window.
- [traps.md](traps.md): invariants and their reasons.

## Worst traps

1. Unsaved text lives in `tabs\<id>.txt`; closing the window never asks. Never drop a backup without the tab being saved or closed, nor close when `App::flush` says a text could not be kept (`App::may_end`).
2. Saves go temp → `ReplaceFileW`; never write over a file changed on disk without the "changed" question.
3. An unchanged file must be written back byte for byte (BOM, per-line endings, encoding).
4. The IFEO `Debugger` is machine-wide and names the protected copy in Program Files; a privileged process never runs the person's own program; remove only values containing `plume-notepad`.
5. Test builds must keep test registry roots, the private clipboard and the no-paper printing.
