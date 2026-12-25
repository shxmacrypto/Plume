# plume-ui: drawing API (Canvas, text, fonts, icons, geometry)

Read this when you draw anything in an app's `paint`: shapes, text, measuring, icons, images, clipping, or when you need the units and the fonts.

Sources: `src/canvas.rs` (`Canvas`, `Align`), `src/gfx.rs` (`Gfx`, `Font`, `FONT_FILE`, `font_path`), `src/geom.rs` (`Pt`, `Rect`, `Color`, `pt`, `rect`), `src/icons.rs` (`Icon`, `Part`, the icon constants), `src/theme.rs` (`m`, metrics).

## Units

All coordinates are DIP (1/96 inch). The canvas render target is created with `dpiX = dpiY = GetDpiForWindow * zoom()`, so Direct2D scales. `Canvas::scale()` = dpi / 96 (pixels per DIP). `Canvas::snap(v)` rounds a coordinate to a real pixel. `Canvas::size()` = client size in DIP.

## `Canvas`

One per window, owned by the kit (`State::canvas`), passed to `Handler::paint`. Field `gfx: Rc<Gfx>` is public.

| Method | Notes |
|---|---|
| `clear(col)` | whole surface |
| `fill(q, col)` | rectangle; nothing if empty or `col.a <= 0` |
| `fill_round(q, radius, col)` | radius clamped to half the smaller side |
| `stroke_round(q, radius, col, width)` | outline drawn **inside** `q` (inset by width/2) |
| `hline(x, y, w, col)` / `vline(x, y, h, col)` | exactly one physical pixel, snapped, aliased: crisp at 125 % and 150 % |
| `gradient_v(q, top, bottom)` | vertical linear gradient (gamma 2.2); a new gradient brush per call |
| `clip(q)` / `unclip()` | axis-aligned clip; must be balanced; none may be open when calling `glass_source` |
| `text(s, q, font, col, align)` | one line, vertically centred in `q`, cut to `q`, ellipsis "…" at character granularity when too long; colour fonts on (emoji) |
| `text_block(s, q, font, col)` | word-wrapped from the top-left of `q`; only `q.w` counts; **not clipped**: call `clip` yourself |
| `text_height(s, w, font) -> f32` | height once wrapped at `w`; an empty string = one line = `ceil(size * 1.38)` |
| `text_width(s, font) -> f32` | width including trailing spaces; cached by (font, hash of the text); cache cleared past 8000 entries; fallback estimate `chars * size * 0.55` |
| `icon(ic, q, col)` | stroked line icon scaled to `q.w / ic.vb`; stroke 1.9 units per 16 of viewBox, round caps and joins |
| `icon_stroke(ic, q, col, weight)` | same with a chosen stroke width (in icon units) |
| `icon_fill(ic, q, col)` | filled (e.g. a starred favourite) |
| `glyph(ch, q, col)` | a character of the Windows icon font (`Font::Glyph`), centred: caption buttons |
| `image(key, q, opacity, make)` | draws bitmap `key`; `make() -> Option<IWICBitmapSource>` is called only the first time; a `None` is remembered (nothing drawn until `forget_image(key)`) |
| `forget_image(key)` | drop a cached bitmap |
| `target() -> ID2D1RenderTarget` | raw Direct2D for unusual drawing (keep transforms and states balanced) |
| `picture() -> Option<(w, h, Vec<u8>)>` | feature `test-hook` only: what is drawn so far, read back (blue, green, red, 255). To be called at the end of the app's `paint`; for tests that look at a window no screen shows |
| `begin()`, `end()`, `resize()`, `set_dpi(u32)`, `set_dpi_f(f32)` | called by the kit; `set_dpi_f` floors at 24 |
| `glass_source`, `glass_capable`, `glass`, `glass_shape_new`, `glass_shape` | liquid glass: `internals-glass.md` |

Device loss: if `EndDraw` fails, the render target, brush, cached bitmaps and glass state are dropped and rebuilt on the next frame. Bitmaps from `image` are then asked again from `make`.

Under shared glass (Plume Suite > Appearance > Glass), `clear`, `fill`, `fill_round` and `gradient_v` do not paint certain theme colours as colours: see `api-look.md` and `internals-glass.md`. `stroke_round`, `hline`, text and icons are never replaced.

## `Align`

`Left`, `Center`, `Right` (DirectWrite leading, centre, trailing).

## Fonts (`Font`, `Gfx`)

| `Font` | Size (DIP) | Weight | Typical use |
|---|---:|---:|---|
| `Body` | 13 | 400 | ordinary text |
| `BodyBold` | 13 | 600 | active tab, row titles |
| `Small` | 12 | 400 | column headers, status bar |
| `SmallBold` | 12 | 600 | |
| `Title` | 15 | 600 | titles |
| `Large` | 17 | 600 | page title |
| `Hero` | 24 | 700 | main window title |
| `Glyph` | 10 | 400 | Segoe Fluent Icons / Segoe MDL2 Assets |

`Font::size()` gives the size. Formats are made once per `Font` (`Gfx::format`), no wrap, paragraph centred, ellipsis trimming (not for `Glyph`).

`Gfx::new()` (UI thread, COM initialised) creates the Direct2D factory (single-threaded), the shared DirectWrite factory, the WIC factory, the round stroke style `round`, and picks fonts:

1. Inter from `InterVariable.ttf` (`FONT_FILE`) found by `font_path()`: next to the exe (installed by the installer once, not embedded in each exe), else, only in non-release builds, the repository copy `assets/fonts/InterVariable.ttf` (`REPO_FONT`, compiled out when `PLUME_RELEASE` is set at build time so no local path enters published exes). It is loaded as a private DirectWrite collection (`ui_fonts`; nothing is installed in Windows) under the family name `Inter Variable Text` (or `Inter Variable`, `Inter`), and for GDI with `AddFontResourceExW(FR_PRIVATE)`.
2. Without the file: `Segoe UI Variable Text` if Windows has it, else `Segoe UI`.

Public fields: `d2d`, `dw`, `wic`, `round`, `ui_font` (DirectWrite family), `ui_fonts`, `edit_font` (GDI family for EDIT controls: `Inter Variable Text`, or `Segoe UI` if GDI refused the file), `glyph_font` (`Segoe Fluent Icons` on Windows 11, else `Segoe MDL2 Assets`). `Gfx::fonts_for(family)` returns the private collection only for `ui_font`; pass it to `CreateTextFormat` when you build your own formats, or DirectWrite silently falls back to another font.

## Geometry and colour (`src/geom.rs`)

- `Pt { x, y }`, `pt(x, y)`.
- `Rect { x, y, w, h }`, `rect(x, y, w, h)`; `right()`, `bottom()`, `contains(p)` (right and bottom edges excluded), `is_empty()` (`w <= 0 || h <= 0`), `inset(d)`, `inset_xy(dx, dy)` (never negative), `centered(w, h)`, `cut_left/right/top/bottom(len) -> Rect` (removes a band from `self` and returns it: the layout idiom of every app), `intersect(&o)`, `offset(dx, dy)`.
- `Color { r, g, b, a }`, 0..1, not premultiplied. `Color::TRANSPARENT`, `Color::hex(0xRRGGBB)`, `Color::hexa(0xRRGGBB, a)`, `Color::parse("#rrggbb")` (exactly 6 hex digits after `#`), `fade(k)` (alpha times k), `mix(o, t)`, `over(bg)` (opaque result of laying it on `bg`), `colorref()` (`0x00BBGGRR` for GDI).

## Icons (`src/icons.rs`)

`Icon { name, vb, parts }`, `Part::P(svg path)`, `Part::C(cx, cy, r)`, `Part::R(x, y, w, h, r)`. Constants (viewBox 16 unless said): `BACK`, `FORWARD`, `UP`, `RELOAD`, `SEARCH`, `CLOSE` (10), `PLUS`, `CHEVRON_DOWN`, `CHEVRON_RIGHT`, `FOLDER`, `FILE`, `STAR`, `PIN`, `GEAR`, `CHECK`, `COPY`, `TRASH`, `HOME`, `PC`, `DRIVE`, `MORE`, `SIDEBAR`, `VIEW_LIST`, `SERVER`, `MAIL`, `INBOX`, `SEND`, `REPLY`, `REPLY_ALL`, `MAIL_FORWARD`, `PENCIL`, `CLIP`, `ARCHIVE`, `JUNK`, `USER`, `VIEW_GRID`, `SORT_UP` (10), `SORT_DOWN` (10).

The path parser supports `M L H V C S Q A Z` (absolute and relative), numbers stuck together (`1.5.5`, `10-5`), arc flags stuck to the next number. Not supported: `T` (smooth quadratic): it ends the path (debug builds assert). Geometries are built once per `Icon::name` in `Gfx::icon` (cache keyed by name: two icons with the same `name` share a geometry). Apps define their own icons with the same macro shape: `pub const MY: Icon = Icon { name: "MY", vb: 16.0, parts: &[Part::P("...")] }`.

## Metrics (`plume_ui::m`, `src/theme.rs`)

`TITLE_H` 42, `BAR_H` 44, `TAB_H` 30, `TAB_W` 232, `TAB_MIN_W` 72, `TAB_R` 9, `NB_W` 34, `NB_H` 30, `NB_R` 8, `FIELD_H` 32, `FIELD_R` 10, `CAPTION_W` 46, `ROW_H` 30, `ROW_R` 7, `HEADER_H` 30, `STATUS_H` 28, `NAV_ROW_H` 30, `ICON` 16 (all DIP). Apps also keep their own constants.

## Paint pattern

```rust
fn paint(&mut self, c: &mut Canvas, cx: &mut PaintCx) {
    self.hits.clear();
    c.clear(self.theme.bg);
    let mut r = rect(0.0, 0.0, cx.w, cx.h);
    let title = r.cut_top(m::TITLE_H);
    // caption buttons at the right of `title`, each registered: self.hits.add(b, Hit::Close) ...
    c.text("Plume Example", title.inset_xy(12.0, 0.0), Font::BodyBold, self.theme.t1, Align::Left);
    // body in `r`
}
```
