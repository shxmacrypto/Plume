# music: the Plume account

Read this when you change the page of the first start, Settings > Plume account, when the library is sent and brought, or what is kept of the account on this PC. (Spotify and ListenBrainz: [internals-accounts.md](internals-accounts.md).)

The records, the merging and the calls are in [`crates/plume-account`](../../crates/plume-account/README.md); the server and the protocol in `services/account`.

| File | What |
|---|---|
| `src/account/mod.rs` | `server()` (the address built in), `Kept` (`account\account.json`), `Door` (the client, one question at a time), `exchange` |
| `src/account/tie.rs` | `view` (the library as the account sees it), `apply` (changes into the library), `heard` / `lines` (listening history), `empty` (signing out with the music removed) |
| `src/ui/account.rs` | `Me` (state), the two pages, the sign in the sidebar, when an exchange is made |

## Hidden without a server

`PLUME_ACCOUNT_URL` and `PLUME_ACCOUNT_KEY` are read **when the program is built** (`option_env!`). Without both, `server()` is `None`: no page, no row, no sign, no thread, no request. The key is the publishable one (`sb_publishable_…`); any other is refused. A test build never knows them: it reads `PLUME_ACCOUNT_TEST_URL` (127.0.0.1 only) and `PLUME_ACCOUNT_TEST_KEY`.

## The page of the first start

- Shows once, until one of its two buttons was chosen (`Kept.asked`): Google, "Go on without an account", the same size. Google is the only sign-in (the owner dropped Apple on 2026-12-30). Its button shows only if the project says it is on (`Kept.offers`, public settings of the project: the only request made with nobody signed in).
- Comes with the first image when the offers are known, else within 4 s, and only when nothing was touched, nothing plays, and the app was not started for a song or a Jam (`me_free`, `me_skip`). Otherwise at the next start.

## Signing in

The same small server as Spotify's (`accounts::oauth::Door::open_any`, a free port of 127.0.0.1): the person's browser opens the project's page with a PKCE challenge, the answer comes to this PC with a number of ours (`state` in the return address), the port closes. Tokens are sealed by Windows (`link::store::seal`). Another person's account than the one this library was with: `Ask::Other`, and nothing is sent before the answer (`account::OTHER` also stops an exchange after a restart).

## When an exchange is made (`me_tick`)

- 4 s after the start; 3 s after the last change of `library.json` and 15 s at most after the first; every 5 minutes "is there something new?" (one small question, `LOOK`; tests: `PLUME_ACCOUNT_TEST_EVERY`, seconds) while the window is seen or music plays, never when it is hidden and silent; when the window comes back in front.
- `tie::stamp` says whether something the account knows moved: a song played or a loudness found does not make an exchange.
- Failures wait 30 s, then twice as long each time, an hour at the most. What is still to be sent is in the library itself.
- The view is taken on the window's thread, all the rest is on a thread. If the library moved meanwhile, nothing is applied and the exchange is made again.
- An exchange that takes 25 songs or playlists away (`Done::removes`, `MANY`), and a first sign-in, copy `library.json` to `account\library before <time>.json` first; the last five copies stay.
- Order on the disk: `library.json` with `Library.synced`, then `account\music.bin`.

## What goes, what stays

Goes: songs added, liked, in playlists (title, artist, album, length, video or SoundCloud address, public cover address, date), playlists with their order and rules, and, only when switched on, what was listened to. Never: settings, file paths, sound, the other accounts. A file is named by its tags; on another device it is played from YouTube Music when found (`Track.away`).

## Tests

`cargo test -p plume-music account`; window: `PLUME_ACCOUNT_TEST_URL` with the false server, socket command `account` (`do`: `open`, `sync`, `google`, `without`, `cancel`, `history`, `others`, `out`, `out_keep`, `out_remove`, `delete`, `delete_yes`, `join`, `replace`, `no`), which answers with the state, the addresses a browser would have opened and the library as the account sees it.
