# global: security and data-safety rules

Read this before code that receives anything from outside (web page, network, file, archive, another program), runs something as administrator, stores a secret, or writes or deletes a person's file.

## Who is trusted

| Source | Trust |
|---|---|
| The person, in a Plume window | full |
| A web page, a frame, an extension page | none: `apps/web/src/guard.rs` decides what each may do |
| A phone or PC on the network (Drop, Viewer, Music's phone link, Jam) | none until it proved a secret **and** the person accepted |
| The relays (Jam server, Viewer relay) | they carry messages; signatures bind the DTLS fingerprints. Viewer trusts its relay to serve the page ([pairing](../apps/viewer/internals-pairing.md)) |
| GitHub releases of this repository | after the checks below |
| The account server (Supabase, `services/account`) | it can read what is kept there, and the texts say so; everything it answers is checked and bounded, and each person's rows are guarded in the database itself (row security), not in the apps |
| A file of any kind, even one of Plume's own formats | none: bounds, sizes and paths checked; a damaged file never crashes and is never silently replaced |
| Another program of the same person (`Event::Opened`, command line) | it could do the same itself; still parse strictly, never run a switch that arrives by message |
| A program in the person's folder, for an elevated process | **none**: `%LOCALAPPDATA%` is writable without administrator rights |

## Rules, with the code to imitate

1. **Downloads**: fixed https address, size limit, time limit, SHA-256 checked before the file takes its name. `plume_update::download`, `trusted`, `expected_sha`; FFmpeg and uBlock Origin Lite have a pinned checksum, yt-dlp is compared with its release's list.
2. **Paths from outside**: one normal component, no `..`, no drive, no reserved name, never over an existing file (`create_new`). Drop `util::safe_name`; suite `moving_core.rs` `safe_rel`; FEx `archive.rs`. Links and junctions are never followed when deleting or restoring.
3. **Command lines**: arguments as a list, never through `cmd`; `--` before anything that came from outside; no text in an FFmpeg filter graph (Cut passes it in a file).
4. **Administrator rights**: none to install or run. `runas` only after a click, for one action, then it ends. The elevated process works from fixed names and checked values, never from a path given by its caller. Nothing that Windows starts with more rights may point into the person's folder.
5. **Network servers**: only Drop listens. Secrets travel in headers or after `#`, are compared in constant time, and wrong tries are counted per address with a lockout. Bodies, headers, connections and time are limited.
6. **Secrets at rest**: vault with Argon2id and AES-256-GCM ([format](../apps/passwords/internals-vault-crypto.md), [browser vault](../apps/web/internals-vault.md)); mail passwords in Windows' Credential Manager; keys of devices sealed by DPAPI. Never in a log, a title, `today.json`, an error report or a test.
7. **Secrets in memory**: `Zeroizing` or the wiping allocator of Passwords; copies carry the marks that keep them out of the clipboard history, and are cleared after a delay.
8. **Web content**: a page's message counts only with a real click (`with_gesture`) and within a budget (`guard::Rate`); the origin is the one WebView2 gives, never one the page says.
9. **Text from the network** is cleaned before it is shown (control characters, length) and never becomes a path, a link or a command without a check.
10. **Mail**: HTML is turned into text; nothing is loaded or run. Programs attached are saved with the mark of the internet.

## Looking at other programs (Plume Replay)

Plume Replay films the window of a game. Games are watched by programs that hunt cheats, so a game is never touched. Keep it so:

- **Nothing goes into another program**: no code, no hook, no reading of its memory. Its process is opened only to know its file's name and to wait for its end (`PROCESS_QUERY_LIMITED_INFORMATION`, `PROCESS_SYNCHRONIZE`). Windows tells which window is in front from outside (`SetWinEventHook` with `WINEVENT_OUTOFCONTEXT`). Code: `apps/replay/src/games.rs`.
- **Pictures come from Windows**: Windows.Graphics.Capture (the game's window alone), or Desktop Duplication (a screen, of which only the game's part is kept, and only while the game is in front). A whole screen is kept only when the person switched that on (`screen`, off at first), and for the few seconds of the trial the person starts (`App::try_it`: a clip of five seconds of the screen the window is on). Code: `apps/replay/src/engine/grab.rs`, `apps/replay/src/ui/flow.rs`.
- **No keyboard hook**: Windows is asked for one key (`RegisterHotKey`). When another program has that key, or when it is a button of the mouse, the state of that key (and of Ctrl, Shift, Alt and Win) is read, and only while a game (or the screen) is kept, 30 seconds more after a game closed, or while the app asks whether the program in front is a game. The other keys are looked at only in the settings and at the first start, while the person chooses the key there. Code: `apps/replay/src/keys.rs`, `apps/replay/src/ui/settings.rs`.
- **The last moments stay in memory** until the person presses the key. The microphone is off at first.
- **The lists of the game stores are files like any other** (`apps/replay/src/stores.rs`): read, never believed. They give a name and a folder, nothing is run from them.
- **Nothing goes online**: the program has no address of its own. Its updates come with Plume Suite.

## Never lose the person's data

- **Save**: write a temporary file beside, flush it to the disk (`sync_all`), then rename over the old one. On failure keep the old file, keep the "unsaved" state, and say it. Best example: `apps/notepad/src/store.rs`.
- **Load**: missing → defaults. There but unreadable now (locked) → do not write over it. There but damaged → set aside (`.bad` or similar) before anything new is written.
- **Delete**: to the Recycle Bin, or an undo, or a question. Look again at the item just before removing it: same file id, same size and date as when it was shown (`apps/clean/src/clean.rs`).
- **Undo**: refer to things by id, never by their place in a list.
- **Windows settings**: save the old value first, then change, and only undo what Plume wrote (`apps/boost/src/engine.rs`).
- **Formats**: a new version reads every older file. A file written by a newer version is refused, not "repaired".

## Tests must be harmless

Test-hook builds use other folders, registry roots, ports on 127.0.0.1, a pretend firewall, pretend keystrokes and a pretend Recycle Bin. Before writing a test that deletes, kills,
registers or downloads, find the variable or the fake that the app already has (its `tests.md`, [ENV.md](ENV.md)).

## Found a weakness?

Do not describe it in this folder or in a public issue: the repository is public. Tell the owner, fix it with a test, then document the corrected behaviour.
