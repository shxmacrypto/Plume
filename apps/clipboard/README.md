# Plume Clipboard

A fast, private clipboard history for Windows: everything you copy (text, links, pictures, files), pins you keep
forever, snippets you type often, and a small panel that pastes them into any app.

## What it does

- **Watches the clipboard** the moment it changes (Windows tells it: `AddClipboardFormatListener`, no polling) and
  keeps text (with its HTML and RTF formatting), links (detected), pictures (a PNG and a small PNG thumbnail, made
  with Windows Imaging Component) and copied files (their paths).
- **The panel**: **Ctrl+Shift+V** (any shortcut you like, registered with `RegisterHotKey`: no keyboard hook) opens a
  small window near the text cursor, or the mouse, with the chosen item whole beside the list. Type to search, up and
  down to choose, left and right to see one kind only, **Enter** pastes into the app
  you were in (the item goes on the clipboard, that app gets the keyboard back, Plume presses Ctrl+V with
  `SendInput`), **Shift+Enter** pastes the text without its formatting, **Del** removes, **1–9** paste at once
  (**Ctrl+1–9** while searching), **Ctrl+Enter** opens a link or shows files in their folder, **Ctrl+P** pins, **Esc** closes.
- **Paste changed** (Ctrl+E in the panel): upper or lower case, on one line, a link without its trackers, tidy JSON.
- **Text of a picture**: "Copy its text" (Ctrl+T in the panel) reads a screenshot with Windows' own reader, on this PC.
- **Several at once**: Ctrl+Space or Ctrl+click marks lines, Enter pastes them together, in the order chosen.
- **Undo**: the last item deleted comes back with "Undo" or **Ctrl+Z**, for a minute.
- **Where it comes from**: each item shows the real name and icon of its app, read from the program itself, and the site
  when it was copied in a web page ("Google Chrome · github.com"). Only the name of the site is kept, never the rest of
  the address. Right-click an item to list only that app or site, or to never keep its copies again.
- **"Copy" buttons of web pages** are kept like any copy, also when the page gives only formatted text or a drawing.
- **Easy to find**: items are listed by day, and a copied colour (`#c026d3`, `rgb(…)`, `hsl(…)`) shows as that colour.
- **Pins**: kept forever, in the order you choose (arrows on the Pinned page). Its pin button, its right-click menu or Ctrl+P.
- **Snippets**: named texts with a trigger like `;sig`. Type the trigger in the panel and Enter pastes the snippet.
- **The window**: the whole history with filters (all, text, links, pictures, files, pinned) and a search, the
  snippet editor, and the settings (how long, how many items and how much room, largest picture, pictures and files on or
  off, encryption, pause, shortcut, ignored apps and sites, paste after picking, start with Windows, theme, language: the one chosen in
  Plume Suite or Windows', or any of Plume's eleven languages, each under its own name).
- **Limits**: how long (1 day to always), how many items (up to 50,000) and how much room on the disk, from a list or a
  number of your own; each shows what is used now. Lowering one says first how many items would go. Largest picture: 2 to
  50 MB. Copying the same thing again moves it to the top instead of adding it twice. Pins never count and never expire.
- Closing the window keeps it running with its icon near the clock (Open, Open the panel, Pause, Quit).
  It can start with Windows, in the background: the window says once when it does not, with a button that turns it on.

## Sensitive copies

- A copied text that looks sensitive is marked: a **password** (one word of 8 to 64 characters mixing at least three
  of capitals, small letters, digits and symbols, and not a link, a path, an e-mail address, a name from code or a
  file name), an **IP address** (IPv4 or IPv6, alone or with a port), or a **key** (API keys and tokens with a
  well-known prefix such as `sk-`, `ghp_`, `xoxb-`, `AKIA`, JWTs, private-key blocks).
- It shows as `••••••••••` with its kind, in the window and in the panel. The eye button shows it while it is held,
  or for 5 seconds after a click. The search never looks at what it hides. Pasting it pastes the real value,
  marked so that Windows' own clipboard history (Win+V) and cloud clipboard do not keep it.
- It is always sealed on disk with DPAPI (even when the history is not encrypted), without its formatting, kept only
  a short time (1 hour by default, 5 minutes to 1 day), pinned only after a question, and never made into a snippet.
- Settings: each kind on or off, the keep time, "Never keep sensitive items" (skipped like private content), and
  "Clear sensitive items" (also in the icon's menu).

## What is never kept

- Anything an app marks as private. Password managers add `ExcludeClipboardContentFromMonitorProcessing`, or set
  `CanIncludeInClipboardHistory` or `CanUploadToCloudClipboard` to 0; `Clipboard Viewer Ignore` counts too. Plume
  does not even read such content.
- Copies made in the ignored apps (by exe name of the clipboard's owner). By default: KeePass, KeePassXC, 1Password,
  Bitwarden and Plume Passwords. Copies made on the ignored sites and their subdomains.
- Copies made in a private window of Chrome, Edge and the browsers made like them, which mark them as private.
- Anything copied while it is paused, texts over 4 MB, and pictures over the size you chose.

## Where it lives, what goes online

- Everything stays in `%LOCALAPPDATA%\Plume\Clipboard`: `history.dat` (sealed by Windows for your account with DPAPI,
  the default) or `history.json`, `images\` (the pictures, sealed the same way), and `settings.json`.
- The history is written a moment after each change on a thread of its own (the window never waits for it, however
  large the history), and once more at quit, waited for. Pictures that no history refers to (left by a crash between
  a copy and its save) are deleted at start, unless a history set aside because it could not be read
  (`history.dat.bad`…) is still in the folder.
- A history or a `settings.json` that cannot be read is moved aside (`.bad`), never written over; if another program
  holds it so that it cannot even be moved, nothing is saved over it until the next start.
- **Nothing goes online.** Plume Clipboard opens no network connection.

## Running it

```
plume-clipboard.exe                 the window
plume-clipboard.exe --background    only the icon near the clock (start with Windows)
plume-clipboard.exe --panel         opens the panel of the running Plume Clipboard
plume-clipboard.exe --unregister    no more start with Windows, and the running Plume Clipboard quits (uninstall)
```

## Building and testing

```
cargo build --release -p plume-clipboard
cargo test -p plume-clipboard
cargo build --profile fast -p plume-clipboard --features test-hook
```

The unit tests cover the history (dedupe, limits, pins and their order, search, snippets, the panel's list, saving
plain and sealed), the clipboard formats (private formats, link detection, file lists), pictures (PNG, thumbnails,
DIBs both ways), the shortcut's parsing, the panel's placement, and that every text has its French. They never touch
the real clipboard.

A `test-hook` build is driven by a script through a JSON socket on 127.0.0.1 (see `src/test_hook.rs`). The test
environment keeps the user's clipboard, keyboard and settings out of it:

| Variable | Effect |
| --- | --- |
| `PLUME_CLIPBOARD_TEST_PORT` | the test socket's port (test builds) |
| `PLUME_CLIPBOARD_DIR` | the data folder instead of `%LOCALAPPDATA%\Plume\Clipboard` |
| `PLUME_CLIPBOARD_HOTKEY` | the shortcut instead of the setting (`none`: no shortcut; a test build then still shows the configured one, for pictures of the window) |
| `PLUME_CLIPBOARD_FAKE_INPUT` | a file: clipboard writes and Ctrl+V are written there instead of done (test builds) |
| `PLUME_CLIPBOARD_OPEN` | with the file above, how opening a link or a folder ends: `2000` (after that many milliseconds), `2000 fails` (test builds) |
| `PLUME_CLIPBOARD_RUN_KEY` | the registry key for "start with Windows" (test builds) |
| `PLUME_CLIPBOARD_NOACTIVATE` | windows and panel show without taking the keyboard |
| `PLUME_CLIPBOARD_LISTEN=0` | the clipboard is not watched (the user's copies stay out of the test) |
| `PLUME_SUITE_THEME`, `PLUME_SUITE_LANG` | theme (`dark`, `light`) and language (`en`, `fr`, `es`, `de`, `it`, `pt`, `nl`, `pl`, `tr`, `ja`, `zh`) when the settings say "System" |

`tests/ui/test_clipboard.py` drives such a build; its first lines say how. `tests/ui/test_copies.py` tests real copies in a
clipboard of its own, never yours.

The socket's `roundtrip` command is the one moment a test touches the real clipboard: it saves every format on it,
writes an item (marked private, so Windows' own clipboard history skips it), reads it back, and puts everything
back as it was, checking that it is identical.
