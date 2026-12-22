# snap: recipes

Read this when you make a usual change: a tool, a button, a setting, a text.

## Add a drawing tool

1. `Tool` variant in `src/board/model.rs`: `ALL` (order of the bar), `key` (its letter; a test checks they differ), `clicks` if a simple click draws.
2. A `Shape` with its `bounds`, `hit`, `shift`, `handles`, `pull`.
3. `Board::press` and `drag` create it; `render::note` draws it.
4. `bars::tool_icon`, `tool_name`; the icon is drawn in `draw::ic` (own drawing, 24 × 24).

## Add a button under the area

`bars::Hit` variant, `bars::action` (icon, name, key), `App::actions` (when it shows), `Stage::act` → a `Do`, done in `App::did`.

## Add a setting

Field and default in `Settings`, a check in `clean` if a wrong value could hurt, a row in `src/ui/settings_view.rs`, its effect where the setting is read, its line in [data](data.md).

## Add a question or a notice

`App::card(Card { … })` with `choice(label, Act)`; the `Act` is done in `App::press`. One card at a time: the new one replaces the old one.

## Change a text

English in `tr("…")`, French in `src/i18n.rs`, then the flow of `docs/ai/global/i18n.md` with the app name `snap`.

## Turn sharing on

`SHARE_LIVE` in `src/share/mod.rs`, once the server answers `{"open":true}`; then the wording of the privacy texts (README of the app and of the project) applies as written.

## Version

`python tools/versions.py bump snap patch`.
