# apps/pdf: every feature

Read this when you need to know whether Plume PDF does something, where it is done, its default and its limits.

| Feature | Where | Default, limits |
|---|---|---|
| Open files (dialog, command line, second launch, drop) | `App::open_path`, `App::ask_open`, `install_hook`, `Event::Opened` | one tab per file; a file already open switches to its tab; drop takes only `.pdf` |
| Tabs | `paint_title`, `App::switch_to`, `App::close_tab` | dirty tab asks before closing; Ctrl+Tab cycles |
| Page rendering by Windows' engine | `src/render.rs` | newest request first; a page picture is ≤ 6000 px wide and ≤ what the graphics card holds on a side (`picture_size`); CPU cache 384 MB |
| Continuous scroll, zoom, fit width/page | `App::zoom_to`, `fit_zoom`, `layout_rects` | zoom 10 %..800 %; opening zoom from `zoom` setting (fit width) |
| Page box, previous/next page | `paint_nav` | – |
| Thumbnails, outline | `paint_thumbs`, `paint_outline`, `edit::outline` | outline ≤ 100 000 items, 64 levels; only bookmarks to a page of the file |
| Dark pages | `render::invert` | off; file unchanged |
| Search | `text::find`, `App::run_search` | case-insensitive, no accent folding; 250 ms after typing; no text in form XObjects or scanned pages |
| Recent files, last page | `Memory` | 12 recent (7 shown); last page per file, on by default |
| Password-protected files | `App::give_password`, `Modal::Password` | RC4, AES-128, AES-256 (revisions 5 and 6); asks again when wrong; the copy saved keeps the file's protection |
| Set, change or remove a password | menu "Password…", `App::open_protect`, `Modal::Protect` | AES-256 (PDF 2.0); typed twice; written by the next save; a file its author restricted needs the author's password first |
| Print | `src/print.rs` | Windows' dialog; ≤ 300 dpi; pending annotations and values printed; a page is turned to fill the paper (setting `turn_pages`, on); pages that could not be drawn are named; the PC stays awake meanwhile; the window can be closed, the job goes on |
| Highlight, underline, strike out (snap to text) | `App::make_highlight`, `App::marker`, setting `mark` | highlight: 4 colours, yellow first, opacity 0.45 multiply in the file; lines: the pen's 4 colours |
| Sticky note | `App::place_note` | 22 × 20 icon, text in a dialog |
| Freehand ink | `App::make_ink` | 4 colours, 1, 2 or 5 pt |
| Text box | `App::place_text` | 4 colours, 9, 12, 16 or 24 pt; Helvetica for Western text, else a subset of the Windows font shown, embedded in the file |
| Signature (drawn) | `Signature`, `App::place_signature` | drawn once, kept in `signature.json`; written as a `/Stamp` annotation; no digital certificate |
| Move, resize, delete annotations made in this session | `Drag::Move`, `Drag::Resize`, `App::remove_annot` | highlights cannot move |
| Move, delete, change the words of annotations already in the file | `src/annots.rs`, `Hit::Old`, `Drag::MoveOld`, `Modal::OldText` | those their author did not lock; no resizing, no new colour; text boxes of other programs are redrawn only when simple |
| Form filling: text, checkbox, radio, combo (with typed value), list box (multi) | `src/edit.rs` forms, `App::click_field` | read-only and hidden fields left alone; password fields never written |
| Rotate pages | `edit::rotate_pages` | ±90° on selected thumbnails or the current page; from the menu of a page, on this page (`Menu.page`) |
| Delete pages | `edit::delete_pages` | at least one page must stay; removed pages leave nothing in the file |
| Reorder pages | thumbnail drag, `edit::moved_order` | – |
| Save pages as a new file | `App::ask_extract`, `edit::extract` | name `"<name> (pages a-b).pdf"`; no bookmarks in it when pages were left out |
| Split into files | `Modal::Split`, `App::split_to`, `edit::parse_ranges` | ranges like `1-3, 4-6, 7`; files in a chosen folder, free names |
| Merge | `App::merge_paths`, `edit::append` | into the open file, or a new "Merged.pdf" tab from the start screen; protected files refused; same-named fields renamed `name_2` |
| Undo, redo | `Undo`, `Tab::take_back` | 30 steps per tab (fewer for a big file), covers annotations, field clicks, text typed in a field (one step per field opened), page changes, and goes through a save |
| Select and copy text | `Tool::Select`, `text::caret`, `text::word_at`, `App::copy_selected` | on one page at a time; double click a word, Ctrl+A the page; no text in scanned pages |
| Save (replace original after confirmation; says when another program changed the file since, and when the file has a digital signature that will no longer be valid), Save a copy | `App::save`, `App::ask_save_as`, `App::save_to_with` | atomic write; copy suggested as `"<name> (edited).pdf"` |
| Keep protection when saving, or ask | `edit::to_bytes`, `protection_problem`, `Modal::Unprotected` | never silently weaker |
| Settings page | `src/ui/settings_view.rs` | theme, language (11), dark pages, opening zoom, remember page, signature, default apps link |
| Default PDF app registration | `plume_defaults::PDF` | done by Plume Suite / installer; settings button opens Windows' page |
| Languages | `src/i18n.rs` (English + French), generated `i18n_more` for the others | "system" = Plume's or Windows' language |

Not offered (no code for it in `apps/pdf`): editing page text or images, creating form fields, OCR, digital (certificate) signatures.
