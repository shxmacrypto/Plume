# apps/pdf: page rendering, pixel cache, dark pages, printing

Read this when you touch how pages become pixels: the render thread, the job queue, the cache and its memory budget, dark pages, or printing.

## Engine

Pages are drawn by Windows' own PDF engine (`Windows.Data.Pdf`, WinRT), never by lopdf. lopdf (`src/edit.rs`) is only for reading structure, text and for editing. Consequence: what the window shows of a changed document is what Windows draws from bytes re-serialized by lopdf (`edit::to_bytes_unprotected`), see `App::reload_tab`.

## The render thread (`src/render.rs`)

- `Renderer::start(reply)` spawns one thread. It calls `CoInitializeEx(COINIT_MULTITHREADED)`, creates its own `IWICImagingFactory`, then loops on a `Mutex<Queue>` + `Condvar`.
- `Queue { load: Option<(ver, Arc<Vec<u8>>, Option<String>)>, jobs: Vec<Job> }`. A pending `load` always wins over jobs.
- `Renderer::load(ver, bytes, password)`: clears all jobs, sets `load`. The thread opens the document (`render::open`) and replies `Reply::Loaded { ver, result }` with each page's size in points (`render::sizes`: Windows gives DIPs, multiplied by `0.75`; a page whose size cannot be read gets `(612, 792)`).
- `Renderer::request(job)`: removes an equal job, then pushes it at the end. The thread takes `jobs.pop()` (the LAST one): newest request first.
- `Renderer::keep_only(pred)` drops jobs no longer wanted; `Renderer::pending()` = jobs + 1 if a load is waiting (the window's `TICK` timer repaints while it is > 0).
- A job for a `ver` other than the document held replies `Reply::Failed { job }`.

`Job { ver, page, w, h, dark }` (pixel size, `Hash + Eq`) is also the cache key.

### Opening (`render::open`)

Bytes go through `SHCreateMemStream` → `CreateRandomAccessStreamOverStream(BSOS_DEFAULT)` → `PdfDocument::LoadFromStreamAsync` or `LoadFromStreamWithPasswordAsync`. The file on disk is never held open. HRESULT `0x8007052B` (`WRONG_PASSWORD`, ERROR_WRONG_PASSWORD) maps to `LoadFail::Password`; anything else to `LoadFail::Other(message)`, after a second try: a file protected in a way Windows does not know (AES-256 revision 6) is read by lopdf with its password and given as plain bytes, in memory.

### Drawing one page (`render::draw`)

1. `PdfPageRenderOptions` with destination width and height (`max(1)`).
2. Output encoder: BMP (`BMP_ENCODER` GUID `69be8bb4-d66d-47c8-865a-ed1589433782`) to skip PNG compression. If rendering with BMP fails once, the `bmp` flag (kept per thread) turns false and PNG (the default) is used from then on.
3. WIC decodes the stream, converts to `GUID_WICPixelFormat32bppPBGRA`, copies into `Pixels { w, h, data }` (premultiplied BGRA, top row first).
4. If `dark`, `render::invert`.

### Dark pages (`render::invert`)

Per channel, on the un-premultiplied value `v`: `inv = 30 + (255 - v) * 196 / 255`, then premultiplied back. White paper becomes 30 (soft dark grey, matches `Pal.paper_dark` `0x1e1e1e`), black ink becomes 226. Transparent pixels stay 0. The file is never changed; `dark` is part of the `Job`, so toggling it asks for new pictures.

## The window side (`src/ui/mod.rs`, `src/ui/paint.rs`)

- Replies arrive through `win.sender()` closures into `App::on_render`. `Reply::Page` inserts into `App.pix: HashMap<Job, PixEntry { px: Rc<Pixels>, used: frame }>` and adds to `pix_bytes`.
- `App::paint_pages` walks the page rectangles. For each page within 0.6 of a view height above/below the area:
  - job size = on-screen size × DPI scale, at most 6000 pixels wide and at most what the graphics card holds on a side (`picture_size`, `GetMaximumBitmapSize`, usually 16384: a larger picture is refused and nothing is drawn), larger is shown stretched;
  - visible page: draw exact pixels if cached (`App::pixels`), else the closest cached picture of the same page/ver/dark (`App::fallback`, nearest width) stretched;
  - a visible page is requested when the zoom has settled (`zoom_changed` older than 160 ms) or when no fallback exists; off-screen neighbours are requested only once settled, with lowest priority.
  - requests are sorted so the page nearest the middle of the view is pushed last (drawn first); sidebar thumbnails (`pending_thumbs`) go before them in the list, so after the pages.
- `App::want(jobs)`: `keep_only` the wanted set in the renderer, forget `inflight` jobs not wanted, request each job neither cached nor in flight.
- `App::blit` uploads pixels to the GPU via `Canvas::image(key, …)` (key = hash of the `Job`, `job_key`), creating a WIC bitmap from memory.
- `App::tidy` (end of each paint): GPU images not used in the last frame are forgotten (`forget_image`). CPU pixel budget `BUDGET = 384 << 20` bytes: above it, least recently used entries are dropped down to 3/4 of the budget, never ones used in the current or previous frame.
- `SETTLE` timer (180 ms) after a zoom change repaints so sharp pages are requested.
- Thumbnails: width `THUMB_W` (112) and at most 150 high, same cache, same renderer.

## Changing tabs or versions

- `App::render_tab` (from `switch_to`, `give_password`, `reload_tab`) calls `renderer.load` with the tab's `ver`, bytes and `render_pw` (the renderer holds one document at a time) and empties `inflight`: the queue was cleared, so what is still wanted must be asked for again.
- `App::reload_tab` (after any edit) bumps `ver` (`App::new_gen`), serializes the document without protection into `Tab.bytes`, sets `render_pw = None`, loads it, drops pixels of the old `ver`.
- `App::close_tab` drops pixels of that tab's `ver`.

## Printing (`src/print.rs`)

- `print::run` (release build): `PrintDlgExW` with `PD_RETURNDC | PD_NOSELECTION | PD_NOCURRENTPAGE | PD_USEDEVMODECOPIESANDCOLLATE`, up to 16 page ranges, pages `1..=n`. Cancel or no DC: nothing happens. `hDevMode`/`hDevNames` are freed at once.
- `print::pages_from_ranges(ranges, n)`: empty = all pages; ranges may be reversed; duplicates and out-of-range pages dropped; order of first appearance kept.
- `print_pages` runs on a new thread: own COM (MTA) and WIC, opens the bytes with `render::open` (password passed), `StartDocW` with the tab name, then for each page: `print::fit` (centered, proportions kept in the printable area `HORZRES`×`VERTRES`), a page wider than high on upright paper (or the reverse) turned when `turn_pages` is on, render at `min(300, dpi)/dpi` of the device size (comment: under 35 MB of pixels per page), `StretchDIBits` with `HALFTONE`. Returns `Printed { pages, missing }` (`missing`: pages Windows could not draw, named in the message); errors as text. `plume_ui::awake::pc` is held meanwhile.
- `print::JOBS` counts the jobs (`Jobs::start` gives a guard, `Job::page` says a page is done); `main` waits for them after the window is gone.
- What is printed: if the tab has annotations or form values not yet written, `App::finished_doc` → `edit::to_bytes_unprotected` (in memory), else the tab's bytes with `render_pw`. Result toast `"{n} pages sent to the printer."` or `"Could not print: {e}"`.
- Test build (`test-hook` feature): `print::run` never opens the dialog; it calls `done(Err("test build: print skipped (N pages would print)"))`, after a counted job of `PLUME_PDF_TEST_PRINT` milliseconds when that is set.
