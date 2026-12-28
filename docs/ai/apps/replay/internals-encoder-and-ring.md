# replay: encoder and memory

Read this when you touch quality, memory, the start or the end of a clip: `src/engine/encode.rs`, `src/engine/ring.rs`, `src/engine/mod.rs` (`Saver`, `Clip`).

## The encoder (`Encoder`)

- The H.264 encoder of the graphics card's maker (Intel, NVIDIA, AMD), found and driven through Media Foundation. No software encoder: without a hardware one, `Trouble::NoEncoder`. Its maker must be that of the card used.
- When the maker has two cards in the PC, each driver brought an encoder of the same name: the one of the card used goes first (`arrange`; `BY` is where Windows writes which device brought it). One that took pictures for two seconds and gave none goes last until the app is started again (`MUTE`). `--codecs` lists them.
- It works only once it has given a picture: `Encoder::works`, before which `Tell::Ready` is not sent. `Encoder::silent`: it owes some and gives none.
- It is an asynchronous transform driven by hand: it says "I want a picture" and "one is ready"; the thread `encoded` waits for these events. `Out` receives the bytes ("Annex B").
- Tuned to leave the game alone: variable bit rate with a peak at 1.5 times the average, no analysis pass, no look-ahead, no B pictures (nothing waits for the next picture). `prepare` sets these before and after the kind of video: some drivers take them only before, some only after.
- `Care`: how fine, pictures between two whole ones, and whether nobody waits for each picture (`last`: files made from a clip) or they must be on time (a game).
- `ONE`: encoders are opened and closed one at a time; some drivers do not bear two at once.

### What waits

The encoder takes one picture at a time, at no regular pace (Intel's looks at its work 64 times a second). `Line` holds up to `LINE` pictures for it. Without that line, one picture in twelve was lost on a 144 Hz screen. When it is full, `Encoder::ready` says no and the picture counts as late (`Count::late`); three seconds of refusal and the encoder is opened again (`stuck`).

`convert::POOL` pictures exist in all: those in the line, in the encoder, and the one shown again.

### Bits

`encode::bits(w, h, fps, sharp)`: 12, 20 or 35 Mbit/s for 1080p at 60, scaled with the pixels and the pictures a second, less than in proportion. `flow::memory_for` uses it for the "About … a minute" of the settings. One minute at the default choice is 144 MB, as the page writes it (151 million bytes).

## The ring (`Ring`)

- What is kept is made of `Piece`s of one second. Each begins with a whole picture, except the one that goes on after a clip was taken (`Ring::before` closes the piece being filled). Sound packets lie in the piece being filled.
- A clip (`Cut`) shares the pieces (`Arc`): nothing is copied, the capture goes on, and the memory is freed when the clip is written.
- `close` copies a piece to its exact size: a buffer that grows holds up to twice what it needs.
- Kept: the length asked plus `MORE`, because a clip is taken a little after the key and starts on the whole picture before. `most` limits the bytes too: an encoder may go over its average.
- `before(until, long)`: starts at the whole picture before, so up to one second earlier than asked, and ends at the moment of the key.
- A hole longer than `HOLE` empties it: the PC slept, or the capture was away; what was before and after are not one clip. Even a still game has a picture every second. Sound alone is taken for `HOLE` + `MORE` after the newest picture, no longer: while no picture can be had (the PC is locked), the memory stays as it is, and what was kept can still be saved.
- It is also emptied when the size changes, when the encoder's first words (SPS, PPS) differ after an opening, and after a pause.
- The length can change at any time without losing anything (`Engine::keep`): read `Ring::keep`, not `Want::keep`, once started.

## Saving (`Saver::clip`, `Clip::write`)

`Saver` is a small handle that lives apart from the engine. The caller waits for `SETTLE` after the key: sound comes a little after its picture. `Clip::write` writes a `.plume-tmp` file, asks the disk to take it for good, then renames it; the rename is tried for a few seconds, because an antivirus or a cloud folder may hold a new file.

## Measures

`--bench` prints pictures a second, late ones, processor time by thread, memory ([tests](tests.md)). `PLUME_REPLAY_TRACE` prints the time of each event.
