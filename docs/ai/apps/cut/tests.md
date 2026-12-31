# cut: tests
Read this when you run, add or fix Plume Cut's tests.

## Unit tests (`cargo test -p plume-cut`)

| File | Tests |
|---|---|
| `model.rs` | `append_and_place`, `split_keeps_the_picture_in_place`, `trims_stop_at_neighbours_and_media`, `ripple_delete_closes_gaps`, `moving_clips`, `snapping`, `undo_redo`, `undone_ids_are_never_given_again`, `speed_changes_length`, `transitions_and_layers`, `texts_find_room`, `sub_range_starts_at_zero`, `frame_rate_change_keeps_times`, `copies_find_room`, `tracks_added_by_hand`, `tracks_removed_by_hand`, `tracks_undo_redo`, `times`, `a_transition_fits_the_clips_it_joins`, `a_voice_finds_its_place`, `a_movement_is_the_same_in_a_part_of_the_edit`, `a_file_leaves_with_its_clips`, `pieces_are_taken_out_of_a_clip`, `a_cut_loses_no_frame`, `any_order_of_edits_holds_together` (thousands of random edits; its message says the seed and the edits done) |
| `quiet.rs` | `silences_are_found_and_short_pauses_stay`, `a_doubt_leaves_the_clip_as_it_is` |
| `render.rs` | `sizes`, `placing`, `numbers_and_tempo`, `three_clips_text_crossfade_music`, `hardware_and_hevc`, `preview_plans_and_muted_or_hidden_tracks`, `export_follows_tracks_added_and_removed`, `dip_on_main_track_goes_through_black`, `texts_are_drawn_as_written`, `text_transitions_are_exported`, `playing_from_a_frame_is_the_export_from_there`, `text_motion_matches`, `modern_and_turned_photos_are_exported_upright_and_whole`, `texts_keep_their_emoji_and_scripts`, `hdr_films_are_not_washed_out`, `photos_move_as_the_preview_shows`, `hundreds_of_clips_make_short_command_lines`, `a_film_made_in_parts_is_whole`, `a_transparent_picture_stays_so_when_its_colours_change`, `a_transparent_film_stays_so_when_its_colours_change`, `sound_and_picture_that_do_not_begin_together_stay_together`, `films_have_the_colours_of_their_photos_and_say_which`, `loud_sounds_together_do_not_crackle`, `a_frame_saved_is_the_one_of_the_film`, `only_media_are_read` |
| `assets.rs` | `two_files_at_a_time`, `a_project_that_is_left_asks_for_nothing_more` |
| `project.rs` | `relative_paths`, `save_load_and_move_the_folder`, `foreign_shares_and_device_paths_are_not_opened`, `old_or_partial_files_open`, `tracks_of_before_and_tracks_by_hand_are_kept`, `saving_touches_no_other_file_and_a_failure_keeps_the_old_project`, `the_other_files_are_found_beside_the_first`, `a_project_reaches_the_disk_before_it_takes_the_place_of_the_old_one`, `missing_files_keep_the_place_they_were_at`, `a_project_gone_has_no_card` |
| `captions.rs` | `captions_are_read_whatever_wrote_them`, `captions_go_to_the_timeline_and_back` |
| `voice.rs` | `a_take_is_a_whole_wav_file` (made-up microphone) |
| `preview.rs` | `colour_adjust`, `a_frame_that_cannot_be_read_is_not_asked_again`, `cache_forgets_the_oldest`, `the_last_frames_are_in_the_same_limit`, `the_sound_stops_while_its_program_says_nothing`, `a_film_without_sound_waits_for_its_first_picture` |
| `ffmpeg.rs` | `probe_parsing`, `helpers`, `colours_are_multiplied_by_their_opacity`, `the_light_and_the_colours_of_a_film` |
| `export.rs` | `never_overwrites`, `guesses_come_from_what_was_exported` |
| `tools.rs` | `ffmpeg_is_checked_against_its_pin`, `two_installs_at_once_download_once`, `extracts_and_keeps_existing` (local server, temp folders) |
| `settings.rs` | `partial_files_load`, `settings_reach_the_disk_before_they_take_the_place_of_the_old_ones`, `documents_and_videos_are_where_windows_has_them` |
| `i18n.rs` | `messages_from_elsewhere_are_translated`, `every_text_has_its_french` |
| `ui/mod.rs` | `args`, `every_language_is_offered`, `a_failed_save_keeps_the_changes_and_says_so_once` |
| `ui/props.rs` | `the_playhead_keeps_its_time_when_the_rate_changes`, `values_typed_are_read_as_they_are_shown` |
| `ui/timeline.rs` | `video_clips_with_sound_show_their_sound` |

Run them with the pinned FFmpeg at each release: a version may read a file otherwise (9.1 left a hole in the sound at each cut that 9.0.2 did not: `a_film_made_in_parts_is_whole`). Tests that run FFmpeg (in `render.rs`, helper `ffmpeg_here`) only run when `PLUME_TOOLS_DIR` names a folder with FFmpeg; otherwise they print that they were skipped. Tests that touch the language take `i18n::LANG`.

## End to end (`apps/cut/tests/e2e.py`)

```
cargo build --profile fast -p plume-cut --features test-hook
python apps/cut/tests/e2e.py <plume-cut.exe> [--shots DIR]
```

Makes its own media with FFmpeg test sources in a temp folder, starts the window with `PLUME_CUT_TEST_PORT` (47613 unless it is already set), `PLUME_CUT_NOACTIVATE`, `PLUME_CUT_MUTE`, `PLUME_SUITE_LANG=en`, `PLUME_SUITE_THEME=dark` and temp `PLUME_CUT_DIR` / `PLUME_CUT_PROJECTS` / `PLUME_CUT_OUT` / `LOCALAPPDATA` / `APPDATA`, builds a 3-clip edit with a text, a crossfade and ducked music, exports 9:16 and 16:9 (720p, H.264, processor) and 1:1 (720p, H.265, graphics card) and checks the files with ffprobe (length, size, streams). FFmpeg from `PLUME_TOOLS_DIR`, else the suite's tools folder (read only). Pictures of the window (command `shot`) to `--shots`. Runs at below-normal priority and closes only its own window.

`apps/cut/tests/e2e_files.py <plume-cut.exe> [--shots DIR]` (same port, same rules): files moved and found again, Save project as, the movement of a photo, Esc during a drag, an import that ends after another project was opened, closing during an export, captions in and out, a voice from the made-up microphone and no microphone at all, light and German.

`apps/cut/tests/e2e_waits.py <plume-cut.exe>` (same port, same rules): files read while a clip is held, a drag whose end never comes, the autosave during a drag, another project opened then; the start screen and projects on a slow disk (made up); files put back in their place or made again; an import undone while it is drawn, then done again; files given before FFmpeg is there (its archive from a server on this PC, with a download that fails first).

`apps/cut/tests/e2e_timeline.py <plume-cut.exe> [--shots DIR]` (same port, same rules): an import is one step of undo, a click that trembles, the timeline that follows the playhead and goes on past its ends, the menu of a file, files missing in the export dialog, the frame saved as a picture, the silences cut out, a film that plays while the window is minimised.

Without anything on the screen: run them on another desktop ([testing](../../global/testing.md)).

## Not covered

The real FFmpeg download over the internet, waveOut sound output, the real microphone (its delay too), films and photos of a real phone, the J/K/L shuttle timing, drag and drop from Explorer, hardware encoder fallback on a real failing GPU, the unsaved-project question and the single-instance hand-off.
