# viewer: card

Read this when you start any work on Plume Viewer or its relay: what it is, where each thing lives, which file to read next.

Plume Viewer lets a phone or any browser see and control this PC. The PC shows a 9-digit ID, a one-time code and a QR code; a viewer page served by a relay (a Cloudflare Worker in `apps/viewer/relay`) signs its WebRTC offer with a key derived from the code (the person at the PC accepts) or from a permanent password (no prompt). Screen tiles, mouse and keys then go directly over WebRTC data channels.

- Program `plume-viewer.exe`, crate `plume-viewer` (`apps/viewer`), window mark `PlumeViewerWindow`, tray icon, Run value `Plume Viewer`, firewall rule "Plume Viewer".
- Data: `%LOCALAPPDATA%\Plume\Viewer\viewer.json` (`PLUME_VIEWER_DIR`).
- Threads: UI; "relay" (host WebSocket); "session" (str0m, one at a time); "capture" (per linked session); short firewall threads; test socket in test builds.

## To change X, open Y

| To change | Open (item) | Read |
|---|---|---|
| who may connect, codes, password, lockout, accept prompt | `src/gate.rs`, `src/crypto.rs`, `relay/public/choose.js` | [pairing](internals-pairing.md) |
| relay routes, rooms, throttles, TURN, the PC's WebSocket | `relay/src/worker.js`, `relay/src/ice.js`, `src/relay.rs` | [relay](internals-relay.md) |
| WebRTC, addresses offered, STUN, pacing, capture, JPEG tiles, input, clipboard, the page's session code | `src/rtc.rs`, `src/net.rs`, `src/capture.rs`, `src/input.rs`, `src/clip.rs`, `relay/public/viewer.js`, `relay/public/keys.js` | [session](internals-session.md) |
| coming back after a cut | `Gate::new_ticket`, `cut`, `away`; `App::on_session`; `lost`, `comeBack` in `viewer.js` | [pairing](internals-pairing.md), [session](internals-session.md) |
| start-up, threads, keep-running, visibility while controlled | `src/main.rs`, `App::signal`, `App::update_keep` | [architecture](architecture.md) |
| the window and its texts | `src/ui.rs`, `src/i18n.rs` | [ui](ui.md) |
| `viewer.json`, Run key, firewall rule | `src/store.rs`, `src/sys.rs`, `src/firewall.rs` | [data](data.md) |
| command line, addresses contacted, env vars, test socket | `src/main.rs`, `src/test_hook.rs` | [interfaces](interfaces.md) |

## Other files

[features](features.md) (everything visible), [recipes](recipes.md) (usual changes), [tests](tests.md) (Rust, relay and end-to-end tests), [traps](traps.md) (invariants and quirks).

## Worst traps

1. Pairing code lives on both sides (Rust and the page): change `gate.rs`/`crypto.rs` and `viewer.js`/`choose.js` together, keep `same_as_webcrypto` green.
2. Sign the whole SDP: the DTLS fingerprints inside it are what ties the encrypted link to the secret.
3. Lockouts are per address; never lock the whole PC (a stranger with the ID would lock the owner out).
4. A key is a place on the keyboard AND the character the viewer typed: send both (`c`, `k`), see `src/input.rs` `plan`.
5. While someone controls the PC, the window must stay visible and say who.
6. The relay page is deployed separately from the app: keep new messages ignorable by older peers, and update `relay/README.md` (checked by `test/docs.test.mjs`).
