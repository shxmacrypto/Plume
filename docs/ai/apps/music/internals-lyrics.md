# music: lyrics (sources, LRC, per-song records, display actions)

Read this when you change where lyrics come from, how a match is judged, the LRC reader, what is kept per song, the timing shift, "Other lyrics…", import, or the lyrics menu.

Files: `src/lyrics.rs` (`Lyrics`, `parse`, `find`, `Record`, `choose`, `hide`, `automatic`, `import`, `set_shift`), `src/lyrics/lrclib.rs`, `src/lyrics/youtube.rs`, `src/lyrics/names.rs` (`judge`, `spellings`), `src/lyrics/tags.rs`, `src/ui/lyrics.rs` (loading, painting, menu). Word timing: [internals-lyrics-timing.md](internals-lyrics-timing.md). Translation and Latin letters: [internals-translate-romanize.md](internals-translate-romanize.md).

## Model

- `Lyrics { lines: Vec<(f64, String)>, synced, source, shift, words: Vec<Vec<Word>>, ends: Vec<Option<f64>>, timing: Timing }`. Unsynced lyrics have all times 0.
- `shift`: seconds the person moved the lyrics; positive = earlier. `current(t)` uses `t + shift` and shows a line 0.15 s before its time (`partition_point(at <= t + 0.15)`). `time_of(i) = max(0, line_time - shift)`.
- `Timing`: `Tags` (word tags in the LRC), `Captions` (YouTube's automatic captions of the same recording), `Spread` (default; words spread over the line by `weight` = letters + 1.5).
- `spread(i)`: line span = until the source's line end (`ends`) or `min(next - start, total_weight × 0.115 + 0.6)` (about 13 letters a second at the slowest), at least 0.3 s, ending ≥ 0.5 s before the next line when there is room. Next line missing: start + 8 s.
- `words_of(i)` (measured or spread words) and `word_at(i, t)` (word index and fill 0..1, allocation-free).

## LRC reader (`parse`)

- `[mm:ss.xx]` lines; several time tags on one line repeat it; `[offset:±ms]` applies; metadata tags like `[ar:]`, `[ti:]` are skipped. Times also accepted as `mm:ss:xx` (hundredths after a colon) and `hh:mm:ss.xx` (`parse_time`; minutes and seconds < 60 in those forms).
- Word tags `<mm:ss.xx>` inside a line (`tags::read`): a tag times the text after it; a tag with no text after ends the previous word (or the line → `ends`). A repeated line moves its words with it. A last word without end gets `start + weight × 0.11 + 0.3`, capped at the next line.
- A stray untimed line among timed ones is dropped; plain text gives unsynced lines with leading/trailing empty lines removed.
- `usable(text)`: at least two lines with letters and ≥ 12 letters total.
- `to_lrc` writes `[mm:ss.xx]line`.

## Where lyrics come from (`lyrics::find(t, again)`, blocking, on the window's pool)

1. The person's pick in the record (`chosen` or `none`).
2. Next to a local file: `<song>.lrc` (decoded UTF-8 / UTF-16 with BOM / Windows-1252-like fallback, `decode`), else the file's own lyrics tag (lofty `ItemKey::Lyrics`). Source label `file` / `tag`.
3. A recent search result kept in the record (unless `again`, or the retry time passed).
4. Online, `best_online` in this order, stopping at the first timed lyrics of the same recording:
   - LRCLIB (`lrclib::search`): `/api/get` with artist, title, album (if any), duration; then `/api/search` by fields with alternative spellings (up to 3 other artists and 3 other titles), by `q=` words, and by title alone (for an artist written in another script). Header `Lrclib-Client: Plume Music`. 429 → waits 2 s then 4 s. 404/400 → not known. The first network error stops the search. An entry marked `instrumental` for the same recording makes the answer "instrumental".
   - YouTube Music (`youtube::music`): the "Lyrics" tab (`MPLY…` browse id) of the song's own video; timed lines from the `ANDROID_MUSIC` client (`timedLyricsModel`), else plain text from the web client; credit from `sourceMessage`/footer. A song without its own id: the best of up to 3 YouTube Music search results that `judge` does not refuse.
   - Untimed lyrics: best `Match` first.
   - Captions people wrote for the video (`youtube::captions`), via `direct::captions` (else `yt::video_info` + `yt::caption`; also when the direct answer does not say which language is sung): only in the video's own language (others could be translations) unless the person browses all; ≥ 6 non-empty cue lines; WebVTT cues cleaned of tags, entities, music signs; identical consecutive cues merged; an empty line inserted for gaps > 5 s.
- Base URLs: `https://lrclib.net` (tests `PLUME_MUSIC_LRCLIB`); YouTube Music via `yt::innertube`.

## Is it the same song? (`names.rs`)

- `spellings(title, artist)`: likely spellings without brackets, "feat.", video noise words (`NOISE`), channel suffixes (`QueenVEVO`, `Queen - Topic` → Queen), split artists.
- `judge(want, got)` → `Match::No` / `Words` (same song, another recording: its words but not its timing) / `Same` (same recording):
  - titles must match (`title_eq`: same compact letters, or ≥ 80 % common words for titles of ≥ 4 words);
  - a song named like its artist is refused unless artists match; instrumental/speech versions must agree;
  - artists must match (`artist_eq`, "the" prefix ignored), except the same long title in two scripts with lengths within 1.5 s;
  - unknown lengths → `Words` if versions (live, remix… from `versions`) agree; different versions → `Words` only within 2 s;
  - lengths within 3.5 s → `Same`; within 15 s and 9 % → `Words`; else `No`.
- Untimed/other-recording lyrics are stored without their times (`Found::shown`), so a wrong timing is never shown.

## Per-song record (`<data_dir>\lyrics\<fnv64(key) hex>.json`)

`Record { key, pick: "" | "chosen" | "none", text, source, found_as, instrumental, shift, tries, next, renamed }`. Written through `.tmp` + rename. The stored `key` must equal the song's key (hash collision guard).

- After a search that found something: timed lyrics are final (`next = u64::MAX`); untimed ones are searched again later.
- `renamed`: the person changed the title or artist since that search (`lyrics::renamed`). Searched for at the next play; whatever is found then replaces the text, nothing found clears it, offline it stays shown. A search begun before the change is not kept.
- Retry delays (`wait(tries)`): after a search that found nothing, 1 day after the first miss, 7 days after the second, then 28 days; untimed lyrics found are searched again after `wait(tries + 1)`.
- Offline (`Why::Offline`): nothing written, asked again at next play. Lyrics stored by versions before 1.3 (`old_file`: `<fnv(artist\u{1}title)>.lrc`) are used as an offline fallback.
- `store`: a search result never overwrites a pick made during the search, and keeps a shift set meanwhile.
- `Why`: `NotFound`, `Instrumental`, `Hidden` (the person chose "No lyrics"), `Offline`.

## Actions (`App::lyrics_act`, menu `App::lyrics_menu`)

| Action id | Menu text | Effect |
|---|---|---|
| `others` | Other lyrics… | Dialog listing everything found (`lyrics::others`: up to 12 LRCLIB results, YouTube Music, captions in up to 6 languages), filled source by source. Choosing calls `lyrics::choose` (kept with its timing, even another recording's). |
| `import` | Import a .lrc file… | `lyrics::import`: file < 2,000,000 bytes, must have lines; stored as `chosen`, shift reset. Toasts "Lyrics imported" / "No lyrics in this file.". |
| `again` | Search again | `automatic` then search now. |
| `reset` | Reset the timing | shift 0 (shown when shifted). |
| `earlier` / `later` | (buttons) | shift ± `STEP` = 0.25 s, clamped ±30 s, saved with `set_shift`. |
| `auto` | Back to automatic | forget the pick (shown when picked). |
| `translate` | Translate the lyrics / Hide the translation | see translate doc. |
| `latin` | Show in Latin letters / Hide the Latin letters | toggles setting `lyrics_latin` (shown only when readings exist). |
| `hide` | No lyrics for this song | pick `none`. |
| `overlay` | Lyrics over games (Ctrl+Shift+L) / Hide the lyrics over games | overlay window ([internals-stage-overlay.md](internals-stage-overlay.md)). |

## Loading in the window (`ui/lyrics.rs`)

- `load_lyrics(t, again)`: skip if already loaded/loading; if the next song's lyrics were fetched ahead (`lyr_other`), swap them in at once. Results land on whichever side waits for that key (current or `lyr_other`).
- `words_ahead`: within 20 s of the end (not in a Jam, not during a crossfade) the prepared next song's lyrics are fetched ahead.
- Kept word times are applied at once (`kept_words`); new word timing is searched only when the words are on screen (`words_tick`: lyrics panel, stage, or overlay), once per song.
- `heard_at()`: the song time interpolated between engine reports (at most 0.25 s ahead), so the word fill moves every frame.
- Size setting `lyrics_size` (0 small, 1 medium, 2 large). Source line under the lyrics (`source_label`: `file` → "a .lrc file next to the song", `tag` → "the song's own tag", else the source name).
