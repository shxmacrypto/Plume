# plume-ui: the text field (EDIT control)

Read this when an app needs text input (address, search, rename, password, a message of several lines), or a field misbehaves (keys, selection, colours, flicker, scroll bar).

Sources: `src/edit.rs` (`EditStyle`, private `Edit`), the `edit_*` methods of `Window` in `src/window.rs`.

## Principle

The kit draws nothing for text input. The app draws the field's box itself; when the user starts typing, the app calls `Window::edit_show(rect, text, &style)` and a real borderless Windows `EDIT` child control is placed over the box. IME, selection, undo, clipboard and screen readers are then Windows' own. Each window has at most two controls, created on first use and kept: one single-line, one multi-line (`State::edit`, `State::edit_multi`); only one is shown at a time (showing one hides the other).

## `EditStyle`

| Field | Meaning |
|---|---|
| `fg: Color` | text colour |
| `bg: Color` | opaque background colour under the text: the colour of the box the app drew |
| `size: f32` | text size in DIP (GDI font `-size * scale` px, weight normal, ClearType, family `Gfx::edit_font`) |
| `select: Option<(usize, usize)>` | selection at opening in UTF-16 units of the app's text; `None`: caret at the end |
| `placeholder: String` | grey cue text when empty (`EM_SETCUEBANNER`) |
| `password: bool` | characters shown as U+25CF |
| `multiline: bool` | several lines: fills its rect, Enter makes a new line, Ctrl+Enter goes to the app |

## Window methods

| Method | Effect |
|---|---|
| `edit_show(r, text, &style)` | `r` = the text area in DIP. Sets font, colours, text (quietly), placeholder, password char, selection, shows and focuses. A single-line field gets the exact height of one text line, centred vertically in `r`; a multi-line field fills `r` |
| `edit_place(r)` | move the open field (call on `Resized`, `Scale` or when the layout scrolls). Its letters and its height follow the scale of the screen |
| `edit_hide()` | hide it, give the keyboard back to the window |
| `edit_visible() -> bool` | |
| `edit_text() -> Option<String>` | text of the visible field (multi-line: `\r\n` turned back into `\n`) |
| `edit_set_text(&str)` | replace without an `EditChanged` event; caret at the end |
| `edit_mask(bool)` | show or hide a password |
| `edit_focus()` | give it the keyboard again |

## Events

- `EditChanged(text)`: on `EN_CHANGE`, unless the program set the text (`Edit::quiet`).
- `EditKey { vk, mods }`: keys that leave the field. Single-line: Enter, Esc, Tab, Up, Down, F2, F4. Multi-line: only Esc, Tab and Ctrl+Enter. The field swallows them (no beep: the matching `WM_CHAR` 0x0D, 0x1B, 0x09, 0x0A is eaten, and Ctrl+A's 0x01).
- `EditBlur`: focus went elsewhere (posted on `WM_KILLFOCUS`, checked again on arrival: only sent if the field is still visible and not focused). A click in the window takes the focus back before dispatching, but `EditBlur` is posted: the app sees the `MouseDown` first and `EditBlur` after it.
- The whole window was left (Alt+Tab, a dialog) with the keyboard in the field: `EditBlur` comes too. If the app leaves the field open, it has the keyboard again when the window is back, caret and selection as they were, and `Handler::field_back` says so. Not when it was left for the window itself (`edit_hide`, Tab, a click).

The field holds as much text as Windows allows (`EM_SETLIMITTEXT` 0; Windows' default stops the keyboard at 32,767 characters, while a longer text can be set). An app that wants a limit checks it in `EditChanged`.

Built-in keys (never with AltGr, which writes a letter): Ctrl+A selects all; Ctrl+Backspace deletes the word before the caret (separators: space, `\`, `/`, `.`; never crosses a line break, a line break right before the caret goes alone; `word_start`).

## Line ends and offsets

The app always works with `\n`. A multi-line control holds `\r\n`: `show` and `set_text` convert, `text()` converts back, and `select` offsets are translated by `shown_offset` (one more unit per bare `\n`; an offset inside a surrogate pair moves to the start of that character; past the end goes to the end).

## Multi-line extras

- The scroll bar shows only when the text is taller than the field (`fit_scroll_bar`, run after typing, paste, undo, resize, font or IME messages; settles in at most 3 passes; when everything fits again the first line goes back to the top).
- The scroll bar follows the theme: `SetWindowTheme("DarkMode_Explorer")` when `bg` luminance (0.299 r + 0.587 g + 0.114 b) is below 0.5, else `"Explorer"`.

## Colours and shared glass

`WM_CTLCOLOREDIT` from the control is answered by `Edit::colors`: text colour `fg`, back colour `bg`, brush = a solid brush of `bg`. Under shared glass the window reads the colours really drawn under the field after each frame (`Canvas::shared_under`, one colour per pixel column, a 6-pixel band through the middle) and gives them to `Edit::adopt`:

- single-line: a 1-pixel-high pattern brush of those columns, letters drawn transparent, and the window property `PlumeGlassEdit` set; with it the control is painted whole in memory then blitted (`paint_whole`) and invalidated after every key, click, selection or scroll message, to avoid flicker and old letters;
- multi-line: one solid colour, the mean of the columns (repainting a big field whole at each key would flicker).
- A change smaller than 2 levels per channel is ignored (`close`), so the field is not redrawn at every frame.

## Usual app pattern

```rust
// click on the search box
cx.window.edit_show(text_rect, &self.query, &EditStyle { fg: t.t1, bg: field_bg, size: 13.0, select: None,
    placeholder: tr("Search"), password: false, multiline: false });
// in event():
Event::EditChanged(s) => { self.query = s; self.refilter(); cx.repaint(); }
Event::EditKey { vk, .. } if vk == VK_RETURN.0 => { self.run(); cx.window.edit_hide(); }
Event::EditKey { vk, .. } if vk == VK_ESCAPE.0 => cx.window.edit_hide(),
Event::EditBlur => cx.window.edit_hide(),
Event::Resized => if cx.window.edit_visible() { cx.window.edit_place(self.text_rect()) },
```

`bg` must be the opaque colour actually under the text (use `Color::over` for a translucent fill on the window background), or the field shows a box of another colour.
