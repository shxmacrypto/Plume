# music: command line, messages, network addresses, environment, test hook

Read this when you need how Plume Music is started or talked to, every address it contacts and why, every environment variable and cargo feature, or the test-hook commands.

## Command line (`main.rs`)

| Arguments | Effect |
|---|---|
| `plume-music.exe [files…]` | the window; given audio files are read (`library::read_file`), added and played; files whose copies were started within 1.5 s of each other join the same queue in the order of their names. A `.m3u8` / `.m3u` is imported as a playlist |
| `plume-music.exe plume-music://jam/<code>` (or the server's `https://…/j/<code>`) | the window asks to join that Jam (`App::jam_opened` → confirmation); nothing else of the line counts |
| `--register-defaults` / `--unregister-defaults` | `plume_defaults::switch(&MUSIC, …)`: default app for mp3 m4a aac flac ogg oga opus wav alac aiff aif aifc (ProgId `PlumeMusic.Audio`) and the `plume-music:` scheme (`"<exe>" "%1"`); exits with its code |
| `--install-tools [--check] [--hub]` | `yt::command`: yt-dlp and FFmpeg without a window; exit codes from `plume_update::tools` (README: 0 there, 2 connection, 3 not the expected file, 4 disk, 10 missing with `--check`) |

Single instance: if a window marked `PlumeMusicWindow` (`MARK`) exists, the quoted arguments are sent to it (`Window::send_text`) and the new process exits; the existing window comes forward and handles `Event::Opened` like a command line. Copies started at the same moment (Explorer starts one per selected file) wait up to 10 s for the first one's window (mutex `<mark>Starting`). Skipped when `PLUME_MUSIC_TEST_PORT` is set, unless the test gives its own mark (`PLUME_MUSIC_MARK`).

## Window messages and hooks

- `TaskbarButtonCreated` (registered message) → taskbar buttons (re)added; `WM_SETTINGCHANGE`, `WM_DPICHANGED` → icons redrawn; `WM_COMMAND` with `THBN_CLICKED` and ids 0x5001–0x5003 → previous / play-pause / next.
- `WM_TRAY` = `WM_APP + 0x3a1` → tray icon of the phone link (`phone_tray::hook`, menu ids 1 open, 2 stop serving, 3 quit).
- Global hotkey Ctrl+Shift+L (`RegisterHotKey` id 0x504c) → lyrics over games.
- `SystemMediaTransportControls` button events → play, pause, next, previous.
- Window timers: `TICK` = 1 (250 ms; 2000 ms hidden in the tray), `ANIM` = 2, `TYPED` = 3 (search debounce), `JAM` = 4, overlay `TIMER` = 5.
- Discord: local named pipe `\\.\pipe\discord-ipc-0…9` ([internals-discord.md](internals-discord.md)).

## Network: every address

| Address | When | Module |
|---|---|---|
| `https://music.youtube.com/youtubei/v1/{search, next, browse, music/get_search_suggestions}` | search, suggestions, radio, artist/album pages, lyrics, clip candidates | `yt.rs`, `artist.rs`, `lyrics/youtube.rs` |
| `https://www.youtube.com/sw.js_data`, `https://www.youtube.com/youtubei/v1/{player, search}`, `…/videoplayback`, `…/api/timedtext` | an anonymous visitor id, then a song's address, loudness and captions, and its bytes | `direct.rs` |
| `https://www.youtube.com/oembed?…` | real title/channel of a clip candidate | `yt::clip_real` |
| `https://www.youtube.com/youtubei/v1/next` (client `WEB`) | is a clip's channel verified | `yt::channel_verified` |
| `https://music.youtube.com/generate_204`, `https://soundcloud.com/robots.txt` | a song of that service could not be had: is the network there? (then every 5 s until it is) | `yt::reachable` |
| YouTube (when the direct way fails) and SoundCloud media through yt-dlp | sound, videos, captions, playlists | `yt.rs`, `lyrics/timing.rs` |
| `https://i.ytimg.com/vi/<id>/…` | thumbnails of community/YouTube-list songs | `community.rs`, `yt::list_entries` |
| cover URLs given by YouTube Music, Spotify, Apple, Deezer, SoundCloud | covers | `art::fetch` |
| `https://itunes.apple.com/search` | covers (`itunes_cover`), genres ("For you"), animated covers; album pages on `music.apple.com` and HLS video for motion covers (FFmpeg) | `yt.rs`, `taste.rs`, `art.rs` |
| `https://lrclib.net/api/{get,search}` | lyrics | `lyrics/lrclib.rs` |
| `https://api.mymemory.translated.net/get`, `https://api-free.deepl.com` / `https://api.deepl.com` `/v2/translate` | only on "Translate" | `translate.rs` |
| `https://open.spotify.com/embed/…`, `https://open.spotify.com/<kind>/<id>`, Apple Music pages, `https://api.deezer.com/…`, Deezer pages, SoundCloud/YouTube through yt-dlp | imports | `import.rs`, `webpage.rs` |
| `https://accounts.spotify.com/authorize` (in the browser), `…/api/token`; `https://api.spotify.com/v1/me/{tracks, playlists, albums, following}`, `…/v1/playlists/<id>/items` | the person's own Spotify account: only after "Connect Spotify", then on "Refresh" or once a day when switched on | `accounts/spotify.rs`, `accounts/oauth.rs` |
| `https://api.listenbrainz.org/1/…` | loved songs and playlists of the name given; `submit-listens` only when "Send what I listen to" is on | `accounts/listenbrainz.rs` |
| `developer.spotify.com/dashboard`, `www.spotify.com/account/privacy`, `listenbrainz.org/settings`, `privacy.apple.com`, `takeout.google.com`, `www.deezer.com/account` | opened in the person's browser by a button of the page "Accounts" | `ui/accounts.rs` |
| `https://github.com/yt-dlp/yt-dlp/releases/latest/download/{yt-dlp_win.zip, yt-dlp.exe, SHA2-256SUMS}` | tools at first launch / weekly | `yt.rs` |
| `https://github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.zip` | FFmpeg when needed, or in place of an older one | `yt.rs` |
| `https://github.com/quickjs-ng/quickjs/releases/download/v0.19.0/qjs-windows-x86_64.exe` | QuickJS-NG for yt-dlp, once | `plume_update::tools` |
| Jam server `jam::SERVER` (`/new`, `/ws`, `/j/<code>`) | Jams | `jam/link.rs` |
| same server `/link/pc` | phone link (Settings > Phone on) | `link/relay.rs` |
| `stun.cloudflare.com:3478` (UDP) | phone link direct path | `link/rtc.rs` |
| Plume website `/community/playlists.json`, `/api/playlist` | community list (every 6 h), share (on Send) | `community.rs` |

All HTTP goes through WinINet (`net.rs`, Windows proxy, no cookies) except the WebSockets (tungstenite with Windows TLS) and the hidden WebView2 page. User agents: a desktop browser string for most; `PlumeMusic/<v> (Windows)` for Spotify's server-rendered page; `PlumeMusic/<v> (community)`; `Plume-Music/<v>` for translation services; `Lrclib-Client: Plume Music` header.

## Environment variables

Test-hook builds only unless said otherwise.

| Variable | Effect |
|---|---|
| `PLUME_MUSIC_DIR` | data folder (all builds) |
| `PLUME_TOOLS_DIR` | tools folder (all builds) |
| `PLUME_MUSIC_TEST_PORT` | test socket port; also: no sound, no single-instance forwarding, no real Discord, no real services unless their variable is set (several of those checks exist in all builds, the socket only in test-hook builds) |
| `PLUME_MUSIC_NOACTIVATE` | window not activated at start (all builds) |
| `PLUME_MUSIC_MARK` | the window's mark: a test of several copies never meets the person's window |
| `PLUME_MUSIC_AUTO_TOOLS` | a test window also fetches yt-dlp by itself |
| `PLUME_MUSIC_YOUTUBE` | YouTube base URL of `direct.rs` (without it a test window never asks YouTube directly) |
| `PLUME_MUSIC_YTM` | YouTube Music base URL (also thumbnails, clip checks trust it) |
| `PLUME_MUSIC_LRCLIB`, `PLUME_MUSIC_ITUNES`, `PLUME_MUSIC_SPOTIFY`, `PLUME_MUSIC_DEEZER`, `PLUME_MUSIC_APPLE`, `PLUME_MUSIC_MYMEMORY`, `PLUME_MUSIC_DEEPL`, `PLUME_MUSIC_COMMUNITY` (loopback only) | fake servers |
| `PLUME_MUSIC_SPOTIFY_ACCOUNTS`, `PLUME_MUSIC_SPOTIFY_API`, `PLUME_MUSIC_LISTENBRAINZ` | the account services of the page "Accounts" (without them a test window asks a closed port) |
| `PLUME_ACCOUNT_URL`, `PLUME_ACCOUNT_KEY` | **read when the program is built**: the Plume account's server and its publishable key; without both there is no account ([internals-account.md](internals-account.md)) |
| `PLUME_ACCOUNT_TEST_URL`, `PLUME_ACCOUNT_TEST_KEY` | the false account server of a test build (127.0.0.1 only) |
| `PLUME_MUSIC_SIGN_LIMIT` | seconds the browser may take to answer a sign-in |
| `PLUME_MUSIC_JAM_SERVER` | Jam/relay server (also a build-time variable for the default) |
| `PLUME_MUSIC_DISCORD_APP_ID` | build-time Discord application id |
| `PLUME_MUSIC_DISCORD_PIPE` | a fake Discord pipe (name must not contain `discord-ipc`) |
| `PLUME_MUSIC_PHONE_APP` | phone web app address |
| `PLUME_MUSIC_LINK_LOOPBACK` | phone link stays on 127.0.0.1, no STUN |
| `PLUME_MUSIC_SLEEP_MIN` | pretended Windows sleep minutes |
| `PLUME_MUSIC_YTDLP_URL`, `PLUME_TEST_FFMPEG_URL` + `PLUME_TEST_FFMPEG_SHA256`, `PLUME_TEST_QUICKJS_URL` + `PLUME_TEST_QUICKJS_SHA256` | tool download servers |
| `PLUME_MUSIC_NO_AHEAD`, `PLUME_MUSIC_DIRECT_BROKEN` | direct-address shortcut off / broken |
| `PLUME_MUSIC_FAKE_OUTPUTS`, `PLUME_MUSIC_FAKE_BT` | pretended "Play on" outputs and Bluetooth answers |
| `PLUME_MUSIC_TASTE_MS` | gap between genre questions |
| `PLUME_MUSIC_WEBVIEW2_LOADER`, `PLUME_MUSIC_PAGE_DEBUG` | WebView2 loader path; page reader debug dump |
| `PLUME_MUSIC_CLIP_LOG` | music video diagnostic log file (all builds) |
| `PLUME_MUSIC_RESAMPLE_OUT`, `PLUME_KARAOKE_EVAL`, `PLUME_LYRICS_LIST`, `PLUME_CLIP_SURVEY*`, `PLUME_CLIP_AUDIT` | ignored measurement tests |

## Cargo features

`test-hook` (enables `plume-ui/test-hook` and `src/test_hook.rs`): never in a published build.

## Test socket (`src/test_hook.rs`)

JSON per line on `127.0.0.1:<PLUME_MUSIC_TEST_PORT>`, one answer per line. Commands (from the module comment and the dispatcher): `state`, `hits`, `laid`, `click {id}`, `rclick {id}`, `type {text}`, `key {vk}`, `set {key, value}`, `import {link}`, `search {q}`, `play_result {i}`, `mouse {do, x, y, ctrl, shift}`, `pick {rows}`, `order {id}`, `spectrum`, `now_at {p}`, `frames`, `jam`, `phone {do}` (on, off, pair, close, yes, no, remove), `open {text}`, `track {key}`, `accounts {drop: [paths], open_page, forget_opened}` (answers with the state of the page "Accounts"; `opened`: the addresses a click would have opened), `others`, `wheel {x, y, dy}`, `scroll_frames`, `latin`, `homemix {shift}`, `community {refresh}`, `xf {log, clear}`, `outputs {set, default, bt}`, `ma`, `media {button}`, `recap {period, reload, card}`, `foryou`, `go {view}` (home, accounts, search, songs, albums, artists, liked, downloads, settings, recap, `artist:…`, `release:…`, `made:…`, `playlist:…`), `now {open}`, `playlist`, `seek`, `menu`, `queue_change`, `scroll`, `stage`, `overlay {on, edit, rect, save, look, fail}` (`look`: without drawing; `images`: how many were drawn), `thumb`, `tools`, `translation`, `cover_check`, `win_reduce`, `repaint`, `picture {save}` (the next image as the graphics card drew it, raw BGRX; then its size), `wave`, `mini {on, click, key, size, save}`. `recap {calendar: {day}}` answers with the listening calendar; `state` holds the open dialogs `smart` and `song`. (`media {button}` takes play, pause, next, previous.) Hit ids are the `Debug` names of `Hit` (for example `Nav(Songs)`, `Row(0)`).
