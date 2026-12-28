# apps/drop: the phone page
Read this when you change the web page phones open (HTML, CSS, JS): its states, storage, requests, languages.

Files: `src/web/index.html`, `src/web/app.css`, `src/web/app.js`, built into the exe with `include_str!` (`hub.rs` `PAGE`, `SCRIPT`, `STYLE`) and served by the PC. No framework, no inline script or style (the CSP forbids them), no request to any other site. Never read `TEXTS` whole: it holds the eleven languages.

## Structure (`index.html`)

Header (logo, "Plume Drop", PC name `#pc`, state `#dot` with its words `#dotText`); `#gate` card (spinner, title, text, `#retry` button); `#app` section: a card with the `#pick` label holding the hidden multi-file `<input type=file id=files>` (the big "Send" button) and `#queue` (what is being sent; past a few lines it scrolls inside), "From the PC" `#offers` list with `#none` when empty, compose card (`#text` textarea, `#sendText`); `#foot`; `#drop` overlay for files dragged on a computer's browser; `#toast`. `app.css`: the greys, the green and the radius of the app; dark by default, light when the phone is in light mode; what one touches is at least 44 px high; places that fill later are kept (`.pc`, `.bar.idle`), so nothing jumps.

## Storage (`localStorage`, `store`, `forget`)

| Key | Value |
|---|---|
| `pd.token` | the code, taken from `location.hash` then removed from the address bar (`history.replaceState`: screenshots, shared tabs) |
| `pd.dev2` | this device's id (`randomId`, 16 random bytes hex) |
| `pd.key` | the key the PC gave once (`keep`) |
| `pd.device` | old id from before keys: deleted at start |

Private mode (no storage): values live for the visit only.

## Flow

1. `start()`: fills texts, reads `#code` (or the stored one). No code → gate `none` ("Scan the QR code"). Else gate `pending` and `hello(false)`.
2. `hello(retry)`: `POST /api/hello` with `{name: deviceName(), retry}`. 401 → `badcode`; 403 `rekey` → `startOver`; 429/503 → gate `busy`, retry in 5 s; else keep the key, show the PC name, `setStatus(status)`, then `loop()`.
3. `loop()`: `GET /api/poll?since=<rev>` forever (one loop at a time). `unknown` → `hello` again (the PC restarted); `allowed` → `offers(list)`; `refused`/`revoked` → stop (the gate shows "Ask again", which calls `hello(true)`). On `revoked`, `setStatus` forgets `pd.key` (the PC cancelled it; it gives a new one once the device is let in again). Network errors: dot off, toast after 2 failures, wait min(2 s × failures, 10 s).
4. `startOver()` (key refused): forget `pd.key`, new id, hello again; after 3 restarts → gate `none`.
5. `hashchange`: a new code scanned while open → store it, hello again.

Gate kinds (`gate`): `none`, `pending` (spinner), `refused`, `revoked` (retry button), `badcode`, `busy` (spinner); an unknown word from a newer PC is treated as `pending`.

## Sending

- Files: picked or dropped (drop only when `allowed` and a computer's browser) → `addFiles` → a queue sent **one at a time** (`pump`) by `XMLHttpRequest` `POST /api/upload?name=…&up=…&at=…&size=…` with the file, or `file.slice(at)`, as body (streamed by the browser), progress bar from `upload.onprogress`. A connection that breaks: the line says `lost`, `whereItStopped` asks `GET /api/upload?up=` every 2 s (at most 300 times), then the rest goes by itself; 20 tries without a byte more and it gives up, and the round button goes on from there too. The round button of a line cancels it (`cancel`: taken off the queue, or its request aborted, and the PC told with `/api/upload/cancel`); after a cancel or a failure (`ended`) it sends it again (`retry`). Each attempt has a mark (`it.run`): one that is no longer the line's stops after its next wait and leaves the line alone, so a file cancelled and tried again goes once. `space` and `folder` answers → their text and a toast; `rekey` → `startOver`. Success → "Sent · <size>", title "Saved as <name>".
- Text: `POST /api/text` `{text}`; Ctrl/Cmd+Enter sends; toast `textSent`.

## Receiving (`offers`)

`shown` keeps one line per offer (`offerLine`), told apart by its id, which the PC never gives twice, even after a restart: only new offers are added and gone ones removed, the others stay as they are; the Save links get their new tickets each time. Files: name, size, **Save** = `<a href="/api/dl/<ticket>" download="<name>">` (a link cannot send headers, hence the one-use ticket). Pictures get a preview fetched with headers from `/api/file/<id>?inline=1` and shown as a `blob:` URL (revoked when its line goes). Links: **Open** (`target=_blank`, `rel=noopener noreferrer`) and **Copy**; texts: **Copy**. Copy uses `navigator.clipboard` in a secure context, else a hidden textarea and `execCommand('copy')` (a page on the LAN over HTTP is not a secure context).

All text from the PC is set with `textContent`; `innerHTML` is used only for fixed SVG icons.

## Device name (`deviceName`)

iPhone, iPad (also a Mac with touch), the Android model from the user agent (`Android …; <model> Build/` unless `K`, `wv`, `Linux`, `U`), else `L.androidPhone`, Windows PC, Mac, Chromebook, Linux PC, else `L.browser`. Sent in `hello`; the PC keeps 40 chars.

## Languages

`TEXTS` has `en fr es de it pt nl pl tr ja zh`. `pickLang(navigator.languages)`: the first language Plume speaks; Chinese only when simplified (`-hans`, or not `-hant/-tw/-hk/-mo`); else English. `<html lang>` set accordingly. `fill` replaces `{name}` holes.

## Tests

`node --test apps/drop/tests/phone_page.test.js`: loads `app.js` in a `vm` with stand-ins for the DOM, `localStorage`, `fetch`. Checks every language has every English key with the same holes and is translated; regional tags (`pt-BR`, `zh-CN`…) pick the right language; the waiting gate in each language with the phone's name; a busy PC (429) shows the busy text and keeps waiting; with a small stand-in for the document: files sent one at a time, cancelled and tried again; a file cut on its way goes on from the PC's byte, is not sent twice when only the answer was lost, starts again after a cancel, goes once when it is cancelled and tried again during a slow answer; what a restarted PC offers takes the place of the old lines; a new offer leaves the lines on the page where they are.
