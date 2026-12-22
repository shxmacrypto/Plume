//! Reading the text of a picture with the reader that comes with Windows (Windows.Media.Ocr), on this PC only.

use crate::pic::{self, Bgra};
use windows::{
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::{OcrEngine, OcrLine},
    Storage::Streams::DataWriter,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Windows has no language whose text it can read.
    NoLanguage,
    /// It did not work (the picture, or Windows' reader).
    Failed,
}

/// The text of a picture, one line per line ("" : no text in it). For a worker thread with COM: it takes a moment.
pub fn read(b: &Bgra) -> Result<String, Failure> {
    #[cfg(feature = "test-hook")]
    if std::env::var("PLUME_SNAP_OCR").as_deref() == Ok("none") {
        return Err(Failure::NoLanguage);
    }
    let none = || OcrEngine::AvailableRecognizerLanguages().and_then(|l| l.Size()).unwrap_or(0) == 0;
    let engine = match OcrEngine::TryCreateFromUserProfileLanguages() {
        Ok(e) => e,
        // none of the person's languages: any one Windows can read is better than nothing (figures, addresses)
        Err(_) if none() => return Err(Failure::NoLanguage),
        Err(_) => OcrEngine::AvailableRecognizerLanguages()
            .and_then(|l| l.GetAt(0))
            .and_then(|l| OcrEngine::TryCreateFromLanguage(&l))
            .map_err(|_| Failure::NoLanguage)?,
    };
    let max = OcrEngine::MaxImageDimension().unwrap_or(2600);
    // small letters are read better enlarged; the reader has a largest size
    let long = b.w.max(b.h).max(1);
    let up = if long * 2 <= max && long < 1600 { 2 } else { 1 };
    let seen;
    let b = if up == 2 {
        seen = pic::scaled(b, b.w * 2, b.h * 2).ok_or(Failure::Failed)?;
        &seen
    } else if long > max {
        seen = pic::smaller(b, max).ok_or(Failure::Failed)?;
        &seen
    } else {
        b
    };
    lines(&engine, b).map_err(|_| Failure::Failed)
}

fn lines(engine: &OcrEngine, b: &Bgra) -> windows::core::Result<String> {
    let w = DataWriter::new()?;
    w.WriteBytes(&b.px)?;
    let bmp = SoftwareBitmap::CreateCopyFromBuffer(&w.DetachBuffer()?, BitmapPixelFormat::Bgra8, b.w as i32, b.h as i32)?;
    let result = engine.RecognizeAsync(&bmp)?.get()?;
    let mut rows = vec![];
    for line in &result.Lines()? {
        rows.push(row(&line)?);
    }
    Ok(lay_out(&rows))
}

/// A line as read: its words, the top and the bottom of what it covers.
#[derive(Debug, Default)]
struct Row {
    words: Vec<String>,
    top: f32,
    bottom: f32,
}

fn row(l: &OcrLine) -> windows::core::Result<Row> {
    let mut r = Row { top: f32::MAX, ..Default::default() };
    for w in &l.Words()? {
        let q = w.BoundingRect()?;
        r.top = r.top.min(q.Y);
        r.bottom = r.bottom.max(q.Y + q.Height);
        r.words.push(w.Text()?.to_string());
    }
    Ok(r)
}

/// Chinese and Japanese are written without spaces between words.
fn no_space(c: char) -> bool {
    matches!(c as u32, 0x3000..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF)
}

fn lay_out(rows: &[Row]) -> String {
    let mut out = String::new();
    let mut last: Option<&Row> = None;
    for r in rows.iter().filter(|r| !r.words.is_empty()) {
        if let Some(p) = last {
            out.push('\n');
            // a gap taller than a line and a half: another paragraph
            if r.top - p.bottom > (p.bottom - p.top) * 1.4 {
                out.push('\n');
            }
        }
        let mut line = String::new();
        for w in &r.words {
            let glued = line.chars().last().is_none_or(no_space) && w.chars().next().is_none_or(no_space);
            if !line.is_empty() && !glued {
                line.push(' ');
            }
            line.push_str(w);
        }
        out.push_str(&line);
        last = Some(r);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(words: &[&str], top: f32) -> Row {
        Row { words: words.iter().map(|w| w.to_string()).collect(), top, bottom: top + 20.0 }
    }

    #[test]
    fn lines_and_paragraphs() {
        let rows = [row(&["Hello", "you"], 0.0), row(&["again"], 25.0), row(&["Later"], 100.0)];
        assert_eq!(lay_out(&rows), "Hello you\nagain\n\nLater");
        assert_eq!(lay_out(&[row(&["東", "京", "Tower", "です"], 0.0)]), "東京 Tower です");
        assert_eq!(lay_out(&[]), "");
    }
}
