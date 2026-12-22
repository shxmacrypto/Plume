# crates/plume-defaults: recipes
Read this when you add a file type, a new app that can become a default app, or a URL scheme.

## Add an extension to an existing app

1. Add it to the right `ProgId::exts` in `src/lib.rs`. Lower case, no dot.
2. If it needs an optional codec (HEIC-like), add it to `needs_codec` too.
3. If it is an everyday type that must be Plume's before the card says "default", add it to `primary` (careful: `state` then needs it too).
4. Change the app's own list in the same commit: Media `apps/media/src/image.rs` (`PHOTO_EXT`/`VIDEO_EXT`), Music `apps/music/src/library.rs` (`AUDIO_EXT`), Notepad `apps/notepad/src/registry.rs` (`assoc_plan`). Otherwise Windows sends files the app does not read.
5. `cargo test -p plume-defaults` (`specs_are_consistent` catches duplicates across apps).
6. Bump the version of every app that uses the crate and must ship it (`python tools\versions.py bump <app> patch`).

Users get it only after the app is registered again (Plume Suite "Set as default" runs `--register-defaults`).

## Add a new app that can be a default app

1. New `pub const X: Spec` in `src/lib.rs` (unique `app`, `key`, ProgIDs named `Plume<App>.<Type>`).
2. Add it to `ALL` in `mod tests` (the array length changes).
3. In the app's `main`, first thing: `if let Some(code) = plume_defaults::switch(&plume_defaults::X, &args) { std::process::exit(code) }` (copy the pattern of `apps/pdf/src/main.rs`), and add `plume-defaults` to its `Cargo.toml`.
4. Plume Suite: return it from `App::defaults` in `apps/suite/src/apps.rs` (the card then shows "Set as default").
5. Installer: add a row to `DEFAULTS` in `launcher/src/main.rs` (key, name, `Software\Plume\<key>`, every ProgID and scheme). Its array length is fixed (`[...; 6]`): update it. Without this, an app removed while its program is missing leaves its keys.

## Add a URL scheme

Add the scheme to `schemes` (no `://`). `register_plan` and `register_links` both write it; `unregister_plan` removes it. To have it registered at install time (not only on "Set as default"), the installer must run `--register-links` for that app: today `register` in `launcher/src/main.rs` does it for `music` only. Add the scheme to that app's row of `DEFAULTS` too.

## Mistakes people make

- Writing `UserChoice` to "force" the default: Windows resets it (hash). Do not.
- Using `DropTree` on a shared key such as `Software\Classes\.jpg`: it would delete other programs' associations.
- Changing a ProgID name: existing users keep the old one until they unregister; and the installer's `DEFAULTS` must list the new one.
- Testing against the real HKCU: always use `TestRoot` or `PLUME_DEFAULTS_ROOT`.
