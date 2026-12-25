# replay: architecture

Read this when you need the big picture: start, threads, who tells what to whom, the life of a game and of a clip.

## Start (`src/main.rs`)

1. Test build with a measure asked (`--bench`, `--game`…): `bench::main`, and nothing below.
2. `--unregister`: no more start with Windows, the running one is asked to quit, then waited for; `thumbs\` and `copies\` go. Clips and settings stay.
3. Already running (window mark found): the arguments are sent to it, and this launch ends. With `--background` nothing is sent. Two launches at the same instant, or one while the old copy still writes a clip: a mutex (`alone`) makes it wait for the window of the other, or for its end.
4. `--save`, `--pause`, `--resume`, `--quit` with nobody running: nothing to do, it ends.
5. Settings, language, theme, then the window, hidden with `--background`. `msg::listen` is the first call inside: threads started by `App::new` already tell things.
6. `App::begin`: the key, the icon, the watch of the games.
7. At the end, `flow::finish` waits for the clips being written (one minute at most).

## Life of a game (`src/ui/flow.rs`)

`Watch` tells a `Seen`:

- `Game`: `App::start` ends the old capture and opens a new one (`Engine::start`), key taken, state "Starting" then "Ready".
- `Unknown`: a program fills the screen and nobody knows it. Asked once in its life (`Settings::met`): the key or the button says yes. Not asked while something is kept, nor while a clip is being written or waits for the disk (it is asked right after, `App::wonder`): the key has another use then.
- `Away(true)`: minimized. After 5 s (`AWAY`) the capture pauses. What was kept can still be saved, and is forgotten when the game comes back.
- `Gone`: the capture pauses at once (the game's window may still exist, hidden, or be of a program just refused), what was kept can be saved for `AFTER` (3 min), then all is given back.

The engine tells a `Tell`: `Ready`, `Wrong`, `Right`, `Gone`. Each is marked with the number of its capture (`Flow::run`): what an old capture says late is ignored. After a trouble that ended the capture, it is tried again every 20 s (`RETRY`). A capture that no longer goes round (`Engine::held_up`: Windows or a driver does not answer) is left to itself by `App::unstick`, and another one takes the game from its screen ([why](internals-capture.md)).

## Life of a clip

1. The key (`WM_HOTKEY`, or the reader of `src/keys.rs`) → `App::key(at)`, with the moment of the press. A second press within one second is ignored.
2. A thread waits until `SETTLE` after the press (the last sounds are still on their way), takes a `Clip` from the `Saver`: it holds the pieces of the ring, nothing is copied. A clip shorter than `LEAST` (2 s: the game has just come) waits for what comes next, unless nothing comes any more.
3. `flow::store`: folder of the game, free name, room checked, `Clip::write` in a `.plume-tmp` file, then its real name.
4. `Msg::Saved` → sound, word, library. When the disk is full or the folder refuses it, the clip comes back and waits in `Flow::unsaved`, even when the app is turned off meanwhile: tried again at the next press, and once more when the app ends (`App::last_try`).

## Which file does what

| File | Role |
|---|---|
| `src/ui/mod.rs` | `App`, `Core` (what pages share), `Do` (what a page asks), `Page`, `State`, frame of the window |
| `src/ui/flow.rs` | game, key, clip, files made, trial, icon's menu |
| `src/ui/kit.rs` | `Board` (controls drawn and pressed), `Scroll`, `Menu` |
| `src/engine/mod.rs` | `Engine`: opens, watches, reopens the capture |
| `src/engine/{grab,convert,planes,tone,encode,ring,sound,mp4,card,clock,mf}.rs` | the steps, one file each |
| `src/export.rs`, `src/mp4read.rs` | files made from a clip; the reader of MP4 |
| `src/video.rs`, `src/thumbs.rs`, `src/pix.rs` | player, small pictures, pixels and image files |
| `src/library.rs`, `src/ops.rs` | list of clips; copy, delete, open, drag |
| `src/games.rs`, `src/stores.rs` | which program is a game; what the stores installed |
| `src/keys.rs`, `src/tray.rs`, `src/toast.rs`, `src/chime.rs`, `src/cost.rs`, `src/sys.rs` | keys, icon, word over the game, sound, cost, Windows around |
| `src/settings.rs`, `src/files.rs`, `src/msg.rs` | the settings file; names, folders, dates and sizes in words; what threads tell the window |
| `src/draw.rs`, `src/i18n.rs` | text in any size, pictures with round corners, the app's own icons (`draw::ic`), lengths (`draw::clock`); the French, and the signs of each language (`fill`, `percent`, `of`, `then`) |
| `src/bench.rs`, `src/load.rs`, `src/scenes.rs`, `src/test_hook.rs` | test builds only |

## Threads

| Thread (name) | Lives | Does |
|---|---|---|
| window (main) | always | pages, settings, `flow` |
| `games` | while the app is on | sleeps on events of Windows |
| `capture` | while a game is kept | takes, converts, gives to the encoder |
| `encoded` | with each encoder | takes out what is encoded, fills the ring |
| `sound` | with `capture` | wakes five times a second |
| `heard` | with `sound`, when programs are taken apart | takes each piece of their sound as it comes |
| `key` | only for a mouse button or a key another program took, while a game is kept or a question is asked | reads the state of the key, forty times a second |
| no name | one press | waits, writes the clip |
| `made` | one job | `export::Work` |
| `library` | short jobs | reads the folder |
| `clip thumbs` | while pictures are asked | makes the small pictures |
| `clip pictures`, `clip sound`, `clip facts` | while a clip is open | the player; the index of the clip |
| no name (`Meter`) | while the settings page is seen | measures what the app costs, every two seconds |
| no name (`App::sweep`) | an instant, when the clips change and once a day | takes away the small pictures of clips that are gone, and the copies older than two days |
| `chime`, `fade` | an instant | the sound; the fading of the word |
| no name, short | an instant | the end of a capture (`Flow::drop_engine`, then `sys::give_back`), the trial (`App::try_it`), the clips tried once more at the end (`App::last_try`), the Recycle Bin and other programs (`ops::away`), `stars.json` (`library::write_later`), the lists of microphones and programs (`Do::Lists`), the room left on a disk |

The capture threads run at the highest thread priority, and ask for the economical cores (`quietly`): they do little but must be on time, and the fast cores stay with the game. `made`, `clip thumbs`, `library` and the meter ask for the economical cores too, at the usual priority (`sys::gently`; why never lower: [traps](traps.md)).

## What makes it light

1. No game: nothing is captured, no timer of the window runs when it is closed; the watch sleeps.
2. Pictures that would not be kept are not asked of Windows.
3. Two small paintings per picture (its light, its colours), on the card that shows it: `engine/planes.rs`, lighter than the card's video processor.
4. The encoder is its own part of the chip, tuned to not use the part that draws.
5. The disk is touched only when a clip is saved.
6. Window closed: small pictures and the player are let go, `Window::rest`. With nothing captured either, the memory goes back to the PC (`sys::give_back`).
