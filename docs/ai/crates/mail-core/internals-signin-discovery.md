# mail-core: providers, server discovery, account check, Microsoft sign-in

Read this when you change `src/providers.rs`, `src/discover.rs`, `src/check.rs` or `src/oauth.rs`: which servers an address gets, what advice is shown, how an unknown domain is probed, and the OAuth flow.

## Providers (`providers::Kind`)

| Kind | Domains (`of_domain`) | IMAP (all port 993 TLS unless noted) | SMTP | App password | Page (`page`) |
|---|---|---|---|---|---|
| `Gmail` | gmail.com, googlemail.com | imap.gmail.com | smtp.gmail.com 465 TLS | yes | myaccount.google.com/apppasswords |
| `Yahoo` | ymail.com, rocketmail.com, `yahoo.*` except `.jp` | imap.mail.yahoo.com | smtp.mail.yahoo.com 465 TLS | yes | login.yahoo.com/account/security |
| `Aol` | aol.com, aim.com | imap.aol.com | smtp.aol.com 465 TLS | yes | help.aol.com app password article |
| `ICloud` | icloud.com, me.com, mac.com | imap.mail.me.com | smtp.mail.me.com 587 STARTTLS | yes | account.apple.com |
| `Fastmail` | fastmail.com, fastmail.fm | imap.fastmail.com | smtp.fastmail.com 465 TLS | yes | app.fastmail.com/settings/security |
| `Gmx` | gmx.com, gmx.fr, gmx.us, gmx.co.uk | imap.gmx.com | mail.gmx.com 587 STARTTLS | no | support.gmx.com IMAP page |
| `Zoho` | zoho.com, zohomail.com | imap.zoho.com | smtp.zoho.com 465 TLS | no | zoho.com IMAP help |
| `Proton` | proton.me, protonmail.com, protonmail.ch, pm.me | 127.0.0.1 1143 STARTTLS | 127.0.0.1 1025 STARTTLS | no | proton.me/mail/bridge |
| `Infomaniak` | ik.me, ikmail.com, etik.com | mail.infomaniak.com | mail.infomaniak.com 587 STARTTLS | no | manager.infomaniak.com |
| `Orange` | orange.fr, wanadoo.fr | imap.orange.fr | smtp.orange.fr 465 TLS | no | none |
| `Free` | free.fr | imap.free.fr | smtp.free.fr 587 STARTTLS | no | none |
| `Bell` | bell.net, sympatico.ca | imap.bell.net | smtphm.sympatico.ca 587 STARTTLS | no | none |
| `Microsoft` | msn.com, windowslive.com, passport.com, `outlook.*`, `hotmail.*`, `live.<tld>` for the 28 TLDs in `LIVE` | outlook.office365.com | smtp-mail.outlook.com 587 STARTTLS | no | none |
| `Other` | anything else | none | none | no | none |

- `has_advice`: app-password kinds plus `Gmx`, `Zoho`, `Proton`, `Infomaniak`, `Microsoft`.
- `name()` is the display name (`Google`, `Apple`, ...; empty for `Other`).
- `domain(email)`: lower-case part after the last `@`, accepted only if every label is 1..63 chars of ASCII letters, digits, `-` (not at either end), with at least one dot and at most 253 chars. Otherwise empty (IP literals and IDN are refused).
- `of_server(host)`: provider from a server name, matching the domain or a subdomain of it (`under`), so `office365.com.evil.example` is `Other`. Microsoft: outlook.com, office365.com, office.com, hotmail.com, live.com, partner.outlook.cn.
- `of_mx(hosts)`: first MX host that matches: Microsoft (`protection.outlook.com`, `mx.microsoft`, `outlook.com`), Gmail (`google.com`, `googlemail.com`), iCloud (`mail.icloud.com`), Fastmail (`messagingengine.com`), Yahoo (`yahoodns.net`), Proton (`protonmail.ch`), Infomaniak (`infomaniak.ch`, `infomaniak.com`).

`store::Account::guess(name, email)`: known provider servers, else `imap.<domain>` 993 TLS and `smtp.<domain>` 587 STARTTLS. `Account::kind`: by IMAP server first, then by address. `Account::needs_web_sign_in`: IMAP server is Microsoft.

## Discovery of an unknown domain (`src/discover.rs`)

The person's address is never sent anywhere; only the domain owner is asked.

`mx(domain)`: `DnsQuery_W` type MX, standard query; at most 64 records walked; sorted by preference. Empty on any failure. Test hook: when `PLUME_MAIL_PROFILE` is set (feature `test-hook`), answers come from `PLUME_MAIL_TEST_MX` (`domain=host,domain=host`) and the real DNS is never asked.

`autoconfig(domain)`: tries `https://autoconfig.<domain>/mail/config-v1.1.xml`, then `https://<domain>/.well-known/autoconfig/mail/config-v1.1.xml`; stops trying after 15 s. `fetch`: HTTPS on 443 through `Conn` (Windows checks the certificate), `GET` with `User-Agent: Plume Mail`, 5 s read timeout, 8 s total, 64 KiB max, stops reading at `</clientConfig>`, **no redirect followed**, status must be 200. Test hook: `PLUME_MAIL_TEST_AUTOCONFIG` gives a port on `localhost`.

`read(xml, domain, source)` gives `Published { imap, smtp, source }` from the first acceptable `incomingServer type="imap"` and `outgoingServer type="smtp"`:
- `%EMAILDOMAIN%` is replaced; host lower-cased.
- `socketType` must be `SSL` (Tls) or `STARTTLS`; plain is never taken.
- Port 1..65535; host must pass `providers::domain`, not be this PC, not be all digits.
- Both servers are required, else `None`.

The app shows what was published and uses it only if the person accepts.

## Trying an account (`check::check`)

Blocking; never call it on the window thread. `engine::sign_in` on IMAP with `learn: true`, record the fingerprint when the host is this PC, `LOGOUT`; then `smtp::check` with `learn: true` and `bearer: false`. Errors come back as `(Step::Incoming | Step::Outgoing, Trouble)`. Result `Checked { imap_pin, smtp_pin }` (empty for remote servers). Microsoft accounts do not use `check`; they sign in through OAuth.

## Microsoft sign-in (`src/oauth.rs`)

Authorization code flow with PKCE and a loopback redirect. The password is never seen; a token is stored.

`microsoft()` gives the `Provider`:
- Authorize: `https://login.microsoftonline.com/common/oauth2/v2.0/authorize`; token: `.../common/oauth2/v2.0/token`.
- Client ID: the compile-time constant `MS_CLIENT_ID`, read with `option_env!` from `PLUME_MAIL_MS_CLIENT_ID`. Missing or blank: `None`, and the app does not offer Microsoft sign-in.
- Scope: `https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send offline_access`.
- Test hook: `PLUME_MAIL_TEST_OAUTH=<base>` gives `<base>/authorize`, `<base>/token`, client `plume-test`, scope `imap smtp offline_access`.

`begin(provider, email)`:
1. Listen on `127.0.0.1:0` and, if possible, `[::1]` on the same port (browsers may resolve `localhost` to `::1`). Non-blocking.
2. `redirect_uri = http://localhost:<port>/`.
3. `verifier` = base64url of 32 random bytes (`BCryptGenRandom`, system RNG); `challenge` = base64url SHA-256 of it; `state` = base64url of 16 random bytes.
4. URL query: `client_id`, `response_type=code`, `redirect_uri`, `response_mode=query`, `scope`, `code_challenge`, `code_challenge_method=S256`, `state`, `login_hint=<email>`, `prompt=select_account`.

`finish(provider, pending, wait, cancel)`:
- Polls the listeners every 100 ms until `cancel` (returns `Err("cancelled")`) or `wait` passes.
- Reads the request head (max 16 KiB, 5 s timeout). A request with neither `code` nor `error` (the favicon) gets a 404 and is ignored.
- `state` mismatch: refusal page, error "did not match". `error`: refusal page, returns `error_description` or `error`.
- Success page (English and French text), then `exchange` with `grant_type=authorization_code`, `code`, `redirect_uri`, `code_verifier`, `scope`.

`refresh(provider, refresh_token)`: `grant_type=refresh_token`. Returns `Failure::Network` (transport, unreadable JSON) or `Failure::Refused` (status not 200 or no `access_token`; first line of `error_description` or `error`).

`Tokens { access, refresh, expires }`: `refresh` empty when none was given (keep the old one); `expires_in` read as number or string, default 3600 s.

`post(url, body)`: HTTPS through `Conn`; plain HTTP only to `127.0.0.1`/`localhost` (tests). Reads to EOF (an abrupt TLS close after data counts as the end), 4 MiB max, de-chunks `Transfer-Encoding: chunked`.

`xoauth2(user, token)` = base64 of `user=<user>\x01auth=Bearer <token>\x01\x01`, used by IMAP `login_token` and SMTP `AUTH XOAUTH2`.

The app stores the refresh token as the account's "password" in Credential Manager (see [data.md](data.md)).
