# plume-ui: features, environment variables, window messages

Read this when you build an app with or without `test-hook`, set a test variable that the kit reads, or send messages between Plume programs.

## Cargo

- Package `plume-ui`, version from the workspace (`version.workspace = true`), edition 2024, MIT.
- Dependencies: `windows` 0.61 (features listed in `crates/plume-ui/Cargo.toml`), `windows-numerics` 0.2, `serde_json` 1.
- Feature `test-hook` (never in published builds): the Windows dialogs do not open and answer from the environment (`data.md`), and `PLUME_PAINT_LOG` is honoured. Each app forwards it: `test-hook = ["plume-ui/test-hook"]` in its `[features]`.
- Build-time variable `PLUME_RELEASE` (set by `build.ps1`): removes the repository font path from the binary (`REPO_FONT` in `src/gfx.rs`).

## Environment variables read by the kit

| Variable | Where | Effect |
|---|---|---|
| `LOCALAPPDATA` | `look`, `lang` | base of `Plume\Suite\settings.json` and `Plume\plume.json` |
| `PLUME_SUITE_THEME` | `look::read_hub` | `light` or `dark` overrides Plume Suite's theme |
| `PLUME_SUITE_ACCENT` | `look::read_hub` | `#rrggbb`, `windows`, anything else = default |
| `PLUME_SUITE_SCALE` | `look::read_hub` | interface size, cleaned to 0.9..1.5 else 1.0 |
| `PLUME_SUITE_GLASS` | `look::read_hub` | `1` turns shared glass on, other values off |
| `PLUME_SUITE_LANG` | `Lang::system` | a language code before the settings files |
| `PLUME_FEX_CLASSES_ROOT` | `folder::fex` | registry path used instead of `Software\Classes` |
| `PLUME_TEST_SAVE`, `PLUME_TEST_FOLDER`, `PLUME_TEST_FILES` | `dialogs` (test-hook) | answers of the save, folder and files dialogs |
| `PLUME_CRASH_LOG` | `crash::file` | the file that gets the line of a fault, instead of the real one. A `test-hook` build without it writes none |
| `PLUME_FAIL_SURFACE` | `canvas` (test-hook) | a number: that many drawing surfaces are refused, one after the other |
| `PLUME_PAINT_LOG` | `window::paint_note` (test-hook) | file that gets `paint <µs> <µs>` per frame and `ambient` lines |

The `look` values are read once per process: set them before the program starts.

## Window messages and marks

| Item | Value | Use |
|---|---|---|
| class name | `PlumeWindow` | every kit window; `find` accepts only this class |
| `WM_APP_TASK` | `WM_APP + 1` | `Sender` tasks (lParam = boxed closure, 0 = wake-up) |
| `WM_APP_EDIT_KEY` | `WM_APP + 2` | EDIT → window: a key that leaves the field |
| `WM_APP_EDIT_BLUR` | `WM_APP + 3` | EDIT → window: focus lost |
| `COPY_TEXT` | `0x504C_464D` | `dwData` of `WM_COPYDATA` sent by `Window::send_text`; payload UTF-8, at most 1 MiB accepted |
| `TaskbarCreated` | registered message | Explorer to every window: `Event::TaskbarCreated` |
| window property | the app's mark string, e.g. `PlumeBoostWindow` | `Window::mark`, `find`, `launch::start` |
| window property | `PlumeTook` | the number of the text the window took last: its sender's process and a counter (`Window::send_text` that got no answer in time) |
| mutex | `Local\<mark>Starting-<16 hex digits>` | `launch::start`: one per app, folder of programs and account; held until the program ends |
| EDIT property | `PlumeGlassEdit` | single-line field painted on shared glass |
| EDIT subclass id | 1 | `SetWindowSubclass(edit_proc)` |

Apps choose `WM_APP + n` values of their own for tray icons and the like: avoid 1 to 3.

`Event::Opened` receives whatever another program of the same folder sends with `send_text`; each app parses it as its own command line (often joined with `\n`). Treat it as untrusted input like the command line (`launch::args`).

## Process-wide state

`window::ZOOM` (atomic), `look::CACHE` (mutex), `look::OWN_GLASS`, `glass::AMBIENT`, `lang::NOW`, `today::LAST` and `today::KEYS` (mutexes). Everything else is per window or per `Gfx`.
