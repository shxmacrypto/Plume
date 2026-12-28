# create: text rendering, outline and shadow
Read this when you change how text layers are laid out, measured, rasterised, outlined or shadowed.

Files: `apps/create/src/text.rs` (DirectWrite), `apps/create/src/engine/textfx.rs` (effects), `engine/render.rs` (`TextRaster`, cache).

## Contract

`render::TextRaster` trait: `glyphs(t, width_px, scale, pad) -> Option<Glyphs>` and `measure(t, width_doc) -> f32`. Implementations: `text::DwText` (real) and `render::NoText` (draws nothing; `measure` = size × line × line count) used when DirectWrite cannot start and in engine tests.

`textfx::Glyphs { w, h, a: Vec<f32> coverage, pad }`.

## Layout (`DwText::layout`)

- `CreateTextFormat(font, weight clamped 100..950, italic or normal, stretch normal, size × scale (≥ 0.5), locale "en-us")`.
- Word wrapping on, alignment leading/center/trailing from `TextAlign`.
- `CreateTextLayout(text, width ≥ 1, height 1e6)`.
- Line spacing uniform: `size × max(line, 0.5)`, baseline at 80 % of it.
- Letter spacing: `IDWriteTextLayout1::SetCharacterSpacing(0, spacing × scale, 0)` over the whole text.

## Raster (`DwText::glyphs`)

1. Empty or whitespace-only text → None.
2. Metrics + overhang; extra pad = largest overhang (letters past the box, italics, tight line height) + 2.
3. Bitmap size: `(ceil(width) + 2 pad) × (ceil(height) + 2 pad)`; above `render::MAX_GLYPHS` (16384) on a side, None is returned (never a cut bitmap).
4. WIC bitmap `GUID_WICPixelFormat32bppPBGRA`, Direct2D render target at 96 dpi, grayscale antialiasing, white brush, `DrawTextLayout` at (pad, pad).
5. Coverage = alpha channel / 255.

`measure`: layout at scale 1, height of metrics, at least `size × line × 0.5`; on failure `size × line`.

`families()`: system font collection, en-us name or the first, names starting with `@` (vertical variants) removed, sorted case-insensitively, deduplicated.

## Effects (`textfx::compose`)

Order, back to front: shadow, outline, letters (each laid with source-over on premultiplied colour).
- Body = coverage; with an outline of width `ow`, body = max(coverage, clamp(r − dist + 0.5)) with r = ow × scale and `dist` = exact Euclidean distance transform (`distance`, Felzenszwalb lower envelope `edt_line`) to pixels of coverage ≥ 0.5.
- Shadow: body shifted by round(dx × scale), round(dy × scale), blurred with `img::blur` radius × scale, coloured.
- Outline: body coloured. Letters: coverage × `TextL::color`.

Room for effects: `TextL::reach` = max(outline width, max(|dx|,|dy|) + blur × 1.5) + 2 doc px; `Renderer::text_local` passes pad = ceil(reach × scale) + 2. `Layer::pad` for text = `reach`, so bounds grow with the effects.

## Placement in the layer

`Renderer::text_local` builds `Local { ou = ov = -pad/scale, ppu = scale }`: pixel (i, j) covers box point ((i + .5)/ppu + ou, …). The layout width is the layer box width (`xf.w`), so the box wraps the words; the box height is kept equal to the measured height by `App::refit_text` (top edge stays) after text, font, size, weight, spacing or line changes. Text taller than the box is not clipped by the box.

## Scaling

`Layer::scale_about` on text multiplies `size`, `spacing`, outline width, shadow offsets and blur by √|kx·ky|, and the box by kx, ky. Corner handles on one text layer scale uniformly; side handles change only the width (then `refit_text`); top/bottom handles do nothing for text (`scale_drag`).

## Very large text

`Renderer::text_local` estimates the longest side, (max(box width, measured height) + 2 × reach) × scale + 8; past 90 % of `MAX_GLYPHS` the letters are drawn at the largest scale that fits, the same whatever the zoom (`Local::ppu` follows) and stretched when composited: whole, a little softer. If `glyphs` still returns None the scale is halved, up to 4 times (non-empty text only). Any size that fits is drawn at full scale, unchanged. Test `text_wider_than_the_largest_bitmap_is_drawn_whole`.

## Cache

`Renderer::texts` keyed by hash of `serde_json::to_string(TextL)` + width bits + scale bits; limited by weight (512 MB), see [internals-compositor.md](internals-compositor.md). Changing anything in `TextL` or zoom makes a new raster (past the largest scale, zoom no longer does).

## Limits

- One style per layer (no mixed runs); locale fixed to en-us for shaping.
