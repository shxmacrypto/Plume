# snap: windows, pages, controls, keys

Read this when you change the main window (`src/ui/mod.rs`, `pages.rs`, `settings_view.rs`), a small window (`card.rs`, `pin.rs`, `bar.rs`, `read.rs`, `editor.rs`) or the two bars of the frozen screen (`src/board/bars.rs`). How the frozen screen works: [internals-frozen-screen](internals-frozen-screen.md).

## The frozen screen (`src/stage/`)

- Before an area: the window under the pointer is bright with its program and size, a magnifier with the colour follows the pointer, one line of help at the top.
- With an area: size above it, 8 handles, a vertical bar beside it (`Hit::Tool`, `Color`, `Thick`, `Undo`) and a horizontal one below (`Copy`, `Save`, `Pin`, `Read`, `Share`, `Record`, `Create`, `Drop`, `Print`, `Drag`, `Close`). Without room they go to the other side, then inside (`bars::place`). Buttons for apps that are not installed, and Share while it is off, are not there.
- To record: the bar below becomes the options (sound, microphone, pointer, Start).

| Input | Action |
|---|---|
| Enter, Ctrl+C, double click | copy and close |
| Ctrl+S / Ctrl+Shift+S | save / save as |
| Ctrl+A | the whole screen, then all of them |
| Ctrl+P, Ctrl+T, Ctrl+R, Ctrl+D | print, pin, read text, share |
| Ctrl+Z / Ctrl+Y or Ctrl+Shift+Z | undo / redo |
| P L A R F E H T N B X | a tool; the same letter again leaves it |
| arrows / Shift / Ctrl | move the area or the chosen note / resize / by 10 pixels |
| Del | delete the chosen note |
| Shift, Ctrl while dragging | square; no sticking to the windows |
| wheel | thickness |
| right click | gives up the area, then closes |
| Esc | closes the open list, then the frozen screen |

## The main window

Sidebar: Capture, History (count), a card with the shortcut, Settings at the bottom. Below 44 px of the top: the drag caption.

- Capture (`pages.rs`): the delay, a card per kind of capture with its shortcut, "Same area again" once there was one, the last captures.
- History: cards with miniature, title, date, size; length on a video, days left on a shared one. The menu (right click, the dots, the Menu key) has open, copy, copy the link, erase the link, pin, read text, share, open the folder, delete.
- Settings (`settings_view.rs`): Shortcuts, Captures, Videos, History, Share (only when it exists), General.

| Input | Action |
|---|---|
| Ctrl+1, 2, 3 | the pages |
| Ctrl+F, or typing in the history | search |
| arrows, Enter, Ctrl+C, Del, Menu | in the history: choose, open, copy, Recycle Bin, menu |
| Home, End, PageUp, PageDown, wheel | scroll |

Closing hides the window; the icon near the clock stays.

## The small windows

- Card (`card.rs`): questions, notices, progress, the optional preview. Bottom right of the screen of the pointer, never takes the focus unless it asks something. A notice leaves after 4 s, not while the pointer is on it. Esc closes a notice, not a question.
- Pin (`pin.rs`): drag to move, wheel or + and - to zoom, 0 for 100 %, Ctrl+wheel for opacity, arrows to move, Ctrl+C, Ctrl+S, double click for the actual size, Esc to close, right click for the menu.
- Bar of a recording (`bar.rs`): time, pause, stop, throw away (asks a second press). It is excluded from captures, as is the red frame.
- Read text (`read.rs`): the words found in a field that can be changed, Copy.
- Editor (`editor.rs`): a picture of the disk with the same bars; the area crops it. Closing with marks not saved needs a second press.
