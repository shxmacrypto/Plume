# global: third-party dependencies, vendored crates, licences

Read this before adding, removing or updating a crate, when you need to know why an app pulls a crate, or what the copies in `vendor/` change.

Versions below are the ones locked in `Cargo.lock` (488 packages in all, mostly transitive); the installer has its own `launcher/Cargo.lock`. Licences are from each crate's `Cargo.toml` `license` field.

## Shared by almost everything

| Crate (locked) | Licence | Used by | Why |
|---|---|---|---|
| `windows` 0.61.3 | MIT OR Apache-2.0 | every package except the installer | Win32, COM, Direct2D, DirectWrite, WIC, Media Foundation... each package lists the API features it needs |
| `windows-numerics` 0.2.0 | MIT OR Apache-2.0 | `plume-ui` and most native apps | `Matrix3x2`, `Vector2` for Direct2D |
| `windows-core` 0.61.2 | MIT OR Apache-2.0 | `plume-ui`, fex, media, music, pdf, replay | COM interface implementation |
| `serde_json` 1.0.157 | MIT OR Apache-2.0 | every app, `plume-ui`, `plume-update`, `mail-core` | settings, `today.json`, `apps.json`, test sockets |
| `serde` 1.0.230 (`derive`) | MIT OR Apache-2.0 | most apps | settings structs |
| `sha2` 0.10.9 | MIT OR Apache-2.0 | `plume-update`, `mail-core`, suite, web, backup, clean, music, passwords, viewer | SHA-256: installer and tool downloads, backups, duplicate finder, PKCE, proofs |

`Cargo.lock` also holds newer majors (`windows` 0.62.2, `sha2` 0.11.3, `getrandom` 0.4.4, `hmac` 0.13.0...) pulled by transitive dependencies.

## Per app

| App | Crates (locked, licence) | Why (from `Cargo.toml` comments or the files that use them) |
|---|---|---|
| web (`plume`) | `tao` 0.34.8 (Apache-2.0), `wry` 0.53.5 vendored (MIT OR Apache-2.0, feature `devtools`), `webview2-com` 0.38.2 (MIT), `aes-gcm` 0.10.3, `argon2` 0.5.3, `sha1` 0.10.7, `miniz_oxide` 0.8.9 (also build-dep), `windows-future` 0.2.1 | window and WebView2; vault encryption; `sha1` for the optional breach check (Pwned Passwords sends the first 5 hex chars of the SHA-1, `src/pwgen.rs`); extension (CRX/zip) and embedded asset compression (`src/ext.rs`, `build.rs`); Windows Hello (`src/hello.rs`) |
| suite | `aes-gcm` (feature `stream`), `argon2`, `miniz_oxide`, `sha2`, `zeroize` 1.9.2 | "Move to another PC" (`pages/moving_core.rs`): Argon2id + AES-256-GCM STREAM, deflate |
| fex | `zip` 9.10.1 (MIT, features `deflate-flate2-zlib-rs`, `aes-crypto`), `sevenz-rust2` 0.30.0 (Apache-2.0, `aes256`, `compress`, `util`, `bzip2`, `ppmd`) | password archives read and written in Rust, no C code (comments) |
| mail (via `mail-core`) | `schannel` 0.1.31 (MIT), `mail-parser` 1.1.2 (Apache-2.0 OR MIT, no default features), `sha2` | TLS by Windows itself (no crypto library to ship); MIME parsing without Asian charset tables; PKCE of Microsoft sign-in (comments) |
| fex, clean, launcher (via `fex-core`) | `memchr` 2.8.4 (Unlicense OR MIT), `regex-automata` 0.4.19 (MIT OR Apache-2.0, minimal Unicode features) | fast search, `regex:` queries without unused Unicode tables (comment) |
| music | `symphonia` 0.5.5 (**MPL-2.0**, features `mp3`, `aac`, `isomp4`, `flac`, `vorbis`, `ogg`, `wav`, `aiff`, `alac`, `pcm`, `adpcm`), `lofty` 0.22.4 (MIT OR Apache-2.0), `rubato` 0.16.2 vendored (MIT), `realfft` 3.5.1 (MIT, no default features), `miniz_oxide`, `webview2-com`, `tungstenite` 0.30.0 (MIT OR Apache-2.0, `handshake`, `native-tls`), `str0m` 0.25.0 (MIT OR Apache-2.0, `wincrypto`), `qrcode` 0.14.1, `sha2`, `hmac` 0.12.1, `aes-gcm` | decoding; tags and covers (`art.rs`, `library.rs`); resampling (`audio.rs`); FFT for alignment of lyrics (`align.rs`, `lyrics/sound.rs`); zip reading (`zip.rs`); a hidden WebView2 page for long Spotify playlists (COM types only, loader opened at run time); WebSocket to the Jam server and the phone link relay; WebRTC data channel to the phone, its QR code and proofs; sealed relay path (`link/seal.rs`) |
| viewer | `str0m`, `tungstenite`, `qrcode`, `sha2`, `hmac`, `pbkdf2` 0.12.2 (MIT OR Apache-2.0), `getrandom` 0.3.4 | WebRTC to the phone, relay WebSocket, pairing QR, password proof (`crypto.rs`) |
| drop | `qrcode`, `getrandom` | pairing QR (`ui/paint.rs`), random tokens (`util.rs`) |
| passwords | `aes-gcm` (`getrandom`), `argon2`, `sha1`, `sha2`, `hmac`, `zeroize`, `rqrr` 0.9.3 ((MIT OR Apache-2.0) AND ISC), `windows-future`; dev: `qrcode` | vault encryption; TOTP codes (`totp.rs`, SHA-1/256 HMAC); reading 2FA QR codes (`qr.rs`); Windows Hello (`hello.rs`) |
| notepad | `regex` 1.13.2 (MIT OR Apache-2.0, `std`, `unicode`, `perf`) | find and replace (`search.rs`) |
| pdf | `lopdf` 0.47.0 (MIT, no default features) | PDF reading and writing in pure Rust: no chrono, no rayon, nothing compiles C (comment) |
| media | `kamadak-exif` 0.6.2 (BSD-2-Clause) | photo information (`exif_info.rs`) |
| create | `miniz_oxide`, `image-webp` 0.2.5 (MIT OR Apache-2.0) | PNG writing (`engine/png.rs`), WebP (`wic.rs`) |
| convert, cut | `miniz_oxide` | unpacking the pinned FFmpeg zip (`tools.rs`); its SHA-256 through `plume-update` |
| backup | `sha2` | file hashes (`engine.rs`) |
| clean | `sha2` | duplicate finder (`dupes.rs`) |
| boost, calendar, clipboard, snap, task | only `windows`, `serde`, `serde_json`, `windows-numerics` | |
| replay | the same, `windows-core`, `windows-future` 0.2.1 (MIT OR Apache-2.0) | `windows-core`: COM interfaces (sound of one program, a file read by Media Foundation); `windows-future`: the answer Windows gives later when asked for a capture without its yellow border |
| installer (`launcher`) | `lzma-rust2` 0.25.0 (Apache-2.0, `std`, `optimization`; `encoder` for build and tests) | LZMA payload, packed by `launcher/build.rs` |

Internal crates: `plume-ui` (`docs/ai/crates/plume-ui/README.md`), `plume-update` (no third-party crate but `sha2`), `plume-defaults` (only `windows`), `fex-core`, `mail-core`, `plume-account` (`docs/ai/crates/plume-account/README.md`).

## Vendored copies (`vendor/`, wired by `[patch.crates-io]`)

| Copy | Upstream | Change (from its `PLUME.md`) |
|---|---|---|
| `vendor/wry` | wry 0.53.5 | 5 changes: `with_profile_name()` sets the WebView2 profile name (containers); IPC from `file:///`, `about:`, `data:` pages no longer panics (`attach_ipc_handler`, address rewritten to `file://localhost/...` or `<scheme>://unparsed/`); `NewWindowFeatures::user_initiated` exposes `IsUserInitiated` (popup blocking); the main-thread dispatcher is also attached when a new-window handler exists (`window.open` no longer hangs); every wait for an answer of WebView2 has an end (`wait_for_answer`). Excluded from the workspace, `cargo fmt` and `clippy` |
| `vendor/lazy_static` | none: Plume's own few lines (MIT) | the `lazy_static!` macro Symphonia asks for (0.5 and 0.6 alike), on `std::sync::LazyLock`; the original is no longer updated. The value is boxed on the heap, the static keeps a pointer: Symphonia's tables stay out of `.data` (594 KB less in the program, measured 2026-12-30). Remove it when `cargo tree -i lazy_static` says nobody asks for it |
| `vendor/rubato` | rubato 0.16.2 | `realfft` without default features: no AVX/SSE/NEON variants of rustfft (0.5 MB); about twice the CPU time for resampling, still under 0.2 % of real time (measured 2026-12-03) |

To update `wry` or `rubato`: copy the new upstream version into the folder and re-apply the blocks marked "Plume" (each `PLUME.md` says where).

## Adding a dependency: checklist

1. Licence: `AGENTS.md`: no code copied from GPL or AGPL projects; a library under MPL-2.0 used unmodified is accepted (`symphonia` in Plume Music). Prefer MIT, Apache-2.0, BSD, Zlib, ISC.
2. Weight: the installer is 12.9 MB at 2.2.0; use `default-features = false` and list features; check the exe size before and after (the website's **tools/sizes.py** reads `dist\apps.json`).
3. No C compilation: the documented toolchain is Rust GNU plus binutils only (no gcc; `tools/icon_res.rs` even fakes the preprocessor), and comments in `Cargo.toml` files prefer pure Rust crates (`lopdf`, `zip`, `sevenz-rust2`).
4. Network: a crate that goes online must not do so on its own; every address is listed in the app README and the website.
5. The apps that get the new crate need a version bump; `tools/versions.py check` lists them as a notice when only `Cargo.lock` moved.
6. Credit it in the README "Credits" if it is a notable part.
