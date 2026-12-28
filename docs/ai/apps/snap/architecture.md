# snap: architecture

Read this when you need the start-up order, the windows, the threads, or the path from a key to a file.

## Start-up (`src/main.rs`)

1. `--unregister`: asks the running one to quit, gives Print Screen back, removes the Run value, exits.
2. Single instance (skipped with `PLUME_SNAP_TEST_PORT`): `launch::start` sends the arguments to the window marked `MARK`, one per line, except for a background start, which gets the right to come in front; this process ends.
3. DPI awareness per monitor v2, OLE, Windows' own libraries kept in memory (`sys::keep_parts`), `Gfx::new`, settings, language, theme.
4. Main window (`ui::App`), hidden unless it was asked for (`Ask::Open`, `Ask::Page`); shortcuts (`register_keys`); tray icon.
5. Hook: `WM_HOTKEY`, tray messages, `TaskbarCreated`, `WM_CLOSE` hides the window.
6. A thread looks for recordings a stopped PC left (`record::rescue`).
7. The request of the command line is posted to itself (`Msg::Ask`).

## Windows (all on the UI thread)

| Window | Item | Life |
|---|---|---|
| main: Capture, History, Settings | `ui::App` | always there, usually hidden |
| the frozen screen, one per monitor | `stage::over::Over`, sharing one `Stage` | from the key to the choice |
| small card (notice, question, preview, progress) | `ui::card::CardWin` | one at a time (`App::card`) |
| pins | `ui::pin::Pin` | until closed |
| editor | `ui::editor::Editor` | one per picture |
| text read | `ui::read` | |
| red frame, recording bar, countdown | `ui::bar` | during a recording, a delay |

`App` owns the state. The other windows never touch it: they post a `Msg` (`src/msg.rs`), heard by `App::hear`. Buttons of cards carry an `Act`, done by `App::press`.

## From the key to the file

1. `WM_HOTKEY` → `App::hotkey` → `ask` → `capture`. The time counted starts when Windows sent the key (`asked_at`).
2. `over::open`: grabs every monitor (`screen::grab`), lists the windows, makes one topmost window per monitor, draws them, then shows them together. `over::TIMES`: milliseconds after the key when the screens were grabbed, the windows made, the image shown.
3. The person draws (`Stage`, `Board`). A button or a key gives a `Do`.
4. `over::perform` composes the picture (`Board::export`), closes the frozen screen, posts `Msg::Did(Do, Shot)`.
5. `App::did`: copy, save, pin, read, print, record, share. `App::keep` writes the file and its thumbnail on a worker, among the app's own captures when the chosen folder refuses it; `Msg::Kept` adds it to the history. "Save as" cancelled or failed: `Msg::Unsaved`, kept there too.

The editor keeps its window: a request to save carries its number (`Shot::editor`), and `Msg::Written` answers it. Only then are the marks of that moment counted as saved. When the folder refuses the picture and that window is already closed, the picture goes to the history.

## Threads

| Thread | Work |
|---|---|
| UI | windows, drawing, clipboard |
| workers (`flow::work`) | encoding, reading files, text recognition, thumbnails |
| recorder (`record::start`) | pictures, encoder, disk watch |
| listeners (`record::audio::listen`) | one per sound source |
| sharing (`share::send`, `forget`) | network |

A worker that uses COM or WIC calls `pic::init_thread` first.
