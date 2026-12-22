# create: recipes
Read this when you are about to make a usual change in Plume Create and want every place to touch.

Paths start at `apps/create/src/`. After any change: `cargo test -p plume-create`, bump the version (`python tools\versions.py bump create patch`), `python tools\ai_docs.py maps`.

## Add a setting

1. Field in `settings::Settings` with its default in `impl Default` (the struct is `#[serde(default)]`, so old files keep working).
2. Control in `ui/popups.rs` `paint_dialog` (`Dialog::Settings`; raise its height in the `(dw, dh)` table) or elsewhere; a new `Tg`/`Sg` variant in `ui/mod.rs` and its case in `ui/panel.rs` `toggle` / `segment`.
3. Call `self.set.save()` when it changes (toggles do it for `Tg::Grid | Tg::Rulers | Tg::Snap` only).
4. Document it in [data.md](data.md).

## Add a layer property (saved in projects)

1. Field in `Layer`, `TextL`, `ShapeL` or `Adjust` (`engine/doc.rs`) with `#[serde(default)]` or a default in the struct's `Default`, so older projects open.
2. Use it in `engine/render.rs` (`layer` or `content`), and in `Layer::pad`/`bounds` if it reaches past the box (blur, outline: else bands and screen tiles cut it).
3. If it is a number with a non-zero default, `project::mend` already fills `null` from the struct default; add a special case only for tuple fields.
4. Control in `ui/panel.rs` (`slider_get`, `slider_text`, `slider_set`, `slider_on_doc`, paint function); new `Sl` variant in `ui/mod.rs`; add its name to `test_hook::slider_of`.
5. Scaling: update `Layer::scale_about` if the value is in document pixels.

## Add an adjustment slider

`Adjust` field → `adjust::tone` (tone, inside the LUT; add it to `tone_used` in `Prepared::new`) or `Prepared::apply` (colour; add it to `colour`) → `ui/panel.rs` `ADJ` (label, index), `slider_get` / `slider_set` index mapping, the group list in `paint_adjust`. Keep `Adjust::is_identity` true for the default.

## Add a look

Variant in `doc::Look`, in `Look::ALL` (array length), `Look::label`, recipe in `adjust::look`. The Looks tab and previews pick it up from `Look::ALL`.

## Add a blend mode

Variant in `doc::Blend`, `Blend::ALL`, `Blend::label`, formula in `blend::sep` (separable) or `blend::mix`. Menu height grows by itself.

## Add a tool

`ui::Tool` variant, `Tool::ALL`, `label`, `key`, `icon` (draw an icon in `ui/icons.rs`), `brushy` if it uses the brush circle; key in `ui/events.rs` `key`; behaviour in `ui/canvas.rs` `canvas_down` (+ `Drag` variant, `canvas_move`, `canvas_up`); options in `ui/bars.rs` `paint_options`; a row in the shortcuts list (`Dialog::Shortcuts`, raise the array length).

## Add a command (menu, button, key)

`ui::Act` variant → case in `App::act` (wrap document edits in `App::change(label, ..)`) → button with `Hit::Act(..)` or menu item in `open_app_menu` → key in `events.rs` `key`.

## Add a template or preset

Preset: entry in `templates::PRESETS` (array length). Template: entry in `templates::TEMPLATES` and a `match key` arm in `templates::template` using `B::rect`, `B::ellipse`, `B::text`, `B::shape`; every visible word through `tr(en, fr)`. Lock the background layer. The test `every_template_builds` runs all.

## Add an interface text

Write English in code through `i18n::tr` (or `fill` for `{a}` holes); add the French in `i18n_fr.rs` and the other languages through the project's translation tools (see global i18n docs). Never edit `i18n_more.rs` by hand.

## Add an export format

`wic::Format` variant (`ext`, `label`), writer in `wic::export_bands` (band by band if the encoder allows), segment in `Dialog::Export` (`Sg::Format` array, `segment`), save-dialog filter in `App::export_now`, `test_hook` format name.

## Change the project format

Keep reading old files: add fields with defaults; if a field changes meaning, bump `File.version` in `project::to_string` and branch in `project::read` (today `version` is written as 1 and never checked). Run `save_and_load_keep_everything`.

## Mistakes people make

- Editing `self.doc` without `change`/`commit`: no undo step and `dirty` stays false (close without asking).
- Forgetting `self.ver += 1` (or `touch`) after an in-place change: the canvas cache key does not change and nothing redraws.
- Growing a layer's drawing without growing `Layer::pad`/`own_spread`: cut edges at tile and band borders.
- Comparing pictures by value: `Mask`/`ImageL` `PartialEq` compares `Arc` pointers on purpose (cheap `settle` check).
