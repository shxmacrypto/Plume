# media: picture decoding, animated GIF, rotation, EXIF
Read this when you change how Plume Media opens a picture, zooms past the screen size, plays a GIF, reads EXIF, or turns a file.

Files: `apps/media/src/image.rs`, `apps/media/src/exif_info.rs`; UI side `apps/media/src/ui/mod.rs` (`decode`, `decoded_arrived`, `preload`, `want_full`, `rotate`, `rotated`, `ask_choose`).

## Formats

`image::PHOTO_EXT`: jpg jpeg jpe jfif png gif bmp dib tif tiff webp heic heif avif ico jxr wdp cr2 cr3 nef nrw arw dng orf rw2 raf pef srw. `image::VIDEO_EXT`: mp4 m4v mov mkv avi wmv webm mpg mpeg ts m2ts mts 3gp 3g2 asf. Everything goes through Windows' WIC codecs; HEIC, AVIF and RAW need Store extensions. WIC error `0x88982F50` → "no codec" → message "Windows has no codec for this format. HEIC and RAW need the free extensions from the Microsoft Store."

## Decoding (`image::decode(path, max) -> Decoded`)

- `Px` = BGRA premultiplied, `w × 4` per row. `Decoded { frames, delays, full_w, full_h, full }` (`full_w/h` = size as shown after orientation; `full` = frames are full size).
- Single frame: frame 0, scaled with the Fant scaler when its long side > `max`, then turned by the EXIF orientation (`exif_info::orientation`, read by kamadak-exif, 1 when absent, and 1 for HEIC, HEIF and AVIF: Windows' decoder has already followed the turn their container gives, of which the EXIF one is a copy; a WIC flip-rotator with `transform_of`), its colours converted to sRGB (`to_srgb`: the embedded profile, else EXIF's Adobe RGB; skipped when the profile is sRGB, absent, or refused by Windows), converted to `GUID_WICPixelFormat32bppPBGRA`.
- `max`: the screen's long side in pixels (`App::screen_px`: monitor size clamped 1280..7680) for viewing; 16384 for a full decode; `THUMB` (360) for thumbnails. At start the file from the command line is decoded on a thread while the window is being made (`main` `early_size`: primary screen long side clamped 1280..7680).
- Full size on demand (`App::want_full`): when the picture shown is more than 1.05 × the decoded size, it is decoded again at 16384 (once per open).
- Neighbours ahead (`App::preload`): the next and previous photos of the sequence are decoded; cache `App::decoded` (`Kept`) keeps at most 5 pictures and 400 MiB (oldest out), and is emptied when the viewer closes. Each has the date and size its file had just before it was read (`image::read`, `image::Stamp`): when one is shown again or is a neighbour, a worker looks at the file (`App::check_kept`), and one saved again by another program is decoded again (`App::changed_on_disk`, `Photo::changed`).
- Paths of 248 characters or more are given to WIC in their raw form (`files::long`); what is kept, compared or shown is the plain path.
- Workers: `App::decodes`, a `ui/pool.rs` `Pool` of `DECODERS` = 3, the newest request first; requests still waiting for a picture that is neither shown nor its neighbour are taken back (`Pool::keep`), so quick steps through large photos never pile up.

## Animated GIF (`gif_frames`)

- Canvas from `/logscrdesc/Width` and `Height`; if over `GIF_MAX_PX` (64 Mi pixels), the canvas is only what the frames cover; still over → "too big". Reason (comment): a damaged file can claim 65535 × 65535 and the allocation would stop the app.
- Frames composed in order at `/imgdesc/Left`/`Top`, transparent pixels left; disposal 2 clears the frame's rectangle, disposal 3 restores the canvas before it.
- Delay `/grctlext/Delay` (hundredths); 0 or 1 → 100 ms (as browsers do).
- Each composed frame scaled to `max` when larger; at most about 300 MiB of frames (a very long GIF shows its beginning).
- Painting advances frames by their delays (`Photo::frame`, `next_frame`); `App::animating` keeps repainting.

## Thumbnails

`image::thumbnail(path, key, video)`: from `thumbs2\<key:016x>.jpg` (and `.len` with the video length) if present, else made (photo: `decode(.., THUMB)`; video: `video::thumbnail`) and saved as JPEG (`image::save`, through a temporary file of its own, `image::temp_beside`). `thumb_key` = FNV-1a (`image::fnv`) of "lowercase path|mtime|size", so a changed file gets a new thumbnail. `cache_size`, `clear_cache` (deletes every file in `thumbs2`). The folder `thumbs` of versions 1 is deleted at start (`remove_old_thumbs`).

## Rotation (`image::rotate_file_with(path, turns, accept_loss) -> Rotated`)

The view turns at once; the file is changed on a background thread, one rotation at a time (a static mutex in `App::rotate_in_file`). The file keeps its modification date (`set_modified`), so it does not move in the timeline.

| Format | What happens | Result |
|---|---|---|
| JPEG (`is_jpeg`) | only the EXIF orientation changes (`jpeg_set_orientation`), pixel data byte for byte the same; written to a temporary file of its own beside it (`image::temp_beside`: "~<name>.<pid>-<n>.plume-tmp", `create_new`), which must decode (`decode(tmp, 64)`) before it is renamed over the file | `Rotated::Lossless` |
| PNG, BMP/DIB, TIFF | `rewrite_turned`: same pixel format, palette, colour profiles, resolution (swapped on quarter turns), every metadata block (`InitializeFromBlockReader`), TIFF compression kept, BMP with `EnableV5Header32bppBGRA`; then `check_written` decodes the temp file and compares size, pixel format, resolution, profiles, metadata kinds and every pixel (8 MiB bands) | `Rotated::Rewritten` |
| PNG/BMP/TIFF that would lose depth, profile or metadata | nothing written | `Rotated::WouldLose(Losses)` → question |
| anything else, multi-frame files, failures to write | nothing written | `Rotated::ViewOnly` (kept in `store.json` `rotations`) |
| written file differs | temp removed, original kept | `Err("the rotated file differs: …")` |

`jpeg_set_orientation(data, o)`: tag 0x0112 present → its value patched in place (only if the whole entry is inside the EXIF block); absent → the first IFD is copied with the tag added (sorted) to the end of the EXIF block and the IFD offset updated (nothing else moves); no EXIF → a minimal APP1 `Exif\0\0II*` with one entry is inserted after the JFIF APP0, only if the next byte is a marker. A segment over 65535 bytes → None. `jpeg_exif` stops at SOS/EOI and refuses lengths that run past the file.

Orientation math: `orientation_parts(o)` → (quarter turns clockwise, mirrored); `orientation_from(turns, mirrored)` back.

The question (`App::ask`, `RotateAsk`, `rotate_question`): "Rotate the file itself?" listing what would be lost; answers 0 Cancel (view turned back), 1 "In Plume Media only" (Enter), 2 "Rewrite anyway" (`accept_loss`). Several turns asked while the question is open are merged into it.

The turns asked for and not settled yet belong to the file, not to the view: `App::turning` (path → turns) is added when the photo is shown again; `App::settle` takes them out once written or kept in the app, `App::turn_back` when they fail or are given up.

After a written rotation: the item's thumbnail file and bitmaps are dropped, its `ratio` read again and the list saved, the picture is decoded again (`Photo::written` counts turns already applied to the file so the view does not turn twice), the info panel reloads.

## EXIF (`exif_info`)

`orientation(path)` (1..8, photos only), `facts(path) -> Facts` (what the scan keeps: taken, turn, camera, place), `place_of(path)` (location, city, state, country of the XMP packet, read as text without a full XML reader), date (DateTimeOriginal, else DateTimeDigitized, else DateTime; year > 1900; local wall-clock seconds without time zone), `info(path) -> Info`: taken, camera (make once when the model repeats it), lens, exposure ("1/250 s" or "1.5 s"), aperture ("f/2.8"), ISO, focal ("35 mm"), flash ("Flash fired"/"No flash"), GPS (degrees, S and W negative, 0/0 ignored).
