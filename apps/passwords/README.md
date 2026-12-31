# Plume Passwords

A password vault for Windows: logins, 2FA codes, secure notes and cards, in one encrypted file on this PC.
A light native app of Plume Suite (Rust, Direct2D), in eleven languages: English, French, Spanish, German, Italian,
Portuguese, Dutch, Polish, Turkish, Japanese and Chinese (Plume Suite's language, or one chosen in Settings).

## What it does

- **Vault**: one file, `%LOCALAPPDATA%\Plume\Passwords\vault.ppw`, opened with a master password.
- **Entries**: logins (name, user name, password, website, notes), 2FA codes, secure notes, cards (the number and
  the security code stay hidden until you show them). Favorites, folders, tags, search.
- **2FA codes** (RFC 6238, SHA-1/256/512, 6 to 8 digits): from a secret key, an `otpauth://` address, or a picture
  of the QR code (PNG, JPEG, BMP, GIF; read on this PC). A login can hold its own 2FA key.
- **Generator**: random passwords (length, capital and small letters, digits, symbols, no look-alikes) or
  passphrases (3 to 10 words from a built-in list, separator, capitals, a digit). A strength meter everywhere.
- **Security report**: weak passwords, passwords used for more than one site, logins without 2FA.
- **Copy**: the clipboard is emptied after 30 s (15 s to 2 min), unless you copied something else since. Copied
  secrets, also those copied from a text field of the app, are marked so Windows keeps them out of the clipboard history and the cloud clipboard
  (`ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory` = 0,
  `CanUploadToCloudClipboard` = 0).
- **Auto-type**: press Ctrl+Alt+A (or Ctrl+Shift+L, Ctrl+Alt+P, Ctrl+Alt+G) in a sign-in window: Plume Passwords shows the
  logins that fit its title, the best one chosen already, and Enter types it there (user name, Tab, password, and
  Enter if you want). A web page can copy a site's title, so it never types without your choice; when none fits, all
  logins are listed and none is chosen. The Auto-type button of a login does the same for the window you used last.
  The window is checked before each step: if another one comes to the front, typing stops. Windows lets no program type into
  one run as administrator: Plume Passwords says so.
- **Locks itself** after a few minutes without use (1 min to 1 h, or never), when Windows locks, and from the icon
  near the clock. An item being written is not lost: it waits, encrypted, and comes back at the next unlock, also when Windows was
  restarted meanwhile.
- **Windows Hello**: unlock with face, fingerprint or PIN instead of the master password.
- **Automatic copies**: on the first change of a day, the vault as it was is kept, encrypted (the last 10). Settings go back to
  one of them, and the lock screen offers the newest when the vault's file is damaged or gone.
- **Bin**: a deleted item stays 30 days and can be put back. The last 10 passwords of a login are kept with it.
- **Never a silent failure**: a change that cannot be saved (full disk) is said, kept, and tried again until it is written.
- **Import** the CSV files of Chrome, Edge, Brave, Opera, Firefox, Bitwarden, KeePass, KeePassXC, LastPass, 1Password, Dashlane, Proton Pass, NordPass and Plume Web (columns found by name;
  logins already in the vault are not added twice, but take the 2FA key or notes only the file has; Bitwarden's custom fields and extra addresses go to the notes, and so does a 2FA key this app makes no codes from; the message
  says how many rows were left out). **Export** an encrypted backup; **restore** one (it adds what is missing, newer
  versions win; items of a kind only a newer Plume Passwords knows are left out and counted). **Export a CSV file** to move to another
  password manager: it asks for the master password first, and that file is not encrypted.
- Keeps running near the clock when its window is closed (so auto-type keeps working), and can start with Windows.

```
plume-passwords.exe                 the window
plume-passwords.exe --background    only the icon near the clock (start with Windows)
plume-passwords.exe --unregister    no more start with Windows; a running Plume Passwords quits (uninstall)
```

## Security model

- **Key derivation**: Argon2id, 64 MiB, 3 passes, 1 lane, 16-byte random salt. The parameters are stored in the
  file, so they can be raised later.
- **Two keys**: a random 256-bit data key encrypts the entries (AES-256-GCM, a new 96-bit nonce at each save). The
  key derived from the master password encrypts the data key (AES-256-GCM). Changing the master password makes a
  new salt and a new data key, and the vault and its automatic copies are sealed again; if it cannot be saved, the
  master password stays the one it was.
- **File**: `PPW1` | Argon2 parameters | salt | key nonce | sealed data key | data nonce | sealed JSON. The first 32
  bytes (magic, parameters, salt) are authenticated with the key's seal and the first 92 with the entries' seal: a changed parameter, a flipped byte or a cut file is refused, never
  read with weaker settings. A damaged or hostile file cannot make the app work for long or allocate much: Argon2
  settings above 256 MiB, 10 passes or four times the usual work are refused (backups are opened off the window's
  thread, as the vault is).
- **A vault made by a newer version** that holds kinds of items this one does not know is not opened (saving would
  drop them): the lock screen says a newer Plume Passwords is needed.
- **Writes** go to a temporary file first (`vault.ppw.tmp`), flushed to the disk, which then replaces the vault in
  one step.
- **In memory**: keys and decrypted text are wiped when the vault locks or the app quits (`zeroize`); every block of
  memory the app gives back to Windows is wiped first (`src/alloc.rs`), so the short-lived copies made while saving,
  opening or importing do not stay behind; the native text fields are emptied when they close and when the vault locks. Secrets are never
  written to logs.
- **Windows Hello**: when turned on (Hello must confirm it), a copy of the data key is sealed by Windows for this
  user account only (DPAPI, with an app-specific entropy) in `hello.bin`; unlocking asks Windows Hello
  (`UserConsentVerifier`) before that copy is unsealed. Note the limit: DPAPI protects against other accounts and
  other PCs, not against a program already running as you. Turning Hello off overwrites and deletes `hello.bin`.
- **Backups** are vault files: they open only with the master password they were made with.
- **What goes online: nothing.** Plume Passwords makes no network connection. (The test socket below exists only
  in test builds, on 127.0.0.1.)

## Files

`%LOCALAPPDATA%\Plume\Passwords\`: `vault.ppw` (the vault), `hello.bin` (only with Windows Hello on),
`copies\` (the last 10 automatic copies, sealed like the vault), `form.bin` (an item being written when Windows closed the
session, sealed; gone at the next unlock), `settings.json` (nothing secret: lock delay, shortcut, generator options, theme, language).

## Code

| File | What |
| --- | --- |
| `src/vault.rs` | entries, file format, Argon2id + AES-256-GCM, merge of backups |
| `src/copies.rs` | the automatic copies |
| `src/alloc.rs` | the memory allocator: every freed block is wiped first |
| `src/totp.rs` | base32, `otpauth://` addresses, RFC 6238 codes |
| `src/qr.rs` | picture decoding (Windows Imaging Component) + QR reading (`rqrr`) |
| `src/generator.rs` | password and passphrase generator, word list, strength meter |
| `src/csv.rs` | CSV import and export |
| `src/clip.rs` | copying with the history/cloud marks, clearing |
| `src/field.rs` | Windows' text fields: copies of a secret made there, emptying |
| `src/autotype.rs` | typing into the window in front (`SendInput`, Unicode), matching a window title |
| `src/hello.rs` | DPAPI and Windows Hello |
| `src/sys.rs` | icon near the clock, start with Windows, global shortcut, Windows lock notice |
| `src/ui/` | the window: lock screen, list, details, form, generator, report, settings |
| `src/i18n.rs` | French texts |
| `src/i18n_more.rs` | the nine other languages (generated from `tools/i18n/<language>/passwords.json`: do not edit) |
| `src/test_hook.rs` | test socket (feature `test-hook` only) |

## Tests

```
cargo test -p plume-passwords
```

Vault round trip, wrong password, tampered or cut files, change of master password, data-key unlock, backup
merge; TOTP against the RFC 6238 test vectors (SHA-1, SHA-256, SHA-512) and `otpauth://` parsing; a QR code read
from a picture file; CSV files of Chrome/Edge, Firefox and Bitwarden; the generator's options and the word list;
the strength meter; DPAPI round trip; auto-type matching; every interface text has its French; no secret left in
freed memory after saving, opening or reading a CSV file (a test allocator looks into every freed block); a backup
saved next to a file of the same name ending in `.tmp` leaves that file alone; hostile Argon2 settings refused at
once; a backup from a newer version (known items kept, the others counted); Bitwarden logins with several
addresses; auto-type stops when another window comes to the front between two steps (fake input).

The window's own script, `tests/ui/run.py`, plays long days of a vault made for it, through the test socket of a test build.

The real clipboard is tested only when asked (it saves your clipboard and puts it back exactly):

```
PLUME_PASSWORDS_CLIPBOARD_TEST=1 cargo test -p plume-passwords clip::
```

**Test builds** (`cargo build --profile fast -p plume-passwords --features test-hook`) are driven through a JSON
socket on 127.0.0.1 (`src/test_hook.rs` lists the commands; answers show secrets only as lengths). Environment:

| Variable | Effect |
| --- | --- |
| `PLUME_PASSWORDS_DIR` | data folder (vault, settings, hello.bin) instead of `%LOCALAPPDATA%\Plume\Passwords` |
| `PLUME_PASSWORDS_TEST_PORT` | opens the test socket; no global shortcut is registered; a second instance may run |
| `PLUME_PASSWORDS_NOACTIVATE` | the window never takes the focus |
| `PLUME_PASSWORDS_FAKE_INPUT` | auto-type writes what it would type to this file (lengths only), types nothing |
| `PLUME_PASSWORDS_FAKE_ADMIN` | every window counts as run as administrator |
| `PLUME_PASSWORDS_FAKE_CLIPBOARD` | copying is only noted, the clipboard is not touched |
| `PLUME_PASSWORDS_FAKE_HELLO` | `yes`/`no`: Windows Hello's answer, without asking |
| `PLUME_PASSWORDS_RUN_KEY` | registry key used for "Start with Windows" |
| `PLUME_TEST_FILES`, `PLUME_TEST_SAVE` | what the open and save dialogs answer (plume-ui) |
| `PLUME_SUITE_LANG`, `PLUME_SUITE_THEME` | language and theme |
