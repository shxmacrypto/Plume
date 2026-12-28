# plume-ui: theme, look, interface size and language

Read this when an app builds its colours, follows dark/light or the accent chosen in Plume Suite, changes the interface size, or picks its language.

Sources: `src/theme.rs` (`Theme`, `GlassClass`, `glass_class`), `src/look.rs` (`Mode`, `Accent`, `Choice`, `Web`, decision functions), `src/lang.rs` (`Lang`, `ALL`, `choose`, `current`, `more`), `src/window.rs` (`zoom`, `set_zoom`).

## `Theme`

Fields (all `Color`): `bg`, `bg2` (window and panel backgrounds), `hdr1`, `hdr2` (header gradient top, bottom), `card`, `solid`, `solid2` (surfaces), `fill`, `fill2`, `hover` (translucent fills), `t1`..`t4` (text, strongest to faintest), `accent`, `green`, `red`, `orange`, `sep` (separators), `ring` (surface outline), `edge` (shadow line under the header), `close_hover` (`0xc42b1c`); plus `dark: bool`.

| Key colours | `Theme::dark()` | `Theme::light()` |
|---|---|---|
| `bg` | `0x1c1c1e` | `0xf2f2f7` |
| `bg2` | `0x141416` | `0xe9e9ee` |
| `card` | `0x242426` a 0.94 | `0xffffff` a 0.96 |
| `solid` | `0x2c2c2e` | `0xffffff` |
| `t1` | `0xffffff` | `0x000000` |
| `accent` | `0x0a84ff` | `0x007aff` |
| `red` | `0xff453a` | `0xd70015` |

`Theme::glass(dark)` keeps the plain theme's text and accent colours and changes `bg`, `bg2`, `hdr1`, `hdr2`, `card`, `solid`, `solid2`, `sep`, `ring` (dark: `bg` `0x101014`, `card` `0x17171d` a 0.42; light: `bg` `0xeef0f6`, `card` `0xffffff` a 0.46). Those colours are **marks**: see "Shared glass" below.

`Theme::new(dark, accent: Option<Color>)`: `glass(dark)` when `look::glass()` is on, else `dark()`/`light()`; `accent` replaces the theme's; with glass it also sets the soft background's colour (`glass::set_ambient`). `Theme::selection(active)`: accent faded to 0.34 (dark) or 0.22 (light) when the window is active, else `fill`.

## What decides dark, accent and size (`look`)

The single settings file of Plume Suite: `%LOCALAPPDATA%\Plume\Suite\settings.json` (`look::hub_file`), keys `"theme"` (`system` | `light` | `dark`), `"accent"` (`windows` | `#rrggbb`; absent = each app keeps its own colour), `"scale"` (0.9 to 1.5), `"glass"` (bool), `"lang"`. Read once per process and cached (`look::hub`); `look::reload()` forgets the cache (call it when Plume Suite says its choice changed). Invalid values give the default; a UTF-8 BOM is accepted.

Order for dark (`look::decide_dark`, `look::dark(app_setting)`):
1. the app's own setting when it is `dark` or `light` (anything else, such as `system`, `auto` or empty, passes);
2. Plume Suite's `theme` when not `system`;
3. Plume Web's `cfg.theme` in `%LOCALAPPDATA%\Plume\plume.json` (`look::web`, `look::parse_web`);
4. Windows: `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize` value `AppsUseLightTheme == 0` (`look::windows_dark`).

Accent (`look::decide_accent`, `look::accent(app_colour)`): Plume Suite's colour if one is set; `windows` = Windows' accent (`HKCU\Software\Microsoft\Windows\DWM` `AccentColor`, else `...\Explorer\Accent` `AccentColorMenu`, `0xAABBGGRR`), falling back to the app's own; default = the app's own colour (`None` = the theme's). An app whose user picked a colour inside the app should not call `look::accent`.

`look::theme(app_setting, app_accent)` = `Theme::new(dark(..), accent(..))`: the one-call version most apps use.

Other items: `look::SCALES` = `[0.9, 1.0, 1.1, 1.25, 1.5]`; `look::SWATCHES` (10 accent colours with English names: Blue `0x2563eb`, Indigo, Purple, Pink, Red, Orange, Amber, Green, Teal, Graphite `0x64748b`; tested: white text readable on each, contrast >= 4.0 on light `bg`, >= 3.0 on dark `bg`, none equal to Plume's blue); `look::clean_scale` (0.899..=1.501 rounded to 0.01, else 1.0); `look::hex(Color)`; `look::contrast(a, b)` (WCAG ratio); `Mode::parse`/`code`, `Accent::parse`/`code`.

Contrast themes of Windows: `look::contrast_theme() -> Option<bool>` (Some: one is on; true: its windows are dark), and `Theme::contrasted(dark, accent)`, plain ground with words and edges that stand out. No app gets them by itself: Plume Replay uses them (`theme_for` in `apps/replay/src/ui/mod.rs`), the others still keep their own greys. Tests: `PLUME_SUITE_CONTRAST` (`dark` | `light`), test-hook builds only.

The small grey words (`t3`) of the light theme are at 3.5:1 on its ground, under the usual 4.5. Plume Replay raises them in its own theme; the kit's value is unchanged, so that the other apps look as published.

Test overrides (read in `read_hub`, over the file): `PLUME_SUITE_THEME` (`light` | `dark`; other values ignored), `PLUME_SUITE_ACCENT` (`#rrggbb` | `windows` | anything else = default), `PLUME_SUITE_SCALE` (number, cleaned), `PLUME_SUITE_GLASS` (`1` on, anything else off).

## Interface size (zoom)

`window::zoom()` = `look::scale()` read once (cached in an atomic). Every kit window multiplies its DPI by it: DIP layouts do not change, everything is larger or smaller. Nothing to do in apps. Live change: `window::set_zoom(z)` (clamped 0.5 to 3.0) then `Window::rezoom()` on each open window (Plume Suite and Plume Notepad call `set_zoom`; only Plume Suite calls `rezoom`).

## Shared glass (Plume Suite > Appearance > Glass)

`look::glass()` = `"glass": true` in the hub file (or `PLUME_SUITE_GLASS=1`) and the app did not call `look::own_glass()` (Plume Music draws its own glass and calls it at start). `look::suite_glass()` gives the switch regardless.

With it on, the theme is `Theme::glass`, and the canvas treats its background and surface colours as marks (`glass_class`):

| Colour drawn | `GlassClass` | What is painted instead |
|---|---|---|
| `bg`, `bg2`, `hdr1`, `hdr2` of either glass theme, or an opaque colour on the straight line between two of them (within 0.6/255 per channel) | `Back` | the soft coloured background (`shared_back`) |
| `card` | `Card` | a pane of frosted glass |
| `solid`, `solid2` | `Solid` | a more frosted pane; with a shadow when big (min side >= 44 and area >= 9000 DIP²) |
| anything else (text, accent, `fill`, a translucent colour, a colour mixed with `over`) | `None` | the colour itself |

Consequence: to get glass, an app must pass the theme's colour **unchanged** to `fill`, `fill_round`, `clear` or `gradient_v`. A colour changed by `fade`, `over` or `mix` (except a mix of two background marks) is drawn as plain colour. Details: `internals-glass.md`.

## Language (`lang`)

`Lang` = `En`, `Fr`, `Es`, `De`, `It`, `Pt`, `Nl`, `Pl`, `Tr`, `Ja`, `Zh` (`repr(u8)`, 0..10). `lang::ALL` lists `(Lang, code, own name)` in that order. `Lang::parse` ignores case and region (`pt-BR` is `Pt`); `system`, `auto`, unknown codes give `None`.

Order (`Lang::system`, then `lang::choose(app_setting)`):
1. the app's own setting when it is a language code;
2. `PLUME_SUITE_LANG` (test variable);
3. `"lang"` in Plume Suite's `settings.json`: a code wins; `"system"` (or any non-language) means Windows' language, **even if Plume Web chose one**;
4. only when the Suite file has no `"lang"` key: Plume Web's `plume.json` (`"lang"` found by text search, so `cfg.lang` works);
5. Windows: `GetUserDefaultUILanguage`, low 10 bits (`Lang::of_windows_id`); Chinese only for `0x0804` and `0x1004` (simplified: China, Singapore), traditional locales give English; unknown gives English.

`lang::choose(setting)` sets the current language (call at start and when the app's setting changes); `lang::current()` reads it (first call without `choose` computes `Lang::system`); `lang::more()` = the current language unless it is English or French (the generated `i18n_more.rs` tables use it). `Lang::code`, `Lang::name`, `lang::chosen_in(text)`.

`lang::size(lang, "3.4 MB")` rewrites a size already written in English the way the language does ("3,4 Mo" in French, "3,4 MB" where the decimal mark is a comma). Use it for any new size label.
`lang::count(lang, n)` groups the digits of a whole number. `lang::thousands(lang)` returns the separator. For a decimal label such as "0.56 ms", use `lang::decimal(lang, label)`. `lang::decimal_comma(lang)` tells whether to use a comma when formatting by hand. Keep these helpers for display only.

## Dates (`src/dates.rs`)

One place for dates in the 11 languages. Months 1..12, weekdays 0 = Monday .. 6 = Sunday. `dates::lang(french)` = `lang::more()` or Fr/En (for apps with their own English/French switch). Functions: `month`, `month_of` (Polish genitive after a day), `month_short`, `day`, `day_short`, `day_letter`, `today`, `yesterday`, `cap`, `month_year`, `day_month`, `day_month_short`, `date`, `date_short`, `long_date(l, wd, d, m, Option<year>)` (not capitalised; French writes "1er"), `days_of_month`, `days_of_year`, `days_of_years`, `ago(l, days)` (0 today, 1 yesterday, 2..=60 days, 61..=730 months as days/30, beyond years as days/365; Polish plural rules). English and French output is identical to what the apps wrote before the module (tests `english_and_french_read_as_before`).
