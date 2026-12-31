# apps/launcher (Plume Launcher app): tests
Read this when you change Plume Launcher and need to know what is tested and how to run it.

```
cargo test -p plume-launcher
cargo build --profile fast -p plume-launcher --features test-hook
python apps/launcher/tests/e2e.py      (LAUNCHER_EXE: that program; see below)
```

## Unit tests by subject

| File | Tests | Covers |
|---|---|---|
| `calc.rs` | `arithmetic`, `functions_and_constants`, `percentages`, `not_calculations`, `units`, `lang_en` … `lang_zh`, `other_languages_do_not_make_noise`, `a_long_paste_does_not_crash`, `nested_sums_take_no_time`, `number_format`, `numbers_as_each_language_writes_them`, `shown_short`, `squares_and_cubes`, `exact_units`, `codes_are_not_products`, `dates_are_not_calculations` | [internals-calc.md](internals-calc.md) |
| `rank.rs` | `match_order`, `accents_and_case`, `no_match`, `several_words`, `frecency_and_queries`, `history_stays_small`, `letters_that_match`, `short_names`, `two_histories_joined` | scoring order, folding, history limits |
| `ui.rs` | `windows_and_commands`, `the_newest_file_first`, `folders_with_accents`, `the_box_fits_the_screen`, `sources_together`, `calculation_first`, `picks_come_first`, `sources_can_be_turned_off`, `open_its_folder_only_where_there_is_one`, `results_in_groups`, `folder_shown_from_the_user_folder`, `the_empty_box_is_full_of_what_is_searched`, `pages_are_named_in_the_language_in_use`, `icons_of_files_do_not_stay_for_ever`, `a_held_suite_file_is_read_again`, `the_longest_text_is_quick`, `short_names_and_sites` | `results` merging; `can_reveal`, `lines`; `keep_icons`; `stamp` |
| `pages.rs` | `keywords_both_languages`, `every_page_is_well_formed`, `nothing_for_noise`, `more_words_cover_every_page`, `whole_keyword_beats_a_longer_name`, per-language cases, `every_interface_language` (re-runs the test binary per language with `PLUME_SUITE_LANG`) | [internals-settings-pages.md](internals-settings-pages.md) |
| `files.rs` | `outermost_roots`, `index_and_search`, `the_newest_of_a_common_name`, `turned_off_nothing_is_kept`, `folders_of_a_cloud_are_read_and_links_are_not`, `what_happens_on_the_disk_is_known`, `too_much_at_once_is_left_for_later` (temp folder) | [internals-file-index.md](internals-file-index.md) |
| `watch.rs` | `what_is_not_indexed_is_not_noted`, `a_cut_answer_is_not_read_past_its_end` | what is noted; the answer of Windows read within its bounds |
| `actions.rs` | `what_each_result_offers` | actions of each kind |
| `typed.rs` | `addresses`, `paths` | addresses and paths typed whole, what stays a search |
| `apps.rs` | `not_apps`, `reads_a_start_menu_folder`, `each_app_once_whatever_the_language_of_windows`, `what_is_gone`, `a_disk_that_is_not_there_is_not_a_file_that_is_gone` | shortcut filtering, one row per app, history of what is gone, `whereabouts` |
| `open_windows.rs` | `found_by_title_or_app`, `a_window_that_is_gone` | matching; nothing done to a window that closed |
| `commands.rs` | `found_in_every_language`, `not_by_accident`, `those_that_close_everything_ask`, `a_bin_already_empty_is_no_error` (Windows is not asked) | words, question before closing the session |
| `sys.rs` | `shortcuts`, `a_program_starts_in_its_own_folder`, `opened_by_windows` (ignored: Windows really opens a program that shows nothing), `signs_are_shown_as_on_the_keyboard` | `Hotkey::parse`, `label`, `shown_on`, validity; `start_folder` |
| `settings.rs` | `web_address`, `saves_reach_the_disk_before_they_take_the_files_place`, `old_files_keep_working`, `a_damaged_file_is_kept_aside`, `a_held_file_is_not_written_over`, `sites_by_their_short_name` | encoding, `write_atomic`, defaults, `read_saved` |
| `settings_ui.rs` | `every_language_is_offered` | language list and codes |
| `icons.rs` | `opaque_without_alpha` | `fix_alpha` |
| `i18n.rs` | `holes`, `every_string_is_translated` | French for every `tr("…")` in `ui.rs`, `settings_ui.rs`, `main.rs` |

Unit tests touch no registry and open nothing.

## Driving the app

A `test-hook` build with `PLUME_LAUNCHER_TEST_PORT`, `PLUME_LAUNCHER_DIR` (throwaway folder), `PLUME_LAUNCHER_APPS_DIR`, `PLUME_LAUNCHER_FILE_ROOTS`, `PLUME_LAUNCHER_WINDOWS`, optionally `PLUME_LAUNCHER_HOTKEY` (e.g. `Ctrl+Alt+Shift+F11`, never Alt+Space) and `PLUME_LAUNCHER_RUN_KEY`. Commands in [interfaces.md](interfaces.md). In this mode nothing is opened for real: check `state.actions`. `state.show_ms` measures the time from the call to the first painted frame (README quotes 2 to 35 ms).

`apps/launcher/tests/e2e.py` does it all in throwaway folders, one function a scenario (a name as argument: only those that contain it):

| Variable | Use |
|---|---|
| `LAUNCHER_EXE` | the `test-hook` build |
| `LAUNCHER_PORT` | 48960 unless set |
| `LAUNCHER_PICTURES` | a folder for pictures of the box and of the settings (none unless set) |

Run it on a desktop that is not seen: the settings window and the box are real windows.

## Not covered by tests

- The real Alt+Space (the script takes another shortcut away from the launcher, and gives it back).
- `shell:AppsFolder` enumeration (skipped with `PLUME_LAUNCHER_APPS_DIR`).
- Shell icons (`icons::load`) and the tray menu.
- The timers of the index (30 minutes, 6 hours); a folder on a USB key or a network.
- `--unregister` against a running instance.
