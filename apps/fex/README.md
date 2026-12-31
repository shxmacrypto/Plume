# Plume FEx

A fast, native file explorer for Windows 10 and 11, with the look of Plume and instant search of the whole PC.
Part of Plume Suite: install it from the Plume Suite app.

- Hand-built interface in Rust: Win32, Direct2D and DirectWrite. No web view. One program of about 4 MB.
- Folders open in a few milliseconds; the list stays current while files change.
- Instant search as you type, in the open folder or everywhere, with Everything's search syntax: words,
  phrases, wildcards, regular expressions, types of files, sizes, dates, duplicates, empty folders.
- Search inside files too (`content:` or *Search inside files* in the filters): text, code, and the words of Word, Excel,
  PowerPoint, OpenDocument (LibreOffice) and PDF files. Everything is read on this PC.
- No administrator rights: the index follows the NTFS change journal. USB sticks, memory cards and network
  drives are indexed when they appear and read again from time to time.
- A preview pane (Alt+P) for pictures, videos, PDF files, text and folders (a file that is only online is not downloaded), and Explorer's icon sizes with real thumbnails: extra
  large, large, medium and small icons (the View button, Ctrl+Shift+1 to 4, or Ctrl + mouse wheel).
- Undo (Ctrl+Z) for a rename, a new folder, a move or paste, and a delete to the Recycle Bin.
- Windows does the file work: the real Explorer context menu, Recycle Bin, copy and move dialogs, drag and drop.
- Archives: extract ZIP, 7z, RAR and tar; create ZIP or 7z, with a password (AES-256) if you want one (a 7z hides the file names too).
  Progress and Cancel for each; names already taken are asked about; nothing half made ever stays.
- *Previous versions* of a file or folder that Plume Backup covers.
- Folder sizes, straight from the index.
- Servers over SFTP (beta), through the OpenSSH client that ships with Windows, with the progress of each
  transfer.
- Installed from Plume Suite, it opens folders and Win+E (Windows' own Explorer comes back when you turn it off
  in the `…` menu, or remove Plume FEx). "Open in Plume FEx" is in the right-click menu of folders.
- Eleven languages (English, French, Spanish, German, Italian, Portuguese, Dutch, Polish, Turkish, Japanese and Chinese); dark and light.

## Build

Rust (stable, `x86_64-pc-windows-gnu`) with `windres` and `dlltool` on the `PATH`, as for Plume Web.

```bash
cargo build --release -p plume-fex
```

The program is `target/release/plume-fex.exe`. `cargo build --profile fast -p plume-fex` compiles faster
while developing.

## Use

```bash
plume-fex.exe "C:\Some\Folder"
```

Starting it again while it runs opens the folder in a new tab of the same window.

| Keys | Action |
|---|---|
| Alt+Left, Alt+Right, Alt+Up, Backspace | back, forward, parent folder, back |
| Ctrl+L, Alt+D, F4 | edit the address (a folder, or `sftp://user@host`) |
| Ctrl+F, Ctrl+E, F3 | search |
| Ctrl+T, Ctrl+W, Ctrl+Tab, Ctrl+1..9 | new tab, close tab, switch tab |
| Ctrl+Shift+Page Up, Ctrl+Shift+Page Down | move the tab left, right (or drag it) |
| F2, Delete, Shift+Delete | rename, recycle, delete for good |
| Ctrl+C, Ctrl+X, Ctrl+V, Ctrl+Shift+C | copy, cut, paste, copy as path |
| Ctrl+Shift+N | new folder |
| Ctrl+Z | undo the last change |
| Alt+P | preview pane |
| Ctrl+Shift+1, 2, 3, 4 | extra large, large, medium, small icons |
| Ctrl+Shift+6 | details |
| Ctrl + mouse wheel | bigger or smaller icons |
| Alt+Enter | Properties |
| Ctrl+H | show or hide hidden items |
| F5, Ctrl+R | refresh |
| Menu key, Shift+F10 | context menu |

The `…` menu holds the settings: hidden items, extensions, folder sizes, theme, language, the connection to a
server, and the Windows integration. In a search, the button on the right of the "Search in" bar chooses a
type of items and how the text is matched, and exports the results.

The search syntax, the measurements and the design notes are in [docs/suite/PLAN.md](../../docs/suite/PLAN.md).

### Servers (SFTP, beta)

`…` > *Connect to a server*, or type `sftp://user@host` in the address bar. Plume FEx drives the `sftp.exe` of
Windows (Settings > System > Optional features > OpenSSH Client, installed by default), so your SSH keys, your
`~/.ssh/config` and your known hosts work as usual. Passwords are asked in a Plume dialog and are not saved.
A server never seen before shows its key (type and fingerprint) first, and is trusted only if you accept it; a
server whose key has changed is refused, with a warning. On a server, Delete asks first: there is no recycle bin
there. Items of a server dragged onto a folder of this PC inside the window (another tab, the side bar, a mini
panel) are downloaded there; they cannot be dragged out of the window.

## Tests

```bash
cargo test -p fex-core -p plume-fex
```

The UI scenarios drive the real window without touching the mouse or the keyboard:
see [tests/ui/README.md](tests/ui/README.md).

## Layout

```
src/app/     the explorer: state, events, painting, loading, search, actions, servers, settings, strings
src/shell/   Windows: icons, places, menus, file operations, drag and drop, archives, SFTP, integration
tests/ui/    UI scenarios
```

The interface kit is [`crates/plume-ui`](../../crates/plume-ui), shared with Plume Mail. The parts without an
interface (folder listing, sorting, index, query language, change journal) are in
[`crates/fex-core`](../../crates/fex-core).
