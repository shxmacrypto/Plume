# replay: interfaces

Read this when you call Plume Replay from outside, drive it from a test, or change what its threads tell the window.

## Command line

| Argument | Effect |
|---|---|
| none | the window, or that of the one already running |
| `--background` | only the icon near the clock; does nothing if already running |
| `--save` | saves the last moments, as the key does |
| `--pause`, `--resume` | keeps nothing, or keeps again (the "on" setting, written) |
| `--settings` | the window, on the settings |
| `--quit` | quits; clips being written are finished |
| `--unregister` | no more start with Windows, and quits (used by the uninstaller) |

`--save`, `--pause`, `--resume`, `--quit` do nothing when Plume Replay is not running. Arguments reach the running one as text, one per line, by the window mark `PlumeReplayWindow` (`window::find`, `App::asked`).

Test builds only: `--bench`, `--many`, `--load`, `--game`, `--make`, `--memory`, `--shaders`, `--mics` ([tests](tests.md)).

## Other programs

| With | What |
|---|---|
| Plume Suite | installs and updates it; shows its key (reads `key_save`) and its start with Windows |
| Plume Cut | `plume-cut.exe <clip>`, only if it is in the same folder |
| Plume FEx | "Show in folder" uses it when it is the one that opens folders, else Explorer |
| Windows | `CF_HDROP` in the clipboard (a frame of a clip: "PNG" and `CF_DIB`), drag as a copy, Recycle Bin |
| Network | none |

## Messages to the window (`src/msg.rs`)

Any thread calls `msg::post(Msg::…)`; `App::hear` receives it on the window's thread. A message is lost when the app is closing.

| `Msg` | From | Meaning |
|---|---|---|
| `Seen` | `games` | a game came, left, closed; or an unknown program |
| `Key(at)` | the window's own hook in `src/main.rs`, on `WM_HOTKEY` (from Windows, or posted by the thread `key`) | the key was pressed at that moment (`clock::now()`) |
| `Tell(run, …)` | `capture`, `sound` | ready, wrong, right, gone; `run` is the number of the capture |
| `Saved(result, back)` | the thread of a press | a clip is written, or not; `back` is the clip itself when the disk was full or refused it |
| `Tried` | the trial | |
| `Library` | `library` | the clips found |
| `Thumb` | `clip thumbs` | a small picture |
| `Made(n, …)` | `made` | the file of job `n` |
| `Cost` | the meter | what the app costs now |
| `Lists` | a short thread | microphones, open programs |
| `Wake` | the player, `clip facts`, the threads that ask the room left on a disk, the page of a clip that is no longer there | something new to draw |
| `Ask`, `Tray` | the window itself | the arguments this program was started with (those of a later launch come as text, `Event::Opened`); a line of the icon's menu |

From a page to the app: `Core::ask(Do::…)`. From the app to the capture: the methods of `Engine` (`pause`, `keep`, `saver`, `state`, `alive`, `held_up`, `leave`).

## Test socket (`src/test_hook.rs`)

Only with `--features test-hook` and `PLUME_REPLAY_TEST_PORT`. On 127.0.0.1, one JSON object per line, one answer per line, 20 s at most.

| `cmd` | Fields | Does |
|---|---|---|
| `state` | | page, settings, capture, clips, words said, copied files, chimes, the page's own details (`this`) |
| `hits` | | the controls: `id`, `rect` |
| `click` | `id`, `right`, `twice`, `ctrl`, `shift`, `alt` | a click in the middle of a control |
| `mouse` | `do` (`down`, `move`, `up`), `x`, `y` | |
| `wheel` | `dy`, `x`, `y` | |
| `key` | `vk`, `ctrl`, `shift`, `alt` | a key of the window |
| `type` | `text` | text in the field that is open |
| `editkey` | `vk` | a key in that field (Enter by default) |
| `set` | `key`, `value` | a setting, as its page does. Those that are not the length, the key, the folder or the look open the capture again |
| `go` | `to` (`Clips`, `Settings`, `First`) or `id` | a page, or a clip |
| `ask` | `args` | what another launch sends |
| `seen` | `what` (`game`, `unknown`, `away` (behind another window), `hidden` (in the taskbar), `gone`), `name`, `exe`, `pid`, `w`, `h`, `fps` | what the watch would tell; the game is made up (another `pid`: another game) |
| `tell` | `what` (`still`, `black`, `right`) | what the capture would tell of the game's picture |
| `press` | | the key that saves |
| `menu`; `tray` | `n` | the icon's menu; one of its lines |
| `clip` | `do` (`copy`, `drag`, `bin`, `show`, `open`, `cut`, `star`, `unstar`, `rename`; else the folder is read again), `ids`, `title` | |
| `size` | `w`, `h` | size of the window |
| `shot` | `file` | a PNG of the window, from where it is drawn; the file appears once whole |

## Environment variables

In every build:

| Variable | Effect |
|---|---|
| `PLUME_REPLAY_DIR` | moves data and clips. In test builds, deleted files go in a folder `bin` beside them, never in the Recycle Bin |
| `PLUME_REPLAY_NOACTIVATE` | the window never takes the keyboard |
| `PLUME_UI_MOTION` | `0`: no animation |
| `PLUME_REPLAY_BLT` | pictures go through the card's video processor, as on a card that cannot paint them: for a person whose clips have wrong colours |

In test builds (`test-hook`), what keeps the PC out of it:

| Variable | Effect |
|---|---|
| `PLUME_REPLAY_TEST_PORT` | port of the socket; also turns "only one at a time" off |
| `PLUME_REPLAY_HERE` | lets a test build open its window on the desktop of the person. Else it ends with code 9 |
| `PLUME_REPLAY_FAKE_AUDIO` | made-up lists of microphones and programs (the sound of a test build is made up unless `PLUME_REPLAY_LISTEN`) |
| `PLUME_REPLAY_SCREEN` | lets it capture the **real** screen. Without it, made-up pictures |
| `PLUME_REPLAY_WATCH=off` | does not look at the windows of the PC |
| `PLUME_REPLAY_KEYS=none` | asks Windows for no key |
| `PLUME_REPLAY_CLIPBOARD=off` | copies, drags, programs and folders to open are only remembered (the folder of the clips is still made); a copied frame is written in `copied.png` of the data folder |
| `PLUME_REPLAY_TRAY=off` | no icon |
| `PLUME_REPLAY_SILENT` | nothing is played; `device`: silence is given to the real device |
| `PLUME_REPLAY_RUN_KEY` | another registry key for the start with Windows |
| `PLUME_REPLAY_APPS` | folder where the other Plume apps are looked for |
| `PLUME_REPLAY_SAMPLE` | for pictures: a made-up library (a number: that many clips), the name of a made-up folder, and what a real game would weigh in place of what the pretend one does |

The person's look is kept out by `PLUME_SUITE_LANG`, `PLUME_SUITE_THEME`, `PLUME_SUITE_SCALE`, `PLUME_SUITE_ACCENT`, `PLUME_SUITE_GLASS` ([the kit](../../crates/plume-ui/api-look.md)): `tests/e2e.py` sets them.

To try one situation (test builds):

| Variable | Effect |
|---|---|
| `PLUME_REPLAY_FRONT` | whatever its value: begins with the screen way, and the watch takes the highest window (a hidden desktop has none in front); `top`: it also looks ten times a second |
| `PLUME_REPLAY_MADE_UP` | the watch finds real programs, and their pictures are made up. **Always with `PLUME_REPLAY_FRONT` when the watch is on**: a real window would be taken from its screen, the real one |
| `PLUME_REPLAY_WIDER` | the made-up game is on a screen that shows it so many times wider |
| `PLUME_REPLAY_HDR` | as on an HDR screen |
| `PLUME_REPLAY_FALLS` | as if the card had stopped answering so many times because of this program |
| `PLUME_REPLAY_HELD` | as if Windows' capture did not answer for so many seconds, each time it is asked; with a `!` after the number, nor the screen |
| `PLUME_REPLAY_OLD_SOUND` | sound as before Windows 11 24H2 |
| `PLUME_REPLAY_MUTE`, `PLUME_REPLAY_GIVES_UP` | so many encoders, the first ones, take pictures and give none back; so many tries of an export stop after 359 pictures |
| `PLUME_REPLAY_DUMB`, `PLUME_REPLAY_DUMB_PC` | `<from>-<until>`: as if the microphone, or the sound of the PC, did not answer between these seconds, counted since a sound was first asked for (`0-`: never) |
| `PLUME_REPLAY_SLOW` | the disk takes that many seconds before each clip, and before the folder of the clips is opened |
| `PLUME_REPLAY_FILLS` | as if the made-up game had a window, in front, that fills its screen |
| `PLUME_REPLAY_BLACK`, `PLUME_REPLAY_STILL`, `PLUME_REPLAY_FLASH`, `PLUME_REPLAY_BUSY` | the made-up game is black; stops moving after that many pictures; flashes and beeps each second; is full of moving squares, so that its clips weigh as much as real ones |
| `PLUME_REPLAY_EXCLUSIVE` | the words over the game believe that a game holds the whole screen for itself (`toast::exclusive`): none is shown, a question waits, a yes is answered by a sound. The capture does not read it (`grab::exclusive` asks Windows) |
| `PLUME_REPLAY_EXCLUDE=0` | the word over the game can be captured |
| `PLUME_REPLAY_NOCARD` | the player decodes without the graphics card |
| `PLUME_REPLAY_WHOLE` | seconds between whole pictures, until the file is read |
| `PLUME_REPLAY_TRACE`, `PLUME_REPLAY_TIMES` | print what happens and when; times and cost |
| `PLUME_REPLAY_POOL`, `PLUME_REPLAY_GAP`, `PLUME_REPLAY_LOW`, `PLUME_REPLAY_FAST_CORES`, `PLUME_REPLAY_TIMER` | measures: number of pictures, shortest time between two, low latency, fast cores, fine clock |
| `PLUME_REPLAY_DEAF`, `PLUME_REPLAY_LISTEN` | no sound; the real sound of one program (its number): the only way a test build listens to anything |
| `PLUME_LOAD_N`, `PLUME_GAME_FPS`, `PLUME_GAME_BEEP`, `PLUME_GAME_SEEN` | the made-up games of `--load` and `--game`; `PLUME_GAME_SEEN`: its window is an ordinary one, that the watch finds (hidden desktop only) |

Read by unit tests run by hand: `PLUME_REPLAY_PICTURES`, `PLUME_REPLAY_SCALE`, `PLUME_REPLAY_SCENES`, `PLUME_REPLAY_GAMES`, `PLUME_REPLAY_WIDE`, `PLUME_REPLAY_SEED`. By four tests of the player, which pass without doing anything when it is not there: `PLUME_REPLAY_TEST_CLIP` ([tests](tests.md)).
