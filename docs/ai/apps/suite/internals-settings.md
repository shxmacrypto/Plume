# suite: settings shared with every app (language, theme, accent, size, glass), Appearance and the welcome screen

Read this when you change a setting every Plume app reads from the hub, the Appearance page, the language list, or
the first-launch screen.

Code: `src/pages/mod.rs` (`settings`, `set_setting`), `src/pages/look.rs`, `src/pages/look_core.rs`,
`src/welcome.rs`, `src/main.rs` (`theme`), `src/i18n.rs`, `src/pages/i18n.rs`. Readers in the apps:
`plume_ui::look`, `plume_ui::lang` (documented in the plume-ui area).

## The file

`%LOCALAPPDATA%\Plume\Suite\settings.json`: one flat JSON object, written compact (apps look for `"lang":"fr"` without
spaces). `settings()` reads it (BOM allowed; unreadable → empty map). `set_setting(key, value)` (`set_setting_in(dir, …)`)
reads it, sets or removes (null) one key, and writes the whole object to `settings.json.tmp`, renamed over the file
(retried 5 times 40 ms apart when a reader holds it; returns false when it could not). A file that exists but cannot
be read now (held by another program) is left as it is and nothing is written; one that is read but is not a JSON
object is renamed `settings.damaged.json` first.

| Key | Values | Written by | Default (absent) |
|---|---|---|---|
| `lang` | a code of `plume_ui::lang::ALL`, or `"system"` | language list (sidebar's foot, Appearance), welcome screen | Windows' language (then Plume Web's choice, per `plume_ui::lang`) |
| `theme` | `"system"`, `"light"`, `"dark"` | Appearance, welcome | system |
| `accent` | `"windows"` or `"#rrggbb"`; removed for Plume's default | Appearance | each app's own colour |
| `scale` | 0.9, 1, 1.1, 1.25, 1.5 (`SCALES`, written rounded to 2 decimals) | Appearance | 1.0 |
| `glass` | `true`; removed when off | Appearance, welcome | off |
| `splash` | `false`; removed when on | Appearance | on |
| `welcome` | `SUITE_VERSION` (screen shown) or `"update"` (created by an update's `--register`) | `open_welcome`, `after_update` | |

Every other app reads it when it opens; the hub applies changes at once (`look::apply`: `look::reload()`, new theme,
`set_dark`, `window::set_zoom` + `rezoom` when the size changed). `Event::SystemTheme` (Windows changed theme or
accent) also calls `apply`.

## Appearance page (`Look`)

Places (`look_core`): `THEME` 1..3 (`MODES` = System, Light, Dark), `GLASS` 5, `SPLASH` 6, `ACCENT_WINDOWS` 10,
`ACCENT_DEFAULT` 11, `SWATCH` 20 + i (10 `SWATCHES`: Blue `#2563eb`, Indigo, Purple, Pink, Red `#dc2626`, Orange,
Amber, Green, Teal, Graphite), `SCALE` 40 + i, `LANGUAGE` 52 (opens the window's list of languages),
`DEFAULTS` 60 ("Back to the defaults" = `Choice::default()`: system, default accent, 1.0, no glass; greyed when
already default). `chosen(n, choice)` gives the new `Choice`; `writes(old, new)` only the changed keys; the file is
re-read before each click (another hub or a test may have changed it). Swatch names come from `swatch_name`; a colour
that is not a swatch shows its hex.

## Theme of the hub

`main::theme()` = `plume_ui::look::theme("system", plume_ui::look::web().accent)`: the Appearance choice, else Plume
Web's theme and accent (`plume.json`), else Windows'.

## Language

- Startup: `i18n::strings(i18n::french())`. `Strings` (EN, FR in `src/i18n.rs`, the 9 other languages from the
  generated `i18n_more.rs` through `plume_ui::lang::more()`) holds the window's main texts; page texts go through
  `pages::tr(en)` (generated table, then the French `match` in `src/pages/i18n.rs`, else English).
- List of languages (`paint_languages`, opened by `Id::Language`, `Id::Lang(i)`: 0 = Windows' language, then `lang::ALL`): `set_setting("lang", code)`,
  then `Hub::speak`: `lang::choose(code)`, `self.s` swapped at once. `Hub::take_settings` reads language and look again from the file (after a restore or its undo). `fill(s, pairs)` replaces `{v}`, `{p}`, `{e}`, `{n}`, `{app}`…

## First-launch screen (`welcome.rs`)

Shows when `first_launch(traces, SUITE_VERSION)`: no `settings.json`, and `whatsnew.json` says nothing of an earlier
use (`seen` empty or this version, nothing skipped or postponed, start-up not off, no `defaults-explained`, no
`updates` folder). Never at `--startup`, after `--updated`/`--update-now`, or in a test build without
`PLUME_SUITE_WELCOME`. `open_welcome` writes `"welcome"` at once (never shows twice) and blocks what's new for this
launch. Content: language buttons (`LANG` 0 + i), theme choices (`THEME` 20 + i, delegated to the Appearance page's
`act`), glass switch (`GLASS` 30); bar with "Get started" (`Id::GetStarted`), Enter and Esc also close it.
