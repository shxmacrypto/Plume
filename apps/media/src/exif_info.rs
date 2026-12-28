//! What a photo says about itself (EXIF): when it was taken, the camera, the exposure, where. Read by kamadak-exif,
//! in pure Rust, from JPEG, HEIC, PNG, WebP and TIFF-based files (most camera RAW).

use exif::{In, Reader, Tag, Value};
use std::{
    fs::File,
    io::{BufReader, Read},
    path::Path,
};

fn read(path: &Path) -> Option<exif::Exif> {
    let f = File::open(path).ok()?;
    Reader::new().read_from_container(&mut BufReader::new(f)).ok()
}

/// HEIC, HEIF and AVIF say how they are turned in their own way, which Windows' decoder has already followed; their EXIF
/// orientation is only a copy of it. (Canon's CR3 is the same kind of file, but gives its pictures as the camera took them.)
fn already_turned(path: &Path) -> bool {
    let mut b = [0u8; 12];
    File::open(path).and_then(|mut f| f.read_exact(&mut b)).is_ok() && &b[4..8] == b"ftyp" && &b[8..12] != b"crx "
}

/// How much is left to turn the picture Windows decodes, as an EXIF orientation: 1 (upright) when there is none.
pub fn orientation(path: &Path) -> u32 {
    if !crate::image::is_photo(path) || already_turned(path) {
        return 1;
    }
    read(path).map_or(1, |e| turn_of(&e))
}

fn turn_of(e: &exif::Exif) -> u32 {
    e.get_field(Tag::Orientation, In::PRIMARY).and_then(|f| f.value.get_uint(0)).filter(|o| (1..=8).contains(o)).unwrap_or(1)
}

/// The turn EXIF gives to a HEIC, HEIF or AVIF, which versions 1 added to the picture's own.
pub fn copied_turn(path: &Path) -> Option<u32> {
    already_turned(path).then(|| read(path).map_or(1, |e| turn_of(&e)))
}

/// What the library keeps of a photo.
#[derive(Clone, Debug, PartialEq)]
pub struct Facts {
    /// When it was taken, as local wall-clock seconds since 1970 (no time zone: as the camera wrote it).
    pub taken: Option<i64>,
    /// How much is left to turn it (see [`orientation`]).
    pub turn: u32,
    pub camera: String,
    /// The place written in it (a town, a country), when its owner or their software wrote one.
    pub place: String,
}

/// Reads them (the EXIF once, and the beginning of the file for the place).
pub fn facts(path: &Path) -> Facts {
    let place = place_of(path);
    let Some(e) = read(path) else { return Facts { taken: None, turn: 1, camera: String::new(), place } };
    let turn = if already_turned(path) { 1 } else { turn_of(&e) };
    Facts { taken: date_of(&e), turn, camera: camera_of(&e).unwrap_or_default(), place }
}

/// The place in a picture's XMP, near the beginning of the file: "Pier 3, Lisbon, Portugal".
fn place_of(path: &Path) -> String {
    let mut head = vec![];
    if File::open(path).and_then(|f| f.take(256 << 10).read_to_end(&mut head)).is_err() {
        return String::new();
    }
    place_in(&head)
}

fn place_in(head: &[u8]) -> String {
    let Some(at) = find(head, b"<x:xmpmeta").or_else(|| find(head, b"<rdf:RDF")) else { return String::new() };
    let xmp = &head[at..];
    let xmp = String::from_utf8_lossy(&xmp[..find(xmp, b"</rdf:RDF>").unwrap_or(xmp.len())]);
    let mut out: Vec<String> = vec![];
    for key in ["Iptc4xmpCore:Location", "photoshop:City", "photoshop:State", "photoshop:Country"] {
        let Some(at) = xmp.find(key) else { continue };
        let rest = &xmp[at + key.len()..];
        // written as an attribute (City="Paris") or as an element (<City>Paris</City>)
        let text = match rest.chars().next() {
            Some('=') => rest[1..].chars().next().filter(|q| matches!(q, '"' | '\'')).and_then(|q| rest[2..].split_once(q)).map(|p| p.0),
            Some('>') => rest[1..].split_once('<').map(|p| p.0),
            _ => None,
        };
        let text = text.unwrap_or("").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&");
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if !text.is_empty() && text.len() <= 200 && !out.contains(&text) {
            out.push(text);
        }
    }
    out.join(", ")
}

fn find(all: &[u8], what: &[u8]) -> Option<usize> {
    all.windows(what.len()).position(|w| w == what)
}

fn date_of(e: &exif::Exif) -> Option<i64> {
    for tag in [Tag::DateTimeOriginal, Tag::DateTimeDigitized, Tag::DateTime] {
        if let Some(f) = e.get_field(tag, In::PRIMARY)
            && let Value::Ascii(v) = &f.value
            && let Some(s) = v.first()
            && let Ok(d) = exif::DateTime::from_ascii(s)
            && d.year > 1900
            && (1..=12).contains(&d.month)
        {
            let days = crate::library::days_from_civil(d.year as i64, d.month as u32, d.day.max(1) as u32);
            return Some(days * 86400 + d.hour as i64 * 3600 + d.minute as i64 * 60 + d.second as i64);
        }
    }
    None
}

/// The facts the info panel shows, in order: (label, value).
#[derive(Clone, Debug, Default)]
pub struct Info {
    pub taken: Option<i64>,
    pub camera: Option<String>,
    pub lens: Option<String>,
    pub exposure: Option<String>,
    pub aperture: Option<String>,
    pub iso: Option<String>,
    pub focal: Option<String>,
    pub flash: Option<String>,
    /// Latitude, longitude in degrees.
    pub gps: Option<(f64, f64)>,
    /// The place written in it.
    pub place: Option<String>,
}

fn text(e: &exif::Exif, tag: Tag) -> Option<String> {
    let f = e.get_field(tag, In::PRIMARY)?;
    let s = match &f.value {
        Value::Ascii(v) => v.iter().map(|b| String::from_utf8_lossy(b).trim_matches(char::from(0)).trim().to_string()).collect::<Vec<_>>().join(" "),
        _ => f.display_value().with_unit(e).to_string(),
    };
    let s = s.trim().to_string();
    (!s.is_empty()).then_some(s)
}

fn rational(e: &exif::Exif, tag: Tag) -> Option<f64> {
    match &e.get_field(tag, In::PRIMARY)?.value {
        Value::Rational(v) => v.first().map(|r| r.to_f64()),
        Value::SRational(v) => v.first().map(|r| r.to_f64()),
        v => v.get_uint(0).map(|u| u as f64),
    }
}

fn gps(e: &exif::Exif) -> Option<(f64, f64)> {
    let dms = |tag| -> Option<f64> {
        match &e.get_field(tag, In::PRIMARY)?.value {
            Value::Rational(v) if v.len() >= 3 => Some(v[0].to_f64() + v[1].to_f64() / 60.0 + v[2].to_f64() / 3600.0),
            _ => None,
        }
    };
    let mut lat = dms(Tag::GPSLatitude)?;
    let mut lon = dms(Tag::GPSLongitude)?;
    if text(e, Tag::GPSLatitudeRef).is_some_and(|s| s.starts_with('S')) {
        lat = -lat;
    }
    if text(e, Tag::GPSLongitudeRef).is_some_and(|s| s.starts_with('W')) {
        lon = -lon;
    }
    (lat.is_finite() && lon.is_finite() && (lat != 0.0 || lon != 0.0)).then_some((lat, lon))
}

fn camera_of(e: &exif::Exif) -> Option<String> {
    match (text(e, Tag::Make), text(e, Tag::Model)) {
        // "Canon" + "Canon EOS R6": the make once
        (Some(mk), Some(md)) if md.to_lowercase().starts_with(&mk.to_lowercase()) => Some(md),
        (Some(mk), Some(md)) => Some(format!("{mk} {md}")),
        (a, b) => a.or(b),
    }
}

pub fn info(path: &Path) -> Info {
    let place = Some(place_of(path)).filter(|p| !p.is_empty());
    let Some(e) = read(path) else { return Info { place, ..Info::default() } };
    let camera = camera_of(&e);
    let exposure =
        rational(&e, Tag::ExposureTime).filter(|v| *v > 0.0).map(|t| if t >= 1.0 { format!("{t:.1} s") } else { format!("1/{} s", (1.0 / t).round()) });
    let aperture = rational(&e, Tag::FNumber).filter(|v| *v > 0.0).map(|f| format!("f/{}", trim(f)));
    let iso = e.get_field(Tag::PhotographicSensitivity, In::PRIMARY).and_then(|f| f.value.get_uint(0)).map(|v| format!("ISO {v}"));
    let focal = rational(&e, Tag::FocalLength).filter(|v| *v > 0.0).map(|f| format!("{} mm", trim(f)));
    let flash = e
        .get_field(Tag::Flash, In::PRIMARY)
        .and_then(|f| f.value.get_uint(0))
        .map(|v| if v & 1 == 1 { crate::i18n::tr("Flash fired") } else { crate::i18n::tr("No flash") }.to_string());
    Info { taken: date_of(&e), camera, lens: text(&e, Tag::LensModel), exposure, aperture, iso, focal, flash, gps: gps(&e), place }
}

/// 2.8 → "2.8", 4.0 → "4".
fn trim(v: f64) -> String {
    let s = format!("{v:.1}");
    s.strip_suffix(".0").map(str::to_string).unwrap_or(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(trim(2.8), "2.8");
        assert_eq!(trim(4.0), "4");
    }

    #[test]
    fn missing_file() {
        assert_eq!(orientation(Path::new("Z:/nope/none.jpg")), 1);
        assert_eq!(facts(Path::new("Z:/nope/none.jpg")), Facts { taken: None, turn: 1, camera: String::new(), place: String::new() });
    }

    #[test]
    fn the_place_is_read_as_programs_write_it() {
        let attrs = br#"....<x:xmpmeta><rdf:RDF><rdf:Description photoshop:City="Saint-Malo" photoshop:Country='France'/></rdf:RDF></x:xmpmeta>"#;
        assert_eq!(place_in(attrs), "Saint-Malo, France");
        let elements = b"<x:xmpmeta><rdf:RDF><photoshop:City>K&amp;B </photoshop:City><Iptc4xmpCore:Location>Pier 3</Iptc4xmpCore:Location></rdf:RDF>";
        assert_eq!(place_in(elements), "Pier 3, K&B");
        // nothing, an empty one, one cut short
        for none in [&b"abc"[..], b"<x:xmpmeta><rdf:RDF photoshop:City=\"\"/>", b"<x:xmpmeta><rdf:RDF photoshop:City", b"<x:xmpmeta photoshop:City=\"Pa"] {
            assert_eq!(place_in(none), "");
        }
        // no quote after the "=": a damaged file, whatever comes there
        for after in ["é".as_bytes(), &[0xFF], "\u{1F4F7}".as_bytes(), b"", b"Paris"] {
            let head = [b"<x:xmpmeta><rdf:RDF photoshop:City=".as_slice(), after].concat();
            assert_eq!(place_in(&head), "", "{after:?}");
        }
    }
}
