# suite: command line, programs started, addresses, environment, test hook

Read this when you call Plume Suite from another program, change what it starts or contacts, or drive it in a test.

## Command line of `plume-suite.exe` (`src/main.rs`)

| Arguments | Who passes them | Effect |
|---|---|---|
| (none) | the person | the window (or the open one comes forward) |
| `--update-now` | `plume_update::open_suite_update` (an app's Update button) | the window, which checks and updates at once |
| `--updated` | the hub itself after an update | no feather, "Done", what's new of the new version |
| `--behind` | the hub itself after an update or a go-back, when its window was not the one in front (minimized, or the person went on to something else) | no feather; the window opens under the one in front, without the keyboard |
| `--startup` | the Run value at sign-in | [internals-startup.md](internals-startup.md); exit codes 0 nothing new, 2 off, 3 metered, 4 waited, 5 already there, 6 not now, 7 offline, 8 stopped, 9 the update was installed by itself |
| `--register [--desktop]` | the installer after every install/update | shortcuts, uninstall entry, start-up value; exit 0/1 |
| `--unregister` | the installer's uninstall of the whole suite | removes them; exit 0 |
| `--install-tools [--check|--hub]` | nobody (a command of the apps) | refused: "unknown argument" on stderr, exit 1, no window |

A second launch sends its arguments (joined by spaces) to the open window (`launch::start` →
`Event::Opened`), which comes forward; only `--update-now` is acted on.

## Programs the hub starts

| Command | Where | Wait |
|---|---|---|
| `PlumeSetup.exe --install <key>` / `--uninstall <key>` | `apps::run_setup` | yes, exit code read |
| `PlumeSetup.exe --update <key>` (kept installer, one app) | `versions::update_app` | yes |
| `PlumeSetup-<v>.exe --update [keys]` (downloaded) | `plume_update::install_apps` | yes |
| `PlumeSetup.exe --list` | `repair_core::list`, `versions::read_kept` | yes, stdout JSON |
| `PlumeSetup.exe --repair <keys>` | `repair_core::repair` | yes; 5 = installer cannot repair |
| `PlumeSetup-<v>.exe --update` (version before) | `repair_core::go_back` | yes |
| `<app>.exe --register-defaults` | `Hub::set_default` | yes |
| `<app>.exe --install-tools --check` / `--install-tools --hub` | `src/tools.rs` | yes; stdout lines |
| `<app>.exe` [`--background` / `--hotkey`] | Open, stale restart, Today, Startup page (`--settings` for Launcher, Snap, Replay) | no |
| `<install>\plume-suite.exe [--updated]` | `apps::relaunch`, after the window is destroyed (update / go back) | no |

All run from the install folder; installer and tools commands with `CREATE_NO_WINDOW`. Links open with
`Window::open` (the default browser or Explorer): `ui::SITE` (`https://plumeweb.netlify.app/`), the notes page,
Windows' Default apps page (`Spec::settings_link`), data folders, the Discord invitation.

## Addresses contacted

Through plume-update ([../../crates/plume-update/interfaces.md](../../crates/plume-update/interfaces.md)): GitHub's
latest-release redirect (each check), the releases API (update start), the installer and its `.sha256`, `apps.json`,
raw what's new files, release notes, `docs/whatsnew` listing, the video (only when played). The report relay
`report::RELAY` (`https://plumeweb.netlify.app/api/report`), only on Send. Nothing else.

## Environment variables

| Variable | Effect | Build |
|---|---|---|
| `PLUME_UPDATE_FEED` | local test server instead of GitHub; also makes a non-installed hub check | any |
| `PLUME_SUITE_TEST_PORT` | test hook port; own window mark; no single-instance hand-off; no feather (unless `PLUME_SUITE_SPLASH_TEST`); no browser/Explorer opened | hook only for the hook |
| `PLUME_SUITE_TEST_KEY` | Run, StartupApproved, uninstall keys under test names; enables Run writes for a non-installed hub | any |
| `PLUME_SETUP_SANDBOX` | no registry writes (startup, autostart), Entry/Shortcuts not checked in Repair | any |
| `PLUME_SUITE_DESKTOP` | desktop folder | any |
| `PLUME_SUITE_NOACTIVATE` | window not activated | any |
| `PLUME_SUITE_STALE` | stale scan, tidy and the weekly copy in a sandbox | test-hook |
| `PLUME_SUITE_WELCOME` | allows the welcome screen | test-hook |
| `PLUME_SUITE_STARTUP_DELAY`, `PLUME_SUITE_STARTUP_LIMIT`, `PLUME_SUITE_STARTUP_POLL` (ms) | `--startup` timing | test-hook |
| `PLUME_SUITE_FAKE_METERED` (`1`), `PLUME_SUITE_FAKE_BUSY` (path), `PLUME_SUITE_FAKE_NOANIM`, `PLUME_SUITE_FAKE_NOTRANSPARENCY`, `PLUME_SUITE_FAKE_SAVER` | fake conditions | test-hook |
| `PLUME_SUITE_SPLASH_TEST`, `PLUME_SUITE_SPLASH_SPEED`, `PLUME_SUITE_SPLASH_NOSKIP`, `PLUME_SUITE_SPLASH_SOFTWARE`, `PLUME_SUITE_SPLASH_LOG`, `PLUME_SUITE_SPLASH_NOBLUR` | feather tests | test-hook |
| `PLUME_SUITE_NEWS_MS`, `PLUME_SUITE_REDUCED_MOTION` | slide timing | test-hook |
| `PLUME_SUITE_VIDEO_MAX`, `PLUME_SUITE_SILENT`, `PLUME_SUITE_SOUND` | video tests | test-hook |
| `PLUME_SUITE_RUNNING_FILE` | apps treated as open (Move, automatic updates) | any |
| `PLUME_SUITE_TEST_PASSWORD` | Move's password | test-hook |
| `PLUME_REPORT_URL` (loopback only), `PLUME_REPORT_TIMEOUT_MS`, `PLUME_SUITE_REPORT_DIR`, `PLUME_SUITE_REPORT_SAMPLE`, `PLUME_SUITE_REPORT_REAL` | report tests | mostly test-hook |
| `PLUME_DEFAULTS_ROOT` | plume-defaults test root: Default apps page not opened | any |
| `PLUME_WITH_MAIL=0`, `PLUME_TEST_VERSION` | build time: Mail "Coming soon"; another suite version | build |

## Cargo

Feature `test-hook` (`plume-ui/test-hook`): the test hook; never in a published build. Dependencies: `plume-ui`,
`plume-update`, `plume-defaults`, `serde_json`, `aes-gcm` (stream), `argon2`, `miniz_oxide`, `sha2`, `zeroize`,
`windows` 0.61 (many features, including `UI_Composition` for the blur and `Win32_Media_MediaFoundation`).
`build.rs` embeds the icon `assets/brand/plume-suite.ico`, version information and manifest (`tools/icon_res.rs`).

## Test hook (`src/test_hook.rs`, feature `test-hook`)

Listens on `127.0.0.1:<PLUME_SUITE_TEST_PORT>`, JSON commands, one answer each. Commands: `state`, `click` (by `Id`
name), `hits`, `refresh`, `update`, `key`, `hover`, `wheel`, `drag`, `resize`, `shot`, `close`, `reveal`, `tab`, `page`,
`act`, `card`, `welcome`, `report`, `app-update`, `versions`, `stale`, `press`, `move`, `release`, `window`, `video`,
`tools` (full list with arguments at the top of the file). `shot` writes a `.bmp` of the window as it draws itself, so it also
works on a Windows desktop that nobody sees, where `PrintWindow` gives a white picture.
