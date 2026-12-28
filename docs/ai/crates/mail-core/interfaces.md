# mail-core: public interface, environment, features, addresses contacted

Read this when you call the crate from an app, add a test hook, or need to know which hosts the engine talks to.

## Public API used by Plume Mail

| Item | Signature (short) | Blocking? |
|---|---|---|
| `engine::Engine::start` | `(Account, Store, push: bool, notify: impl Fn(News)) -> Engine` | no (spawns threads) |
| `engine::Engine::send` | `(&self, Command)` | no |
| `engine::Engine::owes` | `(&self) -> bool`: something asked is not done yet | no |
| `engine::LIMIT` | `500` messages kept per folder, and the step of `Command::Older` | |
| `smtp::progress` | `() -> (u64, bool)`: bytes written, last answer awaited | no |
| `check::check` | `(&Account, password) -> Result<Checked, (Step, Trouble)>` | yes |
| `discover::mx`, `discover::autoconfig` | `(domain) -> Vec<String>` / `Option<Published>` | yes (DNS; up to ~15 s HTTPS) |
| `oauth::microsoft`, `oauth::begin`, `oauth::finish`, `oauth::refresh` | see [internals-signin-discovery.md](internals-signin-discovery.md) | `finish`, `refresh` block |
| `providers::{domain, of_domain, of_server, of_mx, Kind}` | pure | no |
| `store::Store` | `open`, `accounts` (an error when unreadable), `save_accounts`, `new_id`, `remove_account`, `clear_account`, `password`, `set_password`, `forget_password`, `folders`, `listing`, `body`, `contacts` | file I/O |
| `store::{Account, SignIn, Contact, matching}` | `Account::guess`, `kind`, `imap_users`, `needs_web_sign_in`, `imap`, `smtp` | no |
| `message::*` | `parse`, `summary`, `attachment`, `build`, `build_kept`, `Draft`, `addresses`, `addresses_lenient`, `people_in`, `person`, `last_person`, `mailto`, `threads`, `fold`, `subject_with`, `quote`, `file_name`, `can_run`, `one_line`, `visible` | no |
| `html::to_text` | `(&str) -> String` | no |
| `imap::{Folder, Role, Flags, MESSAGE_MAX}` | data types | |
| `trouble::{Trouble, words}` | `is_network`, `needs_the_person`, `from_io` | |
| `net::{Security, CertWhy, Endpoint, is_this_pc}` | | |

`Engine` must be kept alive; dropping it stops the account (see [architecture.md](architecture.md)). `notify` is called from the worker and watcher threads, never from the caller's thread.

## Cargo features

| Feature | Effect |
|---|---|
| `test-hook` | Enables `Security::Plain` parsing, plain connections carrying secrets to loopback, `PLUME_MAIL_PROFILE` and the other test variables below, `Store::at`. Never in a published build. Plume Mail's own `test-hook` feature turns it on. |

## Environment variables

Build time:

| Variable | Read by | Effect |
|---|---|---|
| `PLUME_MAIL_MS_CLIENT_ID` | `option_env!` into `MS_CLIENT_ID` (`src/oauth.rs`) | Microsoft application (client) ID. Absent or blank: no Microsoft sign-in in that build. |

Run time, test builds only (`cfg(test)` or feature `test-hook`):

| Variable | Effect |
|---|---|
| `PLUME_MAIL_PROFILE` | Profile folder instead of `%LOCALAPPDATA%\Plume\Mail`; secrets in `test-secrets.json`; with feature `test-hook` it also switches `mx` and `autoconfig` to their test sources |
| `PLUME_MAIL_TEST_VAULT` | With a profile: use the real Credential Manager under `Plume Mail test <value>/<id>` |
| `PLUME_MAIL_TEST_TRUST` | Accept any certificate from host `localhost` |
| `PLUME_MAIL_TEST_MX` | `domain=host,domain=host` answers for `mx` |
| `PLUME_MAIL_TEST_AUTOCONFIG` | Port on `localhost` that serves autoconfig documents |
| `PLUME_MAIL_TEST_OAUTH` | Base URL of a fake OAuth provider (`/authorize`, `/token`) |

Unit tests only: `PLUME_FUZZ`, `PLUME_FUZZ_SEED` (see [tests.md](tests.md)).

## Hosts contacted

| Host | When | Why |
|---|---|---|
| The account's IMAP and SMTP servers | sync, read, send, IDLE, check | mail |
| Windows DNS resolver (MX query for the domain) | adding an account with an unknown domain | which provider receives its mail |
| `autoconfig.<domain>` and `<domain>` over HTTPS 443 | adding an account with an unknown domain | published settings |
| `login.microsoftonline.com` | Microsoft sign-in and every token refresh | OAuth |
| `localhost` / `127.0.0.1` / `::1` loopback listener | during Microsoft sign-in | the browser comes back with the code |

User agent: `Plume Mail` (HTTP) and `User-Agent: Plume Mail` header in sent messages. SMTP greeting `EHLO [127.0.0.1]`. Nothing else goes out: no image of a message is downloaded (`html::to_text` never fetches).

## Protocol summary

IMAP4rev1 over TLS 993 or STARTTLS 143 (any port configurable); SMTP submission over TLS 465 or STARTTLS 587. SASL: `PLAIN`, `LOGIN` (SMTP only, fallback), `XOAUTH2`. TLS 1.2 and 1.3 by SChannel.
