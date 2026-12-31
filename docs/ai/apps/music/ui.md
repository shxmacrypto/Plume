# music: the window (pages, controls, menus, dialogs, keys)

Read this when you change anything the person sees or clicks in Plume Music's window: layout, pages, the player bar, "Now playing", menus, dialogs, keyboard shortcuts, drag and drop, hit testing.

Files: `src/ui/mod.rs` (`App`, `View`, `Panel`, `Hit`, `Drag`, `MenuAct`, `Modal`, `ImportStage`, keys, events, tick), `src/ui/paint.rs` (frame: sidebar, top bar, player bar, side panel, menus, dialogs, toast), `src/ui/views.rs` (pages, `act` = what clicks do, drags, menus), `src/ui/now.rs` ("Now playing"), `src/ui/settings_view.rs` (Settings page), `src/ui/draw.rs` (text, rounded pictures, glows, icons `ic`), `src/ui/anim.rs` (`Spring`, ramps), and the feature files (`jam.rs`, `lyrics.rs`, `queue.rs`, `order.rs`, `recap.rs`, `foryou.rs`, `homemix.rs`, `community.rs`, `artist.rs`, `devices.rs`, `phone.rs`, `stage.rs`, `overlay.rs`, `liquid.rs`, `viz.rs`, `clips.rs`, `cross.rs`, `eq_view.rs`).

## Layout constants (`ui/mod.rs`)

`SIDEBAR_W` = 216 (the suite's), `SIDEBAR_SMALL` = 76 (setting `sidebar_small`, `Hit::SidebarToggle`), `PLAYER_H` = 92, `TOP_H` = 64, side panel `App::panel_w`: 26 % of the window between `PANEL_W` = 340 and `PANEL_MAX` = 440 (none under 980 px), `ROW_H` = 58 (song rows). Window buttons: `Canvas::window_buttons` (`Hit::Min`, `Max`, `Close`).

## Shared controls

Buttons, switches, choices, drop-downs, sliders of the settings, dialogs, toasts, cards, rows, badges come from plume-ui's `parts` ([parts.md](../../crates/plume-ui/parts.md)). `Pal::skin` is the `Theme` they are drawn with (`set_accent` keeps both together); over the picture of "Now playing" it is `Pal::over()` (white accent), given by `c.skin(..)` around `paint_now`. Helpers of `App` in `ui/paint.rs`: `icon_btn` (round, name from `name_of`), `icon_fill_btn`, `like_btn`, `pill` / `button`, `slider` (thin line: song, volume), `play_pause`, `repeat_btn`, `dialog`, `dialog_field`; in `ui/views.rs`: `panel_card` (card, or glass with Liquid glass), `big_title`, `section`, `play_btn`, `per_row`. They squeeze with Liquid glass. **Every control without a word needs its name in `App::name_of`**: tooltip and screen readers.

What is out of the keyboard's reach (behind a menu, a dialog, "Now playing"): `App::cover_controls`, or `Canvas::veil`.

## Hit testing

Each paint rebuilds `hits` (rectangles → `Hit`). Press stores `pressed`; release on the same `Hit` runs `App::act(hit, point)`; a press that moves starts a `Drag` (`drag_start`: `Seek`, `Volume`, `Slider(name)`, `EqBand(i)`, `Scrollbar`, `Rows(rows, point)` for playlist songs, `Queue(from, point, key)`). Right-click: song rows → song menu, sidebar playlists → playlist menu, queue rows → queue menu. Mouse back/forward buttons and Alt+Left/Right: history (`back`, `fwd`, with scroll positions). In test builds hit ids are the `Debug` text of `Hit`.

## Sidebar

Home, Search, Recap; "Library": Songs, Albums, Artists, Liked songs, Downloads; then playlists (`Hit::NavPlaylist(id)`, scrollable when long: `side_scroll`), "New playlist" (`Hit::NewPlaylist`), "Import a playlist" (`Hit::ImportOpen`). Small: icons only, names as tooltips.

## Top bar

Back/Forward (`Hit::Back`, `Hit::Forward`), search box (`Hit::SearchBox`; typing searches after a short pause via timer `TYPED`; Enter searches now and remembers it; a pasted service link opens Import), suggestions (`Hit::Suggestion(i)`), recent searches (`Hit::Recent(i)`).

## Pages (`View`)

| View | Content |
|---|---|
| `Home` | greeting; tiles (Liked songs + up to 7 playlists; 3, 4 or 5 a row, a row begun is filled with the last albums); first-run help; home mixes ([internals-foryou-mixes.md](internals-foryou-mixes.md)); "Recently played"; community playlists row; "Made for you" (song radios as cards: "Radio · <artist>", "Similar songs"); "Recently added" albums (12) |
| `Search` | results (YouTube Music songs, the person's own matches), errors; with nothing typed: "For you" rows and mixes (`Hit::ForYou("refresh"|"save"|"switch")`) |
| `Songs`, `Liked`, `Downloads` | song lists, with a field and a sorting (below) |
| `Albums`, `Artists` | grids of the library's albums / artists |
| `Playlist(id)`, `Album(key)` | header (Play all `Hit::PlayAll`, Shuffle `ShuffleAll`, Download all `DownloadAll`, menu `HeaderMore`) and rows; playlists can be reordered ([internals-playback-queue.md](internals-playback-queue.md)) |
| `Artist(name or "name\u{1}id")`, `Release(id)` | YouTube Music artist / album pages ([internals-artist-pages.md](internals-artist-pages.md)) |
| `Made(id)` | a home mix, For-you mix or community playlist (`MadeView`) |
| `Recap` | [internals-recap-history.md](internals-recap-history.md) |
| `Accounts` | one card a service, files, songs being found ([internals-accounts.md](internals-accounts.md)); `Hit::Acc(On)` |
| `Account` | the Plume account: signing in, or state, devices, ways to sign in, leaving ([internals-account.md](internals-account.md)); `Hit::Me(On)`. The page of the first start (`paint_first`) is drawn alone in the window |
| `Settings` | groups: Appearance (with the language), Now playing, Lyrics over games, Playback (incl. For you, Listening history, Version to prefer, Replace in my playlists), Equalizer, Downloads and storage, Cache, Tools, Jam, Phone, Accounts, Lyrics translation, Keyboard shortcuts; the app version at the bottom |

Lists of songs (`Songs`, `Liked`, `Downloads`, `Playlist`): `Hit::Find` (field: title, artist, album, accents ignored; Ctrl+Shift+F; Enter plays the first, Down goes into the rows, Esc empties then closes), `Hit::SortBy` (menu: own order, title, artist, album, duration, recently added, tempo: the tempo and the key then take the place of the album) and the column titles (`Hit::SortCol`). See [internals-playback-queue.md](internals-playback-queue.md). The "Album" column is drawn only when a song of the list has an album.

Rows of cards (`cards_grid`): `per_row` picks a number of columns that fills every row when cards stay between 148 and 320 wide, else about 176.

Song rows: `Hit::Row(i)` (select; double-click/Enter plays), `RowPlay`, `RowLike`, `RowMore` (menu), `RowDownload` (state icon: queued/running/failed). Cards: `Hit::Card(i)`, `CardPlay(i)`. Artist names are links (`Hit::ArtistLink`).

## Player bar

Cover (`Hit::NowOpen`), title, artists, like (`LikeNow`, beside the words); Shuffle, Prev, Play-Pause, Next, Repeat, seek bar (`Seek`, drag); at the right three groups: the panel's (Jam `JamBtn`, lyrics `LyricsBtn`, queue `QueueBtn`), the sound's (sleep timer `Timer`, "Play on" `Outputs`, mute `Mute`, volume `Volume`, drag or wheel; [internals-audio.md](internals-audio.md)), the whole window (`NowOpen`). When the bar is narrow the Jam gives way, then the timer (it is then in the "Play on" menu).

## Side panel (`Panel`)

`Lyrics` (Ctrl+L), `Queue` ("Next up", drag to reorder, `QueueRow`, `QueueRemove`, `QueueClear`), `Jam`. Chosen by the bar buttons; remembered as `show_lyrics_panel` for lyrics.

## "Now playing" (`ui/now.rs`)

- The bar's cover grows into a full-window view (spring `now_p`, `OPEN` = 0.43, `CLOSE` = 0.36) and goes back on click (`NowCover`, `NowClose`) or Esc. F11 toggles full screen (and opens Now playing).
- Background per setting `background` (menu `NowBackground`: the 14 choices of `settings_view::backgrounds()`), the music video, animated cover, GIF, visualizer.
- Tabs beside the cover (`NowTab(Panel)`, glide `GLIDE` = 0.42): lyrics or queue (setting `now_panel`); Ctrl+L toggles the lyrics there.
- Stage button (`Stage`, key K) and its style (`StageStyle`).
- Lyrics controls: line click jumps (`LyricLine(i)`), "…" menu (`LyricsMore`), buttons `Lyrics("again" | "others" | "import" | "hide" | "auto" | "earlier" | "later" | "translate" | "latin")`.

## Menus (`MenuAct`)

- Song: Play next, Add to queue, Like, Download (not for files), Song radio (YouTube songs), Go to album, Go to artist (one entry per artist when several), Show in folder (files), Song details, Copy link (streams), Move to top / Move to bottom / Remove from playlist (inside a playlist), "Add to playlist" with "+ New playlist" and as many playlists as fit (`menu_room`: 22 px lines), the rest in a further menu (`MorePlaylists`). A song of a Jam only known by its name has no Like, Download or "Add to playlist".
- A sorting (`MenuAct::Sort`), ticked.
- Signs and ticks are given by `Line::of` (`ui/paint.rs`) from the `MenuAct`; labels may keep a leading `♥`, `♡`, `✓` or `+`, which is not drawn.
- Several songs picked: move to top/bottom, remove, queue them (`many_menu`).
- Playlist: Download all, Share on Plume Music, Rename, Delete playlist (asks first: `Modal::DeletePlaylist(id)` titled "Delete playlist" with the playlist's name; OK runs `App::delete_playlist`).
- Queue row: Play next, Remove from the queue.
- Sleep timer, "Play on" (outputs, ticked; Bluetooth devices to connect; Windows' Bluetooth page `ms-settings:bluetooth` and other devices `ms-settings:connecteddevices`), background, language (`Lang`), Jam person (make host, remove).
- Menus take Up/Down/Enter/Esc (`menu_key`); the menu key or Shift+F10 opens the menu of the selected song.

## Dialogs (`Modal`)

`Import { stage }` (Link → Reading → Scrolling → Matching → Done / Failed), `NewPlaylist { with }`, `Rename(id)`, `DeletePlaylist(id)`, `Tools` (install yt-dlp / FFmpeg), `Lyrics` ("Other lyrics…"), `Jam(Ask)` (name, link, join confirmation, end), `Share` (community), `Smart` (the rules of a smart playlist), `Song` ("Song details"). A menu opened by a dialog is drawn over it. One text field (`edit_for` = `modal`, `search`, `share_desc`, `share_by`, `smart::FIELDS`) is a native edit placed over the drawn field. `edit_now` draws it in the same frame: while music plays Windows keeps putting its drawing off, and what was under it would show. Esc closes; closing an import in progress stops it. Toasts (`say`) last 4 s; with "Undo" (`say_undo`, `Hit::ToastUndo`) 8 s.

## Keyboard (`App::key`)

| Keys | Action |
|---|---|
| Space, media Play/Pause (0xB3) | play / pause |
| Ctrl+→ / Ctrl+←, media Next/Prev (0xB0/0xB1) | next / previous (previous after 3 s restarts) |
| Shift+→ / Shift+← | +10 s / −10 s |
| Ctrl+↑ / Ctrl+↓ | volume ±5 % |
| Ctrl+F, Ctrl+K | search |
| Ctrl+Shift+F | the field of the list on screen |
| Ctrl+L | lyrics panel (in Now playing: its lyrics tab) |
| Ctrl+S / Ctrl+R | shuffle / repeat |
| Ctrl+I | import a playlist |
| Ctrl+M | mini player |
| Alt+Enter | "Song details" of the song picked, else of the one playing |
| Ctrl+N | new playlist ("My playlist #n") |
| ↑ / ↓ (+Shift), Ctrl+A, Enter | select songs, play the selected |
| Alt+↑ / Alt+↓ | move the selected songs in their playlist |
| Ctrl+Z | undo the last move or removal (playlist, queue) |
| Tab | first press: the queue when shown (↑/↓, Delete, Enter, Alt+↑/↓); then every control in turn with a ring (Shift+Tab back). Song rows, queue rows and lyric lines are one stop each: `App::ring_list` tells whose the arrows are from `Window::ring` |
| Menu key, Shift+F10 | menu of the selected song |
| F11 | full screen Now playing |
| K | stage (in Now playing) |
| L | like the song playing |
| Alt+← / Alt+→ | back / forward |
| Esc | cancel drag, close menu/dialog, leave stage, full screen, queue selection, Now playing, multi-selection (in that order) |
| Ctrl+Shift+L (global) | lyrics over games |

The Settings page lists 20 of these. Its cards are data: `SetRow` + `Ctl` (`ui/settings_view.rs`), drawn by `set_card`, each row as high as its words need; `group` remembers where each group is for the buttons at the top (`Hit::Group`).

## Accessibility and motion

`App::reduced()` = setting `reduce_motion` or Windows' "show animations" off: no visualizer motion, no stage shake, scrolling jumps, glass does not bounce. Text sizes follow plume-ui fonts; long translations are measured (`laid` in tests).
