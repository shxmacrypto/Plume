# passwords: traps and invariants

Read this when you are about to change something that looks odd: these hold for a reason.

## Invariants

- **Nothing in clear on disk.** Only `vault.ppw` (sealed), `hello.bin` (DPAPI), `settings.json` (no secret). No log file. The test socket shows lengths only. (`src/vault.rs` module comment, `src/test_hook.rs` comment.)
- **The header is authenticated.** The data seal's AAD is the whole 92-byte header; the key seal's AAD is the first 32 bytes. Never read parameters without `kdf_allowed`. (Code; test `tampering_is_refused`.)
- **A vault with unknown kinds is never opened** (`decrypt_all` → `Error::Newer`), because the next save would drop them. Backups are different: known items restored, the rest counted. (Comments in `src/vault.rs`, changelog.)
- **A failed save is never silent and loses nothing**: `Vault::unsaved` holds the sealed bytes until they are written, through a lock and, when the folder accepts it, a restart (`vault-unsaved.ppw`).
- **A change of master password is all or nothing** (`Vault::set_key`).
- **The bin is not the vault**: `Data::bin` is in no list, count, report, auto-type or import; anything new that walks the entries must stay with `Data::entries`.
- **The file is looked at before it is written over** (`Vault::seen`, the SHA-256 of what was last read or written): one that something else put there is kept first; when it cannot be kept, the save fails and is tried again.
- **Writes are atomic** with `sync_all` before `rename`, and the temp name is the full name plus `.tmp`. (Comments in `write_atomic`.)
- **Every freed heap block is zeroed** by the global allocator; do not remove it or bypass it with another allocator. `realloc` must stay copy+wipe. (`src/alloc.rs`.)
- **Auto-type never types without the person's choice** after the shortcut, and checks the foreground window before every step. (Doc comment of `autotype::rank`, `send_steps`; changelog.)
- **Copies go through `App::copy`** so they get exclusion formats and timed clearing; also those made in a text field with Ctrl+C, Ctrl+X or its menu (`field::watch`; `App::secret` says which fields hold a secret: a new secret field must be added there).
- **A form with something typed in it is never lost without a word**: `keep_form` (leaving it), `Form.esc` (Esc, asked once), `form.bin` (Windows signing out), `App.aside` (the shortcut), `App.sealed` (a lock), `must_stay` (quitting, asked once).
- **`HOTKEYS` keeps its order**: the settings file and Plume Suite know a shortcut by its place. A new one goes at the end.
- **Slow crypto is off the UI thread** (unlock, create, Hello, restore, change of master password).
- **A lock always wins**: an unlock or Hello unlock that ends after a lock request is not used (`App.locks`).
- **The shortcut's list never chooses a login that does not fit the window** (`autotype::pick_list`, `SURE`): a word in common is not enough.
- **Results of a restore are dropped** when the vault was locked or the dialog closed meanwhile (`App::restored`).
- Changing the master password makes a **new data key**: the Hello copy must be rewritten (done in `App::change_password`); exported backups keep the old password, the automatic copies are sealed again.

## Windows quirks handled

- `OpenClipboard` fails while another program holds it: 10 tries, 15 ms apart (`clip::open`).
- The tray menu does not close on outside clicks unless the window is foreground: `SetForegroundWindow` before `TrackPopupMenu`, and `WM_NULL` after (`sys::tray_menu`).
- `SendInput` while Ctrl/Alt of the shortcut are still down turns letters into shortcuts: wait up to 2 s for release (`type_into`).
- `KEYEVENTF_UNICODE` makes typing independent of the keyboard layout.
- `SendInput` into an elevated window is refused by Windows (UIPI), and `SendInput` still says that all went: `autotype::out_of_reach` compares the rights first, and the person is told. A program whose rights cannot be read is typed into as before.
- `UserConsentVerifier` blocks: call it on a thread; `RequestVerificationForWindowAsync` parents the prompt to our window.
- Windows' realloc can move a block and free the old copy unwiped: replaced in `src/alloc.rs`.
- Foreground tracking uses an out-of-context WinEvent hook; its callbacks arrive with the UI thread's messages.

## Looks wrong but is right

- The timer `GLIDE` is set again at the end of images, not once: it follows what was drawn (`App.code_bar`) and stops by itself when the bar is hidden, covered by another window or gone; the image of each second (`TICK`) starts it again. The kit draws whole images only (the surface keeps nothing from one image to the next): 16 to 30 a second at most, never faster, whatever the screen.
- The window title of the target is shown to the user although it is not trusted: it is only a label for the pick list, never a reason to type.
- `Error::Wrong` is returned for a tampered header too: GCM cannot tell the difference.
- `clear_if_ours` does nothing if the sequence number changed: something else was copied, the user's clipboard is not erased.
- The close button only hides the window when "Keep running near the clock" is on; Quit is in the tray menu.
- Windows Hello's DPAPI copy is bound to the Windows account, not to this program (stated in the setting's text and in `src/hello.rs`).
- `PLUME_PASSWORDS_TEST_PORT` disables the single-instance check even in release builds (harmless: it only allows a second window).
- The generator page shows `generator_bits` of the options, not the estimate of the shown password.
- Settings that fail to parse fall back to defaults silently (the file is kept as `settings.json.bad`).
