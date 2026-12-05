<p align="center"><img src="../../assets/brand/plume-music-256.png" width="96" alt="Plume Music logo"></p>

<h1 align="center">Plume Music</h1>

<p align="center"><b>Your music, YouTube Music's catalog and your playlists, in one light player.</b></p>

Plume Music plays the music files on your PC and any song of YouTube Music, imports your playlists from Spotify,
Apple Music, SoundCloud and YouTube by pasting their link, and shows the lyrics line by line as the song goes. It is a
native Windows app (Rust, Direct2D, WASAPI): 5 MB, no web view, no account.

- **Search** YouTube Music as you type (songs with their artist, album, length and cover), with suggestions, recent
  searches and your own library in the same results.
- **Import a playlist** from a link: Spotify (playlist, album, song), Apple Music (playlist, album), SoundCloud (set,
  song), YouTube and YouTube Music playlists. Spotify and Apple Music songs are found on YouTube Music by their title,
  artist and length (100 songs in about 25 seconds; when a song exists only as its music video, that is used). A shared
  Spotify link shows its first 100 songs only: for a whole playlist, select its songs in Spotify (Ctrl+A, Ctrl+C) and
  click *Paste copied songs* (150 songs in about 35 seconds).
- **Play** without waiting: a YouTube song starts in about 3 seconds, and the next one is fetched while the current one
  plays, so songs follow each other without a gap. Gapless playback, crossfade (up to 12 s), volume normalization
  (ReplayGain), a 10-band equalizer with presets, shuffle, repeat, sleep timer.
- **Autoplay**: when the queue ends, similar songs follow (YouTube Music's radio of the last song). Every song also
  has its own *Song radio*.
- **Synced lyrics** (a .lrc file next to the song, the song's own tag, LRCLIB, YouTube Music's lyrics, the captions people
  wrote for the video): the line sung lights up and scrolls, in a side panel or in full screen; click a line to jump to
  it. The source is always shown. *Other lyrics…* lists everything found for the song, a .lrc file can be imported, the
  timing can be moved a little earlier or later, and all of it is kept per song. A song without lyrics is looked up again
  after a day, then a week, then every month, or at once with *Search again*; another band's, another song's or another
  recording's lyrics are never shown by themselves.
- **Word by word**: the line sung fills word by word. Each word's time comes from the lyrics file when it has them
  (enhanced LRC), else from YouTube's automatic captions of the same recording, used only as times for the words of the
  lyrics (never shown; looked for once per song, while the lyrics are on screen); else the words are spread over their
  line.
- **Stage** (the *Stage* button of Now playing, or K): only the music video, and the line sung in the middle, its
  words arriving one by one in letters of clear glass that bend the video behind them; or one word at a time. Esc goes
  back.
- **Your order**: drag a song of a playlist, or the selected ones together (Ctrl or Shift + click); the list scrolls near
  its edges. Alt + ↑ / ↓ from the keyboard, *Move to top* and *Move to bottom* in the menu, Ctrl + Z to undo. The queue
  that plays the playlist follows, without touching the song playing. A playlist imported again is completed: your order
  stays, the new songs go to the end.
- **Now playing** in full window: the small cover of the player bar grows into it and goes back (a click on the cover,
  Esc). Lyrics or queue beside it when wanted. Behind it: the cover filling the window, with its colors drifting or not,
  an animated GIF (also possible behind the whole window), or a picture of the sound that plays (bars, circle, waves,
  particles, aurora) in the colors of the cover, with its sensitivity and softness in the settings and a quick button at
  the top left. Apple Music's motion cover when the album has one.
- **Download** a song, an album or a whole playlist to your music folder: M4A as YouTube serves it (no loss) or MP3
  320 kbps, with title, artist, album and cover written in. Only download music you have the right to keep.
- **Your library**: songs, albums, artists, liked songs, downloads, playlists (create, rename, delete, add from any
  menu). The Music folder is scanned (MP3, M4A/AAC, ALAC, FLAC, Ogg Vorbis, WAV); add other folders in the settings.
- **Jam**: listen with friends. Start one, send the link (Discord or anywhere): everyone hears the same songs at the
  same moment, each from their own Plume Music. No sound goes from one PC to another. The host can keep the control,
  lock the Jam, remove someone or end it; when a song exists only on one PC, the others wait for the next one rather
  than hear a wrong one. Leaving gives you back your own queue, where it was.
- **Windows**: the song and its cover in Windows' media overlay, the keyboard's media keys, even in the background,
  and previous, play or pause and next under the window's preview in the taskbar.
- **Discord**: the song, its artist and its cover on your Discord profile, with a *Listen on Plume Music* button, and
  *Join the Jam* while you are in one. On unless you switch it off in the settings; nothing is sent without the
  Discord app running on the PC.
- **Settings**: theme (system, dark, light), accent color (from the cover or fixed), backgrounds, animations, lyrics
  size, playback, equalizer, download format and folder, music folders, cache size, language (English, French).

YouTube and SoundCloud sounds are fetched by [yt-dlp](https://github.com/yt-dlp/yt-dlp), downloaded by itself at the
first launch (its folder build, which starts faster, in `%LOCALAPPDATA%\Plume	ools\yt-dlp_win`, checked against the
release's SHA-256 and renewed when a new one is out, looked for every week); FFmpeg is only needed for animated covers
and MP3 downloads.

## Keyboard

| Keys | |
|---|---|
| Space | play / pause |
| Ctrl + → / ← | next / previous |
| Shift + → / ← | 10 s forward / back |
| Ctrl + ↑ / ↓ | volume |
| Ctrl + F | search |
| ↑ / ↓, Shift + ↑ / ↓, Ctrl + A | select songs |
| Enter | play the selected song |
| Alt + ↑ / ↓ | move the selected songs in their playlist |
| Ctrl + Z | undo the last move |
| Ctrl + L | lyrics |
| Ctrl + S / Ctrl + R | shuffle / repeat |
| Ctrl + I | import a playlist |
| Ctrl + N | new playlist |
| L | like the song playing |
| F11 | now playing, full window |
| K | the stage (in now playing) |

## What goes online

- YouTube Music's search, suggestions and radio (`music.youtube.com`), and the sound through yt-dlp.
- The public page of a playlist you import (Spotify's embed page, Apple Music, SoundCloud).
- Lyrics: `lrclib.net`, then YouTube Music, then the captions of the video through yt-dlp (no key, no account). Word times: YouTube's automatic captions of the song's video or of another upload of it, through yt-dlp, while lyrics are on screen. Covers: the address given by YouTube Music, Spotify or Apple.
- yt-dlp itself: `github.com/yt-dlp/yt-dlp` releases, at the first launch and when a new one is out.
- Discord (when on): the song's title, artist and cover address go to the Discord app on this PC, through its local pipe; Discord shows them on your profile and fetches the cover itself.
- Animated covers (when on): the iTunes search API and the album's Apple Music page.

- In a Jam only: the Jam server (`jam-server/`, a Cloudflare Worker): the name you typed, the queue and the position.
  It keeps nothing after the Jam and never stores names.

Nothing else: no account, no statistics. The library, settings, cache and lyrics stay in `%LOCALAPPDATA%\Plume\Music`.

## Layout

```
src/audio.rs      the engine: a decoding thread per song (Symphonia), resampling (Rubato), crossfade, gapless, EQ
src/wasapi.rs     the sound card (WASAPI, shared mode, event driven)
src/yt.rs         YouTube Music search and radio, matching, fetching (yt-dlp), downloads and tags
src/import.rs     playlist links: Spotify, Apple Music, SoundCloud, YouTube
src/lyrics.rs     lyrics: what is kept per song, .lrc files, LRC parsing, when to look again
src/lyrics/       names.rs (is it the same song?), lrclib.rs, youtube.rs (YouTube Music and captions), tags.rs (word
                  times in a file), heard.rs and timing.rs (word times from automatic captions)
src/order.rs      the order of a playlist: moving, undoing, the queue that follows, importing again
src/viz.rs        what the visualizer hears: a lock-free tap of the sound, the spectrum, the beats
src/art.rs        covers, their colors, Apple motion covers (FFmpeg), animated GIFs (WIC)
src/library.rs    songs, playlists, likes, play counts, folder scan (lofty)
src/smtc.rs       Windows' media overlay and media keys
src/taskbar.rs    the buttons under the window's preview in the taskbar
src/jam/          the Jam: protocol, clock, what the player must do, the link to its server, Discord
src/ui/           the window: sidebar, pages, player bar, settings; now.rs (now playing and its transition),
                  viz.rs (the backgrounds that follow the music), lyrics.rs, order.rs (selection and drag), anim.rs,
                  stage.rs (the stage: the video and the words in glass)
```

## Tests

```
cargo test -p plume-music                      # offline tests
cargo test -p plume-music -- --ignored         # also the network: YouTube Music, Spotify, Apple, LRCLIB
cargo build --profile fast -p plume-music --features test-hook
```

The test build answers JSON commands on 127.0.0.1 when `PLUME_MUSIC_TEST_PORT` is set (`state`, `click`, `search`,
`import`, `play_result`, `set`, `mouse`, `order`, `spectrum`, `frames`…) and never makes a sound. `PLUME_MUSIC_DIR` gives
it its own library; `PLUME_MUSIC_LRCLIB` and `PLUME_MUSIC_YTM` another lyrics server.
