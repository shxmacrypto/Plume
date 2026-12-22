# Plume Viewer relay

A Cloudflare Worker that does two small jobs:

1. It serves the **viewer page** (`public/`): the page a phone opens when it scans a PC's QR code.
2. It **puts devices in touch**. Each PC running Plume Viewer keeps a WebSocket open on `/ws/host?id=<its ID>`; a viewer
   opens `/ws/join?id=<ID>`, and one Durable Object per ID passes their messages along until the two devices are linked.

The screen, the mouse and the keyboard never go through it: they travel directly from device to device (WebRTC,
encrypted). The code and the password are not sent through it either: the viewer proves it knows one by signing its
offer with a key derived from it, and the PC signs its answer the same way.

The relay is trusted all the same. It serves the viewer page, so a changed relay could change the page and read what
is typed; and from one signed offer, whoever runs it could search all one-time codes offline (they are short) or try
passwords from a list. Run your own relay if you do not want to trust someone else's.

Each viewer's address (CF-Connecting-IP; a whole /64 for IPv6) is passed to the PC with its messages, and joins are
limited to 10 a minute per address and 120 a minute per ID: the PC locks out an address after five wrong tries in a
row, so a stranger who knows an ID cannot lock its owner out. `node test/choose.test.mjs` checks the page's choice
between code and password and how addresses are counted (no relay needed).

## Deploy (free plan)

1. Create a free account on [dash.cloudflare.com](https://dash.cloudflare.com/sign-up). In *Workers & Pages*, choose
   your `workers.dev` subdomain when asked.
2. In this folder:
   ```
   npm install
   npx wrangler login
   npx wrangler deploy
   ```
   `wrangler login` opens the browser to allow it once. `deploy` prints the address, for example
   `https://plume-viewer.<your-subdomain>.workers.dev`.
3. Build Plume Viewer with that address: set `PLUME_VIEWER_RELAY_URL` before `.\build.ps1`, or change the default
   `RELAY` in `apps/viewer/src/store.rs`. One PC can also use another relay through `"relay"` in
   `%LOCALAPPDATA%\Plume\Viewer\viewer.json`.

The free plan is enough: the relay only carries a few small messages per connection, and the Durable Objects use
SQLite storage, which the free plan includes.

## TURN, for strict networks (optional)

Without anything more, the two devices find each other with STUN: that fails when the phone is on a network that
hides it behind a shared address (many mobile networks, some company Wi-Fi). A TURN server carries the link for them.
The relay is ready for Cloudflare's: create a TURN key in the Cloudflare dashboard (*Realtime*, *TURN*), then

```
npx wrangler secret put TURN_KEY_API_TOKEN     # the key's API token (kept secret by Cloudflare)
```

and add its ID to `wrangler.toml` (`[vars]` then `TURN_KEY_ID = "<the key ID>"`) before `npx wrangler deploy`. From
then on, a viewer gets short-lived TURN credentials (`{t:"ice", iceServers}`) only once the PC has checked its proof of
the code or the password: the PC asks for them with `{to, m, ice: true}`, and the relay sends them just before `m`
(once per viewer). The page uses them for its WebRTC link; one side on TURN is enough. If the TURN service does not
answer within 3 seconds, the viewer goes on with STUN alone, as without a key. TURN traffic beyond the free allowance is billed by Cloudflare.
`TURN_API` (a variable) changes the service's address: the tests point it at a fake one on 127.0.0.1.

## What stays private

- Nothing secret is in this folder: no account ID, no key. `wrangler login` keeps its sign-in in your Windows profile,
  outside the repository, and `.wrangler/` (local build files) is ignored by git.
- Anyone can read the relay's address (it is compiled into Plume Viewer, like a website's address). Choose a
  `workers.dev` subdomain that does not give your name.
- The free plan never sends a bill: past its daily limits, the relay stops answering until the next day.
- Anyone can run their own relay with the three commands above, and point their Plume Viewer to it with `"relay"` in
  `viewer.json`.

## Test locally

```
npm run dev                      # the relay and the page on http://127.0.0.1:8787
node test/relay.test.mjs         # 23 checks: page, IDs, forwarding, refusals, disconnections
```

Without a relay (Node alone): `node test/choose.test.mjs` (code or password, addresses), `node test/words.test.mjs`
(the page's eleven languages), `node test/page.test.mjs` (the page in a stand-in browser: language, ICE servers,
Next screen), `node test/keys.test.mjs` (the keys sent for each keyboard), `node test/ice.test.mjs` (TURN credentials from a fake service), `node test/docs.test.mjs` (this file's
limits = the code's). `node test/turn.test.mjs <relay>` checks a relay started with a fake TURN service (see its first
lines). `node test/dev.mjs <port> -- <program>` starts a relay for one program and stops it at the end.

The whole way, with a real browser of a phone's size: `node test/e2e.mjs <plume-viewer.exe> [pictures folder]` starts a
relay on this PC, a test build of Plume Viewer and a headless Chrome, and goes from the QR code to a controlled PC
(keys on three keyboards, clipboard, a cut and the return, refusals).

A test build of Plume Viewer (`cargo build --profile fast -p plume-viewer --features test-hook`) talks to this local
relay when `PLUME_VIEWER_RELAY=http://127.0.0.1:8787` is set.

## Protocol

PC → relay: `{to, m, close?, ice?}` sends `m` to one viewer (and closes it; with `ice`, its TURN servers first);
`{"t":"ping"}` gets `{"t":"pong"}`.
Relay → PC: `{t:"join", from}`, `{from, src, m}` (a viewer's message), `{t:"gone", from}`.
Relay → viewer: what the PC sent (preceded by `{t:"ice", iceServers}` when the PC asked for it and a TURN key is
configured), or `{t:"offline"}` when no PC holds that ID.

The first PC to claim an ID keeps it: the room stores a hash of its token and refuses any other (403). Joins are
limited to 10 a minute per address and 120 a minute per ID (all addresses together: a low limit per ID would let a
stranger block its owner), and the PC itself locks an address out for 5 minutes after 5 wrong codes or passwords.
