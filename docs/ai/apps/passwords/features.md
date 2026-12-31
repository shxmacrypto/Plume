# passwords: features

Read this when you need to know what the user can do, which item does it, and its limits and defaults.

## Vault and locking

| Feature | Item | Limits, default |
|---|---|---|
| Create a vault | `App::create` (thread) → `Vault::create_new` | master password 8+ chars, typed twice; "Use at least 8 characters.", "The two passwords are not the same."; a vault that appeared meanwhile is opened instead (unlock screen) |
| Unlock with the master password | `App::unlock` (thread) → `Vault::unlock` | errors: wrong, newer version, damaged |
| Unlock with Windows Hello | `App::hello_unlock` | button only when `hello.bin` exists; [details](internals-vault-crypto.md) |
| Lock button, Ctrl+L, tray "Lock" | `App::lock` | clears a copied secret at once |
| Lock after idle | `App::tick` | 10 min default; 1, 5, 10, 30, 60 min or never |
| Lock when Windows locks | main hook, `WTS_SESSION_LOCK` | on by default |
| Change master password | `Modal::ChangePassword` → `App::change_password` (thread) → `App::password_changed` | current password checked; new 8+ chars twice; new data key; Hello copy refreshed; all or nothing (cannot be saved: the old password stays, and the message says so); the automatic copies follow, exported backups keep their old password |
| A change that cannot be saved | `App::changed`, `App::save_again`, `Vault::unsaved` | "Not saved yet" in the title bar (a press tries again now); tried again every 5 s, also when locked; nothing is lost by locking |
| A file put in the vault's place by another program (sync, backup) while it is open | `Vault::write`, `Vault::kept`, `App::tick` | kept before it is written over: another state of the vault among the automatic copies, another vault as `vault-other-{n}.ppw`; said in a message |
| Automatic copies | `src/copies.rs`, `Modal::Copies` | the vault as it was before the first change of each day, encrypted, last 10; "Go back…" in Settings; offered on the lock screen when the vault is damaged or gone |

## Entries

Kinds (`vault::Kind`): `Login` (name, user name, password, website, 2FA key, folder, tags, notes), `Totp` (name, account, 2FA key, folder, tags, notes), `Note` (name, folder, tags, notes), `Card` (name, cardholder, number, expiry, CVV, folder, tags, notes). Fields per kind: `ui::form_fields`.

| Feature | Item | Notes |
|---|---|---|
| New item menu ("+" button) | `Hit::New`, `Hit::NewKind`, `App::new_entry` | Ctrl+N = new login. A new login gets a generated password; in a folder view the folder is preset; in Favorites it is a favorite |
| Change kind of a new item | `Hit::Kind` (only while `Form.new`) | leaving Login clears the password; back to Login generates one |
| Edit | `App::edit_selected`, `App::save_form` | empty name falls back to the site host (login) or the issuer (2FA); else "Give it a name."; tags split at commas; `modified` updated. What is typed survives the shortcut's list and a lock (`App.aside`, `App.sealed`); leaving the form or quitting says "Save or cancel your changes first."; Esc asks once before it drops what was typed (`Form.esc`); Windows signing out keeps it in `form.bin`, it comes back at the next unlock |
| Delete | `Modal::Delete` → `App::delete` | to the bin ("It goes to the bin and stays there 30 days."); next visible item selected |
| Bin | `View::Bin`, `Data::throw`, `take_back`, `purge_old` | Put back, Delete for good, Empty the bin (both ask first); emptied of what is older than 30 days (`BIN_DAYS`); its items are in no list, search, report or auto-type |
| Earlier passwords | `Entry::remember`, `Hit::CopyOld` | the last 10 (`HISTORY`) of a login, with until when; hidden, copied one by one |
| Favorite | `Hit::Fav`, `App::toggle_fav` | favorites sort first |
| Folders | `Modal::NewFolder`, `Modal::DeleteFolder` (right click a folder) | removing a folder keeps its items, without folder; folders named by items appear even if not created; the list scrolls when it is long |
| Search | `F::Search`, `App::visible` | every word must be in title, user name, URL, folder, tags or cardholder (never secrets); first match auto-selected; Ctrl+F; Esc clears; Up/Down choose in the list; Enter copies the selected password |
| Views | `View` | All, Favorites, Logins, 2FA codes (also logins whose key gives codes), Secure notes, Cards, each folder, with counts |
| Show secrets | `Hit::Show` | password, card number, CVV hidden by default (card shows last 4 digits) |
| Copy any field | `Hit::Copy` | [clipboard](internals-memory-and-clipboard.md); in the list Ctrl+C or Enter copies what the item is kept for (`App::copy_main`: password, card number, 2FA code), Ctrl+B the user name, Ctrl+T the 2FA code |
| Open website | `Hit::OpenUrl` | only http(s) |
| 2FA codes | `src/totp.rs` | live code, countdown (a bar that glides, `paint::time_bar`); [TOTP](internals-totp-qr-import.md) |
| 2FA from a QR picture | `App::qr_into_form` | PNG, JPEG, BMP, GIF…, up to 4096 px |
| Security of a login | `App::paint_health` | under its fields: strength of the password, how many other items use it, whether it has a 2FA key |

## Generator, report

- Generator page ([generator](internals-generator.md)): password 6..64 chars or passphrase 3..10 words; "New", "Copy"; bits of randomness; options saved.
- Security report (`App::compute_report`, `paint_report`): three tiles that choose the list under them (`Hit::Choice("report", i)`, `App.report_tab`; the first with something, to begin with): "Weak passwords" (very weak in red), "Reused passwords" (groups sharing one password), "Logins without 2FA"; a row opens the item. "All good: no weak or reused passwords." when none. Recomputed after any change.

## Auto-type

Global shortcut (default Ctrl+Alt+A, on) and the "Auto-type" button; always a pick list first for the shortcut; Enter after the password off by default. [Auto-type](internals-autotype.md).

## Import, backup, restore

- CSV import (Chrome, Edge, Brave, Opera, Firefox, Bitwarden, KeePass, KeePassXC, LastPass, 1Password, Dashlane, Proton Pass, NordPass, Plume Web; a column without a place of its own goes to the notes under its name): logins already there skipped, but what the file knows more (2FA key, notes, folder) is added to them; the message tells counts and to delete the CSV, or to keep it when the vault could not be saved.
- The names of the columns tell what separates the cells: comma, semicolon (a file saved again by Excel in French or German) or tab (`csv::separator`).
- CSV export ("Move to another password manager", `Modal::ExportCsv` → `App::prove` (thread) → `App::export_csv`): asks for the master password, says the file is not encrypted; columns `name,url,username,password,note,totp,folder,tags,favorite,type`, every cell in quotes; a card's data is in its note; without the bin and the earlier passwords; refused inside the vault's own folder.
- Encrypted backup export: a `.ppw` opening with the current master password.
- Restore: adds missing items, newer versions replace older ones; items of unknown kinds counted and left out.

## App behaviour

| Feature | Default |
|---|---|
| Keep running near the clock when the window is closed | on |
| Start with Windows (Run key, `--background`) | off until turned on (state read from the registry) |
| Theme system/dark/light | system |
| Language: System or one of `plume_ui::lang::ALL` | system |
| Tray icon: click shows; menu Open, Lock, Quit | always |
| Version line "Plume Passwords {version}" and "Nothing is sent anywhere: the vault stays on this PC." at the bottom of Settings | |
