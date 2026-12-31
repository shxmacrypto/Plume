# Plume Music Jam: the server

Friends hear the same songs at the same moment, each from their own Plume Music, on Windows or in the browser. **No audio goes through this
server**, nor from one person to another: it keeps the queue, which song plays, and where it is. One Cloudflare Worker,
one Durable Object per Jam.

```
src/worker.js   the routes, the limits per internet address, the safe headers
src/jam.js      one Jam: people, queue, playing, the end
src/limits.js   every limit, and the checks on what people send
src/page.js     the page behind an invite link (no script; the eleven languages of the apps, from the browser's)
public/         its style and pictures (og.png is the preview shown by Discord)
test/           jam.test.mjs (starts and stops its own local Worker), page.test.mjs (the page, no network), dev.mjs
```

The client is `apps/music/src/jam` (`proto.rs` the messages, `clock.rs`, `sync.rs` what the player must do, `link.rs`
the WebSocket, `session.rs` the two together, `discord.rs` Rich Presence). The one of the web player is
`js/musique-jam.js` of the site.

## What is kept, and for how long

- A Jam ends 12 hours after it starts, 10 minutes after the last person leaves, or when the host ends it. Its storage is
  then emptied: nothing stays.
- Until then the storage holds the queue, the position, the rules, random keys to come back after a cut, and the random
  ids of people removed. **Names are never stored**: they live in the memory of each open connection.
- Nothing is logged: no `console`, observability off, the code travels in a header and not in the address. The page
  `/j/<code>` has it in its address by nature; `wrangler tail` would show those requests, so do not leave it running.
- Internet addresses are only counted in memory by Cloudflare's rate limits.

## Routes

| | |
|---|---|
| `GET /new` (WebSocket) | starts a Jam; its code is in `welcome` |
| `GET /ws` (WebSocket), header `x-jam-code` | joins; 400 not a code, 404 no such Jam, 429 too many, 503 try again |
| `GET /j/<code>` | the invite page: Open Graph tags, *Open in Plume Music* (`plume-music://jam/<code>`), *Listen in the browser* (`/musique#jam=<code>` of the site), download link; 404 when over. Its language is the first of `Accept-Language` among en fr es de it pt nl pl tr ja zh (Chinese: simplified only), else English |
| `GET /og.png`, `/icon.png`, `/jam.css`, `/health` | |

Plume Music sends no `Origin` header, a web page always does: only the pages of the site may open the WebSockets (403 for
the others). A page cannot set a header nor read an HTTP status, so for it:

- it offers the subprotocols `plume-jam-v1` and, on `/ws`, `code.<code>`; the server answers `plume-jam-v1`;
- a refusal is a WebSocket opened and closed at once, with 4000 + the status: 4400, 4404, 4429, 4503.

The code is 12 characters out of
`23456789abcdefghjkmnpqrstuvwxyz` (59 bits). Page headers: CSP `default-src 'none'`, nosniff, no referrer, no framing,
no index, no store.

## Protocol 1

JSON text messages, one object each, with a type `t`. Times are in milliseconds of the server's clock (`at`, `now`),
positions in seconds. Unknown types are ignored by the client and refused by the server.

### A song

`{ title, artist, album, dur, yt?, sc? }`: `yt` a YouTube Music video id, `sc` a SoundCloud song page
(`https://soundcloud.com/<who>/<song>`, nothing else). With neither, the song is a file on one PC and needs an artist:
the others look for a safe match on YouTube Music, and say `cannot` when there is none. Never a path, never a picture
address. Text is cleaned (one line, no control or direction characters) and cut: title and artist 150, album 120,
name 24. In the queue a song also has `id` and `by` (who added it).

### Client to server

| | |
|---|---|
| `hello {v:1, name, dev, resume?:{id,key}}` | first, within 10 s. `dev`: 32 random hex digits, new for each Jam |
| `ping {c}` | clock; answered `pong {c, s}` at once |
| the text `p` | keepalive every 25 s, answered `p` without waking the Jam |
| `add {items, at:"end"\|"next"}`, `set {items, start}`, `del {id}`, `move {id, to}`, `clear` | the queue (100 songs per message, 200 in all; songs already played make room) |
| `play`, `pause`, `seek {pos}`, `go {id}`, `next`, `prev` | with `cur`, the song the person saw: if another one plays already, nothing happens (two people pressing next skip one song) |
| `ready {id}`, `cannot {id}`, `ended {id}` | what this PC's player says |
| `name {name}`, `sync`, `bye` | |
| `rules {control:"all"\|"host", preview, locked}`, `kick {id}`, `host {id}`, `end` | the host only |

### Server to client

| | |
|---|---|
| `welcome {v, code?, you, key, now, end, host, rules, people, queue, qv, play}` | everything; `key` to come back as `you` |
| `sync {…}` | the same, when asked |
| `people {host, list:[{id, name, st:"ok"\|"load"\|"no"}]}` | `st`: the current song on that PC (ready, loading, cannot) |
| `queue {qv, op:"set"\|"add"\|"del"\|"move", …}` | `qv` goes up by one; a gap: the client asks `sync` |
| `play {cur, phase:"stopped"\|"loading"\|"playing"\|"paused", pos, at, rev, now}` | playing: the song is at `pos + (server time - at)`, and at `pos`, silent, before `at` |
| `rules {rules}`, `pong {c, s}` | |
| `err {why:"host"\|"rate"\|"full"\|"track"\|"bad"\|"hello", of?}` | refused |
| `ended {why:"host"\|"time"\|"empty"\|"removed"\|"full"\|"locked"\|"version"}` | then the connection closes |

Close codes: 4000 replaced by the same person, 4001 over, 4003 removed, 4004 full, 4008 flood, 4009 version, 4010 no
hello, 4011 silent, 4012 locked, 1003 binary, 1009 too big; for a page only, 4400 not a code, 4404 no such Jam, 4429 too
many, 4503 try again.

### Starting together

1. A new song: `play` with `loading`. Every PC fetches it and says `ready` (or `cannot`). The next song of the queue is
   fetched ahead, so `ready` often comes before it is needed.
2. The server sends `playing` with `at` = 0.7 s later: at once when everybody who can play it is ready; 1.5 s after
   `loading` when more than half are; 8 s after when at least one is. The others join when they are ready. Nobody can
   play it: next song after 2.5 s. Nobody is ready after a minute: paused.
3. The end: the host's player says `ended`, or most players do, or the song should have been over for 3 s.

### Staying together (the client)

- Clock: 9 round trips when the link opens, 4 every 2 minutes while something plays; offset = the median of the
  quickest half. A path slower one way than the other cannot be seen: the error is half the difference.
- Drift: the median of 9 reports of the player. A player that can change its rate: nothing under 12 ms, up to 0.8 %
  faster or slower until the gap is closed, a jump over 250 ms. One that cannot: nothing under 80 ms, a jump above. Jumps are at least
  3 s apart, then farther and farther. How late a player starts and jumps is learned and taken off.
- A cut: the music goes on from the last known state, and the link comes back after 0.5, 1, 2, 3, 3… s (then 8, then
  30 s; after 10 minutes it gives up), as the same person.

### People

20 at most, the first one is the host. A host who says `bye` hands over at once to the one who came first after; a host
who loses the connection keeps the role 20 s. Someone removed cannot come back on the same PC; `locked` refuses anyone
new (a determined person could pretend to be another PC: then lock the Jam).

### Limits

Per connection, buckets: 40 messages then 8 a second for everything; 12 then 1.5/s for the queue; 12 then 2.5/s for
playing; 6 then 0.5/s for the rest. Over 200 refused: closed. 64 KB per message. Per address and minute: 6 new Jams,
40 joins, 60 pages.

## Link rooms (Plume Music on a phone)

`src/link.js`: `/link/pc` (a PC, headers `x-link-room`, `x-link-token`, `x-link-kind`) and `/link/phone?room=` (a page of
the site, its `Origin` checked against `LINK_ORIGINS`, default `https://plumeweb.netlify.app`). One Durable Object
`LinkRoom` per room, one PC and at most one phone; it only passes the first WebRTC messages between them. The Jam uses
none of it. Protocol, limits and what a relay can and cannot do: `PlumeSite/tools/LINK-PROTOCOL.md`. Tests:
`node test/link.test.mjs` (its own local Workers on 8771 and 8772, 50 checks).

Protocol 1.1 adds sealed frames (text starting with `~`) for a phone and PC without a direct path: the relay passes
them as they are, never reads them, within hard limits (16 KB a frame, 150 a second per connection, 300 MB per home
room per UTC day, 256 KB per pairing room, 3 home rooms per PC address per day in the `LinkAddr` object). The numbers
of Cloudflare's free plan they were set against are in LINK-PROTOCOL.md, section 8. Deploying it adds the `LinkRoom` and `LinkAddr` classes (migration
`v2`) and the `LINK_LIMIT` rate limit; the Jam keeps working as before.

## Try it here

```
npm install          # or nothing: the tests also find the wrangler of apps/viewer/relay
npm run dev          # 127.0.0.1:8795
npm test             # the page (node --test), then two local Workers: 176 checks, about a minute, stops them
```

`JAM_*_MS`, `JAM_TEST` and `JAM_ORIGINS` variables (src/limits.js, src/worker.js) shorten the times and let the tests
play several addresses and a local site. They are only given on the command line of `wrangler dev`: never put them in `wrangler.toml`.

## Deploy

```
npm install
npx wrangler login     # once, in a browser
npx wrangler deploy    # prints https://plume-music-jam.<account>.workers.dev
node test/live.mjs https://plume-music-jam.<account>.workers.dev
```

The address is in the app at build time: `jam::SERVER` (`PLUME_MUSIC_JAM_SERVER` overrides it when building). Deploying
again cuts everyone for a moment; they come back by themselves. `npx wrangler delete` takes it all away.
