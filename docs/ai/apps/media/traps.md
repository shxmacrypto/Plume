# media: traps
Read this when something in Plume Media looks wrong or odd before you "fix" it, or before a change that might break an invariant.

Paths start at `apps/media/src/`.

## Invariants

- **A user's file is replaced only by a file that was checked.** JPEG rotation: the temp file must decode; PNG/BMP/TIFF: the temp file is decoded and compared pixel by pixel, with format, profiles, resolution and metadata kinds, before the rename. On any doubt the original stays and the turn is kept in the app only.
- **Nothing is lost without asking.** A rewrite that cannot keep depth, colour profile or metadata returns `Rotated::WouldLose` and the user chooses (test `m1_a_loss_is_asked_never_silent`).
- **Rotated files keep their modification date**, so the library order does not change; the thumbnail is therefore dropped by hand (its key would not change).
- **`store.json` and `settings.json` are never written over when they could not be read** (`Store::held`, `Settings::hold`); a damaged one is moved aside, never deleted.
- **Worker results are checked before use**: same open path (`decoded_arrived`), same video generation (`vgen`), same scan (`Arc::ptr_eq` on `Progress`), same pin key.
- **A scan's result never replaces a list as it is**: `App::merged` first, or what was deleted, turned or learnt while it ran is undone.
- **A picture of the page is named by its path in a menu** (`MenuAct`), never by its position: the list can change while the menu is open.
- **No question to the disk per file on the window's thread**: the folder of an opened file and the subtitles are listed on a thread (`soon`), and `folder_files` asks only about links.
- **Tests make no sound and touch no real data**: `settings::sound_allowed` is false in `test-hook` builds; `PLUME_MEDIA_DIR` empties the default library; `PLUME_MEDIA_REG_ROOT` moves the registry writes.
- **Sizes from files are not trusted**: GIF canvas ≤ 64 Mi pixels (`GIF_MAX_PX`), frames ≤ 300 MiB, video frames ≤ 2²⁶ pixels (`FRAME_MAX_PX`), buffer rows checked (`video::rows`, `with_pixels`), JPEG segment lengths checked.

## Decisions and their reason

| Decision | Reason (source) |
|---|---|
| Decode the file given on the command line before the window exists | the photo shows at once (`main` comment) |
| Screen-size decode first, full size only past it | memory and speed; full decode at 16384 when zoomed past 105 % of the decoded size |
| Media Engine in frame-server mode, frames copied into a WIC bitmap | controls and subtitles drawn over the picture, no child window (`video.rs` module comment) |
| Approximate seeks while dragging the bar | the nearest key frame comes much faster (comment in `Player::seek`) |
| Thumbnails cached by path + mtime + size | a changed file gets a new one without any bookkeeping |
| Resume points forgotten only for files missing on a present fixed drive | a USB disk or a share may come back (comment in `forget_gone`) |
| GIF delay 0 or 1 shown as 100 ms | as browsers do (comment) |
| Viewer always dark | photos look right on a dark surround (`paint_all` comment) |
| "Open with" only, not default app, from Settings | Windows keeps the user's default app (`openwith.rs` module comment) |

## Looks wrong, is right

- `Item::taken` of a photo without EXIF is the file's local modification time, so photos copied later sort by copy date.
- EXIF dates have no time zone: they are kept as wall-clock seconds and never converted.
- A file opened from Explorer that is not in its folder listing (e.g. an extension not in the lists) is put first in the sequence.
- `Photo::written` counts turns already written to the file, so the decode that follows does not turn the view a second time.
- Pins and library folders are separate: a pinned folder is scanned on its own and does not join the library.
- `PLUME_MEDIA_LIBRARY` replaces the saved library folders at every load.
- `App::set_fullscreen` and `Event::Resized` do not place the photo: the size of the window is only known by the next image, which does it (`App::follow_stage`).
- `App::turned` also counts the times a file was found changed on the disk: anything decoded before counts no more.
- The single-instance message carries every argument, but only the first existing file is opened.

## Windows quirks handled

- WIC "component not found" (`0x88982F50`) → a clear message about Store extensions.
- Full screen saves the window style and placement and restores them (`Saved`); the window is made a popup over the monitor's rectangle. `WS_MAXIMIZE` is taken out both ways: a window that keeps it leaves room for a frame at its top, and the saved placement maximizes it again by itself.
- Timers come only when nothing else waits, and a film or a GIF always has an image waiting: the window hook of `accept_drops` lets one timer pass before each image (`crates/plume-ui/traps.md` 16).
- WIC and Media Foundation refuse paths of more than 260 characters unless they are in raw form: `files::long`, only to open a file.
- In pause, the Media Engine can say it reached the time asked for before the picture is decoded (one time out of three on small cores), then gives none (`OnVideoStreamTick`: S_FALSE and `i64::MIN`), even asked for that time again. `Player::claim` asks for a step (`FrameStep`), which gives that very picture. Seen only when the tests run on the small cores.
- RGB32 frames from the Source Reader have an undefined fourth byte: forced opaque.
- Frames padded to multiples of 16: the display aperture gives the part shown.
- `GetDpiForWindow` × `plume_ui::window::zoom()` converts the drop point.
