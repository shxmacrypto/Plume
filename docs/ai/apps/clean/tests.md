# apps/clean: tests

Read this when you run or write tests for Plume Clean, or drive its window from a script without touching real files.

## Rule

Tests work in temporary folders (`scan::tests::TempDir`) or in the sandbox (`PLUME_CLEAN_SANDBOX`): every place lives inside it, nothing outside can be removed, the real Recycle Bin is never filled or emptied. Elevation and outside programs are switched off in test-hook builds.

## Unit tests

`cargo test -p plume-clean`.

| File | Tests |
|---|---|
| `src/clean.rs` | `human_sizes`, `protected_paths`, `allowed_paths`, `sandbox_cleanup_and_rules` (whole cleanup, blocked browsers, admin), `bad_temp_folder_offers_nothing`, `temp_folder_rule`, `empty_folder_that_got_content_is_kept`, `ticked_empty_folders_are_cleaned`, `last_copy_of_a_duplicate_group_is_kept`, `duplicates_changed_since_the_comparison_are_kept`, `scan_based_rules`, `links_inside_places_are_removed_not_followed`, `place_swapped_for_a_junction_deletes_nothing_outside`, `scanned_folder_swapped_for_a_junction_deletes_nothing_outside`, `duplicate_folder_swapped_for_a_junction_keeps_the_last_copy`, `temp_folder_that_is_a_junction_to_a_guarded_folder_offers_nothing`, `scan_started_inside_a_protected_folder_offers_nothing`, `confirmation_says_what_the_recycle_bin_cannot_take`, `large_file_rewritten_since_the_scan_is_kept`, `old_download_changed_since_it_was_listed_is_kept`, `names_ending_in_a_dot_or_a_space_never_remove_their_neighbour`, `a_temporary_file_of_today_stays`, `long_paths_go_too`, `the_map_never_removes_windows_programs_or_the_folders_of_the_user` (reads this PC's folders, touches nothing), `one_thing_of_the_map_goes_and_only_it`, `the_bin_is_emptied_before_it_receives`, `the_list_looked_at_is_followed_by_its_kind`, `a_file_put_in_downloads_today_is_not_old`, `a_folder_put_in_downloads_today_is_not_old`, `a_download_that_is_only_online_is_not_offered`, `a_folder_in_use_stays_whole` (starts two copies of cmd.exe in the test folder), `the_users_own_folders_are_never_empty_folders`, `what_was_cleaned_leaves_the_scan`, `what_is_left_alone_is_never_suggested`, `what_is_left_alone_leaves_the_list_shown`, `the_question_only_says_what_will_happen`, `another_account_only_cleans_windows_files`, `the_files_of_the_other_users_are_told_from_the_rest`, `the_space_shown_is_the_one_of_the_drive_that_gains`, `a_browser_opened_since_the_measure_keeps_its_cache` (starts itself again alone, with the sandbox variables). `set_old` sets both dates of a file or folder, `set_written` only when it was written. The rules of the tests take "now" two days ahead, so that files just made are old enough for the temp kinds |
| `src/scan.rs` | `sizes_add_up`, `wide_tree_with_many_threads`, `missing_folder_is_marked`, `what_was_removed_leaves_the_tree` |
| `src/dupes.rs` | `finds_same_content_only` (content, hard links) |
| `src/i18n.rs` | `a_translation_may_move_the_holes`, `no_text_with_several_holes_is_filled_by_place` |
| `src/ui/map.rs` | `treemap_fills_the_area` |
| `src/drives.rs` | `has_the_system_drive` (reads the real drive list) |
| `src/settings.rs` | `defaults_and_partial_files`, `every_language_is_offered` |

Junction tests create real junctions inside the temp folder (helper `junction`).

## Driving the window

`cargo build --profile fast -p plume-clean --features test-hook`, then run with `PLUME_CLEAN_TEST_PORT`, `PLUME_CLEAN_SANDBOX=<temp dir>`, `PLUME_CLEAN_DIR=<temp dir>`, `PLUME_CLEAN_NOACTIVATE=1`, optionally `PLUME_CLEAN_SANDBOX_RUNNING`, `PLUME_CLEAN_SANDBOX_OTHER=1`, `PLUME_CLEAN_SANDBOX_ADMIN=1`, `PLUME_TEST_FOLDER`. Commands in [interfaces.md](interfaces.md). `python apps/clean/tests/ui/run.py [exe]` does it in a temporary sandbox: a setting changed during a measure, a scan during a search for duplicates, removal from the map (cancel, OK, refused, in use), a scan or a measure while a question, a menu or a review is open, the order of a cleanup, what a cleanup leaves in the lists and in the map, a folder in use, what is never suggested, the rights of another account, pictures. Each click of the script first waits for a fresh paint (`painted`): a command is answered before the window has drawn again, and a click lands on what was last drawn.

## Not covered

The real Recycle Bin (`SHEmptyRecycleBinW`, recycling through `IFileOperation`), real browser cache layouts, real elevation (with this account or another one), files in use on a real system folder.
