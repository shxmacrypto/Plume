# apps/pdf: card

Read this when you start any work on Plume PDF; it tells you which file to open next.

Plume PDF: PDF reader and editor. Program `plume-pdf.exe`, crate `plume-pdf` (`apps/pdf`), window mark `PlumePdfWindow`, data in `%LOCALAPPDATA%\Plume\PDF` (`PLUME_PDF_DIR`). Pages drawn by Windows' PDF engine (`Windows.Data.Pdf`); structure, text, editing and saving by `lopdf` (pure Rust). No network.

Threads: UI (all state), one render thread (Windows engine + WIC), one short thread per lopdf parse, one per print job.

## To change X, open Y

| To change | Open (item) | Read |
|---|---|---|
| How pages are drawn, cache, dark pages | `src/render.rs` (`Renderer`, `draw`, `invert`), `App::paint_pages` | [internals-rendering.md](internals-rendering.md) |
| Printing | `src/print.rs` (`run`, `print_pages`) | [internals-rendering.md](internals-rendering.md) |
| Reorder, delete, rotate, extract, split, merge | `src/edit.rs` (`set_order`, `forget_pages`, `append`) | [internals-editing.md](internals-editing.md) |
| Saving, passwords, protection | `edit::to_bytes`, `App::open_protect`, `protection_problem`, `write_file`, `App::save_to_with` | [internals-editing.md](internals-editing.md) |
| Annotations already in the file: list, delete, move, new words | `src/annots.rs`, `App::delete_old`, `edit_old` | [internals-annotations.md](internals-annotations.md) |
| Text of any language written in the file | `src/fonts.rs` (`Pen`, `Face`) | [internals-annotations.md](internals-annotations.md) |
| Highlights, notes, ink, text boxes, signature | `edit::add_annots`, `App::make_highlight`…, `Signature` | [internals-annotations.md](internals-annotations.md) |
| Form fields | `edit::fields`, `edit::fill`, `App::click_field` | [internals-forms.md](internals-forms.md) |
| Search, text positions | `src/text.rs` | [internals-text.md](internals-text.md) |
| Tabs, opening, undo, event flow | `src/ui/mod.rs` (`App`, `Tab`, `App::change`) | [architecture.md](architecture.md) |
| Toolbar, menus, dialogs, shortcuts | `src/ui/paint.rs`, `App::button`, `App::key`, `Modal` | [ui.md](ui.md) |
| Settings page | `src/ui/settings_view.rs` | [ui.md](ui.md), [data.md](data.md) |
| Settings, recent files, signature file | `src/settings.rs` | [data.md](data.md) |
| Command line, test socket, env vars | `src/main.rs`, `src/test_hook.rs` | [interfaces.md](interfaces.md) |

## Other files

- [features.md](features.md): every user-visible feature with its code and limits.
- [recipes.md](recipes.md): add a setting, button, page operation, annotation kind, text, test command.
- [tests.md](tests.md): unit tests by subject, the fuzz test, driving the window.
- [traps.md](traps.md): invariants and decisions with their reasons.

## Worst traps

1. Windows draws, lopdf edits: a file can render yet be read-only (`Tab.readonly`).
2. Removing pages must go through `set_order` → `forget_pages`, or their text and values stay in the saved file.
3. Saving keeps the original protection or asks (`Modal::Unprotected`); new protection is AES-256 of PDF 2.0, which Windows' engine alone cannot open: always open through `render::open`.
4. `Annot` positions are view points (top-left, rotation applied), not PDF space.
5. The render queue is newest-first; the paint code relies on that order.
