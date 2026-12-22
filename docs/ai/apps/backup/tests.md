# backup: tests

Read this when you add, run or fix tests of Plume Backup.

`cargo test -p plume-backup` (PATH of the repository first, see `AGENTS.md`). Engine tests work on fresh folders in the system temp folder; none touches the user's data folder or the real Run key.

| File | Tests |
|---|---|
| `src/engine.rs` | `first_run_copies_everything_and_the_next_only_what_changed`, `unchanged_files_are_shared_not_copied`, `a_hash_decides_when_only_the_date_differs`, `mirror_keeps_removed_files_in_deleted_and_never_touches_the_source`, `versions_keep_removed_files_too`, `retention_by_number_and_by_age`, `deleted_files_expire_after_their_days`, `an_interrupted_run_resumes_where_it_stopped`, `a_half_written_file_is_never_left_under_its_name`, `excludes_and_temporary_files`, `patterns`, `a_missing_source_stops_everything`, `unsafe_plans_are_refused`, `restore_to_its_place_keeps_what_is_there`, `restore_elsewhere`, `browsing_a_snapshot`, `two_sources_with_the_same_name`, `verification_reads_the_copy_back`, `a_tampered_store_cannot_choose_where_a_restore_writes`, `a_junction_planted_in_a_snapshot_is_neither_read_nor_followed`, `a_store_made_by_1_7_0_restores_as_before`, `a_run_never_writes_through_a_junction_in_the_store`, `a_long_name_is_backed_up_and_restored`, `a_resumed_run_holds_only_what_the_sources_hold`, `a_restored_folder_has_its_empty_folders`, `an_interrupted_mirror_never_passes_for_a_finished_one`, `a_file_named_like_a_temporary_file_is_backed_up_kept_and_shown`, `a_restore_never_writes_to_the_backup`, `removed_files_are_kept_once_even_when_that_step_was_interrupted`, `a_resumed_run_drops_the_folders_gone_from_the_sources`, `hidden_files_and_folders_stay_hidden`, `names`, `a_file_that_became_a_folder_is_backed_up_in_the_same_run`, `a_big_file_says_how_far_it_is`, `what_changed_and_where_a_file_is`, `an_older_version_has_no_counts`, `a_plan_folder_belongs_to_one_pc` (owner, refusal, adoption of an old folder, `free_folder`, `own_folder` and a first backup in the new folder), `one_run_at_a_time_in_a_plan_folder`, `a_full_disk_frees_what_the_plan_no_longer_keeps_and_carries_on`, `a_full_disk_never_costs_a_version_the_plan_keeps_unless_asked`, `a_drive_that_rounds_the_dates_is_not_read_again`, `the_newest_version_is_the_last_one_made_whatever_its_name`, `taking_a_source_out_never_moves_another_into_its_folder`, `a_removal_cut_short_never_passes_for_a_version`, and the three of [internals-restore.md](internals-restore.md); ignored benchmark `many_small_files` |
| `src/cli.rs` | `parses_the_options`, `every_message_goes_through_the_app_tables`, `the_summary_counts_each_file_once`, `messages_round_trip`, `ensure_creates_once_and_is_idempotent`, `ensure_keeps_the_safety_rules`, `run_plan_backs_up_and_records` |
| `src/ui/mod.rs` | `schedules` (`is_due`), `a_drive_with_nothing_to_do_is_left_alone` (`look`), `the_window_gets_each_end_once_and_the_rest_at_its_pace` (`forward`), `percents`, `steppers`, `every_language_is_offered` |
| `src/ui/paint.rs` | `plan_texts` |
| `src/ui/status.rs` | `one_state_for_each_case`, `every_trouble_has_its_words`, `the_four_facts`, `time_left` |
| `src/settings.rs` | `a_file_that_does_not_read_is_kept_aside`, `failures_round_trip`, `plans_survive_a_round_trip` (old files with missing fields load) |
| `src/sys.rs` | `stamps_and_days`, `letters_and_places` |
| `src/today.rs` | `last_backup_and_next` |
| `src/i18n.rs` | `holes_counts_and_sizes` |

## Driving the window

Build with `--features test-hook`, set `PLUME_BACKUP_TEST_PORT`, `PLUME_BACKUP_DIR` (throwaway data folder) and, for the autostart switch, `PLUME_BACKUP_RUN_KEY`; drive it with the JSON commands of [interfaces.md](interfaces.md). Notifications then go to the state's `log`. `python apps/backup/tests/ui/test_window.py` goes through the pages with invented folders in a temporary folder: plans, a first and a second backup, what changed, search, versions of a file, restore, files left out, menu keys, `--versions`, the question before the oldest versions go.

## Not covered

- A real USB drive changing letters (`resolve` with serials) and real network shares.
- Power loss during a copy (interruption is simulated with the stop flag and leftover files).
- The tray icon and balloons on a real desktop.
