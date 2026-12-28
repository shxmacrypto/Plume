# apps/drop: who may talk to the PC (code, devices, keys, tickets, limits)
Read this when you change any check of the server: the QR code's secret, letting a device in, its key, the Save tickets, the lock after wrong codes, or the connection limits.

Code: `hub.rs` (`Inner`, `Hub`), `util.rs` (`random_text`, `new_token`, `same_secret`). Module comment of `hub.rs` states the model; this file follows the code.

## Secrets

| Secret | Made by | Size | Where it travels | Stored |
|---|---|---|---|---|
| Code (token) | `util::new_token` = `random_text(22)` | 22 of 62 letters/digits, about 131 bits | after `#` in the QR link (browsers never send the fragment); then header `X-Drop-Token` on every API request | `settings.json` `token`; phone `localStorage` `pd.token` |
| Device id | the page (`randomId`, 16 random bytes as hex) | 32 chars | header `X-Drop-Device` | `devices.json` `id`; phone `pd.dev2` |
| Device key | `random_text(KEY_LEN)` when the person allows a new device | 43 chars, about 256 bits | given once in a `hello`/`poll` answer (`"key"`), then header `X-Drop-Key` | `devices.json` `key`; phone `pd.key` |
| Save ticket | `random_text(32)` per (device, offer) | 32 chars | path `/api/dl/<ticket>` (a link cannot carry headers) | memory only, 1 h since its last bytes, one use; then only the rest of the same file (`Range` past byte 0), from the same address |

`random_text` draws bytes from `getrandom` and keeps only those < 248 (= 4 × 62) to avoid bias; no fallback (panics if the OS generator fails). `same_secret` compares in a time that depends only on the length (empty never matches).

The code survives restarts (phones that scanned once come back); **New code** replaces it (`App::act(Id::NewCode)` → `Hub::set_token`): every phone must scan again. Settings > Security says so.

## Letting a device in

States (`DevState`): `Pending`, `Allowed`, `Refused`, `Revoked`.

1. **Hello** (`Hub::hello` → `Inner::touch`). Unknown id → `Pending`, the window is asked (`HubEvent::Ask`, comes to the front unless `PLUME_DROP_NOACTIVATE`). A device in `devices.json` (`Known`) → `Allowed` at once. Name: control chars removed, 40 chars max, empty → `Device`; a new name is saved for known devices.
2. `retry: true` on a `Refused`/`Revoked` device more than 3 s after the last answer → `Pending` again, asked again.
3. Ask limits (`too_many_asks`): when a hello would ask and `ASKS_MAX` = 16 devices (or `ASKS_PER_ADDRESS` = 4 from the same address) already wait (seen < `PENDING_FOR` 90 s) → 429 `busy`; the page retries in 5 s. Stops someone who has the code from flooding the window with questions.
4. The person answers (`Hub::answer`): Allow → `Allowed`; a device without a key gets a new key, marked `fresh`; it is added to `known` and `devices.json` is saved. Refuse → `Refused`. While a question is shown, only Allow/Refuse and the window buttons react; Esc refuses.
5. Key hand-out (`take_key`): the next `hello` or `poll` answer to that device carries `"key"` once (`fresh` = false). If writing that answer fails, `give_back` sets `fresh` again.
6. Disconnect / Forget (`Hub::revoke`): removed from `known` and `devices.json`; state `Revoked`; its key is cancelled in memory too (`key = None`), and its Save tickets are dropped. Transfers in progress stop: an upload checks `Inner::still_in(id, key at start)` every 200 ms of data (`receive`), a download writes through `Guarded`, which checks the same every 200 ms; the transfer then ends with `ConnectionAborted` (upload: temp file removed, `Failed`). A revoked device's requests prove nothing (`proof` returns `NoKey` whatever key is sent): `hello` and `poll` tell it `revoked`, everything else answers 403. The page then forgets its key; "Ask again" (`hello` with `retry`) makes it `Pending`, and once allowed it gets a **new** key (tests `the_key_is_given_once_and_then_needed`, `disconnect_cancels_the_key_and_what_it_was_doing`).
7. Pending devices not seen for 90 s and others not seen for 1 h (a transfer that runs counts as seen, `goes_on`) are dropped from memory every second (`prune`, from `App::tick`).

## Proof of a request (`Inner::proof`)

Expected key = the device's key in memory, else the one in `known`.

A device in state `Revoked` → `NoKey`, whatever it sends. Otherwise:

| Expected | Sent key | Result |
|---|---|---|
| some | non-empty, equal | `Key` |
| some | non-empty, different | `Wrong` |
| some | empty, device `fresh` (key on its way) | `NoKey` |
| some | empty otherwise | `Wrong` |
| none | empty | `NoKey` |
| none | non-empty | `Wrong` |

`Wrong` → 403 `rekey` and a failure counted: the page drops its id and key and starts as a new device (`startOver`, at most 3 times). `hello` and `poll` accept `NoKey`; upload, text and file need `Key` and `Allowed`. Offers are listed in `poll` only once the device holds its key.

On load, `known` entries whose key is not 43 chars (files from before keys) are dropped and the file rewritten: those devices are asked again (`Hub::new`).

## Wrong codes (`blocked`, `failed`)

Per IP: 30 failures (`MAX_FAILS`) within `FAIL_WINDOW` 10 min → every API request and ticket download answers 429 `busy` until the window passes. Failures: wrong code, wrong key, bad ticket. Each wrong code also sleeps 300 ms. The map is cleared when it holds more than 1000 addresses.

## Connection budget (`Doors`, `admit`, `prove`, `leave`)

Every accepted socket gets a thread. Until it shows the code it is "waiting": at most `WAITING_PER_ADDRESS` = 8 per IP and `WAITING_MAX` = 64 in all; a new connection always gets in by closing the oldest waiting one of its own address, or of the busiest address (`close_now`). Once the code (and key check) passes, `prove` moves it to "proven": at most `PROVEN_MAX` = 64; over that → 503 `busy`. Proven connections are never closed to make room: strangers cannot push the phones out (module comment, tests `idle_connections_do_not_lock_out_the_phone`, `strangers_make_room_for_a_new_connection`). The request head must arrive within 10 s in total (`Timed`), so a byte-at-a-time sender is cut (`a_head_sent_a_byte_at_a_time_is_cut_off`).

## What stays exposed (module comment of `hub.rs`)

The page is plain HTTP: someone who can read the Wi-Fi traffic sees the code and the key and can replay them until **New code** or **Disconnect**. The key stops replays of an id alone. README and the settings text tell people to use trusted networks.

## Incoming files

Names from the phone go through `util::safe_name` ([internals-transfers.md](internals-transfers.md)); each received file gets a `Zone.Identifier` stream `ZoneId=3` (Windows treats it as from the internet: SmartScreen warning for programs, Protected View in Office; comment in `receive`). Received links are opened only if the person turned "Open them in the browser" on, and only `http://`/`https://` texts without spaces count as links (`util::is_link`).
