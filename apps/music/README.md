<p align="center"><img src="../../assets/brand/plume-music-256.png" width="96" alt="Plume Music logo"></p>

<h1 align="center">Plume Music</h1>

<p align="center"><b>Your music, YouTube Music's catalog and your playlists, in one light player.</b></p>

Plume Music plays the music files on your PC and any song of YouTube Music, imports your playlists from Spotify,
Apple Music, SoundCloud and YouTube by pasting their link, and shows the lyrics line by line as the song goes. It is a
native Windows app (Rust, Direct2D, WASAPI): about 8 MB, no account needed. Its own screens use no web view (a hidden one only
reads the page of a long Spotify playlist during an import).

- **Search** YouTube Music as you type (songs with their artist, album, length and cover), with suggestions, recent
  searches and your own library in the same results.
- **For you**, on the Search page before anything is typed: for the genres you listen to most, songs you do not have
  yet ("Because you listen to…"), and two to four mixes made for you each day (your favorites and new songs of a
  genre, and *Discoveries*), played like a playlist and kept as one with *Save to my playlists*. What you really
  listen to counts too: songs played often lately weigh more, and an artist whose songs you skip again and again a
  little less.
- **Recap** (in the sidebar): for this month, this year or all time, the time you listened, how many different songs
  and artists, your top 5 artists and songs (a click plays them), your top genres, the day and the hour you listen
  most and your longest streak of days. *Save as picture* makes a 1080 × 1920 card of it (PNG, in your Pictures
  folder by default) to share wherever you like; nothing is uploaded. It comes from your listening history, kept on
  this PC only (Settings: switch it off, or erase it). Below, a *listening calendar*: a square for each day of the
  year, brighter the more you listened; a click shows that day's songs and *Play this day* plays them again.
- **Import a playlist** from a link: Spotify (playlist, album, song), Apple Music (playlist, album, song), Deezer
  (playlist, album, song), SoundCloud (set, song), YouTube and YouTube Music playlists. Spotify and Apple Music songs are found on YouTube Music by their title,
  artist and length (100 songs in about 25 seconds; when a song exists only as its music video, that is used). A
  Spotify playlist comes whole, whatever its length. If its page cannot be read, the import says how many songs it
  got: select the songs in Spotify (Ctrl+A, Ctrl+C) and click *Paste copied songs* (150 songs in about 35 seconds).
- **Accounts** (in the sidebar): connect your own Spotify account and your liked songs, playlists, saved albums and
  followed artists join your library in the background, in their order; *Refresh*, or once a day if you want, only adds
  what is new. Spotify asks each person for their own Client ID (Premium needed; the page shows the steps) and to connect
  again every 180 days. ListenBrainz works with a name. For Apple Music, YouTube Music, Deezer and the others, drop
  the file the service gives you (or a CSV, an iTunes library, an M3U): you see what is in it and choose before
  anything comes in. The songs are played from YouTube Music, like the rest; those not found are listed.
- **Your songs on your phone** (*Settings > Phone*, off by default): the phone opens Plume Music in its browser
  after scanning a code (it works once, within 5 minutes, and the PC asks you to confirm), lists your songs and
  playlists and fetches the ones it wants from the PC, directly and encrypted, or sealed through the relay. It works,
  but it is not under active work.
- **Play** without waiting: a YouTube song usually starts in under a second, and the next one is fetched while the current one
  plays, so songs follow each other without a gap. Gapless playback (switched off: 2 seconds of silence between
  songs, as between the tracks of a CD; never with a crossfade, where the songs overlap), crossfade (up to 12 s),
  the same level for every song (YouTube's figure, ReplayGain, or measured on the PC), a 10-band equalizer with presets, shuffle, repeat, sleep timer.
- **Autoplay**: when the queue ends, similar songs follow (YouTube Music's radio of the last song). Every song also
  has its own *Song radio*.
- **When the connection drops**, the song waits and goes on where it was as soon as it is back; the queue does not run
  away. Opened again, Plume Music shows the song of last time at its place, and *Play* goes on from there.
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
- **Translated lyrics**: *Translate* under the lyrics (or in their … menu) shows each line's translation, smaller,
  under it, in the language of the interface; *Original* hides it. Only when clicked; kept for good, so the same
  lyrics are never sent twice. Lyrics already in that language are said so, without asking anyone. Free through
  MyMemory, without a key (about 5,000 characters a day for everyone on the same address: two or three songs), or
  with your own DeepL API key (DeepL API Free: 500,000 characters a month), pasted in the settings. Japanese and
  Chinese lyrics are recognized by their script when the interface is in that language.
- **Lyrics in Latin letters**: for lyrics in a script you may not read, *Latin letters* under them (or in their …
  menu) shows each line's reading, smaller, under it (above its translation when both are on), and stays on for the
  next songs. Worked out on the PC from each script's public rules, nothing is sent: Korean in Revised Romanization
  (with the sound changes between syllables that are certain: 같이 *gachi*, 신라 *silla*, 감사합니다 *gamsahamnida*),
  Japanese kana in Hepburn (small kana, long vowels *ō*, っ doubling the next consonant), Russian, Ukrainian,
  Bulgarian and Serbian Cyrillic in their usual systems (the language told from its letters), Greek (ELOT 743).
  Kanji cannot be read without a dictionary: they stay as they are, and a song mostly in kanji gets no button; は and
  へ are read *ha* and *he* even where they mean *wa* and *e*. Chinese (it would need a reading for every character)
  and Arabic (it does not write its vowels) are not read: no button for them. Only in the lyrics beside Now playing
  or the library, not over games nor on the Stage (where translations are not shown either).
- **Music video** behind Now playing (the *Music video* background): the artist's own music video, muted, kept in
  time with the song all along. Only the real one: the video's real title and channel are checked, and lyric videos,
  "audio" uploads, visualizers and reposts are refused; in doubt, no video.
- **Stage** (the *Stage* button of Now playing, or K): only the music video, and the line sung in the middle, its
  words arriving one by one in letters of clear glass that bend the video behind them; or one word at a time. A heavy
  bass shakes the letters: *Letters shake on the bass* in the settings (Off, Soft, Normal, Strong) says how easily and
  how far; never with *Reduce motion*. Esc goes back.
- **Your order**: drag a song of a playlist, or the selected ones together (Ctrl or Shift + click); the list scrolls near
  its edges. Alt + ↑ / ↓ from the keyboard, *Move to top* and *Move to bottom* in the menu, Ctrl + Z to undo. The queue
  that plays the playlist follows, without touching the song playing. A playlist imported again is completed: your order
  stays, the new songs go to the end.
- **Find and sort in a list**: every playlist, *Songs*, *Liked songs* and *Downloads* have a field that finds by title,
  artist or album (accents do not matter) and a sorting (or a press on a column's title), kept for each list; the
  playlist's own order never changes. A song taken out of a playlist or of the queue comes back with *Undo*. *Tempo*
  sorts from slow to fast and shows the beats per minute and the key of the songs already played.
- **Smart playlists** (*New playlist*, then *Smart playlist…*): up to five rules (artist, genre, liked, times played,
  last heard, year, length, tempo…), an order and a number of songs. The playlist fills itself from your library and
  follows it. Its rules can be changed, or dropped to keep it as an ordinary playlist.
- **The seek bar shows the song**: its quiet and loud parts, drawn on your PC from the file. Under the pointer, the time
  and the line sung then. Can be switched off in the settings.
- **Mini player** (Ctrl + M, the player bar, *Now playing*, the taskbar preview): a small window over the others, as a
  strip, a card with the line being sung, or a big cover. Pull an edge or press M to change its shape; it comes back
  where you left it.
- **Song details** (a song's menu, or Alt + Enter): format, sample rate, bit rate and size of the sound, volume
  correction and output, tempo and key (estimated on your PC), and your own numbers: plays, time listened, first and
  last time heard.
- **Now playing** in full window: the small cover of the player bar grows into it and goes back (a click on the cover,
  Esc). Lyrics or queue beside it when wanted. Behind it: the cover filling the window, with its colors drifting or not,
  an animated GIF (also possible behind the whole window), or a picture of the sound that plays (bars, circle, waves,
  particles, aurora, fluid, silk, soft spectrum, tide) in the colors of the cover, with its sensitivity and softness in the settings and a quick button at
  the top left. Apple Music's motion cover when the album has one.
- **Download** a song, an album or a whole playlist to your music folder: M4A as YouTube serves it (no loss) or MP3
  320 kbps, with title, artist, album and cover written in. Only download music you have the right to keep.
- **Your library**: songs, albums, artists, liked songs, downloads, playlists (create, rename, delete, add from any
  menu). The Music folder is scanned (MP3, M4A/AAC, ALAC, FLAC, Ogg Vorbis, Opus, WAV, AIFF) and followed: a
  song added, renamed or deleted there shows by itself. Add other folders in the settings.
- **Edit song info**: title, artist, album, year, track number and cover, of one song or of several at once, written in
  the file itself. The change is made on a copy, checked (the sound must be exactly the same), and only then takes the
  file's place; if anything goes wrong, the file stays as it was.
- **Playlist files**: open an M3U8 (or M3U) list, or save any playlist as one, for another player.
- **Jam**: listen with friends. Start one, send the link (Discord or anywhere): everyone hears the same songs at the
  same moment, each from their own Plume Music, or from its web page for those who have no Windows PC. No sound goes
  from one device to another. The host can keep the control,
  lock the Jam, remove someone or end it; when a song exists only on one PC, the others wait for the next one rather
  than hear a wrong one. Leaving gives you back your own queue, where it was.
- **Windows**: the song and its cover in Windows' media overlay, the keyboard's media keys, even in the background,
  and previous, play or pause and next under the window's preview in the taskbar.
- **Discord**: the song, its artist and its cover on your Discord profile, with a *Listen on Plume Music* button, and
  *Join the Jam* while you are in one. On unless you switch it off in the settings; nothing is sent without the
  Discord app running on the PC.
- **Settings**: theme (system, dark, light), accent color (from the cover or fixed), backgrounds, animations, lyrics
  size, playback, equalizer, download format and folder, music folders, cache size, language (the one chosen in Plume
  Suite, or any of Plume's languages, each by its own name, from a menu).

YouTube is asked for its sounds directly. When that does not work, and for SoundCloud, they are fetched by
[yt-dlp](https://github.com/yt-dlp/yt-dlp), downloaded by itself at the
first launch (its folder build, which starts faster, in `%LOCALAPPDATA%\Plume\tools\yt-dlp_win`, checked against the
release's SHA-256 and renewed when a new one is out, looked for every week); FFmpeg is only needed for animated covers
(on by default), MP3 downloads and songs sent to a phone. Installed from Plume Suite, the app gets both right after
its install (Plume Suite runs `plume-music.exe --install-tools`, the app's own downloads and checks; about 145 MB; on a
metered connection only after a second click; an install by PlumeSetup.exe, winget or an update downloads nothing).
What is already in the tools folder is reused, and two programs never fetch the same tool at once (a lock in that
folder, freed by Windows even after a crash). Exit codes of `--install-tools`: 0 there, 2 connection, 3 not the
expected file, 4 disk, 10 missing (`--check`).

## Keyboard

| Keys | |
|---|---|
| Space | play / pause |
| Ctrl + → / ← | next / previous |
| Shift + → / ← | 10 s forward / back |
| Ctrl + ↑ / ↓ | volume |
| Ctrl + F | search |
| Ctrl + Shift + F | find in the list on screen |
| ↑ / ↓, Shift + ↑ / ↓, Ctrl + A | select songs |
| Enter | play the selected song |
| Alt + ↑ / ↓ | move the selected songs in their playlist |
| Alt + Enter | details of the selected song, or of the one playing |
| Ctrl + M | the mini player, and back |
| Ctrl + Z | undo the last move, or put back the songs taken out |
| Ctrl + L | lyrics |
| Ctrl + S / Ctrl + R | shuffle / repeat |
| Ctrl + I | import a playlist |
| Ctrl + N | new playlist |
| L | like the song playing |
| F11 | now playing, full window |
| K | the stage (in now playing) |
| Ctrl + K | search |
| Alt + ← / → | back / forward |
| Tab | the queue (then ↑ / ↓, Delete, Alt + ↑ / ↓), then every control of the window |
| Shift + F10, menu key | the menu of the selected song |
| Esc | close, leave the stage or full window, go back from now playing |
| Ctrl + Shift + L | lyrics over games (from anywhere) |

## What goes online

- YouTube Music's search, suggestions and radio (`music.youtube.com`), and the sound, its loudness and the
  music video from YouTube itself (`www.youtube.com`, `googlevideo.com`), or through yt-dlp when that does not work.
  YouTube gives an anonymous visitor number for that; it is kept on the PC for 5 hours at most, then replaced. For a
  music video: its title and channel too (`youtube.com/oembed`).
- When a song cannot be fetched: a small question to its service (`music.youtube.com` or `soundcloud.com`), again every
  5 seconds, to know when the connection is back.
- The public page of a playlist you import (`open.spotify.com`: its embed page, its public page, and for a long
  playlist that page shown in a hidden page; `music.apple.com`; Deezer's public API `api.deezer.com`; SoundCloud and
  YouTube through yt-dlp).
- Only if you connect Spotify: the sign-in page opens in your browser (`accounts.spotify.com`), and Plume Music reads
  your liked songs, playlists, saved albums and followed artists from `api.spotify.com`, when you click *Refresh* or
  once a day if you switched that on. It never writes there and never sees your password.
- Only if you give a ListenBrainz name: your loved songs and playlists from `api.listenbrainz.org`. What you play is
  sent there (title, artist, album, length, time) only if you add your token and switch *Send what I listen to* on.
- The songs brought from an account or a file are looked for on YouTube Music, by title and artist. The files
  themselves are read on the PC only. Buttons of the *Accounts* page open the services' own pages in your browser
  (`developer.spotify.com`, `www.spotify.com`, `listenbrainz.org`, `privacy.apple.com`, `takeout.google.com`,
  `www.deezer.com`).
- Lyrics: `lrclib.net`, then YouTube Music, then the captions of the video on YouTube (no key, no account). Word times: YouTube's automatic captions of the song's video or of another upload of it, while lyrics are on screen. Covers: the address given by YouTube Music, Spotify, Apple, Deezer or SoundCloud, and `i.ytimg.com` for videos. A
  music video is checked on `www.youtube.com` (its title and channel, and whether YouTube verified the channel).
- yt-dlp itself: `github.com/yt-dlp/yt-dlp` releases, right after the app is installed from Plume Suite (else at the
  first launch), and when a new one is out; looked for at once, at most every 6 hours, when YouTube refuses every way.
- QuickJS-NG, a small JavaScript runtime (2 MB) that yt-dlp needs for its last way of asking YouTube: its GitHub release
  (`github.com/quickjs-ng/quickjs`), pinned to one version and its SHA-256, once, after yt-dlp or at launch.
- FFmpeg: gyan.dev's FFmpeg 9.1 build, pinned to its GitHub release address and SHA-256 (the same as Plume Convert),
  right after the app is installed from Plume Suite, or when you turn on something that needs it. An older one
  already in the tools folder is replaced by it at launch, never on a connection paid by the amount.
- Discord (when on): the song's title, artist and cover address go to the Discord app on this PC, through its local pipe; Discord shows them on your profile and fetches the cover itself.
- Animated covers (when on): the iTunes search API and the album's Apple Music page.
- Translated lyrics, only when you click *Translate* and the translation is not kept yet: the lines of the song's
  lyrics (each different line once) go to MyMemory (`api.mymemory.translated.net`, which keeps what it is sent), or
  to DeepL (`api-free.deepl.com` or `api.deepl.com`) with your key when you added one.
- Community playlists: the list the Plume team publishes (`plumeweb.netlify.app/community/playlists.json`, read at
  most every 6 hours), and, only when you click *Send* in *Share on Plume Music*, the playlist shown in that dialog to
  `plumeweb.netlify.app/api/playlist`.
- Suggestions for you (when on, the default): the titles and artists of the songs of your playlists go to Apple's search (`itunes.apple.com`) to learn their genre, and YouTube Music gives the songs (the radio of a few of your songs, once a day).

- In a Jam only: the Jam server (`jam-server/`, a Cloudflare Worker): the name you typed, the queue and the position.
  It keeps nothing after the Jam and never stores names.
- With *Settings > Phone* on only: the same server, in a link room of its own. It passes the first messages that let
  your phone and your PC find each other (and Cloudflare's STUN server tells each its public address); the songs then
  go directly between the two, encrypted. When there is no direct path, the songs pass through the server sealed with
  a key only your phone and your PC hold: it sees the two addresses and how many bytes pass (300 MB a day at most for
  a PC), never a title or a sound. Each linked phone has its own key, kept on the PC protected by Windows (DPAPI);
  *Remove* forgets it.

Lyrics in Latin letters are worked out on the PC: nothing goes online for them.

Nothing else: no Plume account, no statistics. The library, settings, cache, lyrics and their translations stay in `%LOCALAPPDATA%\Plume\Music`.
The listening history (`history.tsv` there: when each song started, how many seconds were heard, its title and
artist; the last 100,000 songs) never leaves the PC (ListenBrainz, if you switched it on, gets each song as it is played): it is read only for the Recap and for *For you*, and the
Recap's picture is made on the PC. Switch it off or erase it in the settings, under *Listening history*.

## Layout

```
src/audio.rs      the engine: a decoding thread per song (Symphonia), resampling (Rubato), crossfade, gapless, EQ
src/wasapi.rs     the sound card (WASAPI, shared mode, event driven)
src/yt.rs         YouTube Music search and radio, matching, fetching (yt-dlp), downloads and tags
src/direct.rs     YouTube asked directly: a song's address, loudness and captions
src/loud.rs       how loud a song is (BS.1770), and the correction to the common level
src/import.rs     playlist links: Spotify, Apple Music, SoundCloud, YouTube
src/accounts/     Spotify and ListenBrainz accounts, the files the services give, the songs looked for in the background
src/lyrics.rs     lyrics: what is kept per song, .lrc files, LRC parsing, when to look again
src/lyrics/       names.rs (is it the same song?), lrclib.rs, youtube.rs (YouTube Music and captions), tags.rs (word times in a file), heard.rs and timing.rs (word times from automatic captions)
src/translate.rs  translated lyrics: MyMemory (no key) or DeepL (your key), lines into requests and back, kept per lyrics
src/romanize.rs   lyrics in Latin letters: Korean, Japanese kana, Cyrillic, Greek, on the PC
src/order.rs      the order of a playlist: moving, undoing, the queue that follows, importing again
src/viz.rs        what the visualizer hears: a lock-free tap of the sound, the spectrum, the beats
src/art.rs        covers, their colors, Apple motion covers (FFmpeg), animated GIFs (WIC)
src/library.rs    songs, playlists, likes, play counts, folder scan (lofty)
src/watch.rs      the music folders followed as they change
src/tags.rs       what a file says of itself, changed on a copy that is checked (files.rs: how files are written)
src/m3u.rs        playlist files (M3U8) read and written
src/opus.rs       Opus, decoded by Windows; header.rs checks the numbers of a file before it is opened
src/history.rs    the listening history: one line per song heard (history.tsv), damaged lines skipped, bounded
src/recap.rs      the Recap's numbers: totals, top artists, songs and genres, busiest day and hour, streak (local time)
src/taste.rs      "For you": the genres of your songs (Apple's search), your top genres (weighed by what you really
                  listen to), the rows and mixes made from them
src/smtc.rs       Windows' media overlay and media keys
src/taskbar.rs    the buttons under the window's preview in the taskbar
src/jam/          the Jam: protocol, clock, what the player must do, the link to its server, Discord
src/ui/           the window: sidebar, pages, player bar, settings; now.rs (now playing and its transition),
                  viz.rs (the backgrounds that follow the music), lyrics.rs, order.rs (selection and drag), anim.rs,
                  stage.rs (the stage: the video and the words in glass), recap.rs (the Recap page and the
                  seconds heard), recap_card.rs (the picture to share, drawn offscreen and saved as PNG)
```

## Tests

```
cargo test -p plume-music                      # offline tests
cargo test -p plume-music -- --ignored         # also the network: YouTube Music, Spotify, Apple, LRCLIB
cargo build --profile fast -p plume-music --features test-hook
```

The test build answers JSON commands on 127.0.0.1 when `PLUME_MUSIC_TEST_PORT` is set (`state`, `click`, `search`,
`import`, `play_result`, `set`, `mouse`, `order`, `spectrum`, `frames`, `recap`…) and never makes a sound. `PLUME_MUSIC_DIR` gives
it its own library; `PLUME_MUSIC_LRCLIB` and `PLUME_MUSIC_YTM` another lyrics server; `PLUME_MUSIC_MYMEMORY` and `PLUME_MUSIC_DEEPL` another translation server;
`PLUME_MUSIC_ITUNES` another Apple search (genres of "For you") and `PLUME_MUSIC_TASTE_MS` the time between two
genre questions.
