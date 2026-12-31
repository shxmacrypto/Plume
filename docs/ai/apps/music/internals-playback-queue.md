# music: playback, queue, order, crossfade on screen, media controls

Read this when you change how songs are started, the queue (shuffle, repeat, next, autoplay, search radio), the gap between songs, loudness normalisation, the sleep timer, playlist and queue ordering, the visual crossfade, Windows' media overlay, taskbar buttons or the Today line.

Files: `src/ui/player.rs` (play, queue, shuffle, repeat, prepare next, autoplay, `on_note`, `save_queue`, `restore_queue`, `update_smtc`), `src/ui/queue.rs` (queue panel ordering), `src/ui/order.rs` (playlist ordering, selection, undo), `src/order.rs` (pure list operations), `src/ui/cross.rs` (crossfade on screen), `src/smtc.rs`, `src/taskbar.rs`, `src/today.rs`. Engine: [internals-audio.md](internals-audio.md).

## Window state

`queue: Vec<String>` (library keys), `qpos`, `unshuffled: Option<Vec<String>>` (order before shuffle), `context` (shown "Playing from"), `queue_from` (a playlist the queue follows), `cur: Option<(engine id, key)>`, `prepared: Option<(engine id, key)>`, `loading: Option<key>`, `load_gen` (a newer request cancels older answers), `resolving` (keys being fetched ahead; `"radio"` for autoplay).

Also: `resume: Option<(key, place)>` (the song ready to go on when Play is pressed), `start_pos` (where the song being loaded starts), `queue_over` (the last song ended, nothing is loaded in the engine), `trouble: wait::Trouble`.

## Starting a song (`App::play_at`, `play_from(i, at)`)

1. In a Jam: goes to the Jam (`jam_go`).
2. Not playable (a missing file and no stream source, or a song the library does not know any more): toast "File not found: {s}", then the next playable song (never yt-dlp per missing song).
3. `load_gen += 1`, cancels a crossfade on screen, `Cmd::Next(None)`, `on_track_change` (cover, accent, lyrics, animated cover).
4. Local file → `Cmd::Load(Spec { gain_db: gain(t), … }, true)` at once.
5. Stream that cannot be fetched (`yt::can_fetch`: no yt-dlp, and not a YouTube song or the direct way rests) → tools dialog; the song starts when the tools arrive (`tools_then`).
6. Stream → `yt::fetch_now` on a thread, and its loudness asked at the same time (`level_early`); on answer (same `load_gen`) `Cmd::Load` with the `Growth`; on error `song_failed` (below).
7. `after_start`: `lib.played` (plays + 1, `last`, `recent` ≤ 200), `send_gap`, `prepare_next`, `cache_started`, `clip_update`, queue saved soon, SMTC/Discord/Today updated.

- **Same level for every song** (setting `normalize`, default true). `gain(t)`, in dB: `Track.level` when known, else YouTube's figure already asked, else the file's ReplayGain brought to the same level, else 0. The level is −14 LUFS, YouTube's own (`loud::LEVEL`); ReplayGain aims 4 dB lower, `from_replaygain` corrects that without raising more than the tag asks.
- `level_find(t)` (from `after_start` and `prepare_next`; a song with ReplayGain is skipped): YouTube's figure (`direct::loudness`), used only to lower (`from_youtube`: a quieter song has unknown peaks); else `loud::measure` on the whole file, on a thread behind everything, one song at a time (BS.1770: K-weighting, gates, highest sample). A quiet song is raised at most 9 dB and never past −1 dB of its peaks. Kept in `Track.level`.
- Found while the song plays: `Cmd::Gain { id, db, always: false }` to whatever id the song has **by then** (Next pressed during the measurement starts it again under another id), a glide of about a second. The engine ignores it once `LEVEL_LATE` = 8 s of the song were heard (`Source::heard`, not its place: a Jam joined in the middle starts at 90 s); the level is then used the next time. The setting's switch sends `always: true`.
- `Track.level` is cleared when the sound changes (`library::retag`, `upsert`: another length, ReplayGain, path or video).
- `send_gap`: `Cmd::Gap(0)` when `gapless` (default true) or in a Jam, else `PAUSE` = 2.0 s (like CD tracks); ignored by the engine while a crossfade is set.
- Crossfade: setting `crossfade` (seconds, 0 = off) → `Cmd::Crossfade`.

## Next song

- `next_index`: repeat one (`repeat` = 2) → the same; else qpos + 1; at the end, repeat all (`repeat` = 1) → 0; else none.
- `prepare_next`: none → `Cmd::Next(None)` and `autoplay_more`. Local → `Cmd::Next(Some(spec))`. Stream → `yt::fetch` ahead on a thread so the next song starts without yt-dlp's delay. Not in a Jam (the Jam decides). The answer is used if that song is still the next one and no other song is being loaded. An error (also of the radio of autoplay) is tried again after 15, 30, 45, 60 s (`ahead_failed`); while the network is away the tries are not counted.
- `on_note`: `Crossing(id)` of the prepared song → `cross_start`; `Started(id)` of the prepared song → qpos moves, it becomes `cur`, `after_start`; `Ended(id)`: a prepared song takes over (`Cmd::TakeNext`, for one told to the engine a moment too late); else, if another song was asked for and is loading, that one starts; else `play_at(next)`, or `queue_over` at the end. `Failed` → the cached copy is deleted (a damaged download), `song_broke`. `OutputLost` → "Play on" falls back (`output_lost`). In a Jam everything goes to `jam_note`.
- `skip(dir)`: Previous after 3 s restarts the song; repeat all wraps.
- `seek_by(d)` (Shift+Left/Right ±10 s) clamps to length − 1 s.

## When a song cannot be had (`ui/wait.rs`)

- `yt::reachable(track)` asks the song's own service (any answer counts). **No answer: the network is away.** `trouble.wait` keeps the song and its place, the bar says "Waiting for the connection…", the queue does not move; the service is asked again every `AGAIN` = 5 s, then `play_from(qpos, place)`. Play/Pause while waiting stops it (`stop_waiting`: the song stays in `resume`). Asking for any other song cancels it.
- A song that breaks off while it plays (`song_broke`): the same, at its place; if the network is there it is fetched again once per place (`worth_a_retry`).
- The song itself fails: the next one, `IN_A_ROW` = 3 songs at most (`FILES_IN_A_ROW` = 25 for files), then it stops with one message. `song_sounds` (engine `Ready`) resets the count. YouTube refusing every way (`yt::REFUSED`) is not the song: it stops at once at this song, which Play asks for again. With nothing after it in the queue, the song stays in `resume` at its place (`wait_for_play`): Play tries it again (a file another program held, a drive that was away).
- No output to play on (`output_tick`: `device_ok` false for `NO_OUTPUT` = 3 s while a song plays, and no Bluetooth device being connected): said once, and the song is paused at its place, so that Windows, Discord and the history do not go on. In a Jam it is only said. The sound does not start again by itself when the output is back: the person presses Play.

## Last time's song

`restore_queue` puts the song at `pos` in `resume` with its place (`place_to_resume`: from the start when it was under 3 s or within 10 s of the end). It is shown in the bar like a song paused there (`current()`, `shown_position` → `song_place()`); a click on the bar moves the place; Play fetches it and goes on. `song_place()` is what is written in `queue.json`, every 30 s while a song plays.

## Shuffle and repeat

- `toggle_shuffle` (Ctrl+S, setting `shuffle`): keeps `unshuffled`, puts the current song first and mixes the rest (Fisher–Yates with an xorshift seeded by Windows random bytes). Off: `order::in_order_of` restores the old order; songs queued meanwhile stay after. `play_list` with shuffle on: the chosen song first, the rest mixed.
- `cycle_repeat` (Ctrl+R): 0 off → 1 all → 2 one.
- Both refused in a Jam ("Shuffle and repeat are off in a Jam.").

## Autoplay and search radio

- `autoplay` setting (default true). `autoplay_more`: when the queue's end is near (no next index), not in a Jam, repeat off: `yt::radio(<last song's video id>)` → up to 15 new songs appended (`versions_in`: preferred version, no explicit when not allowed).
- Playing a search result (`play_search`, autoplay on): that song alone, then its radio (seed: its id, or `find_match`); up to 30 songs not the same song again (`again`: same title and main artist); context "Radio · <title>". No radio: the rest of the results.
- "Song radio" and the radio cards of Home (`start_radio`): the song asked for, whatever its version, then its radio through `versions_in`.

## Queue persistence (`queue.json`)

`{ queue, pos, context, from, at, unshuffled }`, written at close and when `queue_dirty` (each song start, edits) while nothing animates. During a Jam the person's own queue is saved instead (`jam_saved`). Written with `library::write_atomic`. Its songs stay in the library at the next launch even when they were only seen (`library::queued`). `restore_queue` ignores a damaged file (empty queue, nothing else changes), keeps only keys still in the library (`still_known`: `pos` follows its song; when that one is gone, the next, from its start) and prepares the cover/lyrics of the song at `pos` (not started, see "Last time's song").

## Sleep timer

Menu (`sleep_items`, `Hit::Timer`): "Stop in 15/30/45/60/90 min", "End of song", "Off". `sleep_at` checked each tick: leaves a Jam (the others go on) and pauses. `sleep_end_of_song`: the next hand-over or end pauses.

## Putting songs in order

- Only in a playlist (`order_block` explains otherwise). Selection: click, Ctrl+click, Shift+click, Up/Down, Shift+Up/Down, Ctrl+A. Drag (`Drag::Rows`) with a drop line; the list scrolls within `EDGE` = 70 px of its edges. Alt+Up/Down moves one place (`nudge`). Menu: to the top / bottom (`MenuAct::MoveEnd`), remove (`RemoveMany`), queue them (`QueueMany`).
- `order::move_rows` puts the selected rows together before a position. Not while the list is searched or sorted (`arranged`).
- Undo (Ctrl+Z, or "Undo" on the message: `undo_last`), the last `UNDOS` = 30 of `undos`: `Undo::List` (a move, or songs removed from a playlist) and `Undo::Queue` (songs removed, "Clear queue"; forgotten when another list is played, never in a Jam). `order::put_back` returns removed songs beside those they followed, whatever changed since; in the queue never before the song playing.
- `queue_follows`: a queue playing that playlist takes the new order in the places its songs hold (`order::queue_in_order`), songs queued by hand stay.
- Queue panel ("Next up", `ui/queue.rs`, `QROW` = 58 px rows): drag (`Drag::Queue`, `EDGE` = 56 px), Up/Down, Delete removes, menu "Play next" / "Remove from the queue", Tab enters the queue when shown, Enter plays. The song playing stays where it is.

## Finding and sorting in a list

`list_name()` says whether the page has them (Songs, Liked, Downloads, a playlist). `rows_all` is the list itself, `rows` what is shown, `rows_at[row]` where that row is in `rows_all`: **anything written to a playlist uses that place, never the row** (`remove_rows` takes places). `arrange_rows` makes `rows` again when the field (`find`) or the sorting (`Settings::sorts`) changed. Playing a row plays the whole list in the sorting shown, even when the field hides songs (`rows_playing`); Play and Shuffle play what is shown. A sorted playlist's queue does not follow the playlist's order (`queue_is_page`).

## Crossfade on screen (`ui/cross.rs`)

The picture follows the sound: `Status.fade.t` from the engine drives everything (`Crossing { from, to, landed, t, … }`). The going song's clip dissolves into the coming one's, lyrics cross (`lyr_dy`, `lyr_rest`; the coming words fade in over `WORDS_IN` = 0.4 s when late; the going words wait at most `WORDS_WAIT` = 2.5 s), covers, titles, colours (`cover_colors` mixes by `kx`) and accent follow. Before `Note::Started` the coming song's clip and lyrics are the "other" side (`clip_other`, `lyr_other`); at the hand-over the sides swap. `cross_cancel` when another song is asked.

## Windows' media overlay (`smtc.rs`)

Setting `notify` (default true) creates `Smtc` (`SystemMediaTransportControls` for the window): title, artist, album, cover file from the cover cache, play/pause state (without a cover: no picture); media keys and overlay buttons (play, pause, next, previous) work while the app is in the background. Play is ignored while a song is still loading. Switching `notify` off drops it (disabled at once). The song is told on one thread (`follow`), in order, only the last of several waiting: Windows opens the cover's file.

## Taskbar buttons (`taskbar.rs`)

Previous / Play-or-Pause / Next under the window's preview (`ITaskbarList3`, ids `PREV` = 0x5001, `PLAY` = 0x5002, `NEXT` = 0x5003). Given when Windows sends `TaskbarButtonCreated` (again after Explorer restarts). Icons drawn in code from convex shapes, at the small-icon size for the window's DPI, white or dark depending on `SystemUsesLightTheme` (HKCU `Software\Microsoft\Windows\CurrentVersion\Themes\Personalize`), redrawn on `WM_SETTINGCHANGE` / `WM_DPICHANGED`. Previous and Next are disabled when the queue is empty; Play stays enabled.

## Today line for Plume Suite (`today.rs`)

`plume_ui::today::publish(data_dir, lines)`: "playing" (title, artist, start, expected end) or "paused"; written only when the song, play/pause, or the expected end (a seek, > 15 s difference) changes. At close: "last played". Nothing while a song is still loading.
