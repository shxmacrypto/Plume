# snap: features

Read this when you need the list of what the user can do, with the item that does it and its limits.

| Feature | Item | Limits, default |
|---|---|---|
| Freeze the screen | `over::open` | Win+Alt+S, Print Screen after a yes, tray click, window, command line |
| Choose an area | `Stage::down`, `moved`, `up` | sticks to window edges (Ctrl: free), Shift: square; a click takes the window under the pointer |
| Whole screen, all screens | `Stage::take_all` | Ctrl+A, again for all |
| Move and resize the area, notes stay | `area::pull`, `area::nudge` | 8 handles, arrows, Shift+arrows resize, Ctrl: 10 pixels |
| Magnifier | `Stage::lens` | while choosing; shows the colour |
| Draw | `model::Tool`: pen, line, arrow, box, filled box, ellipse, marker, text, steps, blur, pixels | a letter chooses each (`Tool::key`); wheel: thickness |
| Move in a text being typed | `Board::type_key` | arrows, Ctrl+arrows by words, Home, End |
| Undo, redo | `model::Work` | 200 steps |
| Hide for good | `redact::cover` | blocks of at least 16 pixels, from averages |
| Copy | `clip::picture` | PNG and DIB; Enter, Ctrl+C, double click |
| Save, save as | `App::keep` | PNG or JPEG; Ctrl+S, Ctrl+Shift+S |
| Pin on the screen | `ui::pin` | Ctrl+T; wheel zoom, Ctrl+wheel opacity |
| Read text | `src/ocr.rs` | Windows.Media.Ocr, on this PC; says when no language is installed |
| Print | `src/print.rs` | Ctrl+P, Windows' print dialog |
| Record | `src/record/` | MP4, 15/30/60 images/s; sound of the PC, microphone, pointer; pause |
| Screens in HDR | `src/light.rs` | captures and videos in ordinary colours; a turned screen: videos only |
| Colour picker | `Goal::Color` | HEX, RGB, HSL |
| Delay | `ui::bar::count` | 3, 5, 10 s, or `--delay` up to 60 |
| Same area again | `Ask::Again` | |
| Drag out | `src/drag.rs` | the capture as a file |
| Open in Plume Create, Convert (GIF), Drop | `sys::sibling` | shown when installed |
| History | `src/history.rs` | grid, search by date, title, program; 500 MB of unsaved captures |
| Editor for pictures of the disk | `ui::editor` | same tools as the frozen screen |
| Share with a link | `src/share/` | hidden while `SHARE_LIVE` is false; 7 days |
| Start with Windows, languages, themes | settings | offered once after the first question |

Not published on the hub's Today page: a capture is private.
