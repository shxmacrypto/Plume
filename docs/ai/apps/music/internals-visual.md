# music: the shape of a song, the mini player, smart playlists, song details, the listening calendar

Read this when you change the seek bar's waveform, tempo and key, the mini player, smart playlists, the "Song details" card or the calendar of the Recap.

## The shape of a song (`src/wave.rs`, `src/beat.rs`, `src/ui/wave.rs`)

- `wave::of(track, file)` reads the whole file once (`loud::walk`, as the player plays it) and gives a `Shape`: `dur`, `loud` (what "Normalize volume" needs: one reading for both), `bpm`, `key`, `bins` (`BINS` strengths, 255 the strongest). Kept in `waves\*.shape`; a song over 30 minutes is not kept. One song at a time (`turn`), below normal priority. Blocking: only on a thread. Its last argument says whether the song is still wanted (`wave::wanted`, list made at each tick by `waves_wanted`): a song skipped is given up (`loud::GIVEN_UP`), waiting or half read, and asked again if it comes back.
- `beat::Finder` estimates the tempo and the key from the same samples; `0` / `None` when it is not clear (never a guess shown as a fact). `beat::key_name`: "Am", "F♯".
- `App::shape_now` asks for the shape of the song on screen (`shape_ask`), `seek_bar` draws it (else the plain line), `paint_seek_tip` tells the time and the line of the lyrics under the pointer. The bars are an alpha picture made once per size (`Masks`) and tinted in three parts: no path is drawn at each image.
- `App::tempo_learned` keeps tempo and key with the song (`Track.bpm`, `Track.tone`) for the sort by tempo (`Sort::Tempo`: a column, or the end of the artist's line in a narrow window) and the smart playlists. A song never played has none.
- Setting `seek_wave` (on). Off: nothing is read for the bar (the loudness still is, when `normalize` is on).

## The mini player (`src/ui/mini.rs`)

- A second window of the same thread (`window::create_popup`), over the others, made when it opens and destroyed when it closes: closed, it costs nothing. `App::mini_toggle` (its button in the player bar and in "Now playing", Ctrl+M, the fourth button of the taskbar picture, the menu of the phone's tray icon).
- Three shapes (`Form`): strip, card, big cover; changed with its button, M, its menu, or by pulling an edge (`WM_SIZING` → `Form::pulled`). Kept: `mini_form`, `mini_w`, `mini_at` (pixels; a place no longer on a screen is not used), `mini_lines`.
- The main window tells it what to show (`mini_tick` → `Shown`) and it draws again only what changed; what is pressed goes back as an `Ask`. It never reads the library or the engine itself. The card keeps the last line free for the words being sung only when the song has timed lyrics (`timed`).
- Opening it minimises Plume Music; "Back to Plume Music", a double click, Ctrl+M or Esc closes it and brings the window back.

## Smart playlists (`src/smart.rs`, `src/ui/smart.rs`)

- `Playlist.smart: Option<Smart>` holds the rules; the songs they give are written in the playlist's own `tracks`, so all that reads a playlist reads this one. `Library::fill_smart` fills them again: before the library is written (`tick`), when the playlist's page is made (`refresh_rows`), once a day.
- `Rule { field, other, value }`: twelve fields (`FIELDS`), `other` is the second of the two ways of the field. Fields are stored by name: one of a later version is kept and left aside (`Rule::field` = None). A rule not finished is left aside too, and not kept by "Save". A number nobody knows (year, tempo, length) follows no rule, in either way.
- It chooses from `Library::mine` (files, liked, played, in an ordinary playlist), never from what another smart playlist holds. "For you" and the home mixes do not count smart playlists.
- Not changed by hand: `App::smart_refuses` (adding, removing), `order_block`, no "Move to" / "Remove from" lines, not among "Add to playlist". "Keep as an ordinary playlist" (`smart_keep`) drops the rules and keeps the songs.
- The dialog (`Modal::Smart(Ask)`, `Hit::Smart(On)`): one native field at a time (`smart::FIELDS` are the names `edit_for` takes), drop-downs are the app's own menu (`MenuAct::Smart(Pick)`), drawn over the dialog; the native field is hidden while one is open. At most `MOST` = 5 rules. Tab leaves a field for the next control, as in the pages.

## Song details (`src/facts.rs`, `src/ui/song.rs`)

- `Modal::Song`, from a song's menu or Alt+Enter (the song picked, else the one playing). `facts::read` opens the file (or the cached copy) on a thread and walks its packets without decoding: codec, lossless or not, rate, bits, channels, bit rate of the sound alone. Then the shape, read whole if it was never made.
- Only what is known is said: a song not on this PC yet says "Known once the song has played". Nothing goes online.
- Output and equalizer lines only for the song playing.

## The listening calendar (`recap::year_days`, `recap::day_songs`, `src/ui/calendar.rs`)

- A square a day (local days), its colour by quarters of the fullest day of the year; a day with only skips is empty. Made again when the history grows, the year or the day changes (`Calendar::made`).
- A day chosen (`Hit::Day(days since 1970)`) lists its songs after the top songs in the page's rows: `recap_keys` = top songs, then the day's. `recap_playing` keeps the two apart: playing a top song never goes on into the day.
- Keyboard: the squares are one group of choices (one Tab stop, arrows from a day with music to the next).
