# passwords: card

Read this when you start any work on Plume Passwords: what it is, where each thing lives, which file to read next.

Plume Passwords is an offline password vault: logins, 2FA codes, secure notes and cards in one encrypted file, Argon2id + AES-256-GCM, Windows Hello, auto-type, generator, security report, CSV import, encrypted backups.

- Program `plume-passwords.exe`, crate `plume-passwords` (`apps/passwords`), window mark `PlumePasswordsWindow`, tray icon, Run value `Plume Passwords`.
- Data: `%LOCALAPPDATA%\Plume\Passwords\` (`vault.ppw`, `hello.bin`, `settings.json`, `copies\`); `PLUME_PASSWORDS_DIR` overrides.
- Threads: UI thread owns everything; short threads for Argon2 (create, unlock, restore), Windows Hello, auto-type typing; test socket thread in test builds. Results come back with `win.sender()`.
- Network: none.

## To change X, open Y

| To change | Open (item) | Read |
|---|---|---|
| file format, Argon2, AES, backups, Hello | `src/vault.rs` (`Vault`, `Header`, `KDF`, `kdf_allowed`), `src/hello.rs` | [internals-vault-crypto](internals-vault-crypto.md) |
| automatic copies, the bin, earlier passwords | `src/copies.rs`, `src/vault.rs` (`Data::throw`, `take_back`, `purge_old`, `Entry::remember`, `Vault::go_back`) | [internals-vault-crypto](internals-vault-crypto.md) |
| locking, idle lock, start-up, tray, close | `src/ui/mod.rs` (`App::lock`, `App::tick`), `src/main.rs` | [architecture](architecture.md) |
| copying, clipboard clearing, memory wiping | `src/clip.rs`, `App::copy`, `src/field.rs`, `src/alloc.rs` | [internals-memory-and-clipboard](internals-memory-and-clipboard.md) |
| auto-type and its shortcut | `src/autotype.rs`, `App::on_hotkey`, `sys::set_hotkey` | [internals-autotype](internals-autotype.md) |
| 2FA codes, QR, CSV import | `src/totp.rs`, `src/qr.rs`, `src/csv.rs` | [internals-totp-qr-import](internals-totp-qr-import.md) |
| generator, strength | `src/generator.rs` | [internals-generator](internals-generator.md) |
| a page, a button, a key | `src/ui/paint.rs`, `src/ui/views.rs`, `impl Handler for App` | [ui](ui.md) |
| a setting, a path, the Run key | `src/settings.rs`, `src/sys.rs` | [data](data.md) |
| command line, env vars, test socket | `src/main.rs`, `src/test_hook.rs` | [interfaces](interfaces.md) |

## Other files

- [features](features.md): every user-visible feature with item and default.
- [recipes](recipes.md): add a setting, a field, a kind, a dialog, a text.
- [tests](tests.md): unit tests and how to run them.
- [traps](traps.md): invariants and Windows quirks.

## Worst traps

1. Never write a secret anywhere in clear, log it, or return it from the test socket (lengths only).
2. Do not bypass `src/alloc.rs` or forget `Entry::wipe` for a new field: secrets would stay in freed memory.
3. A vault holding an unknown kind must stay refused (`Error::Newer`): saving would drop items.
4. Auto-type must never type after the shortcut without the person's pick, and must check the foreground before each step.
5. Changing the master password makes a new data key: rewrite `hello.bin`; the automatic copies are sealed again, exported backups keep the old password.
6. A save can fail: go through `App::changed`, never say "saved" yourself, and never drop `Vault::unsaved` (what waits for the disk).
