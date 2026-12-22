# mail: card

Read this first for anything about Plume Mail, the native IMAP/SMTP mail app of Plume Suite.

Program `plume-mail.exe`, package `plume-mail` (`apps/mail`). Win32 + Direct2D through `plume-ui`; no web view (HTML mail is shown as text). Engine in `crates/mail-core` (no UI). Window mark `PlumeMail-<hash of profile path>` with mutex `Local\PlumeMail-...` (one window per profile). Threads: UI thread; per account an engine worker and an IDLE watcher; short-lived threads for account check, MX, autoconfig, OAuth wait, update check; test hook listener in test builds.

## To change X, open Y and read Z

| To change | Open (item) | Read |
|---|---|---|
| Start-up, single instance, `mailto:` argument | `src/main.rs` (`main`, `already_open`) | [architecture.md](architecture.md), [interfaces.md](interfaces.md) |
| Window state, news from accounts, keys, timers | `src/app/mod.rs` (`App`, `App::on_news`, `App::key`) | [architecture.md](architecture.md), [ui.md](ui.md) |
| Painting of the window | `src/app/view.rs` (`paint_all`, `paint_nav`, `paint_row`, `paint_message`) | [ui.md](ui.md) |
| Settings page | `src/app/settings_view.rs` (`paint_settings`, `settings_click`) | [ui.md](ui.md) |
| Undo send, messages on their way, closing | `src/app/outbox.rs` (`queue`, `release`, `undo_send`, `leaving`) | [internals-compose.md](internals-compose.md) |
| Delete, archive, move and their undo | `src/app/leaving.rs` (`take_out`, `commit_moves`, `take_back`) | [traps.md](traps.md) |
| Several messages chosen | `src/app/picks.rs` (`targets`, `pick`, `pick_to`) | [ui.md](ui.md) |
| Notifications, icon near the clock | `src/app/notices.rs`, `src/sys.rs` | [features.md](features.md) |
| Account dialog, check, discovery, Microsoft | `src/app/forms.rs` (`AccountForm`, `account_written`, `sign_in`) | [internals-account-form.md](internals-account-form.md) |
| Compose, drafts, unsent message | `src/app/forms.rs` (`ComposeForm`, `compose`, `save_draft`, `keep_unsent`) | [internals-compose.md](internals-compose.md) |
| Advice and error sentences | `src/app/words.rs` (`advice`, `trouble`) | [internals-account-form.md](internals-account-form.md) |
| Interface texts | `src/app/i18n.rs` (`Strings`) | [recipes.md](recipes.md) |
| Settings (theme, language, threads, undo delay, window) | `src/app/settings.rs` (`Settings`) | [data.md](data.md) |
| Today line in Plume Suite | `src/app/today.rs` (`publish`) | [data.md](data.md) |
| IMAP/SMTP/OAuth/storage | `crates/mail-core` | [../../crates/mail-core/README.md](../../crates/mail-core/README.md) |

## Other files

- [features.md](features.md): every user-visible behaviour, with limits and defaults.
- [architecture.md](architecture.md): start-up, threads, news flow, timers, shutdown.
- [ui.md](ui.md): layout, dialogs, menus, shortcuts, hit zones.
- [data.md](data.md): `settings.json`, `unsent\`, profile folder, Credential Manager, Today line.
- [interfaces.md](interfaces.md): command line, `WM_COPYDATA`, env variables, features, test hook protocol.
- [internals-account-form.md](internals-account-form.md), [internals-compose.md](internals-compose.md): the two big dialogs.
- [recipes.md](recipes.md), [tests.md](tests.md), [traps.md](traps.md).

## Worst traps

1. Every background answer must be checked for staleness on arrival (serial, check id, domain), or a removed account or old dialog gets updated.
2. Never let a dialog close while `sending`; never retry a send automatically.
3. Microsoft accounts work only when the build has `PLUME_MAIL_MS_CLIENT_ID`; otherwise the form blocks them on purpose.
4. Server security comes from the port (993/465 TLS, else STARTTLS): there is no setting for it.
5. Never edit `i18n_more.rs` / `words_more.rs`; add English and French in `i18n.rs` / `words.rs` and regenerate.
