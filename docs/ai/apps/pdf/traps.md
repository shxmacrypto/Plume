# apps/pdf: traps and invariants

Read this when something looks wrong but may be on purpose, or before changing rendering, saving or page removal.

1. **Two PDF engines.** Windows (`Windows.Data.Pdf`) draws; lopdf reads structure and edits. A file Windows opens may fail in lopdf: the tab is then read-only (`Tab.readonly`), not broken. After an edit, Windows draws bytes produced by lopdf (`App::reload_tab`), so a lopdf serialization bug shows on screen. (Code, `src/ui/mod.rs` module comment.)
2. **The rendered bytes are unprotected in memory.** `reload_tab` and print use `edit::to_bytes_unprotected`; this never reaches disk. Saving always goes through `edit::to_bytes` with the original protection. Do not "simplify" by saving `Tab.bytes`. (Code comments in `reload_tab`, `print`.)
3. **Windows' engine refuses the AES-256 of PDF 2.0** (security handler revision 6, what Acrobat writes and what this app writes), and opens RC4, AES-128 and the older AES-256 (revision 5). `render::open` then reads the file with lopdf and its password and gives Windows the plain bytes, in memory only. Never call `PdfDocument::LoadFrom…` elsewhere (test `p2_a_new_protection_opens_here`).
4. **Never a weaker protection in silence.** If `protection_problem` says the original protection cannot be written back, the person is asked (`Modal::Unprotected`). (Doc comment of `Modal::Unprotected`.)
5. **Removing pages must remove everything of them**: lopdf writes every object it holds, reachable or not. `edit::to_bytes` prunes what nothing leads to, but bookmarks, fields and links still lead to a removed page. Always go through `set_order` → `forget_pages`; `extract` also drops the outline. (Doc comment of `forget_pages`; tests "removed_pages_leave_nothing…".)
6. **`flatten` before any page-list change**: inherited `MediaBox`, `CropBox`, `Rotate`, `Resources` are copied into each page, otherwise moving a page loses its size or fonts. (Doc comment of `flatten`.)
7. **Positions are view points, not PDF points.** Annotations, drags, field rectangles on screen are top-left based and rotation-applied; convert with `PageGeom` only at the edges. Field `rect` in `Field` is PDF space (converted with `view_rect` for display).
8. **Render queue is LIFO**: `Renderer::request` pushes at the end and the thread pops the last; `paint_pages` sorts so the page nearest the centre is pushed last. Reversing the sort makes visible pages arrive last. (Doc comment of `App::want`.)
9. **Bitmap encoder fallback**: rendering asks for BMP output (no PNG compression); if Windows refuses once, the thread uses PNG for the rest of its life (`bmp` flag in `render::draw`).
10. **lopdf's own outline reader is not used** (`get_toc` misses named destinations and loops on broken files). Every walk of outline, fields and name trees is iterative with a `seen` set and a depth cap; keep it so (tests `looping_bookmarks_end`, `looping_fields_end`, fuzz test).
11. **Font reading is bounded** (`MAX_WIDTHS`, `MAX_ENCODING`, 64 MB page content): hostile PDFs otherwise exhaust memory (tests in `src/text.rs`).
12. **Same field name after merge = one field** for other readers; `append` renames to `name_2`… (comment in `edit::append`, test `merged_copies_of_a_form_keep_their_own_fields`).
13. **Password fields are never written** (`/V` removed, stars in the appearance), ISO 32000-1 12.7.4.3.
14. **Highlights do not move**: `Drag::Move` resets their rect (they stay on their text).
15. **Undo of a page change holds a whole clone of the document** (`Undo::Doc`): 30 steps per tab at most, fewer for a big file (`push_undo`, `UNDO_DOC_BYTES`). Always add steps through `push_undo`.
16. **Ctrl+S never writes the original without the "Replace" confirmation**; a document without a path goes to "Save a copy". (Doc comment of `App::save`.)
17. **The single native edit box** is shared by search, page box, dialogs and form fields (`EditFor`, `place_edit`); `edit_shown` must follow `edit_for` or the box keeps stale text.
18. **`PLUME_PDF_TEST_PORT` disables the single-instance hand-off**, so tests can run beside a real window (`PLUME_PDF_TEST_PLACE` brings it back).
19. **Print in test builds never prints** (`#[cfg(feature = "test-hook")]` version of `print::run`).
20. **Page 0 is never "restored"** (`restore` filters `n > 0`): opening at the top is the default anyway.
21. **What ends later refers to a tab by its `id`** (`App::with_tab`), not by `App.cur`: a second launch can open a file while a dialog of Windows is on screen. A dialog drawn here keeps its tab in use until the answer (`App::asking`, `App.waiting`).
22. **The scroll position is in content units, which depend on the zoom**: after a change of the zoom, `sy` must be computed again (`lay_out`, `zoom_to`). Never set it from rectangles laid out with another zoom.
23. **`Window::set_hook` does nothing before the window has its handler** (inside `App::new`): the hook is set by `App::listen`, called from `main`. `tests/e2e.py` checks it (closing with changes, end of the session, a dropped file).
24. **The thread that got the printer's DC must live as long as the job** (GDI frees a DC with its thread): `main` waits, it does not end its thread. The single-instance place is given back before (`Place`), or the next start would wait 10 seconds.
