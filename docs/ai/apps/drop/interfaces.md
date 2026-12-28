# apps/drop: HTTP API, command line, environment
Read this when you change what the phone page and the PC say to each other, add an endpoint, or start plume-drop.exe from elsewhere.

Paths start at `apps/drop/src/`. Server: `hub.rs` (`Hub::start`, `serve`, `route`), HTTP: `http.rs`. Security rules behind each check: [internals-security.md](internals-security.md).

## Listening

`Hub::start(ip, port)`: binds `port`, else the next nine (`port`..`port+9`), else any free port (`0`). `ip` = `0.0.0.0` (`bind_ip`; test-hook builds: `PLUME_DROP_BIND`). Default port `settings::PORT` = 53917. The window shows and puts in the QR code `http://<LAN IPv4>:<port>/#<code>` (`App::link`). IPv4 only.

## HTTP rules (`http.rs`)

One request per connection, `Connection: close`. Request line + headers ≤ `HEAD_MAX` 16 KiB, ≤ 100 headers, must arrive within `HEAD_TIME` 10 s; then 60 s per read and per write (a body may stall that long). Path and query are percent-decoded (`+` = space). Every answer has `Content-Length`, `Cache-Control: no-store`, `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`, `X-Frame-Options: DENY`; extra header values lose CR/LF. JSON answers: `application/json; charset=utf-8`.

## Endpoints (`route`)

Static (no code needed): `GET /` and `/index.html` (with the CSP below), `/app.js`, `/app.css`, `/icon.svg` (`assets/brand/plume-drop.svg`). Any other path not under `/api/` → 404 `Not found`.

CSP of the page: `default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob:; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`.

`GET /api/dl/<ticket>`: no headers needed; the ticket (32 letters/digits) is good once, for one offer and the device it was given to, at most `TICKET_FOR` 1 h (counted from the last bytes it brought). Once used, it opens only the rest of the same file (`Range: bytes=N-`, N > 0) from the same address: that is how a browser goes on with a cut download. Unknown/used/expired → 404 `{"status":"gone"}` and counts as a failure for the address.

Every other `/api/` request needs headers:

| Header | Value |
|---|---|
| `X-Drop-Token` | the code from the QR code (22 chars) |
| `X-Drop-Device` | the device id the page made: 16–64 ASCII letters/digits (the page uses 32 hex chars) |
| `X-Drop-Key` | the key the PC gave this device once (43 chars), when it has one |

Checks in order: address locked → 429 `busy`; wrong code → wait 300 ms, 401 `badcode`; bad device id → 400 `nodevice`; key does not fit (`Proof::Wrong`) → 403 `rekey`; too many proven connections → 503 `busy`.

| Method, path | Body / query | Answer |
|---|---|---|
| `POST /api/hello` | JSON ≤ 4096 bytes `{"name":"Pixel 8","retry":false}` | 200 `{"status":"pending\|allowed\|refused\|revoked","pc":"<COMPUTERNAME>","key":"…"?}`; 429 `busy` when too many devices wait. Only this asks the person at the PC. |
| `GET /api/poll?since=<rev>` | | long poll up to 20 s (`POLL_WAIT`) for `rev` > since; 200 `{"status":…,"rev":n,"pc":…,"offers":[…],"key":"…"?}`; `{"status":"unknown","rev":0}` if the device never said hello (page says hello again) |
| `POST /api/upload?name=<file name>[&up=<id>&at=<byte>&size=<bytes>]` | the file from byte `at` on (all of it without `up`), `Content-Length` required; `up`: 16–64 letters/digits, this sending's name | 200 `{"status":"ok","name":"<saved name>"}`; 409 `{"status":"from","at":n}` (go on from there); 411 / 400 `length`; 413 `space`; 500 `folder` / `save`; 400 `cut` (also when this sending was cancelled, or the window closes) |
| `GET /api/upload?up=<id>` | | 200 `{"status":"from","at":n}` (0: nothing here) or `{"status":"ok","name":"…"}` (it is whole) |
| `POST /api/upload/cancel?up=<id>` | | 200 `ok`; what came is deleted |
| `POST /api/text` | JSON ≤ 1 MiB `{"text":"…"}` | 200 `ok`; 413 `toolong`; 400 `empty` |
| `GET /api/file/<offer id>[?inline=1]` | | the file, or the piece a `Range` header asks for (206, `Accept-Ranges`, `ETag`, `If-Range`; 416) (`Content-Disposition` attachment; `inline=1` on a picture: inline, not counted as a save) or a folder as ZIP; 404 `gone` |
| other | | 404 `notfound` |

Upload, text and file need state `allowed` **and** a matching key; otherwise 403 with `{"status":"<state>"}` or `"unknown"`.

Offer object in `poll`: `{"id":n,"kind":"file|text|link","name":"…","size":n,"sizeText":"1.5 MB","image":bool,"at":unix,"ticket":"…"}` (ticket only for files), newest first. Offers are sent only to an allowed device that already holds its key.

`rev` starts at the clock in milliseconds and grows at every change phones must see; `poll` waits while `since` is not 0 and `rev ≤ since ≤ rev + 1,000,000`; it returns at once when `since` is 0, older than `rev`, or far above it (a `rev` from an earlier launch of the PC app).

`Content-Disposition`: `attachment` or `inline`; `filename="<ASCII, others as _>"; filename*=UTF-8''<percent-encoded>` (`disposition`). Content types by extension (`util::mime`): jpg/jpeg, png, gif, webp, heic, bmp, mp4/m4v, mov, mp3, m4a, pdf, txt; else `application/octet-stream`; folders `application/zip`.

## Command line (`main.rs`)

`plume-drop.exe [file or folder…]`: opens the window and offers the paths. If Drop already runs (and no `PLUME_DROP_TEST_PORT`), the paths are sent quoted (`"a" "b"`) to the window marked `PlumeDropWindow` with `launch::start`; it parses them (`ui::parse_args`), offers them and comes to the front. No switch; the installer runs no undo switch for Drop.

## Environment variables

| Variable | Build | Effect |
|---|---|---|
| `PLUME_DROP_DIR` | all | data folder |
| `PLUME_DROP_NOACTIVATE` | all | window opens without focus; asks do not bring it to the front |
| `PLUME_DROP_TEST_PORT` | all: skips single-instance; test-hook: socket port | |
| `PLUME_DROP_BIND`, `PLUME_DROP_PORT`, `PLUME_DROP_TOKEN` | test-hook only | listen address, port, fixed code (not saved) |
| `PLUME_TEST_FILES` | plume-ui | what "Send files…" picks in a test build |
| `PLUME_SUITE_LANG`, `PLUME_SUITE_THEME` | plume-ui | language, theme |
| `COMPUTERNAME` | all | the PC name the page shows (default `PC`) |

## Test socket (`test_hook.rs`, feature `test-hook`)

`127.0.0.1:<PLUME_DROP_TEST_PORT>`, one JSON per line, 15 s timeout. `state` (link, port, ip, view, folder, lang, copy_text, open_links, composing, asks, devices, history ≤ 50, arrival, waiting (files cut on their way), awake (power requests held), pictures (in memory), field (the text being written as its field shows it, null when there is none), toast, scroll, log, hwnd, dark), `ui_lang`, `keydown` (`vk`), `hits`, `click` and `rclick` (`id` like `Allow`, `Open(5)`), `type` (`text`; answers whether the field is visible), `share` (`paths`), `scroll` (`y`), `set` (`lang`, `copy_text`, `open_links`, `folder`, `ip` for pictures; not saved except lang), `quit`.

## Cargo

Package `plume-drop`, feature `test-hook` (never in a release). Dependencies: plume-ui, plume-update (`VERSION` in settings), serde, serde_json, `qrcode` 0.14 (no default features), `getrandom` 0.3, windows 0.61.
