# music: tests

Read this when you add or run tests for Plume Music or its Jam server, or need to know what is not covered.

## Commands

```powershell
cargo test -p plume-music                          # offline unit tests (no sound, no network)
cargo test -p plume-music -- --ignored             # also network and measurement tests (YouTube Music, Spotify, Apple, LRCLIB…)
cargo build --profile fast -p plume-music --features test-hook   # a build the test socket can drive
cd apps/music/jam-server; npm test                 # invite page, then jam and link tests against local wrangler dev
```

Unit tests write only under `%TEMP%` (`plume-next\music\…`, folders named `plume-music-test…`, `plume-link-store-…`, `plume-music-history-…`) or a test folder given to the code (`lyrics::TEST_DIR`, `cache::run(dir…)`, `History::load_from(path…)`, `Settings::load_from`). They never touch the person's data folder.

## Unit tests by subject (count of `#[test]`, ignored in brackets)

| Subject | Files (tests) |
|---|---|
| The person's files | `tags.rs` 4 (every format: fields, cover, sound unchanged, other tags kept, held or read-only files left alone; samples made by FFmpeg in `src/testdata/`), `files.rs` 4 (a change cut in the middle), `watch.rs` 3, `ui/folders.rs` 2 (what the watch tells), `there.rs` 2 (a share that is away), `m3u.rs` 3, `header.rs` 5 (broken tables, descriptions and codebooks refused, unusual files let through), `ui/wait.rs` 2, `ui/tags.rs` 1 |
| Audio, EQ, visualizer, outputs | `audio.rs` 12 (3 ignored: resampling speed, decoding while downloading needs a sample file, `the_output_rests` needs a sound card and the `test-hook` feature, silent), `eq.rs` 7 (flat is identity, curve through sliders, never clips, headroom, glide), `viz.rs` 8, `devices.rs` 5 (1), `wasapi.rs` none |
| YouTube Music, yt-dlp, tools | `yt.rs` 28 (5: folder build from the release, clip survey, live search, clip audit, real yt-dlp): direct addresses, listings, the ways of yt-dlp (`way_tests` 3), matching, versions, official clips only, verified channels, clip memo and sync, FFmpeg pin check, yt-dlp kept only when its release lists it (local server). `net.rs` 2, `zip.rs` 1, `mp4.rs` 3 |
| YouTube asked directly, loudness | `direct.rs` 9 (1: real YouTube), `yt.rs` `direct_tests` 5 (local server: refused then another visitor at the same byte, refused everywhere, cut line, stopped, manners), `loud.rs` 4 (1: files; EBU reference tones) |
| Cache, library, settings, order | `cache.rs` 3, `library.rs` 20 (files moved with the app open or closed, capitals, a folder removed, files only online, songs kept by the queue, broken file set aside, held file never written, comment id validation, swaps), `settings.rs` 8, `order.rs` 5 |
| Lyrics | `lyrics.rs` 11 (1), `lyrics/names.rs` 4, `lyrics/tags.rs` 3, `lyrics/heard.rs` 2, `lyrics/timing.rs` 2, `lyrics/youtube.rs` 2, `lyrics/sound.rs` 3, `lyrics/eval.rs` 1 (ignored, `PLUME_KARAOKE_EVAL`), `align.rs` 4 (1) |
| Translation, romanization | `translate.rs` 10, `romanize.rs` 6 |
| Recommendations, history | `taste.rs` 7, `homemix.rs` 5, `history.rs` 9, `recap.rs` 7, `community.rs` 4, `ui/community.rs` 2, `ui/foryou.rs` 2 (how often the library is gone through), `artist.rs` 10 (the name in the header of a real answer, a page kept by an older version, clips and lives, an upload as a song), `uploads.rs` 7 (real titles: artist, title, producer, kind; what is left out; the library), `ui/artist.rs` 1 |
| Imports | `import.rs` 7 (1), `webpage.rs` 3 (1) |
| Accounts, exported files | `accounts/*.rs`: the two services on a local server (pages, quota, token, scopes, state), every file format, what enters the library, the finder |
| Art, clips | `art.rs` 14 (what FFmpeg may open for a motion cover, pictures that changed, a cover asked for again later…), `clip.rs` 2 |
| Jam | `jam/mod.rs` 5 (links refused, one name in one Jam), `jam/proto.rs` 5, `jam/sync.rs` 10, `jam/clock.rs` 2, `jam/link.rs` 3, `jam/bridge.rs` 4, `jam/discord.rs` 6 (1), `ui/jam.rs` 1 |
| Phone link | `link/proof.rs` 4 (values computed with WebCrypto), `link/gate.rs` 5, `link/seal.rs` 4, `link/serve.rs` 7, `link/store.rs` 3, `ui/phone.rs` 2, `ui/phone_tray.rs` 1 |
| Shape, tempo and key, smart playlists, details, calendar | `wave.rs`, `beat.rs`, `smart.rs` 3, `facts.rs` 2 (1: files), `ui/wave.rs`, `ui/smart.rs` 1, `ui/song.rs` 1, `ui/calendar.rs` 1, `ui/mini.rs` |
| UI helpers | `ui/anim.rs` 7, `ui/liquid.rs` 5, `ui/stage.rs` 5, `ui/lyrics.rs` 2, `ui/queue.rs` 1, `ui/settings_view.rs` 1, `ui/player.rs` 1 (last time's queue), `ui/keep.rs` 1, `ui/overlay.rs` 1 (a place no longer on a screen), `smtc.rs` 1 (a window never shown, media controls never enabled), `taskbar.rs` 3, `i18n.rs` 3, `nocase.rs` 1 |

## The test socket (window-level tests)

A `test-hook` build listens on `127.0.0.1:<PLUME_MUSIC_TEST_PORT>` (one JSON command per line; list in [interfaces.md](interfaces.md)). With that variable set the app makes no sound (`audio::muted`), does not forward to a running instance, never uses the real Discord, community site, Apple, YouTube Music, lyrics or translation services unless the test gives its own server (`PLUME_MUSIC_YTM`, `PLUME_MUSIC_LRCLIB`, `PLUME_MUSIC_ITUNES`, `PLUME_MUSIC_MYMEMORY`, `PLUME_MUSIC_DEEPL`, `PLUME_MUSIC_COMMUNITY`, `PLUME_MUSIC_JAM_SERVER`…), does not fetch yt-dlp by itself (unless `PLUME_MUSIC_AUTO_TOOLS`), and pretends outputs with `PLUME_MUSIC_FAKE_OUTPUTS`. Use `PLUME_MUSIC_DIR` for a fresh data folder and `PLUME_MUSIC_NOACTIVATE` so the window does not steal focus.

Not established: the scripts that drive this socket (end-to-end checks) are not in this repository; only the socket itself is.

## Jam server tests (`jam-server/test/`)

- `page.test.mjs` (`node --test`): the invite page in every language, no network.
- `jam.test.mjs`: the Jam protocol against `wrangler dev` started and stopped by `dev.mjs` (127.0.0.1, by PID).
- `link.test.mjs`: link rooms (two local Workers on 8771 and 8772).
- `live.mjs <url>`: after a deploy, two people and a page of the site for a few seconds.
- The web player against the same Worker: `node tools/test_music_jam.mjs` in PlumeSite (three browsers).
- The README counts 176 checks for `npm test` (`jam.test.mjs`, counted on 2026-12-30). `JAM_*_MS`, `JAM_TEST`, `LINK_*` variables shorten times only on the `wrangler dev` command line.

## Not covered

- Real WASAPI output, real Bluetooth connection, Media Foundation playback of clips, WebView2 page reading of the live Spotify site, the real Discord app: by design no automatic test touches them (only fakes or ignored tests).
- Window rigs count pixels at 100 %: on a screen at 125 % the ones that place the mouse by hand or want a window of 1000 px and more fail with every version; start them with `__COMPAT_LAYER=DPIUNAWARE` or compare with the released version. `PrintWindow` gives a white picture on an invisible desktop: take the app's own `picture` command.
- Painting is checked only through the test socket's state, `laid` texts and frame timings, not by pixel comparison.
- The phone side of the link (website script) is tested elsewhere.
