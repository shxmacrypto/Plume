# music: word timing and sound alignment

Read this when you change how single words of timed lyrics get their times, or how a song is placed in another upload or in its music video by comparing sounds.

Files: `src/lyrics/timing.rs` (`find`, `kept`, candidates, kept file), `src/lyrics/heard.rs` (automatic captions json3, word pairing, `anchor`), `src/align.rs` (`mono`, `offset`, `offsets`), `src/lyrics/sound.rs` and `src/lyrics/eval.rs` (test-only, see below). Users: `ui/lyrics.rs` (`words_tick`), `yt::clip_sync` ([internals-art-and-clips.md](internals-art-and-clips.md)).

## Principle (module comments)

YouTube's speech recognition (automatic captions, one time per word) is often wrong on singing, so its words are **never shown nor kept**. Only heard words that also appear in the lyrics, in order and near their line, give those lyric words their time; the other words are placed between them by weight. Only the times are stored.

## `timing::find(t, lyrics)` (blocking, its own thread, only when the words are on screen)

1. Needs synced lyrics, and `yt::can_ask()` (the direct way or yt-dlp). Everything below is asked directly first (`direct::captions`, `direct::search`, `yt::to_file`), through yt-dlp when that fails. When nobody answered (no yt-dlp behind), nothing is written: a search in vain is only noted when it was really answered.
2. Kept file `<data_dir>\lyrics\<fnv64(key)>.words.json`: `Kept { key, lines: fnv of the lines and their times, from: upload id, times: per line [(start, end)], tried }`. Used only when key and lines hash match and word counts agree (`rebuild`). A search in vain is not repeated for `WEEK` (7 days).
3. Candidates (`candidates`, up to 5 tried): the song's own video (offset 0); the music video the app already placed (`<cache>/<name>.clip.sync` through `yt::placed_clip`, only when its offset is the same all along within 0.25 s); then `yt-dlp --flat-playlist -J ytsearch4:"<artist> <title>"` results whose length fits (−25 s … +150 s).
4. For each: automatic captions in the language YouTube heard (key ending `-orig` of `automatic_captions`, accepted only if `yt::lang_code_ok`), fetched with `--write-auto-subs --sub-format json3` into `<data_dir>\captions\auto-<id>.<lang>.json3`, read, then deleted. Accepted when ≥ 15 heard words are in the lyrics vocabulary (words ≥ 3 letters) and ≥ 20 % of the heard words.
5. Unknown offset: the upload's sound is fetched to `%TEMP%\plume-music-words-<id>.m4a` (format `140/bestaudio[ext=m4a]`), compared with the song's own sound by `align::offset`, then deleted. The song's file: local, or the cache (waits up to 240 × 0.5 s for its download).
6. `heard::anchor(lyrics, heard, offset - shift)` (on the lines' clock, so the person's shift moves the words too).
7. Result saved (found or not); `Lyrics::with_heard` sets `timing = Captions` if the line count matches.

## Pairing (`heard.rs`)

- `json3`: words of events/segments, time = `tStartMs + tOffsetMs`, `[Music]`-style tokens dropped, normalised (`norm`: lowercase letters and digits).
- `alike`: 1 for equal, 0.6 for one edit apart (both ≥ 4 letters, lengths within 1), else 0.
- `pair`: dynamic programming (longest-common-subsequence style) over lyric word slots and heard words; a heard word may pair with a slot only if it lies between the line's start − 1 s and the next line + 1 s.
- `anchor`: keeps only exact pairs (alike = 1). Needs ≥ 8 and ≥ 20 % of lyric words. Per line, heard starts must increase and stay before the next line; a word may start at most 0.5 s before its line. Unheard words in between are spread by weight; after the last heard word, at the spread pace (`0.115` s per weight + 0.2), ending before the next line − 0.5 s but not before the spread end. Minimum word length 0.02 s.

## Sound alignment (`align.rs`)

- `mono(path)`: decode with Symphonia, average channels, downsample by block mean to `RATE` = 2000 Hz, at most 20 minutes.
- `offset(song, clip)`: five 15 s pieces (`PIECE`) taken from 1/6 to 5/6 of the song; each searched in the clip by FFT cross-correlation (`best_fit`, normalised by local energy) within `SLACK` = 15 s around its expected place (plus the clip's extra length). A piece counts at correlation ≥ `ALIKE` = 0.6. The offset is accepted only if ≥ 2 pieces agree within 50 ms (comment: same recording correlates ≥ 0.95, another mix < 0.15; a chorus can match elsewhere).
- `offsets(song, clip)` → `ClipMap = Vec<(song_time, offset)>`: pieces of `SHORT` = 6 s every `STEP` = 3 s; a piece keeps the main offset when correlation ≥ 0.5 there (±3 samples), else it is searched (at most 40 searches). Runs agreeing within 30 ms; a new offset needs two pieces in a row (or equals the main one). Boundaries refined over a 2 s window every 0.25 s. One run → a single `(0.0, offset)`.

## Test-only measures

- `sound.rs`: voice energy in the middle of the stereo image, 100 measures a second (`FPS`), onsets to place words. Its own comment: measured against YouTube's word times on real songs it was no better than the even spread, so it is compiled only in tests (`#[cfg(test)] mod sound`).
- `eval.rs` (`#[cfg(test)]`): `words_against_heard` reports median and 90th percentile errors of word times (numbers only, never words) against a reference made from heard captions.
