# create: data
Read this when you touch a file Plume Create writes or reads: settings, the `.plumecreate` project, exports, the clipboard formats.

Paths start at `apps/create/src/`.

## Data folder

`settings::data_dir()`: `PLUME_CREATE_DIR` if set, else `%LOCALAPPDATA%\Plume\Create` (temp dir when `LOCALAPPDATA` is missing). It holds `settings.json` and `Recovery`. No cache, no log file, no registry value of its own (file associations are written by `plume_defaults`, see [interfaces.md](interfaces.md)).

## Recovery copies (`recovery.rs`)

`Recovery\<time>-<pid>.plumecreate` (an ordinary project) and the same name in `.json` (`Note`: the document's name, the project it belongs to, when). Written every minute on a thread while the document has changes that are not saved (`Keeper::keep`), also when Windows ends the session; deleted once it is saved or left on purpose (`Keeper::forget`). Flushed like a project (`project::write_through`), before the lock that `forget` waits for is taken. A copy found at the start is offered ("Get your design back?": Open the copy, Later, Delete the copy); those left for later stay as cards on the start page. An opened copy goes back to its project on Save, unless that project was changed after the copy (`Copy::home`): it then asks where to save.

## settings.json (`settings::Settings`, `#[serde(default)]`)

Written pretty-printed through `settings.json.tmp` then renamed (`Settings::save`). A file that does not parse gives all defaults. Unknown keys are ignored; missing keys take the default.

| Key | Type | Default | Effect / writer |
|---|---|---|---|
| `theme` | string | `"system"` | `"system"`, `"dark"`, `"light"`; Settings dialog (`Act::Theme`) |
| `lang` | string | `"system"` | `"system"` or a code of `plume_ui::lang::ALL`; unknown code shows as System (`lang_index`) |
| `recent` | array of paths | `[]` | newest first, 8 max (`add_recent`); written on open and save |
| `export_format` | `"Png"` / `"Jpeg"` / `"Webp"` | `"Png"` | last export format (`wic::Format`) |
| `export_quality` | u32 | 90 | last JPEG/WebP quality |
| `grid` | bool | false | grid shown; saved at once |
| `rulers` | bool | true | rulers shown; saved at once |
| `snap` | bool | true | snapping; saved at once |
| `grid_size` | u32 | 50 | grid step, doc px; no UI changes it |
| `colours` | array of `#RRGGBB` | `[]` | colours picked lately, newest first, 12 max (`add_colour`) |
| `brush_size` | f32 | 40 | 1..500 |
| `brush_hardness` | f32 | 0.7 | 0..1 |
| `brush_opacity` | f32 | 1.0 | 0.01..1 |
| `custom_w`, `custom_h` | u32 | 1600, 1200 | last custom size |

Brush values and the slider-driven fields are only written when something else saves settings or at `Event::Close`.

## Project file `.plumecreate` (`engine/project.rs`)

One JSON object (compact, `serde_json::to_string`), extension `project::EXT` = `"plumecreate"`:

```json
{"app":"plume-create","version":1,"doc":{...Doc...},"images":["<base64 PNG>",...],"masks":["<base64 PNG>",...]}
```

- `doc` = `Doc` serialised by serde: `w`, `h`, `layers` (bottom first), `next_id`. Each `Layer`: `id`, `name`, `visible` (default true), `locked`, `opacity` (default 1), `blend` (variant name), `xf` {`cx`,`cy`,`w`,`h`,`rot`,`flip_x`,`flip_y`}, `adj` (all `Adjust` fields, defaults per field), `mask` {`key`,`on`} or null, `kind` (externally tagged: `{"Image":{"key":n}}`, `{"Text":{...TextL}}`, `{"Shape":{...ShapeL}}`, `{"Group":[layers]}`), `open`.
- `TextL` fields: `text`, `font` ("Segoe UI"), `size` (64), `weight` (700), `italic`, `color` ([r,g,b,a]), `align` (`Left`/`Center`/`Right`), `spacing` (0), `line` (1.2), `outline` ([colour, width] or null), `shadow` ([colour, dx, dy, blur] or null).
- `ShapeL`: `kind` (`Rect`/`Ellipse`/`Line`/`Arrow`), `fill` (`{"Solid":c}` / `{"Linear":[a,b,angle]}` / null), `stroke`, `stroke_w` (8), `radius` (0). Defaults apply to missing fields.
- Pixels: `ImageL.px` and `Mask.px` are `#[serde(skip)]`; `key` indexes `images` / `masks`. `project::to_string` stores each `Arc` once (by pointer), so a picture shared by layers is stored once.
- PNG inside: written by `png::encode_rgba` / `encode_gray` (8-bit RGBA colour type 6 or grey type 0, every row filter "up", zlib level 6, in strips of about 1 MiB shrunk by several threads: one IDAT chunk each, together one zlib stream; older versions read them), then `png::base64` (standard alphabet, `=` padding).

Reading (`project::read`):
1. Parse as `File`. On failure, parse as a JSON value and run `mend` on `doc`: every `null` where the default is a number takes the default (`Adjust`, `TextL`, `ShapeL` defaults; `xf` takes the canvas centre and canvas size; `opacity` 1; outline width `round(max(size/16,1))`; shadow offset x 0, y `max(round(size/14),2)`, blur `max(round(size/8),2)`; gradient angle 90). If nothing was mended the original error is returned. Reason (comment): projects saved before 1.9.0 could hold `null` from "nan" typed in a field.
2. `app` must be `"plume-create"` (`version` is not checked).
3. Every image and mask decoded (`png::decode_rgba` / `decode_gray`); one failure refuses the file ("damaged picture" / "damaged mask"); a missing key refuses ("missing picture" / "missing mask").
4. Refused: `w` or `h` 0 ("empty canvas"). Above `MAX_CANVAS` = 16000: brought down to it with `ops::resize_canvas` (layers centred and whole; `Mended::smaller`), the document opens dirty and the new size is said.
5. `next_id` raised above the largest id found.
6. Mended count (`Mended::numbers`) > 0: the document opens dirty with a toast giving the count.

PNG decoder limits (`png::decode`): 8-bit only, no interlace, colour types 0/2/4/6, side ≤ `png::MAX_SIDE` 16384, pixels ≤ 2²⁸, inflate capped at the declared size (`decompress_to_vec_zlib_with_limit`).

Writing (`project::save`, on a thread from `App::save`): to a new temporary file beside it, "~<file name>.<pid>-<n>.plume-tmp", made with `create_new` (a file already there is never written over) (`project::temp_beside`), flushed to the disk (`project::write_through`), then renamed over the target; on any failure the temp file is removed and the old project stays as it was.

## Exports (`wic.rs`)

| Format | Encoder | Pixels | Notes |
|---|---|---|---|
| PNG | WIC `GUID_ContainerFormatPng` | 32bppBGRA straight | band by band |
| JPEG | WIC `GUID_ContainerFormatJpeg`, property `ImageQuality` = quality/100 | 24bppBGR, alpha composited on white | band by band |
| WebP | `image_webp::WebPEncoder` (lossless) | RGB8 if all opaque, else RGBA8 | whole picture assembled (`whole`); quality ≥95: no rounding, 80..94: 1 low bit, 60..79: 2, below: 3 bits rounded per colour channel |

`wic::export_bands`: name made unique (`wic::unique`: "name (2).ext"…), written to a new temporary file beside it, "~<file name>.<pid>-<n>.plume-tmp", made with `create_new` (a file already there is never written over), unique name taken again, then renamed; the temp file is removed on failure. Size: `project::export_size` keeps proportions and caps both sides at 16000. Extension forced to the format's (`.jpeg` accepted for JPEG).

## Clipboard (`clip.rs`)

Copy puts two formats: registered `"PNG"` (our PNG encoder) and `CF_DIB` (BITMAPINFOHEADER 40 bytes, 32 bpp BGRA, bottom-up). Test builds also put `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory` = 0, `CanUploadToCloudClipboard` = 0. Paste order: `"PNG"` (via WIC) → `CF_DIBV5` or `CF_DIB` (rewrapped as a BMP file for WIC by `dib_to_bmp`; all-zero alpha made opaque) → `CF_HDROP` files. Pictures are capped at 8192 on the long side. The clipboard is opened with 10 tries 20 ms apart.

## In memory only

Undo history (`History`), `OwnClip`, tool state, colours (`colour`, `colour2`), fill and cut-out tolerance are lost on exit.
