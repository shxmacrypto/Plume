# viewer: pairing, keys and who may connect

Read this when you change how a viewer proves it knows the one-time code or the permanent password (`src/gate.rs`, `src/crypto.rs`, the matching code in `relay/public/viewer.js` and `relay/public/choose.js`), the lockout, or the accept prompt.

## Identifiers and secrets (`src/crypto.rs`)

| Item | Format | Made by |
|---|---|---|
| PC ID | 9 digits, never starting with 0 (`new_id`: random u64 mod 900,000,000 + 100,000,000) | first start, or after `FromRelay::Taken` |
| host token | 48 hex chars (24 random bytes) | with the ID; proves to the relay that this PC owns the ID |
| one-time code | 8 chars from `abcdefghjkmnpqrstuvwxyz23456789` (31 symbols, no 0/o/1/l/i) via `new_code` | at start, "New code", and after every session opened with the code |
| permanent password | 8+ chars, trimmed; never stored | Settings card "Set a password" |

Randomness: `getrandom`.

## Keys

- Code key: `code_key(id, code)` = SHA-256 of `"plume-viewer code\n{id}\n{normalize_code(code)}"`; `normalize_code` drops whitespace and `-`, lowercases.
- Password key: `password_key(pw, salt)` = PBKDF2-HMAC-SHA256, `PBKDF2_ROUNDS` = 100,000, 32 bytes, salt 16 random bytes (hex in `viewer.json` `pw_salt`).
- The password key (not the password) is sealed with DPAPI (`crypto::protect`, description "Plume Viewer", no entropy) and stored hex in `pw_sealed`. `Store::password_key` unseals it at start.
- Signatures: `sign(key, text)` = HMAC-SHA256 hex; `verify` uses `Mac::verify_slice` (constant time).
- `viewer.js` computes the same keys with WebCrypto (`keyFor`); test `same_as_webcrypto` holds the shared format.

## Message exchange (through the relay, JSON)

1. Viewer → PC: `{t:"hello", name, nv}`; `nv` = 16 random bytes hex (32 chars; accepted 16..=64), `name` from the browser's user agent ("Android · Chrome").
2. PC → viewer: `{t:"challenge", nh, salt, modes, proof: true}`; `nh` 16 random bytes hex; `modes` is always `["code","password"]` and a salt is always sent, so the challenge is the same with or without a password; `salt` = the password salt, or when there is none a stand-in derived from the ID: the first 16 characters of the hex HMAC of `"salt"` keyed with the ID, hex-encoded again (32 hex chars, like a real salt).
3. Viewer → PC (when the challenge has `proof`): `{t:"proof", mode, mac, alt?}` with `mac = HMAC(key, "proof\n{nh}\n{nv}")`. The PC checks it like an offer (`Gate::verify`; a wrong one is a wrong try) and answers `Action::Go`: the UI sends `{t:"go"}` through `Relay::send_ice`, which asks the relay to give that viewer its TURN servers first ([relay](internals-relay.md)). A viewer page without this step (an older relay's page) goes straight to the offer; the PC accepts that too.
4. Viewer → PC: `{t:"offer", mode, sdp, mac, alt?: {mode, mac}}` with `mac = HMAC(key, "offer\n{nh}\n{nv}\n{sdp}")`. `choose.js` `secretPlan`: a secret shaped like a code (8 of `[a-z0-9]` after normalising) is signed both ways when the PC offers a password mode (password first if it contains a capital letter); otherwise only the fitting mode; no fitting mode → "noPassword" error on the page.
5. PC: verifies `mode` then `alt`; the first that verifies decides `Mode::Code` or `Mode::Password`. SDP must be non-empty and at most 20,000 bytes.
   - Password: session starts at once (`Action::Start`), unless the password guard is on (below): then as a code.
   - Code: `{t:"wait"}` to the viewer and `Action::Ask` (the window shows the prompt).
6. PC → viewer (session started): `{t:"answer", sdp, mac}` with `mac = HMAC(key, "answer\n{nv}\n{nh}\n{sdp}")` (`gate::answer`), key = the one that verified. The page checks it with either of its keys ("forged" otherwise). The SDPs carry the DTLS fingerprints, so the signed pair binds the encrypted link to the secret.
7. Refusals: `{t:"refused", why}` with the relay closing the viewer; `why` = `busy`, `locked`, `wrong`, `denied`, `ended` (nothing to come back to), `offer` (the PC's WebRTC stack rejected the offer).
8. Viewer `{t:"bye"}` drops its pending state.

## Coming back after a cut

- When a session links, the PC makes a ticket (`Gate::new_ticket`: 32 random bytes) and gives it to the device over the encrypted link itself (`{t:"can", clip, back, secs}` on the `input` channel). The relay never sees it; it is in memory only, on both sides.
- Link cut and nobody ended the session (`rtc::LOST`): `Gate::cut` starts `BACK_FOR` = 180 s. The page reconnects by itself (`WAITS`: 0.3 s, 2 s, 4 s, 7 s, then every 10 s; at once when the phone wakes) with `{t:"hello", back: true}`; proof and offer are signed with the ticket's key, `mode: "back"`.
- `Gate::verify` accepts only the ticket for such a viewer: never the code nor the password. Good: `Action::Start` with `Ready.back`, nobody is asked, the old session gives its place. `Gate::cut` is called there too: the 3 minutes run from the return, whether or not the PC had noticed the cut, until the new link is made (`new_ticket`). No ticket (ended, too late): `refused`, `why: "ended"`.
- A wrong ticket is a wrong try like any other (strike of its address).
- `Gate::forget_ticket`: Disconnect on either side, "End" in the window, another session. `Gate::password_changed`: the password was changed or removed, the ticket of a device that came in with it goes.

## The gate (`gate::Gate`)

State: `pending` (per relay tag: source, name, nv, nh, `asked: Option<Ready>`, since), `strikes` (per source address), `busy` (one session at a time).

| Rule | Value |
|---|---|
| pending entries forgotten | after 120 s |
| pending in all | `MAX_PENDING` = 8 (oldest unasked one dropped and told `busy`; if all are being asked about, the newcomer gets `busy`) |
| pending per source | `PER_SOURCE` = 2 (older unasked hellos of that source dropped) |
| wrong signatures before lockout | `MAX_FAILURES` = 5 in a row, per source |
| lockout | `LOCK` = 5 min for that source only; a success clears its count |
| strike table cap | over 10,000 entries, counts without an active lock are dropped |
| offer or proof asking "password" when none is set | a wrong try like any other (strike) |
| password guard | `PW_BUDGET` = 20 wrong tries within `GUARD_SECS` = 3600 s, all addresses together, while a password is set → `guard_until` = now + 1 h: password logins go through the Accept prompt; cleared when the person accepts a password login, or when the hour is over; kept in `viewer.json` (`guard_until`) across restarts, never longer than an hour whatever the clock says |
| two signatures (mode + alt) both wrong | one strike |

The source is what the relay reports for that viewer (`src`): an IPv4 address or an IPv6 /64 (`relay/src/source.js` `sourceOf`). With no source (older relay), all viewers share the `""` count. `Gate::locked` drives the orange "Wrong codes were tried…" pill.

## Accept prompt (`src/ui.rs`)

- `Action::Ask` pushes an `Ask {from, name, since}`, shows the window and brings it to the front.
- Overlay: "{name} wants to control this PC", explanation, "Refuse ({seconds})" and "Allow". `ASK_FOR` = 60 s; expired asks are denied by the 500 ms `TICK`. Esc refuses. While an ask is open, only Allow, Refuse and the caption buttons react.
- `Gate::accept` → `Action::Start` (or `busy` if a session started meanwhile); `Gate::deny` → `denied`.
- A viewer that leaves the relay while being asked about is removed from the prompt (`Gate::gone`).

## Session replacement

If an accepted session has not linked and its viewer left the relay (`viewer_gone`), a message from another viewer ends it and frees the gate (`ui::replaceable`, `App::on_relay`). A session that is only slow keeps its place; it gives up by itself after 25 s. A device that comes back replaces its own old session at once.

## Trust model (module comments of `src/crypto.rs`, `src/gate.rs`, `relay/src/worker.js`)

The relay is trusted: it serves the viewer page, and a signed offer lets its operator search the one-time codes offline (about 40 bits) or try passwords from a list. Strangers on the way see neither secret. The comment in `src/crypto.rs` names what removing that trust would take: a PAKE over the code (CPace or SPAKE2) and a viewer page served from a separate, pinned place.
