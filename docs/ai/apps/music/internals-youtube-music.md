# music: YouTube Music client (search, matching, versions, radio)

Read this when you change search, suggestions, how an imported song is matched to a YouTube Music song, explicit/clean versions, radio/autoplay, or the HTTP layer.

Files: `src/yt.rs` (sections "search", "explicit and clean versions", `radio`, `itunes_cover`), `src/net.rs` (WinINet HTTP). Artist/album pages are in `src/artist.rs` (see [internals-artist-pages.md](internals-artist-pages.md)). Music videos: [internals-art-and-clips.md](internals-art-and-clips.md). Sound download: [internals-ytdlp-ffmpeg.md](internals-ytdlp-ffmpeg.md).

## HTTP (`net.rs`)

- WinINet with `INTERNET_OPEN_TYPE_PRECONFIG` (Windows proxy), flags `RELOAD | NO_CACHE_WRITE | NO_UI | NO_COOKIES`. 15 s connect/send/receive timeouts (30 s for tool downloads).
- User agent `UA` = a desktop Chrome 131 string. `request_as` lets callers give their own (the relays use a Plume agent).
- Answer cap `MAX` = 24 MB; tools `MAX_TOOL` = 400 MB. `get_tool_progress` reports 0..1 and refuses a body shorter than `Content-Length` ("download cut short").
- `post_once`: POST with `INTERNET_FLAG_NO_AUTO_REDIRECT` and no retry by this code (used where the server must see a request once).
- `get_stream`: body streamed to a sink (song bytes go straight to the cache file).
- `enc`: percent-encoding of everything but `A-Za-z0-9-_.~`.

## InnerTube (YouTube Music's own web API)

- `innertube(endpoint, body)`: POST `{api}/youtubei/v1/{endpoint}?prettyPrint=false`, `api()` = `https://music.youtube.com` (tests: `PLUME_MUSIC_YTM`). Context client `WEB_REMIX`, `CLIENT_VERSION` = `1.20241023.01.00`, `hl=en`, `gl=US`. Headers `Origin`/`Referer` music.youtube.com. Non-200 → `Err("YouTube Music: HTTP n")`.
- `innertube_mobile`: client `ANDROID_MUSIC` 7.21.50 (timed lyrics are only given to it).
- `innertube_visitor`: adds `visitorData` from an earlier answer (YouTube Music gives continuations of long lists only to the same visitor).
- Rate limiting: `be_patient()` marks the current thread patient (imports). Patient threads retry 429/503 up to 5 times waiting 2, 4, 8, 16, 30 s, and share a global `CALM_UNTIL` so all patient threads hold back. Interactive searches never wait.

## Search

- `search(q)` uses filter `SONGS`, `search_videos(q)` uses `VIDEOS` (base64 `params` of the search). Parsed by `search_in`: shelf items `musicResponsiveListItemRenderer`; `videoId`; title = first flex column; second column runs give artists (page type `MUSIC_PAGE_TYPE_ARTIST` or `MUSIC_PAGE_TYPE_USER_CHANNEL`), album (`MUSIC_PAGE_TYPE_ALBUM`), length (a run with `:` parsed by `parse_clock`). No linked artist: the first run. Cover: last thumbnail, enlarged by `big_thumb(url, 544)` (Google image URL `=w…` rewritten to `=w544-h544-l90-rj`).
- Each result becomes `Track { key: "yt:<id>", yt: Some(id), explicit: explicit_badge(r), .. }`. `explicit_badge` looks for `MUSIC_EXPLICIT_BADGE` or an accessibility label "explicit" in `badges`/`subtitleBadges`.
- Artist page ids met in results are recorded with `artist::learn(key, pages)` (for artist links later).
- `video_type` reads `musicVideoType` (`MUSIC_VIDEO_TYPE_OMV` official clip, `_ATV` song with cover, `_UGC` upload…).
- Unreleased songs in a search (`App::run_search`): when the words typed hold a leak word (`uploads::asked`: unreleased, leak, snippet, demo, inédit…) the videos are asked at the same time as the songs and their section comes first; otherwise they are asked only after the songs, when no song found holds the words typed, and their section comes below. `search_uploads` / `uploads_in` give title, channel, length and views; `uploads::among` chooses (8 at most), by the artists of the songs found; when the words hold a leak word and none of those artists is named in them (`artist::named_in`; "juice wrld snippet" finds only songs by others), the song search is made once more without the leak word (`uploads::plain`), in the background, after the songs are shown.
- `suggest(q)`: `music/get_search_suggestions`, at most 8 strings.

## Matching a known song (imports, Jam bridge, versions)

- `bare_title`: removes `(feat…)`, `(ft.…)`, `(with …)`, `(prod…)` groups (and `[...]`) and cuts at ` feat. `, ` ft. `, ` featuring ` (case-insensitive via `nocase::find`, positions taken on the original text: comment says a lower-cased copy can change byte length).
- `words`: lowercase alphanumeric words minus `feat ft the a remastered remaster version official audio`.
- `score(want, got)` 0..1 = title 0.45 + artist 0.35 + length 0.2 − penalties:
  - title: fraction of wanted title words found in the got title (album words count half).
  - artist: fraction of artist words in got artist (in got title: half); featured singers from the title tail also count.
  - length: Δ ≤ 3 s → 1, ≤ 10 → 0.7, ≤ 30 → 0.3, else 0 and the whole score is halved; unknown length → 0.5.
  - −0.3 per unwanted word present in the result but not in the wanted title: `live karaoke instrumental cover remix sped slowed nightcore tribute famous popularized originally performed coverband lofi acoustic piano workout`.
  - −0.6 when the got title says "by <wanted artist>" and the wanted title has no " by " (a copy).
- `best_of(want, results, explicit)`: best of the first 8; if a version is wanted (`explicit`, or the wanted song itself is explicit) and the best is the other version, a twin (`same_song`) of the wanted version scoring within 0.12 is preferred.
- `find_match(want, explicit)`: query `"<first artist> <bare title>"`; songs, accepted at ≥ 0.55; else videos, accepted at ≥ 0.6 and then renamed with the wanted title/artist/album and given a square cover (the wanted one, else `itunes_cover`, else the video's).

## Explicit and clean versions

- `VERSION_WORDS` (11) only name a version. `plain_title` removes `(Clean)`, `[Explicit]`, `(Edited Version)`, ` - Clean` style parts (must contain one of clean/explicit/edited/censored/uncensored/dirty).
- `same_song(a, b)`: same plain bare title words; main artist words contained in the other's artists; lengths within 8 s when both known; same album or lengths within 2 s.
- `prefer(list, explicit)`: with a wanted version, keeps one entry per song pair, the wanted one at the place of the first.
- `find_version(t, explicit)` → `Version { other, itself }`; `pick_version` keeps the other version only with `score ≥ 0.5`.
- Setting side: `Settings::want_explicit()` → `Some(false)` when `explicit` is off (no explicit songs allowed), `Some(true)`/`Some(false)` for `version` = `explicit`/`clean`, else `None`. The replacement of library songs by their other version is in `ui/keep.rs` (see [features.md](features.md)).

## Radio and covers

- `radio(id)`: `next` with `playlistId` `RDAMVM<id>`, `isAudioOnly: true`; items `playlistPanelVideoRenderer` parsed like search results. Used for autoplay when the queue ends and "Song radio".
- `itunes_cover(t)`: `https://itunes.apple.com/search?term=…&entity=song&limit=5`; first result with `score ≥ 0.6`; `artworkUrl100` with `100x100bb` → `600x600bb`.

## Tests

`matching`, `versions_of_a_song`, `explicit_badges`, `clocks_and_thumbs`, `bare_title_letters_that_change_length`, `a_youtube_listing_keeps_only_videos` in `yt.rs` `tests`. `live_search` is `#[ignore]` (network).
