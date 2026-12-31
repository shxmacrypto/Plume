# snap: traps and invariants

Read this when a change touches capturing, hiding, Print Screen, recording or sharing.

## Invariants

- **Hidden means destroyed**: `render::export` replaces the pixels before anything else is drawn; a test looks for the original pixels in the result.
- **Windows' Print Screen setting changes only after a yes**, and goes back when the option is switched off and in `--unregister`. If the person changed it in Windows meanwhile, their choice stays.
- **A window that forbids capture is respected** (`WDA_EXCLUDEFROMCAPTURE` and its older form): Plume Passwords stays out.
- **Nothing goes online without a press on Share.** Reading text, colours, history: on this PC.
- **The limit only removes the app's own copies** (`saved` false), never a file of the person's folder.
- **A capture is let go only once it is written**: what the chosen folder refuses goes to `captures\`, and the editor counts its marks as saved when `Msg::Written` says so.
- **The number of a capture never names another one** (`History::next`), and "Update the capture" checks the file as well.
- **The shortcuts are silent only while new keys are typed**: whatever ends the typing goes through `App::stop_typing`.
- **A picture of the disk is only written over after "Save" in the editor**; unsaved marks are asked about when closing.
- **Sound sources are off until the person turns them on**, and the bar shows which ones are heard.

## Windows quirks handled

- The windows feature of the crate is recompiled for each app: the first build of `plume-snap` takes minutes.
- `GetCursorPos` and window rectangles are only true pixels because the process is per-monitor DPI aware; the made-up monitors of the tests have their own scale.
- A window's rectangle has an invisible border: `screen::frame` asks DWM.
- Windows.Graphics.Capture gives no new picture while nothing moves: the last one is written again.
- GDI and an ordinary capture give a screen in HDR pale and burnt out: there, and only there, the picture is taken with all its light and brought down by `light::Pass`. `light::white` says which screens, and is asked again each second while recording (HDR turned on, a window that changes screen).
- Windows' own converter of plain pixels uses the numbers of BT.601 for a video smaller than HD, whatever the file says: the encoder is always given NV12 made with those of BT.709 (`video::nv12`, the video processor).
- Windows asks to be asked before it leaves its yellow border out of a recording (`ask_for_no_border`); a refusal changes nothing else.
- Windows takes its capture and encoder libraries out of memory when the last thread that uses them ends, sometimes under one of its own, and the next use of what the `windows` crate remembers of them ends the program: `sys::keep_parts`, once at the start, keeps them.
- Windows sends only the release of Print Screen to a window: the shortcut being typed reads it in the hook of `main.rs`.
- A sound device that is no longer the default one gives no error, only silence.
- Windows' software encoder keeps 16 pictures before it gives the first, and `dwByteCountQueued` of the sink writer counts them as waiting until then; afterwards it is what really waits. A limit below that number would stop the recording for ever (`record::late`). `qwNumSamplesEncoded` always stays that far behind.
- A picture the graphics card drew has a buffer that says it is empty, and `WriteSample` refuses it: `CardConvert::sample` gives it its length. When the card way fails, `run` goes to the memory way without a word: the tests look at which way was used (`recording.memory` in the state).
- The encoder of a card writes its whole rate even when nothing moves (15 s of a still screen: 9 MB instead of 0.1), unless `mf::as_needed` says a variable rate.
- Windows begins each piece of a file ("moof") where the one before it ended, by the length of a single image: where pictures were left out between the two (a PC with too much to do), all that follows comes too early, ahead of the sound, and the end is missing. `take` keeps the moment of each picture and `mf::tidy` puts it back. A video saved after a crash has no such list. Windows' own encoder also moved pictures by one when it put some between others: `as_needed` asks for none.
- As soon as an encoder is given parameters of its own (`mf::as_needed`), it forgets `MF_MT_MAX_KEYFRAME_SPACING`: the distance between whole pictures is asked there too, or nobody can move in the video. Windows also says that the first picture of each piece stands on its own; `tidy` looks (`mf::whole`) and takes that mark away when it is not true.
- Some hardware encoders take every picture and give none back, or never answer (a processor and a card of AMD together): `card_encodes` tries them first, and never waits for more than 6 seconds. It starts with the options of a recording (`record::get_ready`), or the first one would begin a second late.
- A hardware encoder may be busy: a picture is then left out (`Convert::sample` gives None).
- A tray menu closes on a click elsewhere only if the window is in front.
- A screen may change while the windows of the frozen screen are being made: `over::open` then closes those it made, since `close` did not know them yet.
- Two threads may save in the same second: `files::write_new` gives each its own name.

## Looks wrong but is right

- The window is cloaked before being hidden when a capture is asked from it: the hiding animation would be in the picture.
- `Msg` carries pictures in `Arc`: cloning them is free.
- The close button hides the window; Quit is in the tray menu.
- The capture is composed before the frozen screen closes: the file never shows the bars.
