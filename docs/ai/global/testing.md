# global: tests (kinds, the test hook, how to run each)

Read this when you need to run, write or extend tests anywhere in the project, or drive an app window from a script.

Rule zero (`AGENTS.md` rule 3): a test never touches the real PC: no real profile, registry, account, firewall or network service, no sound, no stolen focus. End only processes you started, by their PID.

## Kinds of tests

| Kind | Where | Run |
|---|---|---|
| Rust unit tests | `#[cfg(test)] mod tests` at the bottom of most source files (apps and crates) | `cargo test -p <package>` (package `plume-<key>`, the browser `plume`, crates by name), or `cargo test --workspace` |
| Tests left out | marked `#[ignore]`: those that use the network, slow measurements (`speed_of_resampling`), and those that need this PC's real sound device, programs or keys (Plume Replay) | `cargo test -p <package> -- --ignored <name>` on purpose only |
| End-to-end (UI) scripts | Python driving a `test-hook` build through its test socket: `apps/fex/tests/ui/` (run all with `run.py`), `apps/mail/tests/ui/`, `apps/create/tests/ui/`, `apps/cut/tests/e2e.py`, `apps/replay/tests/e2e.py`, and others (each app's `tests.md`); the installer and hub: `apps/suite/tests/test_setup.py`, `apps/suite/tests/test_news.py`; Plume Web: `apps/web/tests/security/*.py`, `apps/web/tests/search_e2e.py`, `apps/web/tests/ubol_e2e.py` | build with `cargo build --profile fast -p plume-<key> --features test-hook`, then `python <script>` (each script's header says its arguments) |
| JavaScript | Plume Web's interface functions `apps/web/tests/*.test.js`; Drop's phone page `apps/drop/tests/phone_page.test.js`; Cloudflare workers `apps/viewer/relay/test/*.test.mjs`, `apps/music/jam-server/test/*.test.mjs` | `node --test apps/web/tests/ui07.test.js` (and the others) |
| Tool tests | `tools/test_versions.py` | `python -m unittest tools.test_versions` |
| Data checks | `cargo test -p plume-suite published_sample` (every `docs/whatsnew` folder) | as written |
| Docs checks | `python tools/ai_docs.py check`, `python tools/ai_docs.py stale` | after changing code or `docs/ai` |

Before any cargo command, the binutils and cargo folders must be on `PATH` (`build.md`). Parallel builds: separate `CARGO_TARGET_DIR` (backslashes).

## The test hook (`test-hook` feature)

Each native app (22) has `src/test_hook.rs`, compiled only with `--features test-hook`, started from `main` after the window exists. Pattern (`apps/boost/src/test_hook.rs`):

- Starts only when `PLUME_<KEY>_TEST_PORT` is set; listens on `127.0.0.1:<port>` (never another interface).
- One JSON command per line, one JSON answer per line. The socket thread sends each command to the UI thread with `Sender::send`, downcasts `Handler::as_any()` to the app, and answers through a channel.
- Usual commands: `state` (the app's state as JSON), `hits` (every clickable `Hit` and its rectangle, from `Hits::iter`), `click` (`{"id": "<Debug of the Hit>"}`: synthesises `MouseMove`, `MouseDown`, `MouseUp` at its centre), `key` (`{"vk": 27}`), `set` (a setting), `scroll`, `ui_lang` (`plume_ui::lang::current().code()`), plus app-specific ones (each app's header comment lists them; Plume Boost: `go`, `expand`, `knob`, `event`, `guard`).
- In a test build the kit's dialogs never open: `PLUME_TEST_SAVE`, `PLUME_TEST_FOLDER`, `PLUME_TEST_FILES` answer them (`docs/ai/crates/plume-ui/data.md`).
- Test builds also refuse dangerous paths: e.g. Plume Boost always works on an imaginary PC (`PLUME_BOOST_FAKE`) and never elevates.
- `PLUME_PAINT_LOG=<file>` records the cost of each frame (`docs/ai/crates/plume-ui/interfaces.md`).

## Environment variables tests set

| Variable | Effect |
|---|---|
| `PLUME_<KEY>_DIR` | the app's data folder (Backup, Boost, Calendar, Clean, Clipboard, Convert, Create, Cut, Drop, Launcher, Media, Music, Notepad, Passwords, PDF, Replay, Snap, Task, Viewer) |
| `PLUME_<KEY>_NOACTIVATE` | window shown without focus (`Options::activate = false`) |
| `PLUME_<KEY>_TEST_PORT` | test socket port (in every app but Web, FEx and Mail it also skips the single-instance check, so a test copy runs next to a real one) |
| `PLUME_SUITE_THEME`, `PLUME_SUITE_ACCENT`, `PLUME_SUITE_SCALE`, `PLUME_SUITE_GLASS`, `PLUME_SUITE_LANG` | look and language without touching Plume Suite's real settings |
| `PLUME_FEX_CLASSES_ROOT` | registry root used instead of `Software\Classes` |
| `PLUME_TOOLS_DIR`, `PLUME_TEST_FFMPEG_URL`, `PLUME_TEST_FFMPEG_SHA256` | FFmpeg tools folder and a local archive (test builds only) |
| `PLUME_UPDATE_FEED` | a local update server (`plume-update` accepts only a local address for tests) |
| `PLUME_RELEASES_BASE`, `PLUME_RELEASED_STORE` | `tools/versions.py`: local release server (`http://127.0.0.1:<port>` only), another store |
| `PLUME_SETUP_SANDBOX`, `PLUME_SUITE_TEST_KEY` | the installer installs into the sandboxed `LOCALAPPDATA` (used by `store-fill` and setup tests) |

The full list of `PLUME_*` names and the files that read them: `docs/ai/global/ENV.md` (generated; search it, do not read it whole). Each app's `interfaces.md` says what its own variables do.

## Nothing on the person's screen

`PLUME_<KEY>_NOACTIVATE` keeps the focus where it is, but the window is still on the screen. To show nothing at all, start the test on another Windows desktop: `CreateDesktopW`, then the program with that desktop's name in its start-up information. `apps/replay/tests/e2e.py` does it for itself (`again_out_of_sight`): it starts again there, in a job object, so that whatever it started ends with it. No key and no mouse go to that desktop: drive the window through its test socket, and take pictures with the app's own command (`shot` of Plume Replay and of Plume Suite, made with `Canvas::picture`): `PrintWindow` gives a white picture there.

- A `test-hook` build of Plume Replay refuses to open its window on the person's desktop (message, exit code 9) unless `PLUME_REPLAY_HERE` is set.
- **A console program started by a program that has no console opens a terminal window on the screen.** So a test program that starts console programs must have a console: the installer is a windowed program except in its tests (`launcher/src/main.rs`, first lines). Python scripts pass `CREATE_NO_WINDOW` (`0x08000000`).

## Writing a test

- Pure logic: a unit test in the same file, `#[test] fn what_it_proves_as_a_sentence()`. Keep platform effects in a thin wrapper so the logic can be tested without Windows state.
- Files: a folder under `std::env::temp_dir()` named with the process id, removed at the end.
- Environment variables in unit tests: one test at a time (`plume_ui` uses a crate-wide `ENV_LOCK` mutex) and restore them.
- Windows behaviour: real but never-shown windows driven by `SendMessageW` (`crates/plume-ui/src/window.rs` tests); never `panic!` inside a window procedure (it aborts): record, then assert outside.
- UI scenario: add a command to the app's `test_hook.rs` if needed, drive it from Python, take screenshots into `target\` (never into the repository).
- Network: a local fake server (`apps/mail/tests/ui/fake_server.py`, `apps/fex/tests/ui/fake_ssh.py`) or `#[ignore]`.

## Not covered by the tests in the repository

Rendering on real GPUs and DPI changes, real phones (Viewer, Drop, Music's phone link), real mail providers and their OAuth sign-in, real hardware settings (Plume Boost works on an imaginary PC in tests), real games and the video encoders of graphics cards this PC does not have (Plume Replay's scripts use a game made of drawn pictures). Not established which of these are checked by hand before a release.
