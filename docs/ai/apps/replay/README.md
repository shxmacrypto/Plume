# replay: card

Read this when you start any work on Plume Replay: what it is, where each thing lives, which file to read next.

Plume Replay keeps the last moments of the game being played, in memory only. A key (Alt+F8) saves them as a clip: an MP4 file in a folder of the game's name. The window is the library of the clips: play, cut, copy, "under 20 MB", a tall one for phones. Nothing is drawn in the game, nothing is put in its process, nothing goes online.

- Program `plume-replay.exe`, crate `plume-replay` (`apps/replay`), window mark `PlumeReplayWindow`, icon near the clock, Run value `Plume Replay`.
- Data `%LOCALAPPDATA%\Plume\Replay\`; clips in `Videos\Plume Replay\<game>\` (setting). `PLUME_REPLAY_DIR` moves both.
- Everything of the window runs on one thread. The capture, the sound, the watch of the games, the library, the small pictures, the player and the files being made have threads of their own; they talk to the window through `src/msg.rs`.
- Network: none.

## To change X, open Y

| To change | Open (item) | Read |
|---|---|---|
| which program is a game | `src/games.rs` (`judge`, `Mind`), `src/stores.rs` | [games](internals-games.md) |
| how pictures are taken, black pictures, HDR, pauses | `src/engine/mod.rs` (`watch`, `Way`), `src/engine/grab.rs` | [capture](internals-capture.md) |
| the encoder, quality, memory, how a clip is taken | `src/engine/encode.rs`, `src/engine/ring.rs` | [encoder and ring](internals-encoder-and-ring.md) |
| sound of the PC, microphone | `src/engine/sound.rs` | [sound](internals-sound.md) |
| the MP4 file, a part, "under 20 MB", tall | `src/engine/mp4.rs`, `src/mp4read.rs`, `src/export.rs` | [mp4](internals-mp4.md) |
| playing a clip, small pictures | `src/video.rs`, `src/thumbs.rs` | [player](internals-player.md) |
| what happens on the key, when a game comes or goes, words over the game | `src/ui/flow.rs` | [architecture](architecture.md) |
| the pages | `src/ui/` (`home.rs`, `clip.rs`, `settings.rs`, `first.rs`, `side.rs`) | [ui](ui.md) |
| the keys that save | `src/keys.rs` | [ui](ui.md) |
| a setting, a file, a name of clip | `src/settings.rs`, `src/files.rs`, `src/library.rs` | [data](data.md) |
| command line, messages, test socket, variables | `src/main.rs`, `src/msg.rs`, `src/test_hook.rs` | [interfaces](interfaces.md) |

## Other files

[features](features.md), [recipes](recipes.md), [tests](tests.md), [traps](traps.md).

## Worst traps

1. End the old capture before the new one opens: always give it to `Engine::start` as `before`. Windows gives a screen once per program, and some drivers do not bear two encoders.
2. Until the key is pressed, the capture writes nothing to the disk; when no game is there, nothing is captured. This is the promise of the app.
3. A clip starts on a whole picture (one a second). A cut that must not encode again can only start there.
4. Tests never look at the real screen nor listen to the PC: no `PLUME_REPLAY_SCREEN`, and `PLUME_REPLAY_LISTEN` only for a program of the test. A test build refuses to open its window on the desktop of the person.
5. A file is never seen half made: written as `.plume-tmp`, synced, then renamed. Anything new that writes a clip does the same.
