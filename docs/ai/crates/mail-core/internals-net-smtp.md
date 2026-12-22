# mail-core: connections, TLS and SMTP

Read this when you change `src/net.rs` (TCP, SChannel TLS, certificate pinning for local servers) or `src/smtp.rs` (sending).

## `Security` (`src/net.rs`)

| Variant | Stored name | Meaning |
|---|---|---|
| `Security::Tls` | `tls` | TLS from the first byte (993, 465) |
| `Security::StartTls` | `starttls` | Plain first, `STARTTLS` before sign-in (143, 587) |
| `Security::Plain` | `plain` | Never encrypted; parsed only in `cfg(test)` or feature `test-hook` |

`Security::parse` maps any unknown name, and `plain` in a release build, to `Tls`: an edited `accounts.json` cannot turn encryption off.

## `Conn`

- `Conn::open(host, port)`: tries each resolved address with `connect_timeout` `CONNECT` (15 s); sets read/write timeout `PATIENCE` (60 s) and no-delay (`set_nodelay`).
- `Conn::secure(server)`: SChannel outbound credentials with `Protocol::Tls12` and `Protocol::Tls13` only; SNI and name check on `server.host`. Windows checks the chain against its own trust store; nothing is bundled.
- Handshake errors: network kinds (`TimedOut`, `WouldBlock`, `ConnectionReset`, `ConnectionAborted`, `UnexpectedEof`) stay network errors; others become `InvalidData` wrapping `TlsError { code }`; `HandshakeError::Interrupted` (read timeout mid-handshake) becomes `TimedOut`.
- `Conn::connect(server)`: open, then `secure` only for `Security::Tls`.
- `certificate()`: SHA-256 fingerprint of the peer certificate, lowercase hex; empty for plain.
- `may_carry_secrets()`: true for TLS; for plain only in test builds and only to a loopback peer.
- `be_patient()`: read timeout back to 60 s.

## Local servers and pinning (`is_this_pc`)

`is_this_pc(host)` is true only for the literal `127.0.0.1` or `::1` (not `localhost`). This is for Proton Mail Bridge and similar programs whose certificate nobody signed.

- When adding the account, `Endpoint.learn = true`: a refused chain is accepted, and `check` returns the fingerprints as `Checked { imap_pin, smtp_pin }`.
- Afterwards `Endpoint.pin` holds the saved fingerprint. A refused chain is accepted only if the leaf fingerprint equals the pin; otherwise the error is our code `PIN_CHANGED` (`0xE000_0001`) which maps to `CertWhy::Changed`.
- Empty pin and not learning: Windows' refusal stands.

Test builds: with `PLUME_MAIL_TEST_TRUST` set and host `localhost`, every certificate is accepted (the fake test server is self-signed).

## Certificate reasons (`TlsError::certificate`)

| Windows code | `CertWhy` |
|---|---|
| `0x800B0101`, `0x80090328` | `Expired` |
| `0x800B010F`, `0x80090322` | `WrongName` |
| `PIN_CHANGED` | `Changed` |
| `0x800B0000..=0x800BFFFF`, `0x80090325`, `0x80090327`, `0x80096004` | `Untrusted` |
| other | none: `Trouble::Encryption(host, "0x%08X")` |

## `Trouble::from_io`

TLS error with a certificate reason → `Certificate(host, why)`; other TLS → `Encryption`. OS errors 11001..=11004 or `NotFound` → `NoServer`; `TimedOut`/`WouldBlock` → `TimedOut`; reset/aborted/EOF/broken pipe → `Dropped`; `InvalidData` → `Strange`; anything else → `Unreachable`.

`Trouble::is_network`: `NoServer`, `Unreachable`, `TimedOut`, `Dropped`. `Trouble::needs_the_person`: `SignIn`, `NoPasswords`, `Microsoft`, `MissingPassword`, `SignInAgain` (retrying alone would not help, and repeated bad passwords get accounts locked). A certificate refusal is deliberately neither (hotel Wi-Fi portals cause it, then it goes away).

## Helpers

`base64` (standard alphabet, padded), `unbase64` (skips non-alphabet bytes), `sasl_plain(user, password)` = base64 of `\0user\0password`.

## SMTP (`src/smtp.rs`)

`Server { endpoint, user, password, bearer }`. Empty `user`: no authentication. `bearer`: `password` is an OAuth access token.

Opening (`open_over`):
1. Expect a 2xx greeting. `EHLO [127.0.0.1]` (constant `HELLO`: the PC never names itself).
2. `StartTls`: `STARTTLS` must answer 2xx, else `Trouble::Encryption(host, "STARTTLS")`. Bytes already buffered after it: same error (injection). Re-handshake, then `EHLO` again.
3. Secrets only if `may_carry_secrets`, else `Trouble::Encryption(host, "")`.
4. Bearer: `AUTH XOAUTH2 <xoauth2>`. A `334` means refusal details: send an empty line, return `Trouble::SignIn("535")`. Non-2xx: `SignIn(words)`.
5. Password: read the `AUTH` line of the EHLO answer. If present without `PLAIN` or `LOGIN`: `Trouble::NoPasswords`. Use `AUTH PLAIN` when advertised or when no AUTH line exists; else `AUTH LOGIN` (user then password in base64). A 5xx answer becomes `SignIn`; 4xx stays `Refused`.

Replies (`Smtp::reply`): multi-line `250-...` joined with `\n`; more than `REPLY_MAX` (64 KiB) is `InvalidData`; more than `REPLY_WAIT` (5 min) is `TimedOut`. `say(line, want)` checks `code / 100 == want`; otherwise `Trouble::Refused("<code> <text>")`.

`send(server, from, to, message)`:
- Empty `to`, or any address with a control char, `<` or `>`: `Trouble::Recipients` before connecting.
- `MAIL FROM:<from>`, one `RCPT TO:<x>` per address (one refusal fails the send), `DATA` (expects 3xx), dot-stuffed body (a line starting with `.` gets another `.`), final `CRLF.CRLF`, expect 2xx. The last answer may take several minutes. A connection that falls after the final dot was written gives `Trouble::MaybeSent`: nobody knows whether the message was accepted.
- `progress()`: bytes written so far by this process, and whether only the last answer is awaited (the app uses it to wait before closing).
- Domains with accents go on the wire in their ASCII form (`message::on_the_wire`).
- After acceptance, `QUIT` with a 3 s timeout; its failure is ignored (the message is sent).

`check(server)`: open and sign in, return the certificate fingerprint, `QUIT`.

No SMTP size check, no pipelining, no `SMTPUTF8`, no DSN.
