# viewer: traps and invariants

Read this when a change touches pairing, the relay, sessions or the window's visibility.

## Invariants

- **Neither the code nor the password crosses the relay**: only HMAC signatures over the offer and answer (module comments of `src/crypto.rs`, `src/gate.rs`, `relay/src/worker.js`). The SDPs carry the DTLS fingerprints, so the signature is what binds the encrypted link to the secret: never sign less than the whole SDP.
- **The PC and the page derive keys identically** (`code_key`/`password_key` and `keyFor`; PBKDF2 rounds 100,000 on both sides). Test `same_as_webcrypto`.
- **A code session always needs the person at the PC** to accept; only the permanent password skips it.
- **Lockout is per address, never for the whole PC** (module comment of `src/gate.rs`, changelog), so a stranger who knows the ID cannot keep its owner out. A viewer being asked about is never dropped to make room (tests).
- **Someone in control is always visible**: window forward, red banner, title and tray tip, balloon with the password; the window cannot stay hidden while linked (`App::signal`, the `TICK` handler).
- **TURN credentials only after a proof**: the relay makes them only when the PC asks with `ice: true`, which it does only for a viewer whose proof verified.
- **The password guard leaves the Accept path open**: many wrong tries never lock the owner out, they only make the password wait for a yes. It is saved whenever it changes (`App::apply`).
- **One session at a time** (`Gate.busy`); the code changes after every code session.
- **The QR's code is after `#`**: the browser never sends it to the server; the page clears it from the address bar.
- **The relay keeps the first token of an ID** (stored hash): an ID cannot be taken over; a PC that lost its token gets a new ID.
- **Only the relay's own 403 changes the ID** (`relay::TAKEN` equals the text in `worker.js`): a filter's 403 must never make a PC unreachable by its ID.
- **An ID is never replaced because its file could not be read** (`Store::held`).
- **The clipboard needs a yes**, and a text marked private never leaves, whatever was allowed.
- **A file needs a yes at the PC, is never opened and never replaces another**; its name is cleaned (`files::clean`), what comes beyond the announced size stops the transfer. Files leave the PC only from its own window.
- **The files channel is opened by the page, only after `can.files`**: the PC shows nothing of files before it, so an older page and an older app each keep working.
- **A ticket is worth its session**: random, in memory, given over the encrypted link, dead when someone ends the session or after 3 minutes, counted from the cut or from the first return, never again from a return that did not link. A changed password ends the ticket of a device that came in with the old one.
- **Keys and buttons held by the viewer are released** when the session ends (`Injector::release_all`).

## Windows quirks handled

- On a network Windows calls Public, the firewall drops the phone's direct packets: the Allow card and the elevated `--firewall allow`. Existing rules for the exe are all removed first, because a Block rule left by a refused prompt wins over any Allow (`firewall::apply` comment).
- The lock screen and the UAC prompt are on another desktop: nothing can be captured nor pressed there (`capture::covered`, message 6). Never try to get around it.
- Desktop Duplication gives the image of a turned screen unturned (`capture::turned`); the pointer is already in turned coordinates.
- Desktop Duplication fails on secure desktops, mode changes and some sessions: GDI takes over and DXGI is retried every 3 s.
- A UDP socket reports an earlier unreachable port as `ConnectionReset` on the next read: treated as a timeout (`rtc::run`).
- `SendInput` into elevated windows is refused by UIPI.
- `SendInput` buttons are the ones of the mouse itself: Windows applies "primary button = Right" after it (`input::button`).
- Desktop Duplication reports a pointer-only change with `LastPresentTime == 0`: not a new image.

## Looks wrong but is right

- The relay is trusted on purpose and says so in three module comments and both READMEs; the code does not try to hide secrets from the relay operator.
- The PC uses only STUN from the relay's ICE list; TURN entries are for the viewer ("one side on TURN is enough", `ice.js` and `rtc::stun_of` comments).
- `net::way_out` "connects" a UDP socket to `1.1.1.1:53` only to read the route; nothing is sent.
- `viewer.json` `autostart` is not what the switch shows: the switch reads the Run value and Windows' own switch for it.
- An accepted session that has not linked gives its place to another viewer only once its own viewer left the relay (a phone that slept while the person accepted).
- A password tried on a PC that has none counts as a wrong try: otherwise the answers would tell whether a password exists.
