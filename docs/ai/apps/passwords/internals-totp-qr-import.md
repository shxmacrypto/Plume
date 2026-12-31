# passwords: 2FA codes, QR pictures, CSV import and export

Read this when you touch `src/totp.rs`, `src/qr.rs` or `src/csv.rs`: accepted 2FA formats, code computation, picture decoding, CSV column names and import rules.

## TOTP (`src/totp.rs`, RFC 6238)

`Totp { secret: Zeroizing<Vec<u8>>, algo: Algo, digits: u32, period: u64, issuer, account }`; `Algo` = `Sha1 | Sha256 | Sha512`.

`Totp::parse(text)` (trimmed):
- Starts with `otpauth://` (case-insensitive, checked with `str::get(..10)` so a multibyte char at byte 10 cannot panic): `parse_uri`.
- Else the whole text is a base32 secret; defaults SHA-1, 6 digits, 30 s.

`base32`: RFC 4648 alphabet, case-insensitive; spaces, tabs, `-` and `=` skipped; any other char refuses; empty result refuses.

`parse_uri`:
- type must be `totp` (an `otpauth://hotp/…` is refused);
- label percent-decoded (`+` becomes space); `Issuer:Account` split at the first `:`;
- query keys (case-insensitive): `secret` (base32, required), `issuer` (non-empty value overrides the label's), `algorithm` (`SHA1`, `SHA256`, `SHA512`, else refused), `digits` (6..=8, else refused), `period` (1..=300, else refused); others ignored.

`code_at(unix)`: counter = `unix / period` big-endian u64, HMAC, dynamic truncation (offset = last byte & 0x0f), modulo `10^digits`, zero-padded. `left(unix)` = seconds to the next code, `left_ms(ms)` the same in milliseconds (the bar). `grouped` splits in two halves: "123 456", "1234 5678". Checked against RFC 6238 appendix B vectors for all three hashes.

Where it shows: list rows of entries with a parsable `totp` show the grouped code; the details show the code in 26 px mono, a countdown bar (`paint::time_bar`: its length comes from the milliseconds, it fades to orange between 6 s and 5 s left) and "{n} s"; the 1 s tick repaints, and the timer `GLIDE` in between while the bar is on the screen. A `Login` may hold a 2FA key; the "2FA codes" view shows `Kind::Totp` entries and logins whose key gives codes (`Entry::has_code`, also used by the security report and the login's security). On save, a non-empty key that does not parse is refused, unless the saved item already has it: "This 2FA key is not valid: paste the secret or the otpauth:// address." An empty title of a `Kind::Totp` entry takes the issuer.

## QR from a picture (`src/qr.rs`)

"From a QR picture…" in the form (`Hit::QrImage`, `App::qr_into_form`) opens `dialogs::pick_files` ("A picture of the QR code"), first file only.

1. `gray(path)`: WIC (`CoInitializeEx` MTA, failure ignored), `CreateDecoderFromFilename`, frame 0, convert to `GUID_WICPixelFormat8bppGray`. Refused if a side is 0 or over 4096 px.
2. `read_gray`: `rqrr::PreparedImage::prepare_from_greyscale`, every grid decoded.
3. `otpauth_from_file`: first text starting (case-insensitive) with `otpauth://totp/`. Errors: `"unreadable picture"`, `"no QR code"`, `"not a 2FA code"`, shown as "Could not read that picture.", "No QR code found in that picture.", "That QR code is not a 2FA key."

On success the form's `totp` gets the address; empty title takes the issuer, empty user name takes the account; toast "2FA key read from the picture." Nothing leaves the PC.

## CSV import (`src/csv.rs`, `App::import_csv`)

Entry: Settings, "Import passwords" (`Hit::Action("import")`, picker "A CSV file of passwords"), or the test command `import`. The file is read as bytes; `text_of(bytes, page)` gives its text in a `Zeroizing<String>`: UTF-8 as it is, UTF-16 with its byte order mark, else the code page of the PC (what Excel writes as "CSV"). A file that is none of them whole, or a UTF-8 file with broken letters, is refused: "Could not read that file."

`separator(text)`: comma, semicolon or tab, the first of them found in the first line. `rows(s, sep, backslash)`: strips a leading BOM; handles quotes, doubled quotes, separators and line breaks inside quotes; a quote opens a cell only at its beginning; drops `\r` outside quotes; drops rows that are one blank cell. `backslash`, for KeePass only (`is_keepass`: its column names): inside quotes `\"` is a quote and `\\` a backslash. A text that ends inside quotes gives `Refused::Damaged` ("Could not read that file.").

`parse(text)`: header row lowercased and trimmed; columns found by name, any order:

| Field | Header names |
|---|---|
| url | `url`, `login_uri`, `website`, `origin`, `web site`, `uri` |
| username | `username`, `login_username`, `user`, `login`, `user name`, `login name`, `email` |
| password | `password`, `login_password` |
| title | `name`, `title`, `account` |
| notes | `note`, `notes`, `extra`, `comment`, `comments` |
| 2FA | `login_totp`, `totp`, `otp`, `otpauth`, `otpsecret`, `otpurl`; a key without codes here (Steam, a counter, 5 digits) goes to the notes under the column's name |
| folder | `folder`, `grouping`, `group`, `category`, `vault` |
| favorite | `favorite`, `fav` (`1`, `true`, `yes` = on) |
| tags | `tags` (separated by `,` or `;`) |
| kind | `type`: `note`/`securenote` → `Note`, `card` → `Card`, anything else → `Login` |
| extra notes | `fields` (Bitwarden custom fields, appended to notes after a blank line) |
| modified | `timepasswordchanged` (Firefox, milliseconds; clamped to now) |

- No `password` column and no `type` column: `Refused::Columns`, toast "This CSV file has no password columns."
- Passwords and notes keep their spaces; other cells are trimmed.
- `login_uri` (Bitwarden) may hold several addresses separated by commas: the first is the URL, the others go to the notes (after existing notes and fields, one per line). A browser's `url` keeps its commas.
- Title: name column, else `host_of(url)` (host without `www.`, lowercased, port kept, user info dropped), else the user name.
- Kept if useful: a login needs a password, a 2FA key or notes; other kinds need notes or a title. Others count in `skipped`.
- Card fields (number, CVV…) are not read from any column: a Bitwarden card becomes a `Card` with only title, notes and folder, and NordPass's columns go to the notes.

Merge into the vault (`App::import_csv`): an entry equal by `csv::same_login` (both logins, same `host_of(url)`, or the same name when there is no address, same user name, same password, no two different 2FA keys; or two notes, or two cards, with the same name, text, address, user name and password) is counted as there already, and `csv::complete` adds to it what only the file has (2FA key, notes, folder, favorite); folders added; vault saved. Toast: "Imported: {n}. Already in the vault: {d}. [Left out (no password or notes): {s}.] Delete the CSV file: it holds your passwords in clear." When the vault could not be saved, the message says to keep the file instead.

The UI says "a browser or another password manager"; the layouts tested are in `csv::tests` (`other_password_managers`). Columns not known go to the notes as "Name: value", except the technical ones (`TECHNICAL`). LastPass notes (`http://sn`) become notes; Proton Pass's `email` is the user name when there is no other, else it goes to the notes.

## CSV export (`csv::write`, `App::export_csv`)

Settings, "Move to another password manager": `Modal::ExportCsv` asks for the master password (`App::prove`, a thread, `Vault::check`), then the place (`Pick::Csv`). Refused in the vault's folder or below. `write_atomic`; the text is in a `Zeroizing<String>`.

Columns: `name,url,username,password,note,totp,folder,tags,favorite,type`. Every cell in quotes, quotes doubled, lines end with `\r\n`, UTF-8 without a byte order mark. `type`: `login` (2FA codes too), `note`, `card`; a card's holder, number, expiry and security code are lines at the head of its `note`. Cells beginning with `=` are written as they are: a password must be read back exactly. The bin, earlier passwords and empty folders are not in it. `csv::parse` reads it back (test `what_is_written_is_read_back`).
