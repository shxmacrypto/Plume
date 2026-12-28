# global: building (build.ps1, profiles, features, icons and version resources)

Read this when you build anything: one app for a test, the whole installer, a profile choice, a feature flag, or when an exe has lost its icon or version information.

## Toolchain

- Rust stable, target `x86_64-pc-windows-gnu` (no Visual Studio). Edition 2024 in every package.
- GNU binutils from MSYS2's `mingw-w64-x86_64-binutils`: `dlltool.exe`, `windres.exe`, `as.exe` and their DLLs, in `%USERPROFILE%\.mingw-binutils` or `PLUME_BINUTILS`. `build.ps1` refuses to start without `dlltool.exe` and `windres.exe` there.
- Before any cargo command in a shell: `$env:Path = "$env:USERPROFILE\.mingw-binutils;$env:USERPROFILE\.cargo\bin;$env:Path"` (from `AGENTS.md`). `windres` is called by name from the `PATH`.
- Python 3.11+ (standard library only) for `tools/versions.py` (`tomllib`).
- Node only for Plume Web's interface tests and `tools/i18n/web_extract.js`.

## Workspace (`Cargo.toml` at the root)

- `members`: the 23 programs (`apps/web` package `plume`, every other `apps/<key>` package `plume-<key>`) and the crates `fex-core`, `mail-core`, `plume-ui`, `plume-update`, `plume-defaults`.
- `default-members = ["apps/web"]`: a bare `cargo build` builds only the browser. Always pass `-p <package>`.
- `exclude = ["launcher", "vendor/wry"]`: the installer has its own `launcher/Cargo.lock` and is built with `--manifest-path launcher\Cargo.toml`.
- `[workspace.package] version`: Plume Suite's version (the release tag); `release.ps1` writes it. Each app has its own `version` (`docs/ai/global/versions.md`).
- `[patch.crates-io]`: `wry`, `lazy_static`, `rubato` from `vendor/` (`docs/ai/global/dependencies.md`).

## Profiles

| Profile | Settings | Use |
|---|---|---|
| `release` | `opt-level = "s"`, `lto = true`, `codegen-units = 1`, `panic = "abort"`, `strip = true` | published programs (size first) |
| `release`, packages `fex-core` and `plume-fex` | `opt-level = 3`; `plume-fex` repeats `strip = true` (without it cargo keeps 0.6 MB of FEx symbols, says the comment) | FEx listing, sort and search speed |
| `fast` | inherits `release`, `opt-level = 2`, `lto = false`, `codegen-units = 16`, `strip = false` | quick builds for tests: `cargo build --profile fast -p plume-<app> --features test-hook`, output in `target\fast\` |
| `dev` (debug) | default | `cargo test`; a debug build shows a console (`#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]` in each `main.rs`; Plume Replay has one in `test-hook` builds too) |

`panic = "abort"` in release: a panic ends the program at once, no unwinding.

## Features

| Feature | Where | Effect |
|---|---|---|
| `test-hook` | every app and `plume-ui` | in the native apps: the app's test socket on 127.0.0.1 (when `PLUME_<APP>_TEST_PORT` is set), dialogs answered from variables, fakes; they forward it to the kit (`test-hook = ["plume-ui/test-hook"]`). In `apps/web` it is `test-hook = []`: uBlock Origin Lite from a fake release on 127.0.0.1. Never in a published build (`build.ps1` never passes it) |
| `devtools` of `wry` | `apps/web` | WebView2 DevTools |

Build-time variables:

| Variable | Read by | Effect |
|---|---|---|
| `PLUME_RELEASE` | `crates/plume-ui/src/gfx.rs` (`REPO_FONT`), `apps/web` | set to `1` by `build.ps1`: no repository path compiled into the exes |
| `RUSTFLAGS` | rustc | `build.ps1` sets `--remap-path-prefix=<cargo home>=cargo --remap-path-prefix=<repo>=plume`: no user name in panic paths |
| `PLUME_WITH_MAIL` | `launcher/build.rs`, `apps/suite/src/apps.rs` (`mail_ready`), `tools/versions.py` (`with_mail`) | `0` leaves Plume Mail out |
| `PLUME_SUITE_EXE`, `PLUME_CORE_EXE` (Plume Web), `PLUME_<KEY>_EXE`, `PLUME_LOADER_DLL` | `launcher/build.rs` | the files the installer carries; it panics if one is missing ("use build.ps1") |
| `PLUME_TEST_VERSION` | `launcher/build.rs` | tests only: another installer version |

## Icon, version information and manifest of every exe (`tools/icon_res.rs`)

Each app's `build.rs` is three lines: `include!("../../tools/icon_res.rs");` then `embed_icon(&<repo>/assets/brand/plume-<key>.ico, "Plume <Name>", "plume-<key>.exe")`. `embed_icon`:

1. writes `app.manifest` into `OUT_DIR`: `asInvoker`, Windows 10/11 compatibility id, Common Controls 6;
2. writes `icon.rc`: icon resource 1 (the one `plume_ui::window::create` loads as the window icon), the manifest (type 24), a `VERSIONINFO` with `FILEVERSION a,b,c,0` taken from `CARGO_PKG_VERSION` (the app's own version), `ProductName` `Plume`, `FileDescription`, `InternalName`/`OriginalFilename`, MIT copyright, the repository link;
3. writes `pp.bat` (`@type %*`): an identity preprocessor, because there is no gcc;
4. runs `windres --preprocessor=<pp.bat> -O coff -i icon.rc -o icon.o` and links `icon.o` with `cargo:rustc-link-arg`.

The installer's `launcher/build.rs` sets `CARGO_PKG_VERSION` to the workspace version before calling it, so `PlumeSetup.exe` carries Plume Suite's version.

**Traps shown by the script:**
- If `windres` fails: with `PLUME_RELEASE` set (every `build.ps1` build) the build script panics ("windres failed (<icon.rc>): a published program needs its icon and version information") and the build stops; in any other build it only warns (`cargo:warning=windres failed: this program has no icon and no version information (it will say version 0.0.0 and offer an update)`). Such a program believes it is `0.0.0` (`plume_update::VERSION` reads its own version information) and `tools/versions.py apps-json` refuses it. `embed_icon` declares `cargo:rerun-if-env-changed=PLUME_RELEASE`.
- **`CARGO_TARGET_DIR` must use backslashes.** Established on a small probe crate (2026-12-16): with `CARGO_TARGET_DIR=C:/.../target` cargo builds `OUT_DIR` as a mixed path (`C:/...\release\build\...\out`), `windres` reports `windres: preprocessing failed.` (the `--preprocessor` path to `pp.bat` is passed unconverted, unlike the paths inside `icon.rc`), so the exe gets no icon, version information or manifest (and a `PLUME_RELEASE` build stops). The same folder written with backslashes works.
- `embed_icon` prints `cargo:rerun-if-changed` only for the `.ico`. Not established whether cargo reruns the script when only the package version changes; after a bump, check the new exe's version (Properties > Details, or `tools/versions.py apps-json`, which refuses a mismatch).

## `build.ps1` step by step

1. `$ErrorActionPreference = "Stop"`, `Set-Location` to the repository.
2. Checks `dlltool.exe` and `windres.exe` in `PLUME_BINUTILS` (default `%USERPROFILE%\.mingw-binutils`); prepends it and `%USERPROFILE%\.cargo\bin` to `PATH`.
3. Sets `PLUME_RELEASE=1` and `RUSTFLAGS` (remapped paths).
4. `python tools\versions.py check` (Python from `PLUME_PYTHON`, default `python`): exit 1 stops the build with "raise the version of the app named above".
5. `python tools\versions.py plan` → JSON list `{key, package, exe, version, stored}`. Prints each app "published file <path>" (packed from the store) or "built".
6. `cargo build --release --target-dir target -p plume-suite -p <every app not stored>` (through `cmd /c` so stderr progress does not stop PowerShell), then stops if the version inside `plume-suite.exe` is not the workspace version (nothing packed); `CARGO_TARGET_DIR` is not used.
7. For each app, `PLUME_<KEY>_EXE` (Plume Web: `PLUME_CORE_EXE`) = the stored file or `target\release\<exe>`; `PLUME_SUITE_EXE`; `PLUME_LOADER_DLL` = the last `WebView2Loader.dll` found under `%USERPROFILE%\.cargo\registry\src\*\webview2-com-sys-*\x64\`. With `PLUME_WITH_MAIL=0`, `PLUME_MAIL_EXE` is removed.
8. `cargo build --release --target-dir launcher\target --manifest-path launcher\Cargo.toml` (then the same version check on `PlumeSetup.exe`): `launcher/build.rs` compresses `plume-suite.exe`, `InterVariable.ttf`, `InterVariable-OFL.txt`, `plume.exe`, `WebView2Loader.dll`, then the apps in the order of its list (`fex` first, `replay`, then `mail` last), and records each exe's version.
9. Empties `dist\` (files only), copies `launcher\target\release\PlumeSetup.exe` to `dist\PlumeSetup.exe`, writes `dist\PlumeSetup.exe.sha256` (`<hex>  PlumeSetup.exe`, lower case, LF).
10. `python tools\versions.py apps-json dist\apps.json --exe key=path ...` (checks each program's version information against its `Cargo.toml`).
11. Prints the path, the workspace version and the size in KB (2.2.0, with 21 apps: 13,206 KB, 12.9 MB).

Outputs: `dist\PlumeSetup.exe`, `dist\PlumeSetup.exe.sha256`, `dist\apps.json`. Never put a sub-folder in `dist` (`tools/winget.ps1` comment: it breaks `build.ps1`, which only removes files).

## Building one thing

```powershell
cargo build --release -p plume-task                          # one app, published settings
cargo build --profile fast -p plume-task --features test-hook   # for end-to-end scripts
cargo test -p plume-task                                     # its unit tests
cargo build --release --manifest-path launcher\Cargo.toml    # the installer: needs every PLUME_*_EXE; use build.ps1
```

Several agents or shells building at once: give each its own `CARGO_TARGET_DIR` (with backslashes, see above), as `apps/cut/README.md` does for Plume Cut.

## Lint and format

`cargo fmt --all` (style in `rustfmt.toml`: `max_width = 160`, `use_small_heuristics = "Max"`) and `cargo clippy --workspace --all-targets` must both be clean. `vendor/wry` is left out of both. Generated tables are `#[rustfmt::skip]`.
