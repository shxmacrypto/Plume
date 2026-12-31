# plume-account: records, merging, one exchange

Read this when you change what is kept in the account, how two devices agree, or how an exchange is made.

## Records

- A record is `(kind, name) → fields`; each field is `(stamp, value)`. For each field the greatest stamp stays; at the same stamp, the greatest value (`merge::compare`), so the result does not depend on the order of arrival. `null` is "taken away". Unknown kinds and fields are kept and sent as they are: an older version never damages what a later one wrote.
- `Clock`: milliseconds in steps of 16, never behind what was seen (`see`), never beyond `MAX_STAMP`. A PC whose clock is wrong stays in order with the others.
- Kinds of "music": `song` (named by its video, its SoundCloud address or its tags), `list`, `item` (a song in a list, with its place), `plays` (one per device and day). Fields: `services/account/PROTOCOL.md`, section 4.

## `music::round`: three sides

`round(doc, clock, base, now, …)` compares the library now (`View`), the library at the last exchange (`Base`) and what the account holds (`Doc`):

1. What moved between `base` and `now` was done by the person here: it becomes records with new stamps.
2. What moved in `doc` was done elsewhere: it becomes `Change`s for the library.
3. Without a `base` (first sign-in, state lost, older library): both sides are joined. Nothing is removed, a song liked on one side is liked, two playlists of the same name become one.

- **The same song under two names**: a file (`m:` and its folded tags) and a video (`y:`) are tied by the field `y` of the `m:` record. `round` always speaks of the final name; the old one only points to it.
- **Files**: each device says for itself that it has the file (a field per device). A file deleted on one PC does not take the song from the others.
- **Places**: an `item` has a short text between those of its neighbours (`order::between`): moving a song writes one record. When texts get long or equal, the list's places are written again.
- `Base::meet` is called with the library as it became: what it could not hold (a value of a later version, a song without a way to play) is not seen as a removal at the next exchange.

## One exchange (`State::exchange_with`)

1. `pull`: everything after `since`. A server that knows less than we read (restored from a copy) gets everything again.
2. `round`, and `plays` for the listening history: `Plays::Mine` (shared), `Off` (what this device had sent is taken away), `AsTheyAre`.
3. `push`: one batch or more. When another device wrote in between, its batches are read before going on.
4. More than 24 batches, or old pieces heavier than half of the first: they are packed (`plume_pack`), all or only the recent ones. The server refuses a pack that would forget something.
5. The caller changes the library, saves it with the new `mark`, then saves the state.

A crash between any two steps loses nothing: with a library older than the state (`mark`), the next exchange joins as at the first sign-in; records sent twice merge into themselves.
