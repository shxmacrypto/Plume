# apps/convert: recipes

Read this when you are about to make a usual change to Plume Convert and want every place to touch.

After any change: `python tools/versions.py bump convert patch`, `cargo test -p plume-convert`, clippy, then fix these documents (`python tools/ai_docs.py maps` and `check`).

## Add a preset

1. Variant in `Preset` (`src/opts.rs`), in `Preset::ALL`, `key`, `name`, `sub` (and `is_image` if WIC makes it), and the kinds of files it takes in `fits`.
2. Its options in `Opts` (with defaults in `impl Default`; serde default keeps old files loading).
3. `ffmpeg::out_ext` (extension or `None` for a folder) and a branch in `ffmpeg::plan` building `Pass`es; `ffmpeg::uses_hw` if it may use the graphics card.
4. Icon in `preset_icon` (`src/ui/paint.rs`, icons in `src/ui/draw.rs`), options in `paint_options`, chips in `chips_of` / `chip` (`src/ui/choices.rs`).
5. Texts through `tr` with their French (`src/i18n.rs`) and the other languages via the translation tools.
6. A unit test in `src/ffmpeg.rs` asserting the joined arguments, and a case in `src/e2e_tests.rs`.
Mistake: forgetting `need_video` (an audio file then reaches FFmpeg with a `-map 0:v:0` that fails with an obscure message).

## Add a chip option

Const array in `src/ui/choices.rs`; arms in `chips_of` (labels + chosen index) and `chip` (clamp the index to the array); an `option(c, (x, y, w), label, "key")` call in `paint_options`; the field in `Opts`. Keep the index clamp in `chip` equal to `len - 1`.

## Change an FFmpeg argument

Only in `src/ffmpeg.rs` (`plan`, `venc`, `aenc`, helpers). Update the tests that assert the joined command (`phone`, `discord_two_pass`, `custom`…). For a path inside a numbered pattern use `numbered` (doubles `%`).

## Add a setting

Field in `Settings` (+ default), a row in `paint_settings` (`c.setting` + `switch`/`chips`/`drop_down`), handling in `App::act` (`Hit::Toggle` / `Hit::Chip`), save with `self.set.save()`.

## Move FFmpeg to a new version

Follow the comment above `FFMPEG_URL` in `src/tools.rs`; change `FFMPEG_URL` and `FFMPEG_SHA256` in the same way in `apps/cut/src/tools.rs`, `apps/music/src/yt.rs`, `apps/web/src/media.rs` (test `every_app_pins_the_same_ffmpeg`), and the README's "What goes online".

## Add a picture format

`image::Fmt` (+ `from_name`, `container` GUID), `ffmpeg::out_ext` Images arm, `IMG_FMT` chip list, `ffmpeg::is_picture` for a new input extension.

## Add a test-socket command

Arm in `run` (`src/test_hook.rs`) and a line in its header comment and in [interfaces.md](interfaces.md).
