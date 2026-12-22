# mail-core: card

Read this first for anything about the mail engine of Plume Mail: IMAP, SMTP, OAuth, provider discovery, local mailbox, message parsing and writing.

Library crate `mail-core` (`crates/mail-core`), used only by Plume Mail (`apps/mail`). No UI, no async: blocking I/O on threads. TLS by Windows SChannel (`schannel`), MIME by `mail-parser`, secrets in Windows Credential Manager. Threads: per account one worker thread (commands in order) and, with `push`, one IDLE watcher thread.

## To change X, open Y and read Z

| To change | Open (item) | Read |
|---|---|---|
| Background work of an account, news to the window | `src/engine.rs` (`Worker::run`, `watch`) | [architecture.md](architecture.md) |
| An IMAP command, parsing of answers, IDLE | `src/imap.rs` (`Imap`) | [internals-imap.md](internals-imap.md) |
| TLS, certificate checks, local server pinning, sending | `src/net.rs` (`Conn::secure`), `src/smtp.rs` (`open_over`) | [internals-net-smtp.md](internals-net-smtp.md) |
| How a message is read, written, threaded; HTML to text | `src/message.rs`, `src/html.rs` | [internals-message.md](internals-message.md) |
| Known providers, discovery, account check, Microsoft OAuth | `src/providers.rs`, `src/discover.rs`, `src/check.rs`, `src/oauth.rs` | [internals-signin-discovery.md](internals-signin-discovery.md) |
| Files, cache, passwords and tokens | `src/store.rs` (`Store`) | [data.md](data.md) |
| Why something failed | `src/trouble.rs` (`Trouble`) | [internals-net-smtp.md](internals-net-smtp.md) |
| Public API, env variables, hosts contacted | | [interfaces.md](interfaces.md) |

## Other files

- [recipes.md](recipes.md): add a provider, a command, an account field, a header.
- [tests.md](tests.md): what the unit tests cover, fuzzing variables, what is not covered.
- [traps.md](traps.md): security invariants and deliberate oddities. Read before any change.
- `MAP.md`, `SYMBOLS.md` (generated): files and items with their lines.

## Worst traps

1. Never let a secret go over a plain connection; `Security::Plain` exists only in test builds (`may_carry_secrets`).
2. Never change `stable_hash`: it names every cached folder on disk.
3. Never put `Bcc` in `build` output, only in `build_kept`.
4. Never auto-retry `Command::Send`; a network error after `DATA` could still have delivered.
5. The Microsoft client ID comes only from the build variable `PLUME_MAIL_MS_CLIENT_ID` (constant `MS_CLIENT_ID`); without it Microsoft sign-in is hidden.
