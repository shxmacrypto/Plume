# music: importing playlists from links

Whole accounts (Spotify, ListenBrainz) and the files the services give are not here: [internals-accounts.md](internals-accounts.md). The sidebar's import entry (`Hit::ImportOpen`) opens the page "Accounts"; the dialog of links opens from its button, the top bar and Ctrl+I (`"import"`).

Read this when you change "Import a playlist" (Spotify, Apple Music, Deezer, SoundCloud, YouTube), the hidden WebView2 page reader for long Spotify lists, copied Spotify songs, re-imports, or the matching to YouTube Music.

Files: `src/import.rs` (`service`, `read`, Spotify/Apple/Deezer readers, `spotify_more`, page-reader folders), `src/webpage.rs` (`read_list`, hidden WebView2), `src/webpage_grid.js` (helper script injected in the page), `src/order.rs` (`merge`), `src/ui/mod.rs` (`start_import`, `import_clipboard`, import dialog stages). Matching: `yt::find_match` ([internals-youtube-music.md](internals-youtube-music.md)).

## Which service (`import::service`)

Only `http(s)://` links. Spotify (`open.spotify.com/`), Apple Music (`music.apple.com/`), Deezer (`deezer.com/`, `deezer.page.link/`, `dzr.page.link/`), SoundCloud (`soundcloud.com/`), YouTube (`youtube.com/`, `youtu.be/`). Otherwise the dialog says which services work. Public pages only; no account, no API key.

A playlist file (M3U8) is read by `m3u.rs`: [internals-files-and-tags.md](internals-files-and-tags.md).

## Readers

| Service | How | Limits |
|---|---|---|
| Spotify playlist/album/track | `spotify_embed`: `<spotify_base>/embed/<kind>/<id>` and its `__NEXT_DATA__` JSON (`/props/pageProps/state/data/entity`), cover = widest `coverArt` source. `spotify_page`: the public page fetched with user agent `PAGE_UA` (`PlumeMusic/<version> (Windows)`) which Spotify renders server-side: `music:song_count` meta = declared count, first 30 songs; used when it gives more (albums) or when the embed changed. | embed lists 100 songs |
| Spotify long playlist | `spotify_more` → `webpage::read_list` (below), when declared > songs found | 15 min max (`60 + total/4` s) |
| Copied Spotify songs | text with `open.spotify.com/track/<22 chars>` or `spotify:track:<22>` (Spotify's Ctrl+A, Ctrl+C), `spotify_track_ids`; each read through `spotify_track` (embed track page) while matching | every song |
| Apple Music | the page's `serialized-server-data` JSON (`collect_apple`) | first 100, true count said |
| Deezer | public API `<deezer_api>/playlist|album|track/<id>` with `next` pages (100 per page, at most 100 pages); short links resolved by reading the page | all |
| SoundCloud, YouTube | `yt::list` through yt-dlp (needs yt-dlp; tools dialog otherwise) | all |

Test overrides: `PLUME_MUSIC_SPOTIFY`, `PLUME_MUSIC_DEEZER`, `PLUME_MUSIC_APPLE` (test builds). `get_patient` retries 429/503 after 2, 4, 8, 16 s.

## Hidden page reader (`webpage.rs`)

- Loads `WebView2Loader.dll` from next to the app (`loader_path`; the installer puts it there for Plume Web; tests `PLUME_MUSIC_WEBVIEW2_LOADER`). Not linked at build time: the app starts without it. Missing → `Outcome` says so and the import keeps what the plain pages gave.
- A never-shown window, its own InPrivate profile folder `<data_dir>\page-reader-<pid>-<n>` (deleted after; folders of dead processes are swept at launch by `sweep_page_readers`, only names matching that pattern whose process is gone), sound off, page kept "visible".
- Navigation only to the list's own origin or `about:blank` (`may_go`); new windows, downloads and permission requests are refused. Nothing of the page is taken: no token, no API call, no sign-in.
- The list is found by ARIA roles (a `grid` with `aria-rowcount`, rows with `aria-rowindex`, `/track/<id>`, `/artist/`, `/album/` links, a length `m:ss`), scrolled step by step about twice a second, 30 rows a step. Rows are checked (`sane`: a 22-char track id, a place, a title or link).
- `Outcome::Rows { rows, ended }`, `NoList`, and failure kinds. Rows only add songs at places the links did not give; a row with only its link becomes key `sp:<id>` (read by its song page while matching).

## Import flow (`App::start_import`, thread)

1. Dialog stages `ImportStage::Reading` → `Scrolling { done, total }` (page reader) → `Matching { done, total, name }` → `Done { playlist, found, missing, capped, again, listed, declared }` or `Failed(text)`.
2. Spotify, Apple, Deezer songs are matched to YouTube Music by 4 worker threads (in order of the list) with `yt::be_patient()`; the service's names, album and explicit flag are kept, YouTube's sound and cover (the service's cover when YouTube has none). SoundCloud/YouTube songs are used as listed.
3. A link already imported (`same_source`: same service and id, ignoring language parts `intl-xx`, 2-letter country segments, query; YouTube by `list=`) completes the same playlist: `order::merge` keeps the person's order and songs and appends new ones (a song found again under another video, same title+artist lowercased, is not new); `again` = new count. Otherwise a new playlist with `source` = the link and the list cover.
4. `capped`: a Spotify link that still has fewer songs than declared (or exactly 100 with no count): the dialog explains how to copy the rest (Ctrl+A, Ctrl+C in Spotify, then "Paste songs" = `import_clipboard` / `paste_songs`).
5. Cancel (`import_stop`) stops looking for new songs; songs found are kept ("Import stopped: {n} songs kept in {name}.").
6. Missing songs are listed by "title — artist".

