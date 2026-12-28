# mail: files, settings and secrets

Read this when you change what Plume Mail writes on disk: settings, the unsent message, the profile folder, or where the engine keeps mail.

## Profile folder

`Store::dir`: `%LOCALAPPDATA%\Plume\Mail`; in test builds `PLUME_MAIL_PROFILE`. Contents:

| Path | Written by | Format |
|---|---|---|
| `accounts.json` | `Store::save_accounts` (after add, edit, remove, signature; tried again by `TIMER_ACCOUNTS` when it fails) | see [mail-core data](../../crates/mail-core/data.md) |
| `settings.json` | `Settings::save` (`src/app/settings.rs`) | JSON below |
| `unsent\message.json`, `unsent\<rev>-<k>.bin` | `App::keep_unsent` (`src/app/forms.rs`) | JSON below + raw attachment bytes |
| `unsent-<n>\` | `src/app/outbox.rs` (`queue`, `release`) | the same, one folder per message sent and not accepted yet by the server |
| `<account id>\...` | the engine | folder list, lists, `.eml` bodies |
| `test-secrets.json` | test builds only | secrets |

Passwords and Microsoft refresh tokens: Windows Credential Manager, target `Plume Mail/<account id>` (split in pieces over 2048 bytes). Never in a file in release builds.

## `settings.json`

Only keys the user set in Plume Mail itself are written.

| Key | Type | Default when absent | Effect |
|---|---|---|---|
| `lang` | string: `auto` or a `plume_ui::lang::ALL` code (`en`, `fr`, ...) | Plume's `cfg.lang`, else `auto` | interface language; present means `own_lang` |
| `theme` | `system` / `dark` / `light` | Plume's `cfg.theme`, else `system` | present means `own_theme` |
| `accent` | colour string (`Color::parse`) | none: Plume Suite accent, else the icon pink | read only; the app never writes it |
| `threads` | bool | `true` (written only when `false`) | group conversations |
| `undo_send` | number, seconds | `5` (written only when different) | how long a sent message waits; `0`: none |
| `undo_move` | number, seconds | `6` (written only when different) | how long a delete, archive or move can be undone; `0`: asked at once |
| `notices` | bool | `true` | new mail told by Windows |
| `notice_names` | bool | `true` | with the sender and the subject |
| `tray` | bool | `false` | closing hides the window, the icon stays |
| `win` | `{ "x", "y", "w", "h", "max" }` | none | window placement, saved on close |

Read with a leading BOM tolerated. Written to `settings.json.tmp` then renamed.

Without own values, language and theme follow `%LOCALAPPDATA%\Plume\plume.json` → `cfg` (`lang`, `theme`); the accent from there is ignored (Plume Mail keeps its own pink unless Plume Suite's look sets one through `plume_ui::look::accent`). Test profile (`PLUME_MAIL_PROFILE` set): `plume.json` is not read. `Settings::dark` with no own theme asks `plume_ui::look::dark("system")`.

## `unsent\message.json`

Kept while a compose dialog has unsaved changes or is sending; deleted when nothing needs keeping.

```json
{ "account": "a1", "fields": [to, cc, subject, body, bcc], "sending": false,
  "in_reply_to": "id", "references": ["..."], "draft": ["Drafts", 12] or null,
  "files": ["name.pdf", ...], "bins": ["7-0.bin", ...] }
```

- Attachment `k` is the file `bins[k]` (`<k>.bin` when `bins` is absent: a version before 2.0). One that cannot be read is told to the person (`ComposeForm::lost`).
- Everything goes through `store::write_sure` (temporary file, flushed to the disk, renamed). The former `.bin` are deleted only after the new `message.json`.
- `message-left.json`: the same file renamed, when the disk was too full to note that the message was leaving; read as `sending: true`.
- A file from an older version with 4 fields gets an empty Bcc.
- On launch (`bring_back_unsent`) the message reopens if its account still exists; `sending: true` shows `maybe_sent` ("may have been sent") instead of the "brought back" toast.
- An `unsent\` that cannot be read at launch is renamed to the next `unsent-<n>\` (`App::set_aside`).
- `unsent-<n>\` has the same files (`keep_form`, `kept_form`): `sending: false` while the message waits, `true` once handed to the engine; deleted when the server accepts it or its dialog is open again. Read by `bring_back_outgoing`.
- `App::kept` remembers what was last written (`forms::Mark`) to avoid rewriting every 15 s.

## Today line (`src/app/today.rs`)

`publish(dir, boxes)` sums unread counts of each account's inbox and calls `plume_ui::today::publish_keyed(dir, key, lines)` with key = the total, so it writes only when the total changes. Only a count (`Kind::MailUnread`), never a subject or address. Called from `start_box` and on every `News::Messages`. Where the file lands is decided by `plume-ui`; see [../../crates/plume-ui/README.md](../../crates/plume-ui/README.md).

## Saved attachments

`save_attachment` writes the decoded bytes to the path chosen in the Save As dialog, then writes the stream `<path>:Zone.Identifier` with `[ZoneTransfer]` / `ZoneId=3` (Internet zone) so Windows warns before running it.

## In memory only

`App::opened` (test builds: URLs that would have opened), contacts (rebuilt from the kept lists each time a compose dialog opens or the sender changes), search results, open conversations (`open_threads`), first words (`previews`).
