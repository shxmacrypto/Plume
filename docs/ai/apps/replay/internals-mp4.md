# replay: MP4 files

Read this when a clip does not play somewhere, or when you touch `src/engine/mp4.rs`, `src/mp4read.rs`, `src/export.rs`.

## Writing a clip (`engine/mp4.rs`)

- The bytes of the encoders, as they are. The index is first: a clip plays while it is still being sent.
- No "edit list": players do not agree on them. The first picture and the first sound are at 0; packets of silence fill what is missing. No track starts late.
- `lay` turns the encoder's "Annex B" into what MP4 wants, and keeps SPS and PPS apart in `Shape`.
- Pictures count in 90 000 a second, sound in 48 000. Half a second of each track in turn.
- Only the first sound track is enabled; the others are there for editors.

`mp4::write` is given a `Cut` and an `About` and knows nothing of threads or files.

## Reading (`mp4read.rs`)

`Movie::read` reads the index only, never the pictures. `Facts` is what the pages need: length, size, pictures a second, date, names of the sounds, moments of the whole pictures and the bytes before each.

The file is **never believed**: any number may be wrong. Every size is checked and capped; a damaged file gives `None`, never a crash or gigabytes of memory. The tests spoil good files at random (`sample::spoil`). Files in fragments (`moof`) are read too: other recorders make them.

## Files made from a clip (`export.rs`)

`Work::start(Job, done)`: thread `made`, on the economical cores (`sys::gently`). Dropping `Work` stops it. One job at a time (`Core::making`). `guess` tells the size before.

Common to all: the original is only read; the new file is `.plume-tmp`, marked to vanish if the program dies, then synced and renamed. If the name was taken meanwhile, a free one is used.

| `Make` | What it does |
|---|---|
| `Part` | copies packets, all sounds. Starts on a whole picture. Nothing is encoded again, so nothing is lost |
| `Under(bytes)` | a plain copy if that fits. Else pictures are encoded again: aims at 95 % of the limit, `ladder` chooses size and pictures a second, the bits are shared again as it goes; at most three encodings, then `Fail::TooLong`. Only the sound that is heard |
| `Tall { at }` | 9:16 cut out of the picture, 1080 × 1920 (720 × 1280 for a small original), 60 pictures a second at most. Only the sound that is heard |

- "Under 20 MB" is 20 × 1 000 000 bytes, less 5 % when pictures are encoded again (a plain copy may take it all): places that count megabytes another way take it too.
- Windows cannot always seek in a file in fragments: `plain` makes an ordinary copy first.
- `Awake` keeps the clock of Windows fine while encoding: without it, encoding with the window closed took four times longer.
- `PATIENCE` counts only real waits for the card: a PC that slept does not make it fail.
- A few pictures that cannot be decoded are skipped; too many, `Fail::Read`.

Try one by hand on a test build: `--make` ([tests](tests.md)).
