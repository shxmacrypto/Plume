# replay: window, pages, keys

Read this when you change a page, a control, a key of the window, the key that saves, or the icon near the clock.

## The window (`src/ui/mod.rs`)

One window, one page at a time (`Where`): `First`, `Clips`, `Clip(id)`, `Settings`. The sidebar is beside `Clips` and `Settings`. Closing the window hides it: the app goes on near the clock, and says so the first time. Only "Quit" in the menu of the icon, `--quit`, or Windows closing ends it.

A page is a `Page`: `paint`, `above` (its menu or dialog), `modal`, `full` (it fills the screen: neither buttons nor edges of the window), `foot` (what its controls take at the bottom: the words of the app go above them), `event`, `over` (which pointer), `enter`, `leave`; in test builds `targets` and `describe`. It never changes the app itself: it calls `Core::ask(Do::…)`, done once the event is over. What went well is told with `Core::say`, what went wrong with `Core::complain`.

Controls are drawn by `Board` (`src/ui/kit.rs`): each has a value (`Hit`) and a place; `Board::mouse` gives back `Did::Click(hit, n)` (`n`: 2 for a double click). The tests find them by the `Debug` name of that value, and so do Tab and screen readers: a name of `side.rs` must not be one of a page (hence `TurnOn`, `NoKey` there, `ToSettings` in `home.rs`).

Colours: `theme_for` (small grey words darker than the kit's in the light theme; the contrast themes of Windows).

| Page | File | Notes |
|---|---|---|
| Sidebar | `src/ui/side.rs` | state card (shape, words, seconds kept, memory, troubles), "Save", yes or no to a question, "All clips", "Favourites", games, room on the disk, "Settings" |
| First start | `src/ui/first.rs` | until "Get started", every page but the trial's clip leads back here |
| Library | `src/ui/home.rs` | clips by day, cards, search, ticks and a bar at the bottom, menu of a card |
| Clip | `src/ui/clip.rs`, `src/ui/clip/cut.rs` | player and cut; fills the window. `cut.rs` is the part without a window, tested alone |
| Settings | `src/ui/settings.rs` | `Form` draws the rows, also those of the first start. A change counts at once |

## Keys of the library

| Key | Does |
|---|---|
| arrows, Page Up, Page Down, Home, End | move the ring; with Shift, tick from where it was to where it goes |
| Enter | plays |
| Space | ticks. Ctrl+click ticks one, Shift+click up to there, Ctrl+A all |
| Ctrl+C, F, F2, Delete | copy, favourite, rename, Recycle Bin |
| Shift+F10 or the Menu key | menu of the card |
| Ctrl+F | search: every word must be in the title or the game; capitals and accents do not count |
| Esc | one step back (rename, ticks, search, the ring) |
| Ctrl+, | settings (from the library or the settings) |

## Keys of a clip (`cut::key`)

| Key | Does |
|---|---|
| Space, K | play or pause |
| Left, Right; J, L | one second; five seconds |
| , and . | one picture back, further |
| Home, End | start, end of the part; once more: of the clip |
| I, O | the part starts here, ends here |
| Enter | saves the part as a new clip |
| Ctrl+S | trims: the part takes the place of the clip |
| Ctrl+C | copies the part |
| Ctrl+Shift+C | copies the frame that is seen (first line of the "..." menu too, and of a right click on the picture) |
| Up, Down, M | volume, mute |
| F, F2, Delete | favourite, rename, Recycle Bin |
| Page Up, Page Down | the clip before, the next one |
| F11, Esc | full screen; back |
| with the frame for phones | Left, Right slide it (Shift: more), Enter saves, Esc leaves |

Under the pointer, for the time of a double click after a clip came or filled the screen (`came`): "Delete" does not answer, nor the second press of a double click. Otherwise a double click on "Delete" bins two clips, and one on a card opens its clip paused, in full screen. The clip before and the next one answer at once.

## Keyboard and screen readers everywhere

- Tab goes in the order of the eyes: sidebar, then page (`Canvas::arrange`).
- A menu opened with the keyboard is on a line from the start (`Menu::keyed`): the one in use, else the first.
- Said aloud (`plume_ui::access::say`): every word at the bottom of the window (`Core::say`, `Core::complain`), a clip saved, a trouble with a game, a key or a name that is refused, the trial.
- A message with a button stays while the keyboard is on that button.
- What is held with the mouse is let go when the window is left (`Event::Active(false)`).

## The key that saves (`src/keys.rs`)

- Asked from Windows (`RegisterHotKey`). There is no keyboard hook: the app never sees the other keys, except in its settings while the person chooses one.
- While a game is kept or a question is asked, the same key with Ctrl or Shift held is taken too: a player who runs holds Shift.
- A key without Ctrl, Alt or Win (F9) is taken only while a game is kept or a question is asked: elsewhere it may write something. After a game closes it is held for 30 seconds more.
- `Held::Shared`: another program has it. While a game is kept or a question is asked, it is then read forty times a second (`EVERY`) and asked for again (`AGAIN`: not more than once every two seconds), and the sidebar says "Another program uses this key too". A button of the mouse, which Windows never gives, is read the same way but is `Held::Yes`: nothing is said of it.
- Refused: a letter or a digit alone, F12 alone (Windows keeps it), Alt+F4, what writes a character with AltGr.

## The icon near the clock (`src/tray.rs`)

`Look`: `Off` grey, `Waiting` a ring, `Ready` a green dot, `Problem` an orange triangle. Click: the window. Right click: `App::tray_menu` (save, copy the last clip, on or off, open, folder, settings, quit), with the state of that instant. What goes wrong with one of its lines is said over the screen when the window is not seen (`App::aloud`). The icon follows `App::tick`: once a second while the window is seen or a capture starts, every five seconds while a game is kept, never otherwise. Windows may refuse an icon while it starts: tried again for a while; put back when the taskbar is made again.

## Words over the game (`src/toast.rs`)

A small window at the top right of the game's screen: it lets clicks through, is never activated, and is left out of captures. Not shown when a game holds the screen for itself. Shown for: a clip saved (setting, off), a clip that had to go in another folder, a game that cannot be captured, a press that saved nothing (if the setting is on or the window is not seen: else the window says it), a question and its yes, and the first time the window is closed.
