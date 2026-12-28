//! What a music file says of itself (title, artist, album, year, number, cover), read and changed by the person. The
//! file is never written in place: a copy beside it is changed and read again, the whole of its sound is compared with
//! the original's, and only then does it take the place of the file (files.rs). Anything unexpected: the file stays.

use crate::files;
use lofty::{
    config::WriteOptions,
    file::{AudioFile, FileType, TaggedFile, TaggedFileExt},
    picture::{MimeType, Picture, PictureType},
    prelude::Accessor,
    probe::Probe,
    tag::{ItemKey, Tag, TagType},
};
use std::{
    fs::File,
    hash::{Hash, Hasher},
    io::Read,
    path::Path,
};
use symphonia::core::{formats::FormatOptions, io::MediaSourceStream, meta::MetadataOptions, probe::Hint};

/// The longest text of a field.
pub const MAX_TEXT: usize = 400;
/// The heaviest picture put in a file.
pub const MAX_COVER: u64 = 12 << 20;

/// What the dialog shows and changes. (`year`, `no`: 0 is "none".)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub year: u32,
    pub no: u32,
    pub cover: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Cover {
    #[default]
    Keep,
    Remove,
    Set(Vec<u8>),
}

/// What changes in a file (None: stays).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edit {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub year: Option<u32>,
    pub no: Option<u32>,
    pub cover: Cover,
}

#[derive(Debug, PartialEq)]
pub enum Fail {
    /// Read-only, or another program holds it.
    Held,
    Full,
    /// Not a music file whose tags can be written.
    Kind,
    /// The changed copy was not as it should be: thrown away.
    Check(String),
    Other(String),
}

impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Fail {
        // (an error of a Windows call comes as 0x8007 and the number)
        match e.raw_os_error().map(|c| if c as u32 >> 16 == 0x8007 { c & 0xffff } else { c }) {
            Some(5 | 19 | 32 | 33 | 1175..=1177) => Fail::Held,
            Some(39 | 112) => Fail::Full,
            _ => Fail::Other(e.to_string()),
        }
    }
}

fn open(path: &Path, like: Option<FileType>) -> Result<TaggedFile, Fail> {
    let mut p = Probe::new(std::io::BufReader::new(File::open(path)?));
    if let Some(t) = like {
        p = p.set_file_type(t);
    } else {
        p = p.guess_file_type()?;
        if p.file_type().is_none()
            && let Some(t) = FileType::from_path(path)
        {
            p = p.set_file_type(t);
        }
    }
    p.read().map_err(|_| Fail::Kind)
}

/// The front cover, else the only picture there is.
fn front(tag: &Tag) -> Option<usize> {
    let p = tag.pictures();
    p.iter().position(|p| p.pic_type() == PictureType::CoverFront).or((!p.is_empty()).then_some(0))
}

fn info(f: &TaggedFile) -> Info {
    let Some(t) = f.primary_tag().or_else(|| f.first_tag()) else { return Info::default() };
    Info {
        title: t.title().unwrap_or_default().into(),
        artist: t.artist().unwrap_or_default().into(),
        album: t.album().unwrap_or_default().into(),
        year: t.year().unwrap_or(0),
        no: t.track().unwrap_or(0),
        cover: front(t).is_some(),
    }
}

pub fn read(path: &Path) -> Result<Info, Fail> {
    Ok(info(&open(path, None)?))
}

/// PNG, JPEG, GIF or BMP, by its first bytes.
pub fn picture_kind(b: &[u8]) -> Option<MimeType> {
    match b {
        [0x89, b'P', b'N', b'G', ..] => Some(MimeType::Png),
        [0xff, 0xd8, 0xff, ..] => Some(MimeType::Jpeg),
        [b'G', b'I', b'F', b'8', ..] => Some(MimeType::Gif),
        [b'B', b'M', ..] => Some(MimeType::Bmp),
        _ => None,
    }
}

fn change(tag: &mut Tag, e: &Edit) {
    let text = |tag: &mut Tag, key: ItemKey, v: &Option<String>| {
        if let Some(v) = v {
            tag.remove_key(&key);
            if !v.is_empty() {
                tag.insert_text(key, v.clone());
            }
        }
    };
    text(tag, ItemKey::TrackTitle, &e.title);
    text(tag, ItemKey::TrackArtist, &e.artist);
    text(tag, ItemKey::AlbumTitle, &e.album);
    match e.year {
        Some(0) => tag.remove_year(),
        // (the same year: its month and day, if it has them, stay)
        Some(y) if tag.year() != Some(y) => {
            tag.remove_year();
            tag.set_year(y);
        }
        _ => {}
    }
    match e.no {
        Some(0) => tag.remove_track(),
        Some(n) => tag.set_track(n),
        None => {}
    }
    if e.cover != Cover::Keep
        && let Some(i) = front(tag)
    {
        tag.remove_picture(i);
    }
    if let Cover::Set(b) = &e.cover {
        tag.push_picture(Picture::new_unchecked(PictureType::CoverFront, picture_kind(b), None, b.clone()));
    }
}

/// The sound of a file, compressed as it is: how many packets, their length, and a sum of every byte. None: a kind the
/// player cannot read.
fn sound(path: &Path) -> Option<(u64, u64, u64)> {
    let mss = MediaSourceStream::new(crate::header::source(File::open(path).ok()?).ok()?, Default::default());
    let mut hint = Hint::new();
    if let Some(x) = path.extension().and_then(|x| x.to_str()).filter(|x| *x != files::PART) {
        hint.with_extension(x);
    }
    let mut r = symphonia::default::get_probe().format(&hint, mss, &FormatOptions::default(), &MetadataOptions::default()).ok()?.format;
    let id = r.default_track()?.id;
    let (mut n, mut dur) = (0u64, 0u64);
    let mut h = std::hash::DefaultHasher::new();
    loop {
        match r.next_packet() {
            Ok(p) if p.track_id() == id => {
                n += 1;
                dur += p.dur();
                p.data.hash(&mut h);
            }
            Ok(_) => {}
            Err(symphonia::core::errors::Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(_) => return None,
        }
    }
    (n > 0).then(|| (n, dur, h.finish()))
}

/// An MP3 (or WAV, AIFF) whose tag is of the older kind stays so: old players read nothing else.
fn old_id3(path: &Path) -> bool {
    let mut b = [0u8; 4];
    File::open(path).and_then(|mut f| f.read_exact(&mut b)).is_ok() && b[..3] == *b"ID3" && b[3] <= 3
}

/// Writes the changes. Err: the file is as it was.
pub fn write(path: &Path, e: &Edit) -> Result<Info, Fail> {
    if let Cover::Set(b) = &e.cover
        && (picture_kind(b).is_none() || b.len() as u64 > MAX_COVER)
    {
        return Err(Fail::Check("picture".into()));
    }
    if std::fs::metadata(path)?.permissions().readonly() {
        return Err(Fail::Held);
    }
    let before = open(path, None)?;
    let kind = before.file_type();
    let heard = sound(path).ok_or(Fail::Kind)?;
    let part = files::part_of(path);
    let done = (|| {
        std::fs::copy(path, &part)?;
        let mut f = open(&part, Some(kind))?;
        let main = f.primary_tag_type();
        if f.primary_tag().is_none() {
            // (what an older kind of tag says goes on being said)
            let mut t = f.first_tag().cloned().unwrap_or(Tag::new(main));
            t.re_map(main);
            f.insert_tag(t);
        }
        for t in [TagType::Id3v2, TagType::Mp4Ilst, TagType::VorbisComments, TagType::Ape, TagType::RiffInfo, TagType::AiffText, TagType::Id3v1] {
            if let Some(t) = f.tag_mut(t) {
                change(t, e);
            }
        }
        let mut o = WriteOptions::default();
        o.use_id3v23(old_id3(path));
        f.save_to_path(&part, o).map_err(|e| Fail::Check(e.to_string()))?;
        // read again, as another program will
        let after = info(&open(&part, Some(kind))?);
        let was = info(&before);
        let same = |a: &str, b: &str| a.trim() == b.trim();
        let ok = same(&after.title, e.title.as_ref().unwrap_or(&was.title))
            && same(&after.artist, e.artist.as_ref().unwrap_or(&was.artist))
            && same(&after.album, e.album.as_ref().unwrap_or(&was.album))
            && after.year == e.year.unwrap_or(was.year)
            && after.no == e.no.unwrap_or(was.no)
            && match e.cover {
                Cover::Keep => after.cover == was.cover,
                Cover::Set(_) => after.cover,
                Cover::Remove => true,
            };
        if !ok {
            return Err(Fail::Check(format!("{after:?}")));
        }
        if sound(&part) != Some(heard) {
            return Err(Fail::Check("sound".into()));
        }
        files::replace(&part, path)?;
        Ok(after)
    })();
    // (the song without its file: the copy, whole, is all there is of it)
    if done.is_err() && path.exists() {
        let _ = std::fs::remove_file(&part);
    }
    done
}

impl From<lofty::error::LoftyError> for Fail {
    fn from(e: lofty::error::LoftyError) -> Fail {
        match e.kind() {
            lofty::error::ErrorKind::Io(io) if io.raw_os_error().is_some() => std::io::Error::from_raw_os_error(io.raw_os_error().unwrap_or(0)).into(),
            _ => Fail::Kind,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::tests::scratch;

    pub const PNG: &[u8] = &[
        0x89, b'P', b'N', b'G', 13, 10, 26, 10, 0, 0, 0, 13, b'I', b'H', b'D', b'R', 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0,
        13, b'I', b'D', b'A', b'T', 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0, 0x1f, 0, 5, 0, 1, 0xff, 0x56, 0xc7, 0x2f, 0x0d, 0, 0, 0, 0, b'I', b'E', b'N',
        b'D', 0xae, 0x42, 0x60, 0x82,
    ];

    /// Every kind of file the player reads, made by FFmpeg (src/testdata: half a second of a quiet tone each).
    const KINDS: [(&str, &[u8]); 7] = [
        ("mp3", include_bytes!("testdata/tone.mp3")),
        ("m4a", include_bytes!("testdata/tone.m4a")),
        ("flac", include_bytes!("testdata/tone.flac")),
        ("ogg", include_bytes!("testdata/tone.ogg")),
        ("opus", include_bytes!("testdata/tone.opus")),
        ("wav", include_bytes!("testdata/tone.wav")),
        ("aiff", include_bytes!("testdata/tone.aiff")),
    ];

    fn all() -> Edit {
        Edit {
            title: Some("Lanterne été 夜".into()),
            artist: Some("Mira Holt".into()),
            album: Some("Slow Harbour".into()),
            year: Some(2024),
            no: Some(7),
            cover: Cover::Set(PNG.to_vec()),
        }
    }

    #[test]
    fn every_kind_of_file_is_changed_and_its_sound_is_not() {
        let d = scratch("tags");
        for (ext, bytes) in KINDS {
            let p = d.join(format!("a.{ext}"));
            std::fs::write(&p, bytes).unwrap();
            let heard = sound(&p).unwrap_or_else(|| panic!("{ext}: no sound"));
            write(&p, &all()).unwrap_or_else(|e| panic!("{ext}: {e:?}"));
            let i = read(&p).unwrap();
            assert_eq!(
                i,
                Info { title: "Lanterne été 夜".into(), artist: "Mira Holt".into(), album: "Slow Harbour".into(), year: 2024, no: 7, cover: true },
                "{ext}"
            );
            assert_eq!(sound(&p), Some(heard), "{ext}");
            assert_eq!(crate::art::embedded(&p).as_deref(), Some(PNG), "{ext}");
            // one field: the others stay; and a field emptied
            write(&p, &Edit { title: Some("Other".into()), album: Some(String::new()), ..Default::default() }).unwrap();
            let j = read(&p).unwrap();
            assert_eq!(j, Info { title: "Other".into(), album: String::new(), ..i }, "{ext}");
            write(&p, &Edit { cover: Cover::Remove, year: Some(0), no: Some(0), ..Default::default() }).unwrap();
            let k = read(&p).unwrap();
            assert_eq!((k.cover, k.year, k.no, k.artist.as_str()), (false, 0, 0, "Mira Holt"), "{ext}");
            assert_eq!(sound(&p), Some(heard), "{ext}");
        }
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), KINDS.len(), "no working copy left");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// What Plume does not show (a composer, a comment, words of another program) stays in the file.
    #[test]
    fn the_rest_of_the_tags_stays() {
        let d = scratch("tags-rest");
        for (ext, bytes) in KINDS {
            let p = d.join(format!("a.{ext}"));
            std::fs::write(&p, bytes).unwrap();
            let mut f = open(&p, None).unwrap();
            let kind = f.primary_tag_type();
            let mut t = Tag::new(kind);
            t.set_title("Old".into());
            t.set_comment("plume:yt:abcDEF12-_x".into());
            t.insert_text(ItemKey::Composer, "Ada Fern".into());
            t.insert_text(ItemKey::ReplayGainTrackGain, "-6.20 dB".into());
            t.insert_text(ItemKey::RecordingDate, "2019-05-04".into());
            f.insert_tag(t);
            f.save_to_path(&p, WriteOptions::default()).unwrap();
            let had: Vec<String> = keep(&p);
            assert!(had.len() >= 2, "{ext}: {had:?}");
            write(&p, &Edit { title: Some("New".into()), year: Some(2019), ..Default::default() }).unwrap();
            assert_eq!(keep(&p), had, "{ext}");
            assert_eq!(read(&p).unwrap().title, "New", "{ext}");
        }
        fn keep(p: &Path) -> Vec<String> {
            let f = open(p, None).unwrap();
            let t = f.primary_tag().unwrap();
            let mut v: Vec<String> = t.items().filter(|i| *i.key() != ItemKey::TrackTitle).map(|i| format!("{:?}={:?}", i.key(), i.value())).collect();
            v.sort();
            v
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_refused_change_leaves_the_file_as_it_was() {
        use std::os::windows::fs::OpenOptionsExt;
        let d = scratch("tags-held");
        let p = d.join("a.mp3");
        std::fs::write(&p, KINDS[0].1).unwrap();
        // held by another program
        let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(&p).unwrap();
        assert_eq!(write(&p, &all()), Err(Fail::Held));
        drop(held);
        // read-only
        let mut perm = std::fs::metadata(&p).unwrap().permissions();
        perm.set_readonly(true);
        std::fs::set_permissions(&p, perm.clone()).unwrap();
        assert_eq!(write(&p, &all()), Err(Fail::Held));
        #[allow(clippy::permissions_set_readonly_false)]
        perm.set_readonly(false);
        std::fs::set_permissions(&p, perm).unwrap();
        // a picture that is not one
        assert!(matches!(write(&p, &Edit { cover: Cover::Set(b"<html>".to_vec()), ..Default::default() }), Err(Fail::Check(_))));
        assert_eq!(std::fs::read(&p).unwrap(), KINDS[0].1);
        // a file that is not music
        let q = d.join("b.mp3");
        std::fs::write(&q, vec![7u8; 5000]).unwrap();
        assert!(write(&q, &all()).is_err());
        assert_eq!(std::fs::read(&q).unwrap(), vec![7u8; 5000]);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2, "no working copy left");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// The song playing can be changed: the player goes on reading the sound it opened.
    #[test]
    fn a_file_being_played_can_be_changed() {
        let d = scratch("tags-playing");
        let p = d.join("a.flac");
        std::fs::write(&p, KINDS[2].1).unwrap();
        let mut playing = File::open(&p).unwrap();
        write(&p, &all()).unwrap();
        let mut b = Vec::new();
        playing.read_to_end(&mut b).unwrap();
        assert_eq!(b, KINDS[2].1);
        drop(playing);
        assert_eq!(read(&p).unwrap().no, 7);
        let _ = std::fs::remove_dir_all(&d);
    }
}
