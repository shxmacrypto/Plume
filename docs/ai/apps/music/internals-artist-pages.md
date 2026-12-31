# music: artist and album pages (YouTube Music)

Read this when you change artist pages (songs, videos, live performances, unreleased songs), YouTube Music album pages, artist names shown as links, how "A, B & C" lines are split into artists, or the artist cache.

Files: `src/artist.rs` (fetch, parse, memo, `split`, `names`, `find`), `src/ui/artist.rs` (pages, links, choices), `src/uploads.rs` (what the title of an upload says; pure). InnerTube helpers: `yt::innertube`, `yt::innertube_visitor` ([internals-youtube-music.md](internals-youtube-music.md)).

## What a page holds

- `ArtistPage { id ("UC…"), name, picture, top (most played songs), albums, singles (singles and EPs), videos (played as songs), lives (live performances, apart), appears (albums of others), similar: Vec<Someone>, top_more, albums_more, singles_more, videos_more, complete, at, form, official (keys of the videos YouTube Music lists as official clips), loose (unreleased songs), loose_at }`.
- The name and the picture are the header's OWN `title` and `foregroundThumbnail` / `thumbnail`, never "the first `title` found inside": the header also holds a `menu` whose dialog has a title of its own ("Subscribe to this artist", "S'abonner à cet artiste"), and keys are read in alphabetical order. Test on both shapes, English and French: `the_name_of_the_page_is_the_artists`.
- `Release { id ("MPREb_…"), title, sub ("Album • 2023"), cover, explicit }`, `Someone { id, name, sub, picture }`, `AlbumPage { id, title, sub, artists: [(name, page id)], cover, tracks, at }`.
- `fetch(id, first)`: `browse` of the artist; `first` is called with the page as soon as it is read (shown at once), then the full lists are fetched: every album and single (`more_grid`, with the visitor id of the first answer), top songs up to 100 and videos up to 60 (`more_songs`); lists capped at `MAX_LIST` = 400. An empty page is kept as an answer.
- Pictures squared (`square`).
- Videos: a title that says it is a performance (`apart_lives`) goes to `lives`. The line of a video says what it is (`film`): Official video, Lyric video, Visualizer, Live, Audio, Video. "Official video" only when YouTube Music lists it so (`official`); its thumbnail is wide.

## Cache (`<data_dir>\artists\`)

- `<safe id>.json` per artist page; refreshed when older than `FRESH` = 3 days (shown at once meanwhile).
- `form` = `FORM`: a page kept by an older version of the app has its name cleared and is fetched again (names kept wrong by 2.3).
- `album-<safe id>.json` per album, trusted 30 days.
- `memo.json`: `bylines` (song key → [(artist name, page id)] learned from searches, radios, albums, artist pages; trimmed to 20,000) and `names` (an artist name chosen once → page id). Written `.tmp` + rename, without holding the memo lock (the window takes it for every artist line it draws; test `the_memo_is_written_without_its_lock`).

## Unreleased songs (`uploads.rs`, `find_loose`, `loose_in`)

- Leaks, snippets and demos exist on YouTube only as uploads by strangers. `uploads::read(title, channel, length, names)` says the artist, the clean title, the producer, the kind (`Kind`: Unreleased, Snippet, Demo, Remix, Speed, Cover, Live) and whether it is a fan's making (`made`: AI voices, type beats, instrumentals, remakes, mixes, reactions). The artist is one of the `names` given (searched, or in the library) and must be written in the title or be the channel: never made up.
- `pick(found, name, known, official)`: for an artist's page. Drops what is made by fans, sped up, covers, live, songs that came out under the same name, and doubles (one upload per song: best sound, then most seen). `among` is the same for a search.
- `artist::find_loose(page)`: runs once the page is shown and complete, on its own thread: video searches "<artist> unreleased" and "<artist> leak", then "snippet" or, when nothing came, "inédit". At most 40 songs, kept with the page for `LOOSE_FRESH` = 7 days. Only YouTube Music's own search, nothing downloaded.
- Kept with a song: `Track.upload = Some(Upload { kind, by, said, prod })` (`by`: the channel, `said`: the title there), shown in "Song details". Songs already in the library are recognised at load and after an import (`Library::recognise`), only against names the library already has.
- What an upload never gets: a music video (`yt::clip_of`), an animated cover (`art::motion`), another version in its place (`ui/keep.rs`), or lyrics that are not surely its own (`lyrics::best_at_least(.., Match::Same)` with the kind in the title).

## Splitting artist lines

- `split(line, key)` / `names(line, key)`: YouTube Music's own byline for that song first (so "Tyler, The Creator" or "Earth, Wind & Fire" stay whole); otherwise cut at `SEPS` (`, `, ` & `, ` feat. `, ` feat `, ` ft. `, ` featuring `, ` x `, ` X `, `; `, ` / `), keeping known names that contain a separator together (`Memo.known`, looked up by `head`, the part before the first separator; Greek final sigma folded).
- Used by the library's Artists list, the Recap's main artist, home mixes and the links under songs.

## An artist known only by name (`find(name, titles)`)

- A name chosen before → that page. Else YouTube Music's artist search (`ARTISTS` filter): exactly one of that name → it; several of that name → the one whose pages hold the most of the person's titles (pages of up to 4 candidates fetched) or a choice; none of that exact name → up to 5 close names to choose from (`Found::Choices`), or `Found::None`. A single result is remembered (`choose`).
- `ui/artist.rs` `Look`: `Searching`, `One`, `Choices`, `None`, `Failed`.

## Pages in the window (`ui/artist.rs`)

- `View::Artist(name or "name\u{1}page id")`, `View::Release(page id)`.
- Sections show `TOP_SHOWN` = 5 top songs, `VIDEOS_SHOWN` = 4 videos, live performances and `LOOSE_SHOWN` unreleased songs before "Show all" (`Hit::More(section)`); albums, singles, appears as cards; similar artists; what the person's library holds by the artist. Playing a row plays the section it is in (`artist_section_of`). `Hit::ArtistLink(name, song or page id)` on every song line opens the artist; `Hit::ArtistRetry` after a failure.
- Test hook: `ma` command.
