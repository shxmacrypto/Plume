# music: Jam client (listening together)

Read this when you change the Jam in the app: the protocol messages, the clock, how the player is kept in step, reconnection, the bridge between Jam songs and library songs, or the Jam panel.

Files: `src/jam/mod.rs` (`SERVER`, `Code`, `parse_link`, `Epoch`, `random_hex`), `src/jam/proto.rs` (messages, `clean`, `good_yt`, `good_sc`), `src/jam/clock.rs`, `src/jam/sync.rs` (`Sync`, pure logic), `src/jam/link.rs` (WebSocket thread `jam`), `src/jam/session.rs` (`Session`), `src/jam/bridge.rs`, `src/ui/jam.rs` (window side). Server: [internals-jam-server.md](internals-jam-server.md). Discord: [internals-discord.md](internals-discord.md). Protocol 1 is also written in `apps/music/jam-server/README.md`.

No sound travels between people: each PC plays its own copy; the server keeps the queue and the position.

## Server address and links

- `jam::SERVER`: compile-time `PLUME_MUSIC_JAM_SERVER` or the deployed workers.dev address. `server()` lets a test-hook build override it with the env var of the same name.
- `Code`: 12 chars of `2-9 a-h j k m n p-z` (no 0/o, 1/i/l). `Debug` prints `Code(…)`: the code is never logged. Link: `<server>/j/<code>`.
- `parse_link(s)`: only `plume-music://jam/<code>` or exactly `<server>/j/<code>` (trims spaces and CR/LF). Everything else is refused (tests list userinfo, ports, other hosts, query, fragment, uppercase scheme, homoglyphs). Links come from the command line (protocol handler) or pasted text; the window always asks before joining (`jam_opened` → `Ask`).
- `name_here(code)`: the `dev` of this PC (32 hex digits) in this Jam, the same each time it comes in, so that someone removed stays out. Made from the code with HMAC-SHA256 and a secret of this PC (`jam.json`, `secret_in`): names in two Jams have nothing in common. The one who starts a Jam has no code yet: `random_hex()` (16 bytes of `BCryptGenRandom`), remembered with `started` until the app closes. A secret that cannot be kept: another one at each launch.

## `Epoch`

Monotonic milliseconds since the Jam started on this PC (`Instant`, never jumps when Windows' clock is changed). `instant(ms)` converts back for `Cmd::PlayAt`.

## Link (`link.rs`, thread `jam`)

- `open`: `ws(s)://…/new` (start) or `/ws` with header `x-jam-code` (marked sensitive; never in the URL). TCP connect 6 s per address (4 addresses max), read/write timeouts 10 s, no-delay, Windows TLS through tungstenite `native-tls`, max message/frame 1 MiB. No `Origin` header (the server refuses web pages).
- Loop: reads with a `TURN` = 15 ms timeout to send queued messages; keepalive text `p` every `KEEPALIVE` = 25 s; the link is considered dead after `SILENT` = 70 s without anything.
- Reconnect `backoff(n)`: 0.5, 1, 2 s, then 3 s (attempts 3–12), 8 s (13–20), 30 s; each ±25 % jitter. Gives up after `GIVE_UP` = 600 s without a link, or after 12 s when no connection ever succeeded. Handshake status 404/400 → `Why::Gone`; 429 → next try in 30 s. A connection that lasted > 20 s resets the failure count. A new Jam cut before its code was learned ends with `Why::Unreachable`; the code of a new Jam is captured on the link thread from `welcome` so a cut right after comes back to the same Jam. Close codes 4001/4003/4004/4009/4012 end the Jam; others (4000, 4008…) count as a cut.
- `FromLink`: `Up`, `Down`, `Text(text, local_ms)`, `Over(Why)`.

## Clock (`clock.rs`)

`FIRST` = 9 pings when the link opens, then `AGAIN` = 4 every `EVERY` = 120 s while something plays or loads, `GAP` = 130 ms apart. Keep at most `KEEP` = 12 trips (older than 400 s dropped when enough newer). Trust after `ENOUGH` = 3. Offset = median of the quickest half (by round trip) of `server - (sent + back)/2`. Trips with rtt outside 0..20 s are ignored. The ping time is written by the link at the moment it sends (`Out::Ping`).

## `Sync` (pure logic, every call is given the time)

- Inputs: `on_up`, `on_down`, `on_text`, `on_refused`, `tick(now, report)`, and the player's `ready`, `cannot`, `fetched`, `ended`. Outputs: `take_out` (messages), `take_actions` (`Action::Load`, `Preload`, `Play { item, pos, at }`, `Pause`, `Seek`, `Rate`, `Stop`), `take_events` (`Event::Link`, `Joined`, `People`, `Queue`, `Rules`, `Now`, `Refused(why, cmd)`, `Over(Why)`).
- `Caps { rate }`: the engine can change speed (`Cmd::Speed`), so the app passes `rate: true`.
- New `play` state: a different song → `Load` at its `pos` (silent); a song this version cannot read → `Stop` and `cannot`. Paused/loading → `Pause`.
- Start: once ready and phase `playing`, `Play` at the server moment `at` converted to local time; if that moment is less than 60 ms ahead or past, at `now + CATCH_UP` (250 ms) at the position it will then be. The learned `start_lag` is taken off.
- Staying together: after `SETTLE` = 700 ms, the median of `SAMPLES` = 9 drift reports (`report.pos - target`). With rate control: under `GOOD` = 12 ms nothing (under 4 ms once rate ≠ 1), else rate `1 - clamp(d/5, ±MAX_RATE)` (0.008, about a seventh of a semitone), rounded to 1/2000 — the gap closes in about 5 s; over `JUMP` = 250 ms a seek. Without rate control: under `LEAVE` = 80 ms nothing, above a seek.
- Seeks are at least 3 s apart; a seek within 20 s of the last doubles the gap (max 60 s). `start_lag` and `seek_lag` are learned from the first measure after a start/seek (`-0.7 × d`, clamped -0.1..0.5 / -0.1..0.8).
- Near the end (≤ 0.3 s left) no correction. A player that stopped by itself for > 2 s is started again.
- `preload`: once the current song is ready (or failed), the next queue item is fetched ahead (`Preload`), once.
- `ended(id)`: sent once per song.
- Commands from the window (`Sync::cmd(proto::Cmd)`) carry `cur` (the song the person saw) so two people pressing Next skip one song.

## Bridge (`bridge.rs`)

- `song(t)`: what is told to the others: title/artist (150 chars), album (120), `dur`, `yt` only if `good_yt` (11 chars of `[A-Za-z0-9_-]`), `sc` only if `good_sc` (`https://soundcloud.com/<who>/<song>[/s-<secret>]`, lowercase slugs, not `sets`). Never a path or a cover address. None for a file without an artist.
- `track(item, lib)`: `yt:<id>` / `sc:<url>` keys; the person's own library entry is used only if it really has that source. A song with neither is matched to a local file (same title, artist, length within 1 s) or gets key `jam:<item id>` (`ONLY_NAMED`, `only_named`). Item ids start again at `s1` in every Jam, so `put` always writes over such a key, and nothing keeps it: no heart, no Like, Download or "Add to playlist" in its menu, and `App::jam_only` refuses them elsewhere.
- Named-only songs are searched on YouTube Music (`yt::find_match`) and accepted only by `safe`: both lengths known and within 3 s, valid id, `score ≥ 0.85`. Otherwise `cannot`.

## Window side (`ui/jam.rs`)

- Starting: a name is asked (setting `jam_name`, "" → Guest), then `Session::start(None, …)`. Joining: the link is asked/confirmed. Leaving gives back the person's own queue where it was (`jam_saved` keeps it as in `queue.json`, with the order before Shuffle).
- While in a Jam every play/skip/queue action goes to the Jam (`jam_cmd`, `jam_add`, `jam_play_list`, `jam_seek`, `jam_go`, `jam_toggle`).
- `jam_pump` runs on wake-ups from the link and the timer (at least every 100 ms while playing). Refusals are shown: host-only, queue full (200 songs), too fast, reconnecting, a song without artist.
- `jam_do` maps actions: `Play`/`Seek` → `Cmd::PlayAt(pos, instant)`; `Pause` → pause (and seek if > 0.3 s off); `Rate` → `Cmd::Speed`; `Stop` → nothing playing.
- `jam_load`: reuses a sound fetched ahead, else a local file, else `yt::fetch` on a thread (named songs first matched safely). yt-dlp missing → tools dialog and `cannot`.
- Panel actions (`jam_act`): `start`, `join`, `again`, `dismiss`, `cancel`/`leave`, `end`, `name`, `copy` (link to clipboard), `discord`, host rules `host_only`, `preview`, `locked`; person menu (make host, remove).
- Covers of songs this PC did not know come from Apple's public search or the video thumbnail; no address ever comes from the others.
- The cache only trims during a Jam (no "heard once" deletion). Lyrics are not fetched ahead in a Jam.
