# global: glossary (the project's own words)

Read this when a word in the code, a comment or a document has a meaning of its own in Plume (hub, card, mark, store, glass...): one line each, with where it lives.

| Word | Meaning | Where |
|---|---|---|
| suite / Plume Suite | the whole product (23 programs + installer) and also its hub program `plume-suite.exe`; its version is the release tag | `apps/suite`, `[workspace.package]` of `Cargo.toml` |
| hub | Plume Suite's window: installs, opens, updates, repairs and removes the apps, holds the shared settings | `apps/suite/src/ui.rs` |
| app key | the short name of an app (`music`, `cut`, `web`...): installer command line, `apps.json`, folders | `apps/suite/src/apps.rs` `INFO`, `tools/versions.py` `APPS` |
| card | one app's tile in the hub (logo, version, Install/Open/Update) | `apps/suite/src/list.rs` (`TILE_H`), `apps/suite/src/apps.rs` `SHOWN` |
| installer / setup | `PlumeSetup.exe`, built from `launcher/` (not the app Plume Launcher, `apps/launcher`) | `launcher/src/main.rs` |
| Today | the hub page that shows what each app says now, from each app's `today.json` | `crates/plume-ui/src/today.rs`, `apps/suite/src/pages/today_core.rs` |
| what's new | the hub screen of pictures and texts after an update | `docs/whatsnew/`, `apps/suite/src/news.rs` (`whatsnew.md`) |
| splash | the feather of the suite logo shown alone for about a second when Plume Suite starts | `apps/suite/src/splash.rs` |
| Repair | the hub's check of the installed files against the installer kept on the PC | `apps/suite/src/pages/repair_core.rs` |
| Move to another PC | the hub's encrypted export of the apps' settings and data | `apps/suite/src/pages/moving_core.rs` |
| look | the shared appearance chosen in Plume Suite: theme, accent, interface size, glass | `crates/plume-ui/src/look.rs` |
| glass (shared glass) | Plume Suite > Appearance > Glass: every kit app draws its backgrounds and surfaces as frosted panes | `crates/plume-ui/src/glass.rs` `shared_begin`, `Theme::glass` |
| liquid glass | Plume Music's own glass (bent at the rim, a lens under the pointer, glass letters) | `crates/plume-ui/src/glass.rs`, `apps/music/src/ui/liquid.rs` |
| marks (glass) | the exact background and surface colours of `Theme::glass` that the canvas replaces by glass | `crates/plume-ui/src/theme.rs` `glass_class` |
| ring (keyboard) | the frame around the control the keyboard is on, since Tab was pressed and until the mouse is used | `plume_ui::window` `Window::ring`, `ring_off` |
| asleep (window) | a hidden kit window without drawing surface: nothing is drawn until it is shown | `crates/plume-ui/src/window.rs` `Window::rest`, `create_hidden` |
| mark (window) | a window property naming an app's window, so a second launch finds it and sends its command line | `plume_ui::window` `Window::mark`, `find`; each app's `MARK` |
| kit | `plume-ui`, the interface library of every native app | `crates/plume-ui` |
| DIP | device-independent pixel (1/96 inch), the unit of all kit drawing | `crates/plume-ui/src/geom.rs` |
| hits | the list of clickable rectangles registered while painting a frame | `plume_ui::Hits` |
| test hook | the `test-hook` cargo feature and each app's `test_hook.rs`: a JSON socket on 127.0.0.1 that drives the window in tests | `apps/<key>/src/test_hook.rs` (`testing.md`) |
| the desktop nobody sees | a second Windows desktop made by a test: what opens there is not on the screen and takes no key | `apps/replay/tests/e2e.py` (`testing.md`) |
| own version | an app's version, separate from the suite's, written in its exe | `apps/<key>/Cargo.toml`, `plume_update::VERSION` (`versions.md`) |
| guard | `tools/versions.py check`: refuses a build where a changed app was not bumped | `tools/versions.py` `judge` |
| plan | `tools/versions.py plan`: per app, build it or take the stored file | `tools/versions.py` `plan`, `build.ps1` |
| store of published programs | the copies of every published program, by app and version, outside git, reused when an app did not change | `tools/versions.py` `store_dir`, `store_fill` |
| `apps.json` | the release file giving each app's version, size and SHA-256 | `crates/plume-update/src/catalog.rs` |
| tools (downloaded) | FFmpeg and yt-dlp, fetched with a pinned SHA-256 by Music, Convert, Cut (and Plume Web's video download) into a shared folder | `apps/suite/src/tools.rs` `has_tools`, `apps/web/src/setup.rs` `TOOLS_USERS` |
| needs | an app installed with another (Plume Boost needs Plume Backup) | `apps/suite/src/apps.rs` `needs`, installer `ONES` |
| Set as default | registering an app for file types in place of Windows' apps | `crates/plume-defaults` |
| Jam | Plume Music: friends hear the same songs at the same moment, each from their own app; a small server keeps queue and position | `apps/music/src/jam/mod.rs`, `apps/music/jam-server` |
| stage | Plume Music's "Now playing" with only the video or background and the sung line in glass letters | `apps/music/src/ui/stage.rs` |
| Recap | Plume Music's summary of the listening history | `apps/music/src/recap.rs` |
| clip | Plume Replay: the last moments of a game, saved as a video file when the person presses the key | `apps/replay/src/ui/flow.rs` |
| ring (of a game) | Plume Replay: the encoded pictures and sounds of the last moments, in memory; the oldest leave as new ones come. Nothing to do with the keyboard's ring | `apps/replay/src/engine/ring.rs` |
| pad (sticky pad) | Plume Notepad's small coloured note window, always on top unless unpinned | `apps/notepad/src/pads.rs` |
| peek | Plume Calendar's small card that shows one event, with Edit, Delete, Close | `apps/calendar/src/ui/mod.rs` (`Peek`, `Hit::PeekEdit`) |
| container | Plume Web: tabs with their own cookies and storage, a separate WebView2 profile | `vendor/wry` `with_profile_name`, `apps/web/src/main.rs` |
| sleeping tab | Plume Web: a tab unloaded to save memory | `apps/web/src/main.rs` (`sleep`) |
| snapshot | Plume Boost: the saved state of Windows settings before a change, to undo it | `apps/boost/src/snapshot.rs` |
| imaginary PC | Plume Boost's fake backend used by every test build | `apps/boost/src/backend/fake.rs` |
| broken | an app that ships with a known problem: its card says so | `apps/suite/src/apps.rs` `BROKEN` |
