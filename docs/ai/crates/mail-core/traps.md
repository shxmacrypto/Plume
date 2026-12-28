# mail-core: traps and invariants

Read this before changing anything in the mail engine: rules that look odd but are deliberate, and what breaks if you undo them. The source of each reason is given (comment = a code comment says so).

## Security invariants

- **A secret never goes over a plain connection.** `Imap::login`, `Imap::login_token` and SMTP `open_over` check `Conn::may_carry_secrets`; plain is allowed only in test builds to a loopback peer. (comment)
- **`Security::parse("plain")` gives `Tls` in release builds**, so an edited `accounts.json` cannot disable encryption. (comment)
- **STARTTLS stripping and injection**: a refused STARTTLS fails (IMAP `Error::No`, SMTP `Trouble::Encryption`), and any byte buffered after the STARTTLS OK fails the connection; nothing read in clear is reused after the handshake. (comment; tests `encryption_cannot_be_turned_off`)
- **`* PREAUTH` greetings are refused**: they would skip both sign-in and encryption. (comment)
- **No password to Microsoft 365**: recognised from the greeting (`greets_like_microsoft`), `login` returns `Error::Microsoft` before sending anything. On-premises Exchange keeps passwords. (comment)
- **A known provider match uses domain boundaries** (`under`): `office365.com.evil.example` is not Microsoft. (test)
- **Autoconfig never yields a plain server, an IP, this PC or a malformed name**, and redirects are not followed; the address of the person is never sent. (comments in `src/discover.rs`)
- **`mailto` ignores `bcc` and `attach`.** (comment)
- **Every header written passes `one_line`**: received names and subjects cannot add a header line. (test `nothing_received_can_add_a_header`)
- **Bcc appears only in `build_kept`**, never in what `build` sends. (comment; tests)
- **Attachment names** go through `file_name` (no path, no device names, extension kept visible) and executables are flagged by `can_run`. (comment)
- **Bidi and zero-width characters are removed** from headers and names (`deceiving`), so `annexe\u{202e}fdp.exe` cannot read as a PDF. (comment)
- **Certificate pinning only for `127.0.0.1` and `::1`**, never for `localhost` (a name can be redirected). The pin is learnt only when the person adds the account (`learn: true`). (comment)
- The OAuth loopback listener checks `state` before anything else and answers other requests (favicon) with 404. (comment)

## Behaviour that looks wrong but is right

- `Trouble` carries no sentence: the app translates. Only the server's own words pass through, cleaned by `trouble::words`. (comment)
- A certificate refusal is neither `is_network` nor `needs_the_person`: hotel Wi-Fi portals cause it and it passes. (comment)
- `passing` keeps a busy-server `NO` from being reported as a wrong password (`[UNAVAILABLE]`, `[INUSE]`, `[LIMIT]`, `[SERVERBUG]`, ...). Reporting it as wrong password would make the person retype a good password. (comment)
- The watcher stops for good on `needs_the_person` troubles: hammering a server with a bad password gets the account blocked. (comment)
- `Send` is never retried automatically after a network failure (a retry could send twice). (code: `Worker::handle`)
- **`attachment(raw, index)` and `parse` walk the same list (`files`)**: a part listed by one and not by the other gives the person another file than the one clicked.
- **Several folders can have the same role**: what is put somewhere goes through `imap::folder_of`.
- `News::Sent { Ok }` is sent before the Sent-folder copy; a failed copy is `News::NoCopy`, not a failed send. (comment)
- **After the final dot of a message, a lost connection is `MaybeSent`**, not an ordinary network trouble: `is_network` must stay false for it, or something would send it again.
- **A second try of an `APPEND` first looks for the Message-ID**: same `stamp` for both tries, so same identifier.
- No Sent copy when the SMTP host contains `gmail`: Gmail files it itself; a copy would double it. (comment)
- `body` uses `BODY.PEEK[]` (does not mark read); `read` marks read explicitly after showing. (comment)
- iCloud: sign-in name without `@icloud.com` first, full address second, as its documentation says. (comment)
- `stable_hash` must never change: it names every kept folder on disk. It reproduces what `DefaultHasher` gave up to 1.7.0. (comment)
- Local search runs before the server search so results show without a connection; the server is given the words as typed because servers ignore case but not accents. (comment)
- `Search` extra rows are capped at 50, newest first.
- `Command::Send` and `Command::SaveDraft` still run after the account was dropped, everything else is skipped. (code)
- Credential Manager entries are split in 2048-byte pieces (`#2`, `#3`...): a single entry holds at most 2560 bytes and Microsoft tokens are longer. (comment)

## Windows quirks

- `DnsQuery_W` fills wide strings into a `DNS_RECORDA` layout; the code reads `pNameExchange` as `PCWSTR`. (comment)
- SChannel can return `HandshakeError::Interrupted` when the read timeout hits mid-handshake; it is mapped to `TimedOut`. (comment)
- Many TLS servers close without a TLS close message; `oauth::post` treats data already received as the full answer. (comment)
- The OAuth listener also binds `::1` because a browser may resolve `localhost` to IPv6. (comment)
