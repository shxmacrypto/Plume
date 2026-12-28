# mail: the account dialog (add, edit, check, discover, Microsoft)

Read this when you change how an account is added or edited: provider detection, advice, server fields, the check before saving, autoconfig, Microsoft sign-in, or the error texts.

## `AccountForm` (`src/app/forms.rs`)

| Field | Meaning |
|---|---|
| `fields: [String; 5]` | 0 name, 1 address, 2 password, 3 incoming `host:port`, 4 outgoing `host:port` |
| `editing: Option<usize>` | account being edited (`None`: new). Editing pre-fills everything but the password and sets `own_servers` |
| `servers_open` | the person asked to see the servers of a known provider; `shows_servers()` decides if fields 3 and 4 are shown |
| `own_servers` | the person typed a server: stop guessing from the address and ignore MX hints |
| `oauth: OAuth` | `Idle`, `Waiting { url, cancel }`, `Ready(refresh_token)` |
| `checking: Option<u64>` | id of the check in flight (from `App::tries`) |
| `anyway` | the check failed for network reasons: offer "Add anyway" |
| `hosted: Option<(domain, Kind)>`, `asked` | MX answer for the domain, and the domain already asked |
| `lookup: LookUp` | `No`, `Waiting(domain)`, `Found(Published)`, `Nothing` |
| `reveal`, `active`, `error` | password shown, focused field, message |

## Provider (`AccountForm::kind`)

First match wins: provider of the address domain (`providers::of_domain`); provider of the incoming server name (`of_server` on the text before `:`); MX answer `hosted` when its domain is still the typed one and servers were not typed by hand. `microsoft()` is `kind() == Kind::Microsoft`; `blocked()` is Microsoft with no client ID in the build (`oauth::microsoft()` is `None`).

## Advice (`AccountForm::advice`, `words::advice`)

Shown for Gmail, iCloud, Yahoo, AOL, Fastmail, GMX, Zoho, Proton, Infomaniak, and for Microsoft only when blocked. Each `Advice` has `title`, numbered `steps`, a `button` that opens `Kind::page()` (`Id::Page`, through `App::open_url`), and an optional `field` label replacing "Password" (e.g. "App password (16 letters)"). When the provider was found through the domain's MX, the title starts with "The mail of <domain> is at <provider>." An error replaces the advice title inside the same panel.

## Server fields

- `server(text)`: `host:port`; host ASCII letters, digits, `.`, `-`; port 1..65535; lower-cased.
- While the address is edited and `own_servers` is false, fields 3 and 4 take `Account::guess` (known provider servers, else `imap.<domain>:993` and `smtp.<domain>:587`) once the address has `@` and a dot after it.
- `security(port, encrypted)`: `Tls` when the port equals 993 (incoming) or 465 (outgoing), otherwise `StartTls`. There is no field for the security; test builds override with `PLUME_MAIL_TEST_SECURITY`.

## MX question (`ask_domain`, `domain_answered`)

Triggered by `open_field` when focus leaves field 1. Only when the domain is valid, unknown to `of_domain`, not already asked, and the address parses. Thread: `providers::of_mx(&discover::mx(domain))`. On answer (domain unchanged, kind not `Other`, servers not typed): set `hosted` and fill both servers with the provider's (`Kind::servers`), then `refresh_fields` (moves focus off the password field if it disappeared).

## Autoconfig (`look_up`, `use_found`)

The servers line under the fields (unknown domains only, not when advice is shown) says `guessed` ("Guessed from the address.") with a "Look them up" link. `look_up` runs `discover::autoconfig(domain)` on a thread; the answer counts only if the lookup and the address still name that domain. `Found` shows source and both servers with "Use these"; `use_found` fills fields 3 and 4 and sets `own_servers`.

## Validation (`account_written`)

In order: address must parse as one address (`account_bad_email`); blocked Microsoft stops silently; same address as another account (`account_twice`); both servers must parse (`account_bad_server`). Then:
- App-password providers: if every whitespace-separated group is ASCII alphanumeric, spaces are removed (Google shows 4 groups of 4).
- Microsoft: requires a token from this dialog unless the edited account already signs in with Microsoft (`ms_first`); `sign_in = SignIn::Microsoft`; the secret is the refresh token.
- Password accounts: empty password allowed only when editing a password account (keeps the stored one); otherwise `account_no_password`.
- Editing keeps `id`, `signature`, and each pin while that server's host and port are unchanged. New accounts get `Store::new_id`.

## Check (`account_ok`, `account_checked`)

- Skipped for Microsoft accounts and when nothing but the name changed (and the account had no error).
- Otherwise `check::check(&account, password)` on a thread (stored password when the field was empty). The dialog shows "Checking…" and hides the edit control; Esc stops waiting (the result is then ignored by id).
- Success: copy `imap_pin`/`smtp_pin` from `Checked` (non-empty only for `127.0.0.1`/`::1` servers) and `account_done`.
- Failure: `words::trouble` text, prefixed by `outgoing_failed` for the SMTP step; focus goes to the password on `Trouble::SignIn`, else to the faulty server; `anyway` when the trouble `is_network`.

## Saving (`account_done`)

`Store::set_password(id, user, secret)` when a secret was given (failure: `password_not_kept`, dialog stays). Then the account starts (or restarts in place when editing; if it leads to another mailbox, `same_mailbox` false, `App::forget_mailbox` first drops what was kept or waiting for the former one), `accounts.json` is saved, and its inbox opens.

## Microsoft sign-in (`sign_in`, `signed_in`)

Shown instead of the password field when `microsoft()` and not blocked; the hint line becomes `ms_hint`. Click: address must parse; `oauth::begin(provider, email)`; state `Waiting`; the browser opens the URL (`App::open_url`; test builds record it in `opened`); a thread runs `oauth::finish` with 600 s and the `cancel` flag. A second click cancels. Result: tokens with a refresh token → `Ready`; tokens without one → error "Microsoft gave no lasting sign-in (offline_access)."; `cancelled` → `Idle` silently; other errors shown. The window comes back to front (unless `PLUME_MAIL_NOACTIVATE`). Labels: `ms_sign_in` ("Sign in with Microsoft…"), `ms_waiting` ("Finish in your browser… (click to cancel)"), or `ms_signed_in` with a green dot (also for an edited Microsoft account).

## Error texts (`src/app/words.rs`, `trouble`)

Every `Trouble` has a plain sentence; host names are inserted. Special cases: `Unreachable("127.0.0.1")` for Proton says Bridge is not running; `CertWhy::Changed` tells to save the account again after reinstalling the local program (saving re-learns the certificate); `SignIn` goes through `refused`, which explains app passwords per provider and, for others, adds a Microsoft 365 hint when the server's words contain `login failed`, `basicauth`, `basic auth`, `5.7.3` or `5.7.139`, or an app-password hint for `application-specific`, `app password`, `application password`. The server's own words are appended in parentheses.

Texts written with `pair(fr, en, fr_text)` are found by `tools/i18n` (see `PAIRS` in its `common.py`); other languages come from the generated `words_more` (`tr`).
