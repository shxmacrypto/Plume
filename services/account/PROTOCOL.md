# The Plume account: protocol, version 1

One person, one Plume account, for every Plume app. Signing in is done by Supabase Auth with Google; an app keeps
its data as small **batches of changes** in the person's own rows. Nothing in Plume needs an account.

`{url}` is the address of the project, `{key}` its publishable key (`sb_publishable_...`, made to be public). Both are fixed when
an app is built or a page is published. **Empty = the account is hidden everywhere and nothing is ever asked of a server.**

Reference: `client/plume-library.mjs` (batches, merge, clock, names, order keys; no dependency). Test vectors: `test/vectors.json`.

## 1. Signing in (OAuth with PKCE)

1. The button: `GET {url}/auth/v1/settings`, header `apikey: {key}` → `external.google` (true/false).
   Read it once when the sign-in page is shown, keep it a day. Google is off: no button.
2. `verifier` = 32 random bytes in base64url without `=` (43 characters). `challenge` = base64url(SHA-256(the verifier's ASCII)).
   `state` = 16 random bytes in base64url. Keep verifier and state on this device (web: `sessionStorage`), ten minutes at most.
3. Open, in the person's own browser (web: `location.assign`):
   `{url}/auth/v1/authorize?provider=google&redirect_to=<R>&code_challenge=<challenge>&code_challenge_method=s256&prompt=select_account`
   Every value is percent-encoded.
   - web: `R` = `https://<the site>/musique?plume=<state>`.
   - PC: `R` = `http://127.0.0.1:<port>/callback?state=<state>`, a door open only while waiting.
   The state goes in `R`: a parameter named `state` on this address belongs to Supabase and is dropped.
4. The browser comes back to `R` with `code=<...>` added, or with `error`, `error_code`, `error_description` (in the query or after `#`).
   Compare the state first, forget it, then clean the address bar (`history.replaceState`). `error=access_denied`: the person said no, show nothing alarming.
5. `POST {url}/auth/v1/token?grant_type=pkce`, headers `apikey: {key}`, `Content-Type: application/json`,
   body `{"auth_code": "<code>", "code_verifier": "<verifier>"}` →
   `{access_token, refresh_token, expires_in, expires_at, user: {id, email, user_metadata: {full_name?, name?}, identities: [...]}}`.
   Keep the two tokens, the end time, `user.id`, `user.email`, a first name if there is one. Not the picture.
6. `plume_hello` (section 3) with the name of the device.

**Every later call**: headers `apikey: {key}` and `Authorization: Bearer <access_token>`.
**Refresh**, only when something is about to be sent and less than 60 s are left: `POST {url}/auth/v1/token?grant_type=refresh_token`, body
`{"refresh_token": "<...>"}` → the same answer. A refresh token serves ONCE: write the new one down before using it, and never refresh from two places at the
same time (web: inside `navigator.locks.request("plume-account", ...)`, and read the stored tokens again once inside). HTTP 400/401/403 with an `error_code`
such as `refresh_token_not_found`, `session_not_found`, `refresh_token_already_used`, `user_banned`: signed out, ask to sign in again and **remove nothing** from the library.
No network, 429 or 5xx: keep the tokens, try later.

**Sign out here**: `POST {url}/auth/v1/logout?scope=local` (204). **Everywhere else**: `?scope=others`. **Everywhere**: `?scope=global`. Then forget the tokens.
Signed out here, the person chooses: keep the songs on this device (default) or remove them.

**Delete the account and everything in it**: `POST {url}/functions/v1/delete-account` (signed in), body `{"confirm":"delete"}` → 200 `{"deleted":true}`.

## 2. What is stored

A **record** is `{k: kind, n: name, f: {field: [stamp, value], ...}}`: one song, one playlist, one place in a playlist. Values: null, true, false, whole
numbers (up to 2^53 - 1), texts (well formed), lists of these (4 deep). Never a decimal number, never an object. Kinds and fields: `[a-z][a-z0-9]{0,15}`. A name: 1 to 2,000 characters (UTF-16 units).

**Merge**: field by field the greater stamp wins; equal stamps, the greater value (null < false < true < numbers < texts by their UTF-8 bytes < lists,
item by item then the shorter first). The order in which things arrive never matters, and taking the same thing twice changes nothing.
Unknown kinds and fields are kept and sent on as they are: they are those of a later version.

**Stamp** = `max(last + 1, floor(milliseconds since 1970 / 16))`; `last` = the greatest stamp made or seen here, kept with the data. A wrong clock cannot make time go back.

**A batch** = the byte `1`, then the raw deflate of the UTF-8 text `{"v":1,"t":[[kind, names, fields], ...]}`, songs first, then lists, then items, then the rest:
- `names`: list of names. For `item`: `[lists, songs, copies]`, three columns; a list or song is a number (its place in this batch's `list` / `song` names) or its name as text.
- `fields`: `{field: [where, stamps, column]}`. `where` = 0 (every record has it) or their places, as differences. `stamps` = differences (the first from 0).
- `column` = `[0, values]`, or `[1, differences]` when all are whole numbers, or `[2, [column, column...]]` when all are lists of one length.

Limits: 512 KiB packed (else cut the records in several), 24 MiB unpacked, 100,000 records. A batch that is not right is refused whole. If its first byte is not `1`
or `sealed` is true, it is of a later version: skip it, say "update Plume", and never pack (below).

Measured on 28,000 real titles: a song costs about 50 bytes, a place in a playlist about 6.

## 3. Calls (`POST {url}/rest/v1/rpc/<name>`, JSON)

| Name | Body | Answer |
|---|---|---|
| `plume_hello` | `{"label": "Chrome, Windows", "kind": "web"}` (60 characters at most, no control character; `pc`, `phone`, `web`) | `{"device": id}`; after a sign-in, then once a day |
| `plume_devices` | `{}` | `[{id, label, kind, made, used, here}]` (days; `label` may be empty) |
| `plume_sign_out` | `{"device": id}` | `{"ended": true}`; `false`: it lost the data at once, its session ends at the next clean-up |
| `plume_read` | `{"app": "music", "since": 41}` | `{"seq": 57, "next": null, "parts": [[seq, part, low, base64, sealed], ...], "rows": 9, "first": [40, 51200], "rest": 3100}` |
| `plume_push` | `{"app": "music", "body": base64}` | `{"was": 57, "seq": 58}` |
| `plume_pack` | `{"app": "music", "low": 0, "high": 58, "bodies": [base64, ...]}` (64 at most) | `{"packed": true}` or false |
| `plume_usage` | `{}` | `{"max": 4194304, "apps": {"music": 54321}}` |

**Reading**: `since` = the number everything up to which was merged here (0 at first). While `next` is not null, ask again with the same `since` and
`"after_seq": next[0], "after_part": next[1]`. Merge all parts, write the result down, and only then keep `seq` as the new `since`. A part may hold older things too (it was packed): merging them again is harmless.
**Pushing**: read first, then one batch with the records that changed (only the fields that changed is enough). If `was` = your `since`, `since` becomes `seq`; else read again (your own batch comes back, harmless).
**Packing**, after a push, when `rows` > 24 or `rest` > 20,000 + half of `first[1]`: if `rest` > half of `first[1]` pack everything (`low` 0, all you hold); else read again with
`since` = `first[0]`, merge only that, `low` = `first[0]`. `high` = the `seq` up to which YOU merged everything. `false`: another device was faster, do nothing.

**Errors**: `{"code": "...", "message": "..."}`. `PT401` signed out (also HTTP 401: refresh once, then ask to sign in). `PT409` too many batches: pack everything, then push again.
`PT413` the account is full: say so, keep everything here. `PT507` the server is full: the same as being down. 429, 5xx, no network: wait 30 s, then double, one hour at most.

**When**: at the start, when the window or tab comes to the front (once a minute at most), 3 s after the last change made here (15 s at most after the first), every 5 minutes while it is in use.
Nothing when it is hidden or at rest, nothing at all when signed out.

## 4. The records of "music"

| k | n | fields |
|---|---|---|
| `song` | the song's name, below | `i` [title, artist, album, milliseconds, year, track number, explicit 0/1] · `y` YouTube id, only for `m:` songs, once found · `c` cover (https, 600 characters at most), never for `y:` songs · `l` liked, true/false · `a` added on, seconds · `f<tag>` true: a file of it is on the device `<tag>` |
| `list` | 16 random hex | `n` name · `d` description · `c` cover (https) · `u` the link it came from · `a` made, seconds · `p` pinned · `o` order key among the playlists · `x` true: deleted · `s` rules of a smart playlist, or absent |
| `item` | `<list>\n<song's name>\n<copy: 0, 1, 2...>` | `o` order key in the playlist · `x` true: taken out |
| `plays` | `<tag>\n<day, UTC, yyyymmdd>\n<part: 0, 1...>` | `p` list of [started (seconds), seconds heard, song's name, title, artist]; only if the person switched the history on; 150 a part; written only by the device `<tag>`. Switched off: `p` = null on this device's records |

`<tag>`: 8 random hex kept by the installation for good, also after a sign-out.
**Name of a song**: `y:<11 character video id>`; `s:<SoundCloud page address>`; a file, or a song brought by its title and not found yet: `m:<title>\u001f<artist>\u001f<album>`, each folded:
NFC, small letters, every run of the characters U+0000-0020, 007F-00A0, 1680, 2000-200A, 2028, 2029, 202F, 205F, 3000 made one space, none at the ends, 200 code points at most.
It is made once: tags changed later go in `i`, the name stays. Never in a record: a path, a file name, a token, a sound, a setting of the PC.
**Cover of a `y:` song**: what the device finds, else `https://i.ytimg.com/vi/<id>/hqdefault.jpg`.
**In the library**: `l` is true, or one `f...` is true, or it is in a living playlist. A song used by a playlist always has its record with `i`.
**`m:` with `y`**: it is that video. The first device that finds the song writes `y`; the others play it without looking. `m:` with `y` = A and the song `y:A` are ONE song for the person:
liked if one is; like: write on the one that lives (the `m:` first); unlike: `l` false on both. A device that has the file plays its file.
**Taken out of the library** by the person: `l` false and every `f...` false; each `item` of it `x` true.
**Playlist**: its living items (`x` not true) sorted by `o` (ASCII), then by the item's name. The same song twice: copy 0 and copy 1. Put again after it was taken out: the same item, `x` false, a new `o`.
A deleted playlist's items stay as they are (undo = `x` false). Playlists: by `o`, then by `n`; one without `o` comes last.
**Order keys**: texts of 0-9 A-Z a-z, never ending with 0, 100 characters at most (past that, new keys for the whole playlist). Between two: `between(a, b)`; at the end or for several songs: `run(a, b, n)`.
Moving a song writes one `o`, its own. Two neighbours with the same key: give the second a new one. Any other way to make keys is fine, only the order counts.
**Smart** `s` = `[any 0/1, songs at most, "first", [["field", other 0/1, "value"], ...]]`, as `Smart` of `apps/music/src/smart.rs`; no items: each device fills it by itself.
**Info** `i` is written when the record is made and when the person edits it. Not when a search answers another spelling.

## 5. First sign-in with songs on both sides

Read everything first. Then, for each song and playlist here, what the account does not say is added (liked here and not there: `l` true). "Not liked" or absent here is not a removal: it writes nothing.
A playlist here with the same link `u`, or the same folded name, as a living one of the account is that one: its songs that are missing there are added at the end. Else it is a new `list`.
Then apply the account's library here. Nothing is removed on either side. Keep a copy of the library as it was.
Afterwards a removal is only what the person did here since the last sync, never "it is not here". If the local library was lost or an older copy came back: do as at a first sign-in.
Another person signs in on the same device: ask whether the songs here go into that account; never by itself.

## 6. What to tell people

It is **not end to end encrypted**. The titles, playlists and likes are stored on a server run for Plume by Supabase; who runs the server could read them. Never write "we cannot read it".
Kept: an identifier, the e-mail address and the name Google gives at sign-in, the names of the devices and the days they came, the library. Supabase also keeps the address of the
profile picture that Google sends; Plume does not use it. Not kept: passwords, sound, files, paths, settings of the PC; the listening history only if it is switched on.
An account no device used for 24 months is deleted.

## Added
- `f00000000` (17:40, 2026-12-29): the flag of no device in particular. Written by a device that signs in to a new account with a song it only knew from another device's file, so that it is not lost. Read as any other `f<tag>`; nothing to do on the web page.
- A device shows a song marked by its own flag too when the file is not there any more.
