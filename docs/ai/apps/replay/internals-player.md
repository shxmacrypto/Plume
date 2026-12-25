# replay: player and small pictures

Read this when you touch playing (`src/video.rs`) or the small pictures (`src/thumbs.rs`).

## Player (`video.rs`)

`Player::open(path, wake)` shows the first picture, paused. `wake` is called from its threads when there is something new to draw (`Msg::Wake`); then `Player::paint` draws it.

| Call | Does |
|---|---|
| `play`, `pause`, `volume` | |
| `seek(t)` | the exact picture of that moment |
| `glance(t)` | while the hand drags: the best that can be shown in time; no sound until `seek` or `play` |
| `step(by)` | one picture forward or back |
| `between(Some(part))` | plays this part again and again, without a hole |

- Two threads: `clip pictures` decodes, `clip sound` plays. The clock of the sound device is the time; pictures follow it.
- The graphics card decodes, and scales to the size drawn. The picture then goes through memory: Direct2D does not lend its device. If the card refuses, the processor decodes.
- A few pictures are kept before and after the present, so that a step back is at once.
- Only the first sound track is played.
- `Hold` is the player's own handle on the file: it allows others to rename or delete it. It is closed when `Player` is dropped, whatever the threads are doing.
- `Reading` gives the file to Windows' reader and counts what it reads for each thing asked (`Hold::read`). Past eight times the file plus 64 MB it answers with an error: a damaged file made that reader go round for ever.
- `Film`, `Gpu` and `Shot` (decoding alone, no clock) are used by `thumbs.rs` too.

## Small pictures (`thumbs.rs`)

- `Thumbs::paint` (a card) and `Thumbs::strip` (the line of pictures under the player) draw what is there and note what is missing. `Thumbs::drawn` **must** be called at the end of each image: it sends the wishes to the worker and forgets what is no longer looked at.
- One worker, `clip thumbs`, on the economical cores at the usual priority (`sys::gently`). It answers with `Msg::Thumb` → `Thumbs::heard`. It gives the graphics card back after a few seconds without work, and ends when the window is closed (`rest`).
- The picture of a card is taken shortly before the end of the clip, where what was worth saving is; a brighter one if it is black.
- On the disk in `thumbs\`, named from the clip's size and date, so a renamed clip keeps its picture. Those of clips that are gone are taken away (`thumbs::only`, with `Library::marks`), old ones too; the whole folder can be deleted.
- A clip that is only in the cloud is not opened: that would download it.

`src/scenes.rs` draws made-up scenes for the pictures of the website and the tests (`PLUME_REPLAY_SAMPLE`); test builds only.
