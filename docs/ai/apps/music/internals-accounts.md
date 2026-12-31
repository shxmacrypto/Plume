# music: accounts of other services, and the files they give

Read this when you change the page "Accounts" (Spotify, ListenBrainz, the files of the other services), the sign-in, what a refresh adds, how the songs brought are found on YouTube Music, or what is sent to ListenBrainz.

Files: `src/accounts/` (no window in it) and `src/ui/accounts.rs` (page, answers of the threads, everything that touches the library). Imports by link are another thing: [internals-import.md](internals-import.md).

| File | What |
|---|---|
| `mod.rs` | `Song`, `List`, `Saved` (album or artist), `Heard`, `Brought` (all of a file), `Job { step, at }` (where a refresh is), `Plan`, `Got` (a piece given to the window); limits: 100,000 songs, 5,000 lists of 20,000, texts of 300 characters |
| `web.rs` | one question: `ask` (status, `Retry-After` obeyed when 90 s or less, else `Fail::Quota`), `Answer::json` (`Content-Type` checked: a "are you a person?" page is not an answer), 16 MiB at most, `host` (test addresses) |
| `oauth.rs` | the sign-in in the person's browser (PKCE), the answer taken at 127.0.0.1 |
| `spotify.rs`, `listenbrainz.rs` | the two services with a lawful live connection |
| `files.rs`, `archive.rs`, `export.rs`, `table.rs`, `xml.rs` | what a file is (never by its name alone), ZIP read in memory, JSON exports, CSV and Deezer's workbook, iTunes library |
| `take.rs` | puts what was brought into the library, forgets an account |
| `find.rs` | looks for the songs on YouTube Music, four at a time |
| `store.rs` | `accounts.json` ([data.md](data.md)) |

## Which services, and why

| Service | Way | Reason |
|---|---|---|
| Spotify | Web API, OAuth with PKCE, with the **person's own** Client ID | an app in development mode serves five people and its owner needs Premium: one id for everybody is impossible. `SPOTIFY_CLIENT_ID` is empty on purpose (with a value, the guide disappears) |
| ListenBrainz | open API, by name; own token for private playlists and to send | |
| Apple Music, Deezer, TIDAL, YouTube Music, SoundCloud, Amazon Music, Qobuz | a card with an honest sentence and the way that works: link, own export, or a table from a transfer service | no lawful live connection for a free desktop app. No dead "Connect" button |

Never: the id of another program, a page read while signed in, a password typed in Plume, sound taken from the service.

## Sign-in at Spotify

1. `Door::open` listens on `127.0.0.1:8888` (the address the guide gives, `REDIRECT`), or on a free port when 8888 is taken: Spotify accepts any port of a loopback address.
2. The browser opens `/authorize` with `code_challenge` (S256) and a random `state`. Scopes only to read: `SCOPE`.
3. `Door::wait`: an answer with another `state` gets a 400 page and the wait goes on; the right one gets a clear page and the door closes. 5 minutes at most (`Fail::Late`), "Cancel" at any time.
4. The code is exchanged with the verifier; the refresh token is sealed with DPAPI in `accounts.json`, the access token only lives in memory. Spotify may give a new refresh token at each renewal: it replaces the old one (`Keep`).
5. `invalid_grant` (180 days, or taken back at Spotify): `Fail::Again`, card "Connect again"; the songs and what was already read stay.

`App.accounts.turn` numbers each connection: an answer of a cancelled or disconnected one is dropped.

## A refresh (`acc_refresh` → `acc_got` → `acc_end`)

- Steps 0 liked songs, 1 playlists, 2 saved albums, 3 followed artists. Each piece goes to the window as `Got` and `Account.job` moves on: a cut, a stop or a closed app goes on from there.
- Only adds. `Account.seen` holds the liked songs already brought and `KeptList` what each playlist gave: what the person removed or unliked here does not come back, and their order stays. Once everything was read (`whole`), a refresh stops at the first page it knows; a playlist whose stamp has not moved is not read.
- When: on click; at launch (4 s after) for a cut job, or once a day when "Refresh once a day" is on (`daily`, more than 20 h since the last try). A network failure is tried again after 2 minutes. `not_before`: the service asked to wait. "Stop" (`stopped`) waits for "Continue".
- Playlists made by Spotify itself answer 403/404 to apps: counted (`Got::Closed`) and said.
- `acc_saved` writes `accounts.json` only when the library is not dirty: the accounts never say a song is here before it is on the disk.

## Songs not found yet

- A song enters at once with the key `in:<fnv64 of title and first artist>` (`take::PASSING`), without a sound, in its place in the liked songs and playlists. A song the library already has (same title and first artist, a file included) is used as it is.
- `find::order`: songs about to play, then the first 15 of each list, then the rest. `find::Work` has four hands and stops after 3 errors in a row; the page's "Pause" sets `Disk.paused`.
- Answers are gathered and put in the library after 2 s for the first three batches, then every 15 s (`acc_flush`): `Library::found` gives the real key, then `Store::moved`, `App::keys_moved`.
- Played before its turn: `acc_play` looks for that one song and plays it; `acc_ahead` does the same for the next in the queue. `startable` skips songs known not to be found.
- Not found: `Want { tries, last }`, looked for again after 1, 3, 7, 14, 30 days; listed on the page with "Search" (three near answers, `acc_near`) and "Remove".

## Files

- `files::read` accepts several files or a folder; ZIP files inside a ZIP are read one level down. A ZIP is never unpacked on the disk: names are only read, sizes are checked before and during (`MAX_ENTRY` 160 MiB, `MAX_ALL` 768 MiB, 50,000 entries).
- `xml.rs` knows no entity but the five of XML and numbers, and follows no document type.
- Tables: columns recognised by their names in the languages we know, then by what they hold.
- Nothing enters before "Import" on the preview: liked songs, playlists (one by one), albums, artists, listening history (`History::bring`, unticked by default).
- M3U files dropped here go to `m3u.rs`.

## Sent to ListenBrainz

Off until the person switches it on, and only possible with their token. A song heard for half its length or 4 minutes: title, artist, album, length, when. Kept while the network is away (1,000 at most), sent again later. One question a second at most.

## Tests

Unit tests in each file use a local server (`web::tests::serve`). For the window: `PLUME_MUSIC_SPOTIFY_ACCOUNTS`, `PLUME_MUSIC_SPOTIFY_API`, `PLUME_MUSIC_LISTENBRAINZ`, `PLUME_MUSIC_SIGN_LIMIT`, and the socket command `accounts` ([interfaces.md](interfaces.md)). A test build without these variables asks a closed port, never the real services; browser pages are noted, not opened.
