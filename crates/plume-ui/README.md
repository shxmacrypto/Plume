# plume-ui

The interface kit shared by every Plume app (the 23 programs of the suite). It knows nothing about files or
mail: an app gives it a state to paint and receives events.

- `window`: a frameless window that keeps the real Windows frame (shadow, rounded corners, snapping, the snap
  layouts of Windows 11), events, timers, work handed back from other threads (`Sender`), work done after the
  current event (`Cx::after`, for anything that opens a menu or a dialog). For an app that waits near the clock:
  `create_hidden` makes the window without showing or drawing it, and `Window::rest` gives back its drawing surface
  while it is hidden.
- `canvas`: Direct2D drawing in device-independent pixels; one-line text with an ellipsis, wrapped text, text
  measuring, vector icons, images.
- `launch`: the start of a program. `start` keeps one copy open and hands it what the new one was asked; `args` reads
  the words of the command line, whatever a file's name holds.
- `edit`: the text field. A real Windows `EDIT` control placed over the window while the user types (one line,
  password, or several lines), so IME, selection, undo and the clipboard are Windows' own.
- `theme`, `icons`, `geom`, `gfx`: Plume's colours and metrics, its line icons, rectangles and colours, the
  Direct2D and DirectWrite factories.
- `dialogs`: Windows' own "save as", "choose a folder" and "choose files" dialogs.
- `Hits<Id>`: every control drawn in a frame registers its rectangle; the last one drawn is on top.

With the `test-hook` feature (test builds only), the dialogs do not open and answer from the environment.
