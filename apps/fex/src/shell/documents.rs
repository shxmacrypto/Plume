//! The text of documents, for the search inside files: Word, Excel, PowerPoint and OpenDocument files (a ZIP of XML, read
//! here), and PDF (read by Windows itself). What these files contain comes from anybody: everything is bounded, in size and
//! in time, and a file that does not read as it should simply has no text.

use std::{
    fs::File,
    io::{BufReader, Read},
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicU32, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use windows::Win32::{
    Storage::IndexServer::{
        CHUNK_TEXT, FILTER_S_LAST_TEXT, IFILTER_INIT_APPLY_INDEX_ATTRIBUTES, IFILTER_INIT_CANON_HYPHENS, IFILTER_INIT_CANON_PARAGRAPHS,
        IFILTER_INIT_CANON_SPACES, IFILTER_INIT_HARD_LINE_BREAKS, IFilter, STAT_CHUNK,
    },
    System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistStream},
    UI::Shell::SHCreateMemStream,
};
use windows_core::{GUID, Interface, PWSTR};

/// What the search inside files uses (fex-core knows nothing of these formats).
pub const READER: fex_core::query::Documents = fex_core::query::Documents { exts: &EXTS, text };

const EXTS: [&str; 19] =
    ["docx", "docm", "dotx", "dotm", "xlsx", "xlsm", "xltx", "xltm", "pptx", "pptm", "ppsx", "ppsm", "potx", "odt", "ott", "ods", "odp", "odg", "pdf"];

/// XML taken out of one document, at most.
const XML_MAX: u64 = 32 << 20;
/// Text of one PDF, at most (in UTF-16 units).
const PDF_TEXT_MAX: usize = 8 << 20;
/// The time given to one document: what was read by then is the answer.
const LONGEST: Duration = Duration::from_secs(6);
/// A PDF that holds Windows' reader longer than this inside one call is given up.
const STUCK_AFTER: Duration = Duration::from_secs(10);
/// So many PDFs given up, and no other is read until the app starts again.
const STUCK_MAX: u32 = 3;

fn text(path: &Path, ext: &str) -> Option<String> {
    let ext = ext.to_ascii_lowercase();
    if ext == "pdf" {
        return pdf(path);
    }
    let format = match ext.as_bytes() {
        [b'd', ..] => Format::Word,
        [b'x', ..] => Format::Excel,
        [b'p', ..] => Format::Slides,
        _ => Format::Open,
    };
    office(File::open(path).ok()?, format)
}

// ───────────────────────── Word, Excel, PowerPoint, OpenDocument ─────────────────────────

#[derive(Clone, Copy, PartialEq, Debug)]
enum Format {
    Word,
    Excel,
    Slides,
    /// OpenDocument: text, sheets, slides, drawings.
    Open,
}

/// Does this part of the document hold text that a person wrote?
fn holds_text(format: Format, part: &str) -> bool {
    let (folder, file) = part.rsplit_once('/').unwrap_or(("", part));
    if !file.ends_with(".xml") {
        return false;
    }
    let one_of = |starts: &[&str]| starts.iter().any(|s| file.starts_with(s));
    match format {
        Format::Word => folder == "word" && one_of(&["document", "header", "footer", "footnotes", "endnotes", "comments"]),
        Format::Excel => folder == "xl/worksheets" || folder == "xl" && one_of(&["sharedStrings", "comments"]),
        Format::Slides => matches!(folder, "ppt/slides" | "ppt/notesSlides"),
        Format::Open => folder.is_empty() && one_of(&["content.", "styles."]),
    }
}

fn office(file: File, format: Format) -> Option<String> {
    let begun = Instant::now();
    let mut zip = zip::ZipArchive::new(BufReader::new(file)).ok()?;
    let mut out = String::new();
    let mut left = XML_MAX;
    for i in 0..zip.len() {
        if left == 0 || begun.elapsed() > LONGEST {
            break;
        }
        // (a part with a password, or damaged, is passed over)
        let Ok(part) = zip.by_index(i) else { continue };
        if !part.name().is_ok_and(|n| holds_text(format, &n.replace('\\', "/"))) {
            continue;
        }
        let mut xml = vec![];
        // what was read before an error still counts
        let _ = part.take(left).read_to_end(&mut xml);
        left -= xml.len() as u64;
        walk(&xml, format, &mut out);
    }
    Some(out)
}

/// Adds the text of one XML part to `out`: each paragraph or cell on a line, whatever the pieces it is cut in.
fn walk(xml: &[u8], format: Format, out: &mut String) {
    let find = |from: usize, what: &[u8]| xml[from..].windows(what.len()).position(|w| w == what).map(|i| from + i);
    let mut at = 0;
    // inside a piece of text (`t`, `v`), a paragraph (OpenDocument: they nest), the reading aid of a Japanese cell
    let (mut piece, mut paragraphs, mut aid) = (false, 0u32, false);
    // the cell holds a number in the table of shared strings, not a text
    let mut shared = false;
    while at < xml.len() {
        let lt = xml[at..].iter().position(|&b| b == b'<').map_or(xml.len(), |i| at + i);
        let keep = !aid && if format == Format::Open { paragraphs > 0 } else { piece };
        if keep && lt > at {
            unescape(&xml[at..lt], out);
        }
        if lt == xml.len() {
            return;
        }
        let rest = &xml[lt..];
        if rest.starts_with(b"<![CDATA[") {
            let Some(end) = find(lt + 9, b"]]>") else { return };
            if keep {
                out.push_str(&String::from_utf8_lossy(&xml[lt + 9..end]));
            }
            at = end + 3;
            continue;
        }
        if rest.starts_with(b"<!--") {
            let Some(end) = find(lt + 4, b"-->") else { return };
            at = end + 3;
            continue;
        }
        let Some(tag) = tag_of(rest) else { return };
        at = lt + tag.len() + 2;
        let closing = tag.first() == Some(&b'/');
        let empty = !closing && tag.last() == Some(&b'/');
        let name = &tag[closing as usize..];
        let name = &name[..name.iter().position(|b| b.is_ascii_whitespace() || *b == b'/').unwrap_or(name.len())];
        // (whatever the prefix the document gives to the namespace)
        let name = name.iter().position(|&b| b == b':').map_or(name, |i| &name[i + 1..]);
        match (format, name) {
            (Format::Open, b"p" | b"h") if closing => {
                paragraphs = paragraphs.saturating_sub(1);
                out.push('\n');
            }
            (Format::Open, b"p" | b"h") if !empty => paragraphs += 1,
            (Format::Open, b"s" | b"tab") if !closing => out.push(' '),
            (Format::Open, b"line-break") if !closing => out.push('\n'),
            (Format::Open, _) => {}
            (_, b"t") if !empty => piece = !closing,
            (Format::Excel, b"v") if !empty => piece = !closing && !shared,
            (Format::Excel, b"c") => {
                shared = !closing && has(tag, b" t=\"s\"");
                if closing {
                    out.push('\n');
                }
            }
            (Format::Excel, b"rPh") => aid = !closing && !empty,
            (Format::Excel, b"si" | b"comment") if closing => out.push('\n'),
            (Format::Excel, _) => {}
            (_, b"p") if closing => out.push('\n'),
            (_, b"br" | b"cr") if !closing => out.push('\n'),
            (_, b"tab") if !closing => out.push(' '),
            (_, b"noBreakHyphen") if !closing => out.push('-'),
            _ => {}
        }
    }
}

fn has(tag: &[u8], what: &[u8]) -> bool {
    tag.windows(what.len()).any(|w| w == what)
}

/// What is between « < » and « > » at the start of `s` (a « > » inside a quoted value does not end the tag).
fn tag_of(s: &[u8]) -> Option<&[u8]> {
    let mut quote = 0u8;
    for (i, &b) in s.iter().enumerate().skip(1) {
        match b {
            b'"' | b'\'' if quote == 0 => quote = b,
            _ if quote != 0 => {
                if b == quote {
                    quote = 0;
                }
            }
            b'>' => return Some(&s[1..i]),
            _ => {}
        }
    }
    None
}

/// A piece of XML text: `&amp;` and the like become their character, a line break of the file is a space.
fn unescape(raw: &[u8], out: &mut String) {
    let text = String::from_utf8_lossy(raw);
    let mut rest = &text[..];
    while let Some(i) = rest.find(['&', '\n', '\r', '\t']) {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        if !rest.starts_with('&') {
            out.push(' ');
            rest = &rest[1..];
            continue;
        }
        // (the longest: &#1114111;)
        let end = rest.bytes().take(10).position(|b| b == b';');
        let ch = end.and_then(|e| match &rest[1..e] {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            n => {
                let n = n.strip_prefix('#')?;
                char::from_u32(n.strip_prefix(['x', 'X']).map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok())?)
            }
        });
        out.push(ch.unwrap_or('&'));
        rest = &rest[if ch.is_some() { end.unwrap_or(0) + 1 } else { 1 }..];
    }
    out.push_str(rest);
}

// ───────────────────────── PDF ─────────────────────────

/// The text reader of the PDF component of Windows 10 and 11 (Windows.Data.Pdf.dll). It is asked by its own number, never
/// through the registry entry of « .pdf »: a reader that another program installed is not run in this one.
const PDF_TEXT: GUID = GUID::from_u128(0x6c337b26_3e38_4f98_813b_fba18bab64f5);

/// PDFs that never came back.
static STUCK: AtomicU32 = AtomicU32::new(0);
/// The big ones are read one at a time: each is whole in memory.
static BIG: Mutex<()> = Mutex::new(());

fn pdf(path: &Path) -> Option<String> {
    if STUCK.load(Ordering::Relaxed) >= STUCK_MAX {
        return None;
    }
    let size = std::fs::metadata(path).ok()?.len();
    let _one = (size > 8 << 20).then(|| BIG.lock());
    // (whole, so that the file is never held open, whatever Windows' reader does)
    let mut bytes = vec![];
    File::open(path).ok()?.take(fex_core::query::CONTENT_MAX).read_to_end(&mut bytes).ok()?;
    if !has(&bytes[..bytes.len().min(1024)], b"%PDF-") {
        return None;
    }
    let (tell, told) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("pdf-text".into())
        .spawn(move || {
            // SAFETY: COM opened and closed on this thread, where everything that uses it lives and ends
            let text = unsafe {
                let com = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
                let text = pdf_text(&bytes);
                if com {
                    CoUninitialize();
                }
                text
            };
            let _ = tell.send(text.ok());
        })
        .ok()?;
    match told.recv_timeout(STUCK_AFTER) {
        Ok(text) => text,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            STUCK.fetch_add(1, Ordering::Relaxed);
            None
        }
        Err(_) => None,
    }
}

/// SAFETY: COM is open on this thread.
unsafe fn pdf_text(bytes: &[u8]) -> windows_core::Result<String> {
    let begun = Instant::now();
    let mut out: Vec<u16> = vec![];
    // SAFETY: the interfaces are used as documented, each buffer with its own size
    unsafe {
        let filter: IFilter = CoCreateInstance(&PDF_TEXT, None, CLSCTX_INPROC_SERVER)?;
        let stream = SHCreateMemStream(Some(bytes)).ok_or_else(windows_core::Error::from_win32)?;
        filter.cast::<IPersistStream>()?.Load(&stream)?;
        let how = IFILTER_INIT_CANON_PARAGRAPHS.0
            | IFILTER_INIT_HARD_LINE_BREAKS.0
            | IFILTER_INIT_CANON_HYPHENS.0
            | IFILTER_INIT_CANON_SPACES.0
            | IFILTER_INIT_APPLY_INDEX_ATTRIBUTES.0;
        let mut flags = 0;
        windows_core::HRESULT(filter.Init(how as u32, &[], &mut flags)).ok()?;
        let mut buf = vec![0u16; 16 << 10];
        // (a file can not make this last: neither the time nor the size)
        let go = |n: usize| n < PDF_TEXT_MAX && begun.elapsed() < LONGEST;
        while go(out.len()) {
            let mut chunk = STAT_CHUNK::default();
            // anything but success: the end, or a page that does not read (the ones before still count)
            if filter.GetChunk(&mut chunk) != 0 {
                break;
            }
            if chunk.flags.0 & CHUNK_TEXT.0 == 0 {
                continue;
            }
            out.push(b'\n' as u16);
            while go(out.len()) {
                let mut n = buf.len() as u32 - 1;
                let r = filter.GetText(&mut n, PWSTR(buf.as_mut_ptr()));
                if r < 0 {
                    break;
                }
                out.extend(buf.iter().take(n as usize).copied());
                if r == FILTER_S_LAST_TEXT.0 || n == 0 {
                    break;
                }
            }
        }
    }
    Ok(String::from_utf16_lossy(&out))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("fex-documents-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn zipped(path: &Path, parts: &[(&str, &[u8])]) {
        let mut z = zip::ZipWriter::new(File::create(path).unwrap());
        for (name, xml) in parts {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(xml).unwrap();
        }
        z.finish().unwrap();
    }

    fn a_pdf(content: &[u8]) -> Vec<u8> {
        let stream = [format!("<</Length {}>>stream\n", content.len()).as_bytes(), content, b"\nendstream"].concat();
        let objects: [&[u8]; 5] = [
            b"<</Type/Catalog/Pages 2 0 R>>",
            b"<</Type/Pages/Kids[3 0 R]/Count 1>>",
            b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Resources<</Font<</F1 5 0 R>>>>/Contents 4 0 R>>",
            &stream,
            b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>",
        ];
        let mut out = b"%PDF-1.4\n".to_vec();
        let mut table = b"0000000000 65535 f \n".to_vec();
        for (i, o) in objects.iter().enumerate() {
            table.extend(format!("{:010} 00000 n \n", out.len()).bytes());
            out.extend([format!("{} 0 obj\n", i + 1).as_bytes(), o, b"\nendobj\n"].concat());
        }
        let at = out.len();
        out.extend([b"xref\n0 6\n", &table[..], format!("trailer<</Size 6/Root 1 0 R>>\nstartxref\n{at}\n%%EOF").as_bytes()].concat());
        out
    }

    #[test]
    fn office_documents_give_their_text() {
        let d = dir("office");
        let read = |name: &str| text(&d.join(name), name.rsplit_once('.').unwrap().1).unwrap();
        // Word cuts a word in several pieces as it is corrected; what was deleted and the codes of fields are not text
        let word = br#"<?xml version="1.0"?><w:document><w:body><w:p a="1>2"><w:r><w:t>Con</w:t></w:r><w:r><w:t xml:space="preserve">tract &amp; caf&#233;</w:t></w:r><w:del><w:r><w:delText>gone</w:delText></w:r></w:del><w:r><w:instrText>HYPERLINK</w:instrText></w:r></w:p><w:p><w:r><w:t>Second</w:t><w:tab/><w:t>line</w:t></w:r></w:p><!-- <w:t>no</w:t> --></w:body></w:document>"#;
        zipped(
            &d.join("a.docx"),
            &[("word/document.xml", word), ("word/header1.xml", b"<w:hdr><w:p><w:t>On top</w:t></w:p></w:hdr>"), ("word/styles.xml", b"<w:t>Heading</w:t>")],
        );
        assert_eq!(read("a.docx"), "Contract & café\nSecond line\nOn top\n");
        let sheet = br#"<worksheet><sheetData><row><c r="A1" t="s"><v>0</v></c><c r="B1"><f>SUM(A2)</f><v>1250.5</v></c><c r="C1" t="inlineStr"><is><t>typed here</t></is></c></row></sheetData></worksheet>"#;
        let strings = "<sst><si><t>Rent</t></si><si><r><t>Two</t></r><r><t> parts</t></r><rPh><t>ツー</t></rPh></si></sst>";
        zipped(&d.join("a.xlsx"), &[("xl/worksheets/sheet1.xml", sheet), ("xl/sharedStrings.xml", strings.as_bytes())]);
        assert_eq!(read("a.xlsx"), "\n1250.5\ntyped here\nRent\nTwo parts\n");
        zipped(
            &d.join("a.pptx"),
            &[
                ("ppt/slides/slide1.xml", b"<p:sld><a:p><a:r><a:t>Title</a:t></a:r><a:br/><a:r><a:t>of it</a:t></a:r></a:p></p:sld>"),
                ("ppt/slideLayouts/slideLayout1.xml", b"<a:p><a:t>Click to edit</a:t></a:p>"),
                ("ppt/notesSlides/notesSlide1.xml", b"<a:p><a:t>Say hello</a:t></a:p>"),
            ],
        );
        assert_eq!(read("a.pptx"), "Title\nof it\nSay hello\n");
        let open = br#"<office:document-content><office:automatic-styles>x</office:automatic-styles><text:h>Chapter</text:h>
            <text:p>One<text:s/><text:span>tw</text:span>o<text:p/><![CDATA[ <3]]></text:p></office:document-content>"#;
        zipped(&d.join("a.odt"), &[("mimetype", b"application/vnd.oasis.opendocument.text"), ("content.xml", open)]);
        assert_eq!(read("a.odt"), "Chapter\nOne two <3\n");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_pdf_gives_its_text() {
        let d = dir("pdf");
        let p = d.join("a.pdf");
        std::fs::write(&p, a_pdf(b"BT /F1 24 Tf 72 700 Td (Invoice for the gare du Nord) Tj 0 -40 Td (Second caf\\351) Tj ET")).unwrap();
        let got = text(&p, "PDF").unwrap();
        assert!(got.contains("Invoice for the gare du Nord") && got.contains("Second café"), "{got:?}");
        // nothing holds the file
        std::fs::remove_file(&p).unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Damaged, false, or made to fill the memory: no text or a part of it, quickly, and never a crash.
    #[test]
    fn hostile_documents_stay_bounded() {
        let d = dir("hostile");
        let begun = Instant::now();
        // a file of 300 KB that would inflate to 300 MB
        let bomb = d.join("bomb.docx");
        {
            let mut z = zip::ZipWriter::new(File::create(&bomb).unwrap());
            z.start_file("word/document.xml", zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(b"<w:t>start ").unwrap();
            let mega = vec![b'x'; 1 << 20];
            (0..300).for_each(|_| z.write_all(&mega).unwrap());
            z.finish().unwrap();
        }
        let got = text(&bomb, "docx").unwrap();
        assert!(got.starts_with("start x") && got.len() as u64 <= XML_MAX, "{}", got.len());
        for (name, bytes) in
            [("no.docx", &b"not a zip"[..]), ("empty.xlsx", b""), ("no.pdf", b"not a pdf"), ("empty.pdf", b""), ("half.pdf", b"%PDF-1.7\n1 0 obj <<")]
        {
            std::fs::write(d.join(name), bytes).unwrap();
            assert!(text(&d.join(name), &name[name.len() - 4..].replace('.', "")).unwrap_or_default().trim().is_empty(), "{name}");
        }
        assert_eq!(text(&d.join("missing.docx"), "docx"), None);
        // XML that is cut or wrong anywhere
        let xml = "<w:p b='>'><w:t>a&amp;b&#x41;&bad;&#99999999;&\u{e9}</w:t><![CDATA[x]]><!-- c --></w:p>".as_bytes();
        for format in [Format::Word, Format::Excel, Format::Slides, Format::Open] {
            for n in 0..xml.len() {
                let mut out = String::new();
                walk(&xml[..n], format, &mut out);
                let mut wrong = xml.to_vec();
                wrong[n] = b'<';
                walk(&wrong, format, &mut out);
                wrong[n] = 0xFF;
                walk(&wrong, format, &mut out);
            }
        }
        // a real document and a real PDF with bytes changed here and there
        zipped(&d.join("a.docx"), &[("word/document.xml", b"<w:p><w:t>hello</w:t></w:p>")]);
        let (docx, pdf) = (std::fs::read(d.join("a.docx")).unwrap(), a_pdf(b"BT /F1 24 Tf 72 700 Td (hello) Tj ET"));
        let mut seed = 7u32;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            (seed >> 8) as usize % n
        };
        for (ext, good, rounds) in [("docx", &docx, 400), ("pdf", &pdf, 60)] {
            let p = d.join(format!("changed.{ext}"));
            for _ in 0..rounds {
                let mut bad = good.clone();
                for _ in 0..1 + next(4) {
                    let at = next(bad.len());
                    bad[at] = next(256) as u8;
                }
                bad.truncate(bad.len() - next(3) * next(20));
                std::fs::write(&p, &bad).unwrap();
                let _ = text(&p, ext);
            }
        }
        assert_eq!(STUCK.load(Ordering::Relaxed), 0);
        assert!(begun.elapsed() < Duration::from_secs(60), "{:?}", begun.elapsed());
        let _ = std::fs::remove_dir_all(&d);
    }
}
