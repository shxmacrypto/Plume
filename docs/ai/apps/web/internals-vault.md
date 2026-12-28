# web: internals of the password vault, filling, saving, Windows Hello, generator and breach checks

Read this when you change the encrypted vault, which saved login is offered or filled on which page or frame, the save bar, Windows Hello, the generator, the audit or Have I Been Pwned.

## Vault file (`src/vault.rs`)

- `vault.bin`: `MAGIC` `PLV1` | salt 16 | nonce 12 | AES-256-GCM ciphertext of the JSON array of items. Key = Argon2id(master password, salt), `Params::new(19 * 1024, 2, 1, Some(32))` (19 MiB, 2 passes, 1 lane, 32 bytes; OWASP values). New random nonce at every `save` (atomic `.tmp` + rename).
- Item: `{o host[:port] without www, s "http"|"https" (absent before 1.7.1 = https), u username, p password, t ms}`.
- `create(pw)`: ≥ 8 chars (`short`), refused with `exists` when a vault file exists and is locked (never replace unknown contents); when unlocked it re-encrypts the same items with a new salt and password. `unlock`: `corrupt` (bad magic/size) or `wrong`. `lock` zeroes the key and wipes every string of `items` (`vault::wipe`, crate `zeroize`) before clearing them. `delete` locks and removes the file. `upsert`: same `o`, `u` and scheme → update `p`/`t` (false if unchanged), else push.
- `seal`/`open`: nonce 12 + AES-GCM with the vault key, used for `notes.bin`.
- Auto-lock: `autolock` minutes after `pw_used` (set by fills, reveals, unlock), checked each minute. Locked at quit.

## Matching (`guard::login_fit(item, page_url)`)

`origin_parts(page)`: http/https only, host lower case without `www.`, default port removed. Result:
- `No`: not http(s), empty `o`, a login saved on https asked by an http page, another site, an IP literal of another address.
- `Exact`: same host[:port] and same scheme.
- `Offer`: same host but saved on http for an https page, or another host of the same owner (`guard::same_owner`) with the same port (never for IP addresses; `localhost` subdomains are separate).

`same_owner(a, b)`: the same registrable domain (`popups::site`: last 2 labels, 3 for `xx.co.uk`-like), one label more below national names (`gouv.fr`, `asso.fr`…). Below a host that gives names to its customers (`guard::SHARED`: `github.io`, `myshopify.com`…) two hosts are one owner only when one is below the other. The `unlock` bar uses the same function.

## Filling flow

1. page.js posts `pw-get` on focus of a login field (once), and `pw-get` with `g: 1` on a trusted pointerdown/keydown in it (≤ 3 times, not after a fill).
2. `on_page` → gated by `with_gesture` → `pw_request(i, uri, trusted, None)` (page) or from a frame `on_frame` → `pw_request(i, frame_url, false, Some(FrameAt))`.
3. Vault locked: if the host (or its site) is in `pwhosts`, bar `unlock`. Unlocked: Exact and Offer items; if `trusted` and exactly one Exact → `fill` at once; else bar `choose` `{host, list (other-host entries show "user · host"), ids, url, nav, frame?}`.
4. Choosing (`info` `fill` with index) is accepted only if `nav` still equals the tab's document number (and for a frame, `FrameAt::alive_in`), and for the page only if the tab URL is still the bar's `url`.
5. `fill` → `login_fit` again → `hello_gate` (Windows Hello per fill if `helloEach = each`; the system prompt names the origin; the fill is re-checked after) → `fill_now`: origin of the asking document must still match; runs `__plume.fill(u, p, origin)` in the page (page.js compares `location.origin`) or `FrameAt::run` in the frame.
`choose` bars hold places in the vault: `drop_choices` removes them all when a login is deleted, the vault locked or reset.
6. After unlocking from an `unlock` bar, `after_unlock` replays the request as trusted (for a frame only while it shows the same document).

## Saving flow

page.js `capture` on submit, Enter in a password field, or a button click with a filled password field (for a change-password form, the last differing password) → `pw-save {u, p}` → `pw_offer_save`: refuses empty `p`, > 512 chars, hosts in `never`, an identical saved login (`vault::typed`; a page that shows no name field gives `u: ""`: compared with every login of that host, and an update of the only one); a frame may only replace its own password bar (`frames::may_offer`); keeps `Tab.pend_pw {o, s, u, p, t}` and sets bar `save` (`upd` when the user exists with another password). "Save" (`info` `save`) → `save_pending` only for the host the bar names; locked → the bar gets `ask: true` and the unlock dialog opens (`openUnlock(true)`), which sends `save: true`; `after_unlock(true)` then saves. The vault opened any other way writes nothing: `vault::settle` compares each waiting login with it, and the bar becomes an update or goes. The bar survives host changes for 60 s (sign-in redirects); after that the pending login is dropped. A pending login is wiped (`Tab::forget_pw`) as soon as it is saved, refused, dismissed, replaced, or no longer offered by a `save` bar (checked each minute). "Never" adds the host to `never`. After saving: `sync_pw_hosts`, toast `pw-saved`, `pw_hibp_one`.

## Windows Hello (`src/hello.rs`, `priv07.rs`)

`hello_toggle` (setting `hello` on, vault unlocked): `KeyCredentialManager::RequestCreateAsync("Plume", ReplaceExisting)` signs 32 random bytes; key-encryption key = SHA-256 of the signature (RSA PKCS#1 v1.5 is deterministic); `hello.bin` = challenge | nonce | AES-GCM(vault key). `hello::unlock` opens the credential, signs the stored challenge, decrypts the key → `Vault::unlock_with_key`. Errors → toasts `hello-unsupported`, `hello-canceled`, `hello-failed`, `hello-unlock`, `hello-novault`. `hello::verify` (`UserConsentVerifier` for the window) gates each fill in `each` mode. Creating a vault or `vault-reset` deletes `hello.bin` and turns `hello` off. The unlock dialog asks Hello at once when `vault.hello`.

## Generator, audit, breaches (`src/pwgen.rs`)

- `generate(len, sym, digits, phrase)`: len clamped 8–64; characters from sets without ambiguous ones (`abcdefghijkmnopqrstuvwxyz`, `ABCDEFGHJKLMNPQRSTUVWXYZ`, `23456789`, `!#$%&*+-=?@^_~`), retried until every chosen set appears; passphrase = `(len/4)` clamped 4–10 capitalised words from `WORDS` joined by `-`, one digit and one symbol appended to random words. Randomness: `Vault::random` (OS RNG), unbiased `below`.
- `strength(p)` 0–4 (length ≥ 8/12/16, mixed case, digit, symbol; scaled ×4/6). `audit`: weak = strength < 3, reused = groups of identical passwords.
- `hibp_check`: SHA-1 upper-case hex, sends the first 5 chars to `https://api.pwnedpasswords.com/range/<prefix>`, counts the suffix locally. `pw_hibp_all` checks each distinct password once in a thread → `pwBreach([{i, n} | {i, err}])`, with the places of the vault as it is when the answers are all there (`priv07::leaks`).
- Sign-up forms: page.js `pwo` detects a new-password field (`autocomplete=new-password`, two password fields, or sign-up words) → `pw-new` → bar `gen` → `__plume.fillNew(pw)`.

## CSV import

`pw-csv` → open dialog (`open_file`, `*.csv`) → `import::parse_csv`: quoted CSV, BOM stripped; columns `url|login_uri|website|origin`, `username|login_username|user|login|email`, `password|login_password`; scheme http only when the URL starts with `http://`. Separator `,` `;` or tab; text read by `import::text_of` (UTF-8, UTF-16 with its mark, else the characters of this Windows). Upserted and written, then `pwImported(n)`; the vault not written: `pw-fail` and the list as before; no such columns: `pw-csv-bad`.

## Lists and copies in the interface

- `push_vault` sends the list (never the passwords) to every window after each change; `vault-list` answers the asking window only. A row is named by its place **and** by what it is (`{i, o, u, s}`): `vault::at` finds it, and on a mismatch nothing is done and the list is sent again. The bin asks for a second click (`SET.delPw`), the second half of a double click does not count.
- The interface never receives passwords except `R(i, p)` after an explicit reveal. `vault-copy` is done by Rust (`clip.rs`: `http://plume.ui` is not a secure context, `navigator.clipboard` does not exist there): a secret copy carries the marks that keep it out of the clipboard history and the cloud, and is cleared after 30 s, or when Plume quits, if it is still the last copy (`App::uncopy`).
- `setMode` empties the unlock window whatever the way it is left (`unlockDrop`).
