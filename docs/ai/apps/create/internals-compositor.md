# create: compositor, blend modes, adjustments, looks, shapes
Read this when you change how layers are drawn (screen or export), a blend mode, an adjustment, a look, or shape rendering.

Files: `apps/create/src/engine/render.rs`, `blend.rs`, `adjust.rs`, `shape.rs`, `img.rs`.

## Pixel formats

- Layer pictures: `img::Img`, straight RGBA 8-bit, row-major. Masks and selections: `img::Gray` 8-bit.
- Rendering: `img::Buf` = an `IRect` of the output plus `Vec<P4>`, `P4` = premultiplied RGBA f32 0..1.
- Conversions: `img::premul`, `img::unpremul8`, `Img::from_bgra` (WIC straight), `Img::to_bgra_premul`, `Buf::to_bgra` (premultiplied, Direct2D), `Buf::to_img` (straight).

## `Renderer` (`render.rs`)

`Renderer::render(doc, scale, region) -> Buf`: `scale` = output pixels per document pixel; `region` = the part of the output wanted. Same code for screen, thumbnails (`layer_alone`), look previews, template previews, eyedropper (`pick`: 1 × 1 at scale 1) and export (`bands`).

`Renderer::layer(l, s, out)` per layer, bottom first:
1. Skip if hidden, opacity ≤ 0, or no bounds.
2. Reach: `own_spread` = blur reach (`blur_reach(adj.blur × 40 × s)`) + sharpen reach (`blur_reach(sharpen_radius(s))`); `spread` adds the largest visible child's spread for groups.
3. `bb` = layer bounds × s, grown by `spread`. Work area = `bb ∩ out.r.grow(own)` (pixels around the output that its own blur/sharpen read). Skip if empty or `bb` misses the output.
4. Draw into a fresh `Buf` of the work area: groups recurse (children composited normally inside), others `content`.
5. Blur: `img::blur` radius `adj.blur × 40 × s` (blur slider 100 % = 40 doc px).
6. Sharpen: unsharp mask, soft copy blurred at `sharpen_radius(s)` = clamp(1.6 s, 0.8, 3.0), amount `sharpen × 1.8`, colour clamped to alpha (never below 0: `box_line` keeps no rounding crumb under it, see Blur).
7. Per output pixel in parallel (`par_rows`): skip alpha 0; un-premultiply; `Prepared::apply` (tone LUT + colour + look); vignette (darken if > 0, lighten if < 0) in the layer frame's 0..1 coordinates; mask sampled with `Gray::sample_edge` stretched over `frame()` (not for groups, only if `on`); then `blend::over(mode, dst, src, opacity)`.

`content`:
- Image: mip level k = number of halvings while picture px / output px ≥ 2 (max 12); sample bilinear at `(u × lvl.w / xf.w, v × lvl.h / xf.h)`; points more than 1 box unit outside skipped. The point is kept half a picture pixel inside the edges with `min` then `max`, not `clamp`: on a level 1 pixel wide both ends are the same point and rounding may cross them.
- Shape: `shape::shade(sh, w, h, u, v, aa = 1/s)` for points within `pad()`.
- Text: cached `Local` raster (see [internals-text.md](internals-text.md)) sampled bilinear in box units.

Caches (interior `RefCell`):
- `mips`: key = `Arc` pointer, value (`Weak`, levels). A stale pointer (weak no longer matching) restarts. Entries whose picture is gone are dropped each time one is added. A stroke takes the levels out before it paints (`Renderer::lend`) and gives them back after (`Renderer::painted`, which recomputes them over the painted area): while an entry holds a `Weak` to the picture, `Arc::make_mut` moves it to another allocation, even with one owner. Test `a_stroke_keeps_one_set_of_smaller_copies_up_to_date`.
- `texts` (`Texts`): key = hash of the `TextL` JSON + width bits + bits of the scale really drawn; limited to `TEXT_BYTES` (512 MB, 16 bytes a pixel), the ones asked for the longest ago go first, the last one is always kept, and those of the picture being drawn stay up to three times that (`Texts::picture`; else two large texts in view would be drawn again at every move of the view). Tests `the_texts_kept_have_a_weight_limit`, `the_texts_of_one_picture_stay_together`.
- `Renderer::forget` empties both: another document (`App::start`), or the start page.

Export in bands: `Renderer::bands(doc, scale)` yields straight `Img` bands of `BAND_PX` / width rows (`BAND_PX` = 4 << 20 pixels), top first, each rendered on demand. Reason (comment): never hold the whole picture in floats (16 bytes a pixel). Because of step 3, bands and the whole picture match exactly even with blur and sharpen (tests `parts_match_the_whole_when_sharpened`, `an_export_in_bands_is_the_whole_picture`).

## Blur (`img.rs`)

`blur::<N>(px, w, h, radius)`: three box passes each way (≈ gaussian sigma = radius/2). `box_radius` = max(√(12σ²/3 + 1)/2, 0.5); fractional radius blends the next pixel; outside counts as zero (transparent). Radius < 0.3: no-op. Results are never below 0 (the running sum can leave a rounding crumb). `blur_reach(r)` = 3 × (floor(box_radius) + 1).

## Blend modes (`blend.rs`)

Separable (`sep`): Multiply, Screen, Overlay (= HardLight with layers swapped), Darken, Lighten, ColorDodge, ColorBurn, HardLight, SoftLight (W3C formula with the `d(b)` piece), Difference, Exclusion. Non-separable with `lum` = 0.3 R + 0.59 G + 0.11 B, `set_lum`, `clip_color`, `set_sat`: Hue, Saturation, Color, Luminosity. `over`: Normal or empty destination = plain source-over with `opacity`; else `sa(1-da)·sc + sa·da·mix + (1-sa)·da·bc`, alpha `sa + da(1-sa)`.

## Adjustments (`adjust.rs`)

Tone (per channel, folded into a 1024-entry LUT, `LUT`), applied in this order (`tone`):
1. Levels: `(c - black) / max(white - black, 0.01)` clamped, then `c^(1/gamma)` (gamma ≥ 0.05).
2. Exposure: in linear light, × 2^(exposure × 2) (±2 stops), clamped to 1.
3. Brightness: `c^(2^-brightness)`.
4. Contrast: S-curve around 0.5 with power 2^(contrast × 1.6).

The LUT is built only if a tone value differs from default (`Prepared::new`). Colour (if any colour value is set or a look is on):
- Temperature t = temp × 0.18: R ×(1+t), B ×(1−t), G ×(1 − tint × 0.14 + |t| × 0.02); tint also R, B × (1 + tint × 0.05).
- Saturation/vibrance around Rec.709 luma: k = (1+sat) × (1 + vib × (1 − s) × 1.2), s = (max−min)/max.
- Look mixed by `look_amount` (≤ 1).

UI mapping (`ui/panel.rs` `slider_get`/`slider_set`): most sliders ±100 = ±1.0; Black point 0..100 = 0..0.5; White point 0..100 = 0.5..1.0; Midtones = gamma 0.2..3.0; black stays ≤ white − 0.02.

Vignette: `smoothstep(0.3, 1.0, d) × |amount|`, d = distance from centre normalised so the corner is 1.

## Looks (`adjust::look`)

Full-strength recipes on straight colour, all clamped: Vivid (saturation 1.35 + S-curve 0.25), Warm, Cool, Mono (luma), Noir (S-curve 0.9, power 1.1), Vintage (sepia mix 0.65), Faded (lifted blacks 0.1), Film (teal shadows / amber highlights, S 0.15), Dusk, Matte, Bright (power 0.8, saturation 1.12). `Look::None` = "Original".

## Shapes (`shape.rs`)

Signed distance fields in the box (centre origin): `round_box` (radius clamped to half sides), `ellipse` (approximate SDF), `segment`, `convex` polygon. Coverage `cov(d, aa)` = clamp(0.5 − d/aa, 0, 1). Rect/ellipse: fill coverage and stroke ring `cov(d) − cov(d + stroke_w)` (stroke inside the edge). Line: segment of thickness `stroke_w` along the box's horizontal middle. Arrow: shaft to `w − head × 0.7` plus triangle head; `arrow_head` = clamp(stroke_w × 3.2, ≥14, ≤ w × 0.6). Gradient `paint_at`: projection on the angle direction, normalised by |cos|+|sin|. Line/arrow colour = stroke, else the fill's colour.
