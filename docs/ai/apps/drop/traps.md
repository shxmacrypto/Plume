# apps/drop: traps and invariants
Read this before changing Plume Drop's server, page or window: what must hold, why, and what looks wrong but is right.

## Invariants

- **Secrets never ride in an address.** Code, device id and key go in headers (`X-Drop-Token`, `X-Drop-Device`, `X-Drop-Key`); the code reaches the page after `#`, which browsers never send, and the page removes it from the address bar. Only the one-use Save ticket is in a path, because a download link cannot carry headers (module comment of `hub.rs`; test `the_code_and_the_key_never_ride_in_an_address`).
- **Only `hello` asks the person at the PC** (`Inner::seen` never asks; test `only_hello_asks`).
- **Disconnect closes the connections that bring a file** (`Inner::revoke`): the loop that writes it looks at the key only when bytes arrive, and a phone that has stalled would hold its piece for the 60 s of the read limit (test `disconnect_stops_a_file_that_has_stalled`).
- **Explorer is never asked to select a file that is gone** (`in_folder`): it would open the Documents folder. Its folder is shown if still there, and "Can't read" is said.
- **Upload, text and file need `Allowed` and the key** (`Proof::Key`), not the id alone (test `a_replayed_device_id_is_not_enough`).
- **The page holds nothing secret** and is served without the code.
- **Received files never overwrite anything**: temporary file created `create_new`, final name claimed `create_new`.
- **Nothing held whole in memory**: 64 KiB pieces both ways; folders zipped while sent.
- **Every text from the PC is put in the page with `textContent`** (no HTML injection); the CSP allows no inline script.
- **Proven connections are never closed to make room** for strangers.
- **The server's lock is never held during a disk call**: the window takes it every second, and a folder on a network that is gone makes Windows wait for many seconds. `begin` looks at the lists, asks the disk without the lock, then looks again (test `a_disk_that_does_not_answer_holds_neither_the_window_nor_the_other_phones`).
- **Ids of offers and received files never come twice**, across launches too: they start at the clock in ms (test `two_launches_never_give_the_same_number`). They stay under 2^48 (the key of a picture on the graphics card) and 2^53 (JavaScript).
- **`rev` grows across launches** (starts at the clock in ms) so a page's old `since` never looks newer.

## Decisions and reasons

| Decision | Reason (source) |
|---|---|
| Plain HTTP on the LAN | the phone needs no app; the risk on shared Wi-Fi is told to users (README "Security"; module comment) |
| Key handed out once after the OK | knowing a phone's id must not be enough (module comment) |
| Disconnect cancels the key at once, transfers in progress included; let in again, a new key | comments in `Inner::revoke`, `proof`; tests |
| 300 ms sleep per wrong code + 30 per 10 min lock | slows guessing (comment); the code has 131 bits anyway |
| Ask limits 16 / 4 per address | anyone with the code could ask with new ids again and again, each ask bringing the window forward (comment on `ASKS_MAX`) |
| `.part` file opened without delete sharing | another Drop's start-up clean-up can never take a transfer in progress (comment in `begin`) |
| `Zone.Identifier` ZoneId=3 on received files | SmartScreen warning for programs, Protected View in Office (comment) |
| 2 GiB kept free | `FREE_RESERVE`; what the uploads in progress still have to bring is counted (`Inner::incoming`), not what is written already |
| Folder read twice (CRC then send) | the CRC must be in the local header, where every unzipper looks; a changed file fails the download rather than damaging the ZIP (zip module comment) |
| Stored ZIP, no compression | photos and videos are compressed already (comment) |
| Phones see the newest 60 offers; 60 files per drop | `OFFERS_MAX`; the window tells what was left out |
| Answer sent before the body was read: shutdown write, then drain up to 4 MiB for 2 s | closing with unread data resets the connection and the phone could lose the answer (comment in `serve`) |
| LAN IP from the adapters, no packet sent | `net.rs` comment; the way-out interface found with `GetBestInterface(8.8.8.8)` without contacting it. A VPN is often the way out, but the phones are not on it: an adapter of type 23 or 53, or a way out without a gateway next to a network that has one, serves only when there is no other (`choose`) |

## Things that look wrong but are right

- `/api/dl/<ticket>` needs no code header: the ticket is the proof.
- `poll` answers `{"status":"unknown"}` with 200 (not an error) so the page says hello again after the PC restarted.
- `Forget` and `Disconnect` are the same action (`Hub::revoke`); only the label differs.
- `PLUME_DROP_BIND`, `PLUME_DROP_PORT`, `PLUME_DROP_TOKEN` do nothing in a release build.
- `settings.json` keeps the code in clear: it is shown in the QR code anyway.

## Traps

- Changing `KEY_LEN` makes every saved device invalid (entries with another key length are dropped at start).
- The device id must stay 16–64 ASCII alphanumerics; the page makes 32 hex chars.
- Each copy of a socket (`try_clone`) keeps its own time limits on Windows: set them on the one that is read (`serve`).
- A running transfer is a sign of life: `goes_on` refreshes the device (and `Guarded` the ticket) every 200 ms. The phone's page sleeps when its screen is dark, and says nothing then.
- The compose field is a window of its own, above all that is drawn: whatever is painted over the page must hide it (`paint_send` does while a device asks, and puts the text back).
- `Settings::port` is only the first port tried; the real one is `App::port` (the QR code follows it).
- The LAN address is re-read every 10 s; a link copied before a Wi-Fi change may stop working.
- The phone page is cached by nobody (`no-store`), but `localStorage` keeps the code and key per origin `http://<ip>:<port>`: a new IP or port means a new scan.
- Every new `/api/` route must go through the code, device and key checks in `route` before acting.
