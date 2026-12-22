# Plume Snap

Screen captures for Windows, made in one place: a key freezes the screen, you drag an area and draw on it right there,
then copy or save it. No detour through a preview or another window.

## Capture and draw

- **Win+Alt+S** (or **Print Screen**, if you say yes) freezes every screen at once and dims it. Drag an area: it stays
  bright, with its size written at its corner. A click takes the window under the pointer.
- When you let go, two small bars appear beside the area. Upright: pen, line, arrow, box, filled box, ellipse, marker,
  text, numbered steps, blur, pixels, colour, thickness, undo. Lying: copy, save, pin, read text, record this area,
  open in Plume Create, send with Plume Drop, print, close.
- The area can still be moved and resized by its eight handles or with the arrows; what you drew stays in place.
- **Keys**: Ctrl+C or Enter copies and closes, Ctrl+S saves and closes, Ctrl+Z undoes, Ctrl+A takes the whole screen,
  Ctrl+P prints, Esc closes. A double click inside copies. A right click cancels the area.
- Several screens, each with its own scale, are captured in their real pixels.
- **Blur** and **pixels** destroy what they cover: it is rebuilt from averages in the picture you copy or save.

## And also

- **Pin** a capture on top of the other windows: move it, zoom with the wheel, change how much shows through.
- **Read text** in an area with Windows' own recognition, on this PC. If Windows has no language for it, Plume Snap
  says so.
- **Pick a colour** with a magnifier: HEX, RGB or HSL.
- **Record** an area, a window or a screen as MP4, with Windows' own encoder: sound of the PC and microphone (both off
  until you turn them on), pointer, pause, a red frame and a timer. The file is written in pieces: if the PC stops, what
  was recorded is saved at the next start.
- **History**: the captures as a grid, searched by date, window title or program; the ones you did not save make room
  for new ones past a limit (500 MB). Deleting sends to the Recycle Bin.
- A delay (3, 5, 10 s), the same area again, the whole screen, one window, all screens; the same from the command line.
- Waits near the clock: a click on its icon captures, a right click opens the menu.

## Print Screen

At the first start Plume Snap asks which key to use. Windows 11 may open its own capture tool with Print Screen; if you
choose that key, Plume Snap turns that Windows setting off (`PrintScreenKeyForSnippingEnabled`), remembers what it was,
and puts it back when you switch the option off or uninstall Plume Snap. It never changes it without your yes.

## Where it lives, what goes online

- Pictures and videos you save: `Pictures\Plume Snap` (setting). The rest: `%LOCALAPPDATA%\Plume\Snap`.
- A window that forbids captures (Plume Passwords, a film) stays out of them. Plume Snap does not look for a way around.
- **Nothing leaves this PC unless you press Share.** The file then goes to Plume's server, anyone with the link can see
  it, it is erased after 7 days, and you can erase it before. Only the picture's pixels are sent, without the
  information a photo file carries. A setting removes the Share button. (The button only shows once the server is on.)

## Running it

```
plume-snap.exe                      the window
plume-snap.exe --background         only the icon near the clock (start with Windows)
plume-snap.exe --area               freezes the screen (also --window, --screen, --all; --delay 5)
plume-snap.exe --again              the area of last time
plume-snap.exe --text | --color     reads the text of an area, picks a colour
plume-snap.exe --record | --stop    records an area; ends the recording
plume-snap.exe --history            the window, on the history (also --settings)
plume-snap.exe <picture>            draws on a picture of the disk (also --edit, --pin)
plume-snap.exe --unregister         no more start with Windows, Print Screen given back, and it quits (uninstall)
```

## Building and testing

```
cargo build --release -p plume-snap
cargo test -p plume-snap
cargo build --profile fast -p plume-snap --features test-hook
python apps\snap\tests\ui\test_snap.py
```

The scripts drive a `test-hook` build through a socket on 127.0.0.1. Its screens are made up and lie outside the real
desktop, its folders, registry keys, clipboard and sound are not the real ones, and it never takes the keyboard. No test
looks at the real screen. The variables are listed in `docs/ai/apps/snap/interfaces.md`.
