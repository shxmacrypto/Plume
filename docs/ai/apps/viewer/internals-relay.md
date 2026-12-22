# viewer: the relay (Cloudflare Worker) and the PC's link to it

Read this when you change `apps/viewer/relay/src/worker.js`, `relay/src/ice.js`, `relay/src/source.js`, `wrangler.toml`, or the PC side `src/relay.rs`.

## Deployment (`relay/wrangler.toml`, `relay/package.json`)

- Worker name `plume-viewer`, entry `src/worker.js`, `compatibility_date` 2025-10-01.
- Static assets `./public` (binding `ASSETS`) served for every path except `/ws/*` (`run_worker_first`).
- Durable Object class `Room` (binding `ROOMS`, SQLite-backed, migration tag `v1`): one room per PC ID (`idFromName(id)`).
- Dev dependency `wrangler` 4.45.0; scripts `dev` (`wrangler dev --port 8787`) and `deploy`.
- Optional TURN: variable `TURN_KEY_ID`, secret `TURN_KEY_API_TOKEN`, optional `TURN_API` (service base URL; tests use a fake).
- The PC's relay address: `store::RELAY`, set at build time by `PLUME_VIEWER_RELAY_URL` (else a built-in `workers.dev` address); `"relay"` in `viewer.json` overrides it; test builds also honour `PLUME_VIEWER_RELAY`.

## HTTP routes (`fetch`)

| Path | Result |
|---|---|
| `/ws/host?id=<9 digits>&token=<32..128 chars>` | WebSocket for the PC |
| `/ws/join?id=<9 digits>` | WebSocket for a viewer |
| bad `id` | 400 `bad id`; no `Upgrade: websocket` → 426 |
| `/health` | `ok` |
| anything else | the viewer page from `public/` |

## Room: host

- Stores `sha256(token)` under key `host` the first time; a different token gets 403 "this ID belongs to another PC" (the PC then makes a new ID: `FromRelay::Taken`).
- A new host socket closes older ones with code 4000 "replaced". Tag `host`; attachment `{at, heard}`.
- `host(except)` is the PC's connection: the newest open one that said something in the last `SILENT_MS` = 100 s. An old connection that ends later changes nothing (the viewers hear `offline` only when no other one is there).

## Room: viewer join

1. Source = `sourceOf(CF-Connecting-IP)`: IPv4 as is; IPv6 expanded and cut to its first four groups + `::/64`.
2. Throttle from stored `joins` (last 60 s): `JOINS_PER_MINUTE` = 120 per ID, `JOINS_PER_SOURCE` = 10 per source → 429 "too many attempts, wait a minute".
3. Tag `c-` + 16 hex chars from a UUID; socket tags `viewer`, the tag, `src:<source>`.
4. If a host is connected it gets `{t:"join", from}`. No TURN credentials are made at join.
5. No host: viewer gets `{t:"offline"}` and close 4004.

## Messages (`webSocketMessage`)

Text only, at most `MAX` = 64 KiB, valid JSON.

| From | Message | Relay does |
|---|---|---|
| host | `{"t":"ping"}` | notes that it was heard, answers `{"t":"pong"}` |
| host | `{to:"c-…", m, close?}` | sends `m` to that viewer; `close` → close 4001 "closed by the PC" |
| host | `{to, m, ice: true}` | the PC checked that viewer's proof: once per viewer (socket attachment `{ice: true}`), if a TURN key is configured, `iceServers(env)` (POST `{base}/{TURN_KEY_ID}/credentials/generate-ice-servers` with `{ttl: 86400}`, Bearer token, 3 s timeout, then `clean`: only `stun:`, `turn:`, `turns:` URLs, none on port 53) and `{t:"ice", iceServers}` to the viewer before `m`. Service down or no key: only `m` |
| viewer | any JSON `m` | host gets `{from, src, m}`; no host → viewer gets `{t:"offline"}` |

`webSocketClose`: host gone → every viewer gets `{t:"offline"}`; viewer gone → host gets `{t:"gone", from}`. `webSocketError` = close with 1011.

## PC side (`src/relay.rs`)

- `relay::start(base, id, token, after, on)` (`after`: a delay before the first try): thread "relay"; URL `wss://…/ws/host?id=…&token=…` (`http://` → `ws://` for local tests). Returns a cloneable `Relay` (`send(to, m, close)`, `stop()` = empty string on the channel).
- `open`: every address of the relay is tried, `CONNECT` = 8 s each, and TLS and the WebSocket greeting have `GREETING` = 15 s in all, so a network that swallows packets is another try and not a wait without end.
- `run`: connect; on success `FromRelay::Online`; HTTP 403 with the relay's words (`TAKEN`, `is_taken`) → `FromRelay::Taken` and the thread ends; a 403 of anything else on the way (a hotel's sign-in page, a filter) is `Offline` and the ID stays; other errors → `FromRelay::Offline(text)`; reconnect after 1 s doubling to 30 s. Messages queued while offline are dropped before each attempt.
- `session`: 150 ms read timeout; sends queued messages; `{"t":"ping"}` every 30 s; no frame for 75 s → "no answer from the relay" and reconnect.
- `Relay::send_ice(to, m)` adds `ice: true` (used for `{t:"go"}`).
- Incoming: `pong` ignored; `join` → `rtc::use_ice(&v["ice"])` (a relay that sends a list with the join; the current one does not) then `FromRelay::Join(from)`; `gone` → `FromRelay::Gone`; anything with `from` → `FromRelay::Msg(from, src, m)`.
- Events are posted to the window (`App::on_relay`), which sets `Net` (`Connecting`, `Online`, `Offline`) and feeds the gate.

## The viewer page (`relay/public/`)

| File | Role |
|---|---|
| `index.html` | form (PC ID, "Code or password", Connect), session view (canvas, hidden keyboard field, bar) |
| `viewer.js` | signalling, WebRTC, drawing, input ([session](internals-session.md)) |
| `choose.js` | `secretPlan`: which mode(s) to sign |
| `keys.js` | what a key, the wheel and the phone's keyboard mean (`keyMessage`, `wheelPixels`, `typedChange`, `waitsForEnd`) |
| `words.js` | texts in Plume's eleven languages (`pickLang`, `textOf`) |
| `viewer.css`, `icon.svg` | look |

The QR code holds `{relay}/#{id}.{code}`; the page reads the fragment (never sent to a server), clears it with `history.replaceState`, fills the form and connects.

## Tests (`relay/test/`)

TTL stays 24 h: TURN refreshes of an allocation are authenticated with the same credentials, so they must outlive the session (comment in `ice.js`). `relay.test.mjs` (against `npm run dev`), `choose.test.mjs`, `keys.test.mjs`, `words.test.mjs`, `page.test.mjs`, `ice.test.mjs`, `docs.test.mjs` (README limits equal the code's), `turn.test.mjs <relay>` (a relay started with a fake TURN service).
