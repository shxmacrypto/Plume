# apps/notepad: tests

Read this when you run, add or look for tests of Plume Notepad.

## Run

```
cargo test -p plume-notepad
cargo build --profile fast -p plume-notepad --features test-hook
```

Unit tests write files only in the temp folder and registry keys only under `HKCU\Software\PlumeNotepadUnitTest\<name>-<pid>` (removed after). Some tests call Windows (code pages, `ReplaceFileW`, `attrib`, region formats).

## Unit tests by subject

| Subject | File | Tests |
|---|---|---|
| Command lines | `src/main.rs` | `command_lines`, `print_switches_are_not_dropped` |
| The shortcut anywhere, screens | `src/sys.rs`, `src/pads.rs` | `the_shortcut_takes_no_letter_away`, `the_screens_are_known`, `a_pad_comes_back_where_it_can_be_seen` |
| Commands on lines | `src/lines.rs` | `lines_are_duplicated_and_deleted`, `lines_are_joined`, `lines_are_sorted_as_windows_does`, `repeated_lines_and_end_spaces_go`, `upper_and_lower_case`, `a_big_file_is_sorted_quickly` |
| Spelling | `src/spell.rs` | `the_dictionaries_of_the_person`, `letters_of_a_language`, `only_words_of_sentences`, `wrong_words_are_found_by_windows` (this PC's English dictionary) |
| Text model, undo | `src/text.rs` | `insert_and_lines`, `typing_merges_into_words`, `backspace_merges_and_undo_restores_selection`, `delete_forward_joins_lines`, `unicode_moves`, `words`, `replace_many_is_one_step`, `saved_state`, `indent_lines`, `set_text_undoable`, `lines_move`, `words_counted`, `a_text_read_again_keeps_only_the_lines_that_differ`, `moves_by_whole_characters`, `many_replacements_in_one_long_line_are_quick` |
| Selection by the mouse | `src/editor.rs` | `a_selection_by_the_mouse_ends_when_the_text_changes`, `a_drag_goes_on` |
| Waiting for a file to be closed | `src/wait.rs` | `waits_until_the_file_is_closed`, `the_end_of_the_window_is_the_end` |
| Clipboard, delay before writing | `src/clip.rs`, `src/model.rs` | `the_clipboard_is_waited_for_a_moment`, `a_big_text_slow_to_write_is_written_less_often`, `a_big_text_does_not_make_the_others_wait` |
| Encodings, endings | `src/codec.rs` | `line_endings`, `utf8_with_and_without_bom`, `utf16_both_ways`, `ansi_detection_and_code_pages`, `n4_unchanged_file_is_byte_identical`, `n4_one_character_changed_changes_only_its_bytes`, `n5_mostly_utf8_with_a_stray_byte_stays_utf8_and_says_so`, `n5_ansi_reports_invalid_sequences`, `n4_lines_added_and_removed_keep_the_others_endings`, `reopen_as_other_encoding` |
| Layout | `src/layout.rs` | `widths_and_tabs`, `wrap_at_spaces`, with a real font: `arabic_and_hebrew_are_where_they_are_drawn`, `joined_emoji_and_accents_are_one_character`, `rows_of_arabic_are_cut_between_words` |
| Find | `src/search.rs`, `src/ui/results.rs`, `src/ui/mod.rs` | `matches_of_every_tab_in_order`, `the_words_around_a_match`, `a_search_begun_in_another_tab_starts_at_the_caret`, `replace_all_in_one_long_line_is_quick`, `plain_case_and_words`, `next_and_prev_wrap_around`, `regex_groups_and_escapes`, `replace_one_selected_match` |
| Files, session, pads storage | `src/store.rs` | `write_atomic_flushes_before_the_rename`, `session_and_backups_round_trip`, `unreadable_session_keeps_unsaved_tabs`, `failed_save_keeps_the_original`, `save_replaces_and_falls_back`, `absent_session_brings_the_texts_back`, `a_damaged_session_and_a_power_cut_lose_nothing`, `the_one_that_has_the_folder_is_asked_again`, `a_tab_remembers_the_bytes_it_would_lose`, `settings_defaults_and_old_files`, `recent_files`, `pads_ids_and_titles`, `two_at_once_have_each_their_folder`, `nothing_is_taken_from_the_second_folder_when_the_disk_is_full`, `a_missing_file_and_a_missing_drive_are_told_apart`, `a_file_with_two_names_stays_one_file`, `unreadable_pads_are_not_written_over` |
| Registry plans | `src/registry.rs` | `ifeo_on_and_off_on_an_empty_key`, `ifeo_keeps_what_windows_put_there`, `someone_elses_debugger_is_not_removed`, `the_replacement_never_points_at_the_program_an_update_set_aside`, `an_older_replacement_is_told_apart`, `command_lines_from_windows`, `print_switches_from_windows`, `run_key_and_associations` |
| Protected copy | `src/protect.rs` | `permissions_of_program_files_are_safe_others_are_not`, `a_folder_ordinary_users_can_write_is_refused`, `the_copy_is_made_refreshed_and_removed`, `who_is_started`, `this_test_is_not_elevated` |
| Printing layout | `src/print.rs` | `the_text_sits_inside_the_margins_and_the_printable_area`, `pages_hold_every_row_in_order`, `long_lines_wrap_inside_the_width_and_go_on_over_the_next_page`, `tabs_and_wide_characters_are_measured_as_drawn`, `widths_from_the_printer_cut_the_rows`, `the_pages_asked_for`, `what_went_wrong_is_said_plainly` |
| Date stamp | `src/ui/mod.rs` | `the_stamp_of_this_region`, `the_stamp_of_other_regions` |
| Languages | `src/ui/settings_view.rs`, `src/i18n.rs` | `every_language_is_offered`, `holes` |

## Driving the window

Test build + `PLUME_NOTEPAD_TEST_PORT`, `PLUME_NOTEPAD_DIR` (temp), `PLUME_NOTEPAD_NOACTIVATE`, `PLUME_NOTEPAD_HOTKEY=0`, optionally `PLUME_NOTEPAD_TEST_HKLM` / `PLUME_NOTEPAD_TEST_HKCU`, `PLUME_NOTEPAD_PRINT_FILE`. In that build the registry roots are test roots, no UAC prompt appears, the clipboard is private and nothing reaches paper. Commands: [interfaces.md](interfaces.md). 

`python apps/notepad/tests/e2e.py <plume-notepad.exe>` (a test-hook build; names of checks after it: only those) does that: two at once, a full disk, missing drives, a failed "Save as", an emptied file, a search over tabs, pads off screen, the settings open, hard links, the commands on lines, "All tabs", spelling, a file that goes away while it is saved, a lost list of tabs, several files opened at once, `--ifeo` waiting for its file, files changed outside, the last pad, invalid bytes after a restart, a name that is not valid text, a mouse drag cut short. `--shots DIR [--lang de] [--theme dark]` takes pictures of those screens instead. Its data goes in `%TEMP%\plume-notepad-e2e`, its registry keys under `HKCU\Software\PlumeNotepadE2e`.

## Not covered

The real IFEO redirection in HKLM, the real Program Files copy and its owner change, the hand-over from the copy to the person's program (the wait itself is tested), the UAC prompt, "Save all" with several questions (needs the window: socket `menu {id: 2}` then `dialog`), the real Run value and file associations, the tray icon and the global hotkey on a real desktop, input method composition, real printers and the print dialog, a real shutdown, two copies at different integrity levels (two at once are tested, at the same level), a real second screen of another scale, "Add to the dictionary".
