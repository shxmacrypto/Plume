# music: community playlists (share and published list)

Read this when you change "Share on Plume Music", the row of community playlists on Home, their pages, or the rules of what is sent and accepted.

Files: `src/community.rs` (rules, `Share`, `send`, `fetch`, `parse_list`, `Cache`), `src/ui/community.rs` (dialog, home row, pages, matching). The website's relay function and the team's publishing tool are outside this repository; the module comment says they apply the same rules (not checked here).

## Model (no server, no account)

- The app never publishes anything itself. "Share on Plume Music" **sends** one playlist (after a dialog that shows exactly what goes) to a relay on the website: POST `<base>/api/playlist`. The relay passes it to the Plume team; the team publishes the ones it likes in a static file `<base>/community/playlists.json`, which every app reads and shows on Home.
- `base()` = the Plume website; test-hook builds: `PLUME_MUSIC_COMMUNITY` (only `http://127.0.0.1:<port>` or `http://localhost:<port>` accepted); a test window without it reaches nothing.
- User agent `PlumeMusic/<version> (community)` (`agent`).

## Rules (`community.rs` constants)

`MIN_SONGS` = 2, `MAX_SONGS` = 300, `MAX_NAME` = 60, `MAX_DESC` = 300, `MAX_BY` = 40 (signature), `MAX_FIELD` = 200 (title, artist, album), length ≤ 3 h, YouTube id 11 chars of `[A-Za-z0-9_-]` (`yt_id_ok`). Published list read up to `MAX_LIST` = 4 MiB, again every `EVERY` = 6 h. One share a minute (`SHARE_GAP` = 60 s).

## What is sent (`Share::body`)

`{ name, description, by, version, lang, songs: [{ title, artist, album?, dur?, yt?, explicit? }], id }`.
- A song with a valid YouTube id goes with title, artist, album, length (0.1 s), id, explicit flag. A song that is only a file goes with title and artist only, never its path (test `what_is_sent`). Songs with nothing to know them by, and songs past 300, are left out (`left_out` shown).
- `from_file_name`: the dialog warns when a file's title is only its file name (never sent).
- `id` = 32 hex chars from `BCryptGenRandom`, made at the first Send of a dialog: the relay forwards one playlist per id, so a resend is not a second playlist. `net::post_once` (no automatic retry or redirect). The answer goes to the dialog with that id (`share_answered`); when it was closed meanwhile, a message says it with the playlist's name.
- Answers: 200 sent; 429 `Busy`; 503 `Off` (sharing switched off on the site); 502 `Relay`; other 4xx `Refused(why)`; else `Network`.
- Text is cleaned (`cut` → `visible`: control and invisible characters removed: bidi overrides/isolates, zero-width, BOM, soft hyphen, tag chars; U+200D kept; line breaks kept).

## Published list

- `parse_list`: each entry checked like the team's tool (`tidy`): id 1–40 chars, name 1–60, description ≤ 300, signature ≤ 40, 2–300 songs, each with a title, fields ≤ 200, length 0–3 h, id valid or none; invisible characters removed first (so names cannot show reversed or spoofed). Duplicate ids dropped. Pinned first in file order, then newest `added` first.
- `community.json` (`Cache { fetched, list, saved }`): last list read, when, and published playlists saved as the person's own (published id → playlist id). Damaged file set aside / held file never written (`read_state`); a list kept by an older version is re-checked.
- `community_tick`: once loaded (on a thread at launch), checks every 60 s; fetches when `EVERY` passed. 404 or broken file: no row. Network error: the old list stays, next try in 1800 s.
- Songs with a YouTube id are shown at once (`track_of`, cover `https://i.ytimg.com/vi/<id>/mqdefault.jpg`); others are matched like imports (`community_match`: 4 threads, `yt::ask_match`), results kept per song in memory. A search that fails is not a result: after `FAILS` = 4 of them the rest waits, the page says so, and `community_tick` looks again after `AGAIN` = 60 s while the page is shown (the songs that failed last).
- Pages: `View::Made("comm:<id>")` via `MadeView` ("Community playlist", the description and signature). Saving one as the person's playlist records it in `saved`.

## Test hook

`community` command (`ui::community::hook`).
