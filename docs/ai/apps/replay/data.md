# replay: data

Read this when you touch a file, a setting, a name of clip, or what must survive an update.

## Files

| Place | What |
|---|---|
| `%LOCALAPPDATA%\Plume\Replay\settings.json` | the settings. Not readable: moved aside with `.bad`, defaults take over; if it cannot even be moved, nothing is saved this time (`Settings::hold`) |
| `…\library.json` | length and size of each file already opened. A cache: may be deleted at any time |
| `…\stars.json` | favourites, with what tells the file again when it was moved or renamed |
| `…\guests.json` | the whole paths of clips saved in the usual folder because the chosen one could not be reached: they stay in the list after a restart. Those that are gone, or found in the folder chosen since, are left out (it is read one level deep: deeper, they stay here) |
| `…\thumbs\` | small pictures. May be deleted. Those of a clip that is gone go too, wherever it was deleted (`App::sweep`) |
| `…\copies\` | files made to be pasted ("under 20 MB", a part). Deleted after two days: a late paste still finds them. What was left of one that was cut short goes with them |
| `Videos\Plume Replay\<game>\<game> 2026-12-22 14.03.22.mp4` | the clips. Another folder can be chosen |
| `*.plume-tmp` beside the clips | a file being written. What a power cut left goes after an hour |

`PLUME_REPLAY_DIR` puts the first ones in `data\` and the clips in `Videos\Plume Replay\` inside that folder.

There is no database: the list is made from the folder each time. Clips moved, renamed or deleted elsewhere are simply seen as they are. One level of folders, one per game, `.mp4` only. Files that are only in the cloud are listed but never opened. The app deletes a clip only when it is asked to, and only to the Recycle Bin; a disk without a bin keeps the file, and this is said.

## Names

`files::name_for`: game, date, time with dots. `files::safe` takes off what Windows refuses. `files::free_path` adds " (2)". `files::date_of` reads the date back: the format is a contract with clips already on disks.

## Registry

`HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value `Plume Replay`: `"…\plume-replay.exe" --background`. Written only by "Start with Windows", removed by `--unregister`. Plume Suite can change it too: it is read again each time a page opens or the window comes in front.

## settings.json

Every field has a default, so older and newer files load. `Settings::clean` brings a value that is not offered back to a good one.

| Key | Default | Choices, effect |
|---|---|---|
| `theme`, `lang` | `system` | `dark`, `light`; a language code |
| `asked` | false | the first start is over. Nothing is captured before |
| `on` | true | keep the last moments of games |
| `key_save` | `Alt+F8` | as `Hotkey::code` writes it and `Hotkey::parse` reads it (`src/keys.rs`); empty: no key. Plume Suite reads it for its list of shortcuts: `Keys::parse` in `apps/suite/src/pages/autostart_core.rs` must know every key |
| `length` | 60 | 15, 30, 60, 120, 300 seconds |
| `sharp` | `normal` | `light`, `normal`, `best` |
| `tall` | 1080 | 720, 1080, 1440, 0 (as the game) |
| `stretch` | true | a game that the screen stretches is stretched in its clips too |
| `fps` | 60 | 30, 60 |
| `pointer` | false | the pointer in the clips |
| `sound` | `all` | `all`, `game`, `none` |
| `mic`, `mic_id`, `mic_name` | false, empty | microphone; empty for the usual one; the name is only shown |
| `mic_gain` | 100 | hundredths; the page offers 0 to 200 |
| `apart` | true | the voice also on a track of its own |
| `folder` | empty | where clips go; empty for the usual folder |
| `small_mb` | 20 | 10, 20, 50, 100 (millions of bytes) |
| `chime`, `volume` | true, 60 | the two sounds: a clip is saved, a press saved nothing (`chime::saved`, `chime::failed`) |
| `toast` | false | the word of a saved clip |
| `screen` | false | keep the main screen when no game runs |
| `games` | empty | `exe`, `name`, `take`: what the person said of a program |
| `met` | empty | programs already asked about: asked once |
| `player` | 80 | volume of the player |
| `win` | none | place of the window |
| `told` | false | "still there, near the clock" was said |

## What is never written

Nothing of a game is on the disk before a clip is asked. The names of the programs that are open are only read to be shown, or kept in `games` and `met` after a question or a choice.
