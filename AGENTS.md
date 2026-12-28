# Plume Suite: start here (AI agents)

23 native Windows programs in Rust (Win32, Direct2D, DirectWrite; the browser uses WebView2) and their installer.
The whole source is about 5.5 million tokens. **Never explore it blindly.** Everything is described in `docs/ai/`, in small files.

## How to find anything (cheapest first)

1. The app's card, about 1,300 tokens: `docs/ai/apps/<app>/README.md`. It has a table "To change X, open Y".
2. The one file of that folder which fits: `features`, `architecture`, `ui`, `data`, `interfaces`, `internals-*`, `recipes`, `tests`, `traps`.
3. An item and its line: search, do not read, `docs/ai/apps/<app>/SYMBOLS.md`. Then read only those lines of the source.
4. A subject, when you do not know the file: search `docs/ai/INDEX.md` (every file, its title, its cost), or all of `docs/ai/`.

Never open whole: `i18n_more.rs`, `i18n_more.js`, `words_more.rs`, `tools/i18n/<language>/*.json` (2 million tokens of
translations), `Cargo.lock`, `CHANGELOG*.md`, any `SYMBOLS.md`, `docs/ai/global/ENV.md`.

## Where things are

| Part | Folder | Documents |
|---|---|---|
| Hub: installs, updates, settings of all | `apps/suite` | [suite](docs/ai/apps/suite/README.md) |
| Browser | `apps/web` | [web](docs/ai/apps/web/README.md) |
| Files: explorer, backup, sending to a device, PDF, conversion | `apps/fex`, `apps/backup`, `apps/drop`, `apps/pdf`, `apps/convert` | [fex](docs/ai/apps/fex/README.md), [backup](docs/ai/apps/backup/README.md), [drop](docs/ai/apps/drop/README.md), [pdf](docs/ai/apps/pdf/README.md), [convert](docs/ai/apps/convert/README.md) |
| Sound, pictures, video | `apps/music`, `apps/media`, `apps/cut`, `apps/create`, `apps/snap`, `apps/replay` | [music](docs/ai/apps/music/README.md), [media](docs/ai/apps/media/README.md), [cut](docs/ai/apps/cut/README.md), [create](docs/ai/apps/create/README.md), [snap](docs/ai/apps/snap/README.md), [replay](docs/ai/apps/replay/README.md) |
| Every day | `apps/mail`, `apps/calendar`, `apps/notepad`, `apps/clipboard`, `apps/passwords`, `apps/launcher` | [mail](docs/ai/apps/mail/README.md), [calendar](docs/ai/apps/calendar/README.md), [notepad](docs/ai/apps/notepad/README.md), [clipboard](docs/ai/apps/clipboard/README.md), [passwords](docs/ai/apps/passwords/README.md), [launcher](docs/ai/apps/launcher/README.md) |
| The PC | `apps/task`, `apps/clean`, `apps/boost`, `apps/viewer` | [task](docs/ai/apps/task/README.md), [clean](docs/ai/apps/clean/README.md), [boost](docs/ai/apps/boost/README.md), [viewer](docs/ai/apps/viewer/README.md) |
| Interface kit of every native app | `crates/plume-ui` | [plume-ui](docs/ai/crates/plume-ui/README.md) |
| Updates and downloads; file associations; FEx index; mail engine | `crates/plume-update`, `crates/plume-defaults`, `crates/fex-core`, `crates/mail-core` | [plume-update](docs/ai/crates/plume-update/README.md), [plume-defaults](docs/ai/crates/plume-defaults/README.md), [fex-core](docs/ai/crates/fex-core/README.md), [mail-core](docs/ai/crates/mail-core/README.md) |
| Installer `PlumeSetup.exe` (**not** the app Plume Launcher) | `launcher` | [installer](docs/ai/launcher/README.md) |
| Scripts, translations | `tools`, `build.ps1`, `release.ps1` | [tools](docs/ai/tools/README.md) |

Whole project (`docs/ai/global/`): [how the parts fit together](docs/ai/global/architecture.md), [what the apps share](docs/ai/global/shared-state.md),
[security rules](docs/ai/global/security.md), [build](docs/ai/global/build.md), [release](docs/ai/global/release.md), [versions](docs/ai/global/versions.md),
[translations](docs/ai/global/i18n.md), [tests](docs/ai/global/testing.md), [code style](docs/ai/global/conventions.md),
[new app](docs/ai/global/new-app.md), [dependencies](docs/ai/global/dependencies.md), [what's new](docs/ai/global/whatsnew.md),
[pictures and logos](docs/ai/global/assets.md), [website](docs/ai/global/website.md).

Plume PDF, Media, Calendar, Notepad and Task get **no more updates** since 2.3.1 (`RETIRED` in `tools/versions.py` and
`apps/suite/src/apps.rs`): do not change them, do not raise their version.

## Commands

```powershell
$env:Path = "$env:USERPROFILE\.mingw-binutils;$env:USERPROFILE\.cargo\bin;$env:Path"   # needed before any cargo
cargo test -p plume-task                                             # one app (package plume-<app>, the browser: plume)
cargo build --profile fast -p plume-task --features test-hook        # quick build that tests can drive
cargo fmt --all --check ; cargo clippy --workspace --all-targets     # both must be clean
python tools\versions.py check                                       # did a changed app get a new version?
python tools\ai_docs.py maps ; python tools\ai_docs.py check         # after changing code or docs/ai
.\build.ps1                                                          # the real installer, in dist\
```

## Rules that break things when ignored

1. **One version per app.** An app whose folder changed needs a higher `version` in its `Cargo.toml` (`python tools\versions.py bump <app> patch`), or `build.ps1` stops. A change in `crates/` that should reach users needs a bump of the apps that use it.
2. **Every text of the interface exists in 11 languages**, written in English in the code and looked up by its English. Follow [i18n](docs/ai/global/i18n.md); do not edit the generated tables.
3. **Tests never touch the real PC**: no real profile, registry, accounts, firewall or network service. Each app has `PLUME_<APP>_DIR` and similar variables for this. No sound, no stolen focus (`PLUME_<APP>_NOACTIVATE`). End only processes you started, by PID.
4. **Nothing goes online unless the user asked for it**, and the app's README and the website say what does. A new address must be written there.
5. **No code copied from GPL or AGPL projects.** A library under MPL-2.0 used unmodified is accepted (symphonia in Music). New dependency: check its licence and its weight (the installer is about 13.5 MB).
6. `.ps1` files are ASCII only. Set `CARGO_TARGET_DIR` with backslashes only, or the programs lose their icon and version information.
7. Keep every folder of `docs/whatsnew/`: installed versions still read them.
8. Commit, push, tag, publish or announce only when the owner says so.
9. The code is the truth. If a file of `docs/ai/` is wrong, correct it in the same change.
