# snap: traps and invariants

Read this when a change touches capturing, hiding, Print Screen, recording or sharing.

## Invariants

- **Hidden means destroyed**: `render::export` replaces the pixels before anything else is drawn; a test looks for the original pixels in the result.
- **Windows' Print Screen setting changes only after a yes**, and goes back when the option is switched off and in `--unregister`. If the person changed it in Windows meanwhile, their choice stays.
- **A window that forbids capture is respected** (`WDA_EXCLUDEFROMCAPTURE` and its older form): Plume Passwords stays out.
- **Nothing goes online without a press on Share.** Reading text, colours, history: on this PC.
- **The limit only removes the app's own copies** (`saved` false), never a file of the person's folder.
- **A picture of the disk is only written over after "Save" in the editor**; unsaved marks are asked about when closing.
- **Sound sources are off until the person turns them on**, and the bar shows which ones are heard.

## Windows quirks handled

- The windows feature of the crate is recompiled for each app: the first build of `plume-snap` takes minutes.
- `GetCursorPos` and window rectangles are only true pixels because the process is per-monitor DPI aware; the made-up monitors of the tests have their own scale.
- A window's rectangle has an invisible border: `screen::frame` asks DWM.
- Windows.Graphics.Capture gives no new picture while nothing moves: the last one is written again.
- A hardware encoder may be busy: a picture is then left out (`Convert::sample` gives None).
- A tray menu closes on a click elsewhere only if the window is in front.

## Looks wrong but is right

- The window is cloaked before being hidden when a capture is asked from it: the hiding animation would be in the picture.
- `Msg` carries pictures in `Arc`: cloning them is free.
- The close button hides the window; Quit is in the tray menu.
- The capture is composed before the frozen screen closes: the file never shows the bars.
