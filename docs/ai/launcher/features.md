# launcher (installer): features and messages
Read this when you need to know what PlumeSetup.exe does for the person, what it shows, and which apps a run writes.

Everything is per user, without administrator rights, in `%LOCALAPPDATA%\Programs\Plume`. Code: `src/main.rs` unless stated.

## What it does

| Feature | Item | Detail |
|---|---|---|
| First install of the suite | `main`, `write_suite` | writes Plume Suite, the Inter font and its licence, a copy of itself; registers; desktop shortcut (not with `--no-desktop`); opens Plume Suite |
| Update everything installed | plain run or `--update` | the suite and every app whose exe is in the folder; an app that cannot be written keeps its version, the others go on |
| Close the open apps | plain run, `--uninstall`, `--uninstall-all` (`close_apps`) | asks first; they close as if their cross was pressed, so an app with unsaved work asks its own question; never by force |
| Older installer | plain run (`newer_installed`) | says which version is installed; Cancel by default |
| Repair from the installer | plain run of the installed version (`same_installed`, `to_repair`) | puts back the damaged and missing programs, says which |
| Result for Plume Suite | `report.rs` | each app updated, still open, or not written and why |
| Update some apps | `--update <app>…` | the suite and those apps if installed |
| Install one app | `--install <app>` (Plume Suite cards) | the suite, the apps already installed (updated too), the app, its `needs` (`boost` brings `backup`) |
| Plume FEx becomes the folder opener | after `--install fex` | runs `plume-fex.exe --make-default` |
| Jam links | every register | `plume-music.exe --register-links` (scheme `plume-music://`) |
| Remove one app | `--uninstall <app>` | runs the app's undo switches, deletes its program, cleans what it left in Windows ([internals-uninstall.md](internals-uninstall.md)); data stays |
| Remove the suite | `--uninstall-all` (Settings › Apps) | every app, the suite's shortcuts and entry, downloaded installers and tools, then Plume's files in the programs folder and the folder if nothing else is left; data stays |
| Repair files | `--repair <what>…` (Plume Suite Settings › Repair) | rewrites only the files named |
| List what it carries | `--list` | JSON: version, every file with size, SHA-256, program version |
| Silent mode | `--quiet` or `/s` | no window at all, even on failure; the exit code tells (winget uses it) |
| Works while apps run | `place::write_file` | old program renamed `.old`; new one used at the next start |
| Never a half-written program | `place::write_file`, `place::recover` | `.new` flushed with `sync_all` before it takes the place; old one put back if the swap fails; an update cut by a power failure is put right at the next start |
| Never a wrong byte | `payload::Payload::get` | CRC-32 of each file; damaged → "This installer is damaged. Download it again." |

## Which apps a run writes (`writes`)

| Run | Suite | Installed apps | The named app (absent) | Its `needs` (absent) |
|---|---|---|---|---|
| plain / `--quiet` | yes | all | — | — |
| `--update` | yes | all | — | — |
| `--update a b` | yes | only a, b | no | no |
| `--install a` | yes | all | yes | yes |
| `--repair x` | only if `suite` named | only those named (written even if absent) | — | no |

## Message boxes (`alert`, caption "Plume Suite") and questions (`desk::ask`)

Texts in `src/i18n.rs` (`Strings`, English `EN` and French `FR`; nine other languages in the generated `src/i18n_more.rs`). `{app}`, `{error}`, `{version}` are filled when shown.

| Field | When | Icon flags |
|---|---|---|
| `uninstall_ask` | start of `--uninstall-all` without quiet | `0x24 \| 0x100` (Yes/No, question, No default) |
| `close_app` | an app's program could not be deleted (`--uninstall`, not quiet) | `0x30` warning |
| `close_then_uninstall` | the same during `--uninstall-all` | `0x30` |
| `notepad_still_on` | Windows Notepad still replaced by Plume Notepad | `0x30` |
| `uninstalled` | end of `--uninstall-all` | `0x40` information |
| `i18n::notepad_protected` (a function, English and French only for now) | Plume Notepad removed while Windows Notepad still starts its protected copy | `0x30` |
| `install_failed` + `{error}` | plain interactive install failed; `{error}` = `damaged`, `file_in_use`, or the OS error text | `0x10` error |
| `installed` + `{version}` | plain interactive install while an old program was still running | `0x40` |
| `partly` + `{apps}`, `{error}` | installed, but these apps could not be written | `0x30` |
| `repaired` + `{apps}`, `repaired_none` | end of Repair | `0x40` |
| `already_running` | another installer holds the lock | `0x40` |

Questions (Windows' task dialog with named buttons; plain OK / Cancel boxes if it is not there): `older_title`, `older`, `older_yes`; `same_title`, `same`, `repair`, `open_suite`; `open_title`, `open`, `close_them`, `leave_open`, then `still_open_title`, `still_open`, `try_again`; `uninstall_open_title`, `uninstall_open`; `cancel`.

English texts: "Close {app}, then try again." · "Uninstall Plume Suite and its apps?\n\nYour data (favorites, passwords, mail, settings) stays on this PC." · "Close {app}, then uninstall again." · "Plume Suite has been uninstalled." · "Plume Suite could not be installed:\n{error}" · "A Plume file is still in use. Close the Plume apps, then try again." · "This installer is damaged. Download it again." · "Plume Suite {version} is installed.\n\nOpen apps will use the new version the next time you start them."

## Language (`i18n::Lang::system`, `pick`)

1. `PLUME_SUITE_LANG` if it parses (`fr`, `pt-BR` → `Pt`; `auto` ignored).
2. The first file that has `"lang":"<code>"` among `%LOCALAPPDATA%\Plume\Suite\settings.json`, then `%LOCALAPPDATA%\Plume\plume.json` (Plume Web). `"system"` is not a language and is skipped. Parsed by hand (`chosen_in`), no JSON library.
3. Windows' UI language (`GetUserDefaultUILanguage`): primary language id `0x0c` fr, `0x0a` es, `0x07` de, `0x10` it, `0x16` pt, `0x13` nl, `0x15` pl, `0x1f` tr, `0x11` ja; Chinese only for `0x0804` and `0x1004` (simplified); everything else English (traditional Chinese, Korean…).

These lines copy the logic of `crates/plume-ui/src/lang.rs` so the installer does not depend on plume-ui (comment at the top of `src/i18n.rs`).
