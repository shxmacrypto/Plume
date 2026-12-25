# plume-update: versions (suite, own program, any program file) and the start-up table

Read this when you change how a program knows its own version, how the hub reads an installed program's version, or
which program writes which "start with Windows" value.

## Two versions since 2.0.0

- `SUITE_VERSION`: the release tag, `[workspace.package]` version (`CARGO_PKG_VERSION`). At build time
  `PLUME_TEST_VERSION` (non-empty) replaces it: tests only (two suites installed one after the other); build.ps1 never
  sets it. Only the hub and the installer use it.
- `VERSION` (static `OwnVersion`): the running program's own version, read once (a `OnceLock`) from its version
  information in memory; `"0.0.0"` when it has none (unit test binaries). `Display` and `as_str()`. Used as
  `format!("Plume Clean {}", VERSION)` and in the User-Agent `Plume/<VERSION>`.

The version information comes from each app's own Cargo.toml through `tools/icon_res.rs` (included by each `build.rs`),
so an app whose code did not change stays byte for byte the same file between suite releases.

## Reading `VS_FIXEDFILEINFO`

- `signature()`: the 8 bytes `BD 04 EF FE 00 00 01 00` (signature `0xFEEF04BD`, structure version 1.0), built at run
  time with `black_box` (`0xFEEF04BC + 1`, `0xFFFF + 1`). Reason (comment): no program, above all the installer, may
  carry these bytes as a constant before its own version block, because published hubs find the first match.
- `fixed_file_version(bytes)`: first match of the signature; file version MS at +8, LS at +12; returns
  `"<MS>>16>.<MS&0xFFFF>.<LS>>16>"` (three parts; the fourth is dropped).
- `resource_range(head)`: from the DOS/PE headers: `MZ`, `e_lfanew` at 0x3c, `PE\0\0`; optional header magic 0x20b
  (PE32+, data directories at +112) or 0x10b (PE32, +96); at least 3 directories; the resource directory (third) RVA
  and size; the section that contains that RVA gives its file offset. Returns (offset, length).
- `file_version(path)`: reads the first 4096 bytes, finds the resource range (refuses > 64 MiB), seeks and reads only
  that range. None for a non-program or a program without version info. Used by the hub on every installed program
  and on the kept installer.
- `exe_version(bytes)`: same from bytes in memory (resources only when the headers say where; else the whole buffer,
  for test files). The hub's Repair page uses it (`repair_core::pe_version`).
- `own_image_version()`: same walk on the module mapped by Windows (`GetModuleHandleW(null)`), no file read.

A test builds a fake PE with a decoy version 9.9.9 in its code section and the real 1.10.3 in its resources:
`fixed_file_version` on the whole file finds the decoy, `exe_version` and `file_version` find 1.10.3.

## The start-up table (`src/startup.rs`)

One table, `STARTERS: [Starter; 23]`, so a start switched on in the hub is byte for byte the value the app writes
itself (and the value Plume Task's "Add a Plume app" wrote in 1.9.0). `Starter { key, name, exe, arg }`:

- Value name in `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` = `name` ("Plume Music").
- Data = `Starter::command(dir)`: `"<dir>\<exe>"` then ` <arg>` if any.
- `arg`: `Some("--startup")` for `suite` (Plume Suite); `Some("--background")` (`BG`) for viewer, launcher, passwords,
  backup, clipboard, calendar, notepad, snap, replay (a test holds this list); None for the others (their window opens at sign-in).
- Order: suite, then the hub's `ALL` order.
- `by_name(name)` (case ignored, as Windows compares value names), `by_key(key)`.
- Not in the table: Plume FEx's `"Plume FEx Win+E"` (`--hotkey`, only FEx changes it) and Plume Boost's
  `PlumeBoostGpu`. The installer (`launcher/`) keeps its own copy of the names; a test there compares.
