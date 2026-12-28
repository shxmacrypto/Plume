# media: tests
Read this when you run, add or fix Plume Media's tests.

## Unit tests (`cargo test -p plume-media`)

| File | Tests |
|---|---|
| `image.rs` | `orientation_round_trip`, `exif_inserted_then_patched`, `exif_without_orientation_gets_the_tag`, `lying_jpeg_lengths_are_refused`, `rotating_a_jpeg_keeps_a_good_file`, `m1_png16_keeps_depth_profile_resolution_and_text`, `m1_tiff16_keeps_depth_profile_resolution_and_exif`, `m1_a_loss_is_asked_never_silent`, `gif_with_a_lying_size`, `kinds`, `rotating_never_touches_other_files`, `colours_of_another_space_are_converted`, `a_long_path_is_a_path`, `a_heif_picture_is_turned_once` (skipped without Windows' AVIF codec) |
| `library.rs` | `calendar`, `natural_order`, `resume_rules`, `a_damaged_store_is_kept_aside`, `a_store_held_for_a_moment_is_read`, `a_store_that_cannot_be_read_is_never_written_over`, `resume_points_are_bounded`, `resume_points_of_gone_videos_are_forgotten`, `formats`, `scans_a_folder`, `a_folder_out_of_reach_keeps_its_photos`, `a_scan_does_not_undo_what_was_done_meanwhile`, `the_photos_beside_a_file_in_their_order`, `the_list_is_kept_with_what_the_search_needs` |
| `video.rs` | `languages`, `frames_and_tracks` (runs only when `PLUME_MEDIA_TEST_VIDEO` names a short video), `rows_stay_inside_the_buffer`, `shown_part_of_a_frame`, `frames_follow_a_size_change` |
| `srt.rs` | `parses_srt`, `parses_untidy_srt`, `parses_vtt`, `reads_older_encodings`, `finds_only_its_own_subtitles`, `labels` |
| `exif_info.rs` | `numbers`, `missing_file`, `the_place_is_read_as_programs_write_it` |
| `openwith.rs` | `register_in_a_test_key` (writes under `PLUME_MEDIA_REG_ROOT`) |
| `settings.rs` | `pins_saved_reordered_restored`, `settings_that_cannot_be_read_are_not_lost`, `unknown_fields_and_defaults` |
| `i18n.rs` | `holes_and_months` |
| `ui/mod.rs` | `args`, `a_film_of_any_length_is_moved`, `what_takes_long_comes_later`, `a_file_has_its_place_in_its_folder`, `a_turn_written_is_counted_once`, `pan_stays_inside` |
| `files.rs` | `the_list_of_files_for_the_clipboard`, `long_paths_in_their_raw_form` |
| `ui/library_view.rs` | `grouping` |
| `ui/justify.rs` | `rows_fill_the_width_and_keep_every_picture`, `a_few_pictures_are_not_stretched` |
| `ui/select.rs` | `up_and_down_go_to_the_nearest_picture` |
| `ui/pool.rs` | `fifty_steps_never_decode_more_than_a_few_at_once`, `no_job_is_ever_left_waiting` |
| `ui/search.rs` | `accents_and_case_do_not_count`, `a_photo_is_found_by_name_folder_date_camera_and_place` |
| `ui/pins.rs` | `pinned_folder_order` |
| `ui/scrub.rs` | `rail_math`, `months_and_years` |
| `ui/settings_view.rs` | `every_language_is_offered` |

Pictures are generated in temp folders with WIC; data folder and registry root are moved.

## UI tests

`python apps/media/tests/e2e.py <plume-media.exe> [--port N] [--shots <folder>] [--lang en] [--theme dark]` (a `--features test-hook` build): proportions, selection with Ctrl / Shift / keyboard, copy, favorites together, Recycle Bin from the grid and the viewer, film strip, a `library.tsv` of an older version, the search, a folder nobody may read (its rights are given back), fifty quick steps, a turned picture before and after a restart, a film that keeps the screen on without anybody touching the mouse, its `.vtt` subtitles moved with G and H (made with the first `ffmpeg` of the PATH that has `lavfi`, skipped without it). Everything in a temporary folder. In a test build `files::recycle` moves files to `test-bin` and `files::copy` writes `test-clipboard.txt`, both in the data folder: never the real Recycle Bin nor clipboard. The socket: [interfaces.md](interfaces.md).

`python apps/media/tests/viewer.py <plume-media.exe> [--port N] [--only size,changed,scan,turn,slides,still,long,film]` (same build; Pillow; `ffmpeg` for the films): the photo follows the window (full screen from an ordinary and from a maximized window, maximized, smaller), a file changed by another program, what is deleted, turned or learnt during a scan and a menu open when it ends, a photo left and seen again while its file is turned, the slideshow, a photo at rest that is not drawn again, paths of more than 260 characters, a film let go once closed, a film of two frames. It changes the size of its window often: start it on another desktop (`docs/ai/global/testing.md`).

## Not covered by the unit tests

The sound of the Media Engine, the early decode at start, drag and drop, single-instance hand-off, a folder really slow to list (network). Playback, full screen, the slideshow and the context menus are covered by the UI tests only.
