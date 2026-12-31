# backup: encrypted plans

Read this when you touch `src/lock.rs`, `src/ui/locked.rs`, or anything of the engine that writes, compares or restores the files of an encrypted plan.

## Keys

| What | Where | Opens with |
|---|---|---|
| the plan's key, 32 random bytes (`Key`) | nowhere in clear | |
| `Plan::key` | `plans.json`, sealed by DPAPI (`Key::kept_here`, `from_here`) | the Windows account of this PC, without asking |
| `Lock { id, salt, kdf, key }` | `Plan::lock`, `<plan folder>\.plume-backup-key.json` (`KEY`), and `Meta::lock` of every version, mirror and `deleted` folder | the password: Argon2id (64 MiB, 3 passes, as Plume Passwords), then AES-256-GCM |
| the recovery text (`Key::recovery`) | shown and saved by the person only | it is the key itself: 52 signs of 32 (no I, L, O, U) and 4 of check, 14 groups of 4 |

`id` = first 8 bytes of a SHA-256 of the key: tells two keys apart, nothing more. `lock::new` opens what it has just made, with the password and with the recovery text, before it gives it. The settings of Argon2id read from a drive are bounded (`allowed`).

The password is chosen when the plan is made and never changes: every version would have to be written again for the old one to stop opening them. An existing plan is never turned into an encrypted one, nor back.

## A file

`"PLUMEBK1"` | nonce 12 | the file's own random key sealed by the plan's (32 + 16) | pieces of 64 KiB, each + 16. The nonce of a piece is its number and "last one" (the STREAM way): changed, moved, missing, added pieces and a cut file are refused with `lock::DAMAGED`. `Through` is a reader that does either way; `engine::write_part` puts it in front of the source (`Way::Seal`, `Way::Open`), so the temporary file, the rename, the date, the stop and the disk that fills up are the same code as for other plans.

Name, folder, date, hidden attribute are the source's: they are visible, and the editor says so. The size is a function of the content's (`sealed_len`, `plain_len`), so `same_dates` compares without reading. Everything shown is the content's size (`content_len`): `list`, `tree`, `history`, `Report::bytes`.

## Rules

1. `Plan::lock` set and the key not readable: `Fail::Locked` before anything is written. Never in clear instead.
2. One key a plan folder, or none (`of_lock`, asked by `mine` and by `run_as`): versions share their files. A plan of the same name and folders gets a folder of its own (`own_folder`, `free_folder`).
3. The lock is in the plan folder, read back (`put_lock`), before the first file. A `READ ME.txt` next to it says what the files are.
4. `restore` needs the key of the snapshot (`lock_of`: its meta, else the plan folder's file), otherwise `Fail::Locked`. A plan's key is used even when the snapshot no longer says it is encrypted.
5. A file that does not open is one entry of `errors`; the others are restored.

## In the window (`src/ui/locked.rs`)

- Editor, new plan: "Encrypt this backup" (`Draft::encrypt`, two password fields, 8 characters at least). `save_draft` makes the key on its thread (`saving_pass`); closed meanwhile, `shutdown` makes it before the plan is kept, or does not keep the plan. Then `App::recovery` shows the recovery text: "Save as a file…". The editor of an encrypted plan shows it again.
- Restore: `App::keys` holds the keys known (this PC's plans, read with the snapshots; those opened with a password, until the app closes). `App::closed` = the password is asked in the place of the buttons (`paint_unlock`); browsing and searching names work before. `unlock` also gives a plan of this PC its key again when `Plan::key` no longer reads (another Windows account).

## Tests

`src/lock.rs`: `every_size_comes_back_and_is_known_beforehand`, `a_file_changed_cut_or_put_together_is_refused`, `the_password_or_the_recovery_text_opens_it_and_nothing_else`, `this_pc_keeps_the_key_sealed`, `a_hostile_lock_costs_nothing`. `src/engine.rs`: `an_encrypted_backup_opens_on_another_pc_with_the_password_alone`, `encrypted_files_never_share_a_folder_with_others`, `a_plan_whose_key_cannot_be_read_writes_nothing`, `a_damaged_encrypted_file_is_said_and_costs_no_other`, `months_of_use_give_back_what_was_there` (24 turns by chance, runs cut anywhere, retention; every version kept gives back what the folder held; encrypted and not), and its long form `years_of_use_give_back_what_was_there` (ignored: `cargo test -p plume-backup -- --ignored years`). Window: `tests/ui/test_encrypted.py`.
