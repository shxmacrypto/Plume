# apps/notepad: printing

Read this when you change printing from the window (Ctrl+P) or from the command line (`/p`, `/pt`, Explorer's "Print").

Code: `src/print.rs`; callers `App::print`, `App::print_with` (`src/ui/mod.rs`), `print_files` (`src/main.rs`).

## Layout

- Margins `MARGIN_X = 0.75` inch (left/right) and `MARGIN_Y = 1.0` inch (top/bottom), Windows Notepad's; kept inside the printer's printable area (`frame`). At least one row per page.
- Text size `SIZE_PT = 10.5` points (the editor's 14 px at 100 %; the screen zoom does not apply). Font: the editor's (`model::print_font`: Cascadia Mono/Consolas, or the UI font for "Sans serif"), created with GDI for the printer's DPI. Row height = max(tmHeight + external leading, 1.15 × tmHeight).
- `paginate(lines, measure, width, per_page)`: every line cut into rows as word wrap does, with widths measured on the printer (`Measure::with_widths` + `width_of`), even when wrap is off on screen; an empty text = one empty page.
- Header: the document name (tab name or file name), clipped. Footer: `"i / n"` centred. Text drawn with GDI (`draw_row`, each character placed as the editor places it, tabs at their stops), so a PDF printer keeps real text; GDI font fallback covers characters the font lacks.
- `chosen(ranges, n)`: pages asked ("1-3, 5", either order) → indices, once each; none = all.

## From the window

`App::print`: `print::ask(owner, has_selection)` = Windows' print dialog (copies, pages up to `MAX_PAGE` = 99 999, the selection when there is one). Then `App::print_with(id, choice)`: the tab's text or its selection, a `Job { title, text, family }`, sent to `print::spawn` (a thread; `JOBS` counter). Result: toast "Pages sent to the printer: n", nothing on cancel, or `print::message(problem)`. At exit `main` waits up to 120 s (`print::wait`) so a job being written is not cut off.

`print_on(hdc, job, ranges, output)` owns and deletes the DC; `StartDocW` failing with `ERROR_CANCELLED` (a PDF printer's "Save as" closed) is `Problem::Cancelled`.

## From the command line

`plume-notepad.exe /p <file>` (default printer, `print::target(To::Default)`) or `/pt <file> <printer> <driver> <port>` (`To::Printer(name)`), directly or through the IFEO redirection (`--ifeo … /p …`). No window: `print_files` loads the settings for the language and font, reads the file like a tab would (`ui::read_file`: encoding and endings detected), prints all pages, writes `printed n pages of <file>` or `not printed: …` on stderr, shows a message box on failure (not on cancel; never in a test build), exit code 0 printed / 1 not.

## Problems (`Problem`)

`NoPrinter` ("No printer is set as the default"), `Printer(name)` ("The printer {name} can't be used"), `Stopped` / `Cancelled` ("Printing was stopped"), `Read(e)` ("Couldn't open the file: {e}"), `Skipped` (test build without output file). `message()` prefixes "Couldn't print: " except for `Read`.

## Test builds

Never print to paper: no dialog (`print::test_choice`); with `PLUME_NOTEPAD_PRINT_FILE` the job goes to that file through `PLUME_NOTEPAD_TEST_PRINTER` (default "Microsoft Print to PDF", or the `/pt` printer); without it, `Problem::Skipped`. Socket command `print` takes `selection` and `pages`.
