# passwords: vault file format, key derivation, encryption

Read this when you touch `src/vault.rs` or `src/hello.rs`: the `.ppw` byte layout, Argon2id parameters, the two AES-256-GCM seals, what is authenticated, how saving, changing the master password, backups and Windows Hello work.

## Keys

| Key | Size | Made by | Protects |
|---|---|---|---|
| data key | 32 bytes | `vault::random(32)` (OS RNG, `aes_gcm::aead::OsRng`) in `Vault::create` and `vault::new_key` | the JSON of the entries |
| key-encryption key (KEK) | 32 bytes | `derive(pw, salt, kdf)`: Argon2id, version `0x13`, output 32 bytes | the data key |
| Hello copy | 32 bytes | the data key sealed by DPAPI (`hello::protect`) | lets Windows Hello unlock without the master password |

The data key and KEK live in `Zeroizing<[u8; 32]>`. `Vault.key` is `Option<Zeroizing<[u8;32]>>`; `Vault::unlocked` is `key.is_some()`.

## Argon2id parameters

`vault::KDF: (u32, u32, u32)` = (memory KiB, passes, lanes).

| Build | Value | Note |
|---|---|---|
| normal | `(64 * 1024, 3, 1)` = 64 MiB, 3 passes, 1 lane | comment: "about a third of a second on a usual PC" |
| `cfg(test)` | `(1024, 1, 1)` | fast unit tests |

New files always get `KDF`. Opening reads the parameters from the file header and checks them with `kdf_allowed` before running Argon2:

- memory in `8..=256*1024` KiB (8 KiB to 256 MiB)
- passes in `1..=10`
- lanes in `1..=16`
- `memory * passes <= 4 * 64 * 1024 * 3` (= 786,432; four times the normal work)

Refused parameters return `Error::Corrupt` at once (Argon2 never runs). Reason (test `hostile_kdf_settings_are_refused`): a backup asking 1 GiB and 64 passes froze the window for a minute or killed the app. `Params::new` or `hash_password_into` failing also maps to `Error::Corrupt`.

## File layout (`vault.ppw`, backups `*.ppw`)

Little endian. `HEAD = 4 + 12 + 16 + 12 + 48 = 92`.

| Offset | Len | Field |
|---|---|---|
| 0 | 4 | magic `MAGIC` = `b"PPW1"` |
| 4 | 4 | Argon2 memory KiB (u32 LE) |
| 8 | 4 | passes (u32 LE) |
| 12 | 4 | lanes (u32 LE) |
| 16 | 16 | salt (random per header) |
| 32 | 12 | key nonce (random per header) |
| 44 | 48 | sealed data key: 32 bytes ciphertext + 16 bytes GCM tag |
| 92 | 12 | data nonce (random at every save) |
| 104 | rest | sealed JSON: ciphertext + 16-byte tag |

`Header::parse` refuses (`Error::Corrupt`) a file shorter than `HEAD + 12 + 16` = 120 bytes or without the magic.

## The two seals (`seal`, `open`: `Aes256Gcm`)

| Seal | Key | Nonce | Associated data | Plaintext |
|---|---|---|---|---|
| data key | KEK | bytes 32..44 | bytes 0..32 (magic, parameters, salt) | 32-byte data key |
| entries | data key | bytes 92..104 | bytes 0..92 (whole header) | `serde_json::to_vec(&Data)` |

Consequences: changing a parameter or the salt breaks the key seal (wrong KEK and AAD mismatch) and the data seal; flipping a byte anywhere fails one of the tags; a cut file fails. Any GCM failure on the key seal is reported as `Error::Wrong` (a tampered header and a wrong password look the same); a GCM failure on the data seal is also `Error::Wrong`; JSON that does not parse is `Error::Corrupt`.

The data nonce is a fresh 96-bit random value at each `Vault::sealed`; the header (salt, key nonce, sealed key) stays the same between saves until the master password changes.

## JSON inside (`Data`)

```json
{"entries":[{"id":"9f3c0a1b2c3d4e5f","kind":"login","title":"Mail","folder":"","tags":[],"favorite":false,
  "username":"","password":"","url":"","notes":"","totp":"","card_holder":"","card_number":"","card_expiry":"",
  "card_cvv":"","created":1700000000,"modified":1700000000,
  "history":[{"password":"","until":1700000000}],"deleted":0}],"folders":["Work"],"bin":[]}
```

- `Entry` and `Data` are `#[serde(default)]`: a missing field reads as empty; unknown fields are ignored (and dropped at the next save).
- `kind` is `Kind` with `rename_all = "lowercase"`: `login`, `totp`, `note`, `card`.
- `id`: 8 random bytes as 16 lowercase hex chars (`new_id`). `created`/`modified`: Unix seconds (`vault::now`).
- `history`: the last `HISTORY` = 10 passwords, newest first. `bin`: whole entries with `deleted` set, kept `BIN_DAYS` = 30 days (`Data::purge_old` at unlock and at each change). An older version ignores and drops both at its next save.
- `folders` lists folders made by the user, also empty ones; folders named by entries are added at display time (`App::folders`).

## Reading: `decrypt` and `decrypt_all`

`decrypt(file, key)` parses entries as `serde_json::Value` first. An entry whose `kind` string is not a known `Kind` is skipped and counted (`left_out`): a later version made it. Any other entry that fails to deserialize wipes what was read and returns `Error::Corrupt`.

- `decrypt_all` (the vault itself): any `left_out > 0` returns `Error::Newer` and wipes the data. Reason (comment): saving would drop the unknown items. The lock screen shows "This vault needs a newer Plume Passwords."
- `Vault::read_other` (a backup): returns `(Data, left_out)`; known items are restored, the rest counted in the toast.

## Operations of `Vault`

| Function | What it does |
|---|---|
| `Vault::new(path)` | locked, empty |
| `exists` | `path.is_file()` |
| `create(pw)` | new data key, new `Header::new` (new salt and key nonce), empty `Data`, `save`. Replaces any file there (tests, fixtures) |
| `create_new(pw)` | the window's way: `Error::Exists` if a file is already at the path (a vault restored meanwhile is never replaced by an empty one), else `create` |
| `unlock(pw)` | read file (or what is still unsaved), parse header, `Header::data_key` (checks `kdf_allowed`, runs Argon2, opens the key seal), `decrypt_all`; a data seal that fails after the password opened the key is `Corrupt`, not `Wrong` |
| `unlock_with_key(key)` | same without Argon2 (Windows Hello). Wrong key gives `Error::Wrong` |
| `check(pw)` | true if the password opens the key seal; unlocks nothing (used by the change-password dialog) |
| `key()` | a clone of the data key (for `hello::enable`) |
| `set_aside(plain)`, `read_aside(sealed)` | a few bytes (the form being filled) sealed with the data key for the time of a lock: nonce, then ciphertext and tag; AAD `PPW1 aside`. In a file only when Windows closes the session: `form.bin`, removed at the next unlock |
| `lock()` | drops key and header, `Data::wipe` |
| `sealed()` | the full file bytes as they would be written now (also used for backups) |
| `save()` | `sealed`, a look at the file there (below), the day's automatic copy if there is none yet, then `write_atomic`. On failure the sealed bytes stay in `pending` (`unsaved()`) and go to `vault-unsaved.ppw` if possible (`rescued()`) |
| `retry()` | writes `pending` again; works while locked |
| `copies()`, `go_back(path)` | the automatic copies this vault can read; becoming one of them, after keeping the present state as a copy (nothing changes if that fails) |
| `change_password(pw)` (tests only) | `new_key(pw)` then `set_key`. The old file, old backups and the old Hello copy no longer match the vault |
| `vault::new_key(pw)` | a `NewKey` (new data key + new header; Argon2): made on a thread by the window |
| `set_key(k)` | seals the open vault with a `NewKey` and saves; if that fails, the old header and key come back; then seals the automatic copies with the new key; `Error::Wrong` if locked |
| `read_other(path, pw)` | open another `.ppw` file with its own password |

`Drop for Vault` wipes the data.

## A file changed by something else

`Vault.seen` is the SHA-256 of the file as last read (`look`) or written. In `Vault::write`, a file that is not that one is kept first by `keep_other`: same first 32 bytes (parameters, salt) as ours = another state of this vault, `copies::keep` puts it among the automatic copies (`Kept::Copy`); else it goes whole to the first free `vault-other-{n}.ppw` (`Kept::Other`). If it cannot be kept, the write fails and `retry` comes later: nothing is written over. `Vault.kept` holds what was done until `App::tick` says it. The two states are not merged.

`Vault.seen` comes from the bytes that were read, before the key is made (Argon2 takes a moment). A file kept becomes `seen` at once, so a save that fails and is tried again does not copy it again (the copies are ten).

A file deleted while the vault is open (`Vault::gone`) is written again by `retry`: at the next change, and at a lock, when quitting and when Windows closes the session.

## Atomic write (`write_atomic`)

1. `create_dir_all` of the parent.
2. Temporary name = the full path plus `.tmp` (`vault.ppw.tmp`, `backup.ppw.tmp`). Comment: never `backup.tmp`, which may be a file of the person's next to a backup.
3. `File::create`, `write_all`, `sync_all` (comment: a power cut right after must not leave an empty vault). If one fails (full disk), the temporary file is removed. Halves of automatic copies that a power cut left go at the next save (`copies::sweep`).
4. `std::fs::rename` over the target, up to 5 tries 30 ms apart (a backup or sync program holds the file for a moment).

Also used for `settings.json` and `hello.bin`.

## Backups

- Export (`App::export_backup`): `Vault::sealed()` written with `write_atomic` to the chosen path. Same header as the vault, so it opens with the master password in force at export time (and the same data key).
- Restore (`App::restore`, thread) then `App::restored`: `Vault::read_other`, then `Data::merge` into the open vault and `save`. `merge`: an entry with a new `id` is added; same `id` with a larger `modified` replaces (the password it replaces joins the earlier ones); an item that is in the bin here comes back out of it, the backup's own bin is left out; folders are unioned. Returns how many were added or replaced. Results are dropped (and wiped) if the vault was locked or the Restore dialog was closed meanwhile.

## Windows Hello (`src/hello.rs`)

- File: `hello.bin` next to the vault (`settings::hello_path`). Present = Hello on (`App.hello_on` is read from its existence at start).
- `protect`: `CryptProtectData` with description `"Plume Passwords"`, entropy `ENTROPY` = `b"Plume Passwords hello key"`, flag `CRYPTPROTECT_UI_FORBIDDEN`. `unprotect`: `CryptUnprotectData`, Windows' output buffer zeroed before `LocalFree`.
- `available`: `UserConsentVerifier::CheckAvailabilityAsync` equals `Available` (or `PLUME_PASSWORDS_FAKE_HELLO` set, test builds).
- `verify(owner, message)`: `IUserConsentVerifierInterop::RequestVerificationForWindowAsync`, blocking, so always called on a spawned thread. True only for `Verified`.
- Turning on (`App::set_hello(true)`): requires `hello_ok`; asks `verify` with "Turn on Windows Hello for Plume Passwords", then `hello::enable` (`protect` + `write_atomic`).
- Unlock (`App::hello_unlock`): `verify` with "Unlock Plume Passwords", then `hello::key` (must be 32 bytes, else `Error::Corrupt`) and `Vault::unlock_with_key`. A refusal becomes `Error::Io("hello")` and the message "Windows Hello did not confirm. Use your master password."
- Turning off: `hello::disable` overwrites the file with zeros of the same length, then deletes it.
- Changing the master password rewrites `hello.bin` with the new data key when Hello is on; if that cannot be written, Hello is turned off.
- Stated limit (module comment and the setting's text): DPAPI binds the copy to the Windows account, not to this program, so any program running as the same user can unseal it. The entropy only keeps other programs' DPAPI blobs from being taken for ours.

## Errors (`vault::Error`)

| Variant | `Display` | Shown as |
|---|---|---|
| `Wrong` | "wrong password" | "Wrong master password." / "Wrong password for this backup." |
| `Corrupt` | "not a vault, or damaged" | "Could not open the vault: {e}" / "This file is not a Plume Passwords backup." |
| `Newer` | "made by a newer version" | "This vault needs a newer Plume Passwords." |
| `Exists` | "a vault is already there" | creating: the window switches to the unlock screen |
| `Io(String)` | the OS text | "Could not open the vault: {e}"; `Io("hello")` is the Hello refusal |
