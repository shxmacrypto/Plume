# apps/convert: traps and invariants

Read this when something looks odd in Plume Convert, or before changing naming, cancelling, FFmpeg download or the command lines.

1. **Nothing is ever overwritten.** The output name is taken by creating the empty file (`create_new`) or folder first; FFmpeg's `-y` then only writes into the file this job reserved. Do not compute a name and let FFmpeg create it. (Module comment of `src/naming.rs`, test `never_overwrites`.)
2. **A failed or cancelled job removes only what it reserved** (`remove_made`), retrying for 2 s because an antivirus or the indexer may hold the file (doc comment, test `a_file_held_for_a_moment_is_still_removed`).
3. **Closing the window waits up to 10 s for the running job to clean up**, else a half-written file would look like a result (comment in `Event::Close`).
4. **The FFmpeg archive is checked in memory before anything is written**; a refused download leaves nothing (comment in `install_steps`, test `wrong_hash_is_refused_and_nothing_is_kept`). Programs already in the tools folder are reused and never replaced, even unpinned ones from older versions.
5. **Four apps pin the same FFmpeg** (Convert, Cut, Music, Web share the tools folder): change all four constants together (test `every_app_pins_the_same_ffmpeg`).
6. **Size targets never use the graphics card**: hardware encoders do not hit an exact bitrate (`plan` Discord branch uses `None` for `hw`; test `discord_two_pass`).
7. **Hardware failure is not an error**: the job reruns in software once (`queue::encode`). A test that forces hardware must expect two runs.
8. **`%` in a folder name must be doubled** in numbered image patterns, or FFmpeg treats it as a placeholder (`numbered`, test `percent_in_folder_names`). Plain names are not patterns, except for a single picture written without `-f`: FFmpeg then reads a `%20d` in it as a number, so `webp_args` says `-f webp` (e2e `e2e_pictures`).
9. **A cover picture in a song is not a video** (`attached_pic` skipped in `parse_probe`); rotation metadata swaps width and height, so sizes are "as shown". The cover is carried along only by the audio preset (`Info.cover`).
10. **Animated GIF input is a video**, not a picture (`is_picture` has no `gif`).
11. **Pictures go through WIC, not FFmpeg**, except WebP output (FFmpeg from a temp PNG) and photos Windows has no codec for (`image::read`: FFmpeg makes the PNG). Images to PNG/JPEG/BMP/TIFF/ICO work without FFmpeg installed.
12. **Specs are fixed when "Convert" is clicked**: changing the preset afterwards does not affect Waiting items; Retry reuses the old spec.
13. **Explorer starts one process per file**: the `PlumeConvertStarting` mutex and the 30 × 100 ms window search gather them; `PLUME_CONVERT_TEST_PORT` skips this.
14. **Test builds never write the real Explorer key**: without `PLUME_CONVERT_REG_ROOT` the verb install fails with "no test key set" (`shell::root`).
15. **Discord MB are decimal** (`target_bytes`: 1 MB = 1 000 000 bytes), with 5 % kept for the container.
16. **The x264 pass log lives in `%TEMP%`** with a per-process counter; `clean_passlog` deletes only files starting with that exact name followed by `-`.
17. **Every road that encodes a picture needs the tone mapping of `Hdr::filter`**: a new preset that forgets it gives grey films from an iPhone.
18. **H.264 wants even sides**: every road that encodes goes through `fit_short` and `scale_filter`, even when the size is to be kept (test `trim_and_rotate_take_odd_sides`).
19. **FFmpeg can end well with nothing made**: an empty WebP and a frames folder without a picture are failures (`queue::run_picture`, `run_in`).
20. **A person's file is read as media only** (`ffmpeg::MEDIA`, before every `-i` and for ffprobe): a playlist is refused with "Not a video or audio file". A kind missing from the list is added to `FORMATS`.
21. **WIC refuses a path over 260 characters** unless it is in its raw form (`image::long`); FFmpeg and Rust's `std` take it as it is.
22. **A file's place in its folder is fixed when it is added** (`Item.sub`): it only matters when a results folder is chosen.
23. **A GIF is never made in one pass**: `split`, `palettegen` and `paletteuse` in one graph hold every picture of the film in memory (1.1 GB for 2 minutes at 480 px, measured; 0.14 GB in two passes, the same GIF byte for byte).
24. **What FFmpeg reads it cannot always write**: before a copy keeps the kind of the source, `copy_ext` checks it; a new container or codec offered in "Advanced" must pass `e2e_every_advanced_choice_works_or_says_why`.
25. **`Info.width` is the width shown, not the one held**: for a film with wide pixels the filters must scale (`scale_filter`), or the picture comes out squashed where nothing says how wide a pixel is (GIF, PNG).
26. **The pictures of "Trim" are read one at a time**: a thread per move of the mouse would start hundreds of FFmpeg; `read_sides` looks at what to show only when the last picture is there. A new place that shows a film goes through it.
