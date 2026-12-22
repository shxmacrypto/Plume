# fex: SFTP servers (beta)

Read this when you change server browsing, transfers, the password and host-key questions, or the `sftp.exe` driver (`src/shell/sftp.rs`, `src/app/remote.rs`, sheets in `src/app/sheet.rs`).

## Design

No SSH code in Plume FEx: it drives Windows' OpenSSH client `%SystemRoot%\System32\OpenSSH\sftp.exe` (`sftp::client`; missing → text `sftp_no_client`). Keys, `~/.ssh/config` and known hosts are the user's own. One long-lived `sftp.exe` per server (`Session`), owned by one worker thread per server (`App::remote_job`, map `Remotes::links`: label → (link number, job channel)). Jobs run one after another; if the thread is gone (connection lost) a new one is started for the next job.

## Addresses

`Server::parse("user@host[:port]")`: user of ASCII letters, digits and `._-+`; host of letters, digits and `.-`; neither empty nor starting with `-`; port 1..65535, default 22. This text reaches the `sftp.exe` command line, so nothing else is allowed. `Server::label` omits `:22`. `Location::parse_remote` accepts `sftp://user@host[:port]/path` (scheme case-insensitive). Remembered servers (`servers` in settings) are re-checked through `Server::parse` at load.

## Connection (`Session::open`)

Command: `sftp.exe -o StrictHostKeyChecking=ask -o ConnectTimeout=20 -o ServerAliveInterval=30 -P <port> -- user@host`, stdin/stdout/stderr piped, no window. Environment: `SSH_ASKPASS` = this exe, `SSH_ASKPASS_REQUIRE=force`, `DISPLAY=plume`, `PLUME_FEX_ASKPASS` = pipe name. Test builds only: `PLUME_FEX_SSH_KNOWN_HOSTS` adds `-F none -o UserKnownHostsFile="<file>"`; `PLUME_FEX_SFTP_DIRECT` replaces the connection by `sftp.exe -D <server program>` (`Session::open_direct`).

The first command `pwd` waits up to 600 s (network plus typing a password); `home` = the "Remote working directory: " line, else `/`.

## Questions from ssh (askpass)

1. `Asker::start` creates a named pipe `\\.\pipe\plume-fex-ask-<pid>-<16 hex random>` (`PIPE_ACCESS_DUPLEX` with `FILE_FLAG_FIRST_PIPE_INSTANCE`, byte mode, `PIPE_REJECT_REMOTE_CLIENTS`, 1 instance, 4 KiB buffers, a DACL granting access to the current user only: `owner_only`) and a thread that serves it, re-creating the pipe after each question. If the name is already taken, `open_pipe` returns None and nothing is served.
2. `ssh` runs `plume-fex.exe <question>`; `main` sees `PLUME_FEX_ASKPASS` and calls `askpass`: connect (100 tries, 20 ms apart), check that the pipe's server process is the one whose number the pipe name carries (`served_by_us`, `GetNamedPipeServerProcessId`; otherwise exit 1 without sending anything), send `[kind][u32 LE length][UTF-8 text]` (kind `c` when `SSH_ASKPASS_PROMPT` is `confirm` or `none`, else `s` = secret), read `[1 if answered][u32 length][answer]`, print the answer and `\n` on stdout. Texts are capped at 8,192 bytes. Exit 1 when there is no answer.
3. The serving thread calls the `Ask` closure, which posts to the window and blocks on a channel until the user answers (`App::ask_secret`). A repeated identical question sets `again` (shown as "wrong password").
4. Host key of a new server: `host_key_question` recognises "authenticity of host" and the "... key fingerprint is ..." line; the sheet `SheetKind::HostKey` shows key type and fingerprint; "Trust" answers yes; closing answers nothing (no connection, nothing stored). A known server whose key changed: `ssh` refuses; `last_words` turns "REMOTE HOST IDENTIFICATION HAS CHANGED" into `KEY_CHANGED`.
5. Other questions (password, key passphrase): sheet `SheetKind::Secret`, masked when secret, with a reveal button. Passwords are never saved.

## Talking to sftp.exe (`Session::run`)

- Before a command, stderr is drained. Sent: `<command>\nversion\nhelp\nhelp\nhelp\n`. `sftp.exe` echoes each command as `sftp> <command>`; the answer is the lines between the echo and `sftp> version` (`SENTINEL`). On Windows its stdout leaves in 4 KiB blocks, so `FILLER` (`help` × 3, about 2 KB each) pushes short answers out; after 3, 6, 9... s without the sentinel another filler is sent (8 at most).
- Timeouts: `QUICK` 90 s for listing and small commands, `LONG` 24 h for transfers, 600 s for the first `pwd`. Exceeded → `SLOW`. Process dead → `last_words` (the useful stderr line, or `CLOSED`).
- Errors: stderr lines received right after the sentinel; `act` fails on the first one (`tidy` strips "Can't ls: " and "remote ").
- Paths are double-quoted (`quote`); a path with `"`, `\` or a control character is refused with `BAD_NAME` (cannot be written safely in a command). Local paths use `/`.

| Operation | Command |
|---|---|
| `list(dir)` | `ls -lna "<dir>/"` (trailing slash enters a link to a folder); lines parsed by `parse_line` |
| `mkdir`, `rename` | `mkdir "p"`, `rename "a" "b"` |
| `remove(path, dir)` | file: `rm "p"`; folder: list, remove children recursively (links removed, never followed), then `rmdir`; deeper than 64 → `TOO_DEEP` |
| `get(from, to, dir)` | `get [-r ]"from" "to"`; `to` must not exist |
| `put(from, to, dir)` | `put [-r ]"from" "to"` |

`parse_line`: 8 space-separated fields then one space then the name (leading spaces kept; only the last `/` part). Type letter `d` folder, `l` link, `-` `b` `c` `p` `s` other; `.` and `..` dropped. Date: "Mon DD HH:MM" means the most recent such date not in the future (current year, or last year); "Mon DD YYYY" otherwise; converted from local time. Names starting with `.` get the hidden attribute (`Item::remote`). Links get `ATTR_REPARSE` and open like folders.

`Drop for Session` writes `bye`, waits up to 1 s, then kills.

## Window actions (`src/app/remote.rs`)

| Action | Behaviour |
|---|---|
| Browse | `remote_load` lists on the server thread; tabs on servers are never polled in the background (refresh on demand) |
| Open a folder or link | navigates (`Location::Remote`) |
| Open a file | downloads to `%TEMP%\PlumeFEx\sftp\<server>\<name>` (names cleaned by `windows_name`: `<>:"/\|?*` and control chars → `_`, trailing dots and spaces trimmed, empty → `_`), replacing the previous copy, then opens it with its application. The copy arrives as `<name>.part`, is marked, then takes its name: a connection cut half way leaves nothing to open. If `shell::runs_code` says the name can run code (own list `RUNS_CODE` of 40 extensions, or `AssocIsDangerous`), sheet `SheetKind::Risky` asks first |
| Download / Download to... | to the chosen folder; every target gets a free name (`download_targets`: ` (2)`, ` (3)`..., case-insensitive, extension kept for files) because `sftp.exe` would overwrite a file or merge into a folder; each arrives under `<name>.part`, is marked, then renamed (`fetch`); what did not arrive whole is removed |
| After any download | `ops::mark_from_internet`: writes `Zone.Identifier` stream `[ZoneTransfer]\r\nZoneId=3` on every file (folders recursed up to depth 64, reparse points skipped) |
| Upload (paste, drop on the tab, drag from the list) | lists the server folder first; if names clash, sheet `SheetKind::Upload`: Replace (only same kind, never over a link; else a free name), Keep both (free name), Skip, Cancel (`upload_plan`). Each item goes up as `<name>.part`, then is renamed on the server (`deliver`): a file to replace stays whole until then |
| Delete | always asks (`SheetKind::Delete`, no recycle bin on a server) |
| Rename (F2), New folder (Ctrl+Shift+N) | on the server thread, then the folder is re-read with the item selected |
| Copy address | `sftp://server/path` lines |
| Drag server items onto a folder of this PC inside the window | `Drag::Download` → `remote_download`. They cannot leave the window (Windows cannot drag files not yet on the PC) |
| Progress, Cancel | the shared `Work` of the jobs ([internals-archives.md](internals-archives.md)); Cancel ends `sftp.exe` (the only way to stop it), so the next action connects again; a stopped upload can leave a `<name>.part` on the server; downloads measured by `watch_local` every 250 ms, uploads per finished item; shown in the status bar with percent |
| Forget server | side bar menu: closes the session and removes it from settings |

Keys on a server tab (`key_more`): F2, Delete, Ctrl+V (upload clipboard files), Ctrl+Shift+N, Menu / Shift+F10; Ctrl+C, Ctrl+X and Alt+Enter do nothing.

## Messages

`sftp_text` maps `KEY_CHANGED`, `CLOSED`, `SLOW`, `BAD_NAME`, `TOO_DEEP`, "Host key verification failed..." and "Permission denied..." to translated texts; other `ssh` messages are shown as written.
