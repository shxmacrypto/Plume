<p align="center"><img src="../../assets/brand/plume-drop-256.png" width="96" alt="Plume Drop logo"></p>

<h1 align="center">Plume Drop</h1>

<p align="center"><b>Send files between this PC and your phone.</b> Scan a QR code, and you're connected.</p>

Plume Drop shows a **QR code**. Scan it with a phone's camera: the phone opens a page served by this PC, and the two can
exchange **files, photos, text and links**. The phone needs no app and no account. It only needs to be on the same Wi-Fi.

- **From the phone**: *Send photos and files* (several at once, with progress; each can be cancelled or sent
  again). They land in `Downloads\Plume Drop`
  (you can change it in Settings). Text goes to the PC's clipboard. A link can open in the browser if you turn that on.
- **From the PC**: drop files on the window, or use *Send files…*, *Send text…*, Ctrl+V on files copied in Explorer,
  or `plume-drop.exe file…`. Connected phones see them under *From the PC* and can save them. Pictures show a preview.
  A **folder** reaches the phone as one ZIP file (`Holiday.zip`) with its folders inside, made while it is sent and
  read again at each save. Links inside it are left out, and so are files that cannot be read (the window says so);
  a folder with more than 10,000 files and folders, or more than 64 levels deep, is refused with a word.
  Phones see the 60 newest offers (an older one is then no longer marked *Offered*); a drop of more than 60 files
  offers the first 60 and says how many were left out: send their folder instead.
- **The phone page** speaks the phone's language when it is one of Plume's eleven, English otherwise.
- **Devices**: the window lists connected phones. A new device needs **your OK the first time**; after that it is
  remembered. *Disconnect* ends its access at once (its key is cancelled, transfers in progress stop); the phone
  can ask again, and once you allow it, it gets a new key.
- **What arrives** is shown on top: from which phone, its picture, *Open* and *Show in folder*. The taskbar button flashes
  if you are in another window.
- **History**: what came in and what went out. A click opens a file or a link, or copies a text; the menu of a line also
  shows it in its folder, sends it (again) to the phones, or removes it from the list.
- **Another computer** works too: open the link (*Copy link*) in any browser on the same network and drop files on
  the page.

The first time, Windows Firewall may ask whether Plume Drop can use the network. Allow it on **private** networks.

## What goes online

Nothing. Plume Drop runs a small web server on this PC (port 53917, or one of the next ten if that one is taken).
The phone talks to it directly over your Wi-Fi. There is no relay, no account and no cloud. Plume Drop makes no
internet request of its own.

## Security

- The QR code holds a **random code** (22 characters, about 131 bits) after `#` in the address. Browsers never send
  that part to a server. The page keeps the code on the phone and sends it with **every request**. The PC compares it
  in constant time. The page itself (HTML, script, style, icon) holds nothing secret and is served without it.
- A device seen for the first time **waits for your OK**. Once you allow it, the PC gives it a long random key
  (43 characters, about 256 bits), once; every later request of that device must carry it, so its ID alone is not
  enough. Devices you allow are remembered in `devices.json`: the random ID the page made, its name and its key.
- *New code* changes the code: every phone has to scan again.
- After 30 wrong codes in 10 minutes, an address is refused for a while. Each wrong code also waits 300 ms.
- Names sent by a phone are cleaned before saving: no folders (`..\`), no characters Windows refuses, no reserved
  names (`CON`, `COM1`…). A name already taken becomes `name (2).ext`.
- Files are streamed to and from the disk in 64 KB pieces, never held whole in memory. A file whose phone
  leaves halfway is kept for 15 minutes, so the rest can follow; cancelled, or if the phone does not come back, it leaves
  nothing behind. One cut by a crash leaves a `.plumedrop-<number>-<8 letters or digits>.part` file in the folder
  of received files; Plume Drop removes such files at start once they are a day old (only that exact name, never a
  file a transfer still has open).
- The page has a strict Content-Security-Policy (no inline script, nothing from other sites). Answers are never cached.

The link is plain HTTP: on your own Wi-Fi this is fine, but on a shared network (a café, a hotel), someone else on it
could see what you send. Use it on networks you trust.

## Files

`%LOCALAPPDATA%\Plume\Drop\`: `settings.json` (folder, options, the code, the port), `devices.json` (allowed
devices), `history.json` (the last 300 transfers).

## Code

| File | What it does |
| --- | --- |
| `main.rs` | window, single instance (a second launch hands over its files), files dropped on the window |
| `hub.rs` | the server: the code, devices and their OK, long polling, uploads, downloads |
| `http.rs` | a small HTTP/1.1 reader and writer (one request per connection, limited headers) |
| `net.rs` | this PC's address on the local network (from the network adapters, no packet sent) |
| `zip.rs` | a folder sent as one ZIP, made while it is sent (stored, ZIP64 past 4 GB, links never followed) |
| `web/` | the phone page (HTML, CSS, JS; its eleven languages are in `app.js`), built into the exe |
| `ui/` | the window: QR code, sending, devices, history, settings, the "wants to connect" question |
| `settings.rs`, `util.rs` | settings and history, names, sizes, the code |
| `i18n.rs`, `i18n_more.rs` | the window's texts: English and French in `i18n.rs`; the nine other languages in `i18n_more.rs`, made from `tools/i18n` (never edited by hand) |
| `test_hook.rs` | the test socket (feature `test-hook` only) |

## Tests

```bash
cargo test -p plume-drop
node --test apps/drop/tests/phone_page.test.js
```

Unit tests: safe names, unique names, the code and its comparison, HTTP parsing (and refusing what is not HTTP),
devices (first OK, remembered, refused, disconnected, only the page's hello asks), the lock after wrong codes, the
network address choice, folders as ZIP files (paths kept, names that clash, links and junctions left out, locked
files, limits, a file changed on the way, ZIP64). The phone page is checked in its eleven languages (the phone's
language chosen, every text translated, the device's name, a busy PC).

End to end, a test build can be driven through its test socket while a script plays the phone over HTTP (no such
script is kept in this repository):

| Variable | Use |
| --- | --- |
| `PLUME_DROP_DIR` | data folder (settings, devices, history) instead of `%LOCALAPPDATA%\Plume\Drop` |
| `PLUME_DROP_TEST_PORT` | test socket on 127.0.0.1 (feature `test-hook`) |
| `PLUME_DROP_BIND` | address the server listens on, e.g. `127.0.0.1`: no firewall question in tests (`test-hook`) |
| `PLUME_DROP_PORT` | server port (`test-hook`) |
| `PLUME_DROP_TOKEN` | a fixed code (`test-hook`) |
| `PLUME_DROP_NOACTIVATE` | the window opens without taking the focus |
| `PLUME_TEST_FILES` | what *Send files…* "picks" in a test build (plume-ui) |
| `PLUME_SUITE_LANG`, `PLUME_SUITE_THEME` | language and theme |

Such a run checks: page and CSP, wrong or missing code, unknown device, the OK, a new device waiting, long polling,
offers, downloads (exact bytes, accented name, picture preview), uploads (same name twice, `..\` in a name, `CON`,
no length, a 300 MB upload with steady memory, a cut upload cleaned up), text and links, text sent from the PC,
refusing a device, saves counted in the history, stopping an offer, settings and French, disconnecting and asking
again, a new code, the lock after wrong codes, the history on disk; folders (one ZIP checked by Python's zipfile and
.NET, a file added since, empty, too deep, 10,001 files, links, a path that is not there, a file and a folder at once).
