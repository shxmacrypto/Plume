# plume-ui: the shared controls (`parts`), keyboard, tooltips, screen readers

Read this before drawing any button, switch, choice, sidebar, card, menu, dialog, field, message or empty page in a native app.

Code: `src/parts.rs` (methods of `Canvas`), `src/access.rs` (UI Automation), the keyboard and tooltips in `src/window.rs` (`ring_key`, `tab`, `press`, `tip_under`). Example app: `apps/task/src/ui/`.

## The contract

1. First line of `paint`: `c.skin(&theme)` (a `Theme`; an app with its own palette keeps the `Theme` it came from in it).
2. Draw each control with its method, giving the **same id as in `Hits`** (anything `Debug`) and its state: `St::of(&id, self.hover.as_ref(), self.pressed.as_ref()).on(..).off(..)`.
3. Register the click in `Hits` as before (not when `off`). The kit never handles clicks: Tab + Enter sends the app a normal `MouseMove`, `MouseDown`, `MouseUp` at the control's point.

What the app gets without more code: one look, movements (hover, press, sliding choices), Tab / Shift+Tab with a ring, Enter and Space, a text field that opens as soon as Tab reaches it (the kit presses it: the app opens its field as for a click), arrows in choices and sliders, the menu key, Esc hiding the ring, tooltips on buttons without a label, and Narrator / NVDA reading every control and text, and told when the control one is on changes (a switch turned, a value moved).

The keyboard, in detail (`ring_key`, `tab`, `brought` in `src/window.rs`):
- Enter or Space held down presses once: a "Delete" does not act on one thing after the other. Arrows repeat.
- On a slider Enter and Space are for the app (play, for instance), never a press of the slider.
- A control scrolled out of sight is brought back into sight before it is pressed.
- When the control of the ring goes away (`State::ring_was`): behind a menu or a dialog, the ring is back by itself once it is closed; otherwise the next Tab starts from where it was.

## Controls

| Method | Draws |
|---|---|
| `btn(r, &Btn, st, &id)`, `btn_w(&Btn)` | `Btn::new("Label")`, `.icon(&ic)`, `.primary()`, `.tone(Tone::Danger / Ghost / Fill(c))`; `Btn::round(&ic, "What it does")`: icon only, with tooltip |
| `toggle(r, name, st, &id)` | switch, 42 x 24 centred in `r` |
| `tick(r, name, st, &id)` | tick box of 20 |
| `choices(r, labels, chosen, hot, &ids) -> Vec<Rect>`, `choices_w` | a few choices, a pill slides under the chosen one |
| `drop(r, name, label, st, &id)`, `drop_w` | closed drop-down (opens a `menu`) |
| `nav(r, icon, label, badge, st, &id)` | sidebar entry, `NAV_H` high |
| `sidebar(h)`, `app_name(..)`, `window_buttons(..)` | the frame: `SIDEBAR_W`, `TITLE_H`, `CAPTION_W` |
| `card(r)`, `card_pick(r, name, st, &id)`, `row(r, name, st, &id)` | card, card that is chosen or pressed, row of a list |
| `list_row(r, name, st, stop, &id)` | row of a list with its own keys (arrows, Enter): the list is one Tab stop, the row whose `stop` is true (the current one, or the first shown); the keys go to the app and the ring follows. Two lists in one window: draw each in its own `clip`, and ask `Window::ring()` (compare with `parts::key_of(&id)`) which one the keys are for |
| `rows_card(x, y, w, n, row_h)`, `setting(card, i, row_h, label, sub, keep) -> Rect` | settings: a card of rows, the words of a row; returns where the control goes |
| `page_title(..) -> y`, `group_title(..) -> y`, `badge(..)`, `empty(..) -> y` | titles, a state in a pill, an empty page (a button goes at the returned y) |
| `field(r, name, lit, st, &id)` | frame of a text field |
| `slider(r, name, value, v, st, &id)`, `slider_from(r, name, value, v, from, st, &id)` (a value that goes both ways: filled from its zero), `progress(r, v, &id)`, `scroll_bar(area, content, top, st, &id) -> Option<Rect>` | |
| `menu(at, (w, h), &[MenuItem], hot, &ids) -> Vec<Rect>`, `menu_size` | popup menu; empty label = separator |
| `popover(r, &id) -> r` | the same frame for contents the app draws (colour, date, fonts); keeps Tab inside |
| `veil(w, h, &id) -> k` then `sheet_at(r, k) -> r`, or `sheet(w, h, sw, sh, &id) -> r` | dialog; place contents in the returned rectangle. Controls drawn before the veil are out of reach of Tab |
| `toast(w, h, icon, words, &id) -> r`, `toast_act(.., action, st, &id, &act) -> (r, action_r)` | message at the bottom, with one action (Undo); `access::say(hwnd, words)` also says it aloud |
| `note_slider(r, name, value, v, st, &id)` | a slider the app draws itself (vertical when higher than wide) |
| `note(r, role, name, st, &id)`, `note_tip`, `tip(r, words, &id)` | a control the app draws itself; one with a tooltip; only a tooltip |
| `secret(|c| ..)` | texts not given to screen readers (passwords, codes; a label that a control already has for its name: it would be read twice) |
| `here(&id)` | the keyboard is on this control and the app shows it by itself (the line of a menu, a card of a list): screen readers follow, Tab goes on from there. `menu` does it for its line |
| `noted() -> usize`, `arrange(from, |nodes| ..)` | puts the controls declared since `from` in the order the eyes read them, when they were drawn in another one: `rotate_left`, `reverse` |
| `about(n, words)` | what the last `n` controls are about, said after their name: the choice "60 fps" alone does not tell it |
| `ease(&id, slot, target, secs)`, `ease_from` | a value that moves to its target; asks for the next images itself |

Constants: `BTN_H` 32, `BTN_SMALL_H` 28, `FIELD_H` 34, `NAV_H` 36, `CARD_R` 14, `ROW_R` 9, `MENU_ROW` 32, `TITLE_H` 44, `SIDEBAR_W` 216, `PAGE_PAD` 28. Colours: `ink_on(fill)`, `readable(colour, background)`, `contrast`. Words in 11 languages: `word(Word::Close)`...

## Traps

- Ids must be unique in an image: two controls with the same `Debug` text share movements and only the first is pressed by the keyboard.
- An app that uses Tab itself (an editor) must call `cx.handled()` for it, in `Event::Key` and `Event::EditKey`.
- Movements stop in test builds, unless `PLUME_UI_MOTION=1`; they also follow Windows' "Animation effects". A picture taken in a test is always the final state.
- Never call `ease` for a value the person drags.
- Text drawn while a control draws itself is its name, not a text of the page: use the methods rather than drawing a label over a bare background.
- UI Automation calls arrive on the interface thread; the list is only kept once a tool has asked for the window. `access::publish` only gives back what is to be told: `paint` tells it once the app and the canvas are free, or the keys that come in the meantime would be lost.
- Ids are compared by their `Debug` text in the whole image, the sidebar and the page together: two enums with a `Settings` each make one control for Tab and for screen readers.
