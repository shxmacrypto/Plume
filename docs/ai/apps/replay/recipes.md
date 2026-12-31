# replay: recipes

Read this when you make a usual change: a setting, a sound, a file made from a clip, a store, a control, a text.

## Add a setting

1. Field and default in `Settings` (`src/settings.rs`); its choices as a constant and a line in `clean` if a wrong value could hurt.
2. A `Hit` variant, and a row in the right group of `SettingsPage` (`src/ui/settings.rs`).
3. Its press in `Form`: `change(core, Part::…, …)`. The `Part` says what follows: `Capture` opens the capture again (what was kept is lost, and the person is told), `Length`, `Key`, `Folder`, `Look`, or `Other` for nothing.
4. Its effect where it is read: `App::want` in `src/ui/flow.rs` for the capture.
5. `set` in `src/test_hook.rs`: which `Part` it is, if not `Capture`.
6. Its line in [data](data.md), its texts (below).

`every_choice_is_offered` (`src/ui/settings.rs`) checks that each default is one of its choices, and that `SHARPS` and `SOUNDS` have as many choices as words in the page: add a line there for a new list. Nothing checks that a new setting has its row.

## Add a choice of sound

1. A word in `SOUNDS`, its label in `SettingsPage::sound` (same order).
2. A variant of `Pc` (`src/engine/sound.rs`) and how it opens, in `open`. When Windows refuses, return an error: the clip goes on without it and this is said.
3. The word to `Pc` in `App::want`.

## Add a file made from a clip (a "make")

1. A variant of `Make`, its branch in `make`, its size in `guess` (`src/export.rs`).
2. A `Do` variant (`src/ui/mod.rs`) and its line in `App::go_on`: `App::make(id, part, make, copy)`. `copy`: the file goes in `copies\` and in the clipboard; else it is a new clip.
3. A button in `src/ui/clip.rs`, a line in the menu of `src/ui/home.rs` if it is for a whole clip.
4. A unit test with a clip of `mp4read::sample`, and a try with `--make`.

Never write in the original: a new file is made, and only `Library::replace` may give it the name of the clip. Check `Link::check` often: stopping must be quick.

## Add a store

1. A function that fills `Vec<(PathBuf, String)>` in `src/stores.rs`, its name in the list of `Stores::read` and in that of the test `real_pc_stores`, which does not show it otherwise.
2. Read files and registry only. Never ask anything online, never start the store.
3. A unit test with a made-up folder. `real_pc_stores` (run by hand) shows what this PC gives: never copy its output in a report.

## Add a game, or a program that is never one

`GAMES` (file name without `.exe`, name to show) or `NEVER` in `src/games.rs`. A star at the end means "begins with". A plain word in `NEVER` goes in `WORDS` too.

## Add a control to a page

1. A variant of the page's `Hit`.
2. Draw it with `Board::btn`, or draw it yourself and call `Board::put` with its place.
3. Its press: the `Did::Click` match of the page's `event`; what concerns the whole app goes through `Core::ask`.
4. Tests find it by itself: `hits` gives its `Debug` name.

## Add a key in the page of a clip

`cut::key` gives an `Act`, `ClipPage` does it; a unit test of `cut.rs` holds the keys. Add it to [ui](ui.md).

## Tell something from a thread

A variant of `Msg`, `msg::post` in the thread, its line in `App::hear` or `App::told`. If it belongs to a capture or a job, give it its number and ignore the old ones.

## Change a text

English in `tr("…")`, French in `src/i18n.rs`, then the flow of `docs/ai/global/i18n.md` with the app name `replay`. Holes are `{}`, filled by `fill`.

## Change a program of the graphics card

`planes::SOURCE` (every picture) or `tone::SOURCE` (HDR), then a test build, `--shaders` (it writes the `.bin` files beside the source), and build again: nothing checks that this was done. Then `cargo test -p plume-replay planes`, and **look at a clip** before believing any measure: see [traps](traps.md). `PLUME_REPLAY_BLT` compares with the video processor. How it works: [capture](internals-capture.md).

## Version

`python tools/versions.py bump replay patch`.
