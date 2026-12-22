# apps/pdf: recipes for usual changes

Read this when you are about to make a common change and want every place to touch.

After any change: bump the version in `apps/pdf/Cargo.toml` (`python tools/versions.py bump pdf patch`), run `cargo test -p plume-pdf`, `cargo clippy -p plume-pdf --all-targets`, and `python tools/ai_docs.py maps` then fix these documents.

## Add a setting

1. Field in `Settings` (`src/settings.rs`) with its default in `impl Default` (the struct is `#[serde(default)]`, old files keep working).
2. A row on the settings page (`App::paint_settings` in `src/ui/settings_view.rs`): `row` + `toggle(name)` or `choices(name)`.
3. Handle it in `App::act`: `Hit::Toggle(name)` or `Hit::Choice(name, i)` (both call `settings_changed`, which saves).
4. Use it where needed (e.g. `App::default_fit` for `zoom`).
5. Texts through `tr("…")` (see below). Document it in [data.md](data.md).
Mistake: changing a string value without updating the index arrays in both `act` and `paint_settings` (`["system", "dark", "light"]`, `["width", "page", "100"]`).

## Add a toolbar or menu action

1. Pick an id; add a branch in `App::button(id)`.
2. Toolbar: `self.icon_btn(c, icon, rect, Hit::Btn("id"), active, enabled)` in `paint_bar`; new icon in `draw::ic` (`icons!` macro, 16 × 16 path syntax). Menu: an item `(tr("Label…").into(), "id")` in the `"more"` list or in `right_click`.
3. A page operation goes through `App::change(|d| edit::…(d, …), cx)` so pending annotations are written first, undo works and the view reloads.
4. A shortcut: a match arm in `App::key` (virtual-key codes).

## Add a page operation in the engine

Write it in `src/edit.rs` on `&mut Document`, returning `Res<()>`. Call `flatten` first if it touches the page list. If it removes pages, go through `set_order` so `forget_pages` cleans annotations, bookmarks, fields and references. Add a unit test that saves (`to_bytes`), reloads (`load`) and checks the text (see `order_move_delete`).

## Add an annotation kind

1. Variant in `Kind`; creation in `App::mouse_down`/`mouse_up` (a `Drag` variant if needed) and a `make_*`/`place_*` function pushing an `Annot` with `App::add_annot`.
2. Screen drawing in `App::paint_overlays`, preview in `paint_drag_preview`.
3. File writing: a branch in `edit::add_annots` giving `/Subtype`, keys and an appearance (`appearance(doc, bbox, matrix, resources, ops)`); use `upright(g.rotate)` for anything that must read upright.
4. Test in `annotations_are_written_and_read_back` style.
Mistake: storing positions in PDF space in `Annot`: they must be view points of the page.

## Add a form field behaviour

Read side `edit::fields`; value type `FieldValue`; click `App::click_field`; write side `edit::fill`. Keep `/V`, `/AS`, `/I`, `/TI` consistent with ISO 32000-1 12.7.4 and add a case to `crafted_form` (byte-exact test PDF in the tests of `src/edit.rs`).

## Add an interface text

Write `tr("English text")` in the code. Add the French in `fr()` in `src/i18n.rs` (test `every_text_has_its_french` fails otherwise) and the other languages through the project's translation tools (see the project's i18n document); never edit `i18n_more.rs` by hand. Holes `{name}` are filled in order by `fill`.

## Add a test-socket command

A match arm in `run` in `src/test_hook.rs`, answering `json!`; list it in the comment at the top of the file and in [interfaces.md](interfaces.md).

## Change what is written when saving

Everything goes through `edit::to_bytes` / `to_bytes_unprotected` and `edit::write_file`. Keep the protection rule: write back the original protection or ask (`protection_problem` → `Modal::Unprotected`), never weaker in silence. Keep the temp-file-then-rename write.
