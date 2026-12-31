# mail: features

Read this when you need to know what Plume Mail does for the user, where each behaviour lives, its limits and defaults.

Engine items (`Command::Sync`, `message::build`...) are in `crates/mail-core`; see [../../crates/mail-core/README.md](../../crates/mail-core/README.md).

## Accounts

| Feature | Where | Limits, defaults |
|---|---|---|
| First launch opens "Add an account" by itself | `App::ready` → `App::ask_account(None)` | only when no account exists |
| Several accounts, each with its own worker | `App::start_box` → `Engine::start` | push (IDLE watcher) on unless `PLUME_MAIL_NO_PUSH` |
| Servers filled from the address while typing | `App::field_changed` (field 1, `Account::guess`) | stops once a server field is typed (`own_servers`) |
| Provider advice panel (app password steps, button to the official page) | `AccountForm::advice`, `src/app/words.rs` (`advice`) | Gmail, iCloud, Yahoo, AOL, Fastmail, GMX, Zoho, Proton, Infomaniak, Microsoft (blocked build) |
| Company domains hosted by a provider (MX lookup) | `App::ask_domain`, `App::domain_answered` | asked when leaving the address field; only unknown domains; fills that provider's servers unless typed by hand |
| "Look them up" (autoconfig over HTTPS) | `App::look_up`, `App::use_found` | shown for unknown domains; result displayed with its source, used only on click |
| App password spaces removed | `App::account_written` | only for `app_password` kinds and when every group is ASCII alphanumeric |
| Security chosen from the port | `security` in `src/app/forms.rs` | IMAP 993 → TLS, other → STARTTLS; SMTP 465 → TLS, other → STARTTLS |
| Both servers tried before saving | `App::account_ok` → `check::check` on a thread | refused: error under the form, focus on the password (sign-in) or the faulty server |
| "Add anyway" without network | `App::add_anyway` | offered only when the failure `is_network` |
| Duplicate address refused | `App::account_written` (`account_twice`) | case-insensitive |
| Another address, user or IMAP server given to an account | `account_done` (`same_mailbox`), `App::forget_mailbox` | what this PC kept of the former mailbox is erased, and read again from the new one |
| Editing keeps password when the field is empty | `App::account_written` | name-only change skips the check (`same`) |
| Certificate of a local server remembered | `account_checked` copies `Checked` pins; `account_written` keeps pins while host and port stay the same | `127.0.0.1` / `::1` only |
| Sign in with Microsoft | `App::sign_in`, `App::signed_in` (`OAuth`) | only if the build has `PLUME_MAIL_MS_CLIENT_ID`; otherwise the form says Microsoft is not supported and blocks the password fields (`AccountForm::blocked`); waits up to 600 s; second click cancels |
| Signature per account | `App::ask_signature`, `sheet_ok` (`Sheet::Signature`) | added as `\n\n-- \n<sig>` (`signature_block`) |
| Remove an account | `Action::RemoveAccount` → `Confirm::RemoveAccount` | what was asked of the account is done first: `App::remove_account`, `part_ways` (`src/app/outbox.rs`); then deletes local folder and secret; server untouched |
| Error: dot in the sidebar, card above the messages opening the account settings | `paint_nav`, `paint_list`, `Id::StatusError` | toasted once, and only when that account is not the one shown |

## Mailbox

| Feature | Where | Limits, defaults |
|---|---|---|
| Kept list shown at once, then synced | `App::open_folder` | 500 newest per folder (`engine::LIMIT`) |
| Older messages | row "Show older messages" at the end of the list (`Id::Older`) → `Command::Older` | 500 more each time, kept listed until Plume Mail ends |
| `accounts.json` that cannot be read | `App::start_accounts`, `TIMER_ACCOUNTS` | said in the window and tried again; never taken for "no account", nothing is written over it |
| Automatic check | `TIMER_SYNC`, `SYNC_EVERY_MS` = 180,000 ms | `App::sync(false)` skips accounts whose error `needs_the_person` |
| New mail pushed (IDLE) | `News::Changed` → `TIMER_PUSH` (400 ms) → `Command::Sync` | servers with `IDLE` |
| F5 / sync button | `App::sync(true)` | current folder and every inbox |
| Unread counts per folder | `MailBox::unread`, `paint_nav` | not shown for Drafts, Sent, Trash |
| Conversations (threads) | `App::regroup` with `message::threads` | on by default (`Settings::threads`); key = first message's ID or `uid:<n>`; selecting a head opens it |
| Folder labels translated | `App::folder_label` | special roles only |
| Sent/Drafts list shows the recipients | `paint_row` (`outgoing`) | |
| First words of a message in the list | `App::find_previews`, `preview` | only messages already kept on this PC (read once), on a thread; nothing is asked from the server; 140 chars, without quotes and web addresses; kept in memory |

## Reading

| Feature | Where | Limits |
|---|---|---|
| Message text (HTML turned to text) | `News::Message` → `paragraphs` | 3000 lines (`LINES_MOST`), lines cut every 3000 chars (`LINE_MOST`); note when cut |
| "Shown as plain text" for HTML-only mail | `paint_foot` (`from_html`) | |
| Quoted text folded | `quotes`, `Id::Quote(k)` | with the line that announces it; not when the message is only a quote |
| Mark read on open | engine `Worker::read` | |
| Attachments: click to save | `App::ask_attachment`, `App::save_attachment` | executable kinds (`can_run`) confirmed first; saved file gets `:Zone.Identifier` with `ZoneId=3` |
| Copy text | `Id::CopyText` | whole text to clipboard |
| Links menu: real host then full URL | `App::links_menu`, `links_in`, `real_address` | 20 links; web and mail addresses only |
| Suspicious link confirmed before opening | `needs_a_look` → `Confirm::OpenLink` | userinfo `@`, punycode host, numeric host, longer than 90 chars, or `\` |
| Only http/https open in the browser | `App::open_url` | no whitespace, control or `"` |
| Edit a draft | `App::edit_draft` (button in Drafts folder) | keeps attachments, Bcc, references |

## Writing

| Feature | Where | Limits |
|---|---|---|
| New, reply, reply all, forward | `App::compose` (`Start`) | quote of the first 60,000 chars; reply uses `Reply-To` if any; reply-all removes your own and the sender's address, writes nobody twice, and leaves out what has no address; a reply to your own message goes to its recipients |
| Forward carries attachments | `App::compose` (`Start::Forward`) | from the kept `.eml`; one that cannot be read is named |
| From: choose the account | `App::sender_menu`, `set_sender` (`Id::From`) | only with 2+ accounts, not for a draft, swaps the signature |
| To, Cc, Bcc with suggestions | `update_suggestions`, `accept_suggestion` | from 2 typed chars; 5 shown (from 12 matched) |
| Attachments | `App::attach` | 25 MB in all (`FILES_MOST`); read as soon as chosen, on a thread; the message waits for them to leave |
| Address checks before sending | `sheet_ok` (`Sheet::Compose`) | To required; a badly written Cc or Bcc refused |
| Send, with time to undo | `App::queue` (`src/app/outbox.rs`) | waits `Settings::undo_send` seconds (0, 5, 10, 20; default 5) on this PC, then `Command::Send`; a refusal reopens the message with the reason; closing the window sends first. With 0 the dialog stays (`sending`) until `News::Sent` |
| Copy in Sent | engine `Worker::keep_copy` | tried again on a new connection; if it still fails, a toast says that the message left without a copy (`News::NoCopy`) |
| A send whose last answer was lost | `Trouble::MaybeSent` | the message comes back saying it may have left; never sent again by itself |
| Save draft (button) / close keeps a draft | `App::save_draft`, `App::close_sheet` | needs a Drafts folder; failure keeps the dialog; second Cancel discards |
| Unsent message survives closing | `keep_unsent` every 15 s (`TIMER_KEEP`), on close and when Windows ends; `bring_back_unsent` at launch; when it cannot be written, it is said and the first request to close is refused | see [internals-compose.md](internals-compose.md) |
| `mailto:` links | `App::compose_to` | To, Cc, subject, body; never Bcc or files; refused while a dialog is open (toast) |

## Search

| Feature | Where | Limits |
|---|---|---|
| Filter as you type (subject, names, addresses) | `App::regroup` | all words, accent and case folded |
| Text search in messages | `TIMER_SEARCH` 450 ms after typing ≥ 2 chars → `Command::Search` | kept bodies first, then server `UID SEARCH`; up to 50 older server hits join the list |

## Actions

| Feature | Where | Behaviour |
|---|---|---|
| Several messages at once | `src/app/picks.rs` | Ctrl+click, Shift+click, Shift+arrows, Ctrl+A; the pane says how many and offers the same actions; Esc leaves |
| Undo of a delete, an archive, a move | `src/app/leaving.rs` (`take_out`, `take_back`) | the list changes at once, the server is asked `Settings::undo_move` seconds later (6); Undo in the toast or Ctrl+Z; closing the window asks at once |
| Read/unread, flag | `App::toggle` | `\Seen`, `\Flagged`; from the message, its menu, or the star of its row |
| Archive | `App::archive` | to the folder of role Archive, else All (Gmail); hidden when there is none |
| Move to a folder | `App::move_menu` → `App::file` | any selectable folder of the account; toast with its name |
| Delete | `App::delete` | move to Trash; already in Trash or no Trash: permanent after confirmation; not undoable; selection moves to the next row |

## Look and language

| Feature | Where | Default |
|---|---|---|
| New mail told by Windows | `src/app/notices.rs` (`look_for_new`), `src/sys.rs` (`notify`) | on; inboxes only, only while the window is not in front; sender and subject (can be hidden); a click opens the message |
| A refused message told by Windows | `App::tell_not_sent` | only while the window is not in front, whatever the setting of new mail; the reason, or only the account's address when names are hidden; a message that may have left is told as such, not as refused; a click brings the window back, where the message is open again |
| Keep running with its icon near the clock | `Settings::tray`, `App::place_icon` | off: closing ends the program; on: closing hides the window, the icon opens it, writes or quits |
| Settings page | `paint_settings` (sidebar, Ctrl+,) | accounts, new mail, conversations, undo delay, language, theme |
| Theme system/dark/light | `Action::Theme`, `Settings::dark` | follows Plume Suite, the browser, then Windows |
| Accent | `Settings::accent_color` | Suite accent, else pink `0xff2d55` (light) / `0xff375f` (dark) |
| Language | `Action::Lang`, `i18n::strings` | "auto": Plume Suite's language, else Windows' (`plume_ui::lang`) |
| Update button when a newer suite exists | `App::watch_updates` (`plume_update`) | opens Plume Suite |
| Today line in Plume Suite | `src/app/today.rs` (`publish`) | unread count of inboxes only |
| One window per profile | `already_open` in `src/main.rs` | second launch passes its `mailto:` or `open` |

## Not done (by design or not yet)

No Microsoft accounts without a client ID, no Google OAuth, no filters, no notifications once the program has ended (it does not start with Windows), no HTML layout or images, no encryption of kept mail.
