# apps/convert: pictures through WIC

Read this when you change picture conversion (Images preset), the photo frames of GIF slideshows, ICO writing, or EXIF orientation.

Code: `src/image.rs`. WIC = Windows Imaging Component (`CoCreateInstance(CLSID_WICImagingFactory)`, worker threads use COM MTA).

## Inputs

`ffmpeg::is_picture` decides by extension: `png jpg jpeg jpe jfif bmp dib tif tiff webp heic heif hif avif ico jxr wdp dds`. Animated GIF is NOT a picture here: it goes to FFmpeg as a video. Reading is whatever WIC decodes ; what it cannot read goes through FFmpeg (`image::read`, `queue::to_png`): a PNG in `%TEMP%`, with the colour profile and upright, the tiles of a phone's HEIC put together (FFmpeg 9), read by WIC in turn. HEIC, HEIF, HIF and AVIF (`ffmpeg::may_need_codec`) while FFmpeg is not there: the job ends with `queue::NEEDS_FFMPEG`, the window fetches FFmpeg and makes the photo then. When neither can: `"Windows cannot read this picture (its codec may be missing)"`.

## Loading (`image::load`)

`CreateDecoderFromFilename` (GENERIC_READ, a long path in its raw form: `long`), one frame (`main_frame`): the first (multi-page TIFF, animated WebP), or for an ICO the largest of its sizes. What is left of the EXIF orientation comes from `plume_ui::colour::turn` (any format; nothing for HEIC and AVIF, which Windows already turned), turned with `CreateBitmapFlipRotator` (`orientation_transform`: 2 flip H, 3 rotate 180, 4 flip V, 5 rotate 90 + flip H, 6 rotate 90, 7 rotate 270 + flip H, 8 rotate 270). Colours of another space (an embedded profile, or EXIF's Adobe RGB) brought to sRGB by `plume_ui::colour::to_srgb` first. Converted to `GUID_WICPixelFormat32bppBGRA` (straight alpha) into `Pixels { w, h, data }`. Zero size → `"empty picture"`. Metadata is not carried over: written pictures have no EXIF/GPS.

## Resizing

`fit_long(w, h, img_max)` (longer side; 0 = as is). `image::resize` uses `CreateBitmapScaler` with `WICBitmapInterpolationModeHighQualityCubic`. Choices offered for "Longest side": Same, 3840, 2560, 1920, 1280, 640.

## Writing (`image::convert`, `image::encode`)

| Format (`Fmt`) | How |
|---|---|
| PNG, TIFF | WIC encoder, 32-bit BGRA (alpha kept) |
| JPEG | flattened on white (`flatten_white`: 24-bit BGR, rows padded to 4 bytes), encoder option `ImageQuality` = quality / 100 (choices 60, 75, 85, 95, 100; default 85) |
| BMP | flattened on white, 24-bit |
| WebP | a temporary PNG `%TEMP%\plume-convert-<pid>-webp-<n>.png`, then FFmpeg `libwebp` (`webp_args`; quality 100 = lossless); temp removed |
| ICO | longer side capped at 256 (or `img_max` if smaller); sizes `ico_sizes`: 16, 24, 32, 48, 64, 128, 256 up to the picture's longer side (at least 16); each resized, centred in a transparent square (`pad_square`), encoded to PNG through a temp file, then packed by `ico_bytes` (ICONDIR + 16-byte entries, 256 written as 0, 32 bpp, PNG payloads; readable since Windows Vista) |

The output file is the one reserved by `naming::reserve_file` (WIC opens it with GENERIC_WRITE through `InitializeFromFilename`). Quality chips show only for JPEG and WebP. Default format `webp`.

## GIF frames from photos (`image::gif_frames`)

Each photo loaded upright, fit inside `gif_width` (≥ 16) on its longer side, resized; `step(i)` after each (false = cancel). Canvas = the largest width × largest height; each frame centred with `pad_to`: several photos are laid on opaque black (premultiplied onto black, nothing of a photo shows behind the next); a single photo keeps its transparency. Written as `frame_0001.png`… then FFmpeg makes the GIF (see [internals-ffmpeg.md](internals-ffmpeg.md)).

## Logo

`image::decode_bytes` decodes the embedded PNG logo (premultiplied BGRA, longer side ≤ px) for the window's top bar.
