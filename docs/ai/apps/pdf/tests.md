# apps/pdf: tests

Read this when you run, add or look for tests of Plume PDF.

## Run

```
cargo test -p plume-pdf
cargo build --profile fast -p plume-pdf --features test-hook
```

Unit tests need Windows (some open documents with `Windows.Data.Pdf`). They write only to the temp folder.

## Unit tests by subject

| Subject | File | Tests |
|---|---|---|
| Geometry | `src/edit.rs` | `geometry_round_trips_every_rotation`, `geometry_is_inherited_from_the_page_tree` |
| Page order, delete, rotate, extract, split | `src/edit.rs` | `order_move_delete`, `rotate_turns_and_wraps`, `extract_and_split`, `split_parts_take_free_names` |
| Removed pages leave nothing | `src/edit.rs` | `removed_pages_leave_nothing_in_the_file`, `removed_pages_leave_nothing_in_the_file_each_way`, `bookmarks_of_deleted_pages_go_the_rest_stay_linked` |
| Merge | `src/edit.rs` | `merge_keeps_every_page_and_form`, `merged_copies_of_a_form_keep_their_own_fields` |
| Outline | `src/edit.rs` | `outline_is_read`, `looping_bookmarks_end` |
| Annotations | `src/edit.rs` | `annotations_are_written_and_read_back`, `annotations_on_a_turned_page`, `annotation_names_are_unique`, `words_are_underlined_and_struck_out` |
| Annotations already in the file | `src/annots.rs` | `annotations_of_the_file_are_listed`, `deleting_takes_the_words_the_window_and_the_answers_away`, `a_shared_drawing_stays`, `moving_takes_every_point_along_on_a_turned_page_too`, `words_change_in_a_note_a_highlight_and_a_text_box`, `annotations_of_other_programs` |
| Text of any language | `src/fonts.rs` | `any_language_is_written_and_read_back` (drawn again by Windows and its text extracted), `a_form_filled_in_another_alphabet_shows_it`, `a_subset_is_small_and_whole`, `a_text_box_is_as_high_as_its_text` |
| Undo memory, undo and redo through a save, Tab in a form, password refused by lopdf | `src/ui/mod.rs` | `undo_copies_of_a_big_file_are_bounded`, `undo_and_redo_go_through_a_save`, `tab_goes_from_field_to_field`, `a_password_lopdf_asks_for_makes_the_tab_read_only`, `a_password_set_stays_after_an_undo` |
| Forms | `src/edit.rs` | `forms_are_found_and_filled`, `looping_fields_end`, `every_kind_of_form_field_is_offered`, `crafted_form_is_read_as_the_specification_says`, `radio_buttons_are_chosen_one_at_a_time`, `choices_are_written_with_their_values`, `filled_choices_show_in_windows_engine`, `a_field_on_a_turned_page_is_filled_the_right_way`, `a_password_typed_is_never_written`, `a_list_box_shows_the_option_chosen` |
| Protection | `src/edit.rs` | `protected_files_need_their_password_and_stay_protected`, `p2_saving_keeps_algorithm_permissions_and_owner_password`, `p2_a_file_that_opens_without_a_password_keeps_its_restrictions`, `p2_a_protection_that_cannot_be_written_again_is_never_weakened`, `p2_a_new_protection_opens_here` |
| Saving | `src/edit.rs` | `saving_goes_through_a_temporary_file`, `text_helpers` |
| Text and search | `src/text.rs` | `text_comes_out_with_its_lines`, `search_ignores_case_and_finds_every_match`, `a_drag_selects_the_characters_under_it`, `where_a_press_falls_in_the_text`, `the_word_around_a_press`, `hostile_fonts_stay_bounded`, `width_tables_stay_bounded`, `a_font_shared_by_every_page_is_read_once`, `matrices` |
| Robustness | `src/fuzz_tests.rs` | `damaged_files_never_panic_nor_hang`: 300 damaged copies (bytes changed, cut, repeated or dropped) of six test PDFs go through load, text, outline, fields, annotate, fill, rotate, save, extract, delete, reorder, append; none may panic or take over 30 s (under a second each, alone). `PLUME_PDF_FUZZ`, `PLUME_PDF_FUZZ_SEED` |
| Rendering | `src/render.rs` | `dark_pages_keep_contrast_without_pure_black_or_white` |
| Printing | `src/print.rs` | `ranges_and_fitting`, `a_landscape_page_is_turned_to_fill_the_paper`, `pages_not_printed_are_named` |
| Settings | `src/settings.rs` | `signature_is_cropped_to_its_drawing`, `recent_files_stay_unique_and_short`, `settings_of_older_versions_open` |
| Language | `src/ui/settings_view.rs`, `src/i18n.rs` | `every_language_is_offered`, `holes_are_filled_in_order`, `every_text_has_its_french` |
| Command line | `src/main.rs` | `arguments_keep_quoted_spaces` |
| Sample documents | `src/samples.rs` | `showcase_documents_read_back` |

Test documents: `edit::sample(pages)` (A4, Helvetica 14), `edit::sample_form` (text field `name`, checkbox `agree`), `edit::with_outline`, the byte-written `crafted_form` (radio group `size`, combo `country`, multi list `toppings`, typed combo `city`, read-only `ref`, list `answer` with shared values, radios without appearance `pay`), and `samples::report` / `samples::form` (screenshots).

## End to end

`python apps/pdf/tests/e2e.py <plume-pdf.exe> [--port N] [--shots <folder>] [--lang fr] [--theme light]` (a `--features test-hook` build): text in several alphabets, the annotations of a file moved, changed, deleted and undone, a password set, asked, kept and removed, a file changed by another program. Everything in a temporary folder.

## Driving the window

Build with `--features test-hook`, start with `PLUME_PDF_TEST_PORT`, `PLUME_PDF_DIR` (a temp folder), `PLUME_PDF_NOACTIVATE`, and the plume-ui dialog answers (`PLUME_TEST_FILES`, `PLUME_TEST_SAVE`, `PLUME_TEST_FOLDER`). Commands: [interfaces.md](interfaces.md). No UI/e2e script for this app exists in the repository (none found under `apps/pdf` or `tools`); scripts are written per task against the socket.

## Not covered by automated tests

The real print path (dialog, printer DC), drag and drop, the second-launch hand-off, the window's look, `Windows.Data.Pdf` behaviour on unusual files, and performance on very large files.
