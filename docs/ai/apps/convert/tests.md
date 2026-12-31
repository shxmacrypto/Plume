# apps/convert: tests

Read this when you run, add or look for tests of Plume Convert.

## Run

```
cargo test -p plume-convert
PLUME_TOOLS_DIR=<a temp copy of ffmpeg.exe and ffprobe.exe> cargo test -p plume-convert e2e -- --test-threads=1
cargo test -p plume-convert real_pinned_download -- --ignored --nocapture
```

The e2e tests pass silently (printing "e2e skipped") without `PLUME_TOOLS_DIR`. The ignored test downloads the real 120 MB archive into a throwaway temp folder.

## Unit tests

| Subject | File | Tests |
|---|---|---|
| Command lines | `src/ffmpeg.rs` | `phone`, `discord_two_pass`, `smaller_audio_gif`, `photo_gif`, `frames_trim_mute_rotate`, `custom`, `percent_in_folder_names`, `mov_cannot_hold_opus`, `metadata_strip`, `extensions`, `hdr_films_are_not_washed_out`, `a_cover_follows_the_song`, `trim_and_rotate_take_odd_sides`, `only_media_is_read`, `copies_find_a_file_to_go_in`, `wide_pixels`, `one_picture_of_a_film` |
| Probe, sizes, size target | `src/ffmpeg.rs` | `probe_parsing`, `why_a_file_is_not_read`, `sizes`, `size_target_math`, `a_light_film_does_not_get_heavier` |
| Progress | `src/ffmpeg.rs` | `progress_parsing` |
| Job control | `src/queue.rs` | `error_lines`, `passlog_cleanup_only_takes_its_own`, `waits_for_the_job_to_be_over`, `a_file_held_for_a_moment_is_still_removed`, `cancel_before_start` |
| Naming | `src/naming.rs` | `names`, `never_overwrites`, `name_order`, `sizes`, `a_folder_keeps_its_structure` |
| Pictures (WIC) | `src/image.rs` | `white_background`, `square_padding`, `padding_on_black`, `gif_frames_share_one_size`, `icon_container`, `an_icon_is_read_at_its_largest_size`, `a_long_path_is_read_and_written`, `a_turned_photo_comes_out_upright`, `wic_round_trip`, `a_picture_windows_cannot_read` |
| FFmpeg download, ZIP | `src/tools.rs` | `right_hash_is_extracted`, `wrong_hash_is_refused_and_nothing_is_kept`, `sha256_known_vectors_and_pin_shape`, `every_app_pins_the_same_ffmpeg`, `extracts_and_keeps_existing`, `real_pinned_download` (ignored) |
| Options, presets that fit a file | `src/opts.rs` | `keys_round_trip`, `presets_that_fit_a_file`, `times` |
| The files in one line, change in size, next file | `src/ui/mod.rs`, `src/ui/paint.rs` | `the_files_in_one_line`, `what_was_gained`, `what_can_be_made_without_ffmpeg_goes_first`, `the_times_of_a_cut` |
| The film of "Trim" | `src/ui/preview.rs` | `the_handles_of_a_cut`, `the_pictures_of_a_cut`, `the_handle_under_the_mouse` |
| Settings | `src/settings.rs` | `old_or_partial_files_still_load` |
| Explorer verb | `src/shell.rs` | `command` |
| Languages | `src/ui/choices.rs`, `src/i18n.rs` | `every_language_is_offered`, `the_sizes_for_discord`, `holes`, `worker_messages_in_every_language`, `worker_messages_have_their_french`, `every_ui_string_has_its_french` |
| Arguments | `src/ui/mod.rs` | `args` |

Download tests use a one-shot HTTP server on 127.0.0.1 (`serve_once`) and temp folders.

## End-to-end (`src/e2e_tests.rs`, real FFmpeg)

Sample media are generated with FFmpeg's `lavfi` sources. `e2e_video_presets_make_files_that_open` (every video preset; result probed again; source unchanged), `e2e_percent_in_the_name`, `e2e_sound_file`, `e2e_pictures`, `e2e_failures_leave_nothing`, `e2e_cancel_in_the_middle`, `e2e_hdr_films_keep_their_colours`, `e2e_a_photo_in_another_colour_space_keeps_its_colours`, `e2e_a_song_keeps_its_cover`, `e2e_a_film_without_a_length`, `e2e_folders_keep_their_structure`, `e2e_frames_of_a_short_film`, `e2e_odd_sides_are_cut_and_turned`, `e2e_a_playlist_is_not_a_film`, `e2e_the_usual_kinds_are_read` (30 kinds of files), `e2e_every_advanced_choice_works_or_says_why` (every container with every codec, 44.1 and 48 kHz, six channels), `e2e_a_film_is_moved_to_another_container`, `e2e_a_film_with_wide_pixels_keeps_its_shape`, `e2e_a_kind_that_cannot_be_written`, `e2e_the_place_of_an_iphone_film_follows`, `e2e_an_hdr_film_with_odd_sides`, `e2e_a_light_film_does_not_get_heavier`, `e2e_a_photo_windows_cannot_read` (with `PLUME_TEST_PHOTOS`, a folder of real HEIC photos, FFmpeg's reading is compared with Windows'), `e2e_the_dates_of_the_original`, `e2e_the_pictures_of_a_cut` (the pictures shown are those of what is made, exact and fast).

## Driving the window

`cargo build --profile fast -p plume-convert --features test-hook`; start with `PLUME_CONVERT_TEST_PORT`, `PLUME_CONVERT_DIR`, `PLUME_TOOLS_DIR`, `PLUME_CONVERT_REG_ROOT`, `PLUME_CONVERT_NOACTIVATE`. Commands: [interfaces.md](interfaces.md). `python apps/convert/tests/window.py <plume-convert.exe> [--shots DIR]`: a folder with its sub-folders, its results in the same sub-folders, the question when closing during a conversion, a time of "Trim" that is none, the sizes for Discord, an end before the start, the film of "Trim" (`--only preview`: its pictures, the handles dragged, the length of what is made, nothing left running after, without FFmpeg, both themes), pictures made while FFmpeg is fetched from a local server and a photo that waits for it, and a long use (every preset on films, a song and photos, a broken file, a cancel and a retry). `--only afternoon` runs one part.

## Not covered

Hardware encoders (depend on the PC), the real Explorer verb in `Software\Classes`, multi-process start from Explorer, WIC codecs that are not installed by default (HEIC, AVIF), very large inputs.
