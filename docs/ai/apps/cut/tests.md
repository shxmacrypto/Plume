# cut: tests
Read this when you run, add or fix Plume Cut's tests.

## Unit tests (`cargo test -p plume-cut`)

| File | Tests |
|---|---|
| `model.rs` | `append_and_place`, `split_keeps_the_picture_in_place`, `trims_stop_at_neighbours_and_media`, `ripple_delete_closes_gaps`, `moving_clips`, `snapping`, `undo_redo`, `undone_ids_are_never_given_again`, `speed_changes_length`, `transitions_and_layers`, `texts_find_room`, `sub_range_starts_at_zero`, `frame_rate_change_keeps_times`, `copies_find_room`, `tracks_added_by_hand`, `tracks_removed_by_hand`, `tracks_undo_redo`, `times`, `a_transition_fits_the_clips_it_joins`, `a_voice_finds_its_place`, `a_movement_is_the_same_in_a_part_of_the_edit` |
| `render.rs` | `sizes`, `placing`, `numbers_and_tempo`, `three_clips_text_crossfade_music`, `hardware_and_hevc`, `preview_plans_and_muted_or_hidden_tracks`, `export_follows_tracks_added_and_removed`, `dip_on_main_track_goes_through_black`, `texts_are_drawn_as_written`, `text_transitions_are_exported`, `playing_from_a_frame_is_the_export_from_there`, `text_motion_matches`, `modern_and_turned_photos_are_exported_upright_and_whole`, `texts_keep_their_emoji_and_scripts`, `hdr_films_are_not_washed_out`, `photos_move_as_the_preview_shows`, `hundreds_of_clips_make_short_command_lines`, `a_film_made_in_parts_is_whole` |
| `project.rs` | `relative_paths`, `save_load_and_move_the_folder`, `foreign_shares_and_device_paths_are_not_opened`, `old_or_partial_files_open`, `tracks_of_before_and_tracks_by_hand_are_kept`, `saving_touches_no_other_file_and_a_failure_keeps_the_old_project`, `the_other_files_are_found_beside_the_first` |
| `captions.rs` | `captions_are_read_whatever_wrote_them`, `captions_go_to_the_timeline_and_back` |
| `voice.rs` | `a_take_is_a_whole_wav_file` (made-up microphone) |
| `preview.rs` | `colour_adjust`, `a_frame_that_cannot_be_read_is_not_asked_again`, `cache_forgets_the_oldest` |
| `ffmpeg.rs` | `probe_parsing`, `helpers` |
| `export.rs` | `never_overwrites`, `guesses_come_from_what_was_exported` |
| `tools.rs` | `ffmpeg_is_checked_against_its_pin`, `two_installs_at_once_download_once`, `extracts_and_keeps_existing` (local server, temp folders) |
| `settings.rs` | `partial_files_load` |
| `i18n.rs` | `messages_from_elsewhere_are_translated`, `every_text_has_its_french` |
| `ui/mod.rs` | `args`, `every_language_is_offered`, `a_failed_save_keeps_the_changes_and_says_so_once` |
| `ui/props.rs` | `the_playhead_keeps_its_time_when_the_rate_changes`, `values_typed_are_read_as_they_are_shown` |
| `ui/timeline.rs` | `video_clips_with_sound_show_their_sound` |

Tests that run FFmpeg (in `render.rs`, helper `ffmpeg_here`) only run when `PLUME_TOOLS_DIR` names a folder with FFmpeg; otherwise they print that they were skipped. Tests that touch the language take `i18n::LANG`.

## End to end (`apps/cut/tests/e2e.py`)

```
cargo build --profile fast -p plume-cut --features test-hook
python apps/cut/tests/e2e.py <plume-cut.exe> [--shots DIR]
```

Makes its own media with FFmpeg test sources in a temp folder, starts the window with `PLUME_CUT_TEST_PORT` (47613), `PLUME_CUT_NOACTIVATE`, `PLUME_CUT_MUTE`, `PLUME_SUITE_LANG=en`, `PLUME_SUITE_THEME=dark` and temp `PLUME_CUT_DIR` / `PLUME_CUT_PROJECTS` / `PLUME_CUT_OUT` / `LOCALAPPDATA` / `APPDATA`, builds a 3-clip edit with a text, a crossfade and ducked music, exports 9:16 and 16:9 (720p, H.264, processor) and 1:1 (720p, H.265, graphics card) and checks the files with ffprobe (length, size, streams). FFmpeg from `PLUME_TOOLS_DIR`, else the suite's tools folder (read only). Screenshots with PrintWindow to `--shots`. Runs at below-normal priority and closes only its own window.

`apps/cut/tests/e2e_files.py <plume-cut.exe> [--shots DIR]` (same port, same rules): files moved and found again, Save project as, the movement of a photo, Esc during a drag, an import that ends after another project was opened, closing during an export, captions in and out, a voice from the made-up microphone and no microphone at all, light and German.

## Not covered

The real FFmpeg download over the internet, waveOut sound output, the real microphone (its delay too), films and photos of a real phone, the J/K/L shuttle timing, drag and drop from Explorer, hardware encoder fallback on a real failing GPU, the unsaved-project question and the single-instance hand-off.
