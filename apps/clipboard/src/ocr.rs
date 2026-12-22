//! Reading the text of a picture with the reader that comes with Windows (Windows.Media.Ocr), on this PC only.

use crate::image::{self, Bgra};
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

/// The text of a picture, one line per line ("": no text in it). For a worker thread with COM: it takes a moment.
pub fn read(b: &Bgra) -> Result<String, Failure> {
    #[cfg(feature = "test-hook")]
    if std::env::var("PLUME_CLIPBOARD_OCR").as_deref() == Ok("none") {
        return Err(Failure::NoLanguage);
    }
    // none of the person's languages: any one Windows can read is better than nothing (figures, addresses)
    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .or_else(|_| OcrEngine::AvailableRecognizerLanguages().and_then(|l| l.GetAt(0)).and_then(|l| OcrEngine::TryCreateFromLanguage(&l)))
        .map_err(|_| Failure::NoLanguage)?;
    let max = OcrEngine::MaxImageDimension().unwrap_or(2600);
    let (w, h) = size(b.w, b.h, max);
    let seen;
    let b = if (w, h) == (b.w, b.h) {
        b
    } else {
        seen = image::resized(b, w, h).ok_or(Failure::Failed)?;
        &seen
    };
    lines(&engine, b).map_err(|_| Failure::Failed)
}

/// The size the picture is read at: small letters are read better enlarged, and the reader has a largest size.
fn size(w: u32, h: u32, max: u32) -> (u32, u32) {
    let long = w.max(h);
    if long < 1600 && long * 2 <= max { (w * 2, h * 2) } else { image::fit(w, h, max) }
}

fn lines(engine: &OcrEngine, b: &Bgra) -> windows::core::Result<String> {
    let w = DataWriter::new()?;
    w.WriteBytes(&b.px)?;
    let bmp = SoftwareBitmap::CreateCopyFromBuffer(&w.DetachBuffer()?, BitmapPixelFormat::Bgra8, b.w as i32, b.h as i32)?;
    let result = engine.RecognizeAsync(&bmp)?.get()?;
    let mut out = String::new();
    let mut last = None;
    for line in &result.Lines()? {
        let (words, top, bottom) = row(&line)?;
        if words.is_empty() {
            continue;
        }
        if let Some((a, b)) = last {
            out.push('\n');
            // a gap taller than a line and a half: another paragraph
            if top - b > (b - a) * 1.4 {
                out.push('\n');
            }
        }
        out.push_str(&join(&words));
        last = Some((top, bottom));
    }
    Ok(out)
}

/// A line as read: its words, the top and the bottom of what it covers.
fn row(l: &OcrLine) -> windows::core::Result<(Vec<String>, f32, f32)> {
    let (mut words, mut top, mut bottom) = (vec![], f32::MAX, 0.0f32);
    for w in &l.Words()? {
        let q = w.BoundingRect()?;
        top = top.min(q.Y);
        bottom = bottom.max(q.Y + q.Height);
        words.push(w.Text()?.to_string());
    }
    Ok((words, top, bottom))
}

/// Chinese and Japanese are written without spaces between words.
fn no_space(c: char) -> bool {
    matches!(c as u32, 0x3000..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF)
}

fn join(words: &[String]) -> String {
    let mut line = String::new();
    for w in words {
        let glued = line.chars().last().is_none_or(no_space) && w.chars().next().is_none_or(no_space);
        if !line.is_empty() && !glued {
            line.push(' ');
        }
        line.push_str(w);
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_of_a_line() {
        let j = |w: &[&str]| join(&w.iter().map(|w| w.to_string()).collect::<Vec<_>>());
        assert_eq!(j(&["Hello", "you"]), "Hello you");
        assert_eq!(j(&["東", "京", "Tower", "です"]), "東京 Tower です");
        assert_eq!(j(&[]), "");
    }

    #[test]
    fn the_size_it_is_read_at() {
        assert_eq!(size(400, 100, 10_000), (800, 200));
        assert_eq!(size(1920, 1080, 10_000), (1920, 1080));
        assert_eq!(size(12_000, 300, 10_000), (10_000, 250));
        assert_eq!(size(1500, 10, 2600), (1500, 10));
    }
}
