//! Printing: Windows' print dialog, then each page drawn by Windows' PDF engine at the printer's resolution
//! (300 dpi at most) and sent to the printer, centered and scaled to fit the printable area; a page lying the other way
//! than the paper is turned (a setting).
//! A test build never opens the dialog and never prints: it only reports which pages would have been printed.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

/// The documents on their way to a printer. The program ends after them, even when its window is closed meanwhile.
pub static JOBS: Jobs = Jobs { running: AtomicUsize::new(0), last: Mutex::new(None) };

pub struct Jobs {
    running: AtomicUsize,
    /// When a job started, or a page of one was last done.
    last: Mutex<Option<Instant>>,
}

/// A job, counted until it is dropped.
pub struct Job<'a>(&'a Jobs);

impl Jobs {
    pub fn start(&self) -> Job<'_> {
        self.running.fetch_add(1, Ordering::SeqCst);
        self.moved();
        Job(self)
    }

    fn moved(&self) {
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
    }

    /// Waits for the end of the jobs, doing `meanwhile` again and again. Given up when nothing more was printed for
    /// `quiet`: the printer no longer answers.
    pub fn wait(&self, quiet: Duration, mut meanwhile: impl FnMut()) {
        let last = || *self.last.lock().unwrap_or_else(|e| e.into_inner());
        while self.running.load(Ordering::SeqCst) > 0 && last().is_some_and(|t| t.elapsed() < quiet) {
            meanwhile();
        }
    }
}

impl Job<'_> {
    /// A page is done.
    pub fn page(&self) {
        self.0.moved();
    }
}

impl Drop for Job<'_> {
    fn drop(&mut self) {
        self.0.running.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Page numbers chosen in the dialog (from 1, inclusive) → page indices, within `n` pages.
pub fn pages_from_ranges(ranges: &[(u32, u32)], n: usize) -> Vec<usize> {
    if ranges.is_empty() {
        return (0..n).collect();
    }
    let mut out = Vec::new();
    for &(a, b) in ranges {
        for p in a.min(b).max(1)..=a.max(b) {
            let i = p as usize - 1;
            if i < n && !out.contains(&i) {
                out.push(i);
            }
        }
    }
    out
}

/// What was printed: how many pages, and the ones that could not be (from 0).
#[derive(Debug, Default, PartialEq)]
pub struct Printed {
    pub pages: usize,
    pub missing: Vec<usize>,
}

/// Page numbers for people: "2, 5-7".
pub fn page_list(pages: &[usize]) -> String {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for &p in pages {
        match out.last_mut() {
            Some(l) if l.1 + 1 == p => l.1 = p,
            _ => out.push((p, p)),
        }
    }
    out.iter().map(|&(a, b)| if a == b { format!("{}", a + 1) } else { format!("{}-{}", a + 1, b + 1) }).collect::<Vec<_>>().join(", ")
}

/// A page of `pw` × `ph` lies the other way than the paper (`aw` × `ah`).
#[cfg(any(test, not(feature = "test-hook")))]
pub fn other_way(pw: f32, ph: f32, aw: f32, ah: f32) -> bool {
    (pw > ph * 1.02 && ah > aw * 1.02) || (ph > pw * 1.02 && aw > ah * 1.02)
}

/// A picture of `w` × `h` pixels of 4 bytes, turned a quarter to the left: `h` × `w`.
#[cfg(any(test, not(feature = "test-hook")))]
pub fn turned(px: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(px.len());
    for x in (0..w).rev() {
        for y in 0..h {
            let at = (y * w + x) * 4;
            out.extend_from_slice(&px[at..at + 4]);
        }
    }
    out
}

/// Where a page of `pw` × `ph` goes in an area of `aw` × `ah`: (x, y, w, h), centered, proportions kept.
#[cfg(any(test, not(feature = "test-hook")))]
pub fn fit(pw: f32, ph: f32, aw: f32, ah: f32) -> (i32, i32, i32, i32) {
    let k = (aw / pw.max(1.0)).min(ah / ph.max(1.0));
    let (w, h) = (pw * k, ph * k);
    (((aw - w) / 2.0).round() as i32, ((ah - h) / 2.0).round() as i32, w.round() as i32, h.round() as i32)
}

/// Asks where to print, then prints in the background. `done` is told the outcome (pages printed, or an error).
#[cfg(not(feature = "test-hook"))]
pub fn run(
    owner: windows::Win32::Foundation::HWND,
    title: &str,
    bytes: Arc<Vec<u8>>,
    password: Option<String>,
    n: usize,
    turn: bool,
    done: impl FnOnce(Result<Printed, String>) + Send + 'static,
) {
    use windows::Win32::{
        Foundation::{GlobalFree, HGLOBAL},
        UI::Controls::Dialogs::{
            PD_NOCURRENTPAGE, PD_NOSELECTION, PD_PAGENUMS, PD_RESULT_PRINT, PD_RETURNDC, PD_USEDEVMODECOPIESANDCOLLATE, PRINTDLGEXW, PRINTPAGERANGE,
            PrintDlgExW, START_PAGE_GENERAL,
        },
    };
    let mut ranges = vec![PRINTPAGERANGE { nFromPage: 1, nToPage: n as u32 }; 16];
    let mut pd = PRINTDLGEXW {
        lStructSize: size_of::<PRINTDLGEXW>() as u32,
        hwndOwner: owner,
        Flags: PD_RETURNDC | PD_NOSELECTION | PD_NOCURRENTPAGE | PD_USEDEVMODECOPIESANDCOLLATE,
        nPageRanges: 0,
        nMaxPageRanges: ranges.len() as u32,
        lpPageRanges: ranges.as_mut_ptr(),
        nMinPage: 1,
        nMaxPage: n as u32,
        nCopies: 1,
        nStartPage: START_PAGE_GENERAL,
        ..Default::default()
    };
    let ok = unsafe { PrintDlgExW(&mut pd) }.is_ok();
    unsafe {
        if pd.hDevMode != HGLOBAL::default() {
            let _ = GlobalFree(Some(pd.hDevMode));
        }
        if pd.hDevNames != HGLOBAL::default() {
            let _ = GlobalFree(Some(pd.hDevNames));
        }
    }
    if !ok || pd.dwResultAction != PD_RESULT_PRINT || pd.hDC.is_invalid() {
        if !pd.hDC.is_invalid() {
            unsafe {
                let _ = windows::Win32::Graphics::Gdi::DeleteDC(pd.hDC);
            }
        }
        return;
    }
    let chosen: Vec<(u32, u32)> =
        if pd.Flags & PD_PAGENUMS == PD_PAGENUMS { ranges[..pd.nPageRanges as usize].iter().map(|r| (r.nFromPage, r.nToPage)).collect() } else { Vec::new() };
    let pages = pages_from_ranges(&chosen, n);
    let hdc = pd.hDC.0 as isize;
    let title = title.to_string();
    let job = JOBS.start();
    std::thread::spawn(move || {
        let printed = print_pages(hdc, &title, &bytes, password.as_deref(), &pages, turn, &job);
        drop(job);
        done(printed);
    });
}

#[cfg(not(feature = "test-hook"))]
fn print_pages(hdc: isize, title: &str, bytes: &[u8], password: Option<&str>, pages: &[usize], turn: bool, job: &Job) -> Result<Printed, String> {
    let _awake = plume_ui::awake::pc("Plume PDF");
    use windows::{
        Win32::{
            Graphics::{
                Gdi::{
                    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteDC, GetDeviceCaps, HALFTONE, HDC, HORZRES, LOGPIXELSX, LOGPIXELSY, SRCCOPY,
                    SetStretchBltMode, StretchDIBits, VERTRES,
                },
                Imaging::{CLSID_WICImagingFactory, IWICImagingFactory},
            },
            Storage::Xps::{DOCINFOW, EndDoc, EndPage, StartDocW, StartPage},
            System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx},
        },
        core::PCWSTR,
    };
    let hdc = HDC(hdc as _);
    let result = (|| unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).map_err(|e| e.message().to_string())?;
        let doc = crate::render::open(bytes, password).map_err(|e| format!("{e:?}"))?;
        let sizes = crate::render::sizes(&doc);
        let (aw, ah) = (GetDeviceCaps(Some(hdc), HORZRES) as f32, GetDeviceCaps(Some(hdc), VERTRES) as f32);
        let dpi = GetDeviceCaps(Some(hdc), LOGPIXELSX).max(GetDeviceCaps(Some(hdc), LOGPIXELSY)).max(72) as f32;
        let name: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
        let info = DOCINFOW { cbSize: size_of::<DOCINFOW>() as i32, lpszDocName: PCWSTR(name.as_ptr()), ..Default::default() };
        if StartDocW(hdc, &info) <= 0 {
            return Err("The printer refused the document.".to_string());
        }
        let mut printed = Printed::default();
        let mut bmp = true;
        for (k, &i) in pages.iter().enumerate() {
            let (pw, ph) = sizes.get(i).copied().unwrap_or((612.0, 792.0));
            let turn = turn && other_way(pw, ph, aw, ah);
            let (pw, ph) = if turn { (ph, pw) } else { (pw, ph) };
            let (x, y, w, h) = fit(pw, ph, aw, ah);
            // at most 300 dots per inch: enough for paper, and a page stays under 35 MB of pixels
            let fine = (300.0f32.min(dpi) / dpi).min(1.0);
            let (rw, rh) = (((w as f32) * fine).round().max(1.0) as u32, ((h as f32) * fine).round().max(1.0) as u32);
            let (rw, rh) = if turn { (rh, rw) } else { (rw, rh) };
            let Some(mut px) = crate::render::draw(&doc, &wic, i, rw, rh, false, &mut bmp) else {
                printed.missing.push(i);
                continue;
            };
            if turn {
                px.data = turned(&px.data, px.w as usize, px.h as usize);
                (px.w, px.h) = (px.h, px.w);
            }
            if StartPage(hdc) <= 0 {
                // the printer takes nothing more: this page and the ones after it
                printed.missing.extend(&pages[k..]);
                break;
            }
            let bi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: px.w as i32,
                    biHeight: -(px.h as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            SetStretchBltMode(hdc, HALFTONE);
            StretchDIBits(hdc, x, y, w, h, 0, 0, px.w as i32, px.h as i32, Some(px.data.as_ptr() as _), &bi, DIB_RGB_COLORS, SRCCOPY);
            EndPage(hdc);
            printed.pages += 1;
            job.page();
        }
        EndDoc(hdc);
        Ok(printed)
    })();
    unsafe {
        let _ = DeleteDC(hdc);
    }
    result
}

/// Test build: no dialog, nothing printed; the pages that would have been printed are reported. With
/// PLUME_PDF_TEST_PRINT=<ms>, after a job of that length.
#[cfg(feature = "test-hook")]
pub fn run(
    _owner: windows::Win32::Foundation::HWND,
    _title: &str,
    _bytes: Arc<Vec<u8>>,
    _password: Option<String>,
    n: usize,
    _turn: bool,
    done: impl FnOnce(Result<Printed, String>) + Send + 'static,
) {
    let skipped = format!("test build: print skipped ({} pages would print)", pages_from_ranges(&[], n).len());
    let Some(ms) = std::env::var("PLUME_PDF_TEST_PRINT").ok().and_then(|v| v.parse().ok()) else { return done(Err(skipped)) };
    let job = JOBS.start();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(ms));
        job.page();
        drop(job);
        done(Err(skipped));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_and_fitting() {
        assert_eq!(pages_from_ranges(&[], 3), vec![0, 1, 2]);
        assert_eq!(pages_from_ranges(&[(2, 3), (3, 1), (9, 9)], 4), vec![1, 2, 0]);
        // an A4 page on a wider area: full height, centered horizontally
        let (x, y, w, h) = fit(595.0, 842.0, 4000.0, 4000.0);
        assert_eq!((y, h), (0, 4000));
        assert!((x - (4000 - w) / 2).abs() <= 1);
    }

    /// The program waits for the jobs under way, whatever way they end, and not for a printer that no longer answers.
    #[test]
    fn the_end_waits_for_what_is_being_printed() {
        let jobs = Jobs { running: AtomicUsize::new(0), last: Mutex::new(None) };
        jobs.wait(Duration::from_secs(60), || panic!("nothing to wait for"));
        let fails = |job: Job| -> Result<(), ()> {
            let _job = job;
            Err(())
        };
        assert!(fails(jobs.start()).is_err());
        jobs.wait(Duration::from_secs(60), || panic!("a job that failed is over"));
        // two at once: the end is after the second
        std::thread::scope(|s| {
            let (a, b) = (jobs.start(), jobs.start());
            s.spawn(move || drop(a));
            s.spawn(move || {
                std::thread::sleep(Duration::from_millis(120));
                b.page();
                drop(b);
            });
            let from = Instant::now();
            jobs.wait(Duration::from_secs(60), || std::thread::sleep(Duration::from_millis(5)));
            assert!(from.elapsed() >= Duration::from_millis(110) && jobs.running.load(Ordering::SeqCst) == 0);
        });
        // no page for longer than the limit: given up
        let stuck = jobs.start();
        let from = Instant::now();
        jobs.wait(Duration::from_millis(80), || std::thread::sleep(Duration::from_millis(5)));
        assert!(from.elapsed() >= Duration::from_millis(80) && from.elapsed() < Duration::from_secs(30));
        drop(stuck);
    }

    /// P4: a landscape page on portrait paper is turned, and then fills it.
    #[test]
    fn a_landscape_page_is_turned_to_fill_the_paper() {
        assert!(other_way(842.0, 595.0, 2480.0, 3508.0) && other_way(595.0, 842.0, 3508.0, 2480.0));
        assert!(!other_way(595.0, 842.0, 2480.0, 3508.0) && !other_way(500.0, 500.0, 2480.0, 3508.0));
        let (x, y, w, h) = fit(595.0, 842.0, 2480.0, 3508.0);
        assert!(x <= 1 && y <= 4 && w >= 2478 && h >= 3500, "{x} {y} {w} {h}");
        // 3 × 2 pixels: the right column becomes the top row
        let px: Vec<u8> = (0..6u8).flat_map(|v| [v; 4]).collect();
        let t = turned(&px, 3, 2);
        assert_eq!(t.as_chunks::<4>().0.iter().map(|c| c[0]).collect::<Vec<_>>(), [2, 5, 1, 4, 0, 3]);
    }

    #[test]
    fn pages_not_printed_are_named() {
        assert_eq!(page_list(&[1, 4, 5, 6, 8]), "2, 5-7, 9");
        assert_eq!(page_list(&[]), "");
    }
}
