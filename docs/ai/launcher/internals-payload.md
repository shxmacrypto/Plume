# launcher (installer): the payload (compression, table, versions, hashes)
Read this when you change what the installer carries, how it is compressed or checked, or `--list`.

Files: `build.rs`, `src/pack.rs`, `src/payload.rs`, `src/exever.rs`, `src/sha256.rs`. The programs are **data inside an ordinary exe**: no executable packer, nothing rewrites itself (comment at the top of `src/payload.rs`).

## Build time (`build.rs`)

1. `workspace_version`: version = `PLUME_TEST_VERSION` if set and not empty, else the `version` line of `[workspace.package]` in the root `Cargo.toml` (panics if missing). Exported as `cargo:rustc-env=PLUME_SETUP_VERSION`. The `version = "1.4.1"` in `launcher/Cargo.toml` is NOT used (its own comment says so; `release.ps1` still bumps it).
2. Sets `CARGO_PKG_VERSION` to that version, then `embed_icon(assets/brand/plume-suite.ico, "Plume Suite Setup", "PlumeSetup.exe")` (from `tools/icon_res.rs`): icon, version information, manifest.
3. Builds the file list **in stream order**:

| # | Installed name | Source |
|---|---|---|
| 1 | `plume-suite.exe` | `PLUME_SUITE_EXE` |
| 2 | `InterVariable.ttf` | `assets/fonts/InterVariable.ttf` |
| 3 | `InterVariable-OFL.txt` | `assets/fonts/OFL.txt` |
| 4 | `plume.exe` | `PLUME_CORE_EXE` |
| 5 | `WebView2Loader.dll` | `PLUME_LOADER_DLL` |
| 6… | `plume-<app>.exe` | `PLUME_<APP>_EXE` for fex, viewer, music, drop, launcher, passwords, media, task, clean, backup, clipboard, pdf, calendar, convert, notepad, cut, create, boost, then mail unless `PLUME_WITH_MAIL=0` |

   Order matters: a first install needs only the first three, and decompression stops after the last file wanted (comment in `build.rs`). `build.ps1` sets these variables; a missing one panics.
4. `pack::pack` compresses; writes `payload.bin` (the stream) and `payload.rs` in cargo's `OUT_DIR`; the latter is included by `main.rs`, which defines:
   - `static BLOB: &[u8]` = `include_bytes!` of payload.bin;
   - `const DICT_SIZE: u32`;
   - `static FILES: [payload::Entry; N]` (name, offset, size, crc);
   - `static VERSIONS: [(&str, &str); M]`: each carried `.exe` and its `a.b.c` read by `exever::exe_version`.
5. `cargo:rerun-if-changed` on every input file and the workspace `Cargo.toml`; `rerun-if-env-changed` on every variable.

## Compression (`pack::pack`)

- All files back to back in one stream: apps share much code, one stream finds it again across programs.
- Filter x86 BCJ (`BcjWriter::new_x86`, start 0): call addresses become absolute, hence repeated.
- Then LZMA2 (`lzma-rust2` 0.25, pure Rust): `Lzma2Options::with_preset(9)`, `nice_len = 273`, `depth_limit = 512` (like `xz -9e`).
- Dictionary = total size rounded up to 1 MiB, clamped to [1 MiB, `DICT_MAX` = 32 MiB]. Reason (comment on `DICT_MAX`, measured on 1.4.1 with 34.3 MiB of programs): 32 MiB costs 27 KB more than a dictionary covering everything, for 82 MiB of peak memory during an update instead of 112; 16 MiB would cost 0.56 MiB more.
- Table entry per file: (name, offset in the uncompressed stream, size, CRC-32).
- The raw LZMA2 stream does not carry the dictionary size: `DICT_SIZE` is given back to the reader.
- `Cargo.toml` builds `lzma-rust2` and `build.rs` at `opt-level = 3` even in release (`opt-level = "s"` elsewhere): otherwise compression would take minutes (comment in `Cargo.toml`).

## Decompression (`payload::Payload`)

- `Payload::new(blob, dict_size, files)` reads and allocates nothing.
- `get(name)`: case-insensitive lookup (`NotFound` "… is not in this installer" otherwise). If the bytes are not decompressed yet, it reserves the final size once (largest offset+size, so the buffer never re-allocates), then `read_exact` from the stream **up to the end of that file only**. Later calls for earlier files are slices of what is already there; nothing is decompressed twice.
- A read error marks the payload `broken`; every later call for data not yet out returns `InvalidData` "damaged installer (stream)".
- Every returned slice is checked against its CRC-32 (IEEE, `crc32`, table built at compile time); mismatch → `InvalidData` "damaged installer (<name>)". A damaged stream never gives wrong bytes (test `a_damaged_stream_never_gives_wrong_bytes`).
- `main` creates one `unpacker()` per run and drops it before registering and opening apps (frees the memory).
- `why` turns `InvalidData` into the `damaged` text ("This installer is damaged. Download it again.").

## Versions (`exever.rs`)

`exe_version(bytes)` finds the resource section through the PE headers (`MZ`, `PE\0\0`, optional header `0x20b` or `0x10b`, data directory 2), then the first `VS_FIXEDFILEINFO` signature `BD 04 EF FE 00 00 01 00` inside it, and returns `major.minor.patch` from `dwFileVersionMS` and the high word of `dwFileVersionLS`.

`exever` is compiled only into `build.rs` and the tests (`#[cfg(test)] mod exever` in `main.rs`): **the installer must not carry those eight signature bytes before its own version information**, because published hubs read an installer's version from the first such signature in its bytes (comment at the top of `src/exever.rs`). Searching only inside the resources also matters for programs whose code contains the same signature (Plume Suite, apps using plume-update).

## SHA-256 (`sha256.rs`)

FIPS 180-4, written here so the installer gets no extra dependency. `hex(data)` returns lower-case hex like `plume_update::sha256_hex`. Used only by `--list`; Plume Suite compares those hashes with the installed files (Settings › Repair).

## Size

`build.ps1` prints the size; `AGENTS.md` quotes about 11.7 MB. Test `the_installer_carries_every_program` requires `BLOB` to be less than half the uncompressed total.
