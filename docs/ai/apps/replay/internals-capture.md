# replay: how the pictures are taken

Read this when a game gives no picture, black or late ones, or when you touch `src/engine/mod.rs`, `grab.rs`, `card.rs`, `convert.rs`, `planes.rs`, `tone.rs`.

## The path of one picture

`Grab::next` (newest picture only) → `Convert::sample` (size, colours, NV12: painted by `Planes`) → `Encoder::push` → ring. It stays in the graphics card until it is encoded. `Shot` gives the picture back to Windows when dropped: drop it early.

## Two ways to take a game

| Way | Code | When | Limits |
|---|---|---|---|
| Its window (Windows.Graphics.Capture) | `grab::Window` | first, where Windows can leave its yellow border out (`windows_without_border`, Windows 11) | what covers the game is not in the clip |
| Its screen (Desktop Duplication) | `grab::Screen` | Windows 10, or when the first way sees nothing | only the game's part, only while the game is in front (half a second after it comes back); no pointer; no turned screens |

A whole screen (`Target::Screen`) uses Windows.Graphics.Capture when there is no border, else duplication. Where duplication cannot (a turned screen, one that hangs from the other card of a laptop, too many programs that already take it), Windows.Graphics.Capture takes it all the same, with its border.

`Way` remembers what was tried. `End::Blind` changes the way, two times at most: the first way is the good one. A way that has given pictures is not blamed for a moment without any; one that has given bright pictures is not left for a black scene, except when a game holds the screen for itself (`grab::exclusive`).

What starts a change: a way that cannot be opened and has given nothing yet; no picture for `PATIENCE` seconds while the game is in front; or, from its window only, `BLACK` whole pictures in a row that weigh nearly nothing **and** look dark (`Convert::dark` reads a few points of the picture) while the game's place on its screen is **not** as dark (`as_black` looks at it once, then every `BLACK` seconds): many games begin in the dark, and a game that forbids being captured is black both ways. The person is told after twice as long (when a whole screen is kept there is no other way: after `BLACK`). Weight alone is not enough: a plain menu is light too. Also a game that takes the whole screen for itself after its first pictures: its window goes silent, or black (then three times `BLACK`, for a game that fills its screen).

A game that is in front, fills its screen (`grab::fills`) and gives no new picture for `STILL` seconds is said to give none: what Windows does to OpenGL games that hold the screen, and there is no other way. Not one that is loading and does not answer Windows (`grab::busy`), nor after a sleep of the PC. What is said of a game's picture is said once for each game, even when it comes back (`Flow::said`); only the window goes on telling what is wrong now. A window that asks to be left out of captures (`WDA_EXCLUDEFROMCAPTURE`) is not taken from its screen: what is behind it would be in the clip.

## How `run` answers `watch`

| End | Meaning | What `run` does |
|---|---|---|
| `Again` | size, card, screen or mode changed | opens again |
| `Wait` | the PC is locked, or Windows asks for a permission | tries every half second, never counted as a failure |
| `Paused` | the game is minimized | sleeps; empties the ring when it goes on |
| `Gone` | the window is closed | tells `Tell::Gone`, ends |
| `Blind` | this way sees nothing | the other way |
| `Failed` | the card or the encoder refused | tries again, a little later each time; after six in a row `Tell::Wrong(_, true)` |

## When nothing answers

Windows' capture service can stop answering: `CreateForWindow` then waits up to two minutes (event 10010 of DCOM). The capture's thread writes down each turn it makes (`Inside::turn`); without one for 12 seconds, `Engine::held_up` is true. `App::tick` looks at it (`App::unstick`): it waits three seconds more (the PC may just have slept), or a minute when something was kept and can still be saved, then leaves that capture (`Engine::leave`: nobody waits for its threads) and starts another with `grab::ask_nothing`. For ten minutes everything is taken from the screen, which needs no service. If that does not answer either, `Trouble::NoPicture` is said, until pictures come.

The window's thread never asks this service: `grab::without_border_here`, not `windows_without_border`.

## The card

`Card::of(monitor)` opens the graphics card that **shows** the screen. On a laptop with two cards the game may be drawn by the other one; Windows brings the picture. `go_first` asks for a high priority on the card, never the highest one (some drivers freeze with it). `Card::old` (screens changed) is looked at once a second; `Card::gone` (driver restarted) only while no new picture comes: otherwise the conversion or the encoder fails, and says it (`End::Failed`).

## The regular grid

- Pictures are laid on `zero + n × step`: editors like regular times. `zero` is when the encoder is open, not when the first picture was taken: a clip would begin with that picture standing still for as long as the opening took. Two pictures for one place: the second is dropped.
- `grab::interval` tells Windows the shortest time between two pictures, half a refresh under what is needed: those that would not be kept are never copied. Older Windows has no such property: asked by name (`can`), not by version.
- When a game's own pace does not match the screen's, that leaves holes. After two seconds in a row with holes, `Grab::all` asks for every picture.
- A whole picture every second. When nothing moves, the same picture is given again about four times a second: a clip can start anywhere and ends at the key.
- `Timer` (used for the screen way) is precise without making the clock of the whole PC tick faster.

## Size

`convert::size_for`: even numbers, never larger than the game, at most the height chosen (the shorter side, for a tall window), with a largest and a smallest size. The title bar and the borders of a window are cut out. Another size for more than one second: opened again, and the ring is emptied, because one clip has one size. For less, the picture is fitted.

A desktop whose shape is not the one the screen receives (4:3 on a wide screen) is stretched by the card on its way out, after every picture that can be captured: `card::wider` asks Windows for both sizes (`QueryDisplayConfig`), and the picture is widened as much while it is converted (setting `stretch`). Not when the card says it puts black around instead. Intel's driver answers "identity" while it stretches, so two different shapes are enough. A screen that does it by itself, when the card sends it 4:3, cannot be known.

## From the screen's colours to the video's

`Planes` paints the picture straight into the two planes of the encoder's own picture (NV12: light, then colours at half the size), each with one large triangle and a program of a few lines. A video clearly smaller than the game reads four points for each of its own; otherwise one for the light and two for the colours. Exactly half as large counts as the second case: one look between four points is enough (`planes::smaller`). Black goes around when the shapes differ.

The card's video processor does the same (`VideoProcessorBlt`) and stays as the other way. `Convert` goes to it for good when:

- `Planes::new` fails: it paints four colours first in one of the encoder's own pictures and reads them back, so a card that cannot, or gives wrong colours, is known before the first picture. Not in a small plain picture: some drivers are right there and wrong on the real ones;
- a picture cannot be painted later;
- the card stopped answering once because of this program (`Card::falls`: Windows gives the reason when it takes the card back). After a second time the capture ends with `Trouble::NoEncoder`, until Plume Replay is started again: each time the game freezes, and Windows stops the whole PC when it happens more than five times in a minute;
- `PLUME_REPLAY_BLT` is set, in every build: the way out for a person whose card passes the trial and whose clips still have wrong colours.

The encoder draws from its own threads with the same settings of the card: before each of our programs, `Card::clean` takes off what it may have left on.

Why not the video processor first: measured on an Intel card whose power is shared with the processor, a game that fills the card lost 5.2 % of its pictures with it and 1.5 % with `Planes` (1080p); 8 % and 4.8 % for a 1440p game brought down to 1080p; and some 30 to 50 MB more. The pictures are as good, against an ideal filter.

The programs are in the source tree, compiled (`planes.*.bin`, from `planes::SOURCE`): see [recipes](recipes.md).

## HDR

`card::light` tells how bright ordinary white is on an HDR screen (None: not HDR). Then pictures come in 16-bit floating point and `Tone` brings them to ordinary light with a small shader. Then comes `Planes` as for any picture. The shader's source is `tone::SOURCE`; the program holds it compiled (`tone.vs.bin`, `tone.ps.bin`), as for `planes`.

## Never do

- Touch the game's process: no code in it, no hook, no overlay.
- Ask Windows to draw the pointer by default: it costs the game its direct path to the screen.
- Look for a way around a window that forbids being captured: it stays black.
