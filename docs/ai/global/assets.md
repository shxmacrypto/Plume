# global: the assets/ folder (logos, icons, font)

Read this when you change a logo or app icon, add an app's icon, touch the interface font, or need to know which file ends up where.

`assets/` has two folders: `assets/brand/` (68 files) and `assets/fonts/` (2 files). App-specific assets live in their app (for example `apps/web/assets/adlist.txt`).

## `assets/brand/`

| Files | What | Used by |
|---|---|---|
| `plume-<key>.svg` (21 apps + `plume-suite.svg`) | the source of each logo: the same rounded square, gloss and feather, one colour per app | `make-icons.py`; Plume Drop embeds `plume-drop.svg` (`apps/drop/src/hub.rs` `ICON`, served to the phone page); Plume Suite's splash draws the feather of `plume-suite.svg` in its own units (`apps/suite/src/splash.rs`) |
| `plume-<key>.ico` | 16, 20, 24, 32, 40, 48, 64, 128, 256 px | each app's `build.rs` through `embed_icon` (resource 1: Explorer, taskbar, Alt+Tab, the window icon); `plume-suite.ico` for Plume Suite and for `PlumeSetup.exe` (`launcher/build.rs`) |
| `plume-<key>-256.png` | 256 px PNG | each app's `LOGO` (`include_bytes!` in its `main.rs` or `ui`), drawn in its window; Plume Suite embeds all of them (`apps/suite/src/ui.rs` `LOGOS`, in the order of `App`, then `plume-suite-256.png`); Plume Music's Discord presence links the GitHub raw URL of `plume-music-256.png` on `main` (`apps/music/src/jam/discord.rs`) |
| `plume-suite-round.svg`, `plume-suite-round-512.png` | round version of the suite logo | Not established from this repository what uses them (the Discord release post uses a `plume-suite-round.png` on the website, `tools/discord-release.ps1`) |
| `family.png` | contact sheet of every logo at 192, 64, 48, 32, 24, 16 px on dark and light | humans, to compare |
| `make-icons.py` | renders each SVG with headless Microsoft Edge (throwaway profile, transparent background) at 1024 px, then Pillow writes `-256.png` and `.ico` | run by hand: `python assets/brand/make-icons.py` (needs Edge and Pillow). Stops if a corner pixel is not transparent. `plume-web` is drawn for the sheet but its PNG and ICO are not rewritten |
| `README.md` | the logo family | |

Adding an app's icon: draw `plume-<key>.svg`, add it to `LOGOS` in `make-icons.py`, run it, commit the SVG, ICO and PNG. Then wire it (`new-app.md`): the app's `build.rs`, its `LOGO`, Plume Suite's `LOGOS`, the website.

Changing an icon changes a shared file: `tools/versions.py check` lists the apps whose code names that file name (a **notice**); bump them if the new icon must reach users.

## `assets/fonts/`

| File | What |
|---|---|
| `InterVariable.ttf` | Inter, variable font, the interface font of every native app |
| `OFL.txt` | its SIL Open Font License 1.1 |

The installer carries both once (`launcher/build.rs`: installed as `InterVariable.ttf` and `InterVariable-OFL.txt` next to the programs), instead of one copy per exe (0.86 MB each, says `crates/plume-ui/src/gfx.rs`). `plume_ui::gfx::font_path` looks next to the running exe, then (non-release builds only) at the repository copy. The website keeps a subset of it (its own **tools/font_subset.py**, `website.md`). Plume Suite's Repair knows the two font files (`apps/suite/src/pages/repair_core.rs` `Target::Font`).

## Elsewhere

- `docs/screens/` (`downloads.png`, `home.png`, `split.png`): README screenshots.
- `docs/whatsnew/<version>/`: pictures of the what's new screen (`whatsnew.md`).
- Website pictures (`assets/screens/*.webp`, `og` images): in the website repository (`website.md`).

## Disagreement found

`assets/brand/README.md` names the browser's files as **../logo.svg**, **../logo256.png**, **../plume.ico** and lists only four logos; the folder has `plume-web.svg`, `plume-web-256.png`, `plume-web.ico` (used by `apps/web/build.rs`) and 22 logos, and there is no **assets/logo.svg** in this repository.
