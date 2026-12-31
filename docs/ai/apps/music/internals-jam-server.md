# music: jam-server (Cloudflare Worker: Jams, invite page, phone link rooms)

Read this when you change the server side of the Jam or of the phone link relay: routes, the Durable Objects `Jam`, `LinkRoom`, `LinkAddr`, limits, the invite page, its tests or deployment.

Folder `apps/music/jam-server/` (JavaScript, not part of the Rust build). Files: `src/worker.js` (routes, headers, per-address limits), `src/jam.js` (class `Jam`), `src/limits.js` (`LIMITS`, `times`, `clean`, `track`, `Bucket`, code alphabet), `src/link.js` (`linkRoute`, `LinkRoom`, `LinkAddr`), `src/page.js` (`invite`, `pick`, `TEXTS`), `public/` (`jam.css`, `icon.png`, `og.png`), `wrangler.toml`, `test/*.mjs`. The protocol is described in `jam-server/README.md` (matches the code on every point checked; see the end of this file).

## Routes (`worker.js`)

| Route | What |
|---|---|
| `GET /new` (WebSocket) | starts a Jam; per address `NEW_LIMIT` 6/min. Code made by `newCode()` (12 of `ALPHABET` = `23456789abcdefghjkmnpqrstuvwxyz`, about 59 bits, rejection sampling `b < 248`). |
| `GET /ws` (WebSocket) + header `x-jam-code` | joins; `JOIN_LIMIT` 40/min; 400 bad code; 404/503 from the object. |
| `GET /j/<code>` | invite page; `PAGE_LIMIT` 60/min; 404 when the Jam is over. |
| `/link/pc`, `/link/phone`, `/link/health` | phone link relay (below); `LINK_LIMIT` 30/min. |
| `/health`, `/robots.txt` (`Allow: /j/`), `/og.png`, `/jam.css`, `/icon.png` | static; assets cached 1 h. |

- Plume Music never sends an `Origin`, a web page always does. The Jam WebSockets take only the pages of the site (`origins()` in `link.js`: `https://plumeweb.netlify.app`, or the test variable `JAM_ORIGINS`); any other origin gets 403, so a site cannot use its visitors. `/link/pc` takes no page at all. Only GET/HEAD.
- The web player (musique-jam.js, in the site) cannot set a header: it offers the subprotocols `plume-jam-v1` and, on `/ws`, `code.<code>`; the server answers `plume-jam-v1` (400 without it). It cannot read an HTTP status either: a refusal is a WebSocket accepted and closed with 4000 + the status (4400 bad code, 4404 no such Jam, 4429 too many, 4503 try again; `closed()` in `link.js`). `wrangler dev` prints "Network connection lost" for each of them: harmless.
- Per-address counting: `CF-Connecting-IP`, IPv6 counted per /64 (first four groups). `JAM_TEST` lets tests set `x-test-ip`.
- Safe headers on everything (`SAFE`): CSP `default-src 'none'; style-src 'self'; img-src 'self'…`, nosniff, no referrer, `X-Frame-Options: DENY`, COOP, HSTS, `noindex, nofollow`.
- Nothing is logged (no console, `observability.enabled = false`).

## One Jam (`jam.js`, class `Jam`, hibernating WebSockets)

- Storage keys `meta`, `queue`, `play`. `meta = { made, end, empty, host, lost, rules: { control: "all"|"host", preview, locked }, banned: [dev…], keys: { id: { k, o } }, n, item, qv }`. Names are never stored: they live in each socket's attachment.
- Times (`times(env)`, ms; tests may shorten via `JAM_*_MS`, never lengthen): `hard` 12 h, `empty` 10 min, `grace` 20 s (host keeps the role after a cut), `hello` 10 s, `dead` 100 s, `lead` 700 ms, `quorum` 1500, `slow` 8000, `giveup` 60 000, `skip` 2500, `tail` 3000.
- `LIMITS`: people 20, pending (no hello yet) 10, message 64 KiB, queue 200, per add 100, name 24, title 150, artist 150, album 120, duration 12 h.
- Buckets per socket (`SIZES`): `all` 40 then 8/s; `queue` 12 then 1.5/s; `play` 12 then 2.5/s; `rare` 6 then 0.5/s; `err` 3 then 0.5/s (error replies). More than 200 refusals → closed 4008.
- Keepalive text `p` is answered by the runtime without waking the object.
- `hello { v: 1, name, dev (32 hex), resume? { id, key } }`: wrong version → `ended version` + 4009; banned `dev` → removed 4003; `resume` with a matching key (timing-safe compare) replaces the old socket (4000). New person: refused when locked (except the maker of a new Jam) or full (20). Keys kept for the 40 most recent absent people.
- Host: the first person; a host who says `bye` hands over at once to the earliest present; one who is cut keeps the role `grace`. Host-only commands: `rules`, `kick` (adds `dev` to `banned`, max 200), `host`, `end`.
- `rules.control = "host"`: only the host may use queue and play commands.
- Queue ops: `add` (`at: "end"|"next"`, oldest played songs make room, extra songs refused with `err full`), `set` (replace and play `start`), `del` (deleting the current song plays the next), `move`, `clear` (stops). Songs are validated by `track()`: title required; `yt` 11 chars `[A-Za-z0-9_-]`; `sc` a SoundCloud song page only (`SC` regex, no sets, optional secret); neither → artist required. Unknown fields dropped. Ids `s<base36>`, `by` = who added.
- Play commands carry `cur`; if another song plays already, nothing happens. `seek` / `play` / `pause` / `go` / `next` / `prev`.
- Starting together (`check`): phase `loading` until everybody who can is ready, or > half after `quorum`, or one after `slow`; then `playing` with `at = now + lead`. Nobody can: next after `skip`. Nobody ready after `giveup`: paused.
- Song end: the host's `ended` within 10 s of the end (or unknown length), or more than half of the ready players, or `dur + tail` passed.
- `turn` (each message and alarm): hard end, no-hello sockets (4010), silent sockets (4011), empty end, host grace. `plan` sets the next alarm.
- `finish(why)`: tells `ended`, closes 4001, `deleteAll()` storage: nothing stays.
- `info()` for the invite page: the current song only when the host turned `preview` on.

## Invite page (`page.js`)

No script, everything escaped, Open Graph tags (preview picture `og.png`), "Open in Plume Music" link `plume-music://jam/<code>`, "Listen in the browser" link to the web player `/musique#jam=<code>` (after `#`: the site never sees the code), a download link to the latest `PlumeSetup.exe` release, the playing song if `preview`. Language from `Accept-Language` among en fr es de it pt nl pl tr ja zh (simplified Chinese only), else English (`pick`, header cut at 512 chars / 32 parts). `Vary: Accept-Language`, `no-store`.

## Phone link relay (`link.js`)

Used only by the phone link ([internals-phone-link.md](internals-phone-link.md)); the Jam uses none of it.

- `/link/pc` (no `Origin` allowed): headers `x-link-room` (32 hex), `x-link-token` (64 hex), `x-link-kind` `home`|`pair`. The room stores `sha256(token)` and kind at first use; another token or kind → 403 "room taken". A new PC socket replaces the old one (4000).
- `/link/phone?room=<32 hex>`: `Origin` must be in `LINK_ORIGINS` (default the Plume website origin). Refusals are given as WebSocket close codes (a browser cannot read HTTP statuses): 4029 rate, 4004 no PC.
- One PC and at most one phone per room; text messages are passed to the other end as they are; when a phone connects the PC is told `{relay:"phone", src}` and the phone `{relay:"ready"}`. Messages: 16 KiB max, bucket 20 then 2/s (4008 over).
- Sealed frames (protocol 1.1, text starting with `~`): never read, passed in order; bucket 400 then 150/s; per UTC day 300 MB per home room, 256 KB per pairing room; a home room carries frames only if its PC's address used ≤ 3 home rooms that day (`LinkAddr`, keeps random room ids only). Cap reached → `{relay:"cap"}` and close 4030.
- Times (`linkTimes`): pairing room ends 10 min after creation; a home room forgets its PC token 30 days after the PC was last there; silent sockets closed after 100 s (both ends send `p` every 25 s).

## Tests and deploy

- `npm test`: `node --test test/page.test.mjs` (pages, no network), then `test/jam.test.mjs` and `test/link.test.mjs` against `wrangler dev` started and stopped by `test/dev.mjs` (127.0.0.1, ports 8771/8772 for link tests; dev server 8795). `test/live.mjs <url>`: a two-person Jam for a few seconds after a deploy.
- Deploy: `npx wrangler deploy`; the app's address is compiled in (`jam::SERVER`). `JAM_*`/`LINK_*` variables must never be put in `wrangler.toml`.
- `.wrangler/tmp/` holds generated dev bundles (not sources).
