# music: Discord Rich Presence

Read this when you change what Plume Music shows on the person's Discord profile ("Listening to …", the "Join the Jam" button) or the local Discord IPC.

Files: `src/jam/discord.rs` (`Presence`, `Activity`, IPC), `src/ui/jam.rs` (`App::update_presence`). Setting `discord` (stored in settings.json under the name `discord_presence`, default **true**; comment: under the old name every file said "off" from a time no build could show anything).

## What is sent, and where

- Only to the Discord desktop app on this PC, through its named pipe `\\.\pipe\discord-ipc-0` … `-9` (`PIPE`). Plume Music sends nothing to the internet itself; Discord fetches the cover from the address it is given.
- The pipe is opened with `security_qos_flags(0)` (anonymous impersonation level): whoever owns that pipe cannot act in the person's name.
- Application id `APP_ID` (compile-time `PLUME_MUSIC_DISCORD_APP_ID` or the built-in public id; must be 15–22 digits, `good_id`). `Presence::available()` is false without a valid id (the setting is then hidden).
- When `discord` is off, `presence` is dropped: the thread ends, the pipe closes, Discord removes the activity. The pipe is not even looked for.

## Activity (`activity`)

- `type: 2` (Listening), `details` = title, `state` = artist (each cleaned by `jam::proto::clean`, 120 chars, padded with a blank Braille char to Discord's 2-char minimum, `field`).
- Assets: the song's cover only if it is `https://`, ≤ 256 chars, no whitespace (large image, album as text), with Plume Music's logo `LOGO` small; otherwise the logo large.
- `timestamps { start, end }` while playing (from position and length; nothing when paused: `App::update_presence` sends `None` when not playing).
- Buttons (max two, shown to others): "Join the Jam" with the Jam's https link when in a Jam that is not locked (`parse_link` must accept it; test builds also accept `http://127.0.0.1:`), and "Listen on Plume Music" → `PAGE` (the app's page on the website). Labels translated, max 32 chars, English fallback.

## IPC protocol

- Frame: `op u32 LE`, `len u32 LE`, JSON body; `MAX_FRAME` = 64 KiB. Handshake op 0 `{v:1, client_id}`, expects `evt: READY`. `SET_ACTIVITY` with `pid` and a nonce, op 1. Pings (op 3) are answered with op 4; op 2 = closed.
- Thread `discord`: keeps the wanted activity; sends at most every `EVERY` = 4 s (Discord allows 5 changes per 20 s); Discord not found → retry after `RETRY` = 20 s.
- `same()`: an activity equal except times within 2 s is not resent (comment: the window reports four times a second with whole seconds; resending used Discord's whole allowance).

## Tests

- A window driven by a test (`PLUME_MUSIC_TEST_PORT`) never talks to the real Discord; a test-hook build may use `PLUME_MUSIC_DISCORD_PIPE` (a pipe name that must not contain `discord-ipc`, `start_on`).
- Unit tests in `discord.rs`: frames, activity fields, buttons.
