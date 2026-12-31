# viewer: interfaces

Read this when you need the command line, the network addresses used, environment variables, cargo features or the test socket.

## Command line (`src/main.rs`)

| Argument | Effect |
|---|---|
| none | open the window (or bring the running one forward with `open`) |
| `--background` | start hidden, tray icon only |
| `--unregister` | remove the Run value, ask (UAC) to remove the firewall rule if one exists, `quit` the running instance and wait up to 5 s (installer, Plume Suite) |
| `--firewall allow` / `--firewall remove` | run elevated by Plume Viewer itself; exit code 0 on success |

Window mark `PlumeViewerWindow`; texts `open` and `quit` (`Event::Opened`). Installer entry: `launcher/src/main.rs`; update catalog: `crates/plume-update/src/catalog.rs`; background-app list: `crates/plume-update/src/startup.rs`.

## Network

| Who | Where | Why |
|---|---|---|
| PC | relay `wss://…/ws/host?id=&token=` | stay reachable by ID; signalling only |
| PC | `stun.cloudflare.com:3478` (UDP), or the first STUN server the relay handed out | its public address for WebRTC |
| PC ↔ viewer | direct UDP (DTLS/SCTP data channels) | screen and input |
| viewer page | relay `/` (page), `/ws/join?id=` | page and signalling |
| viewer page | `stun.cloudflare.com:3478`, `stun.l.google.com:19302`, or the relay's TURN/STUN list | ICE |
| relay | Cloudflare TURN key API (`rtc.live.cloudflare.com`, or `TURN_API`) | short-lived TURN credentials, only with a TURN key |
| PC (route probe, `net::way_out`) | `1.1.1.1:53` via `UdpSocket::connect` | which address goes out first; no packet is sent |

Relay protocol details: [relay](internals-relay.md); pairing messages: [pairing](internals-pairing.md); data channel formats: [session](internals-session.md).

## Environment variables

| Variable | Builds | Effect |
|---|---|---|
| `PLUME_VIEWER_DIR` | all | data folder |
| `PLUME_VIEWER_RELAY_URL` | build time (`option_env!`) | default relay address compiled into `store::RELAY` |
| `PLUME_VIEWER_RELAY` | test-hook | relay address (local `wrangler dev`) |
| `PLUME_VIEWER_TEST_PORT` | test socket in test-hook; single-instance skip in all | port |
| `PLUME_VIEWER_CODE` | test-hook | fixed one-time code at start |
| `PLUME_VIEWER_NOACTIVATE` | all | window never activated at start |
| `PLUME_VIEWER_NO_STUN` | all | no server-reflexive candidate |
| `PLUME_VIEWER_FAKE_INPUT` | test-hook | viewer input written to this file |
| `PLUME_VIEWER_FAKE_FIREWALL` | test-hook | a file stands for the firewall |
| `PLUME_VIEWER_FAKE_CLIPBOARD` | test-hook | a file stands for the clipboard (content `private`: a text marked private) |
| `PLUME_VIEWER_DOWNLOADS` | test-hook | a folder stands for Downloads |
| `PLUME_VIEWER_FAKE_FRONT` | test-hook | a file stands for the windows (numbers: the one in front, then the others that are open) |
| `PLUME_VIEWER_RUN_KEY` | test-hook | registry key for start with Windows |

## Cargo

Package and binary `plume-viewer`; feature `test-hook` (never released). Crates: `str0m` (with `wincrypto`), `tungstenite` (with `native-tls`), `qrcode`, `sha2`, `hmac`, `pbkdf2`, `getrandom`, `serde_json`.

## Test socket (`src/test_hook.rs`)

JSON lines on `127.0.0.1:<PLUME_VIEWER_TEST_PORT>`, 15 s answer timeout.

| `cmd` | Effect |
|---|---|
| `state` | `id`, `code`, `qr`, `net`, `asks` (names), `live` (name, linked, mode), `password`, `autostart`, `editing`, `locked`, `failures`, `keep`, `visible`, `toast`, `log`, `hwnd`, `dark`, `stats`, `clip_asked`, `clipboard`, `files_asked`, `files` (null: the page cannot, or nothing on its way; else way and bytes done), `files_said`, `away` (name, secs), `awake`, `unsaved`, `used`, `history` |
| `hits` | clickable elements with rectangles |
| `click` | `id` = Debug name of an `Id` (`Allow`, `NewCode`…) |
| `type` | text into the open password field |
| `pretend` | shows a state without a device: `what` = `ask`, `linking`, `live`, `clip`, `fileask`, `files`, `saved`, `cut`, `end` (with `name`, `secs`) |
| `shot` | `file`: a BMP picture of the window, also on an invisible desktop |
| `send_files` | `paths`: offers files to the device, as after the dialog (which never opens in test builds) |
| `scroll` | `y` |
| `key` | `vk` |
| `quit` | quit for good |

Relay tests: `relay/test/*.mjs` ([relay](internals-relay.md)).
