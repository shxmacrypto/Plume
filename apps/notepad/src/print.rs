//! Printing: Windows' print dialog (from the command line: the default printer, or the printer named), then the
//! text laid out on pages: margins, the editor's font at its normal size, every line that does not fit cut into
//! rows as word wrap does, the file's name at the top of each page and its number at the bottom. GDI draws the text
//! on the printer, so it stays text (a PDF printer keeps it searchable).
//!
//! A test build never sends anything to a printer: the job is written to the file named by
//! `PLUME_NOTEPAD_PRINT_FILE` (through `PLUME_NOTEPAD_TEST_PRINTER`, "Microsoft Print to PDF" by default, or the
//! printer a `/pt` command line names), and without that variable nothing is printed at all.

use crate::{
    i18n::{fill, tr},
    layout::{Measure, shown},
};
use std::{
    collections::BTreeSet,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{COLORREF, ERROR_CANCELLED, GetLastError, RECT, SIZE},
        Graphics::Gdi::{
            CreateDCW, CreateFontIndirectW, DEFAULT_CHARSET, DeleteDC, DeleteObject, ETO_CLIPPED, ETO_OPTIONS, ExtTextOutW, FW_NORMAL, GetDeviceCaps,
            GetTextExtentPoint32W, GetTextMetricsW, HDC, HGDIOBJ, HORZRES, LOGFONTW, LOGPIXELSX, LOGPIXELSY, OUT_TT_PRECIS, PHYSICALHEIGHT, PHYSICALOFFSETX,
            PHYSICALOFFSETY, PHYSICALWIDTH, SelectObject, SetBkMode, SetTextAlign, SetTextColor, TA_TOP, TEXTMETRICW, TRANSPARENT, VERTRES,
        },
        Storage::Xps::{AbortDoc, DOCINFOW, EndDoc, EndPage, StartDocW, StartPage},
    },
    core::{HSTRING, PCWSTR, w},
};

/// Margins in inches, Windows Notepad's: 0.75 on the left and the right, 1 at the top and the bottom.
const MARGIN_X: f32 = 0.75;
const MARGIN_Y: f32 = 1.0;
/// The size of the text on paper: the editor's at 100 % (14 px at 96 dpi), 10.5 points. The zoom is for the screen.
pub const SIZE_PT: f32 = 10.5;

/// Which printer a command line asks for: `/p` the default one, `/pt <file> <printer> …` the one named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum To {
    Default,
    Printer(String),
}

/// The paper as the printer's device context gives it, in its units (dots).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Paper {
    pub dpi_x: i32,
    pub dpi_y: i32,
    /// The whole sheet.
    pub width: i32,
    pub height: i32,
    /// Where the printable area starts on the sheet, and its size (the device context's 0,0 is its corner).
    pub off_x: i32,
    pub off_y: i32,
    pub res_w: i32,
    pub res_h: i32,
}

/// Where things go on every page, in the device context's units (from the printable area's corner).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame {
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub rows: usize,
    pub line_h: i32,
    /// The row of the file's name, in the top margin (None: the margin is too small for it).
    pub header: Option<i32>,
    /// The row of the page number, in the bottom margin.
    pub footer: Option<i32>,
}

/// The text's place on the paper: inside the margins and inside what the printer can reach, at least one row.
pub fn frame(p: &Paper, line_h: i32) -> Frame {
    let line_h = line_h.max(1);
    // (a margin never takes more than a quarter of the sheet: labels, receipts)
    let mx = ((MARGIN_X * p.dpi_x.max(1) as f32).round() as i32).min(p.width / 4).max(0);
    let my = ((MARGIN_Y * p.dpi_y.max(1) as f32).round() as i32).min(p.height / 4).max(0);
    // the printable area, on the sheet
    let (pl, pt, pr, pb) = (p.off_x, p.off_y, p.off_x + p.res_w, p.off_y + p.res_h);
    let left = mx.max(pl);
    let right = (p.width - mx).min(pr).max(left + 1);
    let top = my.max(pt);
    let bottom = (p.height - my).min(pb).max(top + line_h);
    let rows = ((bottom - top) / line_h).max(1) as usize;
    // the name in the middle of the top margin, the number in the middle of the bottom one, if they fit there
    let hy = ((my - line_h) / 2).max(pt);
    let header = (hy + line_h <= top).then_some(hy - p.off_y);
    let fy = (p.height - my + (my - line_h) / 2).min(pb - line_h);
    let footer = (fy >= top + rows as i32 * line_h).then_some(fy - p.off_y);
    Frame { left: left - p.off_x, top: top - p.off_y, width: right - left, rows, line_h, header, footer }
}

/// A row of a printed page: bytes `start..end` of line `line`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row {
    pub line: usize,
    pub start: usize,
    pub end: usize,
}

/// The rows of each page: every line, cut where it does not fit in `width` (as word wrap cuts it on screen),
/// `per_page` rows a page. An empty text is one empty page.
pub fn paginate(lines: &[&str], m: &Measure, width: f32, per_page: usize) -> Vec<Vec<Row>> {
    let per_page = per_page.max(1);
    let mut pages = Vec::new();
    let mut page = Vec::with_capacity(per_page.min(4096));
    for (i, line) in lines.iter().enumerate() {
        let starts = m.wrap(line, width);
        for (k, &start) in starts.iter().enumerate() {
            let end = starts.get(k + 1).copied().unwrap_or(line.len());
            page.push(Row { line: i, start, end });
            if page.len() == per_page {
                pages.push(std::mem::take(&mut page));
            }
        }
    }
    if !page.is_empty() || pages.is_empty() {
        pages.push(page);
    }
    pages
}

/// The pages asked for in the dialog ("1-3, 5": page numbers from 1, either order) as indices of the `n` pages,
/// in order, each once. No ranges: every page.
pub fn chosen(ranges: &[(u32, u32)], n: usize) -> Vec<usize> {
    if ranges.is_empty() {
        return (0..n).collect();
    }
    let mut out = BTreeSet::new();
    for &(a, b) in ranges {
        let (a, b) = (a.min(b).max(1) as usize, a.max(b) as usize);
        out.extend((a..=b.min(n)).map(|p| p - 1));
    }
    out.into_iter().collect()
}

/// What could not be printed, for the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// No printer is the default one.
    NoPrinter,
    /// The printer named cannot be used.
    Printer(String),
    /// The printer refused the job, or it was stopped half-way.
    Stopped,
    /// The person said no (the PDF printer's "Save as" closed): nothing to say.
    Cancelled,
    /// The file could not be read: the reason.
    Read(String),
    /// A test build without `PLUME_NOTEPAD_PRINT_FILE`: nothing sent anywhere.
    #[cfg_attr(not(feature = "test-hook"), allow(dead_code))]
    Skipped,
}

impl Problem {
    pub fn text(&self) -> String {
        match self {
            Problem::NoPrinter => tr("No printer is set as the default").to_string(),
            Problem::Printer(name) => fill(tr("The printer {name} can't be used"), &[name]),
            Problem::Stopped | Problem::Cancelled => tr("Printing was stopped").to_string(),
            Problem::Read(e) => fill(tr("Couldn't open the file: {e}"), &[e]),
            Problem::Skipped => "test build: nothing printed (PLUME_NOTEPAD_PRINT_FILE is not set)".to_string(),
        }
    }
}

/// What is said when a job could not be printed ("Couldn't print: …"; a file that cannot be read says so itself).
pub fn message(p: &Problem) -> String {
    match p {
        Problem::Read(_) => p.text(),
        _ => fill(tr("Couldn't print: {e}"), &[&p.text()]),
    }
}

/// A text to print.
#[derive(Clone, Debug)]
pub struct Job {
    /// The name at the top of the pages and in the printer's queue.
    pub title: String,
    /// Lines separated by '\n'.
    pub text: String,
    /// The font, as GDI names it.
    pub family: String,
}

/// What the dialog said: the printer (its device context), the selection only, the pages, and (a test build) the
/// file the job goes to instead of the printer.
pub struct Choice {
    pub hdc: isize,
    pub selection: bool,
    pub ranges: Vec<(u32, u32)>,
    pub output: Option<String>,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// A character's width on the device, in its units.
fn width_of(hdc: HDC, c: char) -> f32 {
    let mut b = [0u16; 2];
    let units = c.encode_utf16(&mut b);
    let mut size = SIZE::default();
    if unsafe { GetTextExtentPoint32W(hdc, units, &mut size) }.as_bool() { size.cx.max(0) as f32 } else { 0.0 }
}

/// The paper of a device context.
fn paper(hdc: HDC) -> Paper {
    let cap = |i| unsafe { GetDeviceCaps(Some(hdc), i) };
    let (res_w, res_h) = (cap(HORZRES).max(1), cap(VERTRES).max(1));
    // (a device context that is not a printer has no sheet: its whole surface is printable)
    let (width, height) = (cap(PHYSICALWIDTH), cap(PHYSICALHEIGHT));
    let (width, height) = if width > 0 && height > 0 { (width, height) } else { (res_w, res_h) };
    Paper {
        dpi_x: cap(LOGPIXELSX).max(1),
        dpi_y: cap(LOGPIXELSY).max(1),
        width,
        height,
        off_x: cap(PHYSICALOFFSETX).max(0),
        off_y: cap(PHYSICALOFFSETY).max(0),
        res_w,
        res_h,
    }
}

/// Draws a row at (x0, y): each character exactly where `m` puts it (tabs to their stops), like the editor.
fn draw_row(hdc: HDC, m: &Measure, s: &str, x0: i32, y: i32) {
    let mut x = 0.0f32;
    let mut run: Vec<u16> = Vec::with_capacity(s.len());
    let mut dx: Vec<i32> = Vec::with_capacity(s.len());
    let mut run_x = 0.0f32;
    let flush = |run: &mut Vec<u16>, dx: &mut Vec<i32>, at: f32| {
        if !run.is_empty() {
            unsafe {
                let _ = ExtTextOutW(hdc, x0 + at.round() as i32, y, ETO_OPTIONS(0), None, PCWSTR(run.as_ptr()), run.len() as u32, Some(dx.as_ptr()));
            }
        }
        run.clear();
        dx.clear();
    };
    for c in s.chars() {
        let w = m.w_at(c, x);
        let mut b = [0u16; 2];
        let units = shown(c).encode_utf16(&mut b);
        if c == '\t' || units.len() > 1 {
            flush(&mut run, &mut dx, run_x);
            if units.len() > 1 {
                // a character beyond the first 65 536 (emoji…): on its own, GDI places it
                unsafe {
                    let _ = ExtTextOutW(hdc, x0 + x.round() as i32, y, ETO_OPTIONS(0), None, PCWSTR(units.as_ptr()), units.len() as u32, None);
                }
            }
            x += w;
            continue;
        }
        if run.is_empty() {
            run_x = x;
        }
        run.push(units[0]);
        // the distance to the next character, rounded where both ends are (no drift along the row)
        dx.push(((x + w).round() - x.round()) as i32);
        x += w;
    }
    flush(&mut run, &mut dx, run_x);
}

/// A line of the page's margin (the name, the number), clipped to the text's width.
fn draw_label(hdc: HDC, s: &str, x: i32, y: i32, clip: RECT) {
    let w: Vec<u16> = s.encode_utf16().collect();
    if w.is_empty() {
        return;
    }
    unsafe {
        let _ = ExtTextOutW(hdc, x, y, ETO_CLIPPED, Some(&clip), PCWSTR(w.as_ptr()), w.len() as u32, None);
    }
}

/// The font of the job at `SIZE_PT` on a device of `dpi_y` dots per inch.
fn font(family: &str, dpi_y: i32) -> LOGFONTW {
    let mut lf = LOGFONTW {
        lfHeight: -((SIZE_PT * dpi_y as f32 / 72.0).round() as i32).max(1),
        lfWeight: FW_NORMAL.0 as i32,
        lfCharSet: DEFAULT_CHARSET,
        lfOutPrecision: OUT_TT_PRECIS,
        ..Default::default()
    };
    for (i, u) in family.encode_utf16().take(31).enumerate() {
        lf.lfFaceName[i] = u;
    }
    lf
}

/// Prints `job` on the printer `hdc` (a device context this takes and deletes): the pages of `ranges` (none: all),
/// to the file `output` instead of the printer when one is given. Ok: how many pages were sent.
pub fn print_on(hdc: isize, job: &Job, ranges: &[(u32, u32)], output: Option<&str>) -> Result<usize, Problem> {
    let hdc = HDC(hdc as _);
    if hdc.is_invalid() {
        return Err(Problem::NoPrinter);
    }
    let p = paper(hdc);
    let hfont = unsafe { CreateFontIndirectW(&font(&job.family, p.dpi_y)) };
    let old = unsafe { SelectObject(hdc, HGDIOBJ(hfont.0)) };
    let result = (|| {
        let mut tm = TEXTMETRICW::default();
        unsafe {
            let _ = GetTextMetricsW(hdc, &mut tm);
        }
        // a little air between rows, as on screen
        let line_h = (tm.tmHeight + tm.tmExternalLeading).max((tm.tmHeight as f32 * 1.15).round() as i32).max(1);
        let f = frame(&p, line_h);
        let m = Measure::with_widths(&job.text, |c| width_of(hdc, c));
        let lines: Vec<&str> = job.text.split('\n').collect();
        let pages = paginate(&lines, &m, f.width as f32, f.rows);
        let which = chosen(ranges, pages.len());
        if which.is_empty() {
            return Ok(0);
        }
        let name = wide(&job.title);
        let out = output.map(wide);
        let info = DOCINFOW {
            cbSize: size_of::<DOCINFOW>() as i32,
            lpszDocName: PCWSTR(name.as_ptr()),
            lpszOutput: out.as_ref().map_or(PCWSTR::null(), |o| PCWSTR(o.as_ptr())),
            ..Default::default()
        };
        unsafe {
            if StartDocW(hdc, &info) <= 0 {
                return Err(if GetLastError() == ERROR_CANCELLED { Problem::Cancelled } else { Problem::Stopped });
            }
        }
        let clip = RECT { left: f.left, top: 0, right: f.left + f.width, bottom: p.res_h };
        let mut sent = 0;
        for &i in &which {
            unsafe {
                if StartPage(hdc) <= 0 {
                    AbortDoc(hdc);
                    return Err(Problem::Stopped);
                }
                // (some drivers start every page with a fresh context)
                SelectObject(hdc, HGDIOBJ(hfont.0));
                SetBkMode(hdc, TRANSPARENT);
                SetTextColor(hdc, COLORREF(0));
                SetTextAlign(hdc, TA_TOP);
            }
            if let Some(y) = f.header {
                draw_label(hdc, &job.title, f.left, y, clip);
            }
            for (k, row) in pages[i].iter().enumerate() {
                let line = lines[row.line];
                draw_row(hdc, &m, &line[row.start..row.end], f.left, f.top + k as i32 * f.line_h);
            }
            if let Some(y) = f.footer {
                let n = format!("{} / {}", i + 1, pages.len());
                let nw: Vec<u16> = n.encode_utf16().collect();
                let mut size = SIZE::default();
                unsafe {
                    let _ = GetTextExtentPoint32W(hdc, &nw, &mut size);
                }
                draw_label(hdc, &n, f.left + (f.width - size.cx).max(0) / 2, y, clip);
            }
            unsafe {
                if EndPage(hdc) <= 0 {
                    AbortDoc(hdc);
                    return Err(Problem::Stopped);
                }
            }
            sent += 1;
        }
        if unsafe { EndDoc(hdc) } <= 0 {
            return Err(Problem::Stopped);
        }
        Ok(sent)
    })();
    unsafe {
        SelectObject(hdc, old);
        let _ = DeleteObject(HGDIOBJ(hfont.0));
        let _ = DeleteDC(hdc);
    }
    result
}

/// A device context for the printer named (with its own settings).
fn named_dc(name: &str) -> Result<isize, Problem> {
    let hdc = unsafe { CreateDCW(w!("WINSPOOL"), &HSTRING::from(name), PCWSTR::null(), None) };
    if hdc.is_invalid() { Err(Problem::Printer(name.to_string())) } else { Ok(hdc.0 as isize) }
}

/// A device context for Windows' default printer, without asking anything.
#[cfg(not(feature = "test-hook"))]
fn default_dc() -> Result<isize, Problem> {
    use windows::Win32::{
        Foundation::{GlobalFree, HGLOBAL},
        UI::Controls::Dialogs::{PD_RETURNDC, PD_RETURNDEFAULT, PRINTDLGW, PrintDlgW},
    };
    let mut pd = PRINTDLGW { lStructSize: size_of::<PRINTDLGW>() as u32, Flags: PD_RETURNDEFAULT | PD_RETURNDC, ..Default::default() };
    let ok = unsafe { PrintDlgW(&mut pd) }.as_bool();
    unsafe {
        for h in [pd.hDevMode, pd.hDevNames] {
            if h != HGLOBAL::default() {
                let _ = GlobalFree(Some(h));
            }
        }
    }
    if !ok || pd.hDC.is_invalid() { Err(Problem::NoPrinter) } else { Ok(pd.hDC.0 as isize) }
}

/// The printer a command line asks for, and (a test build) the file the job goes to instead.
pub fn target(to: &To) -> Result<(isize, Option<String>), Problem> {
    #[cfg(feature = "test-hook")]
    {
        let Some(out) = std::env::var("PLUME_NOTEPAD_PRINT_FILE").ok().filter(|o| !o.is_empty()) else { return Err(Problem::Skipped) };
        let name = match to {
            To::Printer(n) => n.clone(),
            To::Default => std::env::var("PLUME_NOTEPAD_TEST_PRINTER").ok().filter(|p| !p.is_empty()).unwrap_or_else(|| "Microsoft Print to PDF".into()),
        };
        Ok((named_dc(&name)?, Some(out)))
    }
    #[cfg(not(feature = "test-hook"))]
    {
        Ok((
            match to {
                To::Default => default_dc()?,
                To::Printer(n) => named_dc(n)?,
            },
            None,
        ))
    }
}

/// `/p`, `/pt`: a file printed as it is on disk (its encoding and line endings read as when it is opened), with
/// no window. Ok: how many pages were sent.
pub fn print_file(path: &std::path::Path, to: &To, family: &str) -> Result<usize, Problem> {
    let (d, _) = crate::ui::read_file(path).map_err(Problem::Read)?;
    let title = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().to_string());
    let (hdc, output) = target(to)?;
    print_on(hdc, &Job { title, text: d.text, family: family.to_string() }, &[], output.as_deref())
}

/// Windows' print dialog: the printer, how many copies, all or some pages, or the selection (when there is one).
/// None: closed without printing.
#[cfg(not(feature = "test-hook"))]
pub fn ask(owner: windows::Win32::Foundation::HWND, has_selection: bool) -> Option<Choice> {
    use windows::Win32::{
        Foundation::{GlobalFree, HGLOBAL},
        UI::Controls::Dialogs::{
            PD_HIDEPRINTTOFILE, PD_NOCURRENTPAGE, PD_NOSELECTION, PD_PAGENUMS, PD_RESULT_PRINT, PD_RETURNDC, PD_SELECTION, PD_USEDEVMODECOPIESANDCOLLATE,
            PRINTDLGEXW, PRINTPAGERANGE, PrintDlgExW, START_PAGE_GENERAL,
        },
    };
    // (how many pages there will be is known once the printer and its paper are: any page number may be asked)
    const MAX_PAGE: u32 = 99_999;
    let mut ranges = vec![PRINTPAGERANGE { nFromPage: 1, nToPage: 1 }; 32];
    let mut flags = PD_RETURNDC | PD_USEDEVMODECOPIESANDCOLLATE | PD_NOCURRENTPAGE | PD_HIDEPRINTTOFILE;
    if !has_selection {
        flags |= PD_NOSELECTION;
    }
    let mut pd = PRINTDLGEXW {
        lStructSize: size_of::<PRINTDLGEXW>() as u32,
        hwndOwner: owner,
        Flags: flags,
        nPageRanges: 0,
        nMaxPageRanges: ranges.len() as u32,
        lpPageRanges: ranges.as_mut_ptr(),
        nMinPage: 1,
        nMaxPage: MAX_PAGE,
        nCopies: 1,
        nStartPage: START_PAGE_GENERAL,
        ..Default::default()
    };
    let ok = unsafe { PrintDlgExW(&mut pd) }.is_ok();
    unsafe {
        for h in [pd.hDevMode, pd.hDevNames] {
            if h != HGLOBAL::default() {
                let _ = GlobalFree(Some(h));
            }
        }
    }
    if !ok || pd.dwResultAction != PD_RESULT_PRINT || pd.hDC.is_invalid() {
        if !pd.hDC.is_invalid() {
            unsafe {
                let _ = DeleteDC(pd.hDC);
            }
        }
        return None;
    }
    let pages = pd.Flags & PD_PAGENUMS == PD_PAGENUMS;
    let n = (pd.nPageRanges as usize).min(ranges.len());
    Some(Choice {
        hdc: pd.hDC.0 as isize,
        selection: has_selection && pd.Flags & PD_SELECTION == PD_SELECTION,
        ranges: if pages { ranges[..n].iter().map(|r| (r.nFromPage, r.nToPage)).collect() } else { Vec::new() },
        output: None,
    })
}

/// A test build has no dialog: the test printer and its file (see the top of this file), with the selection and the
/// pages the test asks for.
#[cfg(feature = "test-hook")]
pub fn test_choice(selection: bool, ranges: Vec<(u32, u32)>) -> Result<Choice, Problem> {
    let (hdc, output) = target(&To::Default)?;
    Ok(Choice { hdc, selection, ranges, output })
}

/// A choice that will not be printed: its device context is freed.
pub fn discard(choice: Choice) {
    unsafe {
        let _ = DeleteDC(HDC(choice.hdc as _));
    }
}

/// Print jobs still being written: the process waits for them before it ends.
static JOBS: AtomicUsize = AtomicUsize::new(0);

/// Prints in the background; `done` gets the outcome (on that thread).
pub fn spawn(choice: Choice, job: Job, done: impl FnOnce(Result<usize, Problem>) + Send + 'static) {
    JOBS.fetch_add(1, Ordering::SeqCst);
    std::thread::spawn(move || {
        let r = print_on(choice.hdc, &job, &choice.ranges, choice.output.as_deref());
        JOBS.fetch_sub(1, Ordering::SeqCst);
        done(r);
    });
}

/// Waits (at most `max`) for the print jobs still running: quitting must not cut one off half-way.
pub fn wait(max: Duration) {
    let t = Instant::now();
    while JOBS.load(Ordering::SeqCst) > 0 && t.elapsed() < max {
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An A4 sheet at 600 dpi with a printable area 0.17 inch from each edge (a common laser printer).
    const A4: Paper = Paper { dpi_x: 600, dpi_y: 600, width: 4960, height: 7016, off_x: 100, off_y: 100, res_w: 4760, res_h: 6816 };

    #[test]
    fn the_text_sits_inside_the_margins_and_the_printable_area() {
        let f = frame(&A4, 60);
        // 0.75 inch on the sides, 1 inch at the top and the bottom (450 and 600 dots), from the printable corner
        assert_eq!((f.left, f.top, f.width), (450 - 100, 600 - 100, 4960 - 2 * 450));
        assert_eq!(f.rows, (7016 - 2 * 600) / 60);
        // the name and the number in the margins, on the paper the printer reaches
        let (h, b) = (f.header.expect("header"), f.footer.expect("footer"));
        assert!(h >= 0 && h + 60 <= f.top, "{f:?}");
        assert!(b >= f.top + f.rows as i32 * 60 && b + 60 <= A4.res_h, "{f:?}");
        // a printer that cannot print near the edges: the text moves inside what it reaches
        let wide = Paper { off_x: 700, off_y: 900, res_w: 4960 - 1400, res_h: 7016 - 1800, ..A4 };
        let f = frame(&wide, 60);
        assert_eq!((f.left, f.top), (0, 0));
        assert!(f.left + f.width <= wide.res_w && f.top + f.rows as i32 * 60 <= wide.res_h, "{f:?}");
        assert_eq!(f.header, None);
        // a label 1 inch square at 300 dpi: still a row, inside the label
        let label = Paper { dpi_x: 300, dpi_y: 300, width: 300, height: 300, off_x: 0, off_y: 0, res_w: 300, res_h: 300 };
        let f = frame(&label, 40);
        assert!(f.width > 0 && f.rows >= 1 && f.left + f.width <= 300, "{f:?}");
        // a device context that is not a printer (no sheet): its surface
        let screen = Paper { dpi_x: 96, dpi_y: 96, width: 800, height: 1000, off_x: 0, off_y: 0, res_w: 800, res_h: 1000 };
        let f = frame(&screen, 18);
        assert_eq!((f.left, f.top, f.width), (72, 96, 800 - 144));
    }

    fn rows_text(lines: &[&str], pages: &[Vec<Row>]) -> Vec<String> {
        pages.iter().flatten().map(|r| lines[r.line][r.start..r.end].to_string()).collect()
    }

    #[test]
    fn pages_hold_every_row_in_order() {
        let m = Measure::fixed(10.0);
        let text = (1..=25).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n");
        let lines: Vec<&str> = text.split('\n').collect();
        let pages = paginate(&lines, &m, 1000.0, 10);
        assert_eq!(pages.iter().map(Vec::len).collect::<Vec<_>>(), vec![10, 10, 5]);
        assert_eq!(rows_text(&lines, &pages), lines);
        // exactly full pages: no empty page after them
        assert_eq!(paginate(&lines[..20], &m, 1000.0, 10).len(), 2);
        // nothing to print: one empty page (the name and the number still print)
        let pages = paginate(&[""], &m, 1000.0, 10);
        assert_eq!(pages, vec![vec![Row { line: 0, start: 0, end: 0 }]]);
        // a page of no rows is never asked for
        assert_eq!(paginate(&lines, &m, 1000.0, 0).len(), 25);
    }

    #[test]
    fn long_lines_wrap_inside_the_width_and_go_on_over_the_next_page() {
        // 10 characters per row
        let m = Measure::fixed(10.0);
        let long = "the quick brown fox jumps over the lazy dog and runs far away";
        let lines = ["first", long, "last"];
        let pages = paginate(&lines, &m, 100.0, 4);
        let rows = rows_text(&lines, &pages);
        // nothing lost, nothing added: the rows put back together are the text
        assert_eq!(rows.concat(), lines.concat());
        // every row fits (the spaces at the end of a row may hang in the margin)
        for r in &rows {
            assert!(m.width(r.trim_end()) <= 100.0, "{r:?}");
        }
        // cut at spaces, as word wrap does on screen
        assert_eq!(&rows[1..3], ["the quick ", "brown fox "]);
        // the long line goes on over the page break
        assert_eq!(pages[0].len(), 4);
        assert!(pages[0][3].line == 1 && pages[1][0].line == 1, "{pages:?}");
        assert_eq!(pages.last().and_then(|p| p.last()).map(|r| r.line), Some(2));
        // a word longer than the width is cut anywhere; a width smaller than a character still moves on
        let pages = paginate(&["abcdefghijklmnopqrstuvwxyz"], &m, 100.0, 50);
        assert_eq!(rows_text(&["abcdefghijklmnopqrstuvwxyz"], &pages), ["abcdefghij", "klmnopqrst", "uvwxyz"]);
        let pages = paginate(&["abc"], &m, 5.0, 50);
        assert_eq!(rows_text(&["abc"], &pages), ["a", "b", "c"]);
    }

    #[test]
    fn tabs_and_wide_characters_are_measured_as_drawn() {
        // a tab goes to the next stop (4 cells): "x\tyz" is 6 cells, more than 5.5 (as one cell it would fit)
        let m = Measure::fixed(10.0);
        let lines = ["x\tyz", "中文字符中文字符"];
        let pages = paginate(&lines, &m, 55.0, 50);
        let rows = rows_text(&lines, &pages);
        assert_eq!(rows[..2], ["x\t", "yz"]);
        // two cells each: two per row of 5.5 cells
        assert_eq!(rows[2..], ["中文", "字符", "中文", "字符"]);
    }

    #[test]
    fn widths_from_the_printer_cut_the_rows() {
        // a proportional font on a printer: "i" is narrow, "W" and "é" wide, the tab four spaces
        let w = |c: char| match c {
            'i' => 10.0,
            'W' | 'é' => 50.0,
            ' ' => 15.0,
            _ => 30.0,
        };
        let m = Measure::with_widths("iii WWW ééé", w);
        assert_eq!(m.width("iii"), 30.0);
        assert_eq!(m.width("ééé"), 150.0);
        assert_eq!(m.width("\tx"), 60.0 + 30.0);
        let lines = ["iii WWW ééé"];
        let rows = rows_text(&lines, &paginate(&lines, &m, 200.0, 10));
        assert_eq!(rows, ["iii WWW ", "ééé"]);
        // a character the text does not have: a width all the same (never a crash)
        assert!(m.adv('ß') > 0.0);
    }

    #[test]
    fn the_pages_asked_for() {
        assert_eq!(chosen(&[], 3), vec![0, 1, 2]);
        assert_eq!(chosen(&[(2, 3)], 5), vec![1, 2]);
        // in order, each once, either way round, past the end ignored
        assert_eq!(chosen(&[(4, 4), (3, 1), (2, 2), (8, 9)], 5), vec![0, 1, 2, 3]);
        assert_eq!(chosen(&[(6, 9)], 5), Vec::<usize>::new());
        assert_eq!(chosen(&[(0, 1)], 5), vec![0]);
    }

    /// `/p` finds Windows' default printer without showing anything (only its device context is made, nothing is
    /// printed). Not run by default: it reads this PC's printers. `cargo test -p plume-notepad -- --ignored`.
    #[cfg(not(feature = "test-hook"))]
    #[test]
    #[ignore]
    fn the_default_printer_is_found_without_a_dialog() {
        match default_dc() {
            Ok(hdc) => {
                let p = paper(HDC(hdc as _));
                println!("default printer: {p:?}, {:?}", frame(&p, 100));
                assert!(p.dpi_x >= 72 && p.width > p.res_w / 2 && p.res_w > 0, "{p:?}");
                unsafe {
                    let _ = DeleteDC(HDC(hdc as _));
                }
            }
            Err(e) => assert_eq!(e, Problem::NoPrinter),
        }
        assert_eq!(named_dc("No Such Printer 123"), Err(Problem::Printer("No Such Printer 123".into())));
    }

    #[test]
    fn what_went_wrong_is_said_plainly() {
        crate::i18n::set("en");
        assert_eq!(Problem::Printer("Office".into()).text(), "The printer Office can't be used");
        assert_eq!(Problem::NoPrinter.text(), "No printer is set as the default");
        assert!(Problem::Read("gone".into()).text().ends_with("gone"));
        assert_eq!(message(&Problem::Stopped), "Couldn't print: Printing was stopped");
        assert_eq!(message(&Problem::Read("gone".into())), "Couldn't open the file: gone");
    }
}
