# music: listening history and Recap

Read this when you change what is recorded about listening, the history file, the Recap numbers or page, or the shareable Recap picture.

Files: `src/history.rs` (`History`, file format), `src/recap.rs` (`compute`, calendar), `src/ui/recap.rs` (counting seconds, page, actions, erase), `src/ui/recap_card.rs` (1080 × 1920 PNG). Setting `history` (bool, default true). Consumers: "For you" (`taste::Heard`, [internals-foryou-mixes.md](internals-foryou-mixes.md)) and home mixes.

## Counting what is heard (`ui/recap.rs`)

- `App::recap_tick` runs at each tick. The current song is `self.cur` unless a song is loading. A new (id, key) pair first finishes the previous one (`recap_finish`), then starts a `Listening { id, key, title, artist, at = now(), heard = 0 }` when `history` is on.
- Seconds count only while `playing && !buffering`; each tick adds at most 1 s (a PC that slept is not time heard).
- `recap_finish`: nothing if history is off or heard < 1 s. Heard ≥ `LISTENED` (30 s) bumps `homemix.added` (mixes are rebuilt after many listens). Writes `History::add(at, round(heard), key, title, artist)`. Also called when the window closes.
- Switching history off drops the song being counted. Nothing is sent anywhere, except to ListenBrainz when the person switched that on (`acc_heard`, [internals-accounts.md](internals-accounts.md)); listens are then counted even with the history off.
- `History::bring`: a listening history read from a file takes its place in time, once.

## `history.tsv` (`History`)

- Path `<data_dir>\history.tsv`. One line per song heard: `at \t heard \t key \t title \t artist \n` (`at` = UTC unix seconds, `heard` = seconds).
- Fields cleaned: tabs and control chars → space, trimmed; title and artist cut at `FIELD` = 200 chars, the key kept whole (it holds a path). Versions before 2.3.1 cut the key too: `complete` makes it whole at load when one song only of the library begins with it. Empty key: not written.
- `rekey(old → new)`: songs whose files were moved; the file is written again once per batch.
- Parsing (`parse`): `at ≥ 1_000_000_000`, `heard ≤ 86_400`, key not empty; anything else is skipped. The last line without `\n` (cut by a crash) is skipped; `append` adds a `\n` first if the file does not end with one.
- In memory: `plays: Vec<Play { at, heard, song }>` (oldest first) and `songs: Vec<Song>` deduplicated by key (latest non-empty title/artist wins).
- Size: `KEEP` = 100_000 songs. When the file exceeds `MAX_BYTES` = 16 MiB or plays exceed `KEEP × 1.1`, it is trimmed to the last `KEEP` and rewritten through `history.tmp` + rename.
- Unreadable file (held by another program after 4 tries × 150 ms): `frozen` = true; the session only appends, never rewrites from memory (which would drop older songs).
- `erase()`: deletes the file (empties it when it cannot be deleted; a few tries), then clears memory. False when both are refused: nothing is forgotten, and the page says so. UI: "Erase" needs a second click within 6 s (`erase_armed`), then says "Listening history erased".
- `local_offset(at)`: seconds to add to UTC for the PC's local time at that moment (`SystemTimeToTzSpecificLocalTime`), cached per hour in a thread-local map (cleared past 50_000 entries).

## Recap numbers (`recap::compute(h, from, to, off, genre)`)

- `Period`: `Month`, `Year`, `All` (ids `month`, `year`, `all`). `period_start`: local midnight of the first day of the month/year in UTC seconds (offset re-evaluated at that moment for summer time); `All` → 0.
- Every play in range adds its seconds to `secs` (skips included). A play counts as a listen when heard ≥ `LISTENED` = 30 s.
- `songs`, `artists`: distinct counts among listens. Main artist: `main_artist` uses `artist::names` (so "Tyler, The Creator" stays one name), compared lowercased.
- Top lists (`TOP` = 5): songs by listens, then seconds, then key; artists by listens, then seconds, then name; each top artist carries the key of their most-listened song (for a picture).
- Genres: per song from the `genre` callback (the "For you" genre map, `taste::ident`), `taste::OTHER` and empty ignored; top 3 with their share of time.
- `day` (0 Monday…6 Sunday) and `hour` (0..23) with the most seconds, local time. `streak`: longest run of consecutive local days with a listen. `first`: oldest play of the whole history.
- `Recap::enough()`: listens ≥ `ENOUGH` = 3 (otherwise the page shows an empty state and no picture can be saved).
- Calendar helpers `days_from_civil`, `civil_from_days` (Howard Hinnant's public algorithms), `weekday` (1970-01-01 = Thursday → 3).
- The listening calendar under the numbers (`year_days`, `day_songs`, `ui/calendar.rs`): [internals-visual.md](internals-visual.md).
- `App::recap_now` caches the result per (period, history length, hour).

## Page and actions (`Hit` for the Recap; `App::recap_act`)

`month` / `year` / `all` (period), `save`, `show` (open the folder of the last saved picture), `on` / `history` (switch history on / toggle), `erase`. Period label: `date_text(today, "MMMM yyyy")` through `GetDateFormatEx` in the UI language's locale (`locale()`), the year, or "All time". `day_name`, `hour_name` ("9 pm" English, "21 h" French, "21:00" others), `duration_text` ("12 h 34 min").

`recap_keys`: the top songs as playable rows; a song the library forgot is re-inserted (yt key gives its video id) with `added = 0` (so it is dropped again at next load if never kept).

## Shareable picture (`recap_card.rs`)

- `W` × `H` = 1080 × 1920, drawn by Direct2D into an off-screen WIC bitmap (works without a window and behind a locked screen), saved as PNG by WIC (`save_png`). Nothing leaves the PC.
- `Data`: heading "My Recap", period, time listened, stats line (songs · artists · streak), top artists, top songs with covers, top genre, `tint` (first palette colour of the top song's cover, made vivid; darker in light theme; else the accent).
- Covers: only those already in the cover cache; a file's own embedded cover is read now. No network for the card.
- "Save as picture": Windows Save dialog (`save_as_in`) in the Pictures folder (or the folder of the last save), default name `Plume Music Recap <period>.png`. Toasts "Picture saved" / "Could not save the picture.".
- Test hook: `recap` command (`ui::recap::hook`), see [interfaces.md](interfaces.md).
