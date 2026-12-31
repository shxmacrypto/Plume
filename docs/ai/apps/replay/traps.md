# replay: traps

Read this before you "simplify" something, and when something behaves strangely.

## Invariants

1. **No game, no work.** Nothing captures or listens when no game is there (the main screen counts as one, if the person chose it). Any new timer must stop with the window.
2. **Nothing on the disk while playing**, until the key. With the window closed, no trace, no cache, no setting is written while a game is kept: `tests/e2e.py` looks at it. (The question about an unknown program writes the settings once, `App::wonder`: nothing is kept then.)
3. **The game is not touched.** No code in its process, no hook, no overlay in it: anti-cheats, and trust.
4. **The original clip is only read**, by the player, the small pictures and `export.rs`. A deletion goes to the Recycle Bin or does not happen; so does the clip that a trimmed part replaces (`Library::replace`). The page lets go of the file first (`ClipPage::put_down`, then `come_back`).
5. **A file from outside is never believed** (`mp4read.rs`, stores, settings): check, cap, return `None`.
6. **Nothing goes online.** The page says so to the person.

## Order and threads

- `msg::listen` before `App::new`: the library and the small pictures answer so fast that their first message was lost.
- `Engine::start` takes the old engine and ends it in its own thread before opening. Two at once: the screen is refused, some encoders fail.
- Drop an `Engine` away from the window's thread (`Flow::drop_engine`): it waits for its threads. When the program ends, nobody waits (`Engine::leave`), and `sys::leave` ends it without closing the rest by hand: the threads of a graphics driver took up to 24 s to go on a PC whose processor was full.
- What an old capture or an old job says must be ignored: compare its number.
- The sound encoder of Windows is a COM object: each thread that uses it initialises COM.
- `sys::keep_parts` in `main`: without it Windows takes its own libraries out of memory when the last thread that uses COM so ends, while a thread of theirs may still run. Seen: `GraphicsCapture.dll`, and the whole app fell when a game closed, about once in a hundred. `--many` tries it ([tests](tests.md)).
- `sys::give_back` only with nothing captured and no window seen: Windows may write on the disk what it takes back, and nothing is written while a game is kept.
- The card's settings are shared with the encoder's own threads: `convert.rs` holds `Alone` while it paints.
- Deleting runs on a thread of its own: Windows handles messages while it moves a file, and the key that saves could be lost in the middle.
- The word over the game fades with a thread, not a timer of the window: timers starve while a page is being drawn.
- The `WM_PAINT` hook of `src/main.rs` lets one timer pass before each image, of any window of the thread (the word over the game has its own): without it no timer runs while a clip plays, because an image always waits ([why](../../crates/plume-ui/traps.md), no. 16).
- Windows' capture service, a driver or a sound device can stop answering for minutes. Nothing of the window waits for them, and nothing they may still call is freed: `App::unstick`, `Engine::leave`, events held by `Arc` (`grab::Window`, `sound::Done`).
- An encoder is never asked anything after `Shutdown`: `Encoder::closed` is held while a picture is taken out of it.
- `Thumbs::drawn` at the end of each image, or no small picture is ever made.

## Time

- The PC sleeps, its clock goes on. The sound thread sees the gap, wherever it was then, and opens all again; the ring empties itself on a hole. Without this, a night became gigabytes of silence.
- `App::key` takes the moment of the press, not the moment it is read: the queue may have waited.
- A clip is taken `SETTLE` after the key. Sooner, its end has no sound. Except when the capture is paused: nothing is on its way, and a game that comes back empties the memory.
- `Seen::Gone` does not mean that the window is gone: it may be hidden. Without `Engine::pause`, what comes after took the place of what the page says is kept.
- During a pause the threads sleep on a bell (`Inside::ring`, `Inside::wait`), without waking up: whoever changes `stop` or `pause` rings it.
- `Awake` in exports: with no window seen, Windows makes naps longer and encoding took four times longer.

## Pictures

- A still picture is not a broken encoder: `stuck` judges only when a picture is refused, `Encoder::silent` only when it owes some.
- An encoder that opens and takes pictures may still never give one back: on a PC with a processor **and** a card of AMD, Windows lists the processor's first, for the card's pictures. So the one of the card's own driver comes first (`encode::arrange`), "ready" is said only once a picture came out, and a silent one goes last the next time (`MUTE`).
- Intel's encoder gives up by itself ("unspecified error") when the card does nothing for it during two seconds, as beside a game that fills the card. A capture opens another one; an export begins again (`export::remake`). An export has the usual rights to the card: with the lowest priority (-7) it got nothing beside a heavy game, failed or waited for its end, and the game did not lose less (measured with games of 8 and 33 ms a picture).
- Do not ask the reader for the decoders of the drivers (`MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS`): Windows' own already uses the card it is given, and with two chips of one maker the other's could be picked.
- Since Windows 11 24H2 a game drawn with OpenGL that holds the whole screen gives a picture that stands still, whatever the way. Nothing can be done but say it (`STILL`).
- A black loading screen is not a blind capture: a way that gave bright pictures is kept, and a window that begins in the dark is left for its screen only when the screen shows more.
- The lock screen and permission windows refuse duplication: `End::Wait`, not a failure.
- A small encoded picture does not mean black: `Convert::dark` looks.
- Never give the graphics card's highest priority class to the capture.
- An encoder keeps a picture until the next one: this is why a still game is given the same one again.
- A conversion that paints nothing measures as wonderfully cheap: corners in the wrong order are thrown away by the card, without an error. Look at the clip, then measure.
- `GraphicsCaptureSession::IsSupported` leaves a handle open each time: `windows_without_border` asks once.
- The word over the game is not shown at all when Windows refuses to leave it out of captures (before Windows 10 2004).

## Sound

- A virtual mixer plays everything twice (`mixer`): then the output device is taken as a whole.
- Before Windows 11 24H2, listening to programs apart crackles (`programs_apart`).
- Windows does not say that the usual device changed: `Ear` looks for it.

## Games

- `NEVER` before Windows' own list: browsers and chat are in it.
- A damaged store entry can name a whole disk: `narrow`.
- The desktop's window is made like an overlay and is not one: it is what is left when a game closes.
- A game may make its window again, or put a console in front: `pick`, `LOST`.
- The process of a game may refuse to be waited for: then its window tells.

## Keys

- A key alone (F9) is given back when no game is kept, 30 seconds after one closed: other programs need it.
- Several identifiers for one key (`keys::IDS`): Ctrl or Shift held by a player who runs.
- The press that chooses a key must not save a clip (`Flow::pressed`).
- Some games take the keys for themselves (raw input that lets nothing through): only a button of the mouse, which is read, is seen there. Under a game run as administrator it is the contrary: Windows hides what is read (`Reader`), and gives the registered keys.
- While a question is asked, the key answers it. It is never asked while something is kept, while a clip is being written or waits for the disk, nor where the main screen is kept without a game.

## Files

- A new file may be held by an antivirus or a sync program: `Clip::write` tries the rename again.
- Files that are only in the cloud: never open them, it downloads them.
- Windows cannot seek in some fragmented MP4: `export.rs` copies them first.
- `Hold` lets others rename or delete the clip being played. Do not open it another way.
- Windows' MP4 reader can read the same block for ever in a damaged file (seen: 600,000 times, one core busy): keep the count in `Reading`, and give it to any new use of the reader (`piece`).
- A picture of a clip that was deleted meanwhile must not be saved: `path.exists()` before `Worker::save`.

## Looks wrong but is right

- `sound::DELAY` is 0: measured, not forgotten.
- About seven handles more stay open after each capture. Intel's encoder leaves three by itself each time it is made and shut down, seen in a script without any of our code; memory does not grow.
- The ring keeps two seconds more than asked, and a clip may be up to one second longer: it starts on a whole picture.
- "Under 20 MB" aims lower than 20: places count megabytes in two ways.
- The capture threads have the highest thread priority **and** ask for the economical cores: on time, without taking the fast cores.
- Threads that work for later (`sys::gently`) keep the usual priority. Below it, on a PC whose processor is full, a thread gets nothing for a minute and more: measured, the app took 4 to 67 s to end, because Windows waits for each thread to have its turn; and a lock it holds stops the window as long.
- The settings page asks nothing before the capture restarts: what was kept is lost and a word says so.
- `--shaders` output is in the source tree, as binary files: nobody else needs the compiler of Windows.
