# music: "For you", genres and home mixes (recommendations)

Read this when you change the "For you" rows and mixes of the Search page, the genre learning through Apple's search, or the mixes made for the person on the Home page.

Files: `src/taste.rs` (genres, `Heard`, `build` of For-you rows/mixes), `src/ui/foryou.rs` (ticks, threads, pages), `src/homemix.rs` (home mix rules, `Saved`), `src/ui/homemix.rs` (ticks, thread, `MadeView` shared with community playlists). Settings `foryou` (default true), `history` (feeds both). Radio: `yt::radio` ([internals-youtube-music.md](internals-youtube-music.md)).

## Genres (`taste.rs`)

- 18 broad genres `GENRES` (id, English title, English inline, French title, French inline): `pop hiphop rock electronic rnb latin jazz classical country metal reggae folk chanson afro kpop soundtrack blues world`; `OTHER` = `other` for a known genre that fits none. `title(id)` / `inline(id)` translate through `i18n_more::tr`, falling back to the English/French columns.
- `fold(apple_genre)`: Apple's genre name (English or French store) → broad id by ordered substring tests (order matters: "Hard Rock" → metal before rock; "K-Pop" → kpop before pop; "dub" but not "dubstep" → reggae).
- `ident(t)` = `<first artist lowercased>\u{1}<bare title lowercased>`: a file and the YouTube song of one recording are one song.
- `lookup(t)` → `Lookup::Found(id)` / `Unknown` (remembered, never asked again) / `Failed` (network or a refusal, at any of its questions; asked later, after the other songs). Apple search `{apple()}/search?term=…&entity=song&limit=5&country=FR|US` (French UI asks FR first), strict match `yt::score ≥ 0.6`, genre `primaryGenreName`. No song match: the artist's own genre (`entity=musicArtist`), cached per artist in a process-wide map. `apple()` = `https://itunes.apple.com` (tests: `PLUME_MUSIC_ITUNES`).
- `genres.json` (`Genres { songs: ident → id | "other" | "" }`), written through `.tmp` + rename (`save_json`).
- Which songs are asked (`wanted`): non-empty title and (in a playlist, liked, or ≥ 3 plays); `wanted_heard` also takes songs with recent listen weight ≥ 1.5. Weight: `1 + 2·liked + 0.25·min(plays,20) + 0.5·in_playlist` (+ half the recent listen weight, max 12; × (1 − 0.15·n) min 0.5 for artists skipped often).
- `Heard::from_plays`: last `RECENT_DAYS` = 90 days of history; a listen (≥ 30 s) weighs `0.5^(age/30 days)`; a song skipped ≥ `SKIPS` = 3 times and more often skipped than listened counts against its artist.
- `top_genres(items, max)`: genres with ≥ 2 songs and ≥ 10 % of the total weight, by weight then name.

## "For you" (Search page with nothing typed)

- `App::foryou_tick` (each tick). Off (`foryou` false): any build is stopped and nothing is asked. Never while a song is being fetched (`loading`); the build thread also waits while fetching. Test windows ask nothing unless `PLUME_MUSIC_ITUNES` is set.
- One genre question every `gap()` = 12 s (Apple's limit is about 20 a minute; tests: `PLUME_MUSIC_TASTE_MS`), first one 3 s after launch; a network failure waits at least 300 s.
- The library is gone through (`taste`) only when `ForYou::due` says so: a genre to learn, or every `gap()` when there is none; the build check goes with it, otherwise every 5 × `gap()`, at once after a genre was learned or "Refresh". The page is painted again only when something changed. Ready when every wanted song is learned, or ≥ 20 learned, or a plan already exists. Stale when: no plan, another UTC day (`today()` = now/86400), "Refresh" asked, or top genres changed and the plan is older than 600 s.
- Build thread: for each of the top 4 genres, three of the person's songs with a YouTube id (rotating start by seed) → `yt::radio` each (800 ms apart). A genre with only files: one `yt::search` to find its YouTube song. Seed: `day × 7919`, or `previous seed + 1` for a refresh / second build the same day.
- `taste::build(sources, owned, seed)` (deterministic, splitmix64 `Rng`): rows "Because you listen to …" of `ROW` = 10 new songs (≥ 4 to show, ≤ 2 per artist); up to 3 genre mixes of `MIX` = 25 songs with `MIX_LOVED` = 10 of the person's own (≤ 3 per artist; needs ≥ 5 new and ≥ 10 total); "Discoveries" (`id` `discover`) = new songs of every genre in turn, ≥ 10, ≤ 2 per artist. New songs are never ones the person owns (by key or ident) and never twice.
- Failure or too little: the old plan stays, retry in 1800 s, `failed` shown.
- `foryou.json` (`Plan { day, seed, top, rows, mixes, made, saved }`). Songs of rows and mixes are inserted in the library with `added = 0` for display only (dropped at next load unless kept).
- "Allow explicit songs" off, or a version preferred: the radios go through `Settings::versions` before `build`; the rows (`foryou_rows`, what is drawn and what a click plays), the mixes and the home's mixes leave out the songs not allowed when they are shown, so a plan made before the switch follows it.
- Mix pages: `View::Made(id)`; `foryou_view` gives `MadeView` ("Mix for you", "<Genre> mix" or "Discoveries"). Saving a mix as a playlist records `mix id → playlist id` in `saved`.

## Home mixes (`homemix.rs`)

Rules from the module comment, confirmed in `build`:

| Mix | id | Rule | Min / max songs |
|---|---|---|---|
| Played a lot lately | `home:lately` | ≥ 3 listens in 21 days and ≥ 1.5 × the average of recently heard songs; most recent weight first; ≤ 5 per artist | 8 / 30 |
| Around `<artist>` (≤ `AROUND_MAX` = 4) | `home:a:<artist key>` | lead artist with ≥ 3 songs + up to 4 artists of affinity ≥ 2 (same session +1, same playlist +2, halved for sets > 12, ignored > 40; same main genre +0.5); lead ≤ 12 songs, members ≤ 6 each; ≥ 8 known songs; up to 8 new songs from the radio of the lead's most loved song; shuffled | 10 / 30 |
| Not heard in a while | `home:lost` | ≥ 3 listens (or liked and ≥ 1) and last heard > 60 days ago; top 50 by love, shuffled; ≤ 4 per artist | 8 / 30 |
| `<Genre>` you love (≤ `GENRE_MAX` = 2) | `home:g:<genre>` | the person's songs of a top genre (top 40, shuffled), ≤ 4 per artist | 12 / 25 |
| New to you | `home:new` | radios of the seeds in turn, never heard nor kept, not in another mix, ≤ 2 per artist | 10 / 25 |

- Every mix: a song in at most `PER_SONG` = 2 mixes (songs in no mix first), no explicit songs when the person prefers clean (`want_explicit() == Some(false)`), dropped when ≥ 50 % of its songs are in an earlier mix (`overlap`). Order shown: Around, Lately, New, Genre, Lost.
- Listen = ≥ 30 s (`recap::LISTENED`). Song "love" = `0.5·min(total,40) + 1.5·recent + 3·liked + 1·in_playlist`, recent half-life `HALF_LIFE` = 14 days. Sessions split at gaps > `SESSION_GAP` = 45 min. Plays counted before the history existed (library `plays`) are used when larger.
- Needed: ≥ `ENOUGH` = 15 distinct songs listened (`enough`).
- Seeds (`plan`): each group's seed, then up to 3 more songs heard lately (recent ≥ 0.5) of different artists.
- Due (`due`): no mixes yet, another local day, or ≥ `GREW` = 30 new listens and ≥ 600 s since the last build. Checked every 5 s by `homemix_tick`, never while fetching.
- Build thread at `THREAD_PRIORITY_BELOW_NORMAL`, reads `history.tsv` itself (only when `history` is on), radios 800 ms apart, waits while a song is fetched. Seed `local day × 7919`. Offline: yesterday's "New to you" is kept.
- `homemix.json` (`Saved { day, made, heard, seed, mixes, saved }`), `.tmp` + rename; loaded on a thread at launch and shown at once.
- Test windows ask radios only when `PLUME_MUSIC_YTM` is set (`radios_allowed`).

## Made pages (`ui/homemix.rs`)

`MadeView { label, title, line, note, tracks, saved }` is the common page for home mixes, For-you mixes and community playlists (`App::made_view`). Card covers: up to four different covers (mosaic) else one (`made_covers`). Titles and lines are translated strings ("Around {a}", "With {a}", "Played a lot lately", …).
