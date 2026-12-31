# snap: the frozen screen and the drawing board

Read this when you change choosing, drawing, the bars or what a capture contains.

## Units

Everything (`Px`, notes, windows, pointer) is in pixels of the desktop, negative coordinates included. A `stage::View` says which part a window shows and turns pixels into its units (`px`, `dip`, `rect`), with the monitor's scale. The editor uses the same `Stage` with one tile at (0, 0) and a `View` that zooms.

## Freezing (`stage::over::open`)

One `Tile` per monitor (`screen::grab`, GDI with `CAPTUREBLT`), one topmost popup per monitor, each painted before being shown. The list of windows (`screen::windows`) is taken at the same moment, so what is chosen matches what is seen. On a screen in HDR (`light::white`), what GDI gives is replaced by Desktop Duplication's picture brought to ordinary colours (`light::still`); when Windows does not give it (a turned screen, a remote session), GDI's stays. Windows of Plume Snap are excluded from captures (`keep_out_of_captures`). A window that refuses captures gives black pixels: nothing is tried to avoid it.

## Choosing (`Stage`)

- `press`: what the button holds (a new area, a handle, the area itself, a note).
- Under the pointer without a press: the window there is lit; a click takes it. What is taken is what the frozen screen shows there, also where another window covers it.
- `ready()`: an area exists and nothing is being pulled: the bars show. `Goal::Text` acts as soon as the area exists; `Goal::Color` never has an area.
- While a text is typed, the arrows are its own: by letters, by words with Ctrl, by lines.
- Right click goes back one step: typing, note, tool, area, close.

## The board (`src/board/`)

- `model::Doc` is a list of `Note { id, shape, color, thick }`; `Work` keeps the past. A gesture is one step (`begin`, `end`).
- `render::marks` draws every note with Direct2D, on the screen and in the export: the same code, so they match.
- What hides is not drawn: `render::patches` computes pixels with `redact::cover` (averages of blocks of at least 16 pixels plus steady noise) from the picture itself and the patches before it.
- `render::export` pastes the patches, then draws the marks on the pixels: nothing hidden remains.

## The bars (`board/bars.rs`)

`sizes` chooses one or two columns for the upright bar; `place` puts it on the right (else left, else inside) and the lying bar under (else over, else inside), always whole on the monitor with most of the area (`Stage::home`). Tests: `the_bars_are_always_reachable` and its neighbours.

## Speed

`over::TIMES` holds the milliseconds from the key to: screens grabbed, windows made, image shown. The test script reads them with `stage`. The threads that read the screens and the one of the windows go before the ordinary ones (`sys::go_first`), and the main window is drawn once out of sight at the start, so that the graphics card is ready for the first capture.
