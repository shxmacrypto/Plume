# music: stage, lyrics over games, Liquid glass

Read this when you change the stage (music video with the sung words alone), the lyrics overlay window over games (Ctrl+Shift+L), or Liquid glass.

Files: `src/ui/stage.rs` (`Stage`, `paint_stage`, `shake_of`, `rows`, `letters`), `src/ui/overlay.rs` (`Overlay`, themes, layered window, global hotkey), `src/ui/liquid.rs` (`Liquid`, `Pane`, glass panes), `src/ui/anim.rs` (springs, ramps, wobble). Drawing primitives come from `plume-ui` (`Frost`, `Look`, `Shape`).

## Stage (`ui/stage.rs`)

- "Now playing" with only the music video (or the chosen background) and the line being sung in the middle, each word arriving as it is sung, each word a piece of glass that bends and frosts the picture (plume-ui shapes made from the word's alpha; `letters` splits ink columns into letters so each letter can move).
- On/off: `Hit::Stage` or key **K** while "Now playing" is open (`toggle_stage`); Esc leaves it. `staged()` = on and "Now playing" open. The stage wants the music video (`wants_clip`).
- Settings: `stage_one` (one word at a time instead of the line filling up; `Hit::StageStyle`), `stage_shake` 0 off / 1 soft / 2 normal (default) / 3 strong.
- Words: `ARRIVE` = 0.24 s to land (a small overshoot, `land`), the line leaves in `LEAVE` = 0.18 s; rows wrapped by `rows(widths, space, max)`.
- Bass shake: `shake_level(level)` → (bass where it starts, bass where it is full, distance): soft (0.76, 0.98, 0.55), normal (0.66, 0.92, 1.0), strong (0.56, 0.84, 1.6). `shake_of = smoothstep(heavy) × (0.3 + 0.7 × beat)`. The spectrum thread runs at 60 fps while the stage plays (see [internals-visualizer.md](internals-visualizer.md)); off with reduce motion.
- Player buttons are hidden; moving the pointer shows a way out for `STIRRED` = 2.6 s.
- Window timer 15 ms on the stage (about 64 images a second with Windows' 15.6 ms ticks; comment in `App::kick`).

## Lyrics over games (`ui/overlay.rs`)

- A separate top-most, layered (`UpdateLayeredWindow` with per-pixel alpha), click-through window drawn with Direct2D into a DIB. Not activated.
- Toggle: global hotkey **Ctrl+Shift+L** (`RegisterHotKey`, id `HOTKEY` = 0x504c, `MOD_NOREPEAT`), or the lyrics menu. While another program has the keys (`Overlay::keys` = `Some(false)`), the settings say so and `overlay_keys_tick` asks for them again every 5 s; a test (`PLUME_MUSIC_TEST_PORT`) never asks. Showing it minimises Plume Music when `overlay_minimize` is on (default true).
- Themes `THEMES` (name, default width, height in DIP): `shadow` 900×170 (default), `karaoke` 900×150, `line` 620×84, `veil` 900×150, `column` 400×340, `card` 340×430, `glass` 420×300. Default place: low and centred; `line` bottom-left; `column`/`card`/`glass` on the right.
- Settings: `overlay_theme`, `overlay_color` (`COLORS`: `cover`, `white`, `rose`, `blue`, `green`, `orange`, `violet`), `overlay_size` (0/1/2), `overlay_bg` (0..1 darkness behind), `overlay_rects` (per theme `[x, y, w, h]` in pixels, saved when moved; a place that is no longer on a screen, 80 × 40 pixels of it at least, is kept but not used: the default place then, `on_a_screen`).
- "Move and resize" (`overlay_edit`, `Hit::Action("overlay_edit")`): the window catches the mouse (drag, corner) until "Done" or a right click; sample lines are shown when no timed lyrics.
- Timer `TIMER` id 5: 16 ms for `karaoke` (fills word by word), else 33 ms; stops when hidden and faded out. Nothing is drawn while everything an image is made of (`Image`: words, place in them, colours, settings, screen scale) is the same as for the last one: a song paused, between two lines, no timed words. `glass` moves by itself (still with fewer animations). A cover not on the disk yet is looked for at each tick. `EndDraw` failing (the graphics driver started again): everything is made anew at the next tick.
- What it shows (`sung`): the current line (shown 0.25 s early), progress and word fill; during a crossfade the coming song once the mix passed half. Untimed lyrics: "These lyrics are not timed."; none: "No lyrics for this song.".

## Liquid glass (`ui/liquid.rs`)

- Setting in effect `glass` = the person's own choice (`glass_own`, stored as `glass`) once `glass_chosen`, otherwise Plume Suite's Glass switch (`Settings::settle_glass`, `plume_ui::look::suite_glass`). Default off. `glass_strength` 0 subtle / 1 strong. `main.rs` calls `plume_ui::look::own_glass()` so the shared glass is never drawn as well.
- On: a slow living background of the cover colours behind the whole window (`paint_ambient`, repainted every 66 ms when only it moves), and the sidebar, player bar, top bar, side panel, menus, dialogs, cards and "Now playing" panels become glass panes (`Pane::Chrome`, `Card`, `Pill`, `Menu`, `Over`; `frost_for`, `look_for`).
- Motion: pages arrive on a spring (`page_in`, `card_in`), menus open like jelly (`menu_jelly`), buttons squish when pressed (`squishy`, `press_squish`), a light follows the pointer over glass, the sung line glows (`line_glow`). Reduce motion: the glass stays, nothing bounces or follows.
- Off: nothing in this module draws.
