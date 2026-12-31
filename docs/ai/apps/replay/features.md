# replay: features

Read this when you need to know what Plume Replay can do, its limits and its defaults.

## Keeping and saving

| Feature | Item | Limits, default |
|---|---|---|
| Notices a game by itself | `src/games.rs` | by its folder in a store, Windows' own list of games, a table of known programs; else it asks once |
| Keeps the last moments in memory | `src/engine/` | 15, 30 s, 1, 2, 5 min; 1 min by default |
| Saves them on a key | `App::key` | Alt+F8; also from the sidebar, the icon near the clock, `--save` |
| A game that closes can still be saved | `Seen::Gone`, `App::gone` | for 3 minutes, unless another game takes its place |
| Quality | `encode::bits` | Lighter, Normal, Best (12, 20, 35 Mbit/s at 1080p 60); Normal |
| Height at most | `convert::size_for` | 720, 1080, 1440, as the game; 1080. Never larger than seen on the screen |
| Same shape as on the screen | `card::wider`, `convert::seen` | on, off; on. A desktop in 1440 × 1080 on a screen of 1920 × 1080 gives clips in 1920 × 1080 |
| Frames per second | `Settings::fps` | 30 or 60; 60 |
| Sound of the PC | `sound::Pc` | everything, the game only, nothing; everything |
| Microphone | `Settings::mic` | off by default; which one, how loud, also on a track of its own |
| Pointer in the clips | `Settings::pointer` | off; the setting shows only where Windows can capture a window without a border |
| Keeps the main screen when no game runs | `Settings::screen` | off; the page warns that private things can then be in a clip |
| A sound, or a word over the game, when a clip is saved | `src/chime.rs`, `src/toast.rs` | sound on, word off. Failures and questions are always said, except over a game that holds the whole screen for itself: no word is shown there, and only a press that saved nothing is heard |
| Disk full, or a folder that refuses | `NotSaved::Full`, `NotSaved::Disk` | the clip stays in memory; the next press tries again, and so does the end of the app (three clips at most). Until then the key is for that clip: it does not also say that a program is a game, and nothing is asked. A key alone is given back to the other programs ten minutes after the last press (`HOLDS`); the icon's menu still saves the clip |
| Chosen folder not reachable | `flow::store` | the clip goes in the usual folder, and this is said; it stays in the list (`guests.json`) |
| What a clip lacks is said | `Clip::doubt`, `App::miss` | a game that gives no picture or a black one: said over it, and its clips are kept with the sound of a failure, not said saved. A missing microphone or sound: once for each game |

## Library

| Feature | Item | Limits |
|---|---|---|
| Clips by day, by game, favourites, search | `src/ui/home.rs` | the folder is the truth: one folder per game, `.mp4`, one level |
| Rename, delete, show, copy, drag out | `src/ops.rs`, `src/library.rs` | deleting goes to the Recycle Bin or does not happen; drag only copies |
| Open in Plume Cut | `ops::open_in_cut` | only if it is installed beside |

## One clip

| Feature | Item | Limits |
|---|---|---|
| Plays, one picture at a time, full screen, loops the part kept | `src/video.rs`, `src/ui/clip.rs` | the first sound track only |
| Cuts | `src/ui/clip/cut.rs` | start on a whole picture, end anywhere, one second at least |
| Trim this clip | `Do::Trim`, `Then::Place`, `ops::trim`, `Library::replace` | the part is written beside, then the whole clip goes to the Recycle Bin and the part takes its name; the number and the star stay. A clip that cannot leave its place (open elsewhere, no bin on that disk) stays, and the part is one more clip |
| Copy this frame | `ops::picture`, `video::still` | the picture the player shows, read again from the file as large as it is, by a worker; PNG and `CF_DIB`. The image alone, not a file beside it: some chats would paste both |
| Copy under a size | `Make::Under` | 10, 20, 50, 100 MB; 20. At most three encodings, then "Too long for that size" |
| For phones | `Make::Tall` | 9:16, the frame slides left and right |

## First start, state, cost

- First start: the key, the length, the microphone, start with Windows, the folder, and "Try it" (five seconds of the screen saved as a clip named "Trial"). Nothing is captured before "Get started", except this trial.
- The sidebar and the icon near the clock say the state with a shape and words, not only a colour.
- The settings page shows what the app costs now (processor, graphics card, memory), measured every two seconds.

## What it does not do

No overlay to open in the game, no account, nothing online, no recording that goes on for hours, no streaming, no automatic clips (a kill, a goal), no deletion of old clips by itself.
