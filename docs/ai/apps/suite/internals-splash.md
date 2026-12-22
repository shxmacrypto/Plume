# suite: the feather at start (transparent window, halo, host backdrop blur)

Read this when you change the start animation of Plume Suite, when it shows, its timing, its window, its halo or the
blur behind it.

Code: `src/splash.rs` (includes `src/splash_blur.rs` as module `blur` through `#[path]`). Called from `src/main.rs`
(`splash::open`, `splash::hold`, `splash::ready`, `splash::wait`) and `src/startup.rs`.

## When it shows (`shows(Facts)`)

Launch `Open` (the person opens it) or `Startup` (`--startup`), never `AfterUpdate` (`--updated`, `--update-now`);
switch on (`"splash"` in `Suite\settings.json`: absent = on, `false` = off; `written(on)` writes null to remove the
key, so on = no key); not `startup::busy()` (full screen in front); Windows animation effects on
(`SPI_GETCLIENTAREAANIMATION`; off means nothing at all, not even a fade); not a remote session (`SM_REMOTESESSION`);
not a test window (`PLUME_SUITE_TEST_PORT` set without `PLUME_SUITE_SPLASH_TEST`). A second launch that only brings
the open window forward never reaches it (main.rs returns first).

## Threads and the hub's window

- `open(launch)`: sets `SHARED` (`active`, `started`), spawns the thread "feather" running `play`. A guard (`Done`,
  drop) calls `finished()` whatever happens, even a panic: the hub always shows in the end.
- `hold(hwnd)`: called inside the hub window's creation: cloaks it with `DWMWA_CLOAK` (hidden from the screen, still
  created and painted), records its monitor, and starts a watchdog thread that reveals it after `whole_limit()` +
  100 ms anyway.
- `ready()`: the hub is created and painted (`hub_ready`).
- `reveal()`: uncloaks once. `wait()`: `--startup` with nothing to show waits for the feather to end (at most the
  whole limit + 200 ms) before exiting.
- The monitor: for `Open`, the one Windows passes in `STARTUPINFO` when `STARTF_USEMONITOR` (0x400) is set (started from
  the taskbar of another screen), else the primary; for `Startup`, the primary. If the hub opens on another monitor,
  the feather moves to it (new surface and painter, the blur dropped).

## Timeline (seconds; `PLUME_SUITE_SPLASH_SPEED` 0.05..1 slows it in test builds)

| Constant | Value | Meaning |
|---|---|---|
| `SETTLED` | 0.72 | arrived and settled |
| `REVEAL` | 0.62 | the hub is uncloaked (if ready) |
| `LEAVE` | 0.28 | length of the rise-and-fade |
| `HOLD_MAX` | 1.05 | a hub not ready keeps the feather settled until then at most |
| `SKIP` | 0.14 | leave length after a click or key |
| `IGNORE_INPUT` | 0.25 | input before this is the one that opened the app |
| `HARD_LIMIT` | 1.4 | the window is gone this long after its first frame |
| `SETUP_MAX` | 0.5 | Direct2D + window must be ready within this from program start, else no feather ("slow") |

`pose(t, leave)` (pure, tested for smoothness at 60 Hz): fade-in over 0.30 s, falls 18 DIP over 0.55 s, a damped sway
(7 DIP, 11°, 1.45 Hz, decay 5.5), scale 0.94 → 1, the stem then the white quill line drawn in, a light band across
the vane between 0.38 and 0.70 s, a halo `glow`. Leaving: alpha and glow fade on a cosine, rises 30 DIP·x², grows 5 %.
`leaving(t, hub_ready, skip)` and `reveals(t, hub_ready, skip)` decide when. Input (`Input::pressed`): a mouse button
down (`GetAsyncKeyState`), or `GetLastInputInfo` changed while the cursor did not move (a key); moving the mouse alone
does not count. `PLUME_SUITE_SPLASH_NOSKIP` disables it (filming).

## The window

Class `PlumeFeather`, styles `WS_POPUP`, ex `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_TOPMOST |
WS_EX_NOACTIVATE`; `WM_NCHITTEST` → `HTTRANSPARENT`, `WM_MOUSEACTIVATE` → `MA_NOACTIVATE`: click-through, no taskbar
button, not in Alt+Tab, never focused. Size `CANVAS` 560×600 DIP centred on the monitor's work area (`centred`);
feather height `FEATHER_H` 196 DIP resting at `REST` (280, 318). Frames: drawn with Direct2D into a 32-bit DIB
(`Surface`) through an `ID2D1DCRenderTarget` (software target with `PLUME_SUITE_SPLASH_SOFTWARE`), given to the window
with `UpdateLayeredWindow(ULW_ALPHA)`, paced by `DwmFlush` (8 ms sleep if it fails). Shown with `SWP_SHOWWINDOW` after
the first frame.

Drawing (`Painter::frame`): the feather alone into a compatible bitmap target (vane path filled with a gradient
`0x7fdcff → 0x2f95ff → 0x7d7aff`, optional light band, partial stem 3.2 px and quill 1.5 px through custom dash
styles), then on the window: the halo bitmap, a blue shadow (`CLSID_D2D1Shadow`, deviation 7, colour (0.08, 0.22,
0.85, 0.24·alpha²), offset 6 DIP down; skipped if effects are unavailable), the feather at `alpha`. Geometry comes from
`assets/brand/plume-suite.svg` (64×64 units, middle `MIDDLE` (31.8, 31.5), height `UNITS_H` 40).

Halo: computed on the CPU every frame (`halo`): radius `HALO_R` 232 DIP, peak opacity `HALO_PEAK` 0.72, fall
`0.6 v³ + 0.4 v²` with v = 1 − u² (exactly zero and flat at the rim), colours `0x95e4ff`, `0x4cb8ff`, `0x2f80ff`,
`0x6a5cff`; a 1024-step table on distance², fixed triangular dither per pixel. A test checks the rim always stays
20 px inside the window during the motion.

## The blur behind (`splash_blur.rs`)

A second click-through window (`PlumeFeatherBlur`, adds `WS_EX_NOREDIRECTIONBITMAP`) created before the feather's so
it sits just under it, covering only `blur_area(scale)` (the places a circle of `BLUR_R` 150 DIP goes through while
the feather sways 8 and rises 50; a test keeps it inside the halo). Windows composes the blur itself: no screen
capture. Steps: `allowed()` (registry value `EnableTransparency` of
`HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize` not 0, battery saver off via
`GetSystemPowerStatus`), `CreateDispatcherQueueController` looked up
in `CoreMessaging.dll` loaded at run time from System32 only (`LOAD_LIBRARY_SEARCH_SYSTEM32`), `DwmSetWindowAttribute(17 = DWMWA_USE_HOSTBACKDROPBRUSH)` (fails before Windows
11 → no blur), a `Compositor` with `ICompositorDesktopInterop::CreateDesktopWindowTarget`, a root visual of
`LAYERS` = 32 concentric discs of `CreateHostBackdropBrush`, each clipped to its circle with an opacity so that the
stacked cover equals `blur_fall(u)` = smoothstep of 1 − u². Each frame `Blur::set(glow, centre)` sets the root's
opacity and offset. Any failure: halo alone; the reason is noted. Test variables: `PLUME_SUITE_SPLASH_NOBLUR`,
`PLUME_SUITE_FAKE_NOTRANSPARENCY`, `PLUME_SUITE_FAKE_SAVER`.

`PLUME_SUITE_SPLASH_LOG` (test-hook builds): a JSON note of the run (frames, longest gap, rect, scale, skipped,
revealed, leave, ended, shadow, setup, blur, failed, speed, work times, halo radius).
