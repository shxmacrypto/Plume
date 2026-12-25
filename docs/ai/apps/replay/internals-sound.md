# replay: sound

Read this when a clip has no sound, a doubled or late one, or when you touch `src/engine/sound.rs`.

## What is listened to

`Want::pc`:

| Choice (`Settings::sound`) | `Pc` | How |
|---|---|---|
| Everything (`all`) | `All` | all programs but ours, when Windows can (`programs_apart`) and there is no virtual mixer; else the usual output device as a whole, and our own "clip saved" sound can be heard |
| The game only (`game`) | `Program(pid)` | the game and the programs it started. If Windows refuses, nothing: the rest was not wanted. With no game (the main screen): everything |
| Nothing (`none`) | `Nothing` | |

- `programs_apart`: build 26100 of Windows or later (Windows 11 24H2). Before, listening to programs apart crackles after a while: `All` then takes the whole output device; `Program` has no other way and is still tried.
- `mixer`: a device that is only a program (a virtual mixer) plays again on the real one what others play on it. Everything taken program by program would be heard twice.
- The microphone (`Want::mic`): empty name for the usual one. A chosen one that is absent is replaced by the usual one, and taken back when it returns. Bluetooth ones are marked in the list: while a headset's microphone is open, Windows plays sound in low quality.

## From devices to packets

1. Everything is 48 000 a second, 16 bits: Windows converts. The channels are asked as the device has them, and `Speakers` makes two of them: when Windows does it itself, a device of eight channels ("7.1" headsets) comes out four times too quiet.
2. The thread `sound` wakes five times a second and takes what Windows kept. Each piece says **when** it was heard: waking more often gains nothing. Programs taken apart (`Pc::All`, `Pc::Program`) are the exception: Windows keeps three hundredths of a second of them whatever is asked, so `Near` has a thread of its own (`heard`) that takes each piece as it comes. Without it, five sixths of the sound were lost.
3. `Lane` lays each piece at its time. A piece that nearly touches the one before follows it (a jump is heard as a click); a drift is absorbed one frame at a time; silence fills the rest. Windows sends nothing when nothing plays.
4. `louder` applies the microphone's loudness; `mix` adds the voice to the rest with a soft limit, not a hard cut.
5. `Aac` (Windows' encoder, 160 kbit/s per track) makes the packets, `LATE` behind the present.

`Ear` opens its device again when it goes away, and looks every `LOOK` whether the usual device is still the same: Windows does not say it.

## Tracks

- Track 0: everything together. It is the only one most players play.
- Track 1: the microphone alone, when `Settings::apart` is on and both the PC and the microphone are heard. For editors.

## When something is missing

The sound thread has its own session of Media Foundation, and the capture waits three seconds at most for its end: a device, or Windows' sound service, may not answer.

`Sounds::open` returns what works and a list of `Deaf`. The clip goes on without the missing sound; the sidebar says "No microphone" or "No sound from the PC", and after a few seconds a word over the game says it, once (`App::miss`). A device that goes away in the middle of a game is told too, after two seconds (`Sounds::lost`). It is heard again: the level of a source that answers is never quite 0 (`Sounds::peaks`), and 0 means that it is missing. Each is told once, and `Live::deaf` has room for one: when that one is heard again, the level of the other says whether it takes its place (`App::look`). While the capture is paused no device is open: Windows shows that the microphone is free, and the seconds before a word is said are counted from the return of the game.

The trial (`App::try_it`) looks at the levels at its end: a microphone that came a moment late is not missing. That no picture came is said before a sound that is missing.

After the PC slept, the loop sees a gap in its own clock and opens all again; else a whole night of silence would be made up in memory. Five seconds are enough in its nap; elsewhere a device may take long to answer, and a minute is needed.

## Tests

A test build hears two steady notes in place of the PC and the microphone. It listens to something real only with `PLUME_REPLAY_LISTEN=<number of a program>`: that program, nothing else. `PLUME_REPLAY_FAKE_AUDIO` makes up the lists (microphones, programs). `PLUME_REPLAY_OLD_SOUND` behaves as before 24H2. To check the real path without hearing anything: a made-up game that plays a note too low and too weak to be heard (`--game` with `PLUME_GAME_BEEP`: 50 Hz at a thousandth of the loudest, on the usual output device), listened to by its number with `--bench`.
