# music: covers, colours, animated covers, GIFs and music videos

Read this when you change how covers are fetched and cached, the colours taken from them, Apple Music motion covers, the GIF background, or the music video ("Music video" background and the stage): finding the official clip, downloading it, rewriting fragmented MP4, playing it in time with the song.

Files: `src/art.rs` (covers, palette, blur, `motion`, `Gif`), `src/yt.rs` ("music videos" section: `find_clip`, `clip_of`, `clip_for`, `fetch_clip`, memo and sync files), `src/align.rs` (sound comparison, see [internals-lyrics-timing.md](internals-lyrics-timing.md)), `src/mp4.rs` (`fragmented`, `defragment`), `src/clip.rs` (`Clip`: Media Foundation player, `steer`, `black_bars`), `src/ui/clips.rs` (`ClipBg`, `clip_update`, fetch ahead).

## Covers (`art.rs`)

- Source of a song's cover (`source`): `file:<path>` for a local file (its embedded front cover, else `cover.jpg`, `folder.jpg`, `cover.png`, `front.jpg`, `album.jpg` next to it, `BESIDE`), else the track's `cover` URL.
- Cache `<data_dir>\covers\<fnv64(source)>.img` (written `.tmp` + rename). An HTTP 4xx answer (not 408 or 429) or a missing picture writes `<…>.none` (not asked again: `Got::None`); a network error, a file held, away or only online is asked again when it is drawn a minute later or more (`Got::NotNow`, `Missing`). Bodies ≤ 100 bytes are refused.
- For a file, `<…>.from` holds what the picture (or the `.none`) was made from: size and date of the file and of the picture next to it (`stamp`). The scan compares (`Kept::old`; without `.from`, kept before 2.3.1: by the dates) and the watch sees a picture next to songs change (`is_beside`): the kept one is forgotten.
- Decoding with WIC (`decode_file`, `decode_bytes`, scaled). `prepare(src)`: a 720 px picture, a 256 px blurred copy (three box-blur passes, radius = size/75), the palette and darkness.
- `palette`: from a 48 px decode, up to five colours from different parts of the colour wheel (36 hue bins, `hues`), each covering a real part of the picture; a cover without colour uses `boxes`. `darkness` = share of pixels with max channel < 0.2; `dimming(dark)` = `(dark − 0.5)/0.4` clamped (a mostly black cover gets a dark background). `lively`/`vivid` brighten a colour for backgrounds and the accent.
- Accent setting `cover` uses the playing song's first palette colour.

## Animated covers (Apple Music motion artwork, `art::motion`)

- Setting `animated_covers` (default true); needs FFmpeg (the toggle offers to install it).
- Per album key `<first artist lowercased>\u{1}<album or title lowercased>`: `<data_dir>\motion\<fnv>.mjpg` (frames) or `.none` (Apple answered that there is none; believed 30 days). When Apple could not be asked, nothing is written and the album rests 5 minutes.
- Steps: Apple search `entity=album&limit=5`, best album with `yt::score > 0.6` → its page → `editorial-video--cover` video `src` (an HLS master) → the smallest variant ≥ 400 px wide → FFmpeg reads 8 s at 15 fps scaled to 480 px wide into an MJPEG pipe (`motion_args`): `-protocol_whitelist http,https,tls,tcp,crypto,hls`, `-rw_timeout 15000000`; the address must be a plain http(s) URL with a host (`motion_source_ok`); FFmpeg is killed after 40 s (`output_within`). Accepted when > 10,000 bytes and > 4 frames; played at 15 fps.

## GIF background

Setting `gif` (a file chosen by the person, `Hit::Action("gif")`), `background = "gif"`, and `gif_everywhere` (also behind the whole window, softly). `art::Gif` decodes frame after frame onto one canvas (GIF frames redraw only part), with each frame's delay.

## Music videos

### Finding the official clip (`yt::find_clip`)

Comment: "When in doubt, none: a wrong clip is worse than the cover."
1. Candidates: the song's own "video side" (`next` with `isAudioOnly`, the counterpart of the playlist panel item) and the first 6 results of a video search `"<first artist> <clip_title>"`; if nothing passes, a second search `"… official video"` (8 results; only titles that say they are the clip, or a listed clip whose title holds nothing but the names of the song, artist and channel: `only_names`). `clip_title` drops what names an edition ("(Radio Edit)", "(2004 Remaster)", a second name in brackets); a title in two alphabets is searched by its Latin half (`two_alphabets`). A song that is somebody's upload (`Track.upload`) has none.
2. `clip_ok`: listed as `MUSIC_VIDEO_TYPE_OMV`, or `MUSIC_VIDEO_TYPE_UGC` on a channel named exactly like an artist (`named_like_artist`, tails `vevo official officiel tv music musique` ignored) or titled "official video"; no junk word (`CLIP_JUNK`: lyric(s), audio, visualizer, live, cover, remix, sped, 8d, recap, interview, festival, practice, choreography, medley…) unless that word is in the song's own title/artist; length: a listed clip up to 480 s longer (a film around the song) and shorter by 20 % of the song, 20 to 60 s; an upload up to 45 s longer, 20 s shorter; much longer or shorter (`far_off`) only on the artist's own channel and saying it is the clip; `score ≥ 0.6`.
3. By the song's own artist (artist page ids match, the same main name, or an artist featured in the title).
4. Ordered OMV first then by score; for the best 4, the real title and channel are asked from YouTube's oEmbed (`clip_real`; a video that cannot be embedded is not taken) and judged (`clip_verdict`): no junk word, ≥ 75 % of the title words (allowing short spelling variants, `same_word`), and either it says it is the clip (`clip`, `mv`, `video`, `videoclip`, or "official" without "audio") or it is on the artist's own channel and names the artist. A UGC upload (`upload_taken`) is taken on a channel that bears exactly the artist's name (one whose name or handle merely holds it is a fan's); one that calls itself VEVO (`says_vevo`; a real VEVO's videos are listed OMV) or that is someone else's and says it is the official video must also be on a channel YouTube marks verified (`channel_verified`, YouTube's `next` endpoint, `BADGE_STYLE_TYPE_VERIFIED…`).
5. Result `ClipPick { v, own }`.

### Remembered (`clip_of`)

`<cache>\<name>.clip.id`: `c3 <clip id> <seconds> <own 0|1>` or `c3 none <unix time>`. "None" is searched again after `CLIP_NONE_DAYS` = 3 days. `CLIP_MARK` = `c3`: memos of older versions (which trusted any "official" video, then some of fans' channels) are discarded with all the song's clip files (`forget_old_clips`). A failed fetch deletes the memo (searched again next time).

### Downloading and placing in time (`fetch_clip`, `clip_for`)

- One fetch per song at a time (`ClipTurn` on `CLIP_TURNS`).
- File `<cache>\<name>.clip.<height>.mp4`; `<file>.downloading` marker while writing. Height from setting `clip_quality` (`auto`: the first of 360/480/720/1080 ≥ 0.75 × window height; else the number, 144–2160; default `720`), clamped 144–2160.
- Asked directly first (`direct::Want::Picture(h)`, H.264 at the closest height below), else yt-dlp format `clip_format(h)`: `bv*[vcodec^=avc1][ext=mp4][protocol=https]/bv*[ext=mp4][protocol=https]` with `-S res:<h>` (picture only, H.264 in MP4 from DASH, which Media Foundation reads; AV1 only when no H.264).
- In parallel, `clip_sync`: the clip's sound (`<name>.clip.sound.m4a`, deleted after) is compared with the song's (`align::offsets`) → `ClipMap = Vec<(song_time, offset)>`, stored in `<name>.clip.sync` as `c2 <id> <t>:<offset> …` or `c2 <id> none`. When the sounds cannot be compared (another mix), the clip plays from its start only if it is on the artist's own channel and within 3 s of the song's length; otherwise it is not used (file deleted). `placed_clip` reads a single offset (all parts within 0.25 s) for the word timing.
- `mp4::defragment`: YouTube's fragmented MP4 (DASH) is rewritten as a plain MP4 (one sample table in the header, pictures untouched) because Media Foundation cannot seek in fragments. A file that cannot be rewritten is deleted. Then `cache::request(Job::Trim)`.
- `PLUME_MUSIC_CLIP_LOG=<file>` writes a diagnostic log of all these steps (`clip::log`).

### Playing (`clip.rs`, `ui/clips.rs`)

- `Clip`: Media Foundation Media Engine in frame-server mode, muted; each new frame copied into a Direct2D bitmap drawn under the veil. Black bars are detected on frames (`black_bars`: ≤ 45 % per axis) so the picture can fill the window.
- The song is the clock: `steer(gap)`: within `CLOSE` = 4 ms nothing; up to `SEEK_OVER` = 0.3 s the video plays up to `NUDGE` = 8 % faster or slower to close the gap in about `CATCH` = 1 s; beyond, a seek. After a pause, a gap > `RESUME_CLOSE` = 60 ms is jumped. `SHOW_LAG` = 25 ms is the paint delay accounted for. The offset at each song time comes from the `ClipMap`.
- `App::wants_clip()`: `background == "video"` or the stage is on. The clip plays only while visible ("Now playing" open, window not hidden); paused otherwise, closed after 20 s unseen (`CLOSE_AFTER`: Windows keeps its pictures even paused) and opened again from the cache; dropped with another background.
- The next song's clip is fetched ahead (one at a time, `AHEAD`), not during a Jam, not while a song loads. During a crossfade the coming song's clip plays under the current one (`clip_beside`); a clip not ready fades in over the cover (`soft`). A clip shorter than its song fades out at its end (`ClipBg.over`) and the cover comes back. No clip: the cover (`clips_none` remembers songs without one for the session).
