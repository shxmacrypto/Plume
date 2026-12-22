# music: artist and album pages (YouTube Music)

Read this when you change artist pages, YouTube Music album pages, artist names shown as links, how "A, B & C" lines are split into artists, or the artist cache.

Files: `src/artist.rs` (fetch, parse, memo, `split`, `names`, `find`), `src/ui/artist.rs` (pages, links, choices). InnerTube helpers: `yt::innertube`, `yt::innertube_visitor` ([internals-youtube-music.md](internals-youtube-music.md)).

## What a page holds

- `ArtistPage { id ("UC…"), name, picture, top (most played songs), albums, singles (singles and EPs), videos (played as songs), appears (albums of others), similar: Vec<Someone>, top_more, albums_more, singles_more, videos_more, complete, at }`.
- `Release { id ("MPREb_…"), title, sub ("Album • 2023"), cover, explicit }`, `Someone { id, name, sub, picture }`, `AlbumPage { id, title, sub, artists: [(name, page id)], cover, tracks, at }`.
- `fetch(id, first)`: `browse` of the artist; `first` is called with the page as soon as it is read (shown at once), then the full lists are fetched: every album and single (`more_grid`, with the visitor id of the first answer), top songs up to 100 and videos up to 60 (`more_songs`); lists capped at `MAX_LIST` = 400. An empty page is kept as an answer.
- Pictures squared (`square`).

## Cache (`<data_dir>\artists\`)

- `<safe id>.json` per artist page; refreshed when older than `FRESH` = 3 days (shown at once meanwhile).
- `album-<safe id>.json` per album, trusted 30 days.
- `memo.json`: `bylines` (song key → [(artist name, page id)] learned from searches, radios, albums, artist pages; trimmed to 20,000) and `names` (an artist name chosen once → page id). Written `.tmp` + rename, without holding the memo lock (the window takes it for every artist line it draws; test `the_memo_is_written_without_its_lock`).

## Splitting artist lines

- `split(line, key)` / `names(line, key)`: YouTube Music's own byline for that song first (so "Tyler, The Creator" or "Earth, Wind & Fire" stay whole); otherwise cut at `SEPS` (`, `, ` & `, ` feat. `, ` feat `, ` ft. `, ` featuring `, ` x `, ` X `, `; `, ` / `), keeping known names that contain a separator together (`Memo.known`, looked up by `head`, the part before the first separator; Greek final sigma folded).
- Used by the library's Artists list, the Recap's main artist, home mixes and the links under songs.

## An artist known only by name (`find(name, titles)`)

- A name chosen before → that page. Else YouTube Music's artist search (`ARTISTS` filter): exactly one of that name → it; several of that name → the one whose pages hold the most of the person's titles (pages of up to 4 candidates fetched) or a choice; none of that exact name → up to 5 close names to choose from (`Found::Choices`), or `Found::None`. A single result is remembered (`choose`).
- `ui/artist.rs` `Look`: `Searching`, `One`, `Choices`, `None`, `Failed`.

## Pages in the window (`ui/artist.rs`)

- `View::Artist(name or "name\u{1}page id")`, `View::Release(page id)`.
- Sections show `TOP_SHOWN` = 5 top songs and `VIDEOS_SHOWN` = 4 videos before "Show all" (`Hit::More(section)`); albums, singles, appears as cards; similar artists; what the person's library holds by the artist. Playing a row plays the section it is in (`artist_section_of`). `Hit::ArtistLink(name, song or page id)` on every song line opens the artist; `Hit::ArtistRetry` after a failure.
- Test hook: `ma` command.
