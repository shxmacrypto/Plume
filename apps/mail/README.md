# Plume Mail

A fast, native mail app for Windows 10 and 11, with the look of Plume. Part of Plume Suite.

- Hand-built interface in Rust: Win32, Direct2D and DirectWrite. No web view. One small program, about
  60 MB of memory, open in under a fifth of a second.
- Works with standard mail accounts: IMAP to read, SMTP to send, over TLS (1.2 or later) done by Windows itself.
- Messages never go through an embedded browser. An HTML message is shown as readable text: no remote image
  is loaded (so nobody learns that you opened it) and nothing runs.
- Your password is kept by Windows' Credential Manager, encrypted for your Windows session. It is never written
  to a file, and never sent on a connection that is not encrypted.
- The mailbox is kept on this PC: folders, lists and the messages you have read open without a connection.
- English and French; dark and light.

## Accounts

| | |
|---|---|
| Gmail, Google Workspace | With an *app password* (your usual password does not work). The form explains it and opens Google's page. Some organizations do not allow app passwords |
| Yahoo, AOL, iCloud, Fastmail | With an *app password*, explained in the same way |
| Proton Mail | Through Proton Mail Bridge, running on this PC (paid Proton plans) |
| GMX, Zoho | IMAP has to be turned on in their settings first; the form says where |
| Infomaniak | With the password made for this device |
| Bell, Orange, Free and the others | Your address and password. The servers are filled in, or guessed from the address, and can be corrected. *Look them up* asks the domain itself (autoconfig), over HTTPS, and shows its answer before using it |
| **Outlook.com, Hotmail, Live, MSN, Microsoft 365** | **Not yet.** Microsoft only lets apps in through its own sign-in page, and Plume Mail has no application ID there. The form says so at once, for these addresses and for a company whose domain receives its mail at Microsoft; no password is asked or tried |

*Add* tries both servers before anything is kept: a wrong password or server is explained in the form, and nothing is
written until both accept.

## What it does

| | |
|---|---|
| Mailbox | Several accounts, folders, the 500 most recent messages of a folder and, on demand, the older ones, unread counts, flags, attachments |
| New mail | Arrives by itself within seconds on servers that support it (IMAP IDLE); others are checked every three minutes and with F5. A Windows notification tells it while you are in another window (settings: none, or without the sender and the subject); a click opens the message |
| Conversations | Messages that answer each other share one line with a count; choosing it opens the older ones under it |
| Reading | Wrapped text in a comfortable column, quoted text folded, HTML turned into text, attachments saved where you want, links listed with the server they really lead to |
| Writing | New message, reply, reply to all, forward (attachments included), Cc and Bcc (hidden from the recipients, kept in your Drafts and Sent copies), attachments (25 MB in all), the sender among your accounts, a signature per account, address suggestions from the people already in your mail, a copy in the Sent folder |
| Undo send | A sent message waits a few seconds on this PC (5, or 10, 20, none in the settings): *Undo* or Ctrl+Z brings it back. Closing the window sends it first |
| Drafts | A message you close before sending is kept in the server's Drafts folder; *Edit the draft* reopens it, sending removes it. Closing the window keeps it on this PC, and the next launch brings it back |
| Actions | Read or unread, flag, archive, move to a folder, delete (to the Trash, then for good after a confirmation); with a right click, without opening the message. *Undo* or Ctrl+Z for a few seconds after a delete, an archive or a move |
| Several messages | Ctrl+click, Shift+click, Shift with the arrows or Ctrl+A choose several; the same actions then apply to all of them |
| Near the clock | If you want (settings), closing the window keeps Plume Mail running near the clock, and new mail is still told |
| List | Sender with an initial, date, subject, and the first words of the messages already read on this PC (nothing is downloaded for them) |
| Search | Subject and people as you type, then the text of the messages: those kept on this PC, and the server (which also finds older ones) |
| One window | A second launch brings the first forward; `plume-mail.exe "mailto:..."` opens a message there |

## What it does not do

- No Microsoft accounts yet (see above), and no *Sign in with Google*: Google only gives it to apps after a paid
  security audit.
- No calendar, no filters. It does not start with Windows, and nothing is told once it has been quit.
- HTML messages lose their layout and images, on purpose: nothing is downloaded or run.
- Old messages in Asian encodings other than UTF-8 may not be readable.
- Messages kept on this PC are ordinary files of your Windows account: they are not encrypted by Plume Mail.

## Security

- Passwords: Windows' Credential Manager only, under `Plume Mail/<account>`; removing an account removes it.
- TLS 1.2 or later, the certificate checked by Windows (trusted, not expired, the right name). There is no way to
  accept a bad one, except for a program of this very PC (`127.0.0.1`, as Proton Mail Bridge): its own certificate is
  remembered when you add the account, and only that one is accepted afterwards.
- STARTTLS is required when it is used: a server that does not offer it, or that slips answers in before the
  encryption, gets neither a password nor a message.
- What servers and messages send is limited in size, depth and time, and the parsers are fed with hostile data in the
  tests.
- Attachments: names without folders, forbidden characters or reserved names; the real extension always in sight; a
  warning for files that can run a program; what is saved is marked as coming from the Internet.
- Links open only `http` and `https` addresses in the browser; one that hides its server is shown again first. A
  `mailto:` link can give recipients, a subject and a text; never an attachment nor a hidden recipient.
- A password that is refused is not tried again by itself. Nothing is logged.

## Build

Rust (stable, `x86_64-pc-windows-gnu`) with `windres` and `dlltool` on the `PATH`, as for Plume Web.

```bash
cargo build --release -p plume-mail
```

The program is `target/release/plume-mail.exe`. *Sign in with Microsoft* is written and tested, and waits for Plume
Mail's application ID at Microsoft (a public value, not a secret): `PLUME_MAIL_MS_CLIENT_ID` when building. Without
it, the account dialog says that Microsoft accounts are not supported yet.

## Use

At the first launch Plume Mail asks for an account: your name, your address, your password (or app password). The
settings page holds each account's settings and signature, conversations on or off, the time to undo a send, the theme and the
language.

| Keys | Action |
|---|---|
| Up, Down, Home, End | previous, next, first, last message |
| Left, Right | close, open the conversation |
| Space, Page Down, Page Up | scroll the message |
| Ctrl+N | new message |
| Ctrl+R, Ctrl+Shift+R, Ctrl+L | reply, reply to all, forward |
| Ctrl+Enter | send |
| Tab, Shift+Tab | next and previous field of a dialog |
| Up, Down, Enter (in To, Cc or Bcc) | choose a suggested address |
| Esc (writing a message) | close it; it is kept in Drafts |
| Delete | delete |
| Ctrl+Shift+A, Ctrl+Shift+V | archive, move to a folder |
| Ctrl+click, Shift+click, Shift+Up, Shift+Down, Ctrl+A | choose several messages |
| Ctrl+Z | bring back a sent message that has not left yet, or what was just deleted, archived or moved |
| Ctrl+, | settings |
| Ctrl+U, Ctrl+D | mark unread or read, flag |
| Ctrl+F, Ctrl+E, Ctrl+K | search the folder |
| F5 | check for new mail |

Data lives in `%LOCALAPPDATA%\Plume\Mail`: `accounts.json` (no password in it), `settings.json`, `unsent` (a message
being written when the window closed, or on its way) and one folder per account with the lists and the messages already read
(`.eml` files). Removing an account in the settings deletes that folder and the saved password; nothing changes on the
mail server.

## Tests

```bash
cargo test -p mail-core -p plume-mail
```

The end-to-end scenarios drive the real window against a mail server that lives inside the test: see
[tests/ui/README.md](tests/ui/README.md).

## Layout

```
src/app/     the window: state, events, painting, dialogs, what it explains, settings, strings
tests/ui/    the end-to-end scenarios, their mail server and their fake Microsoft sign-in page
```

The interface kit is [`crates/plume-ui`](../../crates/plume-ui), shared with the other apps. Everything that talks
to mail servers, reads and writes messages and keeps the mailbox on disk is in
[`crates/mail-core`](../../crates/mail-core), which has no interface.
