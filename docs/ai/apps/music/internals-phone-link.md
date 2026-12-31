# music: phone link (Plume Music on the person's own phone)

Read this when you change the phone link: pairing by QR code, proofs, the relay rooms, the direct WebRTC session or the sealed relay path, what a phone may ask, `link.json`, Settings > Phone or the tray icon that keeps serving the phone.

**Status: set aside by its owner.** The code works (pairing, direct and relayed sessions, song transfer), but the feature is not promoted and not under active work. It is off by default (Settings > Phone). Keep it compiling and its tests passing; do not extend it without the owner asking.

Files: `src/link/mod.rs` (`Service`, `start`, thread `link`, `AppSource`), `src/link/store.rs` (`link.json`), `src/link/proof.rs` (random, HMAC, fingerprints, base64url), `src/link/gate.rs` (first messages, strikes, QR code), `src/link/relay.rs` (WebSocket to a relay room), `src/link/seal.rs` (AES-256-GCM relay frames), `src/link/rtc.rs` (str0m session), `src/link/serve.rs` (requests and limits), `src/ui/phone.rs` (Settings > Phone, QR code), `src/ui/phone_tray.rs` (tray icon). Relay server: `jam-server/src/link.js` ([internals-jam-server.md](internals-jam-server.md)). The protocol document (LINK-PROTOCOL) and the phone's side (the website's music link script) are in the website project, outside this repository. Not established: those two files were not read for this document.

## Overview

1. The PC holds a **home room** at the relay (`/link/pc`, kind `home`, room 16 random bytes hex, token 32 random bytes hex). The relay only passes the first messages (hello, challenge, offer, answer).
2. **Pairing:** Settings > Phone > QR code (`Service::pair`). `Gate::new_pair` makes a pairing room (16 random bytes) and secret (32 bytes), valid `PAIR_TIME` = 5 min and once. QR content: `<PHONE_APP>#link=1.<room>.<base64url secret>` (in the URL fragment, never sent to a server). The code is shown only once the PC is in that room (`FromRelay::Up`). The phone proves the pairing key (`pair_key` = HMAC(secret, "plume-link 1 pair key")); the PC shows "Link this phone?" with the phone's name; on Yes, `Store::add` makes the phone id (16 bytes) and key (32 bytes) and sends them inside the encrypted channel (`ToSession::Paired { id, key, home }`).
3. **Later sessions:** the phone joins the home room with its id; `hello { v:1, who, np, tunnel? }` → PC `challenge { nc, tunnel:1 }` → phone `offer { sdp, mac }` with `mac = HMAC(key, offer_text(room, who, np, nc, fp_offer))` → PC answers `answer { sdp, mac }` signed over **both** DTLS fingerprints (`answer_text`). A relay that swaps a description is caught. A description must carry exactly one `a=fingerprint:sha-256` (`proof::fingerprint`), ≤ `MAX_SDP` = 12 KiB.
4. **Direct path:** WebRTC data channel over UDP/DTLS (str0m with `wincrypto`), public address learned by STUN at `STUN` = `stun.cloudflare.com:3478` (tests stay on 127.0.0.1). No direct path within `NO_LINK` = 25 s → the phone may ask the relay path.
5. **Relay path (protocol 1.1):** `tunnel { mac }` with `mac = HMAC(key, tunnel_text(room, who, np, nc))`; then every message is a sealed frame `~<base64url AES-256-GCM>` through the relay WebSockets. Keys: `ks = HMAC(key, "plume-link 1.1 seal\n…np\nnc")`, one key per direction (`"pc to phone"`, `"phone to pc"`), nonce = direction byte + 64-bit counter starting at 0, AAD `plume-link 1.1 <room>`. A changed, replayed, dropped or reordered frame fails (`Broken::Tag`) and ends the session; that counts as a wrong proof (`gate.strike`). Tunnel chunks `TUNNEL_CHUNK` = 11 KiB, window `TUNNEL_WINDOW` = 16 unacknowledged chunks; `NO_LINK_TUNNEL` = 40 s.

## Gate (`gate.rs`)

- Wrong proofs are counted per source address as the relay reports it (never per phone, so nobody can lock someone else out): `MAX_WRONG` = 5 in a row lock that address for `LOCK` = 10 min. A right proof clears it. Strike table trimmed past 10,000 addresses.
- A pending hello is forgotten after 60 s; the offer must come from the same address.
- Refusals: `version`, `locked`, `wrong`, `expired` (QR code over), `unknown` (removed phone; not counted), `busy` (no randomness).
- One phone session at a time: a newly proved phone ends the previous session.

## What a phone may ask (`serve.rs`)

Only `hello { v:1, types }`, `pair { name }` (pairing sessions only), `library { id, page }`, `song { id, song, from }`, `cover { id, song }`, `cancel { id }`, `bye`. The phone never names a path, runs nothing, changes nothing.

- Song ids: `yt:<11-char id>` or `lib:<16 hex>` = first 8 bytes of HMAC(salt, library key) (`song_id`; the salt is per PC, DPAPI-protected). A `yt:` id the library does not know is fetched as a new song.
- Limits per phone: request bucket 40 then 10/s (more than 200 refusals closes), text ≤ `MAX_TEXT` = 4096, `LIBRARY_PER_MINUTE` = 20, `NEW_PER_HOUR` = 60 songs the PC does not have yet, `SONGS_AT_ONCE` = 2, `COVERS_AT_ONCE` = 4, `MAX_SONG` = 100 MiB, `MAX_PICTURE` = 4 MiB.
- Library pages (`library_pages`): about `PAGE_BYTES` = 40 KiB of JSON each; songs (id, title, artist, album ≤ 200 chars, dur, https cover ≤ 600 chars, liked, `art` = has a file cover), then lists ("liked" and playlists) in parts of `LIST_PART` = 1500 ids; `rev` = a hash of the content.
- A song (`prepare_song`): the local file, or the app's own `yt::fetch` into the cache (waits up to 600 s). If the phone plays its type it goes as is; YouTube's fragmented M4A is remuxed to a plain M4A by FFmpeg when available (`-c:a copy -movflags +faststart`); other types are converted to AAC 192 kb/s M4A if the phone plays `audio/mp4`. Copies in `<cache>\phone\<fnv>.m4a`, the 6 newest kept (`trim_work`). Sent with size and SHA-256, in binary chunks: `[id u32][offset hi u32][offset lo u32][bytes]`, `CHUNK` = 16 KiB, at most `QUEUED` = 512 KiB queued. `from` resumes at an offset.
- A cover: only the picture embedded in a local file (PNG, JPEG, WebP by magic).
- FFmpeg is never downloaded from here (`Source::ffmpeg`).

## `link.json` (`store.rs`, `<data_dir>\link.json`)

`{ on, keep, home, token, salt, phones: [{ id, name, key, added, last }] }`. `token`, `salt` and each phone `key` are DPAPI-protected (`CryptProtectData`, description "Plume Music phone link") and base64url. A secret that cannot be read back is dropped (a new home room is made; such phones are forgotten). Damaged file set aside / held file never written (`library::read_state`). Written `.tmp` + rename. The switches `on` and `keep` belong to the window: `set_on` / `set_keep` write them with `Store::save_switches`; every other save (`Store::save`, from the link thread's own copy) keeps the values the file has.

## Window side

- `phone_tick` (first tick): starts the service if `link.json` says `on`. Toggle `phone` (`set_on`), `phone_keep` (`set_keep`), `phone_qr`, `phone_qr_close`, `phone_yes` / `phone_no`, `phone_remove` (choice by index). The QR code is drawn from `qrcode` modules, error correction M.
- `AppSource::snapshot` asks the window thread for `phone_snapshot()` (songs, playlists, liked) and waits up to 3 s.
- Notes: `Ask(name)` (goes to Settings > Phone, comes forward except in tests, toast "A phone asks to be linked"), `Linked(name)`, `Connected(name)`.
- Status line: `Status::Starting`, `Waiting`, `Offline`, `NoRelay` (relay returned 404: no link rooms), `Connected(name)`; `last_end` "nodirect" / "cap" explains an ended session; `via_relay`.
- PC name shown to the phone: `COMPUTERNAME`, cleaned, 40 chars, else "PC".
- Phone app address `PHONE_APP` (the website's music page; tests `PLUME_MUSIC_PHONE_APP`); relay address = `jam::server()`.

## Tray icon (`phone_tray.rs`)

"Keep serving my phone when I close Plume Music" (`keep`, off by default): when on and the link runs (`KEEP`), the close button hides the window, pauses the music, and adds a notification-area icon (`WM_TRAY` = `WM_APP + 0x3a1`) with menu Open Plume Music (`MENU_OPEN`), Stop serving my phone (`MENU_STOP`), Quit (`MENU_QUIT`). Explorer starting again forgets every icon: `TaskbarCreated` puts it back (`again`), and at each tick up to 30 times while Explorer is not ready (`tick`); without it, the hidden window could not be reached. It is the only place that hides the main window (the mini player minimizes it). Hidden, the window ticks every 2 s instead of 250 ms. `sleep_minutes()` reads (never changes) Windows' sleep-after setting to warn that the PC may sleep. Nothing starts with Windows.
