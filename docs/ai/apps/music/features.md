# music: every feature (what, where, limits, default)

Read this when you need to know whether Plume Music does something, which file and item does it, and its limits and defaults. Details are in the linked internals files.

## Playing

| Feature | Where | Limits, default |
|---|---|---|
| Local files (MP3, AAC/M4A, FLAC, ALAC, Ogg Vorbis, Opus, WAV, AIFF, PCM, ADPCM) | `audio.rs` (Symphonia), `opus.rs` (Windows' decoder), `library::read_file` | first two channels only; resampled to the device rate |
| Any YouTube Music song, SoundCloud tracks | `yt::fetch` (YouTube asked directly, else yt-dlp) | SoundCloud needs yt-dlp (fetched by itself at first launch, again every 2 min while missing); starts after 64 KiB |
| Next song prepared ahead (no wait between streamed songs) | `App::prepare_next` | not in a Jam |
| Gapless, or 2 s pause between songs | `audio::Cmd::Gap`, `player::PAUSE` | `gapless` on |
| Crossfade 0–12 s (equal power), with picture, lyrics, colours and clips crossing | `audio.rs`, `ui/cross.rs` | `crossfade` 0 (off) |
| Volume (squared curve), mute, limiter at 0.98 | `audio.rs`, `eq::Limiter` | `volume` 0.8 |
| Same level for every song | `App::gain`, `level_find`, `loud.rs` | `normalize` on; YouTube's figure, ReplayGain, or measured |
| 10-band equalizer, 13 presets, automatic headroom | `eq.rs`, `ui/eq_view.rs` | off; ±12 dB sliders |
| "Play on": choose output, follow Windows' default, connect a paired Bluetooth device | `devices.rs`, `ui/devices.rs` | Windows' default never changed; 10 s connect wait |
| Shuffle, repeat all / one | `ui/player.rs` | off in a Jam |
| Sleep timer 15/30/45/60/90 min or end of song | `ui/views.rs` `sleep_items`, `App::tick` | |
| Autoplay (radio when the queue ends), song radio, search result + radio | `autoplay_more`, `play_search`, `yt::radio` | `autoplay` on; +15 / up to 30 songs |
| Queue, song and place in it kept across launches | `save_queue`, `restore_queue`, `ui/wait.rs` | `queue.json`; the place every 30 s; Play goes on there |
| A network cut is waited out: the same song goes on at its place | `ui/wait.rs` | asked again every 5 s; Play stops waiting |
| Songs that cannot be played are skipped, 3 in a row at most (25 files) | `App::song_failed` | |
| Several files opened at once: one window, one queue | `main.rs`, `App::open_args`, `open_more` | within 1.5 s |
| The seek bar shows the shape of the song, the time and the line of the lyrics under the pointer | `wave.rs`, `ui/wave.rs` | `seek_wave` on; worked out on this PC the first time a song plays; plain line until then |
| Mini player: small window over the others, three shapes | `ui/mini.rs` | Ctrl+M, a button, the taskbar picture; its place, shape and width are kept |
| Media overlay and media keys, taskbar buttons, Today line | `smtc.rs`, `taskbar.rs`, `today.rs` | `notify` on |

## Library

| Feature | Where | Limits, default |
|---|---|---|
| Music folders scanned (Music known folder by default, more in Settings) and followed as they change | `library::scan`, `App::rescan`, `watch.rs` | at launch, "Rescan", and within seconds of a change; 20 levels; links not followed; USB drives read when they come back |
| Edit song info: title, artist, album, year, number, cover, of one or several files | `tags.rs`, `ui/tags.rs` | the file is never written in place |
| Playlist files: open and save M3U8 | `m3u.rs`, `ui/folders.rs` | 10,000 songs |
| Songs, Albums, Artists, Liked, Downloads, Recently played/added | `Library::songs`, `albums`, `artists`, `liked`, `downloaded` | |
| Playlists: create, rename, delete, add from menus, reorder (drag, Alt+arrows, top/bottom), undo of moves and removals (30) | `library.rs`, `ui/order.rs`, `order.rs` | |
| Smart playlists: fill themselves from rules (artist, title, album, genre, liked, on this PC, times played, last heard, added, year, duration, tempo) | `smart.rs`, `ui/smart.rs` | at most 5 rules; all or one of them; an order; 25 to 250 songs or all |
| Tempo and key of songs, sort by tempo | `beat.rs`, `order::Sort::Tempo` | estimated, once the song has played |
| Song details: what the file is, correction, output, tempo, key, first and last time heard | `facts.rs`, `ui/song.rs` | a song's menu, Alt+Enter |
| Find in a list, sort it (kept per list), "Undo" on the message after a removal | `ui/order.rs`, `order::arrange`, `order::put_back` | Songs, Liked, Downloads, playlists; the playlist's own order never changes |
| Likes, play counts, last played | `Library::played`, `toggle_like` | not for a song of a Jam only known by its name |
| Missing files handled (drive unplugged = away, not gone) | `library::missing`, `Library::changed` | |
| Download a song / album / playlist (M4A as served, or MP3 320 kbps) with tags and cover | `App::download`, `yt::download`, `yt::write_tags` | 2 at a time; MP3 needs FFmpeg (else M4A); folder `download_dir` |
| Explicit / clean version preference; replace songs in playlists by the preferred version (undoable) | `yt::prefer`, `ui/keep.rs` | `explicit` on, `version` ""; rechecked after 30 days; 350 ms between searches |
| Local search of the library | `Library::search` | 50 results |

## Search and discovery

| Feature | Where | Limits, default |
|---|---|---|
| YouTube Music search with suggestions and recent searches | `yt::search`, `yt::suggest`, `App::run_search` | 8 suggestions, 12 recent |
| Artist pages, YouTube Music album pages, artist links on every song | `artist.rs`, `ui/artist.rs` | refreshed after 3 days |
| Videos of an artist said for what they are (official video, lyric video, visualizer, live…), live performances apart | `artist::apart_lives`, `ui/artist.rs` `film` | |
| Unreleased songs (leaks, snippets, demos uploaded by others): on the artist's page, in a search, recognised in the library; the uploader in "Song details" | `uploads.rs`, `artist::find_loose`, `App::run_search`, `Library::recognise` | 40 on a page, kept 7 days; 8 in a search; only YouTube's own search |
| "For you": rows "Because you listen to…", genre mixes, Discoveries | `taste.rs`, `ui/foryou.rs` | `foryou` on; once a day; genre questions every 12 s |
| Home mixes: Around <artist>, Played a lot lately, Not heard in a while, <Genre> you love, New to you | `homemix.rs`, `ui/homemix.rs` | needs 15 songs listened; daily |
| Community playlists on Home; "Share on Plume Music" | `community.rs`, `ui/community.rs` | list every 6 h; 1 share a minute; 2–300 songs |
| Recap (month / year / all time) and its 1080 × 1920 PNG | `recap.rs`, `ui/recap.rs`, `ui/recap_card.rs` | `history` on; needs 3 listens |
| Listening calendar: a year of days, the songs of a day, "Play this day" | `recap::year_days`, `ui/calendar.rs` | in the Recap; needs `history` |
| Listening history, erase | `history.rs` | last 100,000 songs |

## Import

| Feature | Where | Limits |
|---|---|---|
| Spotify playlist/album/song links | `import.rs` | embed 100 songs; longer playlists read in a hidden WebView2 page (≤ 15 min) |
| Copied Spotify songs (Ctrl+A, Ctrl+C in Spotify) via "Paste copied songs" | `import::spotify_track_ids`, `App::import_clipboard` | every song |
| Apple Music, Deezer, SoundCloud, YouTube / YouTube Music links | `import.rs`, `yt::list` | Apple 100; Deezer and yt-dlp all |
| Page "Accounts": own Spotify account (liked songs, playlists, saved albums, followed artists), refresh on click or once a day | `accounts/spotify.rs`, `ui/accounts.rs` | the person's own Client ID, Premium; only reads |
| ListenBrainz: loved songs, playlists; what is played sent there | `accounts/listenbrainz.rs` | sending off by default |
| Files the services give (Spotify, Apple Music, Google Takeout, Deezer, iTunes, CSV, M3U), with a preview | `accounts/files.rs` | ZIP not unpacked; 100,000 songs |
| Songs brought are found in the background, or when played; those not found are listed with "Search" | `accounts/find.rs` | 4 at a time |
| Plume account (Google): the same library on every device, listening history if wanted, devices, deletion | `account/`, `ui/account.rs` | hidden while no server address is built in; never needed |
| Matching to YouTube Music (title, artist, length; music video if only that exists) | `yt::find_match` | 4 threads, patient on 429 |
| Re-import completes the same playlist in the person's order | `order::merge`, `import::same_source` | |

## Lyrics

| Feature | Where | Limits, default |
|---|---|---|
| Synced lyrics: .lrc beside the file, the file's tag, LRCLIB, YouTube Music, people's captions | `lyrics.rs` | wrong recording never timed; retry 1 / 7 / 28 days |
| Side panel, Now playing tab, click a line to jump, size | `ui/lyrics.rs` | `lyrics_size` medium |
| Other lyrics…, import .lrc, Search again, No lyrics, Back to automatic, earlier/later ±0.25 s | `App::lyrics_act` | kept per song; ±30 s |
| Word by word (LRC word tags, YouTube automatic captions as times only, or spread) | `lyrics/tags.rs`, `lyrics/timing.rs`, `lyrics/heard.rs` | searched only while shown; once a week when not found |
| Translation under each line (MyMemory free, or own DeepL key) | `translate.rs` | only on click; kept for good |
| Latin letters (Korean, Japanese kana, Cyrillic, Greek) | `romanize.rs` | `lyrics_latin` off; no Chinese/Arabic |
| Lyrics over games (layered window, 7 themes, colours, move/resize) | `ui/overlay.rs` | Ctrl+Shift+L |

## Look

| Feature | Where | Default |
|---|---|---|
| Theme system/dark/light, accent fixed or from the cover | `settings.rs`, `App::set_theme`, `refresh_accent` | system, rose |
| "Now playing" full window, F11 full screen, lyrics/queue beside | `ui/now.rs` | |
| Backgrounds: cover and colours, blurred cover, GIF (also behind the window), plain, music video, 9 visualizers | `ui/now.rs`, `ui/viz.rs`, `viz.rs` | cover |
| Animated album covers (Apple motion artwork) | `art::motion` | on (FFmpeg) |
| Official music video in time with the song, quality choice | `yt::find_clip`, `clip.rs`, `ui/clips.rs` | off (`background = video`); 720p |
| Stage: video and words in glass, one-word style, bass shake | `ui/stage.rs` | shake normal |
| Liquid glass (follows Plume Suite's Glass until chosen) | `ui/liquid.rs` | off |
| Reduce motion (also Windows') | `App::reduced` | off |
| 11 interface languages (English written in code, French and others from tables) | `i18n.rs`, `i18n_more.rs` | Plume's choice, else Windows' |

## Together and elsewhere

| Feature | Where | Notes |
|---|---|---|
| Jam: start/join by link, host rules (host only, preview, lock), make host, remove, end; follow on each PC | `jam/`, `ui/jam.rs`, `jam-server/` | up to 20 people; 12 h; no sound sent |
| Discord Rich Presence with "Join the Jam" / "Listen on Plume Music" buttons | `jam/discord.rs` | on by default; local pipe only |
| Phone link: own phone plays the PC's songs (QR pairing, direct WebRTC or sealed relay), tray icon to keep serving | `link/`, `ui/phone.rs`, `ui/phone_tray.rs` | off by default; **set aside by its owner: works, not promoted, not under active work** |

## Housekeeping

| Feature | Where | Default |
|---|---|---|
| Cache of streamed songs with room limit, often-played kept, heard-once deletion, Clear | `cache.rs`, `ui/keep.rs` | 2 GB, keep from 3 plays, heard-once kept |
| Tools: yt-dlp (verified, weekly update, sooner when YouTube refuses everything), QuickJS-NG and FFmpeg (pinned SHA-256, an older one replaced); install buttons; `--install-tools` | `yt.rs` | |
| Default app for audio files and `plume-music:` links | `plume-defaults` | registered by the installer / hub |
