# music: files, folders and settings

Read this when you need where Plume Music keeps something (path, format, who writes it), or a setting's key, type, default and effect.

## Folders

| Path | What |
|---|---|
| `%LOCALAPPDATA%\Plume\Music\` (`library::data_dir`; `PLUME_MUSIC_DIR` overrides, tests) | everything below |
| `%LOCALAPPDATA%\Plume\tools\` (`yt::tools_dir`; `PLUME_TOOLS_DIR`) | `yt-dlp.exe`, `yt-dlp_win\` (folder build, with `plume.sha256`), `ffmpeg.exe`, `ffprobe.exe`, `ffmpeg.pinned`, stamps `yt-dlp_win.updated`, `yt-dlp_win.tried`, `yt-dlp.updated`. Shared with Plume Web, Convert, Cut, Suite. See [internals-ytdlp-ffmpeg.md](internals-ytdlp-ffmpeg.md). |
| setting `download_dir` (default `<Music known folder>\Plume Music`) | songs saved for good, `<artist> - <title>.m4a|mp3`; never deleted by the app |
| the person's music folders (`Library.folders`, default the Music known folder) | scanned at launch and on "Rescan" (≤ 20 levels, links not followed), and followed as they change. Written only by "Edit song info", through a working copy `*.plume-part` ([internals-files-and-tags.md](internals-files-and-tags.md)) |

## Files in the data folder

| File | Format | Writer, when | Notes |
|---|---|---|---|
| `settings.json` | pretty JSON of `Settings` | `Settings::save` (`.tmp` + rename) on every settings change, slider release, close | unreadable: frozen (never written this session); unparsable: set aside as `settings.broken-<time>.json` (`library::read_state`) |
| `library.json` | JSON of `Library { tracks, playlists, folders, recent, searches, swaps }` | `Library::save` (`write_atomic`) at most every 5 s when `dirty` and nothing animates, after scans and imports, at close; `dirty` stays set until a write really landed (a refused rename is tried again at the next save) | same frozen / set-aside rules; the window shows "Your library could not be read…" when frozen. On load, songs only seen (not added, played, liked, local, in a playlist, in `recent` or `swaps`) are dropped |
| `queue.json` | `{ queue, pos, context, from, at, unshuffled }` (`at`: seconds in the song at `pos`) | `save_queue` (`library::write_atomic`), every 30 s while a song plays; a damaged file only means an empty queue at launch | [internals-playback-queue.md](internals-playback-queue.md) |
| `visitor.json` | `{ id, born }` | `direct::served` | the anonymous YouTube visitor songs are served to; not used after 5 h, deleted when refused |
| `history.tsv` | `at\theard\tkey\ttitle\tartist\n` | append per song heard | [internals-recap-history.md](internals-recap-history.md) |
| `waves\*.shape` | one file a song: length, loudness, tempo, key, strengths (`wave::Shape::bytes`) | the first time a song plays | made again when it does not read; the oldest go past 16 MB (`cache.rs`). See [internals-visual.md](internals-visual.md) |
| `genres.json` | `{ songs: { ident: genre } }` | each genre learned | [internals-foryou-mixes.md](internals-foryou-mixes.md) |
| `foryou.json` | `Plan` (rows, mixes, day, seed, top, made, saved) | each build | |
| `homemix.json` | `Saved` (home mixes) | each build | |
| `community.json` | `Cache { fetched, list, saved }` | each fetch, save of a community playlist | [internals-community.md](internals-community.md) |
| `jam.json` | `{ key }`: 32 random bytes, DPAPI-protected, from which this PC's name in each Jam is made; nothing of a Jam itself | the first time a Jam is joined with a link | [internals-jam.md](internals-jam.md) |
| `link.json` | phone link: on, keep, home, DPAPI-protected token, salt, phone keys | link thread, Settings > Phone | [internals-phone-link.md](internals-phone-link.md) |
| `accounts.json` | `accounts::store::Disk`: sign-ins (DPAPI-protected), the Client ID, what each account already gave, a refresh cut before its end, saved albums, followed artists, songs still to be found, listens to send | `Store::save`, only once the library is on the disk | [internals-accounts.md](internals-accounts.md) |
| `account\account.json` | `account::Kept`: whether the first page was answered, what is shared, e-mail and first name, the last exchange, the sign-in (DPAPI-protected) | `Kept::save` | only when an account server is built in. [internals-account.md](internals-account.md) |
| `account\music.bin` | `plume_account::store::State`: everything known of the account, what the library was at the last exchange | after `library.json`, never before | gone or older than the library: the next exchange joins both |
| `account\library before <time>.json` | copy of `library.json` | before a first exchange, and before music leaves this PC | never deleted by the app |
| `lyrics\<fnv64(key)>.json` | `Record` per song | after a search, pick, import, shift | [internals-lyrics.md](internals-lyrics.md) |
| `lyrics\<fnv64(key)>.words.json` | word times (no words) | word timing | [internals-lyrics-timing.md](internals-lyrics-timing.md) |
| `lyrics\<fnv64(artist\u{1}title)>.lrc` | lyrics of versions before 1.3 | read only (offline fallback) | |
| `translations\<fnv64(lines)>-<lang>.json` | `Kept` translation | after a translation | kept for good |
| `captions\` | temporary `.vtt` / `.json3` from yt-dlp, deleted after reading | | |
| `covers\<fnv64(source)>.img` / `.none` / `.from` | cover bytes / "none" marker / what they were made from (files) | `art::fetch` | folder limits below |
| `motion\<fnv64(album key)>.mjpg` / `.none` | animated cover frames | `art::motion` | |
| `artists\<id>.json`, `artists\album-<id>.json`, `artists\memo.json` | artist pages, albums, bylines and chosen names | [internals-artist-pages.md](internals-artist-pages.md) | |
| `cache\` | streamed songs and their videos | [internals-cache.md](internals-cache.md) | `cache\phone\` converted copies for the phone (6 kept) |
| `page-reader-<pid>-<n>\` | WebView2 profile of a hidden page read | deleted after; leftovers swept at launch | |
| Today line file | written by `plume_ui::today::publish(data_dir, …)` | [internals-playback-queue.md](internals-playback-queue.md) | format owned by plume-ui |

State files written through `library::write_atomic` (or the same `.tmp` + rename by hand): library, settings, queue, history rewrites, link, mixes, genres, lyrics records and word times, translations, covers, artist pages and albums.

Temporary elsewhere: `%TEMP%\plume-music-words-<id>.m4a` (word timing, deleted after).

## Folders that grow with use (`cache::FOLDERS`, `cache::trim_folders`)

Once a launch (`App::folders_trim` → `cache::Job::Folders` on the `cache` thread), each folder goes back under its limit, oldest files (by last write) first, only files nobody holds open (`delete_unused`):

| Folder | Limit | Never removed |
|---|---|---|
| `covers` | 1 GiB | covers of every song in the library (`art::stems`, their files there or away) |
| `motion` | 512 MiB | animated covers of the library's albums (`art::motion_stem`) |
| `artists` | 256 MiB | `memo.json` (names chosen, bylines) |
| `translations` | 64 MiB | — (a removed translation is asked again on the next click) |
| `lyrics` | 128 MiB | records and word times of the library's songs (`lyrics::record_stem`), records the person made (pick or shift, `lyrics::made_by_person`), old `.lrc` files |

The song cache has its own rules ([internals-cache.md](internals-cache.md)).

## Library model (`library.rs`)

- `Track { key, title, artist, album, dur, path, yt, url, cover, year, no, added, plays, last, liked, gain, level, bpm, tone, explicit, checked }`. `level`: loudness correction in dB (missing: not known yet). `bpm`, `tone`: tempo and key (`beat::key_name`) estimated from the sound (missing: not known, or not clear). Keys: `f:<path>` (file), `yt:<video id>`, `sc:<page url>`; Jam-only `jam:<item id>` (never kept: `Library::load` drops them, in playlists too); Spotify while importing `sp:<id>`; brought from an account or a file and not found yet `in:<fnv64>` ([internals-accounts.md](internals-accounts.md)). A downloaded file whose comment is `plume:yt:<id>` (valid id only, `yt_from_comment`) gets the `yt:` key.
- `Playlist { id ("p<hex time><hex n>"), name, desc, tracks, source (import link), cover, created, pinned }`.
- `Swap { old, new, places, liked_old, liked_new, plays_new, last_new, added_new }`: version replacements, undoable.
- `recent` ≤ 200 keys; `searches` ≤ 12.
- `changed`: a file gone (not on an unplugged drive, a share or a music folder that is away) loses its path; a song with nothing left to play, not liked and in no playlist is removed. Moved files: [internals-files-and-tags.md](internals-files-and-tags.md).
- `folders`: missing from the file = Windows' Music folder; `[]` = none, the person removed the last one.
- `AUDIO_EXT`: mp3 m4a mp4 aac flac ogg oga opus wav alac aiff aif aifc.

## Settings (`settings.rs`, `Settings`, all `#[serde(default)]`)

| Key | Type | Default | Values, effect |
|---|---|---|---|
| `theme` | string | `system` | `system` (Plume Suite's choice, else Plume Web's, else Windows'), `dark`, `light` |
| `accent` | string | `rose` | `cover` (from the playing cover) or `rose teal blue green orange violet` |
| `background` | string | `cover` | `cover`, `blur`, `gif`, `plain`, `video`, or a visualizer (`VISUALIZERS`) |
| `viz_sensitivity`, `viz_smoothing` | f32 0..1 | 0.5, 0.5 | visualizer, steps of 0.05 |
| `gif` | path or null | null | GIF background |
| `gif_everywhere` | bool | false | GIF behind the whole window |
| `animated_covers` | bool | true | Apple motion covers (FFmpeg) |
| `reduce_motion` | bool | false | also follows Windows' animation setting |
| `glass` (stored = person's own choice), `glass_chosen` | bool | false, false | Liquid glass; in effect = own choice once chosen, else Plume Suite's Glass switch |
| `glass_strength` | u8 | 0 | 0 subtle, 1 strong |
| `crossfade` | f32 s | 0 | 0..12, slider in whole seconds |
| `gapless` | bool | true | off: 2 s silence between songs |
| `seek_wave` | bool | true | the shape of the song in the seek bar |
| `mini_form`, `mini_w`, `mini_at`, `mini_lines` | 0..2, DIP, pixels, bool | 1, 0, none, true | the mini player: strip / card / cover, width (0: the usual one), place, the line being sung |
| `normalize` | bool | true | every song at −14 LUFS (`App::gain`) |
| `eq_on`, `eq` [10 × f32 dB], `preamp`, `preset`, `eq_auto` | | false, zeros, 0, `Flat`, true | [internals-equalizer.md](internals-equalizer.md) |
| `volume` | f32 0..1 | 0.8 | heard as volume² |
| `volume_before` | f32 | 0.8 | the last one heard before silence: the speaker button gives it back (`toggle_mute`) |
| `output` | string | "" | "Play on" endpoint id; "" = like Windows |
| `autoplay` | bool | true | radio when the queue ends; search result + its radio |
| `explicit` | bool | true | off: explicit songs hidden from searches, radios, "For you" and the made mixes, and clean preferred (`Settings::versions`, `allows`) |
| `version` | string | "" | "", `explicit`, `clean` |
| `format` | string | `m4a` | `m4a` or `mp3` (320 kbps, FFmpeg) |
| `download_dir` | path | Music\Plume Music | |
| `cache_mb` | u64 MB | 2048 | choices 500, 1024, 2048, 5120, 10240, 0 (unlimited) |
| `cache_keep_plays` | u32 | 3 | choices 2, 3, 5, 10 |
| `cache_drop_after` | u32 songs | 0 | choices 0 (keep), 1 (right away), 3, 10 |
| `clip_quality` | string | `720` | `auto`, `360`, `480`, `720`, `1080` |
| `lyrics_size` | u8 | 1 | 0 small, 1 medium, 2 large |
| `lang` | string | `system` | `system` or a language code of `plume_ui::lang::ALL` |
| `sidebar_small` | bool | false | narrow sidebar (76 px instead of 216) |
| `sorts` | map | {} | lists shown by a column: "songs", "liked", "downloads" or a playlist's id → "title", "artist", "album", "length", "added" (`order::Sort`) |
| `shuffle` | bool | false | |
| `repeat` | u8 | 0 | 0 off, 1 all, 2 one |
| `show_lyrics_panel` | bool | false | side panel shows lyrics at launch |
| `now_panel` | string | "" | "", `lyrics`, `queue` beside the cover in Now playing |
| `notify` | bool | true | Windows' media overlay and media keys |
| `jam_name` | string | "" | name in a Jam ("" = Guest) |
| `discord_presence` (field `discord`) | bool | true | Discord Rich Presence |
| `overlay_theme`, `overlay_color`, `overlay_size`, `overlay_bg`, `overlay_rects`, `overlay_minimize` | | `shadow`, `cover`, 1, 0.0, {}, true | lyrics over games |
| `stage_one` | bool | false | stage: one word at a time |
| `stage_shake` | u8 | 2 | 0 off … 3 strong |
| `lyrics_latin` | bool | false | readings in Latin letters |
| `foryou` | bool | true | "For you" (asks Apple and YouTube Music) |
| `history` | bool | true | listening history |
| `deepl_key` (memory) / `deepl_sealed` (file) | string | "" | the person's DeepL key; in the file only DPAPI-protected (`link::store::seal`) in `deepl_sealed`; the key `deepl_key` is always written empty (versions before 2.0 kept the key there in clear: read once, then written protected; such an older version finds no key and asks again) |

`frozen` and the effective `glass` are never written. Old files: `discord_presence` replaced an older key (old files said off); `glass` keeps its old name for the person's choice.

## Registry

No registry value of its own was found besides reading `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize\SystemUsesLightTheme` (taskbar icons) and the power plan (sleep minutes, read only). File associations and the `plume-music:` protocol are registered by `plume-defaults` (`--register-defaults`), see [interfaces.md](interfaces.md).
