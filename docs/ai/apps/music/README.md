# music: the card

Read this first for any change to Plume Music: what it is, where each part lives, which file of this folder to open next, and the worst traps.

Plume Music: local files and YouTube Music songs in one native player (Rust, Win32, Direct2D, WASAPI), with synced lyrics, playlist imports, Jams with friends and Discord presence. Program `plume-music.exe`, crate `plume-music` (`apps/music`, own `version` in its `Cargo.toml`), window mark `PlumeMusicWindow`, protocol `plume-music://jam/<code>`. Server part: `apps/music/jam-server` (Cloudflare Worker, JavaScript). Threads: window (all state), `audio`, one `decode` per song, `spectrum`, `cache`, `jam`, `discord`, `link`, a pool of 6 and short workers that post closures back to the window.

## To change X, open Y and read Z

| To change | Open | Read |
|---|---|---|
| decoding, output, gapless/crossfade, Jam timing in the player | `src/audio.rs`, `src/wasapi.rs`, `src/devices.rs` | [internals-audio.md](internals-audio.md) |
| equalizer, limiter | `src/eq.rs`, `src/ui/eq_view.rs` | [internals-equalizer.md](internals-equalizer.md) |
| backgrounds that follow the music | `src/viz.rs`, `src/ui/viz.rs` | [internals-visualizer.md](internals-visualizer.md) |
| search, matching, versions, radio | `src/yt.rs`, `src/net.rs` | [internals-youtube-music.md](internals-youtube-music.md) |
| fetching songs, downloads, yt-dlp, FFmpeg | `src/yt.rs`, `src/direct.rs`, `src/zip.rs` | [internals-ytdlp-ffmpeg.md](internals-ytdlp-ffmpeg.md) |
| cache of streamed songs | `src/cache.rs`, `src/ui/keep.rs` | [internals-cache.md](internals-cache.md) |
| queue, shuffle, autoplay, ordering, media keys, taskbar | `src/ui/player.rs`, `src/ui/queue.rs`, `src/ui/order.rs`, `src/smtc.rs`, `src/taskbar.rs` | [internals-playback-queue.md](internals-playback-queue.md) |
| waiting for the network, last time's song | `src/ui/wait.rs` | [internals-playback-queue.md](internals-playback-queue.md) |
| song info (tags), watched folders, M3U8, writing files | `src/tags.rs`, `src/watch.rs`, `src/m3u.rs`, `src/files.rs`, `src/ui/tags.rs`, `src/ui/folders.rs` | [internals-files-and-tags.md](internals-files-and-tags.md) |
| lyrics sources, records, menu | `src/lyrics.rs`, `src/lyrics/`, `src/ui/lyrics.rs` | [internals-lyrics.md](internals-lyrics.md) |
| word-by-word timing, sound alignment | `src/lyrics/timing.rs`, `src/lyrics/heard.rs`, `src/align.rs` | [internals-lyrics-timing.md](internals-lyrics-timing.md) |
| translation, Latin letters | `src/translate.rs`, `src/romanize.rs` | [internals-translate-romanize.md](internals-translate-romanize.md) |
| covers, animated covers, music videos | `src/art.rs`, `src/clip.rs`, `src/mp4.rs`, `src/ui/clips.rs` | [internals-art-and-clips.md](internals-art-and-clips.md) |
| stage, lyrics over games, Liquid glass | `src/ui/stage.rs`, `src/ui/overlay.rs`, `src/ui/liquid.rs` | [internals-stage-overlay.md](internals-stage-overlay.md) |
| imports (Spotify, Apple, Deezer, SoundCloud, YouTube) | `src/import.rs`, `src/webpage.rs` | [internals-import.md](internals-import.md) |
| page "Accounts": Spotify and ListenBrainz accounts, exported files, songs brought and not found yet | `src/accounts/`, `src/ui/accounts.rs` | [internals-accounts.md](internals-accounts.md) |
| the Plume account: first page, Settings > Plume account, the library on several devices | `src/account/`, `src/ui/account.rs`, `crates/plume-account` | [internals-account.md](internals-account.md) |
| artist and album pages, unreleased songs | `src/artist.rs`, `src/uploads.rs`, `src/ui/artist.rs` | [internals-artist-pages.md](internals-artist-pages.md) |
| "For you", home mixes | `src/taste.rs`, `src/homemix.rs`, `src/ui/foryou.rs`, `src/ui/homemix.rs` | [internals-foryou-mixes.md](internals-foryou-mixes.md) |
| listening history, Recap | `src/history.rs`, `src/recap.rs`, `src/ui/recap.rs` | [internals-recap-history.md](internals-recap-history.md) |
| waveform of the seek bar, tempo and key, mini player, smart playlists, "Song details", calendar of the Recap | `src/wave.rs`, `src/beat.rs`, `src/smart.rs`, `src/facts.rs`, `src/ui/wave.rs`, `src/ui/mini.rs`, `src/ui/smart.rs`, `src/ui/song.rs`, `src/ui/calendar.rs` | [internals-visual.md](internals-visual.md) |
| memory: pictures kept, what goes when nobody looks | `src/ui/covers.rs`, `src/ui/mod.rs` (`away_tick`) | [internals-memory.md](internals-memory.md) |
| community playlists | `src/community.rs`, `src/ui/community.rs` | [internals-community.md](internals-community.md) |
| Jam (client) | `src/jam/`, `src/ui/jam.rs` | [internals-jam.md](internals-jam.md) |
| Jam server, relay rooms | `jam-server/src/` | [internals-jam-server.md](internals-jam-server.md) |
| Discord presence | `src/jam/discord.rs` | [internals-discord.md](internals-discord.md) |
| phone link (set aside by its owner) | `src/link/`, `src/ui/phone.rs`, `src/ui/phone_tray.rs` | [internals-phone-link.md](internals-phone-link.md) |
| a page, a button, a key, a dialog | `src/ui/mod.rs`, `src/ui/views.rs`, `src/ui/paint.rs` | [ui.md](ui.md) |
| a setting, a file | `src/settings.rs`, `src/library.rs` | [data.md](data.md) |

## Other files

- [features.md](features.md): every feature with its file, limits and default.
- [architecture.md](architecture.md): start-up, threads, how results come back, tick, shutdown.
- [interfaces.md](interfaces.md): command line, window messages, every network address, environment variables, test socket.
- [recipes.md](recipes.md): add a setting, page, button, lyrics source, visualizer, Jam message, import service, text.
- [tests.md](tests.md): unit tests by subject, test socket, jam-server tests, what is not covered.
- [traps.md](traps.md): invariants and the reasons behind odd-looking code.
- `MAP.md` and `SYMBOLS.md` (generated): files and items with their lines.

## Worst traps

1. State that could not be read is never written over (`library::read_state`, `frozen`); keep that when adding a state file.
2. Songs inserted for display have `added = 0` and vanish at the next launch unless kept (liked, played, in a playlist, in the queue…).
3. The audio engine is the clock: lyrics, clips and crossfade visuals follow `Status`, never their own timers; prepare `Cmd::Next` with the id you will `Load`.
4. Every id from outside (Jam, community, file comments, phone) is validated before reaching yt-dlp, and yt-dlp gets `--` before URLs; tools are installed only when their checksum matches.
5. Wrong lyrics or a wrong music video are worse than none: keep the strict `judge` / `find_clip` rules.
