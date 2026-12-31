# Plume Replay

Keeps the last moments of the game you play, in memory only. Something just happened: press a key, and it is a clip.
Then play it, cut it and copy it in one window, ready to be pasted where you like.

## Keep what just happened

- **Alt+F8** (you choose the key, or a button of the mouse) saves the last 15 or 30 seconds, or 1, 2 or 5 minutes. A
  sound says that it is done.
- It notices games by itself: those installed by Steam, Epic Games, GOG, Ubisoft, EA, Rockstar, Battle.net, Riot and
  Xbox, those Windows knows, and others known by name. If it is not sure, it asks once.
- Up to 1440p, or the same as the game, at 30 or 60 frames per second. Three qualities.
- The sound of the PC at first, the voices of a call included; or of the game only, or none. Your microphone if you want it
  (off at first), also on a track of its own for editors: the first track has everything, the second one your voice alone.
- The last moments of a game that has just closed can still be saved for three minutes, as long as no other one opens. A
  game left in the taskbar is no longer kept, and starts from nothing when it comes back.
- On Windows 11, the picture is the one of the game's window: a notification over it is not in the clip. A few games give no
  picture that way: they are taken from the screen while they are in front, with what comes over them.

## Your clips

- By day and by game, with favourites and a search. One folder per game, ordinary MP4 files: no database, move them as
  you like.
- **Play**, one picture at a time if needed, full screen, and **cut**: the part you keep takes the place of the clip, or is saved
  as a new one. It is done at once, without encoding it again, so nothing is lost (the start moves about a second at a
  time). A clip you trim goes whole to the Recycle Bin.
- **Copy under 20 MB** (or 10, 50, 100): encoded again only if needed, with a lighter picture, and ready to be pasted. A
  very long clip has to be cut first.
- **For phones**: choose what a vertical picture shows, and save it.
- Drag clips out of the window, or open them in Plume Cut if it is installed.
- Deleting sends to the Recycle Bin. Plume Replay never deletes a clip by itself.

**Keys** in a clip: Space plays, the arrows go one second back or further, `,` and `.` one picture, I and O set the start
and the end, Ctrl+S trims the clip, Enter saves the part as a new one, Ctrl+C copies it, Ctrl+Shift+C copies the frame you see as a picture, F11 fills the screen, Esc goes back.

## What it costs

- The pictures are encoded by the part of the graphics card made for that. Without such an encoder it cannot work, and
  says so.
- **Memory**: about 144 MB for one minute at 1080p, 60 frames per second, normal quality, and about as much again for the
  program itself while it captures. Less with a lighter quality, more with a better one: the settings show the figure for
  your choice. With no game and its window closed, a few megabytes.
- **Disk**: nothing of the game is written until you save a clip.
- **No game running**: nothing is captured, unless you ask for the screen. It waits near the clock.
- The settings show what it costs on your PC, measured every two seconds: processor, graphics card, memory. What a
  capture takes from a game depends on the PC and the game, so no figure is promised here.

## What it does not do

- Nothing is drawn or put in the game: no menu over it. A short word can appear in a corner of the screen, and it is left
  out of the clips.
- No account, no streaming, no recording of a whole evening, no clips made by themselves.
- A few games forbid being captured: they stay black. Plume Replay tries the two ways Windows offers, the window then the
  screen, and goes no further.

## Other PCs

- **Windows 10**: the game is taken from the screen, not from its window, and only while it is in front. What comes over
  it can then be in the clip, and Windows' own pointer is never in it.
- **Before Windows 11 24H2**, the sound of the game only may crackle after a while or be missing: a defect of Windows.
  "Everything" does not have it.
- **Since Windows 11 24H2**, a game drawn with OpenGL that holds the whole screen for itself (Minecraft Java with F11,
  osu!) may give a picture that stands still: Windows shows it to no program that captures. Plume Replay says that the
  game gives no picture; play it in a window, or borderless.
- A few games ask Windows to give no key to any other program while they are in front: choose a button of the mouse for
  them. In a game run as administrator it is the other way round: a button of the mouse, or a key that another program has
  too, is not seen; choose a key with Alt, Ctrl or Win.
- It has only been tried on Windows 11 with an Intel graphics card. NVIDIA and AMD cards go through the same code; HDR
  screens and Windows 10 go through parts that were never tried on a real one.
- The "N" editions of Windows need the Media Feature Pack.

## Where it lives, what goes online

- Clips: `Videos\Plume Replay\<game>` (setting). If OneDrive or another program copies your Videos folder online, choose
  another one. The rest: `%LOCALAPPDATA%\Plume\Replay`; the copies made to be pasted stay there for two days.
- **Nothing goes online.** Plume Replay has no network connection; its updates come with Plume Suite.
- Keeping the main screen when no game runs is off at first: everything you do could then be in a clip.

## Running it

```
plume-replay.exe                 the window
plume-replay.exe --background    only the icon near the clock (start with Windows)
plume-replay.exe --save          saves the last moments, as the key does
plume-replay.exe --pause         keeps nothing any more (--resume: again)
plume-replay.exe --settings      the window, on the settings
plume-replay.exe --quit          quits; a clip being written is finished
plume-replay.exe --unregister    no more start with Windows, and it quits (uninstall)
```

## Building and testing

```
cargo build --release -p plume-replay
cargo test -p plume-replay
cargo build --profile fast -p plume-replay --features test-hook
python apps\replay\tests\e2e.py <the test-hook plume-replay.exe>
```

The script drives a `test-hook` build through a socket on 127.0.0.1, on a Windows desktop that nobody sees. The game, its
sound and the microphone are made up; folders, registry keys and clipboard are not the real ones. No test looks at the
real screen. The variables are listed in `docs/ai/apps/replay/interfaces.md`.
