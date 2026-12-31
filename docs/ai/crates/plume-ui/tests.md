# plume-ui: tests

Read this when you change the kit and need to know what is tested, how to run it, and what is not covered.

Run: `cargo test -p plume-ui` (after putting the binutils and cargo folders on `PATH`, see `docs/ai/global/build.md`). Tests that change `LOCALAPPDATA` or the `PLUME_SUITE_*` variables take the crate-wide lock `ENV_LOCK` (`src/lib.rs`) so they run one at a time.

| File | Tests | What they prove |
|---|---|---|
| `src/geom.rs` | `rect_cuts_and_hits`, `colors` | `cut_*`, `contains` (right/bottom excluded), `centered`, `intersect`; `Color::parse`, `colorref`, `over` |
| `src/icons.rs` | `numbers_stuck_together` | SVG number and flag parsing |
| `src/gfx.rs` | `the_interface_font_is_the_bundled_inter_with_its_weights` | Inter is loaded (needs `assets/fonts/InterVariable.ttf` in the repository), GDI finds `edit_font`, real faces for 400, 500, 600, 700, bold wider than regular |
| `src/theme.rs` | `the_marks_of_the_glass_theme` | every glass mark has its class; text, accent, fills and plain themes have none; a mix of two backgrounds is a background |
| `src/parts.rs` | `the_same_button_twice_never_makes_a_loop`, `a_name_cut_short_is_read_once`, `ids_keep_their_number`, `tab_goes_round_and_stays_in_the_dialog`, `words_can_be_read_on_every_colour`, `a_movement_arrives_and_stops` | what screen readers are told, the order of Tab, ids, contrast of words on a colour, movements |
| `src/look.rs` | `modes_and_accents`, `a_settings_file`, `plume_web`, `order_of_precedence`, `env_override`, `swatches_are_readable` | parsing, defaults on bad values, precedence app > Suite > Web > Windows, variables over the file and the cache, accent contrast rules |
| `src/lang.rs` | `codes_and_names`, `windows_languages`, `a_settings_file`, `suite_then_web_then_windows`, `numbers_as_each_language_writes_them` | codes, Windows language ids (simplified Chinese only for China and Singapore), a 12-row table of Suite file x Web file combinations, thousands and decimal separators in all 11 languages |
| `src/dates.rs` | `english_and_french_read_as_before`, `each_language_writes_its_own_dates`, `how_long_ago`, `no_language_is_left_in_english` | exact strings per language, Polish plurals |
| `src/edit.rs` | `a_selection_covers_the_same_text_once_line_ends_are_windows_ones`, `a_selection_never_cuts_an_emoji_in_two`, `ctrl_backspace_stays_on_its_line`, `in_a_real_field`, `an_open_field_follows_the_scale` | offsets with `\r\n`, word erase; the last two create a real hidden EDIT on a `STATIC` popup |
| `src/window.rs` | `a_busy_application_does_not_make_the_thread_spin`, `a_waiting_task_is_freed_with_its_window`, `a_text_handed_over_to_a_busy_application_waits_for_it`, `a_key_whose_dialog_outlives_the_window_writes_nothing_after`, `a_resize_whose_dialog_outlives_the_window_paints_nothing_after`, `only_a_plume_window_is_found`, `a_program_of_this_folder`, `altgr_types_and_is_no_shortcut`, `what_altgr_writes`, `a_long_text_can_be_typed_in`, `a_refused_surface_is_tried_again`, `a_window_put_away_gives_its_surface_back`, `a_minimized_window_is_not_drawn`, `the_end_of_the_session_and_a_new_taskbar_are_told`, `a_field_has_the_keyboard_again_when_its_window_returns`, `a_drag_whose_release_never_comes_is_told`, `a_drag_lost_during_a_dialog_is_told_after_it`, `a_window_keeps_its_size_on_every_screen`, `a_maximized_window_leaves_an_edge_to_a_hidden_taskbar`, `a_minimized_window_knows_it_was_maximized`, `a_window_about_to_close_takes_nothing`, `a_text_is_taken_only_if_the_window_has_it`, `a_field_that_is_back_during_a_dialog_is_told_after_it` | real never-shown windows driven by `SendMessageW` and a local `pump`; under `cfg(test)` destroyed states are kept in `FREED` instead of freed, to check nothing writes to them |
| `src/window.rs`, ignored by default | `seen_the_keyboard_of_a_field`, `seen_the_place_of_a_window` | the same with windows that are shown, minimised and restored by Windows itself (below) |
| `src/launch.rs` | `starts_at_the_same_moment_make_one_window`, `a_start_waits_for_the_copy_that_is_closing`, `a_window_that_refuses_is_asked_again`, `a_start_alone_opens_at_once`, `a_name_that_is_not_unicode_can_be_read` | real processes: this test program starts itself again, asked for `one_start` alone, with `PLUME_TEST_START` |
| `src/today.rs` | `write_and_read_back`, `atomic_replace` and others in its `tests` module | round trip, nothing written when unchanged, file removed for no lines, no temp file left, readers never see half a file |
| `src/glass.rs` | `flat_inside_bent_toward_the_outside_at_the_rim`, `grows_toward_the_rim`, `mirrored_sides_are_opposite`, `no_seam_in_the_corners`, `only_the_band_is_worked_out_but_every_pixel_is_right`, `a_pill_is_fine`, `the_lens_swells_and_stays_neutral_outside`, `vivid_matrix_keeps_colors_at_one`, `three_channels_make_the_picture_again`, `the_default_look_is_quiet` | the pure map functions |
| `src/awake.rs` | `the_pc_stays_awake_until_the_last_holder_leaves_on_any_thread` | Windows accepts the request, two holders of which one leaves on another thread |
| `src/colour.rs` | `a_picture_in_display_p3_is_brought_to_srgb_and_one_without_a_profile_is_left_alone` | a picture made with `testdata/p3.icc` |
| `src/colour.rs` | `a_heif_picture_is_already_turned_and_a_tiff_is_not` | `testdata/turned.tif`, `turned.avif` (the AVIF part is skipped without its codec); Create, Cut and Convert open the same two files in their tests |
| `src/startup.rs` | `windows_own_switches_are_beside_its_run_key`, `windows_own_switch_counts` | in a registry key of its own, removed at the end |
| `src/program.rs` | `a_program_of_windows_has_a_name` | reads notepad.exe |
| `src/crash.rs` | its `tests` module | what is written of a fault, and what is left out |
| `src/folder.rs` | `only_when_fex_opens_folders` | parsing of the registry command |

The two ignored window tests show windows and take the keyboard. Never run them on the person’s screen. Start the test program with `--ignored --test-threads=1` on a desktop of its own (`CreateDesktopW`), as the scripts of `docs/ai/global/testing.md` do.

`a_window_keeps_its_size_on_every_screen` proves what it says about scales only on a PC whose screens have different ones.

Environment: Windows with a desktop session (windows and an EDIT are created, never shown, except by the two ignored window tests), Direct2D and DirectWrite. Tests write only in `std::env::temp_dir()`.

## A minimised window, app by app

`python crates/plume-ui/tests/minimised.py <key>=<exe> ...` (built with `--features test-hook`, on a desktop nobody sees): each app starts with an empty profile, goes through its pages, and on each one is minimised, asked for images, and put back. `PLUME_PAINT_LOG` counts the images: none while minimised, at least one when it is back, and the program is still there. Only windows with a minimise button are looked at. The app's own test variables keep it away from the registry, the clipboard, the sound and the network.

## Not covered by unit tests

- Painting output (no pixel comparison), Direct2D 1.1 effects of glass on a real GPU, a real loss of the graphics device (a refused surface is tested).
- The frameless frame (`WM_NCHITTEST`, snap layouts), a DPI change while the window is shown, `rezoom`. A taskbar that really hides by itself: the calculation is tested, not Windows' answer.
- `launch::start` between a program run as administrator and an ordinary one.
- Real file dialogs (replaced by variables in test builds).
- `folder::show` launching processes.

These are exercised through each app's end-to-end scripts (`apps/<app>/tests`, driven through the app's test socket in a `test-hook` build), and by hand.
