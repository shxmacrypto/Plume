# plume-ui: liquid glass and shared glass

Read this when you touch `src/glass.rs` or `src/glass/shape.rs`, draw glass panes or glass letters in an app, or debug the "Glass" appearance of Plume Suite.

Two features share one per-canvas `glass::State` (`Canvas::glass`, created on first use, dropped with the render target on device loss):

1. **Liquid glass** (app-driven): `Canvas::glass_source`, `Canvas::glass`, `Canvas::glass_shape_new`, `Canvas::glass_shape`. Only Plume Music calls them (it also calls `look::own_glass()`).
2. **Shared glass** (Plume Suite > Appearance > Glass, `look::glass()`): automatic in every other kit app, through the colour marks of `Theme::glass` (`api-look.md`). The kit calls `Canvas::shared_begin` before each `Handler::paint`.

Both need Direct2D 1.1: the render target must cast to `ID2D1DeviceContext` and the effects `CLSID_D2D1Border`, `CLSID_D2D12DAffineTransform`, `CLSID_D2D1GaussianBlur`, `CLSID_D2D1ColorMatrix`, `CLSID_D2D1DisplacementMap`, `CLSID_D2D1Composite` must be creatable. Otherwise `State::dc` is `None`: `glass_capable()` is false, liquid panes are a flat `Look::frost` colour with the same rim and light, and shared glass is off (surfaces are the glass theme's translucent colours).

## The frost (`State::capture`, struct `Stage`)

`capture(rt, &Frost)` copies what was drawn so far (`CopyFromRenderTarget` into `src`, a bitmap of the surface's pixel size and DPI), then runs the `Stage` chain once into `soft`, a target bitmap of **half** the pixels (`div_ceil(2)`): `border` (clamp edges) → `shrink` (affine scale kx, ky) → `blur` (Gaussian, standard deviation `frost.blur * kx`, hard border, balanced) → `vivid` (colour matrix `vivid_matrix(vibrance, lift)`: saturation around Rec. 709 luminance plus `lift` of light). For panes, `grow` scales `soft` back by 1/kx and `edge` clamps it; `stage.edge` output is the frosted picture. Sizes are changed by effects at the surface's own DPI because a bitmap of another DPI read by an effect is resized by Direct2D and smears its edges (comment on `Stage`). `fresh` says the copy belongs to this frame; `new_frame` (from `Canvas::begin`) resets it and the per-frame effect counter `used`.

`Frost::default()` = blur 16, vibrance 1.3, lift 0.04.

## A liquid pane (`Canvas::glass(q, radius, &Look)`)

Skipped when `q` is smaller than 2 DIP or `opacity <= 0.003`. Steps:

1. Shadow: 6 rounded rects growing by 2.6 DIP, 3 + 0.9 i DIP lower, alpha `0.04 * shadow * opacity` each.
2. `State::picture`: needs `fresh`. Takes (or creates) the next `Chain` of effects: one chain per pane per frame, because an effect may still be read when the frame ends. The edge map comes from `State::map` (cache key: pixel size, radius x4, bevel x4; cleared beyond 40 entries) built by `bevel_map`; `Look::map_for` lets an animated pane reuse the map of a fixed size, stretched.
3. Displacement: `place` (affine to the pane) → `place_border` (clamp, `D2D1_PROPERTY_CACHED` so the placed map stays on the GPU while the pane does not move) → `disp` on the frosted picture, scale `refract * 2` (map values give ±0.5 of the scale). With `chroma > 0.01`: `disp_r` at `1 + chroma`, `disp_b` at `1 - 0.6 chroma`, green from `disp`; `pick[0..3]` keep one channel each with a third of the alpha, `sum` adds them (`Composite` PLUS). With `lens`: a 128 x 128 `lens_map` placed at the pointer and a second displacement (`k * 2`).
4. The picture is painted through an image brush in the rounded rect (no layer), at `opacity`; without a picture, `Look::frost` as a flat fill.
5. Over it: `tint`; a sheen (white 0.16 x rim at top → 0 at 0.55..0.7 → 0.06 x rim at bottom); optional radial `light`; the rim: a 1.2 DIP rounded stroke with a diagonal gradient (0.95, 0.28, 0.08, 0.22, 0.62 x rim) lit from the top left; a darker 1 DIP line 1.8 DIP inside (the glass thickness, black 0 → 0.10).

`Look::default()`: refract 12, bevel 16, chroma 0, tint black a 0.2, frost `0x202024` a 0.86, rim 0.6, shadow 0.5, opacity 1.

### The maps (pure functions, tested)

- `bevel_profile(t) = t² (1.6 - 0.6 t)` for t in 0..1: flat inside, steeper toward the rim.
- `edge_at(x, y, w, h, radius, round)`: signed distance inside a rounded rect and the outward direction; `round >= radius` makes the direction turn smoothly around corners over the whole bevel.
- `bevel_map(w, h, radius, bevel)`: BGRA bytes; red = x offset, green = y offset, 128 = none (`encode` maps -1..1 to 1..255). Only the band along the edge is computed (rows between corners: only both sides). Tests: flat inside, growing toward the rim, mirrored sides opposite, no seam in corners, a pill works.
- `lens_map(n)`: inside the circle the picture is pulled toward the middle, `(1 - u²)² * 1.6`, neutral on and outside the border.
- `vivid_matrix(s, lift)` (keeps colours at 1 when s = 1), `channel_matrix(ch)`.

## Glass shapes (letters): `src/glass/shape.rs`

`Canvas::glass_shape_new(w, h, alpha, bevel) -> Option<Shape>`: `alpha` = coverage 0..255 per pixel (refused when `w` or `h < 3` or `alpha` too short). `shape_maps` computes once, on the CPU: `mask`, displacement `map` (gradient of a box-blurred relief, radius `bevel/2`, smoothstep of the slope), `light` (lamp up-left at (-0.5, -0.866): bright rim facing it, fainter on the far side, darker line inside) and `shadow` (blur radius `0.9 bevel`). Blur = three box passes (`blur`); work split in bands over up to 4 threads for pictures of 60,000 pixels or more (`workers`). `round_u8` and `pow_1_2` (a table) replace `f32::round` and `powf`, which are slow library calls with the GNU toolchain (comments). The four maps become bitmaps on the surface; `Shape::home` remembers the surface.

`Canvas::glass_shape(&shape, q, &ShapeLook) -> bool`: false when the shape was made on another surface (device lost): make it again. `ShapeLook`: `refract` 10, `tint` white a 0.16, `frost`, `light` 1, `shadow` 0.6, `drop` 3, `opacity`, `chroma`, `clear` (sharp copy `src` instead of the frosted one), `part` (draw one sub-rect: one letter of a word), `body` (false: shadow only).

## Shared glass (`Canvas::shared_begin`, `shared_back`, `shared_pane`, `shared_under`)

- `glass::set_ambient(dark, accent)` is called by `Theme::new` when glass is on; the atomics `AMBIENT` hold it (default: dark, accent `0x0a84ff`).
- `shared_begin` (each frame, before the app paints): off unless `look::glass()`. If the cached picture matches (pixel size, dark, colour: `State::ambient`), it redraws `src` and is done. Else it clears to a base (`0x0b0b10` dark, `0xeef0f6` light) and paints four radial lights in the accent and close hues (`turn_hue` by 0, +26, -22, +12 degrees, lightness capped at 0.46 dark / 0.72 light), then `capture` with `Frost { blur: 26, vibrance 1.18 dark / 1.08 light, lift 0 / 0.03 }`. Sets `Canvas::shared`. With the `test-hook` feature it logs `ambient` to `PLUME_PAINT_LOG` when the picture is made again.
- `glass_source` from an app clears `State::ambient` (the copy now holds the app's drawing).
- `shared_back(q, radius)`: redraws that part of the soft background (`src`).
- `shared_pane(q, radius, tint, raised)`: frosted soft background through an image brush, then `tint` (the theme colour itself), then, when the smaller side is at least 14 DIP, a sheen (only when big) and a rim (1.2 DIP when big, else one pixel) lit from the top left, plus the inner dark line when big. `raised` (class `Solid`) and big: a soft shadow first. **No displacement** here: under a pane there is only an already blurred background, and each bent pane would keep a chain of GPU effects (about 60 MB more measured for Plume Suite's cards, says the comment).
- `shared_under(px)`: for the EDIT control: copies a band of at most 6 rows through the middle of the field into a CPU-readable bitmap (`probe`, at least 256 x 8, grown when needed), averages each column. `None` without shared glass, without Direct2D 1.1, or when the rect leaves the surface.

## Performance notes

- The frost runs once per `glass_source` call, at half resolution; maps are cached; gradient stop collections are cached by colour (`State::stops`, cleared past 200).
- Panes per frame = chains kept; the `chains` vector only grows to the largest number of panes seen in one frame.
- `PLUME_PAINT_LOG` (test-hook builds) records `paint <µs to end of app drawing> <µs to end of EndDraw>` per frame, for measuring.
