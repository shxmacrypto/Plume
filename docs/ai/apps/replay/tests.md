# replay: tests

Read this when you run or add tests, or measure what the app costs.

## Run

```
cargo test -p plume-replay
cargo build --profile fast -p plume-replay --features test-hook
python apps/replay/tests/e2e.py <plume-replay.exe> [part ...] [--shots DIR]
```

`tests/e2e.py` starts itself again on a Windows desktop that nobody sees: no window, no key, no pointer, no sound. Give it a `test-hook` build. Each part has its own folder and port, so several can run at once. FFmpeg decodes the clips whole when Plume's tools folder has it (or `PLUME_TOOLS_DIR`).

| Part | What it proves |
|---|---|
| `clip` | a game, the key, a whole MP4 in the right folder, picture and sound of the same length, none missing; without a game, the key says why; an unknown program: the key says yes, also where no word can be seen |
| `chain` | every way to save, up to the file: the key, with Shift, the launch with `--save`, the icon, the button; the other launches (`--settings`, `--pause`, `--resume`, `--quit`, `--background`) |
| `watch` | programs that really run, under the names of games: found, followed when minimized, covered by another game, crashed or closed; a browser is not. Only the pictures are made up |
| `shape` | a stretched desktop: the size of the clip with and without the setting, nothing black on its sides |
| `page` | playing, cutting, copying, "under", tall; a clip whose length the list does not know, or that is gone |
| `frame` | one picture of a clip copied with the keys, from the menu, in full screen: as large as the clip, and the very one that is seen (against FFmpeg); a clip that is gone |
| `library` | names, favourites, bin, files changed outside |
| `tray` | the menu of the icon: the last clip after another folder is chosen or once it is gone, the folder of the clips on a slow or missing disk, what is said when the window is closed |
| `settings` | changes while a game is kept |
| `first` | nothing is captured before the end of the first start; the trial |
| `away` | window closed: little memory, no file written while a game is kept, a clip saved without the window, a minimized game, memory given back once it is turned off after a game |
| `quit` | quit while a clip is being written: it is whole; then while a name is typed: the name and the window's place are kept |
| `held` | Windows' capture stops answering (made up): the game is taken from its screen, a clip is saved, and the app ends at once |
| `card` | the graphics card stopped answering because of this program (made up): once, the pictures go through the video processor; twice, nothing more is asked of it |
| `lacks` | a game that gives still or black pictures, a sound that is missing, late, goes away or comes back, a silent encoder, trials where something is missing, an encoder that gives up during an export, a disk that refuses or is slow (all made up): what is said, once, and what is done again; quit while a clip is written elsewhere than in the chosen folder |

## Unit tests by file

| File | What they hold |
|---|---|
| `src/games.rs`, `src/stores.rs` | who is a game, names, whole scenes (Alt+Tab, minimized, launcher, crash), the files of Steam, Epic, Riot, Xbox and EA, Battle.net's uninstall command, folders too wide (nothing for GOG, Ubisoft, Rockstar and what is read in the registry: only `real_pc_stores`, by hand) |
| `src/engine/*.rs` | sizes, the part of a window or a screen that is kept, colours painted by this PC's card, intervals between pictures, the ring (length, holes, memory), sound laid at its time, bit rates, the MP4 file |
| `src/export.rs`, `src/mp4read.rs` | parts, sizes under a limit, tall, order in the file, damaged files at random, files in fragments |
| `src/video.rs`, `src/thumbs.rs` | loops, volume, colours, the clock that follows the sound, files that are no clip, what is asked first, what is tidied; the exact picture, a file let go at once, damaged clips: **only with `PLUME_REPLAY_TEST_CLIP`** (below) |
| `src/library.rs`, `src/ops.rs`, `src/files.rs`, `src/settings.rs` | moves and renames outside, stars, refused names, damaged files, defaults |
| `src/keys.rs`, `src/tray.rs`, `src/toast.rs`, `src/chime.rs`, `src/cost.rs` | keys allowed, icon refused, place of the word, sound without clicks, figures |
| `src/ui/*.rs`, `src/ui/clip/cut.rs` | search, selection, keys, the cut, every choice offered |

Those marked `#[ignore]` are run by hand, one at a time, with `-- --ignored <name>`: some open the sound device (nothing is heard from them; but `the_whole_pc_answers` listens to all the PC plays, or to one program with `PLUME_REPLAY_LISTEN`: it only counts, and keeps nothing), read the real PC, ask for a real key, measure, or make pictures to look at.

Four tests of `src/video.rs` (`it_always_ends_on_the_right_picture`, `a_real_clip`, `a_clip_is_let_go_at_once`, `damaged_clips`) need a clip: `PLUME_REPLAY_TEST_CLIP=<clip.mp4>`, of 20 seconds or more, made by this app with `PLUME_REPLAY_FLASH` (`PLUME_REPLAY_FLASH=1`, then `<test build> --bench 25 fake <clip.mp4>`; without `PLUME_REPLAY_DEAF`: its beeps are looked for). **Without the variable they pass at once and prove nothing**: after a change in the player, run `cargo test -p plume-replay video` with it. `a_real_clip` uses the graphics card. `scenes_to_look_at` (`src/scenes.rs`, `--features test-hook`) does nothing either without `PLUME_REPLAY_SCENES`.

## Try and measure by hand (test builds)

| Command | Does |
|---|---|
| `--bench <seconds> [what] [file.mp4 or -] [fps] [height] [quality]` | captures and prints what it cost. `what`: `fake` (default), `fake:2560x1440`, `window:<handle>`, or `screen`, which takes the **real** screen |
| `--game <seconds> [w] [h] [resize after] [close after]` | a made-up game in a real window, laid beside all the screens; prints its handle for `--bench window:` |
| `--many <games> [seconds each]` | made-up games opened and closed one after the other in one program: pictures, memory and handles after each, then what Windows took out of memory (only parts of the graphics driver may be there) |
| `--load <seconds> [ms per picture]` | a made-up game that fills the graphics card, out of sight; prints its pictures a second. With and without `--bench` beside it, it tells what a capture costs a game |
| `--make <part, tall or bytes> <clip> <new file> [from] [until] [at] [stop after]` | one file from a clip |
| `--memory [w] [h]` | memory, step by step |
| `--codecs [clip]` | the encoders and decoders the drivers brought, in Windows' order, and the decoder a clip gets |
| `--mics` | the microphones: real names, do not copy them |
| `--shaders` | compiles the programs of the graphics card (`planes`, `tone`) into the source folder |

`--bench` hears made-up notes, or one program (`PLUME_REPLAY_LISTEN=<its number>`), or nothing (`PLUME_REPLAY_DEAF`): never the PC as a whole, nor its microphone.

## Rules

- Never the real screen, sound, keys, registry, Recycle Bin or clipboard. The variables are in [interfaces](interfaces.md); `App` in `tests/e2e.py` sets those that are needed: start from it.
- A test build ends with code 9 if its window would open on the desktop of the person. If it crashes, it says where on its error output.
- A measure is worth something only on a quiet PC, alternating "with" and "without" several times. A compilation can keep the disk busy to the point that every program that writes a line waits for seconds, a test script included: pictures seemed lost, and the capture had lost none (once open it asks nothing of the disk). So `PLUME_REPLAY_TRACE` writes from a thread of its own, and a build that runs beside a test gets a low disk priority.
- End only what you started.
- The app under test runs at the usual priority. Below it, on a PC whose processor is full, its threads wait for half a minute: parts failed at random ("waited in vain"), and nothing was wrong.
- A test waits for what it needs to be so (`App.wait`), never for a length of time: a menu has places to click once it is drawn (`App.click` waits), a picture that is looked for is shown a moment later (`this.shown`), the list as it was known comes before the folder is read. The screen may enlarge everything (125 %): `zoom()`.

## Not covered

One PC has one graphics card. Windows draws nothing on a hidden desktop: the capture of a real window gives no picture there, and can only be tried on the desktop of a person who agrees. Not proven by any test here: NVIDIA and AMD encoders, HDR screens (only made-up pictures), Windows 10, games with an anti-cheat, games that hold the screen for themselves, virtual sound mixers, a real Bluetooth headset, several screens with different rates. Say so when you report.
