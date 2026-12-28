# apps/drop: Plume Drop (card)
Read this when you touch Plume Drop: the PC ↔ phone transfer app over the local network (QR code, phone page, devices, transfers).

Program `plume-drop.exe`, crate `plume-drop` in `apps/drop`, window mark `PlumeDropWindow`. The window shows a QR code `http://<LAN IPv4>:<port>/#<code>`; a phone scans it and gets a page served by this PC (`src/web/`), with no app and no account. A new device needs the person's OK once, then gets a 43-char key. Files, text and links go both ways; folders go to phones as one ZIP built while sent. Own tiny HTTP/1.1 server on port 53917 (or the next nine, else any), one thread per connection, long polling. No internet request. Threads: UI; listener; one per connection; folder walker; test socket (test-hook). Data in `%LOCALAPPDATA%\Plume\Drop`.

## To change X, open Y

| To change | Open (item) | Read |
|---|---|---|
| an endpoint, status codes | `hub.rs` `route`, `http.rs` | [interfaces.md](interfaces.md) |
| who may connect, keys, limits | `hub.rs` `Inner` (`touch`, `proof`, `answer`), `Doors`, `util.rs` `same_secret` | [internals-security.md](internals-security.md) |
| receiving files, names, free space | `hub.rs` `upload`, `receive`, `util.rs` `safe_name`, `claim_name` | [internals-transfers.md](internals-transfers.md) |
| offering files, folders, text | `ui/mod.rs` `share`, `hub.rs` `offer_*` | [internals-transfers.md](internals-transfers.md) |
| the ZIP of a folder | `zip.rs` (`walk`, `Tree::write`) | [internals-zip.md](internals-zip.md) |
| the phone page | `src/web/app.js`, `index.html`, `app.css` | [internals-phone-page.md](internals-phone-page.md) |
| the window, cards, buttons | `ui/mod.rs` `act`, `ui/paint.rs` | [ui.md](ui.md) |
| settings, history file | `settings.rs` | [data.md](data.md) |
| which IP is shown | `net.rs` `lan_ip`, `choose` | [traps.md](traps.md) |
| start-up, events, threads | `main.rs`, `ui/mod.rs` `App::new`, `on_hub` | [architecture.md](architecture.md) |

## Other files

- [features.md](features.md): every behaviour, limit and default.
- [architecture.md](architecture.md): start, threads, `HubEvent` flow, tick, shutdown.
- [ui.md](ui.md): views, cards, overlays, keys.
- [data.md](data.md): settings, devices, history, received files.
- [interfaces.md](interfaces.md): HTTP API, command line, environment, test socket.
- [internals-security.md](internals-security.md), [internals-transfers.md](internals-transfers.md), [internals-zip.md](internals-zip.md), [internals-phone-page.md](internals-phone-page.md).
- [recipes.md](recipes.md), [tests.md](tests.md), [traps.md](traps.md).

## Worst traps

1. Code, device id and key travel in headers only; never in a URL (except the one-use Save ticket).
2. Every `/api/` route acts only after the code, device and key checks; upload/text/file need `Allowed` + key.
3. Received files: `.part` with `create_new`, final name claimed with `create_new`; never write under the final name directly.
4. Never hold the server's lock during a disk call; ids never come twice across launches ([traps.md](traps.md)).
5. Page texts from the PC or a phone go in with `textContent`; the CSP forbids inline script.
6. Changing `KEY_LEN` or the device id format forgets every allowed phone.
