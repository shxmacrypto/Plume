# create: tests
Read this when you run, add or fix Plume Create's tests.

## Unit tests (`cargo test -p plume-create`)

| Subject | File: tests |
|---|---|
| Document, transforms, colours | `engine/doc.rs`: `transforms_round_trip`, `stack_edits`, `colours`, `turned_layers_stretch_along_the_document` |
| Undo limits | `engine/history.rs`: `undo_redo_and_limits` |
| Pixels, blur, resize | `engine/img.rs`: `premultiplied_round_trip`, `sampling_and_halving`, `blur_keeps_the_total`, `crop_to_what_shows`, `rects` |
| Compositor | `engine/render.rs`: `layer_stack_order_and_opacity`, `blend_mode_and_group`, `images_turned_and_masked`, `parts_match_the_whole_when_sharpened`, `blur_inside_a_group_is_not_cut`, `an_export_in_bands_is_the_whole_picture`, `adjustments_apply_to_their_layer_only`, `an_enlarged_photo_has_no_see_through_border`, `a_layer_can_be_blurred_and_sharpened`, `a_picture_one_pixel_wide_is_drawn_at_any_size` |
| What the compositor keeps | `engine/render.rs`: `the_texts_kept_have_a_weight_limit`, `the_texts_of_one_picture_stay_together`, `a_stroke_keeps_one_set_of_smaller_copies_up_to_date` |
| Blend modes | `engine/blend.rs`: `normal_and_opacity`, `modes` |
| Adjustments | `engine/adjust.rs`: `identity_does_nothing`, `tone_moves_the_right_way`, `colour_moves_the_right_way` |
| Shapes | `engine/shape.rs`: `rectangles_ellipses_lines`, `gradient_ends` |
| Text effects | `engine/textfx.rs`: `distances`, `outline_and_shadow` |
| Crop, order, align, snap | `engine/ops.rs`: `crop_moves_and_turns_layers`, `order_groups_duplicates`, `align_distribute_snap`, `a_cropped_photo_keeps_its_exact_pixels`, `a_crop_stays_within_the_largest_canvas`, `locked_layers_count_but_do_not_move`, `pasted_layers_come_onto_the_canvas`, `a_photo_moves_by_whole_pixels`, `a_group_touches_the_edge_it_is_lined_up_on`, `a_quarter_turn_takes_the_canvas_with_it`; `ui/canvas.rs`: `a_crop_frame_stops_at_the_largest_canvas`, `a_crop_frame_follows_its_handles`, `a_crop_frame_keeps_its_ratio_and_grows_back` |
| Painting | `engine/paint.rs`: `brush_never_goes_past_its_opacity`, `eraser_clone_heal_and_masks`, `selections_limit_painting_and_filling`, `flood_fill_stops_at_other_colours` |
| Selections | `engine/select.rs`: `shapes_cover_their_inside` |
| Background remover | `engine/cutout.rs`: `subject_on_a_plain_background` |
| Project PNG | `engine/png.rs`: `round_trips`, `a_large_picture_is_shrunk_in_strips`, `bad_pictures_are_refused` (short IHDR, huge sizes, zip bomb) |
| Project file | `engine/project.rs`: `export_sizes_stay_within_the_largest_canvas`, `save_and_load_keep_everything`, `empty_numbers_of_old_projects_take_their_default`, `giant_canvas_is_brought_down`, `saving_touches_no_other_file_and_a_failure_keeps_the_old_project`, `a_project_is_flushed_before_it_replaces_the_old_one` (reads the source) |
| Recovery copies | `recovery.rs`: `a_copy_is_kept_while_the_changes_are_not_saved_and_goes_once_they_are` |
| Templates | `engine/templates.rs`: `every_template_builds`, `a_long_title_is_written_smaller` |
| DirectWrite | `text.rs`: `letters_measure_and_draw`, `text_wider_than_the_largest_bitmap_is_drawn_whole` (need Windows fonts) |
| Pictures in and out | `wic.rs`: `a_photo_in_another_colour_space_opens_in_its_colours`, `export_formats_and_never_overwrite`, `a_picture_written_in_bands_is_the_whole_picture`, `faint_pixels_keep_their_colour`, `an_export_never_touches_other_files` (write to the temp folder) |
| Clipboard DIB | `clip.rs`: `dib_round_trip`, `foreign_dibs` (no real clipboard use) |
| UI helpers | `ui/events.rs`: `typed_numbers_are_real_numbers`; `ui/mod.rs`: `every_language_is_offered`, `a_layer_from_a_selection_keeps_the_mask`; `i18n.rs`: `french_and_holes` |

Tests that change the global language take `i18n::TEST_LOCK`.

## UI end-to-end (Python, `apps/create/tests/ui/`)

Build: `cargo build --profile fast -p plume-create --features test-hook`. Needs Python with Pillow.

- `ctl.py`: class `App(exe, port=47811, data=None, env=None)` starts the exe with `PLUME_CREATE_TEST_PORT`, `PLUME_CREATE_NOACTIVATE=1`, `PLUME_CREATE_DIR` (default `%TEMP%\plume-create-test-data`), connects, sends commands; waits 0.15 s after UI commands; `shot(name)` captures with `printwindow.ps1` (PrintWindow, no focus) into `target/shots-create/`; `hit(prefix)` filters `hits`.
- `test_create.py <exe>`: generates a 1600 × 1200 photo, crops, adjusts, looks, adds text, exports and checks pixels; builds a 1080 × 1920 story from a template, exports and checks. Works in a temp folder.
- `test_tools.py <exe>`: brush, eraser, clone, fill, eyedropper, selection, groups, masks, blend modes, fonts, colour picker, rotation handle, keyboard, Esc during a move and a stroke (nothing changes), a refused group (nothing changes), on an 800 × 600 grey photo with a black square; place and size typed, the colour picker's pipette.

- `test_recovery.py <exe>` (port 48211): changes a design, ends the program without closing it, checks the offer at the next start, its three answers, that the copy goes once saved, and that a project changed since is not written over.
- `test_gestures.py <exe>` (port 48212): shortcuts on the start page, "Don't save" then nothing opened, the wheel or the right button pressed during a stroke, a move or a crop, cut and paste (clipboard in memory), closing with a name or a number still in its box, locked layers, a canvas past the largest one, blur with sharpening.
- `test_everyday.py <exe>` (port 48213): a photo keeps its exact pixels wherever it is put, a group lined up on an edge, the crop frame (ratios, straightening, undo), several files picked at once, the background of a new design recoloured, an arrow held down, a field left unchanged, a mask replaced, the whole picture turned (pixels, undo, project, crop frame), a large project saved while one goes on (changed meanwhile, start page, closing).
- `test_mask.py <exe> [folder for pictures] [language]` (port 48214): the brush and the eraser on a mask: hide, show, half opacity, soft edge, undo, invert, the red veil on the screen and not in the picture, a mask switched off, a project, back to the layer, a text.

## Not covered

Real clipboard paste from other apps, drag and drop from Explorer (`WM_DROPFILES` path), the single-instance hand-off, HEIC/AVIF opening (codec dependent), high-DPI layout, file associations (`--register-defaults`).
